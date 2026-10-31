//! Scan read-only; apply only a review-preserving, revision-checked batch.
use math_bank_core::{
    QuestionPatch, Workspace, WorkspaceConfig,
    export_tree::{Node, Tree},
    prose, question_edit,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
fn hash(value: &Value) -> String {
    hex::encode(Sha256::digest(value.to_string().as_bytes()))
}
fn signature(html: &str) -> (String, Vec<String>, Vec<String>) {
    fn canonical(n: &mut Node) {
        n.attrs.retain(|(k, _)| k != "xmlns");
        n.attrs.sort();
        for c in n.children.iter_mut().filter_map(Tree::element_mut) {
            canonical(c);
        }
    }
    fn visit(n: &Node, math: &mut Vec<String>, images: &mut Vec<String>) {
        if n.tag == "math" {
            let mut n = n.clone();
            canonical(&mut n);
            math.push(n.serialize());
            return;
        }
        if n.tag == "img" {
            images.push(n.attr("src").unwrap_or("").into());
        }
        for c in n.children.iter().filter_map(Tree::element) {
            visit(c, math, images);
        }
    }
    let tree = math_bank_core::export_tree::parse(html);
    let (mut math, mut images) = (vec![], vec![]);
    visit(&tree, &mut math, &mut images);
    (
        tree.text().chars().filter(|c| !c.is_whitespace()).collect(),
        math,
        images,
    )
}
fn html(pages: &Value) -> String {
    pages
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["html"].as_str().unwrap())
        .collect()
}
fn scan(workspace: &Path) -> Result<Value, Box<dyn std::error::Error>> {
    let connection = rusqlite::Connection::open_with_flags(
        workspace.join("bank.sqlite3"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?;
    let mut statement = connection.prepare("SELECT id,payload FROM questions ORDER BY id")?;
    let mut patches = vec![];
    let mut total = 0;
    for row in statement.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))? {
        let (id, raw) = row?;
        total += 1;
        let mut q: Value = serde_json::from_str(&raw)?;
        q["id"] = id.into();
        let Some(pages) = prose::normalized_pages(&q) else {
            continue;
        };
        let changes = json!({"pages":pages}).as_object().unwrap().clone();
        let normalized =
            question_edit::normalize_question_edit(&q, &changes, &workspace.join("assets"))?;
        if signature(&html(&q["pages"])) != signature(&html(&normalized["pages"])) {
            return Err(format!("Semantic fidelity check failed for {id}; no writes").into());
        }
        if q["pages"] == normalized["pages"] {
            continue;
        }
        patches.push(json!({"id":id,"source_key":q["source_key"],"expected_revision":q.get("revision").cloned().unwrap_or(json!(1)),"before_hash":hash(&q["pages"]),"changes":{"pages":normalized["pages"]}}));
    }
    Ok(json!({"rule":"semantic-transcribed-lines-v1","total_questions":total,"patches":patches}))
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    if args.len() < 3 {
        return Err("scan <absolute workspace> <new plan.json> | apply <absolute workspace> <plan.json> <new backup.sqlite3> <new report.json>".into());
    }
    let workspace = PathBuf::from(&args[1]);
    let plan_path = PathBuf::from(&args[2]);
    if !workspace.is_absolute() || !plan_path.is_absolute() {
        return Err("Absolute paths required".into());
    }
    if args[0] == "scan" {
        if plan_path.exists() {
            return Err("Plan output must be new".into());
        }
        let plan = scan(&workspace)?;
        std::fs::write(plan_path, serde_json::to_vec_pretty(&plan)?)?;
        println!(
            "scanned={} changes={}",
            plan["total_questions"],
            plan["patches"].as_array().unwrap().len()
        );
        return Ok(());
    }
    if args[0] != "apply" || args.len() != 5 {
        return Err("Invalid maintenance arguments".into());
    }
    let backup = PathBuf::from(&args[3]);
    let report = PathBuf::from(&args[4]);
    if !backup.is_absolute() || !report.is_absolute() || backup.exists() || report.exists() {
        return Err("Backup/report must be new absolute files".into());
    }
    let plan: Value = serde_json::from_slice(&std::fs::read(plan_path)?)?;
    let workspace = Workspace::open(WorkspaceConfig::new(workspace)?)?;
    let mut patches = vec![];
    let mut skipped = 0;
    for p in plan["patches"].as_array().ok_or("Invalid patch list")? {
        let id = p["id"].as_i64().ok_or("Invalid identity")?;
        let current = workspace.question_get(id)?;
        if current["source_key"] != p["source_key"] {
            return Err("Source identity conflict".into());
        }
        if current["pages"] == p["changes"]["pages"] {
            skipped += 1;
            continue;
        }
        if hash(&current["pages"]) != p["before_hash"]
            || current["revision"] != p["expected_revision"]
        {
            return Err("Version/content conflict; batch stopped before writes".into());
        }
        let changes = p["changes"].as_object().ok_or("Invalid changes")?.clone();
        if changes.len() != 1 || !changes.contains_key("pages") {
            return Err("Only normalized pages may change".into());
        }
        let normalized = question_edit::normalize_question_edit(
            &current,
            &changes,
            &workspace.config().assets_path(),
        )?;
        if signature(&html(&current["pages"])) != signature(&html(&normalized["pages"])) {
            return Err("Semantic mismatch; batch stopped".into());
        }
        patches.push(QuestionPatch {
            id,
            expected_revision: p["expected_revision"].as_i64().unwrap(),
            changes,
        });
    }
    let result = if patches.is_empty() {
        json!({"updated":0,"already_applied":skipped})
    } else {
        workspace.backup_base_database(&backup)?;
        let saved = workspace.questions_update_preserving_review(&patches)?;
        json!({"updated":saved.len(),"already_applied":skipped,"backup":backup,"ids":saved.iter().map(|q|q["id"].clone()).collect::<Vec<_>>()})
    };
    std::fs::write(report, serde_json::to_vec_pretty(&result)?)?;
    println!("{result}");
    Ok(())
}
