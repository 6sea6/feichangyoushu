//! Common diagram placement, selected only by content geometry and author hints.
use super::{PrintMetrics, answer_space::*, figure_size::*};
use crate::export_tree::{Node, Tree};
use serde_json::Value;
#[path="solution_flow.rs"] mod solution_flow;

fn classes(node: &Node, names: &[&str]) -> bool {
    names.iter().any(|name| node.has_class(name))
}
fn wrapper(class: &str, children: Vec<Tree>) -> Node {
    let mut node = Node::new("div");
    node.set_attr("class", class);
    node.children = children;
    node
}
fn prose_paragraph(node:&Node)->bool {
    fn blank(node:&Node)->bool{node.has_class("blank")||node.attr("data-math-role")==Some("blank")||node.children.iter().filter_map(Tree::element).any(blank)}
    node.tag=="p"&&(!node.text().trim().is_empty()||blank(node))
}
fn protected_figure_container(node: &Node) -> bool {
    ["table", "math"].contains(&node.tag.as_str()) || prose_paragraph(node)
        || classes(node, &["options", "graphic-options", "source-panel", "anchored-figure", "anchored-figure-panel"])
}
fn collect(node: &Node, protected: bool, figures: &mut Vec<Node>) {
    let protected = protected || protected_figure_container(node);
    if node.has_class("figure-group") {
        if !protected && !node.has_class("option-figure") && node.attr("data-print-role")!=Some("option") {
            figures.push(node.clone());
        }
        return;
    }
    for child in node.children.iter().filter_map(Tree::element) {
        collect(child, protected, figures);
    }
}
fn detach(node: &mut Node, figures: &[Node], wrappers: &[&str]) {
    // A protected occurrence may reference the very same pixels and dimensions
    // as a free figure. Use the same scope boundary for collecting and moving.
    if protected_figure_container(node) { return; }
    let mut children = vec![];
    for mut child in std::mem::take(&mut node.children) {
        if child.has_class("anchored-figure")||child.has_class("anchored-figure-panel"){children.push(child);continue;}
        if child.element().is_some_and(|node| figures.contains(node)) {
            continue;
        }
        if let Some(node) = child.element_mut() {
            detach(node, figures, wrappers);
            if classes(node, wrappers) {
                children.append(&mut node.children);
                continue;
            }
        }
        children.push(child);
    }
    node.children = children;
}
fn sizes(figures: &[Node], metrics: &impl PrintMetrics, available: f64) -> Option<Vec<(f64, f64)>> {
    figures
        .iter()
        .map(|figure| {
            image_sizes_in(figure, metrics, 38., "diagram", available)?
                .first()
                .copied()
        })
        .collect()
}

/// Group only adjacent authored insertions; never collect them across prose.
pub fn layout_anchored_figures(pages:&mut [Node],metrics:&impl PrintMetrics)->Result<(),String>{
    anchored_in(pages, metrics, super::PAGE_WIDTH_MM)
}
pub(crate) fn anchored_in(pages: &mut [Node], metrics: &impl PrintMetrics, width: f64) -> Result<(), String> {
    fn flush(pending:&mut Vec<Node>,output:&mut Vec<Tree>,metrics:&impl PrintMetrics,width:f64)->Result<(),String>{
        if pending.is_empty(){return Ok(());}
        let figures=std::mem::take(pending);
        let mut group=if let Some(sizes)=sizes(&figures,metrics,width) {
            let rows=figure_rows_mm(&sizes,width)?;
            panel(figures,&rows,width,false,None)
        } else {
            // Missing geometry must not erase a material insertion's alignment.
            // Keep one figure per line rather than guessing a shared row width.
            wrapper("print-figures",figures.into_iter().map(|figure| {
                wrapper("print-figure-line",vec![figure.into()]).into()
            }).collect())
        };
        group.set_attr("class",format!("{} anchored-figure-panel",group.attr("class").unwrap_or("")));
        for line in group.children.iter_mut().filter_map(Tree::element_mut).filter(|n|n.has_class("print-figure-line")){line.set_attr("data-print-align","left");}
        output.push(group.into());Ok(())
    }
    fn visit(node:&mut Node,metrics:&impl PrintMetrics,width:f64)->Result<(),String>{
        let mut output=vec![];let mut pending=vec![];
        for mut child in std::mem::take(&mut node.children){
            if child.has_class("anchored-figure"){pending.push(child.element().unwrap().clone());continue;}
            if !pending.is_empty()&&matches!(&child,Tree::Text(t) if t.trim().is_empty()){continue;}
            flush(&mut pending,&mut output,metrics,width)?;
            if let Some(n)=child.element_mut(){visit(n,metrics,width)?;}
            output.push(child);
        }
        flush(&mut pending,&mut output,metrics,width)?;node.children=output;Ok(())
    }
    for page in pages{visit(page,metrics,width)?;}
    Ok(())
}
fn height(rows: &[Vec<(f64, f64)>]) -> f64 {
    rows.iter()
        .map(|row| row.iter().map(|size| size.1).fold(0., f64::max))
        .sum::<f64>()
        + FIGURE_VERTICAL_GAP_MM * (rows.len().saturating_sub(1)) as f64
}
fn panel(
    mut figures: Vec<Node>,
    rows: &[Vec<(f64, f64)>],
    width: f64,
    side: bool,
    attribution: Option<usize>,
) -> Node {
    let mut lines = vec![];
    let mut offset = 0;
    if attribution.is_some() {
        for figure in &mut figures {
            figure.children.retain_mut(|child| {
                if !child.has_class("figure-caption") {
                    return true;
                }
                let label = figure_caption(&child.text(), "解答题", 0);
                if label.is_empty() {
                    return false;
                }
                child.element_mut().unwrap().children = vec![Tree::Text(label)];
                true
            });
        }
    }
    for row in rows {
        let mut line = wrapper(
            "print-figure-line",
            figures[offset..offset + row.len()]
                .iter()
                .cloned()
                .map(Tree::from)
                .collect(),
        );
        line.set_attr(
            "data-print-width-mm",
            general_six(
                row.iter().map(|size| size.0).sum::<f64>() + FIGURE_GAP_MM * (row.len() - 1) as f64,
            ),
        );
        if !side&&attribution.is_none(){
            // A solution's diagrams below its prose form a compact group at
            // the right margin. Short-question rows retain distributed slots.
            line.set_attr("data-print-align","right");
        }
        offset += row.len();
        lines.push(line.into());
    }
    if let Some(number) = attribution {
        lines.push(
            wrapper(
                "figure-caption question-figure-caption",
                vec![Tree::Text(format!("第{number}题"))],
            )
            .into(),
        );
    }
    let mut result = wrapper(
        if side {
            "print-figures question-figure-panel side-figure-panel"
        } else {
            "print-figures question-figure-panel"
        },
        lines,
    );
    result.set_attr("data-print-width-mm", general_six(width));
    result
}
fn loose(node: &mut Node, protected: bool, kind: &str) -> Result<(), String> {
    let protected = protected
        || ["table", "math"].contains(&node.tag.as_str()) || prose_paragraph(node)
        || classes(
            node,
            &["options", "graphic-options", "source-panel", "figure-group"],
        );
    for child in &mut node.children {
        if let Some(image) = child.element_mut() {
            if image.tag == "img" && !protected && !image.has_class("source-panel") {
                let width = image
                    .attr("data-print-width-mm")
                    .map(str::to_owned)
                    .unwrap_or(general_six(default_width(kind, "diagram", None)?));
                let role = image
                    .attr("data-print-role")
                    .unwrap_or("diagram")
                    .to_owned();
                let mut group = wrapper("figure-group", vec![image.clone().into()]);
                group.set_attr("data-print-width-mm", width);
                group.set_attr("data-print-role", role);
                *image = group;
            } else {
                loose(image, protected, kind)?;
            }
        }
    }
    Ok(())
}
struct Candidate {
    height: f64,
    width: f64,
    options: bool,
    rows: Vec<Vec<(f64, f64)>>,
    waste: f64,
}
fn rounded(value: f64) -> f64 {
    (value * 1e6).round() / 1e6
}

pub fn layout_question_figures(
    pages: &mut [Node],
    question: &Value,
    number: usize,
    metrics: &impl PrintMetrics,
) -> Result<(), String> {
    question_in(pages, question, number, metrics, super::FigureArea::default())
}
fn set_gap(node: &mut Node, area: super::FigureArea) {
    if area.side_gap_mm != FIGURE_TEXT_GAP_MM {
        node.set_attr("data-print-side-gap-mm", general_six(area.side_gap_mm));
    }
}
pub(crate) fn question_in(pages: &mut [Node], question: &Value, number: usize, metrics: &impl PrintMetrics, area: super::FigureArea) -> Result<(), String> {
    let kind = crate::export_input::question_type(question);
    if ["解答题","综合题"].contains(&kind.as_str()) { return Ok(()); }
    let plan = &question["print_layout"];
    let flow = plan["figure_flow"].as_str().unwrap_or("auto");
    let layout = plan["layout"].as_str().unwrap_or("auto");
    for source in pages {
        let mut tree = source.clone();
        loose(&mut tree, false, &kind)?;
        let mut figures = vec![];
        collect(&tree, false, &mut figures);
        if figures.len() < 2 {
            continue;
        }
        let Some(sizes) = sizes(&figures, metrics, area.width_mm) else {
            continue;
        };
        let units=figures.iter().map(figure_horizontal_units).collect::<Vec<_>>();
        let Ok(full_rows) = spread_figure_rows_mm(&sizes,&units, area.width_mm) else {
            continue;
        };
        detach(
            &mut tree,
            &figures,
            &[
                "print-figures",
                "print-layout-right",
                "print-layout-side",
                "print-text",
            ],
        );
        let full_text = text_height_mm(&tree, area.width_mm, metrics);
        let options = tree
            .children
            .iter()
            .find(|node| node.has_class("options"))
            .cloned();
        let limit = area.width_mm - area.min_side_prose_mm - area.side_gap_mm;
        let widest = sizes.iter().map(|size| size.0).fold(0., f64::max);
        let mut widths = vec![];
        for start in 0..sizes.len() {
            for end in start + 1..=(start + 4).min(sizes.len()) {
                widths.push(
                    sizes[start..end].iter().map(|size| size.0).sum::<f64>()
                        + FIGURE_GAP_MM * (end - start - 1) as f64,
                );
            }
        }
        widths.sort_by(f64::total_cmp);
        widths.dedup();
        let mut candidates = vec![];
        if flow != "row" && !["bottom", "text"].contains(&layout) {
            for width in widths
                .into_iter()
                .filter(|width| *width >= widest && *width <= limit)
            {
                let rows = figure_rows_mm(&sizes, width)?;
                for option_mode in [false, true] {
                    if option_mode && options.is_none()
                        || flow == "question-right" && option_mode
                        || flow == "options-right" && !option_mode
                    {
                        continue;
                    }
                    let body = if option_mode {
                        options.as_ref().unwrap().element().unwrap()
                    } else {
                        &tree
                    };
                    let prose = text_height_mm(body, area.width_mm - width - area.side_gap_mm, metrics);
                    let lead = if option_mode {
                        text_height_mm(
                            &Node {
                                tag: "root".into(),
                                attrs: vec![],
                                children: tree
                                    .children
                                    .iter()
                                    .filter(|node| Some(*node) != options.as_ref())
                                    .cloned()
                                    .collect(),
                            },
                            area.width_mm,
                            metrics,
                        )
                    } else {
                        Some(0.)
                    };
                    if let (Some(prose), Some(lead)) = (prose, lead) {
                        let image_height = height(&rows);
                        let waste = prose.max(image_height) * (area.width_mm - area.side_gap_mm)
                            - prose * (area.width_mm - width - area.side_gap_mm)
                            - image_height * width;
                        candidates.push(Candidate {
                            height: lead + prose.max(image_height),
                            width,
                            options: option_mode,
                            rows: rows.clone(),
                            waste,
                        });
                    }
                }
            }
        }
        if ["解答题", "综合题"].contains(&kind.as_str()) && flow == "auto" && layout == "auto"
        {
            candidates.retain(|candidate| candidate.rows.len() == full_rows.len());
        }
        candidates.sort_by(|a, b| {
            rounded(a.height)
                .total_cmp(&rounded(b.height))
                .then_with(|| rounded(a.waste).total_cmp(&rounded(b.waste)))
                .then_with(|| a.rows.len().cmp(&b.rows.len()))
                .then_with(|| a.width.total_cmp(&b.width))
                .then_with(|| a.options.cmp(&b.options))
        });
        let best = candidates.first();
        let side = best.is_some_and(|candidate| {
            ["question-right", "options-right"].contains(&flow)
                || layout == "right"
                || full_text.is_some_and(|text| {
                    candidate.height <= text + height(&full_rows) + FIGURE_VERTICAL_GAP_MM
                })
        });
        let (rows, width) = if side {
            (&best.unwrap().rows, best.unwrap().width)
        } else {
            (&full_rows, area.width_mm)
        };
        // Strip only generated attribution; source labels stay with their figure.
        for figure in &mut figures {
            figure.children.retain_mut(|child| {
                if !child.has_class("figure-caption") {
                    return true;
                }
                let label = figure_caption(&child.text(), "解答题", 0);
                if label.is_empty() {
                    return false;
                }
                child.element_mut().unwrap().children = vec![Tree::Text(label)];
                true
            });
        }
        let panel = panel(
            figures,
            rows,
            width,
            side,
            if ["选择题", "填空题"].contains(&kind.as_str()) {
                Some(number)
            } else {
                None
            },
        );
        if side {
            let option_mode = best.unwrap().options;
            let body = if option_mode {
                vec![options.clone().unwrap()]
            } else {
                std::mem::take(&mut tree.children)
            };
            let mut side = wrapper(
                "print-layout-side",
                vec![wrapper("print-text", body).into(), panel.into()],
            );
            set_gap(&mut side, area);
            side.set_attr(
                "data-print-side",
                if option_mode { "options" } else { "question" },
            );
            if option_mode {
                for child in &mut tree.children {
                    if Some(&*child) == options.as_ref() {
                        *child = side.clone().into();
                    }
                }
            } else {
                tree.children = vec![side.into()];
            }
        } else {
            tree.children.push(panel.into());
        }
        *source = tree;
    }
    Ok(())
}

/// Arrange a single answer on its own export copy. Zero suppresses generated
/// question captions and numbering in prose measurements.
pub fn layout_answer(root: &mut Node, metrics: &impl PrintMetrics, area: super::FigureArea) -> Result<(), String> {
    let pages = std::slice::from_mut(root);
    let kind = "解答题";
    super::figure_size::prepare_auto_sizes(pages, kind, metrics)?;
    super::figure_size::size_figures_in(pages, kind, 0, metrics, area.width_mm)?;
    anchored_in(pages, metrics, area.width_mm)?;
    super::table_layout::prepare_in(&mut pages[0], metrics, area.width_mm);
    solution_in(pages, &serde_json::json!({"question_type": kind}), 0, metrics, area)?;
    normalize_side_panels_in(pages, area);
    Ok(())
}

pub fn layout_solution_text_priority(pages:&mut [Node],question:&Value,number:usize,metrics:&impl PrintMetrics)->Result<(),String>{
    solution_in(pages, question, number, metrics, super::FigureArea::default())
}
pub(crate) fn solution_in(pages: &mut [Node], question: &Value, number: usize, metrics: &impl PrintMetrics, area: super::FigureArea) -> Result<(), String> {
    if !["解答题","综合题"].contains(&crate::export_input::question_type(question).as_str()){return Ok(());}
    for page in pages { solution_flow::arrange(page,question,number,metrics,area)?; }
    Ok(())
}

pub fn normalize_side_panels(pages: &mut [Node]) {
    normalize_side_panels_in(pages, super::FigureArea::default())
}
pub(crate) fn normalize_side_panels_in(pages: &mut [Node], area: super::FigureArea) {
    fn visit(node: &mut Node, area: super::FigureArea) {
        if classes(node, &["print-layout-right", "print-layout-side"]) {
            let figures = node
                .children
                .iter()
                .filter_map(Tree::element)
                .filter(|node| node.has_class("figure-group"))
                .cloned()
                .collect::<Vec<_>>();
            if figures.len() >= 2 {
                let width = side_panel_width_in(
                    &figures
                        .iter()
                        .map(|figure| {
                            figure
                                .attr("data-print-width-mm")
                                .and_then(|width| width.parse().ok())
                                .unwrap_or(38.)
                        })
                        .collect::<Vec<_>>(), area,
                );
                let mut panel = wrapper(
                    "print-figures side-figure-panel",
                    figures.iter().cloned().map(Tree::from).collect(),
                );
                panel.set_attr("data-print-width-mm", general_six(width));
                let first = node
                    .children
                    .iter()
                    .position(|child| child.has_class("figure-group"))
                    .unwrap();
                node.children
                    .retain(|child| !child.has_class("figure-group"));
                node.children.insert(first, panel.into());
            }
        }
        for child in node.children.iter_mut().filter_map(Tree::element_mut) {
            visit(child, area);
        }
    }
    for page in pages {
        visit(page, area);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn protected_option_graphics_do_not_disable_independent_diagram_rows(){
        use crate::export_tree::{Tree,Node};
        for paragraph_image in [false,true] {for suffix in ["first-identity","renamed-identity"] {
            let protected="<div class=\"options graphic-options\"><div class=\"figure-group option-figure\" data-print-role=\"option\"><img src=\"/assets/square\"><span>A</span></div></div>";
            let figures=(0..4).map(|i|if paragraph_image {format!("<p><img src=\"/assets/wide\" data-figure-id=\"{suffix}-{i}\" data-print-width-mm=\"40\"></p>")}else{format!("<div class=\"figure-group\" data-figure-id=\"{suffix}-{i}\" data-print-width-mm=\"40\"><img src=\"/assets/wide\"></div>")}).collect::<String>();
            let inline="<p>句内图<img src=\"/assets/tall\">保持位置.</p>";
            let mut pages=vec![crate::export_tree::parse(&format!("<p>完整条件与原始小问.</p>{inline}{protected}{figures}"))];
            let source=pages[0].text();let q=serde_json::json!({"source_key":suffix,"question_type":"解答题"});
            super::layout_question_figures(&mut pages,&q,2,&super::super::answer_space::tests::Metrics).unwrap();
            super::layout_solution_text_priority(&mut pages,&q,2,&super::super::answer_space::tests::Metrics).unwrap();
            fn find<'a>(n:&'a Node,class:&str)->Option<&'a Node>{if n.has_class(class){Some(n)}else{n.children.iter().filter_map(Tree::element).find_map(|child|find(child,class))}}
            let row=find(&pages[0],"print-figure-line").unwrap();assert_eq!(row.children.iter().filter_map(Tree::element).filter(|n|n.has_class("figure-group")).count(),4);
            assert!(find(&pages[0],"option-figure").is_some());assert_eq!(pages[0].text(),source);assert!(pages[0].serialize().contains(inline));
        }}
    }
    #[test]
    fn numbered_diagrams_share_one_row_across_legacy_classroom_option_styling(){
        for prefix in ["original","unrelated-identity"]{
            let figures=(1..=4).map(|i|format!("<div class=\"figure-group {}\" data-figure-id=\"{prefix}-{i}\" data-print-width-mm=\"40\"><img src=\"/assets/wide\"><div class=\"figure-caption\">图{i}</div></div>",if i<=2{"option-figure"}else{""})).collect::<Vec<_>>();
            let raw=format!("<p>完整条件，如图1、图2.</p>{}{}<p>（1）条件.（2）条件.</p>{}{}",figures[0],figures[1],figures[2],figures[3]);
            let normalized=crate::print_content::normalize_print_html(&raw,None).unwrap();let mut pages=vec![crate::export_tree::parse(&normalized)];
            super::layout_solution_text_priority(&mut pages,&serde_json::json!({"question_type":"解答题"}),123,&super::super::answer_space::tests::Metrics).unwrap();
            fn rows(n:&crate::export_tree::Node,out:&mut Vec<usize>){if n.has_class("print-figure-line"){out.push(n.children.iter().filter(|c|c.has_class("figure-group")).count());}for c in n.children.iter().filter_map(crate::export_tree::Tree::element){rows(c,out);}}
            let mut actual=vec![];rows(&pages[0],&mut actual);assert_eq!(actual,vec![4]);assert_eq!(pages[0].serialize().matches("<img").count(),4);
        }
    }
    #[test]
    fn shared_figure_flow_matches_fixed_legacy_geometry() {
        fn canonical(node: &mut crate::export_tree::Node) {
            if let Some(width) = node
                .attr("data-print-width-mm")
                .and_then(|width| width.parse::<f64>().ok())
            {
                node.set_attr("data-print-width-mm", super::general_six(width));
            }
            for child in node
                .children
                .iter_mut()
                .filter_map(crate::export_tree::Tree::element_mut)
            {
                canonical(child);
            }
        }
        let data: serde_json::Value =
            serde_json::from_str(include_str!("fixtures/legacy_rules.json")).unwrap();
        for case in data["figure_flow"].as_array().unwrap() {
            let mut pages = vec![crate::export_tree::parse(case["source"].as_str().unwrap())];
            super::layout_question_figures(
                &mut pages,
                &case["question"],
                7,
                &super::super::answer_space::tests::Metrics,
            )
            .unwrap();
            super::layout_solution_text_priority(
                &mut pages,
                &case["question"],
                7,
                &super::super::answer_space::tests::Metrics,
            )
            .unwrap();
            let mut expected = crate::export_tree::parse(case["expected"].as_str().unwrap());
            canonical(&mut pages[0]);
            canonical(&mut expected);
            assert_eq!(pages[0], expected, "{case}");
        }
    }
}
