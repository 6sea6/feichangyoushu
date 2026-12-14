//! Candidate layouts for a continuous question. Classroom pages do not bind it.
use super::*;

pub(super) fn arrange(source: &mut Node, question: &Value, number: usize, metrics: &impl PrintMetrics, area: super::super::FigureArea) -> Result<(), String> {
    let kind = crate::export_input::question_type(question);
    loose(source, false, &kind)?;
    let mut figures = vec![]; collect(source, false, &mut figures);
    if figures.is_empty() { return Ok(()); }
    let Some(mut sizes) = sizes(&figures, metrics, area.width_mm) else { return Ok(()); };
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
