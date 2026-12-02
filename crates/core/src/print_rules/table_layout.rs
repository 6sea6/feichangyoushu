//! Content-sized data tables. Hints exist only in the prepared print copy.
use super::{PrintMetrics, PT_MM, answer_space};
use crate::export_tree::{Node, Tree};

/// Ink at the trailing edge must fit inside a containing Word table cell.
pub const CONTAINER_INK_MM: f64 = 0.5;

pub fn rows<'a>(node: &'a Node, result: &mut Vec<&'a Node>) {
    for child in node.children.iter().filter_map(Tree::element) {
        if child.tag == "tr" { result.push(child); }
        else if ["thead", "tbody", "tfoot"].contains(&child.tag.as_str()) { rows(child, result); }
    }
}

pub fn widths(node: &Node, available: f64) -> Option<Vec<f64>> {
    let values = node.attr("data-print-column-widths-mm")?.split(',')
        .map(str::parse::<f64>).collect::<Result<Vec<_>, _>>().ok()?;
    if values.is_empty() || values.len() > 32 || values.iter().any(|v| !v.is_finite() || *v <= 0.) { return None; }
    let total: f64 = values.iter().sum();
    Some(values.into_iter().map(|v| v * (available / total).min(1.)).collect())
}

fn cell_width(node: &Node, metrics: &impl PrintMetrics) -> Option<(f64, f64)> {
    // Preferred width keeps each semantic paragraph on one line. The minimum
    // permits CJK wrapping but never splits an equation or a Latin token.
    let preferred = answer_space::natural_text_widths_mm(node, metrics)?.into_iter().fold(0., f64::max) + 4.;
    fn minimum(tree: &Tree, metrics: &impl PrintMetrics) -> Option<f64> {
        match tree {
            Tree::Text(text) => {
                let mut longest = 0f64;
                let mut token = String::new();
                for c in text.chars().chain(std::iter::once(' ')) {
                    if c.is_ascii_alphanumeric() || ['.', '%', '−'].contains(&c) { token.push(c); }
                    else {
                        longest = longest.max(metrics.text_width_pt(&token, 10.5)? * PT_MM);
                        token.clear();
                        if !c.is_whitespace() { longest = longest.max(metrics.text_width_pt(&c.to_string(), 10.5)? * PT_MM); }
                    }
                }
                Some(longest)
            }
            Tree::Element(n) if n.tag == "math" => Some(metrics.math_size_pt(n, 10.5)?.0 * PT_MM),
            Tree::Element(n) if n.has_class("blank") => Some(n.attr("data-blank-width-mm").unwrap_or("16").parse().ok()?),
            Tree::Element(n) => n.children.iter().map(|c| minimum(c, metrics)).collect::<Option<Vec<_>>>().map(|v| v.into_iter().fold(0., f64::max)),
        }
    }
    Some((minimum(&node.clone().into(), metrics)? + 4., preferred))
}

fn size(node: &mut Node, available: f64, metrics: &impl PrintMetrics) -> Option<()> {
    let mut source = vec![]; rows(node, &mut source);
    let columns = source.first()?.children.iter().filter_map(Tree::element)
        .filter(|n| ["td", "th"].contains(&n.tag.as_str()))
        .try_fold(0usize, |sum, n| Some(sum + n.attr("colspan").unwrap_or("1").parse::<usize>().ok()?))?;
    if columns == 0 || columns > 32 { return None; }
    let mut preferred = vec![6f64; columns];
    let mut minimum = preferred.clone();
    let mut active = vec![0usize; columns];
    let mut spanning = vec![];
    for row in source {
        let mut column = 0;
        for cell in row.children.iter().filter_map(Tree::element).filter(|n| ["td", "th"].contains(&n.tag.as_str())) {
            while column < columns && active[column] > 0 { column += 1; }
            let span = cell.attr("colspan").unwrap_or("1").parse::<usize>().ok()?;
            let rowspan = cell.attr("rowspan").unwrap_or("1").parse::<usize>().ok()?;
            if span == 0 || rowspan == 0 || column + span > columns || active[column..column+span].iter().any(|n| *n > 0) { return None; }
            let (min, pref) = cell_width(cell, metrics)?;
            if span == 1 { minimum[column] = minimum[column].max(min); preferred[column] = preferred[column].max(pref); }
            else { spanning.push((column, span, min, pref)); }
            for n in &mut active[column..column+span] { *n = rowspan; }
            column += span;
        }
        for n in &mut active { *n = n.saturating_sub(1); }
    }
    for (start, span, min, pref) in spanning {
        for (values, required) in [(&mut minimum, min), (&mut preferred, pref)] {
            let missing = (required - values[start..start+span].iter().sum::<f64>()).max(0.) / span as f64;
            for n in &mut values[start..start+span] { *n += missing; }
        }
    }
    for (p, m) in preferred.iter_mut().zip(&minimum) { *p = p.max(*m); }
    let min: f64 = minimum.iter().sum(); let pref: f64 = preferred.iter().sum();
    if min > available { return None; }
    let ratio = if pref > available { (available-min)/(pref-min) } else { 1. };
    let result = minimum.iter().zip(&preferred).map(|(m,p)| format!("{:.6}",m+(p-m)*ratio)).collect::<Vec<_>>().join(",");
    node.set_attr("data-print-column-widths-mm", result);
    Some(())
}

pub fn prepare(node: &mut Node, metrics: &impl PrintMetrics) {
    prepare_in(node, metrics, super::PAGE_WIDTH_MM)
}
pub(crate) fn prepare_in(node: &mut Node, metrics: &impl PrintMetrics, available: f64) {
    if node.tag == "table" {
        node.attrs.retain(|(key,_)|key!="data-print-column-widths-mm");
        let _ = size(node, available, metrics); return;
    }
    for child in node.children.iter_mut().filter_map(Tree::element_mut) { prepare_in(child, metrics, available); }
}

/// Pair only adjacent, measured, compact tables in the same reading segment.
/// A side-text pane has a narrower context selected elsewhere; leave it alone.
pub fn arrange(node: &mut Node, metrics: &impl PrintMetrics) {
    arrange_in(node, metrics, super::PAGE_WIDTH_MM)
}
pub(crate) fn arrange_in(node: &mut Node, metrics: &impl PrintMetrics, available: f64) {
    if node.tag == "table" || ["print-table-row", "print-layout-right", "print-layout-side", "print-layout-wrap", "options", "graphic-options", "calculation-items"]
        .iter().any(|class| node.has_class(class)) { return; }
    for child in node.children.iter_mut().filter_map(Tree::element_mut) { arrange_in(child, metrics, available); }
    fn measured(tree: &Tree, metrics: &impl PrintMetrics, available: f64) -> Option<f64> {
        let table = tree.element().filter(|n| n.tag == "table")?;
        let width = widths(table, available)?.iter().sum();
        // Long tables retain independent pagination and repeated headers.
        (height_mm(table, width, metrics)? <= (297. - 16.5 - 15.5) / 3.).then_some(width)
    }
    let mut pending = std::collections::VecDeque::from(std::mem::take(&mut node.children));
    while let Some(first) = pending.pop_front() {
        let blanks = pending.iter().take_while(|tree| matches!(tree, Tree::Text(text) if text.trim().is_empty())).count();
        let pair = measured(&first, metrics, available).and_then(|left| {
            let left = left + CONTAINER_INK_MM;
            let right = measured(pending.get(blanks)?, metrics, available)? + CONTAINER_INK_MM;
            let gap = available - left - right;
            (gap >= 8.).then_some((left, gap, right))
        });
        if let Some((left, gap, right)) = pair {
            for _ in 0..blanks { pending.pop_front(); }
            let mut row = Node::new("div");
            row.set_attr("class", "print-table-row");
            row.set_attr("data-print-table-widths-mm", format!("{left},{gap},{right}"));
            row.children = vec![first, pending.pop_front().unwrap()];
            node.children.push(row.into());
        } else { node.children.push(first); }
    }
}

pub fn height_mm(node: &Node, available: f64, metrics: &impl PrintMetrics) -> Option<f64> {
    let widths = widths(node, available)?;
    let mut source = vec![]; rows(node, &mut source);
    let mut height = if let Some(caption) = node.children.iter().filter_map(Tree::element).find(|child| child.tag == "caption") {
        answer_space::table_cell_height_mm(caption, widths.iter().sum(), metrics)? + 1.
    } else { 0. };
    for row in source {
        let (mut column, mut tallest) = (0usize, 0f64);
        for cell in row.children.iter().filter_map(Tree::element).filter(|n| ["td", "th"].contains(&n.tag.as_str())) {
            if cell.attr("rowspan").unwrap_or("1") != "1" { return None; }
            let span = cell.attr("colspan").unwrap_or("1").parse::<usize>().ok()?;
            let width = widths.get(column..column+span)?.iter().sum::<f64>() - 2.; column += span;
            tallest = tallest.max(answer_space::table_cell_height_mm(cell, width, metrics)? + 2.);
        }
        height += tallest;
    }
    Some(height)
}
