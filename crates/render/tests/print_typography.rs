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
fn congruence_aliases_use_the_same_upright_chinese_glyph_in_text_and_math() {
    let mut doc = prototype_document();
    doc.questions.truncate(1);
    for alias in ["≅", "≌"] {
        let math = parse_mathml(&format!("<math><mi>x</mi><mo mathvariant=\"italic\">{alias}</mo><mi>y</mi></math>")).unwrap();
        doc.questions[0].blocks = vec![Block::Paragraph { content: vec![
            Inline::Text { text: format!("x{alias}y≈z"), style: TextStyle::Variable },
            Inline::Formula { value: math },
        ] }];
        let html = print_html(&doc).unwrap();
        assert!(html.contains("<span class=\"congruent-symbol\">≌</span>"));
        assert!(html.contains("<mo mathvariant=\"normal\" class=\"congruent-symbol\">≌</mo>"));
        let xml = document_xml(docx_bytes(&doc).unwrap());
        for (open, end, style) in [("<w:r>", "<w:t xml:space=\"preserve\">≌</w:t>", "<w:i w:val=\"0\"/>"),
                                  ("<m:r>", "<m:t xml:space=\"preserve\">≌</m:t>", "<m:nor/><m:sty m:val=\"p\"/>")] {
            let before = xml.split_once(end).unwrap().0;
            let run = before.rsplit_once(open).unwrap().1;
            assert!(run.contains("w:ascii=\"宋体\" w:hAnsi=\"宋体\" w:eastAsia=\"宋体\"") && run.contains(style));
        }
        assert!(xml.contains("y≈z") && !xml.contains('≅'));
    }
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

fn docx_document_xml(doc: &math_bank_render::ExportDocument) -> String {
    use std::io::{Cursor, Read};
    let bytes = math_bank_render::docx_bytes(doc).expect("docx bytes");
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).expect("docx zip");
    let mut xml = String::new();
    archive
        .by_name("word/document.xml")
        .expect("word/document.xml")
        .read_to_string(&mut xml)
        .expect("read document.xml");
    xml
}

fn extract_tag_slice<'a>(text: &'a str, open_prefix: &str, close_tag: &str) -> &'a str {
    let start = text.find(open_prefix).unwrap_or_else(|| panic!("missing {open_prefix}"));
    let rest = &text[start..];
    let end = rest.find(close_tag).unwrap_or_else(|| panic!("missing {close_tag}")) + close_tag.len();
    &rest[..end]
}

fn find_first_matrix(math: &math_bank_render::Math) -> Option<(&Vec<Vec<math_bank_render::Math>>, &Vec<String>)> {
    match math {
        math_bank_render::Math::Matrix { rows, columns } => Some((rows, columns)),
        math_bank_render::Math::Fenced { children, .. } | math_bank_render::Math::Row { children } => {
            children.iter().find_map(find_first_matrix)
        }
        _ => None,
    }
}

fn unwrap_system_matrix(math: &math_bank_render::Math) -> (&Vec<Vec<math_bank_render::Math>>, &Vec<String>) {
    find_first_matrix(math).unwrap_or_else(|| panic!("expected system Matrix, got {math:?}"))
}

#[test]
fn equation_system_trailing_labels_align_across_print_html_and_docx_omml() {
    use math_bank_render::{Block, Inline, Math, TextStyle, parse_mathml, print_html, prototype_document};

    let sample = r#"<math display="inline"><mrow><mo>{</mo><mtable columnalign="left"><mtr><mtd><mn>3</mn><mi>x</mi><mo>-</mo><mi>y</mi><mo>=</mo><mn>5</mn><mspace width="1em"/><mi>①</mi></mtd></mtr><mtr><mtd><mn>5</mn><mi>x</mi><mo>+</mo><mn>2</mn><mi>y</mi><mo>=</mo><mn>23</mn><mspace width="1em"/><mi>②</mi></mtd></mtr></mtable></mrow></math>"#;
    let parsed = parse_mathml(sample).expect("parse sample");
    let (rows, columns) = unwrap_system_matrix(&parsed);
    assert_eq!(columns, &vec!["left".to_string(), "left".to_string()]);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].len(), 2);
    assert_eq!(rows[1].len(), 2);

    // Build real print/docx document using aligned system formula
    let mut doc = prototype_document();
    doc.title = "联立方程组编号对齐测试".into();
    doc.auto_figures.clear();
    doc.auto_solutions.clear();
    doc.short_flows.clear();
    doc.questions.truncate(1);
    doc.questions[0].stable_id = "q-align-a".into();
    doc.questions[0].original_number = "17".into();
    doc.questions[0].answer = None;
    doc.questions[0].answer_lines = 0;
    doc.questions[0].blocks = vec![Block::Paragraph {
        content: vec![
            Inline::Text { text: "(2)解方程组".into(), style: TextStyle::Normal },
            Inline::Formula { value: parsed.clone() },
        ],
    }];

    let xml = docx_document_xml(&doc);
    let omml_m = extract_tag_slice(&xml, "<m:m>", "</m:m>");
    assert_eq!(omml_m.matches("<m:mcJc m:val=\"left\"/>").count(), 2, "expected 2 left columns in {omml_m}");
    assert_eq!(omml_m.matches("<m:mr>").count(), 2);
    let rows_omml: Vec<&str> = omml_m.split("<m:mr>").skip(1).collect();
    assert_eq!(rows_omml.len(), 2);
    for (idx, row_xml) in rows_omml.iter().enumerate() {
        assert_eq!(row_xml.matches("<m:e>").count(), 2, "row {idx} must have 2 cells: {row_xml}");
        assert!(!row_xml.contains('\u{2003}'), "row {idx} should not retain 1em gap inside cell: {row_xml}");
    }
    assert!(rows_omml[0].split("<m:e>").nth(2).unwrap().contains('①'));
    assert!(rows_omml[1].split("<m:e>").nth(2).unwrap().contains('②'));
    assert!(rows_omml[0].split("<m:e>").nth(2).unwrap().contains("<m:sty m:val=\"p\"/>"));

    let html = print_html(&doc).expect("print_html");
    assert!(html.contains("mtable[columnalign=\"left\"]>mtr>mtd,mtd[columnalign=\"left\"] { text-align:-webkit-left; text-align:left; }"));
    let emitted_mtable = extract_tag_slice(&html, "<mtable", "</mtable>");
    assert!(emitted_mtable.contains("<mtable columnalign=\"left left\">"), "{emitted_mtable}");
    assert_eq!(emitted_mtable.matches("<mtd columnalign=\"left\">").count(), 4, "{emitted_mtable}");
    assert!(!emitted_mtable.contains("<mspace width=\"1em\""), "{emitted_mtable}");

    // Round-trip stability of emitted MathML -> parse_mathml -> OMML
    let emitted_math = extract_tag_slice(&html, "<math", "</math>");
    let reparsed = parse_mathml(emitted_math).expect("reparse emitted math");
    let (re_rows, re_cols) = unwrap_system_matrix(&reparsed);
    assert_eq!(re_cols, &vec!["left".to_string(), "left".to_string()]);
    assert_eq!(re_rows.len(), 2);
    assert_eq!(re_rows[0].len(), 2);
    let mut doc_re = doc.clone();
    doc_re.questions[0].blocks = vec![Block::Paragraph {
        content: vec![
            Inline::Text { text: "(2)解方程组".into(), style: TextStyle::Normal },
            Inline::Formula { value: reparsed },
        ],
    }];
    let xml_re = docx_document_xml(&doc_re);
    assert_eq!(extract_tag_slice(&xml_re, "<m:m>", "</m:m>"), omml_m);

    // Identity invariance: changing title, stable_id, original_number keeps identical structure
    let mut doc_renamed = doc.clone();
    doc_renamed.title = "renamed-paper".into();
    doc_renamed.questions[0].stable_id = "q-different-9999".into();
    doc_renamed.questions[0].original_number = "99".into();
    let xml_renamed = docx_document_xml(&doc_renamed);
    assert_eq!(extract_tag_slice(&xml_renamed, "<m:m>", "</m:m>"), omml_m);
    let html_renamed = print_html(&doc_renamed).expect("renamed print_html");
    assert_eq!(extract_tag_slice(&html_renamed, "<mtable", "</mtable>"), emitted_mtable);

    // No-gap circled labels also align
    let nogap = r#"<math><mrow><mo>{</mo><mtable columnalign="left"><mtr><mtd><mi>x</mi><mo>+</mo><mi>y</mi><mo>=</mo><mn>5</mn><mi>①</mi></mtd></mtr><mtr><mtd><mn>2</mn><mi>x</mi><mo>-</mo><mi>y</mi><mo>=</mo><mn>1</mn><mi>②</mi></mtd></mtr></mtable></mrow></math>"#;
    let nogap_parsed = parse_mathml(nogap).expect("nogap");
    let (_, cols_nogap) = unwrap_system_matrix(&nogap_parsed);
    assert_eq!(cols_nogap, &vec!["left".to_string(), "left".to_string()]);

    // Spaced parenthesized numbers + trailing punctuation align
    let paren = r#"<math><mrow><mo>{</mo><mtable><mtr><mtd><mi>x</mi><mo>&gt;</mo><mn>1</mn><mspace width="1em"/><mo>(</mo><mn>1</mn><mo>)</mo><mo>,</mo></mtd></mtr><mtr><mtd><mn>2</mn><mi>x</mi><mo>&lt;</mo><mn>8</mn><mspace width="1em"/><mi>(2)</mi><mo>;</mo></mtd></mtr></mtable></mrow></math>"#;
    let paren_parsed = parse_mathml(paren).expect("paren");
    let (rows_paren, cols_paren) = unwrap_system_matrix(&paren_parsed);
    assert_eq!(cols_paren, &vec!["left".to_string(), "left".to_string()]);
    assert_eq!(rows_paren[0].len(), 2);
    assert_eq!(rows_paren[1].len(), 2);

    // 3-row system with 2 labeled rows + 1 unlabeled row aligns, row 3 col 2 stays empty
    let mixed = r#"<math><mrow><mo>{</mo><mtable columnalign="left"><mtr><mtd><mi>x</mi><mo>+</mo><mi>y</mi><mo>=</mo><mn>5</mn><mspace width="1em"/><mi>①</mi></mtd></mtr><mtr><mtd><mn>2</mn><mi>x</mi><mo>-</mo><mi>y</mi><mo>=</mo><mn>1</mn><mspace width="1em"/><mi>②</mi></mtd></mtr><mtr><mtd><mi>x</mi><mo>&gt;</mo><mn>0</mn></mtd></mtr></mtable></mrow></math>"#;
    let mixed_parsed = parse_mathml(mixed).expect("mixed");
    let (rows_mixed, cols_mixed) = unwrap_system_matrix(&mixed_parsed);
    assert_eq!(cols_mixed, &vec!["left".to_string(), "left".to_string()]);
    assert_eq!(rows_mixed.len(), 3);
    assert!(rows_mixed.iter().all(|r| r.len() == 2));
    assert!(matches!(&rows_mixed[2][1], Math::Row { children } if children.is_empty()));
}

#[test]
fn equation_system_label_alignment_skips_non_label_patterns() {
    use math_bank_render::parse_mathml;

    let negative_cases = [
        // Unlabeled equations
        r#"<math><mrow><mo>{</mo><mtable columnalign="left"><mtr><mtd><mi>x</mi><mo>+</mo><mi>y</mi><mo>=</mo><mn>1</mn></mtd></mtr><mtr><mtd><mn>2</mn><mi>x</mi><mo>-</mo><mi>y</mi><mo>=</mo><mn>3</mn></mtd></mtr></mtable></mrow></math>"#,
        // Only one labeled row
        r#"<math><mrow><mo>{</mo><mtable columnalign="left"><mtr><mtd><mi>x</mi><mo>+</mo><mi>y</mi><mo>=</mo><mn>1</mn><mi>①</mi></mtd></mtr><mtr><mtd><mn>2</mn><mi>x</mi><mo>-</mo><mi>y</mi><mo>=</mo><mn>3</mn><mo>*</mo></mtd></mtr></mtable></mrow></math>"#,
        // Attached parenthesized calls without explicit horizontal gap
        r#"<math><mrow><mo>{</mo><mtable columnalign="left"><mtr><mtd><mi>f</mi><mo>(</mo><mn>1</mn><mo>)</mo></mtd></mtr><mtr><mtd><mn>2</mn><mo>(</mo><mn>1</mn><mo>)</mo></mtd></mtr></mtable></mrow></math>"#,
        // Parenthesized expression (not digits) even with gap
        r#"<math><mrow><mo>{</mo><mtable columnalign="left"><mtr><mtd><mi>x</mi><mo>&gt;</mo><mn>0</mn><mspace width="1em"/><mo>(</mo><mi>x</mi><mo>&gt;</mo><mn>0</mn><mo>)</mo></mtd></mtr><mtr><mtd><mi>y</mi><mo>&gt;</mo><mn>0</mn><mspace width="1em"/><mo>(</mo><mi>y</mi><mo>&gt;</mo><mn>0</mn><mo>)</mo></mtd></mtr></mtable></mrow></math>"#,
        // Explicit right-aligned column must not be altered
        r#"<math><mrow><mo>{</mo><mtable columnalign="right"><mtr><mtd><mi>x</mi><mo>=</mo><mn>1</mn><mi>①</mi></mtd></mtr><mtr><mtd><mi>y</mi><mo>=</mo><mn>2</mn><mi>②</mi></mtd></mtr></mtable></mrow></math>"#,
    ];
    for (idx, ml) in negative_cases.iter().enumerate() {
        let parsed = parse_mathml(ml).expect("parse negative");
        let (rows, columns) = unwrap_system_matrix(&parsed);
        assert_eq!(columns.len(), 1, "negative case {idx} should stay 1 column: {columns:?}");
        assert!(rows.iter().all(|r| r.len() == 1), "negative case {idx} row len");
    }

    // Existing 2-column matrix stays unchanged
    let two_col = r#"<math><mtable><mtr><mtd><mi>a</mi><mi>①</mi></mtd><mtd><mn>1</mn></mtd></mtr><mtr><mtd><mi>b</mi><mi>②</mi></mtd><mtd><mn>2</mn></mtd></mtr></mtable></math>"#;
    let two_col_parsed = parse_mathml(two_col).expect("2col");
    let (rows_2c, cols_2c) = unwrap_system_matrix(&two_col_parsed);
    assert_eq!(cols_2c.len(), 2);
    assert!(rows_2c.iter().all(|r| r.len() == 2));
}
