use math_bank_core::{QuestionFilter, Workspace, WorkspaceConfig};
use rusqlite::{Connection, OpenFlags};
use serde_json::{Value, json};
use std::{
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let arguments: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    if arguments.len() != 3 || arguments.iter().any(|path| !path.is_absolute()) {
        return Err("expected absolute paths: synthetic legacy database, legacy performance JSON, new output directory".into());
    }
    let source = Connection::open_with_flags(&arguments[0], OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let golden: Value = serde_json::from_slice(&fs::read(&arguments[1])?)?;
    let output = &arguments[2];
    if output.exists() {
        return Err("output directory already exists".into());
    }
    fs::create_dir_all(output)?;
    let mut results = Vec::new();
    for count in [1000_i64, 10_000] {
        let directory = output.join(format!("workspace-{count}"));
        fs::create_dir(&directory)?;
        let mut destination = Connection::open(directory.join("bank.sqlite3"))?;
        {
            let backup = rusqlite::backup::Backup::new(&source, &mut destination)?;
            backup.run_to_completion(64, Duration::from_millis(1), None)?;
        }
        destination.execute("DELETE FROM questions WHERE id>?", [count])?;
        drop(destination);
        let workspace = Workspace::open(WorkspaceConfig::new(&directory)?)?;
        for (operation, filter) in [
            ("first_page", QuestionFilter::default()),
            (
                "next_page",
                QuestionFilter {
                    page: 2,
                    ..Default::default()
                },
            ),
            (
                "filter_exact_tags",
                QuestionFilter {
                    knowledge: "标签3".into(),
                    method: "方法1".into(),
                    difficulty: Some(4),
                    ..Default::default()
                },
            ),
            (
                "search_casefold_and",
                QuestionFilter {
                    q: "α X²".into(),
                    ..Default::default()
                },
            ),
            (
                "identity_shortcut",
                QuestionFilter {
                    q: format!("No. {}", count / 2),
                    ..Default::default()
                },
            ),
        ] {
            let expected = golden["summary"]
                .as_array()
                .unwrap()
                .iter()
                .find(|item| item["question_count"] == count && item["operation"] == operation)
                .ok_or("missing old baseline operation")?;
            let warm = workspace.questions_list(&filter)?;
            let summary = json!({"total":warm.total,"page":warm.page,"page_size":warm.page_size,"ids":warm.items.iter().map(|item|item["id"].clone()).collect::<Vec<_>>()});
            if summary != expected["result"] {
                return Err(format!("result mismatch: {count} {operation}").into());
            }
            let mut samples = Vec::new();
            for _ in 0..3 {
                let started = Instant::now();
                let result = workspace.questions_list(&filter)?;
                samples.push(started.elapsed().as_secs_f64() * 1000.0);
                if result.total != warm.total || result.items != warm.items {
                    return Err("unstable query".into());
                }
            }
            let mut sorted = samples.clone();
            sorted.sort_by(f64::total_cmp);
            results.push(json!({"question_count":count,"operation":operation,"samples_ms":samples,"median_ms":sorted[1],"old_median_ms":expected["median_ms"],"result":summary}));
        }
    }
    let report = json!({
        "format":"math-bank-core-query-prototype", "version":1,
        "profile":if cfg!(debug_assertions) {"debug"} else {"release"},
        "scope":"Core SQL filter/count/current-page payload decoding; full preview transformation, IPC, React, catalog, startup and memory are not measured.",
        "cache":"one warmup then three samples; not P95",
        "legacy_database":arguments[0], "results":results
    });
    fs::write(
        output.join("query-performance.json"),
        serde_json::to_vec_pretty(&report)?,
    )?;
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}
