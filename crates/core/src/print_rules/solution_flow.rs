//! Candidate layouts for a continuous question. Classroom pages do not bind it.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SubMarker {
    Parent,
    Step,
}

fn leading_sub_marker(node: &Node) -> Option<SubMarker> {
    fn first_para(n: &Node) -> Option<&Node> {
        if n.tag == "p" || n.tag == "li" {
            return Some(n);
        }
        if !matches!(n.tag.as_str(), "div" | "section" | "article") {
            return None;
        }
        for c in &n.children {
            match c {
                Tree::Text(t) if !t.trim().is_empty() => return None,
                Tree::Element(ch) => return first_para(ch),
                _ => {}
            }
        }
        None
    }
    fn prefix_text(n: &Node, out: &mut String) -> bool {
        for c in &n.children {
            match c {
                Tree::Text(t) => out.extend(t.chars().take(24usize.saturating_sub(out.chars().count()))),
                Tree::Element(ch) if matches!(ch.tag.as_str(), "span" | "b" | "strong" | "i" | "em" | "u" | "small") => {
                    if !prefix_text(ch, out) {
                        return false;
                    }
                }
                _ => return false,
            }
            if out.chars().count() >= 24 {
                return false;
            }
        }
        true
    }
    let p = first_para(node)?;
    let mut text = String::new();
    let _ = prefix_text(p, &mut text);
    let mut s = text.trim_start();
    for intro in ["解：", "解:", "证明：", "证明:", "作法：", "作法:", "答：", "答:"] {
        if let Some(rest) = s.strip_prefix(intro) {
            s = rest.trim_start();
            break;
        }
    }
    if let Some(rest) = s.strip_prefix('(').or_else(|| s.strip_prefix('（')) {
        let rest = rest.trim_start();
        let digits = rest.chars().take_while(char::is_ascii_digit).count();
        if (1..=3).contains(&digits) && rest[digits..].trim_start().starts_with([')', '）']) {
            return Some(SubMarker::Parent);
        }
    }
    if s.starts_with([
        '①', '②', '③', '④', '⑤', '⑥', '⑦', '⑧', '⑨', '⑩',
        '⑪', '⑫', '⑬', '⑭', '⑮', '⑯', '⑰', '⑱', '⑲', '⑳',
    ]) {
        return Some(SubMarker::Step);
    }
    None
}

fn is_pure_figure_slot(node: &Node, target: &Node) -> bool {
    if node == target {
        return true;
    }
    if node.tag != "div" || !node.has_class("answer-figure") {
        return false;
    }
    // Only fold a purely decorative `div.answer-figure` wrapper with no semantic/layout attrs.
    let has_extra_attrs = node
        .attrs
        .iter()
        .any(|(k, _)| k != "class");
    if has_extra_attrs {
        return false;
    }
    let mut found_target = false;
    for child in &node.children {
        match child {
            Tree::Text(t) if t.trim().is_empty() => {}
            Tree::Element(el) if el == target && !found_target => found_target = true,
            Tree::Element(el) if el.tag == "p" && el.children.is_empty() => {}
            _ => return false,
        }
    }
    found_target
}

fn tree_contains_forbidden_borrow(tree: &Tree) -> bool {
    match tree {
        Tree::Text(_) => false,
        Tree::Element(n) => {
            if matches!(n.tag.as_str(), "table" | "img" | "svg")
                || classes(
                    n,
                    &[
                        "figure-group",
                        "anchored-figure",
                        "anchored-figure-panel",
                        "page-break",
                        "calculation-items",
                        "print-layout-right",
                        "print-layout-side",
                        "print-on-figure-answer",
                    ],
                )
            {
                return true;
            }
            n.children.iter().any(tree_contains_forbidden_borrow)
        }
    }
}

fn collect_geo_tokens(nodes: &[Tree]) -> std::collections::HashSet<String> {
    let mut out = std::collections::HashSet::new();
    for t in nodes {
        let txt = t.text();
        let mut run = String::new();
        for ch in txt.chars() {
            if ch.is_ascii_uppercase() || (ch.is_ascii_digit() && !run.is_empty()) {
                run.push(ch);
            } else {
                if run.len() >= 2 && run.chars().filter(|c| c.is_ascii_uppercase()).count() >= 2 {
                    out.insert(run.clone());
                }
                run.clear();
            }
        }
        if run.len() >= 2 && run.chars().filter(|c| c.is_ascii_uppercase()).count() >= 2 {
            out.insert(run);
        }
    }
    out
}

fn can_borrow_following_subquestion(own: &[Tree], next_sub: &[Tree]) -> bool {
    if own.is_empty() || next_sub.is_empty() {
        return false;
    }
    if next_sub.iter().any(tree_contains_forbidden_borrow) {
        return false;
    }
    let own_text: String = own.iter().map(Tree::text).collect();
    if !["如图", "所求", "作图", "补全", "画", "答图"]
        .iter()
        .any(|kw| own_text.contains(kw))
    {
        return false;
    }
    let next_text: String = next_sub.iter().map(Tree::text).collect();
    if [
        "画出", "作出", "另作", "重新作", "补全", "如图2", "如图②", "图2", "图②", "图(2)", "图（2）",
    ]
    .iter()
    .any(|kw| next_text.contains(kw))
    {
        return false;
    }
    if ["由（1）", "由(1)", "由（2）", "由(2)", "由作图", "如图"]
        .iter()
        .any(|kw| next_text.contains(kw))
    {
        return true;
    }
    let own_tokens = collect_geo_tokens(own);
    let next_tokens = collect_geo_tokens(next_sub);
    own_tokens.iter().any(|tok| next_tokens.contains(tok))
}

fn is_dangling_lead_in(tree: &Tree) -> bool {
    let txt = tree.text();
    let trimmed = txt.trim_end();
    trimmed.ends_with(['：', ':'])
        || trimmed.ends_with("中，")
        || trimmed.ends_with("中,")
        || trimmed.ends_with("得")
}

pub(super) fn arrange(source: &mut Node, question: &Value, number: usize, metrics: &impl PrintMetrics, area: super::super::FigureArea) -> Result<(), String> {
    let kind = crate::export_input::question_type(question);
    loose(source, false, &kind)?;
    let mut figures = vec![]; collect(source, false, &mut figures);
    if figures.is_empty() { return Ok(()); }
    let Some(mut sizes) = sizes(&figures, metrics, area.width_mm) else { return Ok(()); };
    // For single-figure teacher answers (`number == 0`), fold only a pure decorative wrapper
    // (`div.answer-figure`) into one figure slot, recompute parent-subquestion ownership on the
    // actual remaining siblings (keeping `(3) ①` and `②` together), and preserve in-place order
    // for any deeply nested/mixed container rather than hoisting the figure globally.
    if number == 0 && figures.len() == 1 {
        let Some(pos) = source
            .children
            .iter()
            .position(|c| c.element().is_some_and(|n| is_pure_figure_slot(n, &figures[0])))
        else {
            // Deeply nested or mixed-content container: keep in original position rather than
            // falling through to global detach which could float the figure out of context.
            return Ok(());
        };
        source.children.remove(pos);
        let is_invisible_child = |c: &Tree| -> bool {
            match c {
                Tree::Text(t) => t.trim().is_empty(),
                Tree::Element(n) => {
                    n.tag == "p"
                        && n.attrs.is_empty()
                        && n.text().trim().is_empty()
                        && !n.children.iter().any(|ch| {
                            ch.element().is_some_and(|e| {
                                matches!(e.tag.as_str(), "img" | "svg" | "math" | "table" | "br")
                            })
                        })
                }
            }
        };
        let insert_at = pos.min(source.children.len());
        let effective_insert = if source.children[..insert_at].iter().all(is_invisible_child) {
            source
                .children
                .iter()
                .position(|c| !is_invisible_child(c))
                .unwrap_or(insert_at)
        } else {
            insert_at
        };
        let parent_starts: Vec<usize> = source
            .children
            .iter()
            .enumerate()
            .filter_map(|(i, c)| {
                c.element()
                    .filter(|n| leading_sub_marker(n) == Some(SubMarker::Parent))
                    .map(|_| i)
            })
            .collect();
        let seg_start = if effective_insert == 0 || source.children[..effective_insert].iter().all(is_invisible_child) {
            effective_insert
        } else {
            parent_starts
                .iter()
                .copied()
                .rfind(|&i| i < effective_insert)
                .unwrap_or(0)
        };
        let seg_end = parent_starts
            .iter()
            .copied()
            .find(|&i| i >= effective_insert && i > seg_start)
            .unwrap_or(source.children.len());

        let panel_width = sizes[0].0;
        let units = vec![figure_horizontal_units(&figures[0])];
        let rows = spread_figure_rows_mm(&sizes, &units, area.width_mm)?;
        let available = area.width_mm - panel_width - area.side_gap_mm;
        let hints = &question["print_layout"];
        let force_bottom = matches!(hints["layout"].as_str(), Some("bottom" | "text"))
            || hints["figure_flow"] == "row";

        if !force_bottom && available >= area.min_solution_prose_mm && rows.len() == 1 && seg_start < seg_end {
            let fig_h = height(&rows);
            let eval_range = |range_end: usize, min_prefix_end: usize, stop_at_first_fit: bool| -> Option<(usize, f64, f64)> {
                let slice_node = Node {
                    tag: "root".into(),
                    attrs: vec![],
                    children: source.children[seg_start..range_end].to_vec(),
                };
                let full_h = measured_text(&slice_node, area.width_mm, question, 0, metrics)?;
                if full_h <= 0.1 {
                    return None;
                }
                let baseline = full_h + fig_h + FIGURE_VERTICAL_GAP_MM;
                let mut best: Option<(usize, f64, f64)> = None;
                let bounds: Vec<usize> = if stop_at_first_fit {
                    (min_prefix_end..=range_end).collect()
                } else {
                    (min_prefix_end..=range_end).rev().collect()
                };
                for end_idx in bounds {
                    if end_idx < range_end && is_dangling_lead_in(&source.children[end_idx - 1]) {
                        continue;
                    }
                    let prefix_node = Node {
                        tag: "root".into(),
                        attrs: vec![],
                        children: source.children[seg_start..end_idx].to_vec(),
                    };
                    let Some(narrow_h) = measured_text(&prefix_node, available - 2., question, 0, metrics) else {
                        continue;
                    };
                    if narrow_h <= 0.1 {
                        continue;
                    }
                    if end_idx < range_end && narrow_h < (fig_h * 0.35).min(12.0) {
                        continue;
                    }
                    let suffix_h = if end_idx < range_end {
                        let suf_node = Node {
                            tag: "root".into(),
                            attrs: vec![],
                            children: source.children[end_idx..range_end].to_vec(),
                        };
                        let Some(sh) = measured_text(&suf_node, area.width_mm, question, 0, metrics) else {
                            continue;
                        };
                        sh
                    } else {
                        0.0
                    };
                    let occupied = narrow_h.max(fig_h) + suffix_h;
                    if occupied + 0.5 < baseline {
                        if stop_at_first_fit {
                            if narrow_h >= fig_h - 4.0 || end_idx == range_end {
                                return Some((end_idx, occupied, narrow_h));
                            }
                            best = Some((end_idx, occupied, narrow_h));
                        } else if best.is_none_or(|b| occupied < b.1) {
                            best = Some((end_idx, occupied, narrow_h));
                            if end_idx == range_end {
                                break;
                            }
                        }
                    }
                }
                best
            };

            let own_best = eval_range(seg_end, seg_start + 1, false);
            let mut chosen_end = own_best.map(|b| b.0);

            // Conservative forward-prefix share: if the figure ends a very short 1-line
            // construction subquestion leaving >= 12 mm vertical void beside the diagram, and the
            // immediately following figureless subquestion shares geometric/reference continuity
            // with this diagram, borrow only the shortest complete prefix of that next subquestion
            // needed to fill the void without changing DOM reading order or pulling earlier parts.
            if insert_at == seg_end && seg_end < source.children.len() {
                let own_narrow_h = own_best.map(|b| b.2).unwrap_or(0.0);
                if own_narrow_h < fig_h * 0.45 && fig_h - own_narrow_h >= 12.0 {
                    let next_parent_end = parent_starts
                        .iter()
                        .copied()
                        .find(|&i| i > seg_end)
                        .unwrap_or(source.children.len());
                    if next_parent_end > seg_end
                        && can_borrow_following_subquestion(
                            &source.children[seg_start..seg_end],
                            &source.children[seg_end..next_parent_end],
                        )
                    {
                        // Never isolate a bare `(2)` lead-in line from its first proof step.
                        let min_borrow = if next_parent_end - seg_end >= 2 {
                            seg_end + 2
                        } else {
                            next_parent_end
                        };
                        if let Some((borrow_end, borrow_occ, _)) =
                            eval_range(next_parent_end, min_borrow, true)
                        {
                            let own_plus_next = own_best.and_then(|(_, own_occ, _)| {
                                let nxt = Node {
                                    tag: "root".into(),
                                    attrs: vec![],
                                    children: source.children[seg_end..next_parent_end].to_vec(),
                                };
                                measured_text(&nxt, area.width_mm, question, 0, metrics)
                                    .map(|nh| own_occ + nh)
                            });
                            if own_plus_next.is_none_or(|base| borrow_occ + 0.5 < base) {
                                chosen_end = Some(borrow_end);
                            }
                        }
                    }
                }
            }

            if let Some(end_idx) = chosen_end {
                let paired_nodes: Vec<Tree> = source.children.drain(seg_start..end_idx).collect();
                let mut side = wrapper(
                    "print-layout-right",
                    vec![
                        wrapper("print-text", paired_nodes).into(),
                        panel(figures, &rows, panel_width, true, None).into(),
                    ],
                );
                set_gap(&mut side, area);
                side.set_attr("data-print-side", if seg_start == 0 { "question" } else { "subquestions" });
                source.children.insert(seg_start, side.into());
                return Ok(());
            }
        }
        source.children.insert(
            insert_at,
            panel_centered(figures, &rows, area.width_mm).into(),
        );
        return Ok(());
    }
    detach(source, &figures, &["print-layout-right", "print-layout-side", "print-layout-wrap", "print-text", "print-figures", "print-figure-line"]);
    let hints = &question["print_layout"];
    let force_bottom = matches!(hints["layout"].as_str(), Some("bottom" | "text")) || hints["figure_flow"] == "row";
    let panel_width = sizes.iter().map(|s| s.0).sum::<f64>() + FIGURE_GAP_MM * sizes.len().saturating_sub(1) as f64;
    let units = figures.iter().map(figure_horizontal_units).collect::<Vec<_>>();
    let rows = spread_figure_rows_mm(&sizes, &units, area.width_mm)?;

    // A table and its diagram share a stage, but need not force all following
    // questions into a narrow text column. Keep the table at its reading point.
    let tables = source.children.iter().enumerate().filter_map(|(i,c)| c.element().filter(|n| n.tag=="table").map(|n|(i,n))).collect::<Vec<_>>();
    // An answer uses its measured drawing size throughout. The question-only
    // table/chart candidate may enlarge an automatic chart to the table height.
    if number > 0 && !force_bottom && figures.len()==1 && tables.len()==1 {
        let (index, table) = tables[0];
        if let Some(widths) = super::super::table_layout::widths(table, area.width_mm) {
            let table_width = widths.iter().sum::<f64>()+1.;
            if let Some(table_height)=super::super::table_layout::height_mm(table, table_width, metrics)
                .filter(|_|table_width + panel_width + area.side_gap_mm <= area.width_mm) {
                let mut figures=figures;
                let available=area.width_mm-table_width-area.side_gap_mm;
                if figures[0].attr("data-print-auto-width")==Some("true") {
                    let role=figures[0].attr("data-print-role").unwrap_or("diagram");
                    let maximum=super::super::figure_size::figure_height_limit(role,super::super::figure_size::panel_grid_from_attrs(&figures[0]));
                    let long_limit=if role=="flowchart"{2.*super::super::figure_size::default_width(&kind,role,figures[0].attr("data-print-complexity"))?}else{f64::INFINITY};
                    let scale=(table_height/sizes[0].1).min(available/sizes[0].0).min(maximum/sizes[0].1).min(long_limit/sizes[0].0.max(sizes[0].1)).max(1.);
                    sizes[0].0*=scale;sizes[0].1*=scale;
                    super::super::figure_size::set_figure_width(&mut figures[0],sizes[0].0);
                }
                let chart = panel(figures, &[sizes.clone()], sizes[0].0, true, None);
                let mut paired = wrapper("print-layout-side", vec![wrapper("print-text", vec![source.children[index].clone()]).into(), chart.into()]);
                set_gap(&mut paired, area);
                paired.set_attr("data-print-side", "table");
                paired.set_attr("data-print-text-width-mm", general_six(table_width));
                source.children[index] = paired.into();
                return Ok(());
            }
        }
    }

    let full_text = measured_text(source,area.width_mm,question,number,metrics);
    let available = area.width_mm - panel_width - area.side_gap_mm;
    let start = source.children.iter().position(|child|child.element().is_some_and(super::super::subquestions::starts));
    let mut candidates = vec![];
    if !force_bottom && available >= area.min_solution_prose_mm && rows.len()==1 {
        for split in [Some(0), start.filter(|n| *n>0)].into_iter().flatten() {
            let head=Node{tag:"root".into(),attrs:vec![],children:source.children[..split].to_vec()};
            let tail=Node{tag:"root".into(),attrs:vec![],children:source.children[split..].to_vec()};
            let lead=if split==0 { Some(0.) } else { measured_text(&head,area.width_mm,question,number,metrics) };
            let head_wraps=if split==0 {
                true
            } else {
                let narrow_lead=measured_text(&head,available-2.,question,number,metrics);
                matches!((lead,narrow_lead),(Some(full),Some(narrow)) if narrow>full+0.1)
            };
            if head_wraps && let (Some(lead),Some(text))=(lead,measured_text(&tail,available-2.,question,if split==0{number}else{0},metrics)) {
                let occupied=lead+text.max(height(&rows));
                let baseline=full_text.map(|text|text+height(&rows)+FIGURE_VERTICAL_GAP_MM);
                if hints["layout"]=="right" && split==0 || baseline.is_some_and(|base|occupied+0.5<base) {
                    candidates.push((occupied,split));
                }
            }
        }
    }
    candidates.sort_by(|a,b|rounded(a.0).total_cmp(&rounded(b.0)).then_with(||b.1.cmp(&a.1)));
    if let Some((_,split))=candidates.first().copied() {
        let tail=source.children.split_off(split);
        let mut side=wrapper("print-layout-right",vec![wrapper("print-text",tail).into(),panel(figures,&rows,panel_width,true,None).into()]);
        set_gap(&mut side, area);
        side.set_attr("data-print-side",if split==0{"question"}else{"subquestions"});
        source.children.push(side.into());
    } else {
        source.children.push(panel(figures,&rows,area.width_mm,false,None).into());
    }
    Ok(())
}

fn measured_text(source:&Node,width:f64,question:&Value,number:usize,metrics:&impl PrintMetrics)->Option<f64>{
    let mut tree=source.clone();
    if number>0 {
        if let Some(p)=tree.children.iter_mut().filter_map(Tree::element_mut).find(|p|p.tag=="p") {
            p.children.insert(0,Tree::Text(format!("{number}. {}",question["score"].as_f64().map_or(String::new(),|score|format!("（{score}分）")))));
        }
    }
    text_height_mm(&tree,width,metrics)
}
