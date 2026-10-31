//! Reviewed source corrections, through the atomic revision-checked edit service.
use math_bank_core::{
    QuestionPatch, Workspace, WorkspaceConfig, question_edit::normalize_question_edit,
};
use serde_json::{Value, json};
use std::path::PathBuf;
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
        return Err("Expected absolute workspace, reviewed plan, NEW backup and report".into());
    }
    let plan: Value = serde_json::from_slice(&std::fs::read(&paths[1])?)?;
    let workspace = Workspace::open(WorkspaceConfig::new(&paths[0])?)?;
    let mut patches = vec![];
    let mut skipped = 0;
    for p in plan["patches"].as_array().ok_or("Missing patches")? {
        let id = p["id"].as_i64().ok_or("Missing identity")?;
        let q = workspace.question_get(id)?;
        if q["source_key"] != p["source_key"] {
            return Err("Source identity conflict".into());
        }
        let changes = p["changes"]
            .as_object()
            .filter(|v| v.len() == 1 && v.contains_key("pages"))
            .ok_or("Only reviewed pages may change")?
            .clone();
        let mut next = normalize_question_edit(&q, &changes, &workspace.config().assets_path())?;
        for key in [
            "reviewed",
            "answer_reviewed",
            "transcription_status",
            "transcription",
        ] {
            match q.get(key) {
                Some(v) => next[key] = v.clone(),
                None => {
                    next.as_object_mut().unwrap().remove(key);
                }
            }
        }
        if next == q {
            skipped += 1;
            continue;
        }
        if q["revision"] != p["expected_revision"] || q["pages"] != p["before_pages"] {
            return Err("Version/content conflict; batch stopped before writes".into());
        }
        for key in q
            .as_object()
            .unwrap()
            .keys()
            .chain(next.as_object().unwrap().keys())
        {
            if !["pages", "stem_html", "plain_text", "body_edited"].contains(&key.as_str())
                && q.get(key) != next.get(key)
            {
                return Err(format!("Unexpected protected field change: {key}").into());
            }
        }
        patches.push(QuestionPatch {
            id,
            expected_revision: p["expected_revision"].as_i64().unwrap(),
            changes,
        });
    }
    let report = if patches.is_empty() {
        json!({"updated":0,"already_applied":skipped})
    } else {
        workspace.backup_base_database(&paths[2])?;
        let saved = workspace.questions_update_preserving_review(&patches)?;
        json!({"updated":saved.len(),"already_applied":skipped,"backup":paths[2],"ids":saved.iter().map(|q|q["id"].clone()).collect::<Vec<_>>()})
    };
    std::fs::write(&paths[3], serde_json::to_vec_pretty(&report)?)?;
    println!("{report}");
    Ok(())
}
