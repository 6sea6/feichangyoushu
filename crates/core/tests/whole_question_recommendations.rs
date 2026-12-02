use math_bank_core::{CoreError, Workspace, WorkspaceConfig, taxonomy::TaxonomyTerm};
use serde_json::json;

fn insert(
    ws: &Workspace,
    key: &str,
    stem: &str,
    knowledge: &[&str],
    methods: &[&str],
    level: i64,
) -> i64 {
    ws.question_insert(json!({"source_key":key,"stem_html":stem,"knowledge":knowledge,"methods":methods,"difficulty":level})).unwrap()["id"].as_i64().unwrap()
}

#[test]
fn both_entries_react_to_new_vocabulary_and_exercises_without_reopen() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = Workspace::open(WorkspaceConfig::new(tmp.path()).unwrap()).unwrap();
    let id = insert(
        &ws,
        "first",
        "星轮投影",
        &["自定义标签"],
        &["M01", "M57"],
        3,
    );
    let second = insert(
        &ws,
        "second",
        "展开曲面",
        &["自定义标签"],
        &["M01", "M57"],
        4,
    );
    let mid = ws.mistake_create(&json!({"question_id":id})).unwrap()["id"]
        .as_i64()
        .unwrap();
    let detail = || ws.recommendations_list(id, 12).unwrap();
    let mistake = || ws.mistake_practice_list(mid).unwrap();
    assert_eq!(detail()["total"], 0);
    assert!(mistake()["items"].as_array().unwrap().is_empty());
    let local:TaxonomyTerm=serde_json::from_value(json!({"id":"local","kind":"subtopic","name":"自定义标签","parent_id":"T01","curriculum_tier":"core"})).unwrap();
    ws.taxonomy_create(local).unwrap();
    let topic = insert(&ws, "parent", "不同正文", &["T01"], &["M57"], 1);
    let weak = insert(&ws, "weak", "完全不同", &["local"], &["M57"], 3);
    let weak_only = insert(&ws, "only-weak", "截面", &[], &["M57"], 3);
    let newer = insert(&ws, "new", "附加练习", &["local"], &["M01"], 3);
    let material = insert(
        &ws,
        "reading",
        "知识梳理：阅读下面的介绍。",
        &["local"],
        &["M01"],
        3,
    );
    let duplicate = insert(&ws, "duplicate", "<b>星轮投影</b>", &["local"], &["M01"], 3);
    let duplicate_candidate = insert(
        &ws,
        "duplicate-candidate",
        "<i>展开曲面</i>",
        &["local"],
        &["M01", "M57"],
        4,
    );
    let details = detail();
    let notes = mistake();
    let items = details["items"].as_array().unwrap();
    let ids: Vec<_> = items.iter().map(|r| r["id"].as_i64().unwrap()).collect();
    assert_eq!(
        ids,
        notes["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["question_id"].as_i64().unwrap())
            .collect::<Vec<_>>()
    );
    assert_eq!(ids.len(), 4);
    for excluded in [weak_only, material, duplicate, duplicate_candidate] {
        assert!(!ids.contains(&excluded));
    }
    let row = |id| items.iter().find(|r| r["id"] == id).unwrap();
    assert_eq!(row(second)["recommendation_tier"], "focused");
    assert_eq!(row(newer)["recommendation_tier"], "focused");
    assert_eq!(row(second)["evidence"]["subtopics"], json!(["自定义标签"]));
    assert_eq!(row(second)["recommendation_group"], "提升");
    assert_eq!(row(topic)["recommendation_group"], "巩固");
    assert_eq!(row(weak)["recommendation_tier"], "topic_related");
    assert_eq!(row(topic)["recommendation_tier"], "topic_related");
    assert!(
        !row(weak)["evidence"]["weak_methods"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(details["groups"]["提升"][0]["id"], second);
    assert_eq!(
        ws.recommendations_list(id, 0).unwrap()["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert!(matches!(
        ws.recommendations_list(8888, 12),
        Err(CoreError::NotFound(_))
    ));
}

#[test]
fn rare_tag_needs_independent_evidence_and_formula_reprint_is_only_a_hint() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = Workspace::open(WorkspaceConfig::new(tmp.path()).unwrap()).unwrap();
    for n in 0..60 {
        insert(&ws, &format!("f{n}"), &format!("subject{n}"), &[], &[], 2);
    }
    let left = "<math><mfrac><mrow><mi>x</mi><mo>+</mo><mi>y</mi></mrow><mn>3</mn></mfrac></math>";
    let id = insert(&ws, "query", &format!("比较{left}"), &["T01.02"], &[], 3);
    let rare = insert(
        &ws,
        "rare",
        &format!("推演{}", left.replace(">3<", ">7<")),
        &["T01.02"],
        &[],
        3,
    );
    let same_formula = insert(&ws, "repeat", &format!("估计{left}"), &[], &[], 3);
    let noise = insert(&ws, "noise", "日历", &["T01.02"], &[], 3);
    // Before this shape is distinctive enough on its own, only the shared
    // topic qualifies. Growing the corpus changes IDF immediately.
    let before = ws.recommendations_list(id, 12).unwrap();
    assert_eq!(
        before["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == rare)
            .unwrap()["recommendation_tier"],
        "topic_related"
    );
    for n in 60..80 {
        insert(&ws, &format!("f{n}"), &format!("subject{n}"), &[], &[], 2);
    }
    let rows = ws.recommendations_list(id, 12).unwrap();
    let row = |id| {
        rows["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == id)
            .unwrap()
    };
    assert_eq!(row(rare)["recommendation_tier"], "focused");
    assert_eq!(row(rare)["evidence"]["repeated_formulas"], 0);
    assert_eq!(row(same_formula)["recommendation_tier"], "text_fallback");
    assert_eq!(row(same_formula)["evidence"]["repeated_formulas"], 1);
    assert_eq!(row(noise)["recommendation_tier"], "topic_related");
    let unary = "<math><msqrt><mn>7</mn></msqrt></math>";
    let root = insert(&ws, "root", &format!("比较{unary}"), &["T01"], &[], 3);
    let same_root = insert(&ws, "root-two", &format!("估计{unary}"), &["T01"], &[], 3);
    let related = ws.recommendations_list(root, 12).unwrap();
    let literal = related["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == same_root)
        .unwrap();
    assert_eq!(literal["evidence"]["repeated_formulas"], 1);
    let plain = insert(&ws, "plain", "观察风车叶片转动的角度", &[], &[], 3);
    let contrast = insert(&ws, "contrast", "观察风车叶片转动的方向", &[], &[], 3);
    assert_eq!(
        ws.recommendations_list(plain, 1).unwrap()["items"][0]["id"],
        contrast
    );
}
