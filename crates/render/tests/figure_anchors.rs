use math_bank_core::{course_merge::compatibility_pages,export_input::{ExportFormat,ExportInput,ExportRequest,ExportSource},export_tree::Node,print_content::prepare_print_questions,print_rules::{PrintMetrics,short_figure_rows}};
use math_bank_render::{Block,ExportDocument,docx_bytes,print_html,prototype_document};
use serde_json::{Value,json};
use std::io::Read;

#[test]
fn saved_material_insertion_survives_normalization_and_later_unanchored_copy(){
 for identity in ["original-save","renamed-save"] {
  let directory=tempfile::tempdir().unwrap();let workspace=math_bank_core::Workspace::open(math_bank_core::WorkspaceConfig::new(directory.path().join("isolated")).unwrap()).unwrap();
  let mut q=source(identity,false);q["number"]=if identity=="original-save"{"9"}else{"999"}.into();q["source_file"]=format!("{identity}.pdf").into();
  let baseline=prototype_document();let png=baseline.questions[0].blocks.iter().find_map(|b|if let Block::Figure{value}=b{Some(value.png.clone())}else{None}).unwrap();
  use sha2::Digest;let src=format!("/assets/{}.png",hex::encode(sha2::Sha256::digest(&png)));q["course_layout"][0]["figures"][0]["src"]=src.clone().into();
  std::fs::write(workspace.config().root().join(src.trim_start_matches('/')),png).unwrap();
  let first=q["course_layout"][0]["figures"][0]["id"].as_str().unwrap().to_owned();let later=format!("later-{identity}");
  let prose="<p class=\"transcribed-line\">材料甲：统计</p><p class=\"transcribed-line\">图如下.</p><p>材料乙：列出的数据.</p><p>(1)回答问题.</p>";
  q["course_layout"][0]["html"]=prose.into();
  q["course_layout"].as_array_mut().unwrap().push(json!({"id":format!("continuation-{identity}"),"html":"<p>(2)根据后续条件继续求解.</p>","figures":[{"id":later,"src":src}]}));
  q["pages"]=compatibility_pages(q["course_layout"].as_array().unwrap()).unwrap();q["source_pages"]=q["pages"].clone();
  q["stem_html"]=q["pages"].as_array().unwrap().iter().map(|p|p["html"].as_str().unwrap()).collect::<String>().into();q["body_edited"]=true.into();q["reviewed"]=true.into();q["answer_reviewed"]=true.into();q["answer_html"]="<p>固定答案证据.</p>".into();
  q["print_layout"]=json!({"figures":[{"id":first,"role":"composite","complexity":"complex","panel_grid":{"rows":1,"columns":2}},{"id":later,"role":"composite","complexity":"complex","panel_grid":{"rows":1,"columns":2}}]});
  let inserted=workspace.question_insert(q).unwrap();let mut pages=inserted["pages"].clone();let mut group=math_bank_core::figure_anchors::figure(&inserted["course_layout"][0]["figures"][0],false).unwrap();group.set_attr("class","figure-group anchored-figure");
  pages[0]["html"]=prose.replace("<p>材料乙",&format!("{}<p>材料乙",group.serialize())).into();
  let saved=workspace.question_update_preserving_review(inserted["id"].as_i64().unwrap(),inserted["revision"].as_i64().unwrap(),json!({"pages":pages}).as_object().unwrap().clone()).unwrap();
  let stored=saved["pages"][0]["html"].as_str().unwrap();assert_order(stored,"<img ");assert!(stored.contains("材料甲：统计图如下."));
  assert_eq!(saved["source_pages"],inserted["source_pages"]);assert_eq!(saved["course_layout"],inserted["course_layout"]);assert_eq!(saved["answer_html"],inserted["answer_html"]);assert_eq!(saved["reviewed"],true);assert_eq!(saved["answer_reviewed"],true);
  let request=ExportRequest{source:ExportSource::Catalog{question_ids:vec![saved["id"].as_i64().unwrap()]},format:ExportFormat::Docx,teacher:false,title:None,settings:Some(json!({"space_mode":"manual","answer_space":0}))};
  let input=workspace.export_input(&request).unwrap();assert_order(input.questions[0]["pages"][0]["html"].as_str().unwrap(),"<img ");
  let p=prepared(&input.questions[0]);let html=p["stem_html"].as_str().unwrap();assert_order(html,"<img ");assert_eq!(html.matches("<img ").count(),1);assert!(html.contains("data-print-panel-columns=\"2\""));
  let doc=document(p);assert_order(&print_html(&doc).unwrap(),"<img ");let bytes=docx_bytes(&doc).unwrap();let mut zip=zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();let mut xml=String::new();zip.by_name("word/document.xml").unwrap().read_to_string(&mut xml).unwrap();assert_order(&xml,"<w:drawing>");assert_eq!(xml.matches("<w:drawing>").count(),1);
 }
}

struct Metrics;
impl PrintMetrics for Metrics{
 fn text_width_pt(&self,text:&str,_:f64)->Option<f64>{Some(text.chars().count()as f64*8.)}
 fn math_size_pt(&self,_:&Node,_:f64)->Option<(f64,f64)>{None}
 fn image_size_px(&self,_:&str)->Option<(f64,f64)>{Some((300.,180.))}
}
fn prepared(q:&Value)->Value{let before=q.clone();let result=prepare_print_questions(&[q.clone()],&json!({"space_mode":"manual","answer_space":3}),&Metrics,&mut |_|panic!("no body asset conversion")).unwrap();assert_eq!(*q,before);result.questions[0].clone()}
fn source(suffix:&str,second_anchor:bool)->Value{
 let first=format!("fig-{suffix}");let second=format!("again-{suffix}");
 let marker=|id:&str|format!("<div class=\"figure-anchor\" data-figure-id=\"{id}\"></div>");
 let src=format!("/assets/{}.png","a".repeat(64));
 let mut figures=vec![json!({"id":first,"src":src,"alt":"批准统计图"})];
 if second_anchor{figures.push(json!({"id":second,"src":src,"alt":"批准统计图"}));}
 let layouts=json!([{"id":format!("page-{suffix}"),"html":format!("<p>材料甲：统计图如下.</p>{}{}<p>材料乙：列出的数据.</p><p>(1)回答问题.</p>",marker(&first),if second_anchor{marker(&second)}else{String::new()}),"figures":figures}]);
 let pages=compatibility_pages(layouts.as_array().unwrap()).unwrap();
 json!({"id":suffix,"source_key":format!("independent:{suffix}"),"question_type":"解答题","pages":pages,"course_layout":layouts})
}
fn assert_order(html:&str,image:&str){let a=html.find("材料甲").unwrap();let b=html.find("材料乙").unwrap();let f=html.find(image).unwrap();assert!(a<f&&f<b,"{html}");}
fn document(q:Value)->ExportDocument{
 let base=prototype_document();let png=base.questions[0].blocks.iter().find_map(|b|if let Block::Figure{value}=b{Some(value.png.clone())}else{None}).unwrap();
 let input=ExportInput{request:ExportRequest{source:ExportSource::Catalog{question_ids:vec![1]},format:ExportFormat::Docx,teacher:false,title:None,settings:None},title:"插图顺序验收".into(),filename:"insert.docx".into(),settings:json!({}),questions:vec![q.clone()]};
 ExportDocument::from_prepared(&input,&[q],"anchors",&mut |_|Ok(png.to_vec())).unwrap()
}

#[test]
fn capture_materialization_editing_and_both_print_writers_retain_the_insertion_point(){
 for identity in ["original","different"]{
  let q=source(identity,false);let compatible=q["pages"][0]["html"].as_str().unwrap();assert_order(compatible,"<img ");assert_eq!(compatible.matches("<img ").count(),1);
  for edited in [false,true]{
   let mut current=q.clone();if edited{current["body_edited"]=true.into();current["pages"][0]["html"]=math_bank_core::question_edit::sanitize_edit_html(compatible).unwrap().into();}
   let p=prepared(&current);let html=p["stem_html"].as_str().unwrap();assert_order(html,"<img ");assert_eq!(html.matches("<img ").count(),1);assert!(html.contains("data-print-align=\"left\""));
   let doc=document(p);let html=print_html(&doc).unwrap();assert_order(&html,"<img ");
   let bytes=docx_bytes(&doc).unwrap();let mut zip=zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();let mut xml=String::new();zip.by_name("word/document.xml").unwrap().read_to_string(&mut xml).unwrap();assert_order(&xml,"<w:drawing>");assert_eq!(xml.matches("<w:drawing>").count(),1);
  }
 }
}

#[test]
fn explicit_same_asset_insertions_survive_deduplication_and_short_question_batching(){
 let mut q=source("repeat",true);q["question_type"]="填空题".into();let p=prepared(&q);let html=p["stem_html"].as_str().unwrap();assert_eq!(html.matches("<img ").count(),2);assert_order(html,"<img ");
 let mut records=vec![p.clone(),p];short_figure_rows::arrange_figure_rows(&mut records,false).unwrap();for q in records{assert_eq!(q["stem_html"].as_str().unwrap().matches("<img ").count(),2);assert_order(q["stem_html"].as_str().unwrap(),"<img ");}
}

#[test]
fn anchored_later_material_wins_over_unanchored_classroom_repetition(){
 let mut q=source("later",false);let earlier=json!({"id":"earlier","html":"<p>课堂先导条件.</p>","figures":[{"id":"earlier-copy","src":format!("/assets/{}.png","a".repeat(64))}]});
 q["course_layout"].as_array_mut().unwrap().insert(0,earlier);q["pages"]=compatibility_pages(q["course_layout"].as_array().unwrap()).unwrap();
 for edited in [false,true]{q["body_edited"]=edited.into();let p=prepared(&q);let html=p["stem_html"].as_str().unwrap();assert_order(html,"<img ");assert_eq!(html.matches("<img ").count(),1);}
}

#[test]
fn floating_diagrams_cannot_unwrap_or_move_an_anchored_row(){
 let mut q=source("mixed",true);q["course_layout"][0]["figures"].as_array_mut().unwrap().push(json!({"id":"floating","src":format!("/assets/{}.png","b".repeat(64))}));
 q["pages"]=compatibility_pages(q["course_layout"].as_array().unwrap()).unwrap();let p=prepared(&q);let html=p["stem_html"].as_str().unwrap();
 assert_order(html,"<img ");assert_eq!(html.matches("<img ").count(),3);assert!(html.contains("anchored-figure-panel"));assert_eq!(html.matches("data-print-align=\"left\"").count(),1);
}

#[test]
fn explicitly_repeated_prefixes_disappear_but_changed_formula_context_is_preserved(){
 let lead="<p><math><mfrac><mn>1</mn><mn>2</mn></mfrac></math>阅读材料.</p>";
 let pages=json!([{"id":"first","html":lead},{"id":"later","html":"<p class=\"continuation-context\"><math><mfrac><mn>1</mn><mn>2</mn></mfrac></math></p><p class=\"continuation-context\"><math><mn>12</mn></math></p><p>后续问题.</p>"}]);
 let joined=math_bank_core::print_content::join_print_pages(pages.as_array().unwrap()).unwrap();let html=joined[0]["html"].as_str().unwrap();assert_eq!(html.matches("<mfrac>").count(),1);assert!(html.contains("<math><mn>12</mn></math>"));assert!(html.contains("后续问题"));
}

#[test]
fn narrow_material_cell_wraps_both_anchored_figures_in_reading_order() {
    let mut question = source("nested", true);
    let page = &mut question["course_layout"][0];
    let body = page["html"].as_str().unwrap();
    page["html"] = format!("<table><tr><td>{body}</td><td>第二列</td><td>第三列</td></tr></table>").into();
    question["pages"] = compatibility_pages(question["course_layout"].as_array().unwrap()).unwrap();

    let document = document(prepared(&question));
    let table = document.questions[0].blocks.iter().find_map(|b| match b {
        Block::Table { value } if value.role == math_bank_render::TableRole::Data => Some(value),
        _ => None,
    }).expect("material table");
    let content = &table.rows[0][0].content;
    let bands: Vec<_> = content.iter().filter_map(|b| match b {
        Block::Table { value } if value.role == math_bank_render::TableRole::Layout => Some(value),
        _ => None,
    }).collect();
    assert_eq!(bands.len(), 2, "two anchored figures must wrap inside their own cell");
    for band in bands {
        assert!(band.columns_mm.iter().sum::<f64>() <= table.columns_mm[0]);
        let [Block::Table { value }] = band.rows[0][0].content.as_slice() else { panic!("expected an anchored figure row") };
        assert_eq!(value.role, math_bank_render::TableRole::Figures);
    }
    assert_order(&print_html(&document).unwrap(), "<img ");
}
