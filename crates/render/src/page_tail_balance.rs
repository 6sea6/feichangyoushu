//! Page-wide automatic picture trials. Every candidate starts from a checkpoint.
use super::*;
use std::collections::HashMap;

#[cfg_attr(test, derive(Debug, PartialEq))]
struct View{pages:usize,questions:Vec<[usize;3]>,body_clearance:Vec<f64>,pictures:Vec<usize>,blank:Vec<(usize,f64,bool)>,last_used_mm:f64}
pub(super) struct InlineMetrics<'a, M: PrintMetrics + ?Sized>(pub(super) &'a M);
impl<M: PrintMetrics + ?Sized> PrintMetrics for InlineMetrics<'_, M> {
    fn text_width_pt(&self, text: &str, font: f64) -> Option<f64> { self.0.text_width_pt(text, font) }
    fn styled_text_width_pt(&self, text: &str, font: f64, bold: bool, italic: bool) -> Option<f64> {
        self.0.styled_text_width_pt(text, font, bold, italic)
    }
    fn char_width_pt(&self, ch: char, font: f64, bold: bool, italic: bool) -> Option<f64> {
        self.0.char_width_pt(ch, font, bold, italic)
    }
    fn text_height_pt(&self, text: &str, font: f64) -> Option<f64> { self.0.text_height_pt(text, font) }
    fn text_height_with_baseline_pt(&self, text: &str, font: f64) -> Option<f64> {
        self.0.text_height_with_baseline_pt(text, font)
    }
    fn char_height_pt(&self, ch: char, font: f64, with_baseline: bool) -> Option<f64> {
        self.0.char_height_pt(ch, font, with_baseline)
    }
    fn math_size_pt(&self, node: &export_tree::Node, font: f64) -> Option<(f64, f64)> { self.0.math_size_pt(node, font) }
    fn math_ast_size_pt(
        &self,
        ast_hash: u64,
        build_node: &mut dyn FnMut() -> Option<export_tree::Node>,
        font: f64,
    ) -> Option<(f64, f64)> {
        self.0.math_ast_size_pt(ast_hash, build_node, font)
    }
    fn office_math_size_pt(&self, node: &export_tree::Node, font: f64) -> Option<(f64, f64)> {
        self.0.office_inline_math_size_pt(node, font)
    }
    fn office_math_ast_size_pt(
        &self,
        ast_hash: u64,
        build_node: &mut dyn FnMut() -> Option<export_tree::Node>,
        font: f64,
    ) -> Option<(f64, f64)> {
        self.0.office_inline_math_ast_size_pt(ast_hash, build_node, font)
    }
    fn office_inline_math_size_pt(&self, node: &export_tree::Node, font: f64) -> Option<(f64, f64)> {
        self.0.office_inline_math_size_pt(node, font)
    }
    fn office_inline_math_ast_size_pt(
        &self,
        ast_hash: u64,
        build_node: &mut dyn FnMut() -> Option<export_tree::Node>,
        font: f64,
    ) -> Option<(f64, f64)> {
        self.0.office_inline_math_ast_size_pt(ast_hash, build_node, font)
    }
    fn image_size_px(&self, source: &str) -> Option<(f64, f64)> { self.0.image_size_px(source) }
}
pub(super) fn audit(d:&ExportDocument,m:&(impl PrintMetrics + ?Sized))->Value{
    let metrics = InlineMetrics(m);
    let m = &metrics;
    let target_mm = d.layout_spec.page_tail_target_mm;
    let profiles = [true, false].map(|office| view(d, m, office, SAFE_BOTTOM).map(|v| {
        let app = measure_appendix_section(d, m, office, SAFE_BOTTOM, d.answer_appendix_spacing_reduction, true);
        let appendix_pages = app.as_ref().map_or(0, |a| a.pages);
        let mut result = json!({"profile": if office {"wps-font-budget"} else {"pdf-css-budget"},
            "front_pages": v.pages,
            "appendix_pages": appendix_pages,
            "estimated_pages": v.pages + appendix_pages,
            "body_split_count": v.questions.iter().filter(|q| q[0] != q[1]).count(),
            "picture_count": v.pictures.len()});
        if let Some(a) = &app {
            result["appendix_last_used_mm"] = a.last_used_mm.into();
            result["appendix_spacing_reduction"] = d.answer_appendix_spacing_reduction.into();
        }
        if crate::layout_engine::detailed_report() {
            result["question_pages"] = v.questions.into();
            result["question_body_clearance_mm"] = v.body_clearance.into();
            result["picture_pages"] = v.pictures.into();
            result["nonfinal_page_tails"] = v.blank.iter().map(|(page,blank,short)|json!({"page":page,"blank_mm":blank,"short_question_tail":short,"review":*short&&*blank>target_mm})).collect::<Vec<_>>().into();
            if let Some(a) = &app {
                result["appendix_nonfinal_blanks"] = a.nonfinal_blanks.iter().map(|(page, blank)| json!({"page": page, "blank_mm": blank})).collect::<Vec<_>>().into();
            }
        }
        result
    }));
    json!({"estimated_geometry":true,"actual_render_verified":false,"profiles":profiles})
}

struct AppendixView {
    pages: usize,
    last_used_mm: f64,
    nonfinal_blanks: Vec<(usize, f64)>,
}

fn is_splittable_appendix_layout(table: &crate::Table) -> bool {
    if table.role != TableRole::Layout
        || table.caption.is_some()
        || crate::box_contract::row_cant_split(table.role)
        || table.columns_mm.len() != 3
        || table.rows.len() != 1
        || table.rows[0].len() != 3
        || !table.rows[0][1].content.is_empty()
        || !table.rows[0]
            .iter()
            .all(|c| c.row_span == 1 && c.column_span == 1)
    {
        return false;
    }
    let left = &table.rows[0][0].content;
    let right = &table.rows[0][2].content;
    if left.len() < 2 || right.is_empty() {
        return false;
    }
    let left_pure = left
        .iter()
        .all(|b| matches!(b, Block::Paragraph { .. } | Block::CalcStep { .. } | Block::Formula { .. }));
    let right_pure_panel = right.iter().all(|b| match b {
        Block::Figure { .. } | Block::Caption { .. } => true,
        Block::Table { value } => value.role == TableRole::Figures && value.caption.is_none(),
        _ => false,
    });
    left_pure && right_pure_panel
}

fn measure_splittable_layout_units(
    table: &crate::Table,
    reduction: u8,
    m: &(impl PrintMetrics + ?Sized),
    spec: &PrintLayoutSpec,
) -> Option<Vec<Unit>> {
    let spacing = Spacing::reduced(reduction, true);
    let cell_spacing = Spacing {
        side_panel: true,
        right_figure_leading: 0.,
        ..spacing
    };
    let padding = measured_cell_horizontal_inset_mm(table, true);
    let left_w = table.columns_mm[0] - padding;
    let right_w = table.columns_mm[2] - padding;
    let reader = Reader(m, true);

    // Measure right figure panel height & picture count identically to page_fit.rs.
    let right_cell = &table.rows[0][2].content;
    let right_units = blocks_with_cell_leading_and_spec(
        right_cell,
        right_w,
        cell_spacing,
        1.0,
        &reader,
        false,
        0.,
        spec,
        None,
    )?;
    if right_units.iter().any(|u| u.page_break) {
        return None;
    }
    let (mut right_h, mut rgap) = (0.0f64, 0.0f64);
    for u in &right_units {
        if u.space {
            rgap = rgap.max(u.height);
        } else {
            right_h += rgap + u.height;
            rgap = 0.;
        }
    }
    if office_cell_retains_trailing_gap(table, 0) {
        right_h += rgap;
    }
    if right_cell
        .last()
        .is_some_and(|b| matches!(b, Block::Table { value } if value.role != TableRole::Options))
    {
        right_h += PT_MM / 20.;
    }
    let right_pics: usize = right_units.iter().map(|u| u.pictures).sum();

    // Measure each left block cleanly, preserving inter-block gap collapse and final trailing gap.
    let left_cell = &table.rows[0][0].content;
    let mut left_parts: Vec<(f64, f64, bool)> = Vec::with_capacity(left_cell.len());
    for block in left_cell {
        let bu = blocks_with_cell_leading_and_spec(
            std::slice::from_ref(block),
            left_w,
            cell_spacing,
            1.0,
            &reader,
            false,
            0.,
            spec,
            None,
        )?;
        if bu.iter().any(|u| u.page_break) {
            return None;
        }
        let (mut bh, mut bgap) = (0.0f64, 0.0f64);
        let mut has_keep = false;
        for u in &bu {
            if u.space {
                bgap = bgap.max(u.height);
            } else {
                bh += bgap + u.height;
                bgap = 0.;
                has_keep |= u.keep_next;
            }
        }
        left_parts.push((bh, bgap, has_keep));
    }

    // First indivisible slice covers at least the right figure panel height (and any keep_next chain).
    let mut first_end = 0usize;
    let mut acc_h = 0.0f64;
    let mut pending_gap = 0.0f64;
    while first_end < left_parts.len() {
        let (bh, bgap, has_keep) = left_parts[first_end];
        acc_h += pending_gap + bh;
        pending_gap = bgap;
        first_end += 1;
        if acc_h >= right_h && !has_keep {
            break;
        }
    }

    let mut out = Vec::new();
    let mut first_h = acc_h.max(right_h) + data_row_vertical_padding_mm(table.role);
    if first_end == left_parts.len() && office_cell_retains_trailing_gap(table, 0) {
        first_h += pending_gap;
    }
    if first_h > 0. {
        out.push(Unit::with_pictures(first_h, right_pics));
    }
    for idx in first_end..left_parts.len() {
        let (bh, bgap, _) = left_parts[idx];
        let mut h = pending_gap + bh;
        pending_gap = bgap;
        if idx + 1 == left_parts.len() && office_cell_retains_trailing_gap(table, 0) {
            h += pending_gap;
        }
        if h > 0. {
            out.push(Unit::body(h, false));
        }
    }
    Some(out)
}

fn measure_appendix_section_inner(
    d: &ExportDocument,
    m: &(impl PrintMetrics + ?Sized),
    office: bool,
    bottom: f64,
    reduction: u8,
    allow_split_layout: bool,
) -> Option<AppendixView> {
    if !d.has_appendix() || d.answer_appendix.is_empty() {
        return None;
    }
    let spec = &d.layout_spec;
    let usable = spec.usable_height_mm();
    let body_width = spec.body_width_mm();
    let heading_inlines = [Inline::StyledText {
        text: "参考答案".into(),
        formatting: crate::TextFormatting { bold: true, ..Default::default() },
    }];
    let heading_h: f64 = reader_lines(
        &heading_inlines,
        body_width,
        spec.body_font_pt,
        &Reader(m, office),
        false,
        office,
    )?
    .iter()
    .sum();
    let mut heading_unit = Unit::body(heading_h, false);
    heading_unit.keep_next = true;
    let after_gap = Unit::space(f64::from(crate::layout_spec::SECTION_AFTER_PT) * PT_MM);
    let body_units = if allow_split_layout && office {
        let mut units = Vec::new();
        let blocks = &d.answer_appendix;
        let mut i = 0;
        while i < blocks.len() {
            if let Block::Table { value } = &blocks[i]
                && is_splittable_appendix_layout(value)
            {
                units.extend(measure_splittable_layout_units(value, reduction, m, spec)?);
                i += 1;
            } else {
                let start = i;
                while i < blocks.len()
                    && !matches!(&blocks[i], Block::Table { value } if is_splittable_appendix_layout(value))
                {
                    i += 1;
                }
                units.extend(measured_blocks_with_spec(
                    &blocks[start..i],
                    body_width,
                    reduction,
                    1.0,
                    office,
                    m,
                    0.,
                    false,
                    spec,
                )?);
            }
        }
        units
    } else {
        measured_blocks_with_spec(
            &d.answer_appendix,
            body_width,
            reduction,
            1.0,
            office,
            m,
            0.,
            false,
            spec,
        )?
    };
    let mut all_units = Vec::with_capacity(body_units.len() + 2);
    all_units.push(heading_unit);
    all_units.push(after_gap);
    all_units.extend(body_units);
    coalesce_keep_next(&mut all_units, usable - SAFE_BOTTOM);
    let mut c = Cursor { page: 1, used: 0., space: 0., known: true };
    let mut nonfinal_blanks = Vec::new();
    for u in all_units {
        let before = c;
        c.advance_in_page(&[u], usable, bottom)?;
        if c.page > before.page && !u.page_break {
            nonfinal_blanks.push((before.page, (usable - bottom - before.used).max(0.)));
        }
    }
    Some(AppendixView {
        pages: c.page,
        last_used_mm: c.used,
        nonfinal_blanks,
    })
}

fn office_body_line_pitch_mm(
    spec: &PrintLayoutSpec,
    m: &(impl PrintMetrics + ?Sized),
) -> f64 {
    let sample = [crate::Inline::Text {
        text: "正文".into(),
        style: crate::TextStyle::Normal,
    }];
    let line_h = crate::page_fit::reader_lines_with_spacing(
        &sample,
        spec.body_width_mm(),
        spec.body_font_pt,
        &Reader(m, true),
        false,
        true,
        spec.normal_line_spacing,
    )
    .and_then(|lines| lines.into_iter().next())
    .unwrap_or_else(|| {
        m.text_height_pt("国Ag", spec.body_font_pt)
            .unwrap_or(spec.body_font_pt)
            * spec.normal_line_spacing
            * PT_MM
    });
    line_h + Spacing::reduced(0, true).paragraph_mm
}

fn measure_appendix_section(
    d: &ExportDocument,
    m: &(impl PrintMetrics + ?Sized),
    office: bool,
    bottom: f64,
    reduction: u8,
    allow_split_guard: bool,
) -> Option<AppendixView> {
    let base = measure_appendix_section_inner(d, m, office, bottom, reduction, false)?;
    if !allow_split_guard || !office {
        return Some(base);
    }
    if let Some(split) = measure_appendix_section_inner(d, m, office, bottom, reduction, true)
        && split.pages < base.pages
    {
        let spec = &d.layout_spec;
        let usable = spec.usable_height_mm();
        let line_mm = office_body_line_pitch_mm(spec, m);
        let margin_left = usable - bottom - split.last_used_mm;
        let needed_margin = f64::from(split.pages.saturating_sub(1) as u32) * line_mm;
        if margin_left >= needed_margin {
            return Some(split);
        }
    }
    Some(base)
}
fn view(d:&ExportDocument,m:&(impl PrintMetrics + ?Sized),office:bool,bottom:f64)->Option<View>{
    replay(d,m,office,bottom,&Fragments::new(d),None,None,&mut 0)
}

struct Fragments<'a> {
    flows: FlowIndex<'a>,
    items: Vec<Entry>,
}
impl<'a> Fragments<'a> {
    fn new(d: &'a ExportDocument) -> Self {
        let flows = FlowIndex::new(d);
        let mut items = Vec::new();
        for e in indexed_entries(d, &flows) {
            if d.questions[e.first].keep_figure_group || flows.starts[e.first].is_some() {
                items.push(e);
            } else {
                items.extend((e.first..e.end).map(|first| Entry { first, end:first+1 }));
            }
        }
        Self { flows, items }
    }
}

#[derive(Clone, Copy)]
struct Checkpoint {
    cursor: Cursor,
    last_short: bool,
    trailing_after: f64,
    pictures: usize,
    blanks: usize,
}

fn replay(d:&ExportDocument,m:&(impl PrintMetrics + ?Sized),office:bool,bottom:f64,
    fragments:&Fragments, resume:Option<(usize, &View, Checkpoint)>,
    mut capture:Option<(usize, &mut Option<Checkpoint>)>, count:&mut usize)->Option<View>{
    let usable = d.layout_spec.usable_height_mm();
    let mut v=View{pages:0,questions:vec![[0;3];d.questions.len()],body_clearance:vec![0.;d.questions.len()],pictures:vec![],blank:vec![],last_used_mm:0.};
    let (offset,mut c,mut last_short,mut trailing_after) = if let Some((offset,base,state)) = resume {
        let end = fragments.items[offset].first;
        v.questions[..end].copy_from_slice(&base.questions[..end]);
        v.body_clearance[..end].copy_from_slice(&base.body_clearance[..end]);
        v.pictures.extend_from_slice(&base.pictures[..state.pictures]);
        v.blank.extend_from_slice(&base.blank[..state.blanks]);
        (offset,state.cursor,state.last_short,state.trailing_after)
    } else {
        (0,initial(d,m)?[usize::from(!office)],false,0.)
    };
    for (i,&e) in fragments.items.iter().enumerate().skip(offset) {
        if let Some((at,slot)) = &mut capture && i == *at {
            **slot = Some(Checkpoint { cursor:c,last_short,trailing_after,pictures:v.pictures.len(),blanks:v.blank.len() });
        }
        *count += 1;
        let start=c;let mut body=c;let mut first=None;
        for u in measure_indexed(d,e,office,m,false,false,Some(&fragments.flows))?{body.advance_in_page(&[u],usable,bottom)?;if !u.space&&!u.page_break{first.get_or_insert(body.page);}}
        for u in measure_indexed(d,e,office,m,true,false,Some(&fragments.flows))?{
            let before=c;v.pictures.extend(c.advance_in_page(&[u],usable,bottom)?);
            if c.page>before.page&&!u.page_break{v.blank.push((before.page,(usable-bottom-before.used+trailing_after).max(0.),last_short));}
            if !u.space&&!u.page_break{last_short=d.questions[e.end-1].kind!=crate::QuestionKind::Solution&&d.questions[e.end-1].answer_lines==0;trailing_after=0.;}
        }
        for index in e.first..e.end {
            v.questions[index]=[first.unwrap_or(start.page),body.page,c.page];
            v.body_clearance[index]=usable-body.used;
        }
        let last = &d.questions[e.end - 1];
        if office && !last.trim_figure_tail && fragments.flows.starts[e.first].is_none()
            && matches!(last.blocks.last(), Some(Block::Table { value }) if value.uses_figure_rows()) {
            // A caption's paragraph-after occupies its Word table cell. It
            // still counts as visible page-tail white space below the text.
            trailing_after = Spacing::reduced(last.spacing_reduction, office).figure_after;
        }
    }
    v.pages=c.page;v.last_used_mm=c.used;Some(v)
}
/// Compare near-boundary placements in both readers. The last page and
/// intentional solution work space carry no decorative whitespace penalty.
pub(super) struct BoundaryViews([View; 2]);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
pub(super) struct BoundaryScore {
    pages: usize,
    separated: usize,
    body_end_page_sum: usize,
    adjacent_excess_squared: u64,
    shrink_percent: u8,
    spacing_reduction: u8,
    changed_placement: bool,
}

impl BoundaryViews {
    pub(super) fn measure(d: &ExportDocument, m: &(impl PrintMetrics + ?Sized)) -> Option<Self> {
        Some(Self([view(d, m, true, SAFE_BOTTOM)?, view(d, m, false, SAFE_BOTTOM)?]))
    }

    pub(super) fn score(&self, baseline: &Self, owner: usize, targets: [usize; 2],
        target_mm: f64, scale: u8, reduction: u8, changed: bool) -> Option<BoundaryScore> {
        let mut rank = BoundaryScore { pages: 0, separated: 0, body_end_page_sum: 0,
            adjacent_excess_squared: 0, shrink_percent: 100 - scale,
            spacing_reduction: reduction, changed_placement: changed };
        for (mode, (after, before)) in self.0.iter().zip(&baseline.0).enumerate() {
            if !retains(after, before) { return None; }
            let [start, body_end, _] = *after.questions.get(owner)?;
            rank.pages += after.pages;
            rank.separated += body_end - start;
            rank.body_end_page_sum += body_end;
            let adjacent_cost = |v: &View| v.blank.iter()
                .filter(|(p, _, short)| *short && (*p == targets[mode] || *p == targets[mode] + 1))
                .map(|(_, gap, _)| (gap - target_mm).max(0.0).powi(2)).sum::<f64>();
            let cost = adjacent_cost(after);
            // Pulling a whole unit up may simply transfer an even larger hole to the next page.
            if after.pages == before.pages && cost > adjacent_cost(before) + 0.01 { return None; }
            rank.adjacent_excess_squared += (cost * 100.0).round() as u64;
        }
        Some(rank)
    }
}

#[test]
fn moving_an_equal_page_count_hole_to_the_next_sheet_is_rejected() {
    let views = |gaps: [f64; 2]| BoundaryViews(std::array::from_fn(|_| View {
        pages: 3, questions: vec![[1,1,1]], body_clearance: vec![0.], pictures: vec![1],
        blank: vec![(1,gaps[0],true),(2,gaps[1],true)], last_used_mm: 0.,
    }));
    let before = views([25.,8.]);
    assert!(views([8.,35.]).score(&before,0,[1,1],5.,100,0,false).is_none());
    let better = views([12.,10.]).score(&before,0,[1,1],5.,100,0,false).unwrap();
    assert!(better < before.score(&before,0,[1,1],5.,100,0,false).unwrap());
}

fn retains(a:&View,b:&View)->bool{
    a.pages<=b.pages&&a.questions.len()==b.questions.len()&&a.questions.iter().zip(&b.questions).all(|(a,b)|(0..3).all(|i|a[i]<=b[i]))
        &&a.pictures.len()==b.pictures.len()&&a.pictures.iter().zip(&b.pictures).all(|(a,b)|a<=b)
}
fn shared_group_guard(a:&View,b:&View,e:Entry)->bool {
    a.pages<=b.pages&&a.pictures.len()==b.pictures.len()&&a.pictures.iter().zip(&b.pictures).all(|(a,b)|a<=b)
        &&a.questions.len()==b.questions.len()&&a.questions.iter().zip(&b.questions).enumerate().all(|(i,(a,q))|if (e.first..e.end).contains(&i){
            // A stray stem can join its existing image page; neither the image
            // nor any outside content may move to a later page.
            a[0]==a[1]&&a[1]<=b.questions[e.end-1][1]
        }else{(0..3).all(|j|a[j]<=q[j])})
}
pub(super) fn keep_shared_groups(d:&mut ExportDocument,m:&(impl PrintMetrics + ?Sized),office:bool)->Value {
    let mut groups=vec![];let mut rejected=vec![];
    let mut rejection_count = 0;
    if d.inline_teacher(){return json!({"groups":groups});}
    for e in entries(d) {
        let first=&d.questions[e.first];
        if !(2..=math_bank_core::print_rules::short_figure_rows::MAX_SHARED_SPAN).contains(&(e.end-e.first))||!first.figure_group_start||first.keep_figure_group||!d.questions[e.end-1].figure_group_end
            ||d.short_flows.iter().any(|f|f.first<e.end&&f.first+f.count>e.first)
            ||d.questions[e.first..e.end].iter().any(|q|q.kind==crate::QuestionKind::Solution||q.kind!=first.kind||q.flow_context!=first.flow_context||q.tail_policy!=crate::TailPolicy::AutoFigures||q.answer_lines>0||q.starts_new_page()){continue;}
        if d.questions[e.first..e.end-1].iter().any(|q|figures(&q.blocks)>0)||figures(&d.questions[e.end-1].blocks)<2{continue;}
        let before=[SAFE_BOTTOM,PHYSICAL_BOTTOM].map(|b|view(d,m,office,b));
        if before.iter().any(Option::is_none){continue;}
        d.questions[e.first].keep_figure_group=true;
        let after=[SAFE_BOTTOM,PHYSICAL_BOTTOM].map(|b|view(d,m,office,b));
        if after.iter().zip(&before).all(|(a,b)|a.as_ref().zip(b.as_ref()).is_some_and(|(a,b)|shared_group_guard(a,b,e))){groups.push(json!({"first_question":e.first+1,"last_question":e.end}));}
        else{
            rejection_count += 1;
            if crate::layout_engine::detailed_report() {
                rejected.push(json!({"first_question":e.first+1,"last_question":e.end,"profiles":after.iter().zip(&before).map(|(a,b)|a.as_ref().zip(b.as_ref()).map(|(a,b)|json!({"pages_before":b.pages,"pages_after":a.pages,"later_pictures":a.pictures.iter().zip(&b.pictures).enumerate().filter_map(|(i,(a,b))|(a>b).then_some(i+1)).collect::<Vec<_>>(),"later_outside_questions":a.questions.iter().zip(&b.questions).enumerate().filter_map(|(i,(a,b))|(!(e.first..e.end).contains(&i)&&(0..3).any(|j|a[j]>b[j])).then_some(i+1)).collect::<Vec<_>>()}))).collect::<Vec<_>>() }));
            }
            d.questions[e.first].keep_figure_group=false;
        }
    }
    let mut report = json!({"profile":if office{"word"}else{"pdf"},"groups":groups,"rejection_count":rejection_count});
    if crate::layout_engine::detailed_report() { report["rejected"] = rejected.into(); }
    report
}
fn reading_guard(a:&View,b:&View,owners:&[Option<usize>])->bool{
    retains(a,b)&&owners.len()==a.pictures.len()&&owners.iter().enumerate().all(|(i,owner)|owner.is_none_or(|owner|
        a.pictures[i].saturating_sub(a.questions[owner][0])<=b.pictures[i].saturating_sub(b.questions[owner][0])))
}
#[cfg(test)]
fn tail_cost(view: &View) -> f64 {
    tail_cost_with_target(view, PAGE_TAIL_TARGET_MM)
}
fn tail_cost_with_target(view: &View, target_mm: f64) -> f64 {
    tail_cost_excluding(view, target_mm, None)
}
fn nonfinal_space_cost(view: &View, target: f64, reserve_page: Option<usize>) -> f64 {
    view.blank.iter().filter(|(page,_,_)| Some(*page) != reserve_page)
        .map(|(_, gap, _)| (gap - target).max(0.).powi(2)).sum()
}

fn accepts_solution_tail_cost(before: &View, after: &View, target: f64, page: usize, marginal: bool) -> bool {
    // The current correction deliberately restores one line of clearance
    // around an already admitted panel. Neighboring sheets retain their guard.
    let reserve_page = marginal.then_some(page);
    nonfinal_space_cost(after, target, reserve_page) <= nonfinal_space_cost(before, target, reserve_page) + 0.01
}

// A side layout selected for both readers can save a page in one while
// producing a larger empty solution page in the other. Compare the actual
// unoccupied space after the existing writing lines in the unchanged reader.
pub(super) fn balanced_solution_reflow(before: &ExportDocument, after: &ExportDocument, m: &(impl PrintMetrics + ?Sized)) -> bool {
    let metrics = InlineMetrics(m);
    [true,false].into_iter().all(|office| {
        let Some(old) = view(before, &metrics, office, SAFE_BOTTOM) else {return false;};
        let Some(new) = view(after, &metrics, office, SAFE_BOTTOM) else {return false;};
        new.pages < old.pages || new.pages == old.pages && nonfinal_space_cost(&new,before.layout_spec.page_tail_target_mm,None)
            <= nonfinal_space_cost(&old,before.layout_spec.page_tail_target_mm,None) + 0.01
    })
}

fn tail_cost_excluding(view: &View, target_mm: f64, excluded_page: Option<usize>) -> f64 {
    view.blank
        .iter()
        .filter(|(page, _, short)| *short && Some(*page) != excluded_page)
        .map(|(_, gap, _)| (gap - target_mm).max(0.).powi(2))
        .sum()
}
#[cfg(test)]
#[test]
fn solution_tail_space_does_not_outweigh_a_short_question_page() {
    let pages = |first, second| View {
        pages: 3, questions: Vec::new(), body_clearance: Vec::new(), pictures: Vec::new(),
        blank: vec![(1, first, true), (2, second, false)], last_used_mm: 0.,
    };
    assert!(tail_cost(&pages(4.7, 36.22)) < tail_cost(&pages(6.59, 17.29)));
    assert_eq!(tail_cost(&pages(4.7, 36.22)), tail_cost(&pages(4.7, 17.29)));
}

#[test]
fn rounding_clearance_at_a_solution_entrance_does_not_displace_the_next_page_hole() {
    let budget = |current, following| View {
        pages: 3, questions: vec![[1,1,1],[2,2,2],[3,3,3]], body_clearance: vec![],
        pictures: vec![1], blank: vec![(1, current, false), (2, following, false)], last_used_mm: 0.,
    };
    let nominal = budget(0.3, 4.);
    let real_clearance = budget(6., 4.);
    assert!(accepts_solution_tail_cost(&nominal,&real_clearance,5.,1,true));
    assert!(!accepts_solution_tail_cost(&nominal,&real_clearance,5.,1,false));
    assert!(!accepts_solution_tail_cost(&nominal,&budget(6.,12.),5.,1,true));
}
fn has_text_columns(blocks: &[Block]) -> bool {
    blocks.iter().any(|block| matches!(block, Block::Table { value }
        if value.role == TableRole::Layout || value.rows.iter().flatten().any(|cell| has_text_columns(&cell.content))))
}
fn physical<'a>(d:&'a ExportDocument)->Vec<&'a crate::Figure>{
    let mut out=vec![];let flows=FlowIndex::new(d);for e in indexed_entries(d,&flows){if let Some(f)=flows.starts[e.first]{
        collect_pictures(&f.prefix,&mut out);for c in f.table.rows.iter().flatten(){collect_pictures(&c.content,&mut out);}collect_pictures(&f.suffix,&mut out);
    }else{for q in &d.questions[e.first..e.end]{collect_pictures(&q.blocks,&mut out);}}}out
}
// Keep the reading-position guard for every movable figure, including fixed widths.
fn movable_picture_owners(source: &ExportDocument) -> Vec<Option<usize>> {
    let movable: HashSet<_> = source.auto_figures.iter().map(|figure| figure.question).collect();
    source.questions.iter().enumerate().flat_map(|(index, q)| {
        std::iter::repeat_n(movable.contains(&index).then_some(index), picture_count(&q.blocks))
    }).collect()
}
fn same_images(a:&ExportDocument,b:&ExportDocument)->bool{let(a,b)=(physical(a),physical(b));a.len()==b.len()&&a.iter().zip(b).all(|(a,b)|a.png==b.png)}
fn can_adjust(d:&ExportDocument,e:Entry,automatic:&HashSet<usize>)->bool{
    (e.end == e.first + 1 || group_allows_picture_scaling(d, e)) && can_adjust_content(d,e,automatic,false)
}
fn can_adjust_content(d:&ExportDocument,e:Entry,automatic:&HashSet<usize>,allow_compacted:bool)->bool{
    d.student_front()&&d.questions[e.first..e.end].iter().all(|q|q.kind!=crate::QuestionKind::Solution&&q.tail_policy!=crate::TailPolicy::Protected&&q.answer_lines==0&&(allow_compacted||q.spacing_reduction==0&&!q.compact_spacing)&&!q.starts_new_page()&&safe_blocks(&q.blocks)&&!visible_heading(&q.blocks))
    &&d.short_flows.iter().filter(|f|f.first<e.end&&f.first+f.count>e.first).all(|f|
        f.first>=e.first&&f.first+f.count<=e.end&&(physical_count(f)==0||automatic.contains(&(f.first+f.owner_offset))&&physical_count(f)==1))
}
fn physical_count(f:&crate::ShortQuestionFlow)->usize{let mut p=vec![];collect_pictures(&f.prefix,&mut p);for c in f.table.rows.iter().flatten(){collect_pictures(&c.content,&mut p);}collect_pictures(&f.suffix,&mut p);p.len()}
fn picture_scales(d:&mut ExportDocument,first:usize,end:usize,scales:&[u8],automatic:&HashSet<usize>){
    for i in first..end{if automatic.contains(&i){scale_figures(&mut d.questions[i].blocks,f64::from(scales[i])/100.);}}
}
fn resize_columns_with_spec(bs:&mut [Block],min_prose_mm:f64,m:&(impl PrintMetrics + ?Sized))->Option<()>{
    for b in bs{if let Block::Table{value}=b{
        if value.role==TableRole::Layout&&value.columns_mm.len()==3&&value.rows.len()==1&&value.rows[0].len()==3&&value.rows[0][1].content.is_empty(){
            let mut p=vec![];collect_pictures(&value.rows[0][2].content,&mut p);
            if p.len()==1{let width=p[0].width_mm;let left=value.columns_mm.iter().sum::<f64>()-value.columns_mm[1]-width;
                let options_only=value.rows[0][0].content.iter().all(|b|matches!(b,Block::Table{value}if value.role==TableRole::Options));
                if !options_only&&(left<min_prose_mm||width>80.){return None;}
                value.columns_mm[0]=left;value.columns_mm[2]=width;
                for b in &mut value.rows[0][0].content{if let Block::Table{value}=b{if value.role==TableRole::Options{*value=crate::short_flow::resize_options(value,left,m)?;}}}
                for b in &mut value.rows[0][2].content{if let Block::Table{value}=b{if value.role==TableRole::Figures&&value.columns_mm.len()==1{value.columns_mm[0]=width;}}}
            }
        }
        for cell in value.rows.iter_mut().flatten(){resize_columns_with_spec(&mut cell.content,min_prose_mm,m)?;}
    }}Some(())
}
fn rebuild_cached(
    d:&mut ExportDocument,
    source:&ExportDocument,
    first:usize,
    end:usize,
    scales:&[u8],
    flow_cache:&mut HashMap<(usize, Vec<u8>), Option<crate::ShortQuestionFlow>>,
    m:&(impl PrintMetrics + ?Sized),
)->Option<()>{
    let fs=source.short_flows.iter().enumerate().filter(|(_,f)|f.first<end&&f.first+f.count>first).map(|(idx,f)|(idx,f.clone())).collect::<Vec<_>>();
    d.short_flows.retain(|f|f.first>=end||f.first+f.count<=first);
    for (idx, f) in fs{
        if physical_count(&f)==0{d.short_flows.push(f);continue;}
        let key = (idx, scales[f.first..f.first+f.count].to_vec());
        let cached = if let Some(existing) = flow_cache.get(&key) {
            existing.clone()
        } else {
            let built = if physical_count(&f)>1 {
                super::super::figure_choices::rebuild_pair(d,&f,m)
            } else {
                crate::short_flow::candidate_including(d,f.first+f.owner_offset,f.first,f.first+f.count,f.first+f.count,m)
            }
            .filter(|next| next.first >= f.first && next.first + next.count <= f.first + f.count);
            flow_cache.insert(key, built.clone());
            built
        };
        d.short_flows.push(cached?);
    }
    d.short_flows.sort_by_key(|f|f.first);Some(())
}
fn rebuild(d:&mut ExportDocument,source:&ExportDocument,first:usize,end:usize,m:&(impl PrintMetrics + ?Sized))->Option<()>{
    let fs=source.short_flows.iter().filter(|f|f.first<end&&f.first+f.count>first).cloned().collect::<Vec<_>>();
    d.short_flows.retain(|f|f.first>=end||f.first+f.count<=first);
    for f in fs{
        if physical_count(&f)==0{d.short_flows.push(f);continue;}
        let next=if physical_count(&f)>1{super::super::figure_choices::rebuild_pair(d,&f,m)?}else{crate::short_flow::candidate_including(d,f.first+f.owner_offset,f.first,f.first+f.count,f.first+f.count,m)?};
        if next.first<f.first||next.first+next.count>f.first+f.count{return None;}
        d.short_flows.push(next);
    }
    d.short_flows.sort_by_key(|f|f.first);Some(())
}
fn trial(
    clones:&mut usize,
    source:&ExportDocument,
    first:usize,
    end:usize,
    scales:&[u8],
    gaps:&[u8],
    automatic:&HashSet<usize>,
    flow_cache:&mut HashMap<(usize, Vec<u8>), Option<crate::ShortQuestionFlow>>,
    m:&(impl PrintMetrics + ?Sized),
)->Option<ExportDocument>{
    let min_prose = source.layout_spec.min_side_prose_mm;
    *clones += 1;
    let mut d=source.clone();picture_scales(&mut d,first,end,scales,automatic);
    for i in first..end{if automatic.contains(&i){resize_columns_with_spec(&mut d.questions[i].blocks,min_prose,m)?;}}
    for i in first..end{if !source.short_flows.iter().any(|f|f.first<=i&&i<f.first+f.count){d.questions[i].spacing_reduction=gaps[i];}}
    rebuild_cached(&mut d,source,first,end,scales,flow_cache,m)?;same_images(source,&d).then_some(d)
}
const MODES: [(f64,bool);4] = [(SAFE_BOTTOM,true),(SAFE_BOTTOM,false),(PHYSICAL_BOTTOM,true),(PHYSICAL_BOTTOM,false)];

struct JointBaseline {
    prefix: Vec<Entry>,
    views: Vec<(View, Option<Checkpoint>)>,
}

impl JointBaseline {
    fn measure(d:&ExportDocument,m:&(impl PrintMetrics + ?Sized),restart:usize,count:&mut usize)->Option<Self> {
        let fragments = Fragments::new(d);
        let offset = fragments.items.partition_point(|e| e.end <= restart);
        let views = MODES.into_iter().map(|(bottom,office)| {
            let mut state = None;
            let view = replay(d,m,office,bottom,&fragments,None,Some((offset,&mut state)),count)?;
            Some((view,state))
        }).collect::<Option<_>>()?;
        Some(Self { prefix:fragments.items[..offset].to_vec(),views })
    }

    fn guarded(&self,d:&ExportDocument,m:&(impl PrintMetrics + ?Sized),target:usize,
        owners:&[Option<usize>],full:bool,count:&mut usize)->bool {
        let fragments = Fragments::new(d);
        let offset = self.prefix.len();
        let reuse = !full && offset > 0 && fragments.items.len() > offset
            && self.prefix.iter().zip(&fragments.items).all(|(a,b)| a.first==b.first && a.end==b.end);
        let mut improved = false;
        let mut safe = true;
        for ((bottom,office),(b,state)) in MODES.into_iter().zip(&self.views) {
            let resume = state.filter(|_| reuse).map(|s| (offset,b,s));
            let Some(a) = replay(d,m,office,bottom,&fragments,resume,None,count) else {return false;};
            safe &= reading_guard(&a,b,owners);
            improved |= a.pictures.iter().zip(&b.pictures).any(|(a,b)|a<b)
                || a.questions[..=target].iter().zip(&b.questions).any(|(a,b)|a[1]<b[1]);
        }
        safe && improved
    }
}
#[cfg(test)]
pub(super) fn assert_prefix_equivalence(
    source: &ExportDocument, candidate: &ExportDocument, restart: usize, m: &impl PrintMetrics,
) {
    let baseline = JointBaseline::measure(source, m, restart, &mut 0).unwrap();
    let fragments = Fragments::new(candidate);
    let offset = baseline.prefix.len();
    assert!(offset > 0);
    for ((bottom, office), (base, state)) in MODES.into_iter().zip(&baseline.views) {
        let mut count = 0;
        let resumed = replay(candidate, m, office, bottom, &fragments,
            Some((offset, base, state.unwrap())), None, &mut count);
        assert_eq!(count, fragments.items.len() - offset);
        assert_eq!(resumed.unwrap(), view(candidate, m, office, bottom).unwrap());
    }
}

fn alternative(clones:&mut usize,source:&ExportDocument,original:&ExportDocument,first:usize,end:usize,m:&(impl PrintMetrics + ?Sized),automatic:&HashSet<usize>)->Option<ExportDocument>{
    let min_prose = source.layout_spec.min_side_prose_mm;
    let max_red = source.layout_spec.max_spacing_reduction_pct;
    let min_scale = source.layout_spec.auto_picture_scale_range.0;
    *clones += 1;
    let mut d=source.clone();d.questions[first..end].clone_from_slice(&original.questions[first..end]);
    d.short_flows.retain(|f|f.first>=end||f.first+f.count<=first);
    d.auto_figures=original.auto_figures.iter().filter(|a|a.question>=first&&a.question<end).cloned().collect();
    if d.auto_figures.is_empty(){return None;}
    for (offset,q)in d.questions[first..end].iter_mut().enumerate(){q.figure_group_start=false;q.figure_group_end=false;q.spacing_reduction=max_red;if automatic.contains(&(first+offset)){scale_figures(&mut q.blocks,f64::from(min_scale)/100.);resize_columns_with_spec(&mut q.blocks,min_prose,m)?;}}
    d.figure_choices_done=false;super::super::figure_choices::select_scope(&mut d,m,first,end)?;
    // Outside the window is immutable, including previously successful fits.
    d.questions[..first].clone_from_slice(&source.questions[..first]);d.questions[end..].clone_from_slice(&source.questions[end..]);
    same_images(source,&d).then_some(d)
}
// A reselection may regroup questions. Keep only checkpoints whose group and
// full input prefix still precede the edited window.
fn invalidate_joint_prefix(d: &ExportDocument, first: usize, es: &mut Vec<Entry>, history: &mut Vec<PageEntry>) {
    let next = entries(d);
    let unchanged = es.iter().zip(&next).take_while(|(old, new)|
        old.first == new.first && old.end == new.end && old.end <= first).count();
    // A short flow reads its following question to decide the trailing gap.
    // Replay the adjacent checkpoint even if its own group bounds survived.
    history.truncate(unchanged.saturating_sub(1));
    *es = next;
}

pub(super) fn recover(d:&mut ExportDocument,m:&(impl PrintMetrics + ?Sized),automatic:&HashSet<usize>,original:Option<&ExportDocument>,progress:&mut dyn FnMut(usize,usize))->JointPass{
    let mut reserved = Vec::new();
    let mut changes=vec![];let mut rejected=vec![];
    if d.inline_teacher(){return JointPass { report: json!({"adjustments":changes,"replayed_items":0,"candidate_clones":0,"full_reviews":0}), reserved };}
    let min_prose = d.layout_spec.min_side_prose_mm;
    let max_red = d.layout_spec.max_spacing_reduction_pct;
    let min_scale = d.layout_spec.auto_picture_scale_range.0;
    // Preserve the existing scope: free short-question diagrams have a stem
    // relationship; long solution/material sequences still paginate naturally.
    let owners=original.unwrap_or(d).questions.iter().enumerate().flat_map(|(i,q)|{let mut p=vec![];collect_pictures(&q.blocks,&mut p);std::iter::repeat_n((automatic.contains(&i)&&q.kind!=crate::QuestionKind::Solution).then_some(i),p.len())}).collect::<Vec<_>>();
    let mut entry_visits = 0;
    let mut candidate_count = 0;
    let mut replayed_items = 0;
    let mut candidate_clones = 0;
    let mut full_reviews = 0;
    let mut guard_rejections = 0;
    let mut exhausted_count = 0;
    for round in 0..2{
        let mut changed=false;let mut at=0;
        let Some(header) = initial(d, m) else { break; };
        let mut es = entries(d);
        let mut history: Vec<PageEntry> = Vec::new();
        while at < es.len() {
            let e = es[at];
            progress(e.first, d.questions.len());
            while history.len() <= at {
                let cursor = history.last().map_or(header, |prior| prior.end);
                entry_visits += 1;
                let Some(record) = page_entry_with_bottom(d, es[history.len()], cursor, m, PHYSICAL_BOTTOM) else {
                    return JointPass { report: json!({"adjustments":changes,"entry_visits":entry_visits,"reason":"unknown-geometry","replayed_items":replayed_items,"candidate_clones":candidate_clones,"full_reviews":full_reviews}), reserved };
                };
                history.push(record);
            }
            let r=history[at];
            if !can_adjust(d,e,automatic)||!(0..2).any(|mode|r.body_end[mode].page>r.before[mode].page&&r.before[mode].used>0.){at+=1;continue;}
            let allowed=es.iter().map(|e|can_adjust(d,*e,automatic)).collect::<Vec<_>>();
            let begin=page_begin(d,&es,&history,&allowed,at,true);let first=es[begin].first;
            // Invalidate one whole adjacent entry, even when split into fragments.
            let restart = es[begin.saturating_sub(1)].first;
            let Some(before)=JointBaseline::measure(d,m,restart,&mut replayed_items) else {break;};
            let mut source=d.clone();
            let mut feasible = |candidate: &ExportDocument| {
                candidate_count += 1;
                let accepted = before.guarded(candidate,m,e.end-1,&owners,false,&mut replayed_items);
                if !accepted { guard_rejections += 1; }
                accepted
            };
            let mut flow_cache: HashMap<(usize, Vec<u8>), Option<crate::ShortQuestionFlow>> = HashMap::new();
            let mut scales=vec![100;d.questions.len()];let mut gaps=vec![0;d.questions.len()];gaps[first..e.end].fill(max_red);
            let mut accepted=None;
            let mut reselected=false;
            for scale in (min_scale..100).rev(){
                scales[first..e.end].fill(scale);
                let Some(candidate)=trial(&mut candidate_clones,&source,first,e.end,&scales,&gaps,automatic,&mut flow_cache,m)else{continue;};
                if feasible(&candidate){accepted=Some(candidate);break;}
            }
            if accepted.is_none(){
                if let Some(candidate)=original.and_then(|o|alternative(&mut candidate_clones,&source,o,first,e.end,m,automatic)).filter(&mut feasible){
                    // Preserve the cap-seeded physical layout unless a complete
                    // original-size reconstruction is proven equally safe.
                    candidate_clones += 1;
                    let mut natural=candidate.clone();
                    let restored=restore_picture_sizes(&source.questions[first..e.end],&mut natural.questions[first..e.end])
                        &&natural.questions[first..e.end].iter_mut().enumerate().all(|(offset,q)|!automatic.contains(&(first+offset))||resize_columns_with_spec(&mut q.blocks,min_prose,m).is_some())
                        &&rebuild(&mut natural,&candidate,first,e.end,m).is_some();
                    let mut natural_cache = HashMap::new();
                    let retry=restored.then(||trial(&mut candidate_clones,&natural,first,e.end,&scales,&gaps,automatic,&mut natural_cache,m)).flatten().filter(&mut feasible);
                    if let Some(retry)=retry{source=natural;flow_cache=natural_cache;accepted=Some(retry);reselected=true;}
                    else{
                        full_reviews += 1;
                        if !before.guarded(&candidate,m,e.end-1,&owners,true,&mut replayed_items) { at+=1; continue; }
                        *d=candidate;
                        invalidate_joint_prefix(d, first, &mut es, &mut history);
                        reserved.push((first, e.end));
                    changes.push(json!({"round":round+1,"first_question":first+1,"last_question":e.end,"layout_reselected":true,"spacing_reduction_percent":max_red,"picture_scale_floor_percent":min_scale,"natural_reconstruction":"unavailable"}));changed=true;at+=1;continue;
                    }
                }
                if accepted.is_none() {
                    exhausted_count += 1;
                    if crate::layout_engine::detailed_report() {
                        rejected.push(json!({"first_question":first+1,"last_question":e.end,"reason":"joint-caps-cannot-recover"}));
                    }
                    at += 1;
                    continue;
                }
            }
            // Restore whole image rows/automatic bands before decorative gaps.
            for part in &es[begin..=at]{
                let old=scales[part.first..part.end].to_vec();
                for scale in (old.iter().copied().min().unwrap_or(100)..=100).rev(){
                    scales[part.first..part.end].fill(scale);
                    if let Some(candidate)=trial(&mut candidate_clones,&source,first,e.end,&scales,&gaps,automatic,&mut flow_cache,m).filter(&mut feasible){accepted=Some(candidate);break;}
                    scales[part.first..part.end].clone_from_slice(&old);
                }
            }
            for part in &es[begin..=at]{for gap in 0..=max_red{
                let old=gaps[part.first..part.end].to_vec();gaps[part.first..part.end].fill(gap);
                if let Some(candidate)=trial(&mut candidate_clones,&source,first,e.end,&scales,&gaps,automatic,&mut flow_cache,m).filter(&mut feasible){accepted=Some(candidate);break;}
                gaps[part.first..part.end].clone_from_slice(&old);
            }}
            let candidate = accepted.unwrap();
            full_reviews += 1;
            if !before.guarded(&candidate,m,e.end-1,&owners,true,&mut replayed_items) { at+=1; continue; }
            *d=candidate;
            invalidate_joint_prefix(d, first, &mut es, &mut history);
            reserved.push((first, e.end));
                    changes.push(json!({"round":round+1,"first_question":first+1,"last_question":e.end,"layout_reselected":reselected,"picture_scale_percent":scales[first..e.end],"spacing_reduction_percent":gaps[first..e.end]}));changed=true;at+=1;
        }
        if !changed{break;}
    }
    let mut report = json!({"adjustments":changes,"entry_visits":entry_visits,"evaluated_candidates":candidate_count,
        "replayed_items":replayed_items,"candidate_clones":candidate_clones,"full_reviews":full_reviews,
        "guard_rejections":guard_rejections,"exhausted_ranges":exhausted_count});
    if crate::layout_engine::detailed_report() { report["rejected"] = rejected.into(); }
    JointPass { report, reserved }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn recovery_keeps_fixed_picture_size_and_each_working_space() {
        let mut doc = crate::prototype_document();
        doc.questions.truncate(1);
        doc.questions[0].tail_policy = crate::TailPolicy::SpacingOnly;
        doc.questions[0].blocks.extend([Block::AnswerSpace { lines: 2 }, Block::AnswerSpace { lines: 4 }]);
        let fixed = fixed_pictures(&doc);
        let mut candidate = doc.clone();
        assert!(preserves_recovery_content(&doc, &candidate, &fixed));
        let blocks = &mut candidate.questions[0].blocks;
        let n = blocks.len();
        blocks.swap(n-1, n-2);
        assert!(!preserves_recovery_content(&doc, &candidate, &fixed));
        let mut candidate = doc.clone();
        scale_figures(&mut candidate.questions[0].blocks, 0.95);
        for question in [&mut doc.questions[0], &mut candidate.questions[0]] {
            let content = std::mem::take(&mut question.blocks);
            question.blocks.push(Block::FlowBox { content, height_mm: 30., gap_before_mm: 0. });
        }
        assert!(preserves_recovery_content(&doc, &doc, &fixed));
        assert!(!preserves_recovery_content(&doc, &candidate, &fixed));
    }

    #[test]
    fn regrouping_invalidates_every_checkpoint_after_the_first_changed_boundary() {
        let mut doc = crate::prototype_document();
        doc.questions = vec![doc.questions[0].clone(); 5];
        doc.short_flows.clear();
        let mut groups = entries(&doc);
        let cursors = [Cursor { page: 1, used: 15., space: 0., known: true }; 2];
        let record = PageEntry { before: cursors, first_body_page: [Some(1); 2], body_end: cursors, end: cursors };
        let mut history = vec![record; 5];
        doc.questions[2].figure_group_start = true;
        doc.questions[3].figure_group_end = true;
        invalidate_joint_prefix(&doc, 3, &mut groups, &mut history);
        assert_eq!(history.len(), 1);
        assert_eq!((groups[2].first, groups[2].end), (2, 4));
    }

    #[test]
    fn image_growth_can_use_spare_row_width_but_cannot_overflow_the_container(){
        let d=crate::prototype_document();
        let image=d.questions[0].blocks.iter().find_map(|b|if let Block::Figure{value}=b{Some(value.clone())}else{None}).unwrap();
        let mut cells=vec![];
        for width in [85.,40.]{let mut p=image.clone();p.width_mm=width;p.height_mm=30.;cells.push(crate::TableCell{content:vec![Block::Figure{value:p}],column_span:1,row_span:1,header:false});}
        let mut body=vec![Block::Table{value:crate::Table{role:TableRole::Figures,caption:None,columns_mm:vec![87.5;2],rows:vec![cells]}}];
        assert!(grow_blocks(&mut body,1.15,175.));
        let Block::Table{value}=&body[0]else{panic!()};
        assert!((value.columns_mm.iter().sum::<f64>()-175.).abs()<1e-6);
        for(c,w)in value.rows[0].iter().zip(&value.columns_mm){let Block::Figure{value:p}=&c.content[0]else{panic!()};assert!(p.width_mm<=*w);assert_eq!(p.png,image.png);}
        assert!(!grow_blocks(&mut body,2.,175.));
    }
    #[test]
    fn a_split_shared_stem_may_join_its_image_without_delaying_other_content(){
        let before=View{pages:3,questions:vec![[1,1,1],[1,1,1],[2,2,2],[3,3,3]],body_clearance:vec![],pictures:vec![2,2,3],blank:vec![],last_used_mm:0.};
        let mut after=View{pages:3,questions:vec![[1,1,1],[2,2,2],[2,2,2],[3,3,3]],body_clearance:vec![],pictures:vec![2,2,3],blank:vec![],last_used_mm:0.};
        let e=Entry{first:1,end:3};assert!(shared_group_guard(&after,&before,e));
        after.questions[3]=[4,4,4];assert!(!shared_group_guard(&after,&before,e));after.questions[3]=[3,3,3];
        after.pictures[1]=3;assert!(!shared_group_guard(&after,&before,e));
    }
    #[test]
    fn moving_only_a_stem_earlier_cannot_create_a_new_picture_separation(){
        let before=View{pages:2,questions:vec![[2,2,2]],body_clearance:vec![],pictures:vec![2],blank:vec![],last_used_mm:0.};
        let mut after=View{pages:2,questions:vec![[1,1,1]],body_clearance:vec![],pictures:vec![2],blank:vec![],last_used_mm:0.};
        assert!(!reading_guard(&after,&before,&[Some(0)]));assert!(reading_guard(&after,&before,&[None]),"Do not bind an entire long protected sequence to its later picture");after.pictures[0]=1;assert!(reading_guard(&after,&before,&[Some(0)]));
    }
}

#[cfg(test)]
fn grow_blocks(bs:&mut [Block],factor:f64,width:f64)->bool{
    grow_blocks_with_spec(bs,factor,width,90.)
}
fn grow_blocks_with_spec(bs:&mut [Block],factor:f64,width:f64,min_prose_mm:f64)->bool{
    for b in bs{match b{
        Block::Figure{value}=>{if value.width_mm*factor>width+1e-6||value.height_mm*factor>55f64.max(value.height_mm)+1e-6{return false;}value.width_mm*=factor;value.height_mm*=factor;},
        Block::Table{value}=>{
            if value.role==TableRole::Layout&&value.rows.len()==1&&value.rows[0].len()==3&&value.columns_mm.len()==3&&value.rows[0][1].content.is_empty(){
                let mut pictures=vec![];collect_pictures(&value.rows[0][2].content,&mut pictures);
                if pictures.len()==1{let right=pictures[0].width_mm*factor;let left=value.columns_mm.iter().sum::<f64>()-value.columns_mm[1]-right;
                    if left<min_prose_mm||right>80.{return false;}value.columns_mm[0]=left;value.columns_mm[2]=right;
                }
            }
            if value.role==TableRole::Figures&&value.rows.len()==1&&value.rows[0].len()==value.columns_mm.len()&&value.rows[0].iter().all(|c|c.column_span==1&&c.row_span==1){
                let mut required=Vec::new();
                for (c,old)in value.rows[0].iter().zip(&value.columns_mm){let mut pictures=vec![];collect_pictures(&c.content,&mut pictures);required.push(if pictures.is_empty(){*old}else{pictures.iter().map(|p|p.width_mm*factor).fold(0f64,f64::max)});}
                let used=required.iter().sum::<f64>();let available=value.columns_mm.iter().sum::<f64>().max(used).min(width);
                if used>available+1e-6{return false;}
                let cells=value.rows[0].iter().filter(|c|!c.content.is_empty()).count();
                for(i,c)in value.rows[0].iter().enumerate(){value.columns_mm[i]=required[i]+if c.content.is_empty()||cells==0{0.}else{(available-used)/cells as f64};}
            }
            for row in &mut value.rows{let mut column=0;for c in row{
            let end=column+c.column_span as usize;let w=value.columns_mm.get(column..end).map(|cs|cs.iter().sum()).unwrap_or(width);column=end;if !grow_blocks_with_spec(&mut c.content,factor,w,min_prose_mm){return false;}
        }}},_=>{}
    }}true
}
#[derive(Clone, Copy)]
pub(super) enum TailAlternatives {
    All,
    #[cfg(test)]
    Rows,
    #[cfg(test)]
    Existing,
}
impl TailAlternatives {
    fn rows(self) -> bool {
        match self {
            Self::All => true,
            #[cfg(test)]
            Self::Rows => true,
            #[cfg(test)]
            Self::Existing => false,
        }
    }
    fn existing(self) -> bool {
        match self {
            Self::All => true,
            #[cfg(test)]
            Self::Rows => false,
            #[cfg(test)]
            Self::Existing => true,
        }
    }
}

struct TailChoice {
    document: ExportDocument,
    entry: Entry,
    row: bool,
    percent: u8,
    blank: f64,
    complete: usize,
    largest_growth: f64,
    total_growth: f64,
}
impl TailChoice {
    fn preferred_to(&self, other: &Self, target_mm: f64) -> bool {
        if self.complete != other.complete {
            return self.complete > other.complete;
        }
        let reaches_target = self.blank <= target_mm;
        let other_reaches_target = other.blank <= target_mm;
        if reaches_target != other_reaches_target {
            return reaches_target;
        }
        if !reaches_target && (self.blank - other.blank).abs() > 0.01 {
            return self.blank < other.blank;
        }
        (self.largest_growth, self.total_growth, self.blank)
            < (other.largest_growth, other.total_growth, other.blank)
    }
}

fn complete_on_page(view: &View, page: usize) -> usize {
    view.questions.iter().take_while(|question| question[1] <= page).count()
}

#[cfg(test)]
#[test]
fn tail_choice_keeps_more_content_then_uses_the_smallest_growth_that_meets_the_target() {
    let choice = |complete, blank, growth| TailChoice {
        document: crate::prototype_document(),
        entry: Entry { first: 0, end: 1 },
        row: false,
        percent: 100,
        blank,
        complete,
        largest_growth: growth,
        total_growth: growth,
    };
    assert!(choice(9, 10., 0.).preferred_to(&choice(8, 1., 0.15), PAGE_TAIL_TARGET_MM));
    assert!(choice(8, 4.8, 0.).preferred_to(&choice(8, 0.8, 0.15), PAGE_TAIL_TARGET_MM));
    assert!(choice(8, 4.8, 0.03).preferred_to(&choice(8, 1.2, 0.10), PAGE_TAIL_TARGET_MM));
    assert!(choice(8, 4.8, 0.03).preferred_to(&choice(8, 5.2, 0.), PAGE_TAIL_TARGET_MM));
}

pub(super) fn balance_tail(
    document: &mut ExportDocument,
    original: &ExportDocument,
    metrics: &(impl PrintMetrics + ?Sized),
    office: bool,
    alternatives: TailAlternatives,
) -> Value {
    let guarded_metrics = metrics;
    let inline_metrics = InlineMetrics(metrics);
    let metrics = &inline_metrics;
    let body_width = document.layout_spec.body_width_mm();
    let min_prose = document.layout_spec.min_side_prose_mm;
    let target_mm = document.layout_spec.page_tail_target_mm;
    let (min_scale, max_scale) = document.layout_spec.auto_picture_scale_range;
    let mut adjustments = Vec::new();
    let Some(initial) = view(document, metrics, office, PHYSICAL_BOTTOM) else {
        return json!({"adjustments":adjustments,"reason":"unknown-geometry"});
    };
    let automatic = resizable_owners(original);
    let reference = physical(original);
    let owners = movable_picture_owners(original);
    let pages = initial.blank.iter().filter(|(_, gap, short)| *short && *gap > target_mm)
        .map(|(page, _, _)| *page).collect::<Vec<_>>();
    for page in pages {
        let Some(before) = view(document, metrics, office, PHYSICAL_BOTTOM) else { break; };
        let Some(safe) = view(document, metrics, office, SAFE_BOTTOM) else { break; };
        let Some(conservative) = [SAFE_BOTTOM, PHYSICAL_BOTTOM].into_iter()
            .map(|bottom| view(document, guarded_metrics, office, bottom)).collect::<Option<Vec<_>>>() else { break; };
        let Some((_, gap, true)) = before.blank.iter().find(|(p, _, _)| *p == page) else { continue; };
        if *gap <= target_mm { continue; }
        let Some(old_holes) = holes(document, office, metrics) else { continue; };
        let current = physical(document);
        let old_complete = complete_on_page(&before, page);
        let mut best: Option<TailChoice> = None;
        let mut consider = |mut candidate: ExportDocument, entry: Entry, row: bool, percent: u8| {
            let reflows_prose = row || candidate.questions[entry.first..entry.end].iter().any(|q| has_text_columns(&q.blocks));
            if reflows_prose {
                crate::answer_alignment::plan_range(&mut candidate, entry.first..entry.end, metrics);
            }
            let Some(after) = view(&candidate, metrics, office, PHYSICAL_BOTTOM) else { return; };
            let complete = complete_on_page(&after, page);
            let trim = candidate.questions[entry.end - 1].trim_figure_tail;
            let terminal = after.questions[entry.end..].iter().all(|question| question[0] > page);
            let blank = after.blank.iter().find(|(p, _, _)| *p == page).map_or(0., |(_, gap, _)| *gap);
            if (complete == old_complete && blank + PHYSICAL_BOTTOM >= *gap)
                || after.questions[entry.first..entry.end].iter().any(|question| question[0] != page || question[1] != page)
                || !reading_guard(&after, &before, &owners)
                || trim && (!terminal || after.pages <= page)
            {
                return;
            }
            let proposed = physical(&candidate);
            if proposed.len() != reference.len() || proposed.len() != current.len() { return; }
            let mut largest_growth = 0.0_f64;
            let mut total_growth = 0.;
            let cap = f64::from(max_scale) / 100.;
            for ((base, old), new) in reference.iter().zip(&current).zip(proposed) {
                if base.png != new.png || new.width_mm > base.width_mm * cap + 1e-6
                    || new.height_mm > base.height_mm * cap + 1e-6
                {
                    return;
                }
                let growth = (new.height_mm / old.height_mm - 1.).max(0.);
                largest_growth = largest_growth.max(growth);
                total_growth += growth;
            }
            let choice = TailChoice { document: candidate, entry, row, percent, blank, complete, largest_growth, total_growth };
            if best.as_ref().is_some_and(|old| !choice.preferred_to(old, target_mm)) { return; }
            let Some(after_safe) = view(&choice.document, metrics, office, SAFE_BOTTOM) else { return; };
            if reflows_prose && ![SAFE_BOTTOM, PHYSICAL_BOTTOM].into_iter().zip(&conservative).all(|(bottom, before)|
                view(&choice.document, guarded_metrics, office, bottom).is_some_and(|after| reading_guard(&after, before, &owners))) {
                return;
            }
            let Some(new_holes) = holes(&choice.document, office, metrics) else { return; };
            let extra_holes = (new_holes - old_holes).max(0.);
            if !reading_guard(&after_safe, &safe, &owners)
                || trim && (after_safe.pages <= page || after_safe.questions[entry.end..].iter().any(|question| question[0] <= page))
                || tail_cost_with_target(&after_safe, target_mm) + extra_holes.powi(2) > tail_cost_with_target(&safe, target_mm) + 0.01
            {
                return;
            }
            best = Some(choice);
        };
        if alternatives.rows() {
            for first in 0..document.questions.len() {
                for count in 2..=math_bank_core::print_rules::short_figure_rows::MAX_SHARED_SPAN {
                    let end = first + count;
                    if end > document.questions.len() || before.questions[first][0] != page
                        || before.questions[first..end].iter().any(|question| question[1] > page + 1)
                    {
                        continue;
                    }
                    let Some((row, cap)) = super::super::figure_choices::page_row_candidate(document, original, first, end, metrics) else { continue; };
                    let cap = cap.min(max_scale);
                    let can_trim = office && before.questions[end..].iter().all(|question| question[0] > page);
                    for trim in [false, true] {
                        if trim && !can_trim { continue; }
                        for percent in min_scale..=cap {
                            let mut candidate = row.clone();
                            candidate.questions[end - 1].trim_figure_tail = trim;
                            if !grow_blocks_with_spec(&mut candidate.questions[end - 1].blocks, f64::from(percent) / 100., body_width, min_prose) { break; }
                            consider(candidate, Entry { first, end }, true, percent);
                        }
                    }
                }
            }
        }
        if alternatives.existing() && max_scale > 100 {
            let mut adjustable = Vec::new();
            for entry in entries(document) {
                if before.questions[entry.first][0] != page || before.questions[entry.end - 1][1] != page
                    || !can_adjust_content(document, entry, &automatic, true)
                    || document.short_flows.iter().any(|flow| flow.first < entry.end && flow.first + flow.count > entry.first)
                    || !group_allows_picture_scaling(document, entry)
                    || !(entry.first..entry.end).any(|i| automatic.contains(&i) && figures(&document.questions[i].blocks) > 0)
                {
                    continue;
                }
                adjustable.push(entry);
                for percent in 101..=max_scale {
                    let mut candidate = document.clone();
                    let mut fits = true;
                    for i in entry.first..entry.end {
                        if automatic.contains(&i) {
                            fits &= grow_blocks_with_spec(&mut candidate.questions[i].blocks, f64::from(percent) / 100., body_width, min_prose);
                        }
                        fits &= resize_columns_with_spec(&mut candidate.questions[i].blocks, min_prose, metrics).is_some();
                    }
                    if fits { consider(candidate, entry, false, percent); }
                }
            }
            // One row may reach its reference cap while another still has
            // room. Compare a joint candidate from the same checkpoint.
            if adjustable.len() > 1 {
                let span = Entry { first: adjustable[0].first, end: adjustable.last().unwrap().end };
                for percent in 101..=max_scale {
                    let mut candidate = document.clone();
                    let mut fits = true;
                    for entry in &adjustable {
                        for index in entry.first..entry.end {
                            if automatic.contains(&index) {
                                fits &= grow_blocks_with_spec(&mut candidate.questions[index].blocks, f64::from(percent) / 100., body_width, min_prose);
                            }
                            fits &= resize_columns_with_spec(&mut candidate.questions[index].blocks, min_prose, metrics).is_some();
                        }
                    }
                    if fits { consider(candidate, span, false, percent); }
                }
            }
        }
        if let Some(choice) = best {
            let TailChoice { document: chosen, entry, row, percent, blank, complete, largest_growth, .. } = choice;
            *document = chosen;
            adjustments.push(json!({"page":page,"first_question":entry.first+1,"last_question":entry.end,
                "layout":if row {"shared-row"}else{"existing"},"picture_scale_percent":percent,
                "largest_growth_percent":largest_growth*100.,"blank_before_mm":gap,"remaining_blank_mm":blank,
                "complete_before":old_complete,"complete_after":complete,
                "trimmed_caption_after":document.questions[entry.end-1].trim_figure_tail}));
        }
    }
    json!({"profile":if office{"word"}else{"pdf"},"target_blank_mm":target_mm,"adjustments":adjustments})
}
/// Extract a leading sub-item index `(1)` / `（1）` from an inline paragraph.
fn leading_subitem_number(content: &[crate::Inline]) -> Option<usize> {
    let mut text = String::new();
    for inline in content {
        match inline {
            crate::Inline::Text { text: t, .. } | crate::Inline::StyledText { text: t, .. } => {
                text.push_str(t);
                if text.chars().count() >= 8 {
                    break;
                }
            }
            _ => break,
        }
    }
    let trimmed = text.trim_start();
    let rest = trimmed.strip_prefix('(').or_else(|| trimmed.strip_prefix('（'))?;
    let end = rest.find([')', '）'])?;
    if end == 0 || end > 2 {
        return None;
    }
    rest[..end].parse::<usize>().ok()
}

/// Build a 2-column compact candidate for short colon-separated fill subitems
/// such as `(1) ax^3y + ... : _____; (2) m(x-y)+n(y-x) : _____.`.
/// Returns `None` unless every subitem is short enough to fit single-line in
/// half column width without prose or breaks.
fn compact_colon_fill_candidate(
    q: &ExportQuestion,
    body_width: f64,
    font_pt: f64,
    metrics: &(impl PrintMetrics + ?Sized),
) -> Option<Vec<Block>> {
    if q.answer_lines != 0
        || q.tail_policy == crate::TailPolicy::Protected
        || q.starts_new_page()
        || q.kind == crate::QuestionKind::Solution
    {
        return None;
    }
    let body = q.body_blocks();
    if body.len() < 3 {
        return None;
    }
    let Block::Paragraph { content: intro } = &body[0] else {
        return None;
    };
    if intro.is_empty() {
        return None;
    }
    let half_width = body_width / 2.0;
    let max_item_width = half_width - 4.0;
    if max_item_width <= 20.0 {
        return None;
    }
    let mut items: Vec<&Vec<crate::Inline>> = Vec::with_capacity(body.len() - 1);
    for (offset, block) in body[1..].iter().enumerate() {
        let Block::Paragraph { content } = block else {
            return None;
        };
        if leading_subitem_number(content) != Some(offset + 1) {
            return None;
        }
        let mut saw_colon_before_blank = false;
        let mut saw_blank = false;
        let mut cjk_count = 0usize;
        for inline in content {
            match inline {
                crate::Inline::Break => return None,
                crate::Inline::AnswerSlot {
                    right_align: Some(_),
                    ..
                } => return None,
                crate::Inline::Blank { .. } => {
                    saw_blank = true;
                }
                crate::Inline::Text { text, .. } | crate::Inline::StyledText { text, .. } => {
                    if !saw_blank && text.contains([':', '：']) {
                        saw_colon_before_blank = true;
                    }
                    cjk_count += text
                        .chars()
                        .filter(|c| ('\u{4E00}'..='\u{9FFF}').contains(c))
                        .count();
                }
                _ => {}
            }
        }
        if !saw_blank || !saw_colon_before_blank || cjk_count > 6 {
            return None;
        }
        // Require single-line fit in half column width on both readers.
        let office_lines = crate::page_fit::reader_lines(content, max_item_width, font_pt, metrics, false, true)?;
        let css_lines = crate::page_fit::reader_lines(content, max_item_width, font_pt, metrics, false, false)?;
        if office_lines.len() != 1 || css_lines.len() != 1 {
            return None;
        }
        items.push(content);
    }
    let mut rows = Vec::new();
    for pair in items.chunks(2) {
        let mut row = Vec::with_capacity(2);
        for content in pair {
            row.push(crate::TableCell {
                content: vec![Block::Paragraph {
                    content: (*content).clone(),
                }],
                column_span: 1,
                row_span: 1,
                header: false,
            });
        }
        while row.len() < 2 {
            row.push(crate::TableCell {
                content: vec![],
                column_span: 1,
                row_span: 1,
                header: false,
            });
        }
        rows.push(row);
    }
    Some(vec![
        body[0].clone(),
        Block::Table {
            value: crate::Table {
                role: TableRole::Calculations,
                caption: None,
                columns_mm: vec![half_width, half_width],
                rows,
            },
        },
    ])
}

/// Conditionally pair eligible colon-style short fill subitems into 2 columns
/// ONLY when pairing delivers a proven structural layout gain (fewer pages,
/// pulling the next complete question onto the current page without worsening
/// page tails, or removing a blank-only tail page). Ties keep single-column.
pub(super) fn recover_conditional_fill_pairs(
    document: &mut ExportDocument,
    metrics: &(impl PrintMetrics + ?Sized),
    office: bool,
) -> Value {
    if document.inline_teacher() {
        return json!({"adjustments": [], "rejected": []});
    }
    let inline = InlineMetrics(metrics);
    let body_width = document.layout_spec.body_width_mm();
    let font_pt = document.layout_spec.body_font_pt;
    let target_mm = document.layout_spec.page_tail_target_mm;
    let mut adjustments = Vec::new();
    let mut rejected = Vec::new();
    for idx in 0..document.questions.len() {
        if document
            .short_flows
            .iter()
            .any(|f| idx >= f.first && idx < f.first + f.count)
        {
            continue;
        }
        let Some(compact) =
            compact_colon_fill_candidate(&document.questions[idx], body_width, font_pt, &inline)
        else {
            continue;
        };
        let Some(before) = view(document, &inline, office, SAFE_BOTTOM) else {
            continue;
        };
        let Some(phys_before) = view(document, &inline, office, PHYSICAL_BOTTOM) else {
            continue;
        };
        let Some(other_before) = view(document, &inline, !office, SAFE_BOTTOM) else {
            continue;
        };
        let mut trial = document.clone();
        trial.questions[idx].blocks = compact;
        let Some(after) = view(&trial, &inline, office, SAFE_BOTTOM) else {
            continue;
        };
        let Some(phys_after) = view(&trial, &inline, office, PHYSICAL_BOTTOM) else {
            continue;
        };
        let Some(other_after) = view(&trial, &inline, !office, SAFE_BOTTOM) else {
            continue;
        };
        let splits = |v: &View| v.questions.iter().filter(|q| q[0] != q[1]).count();
        let no_regression = after.pages <= before.pages
            && phys_after.pages <= phys_before.pages
            && other_after.pages <= other_before.pages
            && splits(&after) <= splits(&before)
            && splits(&other_after) <= splits(&other_before)
            && after.pictures.len() == before.pictures.len()
            && after
                .pictures
                .iter()
                .zip(&before.pictures)
                .all(|(a, b)| a <= b)
            && !(blank_tail_question(&trial, &after).is_some()
                && blank_tail_question(document, &before).is_none());
        if !no_regression {
            rejected.push(json!({"question": idx + 1, "reason": "regression-guard"}));
            continue;
        }
        let saves_page = after.pages < before.pages || other_after.pages < other_before.pages;
        let removes_blank_tail = blank_tail_question(document, &before).is_some()
            && blank_tail_question(&trial, &after).is_none();
        let pulls_next = idx + 1 < document.questions.len()
            && after.questions[idx + 1][1] < before.questions[idx + 1][1]
            && tail_cost_with_target(&after, target_mm)
                <= tail_cost_with_target(&before, target_mm) + 0.01
            && nonfinal_space_cost(&after, target_mm, None)
                <= nonfinal_space_cost(&before, target_mm, None) + 0.01;
        if saves_page || removes_blank_tail || pulls_next {
            *document = trial;
            adjustments.push(json!({
                "question": idx + 1,
                "reason": if saves_page { "saves-page" } else if removes_blank_tail { "removes-blank-tail" } else { "pulls-next-question" },
                "before_pages": before.pages,
                "after_pages": after.pages
            }));
        } else {
            rejected.push(json!({"question": idx + 1, "reason": "no-structural-gain"}));
        }
    }
    json!({"adjustments": adjustments, "rejected": rejected})
}

/// Identify a completely blank final page caused exclusively by trailing
/// working-space (`AnswerSpace`) lines spilling from the last question's body.
fn blank_tail_question(document: &ExportDocument, v: &View) -> Option<usize> {
    if document.inline_teacher() || v.pages < 2 || document.questions.is_empty() {
        return None;
    }
    let last_page = v.pages;
    if v.questions
        .iter()
        .any(|pages| pages[0] >= last_page || pages[1] >= last_page)
        || v.pictures.iter().any(|&p| p >= last_page)
    {
        return None;
    }
    let last_idx = document.questions.len() - 1;
    if v.questions[..last_idx]
        .iter()
        .any(|pages| pages[2] >= last_page)
    {
        return None;
    }
    let last = &document.questions[last_idx];
    if v.questions[last_idx][1] != last_page - 1
        || v.questions[last_idx][2] != last_page
        || last.answer_lines == 0
        || last.tail_policy == crate::TailPolicy::Protected
        || last.starts_new_page()
    {
        return None;
    }
    Some(last_idx)
}

/// Eliminate a completely blank final page created solely by trailing blank
/// working lines spilling off the penultimate page:
/// 1. First try bounded `1..=max_red` spacing-only reduction on the penultimate
///    page suffix so all writing lines fit without cutting a single line.
/// 2. If spacing alone cannot recover and the lines are automatic (`auto_answer_lines`),
///    trim only the spilled lines when the penultimate page still leaves at least
///    2 writing lines of usable space below the question body (paper-saving mode).
/// 3. Otherwise keep every writing line intact and move the final question onto
///    the final page (if doing so adds no extra page) so the prompt and its
///    writing area stay together instead of emitting an empty ghost page.
pub(super) fn recover_blank_tail_page(
    document: &mut ExportDocument,
    metrics: &(impl PrintMetrics + ?Sized),
    office: bool,
) -> Value {
    if document.inline_teacher() {
        return json!({"status": "skipped", "reason": "teacher"});
    }
    let inline = InlineMetrics(metrics);
    let Some(before) = view(document, &inline, office, SAFE_BOTTOM) else {
        return json!({"status": "skipped", "reason": "unknown-geometry"});
    };
    let Some(last_idx) = blank_tail_question(document, &before) else {
        return json!({"status": "none"});
    };
    let target_pages = before.pages - 1;
    let prev_page = target_pages;
    let max_red = document.layout_spec.max_spacing_reduction_pct;
    let recovery_bottom = SAFE_BOTTOM + 4. * PT_MM;
    let Some(other_before) = view(document, &inline, !office, SAFE_BOTTOM) else {
        return json!({"status": "skipped", "reason": "unknown-other-reader"});
    };
    let before_splits = before.questions.iter().filter(|q| q[0] != q[1]).count();
    let other_splits_before = other_before.questions.iter().filter(|q| q[0] != q[1]).count();

    // Stage 1: spacing-only reduction (`1..=max_red`), then optional tight line
    // spacing on non-solution short questions on the penultimate page, keeping
    // every single student writing line intact.
    if max_red > 0 {
        let allow_tight = document.layout_spec.allow_tight_line_spacing;
        let mut adjustable = Vec::new();
        for idx in (0..=last_idx).rev() {
            let q = &document.questions[idx];
            if before.questions[idx][0] < prev_page {
                break;
            }
            if q.tail_policy == crate::TailPolicy::Protected
                || q.starts_new_page()
                || q.section_heading.is_some()
                || !spacing_context(q, &document.questions[last_idx])
                || document
                    .short_flows
                    .iter()
                    .any(|f| idx >= f.first && idx < f.first + f.count)
            {
                break;
            }
            adjustable.push(idx);
        }
        if !adjustable.is_empty() {
            let check_spacing = |reduction: u8, tight: bool| -> Option<ExportDocument> {
                let mut trial = document.clone();
                let mut changed = false;
                for &idx in &adjustable {
                    if trial.questions[idx].spacing_reduction < reduction {
                        trial.questions[idx].spacing_reduction = reduction;
                        changed = true;
                    }
                    if tight
                        && allow_tight
                        && trial.questions[idx].kind != crate::QuestionKind::Solution
                        && !trial.questions[idx].tight_line_spacing
                    {
                        trial.questions[idx].tight_line_spacing = true;
                        changed = true;
                    }
                }
                if !changed {
                    return None;
                }
                let after_safe = view(&trial, &inline, office, SAFE_BOTTOM)?;
                if after_safe.pages > target_pages
                    || after_safe.questions.iter().filter(|q| q[0] != q[1]).count() > before_splits
                {
                    return None;
                }
                let after_phys = view(&trial, &inline, office, PHYSICAL_BOTTOM)?;
                if after_phys.pages > target_pages {
                    return None;
                }
                let after_other = view(&trial, &inline, !office, SAFE_BOTTOM)?;
                if after_other.pages > other_before.pages
                    || after_other.questions.iter().filter(|q| q[0] != q[1]).count()
                        > other_splits_before
                {
                    return None;
                }
                Some(trial)
            };
            let tight_modes: &[bool] = if allow_tight { &[false, true] } else { &[false] };
            for &tight in tight_modes {
                if check_spacing(max_red, tight).is_some() {
                    let start_red = if tight { 0 } else { 1 };
                    for reduction in start_red..=max_red {
                        if let Some(trial) = check_spacing(reduction, tight) {
                            *document = trial;
                            return json!({
                                "status": "recovered-spacing",
                                "question": last_idx + 1,
                                "before_pages": before.pages,
                                "after_pages": target_pages,
                                "spacing_reduction_percent": reduction,
                                "tight_line_spacing": tight,
                                "adjusted_questions": adjustable.iter().rev().map(|i| i + 1).collect::<Vec<_>>()
                            });
                        }
                    }
                }
            }
        }
    }

    // Stage 2 (Option B): trim only spilled automatic writing lines when the
    // penultimate page still retains at least 2 full writing lines of space.
    let q = &document.questions[last_idx];
    let line_mm = q.working_line_height(document.layout_spec.answer_line_height_mm);
    let usable_below_mm = (before.body_clearance[last_idx] - SAFE_BOTTOM).max(0.0);
    if q.auto_answer_lines && q.answer_lines > 2 && usable_below_mm >= 2.0 * line_mm {
        for kept_lines in (2..q.answer_lines).rev() {
            let mut trial = document.clone();
            trial.questions[last_idx].answer_lines = kept_lines;
            let Some(after_safe) = view(&trial, &inline, office, recovery_bottom) else {
                continue;
            };
            if after_safe.pages > target_pages
                || after_safe.questions.iter().filter(|q| q[0] != q[1]).count() > before_splits
            {
                continue;
            }
            let Some(after_phys) = view(&trial, &inline, office, PHYSICAL_BOTTOM) else {
                continue;
            };
            if after_phys.pages > target_pages {
                continue;
            }
            let Some(after_other) = view(&trial, &inline, !office, SAFE_BOTTOM) else {
                continue;
            };
            if after_other.pages > other_before.pages
                || after_other.questions.iter().filter(|q| q[0] != q[1]).count()
                    > other_splits_before
            {
                continue;
            }
            let before_lines = document.questions[last_idx].answer_lines;
            *document = trial;
            return json!({
                "status": "trimmed-auto-lines",
                "question": last_idx + 1,
                "before_pages": before.pages,
                "after_pages": target_pages,
                "before_lines": before_lines,
                "after_lines": kept_lines,
                "remaining_clearance_mm": usable_below_mm
            });
        }
    }

    // Stage 3: insufficient writing room on penultimate page (or explicit lines).
    // Move the final question together with all of its writing lines onto the
    // final page so no blank ghost page is ever emitted.
    if last_idx > 0 {
        let mut trial = document.clone();
        trial.questions[last_idx].blocks.insert(0, Block::PageBreak);
        if let Some(after_safe) = view(&trial, &inline, office, SAFE_BOTTOM)
            && let Some(after_phys) = view(&trial, &inline, office, PHYSICAL_BOTTOM)
            && after_safe.pages == before.pages
            && after_phys.pages == before.pages
            && blank_tail_question(&trial, &after_safe).is_none()
        {
            *document = trial;
            return json!({
                "status": "moved-last-question",
                "question": last_idx + 1,
                "pages": before.pages,
                "remaining_clearance_mm": usable_below_mm
            });
        }
    }

    json!({
        "status": "unresolved",
        "question": last_idx + 1,
        "pages": before.pages,
        "remaining_clearance_mm": usable_below_mm
    })
}

/// Near-boundary blank-tail guard: after final spacing/expansion, if the final
/// short solution question with automatic working lines sits near a page boundary
/// (either tight at the bottom of its page or alone near the top of the final page
/// where slight Word/WPS metric drift could leave only its blank lines on an empty
/// trailing page), bind the question body and its automatic working lines into one
/// atomic non-splitting tail unit (`keep_trailing_answer_space = true`).
pub(super) fn guard_blank_tail_boundary(
    document: &mut ExportDocument,
    metrics: &(impl PrintMetrics + ?Sized),
    office: bool,
) -> Value {
    if document.inline_teacher() || document.questions.is_empty() {
        return json!({"status": "skipped"});
    }
    let last_idx = document.questions.len() - 1;
    let last = &document.questions[last_idx];
    if last.kind != crate::QuestionKind::Solution
        || last.answer_lines == 0
        || !last.auto_answer_lines
        || last.allow_body_split
        || last.keep_figure_group
        || last.tail_policy == crate::TailPolicy::Protected
        || last.starts_new_page()
    {
        return json!({"status": "none"});
    }
    let inline = InlineMetrics(metrics);
    let Some(before) = view(document, &inline, office, SAFE_BOTTOM) else {
        return json!({"status": "skipped", "reason": "unknown-geometry"});
    };
    let usable = document.layout_spec.usable_height_mm();
    let q_pages = before.questions[last_idx];
    let near_bottom = q_pages == [before.pages, before.pages, before.pages]
        && (usable - before.last_used_mm) <= 35.0;
    let multi_page_tail = before.pages >= 2;
    let already_spilled_blank = blank_tail_question(document, &before) == Some(last_idx);
    if !near_bottom && !multi_page_tail && !already_spilled_blank {
        return json!({"status": "none"});
    }
    let Some(body_units) = measured_question_body_with_spec(
        last,
        last_idx + 1,
        !crate::short_flow::joins_after_flow(document, last_idx),
        office,
        &inline,
        false,
        &document.layout_spec,
        true,
    ) else {
        return json!({"status": "skipped", "reason": "unmeasured-last"});
    };
    let body_h: f64 = body_units.iter().filter(|u| !u.space).map(|u| u.height).sum();
    let work_h = f64::from(last.answer_lines)
        * last.working_line_height(document.layout_spec.answer_line_height_mm);
    if body_h + work_h > usable * 0.45 {
        return json!({"status": "skipped", "reason": "tall-last-question"});
    }
    document.questions[last_idx].keep_question_body = true;
    document.questions[last_idx].keep_trailing_answer_space = true;
    json!({
        "status": "bound-last-answer-space",
        "question": last_idx + 1,
        "pages": before.pages,
        "last_used_mm": before.last_used_mm,
        "reason": if already_spilled_blank {
            "spilled-blank"
        } else if near_bottom {
            "near-bottom"
        } else {
            "multi-page-tail"
        }
    })
}

/// Identify a lone complete question whose body sits on the final page (not a
/// forced break, not a visible section heading, and within the same paper as
/// the preceding question). Blank trailing answer lines from the preceding
/// question may spill onto the top of the final page without disqualifying it.
fn orphan_tail_question(document: &ExportDocument, v: &View) -> Option<usize> {
    if v.pages < 2 || document.questions.len() < 2 {
        return None;
    }
    let last_page = v.pages;
    let body_on_last: Vec<usize> = v
        .questions
        .iter()
        .enumerate()
        .filter_map(|(i, pages)| (pages[1] == last_page).then_some(i))
        .collect();
    if body_on_last.len() != 1 {
        return None;
    }
    let idx = body_on_last[0];
    if idx == 0 || v.questions[idx] != [last_page; 3] {
        return None;
    }
    let q = &document.questions[idx];
    let prev = &document.questions[idx - 1];
    if q.starts_new_page() || q.section_heading.is_some() || !spacing_context(prev, q) {
        return None;
    }
    Some(idx)
}

/// Conservative spacing-only orphan-tail reduction: when a single lightweight
/// question (`<= 1/3` usable page height including all writing space) sits
/// alone on the final page, try bounded paragraph-spacing reduction (`<= 20%`)
/// on the trailing adjustable suffix of the penultimate page + final question
/// without ever shrinking student writing lines or pictures.
pub(super) fn recover_orphan_tail(
    document: &mut ExportDocument,
    metrics: &(impl PrintMetrics + ?Sized),
    office: bool,
) -> Value {
    if document.inline_teacher() {
        return json!({"status": "skipped", "reason": "teacher"});
    }
    let inline = InlineMetrics(metrics);
    let Some(before) = view(document, &inline, office, SAFE_BOTTOM) else {
        return json!({"status": "skipped", "reason": "unknown-geometry"});
    };
    let Some(orphan_idx) = orphan_tail_question(document, &before) else {
        return json!({"status": "none"});
    };
    let usable = document.layout_spec.usable_height_mm();
    if before.last_used_mm > usable / 3.0 {
        return json!({
            "status": "skipped",
            "reason": "tall-last-question",
            "question": orphan_idx + 1,
            "last_used_mm": before.last_used_mm
        });
    }
    let max_red = document.layout_spec.max_spacing_reduction_pct;
    if max_red == 0 {
        return json!({"status": "skipped", "reason": "zero-budget"});
    }
    let target_pages = before.pages - 1;
    let prev_page = target_pages;
    let mut adjustable = Vec::new();
    for idx in (0..=orphan_idx).rev() {
        let q = &document.questions[idx];
        if idx < orphan_idx && before.questions[idx][0] < prev_page {
            break;
        }
        if q.tail_policy == crate::TailPolicy::Protected
            || q.starts_new_page()
            || q.section_heading.is_some()
            || !spacing_context(q, &document.questions[orphan_idx])
            || document.short_flows.iter().any(|f| idx >= f.first && idx < f.first + f.count)
        {
            break;
        }
        adjustable.push(idx);
    }
    if adjustable.is_empty() {
        return json!({"status": "skipped", "reason": "no-adjustable-suffix", "question": orphan_idx + 1});
    }
    let recovery_bottom = SAFE_BOTTOM + 4. * PT_MM;
    let Some(other_before) = view(document, &inline, !office, SAFE_BOTTOM) else {
        return json!({"status": "skipped", "reason": "unknown-other-reader"});
    };
    let other_splits_before = other_before.questions.iter().filter(|q| q[0] != q[1]).count();
    let check = |reduction: u8| -> Option<ExportDocument> {
        let mut trial = document.clone();
        let mut changed = false;
        for &idx in &adjustable {
            if trial.questions[idx].spacing_reduction < reduction {
                trial.questions[idx].spacing_reduction = reduction;
                changed = true;
            }
        }
        if !changed {
            return None;
        }
        let after_safe = view(&trial, &inline, office, recovery_bottom)?;
        if after_safe.pages > target_pages {
            return None;
        }
        if after_safe.questions.iter().filter(|q| q[0] != q[1]).count()
            > before.questions.iter().filter(|q| q[0] != q[1]).count()
        {
            return None;
        }
        let after_phys = view(&trial, &inline, office, PHYSICAL_BOTTOM)?;
        if after_phys.pages > target_pages {
            return None;
        }
        let after_other = view(&trial, &inline, !office, SAFE_BOTTOM)?;
        if after_other.pages > other_before.pages
            || after_other.questions.iter().filter(|q| q[0] != q[1]).count() > other_splits_before
        {
            return None;
        }
        Some(trial)
    };
    if check(max_red).is_none() {
        return json!({
            "status": "not-feasible",
            "question": orphan_idx + 1,
            "last_used_mm": before.last_used_mm,
            "max_spacing_reduction_percent": max_red
        });
    }
    for reduction in 1..=max_red {
        if let Some(trial) = check(reduction) {
            *document = trial;
            return json!({
                "status": "recovered",
                "question": orphan_idx + 1,
                "before_pages": before.pages,
                "after_pages": target_pages,
                "spacing_reduction_percent": reduction,
                "adjusted_questions": adjustable.iter().rev().map(|i| i + 1).collect::<Vec<_>>()
            });
        }
    }
    json!({"status": "not-feasible", "question": orphan_idx + 1})
}

/// Once the next complete body cannot be recovered, return some of the unused
/// paper to existing writing areas. On pages without writing space, widen only
/// the ordinary gaps between separate questions.
pub(super) fn expand_output_tail(document: &mut ExportDocument, metrics: &(impl PrintMetrics + ?Sized), office: bool) -> Value {
    let inline = InlineMetrics(metrics);
    let mut changes = Vec::new();
    if document.inline_teacher() { return json!(changes); }
    let Some(initial) = view(document, &inline, office, SAFE_BOTTOM) else {return json!(changes);};
    let usable = document.layout_spec.usable_height_mm();
    if let Some(orphan_idx) = orphan_tail_question(document, &initial)
        && (usable - initial.body_clearance[orphan_idx]) <= usable * 0.5
        && document.questions[orphan_idx].tail_policy != crate::TailPolicy::Protected
    {
        // Do not decoratively stretch earlier writing space when the paper
        // still ends on a sparse single-question orphan page.
        return json!(changes);
    }
    let target = document.layout_spec.page_tail_target_mm;
    let line_height = document.layout_spec.answer_line_height_mm;
    let reserve = target + document.layout_spec.body_font_pt * PT_MM;
    for (page, _, _) in initial.blank {
        let Some(before) = view(document, &inline, office, SAFE_BOTTOM) else { break; };
        let Some((_, blank, _)) = before.blank.iter().find(|(p,_,_)| *p == page) else {continue;};
        let available = blank - reserve;
        if available < line_height { continue; }
        let mut writing = Vec::new();
        let mut ordinary = Vec::new();
        for entry in entries(document) {
            let index = entry.first;
            let q = &document.questions[index];
            if entry.end != index + 1 || before.questions[index] != [page; 3]
                || q.tail_policy == crate::TailPolicy::Protected || q.starts_new_page()
                || document.short_flows.iter().any(|flow| flow.first == index)
            { continue; }
            let mut embedded = Vec::new();
            embedded_working_lines(crate::model::split_working_tail(q.body_blocks()).0, &mut embedded);
            let count = q.working_line_count(false) + embedded.iter().map(|n| usize::from(*n)).sum::<usize>();
            if q.kind == crate::QuestionKind::Solution && count > 0 {
                writing.push((index, count));
            } else if index > 0 && q.section_heading.is_none()
                && before.questions[index-1][2] == page && !crate::short_flow::joins_after_flow(document, index)
                && !q.tight_line_spacing && q.spacing_reduction == 0
                && matches!(q.body_blocks().first(), Some(Block::Paragraph { .. }))
            {
                ordinary.push(index);
            }
        }
        let working = !writing.is_empty();
        let (targets, max_step, per_step) = if working {
            let total: usize = writing.iter().map(|(_, count)| count).sum();
            let interior = writing.iter().copied().filter(|(i,_)| before.questions.get(i+1).is_some_and(|q| q[0] == page)).collect::<Vec<_>>();
            let writing = if interior.is_empty() || available >= total as f64 * line_height / 2. {writing} else {interior};
            let lines: usize = writing.iter().map(|(_, count)| count).sum();
            (writing.into_iter().map(|(i,_)| i).collect(), 50, lines as f64 * line_height / 100.)
        } else if ordinary.len() >= 2 {
            let count = ordinary.len();
            (ordinary, 4, count as f64 * PT_MM)
        } else { continue; };
        let Some(physical) = view(document, &inline, office, PHYSICAL_BOTTOM) else {continue;};
        let placements_match = |a:&View,b:&View| a.pages==b.pages && a.questions==b.questions && a.pictures==b.pictures;
        let test = |step:u8| {
            let mut trial = document.clone();
            for i in &targets {
                if working { trial.questions[*i].extra_working_line_percent = step; }
                else { trial.questions[*i].extra_leading_pt = step; }
            }
            let after = view(&trial,&inline,office,SAFE_BOTTOM)?;
            let remaining = after.blank.iter().find(|(p,_,_)| *p==page)?.1;
            if remaining < reserve || remaining + 0.1 >= *blank || !placements_match(&after,&before) { return None; }
            let physical_after = view(&trial,&inline,office,PHYSICAL_BOTTOM)?;
            placements_match(&physical_after,&physical).then_some((trial,remaining))
        };
        let mut limit = (available / per_step).floor().clamp(0., f64::from(max_step)) as u8;
        let mut best = None;
        while limit > 0 {
            if let Some(accepted) = test(limit) {best = Some(accepted); break;}
            limit /= 2;
        }
        if let Some((trial,remaining)) = best {
            changes.push(json!({"page":page, "questions":targets.iter().map(|n| n+1).collect::<Vec<_>>(),
                "working_lines_increase_percent":if working {limit} else {0},
                "question_gap_increase_pt":if working {0} else {limit}, "before_mm":blank, "after_mm":remaining}));
            *document=trial;
        }
    }
    json!(changes)
}

fn holes(d:&ExportDocument,office:bool,m:&(impl PrintMetrics + ?Sized))->Option<f64>{
    let spec = &d.layout_spec;
    let flows=FlowIndex::new(d);
    indexed_entries(d,&flows).iter().map(|e|if let Some(f)=flows.starts[e.first]{super::super::figure_choices::text_void_with_spec(&crate::short_flow::body(f,false),office,m,spec)}else{d.questions[e.first..e.end].iter().map(|q|super::super::figure_choices::text_void_with_spec(&q.blocks,office,m,spec)).sum()}).sum()
}

// A split solution can end with a diagram even when the page's last text is
// already part of the solution. Appended working lines lie outside body_blocks().
fn ends_in_solution_picture(q: &ExportQuestion) -> bool {
    let (mut body, _) = crate::model::split_working_tail(q.body_blocks());
    if q.kind != crate::QuestionKind::Solution || q.tail_policy == crate::TailPolicy::Protected
        || q.starts_new_page() || visible_heading(body) || !safe_blocks(body) {
        return false;
    }
    if let Some((Block::Caption { .. }, rest)) = body.split_last() {
        body = rest;
    }
    match body.last() {
        Some(Block::Figure { .. }) => true,
        Some(Block::Table { value }) => value.role == TableRole::Figures
            && value.rows.iter().flatten().any(|cell| figures(&cell.content) > 0),
        _ => false,
    }
}

/// Revisit the first unfinished reading unit in the selected output before
/// considering a later question or growing pictures already on the page.
#[derive(Clone, Copy)]
enum RecoveryGoal {
    CompleteBody { reserve_mm: f64 },
    CalculationEntrance,
}

struct RecoveryTarget {
    first: usize,
    end: usize,
    page: usize,
    goal: RecoveryGoal,
}

#[derive(Clone, Copy)]
enum RecoveryRejection { UnknownGeometry, Target, Reading, Physical, Content, OtherTails, Rounding, NoGain }

impl RecoveryRejection {
    fn name(self) -> &'static str {
        match self {
            Self::UnknownGeometry => "unknown-geometry",
            Self::Target => "target-does-not-enter",
            Self::Reading => "reading-or-picture-guard",
            Self::Physical => "physical-reading-guard",
            Self::Content => "source-constraint",
            Self::OtherTails => "other-short-tails-worsen",
            Self::Rounding => "rounding-reserve",
            Self::NoGain => "no-improvement",
        }
    }
}

impl RecoveryTarget {
    fn check(&self, after: &View, before: &View, owners: &[Option<usize>]) -> std::result::Result<(), RecoveryRejection> {
        let fits = match self.goal {
            RecoveryGoal::CompleteBody { reserve_mm } => after.questions[self.first..self.end].iter()
                .all(|q| q[..2] == [self.page; 2]) && after.body_clearance[self.end-1] >= reserve_mm,
            RecoveryGoal::CalculationEntrance => (self.first..self.end)
                .all(|i| after.questions[i][0] == self.page && after.questions[i][1] <= before.questions[i][1]),
        };
        if !fits { Err(RecoveryRejection::Target) }
        else if !reading_guard(after, before, owners) { Err(RecoveryRejection::Reading) }
        else { Ok(()) }
    }
}

// Evaluate both budgets for the same output. Each objective can then rank
// feasible candidates by its own benefit without weakening the shared guards.
struct RecoveryBaseline<'a> {
    document: &'a ExportDocument,
    safe: &'a View,
    physical: &'a View,
    owners: &'a [Option<usize>],
    fixed: &'a [bool],
    office: bool,
}

impl RecoveryBaseline<'_> {
    fn evaluate(&self, target: &RecoveryTarget, candidate: &ExportDocument, metrics: &(impl PrintMetrics + ?Sized),
        reject: impl Fn(RecoveryRejection, Option<&View>)) -> Option<View> {
        let Some(after) = view(candidate, metrics, self.office, SAFE_BOTTOM) else {
            reject(RecoveryRejection::UnknownGeometry, None);
            return None;
        };
        if let Err(reason) = target.check(&after, self.safe, self.owners) {
            reject(reason, Some(&after));
            return None;
        }
        let Some(physical) = view(candidate, metrics, self.office, PHYSICAL_BOTTOM) else {
            reject(RecoveryRejection::UnknownGeometry, None);
            return None;
        };
        if !reading_guard(&physical, self.physical, self.owners) {
            reject(RecoveryRejection::Physical, Some(&physical));
            return None;
        }
        if !preserves_recovery_content(self.document, candidate, self.fixed) {
            reject(RecoveryRejection::Content, Some(&after));
            return None;
        }
        Some(after)
    }
}

fn embedded_working_lines(blocks: &[Block], budget: &mut Vec<u8>) {
    for block in blocks {
        match block {
            Block::AnswerSpace { lines } => budget.push(*lines),
            Block::FlowBox { content, .. } => embedded_working_lines(content, budget),
            Block::Table { value } => for cell in value.rows.iter().flatten() { embedded_working_lines(&cell.content, budget); },
            _ => {}
        }
    }
}

// Source order identifies each physical figure even when a selected row is
// rendered from a short-flow table. Compare the accepted sizes to the current
// layout so a trial cannot spend a fixed figure's width or working lines.
fn preserves_recovery_content(current: &ExportDocument, trial: &ExportDocument, fixed: &[bool]) -> bool {
    if current.questions.len() != trial.questions.len() { return false; }
    let (mut before_lines, mut after_lines) = (Vec::new(), Vec::new());
    for (a, b) in current.questions.iter().zip(&trial.questions) {
        if a.stable_id != b.stable_id || a.answer_lines != b.answer_lines { return false; }
        if a.tail_policy == crate::TailPolicy::Protected {
            if a.blocks != b.blocks { return false; }
        } else {
            before_lines.clear();
            after_lines.clear();
            embedded_working_lines(&a.blocks, &mut before_lines);
            embedded_working_lines(&b.blocks, &mut after_lines);
            if before_lines != after_lines { return false; }
        }
    }
    let previous = physical(current);
    let next = physical(trial);
    previous.len() == fixed.len() && next.len() == fixed.len() && previous.iter().zip(next).zip(fixed)
        .all(|((a,b),fixed)| a.png == b.png && (!fixed || (a.width_mm == b.width_mm && a.height_mm == b.height_mm)))
}

fn fixed_pictures(original: &ExportDocument) -> Vec<bool> {
    original.questions.iter().flat_map(|q| std::iter::repeat_n(
        q.tail_policy != crate::TailPolicy::AutoFigures, picture_count(&q.blocks))).collect()
}

pub(super) fn recover_output_tail(
    document: &mut ExportDocument,
    original: &ExportDocument,
    metrics: &(impl PrintMetrics + ?Sized),
    office: bool,
) -> Value {
    let inline_metrics = InlineMetrics(metrics);
    let metrics = &inline_metrics;
    let mut attempts = Vec::new();
    if document.inline_teacher() {
        return json!(attempts);
    }
    let body_width = document.layout_spec.body_width_mm();
    let min_prose = document.layout_spec.min_side_prose_mm;
    let target_mm = document.layout_spec.page_tail_target_mm;
    let max_red = document.layout_spec.max_spacing_reduction_pct;
    let min_scale = document.layout_spec.auto_picture_scale_range.0;
    let allow_tight = document.layout_spec.allow_tight_line_spacing;
    let body_font_pt = document.layout_spec.body_font_pt;
    // A recovered unit needs a real margin beyond the normal 1mm reserve in both
    // Office and PDF readers so single-line OMML/CJK drift never spills the unit.
    let recovery_bottom = SAFE_BOTTOM + 4. * PT_MM;
    let automatic = resizable_owners(original);
    let owners = movable_picture_owners(original);
    let fixed = fixed_pictures(original);
    let Some(initial) = view(document, metrics, office, SAFE_BOTTOM) else {
        return json!(attempts);
    };
    let mut last_recovered_page = None;
    for (page, retry) in (1..initial.pages).flat_map(|page| [(page, false), (page, true)]) {
        if retry && last_recovered_page != Some(page) { continue; }
        // A repair changes the next page's capacity. Recompute its boundary,
        // and use the ordinary budget to find failures so an already fitting
        // unit does not become an artificial target for more compression.
        let Some(before) = view(document, metrics, office, SAFE_BOTTOM) else { break; };
        let Some((_, gap, short)) = before.blank.iter().find(|(number, _, _)| *number == page) else { continue; };
        let entries = entries(document);
        let boundary = entries.iter().position(|entry| before.questions[entry.first][0] > page);
        let split = entries.iter().copied().find(|entry| {
            before.questions[entry.first][0] == page
                && before.questions[entry.end - 1][1] == page + 1
                && if document.questions[entry.first].kind == crate::QuestionKind::Solution {
                    entry.end == entry.first + 1 && ends_in_solution_picture(&document.questions[entry.first])
                } else { *short }
        });
        let (target, marginal) = match (split, boundary) {
            (Some(entry), _) => (entry, false),
            (None, Some(index)) if *gap > target_mm
                && before.questions[entries[index].first][0] == page + 1 => (entries[index], false),
            (None, Some(index)) if !office && !short && *gap <= target_mm && index >= 2
                && last_recovered_page == Some(page - 1) => {
                // Immediately after a repair, a first solution panel may be
                // predicted to fit by less than a line. Recheck the changed
                // short-to-solution boundary before accepting that result.
                let panel = entries[index - 1];
                let previous = entries[index - 2];
                if document.questions[panel.first].kind != crate::QuestionKind::Solution
                    || before.questions[panel.first] != [page; 3]
                    || document.questions[previous.end - 1].kind == crate::QuestionKind::Solution
                    || before.questions[previous.end - 1][1] != page
                {
                    continue;
                }
                (panel, true)
            }
            _ => continue,
        };
        // Mixed MathML and CJK may occupy one more line than the glyph-width
        // estimate. At an affected boundary require room for that line too.
        let candidate_bottom = recovery_bottom + if marginal { body_font_pt * 1.2 * PT_MM } else { 0. };
        let question = &document.questions[target.first];
        let solution = question.kind == crate::QuestionKind::Solution;
        let split_solution = split.is_some() && solution;
        let solution_picture = solution && ends_in_solution_picture(question);
        let calculation_entry=solution&&split.is_none()&&matches!(question.body_blocks(),[Block::Paragraph{content},Block::Table{value},..]
            if value.is_plain_calculation()&&super::super::single_line(content,body_width,metrics));
        let finish = if split.is_some() { target.end } else { target.first + 1 };
        let resize_target = !solution && automatic.contains(&target.first)
            && (split.is_none() || target.end == target.first + 1 && question.tail_policy == crate::TailPolicy::AutoFigures);
        let source = if split.is_some() {
            if !split_solution && !can_adjust_content(document, target, &automatic, true) { continue; }
            document.clone()
        } else if resize_target {
            match super::super::figure_choices::page_side_candidate(document, original, target.first, target.end, metrics) {
                Some(candidate) => candidate,
                None if target.end == target.first + 1 && can_adjust_content(document, target, &automatic, true) => document.clone(),
                None => continue,
            }
        } else {
            // Text-only short questions and ordinary solution bodies can also
            // use this space. Their appended working lines can continue.
            if target.end != target.first + 1 || question.tail_policy == crate::TailPolicy::Protected
                || question.starts_new_page() || !safe_blocks(crate::model::split_working_tail(question.body_blocks()).0) || visible_heading(&question.blocks)
                || (!solution && figures(&question.blocks) != 0 && !crate::model::picture_choice_panel(question.body_blocks()))
            {
                continue;
            }
            document.clone()
        };
        // Reopening the incoming owner need not turn every remaining owner
        // into an independent side layout on the following page.
        let source = if split.is_none() && resize_target && target.end - target.first >= 3 {
            let row_first = ((target.first + 1)..target.end)
                .find(|&i| automatic.contains(&i))
                .unwrap_or(target.end);
            if target.end.saturating_sub(row_first) >= 2 {
                super::super::figure_choices::page_row_candidate(&source, original, row_first, target.end, metrics)
                    .map_or(source, |(candidate, _)| candidate)
            } else {
                source
            }
        } else { source };
        if !same_images(document, &source) {
            continue;
        }
        let mut target_reference = Vec::new();
        if split.is_some() && resize_target {
            collect_pictures(&original.questions[target.first].blocks, &mut target_reference);
        }
        let Some(physical) = view(document, metrics, office, PHYSICAL_BOTTOM) else { continue; };
        let mut prefix = Vec::new();
        for entry in entries.iter().rev().filter(|entry| entry.end <= target.first) {
            let on_page = before.questions[entry.first][0] == page
                && before.questions[entry.end - 1][2] == page;
            let first = &document.questions[entry.first];
            let same_work = spacing_context(first, question);
            // Prior solutions can donate ordinary paragraph gaps while keeping
            // all fixed diagrams, explicit breaks and writing lines intact.
            let solution_spacing = entry.end == entry.first + 1 && first.kind == crate::QuestionKind::Solution
                && first.tail_policy != crate::TailPolicy::Protected && !first.starts_new_page()
                && safe_blocks(crate::model::split_working_tail(first.body_blocks()).0) && !visible_heading(&first.blocks);
            if on_page && (!(calculation_entry || solution_picture) || same_work)
                && (solution_spacing || can_adjust_content(document, *entry, &automatic, true))
                && !document.short_flows.iter().any(|f| f.first == entry.first) {
                prefix.push(*entry);
            } else if solution_picture {
                // Only borrow from the contiguous run immediately before this solution.
                break;
            }
        }
        prefix.reverse();
        let rejections=std::cell::RefCell::new(Vec::<Value>::new());
        let counts = std::cell::RefCell::new(std::collections::BTreeMap::<&str, usize>::new());
        let evaluated = std::cell::Cell::new(0usize);
        let recovery = RecoveryTarget { first: target.first, end: finish, page, goal: if calculation_entry {
            RecoveryGoal::CalculationEntrance
        } else { RecoveryGoal::CompleteBody { reserve_mm: candidate_bottom } } };
        let recovery = if resize_target && !office && !calculation_entry {
            // At a newly reopened figure boundary, reserve the printed caption
            // tail as well as the normal rounding margin before restoring scale.
            let extra = Spacing::reduced(max_red, false).figure_after;
            RecoveryTarget {goal: RecoveryGoal::CompleteBody {reserve_mm: candidate_bottom + extra}, ..recovery}
        } else {recovery};
        let baseline = RecoveryBaseline { document, safe: &before, physical: &physical, owners: &owners, fixed: &fixed, office };
        let reject=|reason:RecoveryRejection,after:Option<&View>|{
            let reason = reason.name();
            *counts.borrow_mut().entry(reason).or_default() += 1;
            if crate::layout_engine::detailed_report() && calculation_entry && let Some(after) = after
                && !rejections.borrow().iter().any(|r|r["reason"]==reason) {
                rejections.borrow_mut().push(json!({"reason":reason,"target_pages":after.questions[target.first],"page_tails":after.blank,"tail_cost":[tail_cost_with_target(&before,target_mm),tail_cost_with_target(after,target_mm)],"later_questions":after.questions.iter().zip(&before.questions).enumerate().filter_map(|(i,(a,b))|((0..3).any(|j|a[j]>b[j])).then_some(i+1)).collect::<Vec<_>>()}));
            }
        };
        let verify = |candidate: &ExportDocument| -> Option<f64> {
            evaluated.set(evaluated.get() + 1);
            let after = baseline.evaluate(&recovery, candidate, metrics, reject)?;
            let restores_separation = owners.iter().enumerate().any(|(index, owner)| owner.is_some_and(|owner|
                after.pictures[index].saturating_sub(after.questions[owner][0])
                    < before.pictures[index].saturating_sub(before.questions[owner][0])));
            let remaining = after.blank.iter().find(|(number, _, _)| *number == page).map_or(0., |(_, gap, _)| *gap);
            // A complete calculation row entering earlier is a strict reading
            // improvement: the guards already forbid later text/pictures or
            // extra pages. A different later table break must not veto it by
            // decorative white-space cost alone.
            let breaks_shared_row = target.end > target.first + 1;
            let severe_hole_mm = document.layout_spec.usable_height_mm() * 0.20;
            let tail_cost_ok = if solution && !short && split.is_none() {
                accepts_solution_tail_cost(&before, &after, target_mm, page, marginal)
            } else if !solution && !short && split.is_none() {
                // Moving a short question onto a solution-ending page flips
                // `short` from false to true on `page`, which would falsely
                // charge `page` from 0 to (gap-target)^2 under short-only cost.
                // Guard non-target pages under both short and physical budgets,
                // and require a genuine severe-hole reduction before splitting
                // a shared short-question figure row.
                let other_short_ok = tail_cost_excluding(&after, target_mm, Some(page))
                    <= tail_cost_excluding(&before, target_mm, Some(page)) + 0.01;
                let other_physical_ok = nonfinal_space_cost(&after, target_mm, Some(page))
                    <= nonfinal_space_cost(&before, target_mm, Some(page)) + 0.01;
                let target_ok = if breaks_shared_row {
                    *gap >= severe_hole_mm && (*gap - remaining) >= 11.0
                } else {
                    nonfinal_space_cost(&after, target_mm, None)
                        <= nonfinal_space_cost(&before, target_mm, None) + 0.01
                };
                other_short_ok && other_physical_ok && target_ok
            } else if split.is_some() {
                tail_cost_excluding(&after, target_mm, Some(page))
                    <= tail_cost_excluding(&before, target_mm, Some(page)) + 0.01
            } else {
                tail_cost_with_target(&after, target_mm)
                    <= tail_cost_with_target(&before, target_mm) + 0.01
            };
            if !calculation_entry && after.pages == before.pages && !restores_separation && !tail_cost_ok {
                reject(RecoveryRejection::OtherTails,Some(&after));
                return None;
            }
            if calculation_entry {
                let whole_on_page = after.questions[target.first][1] == page;
                let clearance = if whole_on_page {
                    after.body_clearance[target.first]
                } else {
                    remaining + SAFE_BOTTOM
                };
                if clearance < candidate_bottom {
                    reject(RecoveryRejection::Rounding, Some(&after));
                    return None;
                }
            }
            // Maximum tightening is only a feasibility seed. It can leave more
            // white space even after a complete row moves up; rejecting it here
            // prevents the restoration pass from putting normal spacing back.
            let improved = calculation_entry&&after.questions[target.first][0]<before.questions[target.first][0]
                || split.is_some()
                || if marginal { remaining > *gap } else { remaining < *gap };
            if !improved {
                reject(RecoveryRejection::NoGain,Some(&after));
                return None;
            }
            Some(remaining)
        };
        let min_ratio = f64::from(min_scale) / 100.0;
        let make_trial = |source: &ExportDocument, scale: u8, reduction: u8, tight: bool| -> Option<(ExportDocument, f64)> {
            let mut candidate = source.clone();
            for index in prefix.iter().flat_map(|entry| entry.first..entry.end).chain(target.first..finish) {
                let question = &mut candidate.questions[index];
                question.spacing_reduction = question.spacing_reduction.max(reduction);
                if tight && allow_tight && question.kind != crate::QuestionKind::Solution {
                    question.tight_line_spacing = true;
                }
            }
            if resize_target {
                let body = &mut candidate.questions[target.first].blocks;
                scale_figures(body, f64::from(scale) / 100.);
                resize_columns_with_spec(body, min_prose, metrics)?;
                if scale < 100 && !target_reference.is_empty() {
                    let mut pictures = Vec::new();
                    collect_pictures(body, &mut pictures);
                    if pictures.len() != target_reference.len() || pictures.iter().zip(&target_reference).any(|(picture, reference)| {
                        picture.png != reference.png || picture.width_mm + 1e-6 < reference.width_mm * min_ratio
                            || picture.height_mm + 1e-6 < reference.height_mm * min_ratio
                    }) {
                        return None;
                    }
                }
                crate::answer_alignment::plan_range(&mut candidate, target.first..finish, metrics);
            }
            let remaining = verify(&candidate)?;
            Some((candidate, remaining))
        };
        let search = |source: &ExportDocument, tight| {
            for scale in ((if resize_target { min_scale } else { 100 })..=100).rev() {
                let Some((candidate, gap)) = make_trial(source, scale, max_red, tight) else { continue; };
                return (0..max_red).find_map(|reduction| {
                    make_trial(source, scale, reduction, tight).map(|(trial, gap)| (trial, scale, reduction, gap))
                }).or(Some((candidate, scale, max_red, gap)));
            }
            None
        };
        let mut reopened = None;
        let mut prefix_scale = None;
        let mut tight_lines = false;
        let side_alternatives = || {
            if solution && target.end == target.first + 1 {
                return super::super::figure_choices::solution_side_candidates(&source, target.first, metrics);
            }
            if !resize_target { return Vec::new(); }
            if split.is_none() && target.end > target.first + 1 {
                if target.end - target.first < 3 { return Vec::new(); }
                return super::super::figure_choices::page_side_candidate(
                    document, original, target.first, target.end, metrics)
                    .filter(|candidate| same_images(document, candidate))
                    .into_iter().collect();
            }
            use super::super::figure_choices::{page_options_side_candidate, page_side_candidate};
            let mut out = Vec::new();
            if let Some(c) = page_side_candidate(document, original, target.first, target.end, metrics)
                .filter(|candidate| same_images(document, candidate))
            {
                out.push(c);
            }
            if let Some(c) = page_options_side_candidate(document, original, target.first, target.end, metrics)
                .filter(|candidate| same_images(document, candidate))
            {
                out.push(c);
            }
            out
        };
        let mut sides = None;
        let selected = search(&source, false).or_else(|| {
            let candidates = sides.get_or_insert_with(side_alternatives);
            candidates.iter().find_map(|draft| search(draft, false))
        }).or_else(|| {
            for entry in prefix.iter().rev() {
                let options = if source.questions[entry.first].kind == crate::QuestionKind::Solution {
                    super::super::figure_choices::solution_side_candidates(&source, entry.first, metrics)
                } else if automatic.contains(&entry.first) {
                    super::super::figure_choices::page_side_candidate(&source, original, entry.first, entry.end, metrics)
                        .into_iter().collect()
                } else {continue;};
                for alternative in options {
                    if alternative.questions[entry.first..entry.end] == source.questions[entry.first..entry.end]
                        || !same_images(document, &alternative) { continue; }
                    if let Some(trial) = search(&alternative, false) {
                        reopened = Some([entry.first + 1, entry.end]);
                        return Some(trial);
                    }
                    // A side layout upstream and one in the incoming unit can
                    // save enough space together even if each alone cannot.
                    for next in sides.get_or_insert_with(side_alternatives).iter() {
                        let mut combined = alternative.clone();
                        combined.questions[target.first..target.end].clone_from_slice(&next.questions[target.first..target.end]);
                        if let Some(trial) = search(&combined, false) {
                            reopened = Some([entry.first + 1, entry.end]);
                            return Some(trial);
                        }
                    }
                }
            }
            None
        }).or_else(|| {
            if marginal { return None; }
            // These are complete automatic entries wholly on the receiving
            // page. Scale their reference pictures together with the incoming
            // unit before considering tighter ordinary body lines.
            let with_prefix_scale = |scale| {
                let mut draft = source.clone();
                let mut changed = false;
                for entry in &prefix {
                    if !group_allows_picture_scaling(document, *entry)
                        || !(entry.first..entry.end).any(|index| automatic.contains(&index))
                        || (entry.first..entry.end).any(|index| !automatic.contains(&index)
                            && figures(&original.questions[index].blocks)>0) { continue; }
                    let mut questions = draft.questions[entry.first..entry.end].to_vec();
                    if !restore_picture_sizes(&original.questions[entry.first..entry.end], &mut questions) { continue; }
                    for question in &mut questions {
                        scale_figures(&mut question.blocks, f64::from(scale) / 100.);
                    }
                    if questions.iter_mut().any(|question| resize_columns_with_spec(&mut question.blocks, min_prose, metrics).is_none()) { continue; }
                    draft.questions[entry.first..entry.end].clone_from_slice(&questions);
                    changed = true;
                }
                changed.then_some(draft)
            };
            let smallest = (min_scale < 100).then(|| with_prefix_scale(min_scale)).flatten();
            let tight_modes: &[bool] = if allow_tight { &[false, true] } else { &[false] };
            for &tight in tight_modes {
                if tight {
                    if let Some(trial) = search(&source, true) {
                        tight_lines = true;
                        return Some(trial);
                    }
                    if let Some(trial) = sides.get_or_insert_with(side_alternatives).iter().find_map(|draft| search(draft, true)) {
                        tight_lines = true;
                        return Some(trial);
                    }
                }
                let Some(mut trial) = smallest.as_ref().and_then(|draft| search(draft, tight)) else { continue; };
                let mut selected_scale = min_scale;
                // Restore the earlier images as far as the accepted placement
                // permits, then restore ordinary spacing with that geometry.
                for percent in (min_scale.saturating_add(1)..=100).rev() {
                    let Some(draft) = with_prefix_scale(percent) else { continue; };
                    if make_trial(&draft, trial.1, max_red, tight).is_some() {
                        if let Some(restored) = search(&draft, tight) {
                            trial = restored;
                            selected_scale = percent;
                            break;
                        }
                    }
                }
                prefix_scale = Some(selected_scale);
                tight_lines = tight;
                return Some(trial);
            }
            None
        }).or_else(|| {
            // When whole-question placement cannot enter the open space, try safe
            // semantic-segment splitting:
            // 1. Multi-row plain calculation tables (split between logical prompt+working rows).
            // 2. Severe voids (>= 85 mm) before tall multi-section solution questions with
            //    clean structural boundaries (never detaching prose from deferred figures).
            if marginal || split.is_some() || !solution || target.end != target.first + 1 {
                return None;
            }
            let target_q = &source.questions[target.first];
            if target_q.allow_body_split
                || target_q.starts_new_page()
                || target_q.tail_policy == crate::TailPolicy::Protected
            {
                return None;
            }
            let reading_target = crate::model::split_working_tail(target_q.body_blocks()).0;
            crate::box_contract::semantic_body_segments(reading_target)?;
            let mut split_source = source.clone();
            split_source.questions[target.first].allow_body_split = true;
            if calculation_entry {
                return search(&split_source, false);
            }
            if *gap < 85.0 {
                return None;
            }
            let split_recovery = RecoveryTarget {
                first: target.first,
                end: finish,
                page,
                goal: RecoveryGoal::CalculationEntrance,
            };
            for reduction in 0..=max_red {
                let mut candidate = split_source.clone();
                for idx in prefix.iter().flat_map(|e| e.first..e.end).chain(target.first..finish) {
                    candidate.questions[idx].spacing_reduction =
                        candidate.questions[idx].spacing_reduction.max(reduction);
                }
                evaluated.set(evaluated.get() + 1);
                let Some(after) = baseline.evaluate(&split_recovery, &candidate, metrics, reject) else {
                    continue;
                };
                let remaining = after
                    .blank
                    .iter()
                    .find(|(number, _, _)| *number == page)
                    .map_or(0., |(_, g, _)| *g);
                let whole_on_page = after.questions[target.first][1] == page;
                let clearance = if whole_on_page {
                    after.body_clearance[target.first]
                } else {
                    remaining + SAFE_BOTTOM
                };
                if clearance < candidate_bottom {
                    reject(RecoveryRejection::Rounding, Some(&after));
                    continue;
                }
                if !whole_on_page && (*gap - remaining) < 30.0 {
                    reject(RecoveryRejection::NoGain, Some(&after));
                    continue;
                }
                if remaining < *gap {
                    return Some((candidate, 100, reduction, remaining));
                }
            }
            None
        });
        if let Some((mut candidate, scale, reduction, mut remaining)) = selected {
            let mut restored_lines = Vec::new();
            if tight_lines {
                // A successful trial only establishes a safe compact limit.
                // Restore complete units to their normal line spacing before
                // the decorative pass considers enlarging any diagram.
                let target_body = Entry { first: target.first, end: finish };
                for entry in std::iter::once(target_body).chain(prefix.iter().rev().copied()) {
                    let changed = (entry.first..entry.end).filter(|&index| {
                        candidate.questions[index].tight_line_spacing && !document.questions[index].tight_line_spacing
                    }).collect::<Vec<_>>();
                    if changed.is_empty() { continue; }
                    for &index in &changed { candidate.questions[index].tight_line_spacing = false; }
                    if let Some(gap) = verify(&candidate) {
                        remaining = gap;
                        restored_lines.push([entry.first + 1, entry.end]);
                    } else {
                        for index in changed { candidate.questions[index].tight_line_spacing = true; }
                    }
                }
                if remaining > target_mm {
                    for entry in std::iter::once(target_body).chain(prefix.iter().rev().copied()) {
                        let saved = candidate.questions[entry.first..entry.end].iter()
                            .map(|question| question.spacing_reduction).collect::<Vec<_>>();
                        for reduction in [0, 5, 10, 15] {
                            for (offset, old) in saved.iter().copied().enumerate() {
                                let index = entry.first + offset;
                                candidate.questions[index].spacing_reduction =
                                    old.min(reduction.max(original.questions[index].spacing_reduction));
                            }
                            if let Some(gap) = verify(&candidate) {
                                remaining = gap;
                                break;
                            }
                            for (question, old) in candidate.questions[entry.first..entry.end].iter_mut().zip(&saved) {
                                question.spacing_reduction = *old;
                            }
                        }
                    }
                }
            }
            *document = candidate;
            // Short-question recovery can open a new entrance for following solutions.
            // Finishing a solution already on the page only needs the ordinary page retry.
            let continuation = if split_solution { json!([]) } else {
                recover_following_solutions(document, original, metrics, office)
            };
            last_recovered_page = Some(page);
            attempts.push(json!({"page":page,"question":target.first+1,"reopened_through":target.end,
                "status":"recovered","before_mm":gap,"remaining_mm":remaining,"scale_percent":scale,
                "spacing_reduction_percent":reduction,"prefix_scale_percent":prefix_scale,
                "calculation_entry":calculation_entry,"split_solution_picture":split_solution,"trial_rejections":rejections.into_inner(),
                "tight_line_spacing":tight_lines,"restored_line_spacing":restored_lines,
                "reopened_on_current_page":reopened,"marginal_fit":marginal,"following_solution_recovery":continuation}));
        } else {
            attempts.push(json!({"page":page,"question":target.first+1,"reopened_through":target.end,
                "status":"bounded-trial-rejected","before_mm":gap,"marginal_fit":marginal,
                "calculation_entry":calculation_entry,"split_solution_picture":split_solution,"trial_rejections":rejections.into_inner()}));
        }
        if let Some(record) = attempts.last_mut() {
            record["evaluated_candidates"] = evaluated.get().into();
            record["rejection_counts"] = json!(counts.into_inner());
            if !crate::layout_engine::detailed_report() { record.as_object_mut().unwrap().remove("trial_rejections"); }
        }
    }
    json!(attempts)
}

pub(super) fn recover_following_solutions(document: &mut ExportDocument, original: &ExportDocument, metrics: &(impl PrintMetrics + ?Sized), office: bool) -> Value {
    let automatic = document.questions.iter().enumerate()
        .filter_map(|(index, q)| (q.tail_policy == crate::TailPolicy::AutoFigures).then_some(index)).collect();
    let mut changes = Vec::new();
    if document.inline_teacher() { return json!(changes); }
    let min_prose = document.layout_spec.min_side_prose_mm;
    let min_scale = document.layout_spec.auto_picture_scale_range.0;
    let allow_tight = document.layout_spec.allow_tight_line_spacing;
    let pending = document.questions.iter().enumerate().filter_map(|(index, q)| {
        (q.kind == crate::QuestionKind::Solution && q.tail_policy == crate::TailPolicy::AutoFigures
            && q.answer_lines == 0 && q.spacing_reduction == 0 && !q.compact_spacing && !q.starts_new_page()
            && !document.on_figure_answers.iter().any(|o| o.question == index)
            && safe_blocks(&q.blocks) && !visible_heading(&q.blocks) && figures(&q.blocks) > 0).then_some(index)
    }).collect::<Vec<_>>();
    let tight_modes: &[bool] = if allow_tight { &[false, true] } else { &[false] };
    let owners = movable_picture_owners(original);
    let fixed = fixed_pictures(original);
    for target in pending {
        // Earlier recovery can move later questions to a different page or
        // already finish them. Guard each trial against the latest commit.
        let Some(before) = view(document, metrics, office, SAFE_BOTTOM) else { break; };
        let Some(physical) = view(document, metrics, office, PHYSICAL_BOTTOM) else { break; };
        if document.questions[target].spacing_reduction != 0 { continue; }
        let [start, body_end, _] = before.questions[target];
        let page = if start < body_end {
            start
        } else if target > 0 && before.questions[target - 1][2] + 1 == start {
            start - 1
        } else { continue };
        let recovery = RecoveryTarget { first: target, end: target+1, page, goal: RecoveryGoal::CompleteBody { reserve_mm: 0. } };
        let baseline = RecoveryBaseline { document, safe: &before, physical: &physical, owners: &owners, fixed: &fixed, office };
        for &tight in tight_modes {
            let mut candidate = document.clone();
            if tight {
                for entry in entries(document).into_iter().rev().filter(|entry| entry.end <= target) {
                    if before.questions[entry.first][0] != page || before.questions[entry.end - 1][2] != page
                        || !eligible(document, entry, true)
                        || !spacing_context(&document.questions[entry.end - 1], &document.questions[target]) {
                        break;
                    }
                    for question in &mut candidate.questions[entry.first..entry.end] {
                        if question.kind != crate::QuestionKind::Solution { question.tight_line_spacing = true; }
                    }
                }
            }
            let report = super::combine_with_progress(&mut candidate, metrics, &automatic, &mut |_, _| {});
            // The combined supplement uses its one-point rounding reserve.
            // Finish with the normal output budget, restoring the target from
            // its immutable reference before each absolute 100%..90% trial.
            let mut accepted = None;
            for scale in (min_scale..=100).rev() {
                let mut trial = candidate.clone();
                if !restore_picture_sizes(&original.questions[target..target+1], &mut trial.questions[target..target+1]) { break; }
                scale_figures(&mut trial.questions[target].blocks, f64::from(scale) / 100.);
                if resize_columns_with_spec(&mut trial.questions[target].blocks, min_prose, metrics).is_none() { continue; }
                if baseline.evaluate(&recovery, &trial, metrics, |_, _| {}).is_some() {
                    accepted = Some((trial, scale));
                    break;
                }
            }
            let Some((candidate, scale)) = accepted else { continue; };
            *document = candidate;
            changes.push(json!({"question":target+1,"page":page,"short_line_spacing":tight,"picture_scale_percent":scale,"combined":report}));
            break;
        }
    }
    json!(changes)
}

fn adjust_on_figure_blocks(
    blocks: &mut [Block],
    meta: &crate::OnFigureAnswer,
    clearance_factor: f64,
    width_factor: f64,
) -> bool {
    let mut changed = false;
    for block in blocks {
        if let Block::Table { value } = block
            && value.role == TableRole::Figures
            && value.rows.len() == 1
            && value.rows[0].len() == 1
        {
            let content = &mut value.rows[0][0].content;
            let has_top = matches!(content.first(), Some(Block::FlowBox { content: c, .. }) if c.is_empty());
            let has_bottom = content.len() >= 2
                && matches!(content.last(), Some(Block::FlowBox { content: c, .. }) if c.is_empty());
            let has_fig = content.iter().any(|b| matches!(b, Block::Figure { .. }));
            if (has_top || has_bottom) && has_fig {
                if has_top
                    && let Some(Block::FlowBox { height_mm, .. }) = content.first_mut()
                {
                    let min_h = meta.min_top_mm.min(*height_mm);
                    *height_mm = min_h + (*height_mm - min_h) * clearance_factor;
                    changed = true;
                }
                if has_bottom
                    && let Some(Block::FlowBox { height_mm, .. }) = content.last_mut()
                {
                    let min_h = meta.min_bottom_mm.min(*height_mm);
                    *height_mm = min_h + (*height_mm - min_h) * clearance_factor;
                    changed = true;
                }
                if width_factor < 1.0 - 1e-9 {
                    let mut tight_col: Option<f64> = None;
                    for item in content.iter_mut() {
                        if let Block::Figure { value: fig } = item
                            && fig.width_mm > meta.min_width_mm + 1e-6
                        {
                            let old_w = fig.width_mm;
                            let target_w =
                                meta.min_width_mm + (old_w - meta.min_width_mm) * width_factor;
                            let ratio = target_w / old_w;
                            fig.width_mm = target_w;
                            fig.height_mm *= ratio;
                            if value.columns_mm.len() == 1
                                && (value.columns_mm[0] - old_w).abs() < 1.0
                            {
                                tight_col = Some(target_w);
                            }
                            changed = true;
                        }
                    }
                    if let Some(new_col) = tight_col {
                        value.columns_mm[0] = new_col;
                    }
                }
            }
        }
    }
    changed
}

/// Page-preserving adaptation for drawing-on-figure base blocks (`usage="on_figure"`):
/// keep full enlarged size and compass/arc clearance when it adds no extra page;
/// if it would increase total page count, first trim only the extra clearance
/// toward `[min_top_mm, min_bottom_mm]`, then moderate width toward `min_width_mm`
/// while preserving exact aspect ratio. If even minimums require the extra page,
/// retain full generous dimensions without needless shrinkage.
pub(super) fn adapt_on_figure_answers(
    document: &mut ExportDocument,
    metrics: &(impl PrintMetrics + ?Sized),
    office: bool,
) -> Value {
    let mut adjustments = Vec::new();
    if document.inline_teacher() || document.on_figure_answers.is_empty() {
        return json!({"adjustments": adjustments});
    }
    let inline_metrics = InlineMetrics(metrics);
    let metrics = &inline_metrics;
    let Some(before) = view(document, metrics, office, SAFE_BOTTOM) else {
        return json!({"adjustments": adjustments});
    };
    let mut min_doc = document.clone();
    let mut touched = false;
    for meta in &document.on_figure_answers {
        if let Some(q) = min_doc.questions.get_mut(meta.question) {
            touched |= adjust_on_figure_blocks(&mut q.blocks, meta, 0.0, 0.0);
        }
    }
    if !touched {
        return json!({"adjustments": adjustments});
    }
    let Some(min_view) = view(&min_doc, metrics, office, SAFE_BOTTOM) else {
        return json!({"adjustments": adjustments});
    };
    if min_view.pages >= before.pages {
        return json!({"adjustments": adjustments});
    }
    let target_pages = min_view.pages;
    // Stage 1: trim clearance only while preserving 100% enlarged figure size.
    for step in (0..=9).rev() {
        let cf = f64::from(step) / 10.0;
        let mut trial = document.clone();
        for meta in &document.on_figure_answers {
            if let Some(q) = trial.questions.get_mut(meta.question) {
                adjust_on_figure_blocks(&mut q.blocks, meta, cf, 1.0);
            }
        }
        if view(&trial, metrics, office, SAFE_BOTTOM).is_some_and(|v| v.pages <= target_pages) {
            for meta in &document.on_figure_answers {
                adjustments.push(json!({
                    "question": meta.question + 1,
                    "pages_before": before.pages,
                    "pages_after": target_pages,
                    "clearance_factor": cf,
                    "width_factor": 1.0,
                }));
            }
            *document = trial;
            return json!({"adjustments": adjustments});
        }
    }
    // Stage 2: clearance at minimum, moderate figure width toward readable floor.
    for step in (0..=19).rev() {
        let wf = f64::from(step) / 20.0;
        let mut trial = document.clone();
        for meta in &document.on_figure_answers {
            if let Some(q) = trial.questions.get_mut(meta.question) {
                adjust_on_figure_blocks(&mut q.blocks, meta, 0.0, wf);
            }
        }
        if view(&trial, metrics, office, SAFE_BOTTOM).is_some_and(|v| v.pages <= target_pages) {
            for meta in &document.on_figure_answers {
                adjustments.push(json!({
                    "question": meta.question + 1,
                    "pages_before": before.pages,
                    "pages_after": target_pages,
                    "clearance_factor": 0.0,
                    "width_factor": wf,
                }));
            }
            *document = trial;
            return json!({"adjustments": adjustments});
        }
    }
    json!({"adjustments": adjustments})
}

/// Bounded sparse-tail page recovery for teacher-edition answer sections:
/// - In `EndFull` / `EndCompact`, adjusts ONLY `answer_appendix_spacing_reduction`
///   without touching front questions, font sizes, or figure dimensions.
/// - In `InlineFull`, tries answers-only spacing reduction first, then bounded
///   question+answer spacing reduction (<= max_spacing_reduction_pct), accepting
///   only candidates that strictly reduce page count on the output reader without
///   worsening the companion reader.
pub(super) fn recover_answer_sections(
    d: &mut ExportDocument,
    m: &(impl PrintMetrics + ?Sized),
    office: bool,
) -> Value {
    const SPARSE_TAIL_MM: f64 = 65.0;
    let inline_metrics = InlineMetrics(m);
    let m = &inline_metrics;
    let max_red = d.layout_spec.max_spacing_reduction_pct.min(20);
    if max_red == 0 {
        return json!({"applied": false, "reason": "zero_budget"});
    }
    let mut steps: Vec<u8> = (2..=max_red).step_by(2).collect();
    if steps.last().copied() != Some(max_red) {
        steps.push(max_red);
    }

    let usable = d.layout_spec.usable_height_mm();
    let line_mm = office_body_line_pitch_mm(&d.layout_spec, m);

    if d.has_appendix() && !d.answer_appendix.is_empty() && d.answer_appendix_spacing_reduction == 0 {
        let Some(base_out) = measure_appendix_section(d, m, office, SAFE_BOTTOM, 0, false) else {
            return json!({"applied": false, "mode": "appendix", "reason": "unmeasured"});
        };
        let base_other = measure_appendix_section(d, m, !office, SAFE_BOTTOM, 0, false);
        if base_out.pages >= 2 && base_out.last_used_mm <= SPARSE_TAIL_MM {
            for &red in &steps {
                let Some(cand_out) = measure_appendix_section(d, m, office, SAFE_BOTTOM, red, false) else {
                    continue;
                };
                if cand_out.pages >= base_out.pages {
                    continue;
                }
                let margin_left = usable - SAFE_BOTTOM - cand_out.last_used_mm;
                if margin_left < line_mm {
                    continue;
                }
                let Some(guarded_out) =
                    measure_appendix_section(d, m, office, SAFE_BOTTOM + line_mm, red, false)
                else {
                    continue;
                };
                if guarded_out.pages >= base_out.pages {
                    continue;
                }
                let other_ok = match (&base_other, measure_appendix_section(d, m, !office, SAFE_BOTTOM, red, false)) {
                    (Some(b), Some(c)) => c.pages <= b.pages,
                    (Some(_), None) => false,
                    (None, _) => true,
                };
                if !other_ok {
                    continue;
                }
                d.answer_appendix_spacing_reduction = red;
                return json!({
                    "applied": true,
                    "mode": "appendix",
                    "pages_before": base_out.pages,
                    "pages_after": cand_out.pages,
                    "spacing_reduction": red,
                    "last_used_mm_before": base_out.last_used_mm,
                    "last_used_mm_after": cand_out.last_used_mm,
                    "margin_left_mm": margin_left,
                });
            }
        }
        // Route B: when rigid appendix measurement masks a real 1-line splittable-layout tail
        // (e.g., rigid = split + 1, split margin insufficient at 0% reduction), try bounded
        // reduction until the splittable appendix meets the full cumulative `(pages - 1) * line_mm`
        // safety margin without worsening either rigid Office pages or PDF pages.
        if office
            && base_out.pages >= 2
            && let Some(split_base) =
                measure_appendix_section_inner(d, m, true, SAFE_BOTTOM, 0, true)
            && split_base.pages + 1 == base_out.pages
        {
            let needed_base_margin =
                f64::from(split_base.pages.max(1) as u32) * line_mm;
            let base_split_margin = usable - SAFE_BOTTOM - split_base.last_used_mm;
            if base_split_margin < needed_base_margin {
                for &red in &steps {
                    let (Some(cand_rigid), Some(cand_split)) = (
                        measure_appendix_section_inner(d, m, true, SAFE_BOTTOM, red, false),
                        measure_appendix_section_inner(d, m, true, SAFE_BOTTOM, red, true),
                    ) else {
                        continue;
                    };
                    if cand_rigid.pages > base_out.pages || cand_split.pages > split_base.pages {
                        continue;
                    }
                    let needed_margin =
                        f64::from(cand_split.pages.max(1) as u32) * line_mm;
                    let margin_left = usable - SAFE_BOTTOM - cand_split.last_used_mm;
                    if margin_left < needed_margin {
                        continue;
                    }
                    let Some(guarded_split) = measure_appendix_section_inner(
                        d,
                        m,
                        true,
                        SAFE_BOTTOM + line_mm,
                        red,
                        true,
                    ) else {
                        continue;
                    };
                    if guarded_split.pages > split_base.pages {
                        continue;
                    }
                    let other_ok = match (&base_other, measure_appendix_section(d, m, false, SAFE_BOTTOM, red, false)) {
                        (Some(b), Some(c)) => c.pages <= b.pages,
                        (Some(_), None) => false,
                        (None, _) => true,
                    };
                    if !other_ok {
                        continue;
                    }
                    d.answer_appendix_spacing_reduction = red;
                    return json!({
                        "applied": true,
                        "mode": "appendix_splittable_tail",
                        "pages_before": base_out.pages,
                        "pages_after": cand_split.pages,
                        "spacing_reduction": red,
                        "last_used_mm_before": split_base.last_used_mm,
                        "last_used_mm_after": cand_split.last_used_mm,
                        "margin_left_mm": margin_left,
                    });
                }
            }
        }
        return json!({
            "applied": false,
            "mode": "appendix",
            "pages": base_out.pages,
            "last_used_mm": base_out.last_used_mm,
            "reason": if base_out.pages < 2 || base_out.last_used_mm > SPARSE_TAIL_MM {
                "not_sparse"
            } else {
                "unrecoverable_within_budget"
            },
        });
    }

    if d.inline_teacher()
        && d.questions
            .iter()
            .all(|q| q.answer.as_ref().is_none_or(|a| a.spacing_reduction == 0))
    {
        let Some(base_out) = view(d, m, office, SAFE_BOTTOM) else {
            return json!({"applied": false, "mode": "inline", "reason": "unmeasured"});
        };
        if base_out.pages < 2 || base_out.last_used_mm > SPARSE_TAIL_MM {
            return json!({
                "applied": false,
                "mode": "inline",
                "pages": base_out.pages,
                "last_used_mm": base_out.last_used_mm,
            });
        }
        let base_other = view(d, m, !office, SAFE_BOTTOM);
        for (stage_name, touch_questions) in [
            ("inline_answers_only", false),
            ("inline_question_and_answer_spacing", true),
        ] {
            for &red in &steps {
                let mut trial = d.clone();
                let mut changed = false;
                for q in &mut trial.questions {
                    if touch_questions && q.tail_policy != crate::TailPolicy::Protected {
                        let next_red = q.spacing_reduction.max(red);
                        if next_red != q.spacing_reduction {
                            q.spacing_reduction = next_red;
                            changed = true;
                        }
                    }
                    if let Some(a) = q.answer.as_mut().filter(|a| a.reviewed) {
                        let next_red = a.spacing_reduction.max(red);
                        if next_red != a.spacing_reduction {
                            a.spacing_reduction = next_red;
                            changed = true;
                        }
                    }
                }
                if !changed {
                    continue;
                }
                let Some(cand_out) = view(&trial, m, office, SAFE_BOTTOM) else {
                    continue;
                };
                if cand_out.pages >= base_out.pages {
                    continue;
                }
                let margin_left = usable - SAFE_BOTTOM - cand_out.last_used_mm;
                if margin_left < line_mm {
                    continue;
                }
                let Some(guarded_out) = view(&trial, m, office, SAFE_BOTTOM + line_mm) else {
                    continue;
                };
                if guarded_out.pages >= base_out.pages {
                    continue;
                }
                let other_ok = match (&base_other, view(&trial, m, !office, SAFE_BOTTOM)) {
                    (Some(b), Some(c)) => c.pages <= b.pages,
                    (Some(_), None) => false,
                    (None, _) => true,
                };
                if !other_ok {
                    continue;
                }
                *d = trial;
                return json!({
                    "applied": true,
                    "mode": stage_name,
                    "pages_before": base_out.pages,
                    "pages_after": cand_out.pages,
                    "spacing_reduction": red,
                    "last_used_mm_before": base_out.last_used_mm,
                    "last_used_mm_after": cand_out.last_used_mm,
                    "margin_left_mm": margin_left,
                });
            }
        }
        return json!({
            "applied": false,
            "mode": "inline",
            "pages": base_out.pages,
            "last_used_mm": base_out.last_used_mm,
            "reason": "unrecoverable_within_budget",
        });
    }

    json!({"applied": false, "reason": "not_applicable"})
}

fn option_row_profile(blocks: &[Block]) -> Option<Vec<usize>> {
    let mut rows = Vec::new();
    fn visit(blocks: &[Block], rows: &mut Vec<usize>) -> bool {
        for b in blocks {
            match b {
                Block::Table { value } if value.role == TableRole::Options => {
                    if value.is_picture_options()
                        || value.rows.iter().flatten().any(|c| c.column_span > 1 || c.row_span > 1)
                    {
                        return false;
                    }
                    rows.push(value.rows.len());
                }
                Block::Table { value } => {
                    for cell in value.rows.iter().flatten() {
                        if !visit(&cell.content, rows) {
                            return false;
                        }
                    }
                }
                Block::FlowBox { content, .. } => {
                    if !visit(content, rows) {
                        return false;
                    }
                }
                _ => {}
            }
        }
        true
    }
    visit(blocks, &mut rows).then_some(rows)
}

fn terminal_slot_states(blocks: &[Block]) -> Vec<bool> {
    let mut out = Vec::new();
    fn visit(blocks: &[Block], out: &mut Vec<bool>) {
        for b in blocks {
            match b {
                Block::Paragraph { content } => {
                    if let Some(Inline::AnswerSlot {
                        right_align: Some(a),
                        ..
                    }) = content.last()
                    {
                        out.push(a.new_line);
                    }
                }
                Block::FlowBox { content, .. } => visit(content, out),
                Block::Table { value } => {
                    for cell in value.rows.iter().flatten() {
                        visit(&cell.content, out);
                    }
                }
                _ => {}
            }
        }
    }
    visit(blocks, &mut out);
    out
}

fn sum_unit_height(units: &[Unit]) -> f64 {
    let (mut h, mut gap) = (0.0f64, 0.0f64);
    for u in units {
        if u.space {
            gap = gap.max(u.height);
        } else {
            h += gap + u.height;
            gap = 0.;
        }
    }
    h
}

/// Conservative single-question own-stem right placement for eligible single-figure
/// short questions (`Choice` / `Fill`) in `InlineFull` ("题下详析").
/// Never shares figures across questions, never shrinks figures, and never runs in
/// `Student` / `EndFull` / `EndCompact`.
pub(super) fn place_inline_short_single_figures(
    d: &mut ExportDocument,
    m: &(impl PrintMetrics + ?Sized),
    _office: bool,
) -> Value {
    let mut placed = Vec::new();
    if !d.inline_teacher() || d.inline_short_single_figures.is_empty() {
        return json!({"placed": placed});
    }
    crate::answer_alignment::plan(d, m);
    let inline_metrics = InlineMetrics(m);
    let m_inline = &inline_metrics;
    let spec = d.layout_spec.clone();
    let line_mm = office_body_line_pitch_mm(&spec, m_inline);
    let max_overhang_mm = 2.0 * line_mm;
    let candidates = d.inline_short_single_figures.clone();

    for i in candidates {
        if i >= d.questions.len() {
            continue;
        }
        let kind = d.questions[i].kind;
        if !matches!(kind, crate::QuestionKind::Choice | crate::QuestionKind::Fill) {
            continue;
        }
        if d.questions[i]
            .blocks
            .iter()
            .any(|b| matches!(b, Block::Table { value } if value.role == TableRole::Layout))
        {
            continue;
        }
        let Some(base_opt_rows) = option_row_profile(&d.questions[i].blocks) else {
            continue;
        };
        let base_slots = terminal_slot_states(&d.questions[i].blocks);
        if kind == crate::QuestionKind::Choice && base_slots.is_empty() {
            continue;
        }
        let Some(parts) = crate::anatomy::SingleFigureAnatomy::parse(&d.questions[i]) else {
            continue;
        };
        let Some(side_blocks) =
            crate::rules::single_figure::materialize_side(&d.questions[i], &parts, false, &spec, m_inline)
        else {
            continue;
        };
        let Some(cand_opt_rows) = option_row_profile(&side_blocks) else {
            continue;
        };
        if cand_opt_rows.len() != base_opt_rows.len()
            || cand_opt_rows
                .iter()
                .zip(&base_opt_rows)
                .any(|(c, b)| c > b)
        {
            continue;
        }

        let mut trial = d.clone();
        trial.questions[i].blocks = side_blocks;
        crate::answer_alignment::plan_range(&mut trial, i..i + 1, m);

        let cand_slots = terminal_slot_states(&trial.questions[i].blocks);
        if cand_slots.len() != base_slots.len()
            || cand_slots
                .iter()
                .zip(&base_slots)
                .any(|(&c_new, &b_new)| c_new && !b_new)
        {
            continue;
        }

        // Measure single-question height gain in BOTH Word and PDF budgets, plus overhang cap.
        let mut geom_ok = true;
        for prof in [true, false] {
            let Some(base_u) = measured_question_body_with_spec(
                &d.questions[i],
                i + 1,
                false,
                prof,
                m_inline,
                false,
                &spec,
                true,
            ) else {
                geom_ok = false;
                break;
            };
            let Some(cand_u) = measured_question_body_with_spec(
                &trial.questions[i],
                i + 1,
                false,
                prof,
                m_inline,
                false,
                &spec,
                true,
            ) else {
                geom_ok = false;
                break;
            };
            if sum_unit_height(&cand_u) + 0.5 >= sum_unit_height(&base_u) {
                geom_ok = false;
                break;
            }
            if prof {
                let numbered = trial.questions[i].numbered_body_blocks(i + 1);
                let Some(Block::Table { value: tbl }) = numbered.last() else {
                    geom_ok = false;
                    break;
                };
                if tbl.role != TableRole::Layout || tbl.columns_mm.len() != 3 || tbl.rows.len() != 1 {
                    geom_ok = false;
                    break;
                }
                let inset = measured_cell_horizontal_inset_mm(tbl, true);
                let cell_spacing = Spacing {
                    side_panel: true,
                    right_figure_leading: 0.,
                    ..Spacing::reduced(0, true)
                };
                let reader = Reader(m_inline, true);
                let Some(lu) = blocks_with_cell_leading_and_spec(
                    &tbl.rows[0][0].content,
                    tbl.columns_mm[0] - inset,
                    cell_spacing,
                    1.0,
                    &reader,
                    false,
                    0.,
                    &spec,
                    None,
                ) else {
                    geom_ok = false;
                    break;
                };
                let Some(ru) = blocks_with_cell_leading_and_spec(
                    &tbl.rows[0][2].content,
                    tbl.columns_mm[2] - inset,
                    cell_spacing,
                    1.0,
                    &reader,
                    false,
                    0.,
                    &spec,
                    None,
                ) else {
                    geom_ok = false;
                    break;
                };
                let left_h = sum_unit_height(&lu);
                let right_h = sum_unit_height(&ru);
                if right_h - left_h > max_overhang_mm {
                    geom_ok = false;
                    break;
                }
            }
        }
        if !geom_ok {
            continue;
        }

        // Whole-document pagination safety (including immediately following ReviewedAnswer).
        let mut page_ok = true;
        for prof in [true, false] {
            let (Some(bv), Some(cv)) = (
                view(d, m_inline, prof, SAFE_BOTTOM),
                view(&trial, m_inline, prof, SAFE_BOTTOM),
            ) else {
                page_ok = false;
                break;
            };
            if cv.pages > bv.pages {
                page_ok = false;
                break;
            }
            if bv.questions[i][0] == bv.questions[i][1] && cv.questions[i][0] != cv.questions[i][1] {
                page_ok = false;
                break;
            }
        }
        if !page_ok {
            continue;
        }

        d.questions[i] = trial.questions[i].clone();
        placed.push(i + 1);
    }

    json!({"placed": placed})
}
