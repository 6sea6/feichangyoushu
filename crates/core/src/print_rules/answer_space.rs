//! Geometry-only answer area estimates; renderer measurements are injected.
use crate::export_tree::{Node,Tree,BLOCK_TAGS,SKIP_TAGS};
use super::{PrintMetrics,PT_MM,FONT_PT,PAGE_WIDTH_MM,LINE_MM};
use super::figure_size::{figure_rows_mm,resolve_print_size,panel_grid_from_attrs,FIGURE_GAP_MM,FIGURE_TEXT_GAP_MM,MIN_TEXT_WIDTH_MM};
#[derive(Debug,serde::Serialize)]pub struct CreditRow{pub images:usize,pub logical_columns:usize,pub height_mm:f64,pub text_overlap_mm:f64,pub credit_mm:f64}
#[derive(Debug,serde::Serialize)]pub struct AnswerSpace{pub lines:u32,pub credit_mm:f64,pub rows:Vec<CreditRow>}
pub const TEXT_LINE_MM:f64=FONT_PT*1.2*PT_MM;
pub const PARAGRAPH_GAP_MM:f64=2.;
fn whitespace(ch:char)->bool{ch.is_whitespace()||('\u{1c}'..='\u{1f}').contains(&ch)}
fn classes(node:&Node,values:&[&str])->bool{values.iter().any(|value|node.has_class(value))}
fn skip(node:&Node)->bool{SKIP_TAGS.contains(&node.tag.as_str())||classes(node,&["figure-caption","slide-head","lesson-label","slide-title"])}
fn measured(value:f64)->Option<f64>{if value.is_finite()&&value>=0.{Some(value)}else{None}}
fn text_width(metrics:&impl PrintMetrics,text:&str,font:f64)->Option<f64>{measured(metrics.text_width_pt(text,font)?)}
fn html_to_math(tree:&Tree)->Node{match tree{Tree::Text(text)=>Node{tag:"mtext".into(),attrs:Vec::new(),children:vec![Tree::Text(text.clone())]},Tree::Element(node)if node.tag=="math"=>Node{tag:"mrow".into(),attrs:Vec::new(),children:node.children.clone()},Tree::Element(node)=>Node{tag:"mrow".into(),attrs:Vec::new(),children:node.children.iter().map(|child|html_to_math(child).into()).collect()}}}
pub fn fraction_math(node:&Node,exact:bool)->Option<Node>{let children=node.children.iter().filter_map(Tree::element).collect::<Vec<_>>();if children.len()<2||(exact&&children.len()!=2){return None}Some(Node{tag:"math".into(),attrs:Vec::new(),children:vec![Node{tag:"mfrac".into(),attrs:Vec::new(),children:children[..2].iter().map(|child|html_to_math(&Tree::Element((*child).clone())).into()).collect()}.into()]})}
fn graphic(node:&Node)->bool{["img","svg"].contains(&node.tag.as_str())||node.children.iter().filter_map(Tree::element).any(graphic)}
fn graphic_width(node:&Node,inherited:f64)->Option<f64>{let width=match node.attr("data-print-width-mm"){Some(value)=>value.parse().ok()?,None=>inherited};if node.tag=="img"{Some(width/PT_MM)}else{let mut result:f64=0.;for child in node.children.iter().filter_map(Tree::element){result=result.max(graphic_width(child,width)?);}Some(result)}}
fn choice_width(tree:&Tree,metrics:&impl PrintMetrics,font:f64)->Option<f64>{match tree{Tree::Text(text)=>text_width(metrics,text,font),Tree::Element(node)=>{if SKIP_TAGS.contains(&node.tag.as_str()){return Some(0.)}if node.tag=="math"{return measured(metrics.math_size_pt(node,font)?.0)}if ["sub","sup"].contains(&node.tag.as_str()){return Some(text_width(metrics,&node.text(),font)?*0.7)}if node.has_class("fraction"){if let Some(math)=fraction_math(node,false){return measured(metrics.math_size_pt(&math,font)?.0)}}let mut result=0.;for child in &node.children{result+=choice_width(child,metrics,font)?}Some(result)}}}
pub fn option_columns(choices:&[Node],available_pt:f64,metrics:&impl PrintMetrics,font_pt:f64,gap_pt:f64,explicit_classes:&[&str])->Option<usize>{
    if choices.iter().any(graphic){let longest=choices.iter().map(|node|node.text().chars().count()).max().unwrap_or(0);let limit=if explicit_classes.contains(&"cols1")||longest>35{1}else if explicit_classes.contains(&"cols2")||longest>16{2}else{4};let mut required:f64=0.;for choice in choices{required=required.max(graphic_width(choice,0.)?)}return Some([4,2,1].into_iter().find(|count|*count<=limit&&required<=(available_pt-(*count-1)as f64*gap_pt)/ *count as f64).unwrap_or(1))}
    // Both document renderers reserve 2 mm at each side of a text cell.
    // The historical 8 pt gap is smaller than that physical padding.
    let padding_pt=gap_pt.max(4./PT_MM);
    let mut widest:f64=0.;for choice in choices{widest=widest.max(choice_width(&choice.clone().into(),metrics,font_pt)?)}Some([4,2,1].into_iter().find(|columns|widest+padding_pt<=available_pt/ *columns as f64).unwrap_or(1))
}
#[derive(Clone,Copy)]enum InlineBox{Break,Size(f64,f64)}
fn inline_boxes(tree:&Tree,metrics:&impl PrintMetrics,output:&mut Vec<InlineBox>)->Option<()>{
    let node=match tree{Tree::Text(text)=>{let mut pending_space=false;for ch in text.chars(){let ch=if whitespace(ch){if pending_space{continue}pending_space=true;' '}else{pending_space=false;ch};output.push(InlineBox::Size(text_width(metrics,&ch.to_string(),FONT_PT)?*PT_MM,TEXT_LINE_MM));}return Some(())},Tree::Element(node)=>node};
    if skip(node){return Some(())}if node.tag=="br"{output.push(InlineBox::Break);return Some(())}if ["img","svg","table","pre"].contains(&node.tag.as_str()){return None}
    if node.tag=="math"||node.has_class("fraction"){let math=if node.tag=="math"{node.clone()}else{fraction_math(node,true)?};let(width,height)=metrics.math_size_pt(&math,FONT_PT)?;output.push(InlineBox::Size(measured(width)?*PT_MM,TEXT_LINE_MM.max(measured(height)?*PT_MM)));return Some(())}
    if node.has_class("blank")||node.has_class("answer-parentheses"){let width=crate::answer_slots::width_mm(node).unwrap_or(16.);let fences=node.attr("data-fence-width-mm").unwrap_or("0").parse::<f64>().ok()?;output.push(InlineBox::Size(width+fences,TEXT_LINE_MM));return Some(())}
    for child in &node.children{inline_boxes(child,metrics,output)?}Some(())
}
fn paragraph(items:&[InlineBox],width_mm:f64)->Option<f64>{if items.is_empty(){return Some(0.)}let(mut height,mut used,mut line_height)=(0.,0.,TEXT_LINE_MM);for item in items{match *item{InlineBox::Break=>{height+=line_height;used=0.;line_height=TEXT_LINE_MM},InlineBox::Size(width,box_height)=>{if width>width_mm{return None}if used!=0.&&used+width>width_mm{height+=line_height;used=0.;line_height=TEXT_LINE_MM}used+=width;line_height=line_height.max(box_height)}}}Some(height+line_height+PARAGRAPH_GAP_MM)}
fn measure_tree(tree:&Tree,width:f64,metrics:&impl PrintMetrics)->Option<f64>{
    let node=match tree{Tree::Text(text)=>{if text.trim_matches(whitespace).is_empty(){return Some(0.)}let mut boxes=Vec::new();inline_boxes(tree,metrics,&mut boxes)?;return paragraph(&boxes,width)},Tree::Element(node)=>node};
    if skip(node){return Some(0.)}
    if classes(node,&["explicit-gap","page-break","figure-anchor","anchored-figure","anchored-figure-panel","source-panel","calculation-items","calculation-space"])||node.has_attr("data-answer-lines"){return None}
    if node.has_class("options"){let choices=node.children.iter().filter_map(Tree::element).cloned().collect::<Vec<_>>();if choices.is_empty(){return Some(0.)}let classes=node.attr("class").unwrap_or("").split_whitespace().collect::<Vec<_>>();let columns=option_columns(&choices,width/PT_MM,metrics,FONT_PT,8.,&classes)?;let cell=(width-3.*(columns-1)as f64)/columns as f64;let heights=choices.iter().map(|choice|text_height_mm(choice,cell,metrics)).collect::<Option<Vec<_>>>()?;return Some(heights.chunks(columns).map(|row|row.iter().copied().fold(0.,f64::max)).sum())}
    if node.has_class("print-table-row"){return node.children.iter().filter_map(Tree::element).map(|table|super::table_layout::height_mm(table,width,metrics)).collect::<Option<Vec<_>>>()?.into_iter().reduce(f64::max)}
    if node.tag=="table"{return super::table_layout::height_mm(node,width,metrics)}
    if node.has_class("subitems")&&!super::subquestions::ordinary_list(node){return None}
    if ["pre","img","svg"].contains(&node.tag.as_str())||classes(node,&["options","print-layout-right","print-layout-side","figure-group"]){return None}
    if node.children.iter().filter_map(Tree::element).any(|child|BLOCK_TAGS.contains(&child.tag.as_str())||child.tag=="table"){let(mut height,mut inline)=(0.,Vec::new());for child in &node.children{if child.element().is_some_and(|child|BLOCK_TAGS.contains(&child.tag.as_str())||child.tag=="table"){height+=paragraph(&inline,width)?;inline.clear();height+=measure_tree(child,width,metrics)?}else{inline_boxes(child,metrics,&mut inline)?}}return Some(height+paragraph(&inline,width)?)}
    let mut boxes=Vec::new();inline_boxes(tree,metrics,&mut boxes)?;paragraph(&boxes,width)
}
pub fn text_height_mm(node:&Node,width_mm:f64,metrics:&impl PrintMetrics)->Option<f64>{if !width_mm.is_finite()||width_mm<15.{None}else{measure_tree(&node.clone().into(),width_mm,metrics)}}
pub(super) fn table_cell_height_mm(node:&Node,width_mm:f64,metrics:&impl PrintMetrics)->Option<f64>{if !width_mm.is_finite()||width_mm<=0.{None}else{measure_tree(&node.clone().into(),width_mm,metrics)}}
pub fn natural_text_widths_mm(node:&Node,metrics:&impl PrintMetrics)->Option<Vec<f64>>{
    fn flush(used:&mut f64,widths:&mut Vec<f64>){if *used!=0.{widths.push(*used)}*used=0.;}
    fn inline(tree:&Tree,metrics:&impl PrintMetrics,used:&mut f64,widths:&mut Vec<f64>)->Option<()>{let mut boxes=Vec::new();inline_boxes(tree,metrics,&mut boxes)?;for item in boxes{match item{InlineBox::Break=>flush(used,widths),InlineBox::Size(width,_)=>*used+=width}}Some(())}
    fn visit(tree:&Tree,metrics:&impl PrintMetrics,used:&mut f64,widths:&mut Vec<f64>)->Option<()>{let node=match tree{Tree::Text(text)=>{if !text.trim_matches(whitespace).is_empty(){inline(tree,metrics,used,widths)?}return Some(())},Tree::Element(node)=>node};if skip(node){return Some(())}if node.has_class("subitems")&&!super::subquestions::ordinary_list(node){return None}if ["table","img","svg","pre"].contains(&node.tag.as_str())||classes(node,&["options","calculation-items","cols2","cols3","cols4"]){return None}if node.children.iter().filter_map(Tree::element).any(|child|BLOCK_TAGS.contains(&child.tag.as_str())){for child in &node.children{if child.element().is_some_and(|child|BLOCK_TAGS.contains(&child.tag.as_str())){flush(used,widths);visit(child,metrics,used,widths)?}else{inline(child,metrics,used,widths)?}}flush(used,widths)}else{for child in &node.children{inline(child,metrics,used,widths)?}flush(used,widths)}Some(())}
    let(mut used,mut widths)=(0.,Vec::new());visit(&node.clone().into(),metrics,&mut used,&mut widths)?;flush(&mut used,&mut widths);if widths.is_empty(){None}else{Some(widths)}
}
pub fn side_panel_width_mm(widths:&[f64])->f64{(PAGE_WIDTH_MM-MIN_TEXT_WIDTH_MM-FIGURE_TEXT_GAP_MM).min(widths.iter().sum::<f64>()+FIGURE_GAP_MM*(widths.len()as f64-1.))}
pub fn image_sizes(node:&Node,metrics:&impl PrintMetrics,inherited_width:f64,inherited_role:&str)->Option<Vec<(f64,f64)>>{Some(image_sizes_for(node,metrics,inherited_width,inherited_role,false,None)?.into_iter().map(|(w,h,_)|(w,h)).collect())}
fn credit_sizes(node:&Node,metrics:&impl PrintMetrics,inherited_width:f64,inherited_role:&str)->Option<Vec<(f64,f64,usize)>>{image_sizes_for(node,metrics,inherited_width,inherited_role,true,None)}
fn image_sizes_for(node:&Node,metrics:&impl PrintMetrics,inherited_width:f64,inherited_role:&str,credit:bool,inherited_panels:Option<(u8,u8)>)->Option<Vec<(f64,f64,usize)>>{
    let role=node.attr("data-print-role").unwrap_or(inherited_role);
    if classes(node,&["source-panel","option-figure","options"])||role=="option"||credit&&classes(node,&["anchored-figure","anchored-figure-panel"]){return Some(Vec::new())}
    let width=node.attr("data-print-width-mm").map_or(Some(inherited_width),|v|v.parse::<f64>().ok())?;
    if !width.is_finite()||width<=0.||width>PAGE_WIDTH_MM{return None}
    let panels=panel_grid_from_attrs(node).or(inherited_panels);
    if node.tag=="img"{
        let pixels=metrics.image_size_px(node.attr("src").unwrap_or(""))?;
        let(w,h)=resolve_print_size(pixels,"解答题",role,None,Some(width),panels).ok()?;
        let columns=if role=="composite"{panels.map_or(1,|(_,columns)|columns as usize)}else{1};
        return Some(vec![(w,h,columns)]);
    }
    let mut result=Vec::new();for child in node.children.iter().filter_map(Tree::element){result.extend(image_sizes_for(child,metrics,width,role,credit,panels)?)}Some(result)
}
fn credit_rows(sizes:&[(f64,f64,usize)],text:f64,available:f64,rows:&mut Vec<CreditRow>)->Option<()>{
    let geometry=sizes.iter().map(|&(w,h,_)|(w,h)).collect::<Vec<_>>();
    let mut remaining=text;let mut offset=0;
    for row in figure_rows_mm(&geometry,available).ok()?{
        let columns=sizes[offset..offset+row.len()].iter().map(|size|size.2).sum::<usize>();offset+=row.len();
        let height=row.iter().map(|size|size.1).fold(0.,f64::max);let overlap=height.min(remaining);remaining=(remaining-height).max(0.);
        rows.push(CreditRow{images:row.len(),logical_columns:columns,height_mm:height,text_overlap_mm:overlap,credit_mm:(height-overlap).max(0.)/columns as f64});
    }Some(())
}
fn visit_credit(node:&Node,metrics:&impl PrintMetrics,rows:&mut Vec<CreditRow>){
    if classes(node,&["source-panel","option-figure","options","figure-caption","anchored-figure","anchored-figure-panel"]){return}
    if classes(node,&["print-layout-right","print-layout-side"]){let parts=node.children.iter().filter_map(Tree::element).collect::<Vec<_>>();let panels=parts.iter().filter(|part|classes(part,&["figure-group","print-figures"])).copied().collect::<Vec<_>>();let text=Node{tag:"root".into(),attrs:Vec::new(),children:parts.iter().filter(|part|!panels.contains(part)).map(|node|(*node).clone().into()).collect()};let result=(||{let mut sizes=Vec::new();for panel in &panels{sizes.extend(credit_sizes(panel,metrics,38.,"diagram")?)}if sizes.is_empty(){return Some(())}let explicit=panels.iter().filter(|p|p.has_class("side-figure-panel")).map(|p|p.attr("data-print-width-mm")?.parse::<f64>().ok()).collect::<Option<Vec<_>>>()?;let width=explicit.into_iter().reduce(f64::max).unwrap_or_else(||side_panel_width_mm(&sizes.iter().map(|size|size.0).collect::<Vec<_>>()));let height=text_height_mm(&text,PAGE_WIDTH_MM-width-FIGURE_TEXT_GAP_MM,metrics)?;credit_rows(&sizes,height,width,rows)})();let _=result;return}
    if node.has_class("question-figure-panel"){for child in node.children.iter().filter_map(Tree::element){visit_credit(child,metrics,rows)}return}
    if classes(node,&["print-figure-line","print-figures","figure-group"])||node.tag=="img"{if let Some(sizes)=credit_sizes(node,metrics,38.,"diagram"){let _=credit_rows(&sizes,0.,PAGE_WIDTH_MM,rows);}return}
    if ["table","p","pre"].contains(&node.tag.as_str()){return}
    let mut pending=Vec::new();for child in &node.children{if let Some(image)=child.element().filter(|n|n.tag=="img"){if let Some(sizes)=credit_sizes(image,metrics,38.,"diagram"){pending.extend(sizes)}else{let _=credit_rows(&pending,0.,PAGE_WIDTH_MM,rows);pending.clear();}}else{if child.element().is_some()||!child.text().trim_matches(whitespace).is_empty(){let _=credit_rows(&pending,0.,PAGE_WIDTH_MM,rows);pending.clear();}if let Some(child)=child.element(){visit_credit(child,metrics,rows)}}}let _=credit_rows(&pending,0.,PAGE_WIDTH_MM,rows);
}
pub fn remaining_lines(target:f64,credit_mm:f64)->u32{(target-credit_mm/LINE_MM-1e-9).ceil().max(0.)as u32}
pub fn answer_space_measurement(pages:&[Node],target:f64,metrics:&impl PrintMetrics)->AnswerSpace{let mut rows=Vec::new();for page in pages{visit_credit(page,metrics,&mut rows)}let credit_mm=rows.iter().map(|row|row.credit_mm).sum::<f64>();let lines=remaining_lines(target,credit_mm);AnswerSpace{lines,credit_mm,rows}}
#[cfg(test)]pub(crate) mod tests{
 use super::*;
 pub struct Metrics;
 #[test]fn text_option_columns_reserve_real_cell_padding(){
  struct Exact;
  impl PrintMetrics for Exact{fn text_width_pt(&self,text:&str,_:f64)->Option<f64>{Some(text.len()as f64)}fn math_size_pt(&self,_:&Node,_:f64)->Option<(f64,f64)>{None}fn image_size_px(&self,_:&str)->Option<(f64,f64)>{None}}
  for (length,expected) in [(88,4),(90,2),(190,1)]{
   let choice=Node{tag:"div".into(),attrs:vec![],children:vec![Tree::Text("x".repeat(length))]};
   assert_eq!(option_columns(&vec![choice;4],400.,&Exact,10.5,8.,&[]),Some(expected));
  }
 }
 impl PrintMetrics for Metrics{fn text_width_pt(&self,text:&str,font:f64)->Option<f64>{Some(text.chars().map(|ch|if('\u{3400}'..='\u{9fff}').contains(&ch){8.}else{4.}).sum::<f64>()*font/10.5)}fn math_size_pt(&self,node:&Node,font:f64)->Option<(f64,f64)>{Some((node.text().chars().count()as f64*16.*font/54.,font))}fn image_size_px(&self,source:&str)->Option<(f64,f64)>{match source{"/assets/wide"=>Some((200.,100.)),"/assets/tall"=>Some((100.,300.)),"/assets/square"=>Some((100.,100.)),_=>None}}}
 fn close(actual:Option<f64>,expected:&serde_json::Value,case:&serde_json::Value){match(actual,expected.as_f64()){(Some(a),Some(e))=>assert!((a-e).abs()<1e-8,"{case}: {a} != {e}"),(None,None)=>{},_=>panic!("{case}: {actual:?} != {expected}")}}
 #[test]fn deterministic_text_measurement_vectors(){let data:serde_json::Value=serde_json::from_str(include_str!("fixtures/legacy_rules.json")).unwrap();for case in data["measurements"].as_array().unwrap(){let root=crate::export_tree::parse(case["source"].as_str().unwrap());close(text_height_mm(&root,case["width"].as_f64().unwrap(),&Metrics),&case["height"],case);let actual=natural_text_widths_mm(&root,&Metrics);match(actual,case["natural"].as_array()){(Some(a),Some(e))=>{assert_eq!(a.len(),e.len(),"{case}");for(a,e)in a.into_iter().zip(e){close(Some(a),e,case)}},(None,None)=>{},(a,_)=>panic!("{case}: {a:?}")}}}
 #[test]fn conservative_answer_credit_vectors(){let data:serde_json::Value=serde_json::from_str(include_str!("fixtures/legacy_rules.json")).unwrap();for case in data["answer_space"].as_array().unwrap(){let pages=case["pages"].as_array().unwrap().iter().map(|s|crate::export_tree::parse(s.as_str().unwrap())).collect::<Vec<_>>();let actual=answer_space_measurement(&pages,case["target"].as_f64().unwrap(),&Metrics);assert_eq!(actual.lines,case["expected"]["lines"].as_u64().unwrap()as u32,"{case}");close(Some(actual.credit_mm),&case["expected"]["credit_mm"],case);assert_eq!(actual.rows.len(),case["expected"]["rows"].as_array().unwrap().len(),"{case}");for(row,e)in actual.rows.iter().zip(case["expected"]["rows"].as_array().unwrap()){assert_eq!(row.images,e["images"].as_u64().unwrap()as usize);close(Some(row.height_mm),&e["height_mm"],case);close(Some(row.text_overlap_mm),&e["text_overlap_mm"],case);close(Some(row.credit_mm),&e["credit_mm"],case);}}}
 struct Panels;
 impl PrintMetrics for Panels{
  fn text_width_pt(&self,text:&str,font:f64)->Option<f64>{Metrics.text_width_pt(text,font)}
  fn math_size_pt(&self,node:&Node,font:f64)->Option<(f64,f64)>{Metrics.math_size_pt(node,font)}
  fn image_size_px(&self,source:&str)->Option<(f64,f64)>{match source{"/assets/composite"=>Some((400.,100.)),"/assets/single"=>Some((100.,100.)),_=>None}}
 }
 fn space(html:&str,target:f64)->AnswerSpace{answer_space_measurement(&[crate::export_tree::parse(html)],target,&Panels)}
 #[test]fn composite_credit_counts_logical_columns_without_splitting_the_asset(){
  let group="<div class=\"figure-group\" data-print-width-mm=\"132\" data-print-role=\"composite\" data-print-panel-rows=\"1\" data-print-panel-columns=\"4\"><img src=\"/assets/composite\"></div>";
  let independent=format!("<div class=\"print-figures\">{}</div>","<img src=\"/assets/single\" data-print-width-mm=\"33\">".repeat(4));
  let a=space(group,3.);let b=space(&independent,3.);
  assert_eq!(a.lines,2);assert_eq!(a.lines,b.lines);assert_eq!(a.credit_mm,b.credit_mm);
  assert_eq!(a.rows[0].images,1);assert_eq!(a.rows[0].logical_columns,4);assert_eq!(a.credit_mm,8.25);
  // Logical rows are already represented by total height. Do not divide by rows again.
  let a=space("<div class=\"figure-group\" data-print-width-mm=\"88\" data-print-role=\"composite\" data-print-panel-rows=\"2\" data-print-panel-columns=\"2\"><img src=\"/assets/single\"></div>",12.);
  assert_eq!(a.rows[0].height_mm,88.);assert_eq!(a.credit_mm,44.);assert_eq!(a.lines,4);
 }
 #[test]fn mixed_and_wrapped_composites_keep_existing_credit_boundaries(){
  let composite="<div class=\"figure-group\" data-print-role=\"composite\" data-print-panel-rows=\"1\" data-print-panel-columns=\"4\" data-print-width-mm=\"80\"><img src=\"/assets/composite\"></div>";
  let html=format!("<div class=\"print-figures\">{composite}<img src=\"/assets/single\" data-print-width-mm=\"20\"></div>");
  let a=space(&html,3.);assert_eq!(a.rows[0].logical_columns,5);assert_eq!(a.credit_mm,4.);assert_eq!(a.lines,3);
  let html=html.replace("80\"","170\"").replace("20\"","30\"");let a=space(&html,10.);
  assert_eq!(a.rows.len(),2);assert_eq!(a.rows.iter().map(|r|r.logical_columns).collect::<Vec<_>>(),vec![4,1]);assert_eq!(a.lines,3);
  for class in ["anchored-figure","option-figure","source-panel"]{
   let a=space(&composite.replace("figure-group",&format!("figure-group {class}")),3.);assert_eq!(a.lines,3);assert_eq!(a.credit_mm,0.);
  }
  let a=space(&composite.replace("/assets/composite","/assets/unknown"),3.);assert_eq!(a.lines,3);assert_eq!(a.credit_mm,0.);
 }
}
