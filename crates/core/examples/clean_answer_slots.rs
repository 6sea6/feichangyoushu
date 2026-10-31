//! Read-only scan, then explicit backup + atomic revision-checked maintenance.
use math_bank_core::{answer_slots,export_tree::{Node,Tree},QuestionPatch,Workspace,WorkspaceConfig};
use serde_json::{json,Value};
use sha2::{Digest,Sha256};
use std::path::{Path,PathBuf};
fn hash(v:&Value)->String{hex::encode(Sha256::digest(v.to_string().as_bytes()))}
fn signature(source:&str)->(String,Vec<String>,Vec<String>){
    fn fences(n:&mut Node){n.children.retain(|t|!t.element().is_some_and(|c|c.tag=="mo"&&["(",")","（","）"].contains(&c.text().as_str())));for child in n.children.iter_mut().filter_map(Tree::element_mut){fences(child);}}
    fn visit(n:&Node,math:&mut Vec<String>,pictures:&mut Vec<String>){
        if n.tag=="math" {
            if !(n.text().trim().chars().count()==1&&"()（）".contains(n.text().trim())){let mut n=n.clone();fences(&mut n);math.push(n.serialize());}
            return;
        }
        if n.tag=="img"{pictures.push(n.serialize());}
        for child in n.children.iter().filter_map(Tree::element){visit(child,math,pictures);}
    }
    let root=math_bank_core::export_tree::parse(source);let(mut math,mut pictures)=(vec![],vec![]);visit(&root,&mut math,&mut pictures);
    (root.text().chars().filter(|c|!c.is_whitespace()&&!"▲_＿".contains(*c)).collect(),math,pictures)
}
fn scan(path:&Path)->Result<Value,Box<dyn std::error::Error>>{
    let connection=rusqlite::Connection::open_with_flags(path.join("bank.sqlite3"),rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut statement=connection.prepare("SELECT id,payload FROM questions ORDER BY id")?;
    let(mut patches,mut unresolved,mut total,mut removed)=(vec![],vec![],0,0);
    for row in statement.query_map([],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,String>(1)?)))? {
        let(id,raw)=row?;total+=1;let q:Value=serde_json::from_str(&raw)?;
        let source=q["stem_html"].as_str().unwrap_or("");if !source.contains('▲'){continue;}
        let normalized=answer_slots::normalize_html(source);
        if normalized.remaining_markers>0 {unresolved.push(json!({"id":id,"remaining":normalized.remaining_markers}));continue;}
        if normalized.removed_markers==0{continue;}
        let pages=answer_slots::normalized_pages(&q["pages"]);
        if !pages.is_array(){return Err(format!("题目{id}缺少可维护正文页").into());}
        if signature(source)!=signature(&normalized.html){return Err(format!("题目{id}语义核对失败").into());}
        removed+=normalized.removed_markers;
        let contexts=math_bank_core::export_tree::parse(source).text().split('▲').take(normalized.removed_markers).map(|s|s.chars().rev().take(35).collect::<Vec<_>>().into_iter().rev().collect::<String>()).collect::<Vec<_>>();
        patches.push(json!({"id":id,"source_key":q["source_key"],"expected_revision":q.get("revision").cloned().unwrap_or(json!(1)),"before_hash":hash(&json!([q["pages"],q["stem_html"]])),"after_stem":normalized.html,"removed_markers":normalized.removed_markers,"contexts":contexts,"changes":{"pages":pages}}));
    }
    Ok(json!({"rule":"answer-slots-v1","total_questions":total,"removed_markers":removed,"patches":patches,"unresolved":unresolved}))
}
fn main()->Result<(),Box<dyn std::error::Error>>{
    let args=std::env::args().skip(1).collect::<Vec<_>>();
    if args.len()<3{return Err("scan <workspace> <new plan.json> | apply <workspace> <plan.json> <new backup.sqlite3> <new report.json>".into());}
    let root=PathBuf::from(&args[1]);let plan_path=PathBuf::from(&args[2]);
    if !root.is_absolute()||!plan_path.is_absolute(){return Err("Absolute paths required".into());}
    if args[0]=="scan"{
        if plan_path.exists(){return Err("Scan output must be new".into());}
        let result=scan(&root)?;std::fs::write(plan_path,serde_json::to_vec_pretty(&result)?)?;
        println!("questions={} changes={} removed={} unresolved={}",result["total_questions"],result["patches"].as_array().unwrap().len(),result["removed_markers"],result["unresolved"].as_array().unwrap().len());return Ok(());
    }
    if args[0]!="apply"||args.len()!=5{return Err("Invalid arguments".into());}
    let backup=PathBuf::from(&args[3]);let report=PathBuf::from(&args[4]);
    if !backup.is_absolute()||!report.is_absolute()||backup.exists()||report.exists(){return Err("New absolute backup/report required".into());}
    let plan:Value=serde_json::from_slice(&std::fs::read(plan_path)?)?;
    if plan["rule"]!="answer-slots-v1"||!plan["unresolved"].as_array().ok_or("Invalid unresolved list")?.is_empty(){return Err("Unresolved content; stop maintenance".into());}
    let workspace=Workspace::open(WorkspaceConfig::new(root)?)?;let mut patches=vec![];let mut skipped=0;
    for p in plan["patches"].as_array().ok_or("Invalid patch list")? {
        let id=p["id"].as_i64().ok_or("Invalid identity")?;let current=workspace.question_get(id)?;
        if current["source_key"]!=p["source_key"]{return Err("Identity conflict; no writes".into());}
        if current["pages"]==p["changes"]["pages"]&&current["stem_html"]==p["after_stem"]{skipped+=1;continue;}
        if current["revision"]!=p["expected_revision"]||hash(&json!([current["pages"],current["stem_html"]]))!=p["before_hash"]{return Err("Version/content conflict; batch stopped".into());}
        let mut clean=current.clone();answer_slots::normalize_body(&mut clean);
        if clean["pages"]!=p["changes"]["pages"]||clean["stem_html"]!=p["after_stem"]{return Err("Plan does not match public normalization".into());}
        patches.push(QuestionPatch{id,expected_revision:p["expected_revision"].as_i64().ok_or("Invalid revision")?,changes:p["changes"].as_object().ok_or("Invalid changes")?.clone()});
    }
    let saved=if patches.is_empty(){vec![]}else{workspace.backup_base_database(&backup)?;workspace.questions_clean_answer_slots(&patches)?};
    let result=json!({"updated":saved.len(),"already_applied":skipped,"backup":if saved.is_empty(){None}else{Some(backup)},"ids":saved.iter().map(|q|q["id"].clone()).collect::<Vec<_>>()});
    std::fs::write(report,serde_json::to_vec_pretty(&result)?)?;println!("{result}");Ok(())
}
