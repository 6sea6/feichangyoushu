use math_bank_core::{course_merge::compatibility_pages,export_tree::{Node,Tree},print_content::prepare_print_questions,print_rules::{PrintMetrics,figure_size::{resolve_print_size,figure_size_from_source}}};
use serde_json::json;
struct Metrics;
impl PrintMetrics for Metrics {
 fn text_width_pt(&self,text:&str,font:f64)->Option<f64>{Some(text.chars().count()as f64*font)}
 fn math_size_pt(&self,_:&Node,font:f64)->Option<(f64,f64)>{Some((font,font))}
 fn image_size_px(&self,source:&str)->Option<(f64,f64)>{(!source.ends_with("unknown")).then_some((2170.,396.))}
}
#[test]
fn automatic_flowchart_long_edge_is_capped_at_twice_the_ordinary_reference(){
 for (kind,references) in [("选择题",[30.,34.,38.]),("填空题",[30.,34.,38.]),("解答题",[36.,40.,44.])]{
  for (level,reference) in ["simple","standard","complex"].into_iter().zip(references){
   for pixels in [(1600.,150.),(80.,600.)]{
    let actual=resolve_print_size(pixels,kind,"flowchart",Some(level),None,Some((1,1))).unwrap();
    assert!((actual.0.max(actual.1)-reference*2.).abs()<1e-6,"{kind} {level} {pixels:?}: {actual:?}");
    assert!((actual.0/actual.1-pixels.0/pixels.1).abs()<1e-5);
   }
   let compact=resolve_print_size((640.,480.),kind,"flowchart",Some(level),None,None).unwrap();
   assert!((compact.0-reference*4./3.).abs()<1e-6);assert_eq!(compact.1,reference);
  }
 }
 // A confirmed manual width keeps precedence; physical paper limits remain.
 assert_eq!(resolve_print_size((1600.,150.),"填空题","flowchart",None,Some(100.),None).unwrap(),(100.,9.375));
 assert_eq!(resolve_print_size((1600.,150.),"填空题","diagram",None,None,None).unwrap(),(47.6,4.4625));
 assert_eq!(resolve_print_size((1600.,150.),"填空题","option",None,None,None).unwrap(),(34.,3.1875));
 assert_eq!(resolve_print_size((1600.,150.),"解答题","composite",None,None,Some((1,2))).unwrap(),(80.,7.5));
 assert_eq!(figure_size_from_source("unknown","填空题","flowchart",None,None,None,&Metrics).unwrap(),(34.,None));
}
#[test]
fn ordinary_authored_and_edited_paths_keep_the_new_flowchart_size(){
 for prefix in ["first","renamed"]{
  for mode in ["ordinary","authored","edited"]{
   let id=format!("{prefix}-figure");let source=format!("/assets/{prefix}.png");
   let mut layouts=json!([{"id":"page","layout":"text","html":"<p>根据程序运算,求结果.</p>","figures":[{"id":id,"src":source}]}]);
   if mode=="authored"{layouts[0]["layout"]="authored".into();layouts[0]["html"]=format!("<p>根据程序运算,求结果.</p><div class=\"figure-group\" data-figure-id=\"{id}\"><img src=\"{source}\"></div>").into();}
   let pages=compatibility_pages(layouts.as_array().unwrap()).unwrap();let q=json!({"id":if prefix=="first"{17}else{901},"number":if prefix=="first"{"15"}else{"999"},"source_key":prefix,"source_file":format!("{prefix}.pdf"),"question_type":"填空题","pages":pages,"course_layout":layouts,"body_edited":mode=="edited","print_layout":{"figures":[{"id":id,"role":"flowchart","complexity":"standard"}]}});
   let prepared=prepare_print_questions(&[q],&json!({"space_mode":"manual","answer_space":0}),&Metrics,&mut |_|panic!()).unwrap();let tree=math_bank_core::export_tree::parse(prepared.questions[0]["stem_html"].as_str().unwrap());
   fn figures(n:&Node)->Vec<&Node>{if n.has_class("figure-group"){vec![n]}else{n.children.iter().filter_map(Tree::element).flat_map(figures).collect()}}
   let found=figures(&tree);assert_eq!(found.len(),1);assert_eq!(found[0].attr("data-print-width-mm"),Some("68"),"{prefix}/{mode}");
  }
 }
}
