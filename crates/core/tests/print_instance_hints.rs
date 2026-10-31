use math_bank_core::{
    course_merge::compatibility_pages,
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
    fn math_size_pt(&self, _: &Node, font: f64) -> Option<(f64, f64)> {
        Some((font, font))
    }
    fn image_size_px(&self, _: &str) -> Option<(f64, f64)> {
        Some((1000., 400.))
    }
}
fn groups(node: &Node) -> Vec<&Node> {
    if node.has_class("figure-group") {
        vec![node]
    } else {
        node.children
            .iter()
            .filter_map(Tree::element)
            .flat_map(groups)
            .collect()
    }
}
fn fixture(mode: &str) -> Value {
    let mut layout = json!([
        {"id":"first","layout":"text","html":"<p>第一阶段条件.</p>","figures":[{"id":"first-image","src":"/assets/combined.png"}]},
        {"id":"second","layout":"text","html":"<p>(1)根据两幅统计图求解.</p>","figures":[{"id":"second-image","src":"/assets/combined.png"}]}
    ]);
    if mode == "authored" {
        for (index, id) in ["first-image", "second-image"].iter().enumerate() {
            layout[index]["layout"] = "authored".into();
            layout[index]["html"]=format!("<p>阶段条件.</p><div class=\"figure-group\" data-figure-id=\"{id}\"><img src=\"/assets/combined.png\"></div>").into();
        }
    }
    let mut pages = compatibility_pages(layout.as_array().unwrap()).unwrap();
    if mode.starts_with("legacy") {
        for page in pages.as_array_mut().unwrap() {
            let mut tree = math_bank_core::export_tree::parse(page["html"].as_str().unwrap());
            fn strip(n: &mut Node) {
                n.attrs.retain(|(k, _)| k != "data-figure-id");
                for c in n.children.iter_mut().filter_map(Tree::element_mut) {
                    strip(c)
                }
            }
            strip(&mut tree);
            page["html"] = tree.serialize().into();
        }
    }
    json!({"id":17,"source_key":"independent:combined","question_type":"解答题","number":"61","body_edited":mode=="legacy-edited","pages":pages,"course_layout":layout,"print_layout":{"figures":[{"id":"first-image","role":"composite","complexity":"complex","panel_grid":{"rows":1,"columns":2}},{"id":"second-image","role":"composite","complexity":"complex","panel_grid":{"rows":1,"columns":2}}]}})
}
fn prepare(q: &Value) -> Result<String, math_bank_core::CoreError> {
    Ok(prepare_print_questions(
        &[q.clone()],
        &json!({"space_mode":"manual","answer_space":0}),
        &Metrics,
        &mut |_| panic!(),
    )
    .map(|p| p.questions[0]["stem_html"].as_str().unwrap().to_owned())?)
}
#[test]
fn repeated_source_retains_two_panel_geometry_in_all_body_paths() {
    for mode in ["ordinary", "authored", "legacy", "legacy-edited"] {
        let q = fixture(mode);
        let before = q.clone();
        let html = prepare(&q).unwrap();
        let root = math_bank_core::export_tree::parse(&html);
        let figures = groups(&root);
        assert!(!figures.is_empty());
        for group in figures {
            assert_eq!(
                group.attr("data-print-role"),
                Some("composite"),
                "{mode}: {html}"
            );
            assert_eq!(group.attr("data-print-panel-columns"), Some("2"));
            assert_eq!(
                group.attr("data-print-width-mm"),
                Some("88"),
                "{mode}: {html}"
            );
        }
        assert_eq!(q, before);
        let mut renamed = q.clone();
        renamed["id"] = 901.into();
        renamed["number"] = "999".into();
        renamed["source_key"] = "unrelated:renamed".into();
        renamed["source_file"] = "different.pdf".into();
        fn rename(value: &mut Value) {
            match value {
                Value::String(s) => {
                    *s = s
                        .replace("first-image", "replacement-A")
                        .replace("second-image", "replacement-B")
                        .replace("combined.png", "different-file.png");
                }
                Value::Array(a) => {
                    for v in a {
                        rename(v);
                    }
                }
                Value::Object(o) => {
                    for v in o.values_mut() {
                        rename(v);
                    }
                }
                _ => {}
            }
        }
        rename(&mut renamed);
        let renamed_html = prepare(&renamed).unwrap();
        let renamed_tree = math_bank_core::export_tree::parse(&renamed_html);
        assert!(
            groups(&renamed_tree)
                .iter()
                .all(|g| g.attr("data-print-width-mm") == Some("88")),
            "identity-independent: {mode}"
        );
    }
}
#[test]
fn compatibility_markup_keeps_instance_ids_and_legacy_conflicts_are_not_guessed() {
    let q = fixture("ordinary");
    let html = q["pages"].to_string();
    assert!(html.contains("data-figure-id"));
    assert!(html.contains("first-image"));
    assert!(html.contains("second-image"));
    let mut q = fixture("legacy-edited");
    q["pages"][0]["id"] = "unknown-page".into();
    q["print_layout"]["figures"][1]["width_mm"] = 66.into();
    assert!(
        prepare(&q).is_err(),
        "ambiguous conflicting geometry must not silently become a single diagram"
    );
}
