use math_bank_core::{
    course_merge::compatibility_pages,
    export_tree::{Node, Tree},
    print_content::prepare_print_questions,
    print_rules::{PrintMetrics, figure_size::{default_width, figure_size_from_source, resolve_print_size, size_figures}},
};
use serde_json::json;

struct Metrics;
impl PrintMetrics for Metrics {
    fn text_width_pt(&self, text: &str, font: f64) -> Option<f64> {
        Some(text.chars().count() as f64 * font)
    }
    fn math_size_pt(&self, _: &Node, font: f64) -> Option<(f64, f64)> {
        Some((font, font))
    }
    fn image_size_px(&self, source: &str) -> Option<(f64, f64)> {
        (!source.ends_with("unknown")).then_some((1000., 600.))
    }
}
fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6, "{a} != {b}");
}
#[test]
fn grid_defaults_scale_both_axes_and_unknown_size_fallback_once() {
    for (kind, references) in [
        ("选择题", [37.5, 42.5, 47.5]),
        ("填空题", [37.5, 42.5, 47.5]),
        ("解答题", [41.4, 46., 50.6]),
    ] {
        for (level, reference) in ["simple", "standard", "complex"].into_iter().zip(references) {
            close(default_width(kind, "grid", Some(level)).unwrap(), reference);
            for (w, h) in [(640., 480.), (80., 600.), (1600., 150.)] {
                let actual = resolve_print_size((w, h), kind, "grid", Some(level), None, None).unwrap();
                close(actual.0, reference * w / w.max(h));
                close(actual.1, reference * h / w.max(h));
            }
            let fallback = figure_size_from_source("unknown", kind, "grid", Some(level), None, None, &Metrics).unwrap();
            close(fallback.0, reference);
            assert_eq!(fallback.1, None);
        }
        close(default_width(kind, "grid", None).unwrap(), references[2]);
    }
}
#[test]
fn manual_sizes_paper_bounds_and_other_roles_keep_their_rules() {
    assert_eq!(resolve_print_size((1000., 600.), "填空题", "grid", None, Some(50.), None).unwrap(), (50., 30.));
    assert_eq!(figure_size_from_source("unknown", "填空题", "grid", None, Some(50.), None, &Metrics).unwrap(), (50., None));
    assert_eq!(resolve_print_size((1000., 600.), "填空题", "grid", None, Some(500.), None).unwrap(), (166.666667, 100.));
    assert_eq!(resolve_print_size((1000., 100.), "填空题", "grid", None, Some(500.), None).unwrap(), (175., 17.5));
    for role in ["diagram", "option"] {
        assert_eq!(resolve_print_size((1000., 600.), "填空题", role, Some("complex"), None, None).unwrap(), (38., 22.8));
    }
    assert_eq!(resolve_print_size((1600., 150.), "填空题", "flowchart", None, None, None).unwrap(), (68., 6.375));
    assert_eq!(resolve_print_size((1000., 400.), "解答题", "composite", Some("complex"), None, Some((1, 2))).unwrap(), (88., 35.2));
}
fn groups(node: &Node) -> Vec<&Node> {
    if node.has_class("figure-group") {
        vec![node]
    } else {
        node.children.iter().filter_map(Tree::element).flat_map(groups).collect()
    }
}
#[test]
fn all_body_paths_reuse_and_repeated_measurement_preserve_one_scale() {
    for prefix in ["first", "renamed"] {
        for mode in ["ordinary", "authored", "edited"] {
            let base = format!("{prefix}-base");
            let spare = format!("{prefix}-spare");
            let mut layouts = json!([{"id":"stage","layout":"text","html":"<p>根据网格图回答问题.</p>","figures":[{"id":base,"src":format!("/assets/{prefix}-main.png")},{"id":spare,"src":format!("/assets/{prefix}-old.png")}]}]);
            if mode == "authored" {
                layouts[0]["layout"] = "authored".into();
                layouts[0]["html"] = format!("<p>根据网格图回答问题.</p><div class=\"figure-group\" data-figure-id=\"{base}\"><img src=\"/assets/{prefix}-main.png\"></div><div class=\"figure-group\" data-figure-id=\"{spare}\"><img src=\"/assets/{prefix}-old.png\"></div>").into();
            }
            let q = json!({"id":if prefix=="first"{17}else{901},"number":if prefix=="first"{"12"}else{"999"},"source_key":prefix,"source_file":format!("{prefix}.pdf"),"question_type":"填空题","pages":compatibility_pages(layouts.as_array().unwrap()).unwrap(),"course_layout":layouts,"body_edited":mode=="edited","print_layout":{"figures":[{"id":base,"role":"grid","complexity":"complex"},{"id":spare,"reuse_of":base,"repeat":true,"label":"备用图"}]}});
            let original = q.clone();
            let prepared = prepare_print_questions(&[q.clone()], &json!({"space_mode":"manual","answer_space":0}), &Metrics, &mut |_| panic!()).unwrap();
            assert_eq!(q, original);
            let mut tree = math_bank_core::export_tree::parse(prepared.questions[0]["stem_html"].as_str().unwrap());
            let found = groups(&tree);
            assert_eq!(found.len(), 2, "{prefix}/{mode}");
            for figure in found {
                assert_eq!(figure.attr("data-print-width-mm"), Some("47.5"), "{prefix}/{mode}");
                assert!(figure.serialize().contains(&format!("/assets/{prefix}-main.png")));
            }
            let before = groups(&tree).iter().map(|figure| figure.attr("data-print-width-mm").map(str::to_owned)).collect::<Vec<_>>();
            size_figures(std::slice::from_mut(&mut tree), "填空题", 1, &Metrics).unwrap();
            let after = groups(&tree).iter().map(|figure| figure.attr("data-print-width-mm").map(str::to_owned)).collect::<Vec<_>>();
            assert_eq!(after, before, "second measurement must not enlarge again");
        }
    }
}
