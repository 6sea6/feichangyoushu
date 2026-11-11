use math_bank_core::{answer_slots as slots,Workspace,WorkspaceConfig,QuestionPatch,export_input::{ExportRequest,ExportSource,ExportFormat}};
use serde_json::{json,Value};

#[test]
fn normalized_answer_widths_remain_valid_course_body() {
    for source in [
        "<p>填<span class=\"blank\" style=\"width:23mm\">_______</span>.</p>",
        "<p>填<span class=\"blank\" style=\"width:4em\">________</span>.</p>",
        "<p>请选择(▲).</p>",
    ] {
        let normalized=slots::normalize_html(source).html;
        math_bank_core::course_validation::validate_body_html(&normalized).unwrap();
        assert_eq!(slots::normalize_html(&normalized).html,normalized);
    }
    assert!(math_bank_core::course_validation::validate_body_html("<p onclick=\"run()\">题干</p>").is_err());
}

#[test]
fn semantic_spaces_cross_inline_wrappers_and_keep_mathematics() {
    for identity in ["first","renamed"] {
        let source=format!("<p id=\"{identity}\">△ABC，f()，点(1,2)，(1)条件<math><mi>x</mi><mo>_</mo><mi>n</mi></math>，选<math><mo>(</mo></math><b>▲</b><math><mo>)</mo></math>，填<span class=\"blank\" style=\"width:23mm\">_______</span><i>▲</i>，再填_____▲.</p>");
        let result=slots::normalize_html(&source);
        assert_eq!(result.removed_markers,3);assert_eq!(result.remaining_markers,0);
        for text in ["△ABC","f()","点(1,2)","(1)条件","<math><mi>x</mi><mo>_</mo><mi>n</mi></math>","data-blank-width-mm=\"23\"","answer-parentheses"] {assert!(result.html.contains(text),"{}",result.html);}
        assert_eq!(slots::normalize_html(&result.html).html,result.html);
        assert_eq!(slots::normalize_html(&result.html).removed_markers,0);
    }
    let ambiguous="<p>▲代表本题所定义的运算</p><svg><text>▲</text></svg><math><mo>▲</mo></math>";
    let result=slots::normalize_html(ambiguous);assert_eq!(result.html,ambiguous);assert_eq!(result.remaining_markers,3);
    let mixed="<p>选项<math><mrow><mn>4</mn><mo>)</mo><mo>(</mo></mrow></math>▲<math><mo>)</mo></math></p>";
    let clean=slots::normalize_html(mixed);assert_eq!(clean.removed_markers,1);assert!(clean.html.contains("<math><mrow><mn>4</mn><mo>)</mo></mrow></math>"));assert!(clean.html.contains("answer-parentheses"));
    let pretty="<p>选择<math>\n<mrow><mo>(</mo></mrow>\n</math><b>▲</b><math>\n<mo>)</mo>\n</math></p>";
    let clean=slots::normalize_html(pretty);assert_eq!(clean.removed_markers,1);assert!(!clean.html.contains("<math>"));
}

#[test]
fn settings_are_strict_saved_and_old_snapshot_exports_are_rejected() {
    let dir=tempfile::tempdir().unwrap();let workspace=Workspace::open(WorkspaceConfig::new(dir.path()).unwrap()).unwrap();
    let q=workspace.question_insert(json!({"source_key":"new","stem_html":"<p>请选择(▲)，填_____▲</p>","pages":[{"id":"p","html":"<p>请选择(▲)，填_____▲</p>"}]})).unwrap();
    assert!(!q["stem_html"].as_str().unwrap().contains('▲'));
    assert_eq!(slots::enabled(&json!({})).unwrap(),false);
    let b=workspace.basket_create(&json!({"question_ids":[q["id"]],"settings":{"answer_placeholder":true}})).unwrap();
    assert_eq!(workspace.basket_get(b["id"].as_i64().unwrap()).unwrap()["settings"]["answer_placeholder"],true);
    assert!(workspace.baskets_list().unwrap()[0].get("snapshots").is_none());
    for bad in [json!(1),json!("false"),Value::Null] {
        assert!(workspace.basket_update(b["id"].as_i64().unwrap(),&json!({"settings":{"answer_placeholder":bad}})).is_err());
    }
    let request=ExportRequest{source:ExportSource::Basket{basket_id:b["id"].as_i64().unwrap(),draft:None},format:ExportFormat::Docx,teacher:false,title:None,settings:Some(json!({"answer_placeholder":false}))};
    assert_eq!(workspace.export_input(&request).unwrap().settings["answer_placeholder"],false);
    assert!(serde_json::from_value::<ExportRequest>(json!({"source":{"kind":"snapshot","basket_id":1,"snapshot_id":1},"format":"docx"})).is_err());
}

#[test]
fn maintenance_is_atomic_and_preserves_review_layout_and_source_selection() {
    let dir=tempfile::tempdir().unwrap();let config=WorkspaceConfig::new(dir.path()).unwrap();let workspace=Workspace::open(config.clone()).unwrap();
    let layout=json!([{"id":"p","html":"<p>选择(▲)</p>","layout":"text","figures":[]}]);
    let pages=math_bank_core::course_merge::compatibility_pages(layout.as_array().unwrap()).unwrap();
    let mut originals=vec![];
    for i in [1,2] {
        let q=workspace.question_insert(json!({"source_key":format!("legacy:{i}"),"stem_html":"<p>legacy</p>"})).unwrap();let id=q["id"].as_i64().unwrap();
        let raw=json!({"source_key":format!("legacy:{i}"),"revision":1,"stem_html":"<p>选择(▲)</p>","pages":pages,"source_pages":pages,"course_layout":layout,"body_edited":false,"reviewed":true,"answer_reviewed":true,"answer_html":"<p>答案△ABC</p>","classroom_layout":{"position":"keep"},"notes":"个人记录","plain_text":"选择▲"});
        rusqlite::Connection::open(config.database_path()).unwrap().execute("UPDATE questions SET payload=? WHERE id=?",rusqlite::params![raw.to_string(),id]).unwrap();
        originals.push(workspace.question_get(id).unwrap());
    }
    let patches=originals.iter().map(|q|QuestionPatch{id:q["id"].as_i64().unwrap(),expected_revision:1,changes:json!({"pages":slots::normalized_pages(&q["pages"])}).as_object().unwrap().clone()}).collect::<Vec<_>>();
    let mut conflict=patches.clone();conflict[1].expected_revision=2;assert!(workspace.questions_clean_answer_slots(&conflict).is_err());
    for q in &originals{assert_eq!(workspace.question_get(q["id"].as_i64().unwrap()).unwrap(),*q);}
    let saved=workspace.questions_clean_answer_slots(&patches).unwrap();
    for (a,b) in originals.iter().zip(saved) {
        assert!(!b["stem_html"].as_str().unwrap().contains('▲'));
        for key in ["body_edited","reviewed","answer_reviewed","answer_html","source_pages","course_layout","classroom_layout","notes"] {assert_eq!(a[key],b[key],"{key}");}
        assert!(math_bank_core::course_merge::matches_compatibility_pages(&b["pages"],b["course_layout"].as_array().unwrap()).unwrap());
    }
}
