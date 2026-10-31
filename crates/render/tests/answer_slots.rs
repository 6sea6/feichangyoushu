use math_bank_core::{export_input::{ExportInput,ExportRequest,ExportSource,ExportFormat},print_rules::PrintMetrics,export_tree::Node};
use math_bank_render::{Block,Inline,ExportDocument,docx_bytes,print_html};
use serde_json::json;
use std::io::Read;
struct Metrics;
impl PrintMetrics for Metrics {
    fn text_width_pt(&self,text:&str,font:f64)->Option<f64>{Some(text.chars().map(|c|if c.is_ascii(){0.5}else{1.}).sum::<f64>()*font)}
    fn text_height_pt(&self,_:&str,font:f64)->Option<f64>{Some(font)}
    fn text_height_with_baseline_pt(&self,_:&str,font:f64)->Option<f64>{Some(font)}
    fn math_size_pt(&self,_:&Node,font:f64)->Option<(f64,f64)>{Some((font,font))}
    fn image_size_px(&self,_:&str)->Option<(f64,f64)>{None}
}
fn widths(blocks:&[Block])->Vec<f64>{blocks.iter().flat_map(|b|match b{
    Block::Paragraph{content}|Block::Caption{content}=>content.iter().filter_map(|i|match i{Inline::Blank{width_mm}=>Some(*width_mm),Inline::AnswerSlot{width_mm,fence_width_mm,..}=>Some(width_mm+fence_width_mm),_=>None}).collect(),
    Block::Table{value}=>value.rows.iter().flatten().flat_map(|c|widths(&c.content)).collect(),_=>vec![]}).collect()}
#[test]
fn common_preparation_writes_centered_slots_without_changing_width_or_answers(){
    for identity in ["original","renamed"] {for teacher in [false,true] {for path in ["ordinary","authored","edited"] {
        let mut question=json!({"id":7,"source_key":identity,"number":"981","question_type":"填空题","body_edited":path=="edited",
            "pages":[{"id":"page","html":"<p>答案<math><mo>(</mo></math>▲<math><mo>)</mo></math>，数值<span class=\"blank\" data-blank-width-mm=\"24\">______</span>▲，△ABC，点(1,2).</p>"}],"answer_html":"<p>审核答案△ABC</p>","answer_reviewed":true});
        if path!="edited" {
            question["course_layout"]=json!([{"id":"page","html":question["pages"][0]["html"],"layout":if path=="authored"{"authored"}else{"text"},"figures":[]}]);
            question["pages"]=math_bank_core::course_merge::compatibility_pages(question["course_layout"].as_array().unwrap()).unwrap();
        }
        if identity=="renamed"{question["id"]=47001.into();question["number"]="37".into();}
        let before=question.clone();let mut dimensions=vec![];
        for on in [false,true] {
            let settings=json!({"answer_placeholder":on,"space_mode":"auto","answer_space":3});
            let prepared=math_bank_core::print_content::prepare_print_questions(&[question.clone()],&settings,&Metrics,&mut |_|panic!("no image")).unwrap();
            let input=ExportInput{request:ExportRequest{source:ExportSource::Catalog{question_ids:vec![question["id"].as_i64().unwrap()]},format:ExportFormat::Docx,teacher,title:None,settings:None},settings,title:"规则验收".into(),filename:format!("{identity}.docx"),questions:vec![question.clone()]};
            let doc=ExportDocument::from_prepared(&input,&prepared.questions,"test",&mut |_|panic!("no image")).unwrap();
            dimensions.push(widths(&doc.questions[0].blocks));
            let html=print_html(&doc).unwrap();assert_eq!(html.matches('▲').count(),if on{2}else{0});assert!(html.contains("△ABC"));
            assert!(html.contains("width:24mm"));if on{assert!(html.contains("text-align:center"));}
            let bytes=docx_bytes(&doc).unwrap();let mut zip=zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();let mut xml=String::new();zip.by_name("word/document.xml").unwrap().read_to_string(&mut xml).unwrap();
            assert_eq!(xml.matches(">▲</w:t>").count(),if on{2}else{0});
            if teacher{assert!(xml.contains("审核答案△ABC"));}
        }
        assert_eq!(dimensions[0],dimensions[1]);assert_eq!(dimensions[0].len(),2);assert_eq!(question,before);
    }}}
}
