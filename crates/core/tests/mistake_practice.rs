use math_bank_core::{CoreError, Workspace, WorkspaceConfig};
use serde_json::{Value, json};

fn question(workspace: &Workspace, key: &str, stem: &str) -> i64 {
    workspace
        .question_insert(json!({
            "source_key": key, "stem_html": format!("<p>{stem}</p>"), "question_type": "解答题",
        }))
        .unwrap()["id"]
        .as_i64()
        .unwrap()
}

fn row(list: &Value, id: i64) -> &Value {
    list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["question_id"] == id)
        .unwrap()
}

fn patch(list: &Value, qid: i64, state: &str, revision: i64) -> Value {
    json!({
        "question_id":qid, "state":state, "expected_version":list["version"],
        "mistake_token":list["mistake_token"], "original_revision":list["original_revision"],
        "candidate_revision":revision, "original_scope":"第（1）问", "candidate_scope":"整题",
        "step":"用直角且等长的两边交换横纵增量",
    })
}

#[test]
fn mistake_practice_merges_auto_conflicts_replacements_and_revisions() {
    let directory = tempfile::tempdir().unwrap();
    let ws = Workspace::open(WorkspaceConfig::new(directory.path()).unwrap()).unwrap();
    let seed = question(
        &ws,
        "practice:seed",
        "已知等腰Rt△ABC，∠ABC＝90°，A(1,0)，B(2,2)。(1)求点C的坐标；(2)证明M为边的中点。",
    );
    let auto = question(
        &ws,
        "practice:similar",
        "已知等腰Rt△PQR，∠PQR＝90°，P(0,1)，Q(2,3)。(1)画辅助线；(2)求点R的坐标。",
    );
    let manual = question(&ws, "practice:manual", "教师选定的分层练习。");
    let mistake = ws.mistake_create(&json!({"question_id":seed})).unwrap()["id"]
        .as_i64()
        .unwrap();
    let read = || ws.mistake_practice_list(mistake).unwrap();
    let put = |value: &Value| ws.mistake_practice_update(mistake, value);
    let initial = read();
    assert_eq!(initial["version"], 0);
    assert_eq!(
        initial["original_scopes"],
        json!(["第（1）问", "第（2）问"])
    );
    assert_eq!(row(&initial, auto)["source"], "auto");
    assert_eq!(row(&initial, auto)["assessment"], "unassessed");

    let hidden = put(&patch(&initial, auto, "hidden", 1)).unwrap();
    assert_eq!(row(&hidden, auto)["restore_state"], "auto");
    let shown = put(&patch(&hidden, auto, "auto", 1)).unwrap();
    assert_eq!(row(&shown, auto)["state"], "auto");
    assert!(matches!(
        put(&patch(&initial, auto, "confirmed", 1)),
        Err(CoreError::ContentConflict { .. })
    ));

    ws.mistake_update(mistake, &json!({"notes":"并行编辑保留的笔记"}))
        .unwrap();
    let confirmed = put(&patch(&shown, auto, "confirmed", 1)).unwrap();
    assert_eq!(row(&confirmed, auto)["original_scope"], "第（1）问");
    assert_eq!(row(&confirmed, auto)["source"], "teacher");
    assert_eq!(row(&confirmed, auto)["assessment"], "unassessed");
    assert_eq!(row(&initial,auto)["recommendation_tier"],"text_fallback");
    assert_eq!(row(&initial,auto)["original_scope"],"整题");
    assert_eq!(row(&confirmed,auto)["recommendation_tier"],"confirmed");
    assert_eq!(row(&confirmed,auto)["evidence"],row(&initial,auto)["evidence"]);
    assert_eq!(
        confirmed["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["question_id"] == auto)
            .count(),
        1
    );

    let mut replace = patch(&confirmed, manual, "confirmed", 1);
    replace["replace_question_id"] = json!(auto);
    replace["replace_revision"] = json!(1);
    replace["step"] = json!(" ");
    assert!(put(&replace).is_err());
    assert_eq!(
        read(),
        confirmed,
        "failed replacement must leave the old confirmation in place"
    );
    replace["step"] = json!("教师指定的关键步骤");
    let replaced = put(&replace).unwrap();
    assert_eq!(row(&replaced, auto)["restore_state"], "confirmed");
    assert_eq!(row(&replaced, manual)["step"], "教师指定的关键步骤");
    let restored = put(&patch(&replaced, auto, "confirmed", 1)).unwrap();
    assert_eq!(row(&restored, auto)["step"], row(&confirmed, auto)["step"]);
    assert_eq!(row(&restored, auto)["state"], "confirmed");
    ws.question_update(
        manual,
        1,
        json!({"notes":"修订候选"}).as_object().unwrap().clone(),
    )
    .unwrap();
    let stale = read();
    assert_eq!(row(&stale, manual)["needs_review"], true);
    assert!(matches!(
        put(&patch(&restored, manual, "confirmed", 1)),
        Err(CoreError::RevisionConflict { .. })
    ));
    let current = put(&patch(&stale, manual, "confirmed", 2)).unwrap();
    assert_eq!(row(&current, manual)["needs_review"], false);

    ws.question_update(
        seed,
        1,
        json!({"notes":"修订原题"}).as_object().unwrap().clone(),
    )
    .unwrap();
    let stale = read();
    assert_eq!(row(&stale, manual)["needs_review"], true);
    assert!(matches!(
        put(&patch(&current, manual, "confirmed", 2)),
        Err(CoreError::ContentConflict { .. })
    ));
    ws.question_delete(manual).unwrap();
    let deleted = read();
    assert_eq!(row(&deleted, manual)["missing"], true);
    assert!(row(&deleted, manual)["question"].is_null());
    assert!(put(&patch(&deleted, manual, "confirmed", 0)).is_err());
    let cleaned = put(&patch(&deleted, manual, "auto", 0)).unwrap();
    assert!(
        cleaned["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["question_id"] != manual)
    );
    assert_eq!(
        ws.mistake_get(mistake).unwrap()["notes"],
        "并行编辑保留的笔记"
    );

    ws.mistake_delete(mistake).unwrap();
    let new_mistake = ws.mistake_create(&json!({"question_id":seed})).unwrap();
    assert_eq!(
        new_mistake["id"], mistake,
        "exercise SQLite reuse of the mistake row ID"
    );
    let mut old = patch(&initial, auto, "confirmed", 1);
    old["original_revision"] = json!(2);
    assert!(matches!(put(&old), Err(CoreError::ContentConflict { .. })));
}

#[test]
fn mistake_practice_teacher_judgement_is_tied_to_current_error_and_exercise() {
    let directory = tempfile::tempdir().unwrap();
    let ws = Workspace::open(WorkspaceConfig::new(directory.path()).unwrap()).unwrap();
    let seed = question(&ws, "error:seed", "（1）作图。（2）证明结论。");
    let candidate = question(&ws, "error:other", "（1）画图。（2）计算面积。");
    let id = ws
        .mistake_create(&json!({"question_id":seed,"cause":"学生不会作辅助线"}))
        .unwrap()["id"]
        .as_i64()
        .unwrap();
    let read = || ws.mistake_practice_list(id).unwrap();
    let put = |value: &Value| ws.mistake_practice_update(id, value);
    let initial = read();
    assert_eq!(initial["error_context"]["cause"], "学生不会作辅助线");
    let mut add = patch(&initial, candidate, "confirmed", 1);
    add["assessment"] = json!("full");
    add["expected_error_context"] = initial["error_context_token"].clone();
    assert!(put(&add).is_err(), "an explicit judgment needs a reason");
    add["error_basis"] = json!("两题都要求学生独立作出该辅助线。");
    ws.mistake_update(id, &json!({"notes":"作业只错在第二问的证明"}))
        .unwrap();
    assert!(matches!(put(&add), Err(CoreError::ContentConflict { .. })));
    assert_eq!(
        read()["version"],
        0,
        "a concurrent error note cannot be overwritten"
    );
    add["expected_error_context"] = read()["error_context_token"].clone();
    add["assessment"] = json!("partial");
    add["error_basis"] = json!("只练作辅助线，尚未练第二问的证明。");
    let assessed = put(&add).unwrap();
    assert_eq!(row(&assessed, candidate)["assessment"], "partial");
    assert_eq!(row(&assessed, candidate)["assessment_stale"], false);
    assert_eq!(
        row(&assessed, candidate)["candidate_scopes"],
        json!(["第（1）问", "第（2）问"])
    );
    assert_eq!(row(&assessed, candidate)["recommendation_tier"], "confirmed");

    ws.mistake_review_append(id, &json!({"status":"已复习"}))
        .unwrap();
    assert_eq!(
        read()["error_context_token"],
        assessed["error_context_token"]
    );
    ws.mistake_review_append(
        id,
        &json!({"note":"学生能独立作图，证明中等角的理由缺失。"}),
    )
    .unwrap();
    let changed = read();
    assert_eq!(row(&changed, candidate)["assessment_stale"], true);
    assert_eq!(row(&changed, candidate)["needs_review"], true);
    assert_eq!(
        changed["error_context"]["review_notes"],
        json!(["学生能独立作图，证明中等角的理由缺失。"])
    );
    let mut update = patch(&changed, candidate, "confirmed", 1);
    assert!(
        put(&update).is_err(),
        "legacy edits cannot acknowledge a new error record"
    );
    update["assessment"] = json!("mismatch");
    update["expected_error_context"] = changed["error_context_token"].clone();
    update["error_basis"] = json!("这题只要求作图与计算，未涉及所错的证明。");
    update["step"] = json!("");
    let reviewed = put(&update).unwrap();
    let hidden = put(&patch(&reviewed, candidate, "hidden", 1)).unwrap();
    update["expected_version"] = hidden["version"].clone();
    update.as_object_mut().unwrap().remove("assessment");
    update.as_object_mut().unwrap().remove("error_basis");
    let restored = put(&update).unwrap();
    assert_eq!(row(&restored, candidate)["assessment"], "mismatch");
    assert_eq!(
        row(&restored, candidate)["error_basis"],
        row(&reviewed, candidate)["error_basis"]
    );
    ws.question_update(
        candidate,
        1,
        json!({"notes":"修订候选"}).as_object().unwrap().clone(),
    )
    .unwrap();
    let revised = read();
    assert_eq!(row(&revised, candidate)["assessment_stale"], true);
    let mut reset = patch(&revised, candidate, "confirmed", 2);
    reset["assessment"] = json!("unassessed");
    let reset = put(&reset).unwrap();
    assert_eq!(row(&reset, candidate)["assessment"], "unassessed");
    assert_eq!(row(&reset, candidate)["error_basis"], "");
    assert_eq!(row(&reset, candidate)["needs_review"], false);
}
