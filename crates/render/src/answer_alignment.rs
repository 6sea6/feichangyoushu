//! Align terminal choice fields after numbering and local figure bands are final.
use crate::{AnswerAlignment,Block,ExportDocument,Inline,TableRole};
use math_bank_core::print_rules::PrintMetrics;

fn placement(used:Option<f64>,field:f64,width:f64)->AnswerAlignment{
    let preferred=AnswerAlignment::default().inset_mm;
    match used {
        Some(used) if used+field+preferred<=width+1e-8=>AnswerAlignment{inset_mm:preferred,new_line:false,..Default::default()},
        Some(used) if used+field<=width+1e-8=>AnswerAlignment{inset_mm:0.,new_line:false,..Default::default()},
        _=>AnswerAlignment{inset_mm:preferred,new_line:true,..Default::default()},
    }
}
fn blocks(body:&mut [Block],width:f64,metrics:&(impl PrintMetrics + ?Sized)){
    for block in body {match block{
        Block::Paragraph{content}=>{
            let Some(Inline::AnswerSlot{width_mm,fence_width_mm,right_align:Some(_),..})=content.last()else{continue};
            let position=placement(crate::short_flow::last_line_width(&content[..content.len()-1],width,metrics),width_mm+fence_width_mm,width);
            if let Some(Inline::AnswerSlot{right_align,..})=content.last_mut(){*right_align=Some(position);}
        }
        Block::FlowBox{content,..}=>blocks(content,width,metrics),
        Block::Table{value}=>{
            for row in &mut value.rows {
                let mut column=0;
                for cell in row {
                    let end=column+cell.column_span as usize;
                    let local=value.columns_mm[column..end].iter().sum::<f64>()-crate::box_contract::answer_slot_cell_inset_mm(value.role);
                    blocks(&mut cell.content,local,metrics);column=end;
                }
            }
            if matches!(value.role,TableRole::FlowGrid|TableRole::QuestionStack){share_column(value,metrics);}
        }
        _=>{},
    }}
}
// Only the narrow prose column of a local picture band participates. Options,
// picture captions and the full-width fragments outside that band retain their
// own placement rules. Keep the prose width; move only the answer fields.
fn column_paragraphs(body:&mut [Block],f:&mut impl FnMut(&mut Vec<Inline>)){
    for block in body{match block{
        Block::Paragraph{content}=>f(content),
        Block::FlowBox{content,..}=>column_paragraphs(content,f),
        _=>{},
    }}
}
fn share_column(table:&mut crate::Table,metrics:&(impl PrintMetrics + ?Sized)){
    let Some(&width)=table.columns_mm.first()else{return};
    if table.rows.iter().any(|row|row.first().is_some_and(|c|c.header||c.column_span!=1)){return;}
    let(mut count,mut known,mut inset)=(0,true,AnswerAlignment::default().inset_mm);
    for row in &mut table.rows{if let Some(cell)=row.first_mut(){
        column_paragraphs(&mut cell.content,&mut |content|{
            let Some(Inline::AnswerSlot{width_mm,fence_width_mm,right_align:Some(position),..})=content.last()else{return};
            count+=1;
            let field=width_mm+fence_width_mm;
            let Some(used)=crate::short_flow::last_line_width(&content[..content.len()-1],width,metrics)else{known=false;return};
            if field>width{known=false;return;}
            // Office can ignore a right tab which falls slightly before its
            // true inline footprint. Do not turn an approximate formula width
            // into a fractional shared inset: retreat the whole column to its
            // physical edge when one same-line field needs the tight fallback.
            if used+field<=width+1e-8&&position.follows_text(){inset=0.;}
        });
    }}
    if count<2||!known{return;}
    for row in &mut table.rows{if let Some(cell)=row.first_mut(){
        column_paragraphs(&mut cell.content,&mut |content|{
            if let Some(Inline::AnswerSlot{right_align:Some(position),..})=content.last_mut(){
                position.inset_mm=inset;position.shared_column=true;
            }
        });
    }}
}
fn slots(body:&mut [Block],f:&mut impl FnMut(&mut Option<AnswerAlignment>)){
    for block in body{match block{
        Block::Paragraph{content}|Block::AnswerHeading{content}|Block::Caption{content}=>for inline in content{if let Inline::AnswerSlot{right_align,..}=inline{f(right_align);}},
        Block::FlowBox{content,..}=>slots(content,f),
        Block::Table{value}=>for cell in value.rows.iter_mut().flatten(){slots(&mut cell.content,f);},
        _=>{},
    }}
}
pub(crate) fn plan(document:&mut ExportDocument,metrics:&(impl PrintMetrics + ?Sized)){
    let body_width = document.layout_spec.body_width_mm();
    for (i,question) in document.questions.iter_mut().enumerate(){
        // Number/score widths must participate without saving a second number.
        let mut numbered=question.numbered_body_blocks(i+1);
        blocks(&mut numbered,body_width,metrics);
        let mut positions=vec![];slots(&mut numbered,&mut |a|positions.push(*a));
        let mut positions=positions.into_iter();slots(&mut question.blocks,&mut |a|*a=positions.next().unwrap());
    }
    for flow in &mut document.short_flows{
        blocks(&mut flow.prefix,body_width,metrics);
        let mut table=[Block::Table{value:flow.table.clone()}];blocks(&mut table,body_width,metrics);
        if let Block::Table{value}=&table[0]{flow.table=value.clone();}
        blocks(&mut flow.suffix,body_width,metrics);
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use math_bank_core::{export_tree::Node,print_rules::PT_MM};
    struct ColumnMetrics(bool);
    impl PrintMetrics for ColumnMetrics{
        fn text_width_pt(&self,text:&str,_:f64)->Option<f64>{self.0.then_some(text.chars().count()as f64/PT_MM)}
        fn text_height_pt(&self,_:&str,font:f64)->Option<f64>{self.0.then_some(font)}
        fn math_size_pt(&self,_:&Node,font:f64)->Option<(f64,f64)>{self.0.then_some((font,font))}
        fn image_size_px(&self,_:&str)->Option<(f64,f64)>{None}
    }
    fn field(chars:usize)->Block{
        Block::Paragraph{content:vec![Inline::Text{text:"甲".repeat(chars),style:crate::TextStyle::Normal},Inline::AnswerSlot{width_mm:8.,fence_width_mm:2.,parentheses:Some("()".into()),marker_width_mm:0.,right_align:Some(Default::default())}]}
    }
    fn grid(long:usize)->crate::Table{
        let cell=|content|crate::TableCell{content,column_span:1,row_span:1,header:false};
        crate::Table{role:TableRole::FlowGrid,caption:None,columns_mm:vec![100.,3.,72.],rows:vec![
            vec![cell(vec![Block::FlowBox{content:vec![field(long)],height_mm:10.,gap_before_mm:0.}]),cell(vec![]),cell(vec![])],
            vec![cell(vec![field(10)]),cell(vec![]),cell(vec![])],
        ]}
    }
    #[test]fn local_band_fields_share_a_safe_axis_without_changing_prose_or_ordinary_fields(){
        for role in [TableRole::FlowGrid,TableRole::QuestionStack]{for (long,expected) in [(50,AnswerAlignment::default().inset_mm),(87,0.),(90,0.),(95,AnswerAlignment::default().inset_mm)]{
            let mut d=crate::prototype_document();d.questions.truncate(1);
            d.questions[0].number_embedded=true;d.questions[0].answer_lines=0;
            let mut table=grid(long);table.role=role;
            d.questions[0].blocks=vec![field(20),Block::Table{value:table},field(20)];
            let before=d.clone();plan(&mut d,&ColumnMetrics(true));
            let mut positions=vec![];slots(&mut d.questions[0].blocks,&mut |p|positions.push(p.unwrap()));
            assert_eq!(positions.len(),4);
            assert_eq!(positions[0],AnswerAlignment::default());assert_eq!(positions[3],AnswerAlignment::default());
            for p in &positions[1..3]{assert!(p.shared_column);assert!(!p.follows_text());assert!((p.inset_mm-expected).abs()<1e-8);}
            assert_eq!(positions[1].new_line,long==95);
            let once=d.clone();plan(&mut d,&ColumnMetrics(true));assert_eq!(once,d);
            let mut renamed=before.clone();renamed.questions[0].stable_id="different".into();renamed.questions[0].original_number="207".into();plan(&mut renamed,&ColumnMetrics(true));
            let mut renamed_positions=vec![];slots(&mut renamed.questions[0].blocks,&mut |p|renamed_positions.push(p.unwrap()));assert_eq!(positions,renamed_positions);
            let mut cleaned=d.clone();let mut original=before;
            for value in [&mut cleaned,&mut original]{slots(&mut value.questions[0].blocks,&mut |p|*p=None);}
            assert_eq!(cleaned,original,"Only terminal placement metadata may change");
            let html=crate::print_html(&d).unwrap();assert_eq!(html.matches("data-shared-column=\"1\"").count(),2);
            let mut zip=zip::ZipArchive::new(std::io::Cursor::new(crate::docx_bytes(&d).unwrap())).unwrap();
            let mut xml=String::new();std::io::Read::read_to_string(&mut zip.by_name("word/document.xml").unwrap(),&mut xml).unwrap();
            let target=((100.-expected)*1440./25.4).round() as u32;
            assert_eq!(xml.matches(&format!("w:val=\"right\" w:pos=\"{target}\"")).count(),2);
            assert!(!xml.contains("<w:br/>"),"Shared alignment must not insert estimated hard breaks");
        }}
    }
    #[test]fn old_models_single_fields_unknown_geometry_and_other_tables_keep_existing_fallbacks(){
        let old:AnswerAlignment=serde_json::from_value(serde_json::json!({"inset_mm":0.,"new_line":false})).unwrap();
        assert!(!old.shared_column&&old.follows_text());
        for (role,known,single) in [(TableRole::Layout,true,false),(TableRole::FlowGrid,false,false),(TableRole::FlowGrid,true,true)]{
            let mut value=grid(90);value.role=role;if single{value.rows.pop();}
            let mut body=vec![Block::Table{value}];blocks(&mut body,175.,&ColumnMetrics(known));
            let mut positions=vec![];slots(&mut body,&mut |p|positions.push(p.unwrap()));
            assert!(positions.iter().all(|p|!p.shared_column));
            if known{assert!(positions[0].follows_text());}else{assert!(positions[0].new_line);}
        }
    }
    #[test]fn tight_same_line_follows_text_while_wrapped_fields_keep_their_inset(){
        let inset=AnswerAlignment::default().inset_mm;
        assert_eq!(placement(Some(70.),10.,100.),AnswerAlignment{inset_mm:inset,new_line:false,..Default::default()});
        assert_eq!(placement(Some(87.),10.,100.),AnswerAlignment{inset_mm:0.,new_line:false,..Default::default()});
        assert_eq!(placement(Some(93.),10.,100.),AnswerAlignment{inset_mm:inset,new_line:true,..Default::default()});
        assert!(placement(None,10.,90.).new_line);
        assert_eq!(placement(Some(0.),8.,10.).inset_mm,0.);
    }
    #[test]fn closing_punctuation_retreat_is_included_before_selecting_inline_fallback(){
        use math_bank_core::{export_tree::Node,print_rules::{PrintMetrics,PT_MM}};
        struct Metrics;
        impl PrintMetrics for Metrics{
            fn text_width_pt(&self,text:&str,font:f64)->Option<f64>{Some(text.chars().count()as f64*font)}
            fn text_height_pt(&self,_:&str,font:f64)->Option<f64>{Some(font)}
            fn math_size_pt(&self,_:&Node,_:f64)->Option<(f64,f64)>{None}
            fn image_size_px(&self,_:&str)->Option<(f64,f64)>{None}
        }
        for (width,prefix,punctuation,tail,last_chars) in [(175.,47,"，",43,45.),(175.,46,"，。",42,45.),(90.,24,"，",20,22.)]{
            let content=[Inline::Text{text:format!("{}{}{}","甲".repeat(prefix),punctuation,"乙".repeat(tail)),style:crate::TextStyle::Normal}];
            let used=crate::short_flow::last_line_width(&content,width,&Metrics).unwrap();
            assert!((used-last_chars*10.5*PT_MM).abs()<1e-8);
            let position=placement(Some(used),10.,width);
            assert!(position.new_line&&!position.follows_text(),"Punctuation cannot begin the previous wrap's next line");
        }
    }
}
