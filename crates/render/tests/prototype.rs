use math_bank_render::{
    Block, Inline, Math, MathStyle, MathTokenKind, QuestionKind, TextStyle, docx_bytes,
    parse_mathml, print_html, prototype_document, svg_to_png,
};
use quick_xml::{Reader, events::Event};
use std::io::{Cursor, Read};

fn part(bytes: &[u8], name: &str) -> String {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut text = String::new();
    archive
        .by_name(name)
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    text
}

fn valid_xml(bytes: &[u8]) {
    let mut reader = Reader::from_reader(bytes);
    loop {
        if matches!(reader.read_event().unwrap(), Event::Eof) {
            break;
        }
    }
}

#[test]
fn explicit_initial_page_break_precedes_the_question_heading_in_both_formats() {
    let document = prototype_document();
    let xml = part(&docx_bytes(&document).unwrap(), "word/document.xml");
    assert!(xml.find("w:type=\"page\"").unwrap() < xml.find(">2. ").unwrap());
    let html = print_html(&document).unwrap();
    assert!(html.contains(
        "<div class=\"page-break\"></div><section class=\"question\"><p><span style=\"font-weight:bold;"
    ));
}

#[test]
fn editable_math_picture_relationships_and_xml_escaping() {
    let mut document = prototype_document();
    document.title = "原生公式 <&\"'".into();
    let original = document.clone();
    let bytes = docx_bytes(&document).unwrap();
    assert_eq!(document, original);
    let xml = part(&bytes, "word/document.xml");
    for tag in [
        "m:f",
        "m:rad",
        "m:sSubSup",
        "m:m",
        "m:bar",
        "w:drawing",
        "w:vertAlign",
    ] {
        assert!(xml.contains(&format!("<{tag}")), "{tag}");
    }
    assert!(xml.contains("m:val=\"i\""));
    assert!(xml.contains("m:val=\"p\""));
    assert!(xml.contains("原生公式 &lt;&amp;&quot;&apos;"));
    assert!(!xml.contains("未审核答案不得输出"));
    let footer = part(&bytes, "word/footer1.xml");
    assert!(footer.contains("PAGE"));
    assert!(footer.contains("w:val=\"center\""));
    assert!(footer.contains("w:val=\"18\""));
    let mut archive = zip::ZipArchive::new(Cursor::new(&bytes)).unwrap();
    for index in 0..archive.len() {
        let mut file = archive.by_index(index).unwrap();
        if file.name().ends_with(".xml") || file.name().ends_with(".rels") {
            let mut content = Vec::new();
            file.read_to_end(&mut content).unwrap();
            valid_xml(&content);
        }
    }
    let expected = document.questions[0]
        .blocks
        .iter()
        .find_map(|block| {
            if let Block::Figure { value } = block {
                Some(&value.png)
            } else {
                None
            }
        })
        .unwrap();
    let mut actual = Vec::new();
    archive
        .by_name("word/media/image1.png")
        .unwrap()
        .read_to_end(&mut actual)
        .unwrap();
    assert_eq!(actual, *expected);
}

#[test]
fn formula_roles_entities_arity_and_unsupported_content() {
    let formula = parse_mathml("<math><mi>x</mi><mo>&lt;</mo><mn>3</mn><mtext> cm &amp; s</mtext><mspace width=\"2em\"/></math>").unwrap();
    let Math::Row { children } = &formula else {
        panic!()
    };
    assert!(matches!(
        &children[0],
        Math::Token {
            role: MathTokenKind::Identifier,
            style: MathStyle::Italic,
            ..
        }
    ));
    assert!(
        matches!(&children[1], Math::Token { text, role: MathTokenKind::Operator, .. } if text == "<")
    );
    let html = formula.to_mathml().unwrap();
    assert!(html.contains("<mo mathvariant=\"normal\">&lt;</mo>"));
    for bad in [
        "<math><mfrac><mi>x</mi></mfrac></math>",
        "<math><maction><mi>x</mi></maction></math>",
        "<math><mi mathvariant=\"bold\">x</mi></math>",
        "<math><mi>x</mi>",
        "<math/><math/>",
        "<!DOCTYPE math SYSTEM 'file:///x'><math/>",
    ] {
        assert!(parse_mathml(bad).is_err(), "{bad}");
    }
    assert!(
        parse_mathml("<math><mtable><mtr><mtd><mn>1</mn></mtd></mtr><mtr/></mtable></math>")
            .is_err()
    );
}

#[test]
fn latex_operator_forms_are_editable_and_safe_in_both_outputs() {
    let generated = math_bank_render::latex::converter::convert(
        r"\left(\frac{x+1}{x-1}\right)^2", "inline",
    ).unwrap();
    assert!(generated.contains("form=\"prefix\""));
    assert!(generated.contains("form=\"postfix\""));
    assert_eq!(math_bank_render::validate_formula_html(&generated).unwrap(), 1);

    let math = parse_mathml(r#"<math><mo form="PREFIX">−</mo><mi>x</mi><mo form="infix">+</mo><mi>y</mi><mo form="postfix">!</mo></math>"#).unwrap();
    let html = math.to_mathml().unwrap();
    for form in ["prefix", "infix", "postfix"] { assert!(html.contains(&format!("form=\"{form}\""))); }
    assert!(parse_mathml(r#"<math><mo form="unknown">+</mo></math>"#).is_err());
    assert!(parse_mathml(r#"<math><mi form="prefix">x</mi></math>"#).is_err());
}

#[test]
fn student_teacher_answers_manual_space_and_identity_independence() {
    let mut document = prototype_document();
    let before = docx_bytes(&document).unwrap();
    let html_before = print_html(&document).unwrap();
    for question in &mut document.questions {
        question.stable_id = "renamed-unrelated".into();
        question.original_number = "9001".into();
    }
    assert_eq!(before, docx_bytes(&document).unwrap());
    assert_eq!(html_before, print_html(&document).unwrap());
    document.mode = math_bank_render::PrintMode::InlineFull;
    assert!(
        !print_html(&document)
            .unwrap()
            .contains("未审核答案不得输出")
    );
    document.questions[0].answer.as_mut().unwrap().reviewed = true;
    let teacher = print_html(&document).unwrap();
    assert!(teacher.contains("未审核答案不得输出"));
    assert!(!teacher.contains("<div class=\"answer-space\">"));
    document.mode = math_bank_render::PrintMode::Student;
    document.questions[0].kind = QuestionKind::Choice;
    assert!(!print_html(&document).unwrap().contains("<div class=\"answer-space\">"));
    document.questions[0].kind = QuestionKind::Solution;
    document.questions[0].answer_lines = 0;
    assert!(!print_html(&document).unwrap().contains("<div class=\"answer-space\">"));
}

#[test]
fn svg_direct_render_local_defs_and_restricted_resources() {
    let source = br##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"><defs><path id="p" d="M0 0H20V10H0Z"/></defs><use href="#p" fill="red"/></svg>"##;
    let png = svg_to_png(source, &[]).unwrap();
    let image = image::load_from_memory(&png).unwrap().into_rgba8();
    assert_eq!(image.dimensions(), (20, 10));
    assert_eq!(image.get_pixel(5, 5).0, [255, 0, 0, 255]);
    for bad in [
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"><image href="file:///secret.png"/></svg>"#,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"><path onclick="x()"/></svg>"#,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"><animate attributeName="x"/></svg>"#,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="10000" height="10000"/>"#,
    ] {
        assert!(svg_to_png(bad.as_bytes(), &[]).is_err());
    }
}

#[test]
fn html_has_one_margin_source_and_explicit_readiness() {
    let mut document = prototype_document();
    document.questions[0].blocks.push(Block::Paragraph {
        content: vec![Inline::Text {
            text: "<script>alert(1)</script>".into(),
            style: TextStyle::Normal,
        }],
    });
    let html = print_html(&document).unwrap();
    assert!(html.contains("@page { size:A4; margin:16.5mm 17.5mm 15.5mm; }"));
    assert!(html.contains("document.fonts.ready"));
    assert!(html.contains("image.decode()"));
    assert!(html.contains("__MATH_BANK_PRINT_READY__"));
    assert!(html.contains("__MATH_BANK_PRINT_ERROR__"));
    assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
    assert!(html.contains("data:image/png;base64,"));
}

#[test]
fn invalid_text_and_image_reject_before_writing_output() {
    let mut document = prototype_document();
    document.title = "bad\0title".into();
    assert!(docx_bytes(&document).is_err());
    document.title = "safe".into();
    if let Some(Block::Figure { value }) = document.questions[0]
        .blocks
        .iter_mut()
        .find(|block| matches!(block, Block::Figure { .. }))
    {
        value.png = b"not a PNG".as_slice().into();
    }
    assert!(docx_bytes(&document).is_err());
}
