use math_bank_core::question_edit::{
    EditedAssetValidator, normalize_question_edit, sanitize_edit_html,
    validate_question_edit_assets,
};
use math_bank_core::{CoreError, QuestionFilter, QuestionPatch, Workspace, WorkspaceConfig};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::cell::Cell;

fn original() -> Value {
    json!({
        "source_key":"course:stable", "stem_html":"<p>旧正文</p>",
        "pages":[{"id":"original-page","html":"<p>旧正文</p>"}], "revision":1,
        "knowledge":[], "methods":[], "difficulty":3, "notes":"", "answer_html":"<p>旧答案</p>",
        "answer_reviewed":true, "reviewed":true, "future":{"原始未知字段":[null,1.25]},
        "source_pages":[{"html":"<p>原稿只读</p>"}]
    })
}

fn normalize(record: &Value, changes: Value) -> Result<Value, CoreError> {
    let directory = tempfile::tempdir().unwrap();
    normalize_question_edit(record, changes.as_object().unwrap(), directory.path())
}

#[test]
fn multipage_edits_share_a_single_body_and_preserve_untouched_pages() {
    let mut record = original();
    let second = json!({"id":"second","html":"<p style=\"text-align:center\">第二页</p>","source_index":4});
    record["pages"].as_array_mut().unwrap().push(second.clone());
    let mut pages = record["pages"].clone();
    pages[0]["html"] = "<p>新正文</p>".into();
    assert!(normalize(&record, json!({"stem_html":"<p>另一个正文</p>"})).is_err());
    assert!(normalize(&record, json!({"pages":pages,"stem_html":"<p>另一个正文</p>"})).is_err());
    let saved = normalize(&record, json!({"pages":pages})).unwrap();
    assert_eq!(saved["pages"][1], second);
    assert_eq!(saved["pages"][0]["id"], "original-page");
    assert!(saved["stem_html"].as_str().unwrap().contains("新正文"));
    assert!(saved["stem_html"].as_str().unwrap().contains("第二页"));
}

#[test]
fn explicit_presentation_maintenance_preserves_review_while_normal_edits_invalidate_it() {
    let directory=tempfile::tempdir().unwrap();
    let workspace=Workspace::open(WorkspaceConfig::new(directory.path().join("isolated")).unwrap()).unwrap();
    let mut record=original();record["transcription_status"]="original_text".into();
    record["transcription"]=json!({"status":"original_text","verified":true,"proof":"保留原审核证据"});
    let saved=workspace.question_insert(record).unwrap();let id=saved["id"].as_i64().unwrap();
    let changes=json!({"pages":[{"id":"original-page","html":"<p>根据表1求解.</p><table><caption>表1</caption><tr><td>1</td></tr></table>"}]}).as_object().unwrap().clone();
    let edited=workspace.question_update_preserving_review(id,1,changes).unwrap();
    for key in ["reviewed","answer_reviewed","transcription_status","transcription"] {assert_eq!(edited[key],saved[key],"{key}");}
    assert_eq!(edited["revision"],2);assert_eq!(edited["body_edited"],true);assert!(edited["plain_text"].as_str().unwrap().contains("表1"));
    assert!(workspace.question_update_preserving_review(id,1,json!({"stem_html":"<p>过期版本</p>"}).as_object().unwrap().clone()).is_err());
    let normal=workspace.question_update(id,2,json!({"stem_html":"<p>普通正文修改</p>"}).as_object().unwrap().clone()).unwrap();
    assert_eq!(normal["reviewed"],false);assert_eq!(normal["answer_reviewed"],false);assert_eq!(normal["transcription_status"],"structured_candidate");
}
#[test]
fn public_prose_edits_and_review_preserving_batches_share_normalization_and_rollback() {
    let directory=tempfile::tempdir().unwrap();
    let workspace=Workspace::open(WorkspaceConfig::new(directory.path().join("isolated")).unwrap()).unwrap();
    let first=workspace.question_insert(original()).unwrap();
    let mut second=original();second["source_key"]="independent:second".into();
    let second=workspace.question_insert(second).unwrap();
    let changes=json!({"pages":[{"id":"original-page","html":"<p class=\"transcribed-line\">完整条件中平</p><p class=\"transcribed-line\">移的取值范围是<span class=\"blank\">____</span>.</p>"}]}).as_object().unwrap().clone();
    let patches=[QuestionPatch{id:first["id"].as_i64().unwrap(),expected_revision:1,changes:changes.clone()},QuestionPatch{id:second["id"].as_i64().unwrap(),expected_revision:99,changes:changes.clone()}];
    assert!(workspace.questions_update_preserving_review(&patches).is_err());
    assert_eq!(workspace.question_get(patches[0].id).unwrap(),first);
    let mut valid=patches;valid[1].expected_revision=1;
    let saved=workspace.questions_update_preserving_review(&valid).unwrap();
    for q in saved{assert!(q["stem_html"].as_str().unwrap().contains("完整条件中平移的取值范围是"));assert_eq!(q["pages"][0]["html"].as_str().unwrap().matches("<p ").count(),1);assert_eq!(q["reviewed"],true);assert_eq!(q["source_pages"],first["source_pages"]);assert_eq!(q["future"],first["future"]);}
}

#[test]
fn body_edit_sanitizes_active_content_and_preserves_editable_math_and_unknown_records() {
    let record = original();
    let updated = normalize(&record, json!({"stem_html":"<h2 onclick=\"bad()\">题目</h2><script>bad()</script><div class=\"fig-tools\"><button>删除</button></div><p style=\"color:red\">x<sup>2</sup> &amp; <math xmlns=\"http://www.w3.org/1998/Math/MathML\"><mfrac><mi>x</mi><mn>2</mn></mfrac></math></p>"})).unwrap();
    let html = updated["stem_html"].as_str().unwrap();
    assert!(html.contains("<h2>题目</h2>"));
    assert!(html.contains("<mfrac><mi>x</mi><mn>2</mn></mfrac>"));
    assert!(!html.contains("bad()"));
    assert!(!html.contains("onclick"));
    assert!(!html.contains("style="));
    assert!(!html.contains("删除"));
    assert_eq!(updated["future"], record["future"]);
    assert_eq!(updated["source_pages"], record["source_pages"]);
    assert_eq!(
        updated["pages"],
        json!([{"id":"course:stable","html":html}])
    );
    assert_eq!(updated["body_edited"], true);
    assert_eq!(updated["answer_reviewed"], false);
    assert_eq!(updated["revision"], 1);
    assert!(!updated["plain_text"].as_str().unwrap().contains("bad()"));
    assert_eq!(record, original());
}

#[test]
fn explicit_pages_override_stem_and_freeze_unrelated_original_metadata() {
    let record = original();
    let updated = normalize(&record, json!({"stem_html":"<p>ignored</p>","pages":[{"id":"p-one","html":"<p>第一条件</p>","untrusted_extra":"discard"},{"html":"<p>第二问</p>"}],"ocr_text":"原图文字","answer_reviewed":true})).unwrap();
    assert_eq!(
        updated["stem_html"],
        "<div class=\"source-page\"><p>第一条件</p></div><div class=\"source-page\"><p>第二问</p></div>"
    );
    assert_eq!(updated["pages"][1]["id"], "course:stable-p2");
    assert!(updated["pages"][0].get("untrusted_extra").is_none());
    assert_eq!(updated["plain_text"], "第一条件第二问 原图文字");
    assert_eq!(updated["answer_reviewed"], true);
    assert_eq!(updated["source_key"], record["source_key"]);
}

#[test]
fn answer_changes_reset_review_unless_explicit_and_metadata_does_not_reset_it() {
    let record = original();
    assert_eq!(
        normalize(&record, json!({"answer_html":"<p>新答案</p>"})).unwrap()["answer_reviewed"],
        false
    );
    assert_eq!(
        normalize(
            &record,
            json!({"answer_html":"<p>新答案</p>","answer_reviewed":true})
        )
        .unwrap()["answer_reviewed"],
        true
    );
    let updated = normalize(
        &record,
        json!({"notes":"教学笔记","knowledge":[" 分式 ","分式","","通分"],"methods":["整体"]}),
    )
    .unwrap();
    assert_eq!(updated["knowledge"], json!(["分式", "通分"]));
    assert_eq!(updated["answer_reviewed"], true);
    assert!(updated.get("body_edited").is_none());
}

#[test]
fn transcription_review_follows_current_explicit_review_and_body_rules() {
    let mut record = original();
    record["transcription_status"] = "reviewed".into();
    record["transcription"] = json!({"status":"reviewed","verified":true,"future":"keep"});
    let edited = normalize(&record, json!({"stem_html":"<p>改动正文</p>"})).unwrap();
    assert_eq!(edited["transcription_status"], "structured_candidate");
    assert_eq!(edited["reviewed"], false);
    assert_eq!(
        edited["transcription"],
        json!({"status":"structured_candidate","verified":false,"future":"keep"})
    );
    let approved = normalize(
        &record,
        json!({"stem_html":"<p>核对后的改动</p>","reviewed":true}),
    )
    .unwrap();
    assert_eq!(approved["transcription_status"], "reviewed");
    assert_eq!(approved["transcription"]["verified"], true);
    record["transcription_status"] = "pending".into();
    assert_eq!(
        normalize(&record, json!({"reviewed":false})).unwrap()["transcription_status"],
        "pending"
    );
}

#[test]
fn image_references_are_bound_to_current_workspace_and_figure_identity_without_modification() {
    let directory = tempfile::tempdir().unwrap();
    let bytes = hex::decode("89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000b49444154789c636000020000050001a5f645400000000049454e44ae426082").unwrap();
    let digest = hex::encode(Sha256::digest(&bytes));
    let name = format!("{digest}.png");
    let source = format!("/assets/{name}");
    std::fs::write(directory.path().join(&name), &bytes).unwrap();
    let mut record = original();
    record["course_layout"] =
        json!([{"id":"layout-one","figures":[{"id":"figure-one","src":source}]}]);
    let changes = json!({"stem_html":format!("<div data-figure-id=\"figure-one\" data-print-role=\"composite\" data-print-panel-rows=\"1\" data-print-panel-columns=\"2\"><img src=\"{source}\"></div>")});
    let updated =
        normalize_question_edit(&record, changes.as_object().unwrap(), directory.path()).unwrap();
    assert!(updated["stem_html"].as_str().unwrap().contains(&source));
    assert_eq!(std::fs::read(directory.path().join(&name)).unwrap(), bytes);
    assert!(normalize_question_edit(&record, json!({"stem_html":format!("<div data-figure-id=\"absent\"><img src=\"{source}\"></div>")}).as_object().unwrap(), directory.path()).is_err());
    assert!(normalize_question_edit(&record, json!({"stem_html":format!("<img src=\"{source}\" data-print-panel-rows=\"2\" data-print-panel-columns=\"2\" data-print-role=\"flowchart\">")}).as_object().unwrap(), directory.path()).is_err());
    std::fs::write(directory.path().join(&name), b"changed bytes").unwrap();
    assert!(
        normalize_question_edit(&record, changes.as_object().unwrap(), directory.path()).is_err()
    );
}

#[test]
fn unsupported_formula_and_data_image_inputs_fail_explicitly_without_creating_assets() {
    let directory = tempfile::tempdir().unwrap();
    for body in [
        r"<p>$\frac{1}{2}+x^2$</p>",
        r"<p>\(x^2\)</p>",
        r"<p>\[x\]</p>",
        "<img src=\"data:image/png;base64,aA==\">",
    ] {
        let result = normalize_question_edit(
            &original(),
            json!({"stem_html":body}).as_object().unwrap(),
            directory.path(),
        );
        assert!(matches!(result, Err(CoreError::InvalidInput(_))));
    }
    assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 0);
    assert!(
        sanitize_edit_html(
            "<math><annotation encoding=\"application/x-tex\">$x$</annotation><mi>x</mi></math>"
        )
        .is_ok()
    );
}

#[test]
fn upper_layer_native_asset_validation_can_reject_static_header_only_input() {
    struct RejectDamagedImage<'counter>(&'counter Cell<usize>);
    impl EditedAssetValidator for RejectDamagedImage<'_> {
        fn validate(&self, bytes: &[u8], extension: &str) -> Result<(), CoreError> {
            self.0.set(self.0.get() + 1);
            assert_eq!(extension, "png");
            assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
            Err(CoreError::InvalidInput("原生解码拒绝损坏图片".into()))
        }
    }
    let directory = tempfile::tempdir().unwrap();
    let bytes =
        hex::decode("89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c489").unwrap();
    let name = format!("{}.png", hex::encode(Sha256::digest(&bytes)));
    std::fs::write(directory.path().join(&name), &bytes).unwrap();
    let mut record = original();
    record["pages"] = json!([{"id":"p","html":format!("<img src=\"/assets/{name}\">")}]);
    let calls = Cell::new(0);
    let result =
        validate_question_edit_assets(&record, directory.path(), &RejectDamagedImage(&calls));
    assert!(
        matches!(result, Err(CoreError::InvalidInput(message)) if message == "原生解码拒绝损坏图片")
    );
    assert_eq!(calls.get(), 1);
    assert_eq!(std::fs::read(directory.path().join(&name)).unwrap(), bytes);
}

#[test]
fn native_asset_failure_cannot_commit_an_edit_or_advance_projections() {
    struct Reject;
    impl EditedAssetValidator for Reject {
        fn validate(&self,_bytes:&[u8],_extension:&str)->Result<(),CoreError> {
            Err(CoreError::InvalidInput("真实解码失败".into()))
        }
    }
    let directory=tempfile::tempdir().unwrap();
    let workspace=Workspace::open(WorkspaceConfig::new(directory.path().join("库")).unwrap()).unwrap();
    let before=workspace.question_insert(original()).unwrap();
    let identity=before["id"].as_i64().unwrap();
    let revision=workspace.workspace_revision().unwrap();
    let bytes=hex::decode("89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c489").unwrap();
    let name=format!("{}.png",hex::encode(Sha256::digest(&bytes)));
    std::fs::write(workspace.config().assets_path().join(&name),&bytes).unwrap();
    let changes=json!({"stem_html":format!("<p>新正文</p><img src=\"/assets/{name}\">"),"knowledge":["新增投影"]});
    let result=workspace.question_update_with_asset_validator(identity,1,changes.as_object().unwrap().clone(),&Reject);
    assert!(matches!(result,Err(CoreError::InvalidInput(message)) if message=="真实解码失败"));
    assert_eq!(workspace.question_get(identity).unwrap(),before);
    assert_eq!(workspace.workspace_revision().unwrap(),revision);
    assert_eq!(workspace.metadata().unwrap()["knowledge"],json!([]));
    assert_eq!(std::fs::read(workspace.config().assets_path().join(name)).unwrap(),bytes);
}

#[test]
fn shared_formula_adapter_retains_sources_and_warnings_for_stem_and_page_edits() {
    use math_bank_core::question_edit::{FormulaRenderer,RenderedFormulas,normalize_question_edit_with_renderer};
    struct Renderer;
    impl FormulaRenderer for Renderer {
        fn render(&self,html:&str)->Result<RenderedFormulas,CoreError> {
            Ok(RenderedFormulas{html:html.replace("$x$","<math><mi>x</mi></math>"),warnings:if html.contains("$bad$"){vec!["公式未能自动转换，请人工校对：bad".into()]}else{vec![]},sources:if html.contains("$x$"){vec!["x".into()]}else{vec![]}})
        }
    }
    let directory=tempfile::tempdir().unwrap();
    let changed=normalize_question_edit_with_renderer(&original(),json!({"stem_html":"<script>bad()</script><p>$x$ 与 $bad$</p>"}).as_object().unwrap(),directory.path(),&Renderer).unwrap();
    assert_eq!(changed["latex"],"x");
    assert!(changed["stem_html"].as_str().unwrap().contains("<math><mi>x</mi></math>"));
    assert!(changed["stem_html"].as_str().unwrap().contains("$bad$"));
    assert!(!changed["stem_html"].as_str().unwrap().contains("script"));
    assert_eq!(changed["needs_formula_review"],true);
    assert_eq!(changed["notes"],"\n公式未能自动转换，请人工校对：bad");
    assert_eq!(changed["answer_reviewed"],false);
    let page=normalize_question_edit_with_renderer(&original(),json!({"pages":[{"id":"p","html":"<p>$x$ 与 $bad$</p>"}]}).as_object().unwrap(),directory.path(),&Renderer).unwrap();
    assert!(page["pages"][0]["html"].as_str().unwrap().contains("<math><mi>x</mi></math>"));
    assert_eq!(page["latex"],"x");
    assert_eq!(page["notes"],changed["notes"]);
    assert_eq!(page["needs_formula_review"],true);
}

#[test]
fn inline_images_publish_immutable_bytes_in_the_same_edit_and_rollback_after_database_failure() {
    use base64::{Engine,engine::general_purpose::STANDARD};
    use math_bank_core::question_edit::{FormulaRenderer,RenderedFormulas};
    struct Adapters;
    impl FormulaRenderer for Adapters {
        fn render(&self,html:&str)->Result<RenderedFormulas,CoreError>{Ok(RenderedFormulas{html:html.into(),warnings:vec![],sources:vec![]})}
    }
    impl EditedAssetValidator for Adapters {
        fn validate(&self,bytes:&[u8],extension:&str)->Result<(),CoreError>{assert_eq!(extension,"svg");assert!(bytes.starts_with(b"<svg"));Ok(())}
    }
    let directory=tempfile::tempdir().unwrap();
    let workspace=Workspace::open(WorkspaceConfig::new(directory.path().join("库")).unwrap()).unwrap();
    let question=workspace.question_insert(original()).unwrap();
    let identity=question["id"].as_i64().unwrap();
    let svg=b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"2\" height=\"3\"><rect width=\"2\" height=\"3\"/></svg>";
    let url=format!("data:image/svg+xml;base64,{}",STANDARD.encode(svg));
    let changes=json!({"stem_html":format!("<p>内嵌图</p><img src=\"{url}\"><img src=\"{url}\">")});
    let saved=workspace.question_update_with_renderers(identity,1,changes.as_object().unwrap().clone(),&Adapters,&Adapters).unwrap();
    let name=format!("{}.svg",hex::encode(Sha256::digest(svg)));
    assert_eq!(std::fs::read(workspace.config().assets_path().join(&name)).unwrap(),svg);
    assert_eq!(std::fs::read_dir(workspace.config().assets_path()).unwrap().count(),1);
    assert!(!saved["stem_html"].as_str().unwrap().contains("data:"));
    assert_eq!(saved["stem_html"].as_str().unwrap().matches(&format!("/assets/{name}")).count(),2);
    let second=b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"4\" height=\"5\"/>";
    let second_name=format!("{}.svg",hex::encode(Sha256::digest(second)));
    let connection=rusqlite::Connection::open(workspace.config().database_path()).unwrap();
    connection.execute_batch("CREATE TABLE reject_revision(value TEXT CHECK(value='forbidden')); CREATE TRIGGER reject_edit_revision AFTER UPDATE OF value ON workspace_meta WHEN NEW.key='revision' BEGIN INSERT INTO reject_revision VALUES(NEW.value); END;").unwrap();
    let changes=json!({"stem_html":format!("<img src=\"data:ignored;base64,{}\">",STANDARD.encode(second))});
    assert!(workspace.question_update_with_renderers(identity,2,changes.as_object().unwrap().clone(),&Adapters,&Adapters).is_err());
    assert_eq!(workspace.question_get(identity).unwrap(),saved);
    assert!(!workspace.config().assets_path().join(second_name).exists());
    assert_eq!(std::fs::read(workspace.config().assets_path().join(&name)).unwrap(),svg);
}

#[test]
fn invalid_fields_external_paths_and_malformed_pages_never_return_a_partial_record() {
    for changes in [
        json!({"stem_html":""}),
        json!({"pages":[]}),
        json!({"pages":[{}]}),
        json!({"source_key":"other"}),
        json!({"source_file":"E:\\outside.html"}),
        json!({"source_image":"E:\\outside.png"}),
        json!({"stem_html":"<img src=\"https://outside.invalid/x.png\">"}),
        json!({"stem_html":"<img src=\"/assets/../x.png\">"}),
        json!({"reviewed":"true"}),
        json!({"difficulty":6}),
        json!({"knowledge":[4]}),
    ] {
        assert!(normalize(&original(), changes).is_err());
    }
}

#[test]
fn workspace_edits_check_revisions_and_update_projection_atomically() {
    let directory = tempfile::tempdir().unwrap();
    let workspace =
        Workspace::open(WorkspaceConfig::new(directory.path().join("独立 编辑库")).unwrap())
            .unwrap();
    let first = workspace.question_insert(original()).unwrap();
    let mut other = original();
    other["source_key"] = "other:stable".into();
    let second = workspace.question_insert(other).unwrap();
    let revision = workspace.workspace_revision().unwrap();
    let first_id = first["id"].as_i64().unwrap();
    let second_id = second["id"].as_i64().unwrap();
    let result = workspace.questions_update(&[
        QuestionPatch {
            id: first_id,
            expected_revision: 1,
            changes: json!({"stem_html":"<p>事务必须回滚的新关键词</p>"})
                .as_object()
                .unwrap()
                .clone(),
        },
        QuestionPatch {
            id: second_id,
            expected_revision: 9,
            changes: json!({"notes":"过期"}).as_object().unwrap().clone(),
        },
    ]);
    assert!(matches!(result, Err(CoreError::RevisionConflict { .. })));
    assert_eq!(workspace.question_get(first_id).unwrap(), first);
    assert_eq!(workspace.workspace_revision().unwrap(), revision);
    assert_eq!(
        workspace
            .questions_list(&QuestionFilter {
                q: "新关键词".into(),
                ..Default::default()
            })
            .unwrap()
            .total,
        0
    );
    let updated = workspace
        .question_update(
            first_id,
            1,
            json!({"stem_html":"<p>安全正文关键词</p>","notes":"共同提交","lesson":"18.5 分式方程"})
                .as_object()
                .unwrap()
                .clone(),
        )
        .unwrap();
    assert_eq!(updated["revision"], 2);
    assert_eq!(workspace.workspace_revision().unwrap(), revision + 1);
    assert_eq!(
        workspace
            .questions_list(&QuestionFilter {
                q: "18.5 分式方程".into(),
                ..Default::default()
            })
            .unwrap()
            .total,
        1
    );
    assert_eq!(
        workspace
            .questions_list(&QuestionFilter {
                q: "安全正文关键词".into(),
                ..Default::default()
            })
            .unwrap()
            .total,
        0
    );
    assert_eq!(updated["future"], first["future"]);
}

#[test]
fn svg_validation_accepts_flat_self_closing_siblings_and_rejects_deep_or_active_xml() {
    let dir = tempfile::tempdir().unwrap();
    let assets = dir.path().join("assets");
    std::fs::create_dir_all(&assets).unwrap();
    let flat_svg = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 100 100\"><g>{}</g></svg>",
        "<path d=\"M0 0L1 1\"/>".repeat(150)
    );
    let flat_name = format!("{}.svg", hex::encode(Sha256::digest(flat_svg.as_bytes())));
    std::fs::write(assets.join(&flat_name), flat_svg.as_bytes()).unwrap();
    let record = json!({"stem_html": format!("<p>平铺图</p><img src=\"/assets/{flat_name}\">")});
    math_bank_core::question_edit::validate_edited_question_content(&record, &assets).unwrap();

    for bad_svg in [
        format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\">{}{}</svg>",
            "<g>".repeat(128),
            "</g>".repeat(128)
        ),
        "<svg xmlns=\"http://www.w3.org/2000/svg\"><script>alert(1)</script></svg>".into(),
        "<svg xmlns=\"http://www.w3.org/2000/svg\"><use href=\"https://evil.invalid/a.svg\"/></svg>".into(),
    ] {
        let name = format!("{}.svg", hex::encode(Sha256::digest(bad_svg.as_bytes())));
        std::fs::write(assets.join(&name), bad_svg.as_bytes()).unwrap();
        let bad_record = json!({"stem_html": format!("<img src=\"/assets/{name}\">")});
        assert!(
            math_bank_core::question_edit::validate_edited_question_content(&bad_record, &assets).is_err(),
            "should reject bad SVG: {bad_svg}"
        );
    }
}
