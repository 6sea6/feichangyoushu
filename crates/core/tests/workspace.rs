use math_bank_core::{CoreError, QuestionFilter, QuestionPatch, Workspace, WorkspaceConfig};
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use tempfile::TempDir;

fn workspace() -> (TempDir, Workspace) {
    let directory = tempfile::tempdir().unwrap();
    let config = WorkspaceConfig::new(directory.path().join("独立 工作区")).unwrap();
    let workspace = Workspace::open(config).unwrap();
    (directory, workspace)
}

fn record(source: &str) -> Value {
    json!({
        "source_key":source,"stem_html":"<p>条件与问题.</p>",
        "plain_text":"条件与问题", "revision":1,"group":"教材","chapter":"第二章",
        "lesson":"第一课时","difficulty":3,"knowledge":["分式"],"methods":["通分"],
        "notes":"", "future_data":{"中文":"α + √2","nested":[null,[],{}]},
        "answer_reviewed":true,"reviewed":true
    })
}

fn patch(identity: i64, revision: i64, changes: Value) -> QuestionPatch {
    QuestionPatch {
        id: identity,
        expected_revision: revision,
        changes: changes.as_object().unwrap().clone(),
    }
}

#[test]
fn configuration_has_no_filesystem_side_effects_and_requires_absolute_path() {
    let directory = tempfile::tempdir().unwrap();
    let requested = directory.path().join("尚不存在");
    let config = WorkspaceConfig::new(&requested).unwrap();
    assert!(!requested.exists());
    assert_eq!(config.database_path(), requested.join("bank.sqlite3"));
    assert!(matches!(
        WorkspaceConfig::new("data"),
        Err(CoreError::InvalidWorkspace)
    ));
    let workspace = Workspace::open(config).unwrap();
    let metadata = workspace.metadata().unwrap();
    assert_eq!(
        metadata["counts"],
        json!({"questions":0,"baskets":0,"mistakes":0,"assets":0})
    );
    assert_eq!(metadata["groups"], json!([]));
    assert_eq!(metadata["knowledge"], json!([]));
    assert_eq!(metadata["default_import_path"], "");
}

#[test]
fn unknown_private_json_keys_survive_rebuild_read_and_metadata_update() {
    let (_directory, workspace) = workspace();
    let config = workspace.config().clone();
    let connection = Connection::open(config.database_path()).unwrap();
    let mut original = record("course:private-json-keys");
    let mut future = serde_json::Map::new();
    future.insert(
        "$serde_json::private::Number".into(),
        Value::String("42".into()),
    );
    future.insert(
        "$serde_json::private::RawValue".into(),
        Value::String("[1,2]".into()),
    );
    original["future_data"] = Value::Object(future);
    connection
        .execute(
            "INSERT INTO questions(id,source_key,payload) VALUES (19,?,?)",
            params![
                original["source_key"].as_str().unwrap(),
                serde_json::to_string(&original).unwrap()
            ],
        )
        .unwrap();
    drop(connection);
    drop(workspace);
    let reopened = Workspace::open(config).unwrap();
    assert_eq!(
        reopened.question_get(19).unwrap()["future_data"],
        original["future_data"]
    );
    assert_eq!(
        reopened
            .questions_list(&QuestionFilter::default())
            .unwrap()
            .items[0]["future_data"],
        original["future_data"]
    );
    let updated = reopened
        .question_update(
            19,
            1,
            json!({"notes":"本地备注"}).as_object().unwrap().clone(),
        )
        .unwrap();
    assert_eq!(updated["future_data"], original["future_data"]);
    assert_eq!(
        reopened.question_get(19).unwrap()["future_data"],
        original["future_data"]
    );
}

#[test]
fn legacy_tables_and_unknown_payload_fields_survive_rebuild_and_base_backup() {
    let (directory, workspace) = workspace();
    let inserted = workspace
        .question_insert(record("course:source:stable"))
        .unwrap();
    let identity = inserted["id"].as_i64().unwrap();
    let connection = Connection::open(workspace.config().database_path()).unwrap();
    let personal = r#"{"unknown_personal":{"保留":true},"question_ids":[1]}"#;
    connection
        .execute("INSERT INTO baskets(id,payload) VALUES (41,?)", [personal])
        .unwrap();
    connection
        .execute(
            "INSERT INTO snapshots(id,basket_id,payload) VALUES (51,41,?)",
            [personal],
        )
        .unwrap();
    connection
        .execute(
            "INSERT INTO mistakes(id,question_id,payload) VALUES (61,?,?)",
            params![identity, personal],
        )
        .unwrap();
    connection
        .execute("INSERT INTO jobs(id,payload) VALUES (71,?)", [personal])
        .unwrap();
    connection
        .execute(
            "INSERT INTO settings(key,payload) VALUES ('未来设置',?)",
            [personal],
        )
        .unwrap();
    connection
        .execute(
            "INSERT INTO datasets(id,payload) VALUES ('稳定课程',?)",
            [personal],
        )
        .unwrap();
    let raw_before: String = connection
        .query_row(
            "SELECT payload FROM questions WHERE id=?",
            [identity],
            |row| row.get(0),
        )
        .unwrap();
    workspace.rebuild_projections().unwrap();
    let raw_after: String = connection
        .query_row(
            "SELECT payload FROM questions WHERE id=?",
            [identity],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(raw_before, raw_after);
    let target = directory.path().join("兼容备份.sqlite3");
    workspace.backup_base_database(&target).unwrap();
    let backup = Connection::open(target).unwrap();
    let mut tables: Vec<String> = backup
        .prepare("SELECT name FROM sqlite_master WHERE type='table' ORDER BY name")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    tables.sort();
    assert_eq!(
        tables,
        [
            "baskets",
            "curriculum_bindings",
            "curriculum_nodes",
            "datasets",
            "jobs",
            "mistakes",
            "questions",
            "recommendation_edges",
            "recommendation_feedback",
            "retrieval_profiles",
            "settings",
            "snapshots",
            "solution_drafts",
            "taxonomy_terms"
        ]
    );
    assert_eq!(
        backup
            .query_row::<i64, _, _>(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='index' AND sql IS NOT NULL",
                [],
                |row| row.get(0)
            )
            .unwrap(),
        0
    );
    for query in [
        "SELECT payload FROM baskets WHERE id=41",
        "SELECT payload FROM snapshots WHERE id=51",
        "SELECT payload FROM mistakes WHERE id=61",
        "SELECT payload FROM jobs WHERE id=71",
        "SELECT payload FROM settings WHERE key='未来设置'",
        "SELECT payload FROM datasets WHERE id='稳定课程'",
    ] {
        let actual: String = backup
            .query_row(query, [], |row| row.get(0))
            .unwrap();
        assert_eq!(actual, personal);
    }
    let recovered: Value = serde_json::from_str(
        &backup
            .query_row::<String, _, _>("SELECT payload FROM questions", [], |row| row.get(0))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(recovered["future_data"], inserted["future_data"]);
    assert!(recovered.get("id").is_none());
    assert_eq!(
        backup
            .query_row::<String, _, _>("PRAGMA integrity_check", [], |row| row.get(0))
            .unwrap(),
        "ok"
    );
    assert!(workspace.backup_base_database(directory.path()).is_err());
}

#[test]
fn reopening_legacy_database_builds_projections_without_rewriting_any_record() {
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("bank.sqlite3");
    let legacy = Connection::open(&database).unwrap();
    legacy.execute_batch("CREATE TABLE questions(id INTEGER PRIMARY KEY,source_key TEXT UNIQUE,payload TEXT NOT NULL);").unwrap();
    let raw = serde_json::to_string_pretty(&record("old:question")).unwrap();
    legacy
        .execute(
            "INSERT INTO questions(id,source_key,payload) VALUES (1003,'old:question',?)",
            [&raw],
        )
        .unwrap();
    drop(legacy);
    let workspace = Workspace::open(WorkspaceConfig::new(directory.path()).unwrap()).unwrap();
    let page = workspace
        .questions_list(&QuestionFilter::default())
        .unwrap();
    assert_eq!(page.total, 1);
    assert_eq!(page.items[0]["id"], 1003);
    let actual: String = Connection::open(database)
        .unwrap()
        .query_row("SELECT payload FROM questions", [], |row| row.get(0))
        .unwrap();
    assert_eq!(actual, raw);
}

#[test]
fn pagination_reads_only_the_current_page_payload_and_clamps_inputs() {
    let (_directory, workspace) = workspace();
    for identity in 1..=33 {
        workspace
            .question_insert(record(&format!("source:{identity}")))
            .unwrap();
    }
    let connection = Connection::open(workspace.config().database_path()).unwrap();
    connection
        .execute(
            "UPDATE questions SET payload='deliberately broken JSON' WHERE id=1",
            [],
        )
        .unwrap();
    let metadata = workspace.metadata().unwrap();
    assert_eq!(metadata["counts"]["questions"], 33);
    assert_eq!(metadata["knowledge"], json!(["分式"]));
    assert_eq!(metadata["question_type_counts"]["待判断"], 33);
    let first = workspace
        .questions_list(&QuestionFilter::default())
        .unwrap();
    assert_eq!(
        (first.total, first.items.len(), first.page_size),
        (33, 16, 16)
    );
    assert_eq!(first.items[0]["id"], 33);
    assert_eq!(first.items[15]["id"], 18);
    let third = QuestionFilter {
        page: 3,
        ..Default::default()
    };
    assert!(workspace.questions_list(&third).is_err());
    let clamped = workspace
        .questions_list(&QuestionFilter {
            page: -3,
            page_size: 0,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(
        (clamped.page, clamped.page_size, clamped.items.len()),
        (1, 1, 1)
    );
    let huge = workspace
        .questions_list(&QuestionFilter {
            page: i64::MAX,
            page_size: i64::MAX,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(huge.page_size, 100);
    assert!(huge.items.is_empty());
    let baseline = workspace.workspace_revision().unwrap();
    assert!(workspace.rebuild_projections().is_err());
    assert_eq!(workspace.workspace_revision().unwrap(), baseline);
    assert_eq!(
        workspace
            .questions_list(&QuestionFilter::default())
            .unwrap()
            .total,
        33
    );
}

#[test]
fn search_matches_id_curriculum_and_v2_models_without_legacy_knowledge_or_stem_noise() {
    let (_directory, workspace) = workspace();
    let mut first = record("alpha");
    first["plain_text"] = "题干独有词条".into();
    first["notes"] = "备注独有词条".into();
    first["knowledge"] = json!(["旧知识点独有词", "提公因式法分解因式"]);
    first["methods"] = json!(["仅方法独有词"]);
    first["lesson"] = "18.5 分式方程".into();
    workspace.question_insert(first).unwrap();

    let mut second = record("beta");
    second["plain_text"] = "因式分解 仅在题干出现".into();
    second["knowledge"] = json!(["分式运算"]);
    second["methods"] = json!(["先因式分解再约分/通分"]);
    second["lesson"] = "第14周周末作业".into();
    workspace.question_insert(second).unwrap();

    // Attach a Retrieval V2 profile with controlled model_ids & curriculum_nodes to question 2.
    let q2_info = workspace.retrieval_question(2).unwrap();
    let db = Connection::open(workspace.config().database_path()).unwrap();
    let rp = json!({
        "state": "usable",
        "profile": {
            "source_key": "beta",
            "expected_revision": q2_info["expected_revision"],
            "binding_mode": "revision",
            "profile_revision": 1,
            "content_digest": q2_info["content_digest"],
            "asset_hashes": q2_info["asset_hashes"],
            "answer_digest": q2_info["answer_digest"],
            "semantic_version": 2,
            "quality_version": 1,
            "status": "usable",
            "domain": "mixed",
            "reasons": [],
            "curriculum_nodes": ["pep:8b:20.1"],
            "entities": [],
            "facts": [],
            "anchors": [],
            "provenance": "test",
            "parts": [{
                "scope": "整题",
                "goal": "find_length",
                "conditions": [],
                "variants": [],
                "routes": [],
                "model_id": "folding_pythagoras",
                "secondary_models": ["reflection_shortest", "factorization_multi_step"],
                "solution_summary": "折叠保距后列勾股方程求解。"
            }]
        }
    });
    db.execute(
        "INSERT INTO retrieval_profiles(id, payload) VALUES ('beta', ?)",
        [rp.to_string()],
    )
    .unwrap();
    drop(db);
    workspace.rebuild_projections().unwrap();

    // 1. Curriculum section/chapter code & title match (case-insensitive via Unicode 15 casefold)
    for query in [
        "18.5 分式方程",
        "分式",              // chapter parent of 18.5
    ] {
        let page = workspace
            .questions_list(&QuestionFilter {
                q: query.into(),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(page.items.len(), 1, "{query}");
        assert_eq!(page.items[0]["id"], 1, "{query}");
    }

    // 2. Retrieval V2 controlled model Chinese labels (primary + secondary + factorization alias) & profile curriculum_nodes
    for query in [
        "折叠保距与勾股方程",
        "单直线反射最短路径",
        "因式分解",          // factorization_multi_step alias!
        "20.1 勾股定理",     // profile curriculum_nodes!
    ] {
        let page = workspace
            .questions_list(&QuestionFilter {
                q: query.into(),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(page.items.len(), 1, "{query}");
        assert_eq!(page.items[0]["id"], 2, "{query}");
        assert_eq!(
            page.items[0]["preview_models"],
            json!(["折叠保距与勾股方程求边", "单直线反射最短路径（将军饮马）", "综合多步、分组与十字相乘分解"])
        );
    }

    // 3. Legacy knowledge, stem plain_text, notes, and methods MUST NOT pollute top search results
    for query in [
        "旧知识点独有词",
        "提公因式法分解因式",
        "分式运算",
        "题干独有词条",
        "备注独有词条",
        "仅方法独有词",
        "仅在题干出现",
        "先因式分解再约分",
        "missing",
        "' OR 1=1 --",
    ] {
        assert_eq!(
            workspace
                .questions_list(&QuestionFilter {
                    q: query.into(),
                    ..Default::default()
                })
                .unwrap()
                .total,
            0,
            "should not match noise/legacy query: {query}"
        );
    }

    // 4. Cards APIs & retrieval_question expose preview_models / model_labels
    let cards = workspace.questions_get_many_cards(&[1, 2]).unwrap();
    assert_eq!(cards[0]["preview_models"], json!([]));
    assert_eq!(
        cards[1]["preview_models"],
        json!(["折叠保距与勾股方程求边", "单直线反射最短路径（将军饮马）", "综合多步、分组与十字相乘分解"])
    );

    // 5. Exact structured filter dropdowns (including backward-compatible filter fields) still work
    let query = QuestionFilter {
        group: "教材".into(),
        chapter: "第二章".into(),
        lesson: "18.5 分式方程".into(),
        method: "仅方法独有词".into(),
        knowledge: "提公因式法分解因式".into(),
        difficulty: Some(3),
        ..Default::default()
    };
    assert_eq!(workspace.questions_list(&query).unwrap().total, 1);
}

#[test]
fn numeric_shortcuts_match_ids_instead_of_searching_body_numbers() {
    let (_directory, workspace) = workspace();
    let mut first = record("first");
    first["plain_text"] = "正文含有题号2".into();
    workspace.question_insert(first).unwrap();
    workspace.question_insert(record("second")).unwrap();
    for query in [
        "2",
        "no2",
        "NO. 2",
        "# 0002",
        "no\u{001c}2",
        "#\u{001f}2",
        "0000000000000000000000000000000000002",
    ] {
        let page = workspace
            .questions_list(&QuestionFilter {
                q: query.into(),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0]["id"], 2);
    }
    for query in ["0", "99999999999999999999999999999999999"] {
        assert_eq!(
            workspace
                .questions_list(&QuestionFilter {
                    q: query.into(),
                    ..Default::default()
                })
                .unwrap()
                .total,
            0
        );
    }
}

#[test]
fn invalid_existing_revisions_never_fall_back_to_one_or_overwrite_legacy_records() {
    let (_directory, workspace) = workspace();
    let inserted = workspace
        .question_insert(record("revision-boundary"))
        .unwrap();
    let identity = inserted["id"].as_i64().unwrap();
    let revision = workspace.workspace_revision().unwrap();
    let connection = Connection::open(workspace.config().database_path()).unwrap();
    for invalid in [
        json!(null),
        json!("invalid"),
        json!(0),
        serde_json::from_str("9223372036854775808").unwrap(),
    ] {
        let mut content = inserted.clone();
        content["revision"] = invalid;
        connection
            .execute(
                "UPDATE questions SET payload=? WHERE id=?",
                params![serde_json::to_string(&content).unwrap(), identity],
            )
            .unwrap();
        assert!(matches!(
            workspace.question_update(
                identity,
                1,
                json!({"notes":"must not overwrite"})
                    .as_object()
                    .unwrap()
                    .clone()
            ),
            Err(CoreError::InvalidInput(_))
        ));
        assert_eq!(workspace.question_get(identity).unwrap(), content);
        assert_eq!(workspace.workspace_revision().unwrap(), revision);
    }
}

#[test]
fn atomic_updates_keep_unknown_fields_and_rollback_records_indexes_and_revision() {
    let (_directory, workspace) = workspace();
    let first = workspace.question_insert(record("first")).unwrap();
    workspace.question_insert(record("second")).unwrap();
    let before_revision = workspace.workspace_revision().unwrap();
    let failed = workspace.questions_update(&[
        patch(
            1,
            1,
            json!({"notes":"第一条不应保存", "knowledge":["更新标签"]}),
        ),
        patch(2, 99, json!({"notes":"冲突"})),
    ]);
    assert!(matches!(
        failed,
        Err(CoreError::RevisionConflict {
            id: 2,
            expected: 99,
            actual: 1
        })
    ));
    assert_eq!(workspace.question_get(1).unwrap(), first);
    assert_eq!(workspace.workspace_revision().unwrap(), before_revision);
    assert_eq!(
        workspace
            .questions_list(&QuestionFilter {
                knowledge: "更新标签".into(),
                ..Default::default()
            })
            .unwrap()
            .total,
        0
    );
    let changed = workspace
        .question_update(
            1,
            1,
            json!({"notes":"已修改", "knowledge":["更新标签"]})
                .as_object()
                .unwrap()
                .clone(),
        )
        .unwrap();
    assert_eq!(changed["revision"], 2);
    assert_eq!(changed["future_data"], first["future_data"]);
    assert_eq!(changed["answer_reviewed"], true);
    assert_eq!(changed["reviewed"], true);
    assert!(changed["updated_at"].as_str().unwrap().ends_with('Z'));
    assert_eq!(workspace.workspace_revision().unwrap(), before_revision + 1);
    assert_eq!(
        workspace
            .questions_list(&QuestionFilter {
                knowledge: "更新标签".into(),
                ..Default::default()
            })
            .unwrap()
            .total,
        1
    );
    assert_eq!(
        workspace
            .questions_list(&QuestionFilter {
                knowledge: "分式".into(),
                ..Default::default()
            })
            .unwrap()
            .total,
        1
    );
    assert_eq!(
        serde_json::to_value(CoreError::RevisionConflict {
            id: 1,
            expected: 1,
            actual: 2
        })
        .unwrap()["code"],
        "version_conflict"
    );
}

#[test]
fn invalid_or_duplicate_changes_leave_no_partial_write() {
    let (_directory, workspace) = workspace();
    workspace.question_insert(record("first")).unwrap();
    workspace.question_insert(record("second")).unwrap();
    let baseline = workspace.workspace_revision().unwrap();
    for invalid in [
        json!({"difficulty":6}),
        json!({"source_key":"overwritten"}),
        json!({"id":8}),
        json!({"revision":5}),
        json!({"stem_html":"<script>run()</script>"}),
        json!({"knowledge":"invalid-array-type"}),
    ] {
        assert!(
            workspace
                .questions_update(&[
                    patch(1, 1, json!({"notes":"不能写入"})),
                    patch(2, 1, invalid),
                ])
                .is_err()
        );
        assert_eq!(workspace.question_get(1).unwrap()["revision"], 1);
        assert_eq!(workspace.workspace_revision().unwrap(), baseline);
    }
    assert!(
        workspace
            .questions_update(&[
                patch(1, 1, json!({"notes":"新"})),
                patch(1, 2, json!({"notes":"重复"}))
            ])
            .is_err()
    );
    assert_eq!(workspace.question_get(1).unwrap()["revision"], 1);
}

#[test]
fn type_derivation_is_independent_of_identity_and_keeps_manual_override() {
    let (_directory, workspace) = workspace();
    let cases = [
        ("【题型：填空题】", Some("选择题"), "选择题 资料", "填空题"),
        (
            "【网页模型分类】\n【题型：填空题】",
            Some("选择题"),
            "资料",
            "选择题",
        ),
        ("【题型：选择题】【题型：解答题】", None, "资料", "解答题"),
        ("", None, "选择题 选择题", "待判断"),
        ("", None, "选择题 填空题", "待判断"),
    ];
    for (index, (notes, explicit, title, expected)) in cases.iter().enumerate() {
        for prefix in ["first", "renamed"] {
            let mut question = record(&format!("{prefix}:{index}"));
            question["notes"] = (*notes).into();
            question["title"] = (*title).into();
            if let Some(kind) = explicit {
                question["question_type"] = (*kind).into();
            }
            workspace.question_insert(question).unwrap();
        }
        let page = workspace
            .questions_list(&QuestionFilter {
                question_type: (*expected).into(),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(
            page.items
                .iter()
                .filter(|item| item["source_key"]
                    .as_str()
                    .unwrap()
                    .ends_with(&format!(":{index}")))
                .count(),
            2
        );
    }
}

#[test]
fn card_batch_and_list_strip_heavy_fields_while_preserving_course_layout() {
    let (_directory, workspace) = workspace();
    let mut heavy = record("heavy:1");
    heavy["source_pages"] = json!([{"id":"sp1","html":"<p>raw</p>"}]);
    heavy["package_baseline"] = json!({"stem_html":"<p>orig</p>"});
    heavy["source_original_html"] = json!("<p>html</p>");
    heavy["ocr_text"] = json!("raw ocr");
    heavy["latex"] = json!("x+1");
    heavy["course_layout"] = json!([{"id":"p1","figures":[{"id":"f1","src":"/a.png"}]}]);
    heavy["print_layout"] = json!({"figures":[{"id":"f1","role":"diagram"}]});
    let first = workspace.question_insert(heavy).unwrap();
    let mut second_doc = record("heavy:2");
    second_doc["latex"] = json!("y+2");
    let second = workspace.question_insert(second_doc).unwrap();
    let id1 = first["id"].as_i64().unwrap();
    let id2 = second["id"].as_i64().unwrap();

    let batch = workspace.questions_get_many_cards(&[id2, 9999, id1]).unwrap();
    assert_eq!(batch.len(), 2);
    assert_eq!(batch[0]["id"], id2);
    assert_eq!(batch[1]["id"], id1);
    for stripped in ["source_pages", "package_baseline", "source_original_html", "ocr_text", "latex"] {
        assert!(batch[1].get(stripped).is_none(), "{stripped} should be omitted on cards");
    }
    assert_eq!(batch[1]["course_layout"], first["course_layout"]);
    assert_eq!(batch[1]["print_layout"], first["print_layout"]);

    let page = workspace.questions_list_cards(&QuestionFilter::default()).unwrap();
    assert_eq!(page.total, 2);
    assert!(page.items.iter().all(|item| item.get("latex").is_none() && item.get("source_pages").is_none()));
    assert_eq!(workspace.question_get(id1).unwrap()["latex"], "x+1");
    assert!(workspace.question_get(id1).unwrap().get("source_pages").is_some());
}

#[test]
fn fuzzy_search_supports_aliases_abbreviations_typos_summaries_ranking_and_suggestions() {
    let (_directory, workspace) = workspace();
    let q1 = workspace.question_insert(record("fuzzy:1")).unwrap()["id"].as_i64().unwrap();
    let q2 = workspace.question_insert(record("fuzzy:2")).unwrap()["id"].as_i64().unwrap();
    let q3 = workspace.question_insert(record("fuzzy:3")).unwrap()["id"].as_i64().unwrap();
    let q4 = workspace.question_insert(record("fuzzy:4")).unwrap()["id"].as_i64().unwrap();
    let q5 = workspace.question_insert(record("fuzzy:5")).unwrap()["id"].as_i64().unwrap();

    let insert_profile = |db: &Connection, qid: i64, sk: &str, domain: &str, cnodes: Vec<&str>, model_id: &str, sec: Vec<&str>, summary: &str| {
        let info = workspace.retrieval_question(qid).unwrap();
        let rp = json!({
            "state": "usable",
            "profile": {
                "source_key": sk,
                "expected_revision": info["expected_revision"],
                "binding_mode": "revision",
                "profile_revision": 1,
                "content_digest": info["content_digest"],
                "asset_hashes": info["asset_hashes"],
                "answer_digest": info["answer_digest"],
                "semantic_version": 2,
                "quality_version": 1,
                "status": "usable",
                "domain": domain,
                "reasons": [],
                "curriculum_nodes": cnodes,
                "entities": [],
                "facts": [],
                "anchors": [],
                "provenance": "test",
                "parts": [{
                    "scope": "整题",
                    "goal": "find_length",
                    "conditions": [],
                    "variants": [],
                    "routes": [],
                    "model_id": model_id,
                    "secondary_models": sec,
                    "solution_summary": summary
                }]
            }
        });
        db.execute(
            "INSERT INTO retrieval_profiles(id, payload) VALUES (?1, ?2)",
            rusqlite::params![sk, rp.to_string()],
        )
        .unwrap();
    };

    let db = Connection::open(workspace.config().database_path()).unwrap();
    insert_profile(&db, q1, "fuzzy:1", "geometry", vec!["pep:8a:15.1.2"], "reflection_shortest", vec!["rotation_congruence"], "作对称点拉直折线求最小值，结合半角模型转化。");
    insert_profile(&db, q2, "fuzzy:2", "geometry", vec!["pep:8a:15.3.1"], "isosceles_angles", vec![], "由等腰三角形底角相等求顶角。");
    insert_profile(&db, q3, "fuzzy:3", "geometry", vec!["pep:8a:15.3.2"], "equilateral_properties", vec![], "利用等边三角形性质求边长，顺便提及手拉手旋转。");
    insert_profile(&db, q4, "fuzzy:4", "algebra", vec!["pep:8a:17.2", "pep:8a:18.2"], "factorization_multi_step", vec!["fraction_add_sub_eval"], "先十字相乘分解因式，再分母有理化并检验增根。");
    insert_profile(&db, q5, "fuzzy:5", "algebra", vec!["pep:8a:17.2"], "factorization_common_factor", vec![], "提取公因式完成因式分解。");
    drop(db);
    workspace.rebuild_projections().unwrap();

    let run = |q: &str| {
        workspace
            .questions_list(&QuestionFilter { q: q.into(), ..Default::default() })
            .unwrap()
    };

    // 1. Curated accurate nickname / alias matches + live suggestion metadata
    let r_ym = run("将军饮马");
    assert_eq!(r_ym.total, 1);
    assert_eq!(r_ym.items[0]["id"], q1);
    assert!(r_ym.suggestions.iter().any(|s| s.kind == "model" && s.id == "reflection_shortest" && s.count == 1));

    // 中垂线 matches curriculum 15.1.2 线段的垂直平分线
    assert_eq!(run("中垂线").items[0]["id"], q1);
    // 十字相乘 matches factorization_multi_step
    assert_eq!(run("十字相乘").items[0]["id"], q4);

    // 2. Relevance ranking: structured model/alias hit (q1 via rotation_congruence -> 手拉手) ranks ABOVE summary-only hit (q3)
    let r_sls = run("手拉手");
    assert_eq!(r_sls.total, 2);
    assert_eq!(r_sls.items[0]["id"], q1);
    assert_eq!(r_sls.items[1]["id"], q3);

    // 3. Bounded in-phrase abbreviations match cleanly, while 2-char `分式` does NOT cross-match `分解因式` (q5)
    assert_eq!(run("旋转全等").items[0]["id"], q1);
    assert_eq!(run("分式化简").items[0]["id"], q4);
    let r_frac = run("分式");
    assert_eq!(r_frac.total, 1);
    assert_eq!(r_frac.items[0]["id"], q4);
    assert!(r_frac.items.iter().all(|item| item["id"] != q5));

    // 4. Layer-3 exact solution_summary fallback for niche terms (`半角`, `分母有理化`, `增根`)
    assert_eq!(run("半角").total, 1);
    assert_eq!(run("半角").items[0]["id"], q1);
    assert_eq!(run("分母有理化").items[0]["id"], q4);
    assert_eq!(run("增根").items[0]["id"], q4);

    // 5. Controlled 1-char typo fallback works on real typos, AND never contaminates exact hits or numeric codes!
    let r_typo = run("将军饮吗");
    assert_eq!(r_typo.total, 1);
    assert_eq!(r_typo.items[0]["id"], q1);
    assert!(r_typo.suggestions.iter().any(|s| s.match_kind == "typo" && s.id == "reflection_shortest"));

    assert_eq!(run("垂真平分线").items[0]["id"], q1);
    // Exact `等边三角形` must NOT pull `等腰三角形` (q2) via edit-distance-1!
    let r_eq = run("等边三角形");
    assert_eq!(r_eq.total, 1);
    assert_eq!(r_eq.items[0]["id"], q3);
    // `等腰三角形` ranks direct section+model (q2) above parent-section 15.3 (q3)
    let r_iso = run("等腰三角形");
    assert_eq!(r_iso.items[0]["id"], q2);
    // Numeric code `15.9` must NOT typo-match `15.3`, and 1-char `l` must NOT match `hl` or summary noise
    assert_eq!(run("15.9").total, 0);
    assert_eq!(run("l").total, 0);

    // 6. ID shortcut & empty query return no suggestions
    assert!(run(&q2.to_string()).suggestions.is_empty());
    assert!(run("").suggestions.is_empty());
}

#[test]
fn search_v3_split_aliases_techniques_ranking_review_exclusion_and_backup_clean() {
    use math_bank_core::{
        archive::AbsoluteFile,
        backup_restore::{BackupBinaryValidator, ValidatedBackup},
    };
    struct NoopValidator;
    impl BackupBinaryValidator for NoopValidator {
        fn validate_asset(&self, _: &str, _: std::fs::File) -> Result<(), CoreError> {
            Ok(())
        }
        fn validate_original(&self, _: &str, _: std::fs::File) -> Result<(), CoreError> {
            Ok(())
        }
    }

    let (directory, workspace) = workspace();
    let q_frac_reduce = workspace.question_insert(record("v3s:1")).unwrap()["id"].as_i64().unwrap();
    let q_frac_eval = workspace.question_insert(record("v3s:2")).unwrap()["id"].as_i64().unwrap();
    let q_rat_eq = workspace.question_insert(record("v3s:3")).unwrap()["id"].as_i64().unwrap();
    let q_rat_app = workspace.question_insert(record("v3s:4")).unwrap()["id"].as_i64().unwrap();
    let q_rad_simp = workspace.question_insert(record("v3s:5")).unwrap()["id"].as_i64().unwrap();
    let q_rad_mix = workspace.question_insert(record("v3s:6")).unwrap()["id"].as_i64().unwrap();
    let q_poly_eval = workspace.question_insert(record("v3s:7")).unwrap()["id"].as_i64().unwrap();
    let q_sci = workspace.question_insert(record("v3s:8")).unwrap()["id"].as_i64().unwrap();
    let q_bracket = workspace.question_insert(record("v3s:9")).unwrap()["id"].as_i64().unwrap();
    let q_compass = workspace.question_insert(record("v3s:10")).unwrap()["id"].as_i64().unwrap();
    let q_trans = workspace.question_insert(record("v3s:11")).unwrap()["id"].as_i64().unwrap();
    let q_iso_tech = workspace.question_insert(record("v3s:12")).unwrap()["id"].as_i64().unwrap();
    let q_summary_only = workspace.question_insert(record("v3s:13")).unwrap()["id"].as_i64().unwrap();
    let q_needs_review = workspace.question_insert(record("v3s:14")).unwrap()["id"].as_i64().unwrap();

    let insert_v3 = |db: &Connection,
                     qid: i64,
                     sk: &str,
                     state: &str,
                     status: &str,
                     domain: &str,
                     cnodes: Vec<&str>,
                     model_id: &str,
                     goal: &str,
                     tags: Vec<&str>,
                     summary: &str| {
        let info = workspace.retrieval_question(qid).unwrap();
        let rp = json!({
            "state": state,
            "profile": {
                "source_key": sk,
                "expected_revision": info["expected_revision"],
                "binding_mode": "revision",
                "profile_revision": 1,
                "content_digest": info["content_digest"],
                "asset_hashes": info["asset_hashes"],
                "answer_digest": info["answer_digest"],
                "semantic_version": 3,
                "quality_version": 2,
                "status": status,
                "domain": domain,
                "reasons": if status == "usable" { json!([]) } else { json!(["待教师复核"]) },
                "curriculum_nodes": cnodes,
                "entities": [],
                "facts": [],
                "anchors": [],
                "provenance": "test",
                "parts": [{
                    "scope": "整题",
                    "goal": goal,
                    "conditions": [],
                    "variants": [],
                    "routes": [],
                    "model_id": model_id,
                    "secondary_models": [],
                    "technique_tags": tags,
                    "solution_summary": summary
                }]
            }
        });
        db.execute(
            "INSERT INTO retrieval_profiles(id, payload) VALUES (?1, ?2)",
            params![sk, rp.to_string()],
        )
        .unwrap();
    };

    let db = Connection::open(workspace.config().database_path()).unwrap();
    insert_v3(&db, q_frac_reduce, "v3s:1", "usable", "usable", "algebra", vec!["pep:8a:18.1.2"], "fraction_reduce_common", "calculate", vec!["fraction_cancel", "common_denominator"], "化简分式并通分。");
    insert_v3(&db, q_frac_eval, "v3s:2", "usable", "usable", "algebra", vec!["pep:8a:18.3"], "fraction_add_sub_eval", "calculate", vec!["whole_substitution"], "分式化简求值。");
    insert_v3(&db, q_rat_eq, "v3s:3", "usable", "usable", "algebra", vec!["pep:8a:18.5"], "rational_equation_solve", "solve", vec!["clear_denom_check"], "去分母求解并检验。");
    insert_v3(&db, q_rat_app, "v3s:4", "usable", "usable", "algebra", vec!["pep:8a:18.5"], "rational_equation_application", "model", vec!["clear_denom_check"], "列分式方程解行程问题。");
    insert_v3(&db, q_rad_simp, "v3s:5", "usable", "usable", "algebra", vec!["pep:8b:19.2"], "radical_simplify_rationalize", "calculate", vec!["rationalize_denom"], "化简根式。");
    insert_v3(&db, q_rad_mix, "v3s:6", "usable", "usable", "algebra", vec!["pep:8b:19.3"], "radical_add_sub_mixed", "calculate", vec!["combine_like_radicals"], "合并同类根式。");
    insert_v3(&db, q_poly_eval, "v3s:7", "usable", "usable", "algebra", vec!["pep:8a:16.2"], "polynomial_eval_sub", "calculate", vec!["symmetric_sum_prod", "complete_the_square"], "整体代入化简求值。");
    insert_v3(&db, q_sci, "v3s:8", "usable", "usable", "algebra", vec!["pep:8a:18.4"], "scientific_notation", "calculate", vec!["sci_notation_shift"], "表示极小数。");
    insert_v3(&db, q_bracket, "v3s:9", "usable", "usable", "algebra", vec!["pep:8a:16.3"], "bracketing_grouping", "calculate", vec!["bracketing_sign"], "分组后套用公式。");
    insert_v3(&db, q_compass, "v3s:10", "usable", "usable", "geometry", vec!["pep:8a:14.2"], "compass_construction", "construct", vec![], "作等角。");
    insert_v3(&db, q_trans, "v3s:11", "usable", "usable", "geometry", vec!["pep:7b:9.2.2"], "coordinate_translation", "coordinate", vec!["coord_translation_shift"], "坐标平移求新点。");
    insert_v3(&db, q_iso_tech, "v3s:12", "usable", "usable", "geometry", vec!["pep:8a:15.3.1"], "isosceles_axis", "prove", vec!["isosceles_three_in_one"], "利用等腰三角形三线合一证明垂直。");
    insert_v3(&db, q_summary_only, "v3s:13", "usable", "usable", "algebra", vec!["pep:8b:19.1"], "radical_concept_domain", "domain", vec![], "先分母有理化再判断范围，并注意增根。");
    // needs_review MUST NOT leak models or summaries into search!
    insert_v3(&db, q_needs_review, "v3s:14", "needs_review", "needs_review", "geometry", vec!["pep:8a:14.2"], "rotation_congruence", "prove", vec!["hand_in_hand_rotation", "rationalize_denom"], "手拉手旋转并分母有理化。");
    drop(db);
    workspace.rebuild_projections().unwrap();

    // Verify zero `kind = 'technique'` rows exist in `question_search_entries`
    let db = Connection::open(workspace.config().database_path()).unwrap();
    let tech_count: i64 = db
        .query_row("SELECT COUNT(*) FROM question_search_entries WHERE kind='technique'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(tech_count, 0, "search entries must only contain model & curriculum");
    drop(db);

    let run = |q: &str| {
        workspace
            .questions_list(&QuestionFilter { q: q.into(), ..Default::default() })
            .unwrap()
    };

    // 1. All split V3 model oral aliases work with zero dead legacy arms
    assert!(run("约分通分").items.iter().any(|x| x["id"] == q_frac_reduce));
    assert!(run("分式化简求值").items.iter().any(|x| x["id"] == q_frac_eval));
    assert!(run("分式混合运算").items.iter().any(|x| x["id"] == q_frac_eval));
    assert!(run("解分式方程").items.iter().any(|x| x["id"] == q_rat_eq));
    assert!(run("分式方程应用题").items.iter().any(|x| x["id"] == q_rat_app));
    assert!(run("二次根式化简").items.iter().any(|x| x["id"] == q_rad_simp));
    assert!(run("根式运算").items.iter().any(|x| x["id"] == q_rad_mix));
    assert!(run("整式化简").items.iter().any(|x| x["id"] == q_poly_eval));
    assert!(run("科学记数法").items.iter().any(|x| x["id"] == q_sci));
    assert!(run("添括号").items.iter().any(|x| x["id"] == q_bracket));
    assert!(run("尺规作图").items.iter().any(|x| x["id"] == q_compass));
    assert!(run("坐标平移").items.iter().any(|x| x["id"] == q_trans));

    // 2. Merged model-alias search: ONLY `[模型]` / `[教材]` suggestions, structured > summary ranking
    let r_rat = run("分母有理化");
    assert_eq!(r_rat.total, 2, "model-matched q_rad_simp + summary-only q_summary_only (excluding needs_review)");
    assert_eq!(r_rat.items[0]["id"], q_rad_simp, "exact alias model hit (score 95) must rank above summary-only hit (200)");
    assert_eq!(r_rat.items[1]["id"], q_summary_only);
    assert!(r_rat.suggestions.iter().all(|s| s.kind == "model" || s.kind == "curriculum"));
    assert!(
        r_rat.suggestions.iter().any(|s| s.kind == "model" && s.id == "radical_simplify_rationalize" && s.count == 1),
        "expected model suggestion for radical_simplify_rationalize, got {:?}",
        r_rat.suggestions
    );

    let r_zg = run("增根");
    assert_eq!(r_zg.total, 2, "q_rat_eq (model rational_equation_solve) + q_summary_only (summary)");
    assert_eq!(r_zg.items[0]["id"], q_rat_eq);
    assert_eq!(r_zg.items[1]["id"], q_summary_only);
    assert!(r_zg.suggestions.iter().all(|s| s.kind == "model" || s.kind == "curriculum"));
    assert!(
        r_zg.suggestions.iter().any(|s| s.kind == "model" && s.id == "rational_equation_solve" && s.count == 1),
        "expected model suggestion for rational_equation_solve, got {:?}",
        r_zg.suggestions
    );

    // Absorbed micro-technique queries hit `[模型]` cleanly
    for (q, expected_id, model_id) in [
        ("三线合一", q_iso_tech, "isosceles_axis"),
        ("整体代入", q_poly_eval, "polynomial_eval_sub"),
        ("去分母验根", q_rat_eq, "rational_equation_solve"),
    ] {
        let res = run(q);
        assert!(res.items.iter().any(|x| x["id"] == expected_id), "query {q} missed expected question");
        assert!(res.suggestions.iter().all(|s| s.kind == "model" || s.kind == "curriculum"));
        assert!(
            res.suggestions.iter().any(|s| s.kind == "model" && s.id == model_id && s.count >= 1),
            "query {q} missing model suggestion {model_id}: {:?}",
            res.suggestions
        );
    }

    // Multi-term AND combining curriculum + model alias
    let r_and = run("分式 增根");
    assert_eq!(r_and.total, 1);
    assert_eq!(r_and.items[0]["id"], q_rat_eq);

    // 3. `needs_review` profile strictly excluded from model/summary search
    assert_eq!(run("手拉手").total, 0);
    assert!(r_rat.items.iter().all(|x| x["id"] != q_needs_review));

    // 4. Backup roundtrip has ZERO derived leaks and rebuilds cleanly to projection_version=20
    let backup_zip = directory.path().join("search-v3.zip");
    workspace.backup_create(&backup_zip, || false).unwrap();
    let stage = directory.path().join("stage");
    std::fs::create_dir(&stage).unwrap();
    let checked = ValidatedBackup::open(
        &mut AbsoluteFile::open(&backup_zip).unwrap(),
        &stage,
        &NoopValidator,
        || false,
    )
    .unwrap();
    let unpack = directory.path().join("inspect-backup");
    math_bank_core::archive::extract_to_new_directory(
        &mut AbsoluteFile::open(&backup_zip).unwrap(),
        &unpack,
        math_bank_core::archive::ArchiveLimits::backup(),
        || false,
    )
    .unwrap();
    let snap_db = Connection::open(unpack.join("bank.sqlite3")).unwrap();
    let leaked_tables: Vec<String> = snap_db
        .prepare("SELECT name FROM sqlite_master WHERE type='table' AND name LIKE 'question_search_%'")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert!(leaked_tables.is_empty(), "derived search tables leaked into backup: {leaked_tables:?}");
    drop(snap_db);

    // Restore and confirm projection_version=20 + merged model search works identically
    workspace.backup_restore(&checked, || false).unwrap();
    let db = Connection::open(workspace.config().database_path()).unwrap();
    let ver: String = db
        .query_row("SELECT value FROM workspace_meta WHERE key='projection_version'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(ver, "20");
    drop(db);
    assert_eq!(run("分母有理化").total, 2);
    assert_eq!(run("三线合一").total, 1);
    assert_eq!(run("手拉手").total, 0);
}

#[test]
#[ignore]
fn smoke_live_search_ab() {
    use math_bank_core::{
        archive::AbsoluteFile,
        backup_restore::{BackupBinaryValidator, ValidatedBackup},
    };
    struct PassValidator;
    impl BackupBinaryValidator for PassValidator {
        fn validate_asset(&self, _: &str, _: std::fs::File) -> Result<(), CoreError> { Ok(()) }
        fn validate_original(&self, _: &str, _: std::fs::File) -> Result<(), CoreError> { Ok(()) }
    }

    let ws_path = std::env::var("SEARCH_BENCH_WS").expect("set SEARCH_BENCH_WS to isolated clone");
    let t_open = std::time::Instant::now();
    let ws = Workspace::open(WorkspaceConfig::new(&ws_path).unwrap())
        .unwrap()
        .with_backup_validator(std::sync::Arc::new(PassValidator));
    let open_ms = t_open.elapsed().as_secs_f64() * 1000.0;
    println!("OPEN+UPGRADE_MS={open_ms:.1}");

    let db = Connection::open(ws.config().database_path()).unwrap();
    let proj_ver: String = db.query_row("SELECT value FROM workspace_meta WHERE key='projection_version'", [], |r| r.get(0)).unwrap();
    let tech_rows: i64 = db.query_row("SELECT COUNT(*) FROM question_search_entries WHERE kind='technique'", [], |r| r.get(0)).unwrap();
    let model_rows: i64 = db.query_row("SELECT COUNT(*) FROM question_search_entries WHERE kind='model'", [], |r| r.get(0)).unwrap();
    let curr_rows: i64 = db.query_row("SELECT COUNT(*) FROM question_search_entries WHERE kind='curriculum'", [], |r| r.get(0)).unwrap();
    println!("PROJ_VER={proj_ver} TECH_ROWS={tech_rows} MODEL_ROWS={model_rows} CURR_ROWS={curr_rows}");
    assert_eq!(proj_ver, "20");
    assert_eq!(tech_rows, 0, "technique entries must be merged out of question_search_entries");
    drop(db);

    let queries = [
        "手拉手",
        "将军饮马",
        "中垂线",
        "十字相乘",
        "约分通分",
        "根式运算",
        "整式化简",
        "整式乘除",
        "分式化简求值",
        "解分式方程",
        "分式方程应用题",
        "二次根式化简",
        "科学记数法",
        "添括号",
        "尺规作图",
        "坐标平移",
        "分母有理化",
        "增根",
        "三线合一",
        "配方法",
        "知二求二",
        "整体代入",
        "割补法",
        "倍长中线",
        "截长补短",
        "一线三垂直",
        "30度角",
        "勾古定理",
        "分式 增根",
        "等腰 三线合一",
    ];
    let mut latencies_ms = Vec::new();
    for q in queries {
        let _ = ws.questions_list_cards(&QuestionFilter { q: q.into(), ..Default::default() }).unwrap();
        let mut res = None;
        for _ in 0..5 {
            let t0 = std::time::Instant::now();
            let page = ws.questions_list_cards(&QuestionFilter { q: q.into(), ..Default::default() }).unwrap();
            latencies_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
            res = Some(page);
        }
        let page = res.unwrap();
        assert!(
            page.suggestions.iter().all(|s| s.kind == "model" || s.kind == "curriculum"),
            "unexpected suggestion kind for {q}: {:?}",
            page.suggestions
        );
        let suggs: Vec<String> = page.suggestions.iter().take(4).map(|s| format!("{}:{}({})", s.kind, s.display, s.count)).collect();
        let top_ids: Vec<i64> = page.items.iter().take(3).filter_map(|x| x["id"].as_i64()).collect();
        println!("Q={q} | total={} | top3={top_ids:?} | sugg=[{}]", page.total, suggs.join(", "));
    }
    latencies_ms.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let p50 = latencies_ms[latencies_ms.len() / 2];
    let p95 = latencies_ms[(latencies_ms.len() * 95) / 100];
    let max = *latencies_ms.last().unwrap();
    println!("LATENCY_MS p50={p50:.2} p95={p95:.2} max={max:.2}");

    let backup_dir = std::path::Path::new(&ws_path).parent().unwrap();
    let zip_path = backup_dir.join("real_smoke_backup.zip");
    if zip_path.exists() { std::fs::remove_file(&zip_path).unwrap(); }
    ws.backup_create(&zip_path, || false).unwrap();
    let stage = backup_dir.join("real_smoke_stage");
    if stage.exists() { std::fs::remove_dir_all(&stage).unwrap(); }
    std::fs::create_dir_all(&stage).unwrap();
    let _checked = ValidatedBackup::open(&mut AbsoluteFile::open(&zip_path).unwrap(), &stage, &PassValidator, || false).unwrap();
    let unpack = backup_dir.join("real_smoke_unpack");
    if unpack.exists() { std::fs::remove_dir_all(&unpack).unwrap(); }
    math_bank_core::archive::extract_to_new_directory(&mut AbsoluteFile::open(&zip_path).unwrap(), &unpack, math_bank_core::archive::ArchiveLimits::backup(), || false).unwrap();
    let snap = Connection::open(unpack.join("bank.sqlite3")).unwrap();
    let derived_leaks: Vec<String> = snap
        .prepare("SELECT name FROM sqlite_master WHERE type='table' AND name IN ('question_index','question_catalog','question_curriculum','question_search_entries','question_search_summary','question_geometry','question_features','question_clusters','cluster_members','cluster_quotient_edges','question_formula_roles','practice_materials','taxonomy_labels','question_tags','question_documents','question_postings','question_formulas','question_knowledge','question_methods','workspace_meta','projection_state')")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    println!("BACKUP_DERIVED_LEAKS={derived_leaks:?}");
    assert!(derived_leaks.is_empty());
}
