use regex::Regex;
use rusqlite::{Connection, OptionalExtension, params, params_from_iter};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::OnceLock;

use crate::casefold_data::CASEFOLD_MAPPING;
use crate::workspace::{CoreError, decode_question};
mod document;
pub(crate) use document::{bm25, frequencies, idf};

pub(crate) const VERSION: &str = "20";

pub(crate) const PROJECTION_SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS question_curriculum(question_id INTEGER NOT NULL REFERENCES questions(id) ON DELETE CASCADE,node_id TEXT NOT NULL,scope TEXT NOT NULL,origin TEXT NOT NULL,PRIMARY KEY(question_id,node_id,scope));
CREATE INDEX IF NOT EXISTS curriculum_questions ON question_curriculum(node_id,question_id);
CREATE TABLE IF NOT EXISTS question_search_entries(question_id INTEGER NOT NULL REFERENCES questions(id) ON DELETE CASCADE,kind TEXT NOT NULL,ref_id TEXT NOT NULL,weight INTEGER NOT NULL,PRIMARY KEY(question_id,kind,ref_id));
CREATE INDEX IF NOT EXISTS search_entry_lookup ON question_search_entries(kind,ref_id,question_id);
CREATE TABLE IF NOT EXISTS question_search_summary(question_id INTEGER PRIMARY KEY REFERENCES questions(id) ON DELETE CASCADE,summary_text TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS question_geometry(question_id INTEGER PRIMARY KEY REFERENCES questions(id) ON DELETE CASCADE,payload TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS question_features(question_id INTEGER PRIMARY KEY REFERENCES questions(id) ON DELETE CASCADE,payload TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS question_clusters(cluster_id TEXT PRIMARY KEY,domain TEXT NOT NULL,primary_model TEXT NOT NULL,goal TEXT NOT NULL,medoid_qid INTEGER NOT NULL,medoid_scope TEXT NOT NULL,member_count INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS cluster_members(question_id INTEGER NOT NULL REFERENCES questions(id) ON DELETE CASCADE,scope TEXT NOT NULL,cluster_id TEXT NOT NULL REFERENCES question_clusters(cluster_id) ON DELETE CASCADE,is_medoid INTEGER NOT NULL,cohesion REAL NOT NULL,PRIMARY KEY(question_id,scope));
CREATE INDEX IF NOT EXISTS cluster_member_lookup ON cluster_members(cluster_id,question_id);
CREATE TABLE IF NOT EXISTS cluster_quotient_edges(src_cluster TEXT NOT NULL,dst_cluster TEXT NOT NULL,tier TEXT NOT NULL,directed INTEGER NOT NULL DEFAULT 0,support_count INTEGER NOT NULL,conflict_count INTEGER NOT NULL DEFAULT 0,PRIMARY KEY(src_cluster,dst_cluster,tier,directed));
CREATE TABLE IF NOT EXISTS question_formula_roles(question_id INTEGER NOT NULL REFERENCES questions(id) ON DELETE CASCADE,position INTEGER NOT NULL,role TEXT NOT NULL,PRIMARY KEY(question_id,position));
CREATE TABLE IF NOT EXISTS practice_materials (question_id INTEGER PRIMARY KEY REFERENCES questions(id) ON DELETE CASCADE);
CREATE TABLE IF NOT EXISTS taxonomy_labels (
    facet TEXT NOT NULL, label TEXT NOT NULL, term_id TEXT NOT NULL, topic_id TEXT,
    PRIMARY KEY(facet,label)
);
CREATE TABLE IF NOT EXISTS question_tags (
    question_id INTEGER NOT NULL REFERENCES questions(id) ON DELETE CASCADE,
    term_id TEXT NOT NULL, inherited INTEGER NOT NULL, PRIMARY KEY(question_id,term_id,inherited)
);
CREATE INDEX IF NOT EXISTS tag_postings ON question_tags(term_id,inherited,question_id);
CREATE TABLE IF NOT EXISTS question_documents (
    question_id INTEGER PRIMARY KEY REFERENCES questions(id) ON DELETE CASCADE,
    token_count INTEGER NOT NULL, reprint TEXT
);
CREATE INDEX IF NOT EXISTS question_reprints ON question_documents(reprint);
CREATE TABLE IF NOT EXISTS question_postings (
    question_id INTEGER NOT NULL REFERENCES questions(id) ON DELETE CASCADE,
    term TEXT NOT NULL, tf INTEGER NOT NULL, PRIMARY KEY(question_id,term)
);
CREATE INDEX IF NOT EXISTS term_postings ON question_postings(term,question_id,tf);
CREATE TABLE IF NOT EXISTS question_formulas (
    question_id INTEGER NOT NULL REFERENCES questions(id) ON DELETE CASCADE,
    position INTEGER NOT NULL, skeleton TEXT NOT NULL, fingerprint TEXT NOT NULL,
    PRIMARY KEY(question_id,position)
);
CREATE INDEX IF NOT EXISTS formula_shapes ON question_formulas(skeleton,question_id);
CREATE INDEX IF NOT EXISTS formula_reprints ON question_formulas(fingerprint,question_id);
CREATE TABLE IF NOT EXISTS question_index (
    question_id INTEGER PRIMARY KEY REFERENCES questions(id) ON DELETE CASCADE,
    category TEXT NOT NULL,
    chapter TEXT NOT NULL,
    lesson TEXT NOT NULL,
    section TEXT NOT NULL,
    question_type TEXT NOT NULL,
    difficulty INTEGER,
    source_order INTEGER NOT NULL,
    search_text TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS question_knowledge (
    question_id INTEGER NOT NULL REFERENCES questions(id) ON DELETE CASCADE,
    value TEXT NOT NULL,
    PRIMARY KEY(question_id, value)
);
CREATE TABLE IF NOT EXISTS question_methods (
    question_id INTEGER NOT NULL REFERENCES questions(id) ON DELETE CASCADE,
    value TEXT NOT NULL,
    PRIMARY KEY(question_id, value)
);
CREATE TABLE IF NOT EXISTS workspace_meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS projection_state (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS question_catalog (
    question_id INTEGER PRIMARY KEY REFERENCES questions(id) ON DELETE CASCADE,
    payload TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS question_category ON question_index(category, chapter, lesson);
CREATE INDEX IF NOT EXISTS question_kind ON question_index(question_type, difficulty);
CREATE INDEX IF NOT EXISTS knowledge_lookup ON question_knowledge(value, question_id);
CREATE INDEX IF NOT EXISTS method_lookup ON question_methods(value, question_id);
CREATE INDEX IF NOT EXISTS snapshot_basket ON snapshots(basket_id);
CREATE INDEX IF NOT EXISTS mistake_question ON mistakes(question_id);
CREATE TRIGGER IF NOT EXISTS mig_guard_questions_ins AFTER INSERT ON questions
WHEN instr(NEW.payload, '"title"') > 0
BEGIN
    DELETE FROM projection_state WHERE key='schema_migration_version';
END;
CREATE TRIGGER IF NOT EXISTS mig_guard_questions_upd AFTER UPDATE OF payload ON questions
WHEN instr(NEW.payload, '"title"') > 0
BEGIN
    DELETE FROM projection_state WHERE key='schema_migration_version';
END;
CREATE TRIGGER IF NOT EXISTS mig_guard_snapshots_ins AFTER INSERT ON snapshots
WHEN instr(NEW.payload, '"title"') > 0 AND instr(NEW.payload, '"question') > 0
BEGIN
    DELETE FROM projection_state WHERE key='schema_migration_version';
END;
CREATE TRIGGER IF NOT EXISTS mig_guard_snapshots_upd AFTER UPDATE OF payload ON snapshots
WHEN instr(NEW.payload, '"title"') > 0 AND instr(NEW.payload, '"question') > 0
BEGIN
    DELETE FROM projection_state WHERE key='schema_migration_version';
END;
CREATE TRIGGER IF NOT EXISTS mig_guard_baskets_ins AFTER INSERT ON baskets
WHEN instr(NEW.payload, '"title"') > 0 AND instr(NEW.payload, '"question') > 0
BEGIN
    DELETE FROM projection_state WHERE key='schema_migration_version';
END;
CREATE TRIGGER IF NOT EXISTS mig_guard_baskets_upd AFTER UPDATE OF payload ON baskets
WHEN instr(NEW.payload, '"title"') > 0 AND instr(NEW.payload, '"question') > 0
BEGIN
    DELETE FROM projection_state WHERE key='schema_migration_version';
END;
CREATE TRIGGER IF NOT EXISTS mig_guard_mistakes_ins AFTER INSERT ON mistakes
WHEN instr(NEW.payload, '"title"') > 0 AND instr(NEW.payload, '"question') > 0
BEGIN
    DELETE FROM projection_state WHERE key='schema_migration_version';
END;
CREATE TRIGGER IF NOT EXISTS mig_guard_mistakes_upd AFTER UPDATE OF payload ON mistakes
WHEN instr(NEW.payload, '"title"') > 0 AND instr(NEW.payload, '"question') > 0
BEGIN
    DELETE FROM projection_state WHERE key='schema_migration_version';
END;
CREATE TRIGGER IF NOT EXISTS mig_guard_jobs_ins AFTER INSERT ON jobs
WHEN instr(NEW.payload, '"title"') > 0 AND instr(NEW.payload, '"question') > 0
BEGIN
    DELETE FROM projection_state WHERE key='schema_migration_version';
END;
CREATE TRIGGER IF NOT EXISTS mig_guard_jobs_upd AFTER UPDATE OF payload ON jobs
WHEN instr(NEW.payload, '"title"') > 0 AND instr(NEW.payload, '"question') > 0
BEGIN
    DELETE FROM projection_state WHERE key='schema_migration_version';
END;
CREATE TRIGGER IF NOT EXISTS mig_guard_settings_ins AFTER INSERT ON settings
WHEN instr(NEW.payload, '"title"') > 0 AND instr(NEW.payload, '"question') > 0
BEGIN
    DELETE FROM projection_state WHERE key='schema_migration_version';
END;
CREATE TRIGGER IF NOT EXISTS mig_guard_settings_upd AFTER UPDATE OF payload ON settings
WHEN instr(NEW.payload, '"title"') > 0 AND instr(NEW.payload, '"question') > 0
BEGIN
    DELETE FROM projection_state WHERE key='schema_migration_version';
END;
CREATE TRIGGER IF NOT EXISTS mig_guard_datasets_ins AFTER INSERT ON datasets
WHEN instr(NEW.payload, '"title"') > 0 AND instr(NEW.payload, '"question') > 0
BEGIN
    DELETE FROM projection_state WHERE key='schema_migration_version';
END;
CREATE TRIGGER IF NOT EXISTS mig_guard_datasets_upd AFTER UPDATE OF payload ON datasets
WHEN instr(NEW.payload, '"title"') > 0 AND instr(NEW.payload, '"question') > 0
BEGIN
    DELETE FROM projection_state WHERE key='schema_migration_version';
END;
"#;

pub(crate) const DROP_REBUILDABLE_OBJECTS_SQL: &str = r#"
DROP TRIGGER IF EXISTS mig_guard_questions_ins;
DROP TRIGGER IF EXISTS mig_guard_questions_upd;
DROP TRIGGER IF EXISTS mig_guard_snapshots_ins;
DROP TRIGGER IF EXISTS mig_guard_snapshots_upd;
DROP TRIGGER IF EXISTS mig_guard_baskets_ins;
DROP TRIGGER IF EXISTS mig_guard_baskets_upd;
DROP TRIGGER IF EXISTS mig_guard_mistakes_ins;
DROP TRIGGER IF EXISTS mig_guard_mistakes_upd;
DROP TRIGGER IF EXISTS mig_guard_jobs_ins;
DROP TRIGGER IF EXISTS mig_guard_jobs_upd;
DROP TRIGGER IF EXISTS mig_guard_settings_ins;
DROP TRIGGER IF EXISTS mig_guard_settings_upd;
DROP TRIGGER IF EXISTS mig_guard_datasets_ins;
DROP TRIGGER IF EXISTS mig_guard_datasets_upd;
DROP TABLE IF EXISTS projection_state;
DROP TABLE IF EXISTS practice_materials;
DROP TABLE IF EXISTS taxonomy_labels;
DROP TABLE IF EXISTS question_tags;
DROP TABLE IF EXISTS question_curriculum;
DROP TABLE IF EXISTS question_search_entries;
DROP TABLE IF EXISTS question_search_summary;
DROP TABLE IF EXISTS question_geometry;
DROP TABLE IF EXISTS question_features;
DROP TABLE IF EXISTS cluster_quotient_edges;
DROP TABLE IF EXISTS cluster_members;
DROP TABLE IF EXISTS question_clusters;
DROP TABLE IF EXISTS question_formula_roles;
DROP TABLE IF EXISTS question_documents;
DROP TABLE IF EXISTS question_postings;
DROP TABLE IF EXISTS question_formulas;
DROP TABLE IF EXISTS job_index;
DROP TABLE IF EXISTS question_knowledge;
DROP TABLE IF EXISTS question_methods;
DROP TABLE IF EXISTS question_index;
DROP TABLE IF EXISTS question_catalog;
DROP TABLE IF EXISTS workspace_meta;
DROP INDEX IF EXISTS snapshot_basket;
DROP INDEX IF EXISTS mistake_question;
"#;

const QUESTION_TYPES: [&str; 5] = ["选择题", "填空题", "解答题", "综合题", "待判断"];

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct QuestionFilter {
    pub q: String,
    pub group: String,
    pub chapter: String,
    pub lesson: String,
    pub curriculum_node: String,
    pub curriculum_unassigned: bool,
    pub knowledge: String,
    pub method: String,
    pub difficulty: Option<i64>,
    pub question_type: String,
    pub page: i64,
    pub page_size: i64,
}

impl Default for QuestionFilter {
    fn default() -> Self {
        Self {
            q: String::new(),
            group: String::new(),
            chapter: String::new(),
            lesson: String::new(),
            curriculum_node: String::new(),
            curriculum_unassigned: false,
            knowledge: String::new(),
            method: String::new(),
            difficulty: None,
            question_type: String::new(),
            page: 1,
            page_size: 16,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct QuestionPage {
    pub items: Vec<Value>,
    pub total: i64,
    pub page: i64,
    pub page_size: i64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub suggestions: Vec<crate::search::SearchSuggestion>,
}

fn text_field<'record>(record: &'record Value, field: &str) -> &'record str {
    record.get(field).and_then(Value::as_str).unwrap_or("")
}

pub(crate) fn casefold(source: &str) -> String {
    let mut folded = String::with_capacity(source.len());
    for character in source.chars() {
        match CASEFOLD_MAPPING
            .binary_search_by_key(&(character as u32), |(codepoint, _)| *codepoint)
        {
            Ok(index) => folded.push_str(CASEFOLD_MAPPING[index].1),
            Err(_) => folded.push(character),
        }
    }
    folded
}

fn python_whitespace(character: char) -> bool {
    character.is_whitespace() || matches!(character, '\u{001c}'..='\u{001f}')
}

pub(crate) fn derived_question_type(record: &Value) -> String {
    static TAG_PATTERN: OnceLock<Regex> = OnceLock::new();
    let tag_pattern = TAG_PATTERN.get_or_init(|| {
        Regex::new(r"【题型[\s\x1c-\x1f]*[：:][\s\x1c-\x1f]*(选择题|填空题|解答题|综合题|待判断)[\s\x1c-\x1f]*】").unwrap()
    });
    let notes = text_field(record, "notes");
    let tags: Vec<_> = tag_pattern.captures_iter(notes).collect();
    let explicit = ["question_type", "type"].into_iter().find_map(|field| {
        let value = text_field(record, field);
        QUESTION_TYPES.contains(&value).then_some(value)
    });
    let automatic = notes
        .trim_start_matches(python_whitespace)
        .starts_with("【网页模型分类】")
        && tags.len() == 1;
    if !tags.is_empty() && !(automatic && explicit.is_some()) {
        return tags.last().unwrap()[1].to_owned();
    }
    if let Some(value) = explicit {
        return value.to_owned();
    }
    "待判断".to_owned()
}

pub(crate) fn project_question(
    connection: &Connection,
    identity: i64,
    record: &Value,
) -> Result<(), CoreError> {
    project_question_tracking_catalog(connection, identity, record)?;
    Ok(())
}

/// Strip heavy editor/provenance blobs from a question record for card lists.
pub(crate) fn strip_to_card_record(record: &mut Value) {
    if let Some(object) = record.as_object_mut() {
        for field in [
            "source_pages",
            "package_baseline",
            "source_original_html",
            "ocr_text",
            "latex",
        ] {
            object.remove(field);
        }
    }
}

pub(crate) fn project_question_tracking_catalog(
    connection: &Connection,
    identity: i64,
    record: &Value,
) -> Result<bool, CoreError> {
    project_edit(connection,identity,record,None)
}

pub(crate) fn project_edit(connection:&Connection,identity:i64,record:&Value,previous:Option<&Value>)->Result<bool,CoreError>{
    project_edit_internal(connection, identity, record, previous, true)
}

fn project_edit_internal(
    connection: &Connection,
    identity: i64,
    record: &Value,
    previous: Option<&Value>,
    update_search: bool,
) -> Result<bool, CoreError> {
    if crate::curriculum::exists(connection,"retrieval_profiles")? { crate::retrieval::refresh_question(connection,record)?; }
    let mut catalog = crate::course_catalog::navigation_record(record);
    catalog["id"] = identity.into();
    let encoded_catalog = serde_json::to_string(&catalog)?;
    let existing_catalog: Option<String> = connection
        .query_row(
            "SELECT payload FROM question_catalog WHERE question_id=?",
            [identity],
            |row| row.get(0),
        )
        .optional()?;
    let catalog_changed = existing_catalog.as_deref() != Some(encoded_catalog.as_str());
    if catalog_changed {
        connection.prepare_cached("INSERT INTO question_catalog(question_id,payload) VALUES (?,?) ON CONFLICT(question_id) DO UPDATE SET payload=excluded.payload")?.execute(
            params![identity, encoded_catalog],
        )?;
    }
    connection.prepare_cached("INSERT INTO question_index(question_id,category,chapter,lesson,section,question_type,difficulty,source_order,search_text) \
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,'') \
         ON CONFLICT(question_id) DO UPDATE SET category=excluded.category,chapter=excluded.chapter,\
         lesson=excluded.lesson,section=excluded.section,question_type=excluded.question_type,\
         difficulty=excluded.difficulty,source_order=excluded.source_order")?.execute(
        params![
            identity,
            text_field(record, "group"),
            text_field(record, "chapter"),
            text_field(record, "lesson"),
            text_field(record, "section"),
            derived_question_type(record),
            record.get("difficulty").and_then(Value::as_i64),
            identity,
        ],
    )?;
    for (field, table) in [
        ("knowledge", "question_knowledge"),
        ("methods", "question_methods"),
    ] {
        connection.prepare_cached(&format!("DELETE FROM {table} WHERE question_id=?"))?.execute(
            [identity],
        )?;
        if let Some(values) = record.get(field).and_then(Value::as_array) {
            for value in values.iter().filter_map(Value::as_str) {
                connection.prepare_cached(&format!("INSERT OR IGNORE INTO {table}(question_id,value) VALUES (?,?)"))?.execute(
                    params![identity, value],
                )?;
            }
        }
    }
    refresh_tags(connection, Some(identity))?;
    // Exact equality of every other field is stronger than comparing a body hash.
    let unchanged=previous.and_then(Value::as_object).zip(record.as_object()).is_some_and(|(old,new)|{
        old.keys().chain(new.keys()).all(|k|matches!(k.as_str(),"id"|"revision"|"updated_at"|"reviewed"|"answer_reviewed"|"notes"|"difficulty") || old.get(k)==new.get(k))
    });
    if !unchanged || !connection.prepare_cached("SELECT EXISTS(SELECT 1 FROM question_documents JOIN question_geometry USING(question_id) JOIN question_features USING(question_id) WHERE question_id=?)")?.query_row([identity],|r|r.get::<_,bool>(0))? {
        document::project(connection, identity, record)?;
    }
    crate::curriculum::project(connection, identity, record)?;
    if update_search {
        refresh_search_text(connection, Some(identity))?;
    }
    Ok(catalog_changed)
}

/// Extract ordered unique Retrieval V2 model Chinese labels from a stored profile JSON.
/// Concrete models come first (primary then secondary); `composite_unassigned` is only
/// emitted when no concrete model exists on the question.
pub(crate) fn preview_models_from_profile_json(raw: &str) -> Vec<String> {
    let Ok(stored) = serde_json::from_str::<Value>(raw) else {
        return Vec::new();
    };
    let state = stored["state"].as_str().unwrap_or("");
    let profile = &stored["profile"];
    let status = profile["status"].as_str().unwrap_or("");
    if state != "usable" || status != "usable" {
        return Vec::new();
    }
    let Some(parts) = profile["parts"].as_array() else {
        return Vec::new();
    };
    let mut concrete_ids: Vec<&str> = Vec::new();
    let mut has_unassigned = false;
    for part in parts {
        if let Some(mid) = part["model_id"].as_str() {
            if mid == "composite_unassigned" {
                has_unassigned = true;
            } else if !concrete_ids.contains(&mid) {
                concrete_ids.push(mid);
            }
        }
    }
    for part in parts {
        if let Some(secs) = part["secondary_models"].as_array() {
            for sec in secs.iter().filter_map(Value::as_str) {
                if sec != "composite_unassigned" && !concrete_ids.contains(&sec) {
                    concrete_ids.push(sec);
                }
            }
        }
    }
    let mut out = Vec::new();
    for id in concrete_ids {
        if let Some(m) = crate::retrieval::models::get(id) {
            if !out.contains(&m.label_zh) {
                out.push(m.label_zh.clone());
            }
        }
    }
    if out.is_empty() && has_unassigned {
        if let Some(m) = crate::retrieval::models::get("composite_unassigned") {
            out.push(m.label_zh.clone());
        }
    }
    out
}

pub(crate) fn preview_models_for_source_key(
    db: &Connection,
    source_key: &str,
) -> Result<Vec<String>, CoreError> {
    if source_key.is_empty() || !crate::curriculum::exists(db, "retrieval_profiles")? {
        return Ok(Vec::new());
    }
    let raw: Option<String> = db
        .prepare_cached("SELECT payload FROM retrieval_profiles WHERE id=?")?
        .query_row([source_key], |r| r.get(0))
        .optional()?;
    Ok(raw
        .as_deref()
        .map(preview_models_from_profile_json)
        .unwrap_or_default())
}

pub(crate) fn preview_models_for_source_keys(
    db: &Connection,
    source_keys: &[String],
) -> Result<std::collections::HashMap<String, Vec<String>>, CoreError> {
    let mut map = std::collections::HashMap::new();
    if source_keys.is_empty() || !crate::curriculum::exists(db, "retrieval_profiles")? {
        return Ok(map);
    }
    let mut unique = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for sk in source_keys {
        if !sk.is_empty() && seen.insert(sk.as_str()) {
            unique.push(sk.as_str());
        }
    }
    for chunk in unique.chunks(500) {
        let placeholders = vec!["?"; chunk.len()].join(",");
        let mut stmt = db.prepare(&format!(
            "SELECT id, payload FROM retrieval_profiles WHERE id IN ({placeholders})"
        ))?;
        let mut rows = stmt.query(params_from_iter(chunk.iter().copied()))?;
        while let Some(row) = rows.next()? {
            let sk: String = row.get(0)?;
            let payload: String = row.get(1)?;
            let models = preview_models_from_profile_json(&payload);
            if !models.is_empty() {
                map.insert(sk, models);
            }
        }
    }
    Ok(map)
}

/// Rebuild `question_index.search_text`, `question_search_entries`, and `question_search_summary`
/// for one question or all questions.
/// Top search matches question ID (handled at query time), structured curriculum nodes & Retrieval V2
/// controlled models (with curated aliases, bounded in-phrase abbreviation, and 1-char typo fallback),
/// plus low-priority exact substring matching on V2 `solution_summary`.
pub(crate) fn refresh_search_text(db: &Connection, id: Option<i64>) -> Result<(), CoreError> {
    use std::collections::{HashMap, HashSet};

    struct CurrInfo {
        kind: String,
        code: Option<String>,
        title: String,
        parent_id: Option<String>,
    }
    let mut curr_by_id: HashMap<String, CurrInfo> = HashMap::new();
    if crate::curriculum::exists(db, "curriculum_nodes")? {
        let mut stmt = db.prepare_cached("SELECT id, payload FROM curriculum_nodes")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        for row in rows {
            let (nid, payload) = row?;
            if let Ok(v) = serde_json::from_str::<Value>(&payload) {
                curr_by_id.insert(
                    nid,
                    CurrInfo {
                        kind: v["kind"].as_str().unwrap_or("").to_owned(),
                        code: v["code"].as_str().map(str::to_owned),
                        title: v["title"].as_str().unwrap_or("").to_owned(),
                        parent_id: v["parent_id"].as_str().map(str::to_owned),
                    },
                );
            }
        }
    }

    let has_profiles = crate::curriculum::exists(db, "retrieval_profiles")?;
    let has_entries = crate::curriculum::exists(db, "question_search_entries")?;
    let has_summary = crate::curriculum::exists(db, "question_search_summary")?;

    let mut targets: Vec<(i64, String)> = Vec::new();
    if let Some(qid) = id {
        if has_entries {
            db.prepare_cached("DELETE FROM question_search_entries WHERE question_id=?")?
                .execute([qid])?;
        }
        if has_summary {
            db.prepare_cached("DELETE FROM question_search_summary WHERE question_id=?")?
                .execute([qid])?;
        }
        let row: Option<String> = db
            .prepare_cached("SELECT source_key FROM questions WHERE id=?")?
            .query_row([qid], |r| r.get(0))
            .optional()?;
        if let Some(sk) = row {
            targets.push((qid, sk));
        }
    } else {
        if has_entries {
            db.execute("DELETE FROM question_search_entries", [])?;
        }
        if has_summary {
            db.execute("DELETE FROM question_search_summary", [])?;
        }
        let mut stmt = db.prepare("SELECT id, source_key FROM questions ORDER BY id")?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            targets.push((row.get(0)?, row.get(1)?));
        }
    }

    let mut curr_stmt =
        db.prepare_cached("SELECT node_id FROM question_curriculum WHERE question_id=?")?;
    let mut upd_stmt =
        db.prepare_cached("UPDATE question_index SET search_text=? WHERE question_id=?")?;

    for (qid, sk) in targets {
        let mut seen: HashSet<String> = HashSet::new();
        let mut tokens: Vec<String> = Vec::new();
        let mut push_tok = |s: &str| {
            let trimmed = s.trim();
            if !trimmed.is_empty() && seen.insert(trimmed.to_owned()) {
                tokens.push(trimmed.to_owned());
            }
        };
        let mut entry_weights: HashMap<(&'static str, String), i64> = HashMap::new();
        let mut push_entry = |kind: &'static str, ref_id: &str, weight: i64| {
            if ref_id.is_empty() {
                return;
            }
            entry_weights
                .entry((kind, ref_id.to_owned()))
                .and_modify(|w| *w = (*w).max(weight))
                .or_insert(weight);
        };
        let mut summaries: Vec<String> = Vec::new();

        // 1. Curriculum node titles/codes (from question_curriculum + retrieval_profiles)
        let mut curr_ids: Vec<String> = curr_stmt
            .query_map([qid], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<_>>()?;

        // 2. Retrieval V3 profile: controlled model Chinese labels + curated aliases + profile curriculum_nodes + solution_summary
        if has_profiles && !sk.is_empty() {
            let profile_raw: Option<String> = db
                .prepare_cached("SELECT payload FROM retrieval_profiles WHERE id=?")?
                .query_row([sk.as_str()], |r| r.get(0))
                .optional()?;
            if let Some(raw) = profile_raw {
                if let Ok(stored) = serde_json::from_str::<Value>(&raw) {
                    let state = stored["state"].as_str().unwrap_or("");
                    let profile = &stored["profile"];
                    let status = profile["status"].as_str().unwrap_or("");
                    if state == "usable" && status == "usable" {
                        if let Some(cnodes) = profile["curriculum_nodes"].as_array() {
                            for n in cnodes.iter().filter_map(Value::as_str) {
                                curr_ids.push(n.to_owned());
                            }
                        }
                        if let Some(parts) = profile["parts"].as_array() {
                            for part in parts {
                                let mut push_model = |mid: &str, weight: i64| {
                                    if mid == "composite_unassigned" {
                                        return;
                                    }
                                    if let Some(m) = crate::retrieval::models::get(mid) {
                                        push_tok(&m.label_zh);
                                        for alias in &m.aliases {
                                            push_tok(alias);
                                        }
                                        for &alias in crate::search::model_aliases(&m.id) {
                                            push_tok(alias);
                                        }
                                        push_entry("model", &m.id, weight);
                                    }
                                };
                                if let Some(mid) = part["model_id"].as_str() {
                                    push_model(mid, 2);
                                }
                                if let Some(secs) = part["secondary_models"].as_array() {
                                    for sec in secs.iter().filter_map(Value::as_str) {
                                        push_model(sec, 1);
                                    }
                                }
                                if let Some(pnodes) = part["part_curriculum_nodes"].as_array() {
                                    for n in pnodes.iter().filter_map(Value::as_str) {
                                        curr_ids.push(n.to_owned());
                                    }
                                }
                                if let Some(sum) = part["solution_summary"].as_str() {
                                    let trimmed = sum.trim();
                                    if !trimmed.is_empty() {
                                        summaries.push(trimmed.to_owned());
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        let mut visited_nodes: HashMap<String, i64> = HashMap::new();
        for start_id in curr_ids {
            let mut cur = Some((start_id.as_str(), 2i64));
            while let Some((nid, weight)) = cur {
                if visited_nodes.get(nid).is_some_and(|&prev| prev >= weight) {
                    break;
                }
                visited_nodes.insert(nid.to_owned(), weight);
                let Some(info) = curr_by_id.get(nid) else {
                    break;
                };
                if matches!(info.kind.as_str(), "edition" | "volume") {
                    break;
                }
                if let Some(code) = info.code.as_deref() {
                    push_tok(code);
                }
                push_tok(&info.title);
                for alias in crate::search::curriculum_aliases(&info.title) {
                    push_tok(&alias);
                }
                let entry_weight = if info.kind == "chapter" { 1 } else { weight };
                push_entry("curriculum", nid, entry_weight);
                cur = info.parent_id.as_deref().map(|p| (p, 1));
            }
        }

        if has_entries {
            let mut ins_entry = db.prepare_cached(
                "INSERT INTO question_search_entries(question_id,kind,ref_id,weight) VALUES (?1,?2,?3,?4) \
                 ON CONFLICT(question_id,kind,ref_id) DO UPDATE SET weight=MAX(weight,excluded.weight)",
            )?;
            for ((kind, ref_id), weight) in entry_weights {
                ins_entry.execute(params![qid, kind, ref_id, weight])?;
            }
        }
        if has_summary && !summaries.is_empty() {
            let summary_folded = casefold(&summaries.join(" "));
            db.prepare_cached(
                "INSERT INTO question_search_summary(question_id,summary_text) VALUES (?1,?2) \
                 ON CONFLICT(question_id) DO UPDATE SET summary_text=excluded.summary_text",
            )?
            .execute(params![qid, summary_folded])?;
        }

        let search = casefold(&tokens.join(" "));
        upd_stmt.execute(params![search, qid])?;
    }
    Ok(())
}

/// Use the raw annotation projections, so extending the vocabulary also resolves
/// existing questions. The single-question path uses the leading question_id key.
pub(crate) fn refresh_tags(db: &Connection, id: Option<i64>) -> Result<(), CoreError> {
    let filter = if id.is_some() { " WHERE question_id=?1" } else { "" };
    let args = || params_from_iter(id);
    db.prepare_cached(&format!("DELETE FROM question_tags{filter}"))?.execute(args())?;
    for (table, facet, column, inherited) in [
        ("question_knowledge", "knowledge", "term_id", 0),
        ("question_knowledge", "knowledge", "topic_id", 1),
        ("question_methods", "methods", "term_id", 0),
    ] {
        let sql = format!("INSERT OR IGNORE INTO question_tags
            SELECT question_id,l.{column},{inherited} FROM {table} t
            JOIN taxonomy_labels l ON l.facet='{facet}' AND l.label=trim(t.value) AND l.{column} IS NOT NULL{filter}");
        db.prepare_cached(&sql)?.execute(args())?;
    }
    Ok(())
}

pub(crate) fn rebuild(connection: &Connection) -> Result<(), CoreError> {
    crate::taxonomy::rebuild(connection)?;
    connection.execute_batch(
        "DELETE FROM question_index; DELETE FROM question_knowledge; DELETE FROM question_methods; DELETE FROM question_catalog;
         DELETE FROM question_curriculum; DELETE FROM question_search_entries; DELETE FROM question_search_summary; DELETE FROM question_geometry; DELETE FROM question_features; DELETE FROM cluster_quotient_edges; DELETE FROM cluster_members; DELETE FROM question_clusters; DELETE FROM question_formula_roles; DELETE FROM practice_materials; DELETE FROM question_documents; DELETE FROM question_postings; DELETE FROM question_formulas; DELETE FROM question_tags;",
    )?;
    let mut statement = connection.prepare("SELECT id,payload FROM questions ORDER BY id")?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let identity = row.get(0)?;
        let record = decode_question(identity, &row.get::<_, String>(1)?)?;
        project_edit_internal(connection, identity, &record, None, false)?;
    }
    drop(rows);
    drop(statement);
    refresh_search_text(connection, None)?;
    crate::retrieval::clusters::rebuild(connection)?;
    connection.execute(
        "INSERT INTO workspace_meta(key,value) VALUES ('projection_version',?) \
         ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        [VERSION],
    )?;
    Ok(())
}

pub(crate) fn list(
    connection: &Connection,
    filter: &QuestionFilter,
) -> Result<QuestionPage, CoreError> {
    list_internal(connection, filter, false)
}

pub(crate) fn list_cards(
    connection: &Connection,
    filter: &QuestionFilter,
) -> Result<QuestionPage, CoreError> {
    list_internal(connection, filter, true)
}

pub(crate) fn question_cards_map(
    connection: &Connection,
    ids: &[i64],
) -> Result<std::collections::HashMap<i64, Value>, CoreError> {
    let mut result = std::collections::HashMap::new();
    let mut unique = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for &id in ids {
        if seen.insert(id) {
            unique.push(id);
        }
    }
    for chunk in unique.chunks(500) {
        let placeholders = vec!["?"; chunk.len()].join(",");
        let mut statement = connection.prepare(&format!(
            "SELECT id,source_key,payload FROM questions WHERE id IN ({placeholders})"
        ))?;
        let mut rows = statement.query(params_from_iter(chunk.iter().copied()))?;
        let mut batch = Vec::new();
        let mut source_keys = Vec::new();
        while let Some(row) = rows.next()? {
            let id: i64 = row.get(0)?;
            let sk: String = row.get(1)?;
            let payload: String = row.get(2)?;
            source_keys.push(sk.clone());
            batch.push((id, sk, payload));
        }
        drop(rows);
        drop(statement);
        let models_map = preview_models_for_source_keys(connection, &source_keys)?;
        for (id, sk, payload) in batch {
            let mut record = decode_question(id, &payload)?;
            record["preview_question_type"] = derived_question_type(&record).into();
            record["preview_models"] = serde_json::json!(models_map.get(&sk).cloned().unwrap_or_default());
            strip_to_card_record(&mut record);
            result.insert(id, record);
        }
    }
    Ok(result)
}

fn list_internal(
    connection: &Connection,
    filter: &QuestionFilter,
    cards_only: bool,
) -> Result<QuestionPage, CoreError> {
    let page = filter.page.max(1);
    let page_size = filter.page_size.clamp(1, 100);
    let mut clauses = Vec::new();
    let mut arguments: Vec<rusqlite::types::Value> = Vec::new();
    if !filter.curriculum_node.is_empty() {
        clauses.push("EXISTS(SELECT 1 FROM question_curriculum qc WHERE qc.question_id=p.question_id AND qc.node_id IN (WITH RECURSIVE tree(id) AS (SELECT ? UNION ALL SELECT n.id FROM curriculum_nodes n JOIN tree t ON json_extract(n.payload,'$.parent_id')=t.id) SELECT id FROM tree))".into());
        arguments.push(filter.curriculum_node.clone().into());
    }
    if filter.curriculum_unassigned {
        clauses.push("NOT EXISTS(SELECT 1 FROM question_curriculum qc WHERE qc.question_id=p.question_id AND qc.origin <> 'chapter_range')".into());
    }
    for (column, value) in [
        ("category", &filter.group),
        ("chapter", &filter.chapter),
        ("lesson", &filter.lesson),
        ("question_type", &filter.question_type),
    ] {
        if !value.is_empty() {
            clauses.push(format!("p.{column}=?"));
            arguments.push(value.clone().into());
        }
    }
    if let Some(value) = filter.difficulty {
        clauses.push("p.difficulty=?".into());
        arguments.push(value.into());
    }
    for (table, value) in [
        ("question_knowledge", &filter.knowledge),
        ("question_methods", &filter.method),
    ] {
        if !value.is_empty() {
            clauses.push(format!(
                "EXISTS (SELECT 1 FROM {table} t WHERE t.question_id=p.question_id AND t.value=?)"
            ));
            arguments.push(value.clone().into());
        }
    }
    static ID_PATTERN: OnceLock<Regex> = OnceLock::new();
    let identity_pattern = ID_PATTERN.get_or_init(|| {
        Regex::new(r"(?i)^(?:no\.?[\s\x1c-\x1f]*|#[\s\x1c-\x1f]*)?([0-9]+)$").unwrap()
    });
    let mut text_terms: Vec<String> = Vec::new();
    if let Some(captures) = identity_pattern.captures(filter.q.trim_matches(python_whitespace)) {
        let digits = captures[1].trim_start_matches('0');
        let parsed = if digits.is_empty() {
            Ok(0)
        } else {
            digits.parse::<i64>()
        };
        match parsed {
            Ok(identity) => {
                clauses.push("p.question_id=?".into());
                arguments.push(identity.into());
            }
            Err(_) => clauses.push("0".into()),
        }
    } else {
        text_terms = casefold(&filter.q)
            .split(python_whitespace)
            .filter(|term| !term.is_empty())
            .map(str::to_owned)
            .collect();
    }

    if !text_terms.is_empty() {
        return list_ranked_text_search(connection, &clauses, &arguments, &text_terms, page, page_size, cards_only);
    }

    let condition = if clauses.is_empty() {
        "1".into()
    } else {
        clauses.join(" AND ")
    };
    let total = connection.query_row(
        &format!("SELECT COUNT(*) FROM question_index p WHERE {condition}"),
        params_from_iter(arguments.iter()),
        |row| row.get(0),
    )?;
    let offset = page.saturating_sub(1).saturating_mul(page_size);
    if offset >= total {
        return Ok(QuestionPage { items: Vec::new(), total, page, page_size, suggestions: Vec::new() });
    }
    arguments.push(page_size.into());
    arguments.push(offset.into());
    let mut statement = connection.prepare(&format!(
        "SELECT q.id,q.source_key,q.payload FROM (SELECT p.question_id FROM question_index p
         WHERE {condition} ORDER BY p.question_id DESC LIMIT ? OFFSET ?) p
         JOIN questions q ON q.id=p.question_id ORDER BY p.question_id DESC"
    ))?;
    let mut rows = statement.query(params_from_iter(arguments.iter()))?;
    let mut raw_items = Vec::new();
    let mut source_keys = Vec::new();
    while let Some(row) = rows.next()? {
        let id: i64 = row.get(0)?;
        let sk: String = row.get(1)?;
        let payload: String = row.get(2)?;
        source_keys.push(sk.clone());
        raw_items.push((id, sk, payload));
    }
    drop(rows);
    drop(statement);
    let models_map = preview_models_for_source_keys(connection, &source_keys)?;
    let mut items = Vec::with_capacity(raw_items.len());
    for (id, sk, payload) in raw_items {
        let mut record = decode_question(id, &payload)?;
        record["preview_question_type"] = derived_question_type(&record).into();
        record["preview_models"] = serde_json::json!(models_map.get(&sk).cloned().unwrap_or_default());
        if cards_only {
            strip_to_card_record(&mut record);
        }
        items.push(record);
    }
    Ok(QuestionPage {
        items,
        total,
        page,
        page_size,
        suggestions: Vec::new(),
    })
}

fn list_ranked_text_search(
    connection: &Connection,
    clauses: &[String],
    arguments: &[rusqlite::types::Value],
    terms: &[String],
    page: i64,
    page_size: i64,
    cards_only: bool,
) -> Result<QuestionPage, CoreError> {
    use std::collections::{BTreeMap, HashMap, HashSet};

    let plan = crate::search::build_search_plan(connection, terms)?;
    let suggestions = plan.suggestions;
    let mut combined: Option<HashMap<i64, i64>> = None;

    for term_res in &plan.terms {
        if term_res.entry_hits.is_empty() && !term_res.summary_hit {
            return Ok(QuestionPage {
                items: Vec::new(),
                total: 0,
                page,
                page_size,
                suggestions,
            });
        }
        let mut term_scores: HashMap<i64, i64> = HashMap::new();
        let mut model_bonus: HashMap<i64, i64> = HashMap::new();
        let mut by_kind: BTreeMap<&'static str, HashMap<String, i64>> = BTreeMap::new();
        for h in &term_res.entry_hits {
            by_kind
                .entry(h.kind)
                .or_default()
                .entry(h.ref_id.clone())
                .and_modify(|s| *s = (*s).max(h.score))
                .or_insert(h.score);
        }
        for (kind, ref_scores) in by_kind {
            let ref_ids: Vec<String> = ref_scores.keys().cloned().collect();
            for chunk in ref_ids.chunks(400) {
                let ph = vec!["?"; chunk.len()].join(",");
                let mut stmt = connection.prepare(&format!(
                    "SELECT question_id, ref_id, weight FROM question_search_entries \
                     WHERE kind=? AND ref_id IN ({ph})"
                ))?;
                let mut params_vec: Vec<rusqlite::types::Value> = Vec::with_capacity(chunk.len() + 1);
                params_vec.push(kind.to_owned().into());
                for id in chunk {
                    params_vec.push(id.clone().into());
                }
                let mut rows = stmt.query(params_from_iter(params_vec.iter()))?;
                while let Some(row) = rows.next()? {
                    let qid: i64 = row.get(0)?;
                    let rid: String = row.get(1)?;
                    let weight: i64 = row.get(2)?;
                    if let Some(&base) = ref_scores.get(&rid) {
                        let score = base * 10 + weight;
                        term_scores
                            .entry(qid)
                            .and_modify(|s| *s = (*s).max(score))
                            .or_insert(score);
                        if kind == "model" {
                            let bonus = weight * 2;
                            model_bonus
                                .entry(qid)
                                .and_modify(|b| *b = (*b).max(bonus))
                                .or_insert(bonus);
                        }
                    }
                }
            }
        }
        for (qid, bonus) in model_bonus {
            if let Some(s) = term_scores.get_mut(&qid) {
                *s += bonus;
            }
        }
        if term_res.summary_hit {
            let mut stmt = connection.prepare_cached(
                "SELECT question_id FROM question_search_summary WHERE instr(summary_text,?)>0",
            )?;
            let mut rows = stmt.query([term_res.raw_term.as_str()])?;
            while let Some(row) = rows.next()? {
                let qid: i64 = row.get(0)?;
                term_scores.entry(qid).or_insert(200);
            }
        }

        match &mut combined {
            None => combined = Some(term_scores),
            Some(acc) => {
                acc.retain(|qid, total_score| {
                    if let Some(&ts) = term_scores.get(qid) {
                        *total_score += ts;
                        true
                    } else {
                        false
                    }
                });
            }
        }
        if combined.as_ref().is_some_and(HashMap::is_empty) {
            return Ok(QuestionPage {
                items: Vec::new(),
                total: 0,
                page,
                page_size,
                suggestions,
            });
        }
    }

    let mut matched = combined.unwrap_or_default();
    if !clauses.is_empty() && !matched.is_empty() {
        let condition = clauses.join(" AND ");
        let mut stmt = connection.prepare(&format!(
            "SELECT p.question_id FROM question_index p WHERE {condition}"
        ))?;
        let mut rows = stmt.query(params_from_iter(arguments.iter()))?;
        let mut allowed: HashSet<i64> = HashSet::new();
        while let Some(row) = rows.next()? {
            allowed.insert(row.get(0)?);
        }
        matched.retain(|qid, _| allowed.contains(qid));
    }

    let total = matched.len() as i64;
    let offset = page.saturating_sub(1).saturating_mul(page_size);
    if offset >= total {
        return Ok(QuestionPage {
            items: Vec::new(),
            total,
            page,
            page_size,
            suggestions,
        });
    }

    let mut ranked: Vec<(i64, i64)> = matched.into_iter().collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| b.0.cmp(&a.0)));
    let start = offset as usize;
    let end = (start + page_size as usize).min(ranked.len());
    let page_ids: Vec<i64> = ranked[start..end].iter().map(|&(qid, _)| qid).collect();

    let ph = vec!["?"; page_ids.len()].join(",");
    let mut stmt = connection.prepare(&format!(
        "SELECT id, source_key, payload FROM questions WHERE id IN ({ph})"
    ))?;
    let mut rows = stmt.query(params_from_iter(page_ids.iter().copied()))?;
    let mut by_id: HashMap<i64, (String, String)> = HashMap::with_capacity(page_ids.len());
    let mut source_keys = Vec::with_capacity(page_ids.len());
    while let Some(row) = rows.next()? {
        let id: i64 = row.get(0)?;
        let sk: String = row.get(1)?;
        let payload: String = row.get(2)?;
        source_keys.push(sk.clone());
        by_id.insert(id, (sk, payload));
    }
    drop(rows);
    drop(stmt);

    let models_map = preview_models_for_source_keys(connection, &source_keys)?;
    let mut items = Vec::with_capacity(page_ids.len());
    for id in page_ids {
        let Some((sk, payload)) = by_id.remove(&id) else {
            continue;
        };
        let mut record = decode_question(id, &payload)?;
        record["preview_question_type"] = derived_question_type(&record).into();
        record["preview_models"] = serde_json::json!(models_map.get(&sk).cloned().unwrap_or_default());
        if cards_only {
            strip_to_card_record(&mut record);
        }
        items.push(record);
    }
    Ok(QuestionPage {
        items,
        total,
        page,
        page_size,
        suggestions,
    })
}

#[cfg(test)]
mod tests {
    use super::casefold;
    use crate::casefold_data::{CASEFOLD_MAPPING, CASEFOLD_UNICODE_VERSION};
    use sha2::{Digest, Sha256};
    use std::collections::BTreeMap;

    #[test]
    fn edit_matches_full_rebuild(){
        use serde_json::json;
        let dir=tempfile::tempdir().unwrap();
        let w=crate::Workspace::open(crate::WorkspaceConfig::new(dir.path().join("bank")).unwrap()).unwrap();
        let q=w.question_insert(json!({"source_key":"test:edit","stem_html":"<p>计算平方</p>"})).unwrap();
        let id=q["id"].as_i64().unwrap();
        let mut db=w.connection().unwrap();
        let tx=db.transaction().unwrap();
        tx.execute_batch("CREATE TEMP TABLE touched(id); CREATE TEMP TRIGGER touch AFTER UPDATE ON question_documents BEGIN INSERT INTO touched VALUES(new.question_id); END;").unwrap();
        for body in [false,true] {
            let old=crate::learning::question_record(&tx,id).unwrap();
            let mut next=old.clone();
            next.as_object_mut().unwrap().remove("id");
            if body {next["stem_html"]=json!("<p>求值<math><mi>x</mi></math><img src='/assets/a.png'></p>");}
            else {next["notes"]=json!("复核");next["difficulty"]=json!(3);}
            tx.execute("UPDATE questions SET payload=? WHERE id=?",rusqlite::params![next.to_string(),id]).unwrap();
            super::project_edit(&tx,id,&next,Some(&old)).unwrap();
            assert_eq!(tx.query_row("SELECT count(*) FROM touched",[],|r|r.get::<_,i64>(0)).unwrap(),i64::from(body));
            let tables=["question_catalog","question_index","question_geometry","question_features","question_documents","question_postings","question_formulas","question_formula_roles","practice_materials","question_knowledge","question_methods","question_tags","question_curriculum","question_search_entries","question_search_summary"];
            for table in tables {tx.execute_batch(&format!("CREATE TEMP TABLE before_{table} AS SELECT * FROM {table}")).unwrap();}
            super::rebuild(&tx).unwrap();
            for table in tables {
                for (a,b) in [("before_",""),("","before_")] {
                    assert!(!tx.query_row(&format!("SELECT EXISTS(SELECT * FROM {a}{table} EXCEPT SELECT * FROM {b}{table})"),[],|r|r.get::<_,bool>(0)).unwrap(),"{table}");
                }
                tx.execute_batch(&format!("DROP TABLE before_{table}")).unwrap();
            }
        }
    }

    #[test]
    fn every_unicode_scalar_matches_the_locked_python_unicode15_baseline() {
        let golden = include_str!("../tests/fixtures/casefold-unicode15.json");
        let metadata: serde_json::Value = serde_json::from_str(include_str!(
            "../tests/fixtures/casefold-unicode15-metadata.json"
        ))
        .unwrap();
        assert_eq!(CASEFOLD_UNICODE_VERSION, "15.0.0");
        assert_eq!(metadata["unicode_version"], CASEFOLD_UNICODE_VERSION);
        assert_eq!(
            hex::encode(Sha256::digest(golden.as_bytes())),
            metadata["golden_sha256"]
        );
        let expected: BTreeMap<u32, String> = serde_json::from_str::<Vec<(u32, String)>>(golden)
            .unwrap()
            .into_iter()
            .collect();
        assert_eq!(expected.len(), 1530);
        assert_eq!(CASEFOLD_MAPPING.len(), expected.len());
        assert_eq!(metadata["mapping_count"], expected.len());
        assert!(
            CASEFOLD_MAPPING
                .windows(2)
                .all(|pair| pair[0].0 < pair[1].0)
        );
        for codepoint in 0..=0x10ffff_u32 {
            if let Some(character) = char::from_u32(codepoint) {
                let source = character.to_string();
                let folded = casefold(&source);
                let target = expected
                    .get(&codepoint)
                    .map(String::as_str)
                    .unwrap_or(&source);
                assert_eq!(folded, target, "U+{codepoint:04X}");
            }
        }
        assert_eq!(casefold("Straße Σ ς α数学 𐐀"), "strasse σ σ α数学 𐐨");
    }
}
