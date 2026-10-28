use math_bank_core::{Workspace,WorkspaceConfig,archive::{self,AbsoluteFile}};

#[test]
fn confirmed_backup_overwrite_is_atomic_and_cancel_keeps_previous_bytes() {
    let directory=tempfile::tempdir().unwrap();
    let workspace=Workspace::open(WorkspaceConfig::new(directory.path().join("工作区")).unwrap()).unwrap();
    let target=directory.path().join("备份.zip");
    workspace.backup_create(&target,||false).unwrap();
    let first=std::fs::read(&target).unwrap();
    assert!(workspace.backup_create(&target,||false).is_err());
    assert!(workspace.backup_create_replacing(&target,||true).is_err());
    assert_eq!(std::fs::read(&target).unwrap(),first);
    std::fs::write(&target,b"old destination").unwrap();
    workspace.backup_create_replacing(&target,||false).unwrap();
    let stage=directory.path().join("readback");
    archive::extract_to_new_directory(&mut AbsoluteFile::open(&target).unwrap(),&stage,archive::ArchiveLimits::backup(),||false).unwrap();
    let summary=math_bank_core::backup_validation::validate_staged_v1(&stage,&Default::default()).unwrap();
    assert_eq!(summary.table_counts["questions"],0);
    assert!(summary.ordinary_indexes.is_empty());
}
