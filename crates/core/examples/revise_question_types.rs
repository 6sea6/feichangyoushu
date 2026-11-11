//! Reviewed type corrections via the optimistic, atomic edit service.
//! Uses the existing manual type tag; never guesses a type from question text.
use math_bank_core::{QuestionPatch, Workspace, WorkspaceConfig};
use math_bank_core::question_edit::normalize_question_edit;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let paths = std::env::args().skip(1).map(PathBuf::from).collect::<Vec<_>>();
    if paths.len() != 4 || paths.iter().any(|p| !p.is_absolute()) || paths[2].exists() || paths[3].exists() {
        return Err("Expected absolute workspace, reviewed corrections, NEW backup and report".into());
    }
    let items: Vec<Value> = serde_json::from_slice(&std::fs::read(&paths[1])?)?;
    let workspace = Workspace::open(WorkspaceConfig::new(&paths[0])?)?;
    let mut patches = Vec::new();
    let mut seen = HashSet::new();
    let mut skipped = 0;
    for item in items {
        let id = item["id"].as_i64().filter(|id| *id > 0).ok_or("Missing identity")?;
        if !seen.insert(id) { return Err("Duplicate identity; no writes".into()); }
        let kind = item["question_type"].as_str().filter(|kind|
            ["选择题", "填空题", "解答题", "综合题", "待判断"].contains(kind)).ok_or("Invalid reviewed type")?;
        let reason = item["reason"].as_str().filter(|s| !s.trim().is_empty()).ok_or("Missing review reason")?;
        let current = workspace.question_get(id)?;
        if current["source_key"] != item["source_key"] { return Err("Stable identity conflict; no writes".into()); }
        if math_bank_core::export_input::question_type(&current) == kind { skipped += 1; continue; }
        let expected = item["expected_revision"].as_i64().filter(|r| *r > 0).ok_or("Missing revision")?;
        if current["revision"].as_i64() != Some(expected) { return Err("Revision conflict; no writes".into()); }
        let notes = format!("{}\n【人工题型复核】\n【题型：{kind}】\n复核依据：{}",
            current["notes"].as_str().unwrap_or("").trim_end(), reason.trim());
        let changes = json!({"notes": notes}).as_object().unwrap().clone();
        let next = normalize_question_edit(&current, &changes, &workspace.config().assets_path())?;
        if current.as_object().unwrap().keys().chain(next.as_object().unwrap().keys())
            .any(|key| !["notes", "plain_text"].contains(&key.as_str()) && current.get(key) != next.get(key)) {
            return Err("Metadata edit would change protected content; no writes".into());
        }
        if math_bank_core::export_input::question_type(&next) != kind { return Err("Manual type did not take effect".into()); }
        patches.push(QuestionPatch { id, expected_revision: expected, changes });
    }
    let report = if patches.is_empty() {
        json!({"updated": 0, "already_applied": skipped})
    } else {
        workspace.backup_base_database(&paths[2])?;
        let saved = workspace.questions_update_preserving_review(&patches)?;
        json!({"updated": saved.len(), "already_applied": skipped, "backup": paths[2],
            "questions": saved.iter().map(|q| json!({"id": q["id"], "revision": q["revision"],
                "effective_type": math_bank_core::export_input::question_type(q)})).collect::<Vec<_>>()})
    };
    std::fs::write(&paths[3], serde_json::to_vec_pretty(&report)?)?;
    println!("{report}");
    Ok(())
}
