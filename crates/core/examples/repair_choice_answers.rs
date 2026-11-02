//! Scan and apply only the shared, unambiguous source-structure repair.
use math_bank_core::{choice_text,QuestionPatch,Workspace,WorkspaceConfig};
use serde_json::{json,Value};
use sha2::{Digest,Sha256};
use std::path::PathBuf;
fn body(q:&Value)->Value{json!([q["pages"],q["stem_html"],q["course_layout"],q["print_layout"]])}
fn hash(q:&Value)->String{hex::encode(Sha256::digest(body(q).to_string().as_bytes()))}
fn main()->Result<(),Box<dyn std::error::Error>>{
    let args=std::env::args().skip(1).collect::<Vec<_>>();if args.len()<3{return Err("scan <absolute workspace> <new plan.json> | apply <workspace> <plan> <new backup> <new report>".into());}
    let root=PathBuf::from(&args[1]);let path=PathBuf::from(&args[2]);if !root.is_absolute()||!path.is_absolute(){return Err("Absolute paths required".into());}
    if args[0]=="scan" {
        if path.exists(){return Err("New plan required".into());}
        let c=rusqlite::Connection::open_with_flags(root.join("bank.sqlite3"),rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;let mut statement=c.prepare("select id,payload from questions order by id")?;
        let(mut patches,mut total)=(vec![],0);
        for row in statement.query_map([],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,String>(1)?)))? {
            let(id,raw)=row?;total+=1;let q:Value=serde_json::from_str(&raw)?;let mut repaired=q.clone();choice_text::repair_record(&mut repaired);
            if body(&q)!=body(&repaired){patches.push(json!({"id":id,"source_key":q["source_key"],"expected_revision":q.get("revision").cloned().unwrap_or(json!(1)),"before_hash":hash(&q),"after_hash":hash(&repaired),"changes":{"pages":repaired["pages"]}}));}
        }
        let plan=json!({"rule":"choice-answer-position-v1","total_questions":total,"patches":patches});std::fs::write(path,serde_json::to_vec_pretty(&plan)?)?;println!("questions={total} changes={}",plan["patches"].as_array().unwrap().len());return Ok(());
    }
    if args[0]!="apply"||args.len()!=5{return Err("Invalid arguments".into());}
    let backup=PathBuf::from(&args[3]);let report=PathBuf::from(&args[4]);if !backup.is_absolute()||!report.is_absolute()||backup.exists()||report.exists(){return Err("New absolute backup/report required".into());}
    let plan:Value=serde_json::from_slice(&std::fs::read(path)?)?;if plan["rule"]!="choice-answer-position-v1"{return Err("Unknown plan".into());}
    let w=Workspace::open(WorkspaceConfig::new(root)?)?;let mut patches=vec![];let mut skipped=0;
    for p in plan["patches"].as_array().ok_or("Invalid patches")? {
        let id=p["id"].as_i64().ok_or("Invalid id")?;let q=w.question_get(id)?;if q["source_key"]!=p["source_key"]{return Err("Identity conflict".into());}
        if hash(&q)==p["after_hash"]{skipped+=1;continue;}
        if q["revision"]!=p["expected_revision"]||hash(&q)!=p["before_hash"]{return Err("Version/content conflict; batch stopped".into());}
        let mut repaired=q.clone();choice_text::repair_record(&mut repaired);if hash(&repaired)!=p["after_hash"]{return Err("Plan does not match shared source repair".into());}
        patches.push(QuestionPatch{id,expected_revision:p["expected_revision"].as_i64().ok_or("Invalid revision")?,changes:p["changes"].as_object().ok_or("Invalid changes")?.clone()});
    }
    let saved=if patches.is_empty(){vec![]}else{w.backup_base_database(&backup)?;w.questions_repair_choice_answers(&patches)?};
    let out=json!({"updated":saved.len(),"already_applied":skipped,"backup":if saved.is_empty(){None}else{Some(backup)},"ids":saved.iter().map(|q|q["id"].clone()).collect::<Vec<_>>()});std::fs::write(report,serde_json::to_vec_pretty(&out)?)?;println!("{out}");Ok(())
}
