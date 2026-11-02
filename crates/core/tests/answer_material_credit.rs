use math_bank_core::{course_merge::compatibility_pages,export_tree::{self,Node},print_content::prepare_print_questions,print_rules::{PrintMetrics,answer_space::{answer_space_measurement,image_sizes}}};
use serde_json::json;
struct Metrics;
impl PrintMetrics for Metrics {
 fn text_width_pt(&self,s:&str,font:f64)->Option<f64>{Some(s.chars().count()as f64*font)}
 fn math_size_pt(&self,_:&Node,font:f64)->Option<(f64,f64)>{Some((font,font))}
 fn image_size_px(&self,src:&str)->Option<(f64,f64)>{(!src.contains("unknown")).then_some((1000.,500.))}
}
#[test]
fn material_figures_do_not_spend_tail_space_and_still_retain_geometry(){
 let plain="<div class=\"figure-group\" data-print-width-mm=\"44\"><img src=\"/assets/data.png\"></div>";
 let anchor=plain.replace("figure-group","figure-group anchored-figure");
 for html in [anchor.clone(),format!("<div class=\"print-figures anchored-figure-panel\"><div class=\"print-figure-line\">{plain}</div></div>")] {
  let tree=export_tree::parse(&html);let space=answer_space_measurement(&[tree.clone()],3.,&Metrics);
  assert_eq!(space.lines,3);assert_eq!(space.credit_mm,0.);assert!(space.rows.is_empty());
  assert_eq!(image_sizes(&tree,&Metrics,38.,"diagram"),Some(vec![(44.,22.)]));
 }
 let space=answer_space_measurement(&[export_tree::parse(plain)],3.,&Metrics);
 assert_eq!(space.lines,0);assert_eq!(space.credit_mm,22.);
 // An outer row must not accidentally collect a protected descendant's height.
 for material in [anchor.clone(),anchor.replace("data.png","unknown.png")] {
  let work="<div class=\"figure-group\" data-print-width-mm=\"11\"><img src=\"/assets/work.png\"></div>";
  let tree=export_tree::parse(&format!("<div class=\"print-figures\">{material}{work}</div>"));
  let space=answer_space_measurement(&[tree],3.,&Metrics);assert_eq!(space.lines,2);assert_eq!(space.credit_mm,5.5);
 }
}
#[test]
fn all_body_paths_keep_automatic_material_budget_and_manual_or_short_rules(){
 for mode in ["ordinary","authored","edited"]{for id in ["original","renamed"]{
  let marker=format!("<div class=\"figure-anchor\" data-figure-id=\"{id}\"></div>");
  let html=format!("<p>材料说明.</p>{marker}<p>(1)填写<span class=\"blank\"></span>.</p><p>(2)在原图上补全.</p><p>(3)根据数据计算并说明.</p>");
  let mut layouts=json!([{"id":format!("page-{id}"),"layout":"text","html":html,"figures":[{"id":id,"src":format!("/assets/{id}.png")}]}]);
  if mode!="ordinary" {layouts[0]["layout"]="authored".into();layouts[0]["html"]=html.replace(&marker,&format!("<div class=\"figure-group anchored-figure\" data-figure-id=\"{id}\"><img src=\"/assets/{id}.png\"></div>")).into();}
  let pages=compatibility_pages(layouts.as_array().unwrap()).unwrap();
  let q=json!({"id":if id=="original"{7}else{910},"number":if id=="original"{"13"}else{"999"},"source_key":id,"source_file":format!("{id}.pdf"),"question_type":"解答题","body_edited":mode=="edited","pages":pages,"course_layout":layouts,"print_layout":{"figures":[{"id":id,"role":"composite","panel_grid":{"rows":1,"columns":2},"complexity":"complex"}]}});
  for target in [2,3] {
   let before=q.clone();let output=prepare_print_questions(&[q.clone()],&json!({"space_mode":"auto","answer_space":target}),&Metrics,&mut |_|panic!("No media rewriting")).unwrap();
   assert_eq!(output.questions[0]["answer_space"],target,"{mode}: {id}");assert_eq!(q,before);
   assert!(output.questions[0]["stem_html"].as_str().unwrap().contains("anchored-figure"));
  }
  let mut manual=q.clone();manual["answer_space"]=4.into();
  assert_eq!(prepare_print_questions(&[manual],&json!({"space_mode":"manual","answer_space":2}),&Metrics,&mut |_|panic!()).unwrap().questions[0]["answer_space"],4);
  let mut short=q;short["question_type"]="填空题".into();
  assert_eq!(prepare_print_questions(&[short],&json!({"space_mode":"auto","answer_space":3}),&Metrics,&mut |_|panic!()).unwrap().questions[0]["answer_space"],0);
 }}
}
