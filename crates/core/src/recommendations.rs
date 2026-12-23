use crate::{
    CoreError, Workspace, practice_matching, projection, workspace::bump_workspace_revision,
};
use rusqlite::TransactionBehavior;
use serde_json::{Value, json};

impl Workspace {
    pub fn recommendations_list(&self, identity: i64, limit: i64) -> Result<Value, CoreError> {
        let mut db = self.connection()?;
        let tx = db.transaction()?;
        let original = crate::learning::question_record(&tx, identity)?;
        let context = crate::retrieval::ReadContext::load(&tx,identity)?;
        let ranked = practice_matching::rank_with_context(&tx, identity, limit.clamp(1, 50) as usize, &[], &context)?;
        let ids = ranked
            .items
            .iter()
            .map(|row| row["question_id"].as_i64().unwrap())
            .collect::<Vec<_>>();
        let mut cards = projection::question_cards_map(&tx, &ids)?;
        let mut selected = Vec::new();
        let mut groups = json!({"巩固":[],"同类":[],"提升":[]});
        for row in ranked.items {
            let id = row["question_id"].as_i64().unwrap();
            let mut card = cards.remove(&id).ok_or(CoreError::NotFound(id))?;
            let group = match card["difficulty"]
                .as_i64()
                .unwrap_or(3)
                .cmp(&original["difficulty"].as_i64().unwrap_or(3))
            {
                std::cmp::Ordering::Less => "巩固",
                std::cmp::Ordering::Greater => "提升",
                _ => "同类",
            };
            for field in [
                "recommendation_tier",
                "recommendation_reason",
                "recommendation_score",
                "evidence",
                "match_kind", "edge_tier", "original_scope", "candidate_scope", "step",
            ] {
                card[field] = row[field].clone();
            }
            card["recommendation_group"] = group.into();
            groups[group].as_array_mut().unwrap().push(card.clone());
            selected.push(card);
        }
        let references=crate::retrieval::related(&tx,identity,limit.clamp(1,50) as usize,&context,&ids)?;
        let message=if context.quarantined.contains(&identity) {"本题检索描述待复核或已拒答，暂停同类推荐和参考；确认条件后请重新制包核验。"}
            else {"仅展示达到共同任务与结构条件的候选；证据不足时不推荐，可主动浏览同教材内容。"};
        tx.commit()?;
        Ok(
            json!({"items":selected,"references":references,"groups":groups,"total":ranked.total,"message":message}),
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
