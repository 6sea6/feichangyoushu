//! Bounded page-wide spacing, then terminal automatic picture-row scaling.
use super::*;
use std::collections::HashSet;
#[path="page_tail_restore.rs"] mod restoration;
#[path="page_tail_balance.rs"] mod balance;
pub(super) fn audit(d:&ExportDocument,m:&impl PrintMetrics)->Value{balance::audit(d,m)}
pub(super) fn keep_shared_groups(d:&mut ExportDocument,m:&impl PrintMetrics,office:bool)->Value{balance::keep_shared_groups(d,m,office)}
pub(super) fn balance_tail(d:&mut ExportDocument,original:&ExportDocument,m:&impl PrintMetrics,office:bool)->Value{
    balance::balance_tail(d,original,m,office,balance::TailAlternatives::All)
}
#[cfg(test)]
fn balance_rows(d:&mut ExportDocument,original:&ExportDocument,m:&impl PrintMetrics,office:bool)->Value{
    balance::balance_tail(d,original,m,office,balance::TailAlternatives::Rows)
}
pub(super) fn recover_output_tail(d:&mut ExportDocument,original:&ExportDocument,m:&impl PrintMetrics,office:bool)->Value{balance::recover_output_tail(d,original,m,office)}
#[cfg(test)]
pub(super) fn joint(d:&mut ExportDocument,m:&impl PrintMetrics,automatic:&HashSet<usize>,progress:&mut dyn FnMut(usize,usize))->Value{balance::recover(d,m,automatic,None,progress)}
pub(super) fn joint_reselect(d:&mut ExportDocument,m:&impl PrintMetrics,automatic:&HashSet<usize>,original:&ExportDocument,progress:&mut dyn FnMut(usize,usize))->Value{balance::recover(d,m,automatic,Some(original),progress)}
#[cfg(test)]
fn balance_output(d:&mut ExportDocument,original:&ExportDocument,m:&impl PrintMetrics,office:bool)->Value{
    balance::balance_tail(d,original,m,office,balance::TailAlternatives::Existing)
}
#[cfg(test)]
pub(super) fn restore_unused(d:&mut ExportDocument,original:&ExportDocument,m:&impl PrintMetrics,office:bool)->Value{
    restoration::restore_unused(d,original,m,office,&[])
}
pub(super) fn restore_after_joint(d:&mut ExportDocument,original:&ExportDocument,m:&impl PrintMetrics,office:bool,reserved:&[(usize,usize)])->Value{restoration::restore_unused(d,original,m,office,reserved)}

// CSS line-height uses the declared em; Word's automatic lines also depend on
// the actual font face. Do not replace those face metrics with the font size,
// or a near-full shared row can be falsely declared to fit and never compacted.
// East Asian automatic leading is applied by reader_lines, once per text box.
pub(super) struct Reader<'a, M>(pub &'a M, pub bool);
impl<M: PrintMetrics> PrintMetrics for Reader<'_, M> {
    fn text_width_pt(&self, s: &str, f: f64) -> Option<f64> {
        self.0.text_width_pt(s, f)
    }
    fn styled_text_width_pt(&self,s:&str,f:f64,bold:bool,italic:bool)->Option<f64>{self.0.styled_text_width_pt(s,f,bold,italic)}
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
    fn math_size_pt(&self, n: &export_tree::Node, f: f64) -> Option<(f64, f64)> {
        self.0.math_size_pt(n, f)
    }

    fn office_math_size_pt(&self, n: &export_tree::Node, f: f64) -> Option<(f64, f64)> {
        self.0.office_math_size_pt(n, f)
    }

    fn image_size_px(&self, s: &str) -> Option<(f64, f64)> {
        self.0.image_size_px(s)
    }
}
#[derive(Clone, Copy)]
struct Entry {
    first: usize,
    end: usize,
}
fn entries(d: &ExportDocument) -> Vec<Entry> {
    let mut out = vec![];
    let mut first = 0;
    while first < d.questions.len() {
        let mut end = first + 1;
        if let Some(f) = d.short_flows.iter().find(|f| f.first == first) {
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
fn units(d: &ExportDocument, e: Entry, office: bool, m: &impl PrintMetrics) -> Option<Vec<Unit>> {
    units_with_tail(d,e,office,m,true)
}
// Only the last question's appended working lines may continue onto the next
// page. Earlier budgets stay in the reading sequence and cannot be borrowed.
fn units_with_tail(d: &ExportDocument,e:Entry,office:bool,m:&impl PrintMetrics,include_tail:bool)->Option<Vec<Unit>>{
    units_for_measurement(d,e,office,m,include_tail,false)
}
fn units_for_measurement(d:&ExportDocument,e:Entry,office:bool,m:&impl PrintMetrics,include_tail:bool,reserve_flow_reference:bool)->Option<Vec<Unit>>{
    let mut result = vec![];
    if d.short_flows.iter().any(|f| f.first == e.first) {
        let flow=d.short_flows.iter().find(|f|f.first==e.first)?;
        return measured_blocks(&crate::short_flow::body(flow,crate::short_flow::can_follow_flow(d,flow)),175.,0,1.,office,m,0.,reserve_flow_reference);
    }
    for i in e.first..e.end {
        let q = &d.questions[i];
        let reduction=q.spacing_reduction.max(if q.compact_spacing{20}else{0});
        if q.starts_new_page() {
            result.push(Unit::page_break());
        }
        result.extend(measured_question_body(q,i+1,!crate::short_flow::joins_after_flow(d,i),office,m,reserve_flow_reference)?);
        if d.teacher {
            if let Some(a) = q.answer.as_ref().filter(|a| a.reviewed) {
                result.extend(measured_blocks(&a.blocks,175.,reduction,1.,office,m,0.,reserve_flow_reference)?);
            }
        } else if q.kind == crate::QuestionKind::Solution && (include_tail || i+1<e.end) {
            result.extend((0..q.answer_lines).map(|_|Unit::body(5.5, false)));
        }
    }
    if d.questions[e.first].keep_figure_group {
        return unbroken_units(&result);
    }
    Some(result)
}
fn unbroken_units(units: &[Unit]) -> Option<Vec<Unit>> {
    let (mut height, mut gap, mut leading, mut pictures, mut started) = (0., 0_f64, 0., 0, false);
    for unit in units {
        if unit.page_break { return None; }
        if unit.space {
            gap = gap.max(unit.height);
        } else {
            if started { height += gap; } else { leading = gap; started = true; }
            height += unit.height;
            gap = 0.;
            pictures += unit.pictures;
        }
    }
    Some(vec![Unit::space(leading), Unit::with_pictures(height, pictures), Unit::space(gap)])
}
// Candidate selection and page-tail verification must place the same leading
// in the same physical cell. A side diagram can be taller than its prompt.
pub(super) fn selection_question_body(q:&ExportQuestion,number:usize,with_leading:bool,office:bool,m:&impl PrintMetrics)->Option<Vec<Unit>>{
    measured_question_body(q,number,with_leading,office,m,true)
}
fn measured_question_body(q:&ExportQuestion,number:usize,with_leading:bool,office:bool,m:&impl PrintMetrics,reserve_flow_reference:bool)->Option<Vec<Unit>>{
    let reduction=q.spacing_reduction.max(if q.compact_spacing{20}else{0});
    let leading=if with_leading{Spacing::reduced(reduction,office).leading_pt*PT_MM}else{0.};
    let body=q.numbered_body_blocks(number);
    let inside=office&&matches!(body.first(),Some(Block::Table{value}) if value.role==TableRole::Layout&&value.rows.first().and_then(|r|r.first()).is_some_and(|c|matches!(c.content.first(),Some(Block::Paragraph{..}))));
    let mut units=vec![];
    if !inside{units.push(Unit::space(leading));}
    let spacing=Spacing{reserve_flow_reference,tight_line_spacing:q.tight_line_spacing,..Spacing::reduced(reduction,office)};
    units.extend(blocks_with_cell_leading(&body,175.,spacing,1.,&Reader(m,office),false,if inside{leading}else{0.})?);
    if matches!(body.as_slice(),[Block::Paragraph{..},Block::Table{value},..] if value.is_plain_calculation()){
        // Match DOCX keepNext and CSS break-after:avoid: a calculation heading
        // must enter with the first complete row, never on its own.
        let heading=blocks_with_cell_leading(&body[..1],175.,spacing,1.,&Reader(m,office),false,0.)?;
        if let Some(end)=units.iter().enumerate().skip(1+heading.len()).find_map(|(i,u)|(!u.space).then_some(i)){
            let mut together=unbroken_units(&units[..=end])?;
            if together[1].height<=PAGE_HEIGHT-SAFE_BOTTOM{together.extend_from_slice(&units[end+1..]);units=together;}
        }
    }
    if crate::model::picture_choice_panel(&body) {
        if let Some(together) = unbroken_units(&units).filter(|units| units[1].height <= PAGE_HEIGHT-SAFE_BOTTOM) {
            return Some(together);
        }
    }
    if q.trim_figure_tail {
        if office {
            // The generated Word caption row normally reserves its 2mm
            // paragraph-after inside the cell. The writer explicitly omits it.
            if let Some(last)=units.iter_mut().rev().find(|u|!u.space){if last.pictures>0{last.height=(last.height-Spacing::reduced(reduction,office).figure_after).max(0.);}}
        }else if let Some(last)=units.last_mut().filter(|u|u.space){last.height=0.;}
    }
    Some(units)
}
#[cfg(test)]
pub(super) fn reader_blocks(body:&[Block],width:f64,reduction:u8,scale:f64,office:bool,m:&impl PrintMetrics)->Option<Vec<Unit>> {
    measured_blocks(body,width,reduction,scale,office,m,0.,false)
}
pub(super) fn selection_blocks(body:&[Block],width:f64,reduction:u8,scale:f64,office:bool,m:&impl PrintMetrics)->Option<Vec<Unit>> {
    measured_blocks(body,width,reduction,scale,office,m,0.,true)
}
fn measured_blocks(body:&[Block],width:f64,reduction:u8,scale:f64,office:bool,m:&impl PrintMetrics,leading:f64,reserve_flow_reference:bool)->Option<Vec<Unit>>{
    blocks_with_cell_leading(body,width,Spacing{reserve_flow_reference,..Spacing::reduced(reduction,office)},scale,&Reader(m,office),false,leading)
}
pub(super) fn initial(d: &ExportDocument, m: &impl PrintMetrics) -> Option<[Cursor; 2]> {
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
    c.advance(&[
        Unit::body(
            reader_lines(&title, 175., 16., &reader, false,mode==0)?.iter().sum(),
            false,
        ),
        Unit::space(5.),
    ])?;
    if !d.teacher {
        let text = vec![Inline::Text {
            text: "姓名：____________　班级：____________　日期：____________".into(),
            style: crate::TextStyle::Normal,
        }];
        c.advance(&[
            Unit::body(
                reader_lines(&text, 175., 10.5, &reader, false,mode==0)?.iter().sum(),
                false,
            ),
            Unit::space(if mode==0{3.*PT_MM}else{5.}),
        ])?;
    }
    *cursor=c;
    }
    Some(cursors)
}
fn simulate(
    d: &ExportDocument,
    es: &[Entry],
    m: &impl PrintMetrics,
) -> Option<([usize; 2], Vec<[Vec<usize>; 2]>)> {
    simulate_with_bottom(d,es,m,SAFE_BOTTOM)
}
fn simulate_with_bottom(d:&ExportDocument,es:&[Entry],m:&impl PrintMetrics,bottom:f64)->Option<([usize;2],Vec<[Vec<usize>;2]>)>{
    let mut c = initial(d, m)?;
    let mut pictures = vec![];
    for e in es {
        let mut row = [vec![], vec![]];
        for mode in 0..2 {
            row[mode] = c[mode].advance_with_bottom(&units(d, *e, mode == 0, m)?,bottom)?;
        }
        pictures.push(row);
    }
    Some(([c[0].page, c[1].page], pictures))
}
pub(super) fn separated_question(d:&ExportDocument,owner:usize,m:&impl PrintMetrics)->Option<bool>{
    let mut cursors=initial(d,m)?;let mut separated=false;
    for e in entries(d){
        for mode in 0..2{
            let mut start=None;
            for unit in units(d,e,mode==0,m)?{
                cursors[mode].advance(&[unit])?;
                if !unit.space&&!unit.page_break{start.get_or_insert(cursors[mode].page);}
                if e.first==owner&&e.end==owner+1&&unit.figure{separated|=start.is_some_and(|p|cursors[mode].page>p);}
            }
        }
        if e.first==owner&&e.end==owner+1{return Some(separated);}
    }
    None
}
#[cfg(test)]
pub(super) fn picture_pages(d:&ExportDocument,m:&impl PrintMetrics)->Option<([usize;2],[Vec<usize>;2])>{
    let(pages,rows)=simulate(d,&entries(d),m)?;
    Some((pages,std::array::from_fn(|mode|rows.iter().flat_map(|r|r[mode].iter().copied()).collect())))
}
// Candidate guards keep the existing reference reserve. Replacing that reserve
// with natural FlowBox height would silently allow new borrowed layouts before
// the page-tail recovery has even started.
pub(super) fn selection_picture_pages(d:&ExportDocument,m:&impl PrintMetrics)->Option<([usize;2],[Vec<usize>;2])>{
    let mut c=initial(d,m)?;let mut pictures=[vec![],vec![]];
    for e in entries(d){for mode in 0..2{pictures[mode].extend(c[mode].advance(&units_for_measurement(d,e,mode==0,m,true,true)?)?);}}
    Some(([c[0].page,c[1].page],pictures))
}
fn safe_blocks(bs: &[Block]) -> bool {
    bs.iter().all(|b| match b {
        Block::Paragraph { .. }
        | Block::Formula { .. }
        | Block::Figure { .. }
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
    !d.teacher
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
fn page_entry_with_bottom(d:&ExportDocument,e:Entry,before:[Cursor;2],m:&impl PrintMetrics,bottom:f64)->Option<PageEntry>{
    let mut record=PageEntry{before,first_body_page:[None;2],body_end:before,end:before};
    for mode in 0..2{
        for unit in units_with_tail(d,e,mode==0,m,false)?{
            record.body_end[mode].advance_with_bottom(&[unit],bottom)?;
            if !unit.space&&!unit.page_break&&unit.height>0.{
                record.first_body_page[mode].get_or_insert(record.body_end[mode].page);
            }
        }
        record.end[mode].advance_with_bottom(&units(d,e,mode==0,m)?,bottom)?;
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
        Block::Table{value}=>for c in value.rows.iter().flatten(){collect_pictures(&c.content,out);},_=>{}
    }}
}
fn restore_picture_sizes(reference:&[ExportQuestion],target:&mut [ExportQuestion])->bool{
    fn restore<'a>(bs:&mut [Block],sizes:&mut impl Iterator<Item=&'a crate::Figure>)->bool{
        for b in bs{match b{
            Block::Figure{value}=>{
                let Some(original)=sizes.next()else{return false;};
                if original.png!=value.png{return false;}
                value.width_mm=original.width_mm;value.height_mm=original.height_mm;
            },
            Block::Table{value}=>for c in value.rows.iter_mut().flatten(){if !restore(&mut c.content,sizes){return false;}},_=>{}
        }}
        true
    }
    let mut original=vec![];for q in reference{collect_pictures(&q.blocks,&mut original);}
    let mut sizes=original.into_iter();
    for q in target{if !restore(&mut q.blocks,&mut sizes){return false;}}
    sizes.next().is_none()
}
fn physical_picture_sizes_match(reference:&[ExportQuestion],d:&ExportDocument,first:usize,end:usize)->bool{
    let(mut original,mut physical)=(vec![],vec![]);
    for q in reference{collect_pictures(&q.blocks,&mut original);}
    for e in entries(d).into_iter().filter(|e|e.first>=first&&e.end<=end){
        if let Some(flow)=d.short_flows.iter().find(|f|f.first==e.first){
            collect_pictures(&flow.prefix,&mut physical);
            for cell in flow.table.rows.iter().flatten(){collect_pictures(&cell.content,&mut physical);}
            collect_pictures(&flow.suffix,&mut physical);
        }else{for q in &d.questions[e.first..e.end]{collect_pictures(&q.blocks,&mut physical);}}
    }
    original.len()==physical.len()&&original.iter().zip(physical).all(|(a,b)|a.png==b.png&&(a.width_mm-b.width_mm).abs()<1e-6&&(a.height_mm-b.height_mm).abs()<1e-6)
}

pub(super) fn arrange(
    d: &mut ExportDocument,
    m: &impl PrintMetrics,
    automatic: &HashSet<usize>,
) -> Value {
    arrange_pass(d,m,automatic,false,false)
}
// All established picture, reselection and body-only recoveries must finish
// first. Their committed geometry stays a barrier to this last supplement.
#[cfg(test)]
pub(super) fn recover_single_reader(d:&mut ExportDocument,m:&impl PrintMetrics,automatic:&HashSet<usize>)->Value{
    arrange_pass(d,m,automatic,false,true)
}
// Run after the established picture recovery/reselection has finished. An
// accepted legacy adjustment is a boundary, so new cases cannot preempt it.
#[cfg(test)]
pub(super) fn extend(d:&mut ExportDocument,m:&impl PrintMetrics,automatic:&HashSet<usize>)->Value{
    arrange_pass(d,m,automatic,true,false)
}
fn arrange_pass(d:&mut ExportDocument,m:&impl PrintMetrics,automatic:&HashSet<usize>,additional:bool,single_reader:bool)->Value{
    arrange_reporting(d,m,automatic,additional,single_reader,false,&mut |_,_|{})
}
pub(super) fn arrange_with_progress(d:&mut ExportDocument,m:&impl PrintMetrics,automatic:&HashSet<usize>,additional:bool,single_reader:bool,progress:&mut dyn FnMut(usize,usize))->Value{
    arrange_reporting(d,m,automatic,additional,single_reader,false,progress)
}
pub(super) fn combine_with_progress(d:&mut ExportDocument,m:&impl PrintMetrics,automatic:&HashSet<usize>,progress:&mut dyn FnMut(usize,usize))->Value{
    arrange_reporting(d,m,automatic,false,true,true,progress)
}
fn arrange_reporting(d:&mut ExportDocument,m:&impl PrintMetrics,automatic:&HashSet<usize>,additional:bool,single_reader:bool,combined:bool,progress:&mut dyn FnMut(usize,usize))->Value{
    let es = entries(d);
    let bottom=if combined{PHYSICAL_BOTTOM}else{SAFE_BOTTOM};
    let Some(mut cursors) = initial(d, m) else {
        return json!({"status":"fallback","reason":"unknown-header"});
    };
    let Some((baseline_pages, _)) = simulate_with_bottom(d, &es, m,bottom) else {
        return json!({"status":"fallback","reason":"unknown-document-geometry"});
    };
    // Eligibility is captured on entry to this pass. Its own accepted prefix
    // remains available; adjustments committed by an earlier pass stay barriers.
    let allowed=es.iter().map(|e|eligible(d,*e,additional||combined)).collect::<Vec<_>>();
    let mut history = Vec::<PageEntry>::new();
    let mut adjustments = vec![];
    let mut trials = vec![];
    let mut trace = vec![];
    for (at, e) in es.iter().copied().enumerate() {
        progress(e.first,d.questions.len());
        let before = cursors;
        let record=page_entry_with_bottom(d,e,before,m,bottom).unwrap();
        let normal = record.end;
        let mut pictures=[vec![],vec![]];
        for mode in 0..2 {
            pictures[mode]=before[mode].clone().advance_with_bottom(&units(d,e,mode==0,m).unwrap(),bottom).unwrap();
        }
        let body_end=record.body_end;
        history.push(record);
        let heights=[units(d,e,true,m).unwrap(),units(d,e,false,m).unwrap()].map(|us|us.iter().filter(|u|u.figure).map(|u|u.height).sum::<f64>());
        trace.push(json!({"first_question":e.first+1,"last_question":e.end,"before_mm":[before[0].used,before[1].used],"remaining_mm":[PAGE_HEIGHT-bottom-before[0].used,PAGE_HEIGHT-bottom-before[1].used],"picture_units_mm":heights,"after_mm":[normal[0].used,normal[1].used],"before_page":[before[0].page,before[1].page],"after_page":[normal[0].page,normal[1].page],"body_after_page":[body_end[0].page,body_end[1].page],"answer_lines":d.questions[e.first..e.end].iter().map(|q|u32::from(q.answer_lines)).sum::<u32>(),"eligible":eligible(d,e,additional)}));
        // Text and editable formulas can strand a reading unit as well as a
        // picture. A spill made solely of blank working lines needs no recovery.
        let picture_overflow=(0..2).any(|i|pictures[i].iter().any(|page|*page>before[i].page));
        let overflow = if additional{(0..2).any(|i|body_end[i].page>before[i].page)}else{picture_overflow};
        let target_has_auto = (e.first..e.end).any(|i| automatic.contains(&i)&&figures(&d.questions[i].blocks)>0);
        let scalable = !additional&&target_has_auto
            && d.questions[e.first..e.end].iter().all(|q|q.answer_lines==0)
            && !d
                .short_flows
                .iter()
                .any(|f| f.first < e.end && f.first + f.count > e.first)
            && (e.first..e.end).all(|i|figures(&d.questions[i].blocks)==0||automatic.contains(&i));
        let mut accepted = None;
        if allowed[at] && overflow && (!combined||scalable&&eligible(d,e,false)) {
            let begin = page_begin(d,&es,&history,&allowed,at,additional||combined);
            let first = es[begin].first;
            let page_start=history[begin].before;
            let plans = (1u8..=20)
                .map(|p| (p, 100u8))
                .chain((90u8..100).rev().filter(|_| scalable).map(|s| (20, s))).collect::<Vec<_>>();
            for &(reduction, scale) in &plans {
                let mut candidate = d.clone();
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
                        if end[mode]
                            .advance_with_bottom(&units_with_tail(&candidate,*part,mode==0,m,!additional||part.end!=e.end).unwrap(),bottom)
                            .is_none()
                        {
                            fits = false;
                        }
                    }
                }
                for mode in 0..2 {
                    end[mode].advance_with_bottom(&[Unit::body(0., false)],bottom);
                    // Each reader has its own target page, not the page of the
                    // common replay checkpoint (which can precede this page).
                    fits &= end[mode].page <= if single_reader{normal[mode].page}else{before[mode].page};
                }
                if single_reader{fits&=(0..2).any(|mode|normal[mode].page>before[mode].page&&end[mode].page<=before[mode].page);}
                trials.push(json!({"first_question":first+1,"last_question":e.end,"spacing_reduction_percent":reduction,"picture_scale_percent":scale,"single_reader_recovery":single_reader,"combined_page_budget":combined,"replay_page":[page_start[0].page,page_start[1].page],"target_page":[before[0].page,before[1].page],"end_page":[end[0].page,end[1].page],"end_used_mm":[end[0].used,end[1].used],"fits":fits,"accepted":false,"reason":if fits{"pending-whole-document-guard"}else{"target-overflow"}}));
                if !fits {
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
                    trials.last_mut().unwrap()["reason"]="pages-increased-or-picture-moved-later".into();
                    continue;
                }
                if single_reader&&!after_pics.iter().zip(&old_pics).any(|(a,b)|(0..2).any(|mode|a[mode].iter().zip(&b[mode]).any(|(x,y)|x<y))){
                    trials.last_mut().unwrap()["reason"]="no-picture-recovered".into();continue;
                }
                trials.last_mut().unwrap()["accepted"]=true.into();
                trials.last_mut().unwrap()["reason"]="accepted".into();
                let mut complete_end=end;
                if additional{
                    complete_end=page_start;
                    for part in &es[begin..=at]{for mode in 0..2{complete_end[mode].advance_with_bottom(&units(&candidate,*part,mode==0,m).unwrap(),bottom).unwrap();}}
                }
                accepted = Some((candidate, complete_end, reduction, scale, begin));
                break;
            }
        }
        if let Some((candidate, end, reduction, scale, begin)) = accepted {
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
        }
        progress(e.end,d.questions.len());
    }
    json!({"status":"measured","profiles":["word-auto-lines","pdf-css-lines"],"baseline_pages":baseline_pages,"adjustments":adjustments,"trials":trials,"trace":trace})
}

// A conservative-only separation score can retain a taller shared row. When
// its page-wide candidate exhausts both caps, retry the same legal layout set
// with natural Word-font line boxes, then validate it with BOTH physical reader
// models. Using CSS em boxes here can select another false near-boundary fit.
pub(super) fn reselect(
    original: &ExportDocument,
    current: &ExportDocument,
    m: &impl PrintMetrics,
    automatic: &HashSet<usize>,
    diagnostic:&mut Value,
    first_failed:&Value,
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
    let first=first_failed["first_question"].as_u64()? as usize-1;
    let end=first_failed["last_question"].as_u64()? as usize;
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
    for q in &mut alternative.questions[first..end]{if q.tail_policy!=crate::TailPolicy::Protected{q.spacing_reduction=20;}}
    for q in &mut alternative.questions[scale_first..end]{scale_figures(&mut q.blocks,0.9);}
    let mut selection=super::figure_choices::select(&mut alternative,m)?;
    *diagnostic=json!({"status":"cap-seed-selected","first_question":first+1,"last_question":end,"scaled_first_question":scale_first+1,"selection":selection["selected"],"flows":alternative.short_flows.iter().map(|f|json!([f.first+1,f.first+f.count])).collect::<Vec<_>>()});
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
    if !physical_picture_sizes_match(&original.questions[first..end],&alternative,first,end){
        diagnostic["status"]="scaled-picture-cached-in-frozen-flow".into();return None;
    }
    let mut tail = arrange(&mut alternative, m, automatic);
    let next_entries = entries(&alternative);
    let (after_pages, _) = simulate(&alternative, &next_entries, m)?;
    let after = positions(&alternative, &next_entries)?;
    diagnostic["before_pages"]=json!(before_pages);diagnostic["after_pages"]=json!(after_pages);
    diagnostic["moved_later"]=json!(before.iter().filter(|(k,p)|after.get(k).is_none_or(|q|(0..2).any(|i|q[i]>p[i]))).map(|(k,_)|k+1).collect::<Vec<_>>());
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
