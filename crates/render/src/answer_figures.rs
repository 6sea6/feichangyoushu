//! Presentation of free and anchored figures within one teacher answer.
use crate::{PngBytes, Result};
use base64::Engine;
use math_bank_core::{
    export_tree::{Node, Tree},
    print_rules::{FigureArea, PrintMetrics, figure_flow},
};
use std::collections::HashMap;

pub(crate) const PRINT_ATTRS: [&str; 5] = [
    "data-print-role",
    "data-print-complexity",
    "data-print-width-mm",
    "data-print-panel-rows",
    "data-print-panel-columns",
];

pub(crate) fn as_image(node: &Node) -> Result<Node> {
    let svg = crate::svg::inline_drawing(node)?;
    let data = base64::engine::general_purpose::STANDARD.encode(svg.serialize());
    let mut img = Node::new("img");
    img.set_attr("src", format!("data:image/svg+xml;base64,{data}"));
    if let Some(id) = node.attr("data-figure-id") {
        img.set_attr("data-figure-id", id);
    }
    if node.has_class("anchored-figure") {
        img.set_attr("class", "anchored-figure");
    }
    img.set_attr("alt", node.attr("aria-label").unwrap_or("示意图"));
    for key in PRINT_ATTRS {
        if let Some(value) = node.attr(key) {
            img.set_attr(key, value);
        }
    }
    Ok(img)
}

struct AnswerMetrics<'a> {
    fonts: Option<&'a dyn PrintMetrics>,
    images: HashMap<String, (f64, f64)>,
}
impl PrintMetrics for AnswerMetrics<'_> {
    fn text_width_pt(&self, text: &str, pt: f64) -> Option<f64> {
        self.fonts?.text_width_pt(text, pt)
    }
    fn styled_text_width_pt(&self, text: &str, pt: f64, bold: bool, italic: bool) -> Option<f64> {
        self.fonts?.styled_text_width_pt(text, pt, bold, italic)
    }
    fn math_size_pt(&self, node: &Node, pt: f64) -> Option<(f64, f64)> {
        self.fonts?.math_size_pt(node, pt)
    }
    fn image_size_px(&self, source: &str) -> Option<(f64, f64)> {
        self.images.get(source).copied()
    }
}

/// Detect a pure filled-glyph / symbol SVG (1..=4 non-stroked contours, no `<line>`,
/// `<polyline>`, or `<text>`), such as mirrored numeral/letter answers in short fill-in questions.
fn is_simple_glyph_svg(svg: &Node) -> bool {
    let mut contours = 0usize;
    let mut valid = true;
    fn walk(n: &Node, contours: &mut usize, valid: &mut bool) {
        if !*valid {
            return;
        }
        match n.tag.as_str() {
            "line" | "polyline" | "text" | "tspan" => {
                *valid = false;
                return;
            }
            "path" | "rect" | "circle" | "ellipse" | "polygon" => {
                // Any visible stroke marks geometric linework / grid / axes rather than a glyph.
                if let Some(stroke) = n.attr("stroke") {
                    let s = stroke.trim();
                    if !s.is_empty() && !s.eq_ignore_ascii_case("none") {
                        *valid = false;
                        return;
                    }
                }
                if n.attr("stroke-dasharray").is_some() {
                    *valid = false;
                    return;
                }
                if let Some(fill) = n.attr("fill") {
                    if fill.trim().eq_ignore_ascii_case("none") {
                        *valid = false;
                        return;
                    }
                }
                *contours += 1;
            }
            _ => {}
        }
        for c in n.children.iter().filter_map(Tree::element) {
            walk(c, contours, valid);
        }
    }
    walk(svg, &mut contours, &mut valid);
    valid && (1..=4).contains(&contours)
}

pub(crate) fn prepare(
    root: &mut Node,
    kind: &str,
    area: FigureArea,
    fonts: Option<&dyn PrintMetrics>,
    assets: &mut dyn FnMut(&str) -> Result<PngBytes>,
) -> Result<()> {
    let short_answer = matches!(kind, "填空题" | "选择题");
    fn count_drawings(n: &Node) -> usize {
        if matches!(n.tag.as_str(), "svg" | "img") {
            return 1;
        }
        n.children.iter().filter_map(Tree::element).map(count_drawings).sum()
    }
    let single_drawing = count_drawings(root) == 1;
    fn visit(
        node: &mut Node,
        inside_group: bool,
        allow_simple_glyph: bool,
        metrics: &mut AnswerMetrics<'_>,
        assets: &mut dyn FnMut(&str) -> Result<PngBytes>,
    ) -> Result<()> {
        let mut simple_glyph = false;
        if node.tag == "svg" {
            let role = node.attr("data-print-role").unwrap_or("diagram");
            let has_explicit_width = node.attr("data-print-width-mm").is_some();
            let has_panels = node.attr("data-print-panel-rows").is_some()
                || node.attr("data-print-panel-columns").is_some();
            if allow_simple_glyph
                && role == "diagram"
                && !has_explicit_width
                && !has_panels
                && !node.has_class("anchored-figure")
                && is_simple_glyph_svg(node)
            {
                simple_glyph = true;
            }
            *node = as_image(node)?;
            if simple_glyph {
                node.set_attr("data-print-simple-glyph", "true");
            }
        }
        if node.tag == "img" {
            if let Some(src) = node.attr("src") {
                if !metrics.images.contains_key(src) {
                    let size = match metrics.fonts.and_then(|m| m.image_size_px(src)) {
                        Some(size) => size,
                        None => {
                            let png = assets(src)?;
                            let (w, h) = image::ImageReader::with_format(
                                std::io::Cursor::new(&png),
                                image::ImageFormat::Png,
                            )
                            .into_dimensions()?;
                            (f64::from(w), f64::from(h))
                        }
                    };
                    metrics.images.insert(src.to_owned(), size);
                }
                if !inside_group {
                    let mut group = Node::new("div");
                    group.set_attr(
                        "class",
                        if node.has_class("anchored-figure") {
                            "figure-group anchored-figure"
                        } else {
                            "figure-group"
                        },
                    );
                    if let Some(id) = node.attr("data-figure-id") {
                        group.set_attr("data-figure-id", id);
                    }
                    if node.attr("data-print-simple-glyph") == Some("true") {
                        group.set_attr("data-print-simple-glyph", "true");
                    }
                    for key in PRINT_ATTRS {
                        if let Some(v) = node.attr(key) {
                            group.set_attr(key, v);
                        }
                    }
                    let image = std::mem::replace(node, group);
                    node.children.push(image.into());
                }
            }
            return Ok(());
        }
        let grouped = inside_group || node.has_class("figure-group");
        for child in node.children.iter_mut().filter_map(Tree::element_mut) {
            visit(child, grouped, allow_simple_glyph, metrics, assets)?;
        }
        Ok(())
    }
    let mut metrics = AnswerMetrics {
        fonts,
        images: HashMap::new(),
    };
    visit(root, false, short_answer && single_drawing, &mut metrics, assets)?;
    let anchors = math_bank_core::figure_anchors::references(root)
        .map_err(|e| crate::RenderError::Invalid(e.to_string()))?;
    if !anchors.is_empty() {
        fn take(node: &mut Node, ids: &[String], found: &mut Vec<Node>) {
            if node.tag == "table" || node.has_class("anchored-figure") {
                return;
            }
            let mut rest = Vec::new();
            for item in std::mem::take(&mut node.children) {
                match item {
                    Tree::Element(n)
                        if n.has_class("figure-group")
                            && n.attr("data-figure-id")
                                .is_some_and(|id| ids.iter().any(|s| s == id)) =>
                    {
                        found.push(n)
                    }
                    Tree::Element(mut n) => {
                        take(&mut n, ids, found);
                        rest.push(n.into());
                    }
                    other => rest.push(other),
                }
            }
            node.children = rest;
        }
        let mut placed = vec![];
        take(root, &anchors, &mut placed);
        math_bank_core::figure_anchors::resolve(root, &mut placed)
            .map_err(|e| crate::RenderError::Invalid(e.to_string()))?;
        if !placed.is_empty() {
            return Err(crate::RenderError::Invalid(
                "答案插图标记对应多个图元".into(),
            ));
        }
    }
    if metrics.images.is_empty() {
        return Ok(());
    }
    // The solution container only supplies screen styling. Its direct
    // step paragraphs must be visible to the shared split-point detector.
    let mut body = Vec::new();
    for mut item in std::mem::take(&mut root.children) {
        if let Some(node) = item
            .element_mut()
            .filter(|n| n.has_class("answer-solution"))
        {
            body.append(&mut node.children);
        } else {
            body.push(item);
        }
    }
    root.children = body;
    figure_flow::layout_answer(root, &metrics, area).map_err(crate::RenderError::Invalid)
}

#[cfg(test)]
mod tests {
    use super::*;
    use math_bank_core::export_tree::parse;

    struct Metrics;
    impl PrintMetrics for Metrics {
        fn text_width_pt(&self, s: &str, pt: f64) -> Option<f64> {
            Some(s.chars().count() as f64 * pt)
        }
        fn math_size_pt(&self, _: &Node, pt: f64) -> Option<(f64, f64)> {
            Some((pt, pt))
        }
        fn image_size_px(&self, _: &str) -> Option<(f64, f64)> {
            Some((200., 150.))
        }
    }
    fn nodes<'a>(n: &'a Node, class: &str, out: &mut Vec<&'a Node>) {
        if n.has_class(class) {
            out.push(n);
        }
        for child in n.children.iter().filter_map(Tree::element) {
            nodes(child, class, out);
        }
    }
    #[test]
    fn panel_grid_and_manual_width_reach_the_same_resolver_on_either_image_type() {
        for graphic in ["<svg viewBox='0 0 200 150'></svg>", "<img src='/assets/panel.png'>"] {
            for (attr, expected) in [("", 80.), ("data-print-width-mm='32'", 32.)] {
                let original = format!("<div class='figure-group' data-print-role='composite' data-print-complexity='standard' data-print-panel-rows='2' data-print-panel-columns='2' {attr}>{graphic}</div>");
                let source = parse(&original);
                let mut copy = source.clone();
                prepare(&mut copy, "解答题", FigureArea::default(), Some(&Metrics), &mut |_| panic!("measured")).unwrap();
                let mut groups = vec![];
                nodes(&copy, "figure-group", &mut groups);
                let width: f64 = groups[0].attr("data-print-width-mm").unwrap().parse().unwrap();
                assert!((width-expected).abs() < 0.001);
                assert_eq!(source, parse(&original));
            }
        }
    }

    #[test]
    fn equivalent_drawings_keep_proportions_and_free_groups_stay_local() {
        for prefix in ["first", "renamed"] {
            for count in [1, 2, 4] {
                let mut html = format!(
                    "<p>{}</p>",
                    "根据两组边的数量关系，比较所求长度。".repeat(4)
                );
                for i in 0..count {
                    if i % 2 == 0 {
                        html.push_str("<svg viewBox='0 0 200 150' data-print-role='grid' data-print-complexity='simple'><path d='M0 0L200 100'/></svg>");
                    } else {
                        html.push_str(&format!("<img src='/assets/{prefix}-{i}.png' data-print-role='grid' data-print-complexity='simple'>"));
                    }
                }
                let mut root = parse(&html);
                prepare(
                    &mut root,
                    "解答题",
                    FigureArea::default(),
                    Some(&Metrics),
                    &mut |_| panic!("measured"),
                )
                .unwrap();
                let mut groups = vec![];
                nodes(&root, "figure-group", &mut groups);
                assert_eq!(groups.len(), count, "free figures: {count}");
                assert!(
                    groups
                        .iter()
                        .all(|g| g.attr("data-print-width-mm") == Some("41.4"))
                );
                let mut rows = vec![];
                nodes(&root, "print-figure-line", &mut rows);
                assert_eq!(rows.len(), if count == 4 { 2 } else { 1 }, "row partition: {count}");
                assert!(root.serialize().contains("print-layout-right") == (count == 1));
            }
            let mut root = parse(&format!(
                "<table><tr><td><img src='/assets/{prefix}.png' data-print-width-mm='21'></td></tr></table><p>后续说明。</p>"
            ));
            prepare(
                &mut root,
                "解答题",
                FigureArea::default(),
                Some(&Metrics),
                &mut |_| panic!("measured"),
            )
            .unwrap();
            let html = root.serialize();
            assert!(html.find("<img").unwrap() < html.find("</td>").unwrap());
            assert!(!html.contains("print-layout-right"));
            assert!(html.contains("data-print-width-mm=\"21\""));
            let mut anchored = parse(&format!(
                "<p>开头</p><div class='figure-anchor' data-figure-id='a'></div><p>后文</p><img data-figure-id='a' src='/assets/{prefix}.png'>"
            ));
            prepare(
                &mut anchored,
                "解答题",
                FigureArea::default(),
                Some(&Metrics),
                &mut |_| panic!("measured"),
            )
            .unwrap();
            let html = anchored.serialize();
            assert!(
                html.contains("data-print-align=\"left\"")
                    && html.find("<img").unwrap() < html.find("后文").unwrap()
            );
            let image = format!("<img src='/assets/{prefix}.png'>");
            let mut repeated = parse(&format!(
                "<table><tr><td>{image}</td></tr></table><p>同图对照。</p>{image}"
            ));
            prepare(
                &mut repeated,
                "解答题",
                FigureArea::default(),
                Some(&Metrics),
                &mut |_| panic!("measured"),
            )
            .unwrap();
            let html = repeated.serialize();
            assert_eq!(html.matches("<img").count(), 2, "free and table copies: {html}");
            assert!(html.find("<img").unwrap() < html.find("</td>").unwrap());
        }
    }
}
