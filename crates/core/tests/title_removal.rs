use math_bank_core::{Workspace, WorkspaceConfig, QuestionFilter, CoreError};
use math_bank_core::{content_exchange::ContentExchange, archive::AbsoluteFile, course_import::CourseImports, course_package::CourseBinaryValidator};
use rusqlite::{Connection, params};
use serde_json::{json, Value};
use std::{fs::File, io::{Read,Write}};

fn question() -> Value {
    json!({"source_key":"independent:q","stem_html":"<p>原正文.</p>","plain_text":"原正文","number":"12","question_type":"选择题","lesson":"16.3 乘法公式","revision":1,"knowledge":[],"methods":[],"difficulty":3,"notes":"","answer_html":"","latex":"","future":{"title":"其他对象名称不可误删"}})
}
fn filter(q: &str) -> QuestionFilter { QuestionFilter{q:q.into(),..Default::default()} }

#[test]
fn existing_questions_and_frozen_records_are_cleaned_without_changing_other_names() {
    let directory=tempfile::tempdir().unwrap();
    let config=WorkspaceConfig::new(directory.path()).unwrap();
    let workspace=Workspace::open(config.clone()).unwrap();
    let saved=workspace.question_insert(question()).unwrap();
    let id=saved["id"].as_i64().unwrap();
    drop(workspace);
    let connection=Connection::open(config.database_path()).unwrap();
    let mut legacy=question(); legacy["title"]="titleOnlySentinel".into();
    legacy["package_baseline"]=json!({"title":"old hash","stem_html":"keep"});
    legacy["package_pending"]=json!({"fields":["title","stem_html"],"incoming":{"title":"discard","stem_html":"<p>新版.</p>"}});
    connection.execute("UPDATE questions SET payload=? WHERE id=?",params![legacy.to_string(),id]).unwrap();
    connection.execute("UPDATE question_index SET search_text='titleOnlySentinel'",[]).unwrap();
    connection.execute("INSERT INTO snapshots(basket_id,payload) VALUES(1,?)",[json!({"title":"试卷名称保留","questions":[legacy],"settings":{"answer_space":2}}).to_string()]).unwrap();
    connection.execute("INSERT INTO datasets(id,payload) VALUES('course',?)",[json!({"title":"课程名称保留","chapters":[{"title":"章节名称保留"}]}).to_string()]).unwrap();
    drop(connection);
    let workspace=Workspace::open(config.clone()).unwrap();
    let saved=workspace.question_get(id).unwrap();
    assert!(saved.get("title").is_none());
    assert_eq!(saved["number"],"12"); assert_eq!(saved["revision"],1);
    assert_eq!(saved["future"],question()["future"]);
    assert!(saved["package_baseline"].get("title").is_none());
    assert_eq!(saved["package_pending"]["fields"],json!(["stem_html"]));
    assert!(saved["package_pending"]["incoming"].get("title").is_none());
    assert_eq!(workspace.questions_list(&filter("titleOnlySentinel")).unwrap().total,0);
    assert_eq!(workspace.questions_list(&filter("乘法公式")).unwrap().total,1);
    let snapshot:Value=serde_json::from_str(&Connection::open(config.database_path()).unwrap().query_row::<String,_,_>("SELECT payload FROM snapshots WHERE id=1",[],|r|r.get(0)).unwrap()).unwrap();
    assert_eq!(snapshot["title"],"试卷名称保留"); assert!(snapshot["questions"][0].get("title").is_none());
    let connection=Connection::open(config.database_path()).unwrap();
    let payload:String=connection.query_row("SELECT payload FROM questions WHERE id=?",[id],|r|r.get(0)).unwrap();
    assert!(serde_json::from_str::<Value>(&payload).unwrap().get("title").is_none());
    let dataset:String=connection.query_row("SELECT payload FROM datasets WHERE id='course'",[],|r|r.get(0)).unwrap();
    assert_eq!(serde_json::from_str::<Value>(&dataset).unwrap()["title"],"课程名称保留");
    let revision=workspace.workspace_revision().unwrap(); drop(connection); drop(workspace);
    assert_eq!(Workspace::open(config).unwrap().workspace_revision().unwrap(),revision);
}

#[test]
fn inserts_edits_search_and_content_exchange_have_no_title_field() {
    let directory=tempfile::tempdir().unwrap();
    let workspace=Workspace::open(WorkspaceConfig::new(directory.path()).unwrap()).unwrap();
    let mut legacy=question(); legacy["title"]="notSearchable".into();
    let saved=workspace.question_insert(legacy).unwrap(); let id=saved["id"].as_i64().unwrap();
    assert!(saved.get("title").is_none());
    assert_eq!(workspace.questions_list(&filter("notSearchable")).unwrap().total,0);
    assert!(workspace.question_update(id,1,json!({"title":"forbidden"}).as_object().unwrap().clone()).is_err());
    assert_eq!(workspace.question_get(id).unwrap()["revision"],1);
    let exchange=ContentExchange::new();
    let mut template=exchange.template(&workspace,&[id]).unwrap();
    assert!(template["questions"][0].get("title").is_none());
    template["questions"][0]["title"]="forbidden".into();
    assert!(exchange.preview(&workspace,&serde_json::to_vec(&template).unwrap()).is_err());
    template["questions"][0].as_object_mut().unwrap().remove("title");
    template["questions"][0]["notes"]="教学笔记".into();
    let preview=exchange.preview(&workspace,&serde_json::to_vec(&template).unwrap()).unwrap();
    assert!(preview["questions"][0].get("title").is_none());
    exchange.apply(&workspace,&json!({"preview_id":preview["preview_id"],"reviewed_ids":[id],"answer_reviewed_ids":[]})).unwrap();
    let updated=workspace.question_get(id).unwrap();
    assert!(updated.get("title").is_none()); assert_eq!(updated["notes"],"教学笔记");
}

struct NoBinaries;
impl CourseBinaryValidator for NoBinaries {
    fn validate_asset(&self,_:&str,_:File)->Result<(),CoreError>{panic!("no assets in this fixture")}
    fn validate_original(&self,_:&str,_:File)->Result<(),CoreError>{panic!("no originals in this fixture")}
}
fn manifest(legacy: bool) -> Value {
    let mut document=json!({"format":"math-bank-course","version":3,"course":{"id":"independent","title":"课程保留","revision":1},"chapters":[{"id":"ch","title":"章保留","lessons":[{"id":"le","title":"课时保留","sections":[{"id":"se","title":"选择题","question_ids":["q"]}]}]}],"questions":[{"id":"q","source_key":"course:independent:q","number":"7","pages":[{"id":"p","html":"<p>课程正文.</p>"}]}],"assets":[],"originals":[]});
    if legacy { document["questions"][0]["title"]="旧包标题丢弃".into(); }
    document
}

#[test]
fn v3_packages_reject_titles_and_preserve_original_numbers() {
    for legacy in [false,true] {
        let directory=tempfile::tempdir().unwrap();
        let package=directory.path().join("course.zip");
        let mut zip=zip::ZipWriter::new(File::create(&package).unwrap());
        zip.start_file("manifest.json",zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(serde_json::to_string(&manifest(legacy)).unwrap().as_bytes()).unwrap();zip.finish().unwrap();
        let workspace=Workspace::open(WorkspaceConfig::new(directory.path().join("workspace")).unwrap()).unwrap();
        let staging=directory.path().join("staging");std::fs::create_dir(&staging).unwrap();
        let imports=CourseImports::new(staging).unwrap();
        let result=imports.preview(&workspace,&mut AbsoluteFile::open(&package).unwrap(),&NoBinaries,||false);
        if legacy {assert!(result.is_err());continue;}
        let preview=result.unwrap();
        assert!(preview["changes"][0].get("title").is_none());
        let result=imports.apply(&workspace,preview["preview_id"].as_str().unwrap(),&[],||false).unwrap();
        let id=result["question_ids"][0].as_i64().unwrap();
        let saved=workspace.question_get(id).unwrap(); assert!(saved.get("title").is_none());assert_eq!(saved["number"],"7");
        assert_eq!(saved["catalog_path"][0]["title"],"课程保留");
        let backup=directory.path().join("backup.zip");workspace.backup_create(&backup,||false).unwrap();
        let mut zip=zip::ZipArchive::new(File::open(backup).unwrap()).unwrap();let mut bytes=vec![];zip.by_name("bank.sqlite3").unwrap().read_to_end(&mut bytes).unwrap();
        let copy=directory.path().join("copy.sqlite3");std::fs::write(&copy,bytes).unwrap();let db=Connection::open(copy).unwrap();
        let payload:String=db.query_row("SELECT payload FROM questions",[],|r|r.get(0)).unwrap();assert!(serde_json::from_str::<Value>(&payload).unwrap().get("title").is_none());
    }
}
