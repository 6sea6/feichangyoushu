use math_bank_core::{print_content::{detect_unmarked_continuation_repeats,join_print_pages,normalize_print_html},Workspace,WorkspaceConfig,QuestionPatch};
use serde_json::{Value,json};
fn join(pages:Value)->String{
    let mut pages=pages.as_array().unwrap().clone();for p in &mut pages{p["html"]=normalize_print_html(p["html"].as_str().unwrap(),None).unwrap().into();}
    join_print_pages(&pages).unwrap()[0]["html"].as_str().unwrap().into()
}
#[test]
fn canonical_context_dedup_ignores_math_attribute_order_and_protects_distinct_conditions() {
    let p1 = "<div class=\"qtext\"><p>如图，顶点为 <math display=\"inline\" xmlns=\"http://www.w3.org/1998/Math/MathML\"><mrow><mi>A</mi><mo>(</mo><mn>1</mn><mo>,</mo><mn>4</mn><mo>)</mo></mrow></math>，请解答：</p><p>(1) 画出对称图形.</p></div>";
    let p2_same = "<div class=\"qtext\"><p class=\"continuation-context\">如图，顶点为 <math xmlns=\"http://www.w3.org/1998/Math/MathML\" display=\"inline\"><mrow><mi>A</mi><mo>(</mo><mn>1</mn><mo>,</mo><mn>4</mn><mo>)</mo></mrow></math>，请解答：</p><p>(2) 求点坐标.</p></div>";
    let p2_changed = "<div class=\"qtext\"><p class=\"continuation-context\">如图，顶点为 <math xmlns=\"http://www.w3.org/1998/Math/MathML\" display=\"inline\"><mrow><mi>A</mi><mo>(</mo><mn>1</mn><mo>,</mo><mn>5</mn><mo>)</mo></mrow></math>，请解答：</p><p>(2) 求点坐标.</p></div>";
    let p2_with_blank = "<div class=\"qtext\"><p class=\"continuation-context\">如图，顶点为 <span class=\"blank\" data-blank-width-mm=\"16\"></span>，请解答：</p><p>(2) 求点坐标.</p></div>";

    let input = json!([{"id":"q-a-1","html":p1},{"id":"q-a-2","html":p2_same}]);
    let out = join(input.clone());
    assert_eq!(out.matches("请解答").count(), 1);
    assert!(out.contains("(1)") && out.contains("(2)"));

    let renamed = json!([{"id":"renamed-1","html":p1},{"id":"renamed-2","html":p2_same}]);
    assert_eq!(out, join(renamed));

    let changed = join(json!([{"id":"q-b-1","html":p1},{"id":"q-b-2","html":p2_changed}]));
    assert_eq!(changed.matches("请解答").count(), 2, "Different coordinate must not be deduplicated");

    let with_blank = join(json!([{"id":"q-c-1","html":p1},{"id":"q-c-2","html":p2_with_blank}]));
    assert!(with_blank.contains("class=\"blank\""), "Continuation marker around an answer blank must not delete the blank");

    // Same-page repeated continuation-context must not self-delete on page 0.
    let same_page = join(json!([{"id":"q-d-1","html":"<p class=\"continuation-context\">独立条件.</p><p class=\"continuation-context\">独立条件.</p>"}]));
    assert_eq!(same_page.matches("独立条件").count(), 2);
}

#[test]
fn unmarked_repeat_detector_reports_without_mutating_output() {
    let pages = vec![
        json!({"id":"p1","html":"<div class=\"qtext\"><p>在三角形ABC中，已知AB=AC，连接CE.</p><p>(1) 求角.</p></div>"}),
        json!({"id":"p2","html":"<div class=\"qtext\"><p>在三角形ABC中,已知AB=AC,连接CE.②当点D移动时求关系.</p></div>"}),
    ];
    let snapshot = pages.clone();
    let warnings = detect_unmarked_continuation_repeats(&pages);
    assert_eq!(pages, snapshot);
    assert_eq!(warnings.len(), 1);
    assert_eq!(warnings[0]["kind"], "unmarked-inline-prefix");

    let lead_repeat = vec![
        json!({"id":"p1","html":"<p>上述解题过程用到的是“整体思想”，请用“整体思想”解决以下问题：</p>"}),
        json!({"id":"p2","html":"<p>请用“整体思想”解决以下问题：</p><p>(1) 分解因式.</p>"}),
    ];
    let warnings2 = detect_unmarked_continuation_repeats(&lead_repeat);
    assert_eq!(warnings2.len(), 1);
    assert_eq!(warnings2[0]["kind"], "unmarked-trailing-sentence-repeat");

    // Print join itself must preserve unmarked partial repeats safely without silent truncation.
    let joined = join(Value::Array(pages));
    assert!(joined.contains("当点D移动时"));
    assert_eq!(joined.matches("连接CE").count(), 2);
}
#[test]
fn classroom_summaries_require_explicit_markers_and_keep_every_distinct_picture(){
    let input=json!([{"id":"first","html":"<p>（本小题14分）【探究】</p><p>(1)完整条件与求值.</p>"},
        {"id":"later","html":"<p>（本小题<span>14</span>分）【应用】</p><p>(2)新增条件.</p>"},
        {"id":"summary","html":"<div class=\"qtext continuation-summary\" style=\"width:100px\"><p>改述条件及同一求解要求.</p></div><div class=\"figure-group\"><img src=\"/assets/main.png\"></div>"},
        {"id":"spare","html":"<div class=\"qtext continuation-summary\"><p>改述条件及同一求解要求.</p></div><div class=\"figure-group\"><img src=\"/assets/spare.png\"></div>"}]);
    let before=input.clone();let out=join(input.clone());assert_eq!(input,before);
    assert_eq!(out.matches("本小题").count(),1);assert!(out.contains("【应用】"));assert!(out.contains("新增条件"));assert!(!out.contains("改述条件"));
    assert!(out.contains("main.png")&&out.contains("spare.png"));
    assert!(!out.contains("print-reading-segment"),"Classroom continuations must not impose print layout segments");
    let mut new_condition=input.clone();new_condition[3]["html"]=format!("{}<p>另加独立条件.</p>",new_condition[3]["html"].as_str().unwrap()).into();let changed=join(new_condition);assert!(changed.contains("另加独立条件"));assert!(!changed.contains("print-reading-segment"));
    let mut unmarked=input.clone();for p in unmarked.as_array_mut().unwrap(){p["html"]=p["html"].as_str().unwrap().replace(" continuation-summary","").into();}
    assert_eq!(join(unmarked).matches("改述条件").count(),1,"Legacy exact-prefix deduplication may fold identical copies, but the unmarked paraphrase must remain");
    let first=json!([{"id":"only","html":"<div class=\"qtext continuation-summary\"><p>唯一可用条件.</p></div>"}]);assert!(join(first).contains("唯一可用条件"));
    let malformed=join(json!([{"html":"<p>原条件.</p>"},{"html":"<div class=\"continuation-summary\"><p>包含新图的区域.</p><img src=\"/assets/protected.png\"></div>"}]));assert!(malformed.contains("protected.png")&&malformed.contains("包含新图的区域"),"An invalid summary wrapper must not delete media or its context");
    let different=join(json!([{"html":"<p>（本题满分12分）共同条件.</p>"},{"html":"<p>（本题满分3分）不同小问.</p>"}]));assert!(different.contains("3分"));
    let mut renamed=input;for(i,p)in renamed.as_array_mut().unwrap().iter_mut().enumerate(){p["id"]=format!("other-{i}").into();}assert_eq!(out,join(renamed));
}
#[test]
fn repeated_scores_do_not_prevent_exact_context_merging_or_remove_new_task_scores(){
    let out=join(json!([{"html":"<p>（本小题<span>12</span>分）相同条件.</p><div><p>(1)作图.</p></div>"},
        {"html":"<p>（本小题<span>12</span>分）相同条件.</p><div><p>(2)计算.</p><p>（本小题2分）本问附加条件.</p></div>"}]));
    assert_eq!(out.matches("相同条件").count(),1);assert!(out.contains("本问附加条件"));assert!(out.contains("2分"));assert!(out.contains("(1)")&&out.contains("(2)"));
}
#[test]
fn class_only_maintenance_is_atomic_and_preserves_authored_geometry_and_review(){
    let dir=tempfile::tempdir().unwrap();let w=Workspace::open(WorkspaceConfig::new(dir.path().to_path_buf()).unwrap()).unwrap();
    let pages=json!([{"id":"a","html":"<p>完整条件.</p>"},{"id":"b","html":"<div class=\"qtext\" style=\"width:1250px\"><p>课堂重述.</p></div>"}]);
    let q=w.question_insert(json!({"source_key":"synthetic:context","stem_html":pages.as_array().unwrap().iter().map(|p|p["html"].as_str().unwrap()).collect::<String>(),"pages":pages,"source_pages":pages,"body_edited":false,"course_layout":[{"id":"a","html":pages[0]["html"],"layout":"authored","figures":[]},{"id":"b","html":pages[1]["html"],"layout":"authored","figures":[{"id":"figure","placement":{"x":1200,"y":300,"width":350}}]}],"answer_html":"审核答案","answer_reviewed":true,"reviewed":true,"transcription_status":"reviewed","knowledge":[],"methods":[],"difficulty":3})).unwrap();
    let mut marked=pages.clone();marked[1]["html"]=marked[1]["html"].as_str().unwrap().replace("class=\"qtext\"","class=\"qtext continuation-summary\"").into();
    let patch=QuestionPatch{id:q["id"].as_i64().unwrap(),expected_revision:q["revision"].as_i64().unwrap(),changes:json!({"pages":marked}).as_object().unwrap().clone()};
    let mut bad=patch.clone();bad.changes["pages"][1]["html"]="<p>替换数学条件</p>".into();assert!(w.questions_annotate_print_context(&[bad.clone()]).is_err());assert!(w.questions_annotate_print_context(&[patch.clone(),bad]).is_err());assert_eq!(w.question_get(patch.id).unwrap(),q);
    let updated=w.questions_annotate_print_context(&[patch.clone()]).unwrap().remove(0);
    for key in ["source_key","source_pages","answer_html","answer_reviewed","reviewed","transcription_status","body_edited"]{assert_eq!(updated[key],q[key],"{key}");}
    assert_eq!(updated["course_layout"][1]["figures"],q["course_layout"][1]["figures"]);assert_eq!(updated["pages"],marked);
    assert!(w.questions_annotate_print_context(&[patch]).is_err());
}
#[test]
#[ignore="explicit read-only QA snapshot; not a normal regression test"]
fn audit_saved_context(){
    let root=std::path::PathBuf::from(std::env::var_os("MATH_BANK_CONTEXT_QA").unwrap());assert!(root.is_absolute()&&root.ends_with("qa/continuation-print-20261103"));
    let records:Vec<Value>=serde_json::from_slice(&std::fs::read(root.join("records.json")).unwrap()).unwrap();
    let out:Vec<Value>=records.into_iter().filter(|q|q["pages"].as_array().is_some_and(|p|p.len()>1)).map(|q|{
        let mut pages=q["pages"].as_array().unwrap().clone();for p in &mut pages{p["html"]=normalize_print_html(p["html"].as_str().unwrap(),None).unwrap().into();}
        let joined=join_print_pages(&pages).unwrap();json!({"id":q["id"],"lesson":q["lesson"],"number":q["number"],"html":joined[0]["html"]})
    }).collect();std::fs::write(root.join("joined-audit.json"),serde_json::to_vec_pretty(&out).unwrap()).unwrap();
}

#[test]
#[ignore="explicit verified class-only maintenance; caller must provide backup and workspace"]
fn apply_verified_context_annotations(){
    let root=std::path::PathBuf::from(std::env::var_os("MATH_BANK_CONTEXT_QA").unwrap());assert!(root.is_absolute()&&root.ends_with("qa/continuation-print-20261103"));
    let target=std::path::PathBuf::from(std::env::var_os("MATH_BANK_CONTEXT_WORKSPACE").unwrap());assert!(target.is_absolute());
    let patches:Vec<QuestionPatch>=serde_json::from_slice(&std::fs::read(root.join("patches.json")).unwrap()).unwrap();
    let w=Workspace::open(WorkspaceConfig::new(target).unwrap()).unwrap();
    let changed=w.questions_annotate_print_context(&patches).unwrap();
    std::fs::write(std::env::var_os("MATH_BANK_CONTEXT_RESULT").unwrap(),serde_json::to_vec_pretty(&changed).unwrap()).unwrap();
}

#[test]
#[ignore="explicit verified source-data & metadata maintenance; caller must provide backup and workspace"]
fn apply_verified_source_repairs(){
    let patches_path=std::path::PathBuf::from(std::env::var_os("MATH_BANK_REPAIR_PATCHES").unwrap());assert!(patches_path.is_absolute());
    let target=std::path::PathBuf::from(std::env::var_os("MATH_BANK_REPAIR_WORKSPACE").unwrap());assert!(target.is_absolute());
    let patches:Vec<QuestionPatch>=serde_json::from_slice(&std::fs::read(&patches_path).unwrap()).unwrap();
    let w=Workspace::open(WorkspaceConfig::new(target).unwrap()).unwrap();
    let changed=w.questions_apply_verified_source_repairs(&patches).unwrap();
    if let Some(out)=std::env::var_os("MATH_BANK_REPAIR_RESULT"){
        std::fs::write(out,serde_json::to_vec_pretty(&changed).unwrap()).unwrap();
    }
}

#[test]
fn continuation_summary_with_duplicate_answer_slot_deduplicates_only_on_exact_prior_match() {
    // 1. Exact trailing sentence + matching answer slot on prior page -> drop duplicate summary.
    let dup = vec![
        json!({"id": "p1", "html": "<p>如图拼成图1和图2.下列四个关系式中，能利用图1和图2验证的是<span class=\"answer-parentheses\" data-width-em=\"2\">（　　）</span></p>"}),
        json!({"id": "p2", "html": "<p class=\"continuation-summary\">下列四个关系式中，能利用上一页图1和图2验证的是<span class=\"answer-parentheses\" data-width-em=\"2\">（　　）</span></p><div class=\"options\"><p>A. 1</p></div>"}),
    ];
    let joined = join_print_pages(&dup).unwrap();
    let html = joined[0]["html"].as_str().unwrap();
    assert_eq!(html.matches("answer-parentheses").count(), 1, "{html}");
    assert_eq!(html.matches("能利用图1和图2验证的是").count(), 1, "{html}");

    // 2. Unique slot ONLY on continuation page -> MUST retain summary so slot is never lost.
    let unique_slot = vec![
        json!({"id": "p1", "html": "<p>如图拼成图1和图2.下列四个关系式中，能利用图1和图2验证的是</p>"}),
        json!({"id": "p2", "html": "<p class=\"continuation-summary\">下列四个关系式中，能利用上一页图1和图2验证的是<span class=\"answer-parentheses\" data-width-em=\"2\">（　　）</span></p>"}),
    ];
    let joined_unique = join_print_pages(&unique_slot).unwrap();
    let html_unique = joined_unique[0]["html"].as_str().unwrap();
    assert_eq!(html_unique.matches("answer-parentheses").count(), 1, "Must keep unique continuation slot: {html_unique}");

    // 3. Changed figure reference -> MUST retain summary.
    let diff_fig = vec![
        json!({"id": "p1", "html": "<p>如图拼成图1和图2.下列四个关系式中，能利用图1和图2验证的是<span class=\"answer-parentheses\" data-width-em=\"2\">（　　）</span></p>"}),
        json!({"id": "p2", "html": "<p class=\"continuation-summary\">下列四个关系式中，能利用上一页图1和图3验证的是<span class=\"answer-parentheses\" data-width-em=\"2\">（　　）</span></p>"}),
    ];
    let joined_diff = join_print_pages(&diff_fig).unwrap();
    assert_eq!(joined_diff[0]["html"].as_str().unwrap().matches("answer-parentheses").count(), 2);
}

#[test]
fn multipage_calculation_exercises_join_before_grouping_and_reject_duplicate_numbers() {
    struct CalcMetrics;
    impl math_bank_core::print_rules::PrintMetrics for CalcMetrics {
        fn text_width_pt(&self, text: &str, font: f64) -> Option<f64> { Some(text.chars().count() as f64 * font * 0.5) }
        fn math_size_pt(&self, node: &math_bank_core::export_tree::Node, font: f64) -> Option<(f64, f64)> {
            Some((node.text().chars().count() as f64 * font * 0.45, font))
        }
        fn image_size_px(&self, _: &str) -> Option<(f64, f64)> { None }
    }
    let q_two_pages = json!({
        "id": 790,
        "source_key": "multipage-calc-a",
        "number": "11",
        "score": 12,
        "question_type": "解答题",
        "body_edited": true,
        "pages": [
            {"id": "p1", "html": "<p class=\"transcribed-line\">计算:</p><p class=\"transcribed-line\"><math><mrow><mo>(</mo><mn>1</mn><mo>)</mo><mn>3</mn><msup><mi>x</mi><mn>2</mn></msup><mi>y</mi></mrow></math>;<math><mrow><mo>(</mo><mn>2</mn><mo>)</mo><mn>2</mn><msup><mi>a</mi><mn>2</mn></msup></mrow></math>;</p>"},
            {"id": "p2", "html": "<p class=\"transcribed-line\"><math><mrow><mo>(</mo><mn>3</mn><mo>)</mo><mn>6</mn><mi>a</mi><msup><mi>b</mi><mn>2</mn></msup></mrow></math>;<math><mrow><mo>(</mo><mn>4</mn><mo>)</mo><mo>(</mo><mi>x</mi><mo>−</mo><mn>2</mn><mo>)</mo><mo>(</mo><mi>x</mi><mo>+</mo><mn>3</mn><mo>)</mo></mrow></math>.</p>"}
        ]
    });
    let q_single_page = json!({
        "id": 9999,
        "source_key": "singlepage-calc-b",
        "number": "99",
        "score": 12,
        "question_type": "解答题",
        "body_edited": true,
        "pages": [
            {"id": "p1", "html": "<p class=\"transcribed-line\">计算:</p><p class=\"transcribed-line\"><math><mrow><mo>(</mo><mn>1</mn><mo>)</mo><mn>3</mn><msup><mi>x</mi><mn>2</mn></msup><mi>y</mi></mrow></math>;<math><mrow><mo>(</mo><mn>2</mn><mo>)</mo><mn>2</mn><msup><mi>a</mi><mn>2</mn></msup></mrow></math>;</p><p class=\"transcribed-line\"><math><mrow><mo>(</mo><mn>3</mn><mo>)</mo><mn>6</mn><mi>a</mi><msup><mi>b</mi><mn>2</mn></msup></mrow></math>;<math><mrow><mo>(</mo><mn>4</mn><mo>)</mo><mo>(</mo><mi>x</mi><mo>−</mo><mn>2</mn><mo>)</mo><mo>(</mo><mi>x</mi><mo>+</mo><mn>3</mn><mo>)</mo></mrow></math>.</p>"}
        ]
    });
    let settings = json!({"space_mode": "auto", "answer_space": 3});
    let prep2 = math_bank_core::print_content::prepare_print_questions(&[q_two_pages], &settings, &CalcMetrics, &mut |_| Ok(vec![])).unwrap();
    let prep1 = math_bank_core::print_content::prepare_print_questions(&[q_single_page], &settings, &CalcMetrics, &mut |_| Ok(vec![])).unwrap();
    let html2 = prep2.questions[0]["stem_html"].as_str().unwrap();
    let html1 = prep1.questions[0]["stem_html"].as_str().unwrap();
    assert_eq!(html2, html1, "Multi-page calculation must match single-page calculation identically");
    assert_eq!(html2.matches("calculation-items").count(), 1, "{html2}");
    assert_eq!(html2.matches("calculation-space").count(), 4, "All 4 subitems must get per-cell working lines: {html2}");
    assert_eq!(prep2.questions[0]["answer_space"].as_u64(), Some(0), "No duplicate trailing answer_space: {html2}");

    // Duplicate numbering (1,2) + (4,4) must NOT merge into one corrupted calculation group.
    let mut dup_tree = math_bank_core::export_tree::parse(
        "<p>计算:</p><div class=\"subitems cols2 calculation-items\"><div class=\"math-item\"><p class=\"calculation-prompt\"><span class=\"item-label\">(1)</span><span class=\"item-body\">x</span></p></div><div class=\"math-item\"><p class=\"calculation-prompt\"><span class=\"item-label\">(2)</span><span class=\"item-body\">y</span></p></div></div><div class=\"subitems cols2 calculation-items\"><div class=\"math-item\"><p class=\"calculation-prompt\"><span class=\"item-label\">(4)</span><span class=\"item-body\">z</span></p></div><div class=\"math-item\"><p class=\"calculation-prompt\"><span class=\"item-label\">(4)</span><span class=\"item-body\">w</span></p></div></div>"
    );
    math_bank_core::print_rules::calculation_layout::normalize_numbered_exercises(&mut dup_tree);
    assert_eq!(dup_tree.serialize().matches("calculation-items").count(), 2);
}
