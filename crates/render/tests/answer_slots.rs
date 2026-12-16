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

#[test]
fn only_choice_stems_and_options_lose_final_periods_in_both_writers(){
    for kind in ["选择题","填空题","解答题"] {for path in ["ordinary","authored","edited"]{
        let mut question=json!({"id":71,"source_key":"punctuation:renamed","number":"83","question_type":kind,"body_edited":path=="edited","pages":[{"id":"p","html":"<p>先读第一句.数值3.14，结论（　　）.</p><p class=\"option\"><span class=\"option-label\">A.</span>甲.</p><p class=\"option\"><span class=\"option-label\">B.</span>乙.</p><p class=\"option\"><span class=\"option-label\">C.</span>丙.</p><p class=\"option\"><span class=\"option-label\">D.</span>丁.</p><p>另附说明.保持.</p>"}],"answer_html":"<p>答案保留句号.</p>","answer_reviewed":true});
        if path!="edited"{
            question["course_layout"]=json!([{"id":"p","html":question["pages"][0]["html"],"layout":if path=="authored"{"authored"}else{"text"},"figures":[]}]);
            question["pages"]=math_bank_core::course_merge::compatibility_pages(question["course_layout"].as_array().unwrap()).unwrap();
        }
        let settings=json!({"answer_placeholder":false});let prepared=math_bank_core::print_content::prepare_print_questions(&[question.clone()],&settings,&Metrics,&mut |_|panic!("no image")).unwrap();
        let text=math_bank_core::export_tree::parse(prepared.questions[0]["pages"][0]["html"].as_str().unwrap()).text();
        assert!(text.contains("第一句.数值3.14"));assert_eq!(text.contains("甲."),kind!="选择题");assert!(text.contains("A."));
        let input=ExportInput{request:ExportRequest{source:ExportSource::Catalog{question_ids:vec![71]},format:ExportFormat::Docx,teacher:true,title:None,settings:None},settings,title:"标点".into(),filename:"other.docx".into(),questions:vec![question]};
        let mut doc=ExportDocument::from_prepared(&input,&prepared.questions,"test",&mut |_|panic!("no image")).unwrap();math_bank_render::fit_print_pages(&mut doc,&Metrics);let html=print_html(&doc).unwrap();assert!(html.contains("答案保留句号."));assert!(html.contains("另附说明.保持."));assert_eq!(html.contains("answer-slot answer-right"),kind=="选择题");
        let bytes=docx_bytes(&doc).unwrap();let mut zip=zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();let mut xml=String::new();zip.by_name("word/document.xml").unwrap().read_to_string(&mut xml).unwrap();assert!(xml.contains("答案保留句号."));
    }}
}

#[test]
fn terminal_choice_field_uses_normal_inset_or_follows_text_at_local_width(){
    use math_bank_render::{AnswerAlignment,Table,TableCell,TableRole,TextStyle,fit_print_pages,prototype_document};
    for identity in ["source","renamed"]{for (count,width,expected) in [
        (41,175.,AnswerAlignment::default()),
        (44,175.,AnswerAlignment{inset_mm:0.,new_line:false,..Default::default()}),
        (45,175.,AnswerAlignment{new_line:true,..Default::default()}),
        (20,90.,AnswerAlignment{inset_mm:0.,new_line:false,..Default::default()}),
    ]{
        let mut doc=prototype_document();doc.questions.truncate(1);doc.mode=math_bank_render::PrintMode::Student;
        let q=&mut doc.questions[0];q.stable_id=identity.into();q.original_number="991".into();q.number_embedded=true;q.answer_lines=0;q.answer=None;q.allow_neighbour_flow=false;
        q.blocks=vec![Block::Paragraph{content:vec![Inline::Text{text:"字".repeat(count),style:TextStyle::Normal},Inline::AnswerSlot{width_mm:8.,fence_width_mm:2.,parentheses:Some("()".into()),marker_width_mm:0.,right_align:Some(Default::default())}]}];
        if width<175.{q.blocks=vec![Block::Table{value:Table{role:TableRole::Layout,caption:None,columns_mm:vec![width,175.-width],rows:vec![vec![TableCell{content:q.blocks.clone(),column_span:1,row_span:1,header:false},TableCell{content:vec![],column_span:1,row_span:1,header:false}]]}}];}
        fit_print_pages(&mut doc,&Metrics);
        let content=match &doc.questions[0].blocks[0]{Block::Paragraph{content}=>content,Block::Table{value}=>if let Block::Paragraph{content}=&value.rows[0][0].content[0]{content}else{panic!()},_=>panic!()};
        assert!(matches!(content.last(),Some(Inline::AnswerSlot{right_align:Some(actual),..}) if *actual==expected));
        let before=doc.clone();fit_print_pages(&mut doc,&Metrics);assert_eq!(doc,before);
        let html=print_html(&doc).unwrap();assert!(html.contains("answer-slot answer-right"));
        let bytes=docx_bytes(&doc).unwrap();let mut zip=zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();let mut xml=String::new();zip.by_name("word/document.xml").unwrap().read_to_string(&mut xml).unwrap();
        assert!(!xml.contains('\u{2060}'),"WPS may assign width to invisible joiners");
        if expected.inset_mm==0.{
            assert!(!xml.contains("w:val=\"right\""),"Tight fields must follow text, not the page edge");
            assert!(!xml.contains("<w:tab/>"));assert!(html.contains("data-follow-text=\"1\""));
        }else{
            let twips=((width-expected.inset_mm)*1440./25.4).round() as u32;
            assert!(xml.contains(&format!("w:val=\"right\" w:pos=\"{twips}\"")),"{xml}");
        }
        assert_eq!(xml.matches("<w:br/>").count(),0,"An estimated wrap must not add a second break after reader wrapping");
    }}
}

#[test]
fn mixed_choice_fence_sources_share_print_glyphs_width_and_face_without_source_edits(){
    for path in ["ordinary","authored","edited"]{for on in [false,true]{
        let mut fields=vec![];
        for (i,fences) in ["()","（）"].into_iter().enumerate(){
            let (open,close)=(fences.chars().next().unwrap(),fences.chars().last().unwrap());
            let html=format!("<p>已知坐标（1，2），答案<i><span class=\"answer-parentheses\" data-blank-width-mm=\"12\">{open}　　{close}</span></i></p>");
            let mut q=json!({"id":7100+i,"source_key":format!("renamed-fence-{i}"),"number":"999","question_type":"选择题","body_edited":path=="edited","pages":[{"id":"p","html":html}]});
            if path!="edited"{
                q["course_layout"]=json!([{"id":"p","html":q["pages"][0]["html"],"layout":if path=="authored"{"authored"}else{"text"},"figures":[]}]);
                q["pages"]=math_bank_core::course_merge::compatibility_pages(q["course_layout"].as_array().unwrap()).unwrap();
            }
            let before=q.clone();let settings=json!({"answer_placeholder":on});
            let prepared=math_bank_core::print_content::prepare_print_questions(&[q.clone()],&settings,&Metrics,&mut |_|panic!("no image")).unwrap();
            let input=ExportInput{request:ExportRequest{source:ExportSource::Catalog{question_ids:vec![7100+i as i64]},format:ExportFormat::Docx,teacher:false,title:None,settings:None},settings,title:"字形对齐".into(),filename:format!("other-{i}.docx"),questions:vec![q.clone()]};
            let doc=ExportDocument::from_prepared(&input,&prepared.questions,"test",&mut |_|panic!("no image")).unwrap();
            let Block::Paragraph{content}=&doc.questions[0].blocks[0]else{panic!()};
            let slot=content.iter().find(|x|matches!(x,Inline::AnswerSlot{..})).unwrap();
            assert!(matches!(slot,Inline::AnswerSlot{width_mm,parentheses:Some(f),..} if *width_mm==12. && f=="()"));fields.push(slot.clone());
            let html=print_html(&doc).unwrap();assert!(html.contains("坐标（1，2）"));assert!(html.contains("class=\"answer-fence\">(</span>"));
            let bytes=docx_bytes(&doc).unwrap();let mut zip=zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();let mut xml=String::new();zip.by_name("word/document.xml").unwrap().read_to_string(&mut xml).unwrap();
            assert!(xml.contains("w:eastAsia=\"Times New Roman\""));assert_eq!(q,before);
        }
        assert_eq!(fields[0],fields[1],"Mixed source glyphs must have identical print geometry before layout");
    }}
}
