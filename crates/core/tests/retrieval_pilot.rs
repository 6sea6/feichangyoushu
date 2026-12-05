//! Opt-in real-bank acceptance. Input must already be an isolated QA snapshot.
use math_bank_core::{Workspace, WorkspaceConfig, retrieval};
use rusqlite::{Connection, OpenFlags};
use serde_json::{Value, json};
#[test]
#[ignore = "requires STAGE2_SNAPSHOT and STAGE2_SIDECAR pointing inside qa/tmp_stage2"]
fn isolated_real_bank_before_after_and_expiration() {
    let source = std::path::PathBuf::from(std::env::var("STAGE2_SNAPSHOT").unwrap())
        .canonicalize()
        .unwrap();
    assert!(
        source
            .to_string_lossy()
            .replace('\\', "/")
            .contains("/qa/tmp_stage2/")
    );
    let dir = tempfile::tempdir().unwrap();
    let src = Connection::open_with_flags(
        source.join("bank.sqlite3"),
        OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    src.pragma_update(None, "query_only", true).unwrap();
    let mut dest = Connection::open(dir.path().join("bank.sqlite3")).unwrap();
    {
        let b = rusqlite::backup::Backup::new(&src, &mut dest).unwrap();
        b.run_to_completion(2048, std::time::Duration::ZERO, None)
            .unwrap();
    }
    dest.execute_batch("DELETE FROM retrieval_profiles;DELETE FROM solution_drafts;DELETE FROM recommendation_feedback;").unwrap();
    drop(dest);
    drop(src);
    std::fs::create_dir_all(dir.path().join("assets")).unwrap();
    for e in std::fs::read_dir(source.join("assets")).unwrap() {
        let e = e.unwrap();
        assert!(e.file_type().unwrap().is_file());
        std::fs::copy(e.path(), dir.path().join("assets").join(e.file_name())).unwrap();
    }
    let w = Workspace::open(WorkspaceConfig::new(dir.path()).unwrap()).unwrap();
    let fixture=w.question_insert(json!({"source_key":"synthetic-coordinate-fixed-segment","stem_html":"<p>如图，在平面直角坐标系中，O为原点，点A、C、E的坐标分别为(0,4)、(8,0)、(8,2)，P、Q是OC边上的两个动点，且PQ=2。要使四边形APQE的周长最小，求P的坐标。</p>","question_type":"选择题"})).unwrap();
    let external = fixture["id"].as_i64().unwrap();
    let ids = [
        external, 2240, 2100, 2228, 500, 501, 502, 503, 504, 505, 506, 80, 700, 1000,
    ];
    let collect = || {
        ids.iter()
            .map(|id| (*id, w.recommendations_list(*id, 12).unwrap()))
            .collect::<std::collections::BTreeMap<_, _>>()
    };
    let before = collect();
    let before_bodies: Vec<_> = (1613..=1636)
        .map(|id| w.question_get(id).unwrap())
        .collect();
    let side = retrieval::parse(&std::fs::read(std::env::var("STAGE2_SIDECAR").unwrap()).unwrap())
        .unwrap();
    let p = w.retrieval_preview(&side).unwrap();
    assert_eq!(p["conflicts"], 0);
    assert_eq!(
        w.retrieval_apply(&side, p["token"].as_str().unwrap())
            .unwrap()["applied"],
        31
    );
    let p = w.retrieval_preview(&side).unwrap();
    assert_eq!(
        w.retrieval_apply(&side, p["token"].as_str().unwrap())
            .unwrap()["unchanged"],
        31
    );
    let after = collect();
    let keys = |r: &Value| {
        r["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|q| q["id"].as_i64().unwrap())
            .collect::<Vec<_>>()
    };
    assert!(!keys(&after[&external]).contains(&2240));
    assert!(!keys(&after[&2100]).contains(&2228));
    assert!(keys(&after[&501]).contains(&80));
    for id in [700, 1000] {
        assert_eq!(keys(&before[&id]), keys(&after[&id]));
    }
    assert_eq!(
        before_bodies,
        (1613..=1636)
            .map(|id| w.question_get(id).unwrap())
            .collect::<Vec<_>>()
    );
    let q = w.question_get(500).unwrap();
    let mut pages = q["pages"].as_array().unwrap().clone();
    let html = pages[0]["html"].as_str().unwrap().to_owned() + "<p>新增约束条件。</p>";
    pages[0]["html"] = html.into();
    w.question_update(
        500,
        q["revision"].as_i64().unwrap(),
        json!({"pages":pages}).as_object().unwrap().clone(),
    )
    .unwrap();
    assert_eq!(
        w.retrieval_question(500).unwrap()["draft"]["state"],
        "stale"
    );
    let q = w.question_get(501).unwrap();
    let (_, assets) = retrieval::content_digest(&q, &w.config().assets_path()).unwrap();
    let asset = assets.keys().next().unwrap();
    use std::io::Write;
    std::fs::OpenOptions::new()
        .append(true)
        .open(dir.path().join(asset.trim_start_matches('/')))
        .unwrap()
        .write_all(b"QA byte mutation")
        .unwrap();
    let changed = w.retrieval_question(501).unwrap();
    assert_eq!(changed["profile"]["state"], "stale");
    assert_eq!(changed["draft"]["state"], "stale");
    let compact = |r: &std::collections::BTreeMap<i64, Value>| {
        r.iter().map(|(id,v)|json!({"id":if *id==external{2449}else{*id},"total":v["total"],"items":v["items"].as_array().unwrap().iter().map(|q|json!({"id":q["id"],"scope":q["original_scope"],"kind":q["match_kind"],"reason":q["recommendation_reason"]})).collect::<Vec<_>>(),"references":v["references"].as_array().unwrap().iter().map(|q|json!({"id":q["id"],"kind":q["match_kind"]})).collect::<Vec<_>>()})).collect::<Vec<_>>()
    };
    println!(
        "STAGE2_REAL_PILOT {}",
        json!({"before":compact(&before),"after":compact(&after),"idempotent":31,"body_stale":true,"image_stale":true,"unchanged_formal_questions":24})
    );
}
