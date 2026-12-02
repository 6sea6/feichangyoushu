use crate::{
    CoreError, Workspace, projection,
    workspace::{bump_workspace_revision, decode_question},
};
use regex::Regex;
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashSet};
use std::sync::OnceLock;

fn tags(record: &Value, field: &str) -> BTreeSet<String> {
    record[field]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}
fn fingerprint(record: &Value) -> String {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    let pattern = PATTERN.get_or_init(|| Regex::new(r"<[^>]+>|[\s\x1c-\x1f]+").unwrap());
    pattern
        .replace_all(record["stem_html"].as_str().unwrap_or(""), "")
        .into_owned()
}
impl Workspace {
    pub fn recommendations_list(&self, identity: i64, limit: i64) -> Result<Value, CoreError> {
        let connection = self.connection()?;
        let payload: Option<String> = connection
            .query_row(
                "SELECT payload FROM questions WHERE id=?",
                [identity],
                |row| row.get(0),
            )
            .optional()?;
        let original = decode_question(identity, &payload.ok_or(CoreError::NotFound(identity))?)?;
        let knowledge = tags(&original, "knowledge");
        let methods = tags(&original, "methods");
        let original_signature = fingerprint(&original);
        let original_difficulty = original["difficulty"].as_i64().unwrap_or(3);
        let mut statement = connection.prepare(
            "SELECT q.id, q.payload FROM questions q \
             JOIN ( \
                 SELECT candidate.question_id AS id, COUNT(DISTINCT candidate.value) AS shared_k \
                 FROM question_knowledge original \
                 JOIN question_knowledge candidate ON candidate.value=original.value \
                 WHERE original.question_id=?1 AND candidate.question_id<>?1 \
                 GROUP BY candidate.question_id \
             ) matched ON matched.id=q.id \
             LEFT JOIN ( \
                 SELECT candidate.question_id AS id, COUNT(DISTINCT candidate.value) AS shared_m \
                 FROM question_methods original \
                 JOIN question_methods candidate ON candidate.value=original.value \
                 WHERE original.question_id=?1 AND candidate.question_id<>?1 \
                 GROUP BY candidate.question_id \
             ) m_matched ON m_matched.id=q.id \
             LEFT JOIN question_index qi ON qi.question_id=q.id \
             ORDER BY (4 * matched.shared_k + 3 * COALESCE(m_matched.shared_m, 0) + \
                 CASE WHEN COALESCE(qi.difficulty, 3)=?2 THEN 2 \
                      WHEN ABS(COALESCE(qi.difficulty, 3) - ?2)=1 THEN 1 \
                      ELSE 0 END) DESC, q.id ASC \
             LIMIT 200",
        )?;
        let candidates = statement.query_map(params![identity, original_difficulty], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
        })?;
        let mut result = Vec::new();
        for candidate in candidates {
            let (candidate_id, payload) = candidate?;
            let mut record = decode_question(candidate_id, &payload)?;
            let signature = fingerprint(&record);
            if signature == original_signature {
                continue;
            }
            let shared_knowledge: Vec<_> = knowledge
                .intersection(&tags(&record, "knowledge"))
                .cloned()
                .collect();
            if shared_knowledge.is_empty() {
                continue;
            }
            let shared_methods: Vec<_> = methods
                .intersection(&tags(&record, "methods"))
                .cloned()
                .collect();
            let difficulty = record["difficulty"].as_i64().unwrap_or(3);
            let delta = original_difficulty.abs_diff(difficulty);
            let score = 4 * shared_knowledge.len()
                + 3 * shared_methods.len()
                + if delta == 0 {
                    2
                } else if delta == 1 {
                    1
                } else {
                    0
                };
            let mut reason = vec![format!("相同知识点：{}", shared_knowledge.join("、"))];
            if !shared_methods.is_empty() {
                reason.push(format!("相同方法：{}", shared_methods.join("、")));
            }
            reason.push(if delta == 0 {
                "难度相同".into()
            } else {
                format!("难度差{delta}级")
            });
            record["recommendation_reason"] = reason.join("；").into();
            record["recommendation_score"] = score.into();
            result.push((score, candidate_id, signature, record));
        }
        result.sort_by(|left, right| right.0.cmp(&left.0).then(left.1.cmp(&right.1)));
        let mut seen = HashSet::new();
        result.retain(|entry| seen.insert(entry.2.clone()));
        let total = result.len();
        let mut selected = Vec::new();
        let mut groups = json!({"巩固":[],"同类":[],"提升":[]});
        for (_, _, _, mut record) in result.into_iter().take(limit.clamp(1, 50) as usize) {
            let difficulty = record["difficulty"].as_i64().unwrap_or(3);
            let group = if difficulty < original_difficulty {
                "巩固"
            } else if difficulty > original_difficulty {
                "提升"
            } else {
                "同类"
            };
            record["preview_question_type"] = projection::derived_question_type(&record).into();
            record["recommendation_group"] = group.into();
            projection::strip_to_card_record(&mut record);
            groups[group].as_array_mut().unwrap().push(record.clone());
            selected.push(record);
        }
        Ok(
            json!({"items":selected,"groups":groups,"total":total,"message":"同知识点题按方法与难度匹配；已排除相同题干与重复推荐。请先标注知识点。"}),
        )
    }

    pub fn question_delete(&self, identity: i64) -> Result<Value, CoreError> {
        let mut connection = self.connection()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let exists: bool = transaction.query_row(
            "SELECT EXISTS(SELECT 1 FROM questions WHERE id=?)",
            [identity],
            |row| row.get(0),
        )?;
        if !exists {
            return Err(CoreError::NotFound(identity));
        }
        transaction.execute("DELETE FROM mistakes WHERE question_id=?", [identity])?;
        transaction.execute("DELETE FROM questions WHERE id=?", [identity])?;
        bump_workspace_revision(&transaction)?;
        crate::workspace::bump_catalog_revision(&transaction)?;
        transaction.commit()?;
        Ok(json!({"ok":true}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::WorkspaceConfig;
    #[test]
    fn exact_tag_candidates_ranking_dedup_and_limits_match_legacy() {
        let directory = tempfile::tempdir().unwrap();
        let workspace = Workspace::open(WorkspaceConfig::new(directory.path()).unwrap()).unwrap();
        for (index, stem, knowledge, methods, difficulty) in [
            (1, "原题", vec!["一次函数"], vec!["代入"], 3),
            (2, "<p>近似题</p>", vec!["一次函数"], vec!["代入"], 3),
            (3, "近 似 题", vec!["一次函数"], vec!["代入"], 3),
            (4, "提升题", vec!["一次函数"], vec![], 4),
            (5, "不同标签", vec!["函数"], vec!["代入"], 3),
            (6, "原 题", vec!["一次函数"], vec!["代入"], 3),
        ] {
            workspace.question_insert(json!({"source_key":format!("fixture-{index}"),"title":"合成题","stem_html":stem,"knowledge":knowledge,"methods":methods,"difficulty":difficulty,"revision":1})).unwrap();
        }
        let result = workspace.recommendations_list(1, 12).unwrap();
        assert_eq!(result["total"], 2);
        assert_eq!(result["items"][0]["id"], 2);
        assert_eq!(result["items"][0]["recommendation_score"], 9);
        assert_eq!(result["groups"]["提升"][0]["id"], 4);
        assert_eq!(
            workspace.recommendations_list(1, 0).unwrap()["items"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(workspace.recommendations_list(5, 12).unwrap()["total"], 0);
        assert!(matches!(
            workspace.recommendations_list(999, 12),
            Err(CoreError::NotFound(999))
        ));
    }
    #[test]
    fn deleting_question_cleans_personal_reference_but_freezes_snapshot_payload() {
        let directory = tempfile::tempdir().unwrap();
        let workspace = Workspace::open(WorkspaceConfig::new(directory.path()).unwrap()).unwrap();
        workspace
            .question_insert(
                json!({"source_key":"q1","title":"原题","stem_html":"<p>题</p>","revision":1}),
            )
            .unwrap();
        {
            let connection = workspace.connection().unwrap();
            connection
                .execute(
                    "INSERT INTO mistakes(question_id,payload) VALUES (1,'{}')",
                    [],
                )
                .unwrap();
            connection.execute("INSERT INTO snapshots(basket_id,payload) VALUES (9,'{\"questions\":[{\"id\":1,\"title\":\"冻结\"}]}')",[]).unwrap();
        }
        let revision = workspace.workspace_revision().unwrap();
        workspace.question_delete(1).unwrap();
        assert_eq!(workspace.metadata().unwrap()["counts"]["mistakes"], 0);
        assert_eq!(
            workspace.questions_list(&Default::default()).unwrap().total,
            0
        );
        assert_eq!(workspace.workspace_revision().unwrap(), revision + 1);
        let connection = workspace.connection().unwrap();
        let snapshot: String = connection
            .query_row("SELECT payload FROM snapshots WHERE id=1", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert!(snapshot.contains("冻结"));
        drop(connection);
        assert!(matches!(
            workspace.question_delete(1),
            Err(CoreError::NotFound(1))
        ));
        assert_eq!(workspace.workspace_revision().unwrap(), revision + 1);
    }
}
