//! Align terminal choice fields after numbering and local figure bands are final.
use crate::{AnswerAlignment,Block,ExportDocument,Inline,TableRole};
use math_bank_core::print_rules::PrintMetrics;

fn placement(used:Option<f64>,field:f64,width:f64)->AnswerAlignment{
    let preferred=AnswerAlignment::default().inset_mm;
    match used {
        Some(used) if used+field+preferred<=width+1e-8=>AnswerAlignment{inset_mm:preferred,new_line:false},
        Some(used) if used+field<=width+1e-8=>AnswerAlignment{inset_mm:0.,new_line:false},
        _=>AnswerAlignment{inset_mm:preferred,new_line:true},
    }
}
fn blocks(body:&mut [Block],width:f64,metrics:&impl PrintMetrics){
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
                    let local=value.columns_mm[column..end].iter().sum::<f64>()-match value.role{TableRole::Options|TableRole::Calculations=>4.,TableRole::Data=>2.,_=>0.};
                    blocks(&mut cell.content,local,metrics);column=end;
                }
            }
        }
        _=>{},
    }}
}
fn slots(body:&mut [Block],f:&mut impl FnMut(&mut Option<AnswerAlignment>)){
    for block in body{match block{
        Block::Paragraph{content}|Block::Caption{content}=>for inline in content{if let Inline::AnswerSlot{right_align,..}=inline{f(right_align);}},
        Block::FlowBox{content,..}=>slots(content,f),
        Block::Table{value}=>for cell in value.rows.iter_mut().flatten(){slots(&mut cell.content,f);},
        _=>{},
    }}
}
pub(crate) fn plan(document:&mut ExportDocument,metrics:&impl PrintMetrics){
    for (i,question) in document.questions.iter_mut().enumerate(){
        // Number/score widths must participate without saving a second number.
        let mut numbered=question.numbered_body_blocks(i+1);
        blocks(&mut numbered,175.,metrics);
        let mut positions=vec![];slots(&mut numbered,&mut |a|positions.push(*a));
        let mut positions=positions.into_iter();slots(&mut question.blocks,&mut |a|*a=positions.next().unwrap());
    }
    for flow in &mut document.short_flows{
        blocks(&mut flow.prefix,175.,metrics);
        let mut table=[Block::Table{value:flow.table.clone()}];blocks(&mut table,175.,metrics);
        if let Block::Table{value}=&table[0]{flow.table=value.clone();}
        blocks(&mut flow.suffix,175.,metrics);
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn tight_same_line_follows_text_while_wrapped_fields_keep_their_inset(){
        let inset=AnswerAlignment::default().inset_mm;
        assert_eq!(placement(Some(70.),10.,100.),AnswerAlignment{inset_mm:inset,new_line:false});
        assert_eq!(placement(Some(87.),10.,100.),AnswerAlignment{inset_mm:0.,new_line:false});
        assert_eq!(placement(Some(93.),10.,100.),AnswerAlignment{inset_mm:inset,new_line:true});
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
