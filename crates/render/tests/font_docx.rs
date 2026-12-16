use math_bank_render::{
    ExportFonts, docx_bytes, docx_bytes_with_fonts, prototype_document, write_docx_with_fonts,
};
use quick_xml::{Reader, events::Event};
use sha2::{Digest, Sha256};
use std::{
    io::{Cursor, Read},
    path::Path,
};

fn part(bytes: &[u8], name: &str) -> Vec<u8> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut content = Vec::new();
    archive
        .by_name(name)
        .unwrap()
        .read_to_end(&mut content)
        .unwrap();
    content
}

#[test]
fn per_character_bundled_fallback_is_embedded_in_word_and_applied_to_pdf_html(){
    let bundled=ExportFonts::bundled(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../desktop/resources/fonts")).unwrap();let mut fonts=ExportFonts::default();fonts.glyph_fallbacks.insert('ᵢ',std::sync::Arc::new(bundled.latin));
    let mut document=prototype_document();document.questions[0].blocks=vec![math_bank_render::Block::Paragraph{content:vec![math_bank_render::Inline::Text{text:"变量xᵢ".into(),style:math_bank_render::TextStyle::Normal},math_bank_render::Inline::Formula{value:math_bank_render::Math::identifier("xᵢ")}]}];
    let bytes=docx_bytes_with_fonts(&document,&fonts).unwrap();let xml=text_part(&bytes,"word/document.xml");assert!(xml.contains("w:ascii=\"Liberation Serif\""));assert_eq!(font_keys(&text_part(&bytes,"word/fontTable.xml")).len(),1);assert!(xml.contains("<m:t xml:space=\"preserve\">ᵢ</m:t>"));let html=math_bank_render::print_html_with_fonts(&document,&fonts).unwrap();assert!(html.contains("unicode-range:U+1D62"));assert!(html.contains("MathBankGlyphFallback"));
}

#[test]
fn chinese_text_inside_math_emits_upright_normal_omml_runs_and_html_cjk_math_stack() {
    let mut document = prototype_document();
    document.questions[0].blocks = vec![math_bank_render::Block::Paragraph {
        content: vec![math_bank_render::Inline::Formula {
            value: math_bank_render::parse_mathml(
                "<math xmlns=\"http://www.w3.org/1998/Math/MathML\"><mfrac><mtext>花种数量</mtext><mrow><mi>x</mi><mtext>面积</mtext></mrow></mfrac></math>",
            )
            .unwrap(),
        }],
    }];
    let bytes = docx_bytes_with_fonts(&document, &ExportFonts::default()).unwrap();
    let xml = text_part(&bytes, "word/document.xml");
    assert!(xml.contains("<m:nor/><m:sty m:val=\"p\"/></m:rPr><w:rPr><w:rFonts w:ascii=\"宋体\" w:hAnsi=\"宋体\" w:eastAsia=\"宋体\"/>"));
    assert!(xml.contains("<m:t xml:space=\"preserve\">花种数量</m:t>"));
    assert!(xml.contains("<m:sty m:val=\"i\"/></m:rPr><w:rPr><w:rFonts w:ascii=\"Cambria Math\" w:hAnsi=\"Cambria Math\" w:eastAsia=\"宋体\"/>"));
    assert!(xml.contains("<m:t xml:space=\"preserve\">x</m:t>"));
    assert!(font_keys(&text_part(&bytes, "word/fontTable.xml")).is_empty());
    let html = math_bank_render::print_html_with_fonts(&document, &ExportFonts::default()).unwrap();
    assert!(html.contains("math{font-family:'Cambria Math','宋体',math;}"));
}

fn text_part(bytes: &[u8], name: &str) -> String {
    String::from_utf8(part(bytes, name)).unwrap()
}

fn font_keys(source: &str) -> Vec<String> {
    let mut reader = Reader::from_str(source);
    let mut keys = Vec::new();
    loop {
        match reader.read_event().unwrap() {
            Event::Empty(element) if element.name().as_ref() == b"w:embedRegular" => {
                let attribute = element
                    .attributes()
                    .map(Result::unwrap)
                    .find(|attribute| attribute.key.as_ref() == b"w:fontKey")
                    .unwrap();
                keys.push(
                    attribute
                        .decode_and_unescape_value(reader.decoder())
                        .unwrap()
                        .into_owned(),
                );
            }
            Event::Eof => break,
            _ => (),
        }
    }
    keys
}

#[test]
fn default_font_apis_keep_primary_names_without_embedding_system_font_bytes() {
    let document = prototype_document();
    let expected = docx_bytes(&document).unwrap();
    let actual = docx_bytes_with_fonts(&document, &ExportFonts::default()).unwrap();
    assert_eq!(expected, actual);
    let table = text_part(&actual, "word/fontTable.xml");
    for family in ["宋体", "Times New Roman", "Cambria Math"] {
        assert!(table.contains(&format!("w:name=\"{family}\"")));
    }
    assert!(font_keys(&table).is_empty());
    let mut archive = zip::ZipArchive::new(Cursor::new(&actual)).unwrap();
    assert!(archive.by_name("word/_rels/fontTable.xml.rels").is_err());
    assert!(!text_part(&actual, "word/settings.xml").contains("embedTrueTypeFonts"));
}

#[test]
fn bundled_fonts_keep_all_original_bytes_and_licenses_and_select_each_xml_font_role() {
    let resources = Path::new(env!("CARGO_MANIFEST_DIR")).join("../desktop/resources/fonts");
    let fonts = ExportFonts::bundled(&resources).unwrap();
    let before: Vec<_> = fonts
        .faces()
        .iter()
        .map(|face| Sha256::digest(face.data.as_ref().unwrap()))
        .collect();
    let mut document = prototype_document();
    document.title = "原题说明：宋体、Times New Roman、Cambria Math.".into();
    let original = document.clone();
    let bytes = docx_bytes_with_fonts(&document, &fonts).unwrap();
    assert_eq!(document, original);
    let body = text_part(&bytes, "word/document.xml");
    assert!(body.contains(&document.title));
    for expected in [
        "w:ascii=\"Liberation Serif\"",
        "w:hAnsi=\"STIX Two Math\"",
        "w:eastAsia=\"Noto Serif SC\"",
    ] {
        assert!(body.contains(expected), "{expected}");
    }
    let styles = text_part(&bytes, "word/styles.xml");
    assert!(styles.contains("w:ascii=\"Liberation Serif\""));
    assert!(styles.contains("w:eastAsia=\"Noto Serif SC\""));
    let footer = text_part(&bytes, "word/footer1.xml");
    assert!(footer.contains("w:ascii=\"Liberation Serif\""));
    assert!(footer.contains("w:val=\"18\""));
    let settings = text_part(&bytes, "word/settings.xml");
    assert!(settings.contains("m:val=\"STIX Two Math\""));
    assert!(settings.contains("w:embedTrueTypeFonts w:val=\"true\""));
    assert!(settings.contains("w:saveSubsetFonts w:val=\"false\""));
    let content_types = text_part(&bytes, "[Content_Types].xml");
    assert!(content_types.contains("application/vnd.openxmlformats-officedocument.obfuscatedFont"));
    assert!(
        content_types.contains(
            "application/vnd.openxmlformats-officedocument.wordprocessingml.fontTable+xml"
        )
    );
    assert!(content_types.contains("text/plain"));
    let table = text_part(&bytes, "word/fontTable.xml");
    let keys = font_keys(&table);
    assert_eq!(keys.len(), 3);
    let relationships = text_part(&bytes, "word/_rels/fontTable.xml.rels");
    for (index, face) in fonts.faces().iter().enumerate() {
        let number = index + 1;
        let original_bytes = face.data.as_ref().unwrap();
        let mut embedded = part(&bytes, &format!("word/fonts/font{number}.odttf"));
        assert_eq!(&embedded[32..], &original_bytes[32..]);
        assert_ne!(&embedded[..32], &original_bytes[..32]);
        let hex_key: String = keys[index]
            .chars()
            .filter(|character| character.is_ascii_hexdigit())
            .collect();
        let guid = hex::decode(hex_key).unwrap();
        assert_eq!(guid.len(), 16);
        assert_eq!(guid[6] >> 4, 8);
        assert_eq!(guid[8] >> 6, 2);
        for position in 0..32 {
            embedded[position] ^= guid[15 - position % 16];
        }
        assert_eq!(embedded, *original_bytes);
        assert_eq!(Sha256::digest(original_bytes), before[index]);
        assert!(table.contains(&format!("w:name=\"{}\"", face.family)));
        assert!(relationships.contains(&format!("Target=\"fonts/font{number}.odttf\"")));
        assert!(relationships.contains(&format!("Target=\"font-licenses/font{number}.txt\"")));
        assert_eq!(
            text_part(&bytes, &format!("word/font-licenses/font{number}.txt")),
            *face.license.as_ref().unwrap()
        );
        assert!(
            face.license
                .as_ref()
                .unwrap()
                .contains("SIL OPEN FONT LICENSE")
        );
    }
    let mixed = ExportFonts {
        latin: fonts.latin.clone(),
        ..ExportFonts::default()
    };
    let mixed_bytes = docx_bytes_with_fonts(&document, &mixed).unwrap();
    assert_eq!(
        font_keys(&text_part(&mixed_bytes, "word/fontTable.xml")).len(),
        1
    );
    assert!(text_part(&mixed_bytes, "word/settings.xml").contains("m:val=\"Cambria Math\""));
    let mut corrupted = mixed.clone();
    corrupted.latin.data.as_mut().unwrap()[40] ^= 1;
    let temporary = tempfile::tempdir().unwrap();
    let destination = temporary.path().join("invalid.docx");
    assert!(write_docx_with_fonts(&document, &destination, &corrupted).is_err());
    assert!(!destination.exists());
    assert_eq!(std::fs::read_dir(temporary.path()).unwrap().count(), 0);
}
