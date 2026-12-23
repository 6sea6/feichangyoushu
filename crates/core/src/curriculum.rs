//! Verified textbook navigation and teacher-owned placement, independent of old tags/answers.
use crate::{
    CoreError, Workspace,
    learning::question_record,
    workspace::{bump_catalog_revision, bump_workspace_revision},
};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::OnceLock,
};

pub(crate) const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS curriculum_nodes(id TEXT PRIMARY KEY,payload TEXT NOT NULL); CREATE TABLE IF NOT EXISTS curriculum_bindings(id TEXT PRIMARY KEY,payload TEXT NOT NULL);";
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Node {
    pub id: String,
    pub parent_id: Option<String>,
    pub kind: String,
    pub title: String,
    pub code: Option<String>,
    pub order: i64,
    pub volume: Option<String>,
    pub optional: bool,
    pub printed_page: Option<i64>,
    pub pdf_page: Option<i64>,
    pub pdf_sha256: Option<String>,
    pub verification: String,
    pub publication_status: String,
    pub seed_revision: i64,
}
fn invalid(s: impl Into<String>) -> CoreError {
    CoreError::InvalidInput(s.into())
}
pub fn seed() -> &'static [Node] {
    static DATA: OnceLock<Vec<Node>> = OnceLock::new();
    DATA.get_or_init(|| {
        serde_json::from_str(include_str!(
            "../../../content/curriculum.pep-supplied-6vol.seed.json"
        ))
        .expect("validated curriculum seed")
    })
}
pub fn validate_nodes(nodes: &[Node]) -> Result<(), CoreError> {
    let map: BTreeMap<_, _> = nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    if nodes.is_empty() || map.len() != nodes.len() || nodes.len() > 10000 {
        return Err(invalid("教材节点为空、重复或过多"));
    }
    for n in nodes {
        if n.id.is_empty()
            || n.id.len() > 200
            || n.title.trim().is_empty()
            || n.title.chars().count() > 300
            || n.seed_revision < 1
            || !matches!(
                n.kind.as_str(),
                "edition"
                    | "volume"
                    | "chapter"
                    | "section"
                    | "subsection"
                    | "integrated_practice"
                    | "activity"
                    | "summary"
                    | "reading"
                    | "history"
                    | "exploration"
                    | "technology"
                    | "observation"
            )
        {
            return Err(invalid("教材节点格式无效"));
        }
        if n.pdf_sha256
            .as_ref()
            .is_some_and(|s| s.len() != 64 || !s.bytes().all(|c| c.is_ascii_hexdigit()))
            || n.printed_page.is_some_and(|p| p < 1)
            || n.pdf_page.is_some_and(|p| p < 1)
        {
            return Err(invalid("教材来源证据无效"));
        }
        match n.parent_id.as_deref().and_then(|id| map.get(id)) {
            None if n.kind == "edition" && n.parent_id.is_none() && n.volume.is_none() => (),
            Some(parent)
                if (n.kind == "volume" && parent.kind == "edition" && n.volume.is_some())
                    || (n.kind == "chapter" || n.kind == "integrated_practice")
                        && parent.kind == "volume"
                        && n.volume == parent.volume
                    || n.kind == "section"
                        && parent.kind == "chapter"
                        && n.volume == parent.volume
                    || n.kind == "subsection"
                        && matches!(parent.kind.as_str(), "section" | "subsection")
                        && n.volume == parent.volume
                    || matches!(
                        n.kind.as_str(),
                        "activity"
                            | "summary"
                            | "reading"
                            | "history"
                            | "exploration"
                            | "technology"
                            | "observation"
                    ) && matches!(parent.kind.as_str(), "chapter" | "section")
                        && n.volume == parent.volume =>
            {
                ()
            }
            _ => return Err(invalid("教材节点层级或册次不一致")),
        }
        let mut seen = BTreeSet::new();
        let mut current = Some(n.id.as_str());
        while let Some(id) = current {
            if !seen.insert(id) {
                return Err(invalid("教材树包含循环"));
            }
            let node = map.get(id).ok_or_else(|| invalid("教材父节点不存在"))?;
            current = node.parent_id.as_deref();
        }
    }
    Ok(())
}
pub(crate) fn exists(db: &Connection, table: &str) -> Result<bool, CoreError> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name=?)",
        [table],
        |r| r.get(0),
    )?)
}
pub(crate) fn initialize(db: &Connection) -> Result<(), CoreError> {
    validate_nodes(seed())?;
    db.execute_batch(SCHEMA)?;
    for n in seed() {
        db.execute("INSERT INTO curriculum_nodes(id,payload) VALUES (?,?) ON CONFLICT(id) DO UPDATE SET payload=excluded.payload WHERE json_extract(curriculum_nodes.payload,'$.seed_revision') < json_extract(excluded.payload,'$.seed_revision')",params![n.id,serde_json::to_string(n)?])?;
    }
    Ok(())
}
fn nodes(db: &Connection) -> Result<Vec<Node>, CoreError> {
    let mut q = db.prepare("SELECT id,payload FROM curriculum_nodes")?;
    let mut out = Vec::new();
    for row in q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
        let (id, p) = row?;
        let n: Node = serde_json::from_str(&p)?;
        if n.id != id {
            return Err(invalid("教材节点ID与内容不符"));
        }
        out.push(n);
    }
    Ok(out)
}
#[derive(Clone, Default, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Binding {
    kind: String,
    key: String,
    revision: i64,
    scopes: BTreeMap<String, Vec<String>>,
}
fn binding_id(kind: &str, key: &str) -> String {
    format!("{kind}:{}", hex::encode(Sha256::digest(key.as_bytes())))
}
fn binding(db: &Connection, kind: &str, key: &str) -> Result<Binding, CoreError> {
    let p: Option<String> = db
        .query_row(
            "SELECT payload FROM curriculum_bindings WHERE id=?",
            [binding_id(kind, key)],
            |r| r.get(0),
        )
        .optional()?;
    Ok(match p {
        Some(p) => serde_json::from_str(&p)?,
        None => Binding {
            kind: kind.into(),
            key: key.into(),
            ..Default::default()
        },
    })
}
fn validate_binding(b: &Binding, all: &[Node]) -> Result<(), CoreError> {
    if !matches!(b.kind.as_str(), "lesson" | "question")
        || b.key.is_empty()
        || b.key.len() > 8192
        || b.revision < 1
        || b.scopes.len() > 50
    {
        return Err(invalid("教材归位记录无效"));
    }
    for (scope, ids) in &b.scopes {
        if scope.trim().is_empty()
            || scope.chars().count() > 100
            || ids.len() > 12
            || ids.iter().collect::<BTreeSet<_>>().len() != ids.len()
            || b.kind == "lesson" && scope != "整题"
        {
            return Err(invalid("归位范围或节点数量无效"));
        }
        for id in ids {
            if !all
                .iter()
                .any(|n| &n.id == id && !matches!(n.kind.as_str(), "edition" | "volume"))
            {
                return Err(invalid("归位节点不存在或层级过宽"));
            }
        }
    }
    Ok(())
}
pub(crate) fn validate_persisted(db: &Connection) -> Result<(), CoreError> {
    let a = exists(db, "curriculum_nodes")?;
    let b = exists(db, "curriculum_bindings")?;
    if a != b {
        return Err(invalid("教材业务表不完整"));
    }
    if !a {
        return Ok(());
    }
    let all = nodes(db)?;
    validate_nodes(&all)?;
    let mut q = db.prepare("SELECT id,payload FROM curriculum_bindings")?;
    for r in q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
        let (id, p) = r?;
        if p.len() > 1024 * 1024 {
            return Err(invalid("教材归位记录过大"));
        }
        let b: Binding = serde_json::from_str(&p)?;
        if id != binding_id(&b.kind, &b.key) {
            return Err(invalid("归位ID不符"));
        }
        validate_binding(&b, &all)?;
    }
    Ok(())
}
/// Stable catalog identity when available; fallback names are scoped by source and full ancestry.
pub fn lesson_key(q: &Value) -> String {
    let mut path = Vec::new();
    if let Some(nodes) = q["catalog_path"].as_array() {
        for n in nodes {
            path.push(json!([n["kind"], n["id"]]));
            if n["kind"] == "lesson" {
                break;
            }
        }
    }
    if path.iter().any(|n| n[0] == "lesson") {
        json!([q["catalog_source"]["id"], path]).to_string()
    } else {
        json!([
            q["course_id"],
            q["source_group"],
            q["source_chapter"],
            q["source_lesson"],
            q["group"],
            q["chapter"],
            q["lesson"]
        ])
        .to_string()
    }
}
fn normalize_title(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '：' | ':' | '·' | '（' | '）' | '(' | ')'))
        .collect()
}
pub(crate) fn automatic_nodes(q: &Value) -> (Vec<String>, &'static str) {
    automatic(q)
}
fn automatic(q: &Value) -> (Vec<String>, &'static str) {
    let lesson = q["lesson"].as_str().unwrap_or("");
    let title = normalize_title(lesson);
    let practice = title.strip_prefix("综合与实践").unwrap_or(&title);
    let found: Vec<_> = seed()
        .iter()
        .filter(|n| n.kind == "integrated_practice" && normalize_title(&n.title) == practice)
        .map(|n| n.id.clone())
        .collect();
    if found.len() == 1 {
        return (found, "lesson_inherited");
    }
    let code: String = lesson
        .trim()
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    let mut code = code.trim_end_matches('.').to_owned();
    while code.contains('.') {
        if let Some(n) = seed().iter().find(|n| {
            n.code.as_deref() == Some(&code) && matches!(n.kind.as_str(), "section" | "subsection")
        }) {
            return (vec![n.id.clone()], "lesson_inherited");
        }
        code = code.rsplit_once('.').unwrap().0.to_owned();
    }
    // A chapter provides a browsing range only, never reliable similarity evidence.
    let chapter = q["chapter"].as_str().unwrap_or("").trim();
    let number = chapter
        .strip_prefix('第')
        .and_then(|s| s.split_once('章'))
        .map(|x| x.0);
    if let Some(n) = seed()
        .iter()
        .find(|n| n.kind == "chapter" && n.code.as_deref() == number)
    {
        return (vec![n.id.clone()], "chapter_range");
    }
    (vec![], "unassigned")
}
fn retrieval_v2_nodes(db: &Connection, source_key: &str) -> Result<Vec<String>, CoreError> {
    if source_key.is_empty() || !exists(db, "retrieval_profiles")? {
        return Ok(vec![]);
    }
    let raw: Option<String> = db
        .prepare_cached("SELECT payload FROM retrieval_profiles WHERE id=?")?
        .query_row([source_key], |r| r.get(0))
        .optional()?;
    let Some(raw) = raw else {
        return Ok(vec![]);
    };
    let Ok(stored) = serde_json::from_str::<Value>(&raw) else {
        return Ok(vec![]);
    };
    let state = stored["state"].as_str().unwrap_or("");
    let profile = &stored["profile"];
    let status = profile["status"].as_str().unwrap_or("");
    if state != "usable" || status != "usable" {
        return Ok(vec![]);
    }
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    let mut push_node = |id: &str| {
        if !seen.insert(id.to_owned()) {
            return;
        }
        if seed()
            .iter()
            .any(|n| n.id == id && !matches!(n.kind.as_str(), "edition" | "volume"))
        {
            out.push(id.to_owned());
        }
    };
    if let Some(nodes) = profile["curriculum_nodes"].as_array() {
        for id in nodes.iter().filter_map(Value::as_str) {
            push_node(id);
        }
    }
    if let Some(parts) = profile["parts"].as_array() {
        for part in parts {
            if let Some(pnodes) = part["part_curriculum_nodes"].as_array() {
                for id in pnodes.iter().filter_map(Value::as_str) {
                    push_node(id);
                }
            }
        }
    }
    Ok(out)
}
pub(crate) fn effective(db: &Connection, q: &Value) -> Result<Value, CoreError> {
    let key = lesson_key(q);
    let source = q["source_key"].as_str().unwrap_or("");
    let lesson = binding(db, "lesson", &key)?;
    let explicit = binding(db, "question", source)?;
    let (auto, origin) = automatic(q);
    let inherited = lesson.scopes.get("整题");
    let (base, base_origin) = if let Some(ids) = inherited {
        (ids.clone(), "lesson_confirmed")
    } else if !auto.is_empty() && origin != "chapter_range" {
        let v2 = retrieval_v2_nodes(db, source)?;
        if crate::retrieval::features::curriculum_index().refines(&v2, &auto) {
            (v2, "retrieval_v2")
        } else {
            (auto, origin)
        }
    } else {
        let v2 = retrieval_v2_nodes(db, source)?;
        if !v2.is_empty() {
            (v2, "retrieval_v2")
        } else {
            (auto, origin)
        }
    };
    let mut placements = Vec::new();
    if !explicit.scopes.contains_key("整题") {
        for id in base {
            placements.push(json!({"node_id":id,"scope":"整题","origin":base_origin}));
        }
    }
    for (scope, ids) in &explicit.scopes {
        for id in ids {
            placements.push(json!({"node_id":id,"scope":scope,"origin":"question_explicit"}));
        }
    }
    Ok(
        json!({"question_id":q["id"],"source_key":source,"question_revision":q["revision"],"binding_revision":explicit.revision,"lesson_key":key,"lesson_revision":lesson.revision,"placements":placements,"scopes":crate::practice_matching::original_scopes(q),"unassigned":!placements.iter().any(|p|p["origin"]!="chapter_range")}),
    )
}
pub(crate) fn project(db: &Connection, id: i64, q: &Value) -> Result<(), CoreError> {
    db.execute("DELETE FROM question_curriculum WHERE question_id=?", [id])?;
    for item in effective(db, q)?["placements"].as_array().unwrap() {
        db.execute(
            "INSERT OR IGNORE INTO question_curriculum VALUES (?,?,?,?)",
            params![
                id,
                item["node_id"].as_str(),
                item["scope"].as_str(),
                item["origin"].as_str()
            ],
        )?;
    }
    Ok(())
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Target {
    pub id: i64,
    pub source_key: String,
    pub expected_revision: i64,
    pub expected_binding_revision: i64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlacementRequest {
    pub targets: Vec<Target>,
    pub scope: String,
    pub node_ids: Vec<String>,
    #[serde(default)]
    pub reset: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LessonRequest {
    pub question_id: i64,
    pub source_key: String,
    pub expected_revision: i64,
    pub lesson_key: String,
    pub expected_binding_revision: i64,
    pub node_ids: Vec<String>,
    #[serde(default)]
    pub reset: bool,
}
fn check_question(q: &Value, source: &str, revision: i64) -> Result<(), CoreError> {
    if q["source_key"] != source || q["revision"].as_i64() != Some(revision) {
        return Err(CoreError::ContentConflict {
            message: "题目已改变，请重新读取后归位".into(),
            errors: vec![],
        });
    }
    Ok(())
}
fn change(
    db: &Connection,
    mut b: Binding,
    expected: i64,
    scope: &str,
    ids: &[String],
    reset: bool,
) -> Result<(), CoreError> {
    if b.revision != expected {
        return Err(CoreError::ContentConflict {
            message: "教材归位已由其他操作修改，请重新读取".into(),
            errors: vec![],
        });
    }
    b.revision = b
        .revision
        .checked_add(1)
        .ok_or_else(|| invalid("归位版本已用尽"))?;
    if reset {
        b.scopes.remove(scope);
    } else {
        b.scopes.insert(scope.into(), ids.to_vec());
    }
    validate_binding(&b, &nodes(db)?)?;
    db.execute("INSERT INTO curriculum_bindings(id,payload) VALUES (?,?) ON CONFLICT(id) DO UPDATE SET payload=excluded.payload",params![binding_id(&b.kind,&b.key),serde_json::to_string(&b)?])?;
    Ok(())
}
impl Workspace {
    pub fn curriculum_tree(&self) -> Result<Value, CoreError> {
        let db = self.connection()?;
        let mut all = nodes(&db)?;
        all.sort_by(|a, b| a.order.cmp(&b.order).then(a.id.cmp(&b.id)));
        Ok(json!({"revision":1,"nodes":all,"note":"按提供的六册实书核验；部分版权页为占位信息。"}))
    }
    pub fn curriculum_question(&self, id: i64) -> Result<Value, CoreError> {
        let db = self.connection()?;
        effective(&db, &question_record(&db, id)?)
    }
    pub fn curriculum_place(&self, r: &PlacementRequest) -> Result<Value, CoreError> {
        if r.targets.is_empty()
            || r.targets.len() > 200
            || r.targets
                .iter()
                .map(|t| t.id)
                .collect::<BTreeSet<_>>()
                .len()
                != r.targets.len()
        {
            return Err(invalid("请选择1至200道不同题目"));
        }
        let mut db = self.connection()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        for t in &r.targets {
            let q = question_record(&tx, t.id)?;
            check_question(&q, &t.source_key, t.expected_revision)?;
            if r.scope != "整题"
                && !crate::practice_matching::original_scopes(&q).contains(&r.scope)
            {
                return Err(invalid("分问范围已改变或无法确认，请按整题归位"));
            }
            change(
                &tx,
                binding(&tx, "question", &t.source_key)?,
                t.expected_binding_revision,
                &r.scope,
                &r.node_ids,
                r.reset,
            )?;
            project(&tx, t.id, &q)?;
            crate::projection::refresh_search_text(&tx, Some(t.id))?;
        }
        bump_workspace_revision(&tx)?;
        bump_catalog_revision(&tx)?;
        tx.commit()?;
        Ok(json!({"ok":true,"count":r.targets.len()}))
    }
    pub fn curriculum_bind_lesson(&self, r: &LessonRequest) -> Result<Value, CoreError> {
        let mut db = self.connection()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let q = question_record(&tx, r.question_id)?;
        check_question(&q, &r.source_key, r.expected_revision)?;
        if lesson_key(&q) != r.lesson_key {
            return Err(invalid("来源课时已改变，请重新读取"));
        }
        change(
            &tx,
            binding(&tx, "lesson", &r.lesson_key)?,
            r.expected_binding_revision,
            "整题",
            &r.node_ids,
            r.reset,
        )?;
        let mut query = tx.prepare("SELECT id,payload FROM questions")?;
        let mut count = 0;
        for row in query.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))? {
            let (id, p) = row?;
            let q = crate::workspace::decode_question(id, &p)?;
            if lesson_key(&q) == r.lesson_key {
                project(&tx, id, &q)?;
                crate::projection::refresh_search_text(&tx, Some(id))?;
                count += 1;
            }
        }
        drop(query);
        bump_workspace_revision(&tx)?;
        bump_catalog_revision(&tx)?;
        tx.commit()?;
        Ok(json!({"ok":true,"count":count}))
    }
    /// Deliberate browsing action: same textbook range is not a similarity claim.
    pub fn curriculum_browse(&self, id: i64, limit: i64) -> Result<Value, CoreError> {
        let db = self.connection()?;
        question_record(&db, id)?;
        let mut query=db.prepare("SELECT DISTINCT b.question_id FROM question_curriculum a JOIN question_curriculum b ON a.node_id=b.node_id WHERE a.question_id=? AND b.question_id<>? ORDER BY b.question_id LIMIT ?")?;
        let ids = query
            .query_map(params![id, id, limit.clamp(1, 50)], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<i64>>>()?;
        let mut cards = crate::projection::question_cards_map(&db, &ids)?;
        Ok(
            json!({"items":ids.iter().filter_map(|i|cards.remove(i)).collect::<Vec<_>>(),"message":"同教材内容浏览，仅表示学习范围相同，不表示同类题。"}),
        )
    }
}
