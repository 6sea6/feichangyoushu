//! Narrow, optimistic maintenance of print metadata; never edits stored prose.
use math_bank_core::{QuestionPatch,Workspace, WorkspaceConfig, question_edit::normalize_question_edit};
use serde_json::{Value, json};
use std::path::PathBuf;
fn apply_batch(paths:&[PathBuf],items:&[Value])->Result<(),Box<dyn std::error::Error>>{
    let workspace=Workspace::open(WorkspaceConfig::new(&paths[0])?)?;let mut patches=vec![];let mut skipped=0;
    for p in items {
        let id=p["id"].as_i64().filter(|v|*v>0).ok_or("Missing identity")?;
        let expected=p["expected_revision"].as_i64().filter(|v|*v>0).ok_or("Missing expected revision")?;
        let changes=p["changes"].as_object().filter(|v|v.len()==1&&v.contains_key("print_layout")).ok_or("Only print_layout may be edited")?.clone();
        let current=workspace.question_get(id)?;
        if current["source_key"]!=p["source_key"]{return Err("Stable source identity conflict".into());}
        if current["print_layout"]==changes["print_layout"]{skipped+=1;continue;}
        if current["revision"].as_i64().unwrap_or(1)!=expected{return Err("Revision conflict; batch stopped before writes".into());}
        let next=normalize_question_edit(&current,&changes,&workspace.config().assets_path())?;
        if current.as_object().unwrap().keys().chain(next.as_object().unwrap().keys()).any(|k|k!="print_layout"&&current.get(k)!=next.get(k)){return Err("Print-only preflight would change protected fields; no writes".into());}
        patches.push(QuestionPatch{id,expected_revision:expected,changes});
    }
    let report=if patches.is_empty(){json!({"updated":0,"already_applied":skipped})}else{
        workspace.backup_base_database(&paths[2])?;let saved=workspace.questions_update_preserving_review(&patches)?;
        json!({"updated":saved.len(),"already_applied":skipped,"backup":paths[2],"ids":saved.iter().map(|q|q["id"].clone()).collect::<Vec<_>>()})
    };
    std::fs::write(&paths[3],serde_json::to_vec_pretty(&report)?)?;println!("{report}");Ok(())
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let paths = std::env::args()
        .skip(1)
        .map(PathBuf::from)
        .collect::<Vec<_>>();
    if paths.len() != 4
        || paths.iter().any(|p| !p.is_absolute())
        || paths[2].exists()
        || paths[3].exists()
    {
        return Err("Expected absolute workspace, patch JSON, NEW backup and NEW report".into());
    }
    let patch: Value = serde_json::from_slice(&std::fs::read(&paths[1])?)?;
    if let Some(items)=patch.get("patches").and_then(Value::as_array){return apply_batch(&paths,items);}
    let id = patch["id"]
        .as_i64()
        .filter(|id| *id > 0)
        .ok_or("Missing identity")?;
    let expected = patch["expected_revision"]
        .as_i64()
        .filter(|r| *r > 0)
        .ok_or("Missing expected revision")?;
    let changes = patch["changes"]
        .as_object()
        .filter(|v| v.len() == 1 && v.contains_key("print_layout"))
        .ok_or("Only print_layout may be edited")?
        .clone();
    let workspace = Workspace::open(WorkspaceConfig::new(&paths[0])?)?;
    let current = workspace.question_get(id)?;
    if current["source_key"] != patch["source_key"] {
        return Err("Stable source identity conflict".into());
    }
    let report = if current["print_layout"] == changes["print_layout"] {
        json!({"updated":0,"id":id,"already_applied":true,"revision":current["revision"]})
    } else {
        if current["revision"].as_i64().unwrap_or(1) != expected {
            return Err("Revision conflict; no changes applied".into());
        }
        let normalized =
            normalize_question_edit(&current, &changes, &workspace.config().assets_path())?;
        let protected = current
            .as_object()
            .unwrap()
            .keys()
            .chain(normalized.as_object().unwrap().keys())
            .filter(|k| k.as_str() != "print_layout" && current.get(*k) != normalized.get(*k))
            .collect::<std::collections::HashSet<_>>();
        if !protected.is_empty() {
            return Err(format!(
                "Print-only preflight would change protected fields: {protected:?}; no writes"
            )
            .into());
        }
        workspace.backup_base_database(&paths[2])?;
        let saved = workspace.question_update_preserving_review(id, expected, changes)?;
        json!({"updated":1,"id":id,"source_key":saved["source_key"],"revision_before":current["revision"],"revision_after":saved["revision"],"backup":paths[2]})
    };
    let bytes = serde_json::to_vec_pretty(&report)?;
    std::fs::write(&paths[3], &bytes)?;
    println!("{}", String::from_utf8(bytes)?);
    Ok(())
}
