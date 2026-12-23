use math_bank_core::{
    CoreError, QuestionFilter, Workspace, WorkspaceConfig,
    curriculum::{self, LessonRequest, PlacementRequest},
};
use rusqlite::Connection;
use serde_json::{Value, json};
fn setup() -> (tempfile::TempDir, Workspace) {
    let dir = tempfile::tempdir().unwrap();
    let ws = Workspace::open(WorkspaceConfig::new(dir.path()).unwrap()).unwrap();
    (dir, ws)
}
fn add(ws: &Workspace, key: &str, lesson: &str) -> Value {
    ws.question_insert(json!({"source_key":key,"chapter":"第18章 分式","lesson":lesson,"stem_html":"<p>（1）计算；（2）证明。</p>","knowledge":["T01"],"methods":["M01"],"answer_html":"<p>原答案</p>"})).unwrap()
}
fn target(ws: &Workspace, q: &Value) -> Value {
    let info = ws.curriculum_question(q["id"].as_i64().unwrap()).unwrap();
    json!({"id":q["id"],"source_key":q["source_key"],"expected_revision":q["revision"],"expected_binding_revision":info["binding_revision"]})
}
fn place(
    ws: &Workspace,
    targets: Vec<Value>,
    scope: &str,
    nodes: Vec<&str>,
    reset: bool,
) -> Result<Value, CoreError> {
    ws.curriculum_place(
        &serde_json::from_value::<PlacementRequest>(
            json!({"targets":targets,"scope":scope,"node_ids":nodes,"reset":reset}),
        )
        .unwrap(),
    )
}
#[test]
fn all_six_books_have_verified_tree_and_no_pseudo_textbook_lessons() {
    let nodes = curriculum::seed();
    curriculum::validate_nodes(nodes).unwrap();
    for (kind, count) in [("volume", 6), ("chapter", 34), ("integrated_practice", 12)] {
        assert_eq!(nodes.iter().filter(|n| n.kind == kind).count(), count);
    }
    for n in nodes
        .iter()
        .filter(|n| !matches!(n.kind.as_str(), "edition" | "volume"))
    {
        assert!(
            n.pdf_sha256.is_some() && n.printed_page.is_some() && n.pdf_page.is_some(),
            "{}",
            n.id
        );
    }
    let practice = nodes.iter().find(|n| n.id == "pep:8a:practice94").unwrap();
    assert_eq!(practice.parent_id.as_deref(), Some("pep:8a"));
    assert_eq!(practice.title, "最短路径问题");
    assert!(!nodes.iter().any(|n| n.code.as_deref() == Some("18.1.2.1")));
    let mut bad = nodes.to_vec();
    bad[0].parent_id = Some(bad[1].id.clone());
    assert!(curriculum::validate_nodes(&bad).is_err());
    let mut bad = nodes.to_vec();
    bad.iter_mut().find(|n| n.kind == "section").unwrap().volume = Some("wrong".into());
    assert!(curriculum::validate_nodes(&bad).is_err());
}
#[test]
fn mapping_inheritance_part_override_batch_conflict_and_body_are_independent() {
    let (_dir, ws) = setup();
    let a = add(&ws, "a", "18.1.2.1 分式的基本性质");
    let b = add(&ws, "b", "18.1.2.2 通分");
    for q in [&a, &b] {
        let i = ws.curriculum_question(q["id"].as_i64().unwrap()).unwrap();
        assert_eq!(i["placements"][0]["node_id"], "pep:8a:18.1.2");
    }
    let info = ws.curriculum_question(a["id"].as_i64().unwrap()).unwrap();
    let req:LessonRequest=serde_json::from_value(json!({"question_id":a["id"],"source_key":a["source_key"],"expected_revision":a["revision"],"lesson_key":info["lesson_key"],"expected_binding_revision":0,"node_ids":["pep:8a:18.2"]})).unwrap();
    ws.curriculum_bind_lesson(&req).unwrap();
    assert!(ws.curriculum_bind_lesson(&req).is_err());
    assert_eq!(
        ws.curriculum_question(a["id"].as_i64().unwrap()).unwrap()["placements"][0]["origin"],
        "lesson_confirmed"
    );
    let stale = target(&ws, &b);
    place(&ws, vec![stale.clone()], "整题", vec!["pep:8a:18.3"], false).unwrap();
    let before = ws.curriculum_question(a["id"].as_i64().unwrap()).unwrap();
    assert!(
        place(
            &ws,
            vec![target(&ws, &a), stale],
            "整题",
            vec!["pep:8a:18.3"],
            false
        )
        .is_err()
    );
    assert_eq!(
        before,
        ws.curriculum_question(a["id"].as_i64().unwrap()).unwrap()
    );
    place(
        &ws,
        vec![target(&ws, &a)],
        "第（2）问",
        vec!["pep:8a:14.2"],
        false,
    )
    .unwrap();
    let i = ws.curriculum_question(a["id"].as_i64().unwrap()).unwrap();
    assert_eq!(i["placements"].as_array().unwrap().len(), 2);
    place(&ws, vec![target(&ws, &a)], "整题", vec![], false).unwrap();
    let i = ws.curriculum_question(a["id"].as_i64().unwrap()).unwrap();
    assert_eq!(i["placements"].as_array().unwrap().len(), 1);
    place(&ws, vec![target(&ws, &a)], "整题", vec![], true).unwrap();
    assert_eq!(ws.question_get(a["id"].as_i64().unwrap()).unwrap(), a);
    assert_eq!(ws.question_get(b["id"].as_i64().unwrap()).unwrap(), b);
    let f = QuestionFilter {
        curriculum_node: "pep:8a:ch14".into(),
        ..Default::default()
    };
    assert_eq!(ws.questions_list(&f).unwrap().total, 1);
    assert!(
        place(
            &ws,
            vec![target(&ws, &a)],
            "第（3）问",
            vec!["pep:8a:14.2"],
            false
        )
        .is_err()
    );
}
#[test]
fn natural_practice_mapping_and_stable_lesson_identity_do_not_invent_sections() {
    let (_dir, ws) = setup();
    let p = add(&ws, "p", "综合与实践：最短路径问题");
    assert_eq!(
        ws.curriculum_question(p["id"].as_i64().unwrap()).unwrap()["placements"][0]["node_id"],
        "pep:8a:practice94"
    );
    let q=ws.question_insert(json!({"source_key":"topic","chapter":"第14章 全等三角形","lesson":"专题五 某专题","stem_html":"测试"})).unwrap();
    let i = ws.curriculum_question(q["id"].as_i64().unwrap()).unwrap();
    assert_eq!(i["placements"][0]["origin"], "chapter_range");
    assert_eq!(i["unassigned"], true);
    let mut a = json!({"catalog_source":{"id":"course"},"catalog_path":[{"kind":"chapter","id":"chapter"},{"kind":"lesson","id":"lesson"}],"lesson":"旧名称"});
    let key = curriculum::lesson_key(&a);
    a["lesson"] = "新名称".into();
    assert_eq!(key, curriculum::lesson_key(&a));
    a["catalog_source"]["id"] = "other".into();
    assert_ne!(key, curriculum::lesson_key(&a));
}
#[test]
fn old_database_upgrade_and_rebuild_preserve_payloads() {
    let (dir, ws) = setup();
    let a = add(&ws, "old", "18.1.2.1 课时");
    let config = ws.config().clone();
    drop(ws);
    let db = Connection::open(config.database_path()).unwrap();
    db.execute_batch("DROP TABLE curriculum_bindings;DROP TABLE curriculum_nodes;DELETE FROM workspace_meta WHERE key='projection_version';").unwrap();
    let body: String = db
        .query_row("SELECT payload FROM questions", [], |r| r.get(0))
        .unwrap();
    drop(db);
    let ws = Workspace::open(config.clone()).unwrap();
    assert_eq!(ws.question_get(a["id"].as_i64().unwrap()).unwrap(), a);
    let db = Connection::open(config.database_path()).unwrap();
    assert_eq!(
        body,
        db.query_row::<String, _, _>("SELECT payload FROM questions", [], |r| r.get(0))
            .unwrap()
    );
    assert_eq!(
        ws.curriculum_tree().unwrap()["nodes"]
            .as_array()
            .unwrap()
            .len(),
        curriculum::seed().len()
    );
    drop(db);
    drop(ws);
    drop(dir);
}

#[test]
fn retrieval_v2_curriculum_nodes_fallback_assigns_weekend_questions_and_yields_to_teacher_bindings() {
    let (_dir, ws) = setup();
    let w = ws
        .question_insert(json!({
            "source_key": "course:week14:q1",
            "chapter": "周末作业",
            "lesson": "第14周周末作业",
            "stem_html": "<p>因式分解测试</p>",
            "knowledge": [],
            "methods": []
        }))
        .unwrap();
    let wid = w["id"].as_i64().unwrap();
    assert_eq!(ws.curriculum_question(wid).unwrap()["unassigned"], true);

    let rq = ws.retrieval_question(wid).unwrap();
    let db = Connection::open(ws.config().database_path()).unwrap();
    let rp = json!({
        "state": "usable",
        "profile": {
            "source_key": "course:week14:q1",
            "expected_revision": 1,
            "binding_mode": "revision",
            "profile_revision": 1,
            "content_digest": rq["content_digest"],
            "asset_hashes": rq["asset_hashes"],
            "answer_digest": rq["answer_digest"],
            "semantic_version": 2,
            "quality_version": 1,
            "status": "usable",
            "domain": "algebra",
            "reasons": [],
            "curriculum_nodes": ["pep:8a:17.1", "pep:8a:17.2"],
            "entities": [],
            "facts": [],
            "anchors": [],
            "provenance": "test",
            "parts": [{
                "scope": "整题",
                "goal": "factor",
                "conditions": [],
                "variants": [],
                "routes": [],
                "model_id": "factorization_multi_step",
                "secondary_models": [],
                "solution_summary": "先提公因式再用公式法。"
            }]
        }
    });
    db.execute(
        "INSERT INTO retrieval_profiles(id, payload) VALUES ('course:week14:q1', ?)",
        [rp.to_string()],
    )
    .unwrap();
    drop(db);
    ws.rebuild_projections().unwrap();

    let info = ws.curriculum_question(wid).unwrap();
    assert_eq!(info["unassigned"], false);
    assert_eq!(info["placements"].as_array().unwrap().len(), 2);
    assert_eq!(info["placements"][0]["origin"], "retrieval_v2");
    assert_eq!(info["placements"][0]["node_id"], "pep:8a:17.1");
    assert_eq!(
        ws.questions_list(&QuestionFilter {
            curriculum_node: "pep:8a:ch17".into(),
            ..Default::default()
        })
        .unwrap()
        .total,
        1
    );
    assert_eq!(
        ws.questions_list(&QuestionFilter {
            curriculum_unassigned: true,
            ..Default::default()
        })
        .unwrap()
        .total,
        0
    );

    // Explicit teacher placement overrides retrieval_v2 cleanly
    place(&ws, vec![target(&ws, &w)], "整题", vec!["pep:8a:16.3"], false).unwrap();
    let overridden = ws.curriculum_question(wid).unwrap();
    assert_eq!(overridden["placements"].as_array().unwrap().len(), 1);
    assert_eq!(overridden["placements"][0]["origin"], "question_explicit");
    assert_eq!(overridden["placements"][0]["node_id"], "pep:8a:16.3");
}
