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

fn cell_figure_width(node: &Node) -> Option<f64> {
    if node.has_class("figure-group") || node.tag == "img" {
        if let Some(w) = node.attr("data-print-width-mm").and_then(|v| v.parse::<f64>().ok())
            && w.is_finite()
            && w > 0.
        {
            return Some(w);
        }
    }
    node.children
        .iter()
        .filter_map(Tree::element)
        .filter_map(cell_figure_width)
        .reduce(f64::max)
}

fn cell_has_semantic_content(node: &Node) -> bool {
    fn visit(n: &Node) -> bool {
        if matches!(n.tag.as_str(), "img" | "svg" | "math" | "table")
            || n.has_class("blank")
            || n.has_class("answer-parentheses")
            || n.has_class("figure-group")
        {
            return true;
        }
        n.children.iter().any(|c| match c {
            Tree::Text(t) => !t.trim().is_empty(),
            Tree::Element(el) => visit(el),
        })
    }
    visit(node)
}

fn cell_width(node: &Node, metrics: &impl PrintMetrics) -> Option<(f64, f64)> {
    // Preferred width keeps each semantic paragraph on one line (preserving
    // ideographic spaces / NBSP and taking the conservative Office/HTML math width).
    // Empty whitespace-only cells (including single U+3000 placeholders in value
    // fill-in tables) still start at 6 mm before any writable-row expansion.
    let fig_w = cell_figure_width(node);
    if fig_w.is_none() && !cell_has_semantic_content(node) {
        return Some((6., 6.));
    }
    let text_pref = answer_space::table_natural_text_widths_mm(node, metrics)
        .map(|widths| widths.into_iter().fold(0., f64::max));
    if fig_w.is_none() && text_pref.is_none() {
        return None;
    }
    let preferred = text_pref.unwrap_or(0.).max(fig_w.unwrap_or(0.)) + 4.;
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
                        if !c.is_whitespace() || matches!(c, '\u{3000}' | '\u{00a0}') {
                            longest = longest.max(metrics.text_width_pt(&c.to_string(), 10.5)? * PT_MM);
                        }
                    }
                }
                Some(longest)
            }
            Tree::Element(n) if n.tag == "math" => {
                let mut w = metrics.math_size_pt(n, 10.5)?.0;
                if let Some((ow, _)) = metrics.office_math_size_pt(n, 10.5) {
                    w = w.max(ow);
                }
                Some(w * PT_MM)
            }
            Tree::Element(n) if n.has_class("blank") => Some(n.attr("data-blank-width-mm").unwrap_or("16").parse().ok()?),
            Tree::Element(n) if n.has_class("figure-group") || n.tag == "img" => {
                Some(cell_figure_width(n).unwrap_or(20.))
            }
            Tree::Element(n) => n.children.iter().map(|c| minimum(c, metrics)).collect::<Option<Vec<_>>>().map(|v| v.into_iter().fold(0., f64::max)),
        }
    }
    let min_body = if text_pref.is_some() {
        minimum(&node.clone().into(), metrics)?.max(fig_w.unwrap_or(0.))
    } else {
        fig_w.unwrap_or(2.)
    };
    Some((min_body + 4., preferred))
}

/// Writable target width (including cell padding) for blank fill-in answer cells
/// in regular input/output value tables when surplus page width is available.
const TARGET_WRITABLE_ANSWER_COL_MM: f64 = 15.5;

/// Detect columns in a captionless, unspanned multi-column value fill-in table
/// (`columns >= 4`) where at least one data row has a non-empty leading label
/// cell followed by ALL empty writable answer cells paired 1:1 with non-empty
/// data cells in another row. Excludes calendars, materials, and explicit `.blank` tables.
fn writable_answer_columns(node: &Node, source: &[&Node], columns: usize) -> Vec<bool> {
    let mut flags = vec![false; columns];
    if columns < 4
        || source.len() < 2
        || node
            .children
            .iter()
            .filter_map(Tree::element)
            .any(|c| c.tag == "caption")
    {
        return flags;
    }
    let mut grid: Vec<Vec<&Node>> = Vec::with_capacity(source.len());
    for row in source {
        let cells: Vec<&Node> = row
            .children
            .iter()
            .filter_map(Tree::element)
            .filter(|n| ["td", "th"].contains(&n.tag.as_str()))
            .collect();
        if cells.len() != columns
            || cells.iter().any(|c| {
                c.attr("colspan").unwrap_or("1") != "1"
                    || c.attr("rowspan").unwrap_or("1") != "1"
            })
        {
            return flags;
        }
        grid.push(cells);
    }
    let mut has_writable_row = false;
    for row in &grid {
        if row[0].tag == "td"
            && cell_has_semantic_content(row[0])
            && row[1..].iter().all(|c| c.tag == "td" && !cell_has_semantic_content(c))
        {
            has_writable_row = true;
            break;
        }
    }
    if !has_writable_row {
        return flags;
    }
    // Every trailing column must be paired 1:1 with at least one non-empty value cell.
    if (1..columns).all(|c| grid.iter().any(|r| cell_has_semantic_content(r[c]))) {
        for flag in &mut flags[1..] {
            *flag = true;
        }
    }
    flags
}

fn expand_writable_columns(preferred: &mut [f64], writable: &[bool], available: f64) {
    let total: f64 = preferred.iter().sum();
    let surplus = available - total;
    if surplus <= 1e-6 {
        return;
    }
    let needs: Vec<f64> = preferred
        .iter()
        .zip(writable)
        .map(|(&p, &w)| {
            if w && p < TARGET_WRITABLE_ANSWER_COL_MM {
                TARGET_WRITABLE_ANSWER_COL_MM - p
            } else {
                0.0
            }
        })
        .collect();
    let total_need: f64 = needs.iter().sum();
    if total_need <= 1e-6 {
        return;
    }
    let scale = (surplus / total_need).min(1.0);
    for (p, need) in preferred.iter_mut().zip(needs) {
        *p += need * scale;
    }
}

fn measure_table_columns(node: &Node, metrics: &impl PrintMetrics) -> Option<(usize, Vec<f64>, Vec<f64>, Vec<bool>)> {
    let mut source = vec![]; rows(node, &mut source);
    let columns = source.first()?.children.iter().filter_map(Tree::element)
        .filter(|n| ["td", "th"].contains(&n.tag.as_str()))
        .try_fold(0usize, |sum, n| Some(sum + n.attr("colspan").unwrap_or("1").parse::<usize>().ok()?))?;
    if columns == 0 || columns > 32 { return None; }
    let writable = writable_answer_columns(node, &source, columns);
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
    Some((columns, minimum, preferred, writable))
}

fn format_solved_widths(minimum: &[f64], preferred: &[f64], available: f64) -> Option<String> {
    let min: f64 = minimum.iter().sum();
    let pref: f64 = preferred.iter().sum();
    if min > available { return None; }
    let ratio = if pref > available { (available - min) / (pref - min) } else { 1. };
    Some(minimum.iter().zip(preferred).map(|(m, p)| format!("{:.6}", m + (p - m) * ratio)).collect::<Vec<_>>().join(","))
}

fn size(node: &mut Node, available: f64, metrics: &impl PrintMetrics) -> Option<()> {
    let (_, minimum, mut preferred, writable) = measure_table_columns(node, metrics)?;
    expand_writable_columns(&mut preferred, &writable, available);
    let result = format_solved_widths(&minimum, &preferred, available)?;
    node.set_attr("data-print-column-widths-mm", result);
    Some(())
}

/// Share one aligned column-width vector across consecutive split data tables
/// (e.g. multi-page project-learning tables joined across classroom slides)
/// when they have no captions, identical column counts, and cannot pair side-by-side.
fn align_consecutive_tables_in(root: &mut Node, metrics: &impl PrintMetrics, available: f64) {
    #[derive(Clone)]
    enum StreamItem {
        Table { path: Vec<usize>, cols: usize, min: Vec<f64>, pref: Vec<f64>, has_caption: bool },
        Barrier,
    }
    fn collect(node: &Node, path: &mut Vec<usize>, metrics: &impl PrintMetrics, out: &mut Vec<StreamItem>) {
        if node.tag == "table" {
            let has_caption = node.children.iter().filter_map(Tree::element).any(|c| c.tag == "caption");
            if let Some((cols, min, pref, _)) = measure_table_columns(node, metrics) {
                out.push(StreamItem::Table { path: path.clone(), cols, min, pref, has_caption });
            } else {
                out.push(StreamItem::Barrier);
            }
            return;
        }
        let transparent = matches!(node.tag.as_str(), "root" | "div" | "section")
            && !["print-table-row", "print-layout-right", "print-layout-side", "print-layout-wrap", "options", "graphic-options", "calculation-items", "figure-group", "print-on-figure-answer"]
                .iter()
                .any(|c| node.has_class(c));
        if !transparent {
            out.push(StreamItem::Barrier);
            return;
        }
        for (idx, child) in node.children.iter().enumerate() {
            match child {
                Tree::Text(t) if t.trim().is_empty() => {}
                Tree::Text(_) => out.push(StreamItem::Barrier),
                Tree::Element(el) => {
                    path.push(idx);
                    collect(el, path, metrics, out);
                    path.pop();
                }
            }
        }
    }
    fn set_widths_at(node: &mut Node, path: &[usize], widths: &str) {
        if path.is_empty() {
            node.set_attr("data-print-column-widths-mm", widths);
            return;
        }
        if let Some(el) = node.children.get_mut(path[0]).and_then(Tree::element_mut) {
            set_widths_at(el, &path[1..], widths);
        }
    }
    let mut stream = Vec::new();
    let mut path = Vec::new();
    collect(root, &mut path, metrics, &mut stream);
    let mut i = 0;
    while i < stream.len() {
        let StreamItem::Table { cols, has_caption: false, .. } = &stream[i] else {
            i += 1;
            continue;
        };
        let target_cols = *cols;
        if target_cols < 2 {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        while j < stream.len() {
            if matches!(&stream[j], StreamItem::Table { cols, has_caption: false, .. } if *cols == target_cols) {
                j += 1;
            } else {
                break;
            }
        }
        if j - i >= 2 {
            // Do not merge unrelated compact tables that could pair side-by-side.
            let mut min_agg = vec![0.0_f64; target_cols];
            let mut pref_agg = vec![0.0_f64; target_cols];
            let mut max_single_pref = 0.0_f64;
            let mut paths = Vec::with_capacity(j - i);
            for item in &stream[i..j] {
                if let StreamItem::Table { path, min, pref, .. } = item {
                    let s: f64 = pref.iter().sum();
                    max_single_pref = max_single_pref.max(s);
                    for c in 0..target_cols {
                        min_agg[c] = min_agg[c].max(min[c]);
                        pref_agg[c] = pref_agg[c].max(pref[c]);
                    }
                    paths.push(path.clone());
                }
            }
            if max_single_pref > available * 0.50
                && let Some(shared) = format_solved_widths(&min_agg, &pref_agg, available)
            {
                for p in paths {
                    set_widths_at(root, &p, &shared);
                }
            }
        }
        i = j;
    }
}

pub fn prepare(node: &mut Node, metrics: &impl PrintMetrics) {
    prepare_in(node, metrics, super::PAGE_WIDTH_MM)
}
pub(crate) fn prepare_in(node: &mut Node, metrics: &impl PrintMetrics, available: f64) {
    fn visit(node: &mut Node, metrics: &impl PrintMetrics, available: f64) {
        if node.tag == "table" {
            node.attrs.retain(|(key, _)| key != "data-print-column-widths-mm");
            let _ = size(node, available, metrics);
            return;
        }
        for child in node.children.iter_mut().filter_map(Tree::element_mut) {
            visit(child, metrics, available);
        }
    }
    visit(node, metrics, available);
    align_consecutive_tables_in(node, metrics, available);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::print_rules::PrintMetrics;

    struct DummyMetrics;
    impl PrintMetrics for DummyMetrics {
        fn text_width_pt(&self, text: &str, font: f64) -> Option<f64> {
            Some(text.chars().count() as f64 * font)
        }
        fn text_height_pt(&self, _: &str, font: f64) -> Option<f64> { Some(font) }
        fn math_size_pt(&self, _: &Node, font: f64) -> Option<(f64, f64)> { Some((font, font)) }
        fn image_size_px(&self, _: &str) -> Option<(f64, f64)> { Some((200., 160.)) }
    }

    #[test]
    fn consecutive_split_data_tables_across_qtext_share_unified_column_widths() {
        let mut root = crate::export_tree::parse(
            "<div class=\"qtext\"><table><tr><td>活动主题</td><td>测量校园旗杆高度，利用风筝模型测量不可达距离</td></tr></table></div>\
             <div class=\"qtext\"><table><tr><td>模型构建</td><td><div class=\"figure-group\" data-print-width-mm=\"40\"><img src=\"/assets/kite.svg\"></div></td></tr></table></div>\
             <div class=\"qtext\"><table><tr><td rowspan=\"2\">任务解决</td><td>(1) 求证两个三角形全等并写出完整证明过程与理由；</td></tr><tr><td>(2) 计算目标高度。</td></tr></table></div>"
        );
        prepare_in(&mut root, &DummyMetrics, 175.0);
        let mut attrs = Vec::new();
        fn collect_attrs(n: &Node, out: &mut Vec<String>) {
            if n.tag == "table" {
                out.push(n.attr("data-print-column-widths-mm").unwrap_or("").to_owned());
            }
            for c in n.children.iter().filter_map(Tree::element) {
                collect_attrs(c, out);
            }
        }
        collect_attrs(&root, &mut attrs);
        assert_eq!(attrs.len(), 3);
        assert!(!attrs[0].is_empty());
        assert_eq!(attrs[0], attrs[1], "Second split table must share column widths with first");
        assert_eq!(attrs[1], attrs[2], "Third split table must share column widths with first");
    }

    #[test]
    fn table_preserves_ideographic_spaces_and_expands_writable_value_rows_only() {
        struct SpaceAwareMetrics;
        impl PrintMetrics for SpaceAwareMetrics {
            fn text_width_pt(&self, text: &str, font: f64) -> Option<f64> {
                Some(
                    text.chars()
                        .map(|c| {
                            if c == '\u{3000}' || ('\u{3400}'..='\u{9fff}').contains(&c) {
                                font
                            } else if c == ' ' {
                                font * 0.25
                            } else {
                                font * 0.5
                            }
                        })
                        .sum(),
                )
            }
            fn text_height_pt(&self, _: &str, font: f64) -> Option<f64> { Some(font) }
            fn math_size_pt(&self, n: &Node, font: f64) -> Option<(f64, f64)> {
                Some((n.text().chars().count().max(1) as f64 * font * 0.5, font))
            }
            fn image_size_px(&self, _: &str) -> Option<(f64, f64)> { Some((200., 160.)) }
        }

        // 1. Ideographic spaces (U+3000) in a table cell keep their full-em width.
        let mut spaced = crate::export_tree::parse(
            "<table><tr><td>1\u{3000}4\u{3000}6\u{3000}4\u{3000}1\u{3000}……</td><td><math><mrow><msup><mi>a</mi><mn>4</mn></msup></mrow></math></td></tr></table>"
        );
        let mut collapsed = crate::export_tree::parse(
            "<table><tr><td>1 4 6 4 1 ……</td><td><math><mrow><msup><mi>a</mi><mn>4</mn></msup></mrow></math></td></tr></table>"
        );
        prepare_in(&mut spaced, &SpaceAwareMetrics, 175.0);
        prepare_in(&mut collapsed, &SpaceAwareMetrics, 175.0);
        let w_spaced = widths(spaced.children[0].element().unwrap(), 175.0).unwrap();
        let w_collapsed = widths(collapsed.children[0].element().unwrap(), 175.0).unwrap();
        assert!(
            w_spaced[0] > w_collapsed[0] + 10.0,
            "U+3000 width must be preserved: spaced={w_spaced:?} collapsed={w_collapsed:?}"
        );

        // 2. Value fill-in table with full blank answer row expands writable columns toward 15.5 mm.
        let mut fill_table = crate::export_tree::parse(
            "<table><tr><td>x</td><td>1</td><td>2</td><td>3</td><td>4</td><td>5</td></tr><tr><td>y</td><td>\u{3000}</td><td>\u{3000}</td><td>\u{3000}</td><td>\u{3000}</td><td>\u{3000}</td></tr></table>"
        );
        prepare_in(&mut fill_table, &SpaceAwareMetrics, 175.0);
        let fw = widths(fill_table.children[0].element().unwrap(), 175.0).unwrap();
        for (idx, &col) in fw[1..].iter().enumerate() {
            assert!((col - TARGET_WRITABLE_ANSWER_COL_MM).abs() < 1e-4, "col[{idx}]={col}");
        }

        // 3. Calendar with partial empty trailing cells / caption must NOT expand empty cells.
        let mut cal = crate::export_tree::parse(
            "<table><caption>2024年1月</caption><tr><th>日</th><th>一</th><th>二</th><th>三</th><th>四</th></tr><tr><td>28</td><td>29</td><td></td><td></td><td></td></tr></table>"
        );
        prepare_in(&mut cal, &SpaceAwareMetrics, 175.0);
        let cw = widths(cal.children[0].element().unwrap(), 175.0).unwrap();
        assert!(cw[4] < 10.0, "Calendar column must not expand: {cw:?}");
    }
}
