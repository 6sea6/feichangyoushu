//! Retire question titles without changing document, directory, or basket names.
use crate::CoreError;
use rusqlite::{Connection, params};
use serde_json::Value;

pub(crate) const SCHEMA_MIGRATION_VERSION: &str = "2";

pub(crate) fn strip_title(question: &mut Value) {
    if let Some(record) = question.as_object_mut() {
        record.remove("title");
        if let Some(baseline) = record.get_mut("package_baseline").and_then(Value::as_object_mut) {
            baseline.remove("title");
        }
        if let Some(pending) = record.get_mut("package_pending").and_then(Value::as_object_mut) {
            if let Some(incoming) = pending.get_mut("incoming").and_then(Value::as_object_mut) {
                incoming.remove("title");
            }
            if let Some(fields) = pending.get_mut("fields").and_then(Value::as_array_mut) {
                fields.retain(|field| field != "title");
            }
        }
    }
}

pub(crate) fn retire_stored_question(question: &mut Value) -> Result<(), CoreError> {
    // Convert historical numbering/path metadata once, before discarding its old
    // display field. New editing, search and publication never use that field.
    if let Some(old) = question.get("title").and_then(Value::as_str).map(str::to_owned) {
        if !question.get("catalog_path").is_some_and(|path| path.as_array().is_some_and(|items| !items.is_empty())) {
            let catalog = crate::course_catalog::LegacyCatalog::bundled()?;
            if let Ok(path) = catalog.legacy_path_before_title_removal(question) {
                if path.as_array().is_some_and(|items| !items.is_empty())
                    && catalog.navigation_path(question).ok().as_ref() != Some(&path) { question["catalog_path"] = path; }
            }
        }
        if !question.get("number").is_some_and(|number| number.as_str().is_some_and(|text| !text.trim().is_empty()) || number.is_number()) {
            let suffix = old.rsplit_once(" · ").map(|(_, number)| number).unwrap_or(&old).trim();
            let digits = suffix.strip_prefix('第').unwrap_or(suffix);
            let digits = digits.strip_suffix('题').unwrap_or(digits).trim();
            if !digits.is_empty() && digits.chars().all(char::is_numeric) { question["number"] = digits.into(); }
        }
        if !question.get("question_type").is_some_and(|kind| kind.as_str().is_some_and(|kind| !kind.is_empty())) {
            let kinds = ["选择题", "填空题", "解答题", "综合题"].into_iter().filter(|kind| old.contains(kind)).collect::<Vec<_>>();
            if kinds.len() == 1 { question["question_type"] = kinds[0].into(); }
        }
    }
    strip_title(question);
    Ok(())
}

fn stored_collections(value: &mut Value) -> Result<(), CoreError> {
    match value {
        Value::Object(object) => {
            for (key, child) in object {
                if key == "questions" {
                    if let Some(questions) = child.as_array_mut() {
                        for question in questions { retire_stored_question(question)?; }
                    }
                } else if key == "question" && child.is_object() {
                    retire_stored_question(child)?;
                } else { stored_collections(child)?; }
            }
        }
        Value::Array(values) => for value in values { stored_collections(value)?; },
        _ => {}
    }
    Ok(())
}

/// The caller owns the transaction. Also used on staged restore/backup copies.
pub(crate) fn migrate_database(connection: &Connection) -> Result<bool, CoreError> {
    let mut changed = false;
    for (table, key) in [("questions","id"),("snapshots","id"),("baskets","id"),("mistakes","id"),("jobs","id"),("settings","key"),("datasets","id")] {
        let exists: bool = connection.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name=?)", [table], |row| row.get(0))?;
        if !exists { continue; }
        let rows = {
            let filter = if table == "questions" {
                "instr(payload,'\"title\"')>0 AND (NOT json_valid(payload) OR json_type(payload,'$.title') IS NOT NULL OR json_type(payload,'$.package_baseline.title') IS NOT NULL OR instr(payload,'\"package_pending\"')>0)"
            } else {
                "instr(payload,'\"title\"')>0 AND (instr(payload,'\"questions\"')>0 OR instr(payload,'\"question\"')>0) AND (NOT json_valid(payload) OR EXISTS (SELECT 1 FROM json_tree(payload) AS jt WHERE (jt.key='question' AND jt.type='object' AND (json_type(jt.value,'$.title') IS NOT NULL OR json_type(jt.value,'$.package_baseline.title') IS NOT NULL OR instr(jt.value,'\"package_pending\"')>0)) OR (jt.key='questions' AND jt.type='array' AND EXISTS (SELECT 1 FROM json_each(jt.value) AS q WHERE json_type(q.value,'$.title') IS NOT NULL OR json_type(q.value,'$.package_baseline.title') IS NOT NULL OR instr(q.value,'\"package_pending\"')>0))))"
            };
            let mut statement = connection.prepare(&format!("SELECT {key},payload FROM {table} WHERE {filter}"))?;
            statement.query_map([], |row| Ok((row.get::<_,rusqlite::types::Value>(0)?, row.get::<_,String>(1)?)))?.collect::<Result<Vec<_>,_>>()?
        };
        for (identity, payload) in rows {
            let mut value = crate::strict_json::parse(payload.as_bytes(), payload.len())?;
            if table == "questions" { crate::hydrate_stem_html(&mut value); }
            let before = value.clone();
            if table == "questions" { retire_stored_question(&mut value)?; } else { stored_collections(&mut value)?; }
            if value != before {
                if table == "questions" { crate::compact_stem_html(&mut value); }
                connection.execute(&format!("UPDATE {table} SET payload=? WHERE {key}=?"), params![serde_json::to_string(&value)?,identity])?;
                changed = true;
            }
        }
    }
    Ok(changed)
}
