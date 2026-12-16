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
        || classes(node, &["options", "graphic-options", "source-panel", "anchored-figure", "anchored-figure-panel", "print-on-figure-answer"])
}
fn is_on_figure_group(node: &Node) -> bool {
    node.attr("data-print-usage") == Some("on_figure")
        || node
            .children
            .iter()
            .filter_map(Tree::element)
            .any(|child| child.tag == "img" && child.attr("data-print-usage") == Some("on_figure"))
}
fn collect(node: &Node, protected: bool, figures: &mut Vec<Node>) {
    let protected = protected || protected_figure_container(node);
    if node.has_class("figure-group") {
        if !protected
            && !node.has_class("option-figure")
            && node.attr("data-print-role") != Some("option")
        {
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
        if child.has_class("anchored-figure")
            || child.has_class("anchored-figure-panel")
            || child.has_class("print-on-figure-answer")
        {
            children.push(child);
            continue;
        }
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

/// Wrap drawing-on-figure base diagrams (`usage="on_figure"`) into centered
/// answer-area blocks with drawing/arc clearance so they stay out of narrow
/// side columns and shared short-question figure rows.
pub(crate) fn on_figure_in(
    pages: &mut [Node],
    metrics: &impl PrintMetrics,
    area: super::FigureArea,
) -> Result<(), String> {
    fn first_img(node: &Node) -> Option<&Node> {
        if node.tag == "img" {
            Some(node)
        } else {
            node.children.iter().filter_map(Tree::element).find_map(first_img)
        }
    }
    fn visit(
        node: &mut Node,
        protected: bool,
        metrics: &impl PrintMetrics,
        area: super::FigureArea,
    ) -> Result<(), String> {
        let protected = protected || protected_figure_container(node);
        let mut out = Vec::with_capacity(node.children.len());
        for mut child in std::mem::take(&mut node.children) {
            if !protected
                && let Some(group) = child.element()
                && group.has_class("figure-group")
                && !group.has_class("option-figure")
                && group.attr("data-print-role") != Some("option")
                && is_on_figure_group(group)
            {
                let img = first_img(group);
                let aspect = img
                    .and_then(|i| metrics.image_size_px(i.attr("src").unwrap_or("")))
                    .filter(|(w, h)| *w > 0. && *h > 0.)
                    .map(|(w, h)| w / h)
                    .unwrap_or(1.0);
                let wide_strip = aspect >= 3.5;
                let mode = group
                    .attr("data-print-answer-mode")
                    .or_else(|| img.and_then(|i| i.attr("data-print-answer-mode")))
                    .unwrap_or("draw_and_write")
                    .to_owned();
                let width_mm = group
                    .attr("data-print-width-mm")
                    .and_then(|s| s.parse::<f64>().ok())
                    .unwrap_or(if wide_strip { 104.0 } else if mode == "draw_only" { 60.0 } else { 56.0 })
                    .min(area.width_mm);
                // Always place on_figure diagrams inside the blank answering area below
                // full-width prose (never squeezed beside the stem). Pure draw-only
                // diagrams and ultra-wide strips center in the answering area; multi-part
                // draw-and-write diagrams right-align inside the answering area so the
                // left side remains open for written subquestions.
                let centered =
                    wide_strip || mode == "draw_only" || width_mm > area.width_mm * 0.45;
                let (top_mm, bottom_mm, min_top_mm, min_bottom_mm, min_width_mm) = if wide_strip {
                    (11.0, 10.0, 7.0, 6.5, width_mm.min(88.0))
                } else if centered {
                    (5.0, 5.0, 2.0, 2.0, width_mm.min(48.0))
                } else {
                    (2.0, 2.0, 0.5, 0.5, width_mm.min(48.0))
                };
                let mut block = wrapper("print-on-figure-answer", vec![child]);
                block.set_attr("data-print-align", if centered { "center" } else { "right" });
                block.set_attr(
                    "data-print-width-mm",
                    general_six(if centered { area.width_mm } else { width_mm }),
                );
                block.set_attr("data-print-top-clearance-mm", general_six(top_mm));
                block.set_attr("data-print-bottom-clearance-mm", general_six(bottom_mm));
                block.set_attr("data-print-min-top-clearance-mm", general_six(min_top_mm));
                block.set_attr("data-print-min-bottom-clearance-mm", general_six(min_bottom_mm));
                block.set_attr("data-print-min-width-mm", general_six(min_width_mm));
                block.set_attr("data-print-answer-mode", mode);
                out.push(block.into());
                continue;
            }
            if let Some(el) = child.element_mut() {
                visit(el, protected, metrics, area)?;
            }
            out.push(child);
        }
        node.children = out;
        Ok(())
    }
    for page in pages {
        visit(page, false, metrics, area)?;
    }
    Ok(())
}

/// When a solution question ends with a single centered ultra-wide horizontal
/// strip (e.g. a number line with `w/h >= 3.5`) and has trailing blank lines,
/// center the strip vertically inside that blank space (splitting clearance
/// roughly evenly above and below) so students have compass/arc room above the
/// axis without adding extra vertical height.
pub(crate) fn center_trailing_wide_strip_in_blank(
    pages: &mut [Node],
    answer_lines: u32,
    metrics: &impl PrintMetrics,
    area: super::FigureArea,
) -> bool {
    if answer_lines == 0 {
        return false;
    }
    fn first_img(node: &Node) -> Option<&Node> {
        if node.tag == "img" {
            Some(node)
        } else {
            node.children.iter().filter_map(Tree::element).find_map(first_img)
        }
    }
    let Some(last_page) = pages.last_mut() else {
        return false;
    };
    let Some(last_idx) = last_page
        .children
        .iter()
        .rposition(|c| c.element().is_some() || !c.text().trim().is_empty())
    else {
        return false;
    };
    let Some(panel_el) = last_page.children[last_idx].element() else {
        return false;
    };
    if !panel_el.has_class("print-figures") {
        return false;
    }
    let lines: Vec<&Node> = panel_el
        .children
        .iter()
        .filter_map(Tree::element)
        .filter(|n| n.has_class("print-figure-line"))
        .collect();
    if lines.len() != 1 || lines[0].attr("data-print-align") != Some("center") {
        return false;
    }
    let groups: Vec<&Node> = lines[0]
        .children
        .iter()
        .filter_map(Tree::element)
        .filter(|n| n.has_class("figure-group"))
        .collect();
    if groups.len() != 1 {
        return false;
    }
    let group = groups[0];
    let Some(img) = first_img(group) else {
        return false;
    };
    let Some((w, h)) = metrics.image_size_px(img.attr("src").unwrap_or("")) else {
        return false;
    };
    if !(w > 0. && h > 0. && w / h >= 3.5) {
        return false;
    }
    let width_mm = group
        .attr("data-print-width-mm")
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(95.0)
        .min(area.width_mm);
    let total_blank = f64::from(answer_lines) * area.line_height_mm;
    let top_mm = (total_blank * 0.52).max(6.0);
    let bottom_mm = (total_blank - top_mm).max(5.5);
    let mut block = wrapper("print-on-figure-answer", vec![group.clone().into()]);
    block.set_attr("data-print-align", "center");
    block.set_attr("data-print-width-mm", general_six(area.width_mm));
    block.set_attr("data-print-top-clearance-mm", general_six(top_mm));
    block.set_attr("data-print-bottom-clearance-mm", general_six(bottom_mm));
    block.set_attr("data-print-min-top-clearance-mm", general_six((top_mm * 0.7).max(5.0)));
    block.set_attr("data-print-min-bottom-clearance-mm", general_six((bottom_mm * 0.7).max(4.5)));
    block.set_attr("data-print-min-width-mm", general_six(width_mm.min(82.0)));
    block.set_attr("data-print-answer-mode", "draw_only");
    last_page.children[last_idx] = block.into();
    true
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
            // A wide horizontal diagram below prose (e.g. a number line >= 55%
            // of body width) leaves no usable side writing column; center it.
            // Narrow solution diagrams below prose form a compact right group.
            let line_width = row.iter().map(|size| size.0).sum::<f64>()
                + FIGURE_GAP_MM * (row.len() - 1) as f64;
            let wide_strip = row.len() == 1 && row[0].1 > 0. && row[0].0 / row[0].1 >= 3.5;
            if row.len() == 1 && (line_width >= width * 0.55 || wide_strip) {
                line.set_attr("data-print-align", "center");
            } else {
                line.set_attr("data-print-align", "right");
            }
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
fn panel_centered(
    figures: Vec<Node>,
    rows: &[Vec<(f64, f64)>],
    width: f64,
) -> Node {
    let mut result = panel(figures, rows, width, false, None);
    for child in result.children.iter_mut().filter_map(Tree::element_mut) {
        if child.has_class("print-figure-line") {
            child.set_attr("data-print-align", "center");
        }
    }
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
    cap_simple_answer_glyphs(&mut pages[0], metrics, area.width_mm);
    anchored_in(pages, metrics, area.width_mm)?;
    super::table_layout::prepare_in(&mut pages[0], metrics, area.width_mm);
    solution_in(pages, &serde_json::json!({"question_type": kind}), 0, metrics, area)?;
    normalize_side_panels_in(pages, area);
    Ok(())
}

/// Cap simple filled-glyph short-answer SVGs (e.g. a 2-contour symmetry numeral)
/// to at most 24 mm wide × 16 mm tall without touching geometric/complex answer diagrams.
fn cap_simple_answer_glyphs(root: &mut Node, metrics: &impl PrintMetrics, available_mm: f64) {
    fn visit(node: &mut Node, metrics: &impl PrintMetrics, available_mm: f64) {
        if node.has_class("figure-group")
            && node.attr("data-print-simple-glyph") == Some("true")
            && node.attr("data-print-auto-width") == Some("true")
            && !node.has_class("anchored-figure")
            && node.attr("data-print-panel-rows").is_none()
            && node.attr("data-print-panel-columns").is_none()
        {
            if let Some((w, h)) = image_sizes_in(node, metrics, 38., "diagram", available_mm)
                .and_then(|v| v.first().copied())
            {
                if w > 0. && h > 0. {
                    let scale = (16.0 / h).min(24.0 / w).min(1.0);
                    if scale < 1.0 - 1e-6 {
                        super::figure_size::set_figure_width(node, w * scale);
                    }
                }
            }
            return;
        }
        for child in node.children.iter_mut().filter_map(Tree::element_mut) {
            visit(child, metrics, available_mm);
        }
    }
    visit(root, metrics, available_mm);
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

    #[test]
    fn answer_single_figure_pure_wrapper_keeps_trailing_paragraph_and_substep_hierarchy() {
        use crate::export_tree::{Node, Tree};
        struct NamedMetrics;
        impl super::PrintMetrics for NamedMetrics {
            fn text_width_pt(&self, text: &str, font: f64) -> Option<f64> {
                super::super::answer_space::tests::Metrics.text_width_pt(text, font)
            }
            fn math_size_pt(&self, node: &Node, font: f64) -> Option<(f64, f64)> {
                super::super::answer_space::tests::Metrics.math_size_pt(node, font)
            }
            fn image_size_px(&self, source: &str) -> Option<(f64, f64)> {
                if source.contains("square") {
                    Some((100., 100.))
                } else {
                    Some((200., 100.))
                }
            }
        }
        let m = &NamedMetrics;
        let area = super::super::FigureArea::default();
        fn find<'a>(n: &'a Node, class: &str) -> Option<&'a Node> {
            if n.has_class(class) {
                Some(n)
            } else {
                n.children.iter().filter_map(Tree::element).find_map(|c| find(c, class))
            }
        }

        // 1) Pure decorative `div.answer-figure` between paragraphs must fold cleanly so the
        //    trailing paragraph remains inside `print-text` beside the diagram.
        for asset in ["/assets/wide", "/assets/renamed-wide"] {
            let html = format!(
                "<p>解：选取卡片（1）2张、卡片（2）5张拼成长方形，如图所示.</p>\
                 <div class=\"answer-figure\"><div class=\"figure-group\" data-print-width-mm=\"40\"><img src=\"{asset}\"/></div></div>\
                 <p>由拼成的长方形的面积等于所选卡片的面积之和，可得结论.</p>"
            );
            let mut root = crate::export_tree::parse(&html);
            super::layout_answer(&mut root, m, area).unwrap();
            let text_col = find(&root, "print-text").expect("expected right side layout");
            assert!(text_col.text().contains("选取卡片"), "opening paragraph must stay in print-text");
            assert!(text_col.text().contains("面积之和"), "trailing paragraph must NOT be sliced off");
            assert!(find(&root, "answer-figure").is_none(), "pure decorative wrapper must be removed");
        }

        // 2) Parent subquestion (3) with circled substeps ① and ② stays together in one side band,
        //    while earlier (1) and (2) remain full-width above.
        let nested_html = "<p>解：（1）算得两空依次填 16；16.</p>\
            <p>（2）猜想相等，理由略.</p>\
            <p>（3）①补全图形如图所示.</p>\
            <div class=\"answer-figure\"><div class=\"figure-group\" data-print-width-mm=\"40\"><img src=\"/assets/wide\"/></div></div>\
            <p>②证明：由对称性可得对应线段相等.</p>\
            <p>从而三角形为等边三角形.</p>";
        let mut root2 = crate::export_tree::parse(nested_html);
        super::layout_answer(&mut root2, m, area).unwrap();
        let text2 = find(&root2, "print-text").expect("subquestion (3) side layout");
        assert!(!text2.text().contains("（1）") && !text2.text().contains("（2）"), "must never pull (1)/(2) into (3)");
        assert!(text2.text().contains("①补全图形") && text2.text().contains("②证明"), "(3) ① and ② must share one side panel");

        // 3) 1-line construction (1) followed by figureless (2) sharing geometric labels EF/DF borrows
        //    opening steps of (2) to fill the left void; unrelated new-drawing (2) must NOT borrow.
        let borrow_html = "<p>解：（1）如图，直线EF及线段DF即为所求作.</p>\
            <div class=\"answer-figure\"><div class=\"figure-group\" data-print-width-mm=\"44\"><img src=\"/assets/square\"/></div></div>\
            <p>（2）猜想：DF=AE且DF//AE.理由如下：</p>\
            <p>因为AD平分角BAC，所以角EAO等于角FAO.</p>\
            <p>又EF垂直平分AD，故OA等于OD且角AOE等于90度.</p>\
            <p>因此两三角形全等，得DF等于AE.</p>";
        let mut root3 = crate::export_tree::parse(borrow_html);
        super::layout_answer(&mut root3, m, area).unwrap();
        let text3 = find(&root3, "print-text").expect("construction (1) + borrowed (2) side layout");
        assert!(text3.text().contains("（1）") && text3.text().contains("（2）猜想"), "connected (2) opening should fill 1-line void");

        let no_borrow_html = "<p>解：（1）如图，直线EF即为所求作.</p>\
            <div class=\"answer-figure\"><div class=\"figure-group\" data-print-width-mm=\"44\"><img src=\"/assets/square\"/></div></div>\
            <p>（2）另作一条垂线画出新图形，面积为12.</p>\
            <p>由新图形可得周长为20.</p>";
        let mut root4 = crate::export_tree::parse(no_borrow_html);
        super::layout_answer(&mut root4, m, area).unwrap();
        let text4 = find(&root4, "print-text");
        assert!(text4.is_none_or(|t| !t.text().contains("（2）")), "new-drawing unrelated (2) must NOT be borrowed");

        // 4) Mixed-content `div.answer-figure` stays safely in place without hoisting.
        let mixed_html = "<p>解：第一步.</p><div class=\"answer-figure\"><p>保留图前文字</p><div class=\"figure-group\" data-print-width-mm=\"40\"><img src=\"/assets/wide\"/></div></div><p>第二步.</p>";
        let mut root5 = crate::export_tree::parse(mixed_html);
        super::layout_answer(&mut root5, m, area).unwrap();
        assert!(find(&root5, "answer-figure").is_some(), "mixed wrapper must remain untouched in place");
        assert!(root5.serialize().find("第一步").unwrap() < root5.serialize().find("保留图前文字").unwrap());
    }
}
