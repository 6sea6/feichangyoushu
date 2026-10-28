use base64::{Engine, engine::general_purpose::STANDARD};
use math_bank_core::{CoreError, Workspace, WorkspaceConfig, question_edit::EditedAssetValidator};
use rusqlite::Connection;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::PathBuf;

const IGNORED: &[u8] = b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"2\" height=\"3\"/>";
const USED: &[u8] = b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"4\" height=\"5\"/>";
const OLD: &[u8] = b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"6\" height=\"7\"/>";

struct Validator;
impl EditedAssetValidator for Validator {
    fn validate(&self, bytes: &[u8], extension: &str) -> Result<(), CoreError> {
        assert_eq!(extension, "svg");
        assert!(bytes.starts_with(b"<svg"));
        Ok(())
    }
}
fn name(bytes: &[u8]) -> String {
    format!("assets/{}.svg", hex::encode(Sha256::digest(bytes)))
}
fn uri(bytes: &[u8]) -> String {
    format!("data:image/svg+xml;base64,{}", STANDARD.encode(bytes))
}
fn setup() -> (tempfile::TempDir, Workspace) {
    let temporary = tempfile::tempdir().unwrap();
    let workspace =
        Workspace::open(WorkspaceConfig::new(temporary.path().join("workspace")).unwrap()).unwrap();
    (temporary, workspace)
}
fn changes() -> Value {
    json!({"stem_html":format!("<p>被pages覆盖的正文</p><img src=\"{}\">",uri(IGNORED)),
           "pages":[{"html":format!("<p>实际采用的正文</p><img src=\"{}\">",uri(USED))}]})
}
fn write_journal(config: &WorkspaceConfig, discard: bool, missing_ignored: bool) -> PathBuf {
    let token = format!(
        "publication-{}",
        if discard {
            "edit-cleanup"
        } else {
            "legacy-course"
        }
    );
    let stage = config.root().join(".course-imports").join(&token);
    std::fs::create_dir_all(stage.join("assets")).unwrap();
    std::fs::create_dir(stage.join("originals")).unwrap();
    let mut files = Vec::new();
    for (bytes, new) in [(IGNORED, true), (USED, true), (OLD, false)] {
        if !(missing_ignored && bytes == IGNORED) {
            std::fs::write(config.root().join(name(bytes)), bytes).unwrap();
        }
        files.push(json!({"path":name(bytes),"sha256":hex::encode(Sha256::digest(bytes)),"bytes":bytes.len(),"new":new}));
    }
    let mut journal = json!({"version":1,"token":token,"files":files});
    if discard {
        journal["discard_unreferenced_new_assets"] = true.into();
    }
    std::fs::write(stage.join("journal.json"), journal.to_string()).unwrap();
    let connection = Connection::open(config.database_path()).unwrap();
    connection
        .execute(
            "INSERT INTO workspace_meta(key,value) VALUES (?,'committed')",
            [format!("course_publication:{token}")],
        )
        .unwrap();
    connection
        .execute(
            "INSERT INTO settings(key,payload) VALUES ('future-personal',?)",
            [json!({"future_asset":name(USED)}).to_string()],
        )
        .unwrap();
    stage
}

#[test]
fn only_unused_new_edit_assets_are_discarded_after_pages_override_the_stem() {
    for preexisting in [false, true] {
        let (_temporary, workspace) = setup();
        if preexisting {
            std::fs::write(workspace.config().root().join(name(IGNORED)), IGNORED).unwrap();
        }
        let question = workspace.question_insert(json!({"source_key":"inline:q","title":"原题","stem_html":"<p>原正文</p>","notes":"个人备注"})).unwrap();
        let saved = workspace
            .question_update_with_asset_validator(
                question["id"].as_i64().unwrap(),
                1,
                changes().as_object().unwrap().clone(),
                &Validator,
            )
            .unwrap();
        assert!(
            !saved["stem_html"]
                .as_str()
                .unwrap()
                .contains(&name(IGNORED))
        );
        assert!(saved["stem_html"].as_str().unwrap().contains(&name(USED)));
        assert_eq!(saved["notes"], "个人备注");
        assert_eq!(
            workspace.config().root().join(name(IGNORED)).exists(),
            preexisting,
            "an unused new image must not remain published"
        );
        assert_eq!(
            std::fs::read(workspace.config().root().join(name(USED))).unwrap(),
            USED
        );
    }
}

#[test]
fn editing_cleanup_resumes_after_an_unused_new_file_was_already_removed() {
    let (_temporary, workspace) = setup();
    let config = workspace.config().clone();
    drop(workspace);
    let stage = write_journal(&config, true, true);
    let reopened = Workspace::open(config.clone());
    assert!(reopened.is_ok(), "{:?}", reopened.err());
    assert!(!stage.exists());
    assert!(!config.root().join(name(IGNORED)).exists());
    assert_eq!(std::fs::read(config.root().join(name(USED))).unwrap(), USED);
    assert_eq!(std::fs::read(config.root().join(name(OLD))).unwrap(), OLD);
}

#[test]
fn legacy_course_journals_keep_unreferenced_approved_bytes() {
    let (_temporary, workspace) = setup();
    let config = workspace.config().clone();
    drop(workspace);
    let stage = write_journal(&config, false, false);
    let reopened = Workspace::open(config.clone()).unwrap();
    assert!(!stage.exists());
    for bytes in [IGNORED, USED, OLD] {
        assert_eq!(
            std::fs::read(config.root().join(name(bytes))).unwrap(),
            bytes
        );
    }
    drop(reopened);
}

#[test]
fn post_write_sql_failure_removes_new_edit_files_and_preserves_existing_approved_bytes() {
    let (_temporary, workspace) = setup();
    std::fs::write(workspace.config().root().join(name(IGNORED)), IGNORED).unwrap();
    let question=workspace.question_insert(json!({"source_key":"inline:q","title":"原题","stem_html":"<p>原正文</p>","notes":"个人备注"})).unwrap();
    let connection = Connection::open(workspace.config().database_path()).unwrap();
    connection.execute_batch("CREATE TABLE reject_edit(value TEXT CHECK(value='forbidden')); CREATE TRIGGER fail_revision AFTER UPDATE OF value ON workspace_meta WHEN NEW.key='revision' BEGIN INSERT INTO reject_edit VALUES(NEW.value); END;").unwrap();
    let result = workspace.question_update_with_asset_validator(
        question["id"].as_i64().unwrap(),
        1,
        changes().as_object().unwrap().clone(),
        &Validator,
    );
    assert!(matches!(result, Err(CoreError::Sqlite(_))));
    assert_eq!(
        workspace
            .question_get(question["id"].as_i64().unwrap())
            .unwrap(),
        question
    );
    assert!(!workspace.config().root().join(name(USED)).exists());
    assert_eq!(
        std::fs::read(workspace.config().root().join(name(IGNORED))).unwrap(),
        IGNORED
    );
    let stages = workspace.config().root().join(".course-imports");
    assert_eq!(std::fs::read_dir(stages).unwrap().count(), 0);
}
