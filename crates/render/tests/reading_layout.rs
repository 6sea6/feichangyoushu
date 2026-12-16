use math_bank_core::{export_input::{ExportFormat, ExportInput, ExportRequest, ExportSource}, export_tree::Node, print_content::prepare_print_questions, print_rules::{PrintMetrics, table_layout}};
use math_bank_render::{Block, ExportDocument, Inline, TableRole, docx_bytes, print_html, prototype_document};
use serde_json::{Value, json};
use std::io::Read;

struct Metrics(bool);
impl PrintMetrics for Metrics {
    fn text_width_pt(&self,text:&str,_:f64)->Option<f64>{Some(text.chars().map(|c|if c.is_ascii(){4.}else{9.}).sum())}
    fn math_size_pt(&self,_:&Node,_:f64)->Option<(f64,f64)>{self.0.then_some((80.,14.))}
    fn image_size_px(&self,src:&str)->Option<(f64,f64)>{match src{"/assets/chart"=>Some((200.,200.)),"/assets/flow"=>Some((600.,100.)),_=>None}}
}
fn prepare(html:&str,known:bool)->Value{
    let q=json!({"id":72,"source_key":"synthetic:reading","question_type":"解答题","pages":[{"id":"first","html":html}]});
    let before=q.clone();let output=prepare_print_questions(&[q.clone()],&json!({"space_mode":"auto","answer_space":3}),&Metrics(known),&mut |_|panic!("no original body assets")).unwrap();assert_eq!(q,before);output.questions[0].clone()
}
fn figure()->&'static str{"<div class=\"figure-group\"><img src=\"/assets/chart\" data-print-width-mm=\"40\"></div>"}

#[test]
fn whole_body_subquestions_and_unknown_math_choose_readable_layouts(){
    let short=prepare(&format!("<p>已知图形，求面积.</p>{}",figure()),true);
    assert!(short["stem_html"].as_str().unwrap().contains("data-print-side=\"question\""));
    let subtasks=(1..=9).map(|n|format!("<p>({n})根据图中的条件，说明求解过程.</p>")).collect::<String>();
    let source=format!("<p>{}</p>{subtasks}{}","材料条件".repeat(70),figure());
    let q=prepare(&source,true);let html=q["stem_html"].as_str().unwrap();assert!(html.contains("data-print-side=\"subquestions\""),"{html}");
    let unknown=prepare(&format!("<p><math><mi>x</mi></math>未知宽度</p>{}",figure()),false);
    assert!(!unknown["stem_html"].as_str().unwrap().contains("print-layout-right"));
    let mut renamed=q.clone();renamed["id"]=991.into();renamed["source_key"]="renamed:unrelated".into();renamed["number"]="876".into();
    let mut original=json!({"id":72,"source_key":"synthetic:reading","question_type":"解答题","pages":[{"id":"first","html":source}]});
    original["id"]=renamed["id"].clone();original["source_key"]=renamed["source_key"].clone();original["number"]=renamed["number"].clone();
    let second=prepare_print_questions(&[original],&json!({"space_mode":"auto","answer_space":3}),&Metrics(true),&mut |_|panic!()).unwrap();assert_eq!(q["stem_html"],second.questions[0]["stem_html"]);
}

#[test]
fn table_content_sizes_and_shared_chart_preserve_merged_headers(){
    let source="<table><tr><th colspan=\"3\">调查结果</th></tr><tr><th>组</th><th>人数</th><th>百分比</th></tr><tr><td>甲</td><td>123</td><td>25%</td></tr></table>";
    let q=prepare(&format!("<p>根据表与图，完成问题.</p>{source}<p>(1)补全数据.</p>{}",figure()),true);
    let html=q["stem_html"].as_str().unwrap();assert!(html.contains("data-print-side=\"table\""),"{html}");
    let mut tree=math_bank_core::export_tree::parse(source);table_layout::prepare(&mut tree,&Metrics(true));
    let table=tree.children.iter().find_map(|t|t.element()).unwrap();let widths=table_layout::widths(table,175.).unwrap();assert!(widths.iter().sum::<f64>()<100.);assert!(widths[2]>widths[0]);assert!(table_layout::height_mm(table,175.,&Metrics(true)).unwrap()>0.);
    assert!(math_bank_core::print_rules::answer_space::text_height_mm(&tree,175.,&Metrics(true)).is_some());
    let bounded=table_layout::widths(table,20.).unwrap();assert!((bounded.iter().sum::<f64>()-20.).abs()<0.001);
    let raw=prototype_document();let png=raw.questions[0].blocks.iter().find_map(|b|if let Block::Figure{value}=b{Some(value.png.clone())}else{None}).unwrap();
    let input=ExportInput{request:ExportRequest{source:ExportSource::Catalog{question_ids:vec![72]},format:ExportFormat::Docx,teacher:false,title:None,settings:None},title:"独立表图验收".into(),filename:"table.docx".into(),settings:json!({}),questions:vec![q.clone()]};
    let doc=ExportDocument::from_prepared(&input,&[q],"test",&mut |_|Ok(png.to_vec())).unwrap();
    fn has_span(blocks:&[Block])->bool{blocks.iter().any(|b|if let Block::Table{value}=b{value.role==TableRole::Data&&value.rows[0][0].column_span==3||value.rows.iter().flatten().any(|c|has_span(&c.content))}else{false})}
    assert!(has_span(&doc.questions[0].blocks));
    assert!(print_html(&doc).unwrap().contains("<thead>"));
    let bytes=docx_bytes(&doc).unwrap();let mut zip=zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();let mut xml=String::new();zip.by_name("word/document.xml").unwrap().read_to_string(&mut xml).unwrap();assert_eq!(xml.matches("<w:tblHeader").count(),2);
}

#[test]
fn classroom_continuations_share_continuous_subtasks_and_one_deduplicated_diagram(){
    let layouts=json!([{"id":"a","html":"<p>23. 原题条件</p><p class=\"continuation-context\">公共条件</p><p>(1)统计材料</p>","figures":[{"id":"fa","src":"/assets/chart"}]},{"id":"b","html":"<p class=\"continuation-context\">公共条件</p><p>(2)后续决策</p>","figures":[{"id":"fb","src":"/assets/chart"}]}]);
    let pages=math_bank_core::course_merge::compatibility_pages(layouts.as_array().unwrap()).unwrap();
    let q=json!({"id":1,"number":"23","source_key":"stage:test","question_type":"解答题","course_layout":layouts,"pages":pages});let before=q.clone();
    let prepared=prepare_print_questions(&[q.clone()],&json!({"space_mode":"auto","answer_space":3}),&Metrics(true),&mut |_|panic!()).unwrap();
    let html=prepared.questions[0]["stem_html"].as_str().unwrap();assert_eq!(html.matches("<img ").count(),1);assert_eq!(html.matches("公共条件").count(),1);assert!(!html.contains("23. 原题条件"));assert!(html.find("后续决策").unwrap()<html.find("<img ").unwrap());assert!(!html.contains("print-reading-segment"));assert_eq!(q,before);
}

#[test]
fn classroom_page_count_and_saved_widths_do_not_split_print_subtasks(){
    let heading="<p>共同条件，求解下面各问.</p>";
    let task1="<p>(1)根据条件作图，保留作图痕迹.</p>";
    let task2="<p>(2)在前问条件下计算角度.</p>";
    let page=|task:&str|format!("<div class=\"qtext\" style=\"width:1428px\">{heading}<div class=\"layout-scheme3-details\" style=\"width:900px\">{task}</div></div>{}",figure());
    let split=json!({"id":72,"source_key":"synthetic:continuation","question_type":"解答题","pages":[{"id":"a","html":page(task1)},{"id":"b","html":page(task2)}]});
    let before=split.clone();
    let settings=json!({"space_mode":"auto","answer_space":3});
    let a=prepare_print_questions(&[split.clone()],&settings,&Metrics(true),&mut |_|panic!()).unwrap().questions.remove(0);
    let mut joined=split.clone();joined["pages"]=json!([{"id":"all","html":format!("{heading}{task1}{task2}{}",figure())}]);
    let b=prepare_print_questions(&[joined],&settings,&Metrics(true),&mut |_|panic!()).unwrap().questions.remove(0);
    assert_eq!(a["stem_html"],b["stem_html"],"A classroom continuation is not a print-layout stage");
    assert_eq!(a["answer_space"],b["answer_space"]);
    assert_eq!(split,before);
    let html=a["stem_html"].as_str().unwrap();assert!(!html.contains("layout-scheme3-details"));
    assert!(html.find("角度").unwrap()<html.find("<img ").unwrap());
    let mut renamed=split;renamed["id"]=901.into();renamed["source_key"]="other-identity".into();
    let c=prepare_print_questions(&[renamed],&settings,&Metrics(true),&mut |_|panic!()).unwrap().questions.remove(0);
    assert_eq!(a["stem_html"],c["stem_html"]);
}

#[test]
fn distinct_continuation_diagrams_share_a_group_but_semantic_insertions_stay_in_place(){
    let sources=json!([{"id":"a","html":format!("<p>共同条件.</p><p>(1)第一个小问.</p>{}",figure())},{"id":"b","html":"<p>共同条件.</p><p>(2)第二个小问.</p><div class=\"figure-group\"><img src=\"/assets/flow\" data-print-width-mm=\"40\"><div class=\"figure-caption\">不同图形</div></div>"}]);
    let q=json!({"id":72,"question_type":"解答题","pages":sources});
    let result=prepare_print_questions(&[q],&json!({"space_mode":"auto","answer_space":3}),&Metrics(true),&mut |_|panic!()).unwrap();
    let html=result.questions[0]["stem_html"].as_str().unwrap();assert_eq!(html.matches("<img ").count(),2);assert!(html.find("第二个小问").unwrap()<html.find("<img ").unwrap());assert!(html.contains("不同图形"));
    let anchored=format!("<p>共同条件.</p><p>(1)阅读材料中的图.</p>{}<div class=\"page-break\"></div><p>(2)解释材料中的结论.</p>",figure().replace("figure-group","figure-group anchored-figure"));
    let q=prepare(&anchored,true);let html=q["stem_html"].as_str().unwrap();assert!(html.find("<img ").unwrap()<html.find("解释材料").unwrap());assert!(html.contains("page-break"));
}

#[test]
fn answer_budget_can_paginate_by_line_without_pulling_the_prompt(){
    let mut doc=prototype_document();doc.questions.truncate(1);let q=&mut doc.questions[0];q.kind=math_bank_render::QuestionKind::Solution;q.answer_lines=3;q.blocks=vec![Block::Paragraph{content:vec![Inline::Text{text:"最后一个小问，请写出过程.".into(),style:math_bank_render::TextStyle::Normal}]}];
    let html=print_html(&doc).unwrap();assert!(!html.contains("answer-tail"));assert_eq!(html.matches("<div class=\"answer-line\"></div>").count(),3);
    let bytes=docx_bytes(&doc).unwrap();let mut zip=zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();let mut xml=String::new();zip.by_name("word/document.xml").unwrap().read_to_string(&mut xml).unwrap();assert_eq!(xml.matches("w:line=\"312\" w:lineRule=\"exact\"").count(),3);assert!(!xml.contains("w:line=\"935\""));assert!(!xml.contains("<w:keepNext"));
    doc.mode=math_bank_render::PrintMode::InlineFull;assert!(!print_html(&doc).unwrap().contains("<div class=\"answer-space\">"));
}
