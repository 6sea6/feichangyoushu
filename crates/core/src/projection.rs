use regex::Regex;
use rusqlite::{Connection, OptionalExtension, params, params_from_iter};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::OnceLock;

use crate::casefold_data::CASEFOLD_MAPPING;
use crate::workspace::{CoreError, decode_question};
mod document;
pub(crate) use document::{bm25, frequencies, idf};

pub(crate) const VERSION: &str = "14";

pub(crate) const PROJECTION_SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS question_curriculum(question_id INTEGER NOT NULL REFERENCES questions(id) ON DELETE CASCADE,node_id TEXT NOT NULL,scope TEXT NOT NULL,origin TEXT NOT NULL,PRIMARY KEY(question_id,node_id,scope));
CREATE INDEX IF NOT EXISTS curriculum_questions ON question_curriculum(node_id,question_id);
CREATE TABLE IF NOT EXISTS question_geometry(question_id INTEGER PRIMARY KEY REFERENCES questions(id) ON DELETE CASCADE,payload TEXT NOT NULL);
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
DROP TABLE IF EXISTS question_geometry;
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
    let mut tags = Vec::new();
    for field in ["knowledge", "methods"] {
        if let Some(values) = record.get(field).and_then(Value::as_array) {
            tags.extend(values.iter().filter_map(Value::as_str));
        }
    }
    let search = casefold(&format!(
        "{} {} {}",
        text_field(record, "plain_text"),
        text_field(record, "notes"),
        tags.join(" ")
    ));
    connection.prepare_cached("INSERT INTO question_index(question_id,category,chapter,lesson,section,question_type,difficulty,source_order,search_text) \
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9) \
         ON CONFLICT(question_id) DO UPDATE SET category=excluded.category,chapter=excluded.chapter,\
         lesson=excluded.lesson,section=excluded.section,question_type=excluded.question_type,\
         difficulty=excluded.difficulty,source_order=excluded.source_order,search_text=excluded.search_text")?.execute(
        params![
            identity,
            text_field(record, "group"),
            text_field(record, "chapter"),
            text_field(record, "lesson"),
            text_field(record, "section"),
            derived_question_type(record),
            record.get("difficulty").and_then(Value::as_i64),
            identity,
            search,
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
    if !unchanged || !connection.prepare_cached("SELECT EXISTS(SELECT 1 FROM question_documents JOIN question_geometry USING(question_id) WHERE question_id=?)")?.query_row([identity],|r|r.get::<_,bool>(0))? {
        document::project(connection, identity, record)?;
    }
    crate::curriculum::project(connection, identity, record)?;
    Ok(catalog_changed)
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
         DELETE FROM question_curriculum; DELETE FROM question_geometry; DELETE FROM question_formula_roles; DELETE FROM practice_materials; DELETE FROM question_documents; DELETE FROM question_postings; DELETE FROM question_formulas; DELETE FROM question_tags;",
    )?;
    let mut statement = connection.prepare("SELECT id,payload FROM questions ORDER BY id")?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let identity = row.get(0)?;
        let record = decode_question(identity, &row.get::<_, String>(1)?)?;
        project_question(connection, identity, &record)?;
    }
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
            "SELECT id,payload FROM questions WHERE id IN ({placeholders})"
        ))?;
        let mut rows = statement.query(params_from_iter(chunk.iter().copied()))?;
        while let Some(row) = rows.next()? {
            let id: i64 = row.get(0)?;
            let payload: String = row.get(1)?;
            let mut record = decode_question(id, &payload)?;
            record["preview_question_type"] = derived_question_type(&record).into();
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
        for term in casefold(&filter.q)
            .split(python_whitespace)
            .filter(|term| !term.is_empty())
        {
            clauses.push("instr(p.search_text,?)>0".into());
            arguments.push(term.to_owned().into());
        }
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
        return Ok(QuestionPage { items: Vec::new(), total, page, page_size });
    }
    arguments.push(page_size.into());
    arguments.push(offset.into());
    let mut statement = connection.prepare(&format!(
        "SELECT q.id,q.payload FROM (SELECT p.question_id FROM question_index p
         WHERE {condition} ORDER BY p.question_id DESC LIMIT ? OFFSET ?) p
         JOIN questions q ON q.id=p.question_id ORDER BY p.question_id DESC"
    ))?;
    let mut rows = statement.query(params_from_iter(arguments.iter()))?;
    let mut items = Vec::new();
    while let Some(row) = rows.next()? {
        let mut record = decode_question(row.get(0)?, &row.get::<_, String>(1)?)?;
        record["preview_question_type"] = derived_question_type(&record).into();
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
            let tables=["question_catalog","question_index","question_geometry","question_documents","question_postings","question_formulas","question_formula_roles","practice_materials","question_knowledge","question_methods","question_tags","question_curriculum"];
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
