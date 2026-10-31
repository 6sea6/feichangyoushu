use math_bank_core::{
    course_merge::compatibility_pages,
    course_validation::validate_print_layout,
    export_tree::{Node, Tree},
    print_content::prepare_print_questions,
    print_rules::PrintMetrics,
};
use serde_json::{Value, json};
struct Metrics;
impl PrintMetrics for Metrics {
    fn text_width_pt(&self, text: &str, font: f64) -> Option<f64> {
        Some(text.chars().count() as f64 * font)
    }
    fn text_height_pt(&self, _: &str, font: f64) -> Option<f64> {
        Some(font * 1.3)
    }
    fn math_size_pt(&self, _: &Node, font: f64) -> Option<(f64, f64)> {
        Some((font * 2., font * 1.3))
    }
    fn image_size_px(&self, source: &str) -> Option<(f64, f64)> {
        Some(if source.contains("main") {
            (1000., 1200.)
        } else {
            (800., 1400.)
        })
    }
}
fn fixture(mode: &str) -> Value {
    let mut layouts = json!([
        {"id":"page-first","layout":"text","html":"<p>(1)第一阶段条件.</p>","figures":[{"id":"main","src":"/assets/main.png","label":"","alt":"原主图"}]},
        {"id":"page-second","layout":"text","html":"<p>(2)第二阶段条件.</p>","figures":[{"id":"spare","src":"/assets/spare.png","label":"原图注","alt":"原备用图"}]}
    ]);
    if mode == "authored" {
        for (i, id) in ["main", "spare"].iter().enumerate() {
            layouts[i]["layout"] = "authored".into();
            layouts[i]["html"]=format!("<div class=\"qtext\"><p>({})第{}阶段条件.</p></div><div class=\"figure-group\" data-figure-id=\"{id}\"><img src=\"/assets/{id}.png\"></div>",i+1,i+1).into();
        }
    }
    let pages = compatibility_pages(layouts.as_array().unwrap()).unwrap();
    json!({"id":41,"source_key":"independent:two-stages","number":"87","question_type":"解答题","course_layout":layouts,"pages":pages,"body_edited":mode=="edited","answer_space":0,"print_layout":{"figures":[{"id":"main","role":"grid","complexity":"complex","width_mm":48},{"id":"spare","reuse_of":"main","repeat":true,"label":"备用图"}]}})
}
fn prepare(q: &Value) -> Result<String, math_bank_core::CoreError> {
    Ok(prepare_print_questions(
        &[q.clone()],
        &json!({"space_mode":"manual","answer_space":0}),
        &Metrics,
        &mut |_| panic!("No asset bytes needed for managed raster geometry"),
    )
    .map(|p| p.questions[0]["stem_html"].as_str().unwrap().to_owned())?)
}
fn groups(node: &Node) -> Vec<&Node> {
    if node.has_class("figure-group") {
        return vec![node];
    }
    node.children
        .iter()
        .filter_map(Tree::element)
        .flat_map(groups)
        .collect()
}
#[test]
fn reuse_keeps_same_size_and_stage_for_normal_authored_and_edited_prose() {
    for mode in ["normal", "authored", "edited"] {
        let q = fixture(mode);
        let before = q.clone();
        let html = prepare(&q).unwrap();
        let tree = math_bank_core::export_tree::parse(&html);
        let figures = groups(&tree);
        assert_eq!(figures.len(), 2, "{mode}: deliberate duplicate survives");
        assert_eq!(
            html.matches("src=\"/assets/main.png\"").count(),
            2,
            "{mode}"
        );
        assert!(!html.contains("/assets/spare.png"));
        let spare = figures
            .iter()
            .find(|g| g.attr("data-figure-id") == Some("spare"))
            .unwrap();
        assert!(spare.text().contains("备用图"));
        assert!(!spare.text().contains("原图注"));
        for g in figures {
            assert_eq!(g.attr("data-print-width-mm"), Some("48"));
            assert_eq!(g.attr("data-print-role"), Some("grid"));
        }
        assert!(html.find("data-figure-id=\"spare\"").unwrap() > html.find("(2)").unwrap());
        assert_eq!(q, before, "stored question is immutable");
        let mut longer = q.clone();
        longer["print_layout"]["figures"][1]["label"] = "备用图：供作图、试验和探究使用".into();
        let longer = prepare(&longer).unwrap();
        let tree = math_bank_core::export_tree::parse(&longer);
        assert!(
            groups(&tree)
                .iter()
                .all(|g| g.attr("data-print-width-mm") == Some("48"))
        );
    }
}
#[test]
fn missing_self_chained_or_conflicting_references_are_rejected_on_every_path() {
    for mode in ["normal", "authored", "edited"] {
        for invalid in 0..7 {
            let mut q = fixture(mode);
            match invalid {
                0 => q["print_layout"]["figures"][1]["reuse_of"] = "missing-other-question".into(),
                1 => q["print_layout"]["figures"][1]["reuse_of"] = "spare".into(),
                2 => {
                    q["print_layout"]["figures"][0]["reuse_of"] = "spare".into();
                    q["print_layout"]["figures"][0]["repeat"] = true.into();
                }
                3 => q["print_layout"]["figures"][1]["repeat"] = false.into(),
                4 => q["print_layout"]["figures"][1]["width_mm"] = 30.into(),
                5 => q["print_layout"]["figures"][1]["role"] = "diagram".into(),
                _ => q["print_layout"]["figures"][1]["label"] = json!({"bad":"not text"}),
            }
            assert!(
                validate_print_layout(&q["print_layout"], q["course_layout"].as_array().unwrap())
                    .is_err()
            );
            assert!(
                prepare(&q).is_err(),
                "mode {mode} must not bypass invalid rule {invalid}"
            );
        }
    }
}
#[test]
fn plain_caption_override_is_escaped_and_unrelated_pictures_are_retained() {
    let mut q = fixture("authored");
    q["print_layout"]["figures"][1] = json!({"id":"spare","label":"图2 <保留差异>"});
    let html = prepare(&q).unwrap();
    assert!(html.contains("/assets/main.png") && html.contains("/assets/spare.png"));
    assert!(html.contains("图2 &lt;保留差异&gt;"));
    q["print_layout"]["figures"][1]["label"] = "".into();
    assert!(!prepare(&q).unwrap().contains("原图注"));
}
#[test]
fn explicit_same_asset_instances_remain_when_both_captions_are_empty() {
    let mut q = fixture("edited");
    q["course_layout"][1]["figures"][0]["src"] = "/assets/main.png".into();
    q["pages"] = compatibility_pages(q["course_layout"].as_array().unwrap())
        .unwrap()
        .into();
    for (i, id) in ["main", "spare"].iter().enumerate() {
        let html = q["pages"][i]["html"].as_str().unwrap().replace(
            "class=\"figure-group\"",
            &format!("class=\"figure-group\" data-figure-id=\"{id}\""),
        );
        q["pages"][i]["html"] = html.into();
    }
    q["print_layout"]["figures"][1] = json!({"id":"spare","repeat":true,"label":""});
    let html = prepare(&q).unwrap();
    assert_eq!(html.matches("src=\"/assets/main.png\"").count(), 2);
}
