//! Geometry-only answer area estimates; renderer measurements are injected.
use crate::export_tree::{Node,Tree,BLOCK_TAGS,SKIP_TAGS};
use super::{PrintMetrics,PT_MM,FONT_PT,PAGE_WIDTH_MM};
use super::figure_size::{resolve_print_size_in,panel_grid_from_attrs,FIGURE_GAP_MM};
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
pub(crate) fn item_fits_width(
    choice: &Node,
    max_width_pt: f64,
    metrics: &impl PrintMetrics,
    font_pt: f64,
    gap_pt: f64,
) -> Option<bool> {
    if graphic(choice) {
        return Some(graphic_width(choice, 0.)? <= max_width_pt);
    }
    let padding_pt = gap_pt.max(4. / PT_MM);
    let width = choice_width(&choice.clone().into(), metrics, font_pt)?;
    Some(width + padding_pt <= max_width_pt)
}

pub fn option_columns(choices:&[Node],available_pt:f64,metrics:&impl PrintMetrics,font_pt:f64,gap_pt:f64,explicit_classes:&[&str])->Option<usize>{
    if choices.iter().any(graphic){let longest=choices.iter().map(|node|node.text().chars().count()).max().unwrap_or(0);let limit=if explicit_classes.contains(&"cols1")||longest>35{1}else if explicit_classes.contains(&"cols2")||longest>16{2}else{4};let mut required:f64=0.;for choice in choices{required=required.max(graphic_width(choice,0.)?)}return Some([4,2,1].into_iter().find(|count|*count<=limit&&required<=(available_pt-(*count-1)as f64*gap_pt)/ *count as f64).unwrap_or(1))}
    // Both document renderers reserve 2 mm at each side of a text cell.
    // The historical 8 pt gap is smaller than that physical padding.
    let padding_pt=gap_pt.max(4./PT_MM);
    let mut widest:f64=0.;for choice in choices{widest=widest.max(choice_width(&choice.clone().into(),metrics,font_pt)?)}Some([4,2,1].into_iter().find(|columns|widest+padding_pt<=available_pt/ *columns as f64).unwrap_or(1))
}
#[derive(Clone,Copy)]enum InlineBox{Break,Size(f64,f64)}
fn non_collapsible_table_space(ch: char) -> bool {
    matches!(ch, '\u{3000}' | '\u{00a0}')
}
fn inline_boxes_with_mode(tree:&Tree,metrics:&impl PrintMetrics,output:&mut Vec<InlineBox>,table_mode:bool)->Option<()>{
    let node=match tree{Tree::Text(text)=>{let mut pending_space=false;for ch in text.chars(){if table_mode && non_collapsible_table_space(ch){pending_space=false;output.push(InlineBox::Size(text_width(metrics,&ch.to_string(),FONT_PT)?*PT_MM,TEXT_LINE_MM));continue;}let ch=if whitespace(ch){if pending_space{continue}pending_space=true;' '}else{pending_space=false;ch};output.push(InlineBox::Size(text_width(metrics,&ch.to_string(),FONT_PT)?*PT_MM,TEXT_LINE_MM));}return Some(())},Tree::Element(node)=>node};
    if skip(node){return Some(())}if node.tag=="br"{output.push(InlineBox::Break);return Some(())}if ["img","svg","table","pre"].contains(&node.tag.as_str()){return None}
    if node.tag=="math"||node.has_class("fraction"){
        let math=if node.tag=="math"{node.clone()}else{fraction_math(node,true)?};
        let(mut width,mut height)=metrics.math_size_pt(&math,FONT_PT)?;
        if table_mode && let Some((ow, oh)) = metrics.office_math_size_pt(&math, FONT_PT) {
            width = width.max(ow);
            height = height.max(oh);
        }
        output.push(InlineBox::Size(measured(width)?*PT_MM,TEXT_LINE_MM.max(measured(height)?*PT_MM)));
        return Some(())
    }
    if node.has_class("blank")||node.has_class("answer-parentheses"){let width=crate::answer_slots::width_mm(node).unwrap_or(16.);let fences=node.attr("data-fence-width-mm").unwrap_or("0").parse::<f64>().ok()?;output.push(InlineBox::Size(width+fences,TEXT_LINE_MM));return Some(())}
    for child in &node.children{inline_boxes_with_mode(child,metrics,output,table_mode)?}Some(())
}
fn paragraph(items:&[InlineBox],width_mm:f64)->Option<f64>{if items.is_empty(){return Some(0.)}let(mut height,mut used,mut line_height)=(0.,0.,TEXT_LINE_MM);for item in items{match *item{InlineBox::Break=>{height+=line_height;used=0.;line_height=TEXT_LINE_MM},InlineBox::Size(width,box_height)=>{if width>width_mm{return None}if used!=0.&&used+width>width_mm{height+=line_height;used=0.;line_height=TEXT_LINE_MM}used+=width;line_height=line_height.max(box_height)}}}Some(height+line_height+PARAGRAPH_GAP_MM)}
fn measure_tree_with_mode(tree:&Tree,width:f64,metrics:&impl PrintMetrics,table_mode:bool)->Option<f64>{
    let node=match tree{Tree::Text(text)=>{if !table_mode && text.trim_matches(whitespace).is_empty(){return Some(0.)}let mut boxes=Vec::new();inline_boxes_with_mode(tree,metrics,&mut boxes,table_mode)?;return paragraph(&boxes,width)},Tree::Element(node)=>node};
    if skip(node){return Some(0.)}
    if classes(node,&["explicit-gap","page-break","figure-anchor","anchored-figure","anchored-figure-panel","source-panel","calculation-items","calculation-space"])||node.has_attr("data-answer-lines"){return None}
    if node.has_class("options"){let choices=node.children.iter().filter_map(Tree::element).cloned().collect::<Vec<_>>();if choices.is_empty(){return Some(0.)}let classes=node.attr("class").unwrap_or("").split_whitespace().collect::<Vec<_>>();let columns=option_columns(&choices,width/PT_MM,metrics,FONT_PT,8.,&classes)?;let cell=(width-3.*(columns-1)as f64)/columns as f64;let heights=choices.iter().map(|choice|text_height_mm(choice,cell,metrics)).collect::<Option<Vec<_>>>()?;return Some(heights.chunks(columns).map(|row|row.iter().copied().fold(0.,f64::max)).sum())}
    if node.has_class("print-table-row"){return node.children.iter().filter_map(Tree::element).map(|table|super::table_layout::height_mm(table,width,metrics)).collect::<Option<Vec<_>>>()?.into_iter().reduce(f64::max)}
    if node.tag=="table"{return super::table_layout::height_mm(node,width,metrics)}
    if node.has_class("subitems")&&!super::subquestions::ordinary_list(node){return None}
    if ["pre","img","svg"].contains(&node.tag.as_str())||classes(node,&["options","print-layout-right","print-layout-side","figure-group"]){return None}
    if node.children.iter().filter_map(Tree::element).any(|child|BLOCK_TAGS.contains(&child.tag.as_str())||child.tag=="table"){let(mut height,mut inline)=(0.,Vec::new());for child in &node.children{if child.element().is_some_and(|child|BLOCK_TAGS.contains(&child.tag.as_str())||child.tag=="table"){height+=paragraph(&inline,width)?;inline.clear();height+=measure_tree_with_mode(child,width,metrics,table_mode)?}else{inline_boxes_with_mode(child,metrics,&mut inline,table_mode)?}}return Some(height+paragraph(&inline,width)?)}
    let mut boxes=Vec::new();inline_boxes_with_mode(tree,metrics,&mut boxes,table_mode)?;paragraph(&boxes,width)
}
pub fn text_height_mm(node:&Node,width_mm:f64,metrics:&impl PrintMetrics)->Option<f64>{if !width_mm.is_finite()||width_mm<15.{None}else{measure_tree_with_mode(&node.clone().into(),width_mm,metrics,false)}}
pub(super) fn table_cell_height_mm(node:&Node,width_mm:f64,metrics:&impl PrintMetrics)->Option<f64>{if !width_mm.is_finite()||width_mm<=0.{None}else{measure_tree_with_mode(&node.clone().into(),width_mm,metrics,true)}}
fn natural_text_widths_with_mode(node:&Node,metrics:&impl PrintMetrics,table_mode:bool)->Option<Vec<f64>>{
    fn flush(used:&mut f64,widths:&mut Vec<f64>){if *used!=0.{widths.push(*used)}*used=0.;}
    fn inline(tree:&Tree,metrics:&impl PrintMetrics,used:&mut f64,widths:&mut Vec<f64>,table_mode:bool)->Option<()>{let mut boxes=Vec::new();inline_boxes_with_mode(tree,metrics,&mut boxes,table_mode)?;for item in boxes{match item{InlineBox::Break=>flush(used,widths),InlineBox::Size(width,_)=>*used+=width}}Some(())}
    fn visit(tree:&Tree,metrics:&impl PrintMetrics,used:&mut f64,widths:&mut Vec<f64>,table_mode:bool)->Option<()>{let node=match tree{Tree::Text(text)=>{if !text.trim_matches(whitespace).is_empty()||(table_mode&&text.chars().any(non_collapsible_table_space)){inline(tree,metrics,used,widths,table_mode)?}return Some(())},Tree::Element(node)=>node};if skip(node){return Some(())}if node.has_class("subitems")&&!super::subquestions::ordinary_list(node){return None}if ["table","img","svg","pre"].contains(&node.tag.as_str())||classes(node,&["options","calculation-items","cols2","cols3","cols4"]){return None}if node.children.iter().filter_map(Tree::element).any(|child|BLOCK_TAGS.contains(&child.tag.as_str())){for child in &node.children{if child.element().is_some_and(|child|BLOCK_TAGS.contains(&child.tag.as_str())){flush(used,widths);visit(child,metrics,used,widths,table_mode)?}else{inline(child,metrics,used,widths,table_mode)?}}flush(used,widths)}else{for child in &node.children{inline(child,metrics,used,widths,table_mode)?}flush(used,widths)}Some(())}
    let(mut used,mut widths)=(0.,Vec::new());visit(&node.clone().into(),metrics,&mut used,&mut widths,table_mode)?;flush(&mut used,&mut widths);if widths.is_empty(){None}else{Some(widths)}
}
pub fn natural_text_widths_mm(node:&Node,metrics:&impl PrintMetrics)->Option<Vec<f64>>{natural_text_widths_with_mode(node,metrics,false)}
pub(super) fn table_natural_text_widths_mm(node:&Node,metrics:&impl PrintMetrics)->Option<Vec<f64>>{natural_text_widths_with_mode(node,metrics,true)}
pub fn side_panel_width_mm(widths:&[f64])->f64{side_panel_width_in(widths, super::FigureArea::default())}
pub(super) fn side_panel_width_in(widths:&[f64],area:super::FigureArea)->f64{(area.width_mm-area.min_side_prose_mm-area.side_gap_mm).min(widths.iter().sum::<f64>()+FIGURE_GAP_MM*(widths.len()as f64-1.))}
pub fn image_sizes(node:&Node,metrics:&impl PrintMetrics,inherited_width:f64,inherited_role:&str)->Option<Vec<(f64,f64)>>{image_sizes_in(node,metrics,inherited_width,inherited_role,PAGE_WIDTH_MM)}
pub(super) fn image_sizes_in(node:&Node,metrics:&impl PrintMetrics,inherited_width:f64,inherited_role:&str,available:f64)->Option<Vec<(f64,f64)>>{Some(image_sizes_for(node,metrics,inherited_width,inherited_role,false,None,available)?.into_iter().map(|(w,h,_)|(w,h)).collect())}
fn credit_sizes(node:&Node,metrics:&impl PrintMetrics,inherited_width:f64,inherited_role:&str,available:f64)->Option<Vec<(f64,f64,usize)>>{image_sizes_for(node,metrics,inherited_width,inherited_role,true,None,available)}
fn image_sizes_for(node:&Node,metrics:&impl PrintMetrics,inherited_width:f64,inherited_role:&str,credit:bool,inherited_panels:Option<(u8,u8)>,available:f64)->Option<Vec<(f64,f64,usize)>>{
    let role=node.attr("data-print-role").unwrap_or(inherited_role);
    if classes(node,&["source-panel","option-figure","options"])||role=="option"||credit&&classes(node,&["anchored-figure","anchored-figure-panel"]){return Some(Vec::new())}
    let width=node.attr("data-print-width-mm").map_or(Some(inherited_width),|v|v.parse::<f64>().ok())?;
    if !width.is_finite()||width<=0.||width>available+1e-6{return None}
    let panels=panel_grid_from_attrs(node).or(inherited_panels);
    if node.tag=="img"{
        let pixels=metrics.image_size_px(node.attr("src").unwrap_or(""))?;
        let(w,h)=resolve_print_size_in(pixels,"解答题",role,None,Some(width),panels,available).ok()?;
        let columns=if role=="composite"{panels.map_or(1,|(_,columns)|columns as usize)}else{1};
        return Some(vec![(w,h,columns)]);
    }
    let mut result=Vec::new();for child in node.children.iter().filter_map(Tree::element){result.extend(image_sizes_for(child,metrics,width,role,credit,panels,available)?)}Some(result)
}
/// Height equivalent of complete handwriting lines in one unobstructed rectangle.
pub fn writable_credit_mm(height: f64, free_width: f64, body_width: f64, line_height: f64) -> f64 {
    if body_width <= 0. || line_height <= 0. { return 0.; }
    let minimum = body_width * 0.4;
    let full = body_width * 0.7;
    let width_factor = ((free_width - minimum) / (full - minimum)).clamp(0., 1.);
    ((height.max(0.) / line_height + 1e-9).floor() * line_height) * width_factor
}

fn record_band(sizes: &[(f64,f64,usize)], overlap: f64, free_width: f64, area: super::FigureArea, rows: &mut Vec<CreditRow>) {
    let height = sizes.iter().map(|s| s.1).fold(0., f64::max);
    if height == 0. { return; }
    rows.push(CreditRow {
        images: sizes.len(), logical_columns: sizes.iter().map(|s| s.2).sum(),
        height_mm: height, text_overlap_mm: overlap.min(height),
        credit_mm: writable_credit_mm(height - overlap, free_width, area.width_mm, area.line_height_mm),
    });
}

fn visit_credit(node: &Node, metrics: &impl PrintMetrics, rows: &mut Vec<CreditRow>, area: super::FigureArea) {
    if skip(node) { return; }
    if classes(node, &["print-layout-right","print-layout-side"]) {
        // A new prose block ends any writing area belonging to an earlier prompt.
        rows.clear();
        let mut panels = Vec::new();
        let mut text = Node {tag:"root".into(), attrs:vec![], children:vec![]};
        for child in &node.children {
            if let Some(panel) = child.element().filter(|n| classes(n,&["figure-group","print-figures"])) {
                panels.push(panel);
            } else { text.children.push(child.clone()); }
        }
        if panels.len() != 1 { return; }
        let panel = panels[0];
        let Some(sizes) = credit_sizes(panel,metrics,38.,"diagram",area.width_mm) else { return; };
        let physical = sizes.iter().map(|s|s.0).sum::<f64>() + FIGURE_GAP_MM * sizes.len().saturating_sub(1) as f64;
        let width = panel.attr("data-print-width-mm").and_then(|s|s.parse::<f64>().ok()).unwrap_or(physical);
        if sizes.is_empty() || physical > width + 1e-5 { return; }
        let free = area.width_mm - width - area.side_gap_mm;
        let prose_width = node.attr("data-print-text-width-mm").and_then(|s|s.parse::<f64>().ok()).unwrap_or(free).min(free);
        if let Some(overlap) = text_height_mm(&text, prose_width, metrics) {
            record_band(&sizes,overlap,prose_width,area,rows);
        }
        return;
    }
    if node.has_class("print-on-figure-answer") {
        if node.attr("data-print-answer-mode") == Some("draw_only") {
            rows.push(CreditRow {
                images: 1,
                logical_columns: 1,
                height_mm: 0.,
                text_overlap_mm: 0.,
                credit_mm: 1000.0,
            });
        } else if node.attr("data-print-align") == Some("right")
            && let Some(sizes) = credit_sizes(node, metrics, 38., "diagram", area.width_mm)
        {
            let picture_width = sizes.iter().map(|s| s.0).sum::<f64>()
                + FIGURE_GAP_MM * sizes.len().saturating_sub(1) as f64;
            let width = node
                .attr("data-print-width-mm")
                .and_then(|s| s.parse::<f64>().ok())
                .unwrap_or(picture_width)
                .max(picture_width);
            let free = area.width_mm - width - area.side_gap_mm;
            record_band(&sizes, 0., free, area, rows);
        }
        return;
    }
    if classes(node,&["source-panel","option-figure","options","anchored-figure","anchored-figure-panel","page-break","calculation-items"])
        || ["p","table","math","svg","pre"].contains(&node.tag.as_str()) {
        rows.clear();
        return;
    }
    if node.has_class("print-figure-line") || node.has_class("figure-group") || node.tag=="img" {
        if let Some(sizes) = credit_sizes(node,metrics,38.,"diagram",area.width_mm) {
            let picture_width = sizes.iter().map(|s|s.0).sum::<f64>() + FIGURE_GAP_MM * sizes.len().saturating_sub(1) as f64;
            // The table cell can remain wide after its bitmap meets a height limit.
            let width = node.attr("data-print-width-mm").and_then(|s|s.parse::<f64>().ok())
                .unwrap_or(picture_width).max(picture_width);
            // Multiple distributed slots have no verified continuous outside margin.
            let compact = node.attr("data-print-align").is_some_and(|a|matches!(a,"left"|"right")) || sizes.len()==1;
            let free = if compact { area.width_mm - width - area.side_gap_mm } else { 0. };
            record_band(&sizes,0.,free,area,rows);
        }
        return;
    }
    for child in &node.children {
        if let Some(n) = child.element() { visit_credit(n,metrics,rows,area); }
        else if !child.text().trim().is_empty() { rows.clear(); }
    }
}
pub fn remaining_lines(target:f64,credit_mm:f64,line_height:f64)->u32{(target-credit_mm/line_height-1e-9).ceil().max(0.)as u32}
pub fn answer_space_measurement(pages:&[Node],target:f64,metrics:&impl PrintMetrics)->AnswerSpace{answer_space_in(pages,target,metrics,super::FigureArea::default())}
pub(crate) fn answer_space_in(pages:&[Node],target:f64,metrics:&impl PrintMetrics,area:super::FigureArea)->AnswerSpace{let mut rows=Vec::new();for page in pages{rows.clear();visit_credit(page,metrics,&mut rows,area)}let credit_mm=rows.iter().map(|row|row.credit_mm).sum::<f64>();let lines=remaining_lines(target,credit_mm,area.line_height_mm);AnswerSpace{lines,credit_mm,rows}}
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
 #[test]
 fn unknown_geometry_and_embedded_reading_material_preserve_the_budget() {
     for body in [r#"<div class="figure-group"><img src="/assets/missing"></div>"#,
         r#"<p>inline<img src="/assets/tall"></p>"#,
         r#"<div class="options"><img src="/assets/tall"></div>"#,
         r#"<div class="source-panel"><img src="/assets/tall"></div>"#] {
         assert_eq!(answer_space_measurement(&[crate::export_tree::parse(body)],3.,&Metrics).lines,3);
     }
 }
 struct Panels;
 impl PrintMetrics for Panels{
  fn text_width_pt(&self,text:&str,font:f64)->Option<f64>{Metrics.text_width_pt(text,font)}
  fn math_size_pt(&self,node:&Node,font:f64)->Option<(f64,f64)>{Metrics.math_size_pt(node,font)}
  fn image_size_px(&self,source:&str)->Option<(f64,f64)>{match source{"/assets/composite"=>Some((400.,100.)),"/assets/single"=>Some((100.,100.)),_=>None}}
 }
 fn space(html:&str,target:f64)->AnswerSpace{answer_space_measurement(&[crate::export_tree::parse(html)],target,&Panels)}
 #[test]
 fn one_contiguous_writing_column_per_band() {
     assert_eq!(writable_credit_mm(22.,55.,100.,5.5),11.);
     assert_eq!(writable_credit_mm(50.,39.,100.,5.5),0.);
     assert_eq!(writable_credit_mm(16.49,70.,100.,5.5),11.);
     assert_eq!(writable_credit_mm(16.5,70.,100.,5.5),16.5);
     let figure = r#"<div class="figure-group" data-print-width-mm="38"><img src="/assets/single"></div>"#;
     let compact = format!(r#"<div class="print-figure-line" data-print-align="right">{figure}{figure}{figure}</div>"#);
     assert_eq!(space(&compact,3.).lines,3);
     assert_eq!(space(figure,3.).lines,0);
     let composite = figure.replace("38","132").replace("data-print-width-mm", r#"data-print-role="composite" data-print-panel-rows="1" data-print-panel-columns="4" data-print-width-mm"#);
     assert_eq!(space(&composite,3.).lines,3);
     // An intervening task or page boundary ends the previous writing region.
     for tail in ["<p>Explain.</p>",r#"<div class="page-break"></div>"#] {
         assert_eq!(space(&format!("{figure}{tail}"),3.).lines,3);
     }
     let pages=[crate::export_tree::parse(figure),crate::export_tree::parse("<p>Explain.</p>")];
     assert_eq!(answer_space_measurement(&pages,3.,&Panels).lines,3);
 }
}
