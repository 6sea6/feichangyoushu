use crate::{RenderError, Result};
use lopdf::{
    Dictionary, Document, Object, ObjectId, Stream,
    content::{Content, Operation},
    dictionary,
};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashSet},
    path::Path,
};

pub const KNOWN_SKIA_SRGB_SHA256: &str =
    "d9f822e8083f2f4d1c91e887454be5f75e8c7144b2853408f361e3c4a7a6b36d";

#[derive(Debug, serde::Serialize)]
pub struct PdfPostprocessReport {
    pub pages: usize,
    pub normalized_skia_images: usize,
    pub preserved_image_stream_sha256: BTreeMap<String, String>,
}

fn image_stream_hashes(document: &Document) -> BTreeMap<String, String> {
    document
        .objects
        .iter()
        .filter_map(|(identity, object)| {
            let Object::Stream(stream) = object else {
                return None;
            };
            if stream
                .dict
                .get(b"Subtype")
                .ok()
                .and_then(|value| value.as_name().ok())
                != Some(b"Image")
            {
                return None;
            }
            Some((
                format!("{} {}", identity.0, identity.1),
                hex::encode(Sha256::digest(&stream.content)),
            ))
        })
        .collect()
}

fn normalize_known_skia_srgb(document: &mut Document) -> Result<usize> {
    let mut images = Vec::new();
    for (identity, object) in &document.objects {
        let Object::Stream(image) = object else {
            continue;
        };
        if image
            .dict
            .get(b"Subtype")
            .ok()
            .and_then(|value| value.as_name().ok())
            != Some(b"Image")
        {
            continue;
        }
        let Ok(space) = image.dict.get(b"ColorSpace") else {
            continue;
        };
        let Object::Array(space) = resolved(document, space)? else {
            continue;
        };
        if space.len() != 2 || space[0].as_name().ok() != Some(b"ICCBased") {
            continue;
        }
        let Ok(profile) = resolved(document, &space[1])?.as_stream() else {
            continue;
        };
        if profile.content.len() > 1024
            || profile
                .dict
                .get(b"N")
                .ok()
                .and_then(|value| value.as_i64().ok())
                != Some(3)
        {
            continue;
        }
        let Ok(raw) = profile.get_plain_content() else {
            continue;
        };
        if raw.len() == 536 && hex::encode(Sha256::digest(&raw)) == KNOWN_SKIA_SRGB_SHA256 {
            images.push(*identity);
        }
    }
    for identity in &images {
        document
            .get_object_mut(*identity)?
            .as_stream_mut()?
            .dict
            .set("ColorSpace", Object::Name(b"DeviceRGB".to_vec()));
    }
    Ok(images.len())
}

pub fn add_page_numbers(input: &Path, output: &Path) -> Result<()> {
    add_page_numbers_with_report(input, output).map(|_| ())
}

pub fn add_page_numbers_with_report(input: &Path, output: &Path) -> Result<PdfPostprocessReport> {
    let mut document = Document::load(input)?;
    let images_before = image_stream_hashes(&document);
    if document.trailer.has(b"Encrypt") {
        return Err(RenderError::Unsupported("原型页码不处理加密PDF".into()));
    }
    let pages = document.get_pages();
    if pages.is_empty() || pages.len() > 10_000 {
        return Err(RenderError::Invalid("PDF页数无效".into()));
    }
    let mut dimensions = Vec::new();
    for page_id in pages.values() {
        dimensions.push(validate_page(&document, *page_id)?);
    }
    let normalized_skia_images = normalize_known_skia_srgb(&mut document)?;
    let font_id = document.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica", "Encoding" => "WinAnsiEncoding"
    });
    for ((number, page_id), width) in pages.iter().zip(dimensions) {
        let resources = inherited(&document, *page_id, b"Resources")?;
        let mut resources = resources
            .map(|object| resolved_dictionary(&document, &object))
            .transpose()?
            .unwrap_or_default();
        let mut fonts = resources
            .get(b"Font")
            .ok()
            .map(|object| resolved_dictionary(&document, object))
            .transpose()?
            .unwrap_or_default();
        let mut suffix = 0;
        let mut name = "MathBankPageNumber".to_owned();
        while fonts.has(name.as_bytes()) {
            suffix += 1;
            name = format!("MathBankPageNumber{suffix}");
        }
        fonts.set(name.as_bytes(), font_id);
        resources.set("Font", fonts);
        let original_contents = validated_content_ids(&document, *page_id)?;
        let prefix = document.add_object(Stream::new(Dictionary::new(), b"q\n".to_vec()));
        let text = number.to_string();
        let text_width = text.len() as f32 * 9.0 * 0.556;
        let footer = Content {
            operations: vec![
                Operation::new("Q", vec![]),
                Operation::new("q", vec![]),
                Operation::new("BT", vec![]),
                Operation::new("g", vec![Object::Real(0.0)]),
                Operation::new(
                    "Tf",
                    vec![Object::Name(name.into_bytes()), Object::Real(9.0)],
                ),
                Operation::new(
                    "Tm",
                    vec![
                        1.into(),
                        0.into(),
                        0.into(),
                        1.into(),
                        Object::Real((width - text_width) / 2.0),
                        Object::Real(17.67),
                    ],
                ),
                Operation::new("Tj", vec![Object::string_literal(text)]),
                Operation::new("ET", vec![]),
                Operation::new("Q", vec![]),
            ],
        }
        .encode()?;
        let footer_id = document.add_object(Stream::new(Dictionary::new(), footer));
        let mut contents = vec![Object::Reference(prefix)];
        contents.extend(original_contents.into_iter().map(Object::Reference));
        contents.push(Object::Reference(footer_id));
        let page = document.get_object_mut(*page_id)?.as_dict_mut()?;
        page.set("Resources", resources);
        page.set("Contents", Object::Array(contents));
    }
    let parent = output.parent().unwrap_or_else(|| Path::new("."));
    let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
    document.save_to(temporary.as_file_mut())?;
    temporary.as_file().sync_all()?;
    let checked = Document::load(temporary.path())?;
    if checked.get_pages().len() != pages.len() {
        return Err(RenderError::Invalid("PDF页码后处理页数变化".into()));
    }
    if image_stream_hashes(&checked) != images_before {
        return Err(RenderError::Invalid("PDF后处理改变了原编码图片流".into()));
    }
    temporary.persist(output).map_err(|error| error.error)?;
    Ok(PdfPostprocessReport {
        pages: pages.len(),
        normalized_skia_images,
        preserved_image_stream_sha256: images_before,
    })
}

fn resolved<'a>(document: &'a Document, object: &'a Object) -> Result<&'a Object> {
    let mut value = object;
    let mut visited = HashSet::new();
    while let Object::Reference(id) = value {
        if !visited.insert(*id) || visited.len() > 64 {
            return Err(RenderError::Invalid("PDF对象引用循环".into()));
        }
        value = document.get_object(*id)?;
    }
    Ok(value)
}

fn resolved_dictionary(document: &Document, object: &Object) -> Result<Dictionary> {
    Ok(resolved(document, object)?.as_dict()?.clone())
}

fn inherited(document: &Document, page_id: ObjectId, key: &[u8]) -> Result<Option<Object>> {
    let mut current = page_id;
    let mut visited = HashSet::new();
    loop {
        if !visited.insert(current) || visited.len() > 64 {
            return Err(RenderError::Invalid("PDF页树引用循环".into()));
        }
        let dictionary = document.get_object(current)?.as_dict()?;
        if let Ok(value) = dictionary.get(key) {
            return Ok(Some(resolved(document, value)?.clone()));
        }
        match dictionary.get(b"Parent") {
            Ok(parent) => current = parent.as_reference()?,
            Err(_) => return Ok(None),
        }
    }
}

fn number(object: &Object) -> Result<f32> {
    let value = match object {
        Object::Integer(value) => *value as f32,
        Object::Real(value) => *value,
        _ => return Err(RenderError::Invalid("PDF纸面参数不是数值".into())),
    };
    if !value.is_finite() {
        return Err(RenderError::Invalid("PDF纸面参数不是有限数值".into()));
    }
    Ok(value)
}

fn rectangle(object: &Object) -> Result<[f32; 4]> {
    let values = object.as_array()?;
    if values.len() != 4 {
        return Err(RenderError::Invalid("PDF页面矩形无效".into()));
    }
    Ok([
        number(&values[0])?,
        number(&values[1])?,
        number(&values[2])?,
        number(&values[3])?,
    ])
}

fn validate_page(document: &Document, page_id: ObjectId) -> Result<f32> {
    let media = inherited(document, page_id, b"MediaBox")?
        .ok_or_else(|| RenderError::Invalid("PDF缺少MediaBox".into()))?;
    let media = rectangle(&media)?;
    let target = [0.0, 0.0, 210.0 * 72.0 / 25.4, 297.0 * 72.0 / 25.4];
    if media
        .iter()
        .zip(target)
        .any(|(actual, expected)| (actual - expected).abs() > 1.0)
    {
        return Err(RenderError::Unsupported(
            "原型页码仅支持原点为0的A4纵向页面".into(),
        ));
    }
    if let Some(crop) = inherited(document, page_id, b"CropBox")? {
        if rectangle(&crop)?
            .iter()
            .zip(media)
            .any(|(actual, expected)| (actual - expected).abs() > 0.01)
        {
            return Err(RenderError::Unsupported("原型页码不处理裁切页面".into()));
        }
    }
    for (key, expected) in [(b"Rotate".as_slice(), 0.0), (b"UserUnit".as_slice(), 1.0)] {
        if let Some(value) = inherited(document, page_id, key)? {
            if (number(&value)? - expected).abs() > f32::EPSILON {
                return Err(RenderError::Unsupported(
                    "原型页码不处理旋转或缩放页面".into(),
                ));
            }
        }
    }
    Ok(media[2])
}

fn validated_content_ids(document: &Document, page_id: ObjectId) -> Result<Vec<ObjectId>> {
    let page = document.get_object(page_id)?.as_dict()?;
    let Ok(value) = page.get(b"Contents") else {
        return Ok(Vec::new());
    };
    let values = match value {
        Object::Reference(id) if matches!(document.get_object(*id)?, Object::Stream(_)) => {
            return Ok(vec![*id]);
        }
        Object::Reference(id) => document.get_object(*id)?.as_array()?,
        Object::Array(values) => values,
        _ => return Err(RenderError::Unsupported("PDF页面内容必须是流引用".into())),
    };
    values
        .iter()
        .map(|value| {
            let id = value.as_reference()?;
            document.get_object(id)?.as_stream()?;
            Ok(id)
        })
        .collect()
}
