use math_bank_core::{
    CoreError, Workspace, WorkspaceConfig, archive::AbsoluteFile, course_import::CourseImports,
    course_package::CourseBinaryValidator,
};
use rusqlite::{Connection, params};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::Write,
    path::{Path, PathBuf},
};

fn workspace() -> (tempfile::TempDir, WorkspaceConfig) {
    let temporary = tempfile::tempdir().unwrap();
    let config = WorkspaceConfig::new(temporary.path().join("recovery-workspace")).unwrap();
    drop(Workspace::open(config.clone()).unwrap());
    (temporary, config)
}

fn interrupted_stage(config: &WorkspaceConfig, token: &str) -> PathBuf {
    let stage = config.root().join(".course-imports").join(token);
    std::fs::create_dir_all(&stage).unwrap();
    stage
}

fn journal(stage: &Path, files: serde_json::Value) {
    let token = stage.file_name().unwrap().to_str().unwrap();
    std::fs::write(
        stage.join("journal.json"),
        serde_json::to_vec(&json!({
            "version":1,"token":token,"files":files,
        }))
        .unwrap(),
    )
    .unwrap();
}

#[test]
fn uncommitted_partial_journal_recovers_without_trusting_its_target_paths() {
    let (_temporary, config) = workspace();
    let stage = interrupted_stage(&config, "publication-partial");
    std::fs::create_dir(stage.join("assets")).unwrap();
    std::fs::write(stage.join("journal.json"), b"{\"version\":1,\"token\":").unwrap();
    let preserved = config.assets_path().join(format!("{}.svg", "a".repeat(64)));
    std::fs::write(&preserved, b"approved original bytes").unwrap();
    let reopened = Workspace::open(config.clone());
    assert!(
        reopened.is_ok(),
        "an interrupted uncommitted journal must not block startup: {:?}",
        reopened.err()
    );
    assert!(!stage.exists());
    assert_eq!(
        std::fs::read(&preserved).unwrap(),
        b"approved original bytes"
    );
    let connection = Connection::open(config.database_path()).unwrap();
    let warnings: i64 = connection
        .query_row(
            "SELECT COUNT(*) FROM workspace_meta WHERE key LIKE 'course_recovery_warning:%'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(
        warnings, 1,
        "conservative recovery must retain an observable warning"
    );
}

#[test]
fn committed_corrupt_journal_is_retained_as_a_storage_error() {
    for missing in [false, true] {
        let (_temporary, config) = workspace();
        let stage = interrupted_stage(&config, "publication-committed-corrupt");
        if !missing {
            std::fs::write(stage.join("journal.json"), b"{\"version\":").unwrap();
        }
        let connection = Connection::open(config.database_path()).unwrap();
        connection
            .execute(
                "INSERT INTO workspace_meta(key,value) VALUES (?, 'committed')",
                ["course_publication:publication-committed-corrupt"],
            )
            .unwrap();
        drop(connection);
        let error = Workspace::open(config)
            .err()
            .expect("a corrupt committed journal requires recovery");
        assert_eq!(error.code(), "storage_error");
        assert!(stage.exists());
    }
}

#[test]
fn recovery_cleanup_can_resume_after_any_stage_child_was_already_removed() {
    for state in [None, Some("committed"), Some("cleanup")] {
        let (_temporary, config) = workspace();
        let stage = interrupted_stage(&config, "publication-cleanup-interrupted");
        // The assets directory and some originals were already deleted before interruption.
        std::fs::create_dir(stage.join("originals")).unwrap();
        std::fs::write(
            stage.join("originals").join("leftover.tmp"),
            b"staging only",
        )
        .unwrap();
        if state != Some("cleanup") {
            journal(&stage, json!([]));
        }
        if let Some(state) = state {
            Connection::open(config.database_path())
                .unwrap()
                .execute(
                    "INSERT INTO workspace_meta(key,value) VALUES (?, ?)",
                    ["course_publication:publication-cleanup-interrupted", state],
                )
                .unwrap();
        }
        let reopened = Workspace::open(config.clone());
        assert!(
            reopened.is_ok(),
            "cleanup must resume for state={state:?}: {:?}",
            reopened.err()
        );
        assert!(!stage.exists());
        let connection = Connection::open(config.database_path()).unwrap();
        let markers: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM workspace_meta WHERE key LIKE 'course_publication:%'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(markers, 0);
    }
}

#[test]
fn abandoned_publication_does_not_delete_an_asset_reused_by_a_later_course() {
    let (_temporary, config) = workspace();
    let stage = interrupted_stage(&config, "publication-old-uncommitted");
    std::fs::create_dir(stage.join("assets")).unwrap();
    std::fs::create_dir(stage.join("originals")).unwrap();
    let bytes = b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>";
    let sha256 = hex::encode(Sha256::digest(bytes));
    let path = format!("assets/{sha256}.svg");
    std::fs::write(config.root().join(&path), bytes).unwrap();
    journal(
        &stage,
        json!([{"path":path,"sha256":sha256,"bytes":bytes.len(),"new":true}]),
    );
    Connection::open(config.database_path())
        .unwrap()
        .execute(
            "INSERT INTO datasets(id,payload) VALUES (?,?)",
            params!["later-course", json!({"asset":path}).to_string()],
        )
        .unwrap();
    let reopened = Workspace::open(config.clone()).unwrap();
    assert_eq!(std::fs::read(config.root().join(&path)).unwrap(), bytes);
    assert!(!stage.exists());
    drop(reopened);
}

#[test]
fn startup_removes_a_commit_marker_after_stage_cleanup_finished() {
    let (_temporary, config) = workspace();
    Connection::open(config.database_path())
        .unwrap()
        .execute(
            "INSERT INTO workspace_meta(key,value) VALUES (?, 'committed')",
            ["course_publication:publication-cleanup-finished"],
        )
        .unwrap();
    let reopened = Workspace::open(config.clone()).unwrap();
    let markers: i64 = Connection::open(config.database_path())
        .unwrap()
        .query_row(
            "SELECT COUNT(*) FROM workspace_meta WHERE key LIKE 'course_publication:%'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(markers, 0);
    drop(reopened);
}

#[test]
fn deferred_commit_failure_rolls_back_database_projection_and_new_immutable_files() {
    struct TestValidator;
    impl CourseBinaryValidator for TestValidator {
        fn validate_asset(&self, _: &str, _: File) -> Result<(), CoreError> {
            Ok(())
        }
        fn validate_original(&self, _: &str, _: File) -> Result<(), CoreError> {
            unreachable!()
        }
    }
    let (temporary, config) = workspace();
    let workspace = Workspace::open(config.clone()).unwrap();
    let cache = temporary.path().join("preview-cache");
    std::fs::create_dir(&cache).unwrap();
    let imports = CourseImports::new(cache).unwrap();
    let bytes = b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>";
    let path = format!("assets/{}.svg", hex::encode(Sha256::digest(bytes)));
    let manifest = json!({
        "format":"math-bank-course","version":3,
        "course":{"id":"commit-failure","title":"独立提交失败样例","revision":1},
        "chapters":[{"id":"ch","title":"章","lessons":[{"id":"le","title":"课","sections":[{"id":"se","title":"栏目","question_ids":["q"]}]}]}],
        "questions":[{"id":"q","source_key":"course:commit-failure:q","pages":[{"id":"p","html":"<p>可编辑正文</p>","figures":[{"id":"f","asset_id":"a","src":format!("/{path}")}]}]}],
        "assets":[{"id":"a","file":path,"approved_revision":1}],"originals":[],
    });
    let package = temporary.path().join("deferred-failure.zip");
    let mut zip = zip::ZipWriter::new(File::create(&package).unwrap());
    zip.start_file("manifest.json", zip::write::SimpleFileOptions::default())
        .unwrap();
    zip.write_all(&serde_json::to_vec(&manifest).unwrap())
        .unwrap();
    zip.start_file(&path, zip::write::SimpleFileOptions::default())
        .unwrap();
    zip.write_all(bytes).unwrap();
    zip.finish().unwrap();
    let preview = imports
        .preview(
            &workspace,
            &mut AbsoluteFile::open(package).unwrap(),
            &TestValidator,
            || false,
        )
        .unwrap();
    let connection = Connection::open(config.database_path()).unwrap();
    // Install the synthetic deferred constraint after the normal recovery ZIP
    // is published, so its schema is not part of the backup being validated.
    let mut injected = false;
    let error = imports.apply(&workspace, preview["preview_id"].as_str().unwrap(), &[], || {
        if !injected && std::fs::read_dir(config.recovery_path()).unwrap().flatten()
            .any(|entry| entry.path().extension().is_some_and(|extension| extension == "zip")) {
            connection.execute_batch(
                "CREATE TABLE deferred_failure(question_id INTEGER REFERENCES questions(id) DEFERRABLE INITIALLY DEFERRED);
                 CREATE TRIGGER fail_at_commit AFTER INSERT ON datasets BEGIN INSERT INTO deferred_failure VALUES(-1); END;"
            ).unwrap();
            injected = true;
        }
        false
    }).unwrap_err();
    assert!(injected);
    assert!(matches!(error, CoreError::Sqlite(_)), "{error}");
    for table in [
        "questions",
        "datasets",
        "question_index",
        "question_tags",
        "question_postings",
        "question_documents",
        "question_formulas",
        "deferred_failure",
    ] {
        let count: i64 = connection
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(count, 0, "{table} must roll back when COMMIT fails");
    }
    assert!(!config.root().join(&path).exists());
    assert_eq!(
        std::fs::read_dir(config.root().join(".course-imports"))
            .unwrap()
            .count(),
        0
    );
    assert_eq!(workspace.workspace_revision().unwrap(), 0);
}

#[cfg(windows)]
#[test]
fn recovery_rejects_parent_and_stage_junctions_without_touching_their_targets() {
    use std::os::windows::process::CommandExt;
    for (parent_link, dangling) in [(false, false), (true, false), (true, true)] {
        let (temporary, config) = workspace();
        let outside = temporary.path().join("outside-recovery");
        std::fs::create_dir(&outside).unwrap();
        let sentinel = outside.join("keep.txt");
        std::fs::write(&sentinel, b"external approved content").unwrap();
        let link = if parent_link {
            config.root().join(".course-imports")
        } else {
            let stage = interrupted_stage(&config, "publication-reparse");
            journal(&stage, json!([]));
            stage.join("assets")
        };
        let output = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", "New-Item -ItemType Junction -Path $env:MATH_BANK_TEST_LINK -Target $env:MATH_BANK_TEST_TARGET -ErrorAction Stop | Out-Null"])
            .env("MATH_BANK_TEST_LINK", &link)
            .env("MATH_BANK_TEST_TARGET", &outside)
            .creation_flags(0x08000000).output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        if dangling {
            std::fs::remove_file(&sentinel).unwrap();
            std::fs::remove_dir(&outside).unwrap();
        }
        assert!(Workspace::open(config).is_err());
        if !dangling {
            assert_eq!(
                std::fs::read(&sentinel).unwrap(),
                b"external approved content"
            );
        }
        std::fs::remove_dir(link).unwrap();
    }
}
