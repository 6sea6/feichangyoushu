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
fn basket_draft_and_snapshot_keep_their_own_order_scores_spaces_and_frozen_content() {
    let (_directory, workspace, questions) = setup();
    let one = questions[0]["id"].as_i64().unwrap();
    let two = questions[1]["id"].as_i64().unwrap();
    let basket=workspace.basket_create(&json!({"name":"已保存题篮","question_ids":[two,one],"items":[{"question_id":two,"score":6.5,"answer_space":0},{"question_id":one,"score":8,"answer_space":2}],"settings":{"space_mode":"manual","default_score":5,"answer_space":3}})).unwrap();
    let id = basket["id"].as_i64().unwrap();
    let snapshot = workspace.basket_snapshot_create(id).unwrap();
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
    let mut frozen_request = request(ExportSource::Snapshot {
        basket_id: id,
        snapshot_id: snapshot["id"].as_i64().unwrap(),
    });
    frozen_request.settings = Some(json!({"space_mode":"auto","answer_space":99}));
    let frozen = workspace.export_input(&frozen_request).unwrap();
    assert_eq!(
        frozen.questions,
        snapshot["questions"].as_array().unwrap().clone()
    );
    assert_eq!(frozen.settings, snapshot["settings"]);
    let draft=workspace.export_input(&request(ExportSource::Basket{basket_id:id,draft:Some(json!({"question_ids":[one,two],"settings":{"space_mode":"manual","answer_space":2,"default_score":7},"items":[{"question_id":one,"score":10,"answer_space":2},{"question_id":two,"score":11,"answer_space":0}]}))})).unwrap();
    assert_eq!(draft.questions[0]["id"], one);
    assert_eq!(draft.questions[0]["score"].as_f64(), Some(10.0));
    assert_eq!(
        workspace.basket_get(id).unwrap()["question_ids"],
        json!([two, one])
    );
    assert!(
        workspace
            .export_input(&request(ExportSource::Snapshot {
                basket_id: id + 1,
                snapshot_id: snapshot["id"].as_i64().unwrap()
            }))
            .is_err()
    );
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
