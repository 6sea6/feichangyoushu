use math_bank_render::{parse_mathml,validate_formula_html,docx_bytes,prototype_document,Block};
use std::io::{Cursor,Read};

fn document_xml(formulas:&[&str])->String {
    let mut doc=prototype_document();doc.questions.truncate(1);
    doc.questions[0].blocks=formulas.iter().map(|s|Block::Formula{value:parse_mathml(s).unwrap()}).collect();
    let bytes=docx_bytes(&doc).unwrap();let mut zip=zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut xml=String::new();zip.by_name("word/document.xml").unwrap().read_to_string(&mut xml).unwrap();xml
}

#[test]
fn accents_labels_cases_and_padding_remain_editable() {
    let examples=[
        "<math><mn>3.</mn><mover><mn>1</mn><mo>˙</mo></mover><mover><mn>4</mn><mo>˙</mo></mover></math>",
        "<math><mover accent=\"false\"><mo>→</mo><mpadded width=\"+0.833em\" lspace=\"0.556em\" height=\"-.2em\"><mstyle scriptlevel=\"0\"><mtext>第一次</mtext></mstyle><mspace depth=\".25em\"/></mpadded></mover></math>",
        "<math><mrow><mo fence=\"true\" stretchy=\"true\">{</mo><mtable><mtr><mtd columnalign=\"left\"><mi>x</mi><mo>+</mo><mi>y</mi><mo>=</mo><mn>3</mn></mtd></mtr><mtr><mtd columnalign=\"left\"><mi>x</mi><mo>-</mo><mi>y</mi><mo>=</mo><mn>1</mn></mtd></mtr></mtable></mrow></math>",
        "<math><munder><mi>x</mi><mo>¯</mo></munder><mover accent=\"true\"><mi>x</mi><mo>^</mo></mover><munderover><mo>∑</mo><mn>1</mn><mi>n</mi></munderover></math>",
    ];
    for example in examples {assert_eq!(validate_formula_html(&format!("<p>{example}</p>")).unwrap(),1);parse_mathml(&parse_mathml(example).unwrap().to_mathml().unwrap()).unwrap();}
    let xml=document_xml(&examples);
    assert_eq!(xml.matches("<m:acc>").count(),3);
    for text in ["m:chr m:val=\"˙\"","<m:limUpp>","<m:limLow>","第一次","<m:d>","m:begChr m:val=\"{\"","m:endChr m:val=\"\"","m:mcJc m:val=\"left\"","<m:bar>"] {assert!(xml.contains(text),"{text}");}
    assert!(!xml.contains("<w:drawing"));
}

#[test]
fn invalid_or_unknown_math_cannot_be_silently_flattened() {
    for source in [
        "<math><mover><mi>x</mi></mover></math>",
        "<math><mspace width=\"NaNem\"/></math>",
        "<math><mpadded lspace=\"url(x)\"><mi>x</mi></mpadded></math>",
        "<math><mo fence=\"maybe\">(</mo></math>",
        "<math><maction><mi>x</mi></maction></math>",
        "<math><mi onclick=\"x\">x</mi></math>",
    ] {assert!(validate_formula_html(source).is_err(),"{source}");}
    assert!(parse_mathml("<math><mspace depth=\".25em\"/></math>").unwrap().to_mathml().unwrap().contains("0em"));
}

#[test]
fn inline_only_math_paragraphs_stay_left_aligned_and_block_formulas_keep_terminal_punctuation() {
    use math_bank_render::Inline;
    let mut doc = prototype_document();
    doc.questions.truncate(1);
    doc.questions[0].number_embedded = true;
    let eq1 = parse_mathml("<math><mrow><mn>1</mn><mo>+</mo><mi>x</mi></mrow></math>").unwrap();
    let eq2 = parse_mathml("<math><mrow><mo>=</mo><msup><mrow><mo stretchy=\"false\">(</mo><mn>1</mn><mo>+</mo><mi>x</mi><mo stretchy=\"false\">)</mo></mrow><mn>3</mn></msup></mrow></math>").unwrap();
    doc.questions[0].blocks = vec![
        Block::Paragraph { content: vec![Inline::Formula { value: eq1.clone() }] },
        Block::Paragraph {
            content: vec![
                Inline::Formula { value: eq2.clone() },
                Inline::Text { text: ".".into(), style: math_bank_render::TextStyle::Normal },
            ],
        },
        Block::Formula { value: eq1 },
    ];
    let bytes = docx_bytes(&doc).unwrap();
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut xml = String::new();
    zip.by_name("word/document.xml").unwrap().read_to_string(&mut xml).unwrap();
    assert!(xml.contains("<m:oMathPara><m:oMathParaPr><m:jc m:val=\"left\"/></m:oMathParaPr><m:oMath>"));
    assert!(xml.contains("<m:oMathPara><m:oMathParaPr><m:jc m:val=\"center\"/></m:oMathParaPr><m:oMath>"));

    // Explicit display="block" followed by a single period stays Block::Formula.
    let prepared = serde_json::json!([{
        "id": 99,
        "number": "1",
        "question_type": "解答题",
        "answer_space": 0,
        "pages": [{"id": "p1", "html": "<p>推导如下：</p><p><math display=\"block\"><mrow><mi>x</mi><mo>=</mo><mn>1</mn></mrow></math>.</p>"}]
    }]);
    let input = math_bank_core::export_input::ExportInput {
        request: math_bank_core::export_input::ExportRequest {
            source: math_bank_core::export_input::ExportSource::Catalog { question_ids: vec![99] },
            format: math_bank_core::export_input::ExportFormat::Docx,
            teacher: false,
            title: None,
            settings: None,
        },
        settings: serde_json::json!({}),
        title: "块公式".into(),
        filename: "block.docx".into(),
        questions: prepared.as_array().unwrap().clone(),
    };
    let adapted = math_bank_render::ExportDocument::from_prepared(&input, prepared.as_array().unwrap(), "test", &mut |_| panic!("no img")).unwrap();
    assert!(matches!(adapted.questions[0].blocks.as_slice(), [Block::Paragraph { .. }, Block::Formula { .. }]));
    let html = math_bank_render::print_html(&adapted).unwrap();
    assert!(html.contains("class=\"display-math\"") && html.contains(">.</mtext>"));
}

#[test]
fn explicit_stretchy_attribute_roundtrips_strictly_without_auto_fencing() {
    let source = "<math xmlns=\"http://www.w3.org/1998/Math/MathML\"><mrow><mo stretchy=\"false\">(</mo><mn>3</mn><msqrt><mfrac><mn>1</mn><mn>2</mn></mfrac></msqrt><mo stretchy=\"false\">)</mo><mo>÷</mo><msqrt><mn>2</mn></msqrt></mrow></math>";
    let ast = parse_mathml(source).unwrap();
    let roundtrip = ast.to_mathml().unwrap();
    assert_eq!(roundtrip.matches("stretchy=\"false\"").count(), 2, "{roundtrip}");
    let reparsed = parse_mathml(&roundtrip).unwrap();
    let roundtrip2 = reparsed.to_mathml().unwrap();
    assert_eq!(roundtrip2.matches("stretchy=\"false\"").count(), 2, "{roundtrip2}");

    // Distinguish stretchy="false" vs default None in ast_hash64.
    let unfixed = parse_mathml("<math xmlns=\"http://www.w3.org/1998/Math/MathML\"><mrow><mo>(</mo><mn>3</mn><msqrt><mfrac><mn>1</mn><mn>2</mn></mfrac></msqrt><mo>)</mo><mo>÷</mo><msqrt><mn>2</mn></msqrt></mrow></math>").unwrap();
    assert_ne!(ast.ast_hash64(), unfixed.ast_hash64());

    // An explicitly fixed fence="true" stretchy="false" pair must not become stretchy Fenced/m:d.
    let fixed_fence = parse_mathml("<math><mrow><mo fence=\"true\" stretchy=\"false\">(</mo><mfrac><mn>1</mn><mn>2</mn></mfrac><mo fence=\"true\" stretchy=\"false\">)</mo></mrow></math>").unwrap();
    assert!(!matches!(fixed_fence, math_bank_render::Math::Fenced { .. }));
    assert!(fixed_fence.to_mathml().unwrap().contains("stretchy=\"false\""));
}

#[test]
fn unary_sign_operators_emit_prefix_mathml_and_tight_omml_without_affecting_binary_minus() {
    // Leading unary minus (-1^2026) and post-relation unary minus (b = -1) get form="prefix" in MathML
    // and <m:nor/> in OMML; binary subtraction (a - b, |x| - 1, (a - 1) - 2) stays infix.
    let eq_neg = parse_mathml("<math><mrow><mi>b</mi><mo>=</mo><mo>−</mo><mn>1</mn></mrow></math>").unwrap();
    let eq_neg_ml = eq_neg.to_mathml().unwrap();
    assert!(eq_neg_ml.contains("form=\"prefix\">−</mo>"), "{eq_neg_ml}");
    let mut doc = prototype_document();
    doc.questions.truncate(1);
    doc.questions[0].blocks = vec![Block::Paragraph {
        content: vec![
            math_bank_render::Inline::Formula { value: eq_neg.clone() },
            math_bank_render::Inline::Text { text: ".".into(), style: math_bank_render::TextStyle::Normal },
        ],
    }];
    let html_punct = math_bank_render::print_html(&doc).unwrap();
    assert!(html_punct.contains("form=\"prefix\">−</mo>"), "{html_punct}");

    let pow_neg = parse_mathml("<math><mrow><mo>−</mo><msup><mn>1</mn><mn>2026</mn></msup><mo>+</mo><mn>2</mn></mrow></math>").unwrap();
    let pow_neg_ml = pow_neg.to_mathml().unwrap();
    assert_eq!(pow_neg_ml.matches("form=\"prefix\"").count(), 1, "{pow_neg_ml}");
    assert!(pow_neg_ml.contains("form=\"prefix\">−</mo>"), "{pow_neg_ml}");

    let abs_mix = parse_mathml("<math><mrow><mo>|</mo><mo>−</mo><mn>5</mn><mo>|</mo><mo>−</mo><mn>1</mn></mrow></math>").unwrap();
    let abs_mix_ml = abs_mix.to_mathml().unwrap();
    assert_eq!(abs_mix_ml.matches("form=\"prefix\"").count(), 1, "only unary minus inside |−5| is prefix: {abs_mix_ml}");

    let binary_only = parse_mathml("<math><mrow><mo>(</mo><mi>a</mi><mo>−</mo><mn>1</mn><mo>)</mo><mo>−</mo><mn>2</mn></mrow></math>").unwrap();
    let binary_ml = binary_only.to_mathml().unwrap();
    assert!(!binary_ml.contains("form=\"prefix\""), "binary subtraction must stay infix: {binary_ml}");

    // OMML: unary minus gets <m:nor/> while binary subtraction stays a normal math operator.
    let unary_xml = document_xml(&[
        "<math><mrow><mi>b</mi><mo>=</mo><mo>−</mo><mn>1</mn></mrow></math>",
        "<math><mrow><mo>−</mo><msup><mn>1</mn><mn>2026</mn></msup></mrow></math>",
    ]);
    assert!(
        unary_xml.contains("<m:nor/><m:sty m:val=\"p\"/></m:rPr>")
            && unary_xml.contains("<m:t xml:space=\"preserve\">−</m:t>"),
        "unary minus in OMML must emit m:nor: {unary_xml}"
    );
    let binary_xml = document_xml(&["<math><mrow><mi>a</mi><mo>−</mo><mi>b</mi></mrow></math>"]);
    assert!(
        !binary_xml.contains("<m:nor/>"),
        "binary minus in OMML must not emit m:nor: {binary_xml}"
    );
}
