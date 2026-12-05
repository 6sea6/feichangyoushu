use math_bank_core::{
    CoreError, Workspace, WorkspaceConfig,
    archive::AbsoluteFile,
    backup_restore::{BackupBinaryValidator, ValidatedBackup, apply_closed, recover_before_open},
    originals,
};
use rusqlite::Connection;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};

const SCHEMA: &str = "
CREATE TABLE questions(id INTEGER PRIMARY KEY,source_key TEXT UNIQUE,payload TEXT NOT NULL);
CREATE TABLE baskets(id INTEGER PRIMARY KEY,payload TEXT NOT NULL);
CREATE TABLE snapshots(id INTEGER PRIMARY KEY,basket_id INTEGER,payload TEXT NOT NULL);
CREATE TABLE mistakes(id INTEGER PRIMARY KEY,question_id INTEGER UNIQUE REFERENCES questions(id),payload TEXT NOT NULL);
CREATE TABLE jobs(id INTEGER PRIMARY KEY,payload TEXT NOT NULL);
CREATE TABLE settings(key TEXT PRIMARY KEY,payload TEXT NOT NULL);";
const PAYLOAD: &str = r#"{"source_key":"restored:q","title":"旧版正文","stem_html":"<p>可编辑 α²</p>","pages":[],"notes":"个人笔记","revision":4,"future":{"huge":18446744073709551616,"small":1e-400,"negative":-0.0}}"#;

#[test]
fn vocabulary_backup_restores_authority_before_rebuilding_postings() {
    let tmp = tempfile::tempdir().unwrap();
    let config = WorkspaceConfig::new(tmp.path().join("workspace")).unwrap();
    let ws = Workspace::open(config.clone()).unwrap();
    let mut term = ws.taxonomy_list().unwrap().into_iter().find(|t| t.id == "T01.01").unwrap();
    term.name = "教师命名".into();
    term.parent_id = Some("T02".into());
    ws.taxonomy_update("T01.01",term.clone()).unwrap();
    let q=ws.question_insert(json!({"source_key":"example","stem_html":"教师示例","reviewed":false,"answer_reviewed":true})).unwrap();
    let mut local=term.clone();
    local.id="local-backup".into();local.name="本地新增词".into();local.aliases.clear();
    ws.taxonomy_create(local).unwrap();
    ws.questions_batch_tag(&serde_json::from_value(json!({"targets":[{"id":q["id"],"expected_revision":q["revision"],"source_key":"example"}],"knowledge":{"add":["local-backup"]}})).unwrap()).unwrap();
    let tagged=ws.question_get(q["id"].as_i64().unwrap()).unwrap();
    let path = tmp.path().join("backup.zip");
    ws.backup_create(&path,|| false).unwrap();
    let backup = ValidatedBackup::open(&mut AbsoluteFile::open(path).unwrap(),tmp.path(),&Validator::default(),||false).unwrap();
    term.active = false;
    ws.taxonomy_update("T01.01",term).unwrap();
    ws.backup_restore(&backup,||false).unwrap();
    let restored = ws.taxonomy_list().unwrap().into_iter().find(|t| t.id=="T01.01").unwrap();
    assert!(restored.active);
    assert_eq!(restored.name,"教师命名");
    assert!(ws.taxonomy_list().unwrap().iter().any(|t|t.id=="local-backup"));
    assert_eq!(ws.question_get(q["id"].as_i64().unwrap()).unwrap(),tagged);
    assert_eq!(tagged["reviewed"],false);assert_eq!(tagged["answer_reviewed"],true);
    assert_eq!(tagged["knowledge"],json!(["本地新增词"]));
    let db = Connection::open(config.database_path()).unwrap();
    assert_eq!(db.query_row("SELECT term_id FROM question_tags WHERE inherited=1",[],|r|r.get::<_,String>(0)).unwrap(),"T02");
}

#[test]
fn restore_repairs_missing_media_and_preserves_damaged_state_for_rescue() {
    let directory = tempfile::tempdir().unwrap();
    let config = WorkspaceConfig::new(directory.path().join("workspace")).unwrap();
    let workspace = Workspace::open(config.clone()).unwrap();
    let backup_path = directory.path().join("healthy.zip");
    workspace.backup_create(&backup_path, || false).unwrap();
    let checked = ValidatedBackup::open(
        &mut AbsoluteFile::open(backup_path).unwrap(), directory.path(), &Validator::default(), || false,
    ).unwrap();
    let filename = format!("{}.png", "b".repeat(64));
    let question = workspace.question_insert(json!({
        "source_key":"fixture:missing-media",
        "stem_html":format!("<img src='/assets/{filename}'>")
    })).unwrap();
    let id = question["id"].as_i64().unwrap();
    let restored = workspace.backup_restore(&checked, || false).unwrap();
    assert!(matches!(workspace.question_get(id), Err(CoreError::NotFound(_))));
    let rescue = restored["previous_backup"]["filename"].as_str().unwrap();
    assert!(rescue.starts_with("before-restore-rescue-"));
    let unpacked = directory.path().join("read-rescue");
    math_bank_core::archive::extract_to_new_directory(
        &mut AbsoluteFile::open(config.recovery_path().join(rescue)).unwrap(),
        &unpacked, math_bank_core::archive::ArchiveLimits::backup(), || false,
    ).unwrap();
    let db = Connection::open(unpacked.join("bank.sqlite3")).unwrap();
    let payload: String = db.query_row("SELECT payload FROM questions WHERE id=?", [id], |row| row.get(0)).unwrap();
    let saved: serde_json::Value = serde_json::from_str(&payload).unwrap();
    assert_eq!(saved["stem_html"], question["stem_html"]);
}

#[test]
fn mistake_practice_backup_roundtrip_preserves_teacher_rows_and_rejects_old_session() {
    let temp = tempfile::tempdir().unwrap();
    let config = WorkspaceConfig::new(temp.path().join("workspace")).unwrap();
    let workspace = Workspace::open(config.clone()).unwrap();
    let mut ids = Vec::new();
    for (key, text) in [("source", "练习原题"), ("candidate", "其他练习")] {
        let q = workspace.question_insert(json!({"source_key":key, "stem_html":text})).unwrap();
        ids.push(q["id"].as_i64().unwrap());
    }
    let mistake = workspace.mistake_create(&json!({"question_id":ids[0],"notes":"保存这份笔记"})).unwrap()["id"].as_i64().unwrap();
    // Reopen a legacy fixture whose questions and personal note predate both version fields.
    drop(workspace);
    let db = Connection::open(config.database_path()).unwrap();
    db.execute("UPDATE questions SET payload=json_remove(payload,'$.revision')", []).unwrap();
    db.execute("UPDATE mistakes SET payload=json_remove(payload,'$.practice_identity')", []).unwrap();
    drop(db);
    let workspace = Workspace::open(config).unwrap();
    let initial = workspace.mistake_practice_list(mistake).unwrap();
    assert_eq!(initial["original_revision"], 1);
    let add = json!({
        "question_id":ids[1], "state":"confirmed", "mistake_token":initial["mistake_token"], "expected_version":0,
        "original_revision":1, "candidate_revision":1, "step":"教师写入的共同步骤",
        "original_scope":"第（2）问", "candidate_scope":"整题",
        "assessment":"full", "error_basis":"学生遗漏的这一步在候选中可以独立练习。",
        "expected_error_context":initial["error_context_token"]
    });
    let saved = workspace.mistake_practice_update(mistake,&add).unwrap();
    assert_eq!(saved["items"][0]["candidate_revision"], 1);
    assert_eq!(saved["items"][0]["assessment"], "full");
    assert_eq!(saved["items"][0]["assessment_stale"], false);
    assert_eq!(saved["items"][0]["question"]["revision"], 1);
    let path = temp.path().join("backup.zip");
    workspace.backup_create(&path, ||false).unwrap();
    let backup = ValidatedBackup::open(&mut AbsoluteFile::open(path).unwrap(), temp.path(), &Validator::default(), ||false).unwrap();
    let old_session = workspace.workspace_session().unwrap();
    workspace.question_delete(ids[1]).unwrap();
    assert_eq!(workspace.mistake_practice_list(mistake).unwrap()["items"][0]["missing"],true);
    workspace.backup_restore(&backup,|| false).unwrap();
    assert!(matches!(workspace.in_session(&old_session, |ws| ws.mistake_practice_update(mistake,&add)),Err(CoreError::WorkspaceSessionChanged)));
    assert_eq!(workspace.mistake_practice_list(mistake).unwrap(),saved);
    assert_eq!(workspace.mistake_get(mistake).unwrap()["notes"],"保存这份笔记");
}

#[test]
fn restored_session_rejects_queued_writes_and_keeps_same_id_records() {
    use std::{sync::{Arc,mpsc},thread,time::Duration};
    let temporary=tempfile::tempdir().unwrap();
    let workspace=Arc::new(Workspace::open(WorkspaceConfig::new(temporary.path().join("workspace")).unwrap()).unwrap());
    let old=workspace.workspace_session().unwrap();
    let (path,_,_,_)=package(temporary.path(),None,b"<svg/>");
    let staged=temporary.path().join("validation");std::fs::create_dir(&staged).unwrap();
    let backup=ValidatedBackup::open(&mut AbsoluteFile::open(path).unwrap(),&staged,&Validator::default(),||false).unwrap();
    let revision=workspace.workspace_revision().unwrap();
    let (entered,ready)=mpsc::channel();let (resume,release)=mpsc::channel();
    let restore_workspace=workspace.clone();let restore_session=old.clone();
    let restore=thread::spawn(move||{
        let mut release=Some(release);
        restore_workspace.backup_restore_in_session(&backup,revision,&restore_session,||{
            if let Some(release)=release.take(){entered.send(()).unwrap();release.recv().unwrap();}false
        }).unwrap()
    });
    ready.recv_timeout(Duration::from_secs(5)).unwrap();
    let (sent,finished)=mpsc::channel();let writer_workspace=workspace.clone();let writer_session=old.clone();
    let writer=thread::spawn(move||{
        let result=writer_workspace.in_session(&writer_session,|workspace|workspace.basket_update(9,&json!({"name":"旧会话覆盖","question_ids":[7]})));
        sent.send(result).unwrap();
    });
    assert!(finished.recv_timeout(Duration::from_millis(80)).is_err(),"queued write must remain behind the restore gate");
    resume.send(()).unwrap();
    let result=restore.join().unwrap();
    assert!(matches!(finished.recv_timeout(Duration::from_secs(5)).unwrap(),Err(CoreError::WorkspaceSessionChanged)));
    writer.join().unwrap();
    let next=workspace.workspace_session().unwrap();assert_ne!(old,next);assert_eq!(result["workspace_session"],next);
    assert_ne!(workspace.basket_get(9).unwrap()["name"],"旧会话覆盖");
    workspace.in_session(&next,|workspace|workspace.basket_update(9,&json!({"name":"新会话保存","question_ids":[7]}))).unwrap();
    assert_eq!(workspace.basket_get(9).unwrap()["name"],"新会话保存");
    assert!(matches!(workspace.backup_restore_in_session(&ValidatedBackup::open(&mut AbsoluteFile::open(temporary.path().join("legacy-v1.zip")).unwrap(),&staged,&Validator::default(),||false).unwrap(),workspace.workspace_revision().unwrap(),&old,||false),Err(CoreError::WorkspaceSessionChanged)));
}

#[test]
fn question_numbers_reserve_legacy_basket_references_and_survive_restore() {
    let directory = tempfile::tempdir().unwrap();
    let config = WorkspaceConfig::new(directory.path().join("bank")).unwrap();
    let workspace = Workspace::open(config.clone()).unwrap();
    let record = |key: &str| json!({"source_key":key,"stem_html":"<p>题干</p>"});
    let first = workspace.question_insert(record("first")).unwrap()["id"].as_i64().unwrap();
    let basket = workspace.basket_create(&json!({"name":"历史卷","question_ids":[first]})).unwrap();
    workspace.question_delete(first).unwrap();
    drop(workspace);
    // Model a pre-upgrade database with only a paper referencing the deleted question.
    let db = Connection::open(config.database_path()).unwrap();
    db.execute("DELETE FROM settings WHERE key='math-bank.question-id-high-water'", []).unwrap();
    drop(db);
    let workspace = Workspace::open(config).unwrap();
    let next = workspace.question_insert(record("next")).unwrap()["id"].as_i64().unwrap();
    assert!(next > first);
    assert_eq!(workspace.basket_get(basket["id"].as_i64().unwrap()).unwrap()["question_ids"], json!([first]));
    workspace.question_delete(next).unwrap();
    let path = directory.path().join("backup.zip");
    workspace.backup_create(&path, || false).unwrap();
    let backup = ValidatedBackup::open(&mut AbsoluteFile::open(path).unwrap(), directory.path(), &Validator::default(), || false).unwrap();
    let restored = Workspace::open(WorkspaceConfig::new(directory.path().join("restored")).unwrap()).unwrap();
    restored.backup_restore(&backup, || false).unwrap();
    assert!(restored.question_insert(record("last")).unwrap()["id"].as_i64().unwrap() > next);
    assert!(matches!(restored.question_get(first), Err(CoreError::NotFound(_))));
}

#[derive(Default)]
struct Validator {
    assets: AtomicUsize,
    originals: AtomicUsize,
    reject_pdf: bool,
}
impl BackupBinaryValidator for Validator {
    fn validate_asset(&self, _: &str, mut file: File) -> Result<(), CoreError> {
        self.assets.fetch_add(1, Ordering::SeqCst);
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        if !bytes.starts_with(b"<svg") {
            return Err(CoreError::InvalidInput(
                "test asset decoder rejected container".into(),
            ));
        }
        Ok(())
    }
    fn validate_original(&self, _: &str, mut file: File) -> Result<(), CoreError> {
        self.originals.fetch_add(1, Ordering::SeqCst);
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        if self.reject_pdf || !bytes.starts_with(b"%PDF-") {
            return Err(CoreError::InvalidInput(
                "test native PDF decoder rejected document".into(),
            ));
        }
        Ok(())
    }
}

fn package(
    directory: &Path,
    html: Option<&str>,
    asset_bytes: &[u8],
) -> (PathBuf, String, originals::OriginalMetadata, Vec<u8>) {
    let source = directory.join("backup-source");
    std::fs::create_dir(&source).unwrap();
    let connection = Connection::open(source.join("bank.sqlite3")).unwrap();
    connection.execute_batch(SCHEMA).unwrap();
    let payload = html
        .map(|html| {
            let mut value: serde_json::Value = serde_json::from_str(PAYLOAD).unwrap();
            value["stem_html"] = html.into();
            value.to_string()
        })
        .unwrap_or_else(|| PAYLOAD.into());
    connection
        .execute("INSERT INTO questions VALUES(7,'restored:q',?)", [&payload])
        .unwrap();
    connection
        .execute(
            "INSERT INTO snapshots VALUES(8,NULL,?)",
            [
                json!({"questions":[{"id":7,"stem_html":"<p>冻结正文</p>"}],"future":true})
                    .to_string(),
            ],
        )
        .unwrap();
    connection
        .execute(
            "INSERT INTO baskets VALUES(9,?)",
            [json!({"question_ids":[7],"personal":{"keep":true}}).to_string()],
        )
        .unwrap();
    drop(connection);
    let asset = format!("assets/{}.svg", hex::encode(Sha256::digest(asset_bytes)));
    std::fs::create_dir(source.join("assets")).unwrap();
    std::fs::write(source.join(&asset), asset_bytes).unwrap();
    let metadata = originals::store_original(
        &source,
        b"%PDF-1.7\nsynthetic raw original; the callback is a test double\n",
    )
    .unwrap();
    let compressed = std::fs::read(source.join(&metadata.stored_file)).unwrap();
    let path = directory.join("legacy-v1.zip");
    let mut zip = zip::ZipWriter::new(File::create(&path).unwrap());
    for (name, bytes) in [
        (
            "manifest.json".to_owned(),
            br#"{"format":"math-bank-backup","version":1}"#.to_vec(),
        ),
        (
            "bank.sqlite3".to_owned(),
            std::fs::read(source.join("bank.sqlite3")).unwrap(),
        ),
        (asset.clone(), asset_bytes.to_vec()),
        (metadata.stored_file.clone(), compressed.clone()),
    ] {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(&bytes).unwrap();
    }
    zip.finish().unwrap();
    (path, asset, metadata, compressed)
}

#[test]
fn six_table_backup_replaces_managed_data_and_retires_only_question_titles()
{
    let temporary = tempfile::tempdir().unwrap();
    let config = WorkspaceConfig::new(temporary.path().join("workspace")).unwrap();
    drop(Workspace::open(config.clone()).unwrap());
    std::fs::create_dir(config.root().join("private")).unwrap();
    std::fs::write(config.root().join("private/keep.txt"), b"private").unwrap();
    std::fs::write(config.exports_path().join("keep.txt"), b"export").unwrap();
    std::fs::write(
        config.assets_path().join(format!("{}.svg", "a".repeat(64))),
        b"old approved bytes",
    )
    .unwrap();
    let bytes = b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>";
    let (path, asset, metadata, compressed) = package(temporary.path(), None, bytes);
    let validator = Validator::default();
    let staged = temporary.path().join("validation");
    std::fs::create_dir(&staged).unwrap();
    let backup = ValidatedBackup::open(
        &mut AbsoluteFile::open(&path).unwrap(),
        &staged,
        &validator,
        || false,
    )
    .unwrap();
    assert!(backup.summary().restore_ready);
    assert!(
        !backup
            .summary()
            .requires_question_content_semantic_validation
    );
    assert!(backup.summary().legacy_without_datasets);
    assert_eq!(validator.assets.load(Ordering::SeqCst), 1);
    assert_eq!(validator.originals.load(Ordering::SeqCst), 1);
    let source_before = std::fs::read(temporary.path().join("backup-source/bank.sqlite3")).unwrap();
    let result = apply_closed(&config, &backup, || false).unwrap();
    assert_eq!(result["ok"], true);
    recover_before_open(&config).unwrap();
    let workspace = Workspace::open(config.clone()).unwrap();
    assert_eq!(workspace.question_get(7).unwrap()["notes"], "个人笔记");
    let connection = Connection::open(config.database_path()).unwrap();
    let payload: String = connection
        .query_row("SELECT payload FROM questions WHERE id=7", [], |row| {
            row.get(0)
        })
        .unwrap();
    let mut expected:serde_json::Value=serde_json::from_str(PAYLOAD).unwrap();
    expected.as_object_mut().unwrap().remove("title");
    assert_eq!(serde_json::from_str::<serde_json::Value>(&payload).unwrap(),expected);
    assert_eq!(std::fs::read(config.root().join(&asset)).unwrap(), bytes);
    assert_eq!(
        std::fs::read(config.root().join(&metadata.stored_file)).unwrap(),
        compressed
    );
    assert_eq!(
        originals::read_original(config.root(), &metadata, metadata.size).unwrap(),
        b"%PDF-1.7\nsynthetic raw original; the callback is a test double\n"
    );
    assert_eq!(
        std::fs::read(config.root().join("private/keep.txt")).unwrap(),
        b"private"
    );
    assert_eq!(
        std::fs::read(config.exports_path().join("keep.txt")).unwrap(),
        b"export"
    );
    assert!(
        !config
            .assets_path()
            .join(format!("{}.svg", "a".repeat(64)))
            .exists()
    );
    assert_eq!(
        std::fs::read(temporary.path().join("backup-source/bank.sqlite3")).unwrap(),
        source_before
    );
}

#[test]
fn live_workspace_restore_reopens_same_object_and_retains_exclusive_lock_and_previous_backup() {
    let directory=tempfile::tempdir().unwrap();
    let config=WorkspaceConfig::new(directory.path().join("在线 工作区")).unwrap();
    let workspace=Workspace::open(config.clone()).unwrap();
    let old=workspace.question_insert(json!({"source_key":"old:q","title":"恢复前","stem_html":"<p>旧库</p>","revision":1})).unwrap();
    let _=workspace.catalog_get().unwrap();
    let (path,_,_,_)=package(directory.path(),None,b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>");
    let stage=directory.path().join("validation");std::fs::create_dir(&stage).unwrap();
    let backup=ValidatedBackup::open(&mut AbsoluteFile::open(&path).unwrap(),&stage,&Validator::default(),||false).unwrap();
    let result=workspace.backup_restore(&backup,||false).unwrap();
    assert_eq!(result["ok"],true);
    assert_eq!(workspace.question_get(7).unwrap()["notes"],"个人笔记");
    assert!(workspace.question_get(old["id"].as_i64().unwrap()).is_err());
    assert_eq!(workspace.metadata().unwrap()["counts"]["questions"],1);
    assert!(matches!(Workspace::open(config.clone()),Err(CoreError::WorkspaceInUse)));
    let previous=config.recovery_path().join(result["previous_backup"]["filename"].as_str().unwrap());
    assert!(previous.is_file());
    let mut updated=serde_json::Map::new();updated.insert("notes".into(),json!("恢复后可继续编辑"));
    workspace.question_update(7,4,updated).unwrap();
    drop(workspace);
    let reopened=Workspace::open(config.clone()).unwrap().with_backup_validator(std::sync::Arc::new(Validator::default()));
    assert_eq!(reopened.question_get(7).unwrap()["notes"],"恢复后可继续编辑");
    for _ in 0..2 {
        let stage_more = directory.path().join("validation-more");
        let _ = std::fs::remove_dir_all(&stage_more);
        std::fs::create_dir(&stage_more).unwrap();
        let backup_more = ValidatedBackup::open(&mut AbsoluteFile::open(&path).unwrap(), &stage_more, &Validator::default(), || false).unwrap();
        reopened.backup_restore(&backup_more, || false).unwrap();
    }
    let recovery_zips: Vec<_> = std::fs::read_dir(config.recovery_path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with("before-restore-") && name.ends_with(".zip"))
        .collect();
    assert_eq!(recovery_zips.len(), 2);
}

#[test]
fn restore_previews_are_read_only_workspace_bound_and_stale_edits_require_a_new_preview() {
    let directory=tempfile::tempdir().unwrap();
    let config=WorkspaceConfig::new(directory.path().join("workspace")).unwrap();
    let workspace=Workspace::open(config.clone()).unwrap();
    let (path,_,_,_)=package(directory.path(),None,b"<svg/>");
    let stage=directory.path().join("validation");std::fs::create_dir(&stage).unwrap();
    let previews=math_bank_core::backup_previews::BackupRestores::new(&stage).unwrap();
    let preview=previews.preview(&workspace,&mut AbsoluteFile::open(&path).unwrap(),&Validator::default(),||false).unwrap();
    assert_eq!(preview["counts"]["questions"],1);
    assert_eq!(preview["counts"]["assets"],1);
    assert_eq!(preview["counts"]["originals"],1);
    assert_eq!(workspace.metadata().unwrap()["counts"]["questions"],0);
    let token=preview["preview_id"].as_str().unwrap();
    let other=Workspace::open(WorkspaceConfig::new(directory.path().join("other")).unwrap()).unwrap();
    assert!(previews.apply(&other,token,||false).is_err());
    let local=workspace.question_insert(json!({"source_key":"local:q","title":"预览后的新编辑","stem_html":"<p>必须保留</p>"})).unwrap();
    assert!(matches!(previews.apply(&workspace,token,||false),Err(CoreError::CourseVersionConflict(_))));
    assert_eq!(workspace.question_get(local["id"].as_i64().unwrap()).unwrap(),local);
    previews.cancel(token).unwrap();
    assert!(previews.apply(&workspace,token,||false).is_err());
    let preview=previews.preview(&workspace,&mut AbsoluteFile::open(&path).unwrap(),&Validator::default(),||false).unwrap();
    assert_eq!(previews.apply(&workspace,preview["preview_id"].as_str().unwrap(),||false).unwrap()["ok"],true);
    assert_eq!(workspace.question_get(7).unwrap()["notes"],"个人笔记");
}

#[test]
fn startup_rolls_back_every_interrupted_rename_boundary_before_recreating_managed_directories() {
    for (old_moved,new_installed) in [(0,0),(1,0),(2,0),(3,0),(3,1),(3,2),(3,3)] {
        let directory=tempfile::tempdir().unwrap();
        let config=WorkspaceConfig::new(directory.path().join("workspace")).unwrap();
        drop(Workspace::open(config.clone()).unwrap());
        std::fs::write(config.assets_path().join("old-marker"),b"old").unwrap();
        let token=format!("restore-{}","b".repeat(32));
        let stage=config.root().join(".backup-restores").join(&token);
        std::fs::create_dir_all(stage.join("old")).unwrap();
        std::fs::create_dir_all(stage.join("new/assets")).unwrap();
        std::fs::create_dir_all(stage.join("new/originals")).unwrap();
        std::fs::write(stage.join("new/bank.sqlite3"),b"incomplete candidate only for rollback").unwrap();
        std::fs::write(stage.join("new/assets/new-marker"),b"new").unwrap();
        std::fs::write(stage.join("journal.json"),json!({"version":1,"token":token,"phase":"installing"}).to_string()).unwrap();
        let names=["bank.sqlite3","assets","originals"];
        for name in &names[..old_moved] { std::fs::rename(config.root().join(name),stage.join("old").join(name)).unwrap(); }
        for name in &names[..new_installed] { std::fs::rename(stage.join("new").join(name),config.root().join(name)).unwrap(); }
        let workspace=Workspace::open(config.clone()).unwrap();
        assert_eq!(workspace.metadata().unwrap()["counts"]["questions"],0,"{old_moved}/{new_installed}");
        assert_eq!(std::fs::read(config.assets_path().join("old-marker")).unwrap(),b"old");
        assert!(!config.assets_path().join("new-marker").exists());
        assert!(!stage.exists());
    }
}

#[test]
fn committed_journal_with_missing_new_database_must_preserve_the_old_recovery_copy() {
    let directory=tempfile::tempdir().unwrap();
    let config=WorkspaceConfig::new(directory.path().join("workspace")).unwrap();
    drop(Workspace::open(config.clone()).unwrap());
    let token=format!("restore-{}","c".repeat(32));
    let stage=config.root().join(".backup-restores").join(&token);
    std::fs::create_dir_all(stage.join("old")).unwrap();
    std::fs::create_dir_all(stage.join("new")).unwrap();
    std::fs::rename(config.database_path(),stage.join("old/bank.sqlite3")).unwrap();
    std::fs::write(stage.join("journal.json"),json!({"version":1,"token":token,"phase":"committed"}).to_string()).unwrap();
    assert!(recover_before_open(&config).is_err());
    assert!(stage.join("old/bank.sqlite3").is_file());
    assert!(Workspace::open(config.clone()).is_err());
    assert!(!config.database_path().exists());
}

#[test]
fn validation_rejects_executable_html_damaged_assets_and_pdf_failure_before_live_changes() {
    for (html,asset,reject_pdf) in [(Some("<p onclick=\"bad()\">恶意</p>"),b"<svg/>".as_slice(),false),(None,b"damaged image".as_slice(),false),(None,b"<svg/>".as_slice(),true)] {
        let directory=tempfile::tempdir().unwrap();
        let config=WorkspaceConfig::new(directory.path().join("workspace")).unwrap();
        let workspace=Workspace::open(config.clone()).unwrap();
        let revision=workspace.workspace_revision().unwrap();
        let (path,_,_,_)=package(directory.path(),html,asset);
        let stage=directory.path().join("validation");std::fs::create_dir(&stage).unwrap();
        let validator=Validator{reject_pdf,..Default::default()};
        assert!(ValidatedBackup::open(&mut AbsoluteFile::open(path).unwrap(),&stage,&validator,||false).is_err());
        assert_eq!(workspace.workspace_revision().unwrap(),revision);
        assert_eq!(workspace.metadata().unwrap()["counts"]["questions"],0);
        assert_eq!(std::fs::read_dir(&stage).unwrap().count(),0);
    }
}

#[cfg(windows)]
#[test]
fn failed_live_directory_switch_reopens_complete_old_workspace_and_can_retry() {
    let directory=tempfile::tempdir().unwrap();
    let config=WorkspaceConfig::new(directory.path().join("workspace")).unwrap();
    let workspace=Workspace::open(config.clone()).unwrap().with_backup_validator(std::sync::Arc::new(Validator::default()));
    let original=workspace.question_insert(json!({"source_key":"old:q","title":"旧库保持","stem_html":"<p>原正文</p>"})).unwrap();
    let old_bytes = b"<svg xmlns=\"http://www.w3.org/2000/svg\"><title>Original</title></svg>";
    let old_asset=config.assets_path().join("approved.svg");std::fs::write(&old_asset,old_bytes).unwrap();
    let pin=AbsoluteFile::open(&old_asset).unwrap();
    let (path,_,_,_)=package(directory.path(),None,b"<svg/>");
    let stage=directory.path().join("validation");std::fs::create_dir(&stage).unwrap();
    let backup=ValidatedBackup::open(&mut AbsoluteFile::open(&path).unwrap(),&stage,&Validator::default(),||false).unwrap();
    // Use a managed hash name so the pre-restore v1 snapshot is itself valid.
    drop(pin);
    let valid_name=config.assets_path().join(format!("{}.svg",hex::encode(Sha256::digest(old_bytes))));
    std::fs::rename(&old_asset,&valid_name).unwrap();
    let pin=AbsoluteFile::open(&valid_name).unwrap();
    assert!(workspace.backup_restore(&backup,||false).is_err());
    assert_eq!(workspace.question_get(original["id"].as_i64().unwrap()).unwrap(),original);
    assert_eq!(std::fs::read(&valid_name).unwrap(),old_bytes);
    drop(pin);
    assert_eq!(workspace.backup_restore(&backup,||false).unwrap()["ok"],true);
    assert_eq!(workspace.question_get(7).unwrap()["notes"],"个人笔记");
}

#[test]
fn curriculum_authority_backup_restores_bindings_and_rebuilds_only_derived_indices() {
    let tmp=tempfile::tempdir().unwrap();let config=WorkspaceConfig::new(tmp.path().join("workspace")).unwrap();let ws=Workspace::open(config.clone()).unwrap();
    let q=ws.question_insert(json!({"source_key":"curriculum-test","stem_html":"<p>教材归位测试</p>","lesson":"周末作业","knowledge":["T01"],"answer_reviewed":true})).unwrap();let id=q["id"].as_i64().unwrap();
    let place=|revision,node|ws.curriculum_place(&serde_json::from_value(json!({"targets":[{"id":id,"source_key":q["source_key"],"expected_revision":q["revision"],"expected_binding_revision":revision}],"scope":"整题","node_ids":[node]})).unwrap()).unwrap();
    place(0,"pep:8a:practice94");let before=ws.curriculum_question(id).unwrap();let path=tmp.path().join("curriculum.zip");ws.backup_create(&path,||false).unwrap();
    let backup=ValidatedBackup::open(&mut AbsoluteFile::open(path).unwrap(),tmp.path(),&Validator::default(),||false).unwrap();place(1,"pep:8b:20.1");ws.backup_restore(&backup,||false).unwrap();
    assert_eq!(ws.curriculum_question(id).unwrap(),before);assert_eq!(ws.question_get(id).unwrap(),q);
    let db=Connection::open(config.database_path()).unwrap();assert_eq!(db.query_row::<String,_,_>("SELECT node_id FROM question_curriculum WHERE question_id=?",[id],|r|r.get(0)).unwrap(),"pep:8a:practice94");
}
