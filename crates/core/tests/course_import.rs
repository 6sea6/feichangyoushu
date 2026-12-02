use math_bank_core::{CoreError, Workspace, WorkspaceConfig, archive::AbsoluteFile, course_import::CourseImports, course_package::CourseBinaryValidator};
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{fs::File, io::{Read, Write}, path::{Path, PathBuf}};
use tempfile::TempDir;
use zip::{ZipWriter, write::SimpleFileOptions};

struct StructuralTestValidator;
#[test]
fn imported_visual_lines_normalize_current_prose_and_retain_source_evidence(){
    let mut source=manifest(1);
    let html="<p class=\"transcribed-line\">条件中的平</p><p class=\"transcribed-line\">移满足要求.选择(▲)，填_____▲.</p><p class=\"transcribed-line\">(1)第一小问.</p><p class=\"transcribed-line\">(2)第二小问.</p>";
    source["questions"][0]["pages"][0]["html"]=html.into();
    let records=math_bank_core::course_merge::records(&source,"2026-10-30T00:00:00Z").unwrap();
    assert!(records[0]["stem_html"].as_str().unwrap().contains("条件中的平移满足要求."));
    assert_eq!(records[0]["pages"][0]["html"].as_str().unwrap().matches("<p ").count(),3);
    assert_eq!(records[0]["source_pages"][0]["html"],format!("<div class=\"qtext\">{html}</div>"));
    assert!(!records[0]["stem_html"].as_str().unwrap().contains('▲'));
    assert!(records[0]["stem_html"].as_str().unwrap().contains("answer-parentheses"));
}

#[test]
fn package_checks_renderer_compatibility_before_import_for_all_formula_sources() {
    struct RejectFormula;
    impl CourseBinaryValidator for RejectFormula {
        fn validate_asset(&self,_:&str,_:File)->Result<(),CoreError>{Ok(())}
        fn validate_original(&self,_:&str,_:File)->Result<(),CoreError>{Ok(())}
        fn validate_formula_html(&self,source:&str)->Result<(),CoreError>{
            if source.contains("拒绝公式"){Err(CoreError::InvalidInput("公式能力不匹配".into()))}else{Ok(())}
        }
    }
    let temp=TempDir::new().unwrap();
    for part in ["page","answer"] {
        let mut doc=manifest(1);
        match part {
            "page"=>doc["questions"][1]["pages"][0]["html"]=json!("<p>拒绝公式</p>"),
            _=>doc["questions"][1]["answer_html"]=json!("<p>拒绝公式</p>"),
        }
        let path=write_zip(temp.path(),&format!("{part}.zip"),&doc,&[]);
        let mut file=AbsoluteFile::open(path).unwrap();
        let error=match math_bank_core::course_package::ValidatedCoursePackage::open(&mut file,temp.path(),&RejectFormula,||false){Ok(_)=>panic!("unsupported formula accepted"),Err(e)=>e.to_string()};
        assert!(error.contains("q2")&&error.contains("12")&&error.contains("公式能力不匹配"),"{error}");
    }
}

impl math_bank_core::backup_restore::BackupBinaryValidator for StructuralTestValidator {
    fn validate_asset(&self, path: &str, file: File) -> Result<(), CoreError> {
        CourseBinaryValidator::validate_asset(self, path, file)
    }
    fn validate_original(&self, path: &str, file: File) -> Result<(), CoreError> {
        CourseBinaryValidator::validate_original(self, path, file)
    }
}
impl CourseBinaryValidator for StructuralTestValidator {
    fn validate_asset(&self, _: &str, mut file: File) -> Result<(), CoreError> {
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        assert!(bytes.starts_with(b"<svg"));
        Ok(())
    }
    fn validate_original(&self, _: &str, _: File) -> Result<(), CoreError> {
        Err(CoreError::InvalidInput("本核心测试不接受未做PDFium校验的原稿".into()))
    }
}

fn manifest(revision: u64) -> Value {
    json!({"format":"math-bank-course","version":3,"course":{"id":"synthetic","title":"独立合成课程","revision":revision},"chapters":[{"id":"ch1","title":"第一章","lessons":[{"id":"le1","title":"第一课","sections":[{"id":"se1","title":"选择题","question_ids":["q1","q2"]}]}]}],"questions":[{"id":"q1","source_key":"course:synthetic:q1","number":"11","pages":[{"id":"p1","html":"<p>条件一</p>"}],"knowledge":["分式"],"difficulty":2},{"id":"q2","source_key":"course:synthetic:q2","number":"12","pages":[{"id":"p2","html":"<p>条件二</p>"}],"knowledge":["分式"],"difficulty":4}],"assets":[],"originals":[]})
}

fn write_zip(directory: &Path, name: &str, manifest: &Value, binaries: &[(&str, &[u8])]) -> PathBuf {
    let path = directory.join(name);
    let mut archive = ZipWriter::new(File::create(&path).unwrap());
    archive.start_file("manifest.json",SimpleFileOptions::default()).unwrap();
    archive.write_all(serde_json::to_string(manifest).unwrap().as_bytes()).unwrap();
    for (name,bytes) in binaries {
        archive.start_file(*name,SimpleFileOptions::default()).unwrap();
        archive.write_all(bytes).unwrap();
    }
    archive.finish().unwrap();
    path
}

fn setup() -> (TempDir,Workspace,CourseImports) {
    let directory = tempfile::tempdir().unwrap();
    let workspace = Workspace::open(WorkspaceConfig::new(directory.path().join("独立 工作区")).unwrap()).unwrap().with_backup_validator(std::sync::Arc::new(StructuralTestValidator));
    let staging = directory.path().join("cache");
    std::fs::create_dir(&staging).unwrap();
    let imports = CourseImports::new(staging).unwrap();
    (directory,workspace,imports)
}

fn preview(imports: &CourseImports,workspace:&Workspace,path:&Path)->Value {
    imports.preview(workspace,&mut AbsoluteFile::open(path).unwrap(),&StructuralTestValidator,||false).unwrap()
}

fn apply(imports:&CourseImports,workspace:&Workspace,preview:&Value,selected:&[String])->Value {
    imports.apply(workspace,preview["preview_id"].as_str().unwrap(),selected,||false).unwrap()
}

#[test]
fn checked_records_and_projected_preview_match_full_input_with_unrelated_questions() {
    use math_bank_core::{course_catalog, course_merge, course_package::ValidatedCoursePackage};
    let (directory,workspace,imports)=setup();
    let original=manifest(1);
    let path=write_zip(directory.path(),"initial.zip",&original,&[]);
    let checked=ValidatedCoursePackage::open(&mut AbsoluteFile::open(&path).unwrap(),directory.path(),&StructuralTestValidator,||false).unwrap();
    assert_eq!(checked.records("fixed time").unwrap(),course_merge::records(&original,"fixed time").unwrap());
    let mut invalid=original.clone();invalid["questions"][0]["pages"][0]["html"]="<script>bad()</script>".into();
    assert!(course_merge::records(&invalid,"fixed time").is_err());
    let invalid_path=write_zip(directory.path(),"invalid.zip",&invalid,&[]);
    assert!(ValidatedCoursePackage::open(&mut AbsoluteFile::open(invalid_path).unwrap(),directory.path(),&StructuralTestValidator,||false).is_err());
    let saved=apply(&imports,&workspace,&preview(&imports,&workspace,&path),&[]);
    let unrelated=workspace.question_insert(json!({"source_key":"manual:unrelated","stem_html":"<p>不参与修订的长正文</p>".repeat(1000),"revision":1,"group":"另一来源","chapter":"章","lesson":"课时","notes":"私人笔记"})).unwrap();
    let db = Connection::open(workspace.config().database_path()).unwrap();
    let id = saved["question_ids"][0].as_i64().unwrap();
    assert_eq!(db.query_row("SELECT term_id FROM question_tags WHERE question_id=? AND inherited=0",[id],|r|r.get::<_,String>(0)).unwrap(),"T05");
    let mut changed=manifest(2);
    changed["chapters"][0]["lessons"][0]["sections"][0]["question_ids"]=json!(["q1"]);
    changed["questions"].as_array_mut().unwrap().truncate(1);
    changed["questions"][0]["pages"][0]["html"]="<p>修订条件</p>".into();
    let path=write_zip(directory.path(),"one-question.zip",&changed,&[]);
    let result=preview(&imports,&workspace,&path);
    let mut full=saved["question_ids"].as_array().unwrap().iter().map(|id|workspace.question_get(id.as_i64().unwrap()).unwrap()).collect::<Vec<_>>();
    full.push(unrelated.clone());
    assert_eq!(result["structure"],course_catalog::preview_structure(&full,result["changes"].as_array().unwrap()).unwrap());
    assert_eq!(result["structure"]["before_questions"],3);
    assert_eq!(result["structure"]["after_questions"],3);
    assert_eq!(result["counts"]["updated"],1);
    apply(&imports,&workspace,&result,&[]);
    assert_eq!(db.query_row("SELECT tf FROM question_postings WHERE question_id=? AND term='修订'",[id],|r|r.get::<_,i64>(0)).unwrap(),1);
    assert_eq!(workspace.question_get(unrelated["id"].as_i64().unwrap()).unwrap(),unrelated);
    assert_eq!(workspace.question_get(saved["question_ids"][1].as_i64().unwrap()).unwrap(),full[1]);
}

#[test]
fn stable_identity_survives_package_rename_and_reports_stages() {
    let (directory,workspace,imports)=setup();
    let mut original=manifest(1);
    let canonical="math-weekend-and-lesson-practice-20261012:weekend-homework";
    original["course"]["id"]="historical-fixture".into();
    for question in original["questions"].as_array_mut().unwrap(){question["source_key"]=format!("{canonical}:{}",question["id"].as_str().unwrap()).into();}
    let path=write_zip(directory.path(),"original.zip",&original,&[]);
    let saved=apply(&imports,&workspace,&preview(&imports,&workspace,&path),&[]);
    let mut revised=manifest(2);revised["course"]["id"]="renamed-library".into();for q in revised["questions"].as_array_mut().unwrap(){q["source_key"]=format!("{canonical}:{}",q["id"].as_str().unwrap()).into();}revised["questions"][0]["pages"][0]["html"]="<p>修正一个条件</p>".into();
    let path=write_zip(directory.path(),"revised.zip",&revised,&[]);
    let mut stages=Vec::new();let result=imports.preview_with_progress(&workspace,&mut AbsoluteFile::open(path).unwrap(),&StructuralTestValidator,||false,&mut|stage,percent|stages.push((stage.to_owned(),percent))).unwrap();
    assert_eq!(result["counts"]["new"],0);
    assert!(result["changes"].as_array().unwrap().iter().all(|q|saved["question_ids"].as_array().unwrap().contains(&q["id"])));
    assert!(stages.windows(2).all(|pair|pair[0].1<=pair[1].1));
    for name in ["解压", "题目", "目录"]{assert!(stages.iter().any(|(stage,_)|stage.contains(name)));}
    assert_eq!(workspace.metadata().unwrap()["counts"]["questions"],2);
}

#[test]
fn progress_callbacks_can_persist_tasks_and_reenter_the_preview_cache(){
    use std::{sync::{Arc,mpsc},thread,time::Duration};
    let (directory,workspace,imports)=setup();
    let workspace=Arc::new(workspace);let imports=Arc::new(imports);
    let task=workspace.task_create("package_preview",json!({})).unwrap();
    let task_id=task["task_id"].as_str().unwrap().to_owned();
    let path=write_zip(directory.path(),"progress.zip",&manifest(1),&[]);
    let(mut workers,mut blocked,mut stages)=(Vec::new(),Vec::new(),Vec::new());
    let result=imports.preview_with_progress(&workspace,&mut AbsoluteFile::open(path).unwrap(),&StructuralTestValidator,||false,&mut|stage,percent|{
        stages.push(percent);
        let workspace=workspace.clone();let imports=imports.clone();let id=task_id.clone();let stage=stage.to_owned();
        let(tx,rx)=mpsc::channel();
        workers.push(thread::spawn(move||{
            // Desktop progress writes to jobs using the same Workspace. Also
            // exercise a public callback re-entering the preview manager.
            let result=workspace.task_update(&id,"running",&stage,percent,true,None).and_then(|_|imports.cancel("no-cached-preview"));
            let _=tx.send(result);
        }));
        // A bounded wait detects a lock held across the callback without
        // hanging the test runner; timed-out workers join after preview returns.
        match rx.recv_timeout(Duration::from_secs(2)){
            Ok(result)=>result.unwrap(),
            Err(mpsc::RecvTimeoutError::Timeout)=>blocked.push(percent),
            Err(error)=>panic!("progress worker failed: {error}"),
        }
    }).unwrap();
    for worker in workers{worker.join().unwrap();}
    assert!(blocked.is_empty(),"progress callbacks blocked by internal locks at {blocked:?}");
    assert!(stages.windows(2).all(|pair|pair[0]<=pair[1]));
    assert_eq!(result["counts"]["new"],2);assert_eq!(stages.last(),Some(&98));
    assert_eq!(workspace.workspace_revision().unwrap(),0);
    assert_eq!(workspace.metadata().unwrap()["counts"]["questions"],0);
    imports.cancel(result["preview_id"].as_str().unwrap()).unwrap();
    workspace.task_update(&task_id,"succeeded","预览完成",100,false,None).unwrap();
    assert!(workspace.active_tasks_list().unwrap().is_empty());
}

#[test]
fn first_repeat_and_backup_are_real_database_transactions_without_preview_writes() {
    let (directory,workspace,imports) = setup();
    let path = write_zip(directory.path(),"课程 一.zip",&manifest(1),&[]);
    let result = preview(&imports,&workspace,&path);
    assert_eq!(result["counts"],json!({"new":2,"updated":0,"unchanged":0,"conflicts":0}));
    assert_eq!(workspace.workspace_revision().unwrap(),0);
    assert_eq!(workspace.metadata().unwrap()["counts"]["questions"],0);
    let saved = apply(&imports,&workspace,&result,&[]);
    assert_eq!(saved["new"],2);
    let identity = saved["question_ids"][0].as_i64().unwrap();
    assert_eq!(workspace.question_get(identity).unwrap()["revision"],1);
    let backup_path = workspace.config().recovery_path().join(saved["previous_backup"]["filename"].as_str().unwrap());
    let stage = directory.path().join("backup-readback");
    math_bank_core::archive::extract_to_new_directory(&mut AbsoluteFile::open(backup_path).unwrap(),&stage,math_bank_core::archive::ArchiveLimits::backup(),||false).unwrap();
    let backup = math_bank_core::backup_validation::validate_staged_v1(&stage,&Default::default()).unwrap();
    assert_eq!(backup.table_counts["questions"],0);
    assert!(backup.ordinary_indexes.is_empty());
    let repeated = preview(&imports,&workspace,&path);
    assert_eq!(repeated["counts"]["unchanged"],2);
    let saved_again = apply(&imports,&workspace,&repeated,&[]);
    assert_eq!(saved_again["new"],0);
    assert_eq!(saved_again["question_ids"],saved["question_ids"]);
    assert_eq!(workspace.question_get(identity).unwrap()["revision"],1);
}

#[test]
fn local_conflict_pending_adoption_missing_questions_and_unknown_dataset_fields_survive() {
    let (directory,workspace,imports) = setup();
    let first_path = write_zip(directory.path(),"first.zip",&manifest(1),&[]);
    let saved = apply(&imports,&workspace,&preview(&imports,&workspace,&first_path),&[]);
    let identity = saved["question_ids"][0].as_i64().unwrap();
    workspace.question_update(identity,1,json!({"stem_html":"<p>本地正文</p>","notes":"个人笔记"}).as_object().unwrap().clone()).unwrap();
    let connection = Connection::open(workspace.config().database_path()).unwrap();
    let payload:String = connection.query_row("SELECT payload FROM datasets WHERE id='synthetic'",[],|row|row.get(0)).unwrap();
    let mut dataset:Value=serde_json::from_str(&payload).unwrap();
    dataset["future_private"] = json!({"保留":[null,3.5]});
    connection.execute("UPDATE datasets SET payload=?",[serde_json::to_string(&dataset).unwrap()]).unwrap();
    let mut updated = manifest(2);
    updated["questions"][0]["pages"][0]["html"] = "<p>上游正文</p>".into();
    updated["questions"].as_array_mut().unwrap().pop();
    updated["chapters"][0]["lessons"][0]["sections"][0]["question_ids"] = json!(["q1"]);
    let path = write_zip(directory.path(),"second.zip",&updated,&[]);
    let second = preview(&imports,&workspace,&path);
    assert_eq!(second["counts"]["conflicts"],1);
    let saved = apply(&imports,&workspace,&second,&[]);
    assert_eq!(saved["kept_local"],1);
    let kept = workspace.question_get(identity).unwrap();
    assert_eq!(kept["stem_html"],"<p>本地正文</p>");
    assert!(kept.get("title").is_none());
    assert_eq!(kept["notes"],"个人笔记");
    assert_eq!(workspace.metadata().unwrap()["counts"]["questions"],2);
    let retry = preview(&imports,&workspace,&path);
    assert_eq!(retry["counts"]["conflicts"],1);
    apply(&imports,&workspace,&retry,&["course:synthetic:q1".into()]);
    let adopted = workspace.question_get(identity).unwrap();
    assert!(adopted["stem_html"].as_str().unwrap().contains("<p>上游正文</p>"));
    assert!(adopted.get("title").is_none());
    assert_eq!(adopted["notes"],"个人笔记");
    let payload:String = connection.query_row("SELECT payload FROM datasets",[],|row|row.get(0)).unwrap();
    let dataset:Value=serde_json::from_str(&payload).unwrap();
    assert_eq!(dataset["future_private"],json!({"保留":[null,3.5]}));
    assert_eq!(dataset["chapters"][0]["lessons"][0]["sections"][0]["question_ids"],json!(["q1","q2"]));
    assert!(imports.preview(&workspace,&mut AbsoluteFile::open(first_path).unwrap(),&StructuralTestValidator,||false).is_err());
    let mut altered = updated;
    altered["questions"][0]["title"]="同版不同内容".into();
    let altered = write_zip(directory.path(),"same-revision-different.zip",&altered,&[]);
    assert!(imports.preview(&workspace,&mut AbsoluteFile::open(altered).unwrap(),&StructuralTestValidator,||false).is_err());
}

#[test]
fn stale_question_full_payload_and_first_dataset_race_cannot_overwrite() {
    let (directory,workspace,imports) = setup();
    let path = write_zip(directory.path(),"course.zip",&manifest(1),&[]);
    let first = preview(&imports,&workspace,&path);
    let second = preview(&imports,&workspace,&path);
    apply(&imports,&workspace,&first,&[]);
    assert!(matches!(imports.apply(&workspace,second["preview_id"].as_str().unwrap(),&[],||false),Err(CoreError::CourseVersionConflict(_))));
    imports.cancel(second["preview_id"].as_str().unwrap()).unwrap();
    let stale = preview(&imports,&workspace,&path);
    let identity = stale["changes"][0]["id"].as_i64().unwrap();
    let connection=Connection::open(workspace.config().database_path()).unwrap();
    let mut record=workspace.question_get(identity).unwrap();
    record.as_object_mut().unwrap().remove("id");
    record["new_unknown_without_revision"] = true.into();
    connection.execute("UPDATE questions SET payload=? WHERE id=?",params![serde_json::to_string(&record).unwrap(),identity]).unwrap();
    assert!(matches!(imports.apply(&workspace,stale["preview_id"].as_str().unwrap(),&[],||false),Err(CoreError::CourseVersionConflict(_))));
    assert_eq!(workspace.question_get(identity).unwrap()["new_unknown_without_revision"],true);
}

#[test]
fn immutable_asset_publication_rolls_back_after_question_and_projection_writes() {
    let (directory,workspace,imports) = setup();
    let svg = b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"20\" height=\"20\"><rect width=\"10\" height=\"10\"/></svg>";
    let digest=hex::encode(Sha256::digest(svg));
    let name=format!("assets/{digest}.svg");
    let mut document=manifest(1);
    document["assets"]=json!([{"id":"a1","file":name,"approved_revision":1}]);
    document["questions"][0]["pages"][0]["figures"]=json!([{"id":"f1","asset_id":"a1","src":format!("/{name}")}]);
    let path=write_zip(directory.path(),"with-asset.zip",&document,&[(&name,svg)]);
    let preview=preview(&imports,&workspace,&path);
    let connection=Connection::open(workspace.config().database_path()).unwrap();
    connection.execute_batch("ALTER TABLE workspace_meta RENAME TO old_meta; CREATE TABLE workspace_meta(key TEXT PRIMARY KEY,value TEXT CHECK(key!='revision' OR value!='1')); INSERT INTO workspace_meta SELECT * FROM old_meta; DROP TABLE old_meta;").unwrap();
    assert!(imports.apply(&workspace,preview["preview_id"].as_str().unwrap(),&[],||false).is_err());
    assert_eq!(workspace.metadata().unwrap()["counts"]["questions"],0);
    assert!(!workspace.config().root().join(&name).exists());
    assert_eq!(std::fs::read_dir(workspace.config().root().join(".course-imports")).unwrap().count(),0);
    let count:i64=connection.query_row("SELECT COUNT(*) FROM datasets",[],|row|row.get(0)).unwrap();
    assert_eq!(count,0);
    connection.execute_batch("ALTER TABLE workspace_meta RENAME TO old_meta; CREATE TABLE workspace_meta(key TEXT PRIMARY KEY,value TEXT); INSERT INTO workspace_meta SELECT * FROM old_meta; DROP TABLE old_meta;").unwrap();
    apply(&imports,&workspace,&preview,&[]);
    assert_eq!(std::fs::read(workspace.config().root().join(name)).unwrap(),svg);
}

#[test]
fn bad_binaries_invalid_choices_cancellation_and_bounded_cache_do_not_write() {
    let (directory,workspace,imports)=setup();
    let path=write_zip(directory.path(),"course.zip",&manifest(1),&[]);
    assert!(matches!(imports.preview(&workspace,&mut AbsoluteFile::open(&path).unwrap(),&StructuralTestValidator,||true),Err(CoreError::Cancelled)));
    let first=preview(&imports,&workspace,&path);
    assert!(imports.apply(&workspace,first["preview_id"].as_str().unwrap(),&["course:synthetic:q1".into()],||false).is_err());
    assert!(matches!(imports.apply(&workspace,first["preview_id"].as_str().unwrap(),&[],||true),Err(CoreError::Cancelled)));
    let second=preview(&imports,&workspace,&path);
    assert!(imports.preview(&workspace,&mut AbsoluteFile::open(&path).unwrap(),&StructuralTestValidator,||false).is_err());
    imports.cancel(second["preview_id"].as_str().unwrap()).unwrap();
    let bad=write_zip(directory.path(),"extra.zip",&manifest(1),&[("assets/unused.svg",b"<svg/>")]);
    assert!(imports.preview(&workspace,&mut AbsoluteFile::open(bad).unwrap(),&StructuralTestValidator,||false).is_err());
    assert_eq!(workspace.workspace_revision().unwrap(),0);
    assert_eq!(workspace.metadata().unwrap()["counts"]["questions"],0);
}

#[test]
fn workspace_file_lock_prevents_independent_writers_until_the_owner_closes() {
    let (_directory,workspace,_imports)=setup();
    let config=workspace.config().clone();
    assert!(matches!(Workspace::open(config.clone()),Err(CoreError::WorkspaceInUse)));
    drop(workspace);
    assert!(Workspace::open(config).is_ok());
}

#[test]
fn old_versions_missing_identity_and_parallel_bodies_are_rejected_before_writing(){
    let (directory,workspace,imports)=setup();
    let mut invalid=vec![];
    let mut old=manifest(1);old["version"]=2.into();invalid.push(old);
    let mut missing=manifest(1);missing["questions"][0].as_object_mut().unwrap().remove("source_key");invalid.push(missing);
    let mut parallel=manifest(1);parallel["questions"][0]["current_content"]=json!({"stem_html":"<p>平行正文</p>","pages":[]});invalid.push(parallel);
    for (i,document) in invalid.iter().enumerate(){
        let path=write_zip(directory.path(),&format!("invalid-{i}.zip"),document,&[]);
        assert!(imports.preview(&workspace,&mut AbsoluteFile::open(path).unwrap(),&StructuralTestValidator,||false).is_err());
    }
    assert_eq!(workspace.workspace_revision().unwrap(),0);
    for css in ["background: url (https://invalid.test/a)","background:u/**/rl(https://invalid.test/a)","width:expression(1)"]{
        assert!(math_bank_core::course_validation::validate_authored_html(&format!("<p style=\"{css}\">正文</p>")).is_err());
    }
}

#[test]
fn explicit_migration_preserves_ids_personal_fields_and_establishes_a_repeatable_baseline(){
    let (directory,workspace,imports)=setup();
    let first=write_zip(directory.path(),"first.zip",&manifest(1),&[]);
    let saved=apply(&imports,&workspace,&preview(&imports,&workspace,&first),&[]);
    let id=saved["question_ids"][0].as_i64().unwrap();
    workspace.question_update(id,1,json!({"stem_html":"<p>确认的本地正文</p>","notes":"保留笔记","reviewed":true}).as_object().unwrap().clone()).unwrap();
    let mut modern=manifest(2);modern["questions"][0]["pages"][0]["html"]="<div class=\"qtext\"><p>确认的本地正文</p></div>".into();modern["questions"][0]["pages"][0]["layout"]="authored".into();
    let path=write_zip(directory.path(),"modern.zip",&modern,&[]);
    let checked=preview(&imports,&workspace,&path);
    let result=imports.migrate(&workspace,checked["preview_id"].as_str().unwrap(),||false).unwrap();
    assert_eq!(result["question_ids"],saved["question_ids"]);
    let question=workspace.question_get(id).unwrap();assert_eq!(question["notes"],"保留笔记");assert_eq!(question["reviewed"],true);assert_eq!(question["content_version"],3);
    assert_eq!(preview(&imports,&workspace,&path)["counts"],json!({"new":0,"updated":0,"conflicts":0,"unchanged":2}));
}
