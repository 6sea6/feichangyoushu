//! Conservative, bounded page-tail adjustments shared by Word and PDF.
//! This selects export-copy geometry; each output engine still paginates naturally.
use crate::{Block,ExportDocument,ExportQuestion,Inline,TableRole};
use math_bank_core::{export_tree,print_rules::{PrintMetrics,PT_MM}};
use serde_json::{Value,json};

const PAGE_HEIGHT:f64=297.-16.5-15.5;
// Reader rounding and inline-picture baselines need a small residual allowance;
// text leading itself is measured from the actual export fonts below.
const SAFE_BOTTOM:f64=1.;
#[derive(Clone,Copy)]
pub(crate) struct Spacing{pub leading_pt:f64,pub after_pt:f64,pub figure_before:f64,pub caption_gap:f64,pub figure_after:f64}
impl Spacing{
    pub fn new(compact:bool)->Self{if compact{Self{leading_pt:4.,after_pt:1.5,figure_before:0.5,caption_gap:0.5,figure_after:1.}}else{Self{leading_pt:8.,after_pt:3.,figure_before:1.,caption_gap:1.,figure_after:2.}}}
}
#[derive(Clone,Copy)]
struct Unit{height:f64,space:bool,figure:bool,page_break:bool}
impl Unit{
    fn body(height:f64,figure:bool)->Self{Self{height,space:false,figure,page_break:false}}
    fn space(height:f64)->Self{Self{height,space:true,figure:false,page_break:false}}
    fn page_break()->Self{Self{height:0.,space:false,figure:false,page_break:true}}
}
#[derive(Clone,Copy)]
struct Cursor{page:usize,used:f64,space:f64,known:bool}
impl Cursor{
    fn advance(&mut self,units:&[Unit])->Option<Vec<usize>>{
        let mut figures=vec![];
        for unit in units{
            if unit.page_break{self.page+=1;self.used=0.;self.space=0.;self.known=true;continue;}
            if !self.known{return None;}
            if unit.space{self.space=self.space.max(unit.height);continue;}
            if !unit.height.is_finite()||unit.height>PAGE_HEIGHT-SAFE_BOTTOM{return None;}
            let gap=if self.used>0.{self.space}else{0.};
            if self.used+gap+unit.height>PAGE_HEIGHT-SAFE_BOTTOM{self.page+=1;self.used=0.;self.space=0.;}else{self.used+=gap;}
            self.used+=unit.height;self.space=0.;
            if unit.figure{figures.push(self.page);}
        }
        Some(figures)
    }
}
fn finite(value:f64)->Option<f64>{(value.is_finite()&&value>=0.).then_some(value)}
fn lines(items:&[Inline],width:f64,font:f64,metrics:&impl PrintMetrics,conservative:bool)->Option<Vec<f64>>{
    let measured=|text:&str,size:f64|if conservative{metrics.text_height_with_baseline_pt(text,size)}else{metrics.text_height_pt(text,size)};
    // The paragraph mark can use the CJK body face even on a Latin-only line.
    let base=finite(measured("国Ag",font)?)?.max(font)*1.2*PT_MM;
    let mut boxes=vec![];
    for item in items{match item{
        Inline::Break=>boxes.push(None),
        Inline::Blank{width_mm}=>boxes.push(Some((*width_mm,base))),
        Inline::Formula{value}=>{
            let tree=export_tree::parse(&value.to_mathml().ok()?);
            let math=tree.children.iter().find_map(|child|child.element())?;
            let(w,h)=metrics.math_size_pt(math,font)?;
            boxes.push(Some((finite(w)?*PT_MM,(finite(h)?*PT_MM).max(base))));
        }
        Inline::Text{text,..}|Inline::StyledText{text,..}=>{
            let size=if let Inline::StyledText{formatting,..}=item{formatting.size_pt.unwrap_or(font)}else{font};
            let height=finite(measured(text,size)?)?.max(size)*1.2*PT_MM;
            for character in text.chars(){boxes.push(Some((finite(metrics.text_width_pt(&character.to_string(),size)?)?*PT_MM,height)));}
        }
    }}
    let(mut result,mut used,mut height)=(vec![],0.,base);
    for item in boxes{match item{
        None=>{result.push(height);used=0.;height=base;}
        Some((w,h))=>{if w>width{return None;}if used>0.&&used+w>width{result.push(height);used=0.;height=base;}used+=w;height=height.max(h);}
    }}
    result.push(height);Some(result)
}
fn paragraph(out:&mut Vec<Unit>,heights:Vec<f64>){
    if heights.len()<=3{out.push(Unit::body(heights.iter().sum(),false));return;}
    out.push(Unit::body(heights[..2].iter().sum(),false));
    for height in &heights[2..heights.len()-2]{out.push(Unit::body(*height,false));}
    out.push(Unit::body(heights[heights.len()-2..].iter().sum(),false));
}
fn blocks(contents:&[Block],width:f64,spacing:Spacing,scale:f64,metrics:&impl PrintMetrics,conservative:bool)->Option<Vec<Unit>>{
    let mut out=vec![];let mut index=0;
    while index<contents.len(){
        let block=&contents[index];let next=contents.get(index+1);
        match block{
            Block::Paragraph{content}=>{
                paragraph(&mut out,lines(content,width,10.5,metrics,conservative)?);
                let before_figure=matches!(next,Some(Block::Figure{..}|Block::Table{value:crate::Table{role:TableRole::Figures|TableRole::Layout,..}}));
                if !before_figure{out.push(Unit::space(if spacing.after_pt==3.{2.}else{spacing.after_pt*PT_MM}));}
            }
            // Word can retain body-style paragraph leading around a 9pt caption.
            // Budget that leading without changing the visible caption's font.
            Block::Caption{content}=>{paragraph(&mut out,lines(content,width,10.5,metrics,conservative)?);out.push(Unit::space(spacing.figure_after));}
            Block::Formula{value}=>{let items=vec![Inline::Formula{value:value.clone()}];paragraph(&mut out,lines(&items,width,10.5,metrics,conservative)?);out.push(Unit::space(spacing.after_pt*PT_MM));}
            Block::Figure{value}=>{
                let mut height=value.height_mm*scale+spacing.figure_before;
                if let Some(Block::Caption{content})=next{height+=spacing.caption_gap+lines(content,width,10.5,metrics,conservative)?.iter().sum::<f64>();index+=1;}
                out.push(Unit::body(height,true));out.push(Unit::space(spacing.figure_after));
            }
            Block::PageBreak=>out.push(Unit::page_break()),
            Block::AnswerSpace{lines}=>out.push(Unit::body(f64::from(*lines)*5.5,false)),
            Block::Table{value}=>{
                if value.rows.iter().flatten().any(|cell|cell.row_span!=1){return None;}
                for row in &value.rows{
                    if value.role==TableRole::Figures&&row.iter().all(|cell|!cell.header&&matches!(cell.content.as_slice(),[]|[Block::Figure{..}]|[Block::Figure{..},Block::Caption{..}])){
                        // Both outputs share a highest-picture area and a separate
                        // highest-caption area; those maxima may be in different cells.
                        let(mut picture_height,mut caption_height,mut column)=(0f64,0f64,0usize);
                        let mut has_caption=false;
                        for cell in row{
                            let span=cell.column_span as usize;
                            let cell_width=value.columns_mm.get(column..column+span)?.iter().sum::<f64>();column+=span;
                            if let Some(Block::Figure{value})=cell.content.first(){picture_height=picture_height.max(value.height_mm*scale);}
                            if let Some(Block::Caption{content})=cell.content.get(1){has_caption=true;caption_height=caption_height.max(lines(content,cell_width,10.5,metrics,conservative)?.iter().sum());}
                        }
                        if picture_height>0.{out.push(Unit::body(picture_height+spacing.figure_before+if has_caption{spacing.caption_gap+caption_height}else{0.},true));}
                        out.push(Unit::space(spacing.figure_after));
                        continue;
                    }
                    let(mut height,mut column,mut has_figure)=(0f64,0usize,false);
                    for cell in row{
                        let span=cell.column_span as usize;
                        let cell_width=value.columns_mm.get(column..column+span)?.iter().sum::<f64>();column+=span;
                        if cell.content.is_empty(){continue;}
                        let units=blocks(&cell.content,cell_width-if value.role==TableRole::Options{4.}else{0.},spacing,scale,metrics,conservative)?;
                        if units.iter().any(|unit|unit.page_break){return None;}
                        let(mut cell_height,mut gap)=(0f64,0f64);
                        for unit in &units{if unit.space{gap=gap.max(unit.height);}else{cell_height+=gap+unit.height;gap=0.;}}
                        has_figure|=units.iter().any(|unit|unit.figure);
                        height=height.max(cell_height);
                    }
                    if value.role==TableRole::Data{height+=2.;}
                    if height>0.{out.push(Unit::body(height,has_figure));}
                }
                if value.role==TableRole::Figures{out.push(Unit::space(spacing.figure_after));}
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
        else if question.kind==crate::QuestionKind::Solution&&question.answer_lines>0{units.push(Unit::body(f64::from(question.answer_lines)*5.5,false));}
    }
    Some(units)
}
fn scale_figures(blocks:&mut [Block],scale:f64){for block in blocks{match block{
    Block::Figure{value}=>{value.width_mm*=scale;value.height_mm*=scale;},
    Block::Table{value}=>for cell in value.rows.iter_mut().flatten(){scale_figures(&mut cell.content,scale);},
    _=>{},
}}}

pub fn fit_print_pages(document:&mut ExportDocument,metrics:&impl PrintMetrics)->Value{
    let mut report=json!({"adjustments":[],"unknown_groups":0,"uncertain_groups":0,"estimated_geometry":true});
    if document.questions.iter().any(|question|question.compact_spacing){return report;}
    let mut cursor=Cursor{page:1,used:0.,space:0.,known:true};
    let mut upper=cursor;
    let title=vec![Inline::Text{text:document.title.clone(),style:crate::TextStyle::Normal}];
    if let Some(heights)=lines(&title,175.,16.,metrics,false){
        let mut header=vec![Unit::body(heights.iter().sum(),false),Unit::space(5.)];
        let mut upper_header=header.clone();
        if !document.teacher{
            let student=vec![Inline::Text{text:"姓名：____________　班级：____________　日期：____________".into(),style:crate::TextStyle::Normal}];
            if let Some(heights)=lines(&student,175.,10.5,metrics,false){header.extend([Unit::body(heights.iter().sum(),false),Unit::space(5.)]);}else{cursor.known=false;}
            if let Some(heights)=lines(&student,175.,10.5,metrics,true){upper_header.extend([Unit::body(heights.iter().sum(),false),Unit::space(5.)]);}else{upper.known=false;}
        }
        if cursor.advance(&header).is_none(){cursor.known=false;}
        if upper.advance(&upper_header).is_none(){upper.known=false;}
    }else{cursor.known=false;upper.known=false;}
    let mut start=0;
    while start<document.questions.len(){
        let mut end=start+1;
        if document.questions[start].figure_group_start{
            while end<document.questions.len()&&!document.questions[end-1].figure_group_end{end+=1;}
        }
        let original_cursor=cursor;let original_upper=upper;
        let baseline=group(&document.questions[start..end],start,false,1.,document.teacher,metrics,false).and_then(|units|cursor.advance(&units));
        let upper_baseline=group(&document.questions[start..end],start,false,1.,document.teacher,metrics,true).and_then(|units|upper.advance(&units));
        if let Some(pages)=baseline{
            // A larger reader allowance alone cannot justify compressing a page.
            // Require overflow even in the natural-font budget, and fit in the
            // conservative budget. Divergent page estimates keep natural layout.
            if upper_baseline.as_ref().is_some_and(|upper_pages|upper_pages!=&pages)||original_upper.page!=original_cursor.page{report["uncertain_groups"]=(report["uncertain_groups"].as_u64().unwrap()+1).into();}
            if upper_baseline.is_some()&&original_cursor.known&&original_upper.known&&original_upper.page==original_cursor.page&&pages.iter().any(|page|*page>original_cursor.page){
                for percent in (90..=100).rev(){
                    let scale=f64::from(percent)/100.;let mut candidate=original_upper;
                    let trial=group(&document.questions[start..end],start,true,scale,document.teacher,metrics,true).and_then(|units|candidate.advance(&units));
                    if let Some(new_pages)=trial{
                        if new_pages.len()==pages.len()&&new_pages.iter().all(|page|*page==original_cursor.page)&&new_pages.iter().zip(&pages).any(|(a,b)|a<b){
                            for question in &mut document.questions[start..end]{question.compact_spacing=true;scale_figures(&mut question.blocks,scale);}
                            report["adjustments"].as_array_mut().unwrap().push(json!({"first_question":start+1,"last_question":end,"spacing":"compact","scale_percent":percent,"figure_pages_before":pages,"figure_pages_after":new_pages}));
                            upper=candidate;
                            cursor=original_cursor;
                            if group(&document.questions[start..end],start,true,1.,document.teacher,metrics,false).and_then(|units|cursor.advance(&units)).is_none(){cursor.known=false;}
                            break;
                        }
                    }
                }
            }
        }else{
            cursor.known=false;report["unknown_groups"]=(report["unknown_groups"].as_u64().unwrap()+1).into();
        }
        if upper_baseline.is_none(){upper.known=false;}
        start=end;
    }
    report
}
