use math_bank_core::{Workspace,WorkspaceConfig};
use serde_json::json;

#[test]
fn interrupted_course_recovery_warnings_are_visible_without_changing_records() {
    let directory=tempfile::tempdir().unwrap();
    let config=WorkspaceConfig::new(directory.path().join("独立 工作区")).unwrap();
    let workspace=Workspace::open(config.clone()).unwrap();
    let connection=rusqlite::Connection::open(config.database_path()).unwrap();
    connection.execute("INSERT INTO workspace_meta(key,value) VALUES (?,?)",["course_recovery_warning:synthetic","未提交的课程发布记录损坏；正式素材保持原样"]).unwrap();
    let metadata=workspace.metadata().unwrap();
    assert_eq!(metadata["workspace_warnings"],json!([{"code":"course_recovery_incomplete","message":"未提交的课程发布记录损坏；正式素材保持原样"}]));
    assert_eq!(workspace.workspace_revision().unwrap(),0);
    assert_eq!(metadata["counts"]["questions"],0);
}

#[test]
fn database_and_lock_leaves_must_be_regular_files() {
    for leaf in ["bank.sqlite3",".workspace.lock"] {
        let directory=tempfile::tempdir().unwrap();
        std::fs::create_dir(directory.path().join(leaf)).unwrap();
        assert!(matches!(Workspace::open(WorkspaceConfig::new(directory.path()).unwrap()),Err(math_bank_core::CoreError::InvalidWorkspace)));
    }
}
