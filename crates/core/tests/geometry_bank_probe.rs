use math_bank_core::{Workspace, WorkspaceConfig};
use serde_json::json;
/// Explicit opt-in probe: always makes its own disposable copy and never opens the source for writing.
#[test]
#[ignore = "requires STAGE1_BANK_SNAPSHOT pointing to a disposable QA snapshot"]
fn real_bank_probe() {
    let source =
        std::path::PathBuf::from(std::env::var("STAGE1_BANK_SNAPSHOT").expect("snapshot path"));
    let source = source.canonicalize().unwrap();
    assert!(
        source
            .to_string_lossy()
            .replace('\\', "/")
            .contains("/qa/tmp_stage1/"),
        "only disposable QA snapshots"
    );
    let tmp = tempfile::tempdir().unwrap();
    std::fs::copy(&source, tmp.path().join("bank.sqlite3")).unwrap();
    let before_db = rusqlite::Connection::open(tmp.path().join("bank.sqlite3")).unwrap();
    let before_rows = before_db
        .prepare("SELECT id,payload FROM questions ORDER BY id")
        .unwrap()
        .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap();
    drop(before_db);
    let ws = Workspace::open(WorkspaceConfig::new(tmp.path()).unwrap()).unwrap();
    let after_db = rusqlite::Connection::open(tmp.path().join("bank.sqlite3")).unwrap();
    let after_rows = after_db
        .prepare("SELECT id,payload FROM questions ORDER BY id")
        .unwrap()
        .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap();
    assert_eq!(
        before_rows, after_rows,
        "projection-only upgrade must retain every question payload"
    );
    println!("PRESERVED {} question payloads", before_rows.len());
    drop(after_db);
    for id in 500..=506 {
        println!("PLACEMENT {}", ws.curriculum_question(id).unwrap());
    }

    let original=ws.question_insert(json!({"source_key":"external-fixture","question_type":"选择题","difficulty":3,"stem_html":"<p>如图，在平面直角坐标系中，O为原点，点A、C、E的坐标分别为(0,4)、(8,0)、(8,2)，点P、Q是OC边上的两个动点，且PQ=2，要使四边形APQE的周长最小，则点P的坐标为（ ）</p>","knowledge":[],"methods":[]})).unwrap();
    for id in [
        original["id"].as_i64().unwrap(),
        2100,
        2228,
        505,
        501,
        500,
        502,
        503,
        504,
        506,
        700,
        1000,
    ] {
        let r = ws.recommendations_list(id, 50).unwrap();
        println!(
            "PROBE {}",
            json!({"id":if id==original["id"].as_i64().unwrap(){2449}else{id},"total":r["total"],"items":r["items"].as_array().unwrap().iter().map(|r|json!({"id":r["id"],"tier":r["recommendation_tier"],"reason":r["recommendation_reason"]})).collect::<Vec<_>>()})
        );
    }
}
