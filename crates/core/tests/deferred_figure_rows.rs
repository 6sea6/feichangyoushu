use math_bank_core::{
    export_tree::Node,
    print_content::prepare_print_questions,
    print_rules::{PrintMetrics, short_figure_rows::defer_auto_figure_rows},
};
use serde_json::{Value, json};
struct Metrics;
impl PrintMetrics for Metrics {
    fn text_width_pt(&self, s: &str, font: f64) -> Option<f64> {
        Some(s.chars().count() as f64 * font / 2.)
    }
    fn math_size_pt(&self, _: &Node, font: f64) -> Option<(f64, f64)> {
        Some((font, font))
    }
    fn image_size_px(&self, _: &str) -> Option<(f64, f64)> {
        Some((400., 300.))
    }
}
fn source(index: usize, section: &str) -> Value {
    json!({"id":index+1,"source_key":format!("arbitrary-{index}"),"number":"999","question_type":"选择题","section":section,"body_edited":true,"pages":[{"id":format!("p-{index}"),"html":format!("<p>根据图形中的完整条件选择.</p><div class=\"options\"><div>A.甲</div><div>B.乙</div><div>C.丙</div><div>D.丁</div></div><div class=\"figure-group\"><img src=\"/assets/{index}.png\"></div>")}]} )
}
fn prepare(sources: &[Value]) -> Vec<Value> {
    prepare_print_questions(
        sources,
        &json!({"space_mode":"auto","answer_space":3}),
        &Metrics,
        &mut |_| panic!(),
    )
    .unwrap()
    .questions
}
#[test]
fn deferred_groups_retain_every_picture_and_global_caption_number() {
    let sources = vec![
        source(0, "one"),
        source(1, "one"),
        source(2, "two"),
        source(3, "two"),
    ];
    let before = sources.clone();
    let mut prepared = prepare(&sources);
    defer_auto_figure_rows(&mut prepared, &sources, false).unwrap();
    for (i, q) in prepared.iter().enumerate() {
        assert_eq!(q["_print_auto_figure_units"], 1);
        let h = q["stem_html"].as_str().unwrap();
        assert_eq!(h.matches("<img").count(), 1);
        assert!(!h.contains("shared-figure-row"));
        assert!(!h.contains("print-layout-side"), "The owner and its figure reach the solver before layout");
        assert!(!h.contains(&format!("第1题 · 第{}题", i + 1)));
    }
    assert_eq!(prepared[0]["_figure_batch_start"], true);
    assert_eq!(prepared[1]["_figure_batch_end"], true);
    assert_eq!(prepared[2]["_figure_batch_start"], true);
    assert_eq!(prepared[3]["_figure_batch_end"], true);
    assert_eq!(sources, before);
}
#[test]
fn manual_space_teacher_and_material_anchors_do_not_become_auto_candidates() {
    for mode in ["manual", "teacher", "material"] {
        let mut q = source(0, "same");
        if mode == "manual" {
            q["answer_space"] = 2.into();
        }
        if mode == "material" {
            q["pages"][0]["html"] = q["pages"][0]["html"]
                .as_str()
                .unwrap()
                .replace("figure-group", "figure-group anchored-figure")
                .into();
        }
        let sources = vec![q];
        let mut prepared = prepare(&sources);
        defer_auto_figure_rows(&mut prepared, &sources, mode == "teacher").unwrap();
        assert!(prepared[0].get("_print_auto_figure_units").is_none());
    }
}
