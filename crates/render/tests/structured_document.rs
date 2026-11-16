use math_bank_render::{
    Block, Table, TableCell, TableRole, docx_bytes, print_html, prototype_document,
};
use std::io::Read;
fn cell(content: Vec<Block>, column_span: u16, row_span: u16) -> TableCell {
    TableCell {
        content,
        column_span,
        row_span,
        header: false,
    }
}

#[test]
fn one_public_document_writes_editable_table_math_and_original_picture_bytes_for_both_print_formats()
 {
    let mut document = prototype_document();
    document.questions.truncate(1);
    let formula = document.questions[0]
        .blocks
        .iter()
        .find(|block| matches!(block, Block::Formula { .. }))
        .unwrap()
        .clone();
    let image = document.questions[0]
        .blocks
        .iter()
        .find(|block| matches!(block, Block::Figure { .. }))
        .unwrap()
        .clone();
    let image_bytes = match &image {
        Block::Figure { value } => value.png.to_vec(),
        _ => unreachable!(),
    };
    document.questions[0].blocks = vec![Block::Table {
        value: Table {
            role: TableRole::Data,
            caption: None, columns_mm: vec![80., 95.],
            rows: vec![
                vec![cell(vec![formula], 1, 2), cell(vec![image], 1, 1)],
                vec![cell(vec![Block::AnswerSpace { lines: 2 }], 1, 1)],
            ],
        },
    }];
    let bytes = docx_bytes(&document).unwrap();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut xml = String::new();
    zip.by_name("word/document.xml")
        .unwrap()
        .read_to_string(&mut xml)
        .unwrap();
    assert!(xml.contains("<w:tbl>"));
    assert!(xml.contains("<w:vMerge w:val=\"restart\""));
    assert!(xml.contains("<w:vMerge/>") || xml.contains("<w:vMerge />"));
    assert!(xml.contains("<m:oMath"));
    assert!(xml.contains("<w:drawing>"));
    let mut image = vec![];
    zip.by_name("word/media/image1.png")
        .unwrap()
        .read_to_end(&mut image)
        .unwrap();
    assert_eq!(image, image_bytes);
    let html = print_html(&document).unwrap();
    assert!(html.contains("rowspan=\"2\""));
    assert!(html.contains("<math"));
    assert!(html.contains("data:image/png;base64,"));
    assert_eq!(html.matches("<div class=\"answer-line\"></div>").count(),4);
}

#[test]
fn invalid_table_spans_and_empty_columns_are_rejected_before_outputs() {
    for table in [
        Table {
            role: TableRole::Data,
            caption: None, columns_mm: vec![],
            rows: vec![vec![cell(vec![], 1, 1)]],
        },
        Table {
            role: TableRole::Options,
            caption: None, columns_mm: vec![100., 100.],
            rows: vec![vec![cell(vec![], 2, 1)]],
        },
        Table {
            role: TableRole::Calculations,
            caption: None, columns_mm: vec![175.],
            rows: vec![vec![cell(vec![], 1, 2)]],
        },
    ] {
        let mut document = prototype_document();
        document.questions[0].blocks = vec![Block::Table { value: table }];
        assert!(document.validate().is_err());
    }
}

#[test]
fn different_image_heights_share_a_row_area_and_captions_follow_that_area(){
    use kuchikiki::traits::TendrilSink;
    use math_bank_render::{Inline,TextStyle};
    let mut document=prototype_document();document.questions.truncate(1);
    let base=document.questions[0].blocks.iter().find_map(|block|if let Block::Figure{value}=block{Some(value.clone())}else{None}).unwrap();
    let image=|height:f64,label:&str|{let mut figure=base.clone();figure.width_mm=30.;figure.height_mm=height;figure.alt=label.into();Block::Figure{value:figure}};
    let caption=|text:&str|Block::Caption{content:vec![Inline::Text{text:text.into(),style:TextStyle::Normal}]};
    document.questions[0].blocks=vec![Block::Table{value:Table{role:TableRole::Figures,caption: None, columns_mm:vec![50.,50.,75.],rows:vec![
        vec![cell(vec![image(20.,"short"),caption("甲")],1,1),cell(vec![image(34.,"tall"),caption("乙")],1,1),cell(vec![image(12.,"without-caption")],1,1)],
        vec![cell(vec![image(18.,"second-row"),caption("丙")],1,1),cell(vec![],1,1),cell(vec![image(10.,"renamed-instance"),caption("丁")],1,1)],
    ]}},Block::Table{value:Table{role:TableRole::Data,caption: None, columns_mm:vec![175.],rows:vec![vec![cell(vec![image(12.,"data-table")],1,1)]]}},image(34.,"standalone")];
    let before=document.clone();let html=print_html(&document).unwrap();
    let parsed=kuchikiki::parse_html().one(html).document_node;
    let figures=parsed.select("figure.row-figure").unwrap().collect::<Vec<_>>();
    assert_eq!(figures.len(),5);
    assert_eq!(figures.iter().map(|node|node.attributes.borrow().get("style").unwrap().to_owned()).collect::<Vec<_>>(),["height:34mm","height:34mm","height:34mm","height:18mm","height:18mm"]);
    assert_eq!(parsed.select(".table-data .row-figure").unwrap().count(),0);
    for figure in figures{let image=figure.as_node().select_first("img").unwrap();assert!(image.attributes.borrow().get("style").unwrap().starts_with("width:30mm;height:"));}
    let bytes=docx_bytes(&document).unwrap();let mut zip=zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();let mut xml=String::new();zip.by_name("word/document.xml").unwrap().read_to_string(&mut xml).unwrap();
    let table=xml.split("<w:tbl>").nth(1).unwrap().split("</w:tbl>").next().unwrap();
    let rows=table.split("<w:tr>").skip(1).map(|row|row.split("</w:tr>").next().unwrap()).collect::<Vec<_>>();
    assert_eq!(rows.len(),4,"Each logical image row needs a separate caption row");
    assert!(rows[0].contains("<w:drawing>")&&!rows[0].contains("甲"));
    assert!(rows[1].contains("甲")&&!rows[1].contains("<w:drawing>"));
    assert!(rows[0].contains("<w:vAlign w:val=\"center\""));
    assert!(!table.contains("w:before=\"454\""),"Do not inflate paragraphs to align unequal images");
    assert!(rows[0].contains("<w:keepNext"));
    assert!(!rows[1].contains("<w:keepNext/>"),"Caption row must not keep the next question");
    assert_eq!(document,before);
}
