//! Applies a reviewed, optimistic batch through the normal maintenance service.
use math_bank_core::{Workspace,WorkspaceConfig,QuestionPatch};
use serde_json::{Value,json};
use std::path::PathBuf;
fn main()->Result<(),Box<dyn std::error::Error>>{
    let args=std::env::args().skip(1).map(PathBuf::from).collect::<Vec<_>>();
    if args.len()!=4||args.iter().any(|p|!p.is_absolute())||args[2].exists()||args[3].exists(){return Err("Expected workspace, reviewed patches, NEW backup and report".into());}
    let plan:Vec<Value>=serde_json::from_slice(&std::fs::read(&args[1])?)?;let w=Workspace::open(WorkspaceConfig::new(&args[0])?)?;
    let mut patches=vec![];
    for p in plan {let id=p["id"].as_i64().ok_or("Missing id")?;let q=w.question_get(id)?;
        if q["source_key"]!=p["source_key"]||q["revision"]!=p["expected_revision"]||q["pages"]!=p["before_pages"]{return Err("Identity/version/body conflict; no writes".into());}
        patches.push(QuestionPatch{id,expected_revision:p["expected_revision"].as_i64().ok_or("Missing revision")?,changes:p["changes"].as_object().ok_or("Missing changes")?.clone()});
    }
    w.backup_base_database(&args[2])?;let saved=w.questions_repair_figure_captions(&patches)?;
    let report=json!({"updated":saved.len(),"ids":saved.iter().map(|q|q["id"].clone()).collect::<Vec<_>>(),"backup":args[2]});
    std::fs::write(&args[3],serde_json::to_vec_pretty(&report)?)?;println!("{report}");Ok(())
}
