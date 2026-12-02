use math_bank_core::{
    Workspace, WorkspaceConfig,
    taxonomy::{TaxonomyTerm, TermKind, WeightTier},
};
use rusqlite::Connection;
use serde_json::json;

fn tags(db: &Connection, id: i64) -> Vec<(String, bool)> {
    db.prepare("SELECT term_id,inherited FROM question_tags WHERE question_id=? ORDER BY term_id,inherited")
        .unwrap().query_map([id], |r| Ok((r.get(0)?,r.get(1)?))).unwrap().collect::<Result<_,_>>().unwrap()
}

#[test]
fn vocabulary_changes_reproject_existing_labels_atomically_and_survive_reopen() {
    let tmp = tempfile::tempdir().unwrap();
    let config = WorkspaceConfig::new(tmp.path().join("workspace")).unwrap();
    let ws = Workspace::open(config.clone()).unwrap();
    let seed = ws.taxonomy_list().unwrap();
    assert_eq!(
        seed.iter().filter(|t| t.kind == TermKind::Topic).count(),
        28
    );
    assert_eq!(
        seed.iter().filter(|t| t.kind == TermKind::Subtopic).count(),
        192
    );
    assert_eq!(
        seed.iter()
            .filter(|t| t.weight_tier == Some(WeightTier::Strong))
            .count(),
        56
    );
    assert_eq!(
        seed.iter()
            .filter(|t| t.weight_tier == Some(WeightTier::Weak))
            .count(),
        11
    );
    let question = ws.question_insert(json!({"source_key":"sample","stem_html":"例题","knowledge":["新考点","有理数"],"methods":["M01"]})).unwrap();
    let id = question["id"].as_i64().unwrap();
    let db = Connection::open(config.database_path()).unwrap();
    let mut term: TaxonomyTerm = serde_json::from_value(json!({"id":"local.1","kind":"subtopic","name":"新考点","parent_id":"T01","curriculum_tier":"extension"})).unwrap();
    ws.taxonomy_create(term.clone()).unwrap();
    assert_eq!(
        tags(&db, id),
        [
            ("M01".into(), false),
            ("T01".into(), false),
            ("T01".into(), true),
            ("local.1".into(), false)
        ]
    );
    term.name = "新名称".into();
    term.parent_id = Some("T02".into());
    term.aliases = vec!["新别名".into()];
    ws.taxonomy_update("local.1", term.clone()).unwrap();
    assert_eq!(
        tags(&db, id),
        [
            ("M01".into(), false),
            ("T01".into(), false),
            ("T02".into(), true),
            ("local.1".into(), false)
        ]
    );
    let revision = ws.workspace_revision().unwrap();
    let mut bad = term.clone();
    bad.parent_id = Some("M01".into());
    assert!(ws.taxonomy_update("local.1", bad).is_err());
    assert_eq!(ws.workspace_revision().unwrap(), revision);
    let second = ws.question_insert(json!({"source_key":"another","stem_html":"独立题","knowledge":["新别名"],"methods":["新名称"]})).unwrap()["id"].as_i64().unwrap();
    assert_eq!(
        tags(&db, second),
        [("T02".into(), true), ("local.1".into(), false)]
    );
    term.active = false;
    ws.taxonomy_update("local.1", term.clone()).unwrap();
    assert!(tags(&db, second).is_empty());
    term.active = true;
    term.aliases.clear();
    ws.taxonomy_update("local.1", term).unwrap();
    assert!(tags(&db, second).is_empty());
    assert_eq!(ws.question_get(id).unwrap(), question);
    drop(ws);
    db.execute(
        "UPDATE workspace_meta SET value='3' WHERE key='projection_version'",
        [],
    )
    .unwrap();
    db.execute_batch("DELETE FROM question_tags; DROP TABLE question_documents")
        .unwrap();
    let ws = Workspace::open(config).unwrap();
    assert_eq!(tags(&db, id).len(), 4);
    assert!(tags(&db, second).is_empty());
    assert_eq!(ws.taxonomy_list().unwrap().len(), seed.len() + 1);
    assert_eq!(
        db.query_row("SELECT count(*) FROM question_documents", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        2
    );
}

#[test]
fn whole_question_postings_and_formula_keys_follow_edit_and_delete() {
    let tmp = tempfile::tempdir().unwrap();
    let config = WorkspaceConfig::new(tmp.path().join("workspace")).unwrap();
    let ws = Workspace::open(config.clone()).unwrap();
    let db = Connection::open(config.database_path()).unwrap();
    let html = "<p>已知条件</p><p>条件为ABC12。</p><math><mfrac><mi>x</mi><mn>3</mn></mfrac></math><p>y<sup>2</sup></p>";
    let insert = |key: &str, html: &str| {
        ws.question_insert(json!({"source_key":key,"stem_html":html}))
            .unwrap()["id"]
            .as_i64()
            .unwrap()
    };
    let first = insert("one", html);
    let other = insert("two", &html.replace(">3<", ">4<").replace(">x<", ">z<"));
    let identical = insert(
        "three",
        &html.replace("<p>已知条件", "<p class='layout'>已知条件"),
    );
    let formula = |id| {
        db.query_row(
            "SELECT skeleton,fingerprint FROM question_formulas WHERE question_id=? AND position=0",
            [id],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        )
        .unwrap()
    };
    let reprint = |id| {
        db.query_row(
            "SELECT reprint FROM question_documents WHERE question_id=?",
            [id],
            |r| r.get::<_, String>(0),
        )
        .unwrap()
    };
    assert_eq!(formula(first).0, formula(other).0);
    assert_ne!(formula(first).1, formula(other).1);
    assert_eq!(reprint(first), reprint(identical));
    let script = insert(
        "mathml-script",
        &html.replace(
            "y<sup>2</sup>",
            "<math><msup><mi>y</mi><mn>2</mn></msup></math>",
        ),
    );
    assert_eq!(reprint(first), reprint(script));
    assert_ne!(reprint(first), reprint(other));
    let tf = |id, term: &str| {
        db.query_row(
            "SELECT coalesce(sum(tf),0) FROM question_postings WHERE question_id=? AND term=?",
            rusqlite::params![id, term],
            |r| r.get::<_, i64>(0),
        )
        .unwrap()
    };
    assert_eq!(tf(first, "条件"), 2);
    assert_eq!(tf(first, "abc12"), 1);
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM question_formulas WHERE question_id=?",
            [first],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        2
    );
    ws.question_update(
        first,
        1,
        json!({"stem_html":"<p>更换整题</p>"})
            .as_object()
            .unwrap()
            .clone(),
    )
    .unwrap();
    assert_eq!(tf(first, "条件"), 0);
    assert_eq!(tf(first, "整题"), 1);
    assert_ne!(reprint(first), reprint(identical));
    ws.question_delete(other).unwrap();
    for table in [
        "question_documents",
        "question_postings",
        "question_formulas",
        "question_tags",
    ] {
        assert_eq!(
            db.query_row(
                &format!("SELECT count(*) FROM {table} WHERE question_id=?"),
                [other],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            0
        );
    }
    assert!(db.query_row("SELECT token_count=(SELECT sum(tf) FROM question_postings WHERE question_id=?1) FROM question_documents WHERE question_id=?1",[first],|r|r.get::<_,bool>(0)).unwrap());
}
