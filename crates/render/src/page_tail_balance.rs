//! Page-wide automatic picture trials. Every candidate starts from a checkpoint.
use super::*;
use std::collections::HashMap;

#[cfg_attr(test, derive(Debug, PartialEq))]
struct View{pages:usize,questions:Vec<[usize;3]>,body_clearance:Vec<f64>,pictures:Vec<usize>,blank:Vec<(usize,f64,bool)>}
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
        let mut result = json!({"profile": if office {"wps-font-budget"} else {"pdf-css-budget"},
            "estimated_pages":v.pages,"body_split_count":v.questions.iter().filter(|q| q[0] != q[1]).count(),
            "picture_count":v.pictures.len()});
        if crate::layout_engine::detailed_report() {
            result["question_pages"] = v.questions.into();
            result["question_body_clearance_mm"] = v.body_clearance.into();
            result["picture_pages"] = v.pictures.into();
            result["nonfinal_page_tails"] = v.blank.iter().map(|(page,blank,short)|json!({"page":page,"blank_mm":blank,"short_question_tail":short,"review":*short&&*blank>target_mm})).collect::<Vec<_>>().into();
        }
        result
    }));
    json!({"estimated_geometry":true,"actual_render_verified":false,"profiles":profiles})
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
    let mut v=View{pages:0,questions:vec![[0;3];d.questions.len()],body_clearance:vec![0.;d.questions.len()],pictures:vec![],blank:vec![]};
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
    v.pages=c.page;Some(v)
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
        blank: vec![(1,gaps[0],true),(2,gaps[1],true)],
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
    if d.teacher{return json!({"groups":groups});}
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
        blank: vec![(1, first, true), (2, second, false)],
    };
    assert!(tail_cost(&pages(4.7, 36.22)) < tail_cost(&pages(6.59, 17.29)));
    assert_eq!(tail_cost(&pages(4.7, 36.22)), tail_cost(&pages(4.7, 17.29)));
}

#[test]
fn rounding_clearance_at_a_solution_entrance_does_not_displace_the_next_page_hole() {
    let budget = |current, following| View {
        pages: 3, questions: vec![[1,1,1],[2,2,2],[3,3,3]], body_clearance: vec![],
        pictures: vec![1], blank: vec![(1, current, false), (2, following, false)],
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
    !d.teacher&&d.questions[e.first..e.end].iter().all(|q|q.kind!=crate::QuestionKind::Solution&&q.tail_policy!=crate::TailPolicy::Protected&&q.answer_lines==0&&(allow_compacted||q.spacing_reduction==0&&!q.compact_spacing)&&!q.starts_new_page()&&safe_blocks(&q.blocks)&&!visible_heading(&q.blocks))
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
    if d.teacher{return JointPass { report: json!({"adjustments":changes,"replayed_items":0,"candidate_clones":0,"full_reviews":0}), reserved };}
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
        let before=View{pages:3,questions:vec![[1,1,1],[1,1,1],[2,2,2],[3,3,3]],body_clearance:vec![],pictures:vec![2,2,3],blank:vec![]};
        let mut after=View{pages:3,questions:vec![[1,1,1],[2,2,2],[2,2,2],[3,3,3]],body_clearance:vec![],pictures:vec![2,2,3],blank:vec![]};
        let e=Entry{first:1,end:3};assert!(shared_group_guard(&after,&before,e));
        after.questions[3]=[4,4,4];assert!(!shared_group_guard(&after,&before,e));after.questions[3]=[3,3,3];
        after.pictures[1]=3;assert!(!shared_group_guard(&after,&before,e));
    }
    #[test]
    fn moving_only_a_stem_earlier_cannot_create_a_new_picture_separation(){
        let before=View{pages:2,questions:vec![[2,2,2]],body_clearance:vec![],pictures:vec![2],blank:vec![]};
        let mut after=View{pages:2,questions:vec![[1,1,1]],body_clearance:vec![],pictures:vec![2],blank:vec![]};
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
        let mut consider = |candidate: ExportDocument, entry: Entry, row: bool, percent: u8| {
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
            let reflows_prose = row || choice.document.questions[entry.first..entry.end].iter().any(|q| has_text_columns(&q.blocks));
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
/// Once the next complete body cannot be recovered, return some of the unused
/// paper to existing writing areas. On pages without writing space, widen only
/// the ordinary gaps between separate questions.
pub(super) fn expand_output_tail(document: &mut ExportDocument, metrics: &(impl PrintMetrics + ?Sized), office: bool) -> Value {
    let inline = InlineMetrics(metrics);
    let mut changes = Vec::new();
    if document.teacher { return json!(changes); }
    let Some(initial) = view(document, &inline, office, SAFE_BOTTOM) else {return json!(changes);};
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
    if document.teacher {
        return json!(attempts);
    }
    let body_width = document.layout_spec.body_width_mm();
    let min_prose = document.layout_spec.min_side_prose_mm;
    let target_mm = document.layout_spec.page_tail_target_mm;
    let max_red = document.layout_spec.max_spacing_reduction_pct;
    let min_scale = document.layout_spec.auto_picture_scale_range.0;
    let allow_tight = document.layout_spec.allow_tight_line_spacing;
    let body_font_pt = document.layout_spec.body_font_pt;
    // A recovered unit needs a small margin beyond the normal 1mm reserve.
    // A marginal fit in the looser model is not proof of an actual page fit.
    let recovery_bottom = SAFE_BOTTOM + if office { 2. } else { 4. } * PT_MM;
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
            // A complete calculation row entering earlier is a strict reading
            // improvement: the guards already forbid later text/pictures or
            // extra pages. A different later table break must not veto it by
            // decorative white-space cost alone.
            let tail_cost_ok = if solution && !short && split.is_none() {
                accepts_solution_tail_cost(&before, &after, target_mm, page, marginal)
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
            let remaining = after.blank.iter().find(|(number, _, _)| *number == page).map_or(0., |(_, gap, _)| *gap);
            if calculation_entry && remaining + SAFE_BOTTOM < candidate_bottom {
                reject(RecoveryRejection::Rounding,Some(&after));
                return None;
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
    if document.teacher { return json!(changes); }
    let min_prose = document.layout_spec.min_side_prose_mm;
    let min_scale = document.layout_spec.auto_picture_scale_range.0;
    let allow_tight = document.layout_spec.allow_tight_line_spacing;
    let pending = document.questions.iter().enumerate().filter_map(|(index, q)| {
        (q.kind == crate::QuestionKind::Solution && q.tail_policy == crate::TailPolicy::AutoFigures
            && q.answer_lines == 0 && q.spacing_reduction == 0 && !q.compact_spacing && !q.starts_new_page()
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
