use math_bank_core::{
    CoreError, Workspace, WorkspaceConfig,
    export_input::{ExportFormat, ExportRequest, ExportSource},
};
use serde_json::{Value, json};

fn request(source: ExportSource) -> ExportRequest {
    ExportRequest {
        source,
        format: ExportFormat::Docx,
        teacher: false,
        title: None,
        settings: None,
    }
}

#[test]
fn legacy_basket_rows_match_preview_and_export_and_can_be_cleared() {
    let (_directory, workspace, questions) = setup();
    let one = questions[0]["id"].as_i64().unwrap();
    let two = questions[1]["id"].as_i64().unwrap();
    let ids = [two, one, two];
    let db = rusqlite::Connection::open(workspace.config().database_path()).unwrap();
    for (settings, expected_space) in [
        (json!({}), 3),
        (json!({"default_score":2.5,"answer_space":0,"space_mode":"manual"}), 0),
    ] {
        let mut record = json!({"name":"旧题篮","question_ids":ids});
        if settings != json!({}) {
            record["settings"] = settings;
            record["items"] = json!([]);
        }
        let payload = record.to_string();
        db.execute("INSERT INTO baskets(payload) VALUES(?)", [&payload]).unwrap();
        let basket_id = db.last_insert_rowid();
        let export = request(ExportSource::Basket { basket_id, draft: None });
        for rows in [
            workspace.basket_questions_cards(basket_id).unwrap(),
            workspace.export_input(&export).unwrap().questions,
        ] {
            assert_eq!(rows.iter().map(|row| row["id"].as_i64().unwrap()).collect::<Vec<_>>(), ids);
            for row in rows {
                assert!(row["score"].is_null());
                assert_eq!(row["answer_space"], expected_space);
            }
        }
        let stored: String = db.query_row("SELECT payload FROM baskets WHERE id=?", [basket_id], |row| row.get(0)).unwrap();
        assert_eq!(stored, payload);
        workspace.basket_update(basket_id, &json!({"items":[], "complete_items":true})).unwrap();
        assert_eq!(workspace.basket_get(basket_id).unwrap()["question_ids"], json!([]));
        assert!(workspace.basket_questions_cards(basket_id).unwrap().is_empty());
        assert!(matches!(workspace.export_input(&export), Err(CoreError::InvalidInput(_))));
    }
}

#[test]
fn catalog_and_basket_share_explicit_settings_and_original_constraints() {
    let (_dir, workspace, questions) = setup();
    let ids = questions.iter().map(|q| q["id"].as_i64().unwrap()).collect::<Vec<_>>();
    let basket = workspace.basket_create(&json!({"name":"课时","question_ids":ids,
        "settings":{"space_mode":"manual","answer_space":8,"default_score":5}})).unwrap();
    let revision = workspace.workspace_revision().unwrap();
    let settings = json!({"space_mode":"auto","answer_space":3,"default_score":5,"answer_placeholder":true});
    let mut catalog_request = request(ExportSource::Catalog { question_ids: ids.clone() });
    catalog_request.settings = Some(settings.clone());
    let mut basket_request = request(ExportSource::Basket { basket_id:basket["id"].as_i64().unwrap(), draft:None });
    basket_request.settings = Some(settings.clone());
    let catalog = workspace.export_input(&catalog_request).unwrap();
    let basket_input = workspace.export_input(&basket_request).unwrap();
    assert_eq!(catalog.settings, basket_input.settings);
    for (a,b) in catalog.questions.iter().zip(&basket_input.questions) {
        assert_eq!(a["score"], b["score"]);
        assert_eq!(a["_print_source_answer_space"], b["_print_source_answer_space"]);
    }
    for invalid in [json!({"space_mode":"unknown"}), json!({"answer_space":31}), json!({"answer_space":1.5}), json!({"default_score":-1})] {
        catalog_request.settings=Some(invalid.clone());basket_request.settings=Some(invalid);
        assert!(workspace.export_input(&catalog_request).is_err());
        assert!(workspace.export_input(&basket_request).is_err());
    }
    assert_eq!(workspace.workspace_revision().unwrap(), revision);
    assert_eq!(workspace.basket_get(basket["id"].as_i64().unwrap()).unwrap(), basket);
    for q in questions {assert_eq!(workspace.question_get(q["id"].as_i64().unwrap()).unwrap(), q);}
}
fn setup() -> (tempfile::TempDir, Workspace, Vec<Value>) {
    let directory = tempfile::tempdir().unwrap();
    let workspace =
        Workspace::open(WorkspaceConfig::new(directory.path().join("导出 独立库")).unwrap())
            .unwrap();
    let mut questions = vec![];
    for key in ["one", "two"] {
        questions.push(workspace.question_insert(json!({"source_key":format!("synthetic:{key}"),"title":key,"number":"11","stem_html":"<p>原始正文</p>","answer_html":"<p>审核答案</p>","answer_reviewed":true,"revision":1,"future":{"keep":[null,1.25]},"catalog_path":[{"id":"course","kind":"course","title":"课程"},{"id":"lesson","kind":"lesson","title":"课时"},{"id":"section","kind":"section","title":"选择题"}]})).unwrap());
    }
    (directory, workspace, questions)
}

#[test]
fn former_native_pdf_requests_resolve_to_the_single_pdf_format() {
    let format: ExportFormat = serde_json::from_value(json!("native_pdf")).unwrap();
    assert_eq!(format, ExportFormat::Pdf);
    assert_eq!(serde_json::to_value(format).unwrap(), json!("pdf"));
}

#[test]
fn only_complete_catalog_papers_and_composed_baskets_emit_scored_sections() {
    let (_dir, workspace, _) = setup();
    let mut ids = Vec::new();
    for (n, kind, value) in [(1,"解答题",Some(8.5)),(2,"选择题",Some(3.)),(3,"填空题",None),(4,"选择题",Some(0.)),(5,"填空题",Some(2.5))] {
        let q = workspace.question_insert(json!({
            "source_key":format!("neutral-{n}"), "question_type":kind, "number":n.to_string(), "score":value,
            "stem_html":"<p>题干</p>", "catalog_path":[{"kind":"lesson","id":"arbitrary","title":"摸底A"},
                {"kind":"section","id":kind,"title":match kind {"选择题"=>"一、选择题","填空题"=>"二、填空题",_=>"三、解答题"}}]
        })).unwrap();
        ids.push(q["id"].as_i64().unwrap());
    }
    let cat = |ids: Vec<i64>| request(ExportSource::Catalog {question_ids:ids});
    let full = workspace.export_input(&cat(ids.clone())).unwrap();
    let heads = |rows: &[Value]| rows.iter().filter_map(|q|q["_print_section_heading"].as_str().map(str::to_owned)).collect::<Vec<_>>();
    assert_eq!(heads(&full.questions), ["一、选择题（共3分）","二、填空题","三、解答题（共8.5分）"]);
    assert_eq!(full.questions.iter().map(|q|q["id"].as_i64().unwrap()).collect::<Vec<_>>(),[ids[1],ids[3],ids[2],ids[4],ids[0]]);
    let visible: Vec<_> = full.questions.iter().map(|q|
        math_bank_core::export_input::question_number_score(q).and_then(Value::as_f64)).collect();
    assert_eq!(visible, [Some(3.), Some(0.), None, Some(2.5), Some(8.5)]);
    let mut loose = cat(ids[..2].to_vec());
    loose.settings = Some(json!({"default_score":5}));
    let loose = workspace.export_input(&loose).unwrap();
    assert!(heads(&loose.questions).is_empty() && loose.questions.iter().all(|q| q["score"].is_null()));
    let saved = workspace.basket_create(&json!({"question_ids":ids,"name":"手组试卷"})).unwrap();
    let basket = workspace.export_input(&request(ExportSource::Basket{basket_id:saved["id"].as_i64().unwrap(),draft:None})).unwrap();
    assert_eq!(heads(&basket.questions), ["一、选择题","二、填空题","三、解答题"]);
    assert!(basket.questions.iter().all(|q| q["score"].is_null()));
    let manual_basket = workspace.export_input(&request(ExportSource::Basket{
        basket_id: saved["id"].as_i64().unwrap(),
        draft: Some(json!({
            "question_ids": ids,
            "items": [
                {"question_id": ids[0], "score": 8.5, "score_source": "manual", "answer_space": 3},
                {"question_id": ids[1], "score": 3.0, "score_source": "manual", "answer_space": 3},
                {"question_id": ids[2], "answer_space": 3},
                {"question_id": ids[3], "score": 0.0, "score_source": "manual", "answer_space": 3},
                {"question_id": ids[4], "score": 2.5, "score_source": "manual", "answer_space": 3}
            ]
        }))
    })).unwrap();
    assert_eq!(heads(&full.questions), heads(&manual_basket.questions));
    assert_eq!(workspace.basket_get(saved["id"].as_i64().unwrap()).unwrap()["question_ids"],json!(ids));
    let mut class = cat(ids.clone()); class.format = ExportFormat::Html;
    let class = workspace.export_input(&class).unwrap();
    assert!(heads(&class.questions).is_empty());
    assert_eq!(class.questions[0]["id"], ids[0]);
}

#[test]
fn catalog_print_downloads_split_by_full_lesson_identity_without_changing_selection() {
    let (_dir,workspace,questions)=setup();
    let mut input=workspace.export_input(&request(ExportSource::Catalog{question_ids:questions.iter().map(|q|q["id"].as_i64().unwrap()).collect()})).unwrap();
    let mut a=input.questions[0].clone();let mut b=a.clone();let mut c=a.clone();
    a["id"]=1.into();b["id"]=2.into();c["id"]=3.into();
    // Same lesson names/IDs below different parents must not merge.
    a["catalog_path"][0]["id"]="parent-a".into();b["catalog_path"][0]["id"]="parent-b".into();c["catalog_path"][0]["id"]="parent-a".into();
    c["catalog_path"][2]["id"]="other-section".into();
    input.questions=vec![b,a,c];input.settings=json!({"answer_space":5,"space_mode":"auto"});input.request.teacher=true;
    let before=input.questions.clone();
    for format in [ExportFormat::Docx,ExportFormat::Pdf] {
        input.request.format=format.clone();let files=input.download_files();assert_eq!(files.len(),2);
        assert_eq!(files[0].questions.iter().map(|q|q["id"].as_i64().unwrap()).collect::<Vec<_>>(),[2]);
        assert_eq!(files[1].questions.iter().map(|q|q["id"].as_i64().unwrap()).collect::<Vec<_>>(),[1,3]);
        assert_eq!(files[1].title,"课时");assert!(files[1].filename.ends_with(format.extension()));
        assert_eq!(files[1].settings,input.settings);assert!(files[1].request.teacher);
        assert_eq!(input.questions,before);
    }
    input.request.format=ExportFormat::Html;assert_eq!(input.download_files().len(),1);
    input.request.format=ExportFormat::Pdf;input.request.source=ExportSource::Basket{basket_id:1,draft:None};assert_eq!(input.download_files().len(),1);
    input.request.source=ExportSource::Catalog{question_ids:vec![1]};input.questions=vec![before[0].clone()];assert_eq!(input.download_files()[0].title,input.title);
    assert_eq!(before.len(),3);
}
#[test]
fn catalog_preserves_explicit_order_deduplicates_and_uses_only_requested_settings() {
    let (_directory, workspace, questions) = setup();
    let one = questions[0]["id"].as_i64().unwrap();
    let two = questions[1]["id"].as_i64().unwrap();
    let mut input = request(ExportSource::Catalog {
        question_ids: vec![two, one, two],
    });
    input.settings = Some(json!({"space_mode":"manual","answer_space":0}));
    let revision = workspace.workspace_revision().unwrap();
    let selected = workspace.export_input(&input).unwrap();
    assert_eq!(
        selected
            .questions
            .iter()
            .map(|q| q["id"].as_i64().unwrap())
            .collect::<Vec<_>>(),
        vec![two, one]
    );
    assert_eq!(selected.title, "课时");
    assert_eq!(selected.filename, "课时.docx");
    assert_eq!(selected.settings["answer_space"], 0);
    assert_eq!(selected.questions[0]["future"], questions[1]["future"]);
    assert_eq!(workspace.workspace_revision().unwrap(), revision);
}
#[test]
fn automatic_basket_space_retains_original_constraints_without_changing_stored_content(){
    let (_dir,workspace,questions)=setup();
    let one=questions[0]["id"].as_i64().unwrap();
    let two=workspace.question_insert(json!({"source_key":"independent:manual-space","stem_html":"<p>人工约束</p>","answer_space":2})).unwrap()["id"].as_i64().unwrap();
    let before=[workspace.question_get(one).unwrap(),workspace.question_get(two).unwrap()];
    let basket=workspace.basket_create(&json!({"name":"自动留白","question_ids":[one,two],"settings":{"space_mode":"auto","answer_space":3,"default_score":5}})).unwrap();
    let selected=workspace.export_input(&request(ExportSource::Basket{basket_id:basket["id"].as_i64().unwrap(),draft:None})).unwrap();
    assert_eq!(selected.questions[0]["answer_space"],3);
    assert_eq!(selected.questions[0]["_print_source_answer_space"],Value::Null);
    assert_eq!(selected.questions[1]["_print_source_answer_space"],2);
    assert_eq!([workspace.question_get(one).unwrap(),workspace.question_get(two).unwrap()],before);
}
#[test]
fn basket_draft_and_current_content_keep_order_scores_and_spaces() {
    let (_directory, workspace, questions) = setup();
    let one = questions[0]["id"].as_i64().unwrap();
    let two = questions[1]["id"].as_i64().unwrap();
    let basket=workspace.basket_create(&json!({"name":"已保存题篮","question_ids":[two,one],"items":[{"question_id":two,"score":6.5,"score_source":"manual","answer_space":0},{"question_id":one,"score":8,"answer_space":2}],"settings":{"space_mode":"manual","default_score":5,"answer_space":3}})).unwrap();
    let id = basket["id"].as_i64().unwrap();
    workspace
        .question_update(
            one,
            1,
            json!({"stem_html":"<p>后来修改</p>"})
                .as_object()
                .unwrap()
                .clone(),
        )
        .unwrap();
    let current = workspace
        .export_input(&request(ExportSource::Basket {
            basket_id: id,
            draft: None,
        }))
        .unwrap();
    assert_eq!(current.questions[0]["id"], two);
    assert_eq!(current.questions[0]["score"], 6.5);
    assert_eq!(current.questions[1]["answer_space"], 2);
    assert_eq!(current.questions[1]["stem_html"], "<p>后来修改</p>");
    let draft=workspace.export_input(&request(ExportSource::Basket{basket_id:id,draft:Some(json!({"question_ids":[one,two],"settings":{"space_mode":"manual","answer_space":2,"default_score":7},"items":[{"question_id":one,"score":10,"score_source":"manual","answer_space":2},{"question_id":two,"score":11,"answer_space":0}]}))})).unwrap();
    assert_eq!(draft.questions[0]["id"], one);
    assert_eq!(draft.questions[0]["score"].as_f64(), Some(10.0));
    assert_eq!(
        workspace.basket_get(id).unwrap()["question_ids"],
        json!([two, one])
    );
    assert!(serde_json::from_value::<ExportRequest>(json!({"source":{"kind":"snapshot","basket_id":id,"snapshot_id":1},"format":"docx"})).is_err());
    assert!(workspace.basket_get(id).unwrap().get("snapshots").is_none());
}
#[test]
fn invalid_export_requests_do_not_mutate_records_and_filename_is_portable() {
    let (_directory, workspace, questions) = setup();
    let identity = questions[0]["id"].as_i64().unwrap();
    let revision = workspace.workspace_revision().unwrap();
    for ids in [vec![], vec![0], vec![999999]] {
        assert!(
            workspace
                .export_input(&request(ExportSource::Catalog { question_ids: ids }))
                .is_err()
        );
    }
    for settings in [
        json!([]),
        json!({"space_mode":"invalid"}),
        json!({"answer_space":-1}),
    ] {
        let mut input = request(ExportSource::Catalog {
            question_ids: vec![identity],
        });
        input.settings = Some(settings);
        assert!(workspace.export_input(&input).is_err());
    }
    let mut input = request(ExportSource::Catalog {
        question_ids: vec![identity],
    });
    input.title = Some("CON".into());
    assert_eq!(
        workspace.export_input(&input).unwrap().filename,
        "_CON.docx"
    );
    input.title = Some("中文 / 路径. ".into());
    assert_eq!(
        workspace.export_input(&input).unwrap().filename,
        "中文 _ 路径.docx"
    );
    assert!(
        serde_json::from_value::<ExportRequest>(
            json!({"source":{"kind":"sql","sql":"SELECT *"},"format":"docx"})
        )
        .is_err()
    );
    assert_eq!(workspace.workspace_revision().unwrap(), revision);
    assert_eq!(workspace.question_get(identity).unwrap(), questions[0]);
    assert!(matches!(
        workspace.export_input(&request(ExportSource::Basket {
            basket_id: 99999,
            draft: None
        })),
        Err(CoreError::NotFound(99999))
    ));
}

#[test]
fn catalog_chunk_boundary_preserves_first_occurrence_and_missing_id(){
    let (_directory,w,questions)=setup();
    let a=questions[0]["id"].as_i64().unwrap();
    let b=questions[1]["id"].as_i64().unwrap();
    let mut ids=vec![b;256];
    ids.extend([a,b]);
    let resolve=|question_ids|w.export_input(&request(ExportSource::Catalog{question_ids}));
    let input=resolve(ids.clone()).unwrap();
    assert_eq!(input.questions.iter().map(|q|q["id"].as_i64().unwrap()).collect::<Vec<_>>(),[b,a]);
    assert_eq!(input.is_multi_file_download(),input.download_files().len()>1);
    ids.push(i64::MAX);
    assert!(matches!(resolve(ids),Err(CoreError::NotFound(i64::MAX))));
}

#[test]
fn basket_does_not_inherit_source_exam_score_but_complete_catalog_exam_keeps_it() {
    let directory = tempfile::tempdir().unwrap();
    let workspace =
        Workspace::open(WorkspaceConfig::new(directory.path().join("bank")).unwrap()).unwrap();
    let exam_q = workspace
        .question_insert(json!({
            "source_key": "synthetic:exam-q1",
            "number": "1",
            "question_type": "填空题",
            "score": 3,
            "stem_html": "<p>已知关于x的分式方程的解为负数.</p>",
            "catalog_path": [
                {"id":"c1","kind":"course","title":"测评卷"},
                {"id":"l1","kind":"lesson","title":"第18章测评卷"},
                {"id":"s1","kind":"section","title":"填空题"}
            ]
        }))
        .unwrap();
    let practice_q = workspace
        .question_insert(json!({
            "source_key": "synthetic:practice-q2",
            "number": "2",
            "question_type": "填空题",
            "stem_html": "<p>若关于x的方程的解为正数.</p>",
            "catalog_path": [
                {"id":"c2","kind":"course","title":"课时练习"},
                {"id":"l2","kind":"lesson","title":"18.5 分式方程"},
                {"id":"s2","kind":"section","title":"填空题"}
            ]
        }))
        .unwrap();
    let id1 = exam_q["id"].as_i64().unwrap();
    let id2 = practice_q["id"].as_i64().unwrap();

    // Mixed basket without manual scores must NOT inherit score=3 from exam_q.
    let basket = workspace
        .basket_create(&json!({"name": "专题巩固", "question_ids": [id1, id2]}))
        .unwrap();
    let bid = basket["id"].as_i64().unwrap();
    let exported = workspace
        .export_input(&request(ExportSource::Basket { basket_id: bid, draft: None }))
        .unwrap();
    assert!(exported.questions[0].get("score").is_none());
    assert!(exported.questions[1].get("score").is_none());

    // Explicit manual basket score overrides (even on a question that had source score=3).
    let manual = workspace
        .export_input(&request(ExportSource::Basket {
            basket_id: bid,
            draft: Some(json!({
                "question_ids": [id1, id2],
                "items": [
                    {"question_id": id1, "score": 5, "score_source": "manual", "answer_space": 3},
                    {"question_id": id2, "answer_space": 3}
                ]
            })),
        }))
        .unwrap();
    assert_eq!(manual.questions[0]["score"].as_f64(), Some(5.0));
    assert!(manual.questions[1].get("score").is_none());

    // Complete original exam exported from Catalog STILL keeps its original score=3.
    let complete_exam = workspace
        .export_input(&request(ExportSource::Catalog { question_ids: vec![id1] }))
        .unwrap();
    assert_eq!(complete_exam.questions[0]["score"].as_f64(), Some(3.0));
}

#[test]
fn basket_include_scores_toggle_and_uniform_section_headings() {
    let directory = tempfile::tempdir().unwrap();
    let workspace =
        Workspace::open(WorkspaceConfig::new(directory.path().join("bank")).unwrap()).unwrap();
    let mut ids = Vec::new();
    for (idx, kind) in [
        (1, "选择题"),
        (2, "选择题"),
        (3, "填空题"),
        (4, "填空题"),
        (5, "解答题"),
        (6, "解答题"),
    ] {
        let q = workspace
            .question_insert(json!({
                "source_key": format!("synthetic:sec-{idx}"),
                "number": idx.to_string(),
                "question_type": kind,
                "stem_html": format!("<p>第{idx}题正文.</p>"),
            }))
            .unwrap();
        ids.push(q["id"].as_i64().unwrap());
    }
    let items = json!([
        {"question_id": ids[0], "score": 3, "score_source": "manual", "answer_space": 0},
        {"question_id": ids[1], "score": 3, "score_source": "manual", "answer_space": 0},
        {"question_id": ids[2], "score": 4, "score_source": "manual", "answer_space": 0},
        {"question_id": ids[3], "score": 4, "score_source": "manual", "answer_space": 0},
        {"question_id": ids[4], "score": 8, "score_source": "manual", "answer_space": 3},
        {"question_id": ids[5], "score": 8, "score_source": "manual", "answer_space": 3}
    ]);
    let basket = workspace
        .basket_create(&json!({
            "name": "带分值测试卷",
            "question_ids": ids,
            "items": items,
            "settings": {"include_scores": true, "answer_space": 3, "space_mode": "auto"}
        }))
        .unwrap();
    let bid = basket["id"].as_i64().unwrap();

    // 1. include_scores = true: uniform choice & fill collapse into section headings;
    //    solution questions ALWAYS keep per-question marks even when equal (8, 8).
    let scored = workspace
        .export_input(&request(ExportSource::Basket { basket_id: bid, draft: None }))
        .unwrap();
    let headings: Vec<_> = scored
        .questions
        .iter()
        .filter_map(|q| q["_print_section_heading"].as_str().map(str::to_owned))
        .collect();
    assert_eq!(
        headings,
        [
            "一、选择题（每题3分，共6分）",
            "二、填空题（每题4分，共8分）",
            "三、解答题（共16分）"
        ]
    );
    let per_item: Vec<_> = scored
        .questions
        .iter()
        .map(|q| math_bank_core::export_input::question_number_score(q).and_then(Value::as_f64))
        .collect();
    assert_eq!(per_item, [None, None, None, None, Some(8.0), Some(8.0)]);

    // 2. include_scores = false suppresses all scores without discarding saved item scores.
    let mut unscored_req = request(ExportSource::Basket { basket_id: bid, draft: None });
    unscored_req.settings = Some(json!({"include_scores": false}));
    let unscored = workspace.export_input(&unscored_req).unwrap();
    let unscored_headings: Vec<_> = unscored
        .questions
        .iter()
        .filter_map(|q| q["_print_section_heading"].as_str().map(str::to_owned))
        .collect();
    assert_eq!(unscored_headings, ["一、选择题", "二、填空题", "三、解答题"]);
    assert!(unscored.questions.iter().all(|q| q.get("score").is_none()));
}
