//! Bounded page-wide spacing, then terminal automatic picture-row scaling.
use super::*;
use crate::PrintLayoutSpec;
use std::collections::HashSet;
#[path="page_tail_restore.rs"] mod restoration;
#[path="page_tail_balance.rs"] mod balance;
/// Automatic placement and permission to change a picture's size are independent.
pub(super) fn resizable_owners(document: &ExportDocument) -> HashSet<usize> {
    document.auto_figures.iter().filter_map(|figure| {
        let index = figure.question;
        document.questions.get(index).filter(|q| q.tail_policy == crate::TailPolicy::AutoFigures).map(|_| index)
    }).collect()
}
pub(super) fn audit(d:&ExportDocument,m:&(impl PrintMetrics + ?Sized))->Value{balance::audit(d,m)}
pub(crate) fn balanced_solution_reflow(before:&ExportDocument,after:&ExportDocument,m:&(impl PrintMetrics + ?Sized))->bool{
    balance::balanced_solution_reflow(before,after,m)
}
pub(super) fn recover_conditional_fill_pairs(d:&mut ExportDocument,m:&(impl PrintMetrics + ?Sized),office:bool)->Value{
    balance::recover_conditional_fill_pairs(d,m,office)
}
pub(super) fn adapt_on_figure_answers(d:&mut ExportDocument,m:&(impl PrintMetrics + ?Sized),office:bool)->Value{
    balance::adapt_on_figure_answers(d,m,office)
}
pub(super) fn recover_blank_tail_page(d:&mut ExportDocument,m:&(impl PrintMetrics + ?Sized),office:bool)->Value{
    balance::recover_blank_tail_page(d,m,office)
}
pub(super) fn recover_orphan_tail(d:&mut ExportDocument,m:&(impl PrintMetrics + ?Sized),office:bool)->Value{
    balance::recover_orphan_tail(d,m,office)
}
pub(super) fn expand_output_tail(d:&mut ExportDocument,m:&(impl PrintMetrics + ?Sized),office:bool)->Value{
    balance::expand_output_tail(d,m,office)
}
pub(super) fn guard_blank_tail_boundary(d:&mut ExportDocument,m:&(impl PrintMetrics + ?Sized),office:bool)->Value{
    balance::guard_blank_tail_boundary(d,m,office)
}
pub(super) fn recover_answer_sections(d:&mut ExportDocument,m:&(impl PrintMetrics + ?Sized),office:bool)->Value{
    balance::recover_answer_sections(d,m,office)
}
pub(super) fn place_inline_short_single_figures(d:&mut ExportDocument,m:&(impl PrintMetrics + ?Sized),office:bool)->Value{
    balance::place_inline_short_single_figures(d,m,office)
}
pub(super) fn keep_shared_groups(d:&mut ExportDocument,m:&(impl PrintMetrics + ?Sized),office:bool)->Value{balance::keep_shared_groups(d,m,office)}
pub(super) fn balance_tail(d:&mut ExportDocument,original:&ExportDocument,m:&(impl PrintMetrics + ?Sized),office:bool)->Value{
    balance::balance_tail(d,original,m,office,balance::TailAlternatives::All)
}
#[cfg(test)]
fn balance_rows(d:&mut ExportDocument,original:&ExportDocument,m:&(impl PrintMetrics + ?Sized),office:bool)->Value{
    balance::balance_tail(d,original,m,office,balance::TailAlternatives::Rows)
}
pub(super) fn recover_output_tail(d:&mut ExportDocument,original:&ExportDocument,m:&(impl PrintMetrics + ?Sized),office:bool)->Value{balance::recover_output_tail(d,original,m,office)}
#[cfg(test)]
pub(super) fn joint(d:&mut ExportDocument,m:&(impl PrintMetrics + ?Sized),automatic:&HashSet<usize>,progress:&mut dyn FnMut(usize,usize))->Value{balance::recover(d,m,automatic,None,progress).report}
pub(super) fn joint_reselect(d:&mut ExportDocument,m:&(impl PrintMetrics + ?Sized),automatic:&HashSet<usize>,original:&ExportDocument,progress:&mut dyn FnMut(usize,usize))->JointPass{balance::recover(d,m,automatic,Some(original),progress)}
#[cfg(test)]
fn balance_output(d:&mut ExportDocument,original:&ExportDocument,m:&(impl PrintMetrics + ?Sized),office:bool)->Value{
    balance::balance_tail(d,original,m,office,balance::TailAlternatives::Existing)
}
#[cfg(test)]
pub(super) fn restore_unused(d:&mut ExportDocument,original:&ExportDocument,m:&(impl PrintMetrics + ?Sized),office:bool)->Value{
    restoration::restore_unused(d,original,m,office,&[])
}
pub(super) fn restore_after_joint(d:&mut ExportDocument,original:&ExportDocument,m:&(impl PrintMetrics + ?Sized),office:bool,reserved:&[(usize,usize)])->Value{restoration::restore_unused(d,original,m,office,reserved)}

// CSS line-height uses the declared em; Word's automatic lines also depend on
// the actual font face. Do not replace those face metrics with the font size,
// or a near-full shared row can be falsely declared to fit and never compacted.
// East Asian automatic leading is applied by reader_lines, once per text box.
pub(crate) struct Reader<'a, M: ?Sized>(pub &'a M, pub bool);
impl<M: PrintMetrics + ?Sized> PrintMetrics for Reader<'_, M> {
    fn text_width_pt(&self, s: &str, f: f64) -> Option<f64> {
        self.0.text_width_pt(s, f)
    }
    fn styled_text_width_pt(&self,s:&str,f:f64,bold:bool,italic:bool)->Option<f64>{self.0.styled_text_width_pt(s,f,bold,italic)}
    fn char_width_pt(&self, ch: char, f: f64, bold: bool, italic: bool) -> Option<f64> {
        self.0.char_width_pt(ch, f, bold, italic)
    }
    fn text_height_pt(&self, s: &str, f: f64) -> Option<f64> {
        if self.1 {
            self.0.text_height_pt(s, f)
        } else {
            self.0.text_height_pt(s, f).map(|_| f)
        }
    }
    fn text_height_with_baseline_pt(&self, s: &str, f: f64) -> Option<f64> {
        self.text_height_pt(s, f)
    }
    fn char_height_pt(&self, ch: char, f: f64, _with_baseline: bool) -> Option<f64> {
        if self.1 {
            self.0.char_height_pt(ch, f, false)
        } else {
            self.0.char_height_pt(ch, f, false).map(|_| f)
        }
    }
    fn math_size_pt(&self, n: &export_tree::Node, f: f64) -> Option<(f64, f64)> {
        self.0.math_size_pt(n, f)
    }
    fn math_ast_size_pt(
        &self,
        ast_hash: u64,
        build_node: &mut dyn FnMut() -> Option<export_tree::Node>,
        f: f64,
    ) -> Option<(f64, f64)> {
        self.0.math_ast_size_pt(ast_hash, build_node, f)
    }

    fn office_math_size_pt(&self, n: &export_tree::Node, f: f64) -> Option<(f64, f64)> {
        self.0.office_math_size_pt(n, f)
    }
    fn office_math_ast_size_pt(
        &self,
        ast_hash: u64,
        build_node: &mut dyn FnMut() -> Option<export_tree::Node>,
        f: f64,
    ) -> Option<(f64, f64)> {
        self.0.office_math_ast_size_pt(ast_hash, build_node, f)
    }

    fn image_size_px(&self, s: &str) -> Option<(f64, f64)> {
        self.0.image_size_px(s)
    }
}
#[derive(Clone, Copy, serde::Serialize)]
struct Entry {
    #[serde(rename = "first_question", serialize_with = "one_based_question")]
    first: usize,
    #[serde(rename = "last_question")]
    end: usize,
}
fn one_based_question<S: serde::Serializer>(index: &usize, serializer: S) -> std::result::Result<S::Ok, S::Error> {
    serializer.serialize_u64((*index + 1) as u64)
}
// Dense question indices let a complete view share one lookup for both
// measurements. Preserve first-match semantics even for duplicate starts.
struct FlowIndex<'a> {
    starts: Vec<Option<&'a crate::ShortQuestionFlow>>,
    joins: Vec<bool>,
}
impl<'a> FlowIndex<'a> {
    fn new(d: &'a ExportDocument) -> Self {
        let mut starts = vec![None; d.questions.len()];
        let mut joins = vec![false; d.questions.len()];
        for flow in &d.short_flows {
            if let Some(slot) = starts.get_mut(flow.first) {
                slot.get_or_insert(flow);
            }
            if let Some(join) = joins.get_mut(flow.first + flow.count) {
                *join |= crate::short_flow::can_follow_flow(d, flow);
            }
        }
        Self { starts, joins }
    }
}
fn entries(d: &ExportDocument) -> Vec<Entry> {
    indexed_entries(d, &FlowIndex::new(d))
}
fn indexed_entries(d: &ExportDocument, flows: &FlowIndex) -> Vec<Entry> {
    let mut out = vec![];
    let mut first = 0;
    while first < d.questions.len() {
        let mut end = first + 1;
        if let Some(f) = flows.starts[first] {
            end = first + f.count;
        } else if d.questions[first].figure_group_start {
            while end < d.questions.len() && !d.questions[end - 1].figure_group_end {
                end += 1;
            }
        }
        out.push(Entry { first, end });
        first = end;
    }
    out
}
fn units(d: &ExportDocument, e: Entry, office: bool, m: &(impl PrintMetrics + ?Sized)) -> Option<Vec<Unit>> {
    units_with_tail(d,e,office,m,true)
}
// Only the last question's appended working lines may continue onto the next
// page. Earlier budgets stay in the reading sequence and cannot be borrowed.
fn units_with_tail(d: &ExportDocument,e:Entry,office:bool,m:&(impl PrintMetrics + ?Sized),include_tail:bool)->Option<Vec<Unit>>{
    units_for_measurement(d,e,office,m,include_tail,false)
}
fn write_metrics_probe_hash(
    h: &mut sha2::Sha256,
    m: &(impl PrintMetrics + ?Sized),
    spec: &PrintLayoutSpec,
) {
    use sha2::Digest;
    use std::sync::OnceLock;

    struct MathProbe {
        hash: u64,
        node: export_tree::Node,
    }
    fn parse_probe(mml: &str) -> MathProbe {
        let math = crate::parse_mathml(mml).expect("static math probe");
        let tree = export_tree::parse(mml);
        let node = tree
            .children
            .iter()
            .find_map(|child| child.element())
            .cloned()
            .expect("static math probe element");
        MathProbe {
            hash: math.ast_hash64(),
            node,
        }
    }
    static PROBES: OnceLock<[MathProbe; 3]> = OnceLock::new();
    let probes = PROBES.get_or_init(|| {
        [
            parse_probe("<math><mo>=</mo></math>"),
            parse_probe("<math><mfrac><mi>x</mi><mn>2</mn></mfrac></math>"),
            parse_probe("<math><mfrac><msup><mi>x</mi><mn>2</mn></msup><mn>2</mn></mfrac></math>"),
        ]
    });

    for probe in [
        m.char_width_pt('国', spec.body_font_pt, false, false),
        m.char_height_pt('国', spec.body_font_pt, false),
        m.char_height_pt('国', spec.body_font_pt, true),
        m.text_height_pt("国Ag", spec.body_font_pt),
        m.text_height_with_baseline_pt("国Ag", spec.body_font_pt),
    ] {
        h.update([u8::from(probe.is_some())]);
        if let Some(v) = probe {
            h.update(v.to_bits().to_le_bytes());
        }
    }
    for probe in probes {
        for measured in [
            m.math_ast_size_pt(probe.hash, &mut || Some(probe.node.clone()), spec.body_font_pt),
            m.office_math_ast_size_pt(probe.hash, &mut || Some(probe.node.clone()), spec.body_font_pt),
        ] {
            h.update([u8::from(measured.is_some())]);
            if let Some((w, ht)) = measured {
                h.update(w.to_bits().to_le_bytes());
                h.update(ht.to_bits().to_le_bytes());
            }
        }
    }
}
fn units_for_measurement(d:&ExportDocument,e:Entry,office:bool,m:&(impl PrintMetrics + ?Sized),include_tail:bool,reserve_flow_reference:bool)->Option<Vec<Unit>>{
    measure_indexed(d,e,office,m,include_tail,reserve_flow_reference,None)
}
fn measure_indexed(d:&ExportDocument,e:Entry,office:bool,m:&(impl PrintMetrics + ?Sized),include_tail:bool,reserve_flow_reference:bool,index:Option<&FlowIndex>)->Option<Vec<Unit>>{
    let spec = &d.layout_spec;
    let body_width = spec.body_width_mm();
    let max_red = spec.max_spacing_reduction_pct;
    let answer_line_mm = spec.answer_line_height_mm;
    let mut result = vec![];
    let flow = match index {
        Some(index) => index.starts[e.first],
        None => d.short_flows.iter().find(|f| f.first == e.first),
    };
    if let Some(flow) = flow {
        let can_follow = crate::short_flow::can_follow_flow(d, flow);
        let mut h = sha2::Sha256::new();
        use sha2::Digest;
        h.update([b'F', u8::from(can_follow), u8::from(office), u8::from(reserve_flow_reference)]);
        crate::model::hash_blocks(&mut h, &flow.prefix);
        crate::model::hash_table(&mut h, &flow.table);
        crate::model::hash_blocks(&mut h, &flow.suffix);
        spec.write_layout_hash(&mut h);
        write_metrics_probe_hash(&mut h, m, spec);
        let key: [u8; 32] = h.finalize().into();
        let units = cached_pass_units(key, || {
            measured_blocks_with_spec(
                &crate::short_flow::body(flow, can_follow),
                body_width,
                0,
                1.,
                office,
                m,
                0.,
                reserve_flow_reference,
                spec,
            ).map(|units| fitted_print_body(units, spec, office.then(|| crate::box_contract::ends_in_docx_table(&crate::short_flow::body(flow, can_follow)))))
        })?;
        return with_section_heading(&d.questions[e.first], units, spec, &Reader(m, office));
    }
    for i in e.first..e.end {
        let q = &d.questions[i];
        let reduction=q.spacing_reduction.max(if q.compact_spacing{max_red}else{0});
        if q.starts_new_page() {
            result.push(Unit::page_break());
        }
        let right_fig_leading = office
            && crate::box_contract::layout_right_figure_needs_question_leading_at(d, i);
        let bind_tail = q.keep_trailing_answer_space
            && d.student_front()
            && q.kind == crate::QuestionKind::Solution
            && q.answer_lines > 0;
        result.extend(measured_question_body_with_options(
            q,
            i + 1,
            !index.map_or_else(|| crate::short_flow::joins_after_flow(d, i), |idx| idx.starts[i].is_none() && idx.joins[i]),
            office,
            m,
            reserve_flow_reference,
            spec,
            !d.questions[e.first].keep_figure_group,
            right_fig_leading,
            bind_tail,
        )?);
        if !bind_tail && (include_tail || i + 1 < e.end || d.inline_teacher()) {
            super::append_working_lines(&mut result, q, d.inline_teacher(), answer_line_mm);
        }
        if d.inline_teacher() {
            if let Some(a) = q.answer.as_ref().filter(|a| a.reviewed) {
                let ans_reduction = a.spacing_reduction.max(reduction);
                result.extend(measured_blocks_with_spec(&a.blocks,body_width,ans_reduction,1.,office,m,0.,reserve_flow_reference,spec)?);
            }
        }
    }
    if d.questions[e.first].keep_figure_group {
        let mut row = unbroken_units(&result)?;
        if office {
            keep_word_row_edges(&mut row, crate::box_contract::ends_in_docx_table(d.questions[e.end-1].body_blocks()));
        }
        return Some(row.to_vec());
    }
    Some(result)
}
// Candidate selection and page-tail verification must place the same leading
// in the same physical cell. A side diagram can be taller than its prompt.
#[allow(dead_code)]
pub(crate) fn selection_question_body(q:&ExportQuestion,number:usize,with_leading:bool,office:bool,m:&(impl PrintMetrics + ?Sized))->Option<Vec<Unit>>{
    selection_question_body_with_spec(q,number,with_leading,office,m,&PrintLayoutSpec::standard_a4())
}
pub(crate) fn selection_question_body_with_spec(q:&ExportQuestion,number:usize,with_leading:bool,office:bool,m:&(impl PrintMetrics + ?Sized),spec:&PrintLayoutSpec)->Option<Vec<Unit>>{
    measured_question_body_with_spec(q,number,with_leading,office,m,true,spec,true)
}
pub(super) fn measured_question_body_with_spec(q:&ExportQuestion,number:usize,with_leading:bool,office:bool,m:&(impl PrintMetrics + ?Sized),reserve_flow_reference:bool,spec:&PrintLayoutSpec,standalone:bool)->Option<Vec<Unit>>{
    measured_question_body_with_options(q, number, with_leading, office, m, reserve_flow_reference, spec, standalone, false, false)
}
#[allow(clippy::too_many_arguments)]
fn measured_question_body_with_options(q:&ExportQuestion,number:usize,with_leading:bool,office:bool,m:&(impl PrintMetrics + ?Sized),reserve_flow_reference:bool,spec:&PrintLayoutSpec,standalone:bool,right_figure_leading:bool,bind_tail:bool)->Option<Vec<Unit>>{
    let with_leading = with_leading && q.section_heading.is_none();
    let mut h = sha2::Sha256::new();
    use sha2::Digest;
    h.update([
        b'Q',
        u8::from(standalone),
        u8::from(q.number_embedded),
        u8::from(q.score.is_some()),
        q.spacing_reduction,
        q.extra_leading_pt,
        q.extra_working_line_percent,
        u8::from(q.compact_spacing),
        u8::from(q.tight_line_spacing),
        u8::from(q.trim_figure_tail),
        u8::from(q.keep_short_intro),
        u8::from(q.allow_body_split),
        u8::from(bind_tail),
        u8::from(q.kind == crate::QuestionKind::Solution),
        u8::from(with_leading),
        u8::from(office),
        u8::from(reserve_flow_reference),
        u8::from(right_figure_leading),
    ]);
    if bind_tail {
        h.update([q.answer_lines]);
    }
    if let Some(score) = q.score {
        h.update(crate::layout_spec::f64_bits(score).to_le_bytes());
    }
    h.update((number as u64).to_le_bytes());
    crate::model::hash_blocks(&mut h, &q.blocks);
    spec.write_layout_hash(&mut h);
    write_metrics_probe_hash(&mut h, m, spec);
    let key: [u8; 32] = h.finalize().into();
    let units = cached_pass_units(key, || {
        let mut expanded;
        let spec = if q.extra_working_line_percent == 0 {spec} else {
            expanded = spec.clone();
            expanded.answer_line_height_mm = q.working_line_height(spec.answer_line_height_mm);
            &expanded
        };
        let body_width = spec.body_width_mm();
        let reduction=q.spacing_reduction.max(if q.compact_spacing{spec.max_spacing_reduction_pct}else{0});
        let leading=if with_leading{(Spacing::reduced(reduction,office).leading_pt + f64::from(q.extra_leading_pt))*PT_MM}else{0.};
        let mut body = q.numbered_body_blocks(number);
        if bind_tail {
            body.push(Block::AnswerSpace { lines: q.answer_lines });
        }
        let reading_slice = if bind_tail {
            body.as_slice()
        } else {
            crate::model::split_working_tail(&body).0
        };
        let inside=office&&matches!(reading_slice.first(),Some(Block::Table{value}) if value.role==TableRole::Layout&&value.rows.first().and_then(|r|r.first()).is_some_and(|c|matches!(c.content.first(),Some(Block::Paragraph{..}))));
        let spacing=Spacing{reserve_flow_reference,tight_line_spacing:q.tight_line_spacing&&spec.allow_tight_line_spacing,right_figure_leading:if inside&&right_figure_leading{leading}else{0.},..Spacing::reduced(reduction,office)};
        if q.allow_body_split && !bind_tail && standalone
            && let Some(segments) = crate::box_contract::semantic_body_segments(reading_slice)
        {
            let mut all_units = Vec::new();
            for (seg_idx, seg) in segments.iter().enumerate() {
                let mut seg_units = Vec::new();
                if seg_idx == 0 {
                    seg_units.push(Unit::space(leading));
                }
                seg_units.extend(blocks_with_cell_leading_and_spec(
                    seg,
                    body_width,
                    spacing,
                    1.,
                    &Reader(m, office),
                    false,
                    0.,
                    spec,
                    Some(q),
                )?);
                if let Some(mut row) = fitted_body(&seg_units, spec) {
                    if office {
                        keep_word_row_edges(&mut row, crate::box_contract::ends_in_docx_table(seg));
                    }
                    if row[1].height <= spec.usable_height_mm() {
                        row[1].whole_body = false;
                        all_units.extend(row);
                    } else {
                        all_units.extend(seg_units);
                    }
                } else {
                    all_units.extend(seg_units);
                }
            }
            return Some(all_units);
        }
        let mut units=vec![];
        if !inside{units.push(Unit::space(leading));}
        units.extend(blocks_with_cell_leading_and_spec(reading_slice,body_width,spacing,1.,&Reader(m,office),false,
            if inside{leading}else{0.},spec,Some(q))?);
        if q.trim_figure_tail {
            if office {
                // The generated Word caption row normally reserves its 2mm
                // paragraph-after inside the cell. The writer explicitly omits it.
                if let Some(last)=units.iter_mut().rev().find(|u|!u.space){if last.pictures>0{last.height=(last.height-Spacing::reduced(reduction,office).figure_after).max(0.);}}
            }else if let Some(last)=units.last_mut().filter(|u|u.space){last.height=0.;}
        }
        let tail = word_question_row_tail(reading_slice, office && standalone);
        Some(fitted_print_body(units, spec, tail))
    })?;
    with_section_heading(q, units, spec, &Reader(m, office))
}

/// Derive the physical writer's decision after page-tail or solution geometry changes.
pub(super) fn mark_fitting_bodies(d: &mut ExportDocument, m: &(impl PrintMetrics + ?Sized), office: bool) {
    for i in 0..d.questions.len() {
        let units = if let Some(flow) = d.short_flows.iter().find(|flow| flow.first == i) {
            units_with_tail(d, Entry { first: i, end: i + flow.count }, office, m, false)
        } else {
            let right_fig_leading = office
                && crate::box_contract::layout_right_figure_needs_question_leading_at(d, i);
            let bind_tail = d.questions[i].keep_trailing_answer_space
                && d.student_front()
                && d.questions[i].kind == crate::QuestionKind::Solution
                && d.questions[i].answer_lines > 0;
            measured_question_body_with_options(&d.questions[i], i + 1, !crate::short_flow::joins_after_flow(d, i),
                office, m, false, &d.layout_spec, true, right_fig_leading, bind_tail)
        };
        // The heading can require a separate page when a body fills an entire
        // sheet. The measured body itself still carries its keep contract.
        d.questions[i].keep_question_body = units.as_ref().map_or_else(
            || !crate::model::contains_page_break(d.questions[i].body_blocks()),
            |units| units.iter().any(|unit| unit.whole_body),
        );
    }
}
#[cfg(test)]
pub(super) fn reader_blocks(body:&[Block],width:f64,reduction:u8,scale:f64,office:bool,m:&(impl PrintMetrics + ?Sized))->Option<Vec<Unit>> {
    measured_blocks_with_spec(body,width,reduction,scale,office,m,0.,false,&PrintLayoutSpec::standard_a4())
}
#[allow(dead_code)]
pub(crate) fn selection_blocks(body:&[Block],width:f64,reduction:u8,scale:f64,office:bool,m:&(impl PrintMetrics + ?Sized))->Option<Vec<Unit>> {
    selection_blocks_with_spec(body,width,reduction,scale,office,m,&PrintLayoutSpec::standard_a4())
}
pub(crate) fn selection_blocks_with_spec(body:&[Block],width:f64,reduction:u8,scale:f64,office:bool,m:&(impl PrintMetrics + ?Sized),spec:&PrintLayoutSpec)->Option<Vec<Unit>> {
    measured_blocks_with_spec(body,width,reduction,scale,office,m,0.,true,spec)
}
fn measured_blocks_with_spec(body:&[Block],width:f64,reduction:u8,scale:f64,office:bool,m:&(impl PrintMetrics + ?Sized),leading:f64,reserve_flow_reference:bool,spec:&PrintLayoutSpec)->Option<Vec<Unit>>{
    blocks_with_cell_leading_and_spec(body,width,Spacing{reserve_flow_reference,..Spacing::reduced(reduction,office)},scale,&Reader(m,office),false,leading,spec,None)
}
pub(crate) fn initial(d: &ExportDocument, m: &(impl PrintMetrics + ?Sized)) -> Option<[Cursor; 2]> {
    let body_width = d.layout_spec.body_width_mm();
    let usable = d.layout_spec.usable_height_mm();
    let title_pt = d.layout_spec.title_font_pt;
    let body_pt = d.layout_spec.body_font_pt;
    let mut cursors=[Cursor{page:1,used:0.,space:0.,known:true};2];
    for (mode,cursor) in cursors.iter_mut().enumerate(){
        let reader = Reader(m, mode==0);
        let mut c = Cursor {
            page: 1,
            used: 0.,
            space: 0.,
            known: true,
        };
        let title = vec![Inline::Text {
            text: d.title.clone(),
            style: crate::TextStyle::Normal,
        }];
        c.advance_in_page(&[
            Unit::body(
                reader_lines(&title, body_width, title_pt, &reader, false,mode==0)?.iter().sum(),
                false,
            ),
            Unit::space(5.),
        ], usable, SAFE_BOTTOM)?;
        if d.student_front() {
            let text = vec![Inline::Text {
                text: "姓名：____________　班级：____________　日期：____________".into(),
                style: crate::TextStyle::Normal,
            }];
            c.advance_in_page(&[
                Unit::body(
                    reader_lines(&text, body_width, body_pt, &reader, false,mode==0)?.iter().sum(),
                    false,
                ),
                Unit::space(if mode==0{3.*PT_MM}else{5.}),
            ], usable, SAFE_BOTTOM)?;
        }
        *cursor=c;
    }
    Some(cursors)
}
fn simulate(
    d: &ExportDocument,
    es: &[Entry],
    m: &(impl PrintMetrics + ?Sized),
) -> Option<([usize; 2], Vec<[Vec<usize>; 2]>)> {
    simulate_with_bottom(d,es,m,SAFE_BOTTOM)
}
fn simulate_with_bottom(d:&ExportDocument,es:&[Entry],m:&(impl PrintMetrics + ?Sized),bottom:f64)->Option<([usize;2],Vec<[Vec<usize>;2]>)>{
    let usable = d.layout_spec.usable_height_mm();
    let mut c = initial(d, m)?;
    let mut pictures = vec![];
    for e in es {
        let mut row = [vec![], vec![]];
        for mode in 0..2 {
            row[mode] = c[mode].advance_in_page(&units(d, *e, mode == 0, m)?, usable, bottom)?;
        }
        pictures.push(row);
    }
    Some(([c[0].page, c[1].page], pictures))
}
pub(crate) fn separated_question(d:&ExportDocument,owner:usize,m:&(impl PrintMetrics + ?Sized))->Option<bool>{
    picture_boundary(d, owner, m).map(|(separated, _)| separated)
}
/// A fitting whole body can defer its picture to the following page even when
/// the body and picture stay together. A narrower layout can reclaim that page.
pub(crate) fn picture_boundary(d:&ExportDocument,owner:usize,m:&(impl PrintMetrics + ?Sized))->Option<(bool, bool)>{
    let usable = d.layout_spec.usable_height_mm();
    let mut cursors=initial(d,m)?;
    let mut separated=false;
    let mut deferred=false;
    for e in entries(d){
        for mode in 0..2{
            let entering = cursors[mode].page;
            let mut start=None;
            for unit in units(d,e,mode==0,m)?{
                cursors[mode].advance_in_page(&[unit], usable, SAFE_BOTTOM)?;
                if !unit.space&&!unit.page_break{start.get_or_insert(cursors[mode].page);}
                if e.first==owner&&e.end==owner+1&&unit.figure {
                    separated |= start.is_some_and(|p| cursors[mode].page > p);
                    deferred |= start.is_some_and(|p| p > entering);
                }
            }
        }
        if e.first==owner&&e.end==owner+1{return Some((separated, deferred));}
    }
    None
}
#[allow(dead_code)]
pub(crate) fn complete_solution_height(q:&ExportQuestion,owner:usize,m:&(impl PrintMetrics + ?Sized),office:bool)->Option<f64>{
    complete_solution_height_with_spec(q,owner,m,office,&PrintLayoutSpec::standard_a4())
}
pub(crate) fn complete_solution_height_with_spec(q:&ExportQuestion,owner:usize,m:&(impl PrintMetrics + ?Sized),office:bool,spec:&PrintLayoutSpec)->Option<f64>{
    let units=measured_question_body_with_spec(q,owner+1,true,office,m,true,spec,true)?;
    let(mut height,mut gap)=(0.,0_f64);
    for u in units{if u.page_break{return None;}if u.space{gap=gap.max(u.height);}else{height+=gap+u.height;gap=0.;}}
    let lines = q.working_line_count(false);
    if lines > 0 { height += gap + lines as f64 * q.working_line_height(spec.answer_line_height_mm); }
    Some(height)
}
#[allow(dead_code)]
pub(crate) fn solution_overlap_height(q:&ExportQuestion,body:&[Block],width:f64,m:&(impl PrintMetrics + ?Sized),office:bool)->Option<f64>{
    solution_overlap_height_with_spec(q,body,width,m,office,&PrintLayoutSpec::standard_a4())
}
pub(crate) fn solution_overlap_height_with_spec(q:&ExportQuestion,body:&[Block],width:f64,m:&(impl PrintMetrics + ?Sized),office:bool,spec:&PrintLayoutSpec)->Option<f64>{
    let reduction=q.spacing_reduction.max(if q.compact_spacing{spec.max_spacing_reduction_pct}else{0});
    let spacing=Spacing{side_panel:true,tight_line_spacing:q.tight_line_spacing&&spec.allow_tight_line_spacing,..Spacing::reduced(reduction,office)};
    let units=blocks_with_cell_leading_and_spec(body,width,spacing,1.,&Reader(m,office),false,0.,spec,None)?;
    let(mut height,mut gap)=(0.,0_f64);
    for u in units{if u.page_break{return None;}if u.space{gap=gap.max(u.height);}else{height+=gap+u.height;gap=0.;}}
    Some(height)
}
pub(crate) fn solution_layout_guard(before:&ExportDocument,after:&ExportDocument,owner:usize,m:&(impl PrintMetrics + ?Sized),office:bool)->Option<bool>{
    fn snapshot(d:&ExportDocument,m:&(impl PrintMetrics + ?Sized),office:bool)->Option<(usize,Vec<(usize,Vec<usize>)>)>{
        let usable = d.layout_spec.usable_height_mm();
        let mut cursor=initial(d,m)?[usize::from(!office)];let mut values=vec![];
        for entry in entries(d){
            let mut first=None;let mut pictures=vec![];
            for unit in units(d,entry,office,m)?{
                let pages=cursor.advance_in_page(&[unit], usable, SAFE_BOTTOM)?;
                if !unit.space&&!unit.page_break{first.get_or_insert(cursor.page);}
                pictures.extend(pages);
            }
            for _ in entry.first..entry.end{values.push((first.unwrap_or(cursor.page),pictures.clone()));}
        }
        Some((cursor.page,values))
    }
    let a=snapshot(before,m,office)?;let b=snapshot(after,m,office)?;
    if b.0>a.0||a.1.len()!=b.1.len(){return Some(false);}
    for(x,y)in a.1.iter().zip(&b.1){if y.0>x.0||x.1.len()!=y.1.len()||x.1.iter().zip(&y.1).any(|(p,q)|q>p){return Some(false);}}
    let x=&a.1[owner];let y=&b.1[owner];
    Some(!(x.1.iter().all(|p|*p==x.0)&&y.1.iter().any(|p|*p!=y.0)))
}
#[cfg(test)]
pub(super) fn picture_pages(d:&ExportDocument,m:&(impl PrintMetrics + ?Sized))->Option<([usize;2],[Vec<usize>;2])>{
    let(pages,rows)=simulate(d,&entries(d),m)?;
    Some((pages,std::array::from_fn(|mode|rows.iter().flat_map(|r|r[mode].iter().copied()).collect())))
}
// Candidate guards keep the existing reference reserve. Replacing that reserve
// with natural FlowBox height would silently allow new borrowed layouts before
// the page-tail recovery has even started.
pub(crate) fn selection_picture_pages(d:&ExportDocument,m:&(impl PrintMetrics + ?Sized))->Option<([usize;2],[Vec<usize>;2])>{
    let usable = d.layout_spec.usable_height_mm();
    let mut c=initial(d,m)?;let mut pictures=[vec![],vec![]];
    for e in entries(d){for mode in 0..2{pictures[mode].extend(c[mode].advance_in_page(&units_for_measurement(d,e,mode==0,m,true,true)?, usable, SAFE_BOTTOM)?);}}
    Some(([c[0].page,c[1].page],pictures))
}
fn safe_blocks(bs: &[Block]) -> bool {
    bs.iter().all(|b| match b {
        Block::Paragraph { .. }
        | Block::CalcStep { .. }
        | Block::Formula { .. }
        | Block::Figure { .. }
        | Block::AnswerHeading { .. }
        | Block::AnswerKey { .. }
        | Block::Caption { .. } => true,
        Block::Table { value } => {
            if value.is_plain_calculation(){return true;}
            matches!(
                value.role,
                TableRole::Layout | TableRole::Figures | TableRole::Options
            ) && value.caption.is_none()
                && value
                    .rows
                    .iter()
                    .flatten()
                    .all(|c| c.row_span == 1 && safe_blocks(&c.content))
        }
        _ => false,
    })
}
fn eligible(d: &ExportDocument, e: Entry,additional:bool) -> bool {
    d.student_front()
        && d.questions[e.first..e.end].iter().all(|q| {
            q.spacing_reduction == 0
                && !q.compact_spacing
                && q.tail_policy != crate::TailPolicy::Protected
                && (additional||q.answer_lines==0)
                && !q.starts_new_page()
                && safe_blocks(&q.blocks)
                && !visible_heading(&q.blocks)
        })
}
fn visible_heading(body:&[Block])->bool{body.iter().any(|b|match b{
    Block::Paragraph{content}=>crate::short_flow::heading(content)||crate::solution_intro::section_heading(content),
    Block::Table{value}=>value.rows.iter().flatten().any(|c|visible_heading(&c.content)),_=>false,
})}
fn spacing_context(left:&ExportQuestion,right:&ExportQuestion)->bool{
    left.flow_context==right.flow_context||left.flow_context.rsplit_once('\u{1f}').zip(right.flow_context.rsplit_once('\u{1f}')).is_some_and(|((a,_),(b,_))|!a.is_empty()&&a==b)
}
#[derive(Clone, Copy)]
struct PageEntry {
    before: [Cursor; 2],
    first_body_page: [Option<usize>; 2],
    body_end: [Cursor; 2],
    end: [Cursor; 2],
}
fn page_entry_with_bottom(d:&ExportDocument,e:Entry,before:[Cursor;2],m:&(impl PrintMetrics + ?Sized),bottom:f64)->Option<PageEntry>{
    let usable = d.layout_spec.usable_height_mm();
    let mut record=PageEntry{before,first_body_page:[None;2],body_end:before,end:before};
    for mode in 0..2{
        for unit in units_with_tail(d,e,mode==0,m,false)?{
            record.body_end[mode].advance_in_page(&[unit],usable,bottom)?;
            if !unit.space&&!unit.page_break&&unit.height>0.{
                record.first_body_page[mode].get_or_insert(record.body_end[mode].page);
            }
        }
        record.end[mode].advance_in_page(&units(d,e,mode==0,m)?,usable,bottom)?;
    }
    Some(record)
}
// Entering a page is not a barrier. The two readers can enter it in different
// entries, and the cursor BEFORE its first paragraph can still be on the old
// page. Retain both physical starts, then replay their union from its checkpoint.
fn page_begin(d:&ExportDocument,es:&[Entry],history:&[PageEntry],allowed:&[bool],at:usize,additional:bool)->usize{
    let target=history[at].before;
    let mut begin=at;
    for mode in 0..2{
        if let Some(first)=history[..=at].iter().position(|r|r.first_body_page[mode]==Some(target[mode].page)){
            begin=begin.min(first);
        }
    }
    let right=&d.questions[es[at].first];
    for i in begin..at{
        let left=&d.questions[es[i].first];
        let context=if additional{spacing_context(left,right)}else{left.kind==right.kind&&left.flow_context==right.flow_context};
        let continued_answers=(0..2).any(|mode|history[i].end[mode].page>history[i].body_end[mode].page);
        if !allowed[i]||!context||continued_answers||d.questions[es[i].first..es[i].end].iter().any(|q|visible_heading(&q.blocks)){
            begin=i+1;
        }
    }
    begin
}
/// A shared row may hold pictures transferred from an earlier owner. All
/// members must permit scaling before the row can be resized as a unit.
fn group_allows_picture_scaling(d: &ExportDocument, e: Entry) -> bool {
    d.questions[e.first..e.end].iter().all(|q| q.tail_policy == crate::TailPolicy::AutoFigures)
}

fn figures(bs: &[Block]) -> usize {
    bs.iter()
        .map(|b| match b {
            Block::Figure { .. } => 1,
            Block::Table { value } => value
                .rows
                .iter()
                .flatten()
                .map(|c| figures(&c.content))
                .sum(),
            _ => 0,
        })
        .sum()
}

// Legal reselection can rebuild or move an image, so a cap-seeded candidate
// does not necessarily retain the seed's 90% dimensions. Restore the original
// ordered instances, including repeated assets, rather than multiplying every
// figure still inside the old owner range by 1/0.9.
fn collect_pictures<'a>(bs:&'a [Block],out:&mut Vec<&'a crate::Figure>){
    for b in bs{match b{
        Block::Figure{value}=>out.push(value),
        Block::FlowBox{content,..}=>collect_pictures(content,out),
        Block::Table{value}=>for c in value.rows.iter().flatten(){collect_pictures(&c.content,out);},_=>{}
    }}
}
fn restore_picture_sizes(reference:&[ExportQuestion],target:&mut [ExportQuestion])->bool{
    fn restore<'a>(bs:&mut [Block],sizes:&mut impl Iterator<Item=&'a crate::Figure>,available:f64)->bool{
        for b in bs{match b{
            Block::Figure{value}=>{
                let Some(original)=sizes.next()else{return false;};
                if original.png!=value.png{return false;}
                let scale = (available / original.width_mm).min(1.);
                value.width_mm=original.width_mm * scale; value.height_mm=original.height_mm * scale;
            },
            Block::FlowBox{content,..}=>if !restore(content,sizes,available){return false;},
            Block::Table{value}=>for row in &mut value.rows {
                let mut col = 0;
                for cell in row {
                    let end = col + usize::from(cell.column_span);
                    let width = if value.role == TableRole::Figures {
                        let Some(cols) = value.columns_mm.get(col..end) else {return false;};
                        available.min(cols.iter().sum())
                    } else {available};
                    if !restore(&mut cell.content,sizes,width) {return false;}
                    col = end;
                }
            },_=>{}
        }}
        true
    }
    let mut original=vec![];for q in reference{collect_pictures(&q.blocks,&mut original);}
    let mut sizes=original.into_iter();
    for q in target{if !restore(&mut q.blocks,&mut sizes,f64::INFINITY){return false;}}
    sizes.next().is_none()
}
fn physical_picture_sizes_match(reference:&[ExportQuestion],d:&ExportDocument,first:usize,end:usize)->bool{
    let(mut original,mut physical)=(vec![],vec![]);
    for q in reference{collect_pictures(&q.blocks,&mut original);}
    let flows = FlowIndex::new(d);
    for e in indexed_entries(d,&flows).into_iter().filter(|e|e.first>=first&&e.end<=end){
        if let Some(flow)=flows.starts[e.first]{
            collect_pictures(&flow.prefix,&mut physical);
            for cell in flow.table.rows.iter().flatten(){collect_pictures(&cell.content,&mut physical);}
            collect_pictures(&flow.suffix,&mut physical);
        }else{for q in &d.questions[e.first..e.end]{collect_pictures(&q.blocks,&mut physical);}}
    }
    original.len()==physical.len()&&original.iter().zip(physical).all(|(a,b)|a.png==b.png&&(a.width_mm-b.width_mm).abs()<1e-6&&(a.height_mm-b.height_mm).abs()<1e-6)
}

pub(super) fn arrange(
    d: &mut ExportDocument,
    m: &(impl PrintMetrics + ?Sized),
    automatic: &HashSet<usize>,
) -> Value {
    arrange_pass(d,m,automatic,false,false)
}
// All established picture, reselection and body-only recoveries must finish
// first. Their committed geometry stays a barrier to this last supplement.
#[cfg(test)]
pub(super) fn recover_single_reader(d:&mut ExportDocument,m:&(impl PrintMetrics + ?Sized),automatic:&HashSet<usize>)->Value{
    arrange_pass(d,m,automatic,false,true)
}
// Run after the established picture recovery/reselection has finished. An
// accepted legacy adjustment is a boundary, so new cases cannot preempt it.
#[cfg(test)]
pub(super) fn extend(d:&mut ExportDocument,m:&(impl PrintMetrics + ?Sized),automatic:&HashSet<usize>)->Value{
    arrange_pass(d,m,automatic,true,false)
}
/// Trial facts drive reselection directly. Only the exported report uses one-based positions.
#[derive(serde::Serialize)]
struct TailTrial {
    #[serde(flatten)]
    entry: Entry,
    spacing_reduction_percent: u8,
    picture_scale_percent: u8,
    single_reader_recovery: bool,
    combined_page_budget: bool,
    replay_page: [usize; 2],
    target_page: [usize; 2],
    end_page: [usize; 2],
    end_used_mm: [f64; 2],
    #[serde(skip_serializing_if = "Option::is_none")]
    layout: Option<&'static str>,
    fits: bool,
    accepted: bool,
    reason: TrialReason,
}

#[derive(Clone, Copy, serde::Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "kebab-case")]
enum TrialReason {
    PendingWholeDocumentGuard,
    NeighbourPageRegression,
    HigherCost,
    TargetOverflow,
    PagesIncreasedOrPictureMovedLater,
    NoPictureRecovered,
    Accepted,
}

pub(super) struct TailPass {
    pub report: Value,
    pub exhausted: Vec<std::ops::Range<usize>>,
}

pub(super) struct JointPass {
    pub report: Value,
    pub reserved: Vec<(usize, usize)>,
}
fn arrange_pass(d:&mut ExportDocument,m:&(impl PrintMetrics + ?Sized),automatic:&HashSet<usize>,additional:bool,single_reader:bool)->Value{
    arrange_reporting(d,m,automatic,additional,single_reader,false,None,&mut |_,_|{}).report
}
pub(super) fn arrange_with_progress(d:&mut ExportDocument,m:&(impl PrintMetrics + ?Sized),automatic:&HashSet<usize>,additional:bool,single_reader:bool,free_figures:Option<&HashSet<usize>>,progress:&mut dyn FnMut(usize,usize))->TailPass{
    arrange_reporting(d,m,automatic,additional,single_reader,false,free_figures,progress)
}
pub(super) fn combine_with_progress(d:&mut ExportDocument,m:&(impl PrintMetrics + ?Sized),automatic:&HashSet<usize>,progress:&mut dyn FnMut(usize,usize))->Value{
    arrange_reporting(d,m,automatic,false,true,true,None,progress).report
}
fn arrange_reporting(d:&mut ExportDocument,m:&(impl PrintMetrics + ?Sized),automatic:&HashSet<usize>,additional:bool,single_reader:bool,combined:bool,free_figures:Option<&HashSet<usize>>,progress:&mut dyn FnMut(usize,usize))->TailPass{
    let es = entries(d);
    let usable = d.layout_spec.usable_height_mm();
    let max_red = d.layout_spec.max_spacing_reduction_pct;
    let (min_scale, _) = d.layout_spec.auto_picture_scale_range;
    let bottom=if combined{PHYSICAL_BOTTOM}else{SAFE_BOTTOM};
    let Some(mut cursors) = initial(d, m) else {
        return TailPass { report: json!({"status":"fallback","reason":"unknown-header"}), exhausted: vec![] };
    };
    let Some((baseline_pages, _)) = simulate_with_bottom(d, &es, m,bottom) else {
        return TailPass { report: json!({"status":"fallback","reason":"unknown-document-geometry"}), exhausted: vec![] };
    };
    // Eligibility is captured on entry to this pass. Its own accepted prefix
    // remains available; adjustments committed by an earlier pass stay barriers.
    let allowed=es.iter().map(|e|eligible(d,*e,additional||combined)).collect::<Vec<_>>();
    let mut history = Vec::<PageEntry>::new();
    let mut adjustments = vec![];
    let detailed = crate::layout_engine::detailed_report();
    let mut all_trials = Vec::new();
    let mut trial_count = 0;
    let mut reasons = std::collections::BTreeMap::<TrialReason, usize>::new();
    let mut boundary_choices = vec![];
    let mut exhausted = Vec::new();
    let mut trace = vec![];
    for (at, e) in es.iter().copied().enumerate() {
        progress(e.first,d.questions.len());
        let mut trials = Vec::new();
        let before = cursors;
        let record=page_entry_with_bottom(d,e,before,m,bottom).unwrap();
        let normal = record.end;
        let mut pictures=[vec![],vec![]];
        for mode in 0..2 {
            pictures[mode]=before[mode].clone().advance_in_page(&units(d,e,mode==0,m).unwrap(),usable,bottom).unwrap();
        }
        let body_end=record.body_end;
        history.push(record);
        if detailed {
            let heights=[units(d,e,true,m).unwrap(),units(d,e,false,m).unwrap()].map(|us|us.iter().filter(|u|u.figure).map(|u|u.height).sum::<f64>());
            trace.push(json!({"first_question":e.first+1,"last_question":e.end,"before_mm":[before[0].used,before[1].used],"remaining_mm":[usable-bottom-before[0].used,usable-bottom-before[1].used],"picture_units_mm":heights,"after_mm":[normal[0].used,normal[1].used],"before_page":[before[0].page,before[1].page],"after_page":[normal[0].page,normal[1].page],"body_after_page":[body_end[0].page,body_end[1].page],"answer_lines":d.questions[e.first..e.end].iter().map(|q|u32::from(q.answer_lines)).sum::<u32>(),"eligible":eligible(d,e,additional)}));
        }
        // Text and editable formulas can strand a reading unit as well as a
        // picture. A spill made solely of blank working lines needs no recovery.
        let picture_overflow=(0..2).any(|i|pictures[i].iter().any(|page|*page>before[i].page));
        let overflow = if additional{(0..2).any(|i|body_end[i].page>before[i].page)}else{picture_overflow};
        let target_has_auto = (e.first..e.end).any(|i| automatic.contains(&i)&&figures(&d.questions[i].blocks)>0);
        let scalable = !additional && target_has_auto && group_allows_picture_scaling(d, e)
            && d.questions[e.first..e.end].iter().all(|q|q.answer_lines==0)
            && !d
                .short_flows
                .iter()
                .any(|f| f.first < e.end && f.first + f.count > e.first)
            && (e.first..e.end).all(|i|figures(&d.questions[i].blocks)==0||automatic.contains(&i));
        let mut accepted = None;
        let mut provisional: Option<usize> = None;
        let mut exhausted_range = None;
        if allowed[at] && overflow && (!combined||scalable&&eligible(d,e,false)) {
            let begin = page_begin(d,&es,&history,&allowed,at,additional||combined);
            let first = es[begin].first;
            let page_start=history[begin].before;
            let plans = recovery_steps(max_red,min_scale,scalable).collect::<Vec<_>>();
            // A free single picture near the page end has a bounded choice of
            // keeping its natural flow, tightening it, or reopening a legal bottom row.
            let compare_single = !additional && !single_reader && !combined && scalable
                && e.end == e.first + 1 && d.questions[e.first].allow_neighbour_flow
                && free_figures.is_some_and(|owners| owners.contains(&e.first))
                && figures(&d.questions[e.first].blocks) == 1;
            let baseline = compare_single.then(|| balance::BoundaryViews::measure(d, m)).flatten();
            let target_pages = before.map(|c| c.page);
            let target_mm = d.layout_spec.page_tail_target_mm;
            let mut best = baseline.as_ref().and_then(|views| views.score(views, e.first, target_pages, target_mm, 100, 0, false));
            let below = baseline.as_ref().and_then(|_| {
                let anatomy = crate::anatomy::SingleFigureAnatomy::parse(&d.questions[e.first])?;
                let blocks = crate::rules::single_figure::materialize_below(&anatomy, &d.layout_spec, m)?;
                (blocks != d.questions[e.first].blocks).then_some(blocks)
            });
            let mut compared = Vec::new();
            if let Some(score) = best {
                compared.push(json!({"layout":"natural","score":score}));
            }
            let mut winner = "natural";
            for (layout, bottom_blocks) in std::iter::once(("existing", None))
                .chain(below.as_ref().map(|blocks| ("picture-below", Some(blocks)))) {
              let natural_size = bottom_blocks.is_some().then_some((0, 100));
              for (reduction, scale) in natural_size.into_iter().chain(plans.iter().copied()) {
                let mut candidate = d.clone();
                if let Some(blocks) = bottom_blocks {
                    candidate.questions[e.first].blocks = blocks.clone();
                }
                for index in first..e.end {
                    // Existing local bands are frozen islands: share the page's
                    // remaining spacing budget without changing their geometry.
                    if !candidate
                        .short_flows
                        .iter()
                        .any(|f| f.first <= index && index < f.first + f.count)
                    {
                        candidate.questions[index].spacing_reduction = candidate.questions[index].spacing_reduction.max(reduction);
                    }
                }
                if scale < 100 {
                    for q in &mut candidate.questions[e.first..e.end] {
                        scale_figures(&mut q.blocks, f64::from(scale) / 100.);
                    }
                }
                let mut end = page_start;
                let mut fits = true;
                for part in &es[begin..=at] {
                    for mode in 0..2 {
                        let part_units = units_with_tail(&candidate, *part, mode == 0, m, !additional || part.end != e.end);
                        fits &= part_units.and_then(|us| end[mode].advance_in_page(&us, usable, bottom)).is_some();
                    }
                }
                for mode in 0..2 {
                    end[mode].advance_in_page(&[Unit::body(0., false)],usable,bottom);
                    // Each reader has its own target page, not the page of the
                    // common replay checkpoint (which can precede this page).
                    fits &= end[mode].page <= if single_reader{normal[mode].page}else{before[mode].page};
                }
                if single_reader{fits&=(0..2).any(|mode|normal[mode].page>before[mode].page&&end[mode].page<=before[mode].page);}
                trials.push(TailTrial {
                    entry: Entry { first, end: e.end },
                    spacing_reduction_percent: reduction, picture_scale_percent: scale,
                    single_reader_recovery: single_reader, combined_page_budget: combined,
                    replay_page: page_start.map(|c| c.page), target_page: before.map(|c| c.page),
                    end_page: end.map(|c| c.page), end_used_mm: end.map(|c| c.used),
                    layout: bottom_blocks.is_some().then_some(layout), fits, accepted: false, reason: if fits { TrialReason::PendingWholeDocumentGuard } else { TrialReason::TargetOverflow },
                });
                if !fits {
                    if bottom_blocks.is_none() && scale == min_scale {
                        exhausted_range = Some(first..e.end);
                    }
                    continue;
                }
                let Some((pages, after_pics)) = simulate_with_bottom(&candidate, &es, m,bottom) else {
                    continue;
                };
                let Some((_, old_pics)) = simulate_with_bottom(d, &es, m,bottom) else {
                    continue;
                };
                if (0..2).any(|i| pages[i] > baseline_pages[i])
                    || after_pics.iter().zip(&old_pics).any(|(a, b)| {
                        (0..2).any(|i| {
                            a[i].len() != b[i].len() || a[i].iter().zip(&b[i]).any(|(x, y)| x > y)
                        })
                    })
                {
                    trials.last_mut().unwrap().reason = TrialReason::PagesIncreasedOrPictureMovedLater;
                    continue;
                }
                if single_reader&&!after_pics.iter().zip(&old_pics).any(|(a,b)|(0..2).any(|mode|a[mode].iter().zip(&b[mode]).any(|(x,y)|x<y))){
                    trials.last_mut().unwrap().reason = TrialReason::NoPictureRecovered;continue;
                }
                if let Some(baseline) = &baseline {
                    let score = balance::BoundaryViews::measure(&candidate, m).and_then(|views|
                        views.score(baseline, e.first, target_pages, target_mm, scale, reduction, bottom_blocks.is_some()));
                    if crate::layout_engine::detailed_report() { compared.push(json!({"layout":layout,"score":score,"spacing_reduction":reduction,"scale":scale})); }
                    let Some(score) = score else {
                        trials.last_mut().unwrap().reason = TrialReason::NeighbourPageRegression;
                        continue;
                    };
                    if best.is_some_and(|prior| score >= prior) {
                        trials.last_mut().unwrap().reason = TrialReason::HigherCost;
                        continue;
                    }
                    best = Some(score);
                }
                if let Some(index) = provisional.replace(trials.len()-1) {
                    trials[index].reason = TrialReason::HigherCost;
                }
                winner = layout;
                let mut complete_end=end;
                if additional{
                    complete_end=page_start;
                    for part in &es[begin..=at]{for mode in 0..2{complete_end[mode].advance_in_page(&units(&candidate,*part,mode==0,m).unwrap(),usable,bottom).unwrap();}}
                }
                accepted = Some((candidate, complete_end, reduction, scale, begin, trials.len()-1));
                // The old passes still take their first feasible trial. The near-boundary
                // comparison visits each legal placement at its least feasible adjustment.
                break;
              }
            }
            if baseline.is_some() {
                let mut decision = json!({"first_question":e.first+1,"winner":winner});
                if crate::layout_engine::detailed_report() { decision["candidates"] = compared.into(); }
                boundary_choices.push(decision);
            }
        }
        if let Some((candidate, end, reduction, scale, begin, trial)) = accepted {
            trials[trial].accepted = true;
            trials[trial].reason = TrialReason::Accepted;
            *d = candidate;
            cursors = end;
            // Earlier spacing can move either reader's page entrance. Refresh
            // every affected checkpoint before inspecting the next target.
            let mut replay=history[begin].before;
            for i in begin..=at{
                history[i]=page_entry_with_bottom(d,es[i],replay,m,bottom).unwrap();
                replay=history[i].end;
            }
            adjustments.push(json!({"first_question":es[begin].first+1,"last_question":e.end,"spacing_reduction_percent":reduction,"picture_scale_percent":scale,"scaled_first_question":e.first+1,"page":before[0].page,"target_page":[before[0].page,before[1].page],"answer_tail_after_page":[end[0].page,end[1].page]}));
        } else {
            cursors = normal;
            // A different placement may have succeeded after the first reached its cap.
            if let Some(range) = exhausted_range {
                exhausted.push(range);
            }
        }
        trial_count += trials.len();
        for trial in &trials {
            if !trial.accepted { *reasons.entry(trial.reason).or_default() += 1; }
        }
        if detailed { all_trials.extend(trials); }
        progress(e.end,d.questions.len());
    }
    let mut report = json!({"status":"measured","profiles":["word-auto-lines","pdf-css-lines"],"baseline_pages":baseline_pages,
        "adjustments":adjustments,"trial_count":trial_count,"rejection_counts":reasons});
    if crate::layout_engine::detailed_report() {
        report["trials"] = json!(all_trials);
        report["trace"] = trace.into();
    }
    if !boundary_choices.is_empty() { report["boundary_choices"] = json!(boundary_choices); }
    TailPass { exhausted, report }
}

// A conservative-only separation score can retain a taller shared row. When
// its page-wide candidate exhausts both caps, retry the same legal layout set
// with natural Word-font line boxes, then validate it with BOTH physical reader
// models. Using CSS em boxes here can select another false near-boundary fit.
pub(super) fn reselect(
    original: &ExportDocument,
    current: &ExportDocument,
    m: &(impl PrintMetrics + ?Sized),
    automatic: &HashSet<usize>,
    diagnostic:&mut Value,
    failed: std::ops::Range<usize>,
) -> Option<(ExportDocument, Value, Value)> {
    *diagnostic=json!({"status":"unknown-geometry-or-no-exhausted-target"});
    let baseline_entries = entries(current);
    let (before_pages, _) = simulate(current, &baseline_entries, m)?;
    let positions = |d: &ExportDocument,
                     es: &[Entry]|
     -> Option<std::collections::BTreeMap<usize, [usize; 2]>> {
        let (_, pics) = simulate(d, es, m)?;
        let mut map = std::collections::BTreeMap::new();
        for (e, p) in es.iter().zip(pics) {
            if let (Some(a), Some(b)) = (p[0].last(), p[1].last()) {
                for owner in e.first..e.end {
                    if automatic.contains(&owner) {
                        map.insert(owner, [*a, *b]);
                    }
                }
            }
        }
        Some(map)
    };
    let before = positions(current, &baseline_entries)?;
    let first = failed.start;
    let end = failed.end;
    let target=baseline_entries.iter().find(|e|e.end==end)?;
    // A layout selected without spacing/scale credit can strand individually
    // fitted pictures. Seed the SAME legal alternatives with the allowed caps,
    // then search the accepted geometry again from original size/spacing.
    let mut scale_first=target.first;
    while scale_first>first && end-scale_first<4 {
        let previous=scale_first-1;
        if !automatic.contains(&previous) || !current.questions[previous].allow_neighbour_flow
            || current.questions[previous].kind!=current.questions[end-1].kind
            || current.questions[previous].flow_context!=current.questions[end-1].flow_context
            || current.short_flows.iter().any(|f|f.first<=previous&&previous<f.first+f.count){break;}
        scale_first=previous;
    }
    let mut alternative=original.clone();
    let max_red = alternative.layout_spec.max_spacing_reduction_pct;
    let (min_scale, _) = alternative.layout_spec.auto_picture_scale_range;
    for q in &mut alternative.questions[first..end]{if q.tail_policy!=crate::TailPolicy::Protected{q.spacing_reduction=max_red;}}
    for q in &mut alternative.questions[scale_first..end]{scale_figures(&mut q.blocks,f64::from(min_scale)/100.);}
    let mut selection=super::figure_choices::select(&mut alternative,m)?;
    *diagnostic=json!({"status":"cap-seed-selected","first_question":first+1,"last_question":end,"scaled_first_question":scale_first+1});
    if crate::layout_engine::detailed_report() {
        diagnostic["selection"] = selection["selected"].clone();
        diagnostic["flows"] = alternative.short_flows.iter().map(|f|json!([f.first+1,f.first+f.count])).collect::<Vec<_>>().into();
    }
    if alternative.short_flows.iter().any(|f|f.first<end&&f.first+f.count>scale_first){diagnostic["status"]="scaled-target-became-frozen-flow".into();return None;}
    if entries(&alternative)
        .iter()
        .any(|e| e.first < first && first < e.end || e.first < end && end < e.end)
    {
        diagnostic["status"]="scope-cuts-an-atomic-layout".into();
        return None;
    }
    alternative.questions[..first].clone_from_slice(&current.questions[..first]);
    alternative.questions[end..].clone_from_slice(&current.questions[end..]);
    alternative
        .short_flows
        .retain(|f| f.first >= first && f.first + f.count <= end);
    alternative.short_flows.extend(
        current
            .short_flows
            .iter()
            .filter(|f| f.first + f.count <= first || f.first >= end)
            .cloned(),
    );
    alternative.short_flows.sort_by_key(|f| f.first);
    selection["application_scope"] = json!({"first_question":first+1,"last_question":end,"outside_scope":"retained prior layout"});
    // Restore trial caps before finding the least adjustment in 1% steps.
    for q in &mut alternative.questions[first..end]{q.spacing_reduction=0;q.compact_spacing=false;}
    if !restore_picture_sizes(&original.questions[first..end],&mut alternative.questions[first..end]){
        diagnostic["status"]="scope-picture-sequence-changed".into();return None;
    }
    // Flow tables cache physical copies, including pictures deferred from an
    // owner outside the nominal scaled range. Never silently resize a frozen
    // band or leave a cap-seeded copy behind it.
    if !physical_picture_sizes_match(&alternative.questions[first..end],&alternative,first,end){
        diagnostic["status"]="scaled-picture-cached-in-frozen-flow".into();return None;
    }
    let mut tail = arrange(&mut alternative, m, automatic);
    let next_entries = entries(&alternative);
    let (after_pages, _) = simulate(&alternative, &next_entries, m)?;
    let after = positions(&alternative, &next_entries)?;
    diagnostic["before_pages"]=json!(before_pages);diagnostic["after_pages"]=json!(after_pages);
    if crate::layout_engine::detailed_report() { diagnostic["moved_later"]=json!(before.iter().filter(|(k,p)|after.get(k).is_none_or(|q|(0..2).any(|i|q[i]>p[i]))).map(|(k,_)|k+1).collect::<Vec<_>>()); }
    if before.len() != after.len()
        || (0..2).any(|i| after_pages[i] > before_pages[i])
        || before
            .iter()
            .any(|(k, p)| after.get(k).is_none_or(|q| (0..2).any(|i| q[i] > p[i])))
        || !before
            .iter()
            .any(|(k, p)| (0..2).any(|i| after[k][i] < p[i]))
    {
        diagnostic["status"]="whole-document-guard-rejected".into();
        return None;
    }
    tail["layout_reselection"] = json!({"reason":"original page tail cannot fit within spacing/image caps","before_pages":before_pages,"after_pages":after_pages,"before_figure_pages":before.iter().map(|(q,p)|json!([q+1,p])).collect::<Vec<_>>(),"after_figure_pages":after.iter().map(|(q,p)|json!([q+1,p])).collect::<Vec<_>>()});
    diagnostic["status"]="accepted".into();
    Some((alternative, selection, tail))
}

#[cfg(test)]
#[path = "page_tail_tests.rs"]
mod tests;
