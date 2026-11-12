//! Conservative, bounded page-tail adjustments shared by Word and PDF.
//! This selects export-copy geometry; each output engine still paginates naturally.
use crate::{Block,ExportDocument,ExportQuestion,Inline,TableRole};
use math_bank_core::{export_tree,print_rules::{PrintMetrics,PT_MM}};
use serde_json::{Value,json};
#[path="figure_choices.rs"] mod figure_choices;
#[path="page_tail.rs"] mod page_tail;

const PAGE_HEIGHT:f64=297.-16.5-15.5;
pub(crate) const PAGE_TAIL_TARGET_MM:f64=5.;
// Keep the established conservative margin for selection and legacy recovery.
const SAFE_BOTTOM:f64=1.0;
// The final natural-geometry supplement can use the measured body area, with
// one point reserved for CSS/Office rounding. It must not loosen earlier rules.
const PHYSICAL_BOTTOM:f64=PT_MM;
const MAX_AUTO_PICTURE_SCALE:u8=115;
#[derive(Clone,Copy)]
pub(crate) struct Spacing{pub leading_pt:f64,pub after_pt:f64,pub figure_before:f64,pub caption_gap:f64,pub figure_after:f64,pub paragraph_mm:f64,pub office:bool,pub side_panel:bool,pub flow_text:bool,pub reserve_flow_reference:bool,pub tight_line_spacing:bool}
impl Spacing{
    pub fn new(compact:bool)->Self{Self::reduced(if compact{20}else{0},false)}
    pub fn reduced(percent:u8,office:bool)->Self{let k=1.-f64::from(percent.min(20))/100.;Self{leading_pt:8.*k,after_pt:3.*k,figure_before:k,caption_gap:k,figure_after:2.*k,paragraph_mm:if office{3.*PT_MM*k}else{2.*k},office,side_panel:false,flow_text:false,reserve_flow_reference:false,tight_line_spacing:false}}
}
pub(crate) fn figure_sequence_after(next:Option<&Block>,s:Spacing)->Option<f64>{match next{
    Some(Block::Table{value})if value.role==TableRole::Figures=>Some((s.figure_after-s.figure_before).max(0.)),
    Some(Block::Caption{..})=>Some(s.caption_gap),_=>None,
}}
#[derive(Clone,Copy)]
struct Unit{height:f64,space:bool,figure:bool,pictures:usize,page_break:bool}
impl Unit{
    fn body(height:f64,figure:bool)->Self{Self::with_pictures(height,usize::from(figure))}
    fn with_pictures(height:f64,pictures:usize)->Self{Self{height,space:false,figure:pictures>0,pictures,page_break:false}}
    fn space(height:f64)->Self{Self{height,space:true,figure:false,pictures:0,page_break:false}}
    fn page_break()->Self{Self{height:0.,space:false,figure:false,pictures:0,page_break:true}}
}
fn picture_count(body:&[Block])->usize{body.iter().map(|b|match b{Block::Figure{..}=>1,Block::Table{value}=>value.rows.iter().flatten().map(|c|picture_count(&c.content)).sum(),Block::FlowBox{content,..}=>picture_count(content),_=>0}).sum()}
#[derive(Clone,Copy)]
struct Cursor{page:usize,used:f64,space:f64,known:bool}
impl Cursor{
    fn advance(&mut self,units:&[Unit])->Option<Vec<usize>>{
        self.advance_with_bottom(units,SAFE_BOTTOM)
    }
    fn advance_with_bottom(&mut self,units:&[Unit],bottom:f64)->Option<Vec<usize>>{
        let mut figures=vec![];
        for unit in units{
            if unit.page_break{self.page+=1;self.used=0.;self.space=0.;self.known=true;continue;}
            if !self.known{return None;}
            if unit.space{self.space=self.space.max(unit.height);continue;}
            if !unit.height.is_finite()||unit.height>PAGE_HEIGHT-bottom{return None;}
            let gap=if self.used>0.{self.space}else{0.};
            if self.used+gap+unit.height>PAGE_HEIGHT-bottom{self.page+=1;self.used=0.;self.space=0.;}else{self.used+=gap;}
            self.used+=unit.height;self.space=0.;
            figures.extend(std::iter::repeat_n(self.page,unit.pictures));
        }
        Some(figures)
    }
}
fn finite(value:f64)->Option<f64>{(value.is_finite()&&value>=0.).then_some(value)}
fn lines(items:&[Inline],width:f64,font:f64,metrics:&impl PrintMetrics,conservative:bool)->Option<Vec<f64>>{
    reader_lines(items,width,font,metrics,conservative,false)
}
fn east_asian(c:char)->bool{matches!(c as u32,0x2e80..=0x9fff|0xf900..=0xfaff|0xff00..=0xffef|0x20000..=0x323af)||c=='∥'}
fn reader_lines(items:&[Inline],width:f64,font:f64,metrics:&impl PrintMetrics,conservative:bool,office:bool)->Option<Vec<f64>>{
    reader_lines_with_spacing(items,width,font,metrics,conservative,office,1.2)
}
// A Word single-spaced paragraph can contain ordinary powers without gaining
// a full script box above the font line for every nesting level. Fractions,
// roots, limits, lower scripts and deeper stacks keep their measured height.
fn fits_compact_word_line(math: &crate::Math, remaining_scripts: u8) -> bool {
    use crate::Math;
    match math {
        Math::Token { .. } | Math::Space { .. } => true,
        Math::Row { children } | Math::Fenced { children, .. } => children.iter()
            .all(|child| fits_compact_word_line(child, remaining_scripts)),
        Math::Script { base, subscript: None, superscript: Some(power) } if remaining_scripts > 0 => {
            !matches!(base.as_ref(), Math::Token { role: crate::MathTokenKind::Operator, .. })
                && fits_compact_word_line(base, remaining_scripts - 1)
                && fits_compact_word_line(power, remaining_scripts - 1)
        }
        _ => false,
    }
}
fn reader_lines_with_spacing(items:&[Inline],width:f64,font:f64,metrics:&impl PrintMetrics,conservative:bool,office:bool,line_spacing:f64)->Option<Vec<f64>>{
    let asian=office&&items.iter().any(|item|match item{Inline::Text{text,..}|Inline::StyledText{text,..}=>text.chars().any(east_asian),Inline::Formula{value}=>value.to_mathml().ok().is_some_and(|m|m.chars().any(east_asian)),_=>false});
    // Office's East Asian automatic lines include the face's internal leading
    // in addition to its natural line box. Latin-only paragraphs do not. Keep
    // the allowance font-derived and separate from picture baseline descent.
    let measured=|text:&str,size:f64|{
        let height=if conservative{metrics.text_height_with_baseline_pt(text,size)}else{metrics.text_height_pt(text,size)}?;
        // Internal leading belongs to the East Asian face. A mathematical
        // fallback elsewhere in this paragraph is not an East Asian line gap.
        Some(if office&&text.chars().any(east_asian){height+(height-size).max(0.)}else{height})};
    // Use the matching paragraph-mark face, including its automatic leading.
    let base=finite(measured(if office&&!asian{"Ag"}else{"国Ag"},font)?)?.max(font)*line_spacing*PT_MM;
    let mut boxes=vec![];
    for item in items{match item{
        Inline::Break=>boxes.push(None),
        Inline::Blank{width_mm}=>boxes.push(Some((*width_mm,base))),
        Inline::AnswerSlot{width_mm,fence_width_mm,..}=>boxes.push(Some((width_mm+fence_width_mm,base))),
        Inline::Formula{value}=>{
            let tree=export_tree::parse(&value.to_mathml().ok()?);
            let math=tree.children.iter().find_map(|child|child.element())?;
            let(w,h)=if office { metrics.office_math_size_pt(math,font)? } else { metrics.math_size_pt(math,font)? };
            let h = finite(h)?;
            let h = if office && line_spacing == 1. && fits_compact_word_line(value, 2) {
                h.min(font * 1.2)
            } else { h };
            boxes.push(Some((finite(w)?*PT_MM,(h*PT_MM).max(base))));
        }
        Inline::Text{text,..}|Inline::StyledText{text,..}=>{
            let size=if let Inline::StyledText{formatting,..}=item{formatting.size_pt.unwrap_or(font)}else{font};
            let(bold,italic)=match item{Inline::StyledText{formatting,..}=>(formatting.bold,formatting.italic),Inline::Text{style,..}=>(false,*style==crate::TextStyle::Variable),_=>(false,false)};
            // A styled run can cross line boundaries and contain several font
            // faces. Its tallest glyph must not inflate every line it crosses.
            for character in text.chars(){
                let glyph=character.to_string();
                let height=finite(measured(&glyph,size)?)?.max(size)*line_spacing*PT_MM;
                boxes.push(Some((finite(metrics.styled_text_width_pt(&glyph,size,bold,italic)?)?*PT_MM,height)));
            }
        }
    }}
    let(mut result,mut used,mut height)=(vec![],0.,base);
    for item in boxes{match item{
        None=>{result.push(height);used=0.;height=base;}
        Some((w,h))=>{if w>width{return None;}if used>0.&&used+w>width{result.push(height);used=0.;height=base;}used+=w;height=height.max(h);}
    }}
    result.push(height);Some(result)
}
pub(crate) fn single_line(items:&[Inline],width:f64,metrics:&impl PrintMetrics)->bool{
    width>0.&&lines(items,width,10.5,metrics,true).is_some_and(|heights|heights.len()==1)
}
pub(crate) fn height_mm(contents:&[Block],width:f64,metrics:&impl PrintMetrics,conservative:bool)->Option<f64>{
    let units=blocks(contents,width,Spacing::new(false),1.,metrics,conservative)?;
    let(mut height,mut gap)=(0f64,0f64);
    for unit in units{if unit.page_break{return None;}if unit.space{gap=gap.max(unit.height);}else{height+=gap+unit.height;gap=0.;}}
    Some(height)
}
fn height_mm_of_content(contents:&[Block],width:f64,metrics:&impl PrintMetrics,conservative:bool,spacing:Spacing)->Option<f64>{
    // A frozen band keeps its spacing and dimensions, but its live text still
    // uses this reader's line/caption metrics rather than falling back to CSS.
    let units=blocks(contents,width,Spacing{side_panel:spacing.side_panel,flow_text:spacing.flow_text,reserve_flow_reference:spacing.reserve_flow_reference,..Spacing::reduced(0,spacing.office)},1.,metrics,conservative)?;
    let(mut height,mut gap)=(0f64,0f64);
    for unit in units{if unit.page_break{return None;}if unit.space{gap=gap.max(unit.height);}else{height+=gap+unit.height;gap=0.;}}
    Some(height)
}
fn flow_box_height(content:&[Block],width:f64,reference:f64,spacing:Spacing,metrics:&impl PrintMetrics,conservative:bool)->Option<f64>{
    // Both DOCX and HTML use natural text/OMML height for a nonempty box.
    // Only an explicitly empty spacer reserves its stored height.
    if content.is_empty(){return finite(reference);}
    // Layout selection deliberately retains its conservative borrowing reserve.
    // Once selected, page-tail fitting measures what DOCX/HTML actually emit.
    let measured=height_mm_of_content(content,width,metrics,conservative,Spacing{flow_text:!spacing.reserve_flow_reference,..spacing})?;
    if spacing.reserve_flow_reference{Some(measured.max(finite(reference)?))}else{Some(measured)}
}
/// Conservative baseline pages bound neighbour searches without a question cap.
pub(crate) fn baseline_pages(document:&ExportDocument,metrics:&impl PrintMetrics)->Vec<Option<usize>>{
    let mut cursor=Cursor{page:1,used:0.,space:0.,known:true};
    let title=vec![Inline::Text{text:document.title.clone(),style:crate::TextStyle::Normal}];
    let mut header=lines(&title,175.,16.,metrics,true).map(|h|vec![Unit::body(h.iter().sum(),false),Unit::space(5.)]);
    if !document.teacher {
        let student=vec![Inline::Text{text:"姓名：____________　班级：____________　日期：____________".into(),style:crate::TextStyle::Normal}];
        header=header.and_then(|mut units|{let h=lines(&student,175.,10.5,metrics,true)?;units.extend([Unit::body(h.iter().sum(),false),Unit::space(5.)]);Some(units)});
    }
    if header.and_then(|h|cursor.advance(&h)).is_none(){cursor.known=false;}
    document.questions.iter().enumerate().map(|(i,q)|{
        let before=cursor.page;
        let known=group(std::slice::from_ref(q),i,false,1.,document.teacher,metrics,true).and_then(|u|cursor.advance(&u)).is_some();
        if !known{cursor.known=false;}
        (known&&cursor.page==before).then_some(cursor.page)
    }).collect()
}
fn paragraph(out:&mut Vec<Unit>,heights:Vec<f64>){
    if heights.len()<=3{out.push(Unit::body(heights.iter().sum(),false));return;}
    out.push(Unit::body(heights[..2].iter().sum(),false));
    for height in &heights[2..heights.len()-2]{out.push(Unit::body(*height,false));}
    out.push(Unit::body(heights[heights.len()-2..].iter().sum(),false));
}
fn blocks(contents:&[Block],width:f64,spacing:Spacing,scale:f64,metrics:&impl PrintMetrics,conservative:bool)->Option<Vec<Unit>>{
    blocks_with_cell_leading(contents,width,spacing,scale,metrics,conservative,0.)
}
fn caption_font(content:&[Inline],office:bool)->f64{
    if office&&content.iter().all(|i|matches!(i,Inline::StyledText{formatting,..} if formatting.size_pt.is_some_and(|s|s<=9.))||matches!(i,Inline::Break)){9.}else{10.5}
}
fn blocks_with_cell_leading(contents:&[Block],width:f64,spacing:Spacing,scale:f64,metrics:&impl PrintMetrics,conservative:bool,first_cell_leading:f64)->Option<Vec<Unit>>{
    let mut out=vec![];let mut index=0;
    while index<contents.len(){
        let block=&contents[index];let next=contents.get(index+1);
        match block{
            Block::FlowBox{content,height_mm,gap_before_mm}=>{
                let measured=flow_box_height(content,width,*height_mm,spacing,metrics,conservative)?;
                out.push(Unit::space(*gap_before_mm));out.push(Unit::with_pictures(measured,picture_count(content)));
            }
            Block::Paragraph{content}=>{
                let line_spacing=if spacing.tight_line_spacing {1.0} else {1.2};
                paragraph(&mut out,reader_lines_with_spacing(content,width,10.5,metrics,conservative,spacing.office,line_spacing)?);
                let before_figure=matches!(next,Some(Block::Figure{..}))||matches!(next,Some(Block::Table{value}) if value.uses_figure_rows() || matches!(value.role,TableRole::Layout|TableRole::DataRow));
                if !before_figure&&!spacing.flow_text{out.push(Unit::space(spacing.paragraph_mm));}
            }
            // Adapter captions have explicit 9pt runs; unstyled captions inherit Normal.
            Block::Caption{content}=>{paragraph(&mut out,reader_lines(content,width,caption_font(content,spacing.office),metrics,conservative,spacing.office)?);out.push(Unit::space(spacing.figure_after));}
            Block::Formula{value}=>{let items=vec![Inline::Formula{value:value.clone()}];paragraph(&mut out,reader_lines(&items,width,10.5,metrics,conservative,spacing.office)?);out.push(Unit::space(spacing.after_pt*PT_MM));}
            Block::Figure{value}=>{
                let mut height=value.height_mm*scale+spacing.figure_before;
                if let Some(Block::Caption{content})=next{height+=spacing.caption_gap+reader_lines(content,width,caption_font(content,spacing.office),metrics,conservative,spacing.office)?.iter().sum::<f64>();index+=1;}
                out.push(Unit::body(height,true));out.push(Unit::space(if spacing.office&&spacing.side_panel&&index+1==contents.len(){0.}else{spacing.figure_after}));
            }
            Block::PageBreak=>out.push(Unit::page_break()),
            Block::AnswerSpace{lines}=>out.extend((0..*lines).map(|_|Unit::body(5.5,false))),
            Block::Table{value}=>{
                let cell_spacing=Spacing{side_panel:spacing.side_panel||matches!(value.role,TableRole::Layout|TableRole::ShortFlow|TableRole::FlowGrid),..spacing};
                let text_options_before_figure = spacing.office && value.is_text_options()
                    && (matches!(next, Some(Block::Figure { .. }))
                        || matches!(next, Some(Block::Table { value }) if value.uses_figure_rows() || matches!(value.role, TableRole::Layout | TableRole::DataRow)));
                if value.role==TableRole::FlowGrid {
                    let mut height=0f64;let mut picture=0f64;
                    for row in value.grid().ok()? {
                        let mut line=0f64;
                        let mut column=0usize;
                        for slot in row {
                            let cell=match slot{crate::model::GridCell::Start(cell)=>cell,crate::model::GridCell::Continuation{column_span}=>{column+=column_span as usize;continue;}};
                            let span=cell.column_span as usize;
                            let cell_width=value.columns_mm.get(column..column+span)?.iter().sum::<f64>();column+=span;
                            if crate::short_flow::picture_height(&cell.content).is_some() {
                                picture=picture.max(height_mm_of_content(&cell.content,*value.columns_mm.last()?,metrics,conservative,cell_spacing)?);
                            } else if cell.content.iter().any(|b|matches!(b,Block::FlowBox{..})) {
                                for b in &cell.content {if let Block::FlowBox{content,height_mm,gap_before_mm}=b{
                                    let measured=flow_box_height(content,cell_width,*height_mm,cell_spacing,metrics,conservative)?;
                                    line=line.max(measured+gap_before_mm);
                                }}
                            } else if cell.row_span>1 || cell.content.iter().any(|b|matches!(b,Block::Figure{..})) {
                                picture=picture.max(height_mm_of_content(&cell.content,*value.columns_mm.last()?,metrics,conservative,cell_spacing)?);
                            }
                        }
                        height+=line;
                    }
                    let count=value.rows.iter().flatten().map(|c|picture_count(&c.content)).sum();
                    out.push(Unit::with_pictures(height.max(picture),count));index+=1;continue;
                }
                if value.rows.iter().flatten().any(|cell|cell.row_span!=1){return None;}
                let table_start=out.len();
                for (row_index,row) in value.rows.iter().enumerate(){
                    if value.role==TableRole::QuestionStack&&row_index>0{out.push(Unit::space(spacing.leading_pt*PT_MM));}
                    if value.uses_figure_rows()&&row.iter().all(|cell|!cell.header&&matches!(cell.content.as_slice(),[]|[Block::Figure{..}]|[Block::Figure{..},Block::Caption{..}])){
                        // Both outputs share a highest-picture area and a separate
                        // highest-caption area; those maxima may be in different cells.
                        let(mut picture_height,mut caption_height,mut column)=(0f64,0f64,0usize);
                        let mut has_caption=false;
                        for cell in row{
                            let span=cell.column_span as usize;
                            let cell_width=value.columns_mm.get(column..column+span)?.iter().sum::<f64>();column+=span;
                            if let Some(Block::Figure{value})=cell.content.first(){picture_height=picture_height.max(value.height_mm*scale);}
                            if let Some(Block::Caption{content})=cell.content.get(1){has_caption=true;caption_height=caption_height.max(reader_lines(content,cell_width,caption_font(content,spacing.office),metrics,conservative,spacing.office)?.iter().sum());}
                        }
                        let sequence_after=((!has_caption||spacing.office&&spacing.side_panel)&&width<175.).then(||figure_sequence_after(next,spacing)).flatten();
                        if picture_height>0.{out.push(Unit::with_pictures(picture_height+spacing.figure_before+if has_caption{spacing.caption_gap+caption_height}else{0.}+sequence_after.unwrap_or(if spacing.office&&!spacing.side_panel{spacing.figure_after}else{0.}),row.iter().map(|c|picture_count(&c.content)).sum()));}
                        if !spacing.office&&sequence_after.is_none(){out.push(Unit::space(spacing.figure_after));}
                        continue;
                    }
                    let(mut height,mut column,mut pictures)=(0f64,0usize,0usize);
                    for cell in row{
                        let first_column=column==0;
                        let span=cell.column_span as usize;
                        let cell_width=value.columns_mm.get(column..column+span)?.iter().sum::<f64>();column+=span;
                        if cell.content.is_empty(){continue;}
                        // Word emits ordinary choices as a tabbed paragraph.
                        // Only actual option tables and CSS cells have padding.
                        let padding = if value.role == TableRole::Options && !(spacing.office && value.is_text_options()) { 4. } else { 0. };
                        let units=blocks(&cell.content,cell_width-padding,cell_spacing,scale,metrics,conservative)?;
                        if units.iter().any(|unit|unit.page_break){return None;}
                        let(mut cell_height,mut gap)=(0f64,0f64);
                        for unit in &units{if unit.space{gap=gap.max(unit.height);}else{cell_height+=gap+unit.height;gap=0.;}}
                        if spacing.office&&matches!(value.role,TableRole::Layout|TableRole::ShortFlow|TableRole::QuestionStack){cell_height+=gap;}
                        if spacing.office&&value.role==TableRole::Calculations
                            &&value.rows.get(row_index+1).is_some_and(|row|row.iter().all(|c|c.content.iter().all(|b|matches!(b,Block::AnswerSpace{..})))){cell_height+=gap;}
                        if spacing.office&&index==0&&row_index==0&&first_column&&value.role==TableRole::Layout{cell_height+=first_cell_leading;}
                        if spacing.office && cell.content.last().is_some_and(|b|matches!(b,Block::Table{value}if value.role!=TableRole::Options)){cell_height+=if cell_spacing.side_panel{PT_MM/20.}else{PT_MM};}
                        pictures+=units.iter().map(|unit|unit.pictures).sum::<usize>();
                        height=height.max(cell_height);
                    }
                    if value.role==TableRole::Data{height+=2.;}
                    if height>0.{out.push(Unit::with_pictures(height,pictures));}
                    if spacing.office&&!spacing.flow_text&&value.role==TableRole::Options
                        && !(text_options_before_figure && row_index + 1 == value.rows.len())
                    {out.push(Unit::space(spacing.after_pt*PT_MM));}
                }
                if let Some(content)=&value.caption {
                    let height=reader_lines(content,value.columns_mm.iter().sum(),9.,metrics,conservative,spacing.office)?.iter().sum::<f64>()+1.;
                    if out.len()>table_start {
                        out.last_mut().unwrap().height+=height;
                    } else { out.push(Unit::body(height,false)); }
                }
                if value.uses_figure_rows()&&!spacing.office&&!(width<175.&&figure_sequence_after(next,spacing).is_some()){out.push(Unit::space(spacing.figure_after));}
            }
        }
        index+=1;
    }
    Some(out)
}
fn group(questions:&[ExportQuestion],first:usize,compact:bool,scale:f64,teacher:bool,metrics:&impl PrintMetrics,conservative:bool)->Option<Vec<Unit>>{
    let spacing=Spacing::new(compact);let mut units=vec![];
    for (offset,question) in questions.iter().enumerate(){
        if question.starts_new_page(){units.push(Unit::page_break());}
        units.push(Unit::space(spacing.leading_pt*PT_MM));
        let body=question.numbered_body_blocks(first+offset+1);
        units.extend(blocks(&body,175.,spacing,scale,metrics,conservative)?);
        if teacher{if let Some(answer)=question.answer.as_ref().filter(|answer|answer.reviewed){units.extend(blocks(&answer.blocks,175.,spacing,1.,metrics,conservative)?);}}
        else if question.kind==crate::QuestionKind::Solution{units.extend((0..question.answer_lines).map(|_|Unit::body(5.5,false)));}
    }
    Some(units)
}
fn scale_figures(blocks:&mut [Block],scale:f64){for block in blocks{match block{
    Block::Figure{value}=>{value.width_mm*=scale;value.height_mm*=scale;},
    Block::Table{value}=>for cell in value.rows.iter_mut().flatten(){scale_figures(&mut cell.content,scale);},
    _=>{},
}}}

/// Shared conservative selection followed by restoration for the actual output
/// reader. `office` is true for Word, false for the native PDF/CSS renderer.
pub fn fit_print_pages_for_output(document:&mut ExportDocument,metrics:&impl PrintMetrics,office:bool)->Value{
    fit_print_pages_for_output_with_progress(document,metrics,office,&mut |_|{})
}
pub struct LayoutProgress{pub stage:&'static str,pub percent:u8,pub done:usize,pub total:usize}
pub(crate) fn layout_audit(document:&ExportDocument,metrics:&impl PrintMetrics)->Value{page_tail::audit(document,metrics)}
pub fn fit_print_pages_for_output_with_progress(document:&mut ExportDocument,metrics:&impl PrintMetrics,office:bool,progress:&mut dyn FnMut(LayoutProgress))->Value{
    let preexisting=document.questions.iter().any(|q|q.compact_spacing||q.spacing_reduction>0||q.tight_line_spacing);
    let original=document.clone();
    let mut report=fit_reporting(document,metrics,progress);
    if !preexisting{
        // Joint recovery already restored each contributing row and gap under
        // both budgets. Keep that completed contract when the looser reader's
        // estimate alone cannot distinguish the original and recovered page.
        let reserved=report["joint_page_tail"]["adjustments"].as_array().into_iter().flatten().filter_map(|a|Some((a["first_question"].as_u64()? as usize-1,a["last_question"].as_u64()? as usize))).collect::<Vec<_>>();
        progress(LayoutProgress{stage:"恢复无效压缩",percent:95,done:0,total:0});report["unused_tightening_restoration"]=page_tail::restore_after_joint(document,&original,metrics,office,&reserved);
        report["shared_group_pagination"]=page_tail::keep_shared_groups(document,metrics,office);
        report["output_tail_recovery"] = page_tail::recover_output_tail(document, &original, metrics, office);
        progress(LayoutProgress{stage:"均衡页面题图",percent:97,done:0,total:0});
        report["page_picture_balance"] = page_tail::balance_tail(document, &original, metrics, office);
    }
    if preexisting{report["shared_group_pagination"]=page_tail::keep_shared_groups(document,metrics,office);}
    progress(LayoutProgress{stage:"排版完成",percent:100,done:document.questions.len(),total:document.questions.len()});
    report
}
pub fn fit_print_pages(document:&mut ExportDocument,metrics:&impl PrintMetrics)->Value{
    fit_reporting(document,metrics,&mut |_|{})
}
fn fit_reporting(document:&mut ExportDocument,metrics:&impl PrintMetrics,progress:&mut dyn FnMut(LayoutProgress))->Value{
    let mut report=json!({"adjustments":[],"unknown_groups":0,"uncertain_groups":0,"estimated_geometry":true});
    report["font_geometry"]=json!({"body_natural_pt":metrics.text_height_pt("国Ag",10.5),"body_with_baseline_pt":metrics.text_height_with_baseline_pt("国Ag",10.5)});
    if document.questions.iter().any(|question|question.compact_spacing||question.spacing_reduction>0||question.tight_line_spacing){crate::solution_intro::plan(document,metrics);return report;}
    let automatic=document.questions.iter().enumerate().filter_map(|(i,q)|(q.tail_policy==crate::TailPolicy::AutoFigures).then_some(i)).collect();
    let original_choices=document.clone();
    progress(LayoutProgress{stage:"比较图文布局",percent:0,done:0,total:0});
    if let Some(selection)=figure_choices::select_with_progress(document,metrics,&mut |done,total|progress(LayoutProgress{stage:"比较图文布局",percent:(done*35/total.max(1))as u8,done,total})){report["figure_layout"]=selection;}
    if !document.figure_choices_done{crate::short_flow::arrange(document,metrics);}
    report["whole_page_tail"]=page_tail::arrange_with_progress(document,metrics,&automatic,false,false,&mut |done,total|progress(LayoutProgress{stage:"检查图片分页",percent:35+(done*20/total.max(1))as u8,done,total}));
    let mut seen=std::collections::HashSet::new();
    let exhausted=report["whole_page_tail"]["trials"].as_array().map(|ts|ts.iter().filter(|t|t["picture_scale_percent"]==90&&t["fits"]==false&&seen.insert(t["last_question"].as_u64())).cloned().collect::<Vec<_>>()).unwrap_or_default();
    let mut reselections=vec![];
    for failed in exhausted{
        progress(LayoutProgress{stage:"复核页尾排版方案",percent:55,done:0,total:0});
        let mut diagnostic=Value::Null;
        if let Some((alternative,selection,tail))=page_tail::reselect(&original_choices,document,metrics,&automatic,&mut diagnostic,&failed){
            let prior=report["whole_page_tail"].clone();
            *document=alternative;report["figure_layout"]=selection;report["whole_page_tail"]=tail;
            report["whole_page_tail"]["prior_page_tail"]=prior;
        }
        reselections.push(diagnostic);
    }
    if let Some(first)=reselections.first(){report["whole_page_tail"]["layout_reselection_attempt"]=first.clone();}
    report["whole_page_tail"]["layout_reselection_attempts"]=reselections.into();
    report["individual_solution_recovery"]=figure_choices::recover_solutions(document,metrics);
    report["additional_page_tail"]=page_tail::arrange_with_progress(document,metrics,&automatic,true,false,&mut |done,total|progress(LayoutProgress{stage:"检查正文分页",percent:60+(done*15/total.max(1))as u8,done,total}));
    report["single_reader_page_tail"]=page_tail::arrange_with_progress(document,metrics,&automatic,false,true,&mut |done,total|progress(LayoutProgress{stage:"复核页尾空间",percent:75+(done*8/total.max(1))as u8,done,total}));
    report["combined_page_tail"]=page_tail::combine_with_progress(document,metrics,&automatic,&mut |done,total|progress(LayoutProgress{stage:"组合检查页尾空间",percent:83+(done*10/total.max(1))as u8,done,total}));
    let free_automatic=original_choices.auto_figures.iter().map(|a|a.question).collect();
    report["joint_page_tail"]=page_tail::joint_reselect(document,metrics,&free_automatic,&original_choices,&mut |done,total|progress(LayoutProgress{stage:"联合调整页面题图",percent:93+(done/total.max(1))as u8,done,total}));
    // Every page, including solution pages, has already passed the same reader
    // budgets and bounded adjustment loop. Do not run a second legacy planner.
    let trace=report["whole_page_tail"]["trace"].clone();
    crate::answer_alignment::plan(document,metrics);
    crate::solution_intro::plan(document,metrics);
    report["page_tail_trace"]=trace;
    report["short_question_flows"]=document.short_flows.iter().map(|f|json!({"first_question":f.first+1,"last_question":f.first+f.count})).collect::<Vec<_>>().into();
    report
}
