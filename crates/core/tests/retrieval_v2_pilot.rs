//! Opt-in acceptance probe. All question identities come from an external QA fixture.
use math_bank_core::{Workspace,WorkspaceConfig,ReadOnlySnapshot,export_input::{ExportRequest,ExportSource,ExportFormat},taxonomy_workflow::LookupRequest};
use serde_json::{Value,json};
use std::{path::PathBuf,time::Instant};
fn percentile(mut v:Vec<f64>,p:f64)->f64{v.sort_by(f64::total_cmp);v[((v.len()-1) as f64*p).round() as usize]}
#[test]
#[ignore="requires V2_PILOT_DIR and V2_PILOT_CONFIG in an isolated QA directory"]
fn isolated_v2_measurements(){
 let path=PathBuf::from(std::env::var("V2_PILOT_DIR").unwrap());
 assert!(path.to_string_lossy().replace('\\',"/").contains("/qa/tmp_v2_"));
 let cfg:Value=serde_json::from_slice(&std::fs::read(std::env::var("V2_PILOT_CONFIG").unwrap()).unwrap()).unwrap();
 let ids:Vec<i64>=cfg["ids"].as_array().unwrap().iter().map(|v|v.as_i64().unwrap()).collect();
 let config=WorkspaceConfig::new(&path).unwrap();
 let reader=ReadOnlySnapshot::open(config.clone()).unwrap();
 let mut rows=vec![];
 for id in &ids {let now=Instant::now();let r=reader.recommendations_list(*id,50).unwrap();rows.push(json!({"id":id,"elapsed_ms":now.elapsed().as_secs_f64()*1000.,"result":r}));}
 let mut algebra=vec![];for id in cfg["algebra"].as_array().unwrap(){let id=id.as_i64().unwrap();algebra.push(json!({"id":id,"result":reader.recommendations_list(id,50).unwrap()}));}
 let mut cold=vec![];for _ in 0..7 {let rd=ReadOnlySnapshot::open(config.clone()).unwrap();let now=Instant::now();rd.recommendations_list(ids[0],12).unwrap();cold.push(now.elapsed().as_secs_f64()*1000.);}
 let mut hot=vec![];for _ in 0..60{let now=Instant::now();reader.recommendations_list(ids[0],12).unwrap();hot.push(now.elapsed().as_secs_f64()*1000.);}
 let mut reverse=vec![];
 for v in cfg["reverse"].as_array().unwrap(){for example in [false,true]{let request=LookupRequest{term_id:v["term_id"].as_str().unwrap().into(),keywords:vec![],example_ids:if example{vec![v["example"].as_i64().unwrap()]}else{vec![]},limit:Some(12)};reverse.push(json!({"term":request.term_id,"example":example,"untagged":false,"result":reader.taxonomy_reverse_lookup(&request).unwrap()}));}}
 drop(reader);
 // Projection-only control group: source question payloads remain byte-for-byte untouched.
 let db=rusqlite::Connection::open(path.join("bank.sqlite3")).unwrap();
 let tag_rows:Vec<(i64,String,i64)>=db.prepare("SELECT question_id,term_id,inherited FROM question_tags").unwrap().query_map([],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).unwrap().map(Result::unwrap).collect();
 for id in cfg["untag"].as_array().unwrap(){db.execute("DELETE FROM question_tags WHERE question_id=?",[id.as_i64().unwrap()]).unwrap();}
 db.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)").unwrap();drop(db);
 let reader=ReadOnlySnapshot::open(config.clone()).unwrap();
 for v in cfg["reverse"].as_array().unwrap(){for example in [false,true]{let request=LookupRequest{term_id:v["term_id"].as_str().unwrap().into(),keywords:vec![],example_ids:if example{vec![v["example"].as_i64().unwrap()]}else{vec![]},limit:Some(12)};reverse.push(json!({"term":request.term_id,"example":example,"untagged":true,"result":reader.taxonomy_reverse_lookup(&request).unwrap()}));}}
 drop(reader);
 let db=rusqlite::Connection::open(path.join("bank.sqlite3")).unwrap();for (id,term,inherited) in tag_rows{db.execute("INSERT OR IGNORE INTO question_tags(question_id,term_id,inherited) VALUES(?,?,?)",rusqlite::params![id,term,inherited]).unwrap();}db.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)").unwrap();drop(db);
 let w=Workspace::open(config).unwrap();let input=w.export_input(&ExportRequest{source:ExportSource::Catalog{question_ids:ids.clone()},format:ExportFormat::Html,teacher:false,title:Some("isolated V2 acceptance".into()),settings:None}).unwrap();
 for q in &input.questions{assert!(q["answer_html"].as_str().unwrap_or("").is_empty());for field in ["solution_draft","retrieval_profile","recommendation_edges","ai_solution_draft"]{assert!(q.get(field).is_none(),"internal {field} leaked");}}
 std::fs::write(path.parent().unwrap().join(format!("measurement-{}.json",path.file_name().unwrap().to_string_lossy())),serde_json::to_vec_pretty(&json!({"rows":rows,"algebra":algebra,"reverse":reverse,"student_questions":input.questions.len(),"cold_ms":cold,"hot_ms":hot,"cold_median":percentile(cold.clone(),0.5),"hot_median":percentile(hot.clone(),0.5),"hot_p95":percentile(hot,0.95)})).unwrap()).unwrap();
}

/// Business-record preservation probe. Asset format decoding belongs to the
/// existing render/backup acceptance tests; this fixture reuses approved assets.
#[test]
#[ignore="requires an isolated V2_PILOT_DIR with approved fixture assets"]
fn isolated_all_edges_backup_restore(){
 use math_bank_core::{archive::AbsoluteFile,backup_restore::{ValidatedBackup,BackupBinaryValidator},CoreError};
 struct ApprovedFixture;
 impl BackupBinaryValidator for ApprovedFixture {
  fn validate_asset(&self,_:&str,_:std::fs::File)->Result<(),CoreError>{Ok(())}
  fn validate_original(&self,_:&str,_:std::fs::File)->Result<(),CoreError>{Ok(())}
 }
 let path=PathBuf::from(std::env::var("V2_PILOT_DIR").unwrap());
 assert!(path.to_string_lossy().replace('\\',"/").contains("/qa/tmp_v2_"));
 let w=Workspace::open(WorkspaceConfig::new(&path).unwrap()).unwrap()
  .with_backup_validator(std::sync::Arc::new(ApprovedFixture));
 let records=|| {
  use std::io::Read;
  use rusqlite::types::ValueRef;
  let db=rusqlite::Connection::open(path.join("bank.sqlite3")).unwrap();
  let mut result = std::collections::BTreeMap::new();
  for t in ["retrieval_profiles","solution_drafts","recommendation_feedback"] {
   let mut stmt=db.prepare(&format!("SELECT id,payload FROM {t} ORDER BY id")).unwrap();
   let rows = stmt.query_map([], |r| {
     let payload = match r.get_ref(1)? {
       ValueRef::Text(bytes) => bytes.to_vec(),
       ValueRef::Blob(bytes) => {
         let mut raw = Vec::new();
         flate2::read::GzDecoder::new(bytes).read_to_end(&mut raw).unwrap();
         raw
       }
       _ => panic!("unexpected payload storage"),
     };
     Ok((r.get::<_, String>(0)?, payload))
   }).unwrap().map(Result::unwrap).collect::<Vec<_>>();
   result.insert(t.to_owned(), rows);
  }
  let export = w.retrieval_edges_export().unwrap();
  result.insert("recommendation_edges".to_owned(), export["entries"].as_array().unwrap()
      .iter().map(|edge| (String::new(), serde_json::to_vec(edge).unwrap())).collect());
  result
 };
 let before=records();assert!(!before["recommendation_edges"].is_empty());
 let backup_dir=tempfile::tempdir_in(path.parent().unwrap()).unwrap();
 let archive=backup_dir.path().join("v2-all-edges-backup.zip");w.backup_create(&archive,||false).unwrap();
 let valid=ValidatedBackup::open(&mut AbsoluteFile::open(&archive).unwrap(),path.parent().unwrap(),&ApprovedFixture,||false).unwrap();
 let db=rusqlite::Connection::open(path.join("bank.sqlite3")).unwrap();db.execute_batch("DELETE FROM recommendation_edges").unwrap();drop(db);
 w.backup_restore(&valid,||false).unwrap();assert_eq!(before,records());
 std::fs::write(path.parent().unwrap().join("full-backup-result.json"),serde_json::to_vec_pretty(&json!({"tables":before.iter().map(|(k,v)|(k,v.len())).collect::<std::collections::BTreeMap<_,_>>(),"exact_payloads":true,"asset_format_decode":"covered separately, not repeated by this record probe"})).unwrap()).unwrap();
}
