//! Maintenance runner: use the normal optimistic edit service, never direct SQL.
//! Arguments: absolute workspace, patch JSON, new SQLite backup, report JSON.
use math_bank_core::{QuestionPatch, Workspace, WorkspaceConfig, question_edit::normalize_question_edit};
use serde_json::{Value, json};
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args=std::env::args().skip(1).map(PathBuf::from).collect::<Vec<_>>();
    if args.len()!=4 || args.iter().any(|path|!path.is_absolute()) {
        return Err("Expected absolute workspace, patch JSON, new backup, report JSON".into());
    }
    let patch:Value=serde_json::from_slice(&std::fs::read(&args[1])?)?;
    let id=patch["id"].as_i64().ok_or("Missing id")?;
    let expected=patch["expected_revision"].as_i64().ok_or("Missing expected_revision")?;
    let changes=patch["changes"].as_object().ok_or("Missing changes")?.clone();
    if patch["operation"]=="classroom-pagination" {
        let workspace=Workspace::open(WorkspaceConfig::new(&args[0])?)?;
        let current=workspace.question_get(id)?;
        if current["source_key"]!=patch["source_key"] {return Err("Source identity mismatch".into());}
        if current["revision"].as_i64()!=Some(expected) {return Err("Revision conflict; no changes applied".into());}
        workspace.backup_base_database(&args[2])?;
        let saved=workspace.question_repaginate_classroom(QuestionPatch{id,expected_revision:expected,changes})?;
        let report=json!({"updated":1,"id":id,"revision_before":expected,"revision_after":saved["revision"],"backup":args[2]});
        std::fs::write(&args[3],serde_json::to_vec_pretty(&report)?)?;
        println!("{report}");
        return Ok(());
    }
    if changes.keys().any(|key|!["pages","reviewed","answer_reviewed"].contains(&key.as_str())) {
        return Err("This maintenance runner only edits pages and preserves review flags".into());
    }
    let workspace=Workspace::open(WorkspaceConfig::new(&args[0])?)?;
    let current=workspace.question_get(id)?;
    if current["source_key"]!=patch["source_key"] {return Err("Source identity mismatch".into());}
    for key in ["reviewed","answer_reviewed"] {
        if changes.get(key)!=current.get(key) {return Err(format!("Review flag must be preserved: {key}").into());}
    }
    let mut normalized=normalize_question_edit(&current,&changes,&workspace.config().assets_path())?;
    for key in ["reviewed","answer_reviewed","transcription_status","transcription"] {
        match current.get(key) {Some(value)=>normalized[key]=value.clone(),None=>{normalized.as_object_mut().unwrap().remove(key);}}
    }
    let report=if normalized==current {
        json!({"updated":0,"id":id,"revision":current["revision"],"already_applied":true})
    } else {
        if current["revision"].as_i64()!=Some(expected) {return Err("Revision conflict; no changes applied".into());}
        workspace.backup_base_database(&args[2])?;
        let saved=workspace.question_update_preserving_review(id,expected,changes)?;
        json!({"updated":1,"id":id,"revision_before":current["revision"],"revision_after":saved["revision"],"backup":args[2]})
    };
    let text=serde_json::to_vec_pretty(&report)?;
    std::fs::write(&args[3],&text)?;
    println!("{}",String::from_utf8(text)?);
    Ok(())
}
