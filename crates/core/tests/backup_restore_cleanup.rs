use math_bank_core::{Workspace, WorkspaceConfig, backup_restore::recover_before_open};
use serde_json::json;
use std::path::PathBuf;

fn workspace() -> (tempfile::TempDir, WorkspaceConfig) {
    let temporary = tempfile::tempdir().unwrap();
    let config = WorkspaceConfig::new(temporary.path().join("workspace")).unwrap();
    drop(Workspace::open(config.clone()).unwrap());
    (temporary, config)
}

fn stage(config: &WorkspaceConfig, cleanup: bool) -> PathBuf {
    let name = format!(
        "{}-{}",
        if cleanup { "cleanup" } else { "restore" },
        "d".repeat(32)
    );
    let stage = config.root().join(".backup-restores").join(&name);
    std::fs::create_dir_all(&stage).unwrap();
    if !cleanup {
        std::fs::write(
            stage.join("journal.json"),
            json!({"version":1,"token":name,"phase":"installing"}).to_string(),
        )
        .unwrap();
    }
    stage
}

#[test]
fn disposable_cleanup_resumes_after_journal_and_other_children_were_already_deleted() {
    let (_temporary, config) = workspace();
    let before = std::fs::read(config.database_path()).unwrap();
    let stage = stage(&config, true);
    std::fs::create_dir_all(stage.join("old/assets")).unwrap();
    std::fs::write(stage.join("old/assets/leftover"), b"old disposable content").unwrap();
    recover_before_open(&config).unwrap();
    assert!(!stage.exists());
    assert_eq!(std::fs::read(config.database_path()).unwrap(), before);
    // Recovery remains idempotent after the directory itself has gone away.
    recover_before_open(&config).unwrap();
}

#[test]
fn disposable_name_never_authorizes_removing_old_data_when_installed_workspace_is_incomplete() {
    let (_temporary, config) = workspace();
    let stage = stage(&config, true);
    std::fs::create_dir(stage.join("old")).unwrap();
    std::fs::rename(config.database_path(), stage.join("old/bank.sqlite3")).unwrap();
    assert!(recover_before_open(&config).is_err());
    assert!(stage.join("old/bank.sqlite3").is_file());
}

#[cfg(windows)]
#[test]
fn installing_recovery_rejects_old_and_new_parent_junctions_before_any_rename() {
    use std::os::windows::process::CommandExt;
    for linked_parent in ["old", "new"] {
        let (temporary, config) = workspace();
        let before = std::fs::read(config.database_path()).unwrap();
        let stage = stage(&config, false);
        let outside = temporary.path().join("outside");
        std::fs::create_dir(&outside).unwrap();
        std::fs::write(outside.join("keep.txt"), b"external content").unwrap();
        if linked_parent == "old" {
            std::fs::write(outside.join("bank.sqlite3"), &before).unwrap();
            std::fs::create_dir(outside.join("assets")).unwrap();
            std::fs::create_dir(outside.join("originals")).unwrap();
            std::fs::create_dir(stage.join("new")).unwrap();
        } else {
            std::fs::create_dir(stage.join("old")).unwrap();
            std::fs::write(stage.join("old/bank.sqlite3"), &before).unwrap();
        }
        let link = stage.join(linked_parent);
        let output = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", "New-Item -ItemType Junction -Path $env:MATH_BANK_TEST_LINK -Target $env:MATH_BANK_TEST_TARGET -ErrorAction Stop | Out-Null"])
            .env("MATH_BANK_TEST_LINK", &link).env("MATH_BANK_TEST_TARGET", &outside)
            .creation_flags(0x08000000).output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let result = recover_before_open(&config);
        let root_unchanged =
            std::fs::read(config.database_path()).ok().as_deref() == Some(before.as_slice());
        let external_db_unchanged =
            outside.join("bank.sqlite3").exists() == (linked_parent == "old");
        // Remove only the junction itself before temporary-directory cleanup.
        std::fs::remove_dir(&link).unwrap();
        assert!(result.is_err());
        assert!(
            root_unchanged,
            "{linked_parent} junction must be rejected before moving the live database"
        );
        assert!(
            external_db_unchanged,
            "{linked_parent} junction must not move external original files"
        );
        assert_eq!(
            std::fs::read(outside.join("keep.txt")).unwrap(),
            b"external content"
        );
    }
}

#[cfg(windows)]
#[test]
fn copied_candidate_database_remains_pinned_until_sqlite_initialization_finishes() {
    use math_bank_core::{
        CoreError,
        archive::AbsoluteFile,
        backup_restore::{BackupBinaryValidator, ValidatedBackup, apply_closed},
        originals,
    };
    struct Validator;
    impl BackupBinaryValidator for Validator {
        fn validate_asset(&self, _: &str, _: std::fs::File) -> Result<(), CoreError> {
            Ok(())
        }
        fn validate_original(&self, _: &str, _: std::fs::File) -> Result<(), CoreError> {
            Ok(())
        }
    }
    let (temporary, config) = workspace();
    let source_config = WorkspaceConfig::new(temporary.path().join("source")).unwrap();
    let source = Workspace::open(source_config.clone()).unwrap().with_backup_validator(std::sync::Arc::new(Validator));
    let original = originals::store_original(
        source_config.root(),
        b"%PDF-1.7\nsynthetic native callback input\n",
    )
    .unwrap();
    let package = temporary.path().join("candidate.zip");
    source.backup_create(&package, || false).unwrap();
    drop(source);
    let staging = temporary.path().join("validation");
    std::fs::create_dir(&staging).unwrap();
    let backup = ValidatedBackup::open(
        &mut AbsoluteFile::open(package).unwrap(),
        &staging,
        &Validator,
        || false,
    )
    .unwrap();
    let mut observed = false;
    let mut rename_blocked = false;
    apply_closed(&config, &backup, || {
        let Ok(stages) = std::fs::read_dir(config.root().join(".backup-restores")) else {
            return false;
        };
        for entry in stages {
            let stage = entry.unwrap().path();
            let candidate = stage.join("new/bank.sqlite3");
            // This callback boundary occurs after the database copy and before
            // the final original copy, while candidate SQLite has not opened.
            if candidate.is_file() && !stage.join("new").join(&original.stored_file).exists() {
                observed = true;
                let displaced = candidate.with_extension("displaced");
                rename_blocked = std::fs::rename(&candidate, &displaced).is_err();
                if !rename_blocked {
                    std::fs::rename(displaced, candidate).unwrap();
                }
            }
        }
        false
    })
    .unwrap();
    assert!(observed, "the test must reach the candidate-copy boundary");
    assert!(
        rename_blocked,
        "candidate leaf replacement must remain blocked until SQLite initialization completes"
    );
}
