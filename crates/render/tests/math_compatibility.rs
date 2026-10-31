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
