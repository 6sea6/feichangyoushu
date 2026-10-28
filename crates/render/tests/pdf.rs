use base64::{Engine, engine::general_purpose::STANDARD};
use lopdf::{Document, Object, Stream, content::Content, dictionary};
use math_bank_render::{add_page_numbers, add_page_numbers_with_report};

fn fixture(rotate: Option<i64>) -> Document {
    let mut document = Document::with_version("1.7");
    let pages_id = document.new_object_id();
    let icc_id = document.add_object(Stream::new(
        dictionary! { "N" => 3 },
        b"nonstandard ICC test bytes".to_vec(),
    ));
    let image_id = document.add_object(Stream::new(
        dictionary! {
            "Type" => "XObject", "Subtype" => "Image", "Width" => 1, "Height" => 1,
            "ColorSpace" => vec![Object::Name(b"ICCBased".to_vec()), Object::Reference(icc_id)],
            "BitsPerComponent" => 8,
        },
        vec![12, 34, 56],
    ));
    let content_id = document.add_object(Stream::new(
        dictionary! {},
        b"q 20 0 0 20 10 10 cm /Im1 Do Q".to_vec(),
    ));
    let resources = dictionary! { "XObject" => dictionary! { "Im1" => image_id } };
    let mut page = dictionary! { "Type" => "Page", "Parent" => pages_id, "Contents" => content_id };
    if let Some(rotate) = rotate {
        page.set("Rotate", rotate);
    }
    let page_id = document.add_object(page);
    document.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages", "Kids" => vec![Object::Reference(page_id)], "Count" => 1,
            "MediaBox" => vec![0.into(), 0.into(), Object::Real(595.2756), Object::Real(841.8898)],
            "Resources" => resources,
        }),
    );
    let catalog = document.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    document.trailer.set("Root", catalog);
    document
}

#[test]
fn page_numbers_use_inherited_a4_resources_without_changing_image_or_icc() {
    let folder = tempfile::tempdir().unwrap();
    let input = folder.path().join("input.pdf");
    let output = folder.path().join("output.pdf");
    let mut before = fixture(None);
    before.save(&input).unwrap();
    let report = add_page_numbers_with_report(&input, &output).unwrap();
    assert_eq!(report.pages, 1);
    assert_eq!(report.normalized_skia_images, 0);
    assert_eq!(report.preserved_image_stream_sha256.len(), 1);
    let after = Document::load(&output).unwrap();
    for (id, object) in &before.objects {
        if let Object::Stream(stream) = object {
            let result = after.get_object(*id).unwrap().as_stream().unwrap();
            assert_eq!(stream.content, result.content);
            assert_eq!(stream.dict, result.dict);
        }
    }
    let page_id = *after.get_pages().values().next().unwrap();
    let content = Content::decode(&after.get_page_content(page_id).unwrap()).unwrap();
    let font = content
        .operations
        .iter()
        .find(|operation| operation.operator == "Tf")
        .unwrap();
    let font_size = match font.operands[1] {
        Object::Integer(value) => value as f32,
        Object::Real(value) => value,
        _ => panic!("font size is not numeric"),
    };
    assert_eq!(font_size, 9.0);
    let text = content
        .operations
        .iter()
        .find(|operation| operation.operator == "Tj")
        .unwrap();
    assert_eq!(text.operands[0].as_str().unwrap(), b"1");
    assert_eq!(content.operations.first().unwrap().operator, "q");
    assert_eq!(content.operations.last().unwrap().operator, "Q");
}

#[test]
fn rotated_or_non_a4_pages_reject_without_output() {
    let folder = tempfile::tempdir().unwrap();
    let input = folder.path().join("input.pdf");
    let output = folder.path().join("output.pdf");
    fixture(Some(90)).save(&input).unwrap();
    assert!(add_page_numbers(&input, &output).is_err());
    assert!(!output.exists());
    let mut document = fixture(None);
    let page = *document.get_pages().values().next().unwrap();
    document
        .get_object_mut(page)
        .unwrap()
        .as_dict_mut()
        .unwrap()
        .set("MediaBox", vec![0.into(), 0.into(), 612.into(), 792.into()]);
    document.save(&input).unwrap();
    assert!(add_page_numbers(&input, &output).is_err());
    assert!(!output.exists());
}

#[test]
fn only_the_captured_standard_skia_profile_changes_image_color_space() {
    let profile = STANDARD
        .decode(include_str!("fixtures/google-skia-srgb.base64").trim())
        .unwrap();
    for known in [true, false] {
        let folder = tempfile::tempdir().unwrap();
        let input = folder.path().join("input.pdf");
        let output = folder.path().join("output.pdf");
        let mut document = fixture(None);
        let mut bytes = profile.clone();
        if !known {
            bytes[100] ^= 1;
        }
        for object in document.objects.values_mut() {
            if let Object::Stream(stream) = object {
                if stream
                    .dict
                    .get(b"N")
                    .ok()
                    .and_then(|value| value.as_i64().ok())
                    == Some(3)
                {
                    stream.set_content(bytes.clone());
                }
            }
        }
        document.save(&input).unwrap();
        add_page_numbers(&input, &output).unwrap();
        let after = Document::load(&output).unwrap();
        for (identity, object) in &document.objects {
            if let Object::Stream(stream) = object {
                let result = after.get_object(*identity).unwrap().as_stream().unwrap();
                assert_eq!(result.content, stream.content);
                if stream
                    .dict
                    .get(b"Subtype")
                    .ok()
                    .and_then(|value| value.as_name().ok())
                    == Some(b"Image")
                {
                    let space = result.dict.get(b"ColorSpace").unwrap();
                    if known {
                        assert_eq!(space.as_name().unwrap(), b"DeviceRGB");
                    } else {
                        assert_eq!(space, stream.dict.get(b"ColorSpace").unwrap());
                    }
                }
            }
        }
    }
}
