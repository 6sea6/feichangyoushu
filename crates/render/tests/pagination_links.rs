use math_bank_render::{Block, ExportDocument, Inline, QuestionKind, Table, TableCell, TableRole, TextStyle, docx_bytes, prototype_document};
use std::io::Read;

fn p(text: &str) -> Block { Block::Paragraph { content: vec![Inline::Text { text: text.into(), style: TextStyle::Normal }] } }
fn cell(content: Vec<Block>) -> TableCell { TableCell { content, column_span: 1, row_span: 1, header: false } }
fn xml(doc: &ExportDocument) -> String {
    let bytes=docx_bytes(doc).unwrap();let mut zip=zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();let mut result=String::new();zip.by_name("word/document.xml").unwrap().read_to_string(&mut result).unwrap();result
}
fn paragraph<'a>(xml: &'a str, marker: &str) -> &'a str {
    let at=xml.find(marker).unwrap();let start=xml[..at].rfind("<w:p>").unwrap();let end=at+xml[at..].find("</w:p>").unwrap();&xml[start..end]
}
#[test]
fn prose_openings_do_not_chain_a_long_body_to_subquestions() {
    for kind in [QuestionKind::Choice,QuestionKind::Fill,QuestionKind::Solution] {
        for side in [false,true] {
            for identity in ["first","renamed"] {
                let mut d=prototype_document();d.questions.truncate(1);let q=&mut d.questions[0];q.stable_id=identity.into();q.original_number="981".into();q.kind=kind;q.answer_lines=0;
                let body=vec![p(&format!("PROSE_{}", "完整正文条件与说明".repeat(35))),p("FIRST_SUBQUESTION"),p("LAST_SUBQUESTION")];
                q.blocks=if side{vec![Block::Table { value: Table { role:TableRole::Layout,caption:None,columns_mm:vec![130.,3.,42.],rows:vec![vec![cell(body),cell(vec![]),cell(vec![])]] } }]}else{body};
                let out=xml(&d);let first=paragraph(&out,"PROSE_");assert!(!first.contains("w:keepNext"));assert!(first.contains("w:widowControl"));assert!(!paragraph(&out,"FIRST_SUBQUESTION").contains("w:keepNext"));
            }
        }
    }
}
#[test]
fn calculation_rows_keep_their_space_without_paragraph_chains() {
    let mut d=prototype_document();d.questions.truncate(1);let q=&mut d.questions[0];q.answer_lines=0;
    q.blocks=vec![p("CALCULATION_HEADING"),Block::Table { value:Table { role:TableRole::Calculations,caption:None,columns_mm:vec![87.5,87.5],rows:vec![vec![cell(vec![p("CALCULATION_ONE"),Block::AnswerSpace{lines:3}]),cell(vec![p("CALCULATION_TWO"),Block::AnswerSpace{lines:3}])]] } },p("FOLLOWING_BODY")];
    let out=xml(&d);assert!(paragraph(&out,"CALCULATION_HEADING").contains("w:keepNext"));let table=&out[out.find("<w:tbl>").unwrap()..out.find("</w:tbl>").unwrap()];assert!(table.contains("w:cantSplit"));assert!(!table.contains("w:keepNext"));assert_eq!(table.matches("w:line=\"312\"").count(),6);assert!(!paragraph(&out,"FOLLOWING_BODY").contains("w:keepNext"));
}
#[test]
fn side_layout_keeps_only_its_tail_with_the_answer_area() {
    let mut d=prototype_document();d.questions.truncate(1);let picture=d.questions[0].blocks.iter().find(|b|matches!(b,Block::Figure{..})).unwrap().clone();let q=&mut d.questions[0];q.kind=QuestionKind::Solution;q.answer_lines=3;
    q.blocks=vec![Block::Table { value:Table { role:TableRole::Layout,caption:None,columns_mm:vec![130.,3.,42.],rows:vec![vec![cell(vec![p("SIDE_OPENING"),p("SIDE_MIDDLE"),p("SIDE_TAIL")]),cell(vec![]),cell(vec![picture,Block::Caption{content:vec![Inline::Text{text:"PICTURE_CAPTION".into(),style:TextStyle::Normal}]}])]] } }];
    let out=xml(&d);assert!(!paragraph(&out,"SIDE_OPENING").contains("w:keepNext"));assert!(!paragraph(&out,"SIDE_MIDDLE").contains("w:keepNext"));assert!(paragraph(&out,"SIDE_TAIL").contains("w:keepNext"));assert_eq!(out.matches("w:line=\"312\"").count(),3);
}
