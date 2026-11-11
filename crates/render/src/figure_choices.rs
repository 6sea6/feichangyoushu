//! Bounded search over layout alternatives, using both reader budgets.
//! Search states contain cursors/costs/backlinks, never copies of a document.
use super::*;
use crate::{QuestionKind, ShortQuestionFlow, Table, TableCell};
use std::collections::{BTreeMap, HashMap, HashSet};
#[path="parallel_materials.rs"] mod parallel_materials;

const STATE_LIMIT: usize = 256;
const ARENA_LIMIT: usize = 131_072;
fn cell(content: Vec<Block>) -> TableCell {
    TableCell {
        content,
        column_span: 1,
        row_span: 1,
        header: false,
    }
}
#[derive(Clone)]
struct Parts {
    text: Vec<Block>,
    picture: Vec<Block>,
    width: f64,
}
fn picture_content(body: &[Block], out: &mut Vec<Block>) -> bool {
    for b in body {
        match b {
            Block::Figure { .. } | Block::Caption { .. } => out.push(b.clone()),
            Block::Table { value }
                if value.role == TableRole::Figures && value.caption.is_none() =>
            {
                for c in value.rows.iter().flatten() {
                    if c.row_span != 1 || !picture_content(&c.content, out) {
                        return false;
                    }
                }
            }
            _ => return false,
        }
    }
    true
}
fn text_allowed(body: &[Block]) -> bool {
    body.iter().all(|b| match b {
        Block::Paragraph { content } => !crate::short_flow::heading(content),
        Block::Formula { .. } => true,
        Block::Table { value } => value.role == TableRole::Options && value.caption.is_none() && !value.is_picture_options(),
        _ => false,
    })
}
fn parts(q: &ExportQuestion) -> Option<Parts> {
    let mut text = q.blocks.clone();
    // A free automatic diagram can precede the options. Keep the prose and
    // option order while exposing the same diagram to the normal candidates.
    let options=if matches!(text.last(),Some(Block::Table{value})if value.role==TableRole::Options&&value.caption.is_none()&&!value.is_picture_options()) {text.pop()}else{None};
    let mut picture = vec![];
    if let Some(Block::Table { value }) = text.last() {
        if value.role == TableRole::Layout
            && value.columns_mm.len() == 3
            && value.rows.len() == 1
            && value.rows[0].len() == 3
            && value.rows[0][1].content.is_empty()
            && value.rows[0]
                .iter()
                .all(|c| c.row_span == 1 && c.column_span == 1)
        {
            if !picture_content(&value.rows[0][2].content, &mut picture) {
                return None;
            }
            let left = value.rows[0][0].content.clone();
            text.pop();
            text.extend(left);
        } else if value.role == TableRole::Figures {
            if !picture_content(&[text.last()?.clone()], &mut picture) {
                return None;
            }
            text.pop();
        } else {
            return None;
        }
    } else {
        if matches!(text.last(), Some(Block::Caption { .. })) {
            picture.insert(0, text.pop()?);
        }
        if matches!(text.last(), Some(Block::Figure { .. })) {
            picture.insert(0, text.pop()?);
        } else {
            return None;
        }
    }
    text.extend(options);
    if !text_allowed(&text)
        || picture
            .iter()
            .filter(|b| matches!(b, Block::Figure { .. }))
            .count()
            != 1
    {
        return None;
    }
    let width = picture.iter().find_map(|b| {
        if let Block::Figure { value } = b {
            Some(value.width_mm)
        } else {
            None
        }
    })?;
    Some(Parts {
        text,
        picture,
        width,
    })
}
// A multi-picture neighbour is not a free shared-row candidate. It may keep
// its own existing vertical panel alongside a preceding tall automatic panel.
fn multi_side(q:&ExportQuestion)->Option<Parts>{
    if q.tail_policy!=crate::TailPolicy::AutoFigures{return None;}
    let [Block::Table{value}]=q.blocks.as_slice()else{return None;};
    if value.role!=TableRole::Layout||value.caption.is_some()||value.columns_mm.len()!=3||value.rows.len()!=1||value.rows[0].len()!=3||!value.rows[0][1].content.is_empty()||value.rows[0].iter().any(|c|c.row_span!=1||c.column_span!=1){return None;}
    let row=&value.rows[0];let mut flat=vec![];
    if !text_allowed(&row[0].content)||!picture_content(&row[2].content,&mut flat)||flat.iter().filter(|b|matches!(b,Block::Figure{..})).count()<2{return None;}
    Some(Parts{text:row[0].content.clone(),picture:row[2].content.clone(),width:value.columns_mm[2]})
}
#[derive(Clone)]
struct MultiParts{ text:Vec<Block>, items:Vec<Vec<Block>>, after:Vec<Block> }
fn panel_items(body:&[Block],items:&mut Vec<Vec<Block>>,after:&mut Vec<Block>,root:bool)->Option<()>{
    let mut at=0;
    while at<body.len(){
        match &body[at]{
            Block::Figure{..}=>{
                if !after.is_empty(){return None;}
                let mut item=vec![body[at].clone()];
                if matches!(body.get(at+1),Some(Block::Caption{..})){at+=1;item.push(body[at].clone());}
                items.push(item);
            }
            Block::Table{value} if value.role==TableRole::Figures&&value.caption.is_none()=>{
                if !after.is_empty(){return None;}
                for c in value.rows.iter().flatten(){
                    if c.row_span!=1||c.column_span!=1||c.header{return None;}
                    panel_items(&c.content,items,after,false)?;
                }
            }
            Block::Caption{..} if root=>after.push(body[at].clone()),
            _=>return None,
        }
        at+=1;
    }
    Some(())
}
fn multi_parts(q:&ExportQuestion)->Option<MultiParts>{
    if q.tail_policy!=crate::TailPolicy::AutoFigures||q.answer_lines>0||q.starts_new_page()||q.figure_group_start||q.figure_group_end{return None;}
    let(mut text,mut picture)=(q.blocks.clone(),vec![]);
    if let Some(Block::Table{value})=text.last().filter(|b|matches!(b,Block::Table{value} if value.role==TableRole::Layout)){
        if value.caption.is_some()||value.columns_mm.len()!=3||value.rows.len()!=1||value.rows[0].len()!=3||!value.rows[0][1].content.is_empty()||value.rows[0].iter().any(|c|c.column_span!=1||c.row_span!=1||c.header){return None;}
        picture=value.rows[0][2].content.clone();let left=value.rows[0][0].content.clone();text.pop();text.extend(left);
    }else{
        while matches!(text.last(),Some(Block::Figure{..}|Block::Caption{..}|Block::Table{value:Table{role:TableRole::Figures,..}})){picture.insert(0,text.pop()?);}
    }
    if text.is_empty()||!text_allowed(&text)||text.iter().any(|b|matches!(b,Block::Paragraph{content}if crate::solution_intro::section_heading(content))){return None;}
    let(mut items,mut after)=(vec![],vec![]);panel_items(&picture,&mut items,&mut after,true)?;
    (2..=4).contains(&items.len()).then_some(MultiParts{text,items,after})
}
fn item_width(item:&[Block])->f64{match &item[0]{Block::Figure{value}=>value.width_mm,_=>unreachable!()}}
fn standalone_row_allowed(width:f64,available:f64)->bool{width+1e-6>=0.6*available}
// Keep image/caption pairs and source order. At most four pictures yield only
// eight contiguous row partitions, all at original physical dimensions.
fn panel_rows(p:&MultiParts,mask:usize,available:f64)->Option<Vec<Block>>{
    let mut ranges=vec![];let mut first=0;
    for end in 1..=p.items.len(){if end==p.items.len()||mask&(1<<(end-1))!=0{ranges.push((first,end));first=end;}}
    let mut out=vec![];
    for(a,b)in ranges{
        let widths=p.items[a..b].iter().map(|i|item_width(i)).collect::<Vec<_>>();
        let used=widths.iter().sum::<f64>()+4.*(b-a-1)as f64;
        if used>available+1e-6{return None;}
        let spare=(available-used).max(0.)/(b-a)as f64;
        let(mut columns,mut row)=(vec![],vec![]);
        for(i,item)in p.items[a..b].iter().enumerate(){if i>0{columns.push(4.);row.push(cell(vec![]));}columns.push(widths[i]+spare);row.push(cell(item.clone()));}
        out.push(Block::Table{value:Table{role:TableRole::Figures,caption:None,columns_mm:columns,rows:vec![row]}});
    }
    out.extend(p.after.clone());Some(out)
}
#[derive(Clone,Copy)]
enum PanelPlacement{Below,Right,Options}
impl PanelPlacement{fn name(self)->&'static str{match self{Self::Below=>"pictures-row",Self::Right=>"pictures-right",Self::Options=>"options-pictures-right"}}}
fn panel_width(p:&MultiParts,mask:usize)->f64{
    let(mut row,mut widest)=(0f64,0f64);
    for(i,item)in p.items.iter().enumerate(){if row>0.{row+=4.;}row+=item_width(item);if i+1==p.items.len()||mask&(1<<i)!=0{widest=widest.max(row);row=0.;}}
    widest
}
fn panel_body(q:&ExportQuestion,p:&MultiParts,mask:usize,place:PanelPlacement,m:&impl PrintMetrics)->Option<Vec<Block>>{
    let widest=panel_width(p,mask);
    if matches!(place,PanelPlacement::Below){
        let mut first=0;
        for end in 1..=p.items.len(){if end==p.items.len()||mask&(1<<(end-1))!=0{
            if end-first==1&&!standalone_row_allowed(item_width(&p.items[first]),175.){return None;}first=end;
        }}
        let width=if q.kind==QuestionKind::Solution{widest}else{175.};
        let mut body=resize(&p.text,175.,m)?;body.extend(panel_rows(p,mask,width)?);return Some(body);
    }
    let left=175.-3.-widest;let minimum=if q.kind==QuestionKind::Solution{120.}else{90.};
    if left<minimum{return None;}
    let split=if matches!(place,PanelPlacement::Options){p.text.iter().position(|b|matches!(b,Block::Table{value}if value.role==TableRole::Options))?}else{0};
    if matches!(place,PanelPlacement::Options)&&!p.text[split..].iter().all(|b|matches!(b,Block::Table{value}if value.role==TableRole::Options)){return None;}
    let mut body=resize(&p.text[..split],175.,m)?;
    body.push(Block::Table{value:Table{role:TableRole::Layout,caption:None,columns_mm:vec![left,3.,widest],rows:vec![vec![cell(resize(&p.text[split..],left,m)?),cell(vec![]),cell(panel_rows(p,mask,widest)?)]]}});Some(body)
}
fn panel_forms(p:&MultiParts)->Vec<Form>{
    // Cache descriptors, not repeated PNG copies, for each legal partition.
    (0..1usize<<(p.items.len()-1)).flat_map(|mask|[PanelPlacement::Below,PanelPlacement::Right,PanelPlacement::Options].map(|place|Form::Panel{mask,place})).collect()
}
fn resize(body: &[Block], width: f64, metrics: &impl PrintMetrics) -> Option<Vec<Block>> {
    body.iter()
        .map(|b| match b {
            Block::Table { value } if value.role == TableRole::Options => Some(Block::Table {
                value: crate::short_flow::resize_options(value, width, metrics)?,
            }),
            _ => Some(b.clone()),
        })
        .collect()
}
#[derive(Clone)]
enum Form {
    Keep,
    Whole,
    Options,
    Below,
    Panel{mask:usize,place:PanelPlacement},
    ParallelMaterials{compact:bool},
    Shared(Vec<usize>),
    LinkedShared{owners:Vec<usize>,flow:Box<ShortQuestionFlow>},
    IndependentShared(Vec<usize>),
    Local(Box<ShortQuestionFlow>),
    Adjacent(Box<ShortQuestionFlow>),
    CompactText(Box<ShortQuestionFlow>),
}
impl Form {
    fn flow(&self)->Option<&ShortQuestionFlow>{match self{Self::Local(f)|Self::Adjacent(f)|Self::CompactText(f)|Self::LinkedShared{flow:f,..}=>Some(f),_=>None}}
    fn name(&self) -> &'static str {
        match self {
            Self::Keep => "existing-single",
            Self::CompactText(_) => "short-fill-pair",
            Self::Whole => "question-right",
            Self::Options => "options-right",
            Self::Below => "picture-below",
            Self::Panel{place,..}=>place.name(),
            Self::ParallelMaterials{compact:false}=>"parallel-materials",
            Self::ParallelMaterials{compact:true}=>"parallel-materials-inline-steps",
            Self::Shared(_) => "shared-row",
            Self::LinkedShared{..}=>"side-to-shared-row",
            Self::IndependentShared(_)=>"independent-side-and-shared-row",
            Self::Local(_) => "local-band",
            Self::Adjacent(_) => "adjacent-sides",
        }
    }
}
fn full_width_answer(blocks:&[Block])->bool{blocks.iter().any(|b|match b{
    Block::Paragraph{content}=>matches!(content.last(),Some(Inline::AnswerSlot{parentheses:Some(_),..}|Inline::AnswerSlot{right_align:Some(_),..})),
    Block::FlowBox{content,..}=>full_width_answer(content),_=>false,
})}
fn sparse_rows(blocks:&[Block],available:f64)->usize{
    fn images(bs:&[Block],out:&mut Vec<f64>){for b in bs{match b{
        Block::Figure{value}=>out.push(value.width_mm),
        Block::Table{value}=>for c in value.rows.iter().flatten(){images(&c.content,out)},_=>{}
    }}}
    blocks.iter().map(|b|match b{
        Block::Figure{value}=>usize::from(!standalone_row_allowed(value.width_mm,available)),
        Block::Table{value}if value.role==TableRole::Figures=>value.rows.iter().map(|row|{
            let mut widths=vec![];for c in row{images(&c.content,&mut widths);}
            if widths.len()==1{usize::from(!standalone_row_allowed(widths[0],available))}
            else if row.len()==1{sparse_rows(&row[0].content,available)}else{0}
        }).sum(),_=>0,
    }).sum()
}
fn completed_text(blocks:&[Block])->bool{blocks.last().is_some_and(|b|match b{
    Block::Paragraph{content}=>matches!(content.last(),Some(Inline::AnswerSlot{..})),
    Block::FlowBox{content,..}=>completed_text(content),
    Block::Table{value}if value.role==TableRole::Options=>true,
    Block::Table{value}if value.role==TableRole::QuestionStack=>value.rows.last().and_then(|r|r.first()).is_some_and(|c|completed_text(&c.content)),_=>false,
})}
// Penalise only the avoidable part of a text-side hole, beyond two body
// lines. This is separate from total occupied height and page-bottom blank.
pub(super) fn text_void(body:&[Block],office:bool,metrics:&impl PrintMetrics)->Option<f64>{
    let height=|bs:&[Block],width:f64|->Option<f64>{
        let units=page_tail::selection_blocks(bs,width,0,1.,office,metrics)?;
        let(mut h,mut gap)=(0.,0f64);
        for u in units{if u.page_break{return None;}if u.space{gap=gap.max(u.height);}else{h+=gap+u.height;gap=0.;}}
        Some(h)
    };
    let sample=[Inline::Text{text:"正文".into(),style:crate::TextStyle::Normal}];
    let allowance=2.*reader_lines(&sample,175.,10.5,&page_tail::Reader(metrics,office),false,office)?[0];
    let mut excess=0.;
    for b in body{if let Block::Table{value}=b{
        if matches!(value.role,TableRole::Layout|TableRole::ShortFlow|TableRole::FlowGrid)&&value.columns_mm.len()==3{
            let(mut left,mut right,mut complete)=(0.,0.,false);
            for row in value.grid().ok()?{
                let mut column=0usize;
                for slot in row{
                    let c=match slot{crate::model::GridCell::Start(c)=>c,crate::model::GridCell::Continuation{column_span}=>{column+=column_span as usize;continue;}};
                    let position=column;column+=c.column_span as usize;
                    if position==0{
                        // Empty grid rows only reserve the diagram's area.
                        let visible=c.content.iter().filter(|b|!matches!(b,Block::FlowBox{content,..}if content.is_empty())).cloned().collect::<Vec<_>>();
                        if !visible.is_empty(){left+=height(&visible,value.columns_mm[0])?;complete=completed_text(&visible);}
                    }else if position==2&&!c.content.is_empty(){right+=height(&c.content,value.columns_mm[2])?;}
                }
            }
            // At a completed prompt/options boundary, any residual panel
            // height enlarges the next question's normal gap. The two-line
            // allowance is for an internal text band that still continues.
            excess+=(right-left-if complete{0.}else{allowance}).max(0.);
        }else{for c in value.rows.iter().flatten(){excess+=text_void(&c.content,office,metrics)?;}}
    }}
    Some(excess)
}
#[derive(Clone)]
struct Step {
    unit: Unit,
    start: Option<usize>,
    pictures: Vec<usize>,
}
struct Variant {
    first: usize,
    end: usize,
    sections: Vec<usize>,
    form: Form,
    fixed: bool,
    baseline: bool,
    steps: [Vec<Step>; 2],
    // Only the borrowed prefix is atomic; the following shared row may turn
    // pages independently after its own prose has been emitted.
    borrowed_prefix_end: [Option<usize>; 2],
    independent_prefix:Option<[Vec<Unit>;2]>,
    height: [f64; 2],
    text_void: [f64; 2],
    recovered_answers:usize,
    sparse_rows:usize,
    short_owners:bool,
    solution_baseline:Option<[Vec<Unit>;2]>,
    joins_following: bool,
}
struct Factory<'a, M> {
    doc: &'a ExportDocument,
    parts: HashMap<usize, Parts>,
    multi:HashMap<usize,MultiParts>,
    units: HashMap<usize, usize>,
    sections: Vec<usize>,
    metrics: &'a M,
}
impl<M: PrintMetrics> Factory<'_, M> {
    fn materialize(&self,first:usize,end:usize,form:&Form,fixed:bool,baseline:bool)->Option<Vec<ExportQuestion>>{
        let mut questions=self.questions(first,end,form,fixed)?;
        if baseline{for(q,old)in questions.iter_mut().zip(&self.doc.questions[first..end]){q.keep_figure_group=old.keep_figure_group;}}
        Some(questions)
    }
    fn linked_shared(&self,first:usize,end:usize,owners:&[usize])->Option<Form>{
        if self.doc.teacher||owners.len()<2||owners.first().copied()!=Some(first+1){return None;}
        if self.doc.questions[first..end].iter().enumerate().any(|(offset,q)|
            q.kind==QuestionKind::Solution||!q.allow_neighbour_flow||q.tail_policy!=crate::TailPolicy::AutoFigures||q.answer_lines>0||q.starts_new_page()||!same_context(self.doc,first,first+offset)){return None;}
        // Materialise the proposed shared row before applying the existing
        // local-band algorithm. Its first prose question is now image-free;
        // all deferred pictures remain in their original shared-row order.
        let mut draft=self.doc.clone();
        let shared=self.questions(first+1,end,&Form::Shared(owners.to_vec()),false)?;
        draft.questions[first+1..end].clone_from_slice(&shared);
        draft.questions[first]=self.questions(first,first+1,&Form::Whole,false)?.remove(0);
        let flow=crate::short_flow::candidate_including(&draft,first,first,first+2,first+2,self.metrics)?;
        if flow.first!=first||flow.count!=2{return None;}
        Some(Form::LinkedShared{owners:owners.to_vec(),flow:Box::new(flow)})
    }
    fn adjacent(&self, first: usize) -> Option<ShortQuestionFlow> {
        if self.doc.teacher {
            return None;
        }
        let end = first.checked_add(2)?;
        if end > self.doc.questions.len() || !same_context(self.doc, first, first + 1) {
            return None;
        }
        let owners = &self.doc.questions[first..end];
        if owners.iter().any(|q| {
            q.kind == QuestionKind::Solution
                || !q.allow_neighbour_flow
                || q.answer_lines > 0
                || q.starts_new_page()
        }) {
            return None;
        }
        let neighbour=self.parts.get(&(first+1)).cloned().or_else(||multi_side(&owners[1]))?;
        let multi=!self.parts.contains_key(&(first+1));
        let parts = [self.parts.get(&first)?, &neighbour];
        let picture_width = parts.iter().map(|p| p.width).fold(0f64, f64::max);
        let width = 175. - 3. - picture_width;
        if picture_width > 80. || width < 90. {
            return None;
        }
        if multi{return self.prefix_neighbour(first,parts[0],parts[1],width);}
        let mut text = vec![];
        let mut pictures = vec![];
        let mut photo_heights = vec![];
        for (i, p) in parts.iter().enumerate() {
            if !matches!(p.picture.as_slice(),[Block::Figure{..},Block::Caption{..}]){return None;}
            photo_heights.push(crate::short_flow::picture_height(&p.picture)?);
            let mut q = owners[i].clone();
            q.blocks = resize(&p.text, width, self.metrics)?;
            let body = q.numbered_body_blocks(first + i + 1);
            // Unknown or over-wide atomic formulas keep their existing layout.
            height_mm(&body, width, self.metrics, true)?;
            text.push(body);
            pictures.push(Block::Table {
                value: Table {
                    role: TableRole::Figures,
                    caption: None,
                    columns_mm: vec![p.width],
                    rows: vec![vec![cell(p.picture.clone())]],
                },
            });
        }
        for conservative in [false, true] {
            let t0 = height_mm(&text[0], width, self.metrics, conservative)?;
            let t1 = height_mm(&text[1], width, self.metrics, conservative)?;
            let p0 = height_mm(
                &parts[0].picture,
                parts[0].width,
                self.metrics,
                conservative,
            )?;
            let p1 = height_mm(
                &parts[1].picture,
                parts[1].width,
                self.metrics,
                conservative,
            )?;
            let gap = 8. * PT_MM;
            let starts = [gap, gap + t0 + gap];
            let ends = [gap + t0, gap + t0 + gap + t1];
            let centers = [
                1. + photo_heights[0] / 2.,
                p0 + 2. + 1. + photo_heights[1]/2.,
            ];
            if (0..2).any(|i| centers[i] < starts[i] || centers[i] > ends[i]) {
                return None;
            }
            // Only address a visible text-side hole. Existing compact rows
            // and candidates whose reflow costs more retain their layout.
            if p0-t0 < 5.5 {
                return None;
            }
            let paired = (t0 + gap + t1).max(p0 + 2. + p1) + gap;
            let separate = p0.max(t0) + p1.max(t1) + 2. * gap;
            if paired > 80. || paired + 0.1 >= separate {
                return None;
            }
        }
        Some(ShortQuestionFlow {
            first,
            count: 2,
            owner_offset: 0,
            borrowed_above: 0,
            borrowed_below: 0,
            existing_space: false,
            prefix: vec![],
            suffix: vec![],
            table: Table {
                role: TableRole::ShortFlow,
                caption: None,
                columns_mm: vec![width, 3., picture_width],
                rows: vec![vec![
                    cell(vec![Block::Table {
                        value: Table {
                            role: TableRole::QuestionStack,
                            caption: None,
                            columns_mm: vec![width],
                            rows: text.into_iter().map(|body| vec![cell(body)]).collect(),
                        },
                    }]),
                    cell(vec![]),
                    cell(pictures),
                ]],
            },
        })
    }
    fn prefix_neighbour(&self,first:usize,owner:&Parts,next:&Parts,width:f64)->Option<ShortQuestionFlow>{
        let mut q=self.doc.questions[first].clone();q.blocks=resize(&owner.text,width,self.metrics)?;
        let own=q.numbered_body_blocks(first+1);
        let center=1.+crate::short_flow::picture_height(&owner.picture)?/2.;
        for conservative in [false,true]{
            let own_height=height_mm(&own,width,self.metrics,conservative)?;
            if center<8.*PT_MM||center>8.*PT_MM+own_height{return None;}
        }
        let original_width=175.-3.-next.width;
        q=self.doc.questions[first+1].clone();q.blocks=resize(&next.text,original_width,self.metrics)?;
        let next_body=q.numbered_body_blocks(first+2);
        let mut best:Option<((f64,f64,usize),ShortQuestionFlow)>=None;
        for cut in 1..next_body.len(){
            // Borrow whole reading paragraphs only. Options, formulas, data
            // and explicit headings are not split into unrelated fragments.
            if !next_body[..cut].iter().all(|b|matches!(b,Block::Paragraph{..})){break;}
            let prefix=resize(&next_body[..cut],width,self.metrics)?;
            let remainder=next_body[cut..].to_vec();
            let band=Table{role:TableRole::ShortFlow,caption:None,columns_mm:vec![width,3.,owner.width],rows:vec![vec![
                cell(vec![Block::Table{value:Table{role:TableRole::QuestionStack,caption:None,columns_mm:vec![width],rows:vec![vec![cell(own.clone())],vec![cell(prefix.clone())]]}}]),
                cell(vec![]),cell(owner.picture.clone()),
            ]]};
            let suffix=vec![Block::Table{value:Table{role:TableRole::Layout,caption:None,columns_mm:vec![original_width,3.,next.width],rows:vec![vec![cell(remainder),cell(vec![]),cell(next.picture.clone())]]}}];
            let mut body=vec![Block::Table{value:band.clone()}];body.extend(suffix.clone());
            let mut fits=true;let(mut weights,mut holes)=([0.;2],[0.;2]);
            for (mode,office) in [false,true].into_iter().enumerate(){
                let height=|bs:&[Block],w|->Option<f64>{
                    let us=page_tail::selection_blocks(bs,w,0,1.,office,self.metrics)?;let(mut h,mut gap)=(0.,0f64);
                    for u in us{if u.page_break{return None;}if u.space{gap=gap.max(u.height);}else{h+=gap+u.height;gap=0.;}}
                    Some(h+if office{gap}else{0.})
                };
                let gap=8.*PT_MM;
                let prose=height(&own,width)?;
                let picture=height(&owner.picture,owner.width)?;
                let sample=[Inline::Text{text:"正文".into(),style:crate::TextStyle::Normal}];
                let lines=reader_lines(&sample,175.,10.5,&page_tail::Reader(self.metrics,office),false,office)?[0];
                let filled=prose+gap+height(&prefix,width)?;
                let separate=height(&owner.picture,owner.width)?.max(prose)+height(&next_body,original_width)?.max(height(&next.picture,next.width)?)+2.*gap;
                let joined=height(&body,175.)?+gap;
                fits&=picture-prose>2.*lines&&filled>prose+lines&&joined+0.1<separate&&joined<=PAGE_HEIGHT-SAFE_BOTTOM;
                holes[mode]=text_void(&body,office,self.metrics)?;weights[mode]=joined+holes[mode];
            }
            if fits{
                // A larger borrowed prefix can merely transfer the blank to
                // the restored neighbour's panel. Compare the complete pair.
                let rank=(holes[0].max(holes[1]),weights[0].max(weights[1]),cut);
                if best.as_ref().is_none_or(|(old,_)|rank<*old){best=Some((rank,ShortQuestionFlow{first,count:2,owner_offset:0,borrowed_above:0,borrowed_below:1,existing_space:false,prefix:vec![],table:band,suffix}));}
            }
        }
        best.map(|(_,flow)|flow)
    }
    fn questions(
        &self,
        first: usize,
        end: usize,
        form: &Form,
        fixed: bool,
    ) -> Option<Vec<ExportQuestion>> {
        let mut result = self.doc.questions[first..end].to_vec();
        if !fixed {
            for q in &mut result {
                q.figure_group_start = false;
                q.figure_group_end = false;
                q.keep_figure_group = false;
            }
        }
        match form {
            Form::Keep | Form::Local(_) | Form::Adjacent(_) | Form::CompactText(_) => {}
            Form::LinkedShared{owners,flow}=>{
                let shared=self.questions(first+1,end,&Form::Shared(owners.clone()),false)?;
                result[1..].clone_from_slice(&shared);
                // The first shared prose question is emitted inside the band.
                // Start the remaining physical batch outside that band.
                result[1].figure_group_start=false;result[flow.count].figure_group_start=true;
                result[1].keep_figure_group=false;
            }
            Form::IndependentShared(owners)=>{
                result[0]=self.questions(first,first+1,&Form::Whole,false)?.remove(0);
                result[1..].clone_from_slice(&self.questions(first+1,end,&Form::Shared(owners.clone()),false)?);
            }
            Form::Panel{mask,place}=>result[0].blocks=panel_body(&result[0],self.multi.get(&first)?,*mask,*place,self.metrics)?,
            Form::ParallelMaterials{compact}=>result[0].blocks=parallel_materials::body(self.multi.get(&first)?,*compact)?,
            Form::Below=>{
                let p=self.parts.get(&first)?;if !standalone_row_allowed(p.width,175.){return None;}let mut body=resize(&p.text,175.,self.metrics)?;
                body.push(Block::Table{value:Table{role:TableRole::Figures,caption:None,columns_mm:vec![175.],rows:vec![vec![cell(p.picture.clone())]]}});result[0].blocks=body;
            }
            Form::Whole | Form::Options => {
                let p = self.parts.get(&first)?;
                let left_width = 175. - p.width - 3.;
                let split = if matches!(form, Form::Options) {
                    p.text.iter().position(
                        |b| matches!(b,Block::Table{value}if value.role==TableRole::Options),
                    )?
                } else {
                    0
                };
                // The 90mm prose limit applies when prose is narrowed. With
                // a full-width stem and only options beside the image, their
                // measured atomic widths decide feasibility instead. This
                // admits wide composites without shrinking their pixels or
                // forcing the stem into a narrow column.
                let options_only = matches!(form, Form::Options)
                    && p.text[split..]
                        .iter()
                        .all(|b| matches!(b,Block::Table{value}if value.role==TableRole::Options));
                let prose_min=if result[0].kind==QuestionKind::Solution{120.}else{90.};
                if left_width <= 4. || !options_only && (p.width > 80. || left_width < prose_min) {
                    return None;
                }
                let mut body = resize(&p.text[..split], 175., self.metrics)?;
                let left = resize(&p.text[split..], left_width, self.metrics)?;
                // Preserve the same atomic picture/caption panel as normal
                // preparation; flattening it loses the Word pagination unit.
                let panel = Block::Table {
                    value: Table {
                        role: TableRole::Figures,
                        caption: None,
                        columns_mm: vec![p.width],
                        rows: vec![vec![cell(p.picture.clone())]],
                    },
                };
                body.push(Block::Table {
                    value: Table {
                        role: TableRole::Layout,
                        caption: None,
                        columns_mm: vec![left_width, 3., p.width],
                        rows: vec![vec![cell(left), cell(vec![]), cell(vec![panel])]],
                    },
                });
                result[0].blocks = body;
            }
            Form::Shared(owners) => {
                let widths = owners
                    .iter()
                    .map(|i| self.parts.get(i).map(|p| p.width))
                    .collect::<Option<Vec<_>>>()?;
                let units = owners.iter().map(|i| self.units[i]).collect::<Vec<_>>();
                let columns = math_bank_core::print_rules::figure_size::spread_figure_columns_mm(
                    &widths, &units, 175.,
                )?;
                let mut row = vec![];
                let mut grid = vec![];
                for (i, owner) in owners.iter().enumerate() {
                    let p = &self.parts[owner];
                    result[*owner - first].blocks = resize(&p.text, 175., self.metrics)?;
                    if i > 0 {
                        grid.push(4.);
                        row.push(cell(vec![]));
                    }
                    grid.push(columns[i]);
                    row.push(cell(p.picture.clone()));
                }
                result[0].figure_group_start = true;
                result[0].keep_figure_group = true;
                result.last_mut()?.figure_group_end = true;
                result.last_mut()?.blocks.push(Block::Table {
                    value: Table {
                        role: TableRole::Figures,
                        caption: None,
                        columns_mm: grid,
                        rows: vec![row],
                    },
                });
            }
        }
        Some(result)
    }
    fn variant(
        &self,
        first: usize,
        end: usize,
        form: Form,
        fixed: bool,
        baseline: bool,
    ) -> Option<Variant> {
        let questions = self.materialize(first, end, &form, fixed, baseline)?;
        let mut profiles = [vec![], vec![]];
        let mut heights = [0., 0.];
        let linked=matches!(form,Form::LinkedShared{..});
        let flow=form.flow();
        let flow_join=!matches!(form,Form::CompactText(_))&&flow.is_some_and(|f|if linked{
            crate::short_flow::can_follow_parts(self.doc.teacher,f,&questions[f.owner_offset],questions.get(f.count))
        }else{crate::short_flow::can_follow_flow(self.doc,f)});
        let mut borrowed_prefix_end=[None;2];
        for conservative in [false, true] {
            let mut result = vec![];
            if let Some(flow) = flow {
                if matches!(form, Form::Adjacent(_)) {
                    result.push(Step {
                        unit: Unit::space(8. * PT_MM),
                        start: None,
                        pictures: vec![],
                    });
                }
                let units = page_tail::selection_blocks(
                    &crate::short_flow::body(
                        flow,
                        flow_join,
                    ),
                    175.,
                    0,
                    1.,
                    conservative,
                    self.metrics,
                )?;
                let owner = flow.first + flow.owner_offset;
                let mut started=false;
                for u in units {
                    let start=if linked&&u.figure{Some(first+1)}else if linked&&!started&&!u.space{Some(first)}else{None};
                    if !u.space&&!u.page_break{started=true;}
                    result.push(Step {
                        start,
                        pictures: if u.figure {
                            if matches!(form, Form::Adjacent(_)) {
                                vec![first, end - 1]
                            } else {
                                vec![owner]
                            }
                        } else {
                            vec![]
                        },
                        unit: u,
                    });
                }
                if linked{borrowed_prefix_end[usize::from(conservative)]=Some(result.len());}
            }
            if flow.is_none()||linked {
                for (offset, q) in questions.iter().enumerate() {
                    if linked&&offset<flow.unwrap().count{continue;}
                    let owner = first + offset;
                    if q.starts_new_page() {
                        result.push(Step {
                            unit: Unit::page_break(),
                            start: None,
                            pictures: vec![],
                        });
                    }
                    let mut started = false;
                    let leading=!(linked&&offset==flow.unwrap().count&&flow_join);
                    for u in page_tail::selection_question_body(q,owner+1,leading,conservative,self.metrics)? {
                        let start = (!started
                            && !u.space
                            && !u.page_break
                            && (self.parts.contains_key(&owner)||self.multi.contains_key(&owner)))
                        .then_some(owner);
                        if !u.space && !u.page_break {
                            started = true;
                        }
                        let pictures = if u.figure {
                            match &form {
                                Form::Shared(owners)|Form::LinkedShared{owners,..} => owners.clone(),
                                Form::IndependentShared(owners) if owner>first=>owners.clone(),
                                _ if self.parts.contains_key(&owner)||self.multi.contains_key(&owner) => vec![owner],
                                _ => vec![],
                            }
                        } else {
                            vec![]
                        };
                        result.push(Step {
                            unit: u,
                            start,
                            pictures,
                        });
                    }
                    if self.doc.teacher {
                        if let Some(answer) = q.answer.as_ref().filter(|a| a.reviewed) {
                            for u in page_tail::selection_blocks(
                                &answer.blocks,
                                175.,
                                0,
                                1.,
                                conservative,
                                self.metrics,
                            )? {
                                result.push(Step {
                                    unit: u,
                                    start: None,
                                    pictures: vec![],
                                });
                            }
                        }
                    } else if q.kind == QuestionKind::Solution && q.answer_lines > 0 {
                        result.extend((0..q.answer_lines).map(|_|Step{
                            unit:Unit::body(5.5,false),start:None,pictures:vec![],
                        }));
                    }
                }
            }
            // A free shared image row and the prose of all its owners are a
            // single reading unit. Price that exact contract during selection,
            // rather than adding it after selection and then disabling it when
            // later-page guards reject the change.
            let shared_start=match &form {
                _ if baseline&&!questions.iter().any(|q|q.keep_figure_group)=>None,
                Form::Shared(_)=>Some(0),
                Form::IndependentShared(owners)=>result.iter().position(|s|s.start==owners.first().copied()).map(|i|if i>0&&result[i-1].unit.space{i-1}else{i}),
                _=>None,
            };
            if let Some(start)=shared_start{
                let tail=result.split_off(start);
                let(mut leading,mut height,mut gap,mut pictures,mut started)=(0f64,0f64,0f64,0usize,false);
                let mut owners=vec![];let mut owner=None;
                for step in tail{
                    if step.unit.page_break{return None;}
                    owner=owner.or(step.start);owners.extend(step.pictures);
                    if step.unit.space{gap=gap.max(step.unit.height);}else{
                        if started{height+=gap;}else{leading=gap;started=true;}
                        height+=step.unit.height;gap=0.;pictures+=step.unit.pictures;
                    }
                }
                if height>PAGE_HEIGHT-SAFE_BOTTOM{return None;}
                result.extend([
                    Step{unit:Unit::space(leading),start:None,pictures:vec![]},
                    Step{unit:Unit::with_pictures(height,pictures),start:owner,pictures:owners},
                    Step{unit:Unit::space(gap),start:None,pictures:vec![]},
                ]);
            }
            let (mut occupied, mut gap) = (0., 0f64);
            for step in &result {
                if step.unit.space {
                    gap = gap.max(step.unit.height);
                } else {
                    occupied += gap + step.unit.height;
                    gap = 0.;
                }
            }
            heights[usize::from(conservative)] = occupied;
            profiles[usize::from(conservative)] = result;
        }
        let joins_following =
            matches!(&form,Form::Local(flow) if crate::short_flow::can_follow_flow(self.doc,flow));
        let mut holes=[0.,0.];
        for (mode,hole) in holes.iter_mut().enumerate(){
            *hole=match &form{
                Form::Local(flow)|Form::Adjacent(flow)=>text_void(&crate::short_flow::body(flow,false),mode==1,self.metrics)?,
                Form::LinkedShared{flow,..}=>text_void(&crate::short_flow::body(flow,flow_join),mode==1,self.metrics)?+questions[flow.count..].iter().map(|q|text_void(&q.blocks,mode==1,self.metrics)).collect::<Option<Vec<_>>>()?.iter().sum::<f64>(),
                _=>questions.iter().filter(|q|q.tail_policy==crate::TailPolicy::AutoFigures).map(|q|text_void(&q.blocks,mode==1,self.metrics)).collect::<Option<Vec<_>>>()?.iter().sum(),
            };
        }
        // Keep the existing priority limited to a terminal answer released
        // from a single-picture band. A below-row equivalent earns the same
        // credit; ordinary already-wide answers and multi-picture stems do
        // not gain a new priority over height or neighbour borrowing.
        let recovered_answers=match &form{
            Form::Local(f)=>usize::from(full_width_answer(&f.suffix)),
            Form::Below=>usize::from(crate::short_flow::candidate(self.doc,first,first,first+1,self.metrics).is_some_and(|f|full_width_answer(&f.suffix))),
            _=>0,
        };
        let solution_baseline=if self.doc.questions[first].kind==QuestionKind::Solution&&matches!(form,Form::Panel{..}){
            Some([page_tail::selection_question_body(&self.doc.questions[first],first+1,true,false,self.metrics)?,page_tail::selection_question_body(&self.doc.questions[first],first+1,true,true,self.metrics)?])
        }else{None};
        let sparse_rows=if self.doc.teacher{0}else{questions.iter().filter(|q|q.kind!=QuestionKind::Solution&&q.tail_policy==crate::TailPolicy::AutoFigures).map(|q|sparse_rows(&q.blocks,175.)).sum()};
        let independent_prefix=if linked{
            let independent=self.questions(first,first+1,&Form::Whole,false)?.remove(0);
            Some([page_tail::selection_question_body(&independent,first+1,true,false,self.metrics)?,page_tail::selection_question_body(&independent,first+1,true,true,self.metrics)?])
        }else{None};
        Some(Variant {
            first,
            end,
            sections: self.sections[first..end].to_vec(),
            form,
            fixed,
            baseline,
            steps: profiles,
            borrowed_prefix_end,
            independent_prefix,
            height: heights,
            text_void:holes,
            recovered_answers,
            sparse_rows,
            short_owners:questions.iter().all(|q|q.kind!=QuestionKind::Solution&&q.answer_lines==0&&q.tail_policy==crate::TailPolicy::AutoFigures),
            solution_baseline,
            joins_following,
        })
    }
}
#[derive(Clone, Copy, Default)]
struct SectionCost {
    separated: usize,
    shared: usize,
}
#[derive(Clone, Default)]
struct Cost {
    separated: [usize; 2],
    possible_separated: usize,
    short_separated:usize,
    shared_owners: usize,
    sections: BTreeMap<usize, SectionCost>,
    height: [f64; 2],
    blank: [f64; 2],
    text_void: [f64; 2],
    /// A terminal answer outside the picture band must use the recovered line
    /// width. Page and picture-ownership safety still take precedence.
    width_recoveries: usize,
    sparse_rows:usize,
    borrowed_questions:usize,
    changes: usize,
}
impl Cost {
    fn preferred_shared(&self) -> usize {
        self.sections
            .values()
            .filter(|s| s.separated > 0)
            .map(|s| s.shared)
            .sum()
    }
}
#[derive(Clone)]
struct State {
    cursor: [Cursor; 2],
    cost: Cost,
    previous: Option<usize>,
    variant: Option<usize>,
    after_flow: bool,
    pictures: [usize;2],
}
#[cfg(test)]
fn apply(state: &State, v: &Variant) -> Option<State> {
    apply_with_page_guard(state,v,true)
}
#[cfg(test)]
fn apply_with_page_guard(state: &State, v: &Variant, enforce_page_guard:bool) -> Option<State> {
    apply_with_picture_guard(state,v,enforce_page_guard,None,None)
}
fn apply_with_picture_guard(state:&State,v:&Variant,enforce_page_guard:bool,limits:Option<&[Vec<usize>;2]>,mut record:Option<&mut [Vec<usize>;2]>)->Option<State>{
    let mut next = state.clone();
    // The two readers are uncertainty bounds, not independent opportunities to
    // earn layout credit. Count each at-risk picture owner once if either
    // budget separates it. A looser prefix must not win just by moving the
    // stem to the next page in one estimate while another still splits it.
    let mut possible_separated = HashSet::new();
    let(mut before_solution,mut after_solution)=([0;2],[0;2]);
    if let Some(baseline)=&v.solution_baseline{for mode in 0..2{let mut c=state.cursor[mode];before_solution[mode]=c.advance(&baseline[mode])?.into_iter().max().unwrap_or(0);}}
    for profile in 0..2 {
        next.cost.text_void[profile]+=v.text_void[profile];
        let initial = next.cursor[profile].page;
        let mut starts = HashMap::new();
        for (index, s) in v.steps[profile].iter().enumerate() {
            let before = next.cursor[profile];
            let mut unit = s.unit;
            if state.after_flow
                && !matches!(v.form, Form::Local(_) | Form::Adjacent(_))
                && index == 0
                && unit.space
            {
                unit.height = 0.;
            }
            next.cursor[profile].advance(&[unit])?;
            let after = next.cursor[profile];
            if enforce_page_guard&&v.borrowed_prefix_end[profile]==Some(index+1)&&after.page!=initial{
                let mut independent=state.cursor[profile];
                if v.independent_prefix.as_ref().is_some_and(|units|independent.advance(&units[profile]).is_some()&&independent.page==initial){return None;}
            }
            let end=next.pictures[profile]+unit.pictures;
            if let Some(limits)=limits{
                let bound=limits[profile].get(next.pictures[profile]..end)?;
                if bound.iter().any(|p|after.page>*p){return None;}
            }
            if let Some(pages)=record.as_mut(){pages[profile].extend(std::iter::repeat_n(after.page,unit.pictures));}
            next.pictures[profile]=end;
            if before.page == after.page {
                next.cost.height[profile] += (after.used - before.used).max(0.);
            } else {
                next.cost.height[profile] += after.used;
                next.cost.blank[profile] += (PAGE_HEIGHT - before.used).max(0.);
            }
            if let Some(owner) = s.start {
                starts.entry(owner).or_insert(after.page);
            }
            for owner in &s.pictures {
                if v.solution_baseline.is_some(){after_solution[profile]=after_solution[profile].max(after.page);}
                if starts.get(owner).is_some_and(|p| *p != after.page) {
                    next.cost.separated[profile] += 1;
                    possible_separated.insert(*owner);
                }
            }
        }
        // Existing local borrowing keeps its two-profile current-page guard.
        // The new atomic pair must fit on the natural current page. Baseline
        // allowance in both profiles still bounds the complete-document result;
        // conservative leading may project this whole pair onto the next page.
        if enforce_page_guard&&(matches!(v.form, Form::Local(_)) || matches!(&v.form, Form::Adjacent(flow) if profile==0||!flow.suffix.is_empty()))
            && next.cursor[profile].page != initial
        {
            return None;
        }
    }
    if !v.baseline&&matches!(v.form,Form::Shared(_)|Form::IndependentShared(_)|Form::LinkedShared{..})&&!possible_separated.is_empty(){return None;}
    if v.solution_baseline.is_some()&&((0..2).any(|i|after_solution[i]>before_solution[i])||!(0..2).any(|i|after_solution[i]<before_solution[i])){return None;}
    next.cost.possible_separated += possible_separated.len();
    if v.short_owners{next.cost.short_separated+=possible_separated.len();}
    for owner in possible_separated {
        next.cost
            .sections
            .entry(v.sections[owner - v.first])
            .or_default()
            .separated += 1;
    }
    if let Form::Shared(owners)|Form::LinkedShared{owners,..}|Form::IndependentShared(owners) = &v.form {
        next.cost.shared_owners += owners.len();
        for owner in owners {
            next.cost
                .sections
                .entry(v.sections[owner - v.first])
                .or_default()
                .shared += 1;
        }
    }
    next.cost.width_recoveries+=v.recovered_answers;
    next.cost.sparse_rows+=if v.form.flow().is_some(){0}else{v.sparse_rows};
    next.cost.borrowed_questions+=match &v.form{Form::Local(f)=>f.borrowed_above+f.borrowed_below,Form::Adjacent(f)|Form::LinkedShared{flow:f,..}=>(f.borrowed_above+f.borrowed_below).max(1),_=>0};
    next.cost.changes += usize::from(!v.baseline);
    next.after_flow = v.joins_following;
    Some(next)
}
fn selection_step(state:&State,v:&Variant,limits:&[Vec<usize>;2],repair_first:Option<usize>)->Option<State>{
    apply_with_picture_guard(state,v,true,Some(limits),None).or_else(||{
        // Only a second pass repairing an invalid baseline can reopen its
        // downstream image-page bounds. Every reopened prefix must be free of
        // separation; borrowing guards and complete-document page caps remain.
        if state.cost.possible_separated>0||repair_first.is_none_or(|first|v.first<first){return None;}
        apply_with_picture_guard(state,v,true,None,None).filter(|s|s.cost.possible_separated==0)
    })
}
fn compare(a: &State, b: &State) -> std::cmp::Ordering {
    a.cursor[1]
        .page
        .cmp(&b.cursor[1].page)
        .then(a.cursor[0].page.cmp(&b.cursor[0].page))
        .then(a.cost.possible_separated.cmp(&b.cost.possible_separated))
        .then(a.cost.sparse_rows.cmp(&b.cost.sparse_rows))
        .then_with(|| b.cost.preferred_shared().cmp(&a.cost.preferred_shared()))
        .then(b.cost.width_recoveries.cmp(&a.cost.width_recoveries))
        // Avoid a small local hole at the cost of a much taller whole paper.
        .then_with(|| {
            let weighted=|cost:&Cost|(cost.height[0]+cost.text_void[0]).max(cost.height[1]+cost.text_void[1]);
            weighted(&a.cost).total_cmp(&weighted(&b.cost))
        })
        .then(a.cost.borrowed_questions.cmp(&b.cost.borrowed_questions))
        .then(
            a.cost.height[0]
                .max(a.cost.height[1])
                .total_cmp(&b.cost.height[0].max(b.cost.height[1])),
        )
        .then(
            a.cost.blank[0]
                .max(a.cost.blank[1])
                .total_cmp(&b.cost.blank[0].max(b.cost.blank[1])),
        )
        .then(a.cost.changes.cmp(&b.cost.changes))
}
fn same_cursor(a: Cursor, b: Cursor) -> bool {
    // Free space is part of the future cost: an earlier cursor can leave MORE
    // unused space at the next forced/page break. It is not a dominance proof.
    // Equal cursors guarantee identical pagination for every common suffix.
    a.page == b.page && a.used == b.used && a.space == b.space && a.known == b.known
}
fn dominates(a: &State, b: &State) -> bool {
    a.after_flow == b.after_flow
        && a.pictures==b.pictures
        && a.cost.possible_separated <= b.cost.possible_separated
        && a.cost.sparse_rows<=b.cost.sparse_rows
        && a.cost.width_recoveries >= b.cost.width_recoveries
        && a.cost.borrowed_questions<=b.cost.borrowed_questions
        // A common suffix can activate a section's shared-row preference.
        // Keep its two components separate during prefix dominance, and do
        // not let a risk in one semantic section reflow an unrelated section.
        && a.cost.sections.keys().chain(b.cost.sections.keys()).all(|key| {
            let a = a.cost.sections.get(key).copied().unwrap_or_default();
            let b = b.cost.sections.get(key).copied().unwrap_or_default();
            a.separated <= b.separated && a.shared >= b.shared
        })
        && (0..2).all(|i| {
            same_cursor(a.cursor[i], b.cursor[i])
                && a.cost.height[i] <= b.cost.height[i]
                && a.cost.blank[i] <= b.cost.blank[i]
                && a.cost.text_void[i]<=b.cost.text_void[i]
        })
        && a.cost.changes <= b.cost.changes
}
fn initial(document: &ExportDocument, metrics: &impl PrintMetrics) -> Option<State> {
    let mut state = State {
        cursor: [Cursor {
            page: 1,
            used: 0.,
            space: 0.,
            known: true,
        }; 2],
        cost: Cost::default(),
        previous: None,
        variant: None,
        after_flow: false,
        pictures:[0;2],
    };
    let physical=page_tail::initial(document,metrics)?;
    state.cursor=[physical[1],physical[0]];
    Some(state)
}
fn groups(document: &ExportDocument) -> Vec<(usize, usize)> {
    let mut result = vec![];
    let mut first = None;
    for (i, q) in document.questions.iter().enumerate() {
        if q.figure_group_start {
            first = Some(i);
        }
        if q.figure_group_end
            && let Some(start) = first.take()
        {
            result.push((start, i + 1));
        }
    }
    result
}
fn same_context(document: &ExportDocument, a: usize, b: usize) -> bool {
    let x = &document.questions[a];
    let y = &document.questions[b];
    x.kind == y.kind && x.flow_context == y.flow_context
}
fn compact_text_pair(d:&ExportDocument,first:usize,m:&impl PrintMetrics)->Option<ShortQuestionFlow>{
    let qs=d.questions.get(first..first+2)?;
    if d.teacher||!same_context(d,first,first+1)||qs.iter().any(|q|q.kind!=QuestionKind::Fill||q.tail_policy!=crate::TailPolicy::AutoFigures||!q.allow_neighbour_flow||q.answer_lines>0||q.starts_new_page()||q.figure_group_start||q.figure_group_end||q.number_embedded||!matches!(q.blocks.as_slice(),[Block::Paragraph{..}])||!text_allowed(&q.blocks)){return None;}
    let mut contents=vec![];
    for (offset,q)in qs.iter().enumerate(){
        let body=q.numbered_body_blocks(first+offset+1);
        let [Block::Paragraph{content}]=body.as_slice()else{return None;};
        let mut height=0f64;
        for office in [false,true]{
            // Paragraph pagination units can contain up to three lines. Count
            // actual lines, reserving 1mm for reader width rounding instead.
            let lines=reader_lines(content,84.5,10.5,&page_tail::Reader(m,office),false,office)?;
            if lines.len()!=1{return None;}height=height.max(lines[0]);
        }
        contents.push(vec![Block::FlowBox{content:body,height_mm:height,gap_before_mm:8.*PT_MM}]);
    }
    Some(ShortQuestionFlow{first,count:2,owner_offset:0,borrowed_above:0,borrowed_below:0,existing_space:true,prefix:vec![],suffix:vec![],table:Table{role:TableRole::FlowGrid,caption:None,columns_mm:vec![85.5,4.,85.5],rows:vec![vec![cell(contents.remove(0)),cell(vec![]),cell(contents.remove(0))]]}})
}
fn plain(q: &ExportQuestion) -> bool {
    q.allow_neighbour_flow && !q.starts_new_page() && q.answer_lines == 0 && text_allowed(&q.blocks)
}
fn score(s: &State) -> Value {
    json!({"pages":{"natural":s.cursor[0].page,"conservative":s.cursor[1].page},"separated_figures":s.cost.separated,"possible_separated_figures":s.cost.possible_separated,"possible_separated_short_figures":s.cost.short_separated,"shared_row_owners":s.cost.shared_owners,"preferred_shared_row_owners":s.cost.preferred_shared(),"section_costs":s.cost.sections.iter().map(|(section,c)|json!({"section":section,"possible_separated":c.separated,"shared_owners":c.shared})).collect::<Vec<_>>(),"occupied_height_mm":s.cost.height,"nonfinal_blank_mm":s.cost.blank,"excess_text_blank_mm":s.cost.text_void,"width_recoveries":s.cost.width_recoveries,"sparse_single_rows":s.cost.sparse_rows,"borrowed_questions":s.cost.borrowed_questions,"changes":s.cost.changes})
}
fn commit(document: &mut ExportDocument, factory: &Factory<'_, impl PrintMetrics>, v: &Variant) {
    let questions = factory
        .materialize(v.first, v.end, &v.form, v.fixed, v.baseline)
        .expect("previously measured candidate");
    document.questions[v.first..v.end].clone_from_slice(&questions);
    if let Some(flow) = v.form.flow() {
        document.short_flows.push(flow.clone());
    }
}
pub(super) fn page_row_candidate(d:&ExportDocument,original:&ExportDocument,first:usize,end:usize,m:&impl PrintMetrics)->Option<(ExportDocument,u8)> {
    if !(2..=4).contains(&(end-first))||d.teacher{return None;}
    // Reopen complete physical structures from the immutable automatic input.
    // A new row may overlap an earlier row/band, but cannot leave half of it
    // behind with pictures that now belong to a different reading sequence.
    let(mut start,mut stop)=(first,end);
    loop {
        let previous=(start,stop);
        for f in &d.short_flows{if f.first<stop&&f.first+f.count>start{start=start.min(f.first);stop=stop.max(f.first+f.count);}}
        let mut at=0;
        while at<d.questions.len(){let mut next=at+1;if d.questions[at].figure_group_start{while next<d.questions.len()&&!d.questions[next-1].figure_group_end{next+=1;}}
            if at<stop&&next>start{start=start.min(at);stop=stop.max(next);}at=next;
        }
        if previous==(start,stop){break;}
    }
    // Existing bands contain at most four owners; keep the reopened window
    // bounded even when several adjacent structures intersect a proposed row.
    if stop-start>8{return None;}
    let units=original.auto_figures.iter().map(|a|(a.question,a.horizontal_units)).collect::<HashMap<_,_>>();
    let mut candidate=d.clone();let mut part_map=HashMap::new();
    for i in start..stop {
        let current=&d.questions[i];let q=&original.questions[i];
        if !current.allow_neighbour_flow||current.tail_policy!=crate::TailPolicy::AutoFigures||current.kind==QuestionKind::Solution||current.answer_lines>0||current.starts_new_page()||!same_context(d,first,i){return None;}
        let mut restored=q.clone();restored.figure_group_start=false;restored.figure_group_end=false;restored.keep_figure_group=false;restored.trim_figure_tail=false;
        restored.spacing_reduction=current.spacing_reduction;restored.compact_spacing=current.compact_spacing;
        if units.contains_key(&i){part_map.insert(i,parts(&restored)?);}else if first<=i&&i<end{return None;}
        candidate.questions[i]=restored;
    }
    candidate.short_flows.retain(|f|f.first>=stop||f.first+f.count<=start);
    let factory=Factory{doc:&candidate,parts:part_map,multi:HashMap::new(),units,sections:vec![0;d.questions.len()],metrics:m};
    let qs=factory.questions(first,end,&Form::Shared((first..end).collect()),false)?;
    let mut restored=vec![];
    for i in start..stop{if i<first||i>=end{restored.push((i,factory.questions(i,i+1,if factory.parts.contains_key(&i){&Form::Whole}else{&Form::Keep},false)?.remove(0)));}}
    candidate.questions[first..end].clone_from_slice(&qs);
    for(i,q)in restored{candidate.questions[i]=q;}
    Some((candidate,MAX_AUTO_PICTURE_SCALE))
}

/// Reopen a complete automatic group at the page boundary. Each owner gets
/// its original diagram and caption in its own reading unit.
pub(super) fn page_side_candidate(
    document: &ExportDocument,
    original: &ExportDocument,
    first: usize,
    end: usize,
    metrics: &impl PrintMetrics,
) -> Option<ExportDocument> {
    page_side_candidate_with_form(document, original, first, end, metrics, Form::Whole)
}

pub(super) fn page_options_side_candidate(
    document: &ExportDocument,
    original: &ExportDocument,
    first: usize,
    end: usize,
    metrics: &impl PrintMetrics,
) -> Option<ExportDocument> {
    page_side_candidate_with_form(document, original, first, end, metrics, Form::Options)
}

fn page_side_candidate_with_form(
    document: &ExportDocument,
    original: &ExportDocument,
    first: usize,
    end: usize,
    metrics: &impl PrintMetrics,
    side_form: Form,
) -> Option<ExportDocument> {
    if document.teacher || !(1..=4).contains(&(end - first))
        || document.short_flows.iter().any(|flow| flow.first < end && flow.first + flow.count > first)
    {
        return None;
    }
    let units = original.auto_figures.iter().map(|a| (a.question, a.horizontal_units)).collect::<HashMap<_, _>>();
    if !units.contains_key(&first) {
        return None;
    }
    let mut candidate = document.clone();
    let mut part_map = HashMap::new();
    for index in first..end {
        let current = &document.questions[index];
        if !current.allow_neighbour_flow || current.kind == QuestionKind::Solution
            || current.tail_policy != crate::TailPolicy::AutoFigures || current.answer_lines != 0
            || current.starts_new_page() || !same_context(document, first, index)
        {
            return None;
        }
        let mut restored = original.questions[index].clone();
        restored.spacing_reduction = current.spacing_reduction;
        restored.compact_spacing = current.compact_spacing;
        restored.trim_figure_tail = false;
        if units.contains_key(&index) {
            part_map.insert(index, parts(&restored)?);
        } else if !plain(&restored) {
            return None;
        }
        candidate.questions[index] = restored;
    }
    let factory = Factory {
        doc: &candidate, parts: part_map, multi: HashMap::new(), units,
        sections: vec![0; document.questions.len()], metrics,
    };
    let mut questions = Vec::with_capacity(end - first);
    for index in first..end {
        let form = if factory.parts.contains_key(&index) { &side_form } else { &Form::Keep };
        questions.extend(factory.questions(index, index + 1, form, false)?);
    }
    candidate.questions[first..end].clone_from_slice(&questions);
    Some(candidate)
}
fn earlier_pictures_without_regression(before:&([usize;2],[Vec<usize>;2]),after:&([usize;2],[Vec<usize>;2]))->bool{
    (0..2).all(|mode|after.0[mode]<=before.0[mode]
        &&after.1[mode].len()==before.1[mode].len()
        &&after.1[mode].iter().zip(&before.1[mode]).all(|(a,b)|a<=b))
        &&(0..2).any(|mode|after.1[mode].iter().zip(&before.1[mode]).any(|(a,b)|a<b))
}

pub(super) fn recover_solutions(document:&mut ExportDocument,metrics:&impl PrintMetrics)->Value{
    let mut adjustments=vec![];
    if document.teacher{return json!({"adjustments":adjustments});}
    for owner in 0..document.questions.len(){
        let q=&document.questions[owner];
        if q.kind!=QuestionKind::Solution||q.tail_policy!=crate::TailPolicy::AutoFigures||q.answer_lines>0||q.spacing_reduction>0||q.compact_spacing||q.starts_new_page(){continue;}
        if !page_tail::separated_question(document,owner,metrics).unwrap_or(false){continue;}
        let Some(p)=parts(q).filter(|p|!p.text.is_empty()&&175.-3.-p.width>=120.)else{continue;};
        let factory=Factory{doc:document,parts:HashMap::from([(owner,p)]),multi:HashMap::new(),units:HashMap::new(),sections:vec![0;document.questions.len()],metrics};
        let Some(mut changed)=factory.questions(owner,owner+1,&Form::Whole,false)else{continue;};
        let Some((before_pages,before_pictures))=page_tail::selection_picture_pages(document,metrics)else{continue;};
        let mut candidate=document.clone();candidate.questions[owner]=changed.remove(0);
        if page_tail::separated_question(&candidate,owner,metrics)!=Some(false){continue;}
        let Some((pages,pictures))=page_tail::selection_picture_pages(&candidate,metrics)else{continue;};
        if (0..2).any(|i|pages[i]>before_pages[i]||pictures[i].len()!=before_pictures[i].len()||pictures[i].iter().zip(&before_pictures[i]).any(|(a,b)|a>b)){continue;}
        *document=candidate;adjustments.push(json!({"question":owner+1,"layout":"question-right","pages_before":before_pages,"pages_after":pages,"outside_scope":"retained selected layout"}));
    }
    json!({"adjustments":adjustments})
}
pub(super) fn select(document: &mut ExportDocument, metrics: &impl PrintMetrics) -> Option<Value> {
    select_with_limit(document, metrics, STATE_LIMIT)
}
fn select_with_limit(
    document: &mut ExportDocument,
    metrics: &impl PrintMetrics,
    limit: usize,
) -> Option<Value> {
    select_reporting(document,metrics,limit,None,&mut |_,_|{})
}
pub(super) fn select_with_progress(document:&mut ExportDocument,metrics:&impl PrintMetrics,progress:&mut dyn FnMut(usize,usize))->Option<Value>{
    select_reporting(document,metrics,STATE_LIMIT,None,progress)
}
pub(super) fn select_scope(document:&mut ExportDocument,metrics:&impl PrintMetrics,first:usize,end:usize)->Option<Value>{select_reporting(document,metrics,STATE_LIMIT,Some((first,end)),&mut|_,_|{})}
pub(super) fn rebuild_pair(document:&ExportDocument,flow:&ShortQuestionFlow,metrics:&impl PrintMetrics)->Option<ShortQuestionFlow>{
    let factory=Factory{doc:document,parts:document.questions.iter().enumerate().filter_map(|(i,q)|parts(q).map(|p|(i,p))).collect(),multi:HashMap::new(),units:HashMap::new(),sections:vec![0;document.questions.len()],metrics};
    factory.adjacent(flow.first)
}
fn select_reporting(document:&mut ExportDocument,metrics:&impl PrintMetrics,limit:usize,scope:Option<(usize,usize)>,progress:&mut dyn FnMut(usize,usize))->Option<Value>{
    select_reporting_mode(document,metrics,limit,scope,progress,false)
}
fn select_reporting_mode(document:&mut ExportDocument,metrics:&impl PrintMetrics,limit:usize,scope:Option<(usize,usize)>,progress:&mut dyn FnMut(usize,usize),repair:bool)->Option<Value>{
    if document.figure_choices_done{return None;}
    let original=document.clone();
    let multi=if original.teacher{HashMap::new()}else{original.questions.iter().enumerate().filter_map(|(i,q)|{
        if scope.is_some_and(|(first,end)|i<first||i>=end){return None;}
        let p=multi_parts(q)?;
        if q.kind==QuestionKind::Solution&&page_tail::separated_question(&original,i,metrics)!=Some(true){return None;}
        Some((i,p))
    }).collect::<HashMap<_,_>>()};
    if original.auto_figures.is_empty()&&multi.is_empty()&&!(0..original.questions.len().saturating_sub(1)).any(|i|compact_text_pair(&original,i,metrics).is_some()){return None;}
    let part_map=original.auto_figures.iter().filter(|a|scope.is_none_or(|(first,end)|a.question>=first&&a.question<end)).filter_map(|a|parts(&original.questions[a.question]).map(|p|(a.question,p))).collect::<HashMap<_,_>>();
    let units = original
        .auto_figures
        .iter()
        .map(|a| (a.question, a.horizontal_units))
        .collect::<HashMap<_, _>>();
    let mut section = 0;
    let sections = (0..original.questions.len())
        .map(|i| {
            if i > 0 && !same_context(&original, i - 1, i) {
                section += 1;
            }
            section
        })
        .collect();
    let factory = Factory {
        doc: &original,
        parts: part_map,
        multi,
        units,
        sections,
        metrics,
    };
    let baseline_groups = groups(&original);
    let mut baseline = original.clone();
    baseline.auto_figures.clear();
    baseline.figure_choices_done = true;
    let mut base_forms = BTreeMap::new();
    let mut blocked = vec![false; original.questions.len()];
    if let Some((first,end))=scope{blocked[..first].fill(true);blocked[end..].fill(true);}
    for (first, end) in &baseline_groups {
        if (*first..*end).any(|i|factory.units.contains_key(&i)&&!factory.parts.contains_key(&i)){
            blocked[*first..*end].fill(true);
            base_forms.insert(*first,(*end,Form::Keep,true));
            continue;
        }
        let owners = (*first..*end)
            .filter(|i| factory.parts.contains_key(i))
            .collect::<Vec<_>>();
        if owners.len() >= 2 {
            let form = Form::Shared(owners);
            if let Some(q) = factory.materialize(*first, *end, &form, false, true) {
                baseline.questions[*first..*end].clone_from_slice(&q);
                base_forms.insert(*first, (*end, form, false));
            }
            if !(*first..*end)
                .all(|i| factory.parts.contains_key(&i) || plain(&original.questions[i]))
            {
                for b in &mut blocked[*first..*end] {
                    *b = true;
                }
            }
        } else {
            for b in &mut blocked[*first..*end] {
                *b = true;
            }
            base_forms.insert(*first, (*end, Form::Keep, true));
        }
    }
    if scope.is_none(){crate::short_flow::arrange(&mut baseline, metrics);}
    for flow in &baseline.short_flows {
        base_forms.insert(
            flow.first,
            (
                flow.first + flow.count,
                Form::Local(Box::new(flow.clone())),
                false,
            ),
        );
    }
    let fallback = |document: &mut ExportDocument, reason: &str, extra: Value| {
        *document = baseline.clone();
        json!({"status":"baseline-fallback","reason":reason,"details":extra})
    };
    if limit==0{return Some(fallback(document,"state-budget-disabled",json!({})));}
    // Unsupported automatic structures are local barriers. Their measured
    // keep edge remains, without disabling choices elsewhere in the paper.
    let protected_geometry=original.auto_figures.iter().filter(|a|scope.is_none_or(|(first,end)|a.question>=first&&a.question<end)&&!factory.parts.contains_key(&a.question)).map(|a|a.question).collect::<Vec<_>>();
    for &owner in &protected_geometry{blocked[owner]=true;}
    let Some(start_state) = initial(&original, metrics) else {
        return Some(fallback(document, "unknown-header-metrics", json!({})));
    };
    let n = original.questions.len();
    let mut variants = Vec::<Variant>::new();
    let mut edges = vec![vec![]; n];
    let mut base_path = vec![];
    let mut at = 0;
    while at < n {
        let (end, form, fixed) =
            base_forms
                .get(&at)
                .cloned()
                .unwrap_or((at + 1, Form::Keep, false));
        let Some(v) = factory.variant(at, end, form, fixed, true) else {
            return Some(fallback(
                document,
                "unknown-baseline-metrics",
                json!({"first_question":at+1}),
            ));
        };
        let id = variants.len();
        edges[at].push(id);
        variants.push(v);
        base_path.push(id);
        at = end;
    }
    let mut base_score = start_state.clone();
    let mut picture_limits:[Vec<usize>;2]=[vec![],vec![]];
    let mut first_bad=None;
    for id in &base_path {
        // Measure the legacy baseline as it would naturally paginate. A bad
        // borrowed baseline is an upper bound, not a reason to abort the search
        // before the independent alternatives have been considered.
        let Some(next) = apply_with_picture_guard(&base_score, &variants[*id],false,None,Some(&mut picture_limits)) else {
            return Some(fallback(
                document,
                "unknown-baseline-pagination",
                json!({"first_question":variants[*id].first+1}),
            ));
        };
        if next.cost.short_separated>base_score.cost.short_separated{first_bad.get_or_insert(variants[*id].first);}
        base_score = next;
    }
    let apply_safe=|state:&State,v:&Variant|selection_step(state,v,&picture_limits,if repair{first_bad}else{None});
    // Cache each geometry once; DP states only refer to these records.
    for i in 0..n {
        progress(i,2*n);
        if blocked[i] {
            continue;
        }
        if !edges[i]
            .iter()
            .any(|id| matches!(variants[*id].form, Form::Keep) && variants[*id].end == i + 1)
        {
            if let Some(v) = factory.variant(i, i + 1, Form::Keep, false, false) {
                edges[i].push(variants.len());
                variants.push(v);
            }
        }
        if let Some(panel)=factory.multi.get(&i){
            for form in panel_forms(panel){if let Some(v)=factory.variant(i,i+1,form,false,false){edges[i].push(variants.len());variants.push(v);}}
            if original.questions[i].kind==QuestionKind::Choice {
                for compact in [false,true] {if let Some(v)=factory.variant(i,i+1,Form::ParallelMaterials{compact},false,false){edges[i].push(variants.len());variants.push(v);}}
            }
        }
        if i+1<n&&!blocked[i+1]{if let Some(flow)=compact_text_pair(&original,i,metrics){
            if let Some(v)=factory.variant(i,i+2,Form::CompactText(Box::new(flow)),false,false){edges[i].push(variants.len());variants.push(v);}
        }}
        if !factory.parts.contains_key(&i) {continue;}
        for form in [Form::Whole, Form::Options, Form::Below] {
            if let Some(v) = factory.variant(i, i + 1, form, false, false) {
                edges[i].push(variants.len());
                variants.push(v);
            }
        }
        if i + 1 < n && !blocked[i + 1] {
            if let Some(flow) = factory.adjacent(i) {
                if let Some(v) =
                    factory.variant(i, i + 2, Form::Adjacent(Box::new(flow)), false, false)
                {
                    edges[i].push(variants.len());
                    variants.push(v);
                }
            }
        }
        let mut owners = vec![i];
        for end in i + 2..=(i + 4).min(n) {
            let j = end - 1;
            if blocked[j]
                || !same_context(&original, i, j)
                || original.questions[j].starts_new_page()
            {
                break;
            }
            if factory.parts.contains_key(&j) {
                owners.push(j);
            } else if !plain(&original.questions[j]) {
                break;
            }
            if owners.len() >= 2 && factory.parts.contains_key(&j) {
                if let Some(v) = factory.variant(i, end, Form::Shared(owners.clone()), false, false)
                {
                    edges[i].push(variants.len());
                    variants.push(v);
                }
            }
        }
        // Compose a local band with a proposed following shared row. The
        // original source's pictures are eligibility boundaries only until
        // that row has been materialised, not after it frees the prose.
        let mut owners=vec![];
        for end in i+2..=(i+5).min(n){
            let j=end-1;
            if blocked[j]||!same_context(&original,i,j)||original.questions[j].starts_new_page(){break;}
            if factory.parts.contains_key(&j){owners.push(j);}else if !plain(&original.questions[j]){break;}
            if owners.len()>=2&&factory.parts.contains_key(&j){
                if let Some(form)=factory.linked_shared(i,end,&owners){
                    if let Some(v)=factory.variant(i,end,form,false,false){edges[i].push(variants.len());variants.push(v);}
                    if let Some(v)=factory.variant(i,end,Form::IndependentShared(owners.clone()),false,false){edges[i].push(variants.len());variants.push(v);}
                }
            }
        }
        // Search image-free neighbours without a fixed question-count cap.
        let (mut first, mut end) = (i, i + 1);
        while first > 0
            && !blocked[first - 1]
            && !factory.parts.contains_key(&(first - 1))
            && plain(&original.questions[first - 1])
            && same_context(&original, i, first - 1)
        {
            first -= 1;
        }
        while end < n
            && !blocked[end]
            && !factory.parts.contains_key(&end)
            && plain(&original.questions[end])
            && same_context(&original, i, end)
        {
            end += 1;
        }
        let mut lower_heights = vec![0.];
        let mut unknown = vec![0usize];
        for q in first..end {
            let body = if q == i {
                factory.parts[&i].text.as_slice()
            } else {
                original.questions[q].blocks.as_slice()
            };
            let measured = height_mm(body, 175., metrics, false);
            lower_heights.push(lower_heights.last().unwrap() + measured.unwrap_or(0.) + 8. * PT_MM);
            unknown.push(unknown.last().unwrap() + usize::from(measured.is_none()));
        }
        let mut locals = BTreeMap::<(usize, usize), ShortQuestionFlow>::new();
        for a in (first..=i).rev() {
            for b in i + 1..=end {
                // Full-width text is a lower bound on any narrowed local band.
                if unknown[b - first] != unknown[a - first]
                    || lower_heights[b - first] - lower_heights[a - first]
                        > PAGE_HEIGHT - SAFE_BOTTOM
                {
                    break;
                }
                if let Some(flow) = crate::short_flow::candidate(&original, i, a, b, metrics) {
                    let key = (flow.first, flow.first + flow.count);
                    let rank = |f: &ShortQuestionFlow| {
                        (
                            !f.existing_space,
                            f.borrowed_above + f.borrowed_below,
                            f.borrowed_above.abs_diff(f.borrowed_below),
                            f.borrowed_above,
                        )
                    };
                    if locals.get(&key).is_none_or(|old| rank(&flow) < rank(old)) {
                        locals.insert(key, flow);
                    }
                }
            }
        }
        for ((a, b), flow) in locals {
            if let Some(v) = factory.variant(a, b, Form::Local(Box::new(flow)), false, false) {
                edges[a].push(variants.len());
                variants.push(v);
            }
        }
    }
    let mut arena = vec![start_state];
    let mut frontier = vec![vec![]; n + 1];
    frontier[0].push(0);
    // Prefix ranking cannot prove that a later protected diagram still fits.
    // Retain one complete, guarded baseline path outside frontier eviction.
    // This is a bounded n-state reserve, not a larger speculative search.
    let mut seed=arena[0].clone();let mut seeds=vec![];
    for id in &base_path{
        let Some(next)=apply_safe(&seed,&variants[*id])else{seeds.clear();break;};
        seed=next;seeds.push((*id,seed.clone()));
    }
    let mut protected_states=HashSet::new();let mut previous=0;
    for (variant,mut state) in seeds{
        state.previous=Some(previous);state.variant=Some(variant);
        let id=arena.len();arena.push(state);frontier[variants[variant].end].push(id);
        protected_states.insert(id);previous=id;
    }
    let mut explored = 0;
    let mut pruned = 0;
    for position in 0..n {
        progress(n+position,2*n);
        let states = std::mem::take(&mut frontier[position]);
        for state_id in states {
            for variant_id in &edges[position] {
                let v = &variants[*variant_id];
                // The matching independent form is a local physical-page
                // recovery, not another opportunity to reshuffle the paper.
                if matches!(v.form,Form::IndependentShared(_)){continue;}
                let Some(mut next) = apply_safe(&arena[state_id], v) else {
                    continue;
                };
                explored += 1;
                let target = &mut frontier[v.end];
                if target.iter().any(|id| dominates(&arena[*id], &next)) {
                    continue;
                }
                target.retain(|id| protected_states.contains(id)||!dominates(&next, &arena[*id]));
                // Keep searching when alternatives multiply. Throwing away
                // every measured choice here reinstated the legacy four-image
                // rows for an entire paper. A bounded frontier retains the
                // best candidates; terminal states still obey BOTH page limits.
                if target.len()>=limit {
                    let Some(worst)=target.iter().enumerate().filter(|(_,id)|!protected_states.contains(id)).max_by(|(_,a),(_,b)|compare(&arena[**a],&arena[**b])).map(|(i,_)|i)else{continue;};
                    pruned+=1;
                    if !compare(&next,&arena[target[worst]]).is_lt(){continue;}
                    target.swap_remove(worst);
                }
                next.previous = Some(state_id);
                next.variant = Some(*variant_id);
                let id = arena.len();
                arena.push(next);
                target.push(id);
                if arena.len() > ARENA_LIMIT {
                    return Some(fallback(
                        document,
                        "state-budget-exceeded",
                        json!({"position":v.end,"frontier":target.len(),"explored":explored}),
                    ));
                }
            }
        }
    }
    let winner = frontier[n]
        .iter()
        .copied()
        .filter(|id| arena[*id].pictures==base_score.pictures&&(0..2).all(|p| arena[*id].cursor[p].page <= base_score.cursor[p].page))
        .min_by(|a, b| compare(&arena[*a], &arena[*b]));
    let Some(winner) = winner else {
        return Some(fallback(
            document,
            "no-safe-terminal-state",
            json!({"explored":explored}),
        ));
    };
    if compare(&arena[winner],&base_score).is_gt(){
        return Some(fallback(document,"baseline-preferred-after-pruning",json!({"explored":explored,"pruned_states":pruned})));
    }
    let mut path = vec![];
    let mut cursor = winner;
    while let Some(id) = arena[cursor].variant {
        path.push(id);
        cursor = arena[cursor].previous.unwrap();
    }
    path.reverse();
    // Bounded frontier pruning can discard a useful earlier edge before its
    // complete suffix is known. Recompare every compatible alternative against
    // the same finished path, including rows, side panels and borrowing alike.
    // This never forces a borrowing pass or changes an unrelated chosen edge.
    let evaluate=|ids:&[usize]|->Option<State>{
        let mut state=arena[0].clone();for id in ids{state=apply_safe(&state,&variants[*id])?;}Some(state)
    };
    let mut selected_state=arena[winner].clone();let mut refinements=0;
    for _ in 0..2{
        let boundaries=path.iter().enumerate().map(|(i,id)|(variants[*id].first,i)).chain(std::iter::once((n,path.len()))).collect::<HashMap<_,_>>();
        let mut improved=None;
        for(id,v)in variants.iter().enumerate(){
            if matches!(v.form,Form::IndependentShared(_)){continue;}
            let(Some(&a),Some(&b))=(boundaries.get(&v.first),boundaries.get(&v.end))else{continue;};
            if b==a+1&&path[a]==id{continue;}
            let trial=path[..a].iter().copied().chain(std::iter::once(id)).chain(path[b..].iter().copied()).collect::<Vec<_>>();
            let Some(state)=evaluate(&trial)else{continue;};
            if (0..2).any(|i|state.cursor[i].page>selected_state.cursor[i].page){continue;}
            let old=improved.as_ref().map_or(&selected_state,|(_,s):&(Vec<usize>,State)|s);
            if compare(&state,old).is_lt(){improved=Some((trial,state));}
        }
        let Some((ids,state))=improved else{break;};path=ids;selected_state=state;refinements+=1;
    }
    let materialize=|ids:&[usize]|{
        let mut result=original.clone();result.short_flows.clear();
        for id in ids{commit(&mut result,&factory,&variants[*id]);}
        result.auto_figures.clear();result.figure_choices_done=true;result
    };
    let mut chosen=materialize(&path);
    let mut physical_recoveries=vec![];
    // Only the committed prefix knows whether its preceding flow lends its
    // final gap to the next prose. Recheck an overlarge borrowed band here,
    // freezing every other selected interval. Never trade another picture's
    // page or an answer budget for this recovery.
    for position in 0..path.len(){
        let linked=&variants[path[position]];
        let Form::LinkedShared{owners,..}=&linked.form else{continue;};
        let Some(id)=edges[linked.first].iter().copied().find(|id|{
            let v=&variants[*id];v.end==linked.end&&matches!(&v.form,Form::IndependentShared(other)if other==owners)
        })else{continue;};
        let mut trial=path.clone();trial[position]=id;
        let Some(state)=evaluate(&trial)else{continue;};
        let candidate=materialize(&trial);
        let(Some(before),Some(after))=(page_tail::selection_picture_pages(&chosen,metrics),page_tail::selection_picture_pages(&candidate,metrics))else{continue;};
        if !earlier_pictures_without_regression(&before,&after){continue;}
        physical_recoveries.push(json!({"first_question":linked.first+1,"last_question":linked.end,"layout":variants[id].form.name(),"pages_before":before.0,"pages_after":after.0,"picture_pages_before":before.1,"picture_pages_after":after.1}));
        path=trial;selected_state=state;chosen=candidate;
    }
    let selected = path.iter().copied().collect::<HashSet<_>>();
    let mut prefix_states = HashMap::new();
    let mut prefix = arena[0].clone();
    for id in &path {
        prefix_states.insert(variants[*id].first, prefix.clone());
        prefix = apply_safe(&prefix, &variants[*id]).unwrap();
    }
    let details=variants.iter().enumerate().map(|(id,v)|{
        let trial=prefix_states.get(&v.first).and_then(|s|apply_safe(s,v));
        json!({"first_question":v.first+1,"last_question":v.end,"layout":v.form.name(),"baseline":v.baseline,"selected":selected.contains(&id),"height_mm":{"natural":v.height[0],"conservative":v.height[1]},"picture_rows":match &v.form{Form::Panel{mask,..}=>Some(mask.count_ones()+1),Form::Below=>Some(1),_=>None},"outside_band":match &v.form{Form::Local(f)=>Some(json!({"prefix_blocks":f.prefix.len(),"suffix_blocks":f.suffix.len()})),_=>None},"at_selected_prefix":trial.as_ref().map(score)})
    }).collect::<Vec<_>>();
    let mut retry_report=json!({"attempted":false});
    if !repair&&selected_state.cost.short_separated>0{
        let mut retry=original.clone();
        if let Some(mut report)=select_reporting_mode(&mut retry,metrics,limit,scope,progress,true){
            let s=&report["selected"];
            let accepted=s["possible_separated_short_figures"].as_u64().is_some_and(|n|n<(selected_state.cost.short_separated as u64))
                &&s["possible_separated_figures"].as_u64().is_some_and(|n|n<=selected_state.cost.possible_separated as u64)
                &&["natural","conservative"].iter().enumerate().all(|(i,key)|s["pages"][key].as_u64().is_some_and(|p|p<=selected_state.cursor[i].page as u64));
            retry_report=json!({"attempted":true,"adopted":accepted,"first_question":first_bad.map(|i|i+1),"prior_selected":score(&selected_state),"retried_selected":s});
            if accepted{*document=retry;report["invalid_baseline_repair"]=retry_report;return Some(report);}
        }
    }
    *document=chosen;
    progress(2*n,2*n);
    if original.auto_figures.is_empty()&&document.questions==original.questions&&document.short_flows==original.short_flows{*document=original.clone();}
    Some(
        json!({"status":"selected","objective":"pages, possible separated owners (union of profiles), sparse standalone rows below sixty percent, shared-row owners within sections with residual separation, terminal answer width recovery, occupied height plus text-side blank beyond two body lines, least borrowing on equal geometry, occupied height, nonfinal blank, baseline tie","baseline":score(&base_score),"selected":score(&selected_state),"invalid_baseline_repair":retry_report,"explored_states":explored,"retained_states":arena.len(),"search":{"frontier_limit":limit,"pruned_states":pruned,"protected_baseline_states":protected_states.len(),"protected_geometry":protected_geometry.iter().map(|i|i+1).collect::<Vec<_>>(),"complete_path_refinements":refinements,"physical_page_tail_recoveries":physical_recoveries,"exact":pruned==0},"candidates":details}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn prefix_fixture()->(State,Variant){
        let state=State{cursor:[Cursor{page:1,used:PAGE_HEIGHT-SAFE_BOTTOM-25.,space:0.,known:true};2],cost:Cost::default(),previous:None,variant:None,after_flow:false,pictures:[0;2]};
        let flow=ShortQuestionFlow{first:0,count:2,owner_offset:0,borrowed_above:0,borrowed_below:1,existing_space:false,prefix:vec![],suffix:vec![],table:Table{role:TableRole::FlowGrid,caption:None,columns_mm:vec![175.],rows:vec![vec![cell(vec![])]]}};
        let v=Variant{first:0,end:3,sections:vec![0;3],form:Form::LinkedShared{owners:vec![1,2],flow:Box::new(flow)},fixed:false,baseline:false,
            steps:std::array::from_fn(|_|vec![Step{unit:Unit::body(20.,true),start:Some(0),pictures:vec![0]},Step{unit:Unit::with_pictures(40.,2),start:Some(1),pictures:vec![1,2]}]),
            borrowed_prefix_end:[Some(1);2],independent_prefix:Some([vec![Unit::body(20.,true)],vec![Unit::body(20.,true)]]),height:[60.;2],text_void:[0.;2],recovered_answers:0,short_owners:true,sparse_rows:0,solution_baseline:None,joins_following:false};
        (state,v)
    }
    #[test]
    fn composed_borrowing_guards_its_prefix_without_binding_the_shared_suffix(){
        let(state,v)=prefix_fixture();
        let next=apply(&state,&v).unwrap();assert_eq!(next.cursor.map(|c|c.page),[2,2]);
        for mode in 0..2{
            let(_,mut overflow)=prefix_fixture();
            overflow.steps[mode][0].unit.height=30.;
            assert!(apply(&state,&overflow).is_none(),"Reader {mode} must retain its borrowed prefix on the current page");
            assert!(apply_with_page_guard(&state,&overflow,false).is_some(),"An overflowing baseline must remain measurable for safe alternatives");
        }
        let mut fresh=state;fresh.cursor.iter_mut().for_each(|c|{c.page=3;c.used=0.;});
        assert!(apply(&fresh,&v).is_some(),"A roomy new page remains eligible");
    }
    #[test]
    fn only_an_invalid_baseline_retry_can_reopen_later_image_pages(){
        let(state,v)=prefix_fixture();let limits=[vec![1,1,1],vec![1,1,1]];
        assert!(selection_step(&state,&v,&limits,None).is_none());
        let repaired=selection_step(&state,&v,&limits,Some(0)).unwrap();
        assert_eq!(repaired.cost.possible_separated,0);
        assert!(selection_step(&state,&v,&limits,Some(1)).is_none());
        let mut invalid=state.clone();invalid.cost.possible_separated=1;
        assert!(selection_step(&invalid,&v,&limits,Some(0)).is_none());
        let mut overflow=v;overflow.steps[0][0].unit.height=30.;
        assert!(selection_step(&state,&overflow,&limits,Some(0)).is_none(),"Repair must retain the existing borrowed-prefix guard");
    }
    #[test]
    fn long_solution_continuations_are_not_invalid_short_diagram_groups(){
        let(state,mut v)=prefix_fixture();v.form=Form::Keep;
        v.steps=std::array::from_fn(|_|vec![Step{unit:Unit::body(20.,false),start:Some(0),pictures:vec![]},Step{unit:Unit::body(40.,true),start:None,pictures:vec![0]}]);
        v.short_owners=false;
        let long=apply(&state,&v).unwrap();assert_eq!(long.cost.possible_separated,1);assert_eq!(long.cost.short_separated,0);
        v.short_owners=true;
        let short=apply(&state,&v).unwrap();assert_eq!(short.cost.short_separated,1);
    }
    #[test]
    fn borrowing_can_start_a_new_page_when_the_owner_alone_cannot_fit(){
        let(state,mut v)=prefix_fixture();
        for mode in 0..2{
            v.steps[mode][0].unit.height=30.;
            v.independent_prefix.as_mut().unwrap()[mode][0].height=28.;
        }
        assert!(apply(&state,&v).is_some(),"Legitimate fresh-page borrowing must retain its shared suffix");
        v.independent_prefix.as_mut().unwrap()[0][0].height=24.;
        assert!(apply(&state,&v).is_none(),"Avoidable displacement in either reader must reject the band");
    }
    #[test]
    fn physical_recovery_requires_an_earlier_picture_without_any_later_instance(){
        let before=([2,3],[vec![1,2,2],vec![1,2,3]]);
        let earlier=([2,3],[vec![1,1,2],vec![1,2,3]]);
        assert!(earlier_pictures_without_regression(&before,&earlier));
        assert!(!earlier_pictures_without_regression(&before,&before));
        for after in [
            ([3,3],earlier.1.clone()),
            ([2,3],[vec![1,1,3],vec![1,2,3]]),
            ([2,3],[vec![1,1,2],vec![1,3,3]]),
            ([2,3],[vec![1,1],vec![1,2,3]]),
        ]{assert!(!earlier_pictures_without_regression(&before,&after));}
    }
    #[test]
    fn legacy_local_overflow_is_a_measurable_bound_instead_of_an_early_search_abort(){
        let(state,mut v)=prefix_fixture();
        let Form::LinkedShared{flow,..}=v.form else{unreachable!()};v.form=Form::Local(flow);v.borrowed_prefix_end=[None;2];
        assert!(apply(&state,&v).is_none());
        assert_eq!(apply_with_page_guard(&state,&v,false).unwrap().cursor.map(|c|c.page),[2,2]);
    }
    #[test]
    fn picture_page_bounds_track_every_instance_inside_an_atomic_shared_row(){
        let(state,v)=prefix_fixture();let limits=[vec![1,2,2],vec![1,2,2]];
        let next=apply_with_picture_guard(&state,&v,true,Some(&limits),None).unwrap();assert_eq!(next.pictures,[3,3]);
        for mode in 0..2{
            let mut earlier=limits.clone();earlier[mode][1]=1;
            assert!(apply_with_picture_guard(&state,&v,true,Some(&earlier),None).is_none(),"The first image in a shared row cannot move later even if its last image retains its page");
        }
    }
    #[test]
    fn fitting_answer_tails_release_width_but_never_override_pages_or_risk(){
        let side=State{cursor:[Cursor{page:1,used:80.,space:0.,known:true};2],cost:Cost::default(),previous:None,variant:None,after_flow:false,pictures:[0;2]};
        let mut local=side.clone();local.cost.width_recoveries=1;local.cost.changes=1;
        assert!(compare(&local,&side).is_lt());
        assert!(!dominates(&side,&local),"An equivalent fixed column cannot discard width recovery");
        local.cost.height=[0.1,0.1];assert!(compare(&local,&side).is_lt(),"Normal outer question spacing cannot defeat the standard answer position");
        for boundary in 0..3{
            let mut worse=local.clone();
            match boundary{0=>worse.cursor[0].page+=1,1=>worse.cursor[1].page+=1,_=>worse.cost.possible_separated+=1}
            assert!(compare(&side,&worse).is_lt(),"Higher-priority boundary {boundary}");
        }
    }
    #[test]
    fn residual_separation_prefers_shared_rows_without_overriding_pages_or_risk() {
        let mut side = State {
            cursor: [Cursor {
                page: 2,
                used: 80.,
                space: 0.,
                known: true,
            }; 2],
            cost: Cost::default(),
            previous: None,
            variant: None,
            after_flow: false,
            pictures:[0;2],
        };
        side.cost.height = [90., 100.];
        let mut shared = side.clone();
        shared.cost.shared_owners = 2;
        shared.cost.sections.insert(
            0,
            SectionCost {
                separated: 0,
                shared: 2,
            },
        );
        shared.cost.height = [95., 105.];
        assert!(
            compare(&side, &shared).is_lt(),
            "No separation: keep height priority"
        );
        side.cost.possible_separated = 1;
        shared.cost.possible_separated = 1;
        side.cost.sections.entry(0).or_default().separated = 1;
        shared.cost.sections.entry(0).or_default().separated = 1;
        assert!(
            compare(&shared, &side).is_lt(),
            "Residual separation: prefer a shared row"
        );
        assert!(
            !dominates(&side, &shared),
            "A compact prefix cannot discard a future shared-row choice"
        );
        let mut unrelated = shared.clone();
        unrelated.cost.sections.get_mut(&0).unwrap().shared = 0;
        unrelated.cost.sections.insert(
            1,
            SectionCost {
                separated: 0,
                shared: 2,
            },
        );
        assert!(
            compare(&side, &unrelated).is_lt(),
            "A choice-section risk must not force taller fill-section shared rows"
        );
        side.cost.possible_separated = 0;
        assert!(
            compare(&side, &shared).is_lt(),
            "Removing separation remains more important"
        );
        side.cost.possible_separated = 1;
        shared.cursor[1].page = 3;
        assert!(
            compare(&side, &shared).is_lt(),
            "Shared rows cannot increase pages"
        );
    }
    #[test]
    fn uncertainty_cannot_reward_a_looser_prefix_with_the_same_at_risk_picture() {
        let mut compact = State {
            cursor: [Cursor {
                page: 2,
                used: 80.,
                space: 0.,
                known: true,
            }; 2],
            cost: Cost::default(),
            previous: None,
            variant: None,
            after_flow: false,
            pictures:[0;2],
        };
        compact.cost.separated = [1, 1];
        compact.cost.possible_separated = 1;
        compact.cost.height = [100., 110.];
        let mut loose = compact.clone();
        loose.cost.separated = [1, 0];
        loose.cost.height = [118., 129.];
        assert!(
            compare(&compact, &loose).is_lt(),
            "A risk disappearing in only one budget is not a reliable layout improvement"
        );
        assert!(dominates(&compact, &loose));
        loose.cost.possible_separated = 0;
        assert!(
            compare(&loose, &compact).is_lt(),
            "Actually removing all estimated separation still outranks height"
        );
        loose.cursor[1].page = 3;
        assert!(
            compare(&compact, &loose).is_lt(),
            "The page limit retains priority"
        );
    }
    #[test]
    fn possible_separation_counts_distinct_owners_across_budgets_once() {
        let state = State {
            cursor: [Cursor {
                page: 1,
                used: 0.,
                space: 0.,
                known: true,
            }; 2],
            cost: Cost::default(),
            previous: None,
            variant: None,
            after_flow: false,
            pictures:[0;2],
        };
        let step = |height: f64, start: Option<usize>, picture: Option<usize>| Step {
            unit: Unit::body(height, picture.is_some()),
            start,
            pictures: picture.into_iter().collect(),
        };
        let natural = vec![
            step(240., Some(0), None),
            step(30., None, Some(0)),
            step(1., Some(1), None),
            step(1., None, Some(1)),
        ];
        let upper = vec![
            step(1., Some(0), None),
            step(1., None, Some(0)),
            step(240., Some(1), None),
            step(30., None, Some(1)),
        ];
        let mut v = Variant {
            first: 0,
            end: 2,
            sections: vec![0, 1],
            form: Form::Keep,
            fixed: false,
            baseline: false,
            steps: [natural.clone(), upper],
            borrowed_prefix_end:[None;2],independent_prefix:None,
            height: [0.; 2],
            text_void:[0.;2],
            recovered_answers:0,
            short_owners:true,sparse_rows:0,
            solution_baseline:None,
            joins_following: false,
        };
        let different = apply(&state, &v).unwrap();
        assert_eq!(different.cost.separated, [1, 1]);
        assert_eq!(different.cost.possible_separated, 2);
        assert_eq!(different.cost.sections[&0].separated, 1);
        assert_eq!(different.cost.sections[&1].separated, 1);
        v.steps[1] = natural;
        let same = apply(&state, &v).unwrap();
        assert_eq!(same.cost.separated, [1, 1]);
        assert_eq!(same.cost.possible_separated, 1);
    }
    struct Metrics;
    impl PrintMetrics for Metrics {
        fn text_width_pt(&self, s: &str, font: f64) -> Option<f64> {
            Some(s.chars().count() as f64 * font / 2.)
        }
        fn text_height_pt(&self, _: &str, font: f64) -> Option<f64> {
            Some(font * 1.2)
        }
        fn math_size_pt(
            &self,
            _: &math_bank_core::export_tree::Node,
            font: f64,
        ) -> Option<(f64, f64)> {
            Some((font, font))
        }
        fn image_size_px(&self, _: &str) -> Option<(f64, f64)> {
            None
        }
    }
    #[test]
    fn equal_geometry_prefers_no_borrowing_and_full_width_answers_are_not_local_only(){
        let mut borrowed=initial(&crate::prototype_document(),&Metrics).unwrap();let direct=borrowed.clone();
        borrowed.cost.borrowed_questions=1;assert!(compare(&direct,&borrowed).is_lt());
        assert!(!dominates(&borrowed,&direct));
        let answer=Block::Paragraph{content:vec![Inline::AnswerSlot{width_mm:8.,fence_width_mm:2.,parentheses:Some("()".into()),marker_width_mm:0.,right_align:None}]};
        assert!(full_width_answer(&[answer.clone()]));
        assert!(!full_width_answer(&[Block::Table{value:Table{role:TableRole::Layout,caption:None,columns_mm:vec![100.],rows:vec![vec![cell(vec![answer])]]}}]));
    }
    #[test]
    fn text_side_holes_count_visible_grid_text_once_and_preserve_higher_priority_rules(){
        let image=crate::prototype_document().questions[0].blocks.iter().find(|b|matches!(b,Block::Figure{..})).unwrap().clone();
        let Block::Figure{mut value}=image else{unreachable!()};value.height_mm=40.;
        let paragraph=Block::Paragraph{content:vec![Inline::Text{text:"正文".into(),style:crate::TextStyle::Normal}]};
        let mut right=cell(vec![Block::Figure{value}]);right.row_span=3;
        let grid=Block::Table{value:Table{role:TableRole::FlowGrid,caption:None,columns_mm:vec![138.,3.,34.],rows:vec![vec![cell(vec![Block::FlowBox{content:vec![paragraph.clone()],height_mm:8.,gap_before_mm:0.}]),TableCell{row_span:3,..cell(vec![])},right],vec![cell(vec![Block::FlowBox{content:vec![paragraph],height_mm:8.,gap_before_mm:0.}])],vec![cell(vec![])]]}};
        let hole=text_void(&[grid],true,&Metrics).unwrap();assert!(hole>0.&&hole<20.,"Continuations and blank reserve rows cannot count as text or duplicate the picture: {hole}");
        let mut a=initial(&crate::prototype_document(),&Metrics).unwrap();let mut b=a.clone();
        a.cost.text_void=[10.;2];assert!(compare(&b,&a).is_lt());
        b.cost.possible_separated=1;assert!(compare(&a,&b).is_lt(),"Picture association stays ahead of hole reduction");
        a.cursor[1].page+=1;assert!(compare(&b,&a).is_lt(),"Page count stays ahead of hole reduction");
    }
    #[test]
    fn an_earlier_cursor_is_not_safe_dominance_for_nonfinal_blank() {
        let state = |used| State {
            cursor: [Cursor {
                page: 1,
                used,
                space: 0.,
                known: true,
            }; 2],
            cost: Cost::default(),
            previous: None,
            variant: None,
            after_flow: false,
            pictures:[0;2],
        };
        let early = state(100.);
        let late = state(200.);
        assert!(!dominates(&early, &late));
        let next_page = Variant {
            first: 0,
            end: 1,
            sections: vec![0],
            form: Form::Keep,
            fixed: false,
            baseline: true,
            borrowed_prefix_end:[None;2],independent_prefix:None,
            steps: std::array::from_fn(|_| {
                vec![Step {
                    unit: Unit::page_break(),
                    start: None,
                    pictures: vec![],
                }]
            }),
            height: [0.; 2],
            text_void:[0.;2],
            recovered_answers:0,
            short_owners:true,sparse_rows:0,
            solution_baseline:None,
            joins_following: false,
        };
        assert!(
            compare(
                &apply(&late, &next_page).unwrap(),
                &apply(&early, &next_page).unwrap()
            )
            .is_lt()
        );
        assert!(dominates(&early, &early));
        let mut joined = early.clone();
        joined.after_flow = true;
        assert!(
            !dominates(&early, &joined) && !dominates(&joined, &early),
            "Tail-clearance state changes the next question's cost and must survive pruning"
        );
    }
    #[test]
    fn a_shorter_sequence_that_adds_a_page_loses() {
        let state = State {
            cursor: [Cursor {
                page: 1,
                used: 230.,
                space: 0.,
                known: true,
            }; 2],
            cost: Cost::default(),
            previous: None,
            variant: None,
            after_flow: false,
            pictures:[0;2],
        };
        let variant = |heights: &[f64]| Variant {
            first: 0,
            end: 2,
            sections: vec![0; 2],
            form: Form::Keep,
            fixed: false,
            baseline: false,
            borrowed_prefix_end:[None;2],independent_prefix:None,
            height: [heights.iter().sum(); 2],
            text_void:[0.;2],
            recovered_answers:0,
            short_owners:true,sparse_rows:0,
            solution_baseline:None,
            joins_following: false,
            steps: std::array::from_fn(|_| {
                heights
                    .iter()
                    .map(|h| Step {
                        unit: Unit::body(*h, false),
                        start: None,
                        pictures: vec![],
                    })
                    .collect()
            }),
        };
        let longer = apply(&state, &variant(&[30., 30., 20., 200.])).unwrap();
        let shorter = apply(&state, &variant(&[35., 35., 200.])).unwrap();
        assert_eq!(longer.cursor[0].page, 2);
        assert_eq!(shorter.cursor[0].page, 3);
        assert!(longer.cost.height[0] > shorter.cost.height[0]);
        assert!(compare(&longer, &shorter).is_lt());
    }
    #[test]
    fn bounded_search_finishes_instead_of_restoring_fixed_rows_and_disabled_search_is_safe() {
        let mut doc = crate::prototype_document();
        doc.questions.truncate(1);
        let picture = doc.questions[0]
            .blocks
            .iter()
            .find_map(|b| {
                if let Block::Figure { value } = b {
                    Some(value.clone())
                } else {
                    None
                }
            })
            .unwrap();
        let mut q = doc.questions[0].clone();
        q.kind = QuestionKind::Fill;
        q.answer_lines = 0;
        q.answer = None;
        q.allow_neighbour_flow = true;
        q.blocks = vec![Block::Table {
            value: Table {
                role: TableRole::Layout,
                caption: None,
                columns_mm: vec![138., 3., 34.],
                rows: vec![vec![
                    cell(vec![Block::Paragraph {
                        content: vec![Inline::Text {
                            text: "Complete condition".into(),
                            style: crate::TextStyle::Normal,
                        }],
                    }]),
                    cell(vec![]),
                    cell(vec![
                        Block::Figure { value: picture },
                        Block::Caption {
                            content: vec![Inline::Text {
                                text: "Caption".into(),
                                style: crate::TextStyle::Normal,
                            }],
                        },
                    ]),
                ]],
            },
        }];
        doc.questions = vec![q.clone(), q];
        doc.questions[0].figure_group_start = true;
        doc.questions[1].figure_group_end = true;
        doc.auto_figures = (0..2)
            .map(|question| crate::AutoFigure {
                question,
                horizontal_units: 1,
            })
            .collect();
        let factory=Factory{doc:&doc,parts:(0..2).map(|i|(i,parts(&doc.questions[i]).unwrap())).collect(),multi:HashMap::new(),units:doc.auto_figures.iter().map(|a|(a.question,a.horizontal_units)).collect(),sections:vec![0;2],metrics:&Metrics};
        for baseline in [true,false]{
            let v=factory.variant(0,2,Form::Shared(vec![0,1]),false,baseline).unwrap();
            let mut emitted=doc.clone();commit(&mut emitted,&factory,&v);
            assert_eq!(emitted.questions[0].keep_figure_group,!baseline,"The emitted reading contract must match the measured candidate, including a legacy unbound baseline");
        }
        let mut bounded=doc.clone();
        let report=select_with_limit(&mut bounded,&Metrics,1).unwrap();
        assert_eq!(report["status"],"selected");assert!(report["search"]["pruned_states"].as_u64().unwrap()>0);
        assert!(report["search"]["protected_baseline_states"].as_u64().unwrap()>0,"A narrow frontier still retains the complete legal baseline");
        assert_eq!(bounded.questions.len(),doc.questions.len());bounded.validate().unwrap();
        for profile in ["natural","conservative"]{assert!(report["selected"]["pages"][profile].as_u64().unwrap()<=report["baseline"]["pages"][profile].as_u64().unwrap());}
        let mut renamed=doc.clone();for(i,q)in renamed.questions.iter_mut().enumerate(){q.stable_id=format!("renamed-{i}");q.original_number=format!("{}",i+123);}
        let again=select_with_limit(&mut renamed,&Metrics,1).unwrap();assert_eq!(report["selected"],again["selected"]);
        let mut scoped=doc.clone();for q in &mut scoped.questions{q.figure_group_start=false;q.figure_group_end=false;}
        let outside=scoped.questions[0].clone();select_scope(&mut scoped,&Metrics,1,2).unwrap();
        assert_eq!(scoped.questions[0],outside);assert!(scoped.short_flows.iter().all(|f|f.first>=1),"Window selection cannot introduce a new flow outside its scope");
        let report = select_with_limit(&mut doc, &Metrics, 0).unwrap();
        assert_eq!(report["reason"], "state-budget-disabled");
        assert!(doc.auto_figures.is_empty() && doc.figure_choices_done);
        assert!(doc.questions[0].figure_group_start && doc.questions[1].figure_group_end);
        doc.validate().unwrap();
    }
}
