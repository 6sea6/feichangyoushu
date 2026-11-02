use math_bank_render::{Block,Inline,TextStyle,Math,parse_mathml,prototype_document,print_html,docx_bytes};
use std::io::Read;
fn document_xml(bytes:Vec<u8>)->String{let mut zip=zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();let mut text=String::new();zip.by_name("word/document.xml").unwrap().read_to_string(&mut text).unwrap();text}
#[test]
fn parallel_relations_use_chinese_glyphs_in_text_and_formulas_without_changing_double_bars(){
    let mut doc=prototype_document();doc.questions.truncate(1);doc.questions[0].blocks=vec![Block::Paragraph{content:vec![Inline::Text{text:"AB∥CD；‖v‖；|x|".into(),style:TextStyle::Normal},Inline::Formula{value:parse_mathml("<math><mi>AB</mi><mo>∥</mo><mi>CD</mi></math>").unwrap()}]}];
    let html=print_html(&doc).unwrap();assert!(html.contains("<span class=\"parallel-symbol\">∥</span>"));assert!(html.contains("<mo mathvariant=\"normal\" class=\"parallel-symbol\">∥</mo>"));assert!(html.contains("font-family:'宋体',serif!important"));assert!(!html.contains("parallel-symbol\">‖"));
    let xml=document_xml(docx_bytes(&doc).unwrap());assert_eq!(xml.matches("∥").count(),2);assert!(xml.contains("w:ascii=\"宋体\" w:hAnsi=\"宋体\""));assert!(xml.contains("‖v‖；|x|"));assert!(xml.contains("<m:t xml:space=\"preserve\">∥</m:t>"));
    // The formula still represents the parallel relation, not a norm or two slashes.
    assert!(Math::identifier("x").to_mathml().unwrap().contains("<mi"));
    doc.questions[0].blocks=vec![Block::Paragraph{content:vec![Inline::Text{text:"AB∥CD".into(),style:TextStyle::Variable},Inline::Formula{value:parse_mathml("<math><mi>AB</mi><mo mathvariant=\"italic\">∥</mo><mi>CD</mi></math>").unwrap()}]}];
    let xml=document_xml(docx_bytes(&doc).unwrap());assert!(xml.contains("<m:nor/><m:sty m:val=\"p\"/>"));assert!(xml.contains("w:eastAsia=\"宋体\"/><w:sz w:val=\"21\"/><w:i w:val=\"0\"/>"));
}
#[test]
fn vector_body_number_is_not_prefixed_a_second_time_in_either_print_writer(){
    let mut doc=prototype_document();doc.questions.truncate(1);let picture=doc.questions[0].blocks.iter().find(|b|matches!(b,Block::Figure{..})).unwrap().clone();doc.questions[0].blocks=vec![picture];doc.questions[0].number_embedded=true;
    let html=print_html(&doc).unwrap();assert!(!html.contains("1. （8分）"));assert_eq!(html.matches("<figure>").count(),1);
    let xml=document_xml(docx_bytes(&doc).unwrap());assert!(!xml.contains("1. （8分）"));assert_eq!(xml.matches("<w:drawing>").count(),1);
    doc.questions[0].number_embedded=false;assert!(print_html(&doc).unwrap().contains("1. （8分）"));
}
#[test]
fn circled_labels_keep_one_face_and_stay_upright_without_changing_variables(){
    let mut doc=prototype_document();doc.questions.truncate(1);
    let math=parse_mathml("<math mathvariant=\"italic\"><mi>①</mi><mi>x</mi><mn>②</mn></math>").unwrap();
    let formula=math.to_mathml().unwrap();assert!(formula.contains("<mi mathvariant=\"normal\">①</mi>"));assert!(formula.contains("<mi mathvariant=\"italic\">x</mi>"));
    doc.questions[0].blocks=vec![Block::Paragraph{content:vec![Inline::Text{text:"①②x".into(),style:TextStyle::Variable},Inline::Formula{value:math}]}];
    let html=print_html(&doc).unwrap();assert!(html.contains("font-style:normal\">①</span>"));
    let xml=document_xml(docx_bytes(&doc).unwrap());
    for label in ["①","②"]{
        let end=xml.find(&format!("<m:t xml:space=\"preserve\">{label}</m:t>")).unwrap();let start=xml[..end].rfind("<m:r>").unwrap();
        assert!(xml[start..end].contains("<m:sty m:val=\"p\"/>"));assert!(xml[start..end].contains("w:ascii=\"宋体\""));
    }
    assert!(xml.contains("<m:sty m:val=\"i\"/>"));assert!(xml.contains("<w:i w:val=\"0\"/>"));
}
