use crate::{CoreError, Workspace, course_catalog::LegacyCatalog, strict_json};
use serde_json::Value;
use std::collections::HashMap;

fn url_segment(value:&str)->String {
    let mut result=String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {result.push(char::from(byte));}
        else {result.push_str(&format!("%{byte:02X}"));}
    }
    result
}

impl Workspace {
    pub fn catalog_get(&self) -> Result<Value, CoreError> {
        self.catalog_internal(false)
    }

    pub fn catalog_ui_get(&self) -> Result<Value, CoreError> {
        self.catalog_internal(true)
    }

    fn catalog_internal(&self, ui_only: bool) -> Result<Value, CoreError> {
        let connection = self.connection()?;
        let revision_key = if ui_only { "catalog_revision" } else { "revision" };
        let revision: i64 = connection.query_row(
            "SELECT CAST(value AS INTEGER) FROM workspace_meta WHERE key=?",
            [revision_key],
            |row| row.get(0),
        )?;
        let cache_mutex = if ui_only {
            &self.ui_catalog_cache
        } else {
            &self.catalog_cache
        };
        let mut cache = cache_mutex.lock().map_err(|_| CoreError::LockUnavailable)?;
        if let Some((cached_revision, result)) = &*cache {
            if *cached_revision == revision {
                return Ok(result.clone());
            }
        }
        let transaction = connection.unchecked_transaction()?;
        let mut query = transaction.prepare("SELECT payload FROM question_catalog ORDER BY question_id")?;
        let mut questions = Vec::new();
        for payload in query.query_map([], |row| row.get::<_, String>(0))? {
            let payload = payload?;
            questions.push(strict_json::parse(payload.as_bytes(), payload.len())?);
        }
        drop(query);
        let mut query = transaction.prepare("SELECT id,payload FROM datasets ORDER BY rowid")?;
        let mut rows = query.query([])?;
        let mut datasets = Vec::new();
        while let Some(row) = rows.next()? {
            let identity: String = row.get(0)?;
            let payload: String = row.get(1)?;
            let mut record = strict_json::parse(payload.as_bytes(), payload.len())?;
            record["id"] = identity.into();
            datasets.push(record);
        }
        drop(rows);
        drop(query);
        transaction.commit()?;
        let courses: HashMap<_, _> = datasets
            .iter()
            .filter_map(|course| course["id"].as_str().map(|identity| (identity, course)))
            .collect();
        let mut originals = HashMap::new();
        if !ui_only {
            for question in &questions {
                let Some(course_id) = question["course_id"].as_str() else {
                    continue;
                };
                let Some(course) = courses.get(course_id) else {
                    continue;
                };
                let Some(records) = course["originals"].as_array() else {
                    continue;
                };
                let lesson = &question["source_lesson"];
                let mut public = Vec::new();
                for record in records.iter().filter(|record| {
                    record["lesson_ids"]
                        .as_array()
                        .is_some_and(|lessons| lessons.contains(lesson))
                }) {
                    let mut original = serde_json::Map::new();
                    for field in ["id", "title", "lesson_ids", "sha256", "size"] {
                        original.insert(field.into(), record[field].clone());
                    }
                    let original_id = record["id"]
                        .as_str()
                        .ok_or_else(|| CoreError::InvalidInput("原稿ID无效".into()))?;
                    original.insert(
                        "download_url".into(),
                        format!(
                            "/api/originals/{}/{}",
                            url_segment(course_id),
                            url_segment(original_id)
                        )
                        .into(),
                    );
                    public.push(Value::Object(original));
                }
                if let Some(identity) = question["id"].as_i64() {
                    originals.insert(identity, public);
                }
            }
        }
        let legacy = LegacyCatalog::bundled()?;
        let ordered = legacy.ordered_questions(&questions, &datasets)?;
        let mut result = if ui_only {
            legacy.catalog_ui_tree(&ordered, &originals)?
        } else {
            legacy.catalog_tree(&ordered, &originals)?
        };
        result["uncatalogued_count"] = (result["uncatalogued_count"].as_u64().unwrap_or(0)
            + (questions.len() - ordered.len()) as u64)
            .into();
        *cache = Some((revision, result.clone()));
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::WorkspaceConfig;
    use serde_json::json;

    fn question()->Value {
        json!({"source_key":"course:test:q1","course_id":"test","source_lesson":"lesson","title":"原题 7","number":"7","stem_html":"<p>不应载入目录的完整正文</p>","revision":1,"group":"课程","chapter":"章","lesson":"课时","section":"选择题","catalog_path":[{"id":"course","kind":"course","title":"课程"},{"id":"chapter","kind":"chapter","title":"章"},{"id":"lesson","kind":"lesson","title":"课时"},{"id":"section","kind":"section","title":"选择题"}],"catalog_source":{"id":"source-A","title":"来源A"},"knowledge":[],"methods":[],"difficulty":3})
    }

    #[test]
    fn catalog_uses_rebuildable_metadata_not_full_question_json_and_invalidates_on_revision() {
        let directory=tempfile::tempdir().unwrap();
        let workspace=Workspace::open(WorkspaceConfig::new(directory.path()).unwrap()).unwrap();
        let saved=workspace.question_insert(question()).unwrap();
        let connection=rusqlite::Connection::open(workspace.config().database_path()).unwrap();
        let dataset=json!({"id":"test","chapters":[{"id":"ch","lessons":[{"id":"lesson","sections":[{"id":"section","question_ids":["q1"]}]}]}],"originals":[]});
        connection.execute("INSERT INTO datasets(id,payload) VALUES ('test',?)",[serde_json::to_string(&dataset).unwrap()]).unwrap();
        let first=workspace.catalog_get().unwrap();
        assert_eq!(first["sources"][0]["question_ids"],json!([saved["id"]]));
        workspace.question_update(saved["id"].as_i64().unwrap(),1,json!({"notes":"更新备注"}).as_object().unwrap().clone()).unwrap();
        let updated=workspace.catalog_get().unwrap();
        assert_eq!(updated,first);
        assert_eq!(workspace.catalog_cache.lock().unwrap().as_ref().unwrap().0,workspace.workspace_revision().unwrap());
        connection.execute("UPDATE questions SET payload='not valid JSON'",[]).unwrap();
        connection.execute("UPDATE workspace_meta SET value='999' WHERE key='revision'",[]).unwrap();
        assert_eq!(workspace.catalog_get().unwrap(),updated);
        let reader=Workspace::open(WorkspaceConfig::new(directory.path().join("other")).unwrap()).unwrap();
        assert_eq!(reader.catalog_get().unwrap()["sources"],json!([]));
    }

    #[test]
    fn ui_catalog_preserves_cache_across_non_catalog_edits_and_invalidates_on_catalog_change() {
        let directory=tempfile::tempdir().unwrap();
        let workspace=Workspace::open(WorkspaceConfig::new(directory.path()).unwrap()).unwrap();
        let mut q=question();
        q["notes"]="初始备注".into();
        let saved=workspace.question_insert(q).unwrap();
        let id=saved["id"].as_i64().unwrap();
        let connection=rusqlite::Connection::open(workspace.config().database_path()).unwrap();
        let dataset=json!({"id":"test","chapters":[{"id":"ch","lessons":[{"id":"lesson","sections":[{"id":"section","question_ids":["q1"]}]}]}],"originals":[{"id":"orig1","title":"原稿","lesson_ids":["lesson"],"sha256":"00","size":1}]});
        connection.execute("INSERT INTO datasets(id,payload) VALUES ('test',?)",[serde_json::to_string(&dataset).unwrap()]).unwrap();
        drop(connection);

        let first=workspace.catalog_ui_get().unwrap();
        assert!(first["sources"][0].get("sources").is_none());
        assert!(first["sources"][0].get("originals").is_none());
        let first_rev=workspace.ui_catalog_cache.lock().unwrap().as_ref().unwrap().0;

        workspace.question_update(id,1,json!({"notes":"仅修改备注"}).as_object().unwrap().clone()).unwrap();
        let after_notes=workspace.catalog_ui_get().unwrap();
        assert_eq!(after_notes,first);
        assert_eq!(workspace.ui_catalog_cache.lock().unwrap().as_ref().unwrap().0,first_rev);

        workspace.question_update(id,2,json!({"lesson":"更新课时"}).as_object().unwrap().clone()).unwrap();
        let _=workspace.catalog_ui_get().unwrap();
        let third_rev=workspace.ui_catalog_cache.lock().unwrap().as_ref().unwrap().0;
        assert!(third_rev>first_rev);
        let mut second_q=question();
        second_q["source_key"]="course:test:q2".into();
        second_q["title"]="原题 8".into();
        workspace.question_insert(second_q).unwrap();
        let after_insert=workspace.catalog_ui_get().unwrap();
        let second_rev=workspace.ui_catalog_cache.lock().unwrap().as_ref().unwrap().0;
        assert!(second_rev>third_rev);
        assert_ne!(after_insert,first);
        assert_eq!(after_insert["uncatalogued_count"],json!(1));
    }
}
