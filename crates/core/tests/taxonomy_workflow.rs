use math_bank_core::{CoreError, Workspace, WorkspaceConfig};
use serde_json::{Value, json};
fn term(ws: &Workspace) {
    ws.taxonomy_create(serde_json::from_value(json!({"id":"local","kind":"subtopic","parent_id":"T01","name":"星图","aliases":["投影"],"curriculum_tier":"core"})).unwrap()).unwrap();
}
fn add(ws: &Workspace, key: &str, body: &str, knowledge: &[&str], reviewed: bool) -> Value {
    ws.question_insert(json!({"source_key":key,"stem_html":body,"pages":[{"id":"a","html":body}],"answer_html":"<p>教师答案</p>","notes":"既有笔记","reviewed":reviewed,"answer_reviewed":!reviewed,"knowledge":knowledge,"source_image":"/assets/diagram.svg","custom":{"large":9007199254740993_u64}})).unwrap()
}
fn lookup(ws: &Workspace, examples: Vec<i64>, words: Vec<&str>) -> Value {
    ws.taxonomy_reverse_lookup(
        &serde_json::from_value(json!({"term_id":"local","keywords":words,"example_ids":examples}))
            .unwrap(),
    )
    .unwrap()
}
fn target(q: &Value) -> Value {
    json!({"id":q["id"],"source_key":q["source_key"],"expected_revision":q["revision"]})
}
fn batch(
    ws: &Workspace,
    targets: Vec<Value>,
    knowledge: Value,
    methods: Value,
) -> Result<Value, CoreError> {
    ws.questions_batch_tag(
        &serde_json::from_value(json!({"targets":targets,"knowledge":knowledge,"methods":methods}))
            .unwrap(),
    )
}
fn protected(mut q: Value) -> Value {
    for k in ["knowledge", "methods", "revision", "updated_at"] {
        q.as_object_mut().unwrap().remove(k);
    }
    q
}

#[test]
fn reverse_channels_and_safe_batch_feed_both_entries_immediately() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = Workspace::open(WorkspaceConfig::new(tmp.path()).unwrap()).unwrap();
    let a = add(&ws, "a", "投影测量 x+2", &["自由标签"], false);
    let b = add(&ws, "b", "绘制星图 y+3", &[], true);
    let parent = add(&ws, "p", "圆周", &["T01"], false);
    let formula = add(&ws, "f", "估算 t+8", &[], true);
    let keyword = add(&ws, "k", "重心研究", &[], true);
    let example = add(&ws, "e", "画出 z+7", &[], true);
    add(&ws, "material", "知识梳理：投影的概念", &[], false);
    add(&ws, "existing", "投影训练", &["星图"], true);
    let id = a["id"].as_i64().unwrap();
    let other = b["id"].as_i64().unwrap();
    let mid = ws.mistake_create(&json!({"question_id":id})).unwrap()["id"]
        .as_i64()
        .unwrap();
    term(&ws);
    let result = lookup(&ws, vec![example["id"].as_i64().unwrap()], vec!["重心"]);
    let rows = result["items"].as_array().unwrap();
    assert!(!rows.iter().any(|r|r["question"]["id"]==parent["id"]),"领域冲突不能靠大知识点进入可靠补标");
    assert_eq!(rows.len(), 4, "{result}");
    for (q, text) in [
        (&a, "检索词项"),
        (&b, "检索词项"),
        (&formula, "公式结构"),
        (&keyword, "检索词项"),
    ] {
        let row = rows
            .iter()
            .find(|r| r["question"]["id"] == q["id"])
            .unwrap();
        assert!(row["reasons"].to_string().contains(text));
        assert_eq!(target(&row["question"]), target(q));
    }
    let before = ws.workspace_revision().unwrap();
    let change = batch(
        &ws,
        vec![target(&a), target(&b)],
        json!({"add":["local"]}),
        json!({"add":["M01"]}),
    )
    .unwrap();
    assert_eq!(change["changed_ids"], json!([id, other]));
    assert_eq!(ws.workspace_revision().unwrap(), before + 1);
    let aa = ws.question_get(id).unwrap();
    let bb = ws.question_get(other).unwrap();
    assert_eq!(protected(aa.clone()), protected(a));
    assert_eq!(protected(bb.clone()), protected(b));
    assert_eq!(aa["knowledge"], json!(["自由标签", "星图"]));
    assert_eq!(
        batch(&ws, vec![target(&aa)], json!({"add":["local"]}), json!({})).unwrap()["changed_ids"],
        json!([])
    );
    assert_eq!(ws.workspace_revision().unwrap(), before + 1);
    assert!(
        !lookup(&ws, vec![], vec![])["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["question"]["id"] == id)
    );
    for (result, key) in [
        (ws.recommendations_list(id, 12).unwrap(), "id"),
        (ws.mistake_practice_list(mid).unwrap(), "question_id"),
    ] {
        let row = result["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r[key] == other)
            .unwrap();
        assert_eq!(row["recommendation_tier"], "focused");
    }
    let mut t = ws
        .taxonomy_list()
        .unwrap()
        .into_iter()
        .find(|t| t.id == "local")
        .unwrap();
    t.name = "新名称".into();
    ws.taxonomy_update("local", t).unwrap();
    batch(
        &ws,
        vec![target(&aa)],
        json!({"remove":["local"]}),
        json!({"remove":["M01"]}),
    )
    .unwrap();
    assert_eq!(
        ws.question_get(id).unwrap()["knowledge"],
        json!(["自由标签"])
    );
    assert_eq!(ws.question_get(id).unwrap()["methods"], json!([]));
}

#[test]
fn stale_revisions_and_source_keys_report_conflicts_and_roll_back_every_target() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = Workspace::open(WorkspaceConfig::new(tmp.path()).unwrap()).unwrap();
    term(&ws);
    let qs: Vec<_> = ["a", "b", "c"]
        .map(|k| add(&ws, k, k, &[], false))
        .into_iter()
        .collect();
    let mut targets: Vec<_> = qs.iter().map(target).collect();
    targets[1]["expected_revision"] = json!(77);
    targets[2]["source_key"] = json!("different");
    let before = ws.workspace_revision().unwrap();
    match batch(&ws, targets, json!({"add":["local"]}), json!({})).unwrap_err() {
        CoreError::ContentConflict { errors, .. } => {
            assert_eq!(errors.len(), 2);
            assert_eq!(errors[0]["field"], "revision");
            assert_eq!(errors[1]["field"], "source_key");
        }
        error => panic!("{error}"),
    }
    assert!(batch(&ws, vec![target(&qs[0])], json!({"add":["M01"]}), json!({})).is_err());
    let mut t = ws
        .taxonomy_list()
        .unwrap()
        .into_iter()
        .find(|t| t.id == "T01")
        .unwrap();
    assert_eq!(before, ws.workspace_revision().unwrap());
    t.active = false;
    ws.taxonomy_update("T01", t).unwrap();
    assert!(
        batch(
            &ws,
            vec![target(&qs[0])],
            json!({"add":["local"]}),
            json!({})
        )
        .is_err()
    );
    for q in qs {
        assert_eq!(ws.question_get(q["id"].as_i64().unwrap()).unwrap(), q);
    }
}
