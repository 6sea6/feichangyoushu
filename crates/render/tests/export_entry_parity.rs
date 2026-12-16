//! Equivalent effective inputs must not depend on the UI that selected them.
use math_bank_core::{
    Workspace, WorkspaceConfig,
    export_input::{ExportFormat, ExportRequest, ExportSource},
    export_tree::Node,
    print_rules::PrintMetrics,
};
use math_bank_render::{ExportDocument, LayoutEngine};
use serde_json::{Value, json};

struct Metrics;
impl PrintMetrics for Metrics {
    fn text_width_pt(&self, t: &str, f: f64) -> Option<f64> {
        Some(
            t.chars()
                .map(|c| if c.is_ascii() { f * 0.5 } else { f })
                .sum(),
        )
    }
    fn text_height_pt(&self, _: &str, f: f64) -> Option<f64> {
        Some(f * 1.3)
    }
    fn math_size_pt(&self, _: &Node, f: f64) -> Option<(f64, f64)> {
        Some((f * 2., f * 1.5))
    }
    fn image_size_px(&self, _: &str) -> Option<(f64, f64)> {
        Some((240., 160.))
    }
}
fn png() -> Vec<u8> {
    let image = image::RgbImage::from_pixel(240, 160, image::Rgb([255, 255, 255]));
    let mut bytes = std::io::Cursor::new(vec![]);
    image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    bytes.into_inner()
}
fn planned(input: &math_bank_core::export_input::ExportInput) -> Value {
    let bytes = png();
    let spec = math_bank_render::PrintLayoutSpec::from_export_settings(&input.settings).unwrap();
    let area = spec.figure_area();
    let mut prepared = math_bank_core::print_content::prepare_print_questions_in(
        &input.questions,
        &input.settings,
        &Metrics,
        &mut |_| Ok(bytes.clone()),
        area, || false, &mut |_, _| {},
    )
    .unwrap();
    math_bank_core::print_rules::short_figure_rows::defer_auto_figure_rows_in(
        &mut prepared.questions,
        &input.questions,
        input.print_mode().inline_teacher(), area,
    )
    .unwrap();
    let mut document =
        ExportDocument::from_prepared_with_spec_and_progress(input, &prepared.questions, "parity", spec, &mut |_| Ok(bytes.clone()), &mut |_, _| {})
        .unwrap();
    LayoutEngine::default()
        .layout(
            &mut document,
            &Metrics,
            None,
            input.request.format == ExportFormat::Docx,
            &mut |_| {},
        )
        .unwrap();
    serde_json::to_value(document).unwrap()
}
fn without_identity(mut value: Value) -> Value {
    fn strip(value: &mut Value) {
        match value {
            Value::Object(map) => {
                map.remove("stable_id");
                for child in map.values_mut() {
                    strip(child);
                }
            }
            Value::Array(items) => {
                for child in items {
                    strip(child);
                }
            }
            _ => {}
        }
    }
    strip(&mut value);
    value
}

#[test]
fn equivalent_catalog_and_basket_inputs_share_print_and_classroom_layout() {
    let temp = tempfile::tempdir().unwrap();
    let workspace =
        Workspace::open(WorkspaceConfig::new(temp.path().join("independent")).unwrap()).unwrap();
    let figure = "<div class=\"figure-group\"><img src=\"/assets/test.png\"><div class=\"figure-caption\">图1</div></div>";
    let bodies=[format!("<p><span>（本题满分</span><b>5分）</b>选择正确结论.</p>{figure}"),format!("<p>（5分）填写结果_____.</p>{figure}"),
        format!("<p>{}</p>{figure}{figure}","根据条件分析图中关系，说明理由.".repeat(25)),
        "<p>求 <math><mfrac><mi>x</mi><mn>2</mn></mfrac></math> 的值.</p><table><tr><td>数量</td><td>2</td></tr></table>".into(),
        "<p><span>5.</span>（5分）本题满分5分，填写正确选项.</p>".into()];
    let mut ids = vec![];
    for (i, body) in bodies.iter().enumerate() {
        let q=workspace.question_insert(json!({"source_key":format!("arbitrary:{i}"),"number":(i+1).to_string(),
            "question_type":if i==0 || i==4{"选择题"}else if i==1{"填空题"}else{"解答题"},"body_edited":i==4,
            "catalog_path":[{"kind":"lesson","id":"assessment","title":"阶段测试"}],
            "stem_html":body,"pages":[{"id":format!("p{i}"),"html":body}],"score":5,"answer_space":if i==3{2}else{0},
            "answer_html":"<p>已核验答案.</p>","answer_reviewed":true})).unwrap();
        ids.push(q["id"].as_i64().unwrap());
    }
    let before = ids
        .iter()
        .map(|id| workspace.question_get(*id).unwrap())
        .collect::<Vec<_>>();
    for mode in ["auto", "manual"] {
        let settings =
            json!({"space_mode":mode,"answer_space":3,"default_score":5,"answer_placeholder":true});
        let items=before.iter().map(|q|json!({"question_id":q["id"],"score":q["score"],"answer_space":q["answer_space"]})).collect::<Vec<_>>();
        let basket = workspace
            .basket_create(&json!({"name":"一致性验收","items":items,"settings":settings}))
            .unwrap();
        for teacher in [false, true] {
            for format in [ExportFormat::Docx, ExportFormat::Pdf, ExportFormat::Html] {
                let request = ExportRequest {
                    source: ExportSource::Catalog {
                        question_ids: ids.clone(),
                    },
                    format: format.clone(),
                    teacher,
                    title: Some("一致性验收".into()),
                    settings: Some(settings.clone()),
                };
                let catalog = workspace.export_input(&request).unwrap();
                let mut request = request;
                request.source = ExportSource::Basket {
                    basket_id: basket["id"].as_i64().unwrap(),
                    draft: None,
                };
                let basket = workspace.export_input(&request).unwrap();
                if format == ExportFormat::Html {
                    let doc = |input| {
                        serde_json::to_value(
                            math_bank_render::classroom::ClassroomDocument::from_input(
                                input,
                                "parity",
                                "same-course",
                            )
                            .unwrap(),
                        )
                        .unwrap()
                    };
                    assert_eq!(doc(&catalog), doc(&basket));
                } else {
                    let layout = planned(&catalog);
                    let questions = layout["questions"].as_array().unwrap();
                    assert_eq!(questions[0]["section_heading"], "一、选择题（每题5分，共10分）");
                    assert!(questions[1]["section_heading"].is_null());
                    assert_eq!(questions[2]["section_heading"], "二、填空题（每题5分，共5分）");
                    for q in &questions[..3] {
                        assert!(q["score"].is_null());
                        assert!(!q["blocks"].to_string().contains("5分"));
                    }
                    assert_eq!(questions[3]["section_heading"], "三、解答题（共10分）");
                    assert!(questions[3..].iter().all(|q| q["score"].as_f64() == Some(5.)));
                    assert_eq!(layout, planned(&basket), "{mode} {teacher} {format:?}");
                    let mut renamed = catalog.clone();
                    for (i, q) in renamed.questions.iter_mut().enumerate() {
                        q["id"] = (9000 + i).into();
                        q["source_key"] = format!("renamed:{i}").into();
                        q["pages"][0]["id"] = format!("different-page-{i}").into();
                    }
                    assert_eq!(
                        without_identity(layout),
                        without_identity(planned(&renamed))
                    );
                }
            }
        }
    }
    assert_eq!(
        ids.iter()
            .map(|id| workspace.question_get(*id).unwrap())
            .collect::<Vec<_>>(),
        before
    );
}

#[test]
fn raw_solution_selects_its_layout_at_the_requested_width() {
    use math_bank_core::export_input::ExportInput;
    let html = r#"<p>根据图形说明理由.</p><p>（1）求三角形的高.</p><div class="figure-group" data-print-width-mm="49"><img src="/assets/test.png"></div>"#;
    let question = json!({"id":3,"source_key":"first","question_type":"解答题","body_edited":true,
        "pages":[{"id":"p","html":html}],"answer_space":6});
    let mut input = ExportInput { request: ExportRequest { source: ExportSource::Catalog { question_ids:vec![3] },
        format:ExportFormat::Docx,teacher:false,title:None,settings:None }, title:"几何".into(),
        filename:"几何.docx".into(),settings:json!({"space_mode":"manual"}),questions:vec![question] };
    for (width, side) in [(175, true), (143, false)] {
        input.settings["print_body_width_mm"] = width.into();
        let first = planned(&input);
        let q = &first["questions"][0];
        assert_eq!(q["answer_lines"],6);
        let serialized = q["blocks"].to_string();
        assert_eq!(serialized.contains(r#""role":"layout""#),side);
        assert!(serialized.contains(r#""width_mm":49.0"#));
        input.questions[0]["source_key"] = json!(format!("independent-{width}"));
        assert_eq!(planned(&input)["questions"][0]["blocks"], q["blocks"]);
    }
    for invalid in [json!(0),json!(211),json!("143")] {
        assert!(math_bank_render::PrintLayoutSpec::from_export_settings(&json!({"print_body_width_mm":invalid})).is_err());
    }
}
