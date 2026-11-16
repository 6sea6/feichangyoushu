use crate::{RenderError, Result};
use quick_xml::{Reader, events::Event};
use resvg::{tiny_skia, usvg};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, OnceLock},
};

fn cached_fontdb(fonts: &[Vec<u8>]) -> Arc<usvg::fontdb::Database> {
    static CACHE: OnceLock<Mutex<HashMap<[u8; 32], Arc<usvg::fontdb::Database>>>> = OnceLock::new();
    let mut hasher = Sha256::new();
    for font in fonts {
        hasher.update((font.len() as u64).to_le_bytes());
        hasher.update(font);
    }
    let key: [u8; 32] = hasher.finalize().into();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cache.lock()
        && let Some(found) = guard.get(&key)
    {
        return Arc::clone(found);
    }
    let mut db = usvg::fontdb::Database::new();
    for font in fonts {
        db.load_font_data(font.clone());
    }
    let db = Arc::new(db);
    if let Ok(mut guard) = cache.lock()
        && guard.len() < 16
    {
        guard.insert(key, Arc::clone(&db));
    }
    db
}

fn parsed_tree(source: &[u8], fonts: &[Vec<u8>]) -> Result<usvg::Tree> {
    if source.len() > 16 * 1024 * 1024 {
        return Err(RenderError::Invalid("SVG超过16MiB".into()));
    }
    let text =
        std::str::from_utf8(source).map_err(|error| RenderError::Invalid(error.to_string()))?;
    let mut reader = Reader::from_str(text);
    let mut needs_font = false;
    loop {
        match reader.read_event()? {
            Event::Start(element) | Event::Empty(element) => {
                let name = element.local_name();
                needs_font |= name.as_ref() == b"text";
                if matches!(
                    name.as_ref(),
                    b"script"
                        | b"style"
                        | b"image"
                        | b"foreignObject"
                        | b"animate"
                        | b"animateTransform"
                        | b"animateMotion"
                        | b"set"
                ) {
                    return Err(RenderError::Unsupported(
                        "SVG执行内容、外部样式、嵌入图片或动画".into(),
                    ));
                }
                for attribute in element.attributes() {
                    let attribute =
                        attribute.map_err(|error| RenderError::Invalid(error.to_string()))?;
                    let key = String::from_utf8_lossy(attribute.key.as_ref()).to_ascii_lowercase();
                    let value = attribute.decode_and_unescape_value(reader.decoder())?;
                    let local_url = value
                        .strip_prefix("url(#")
                        .and_then(|part| part.strip_suffix(')'))
                        .is_some_and(|fragment| !fragment.contains(['(', ')', '\'', '"']));
                    if key.starts_with("on")
                        || (key.ends_with("href") && !value.starts_with('#'))
                        || (value.to_ascii_lowercase().contains("url(") && !local_url)
                    {
                        return Err(RenderError::Unsupported("SVG引用只允许本地片段".into()));
                    }
                }
            }
            Event::DocType(_) | Event::PI(_) => {
                return Err(RenderError::Unsupported("SVG外部声明或处理指令".into()));
            }
            Event::Eof => break,
            _ => {}
        }
    }
    let mut options = usvg::Options::default();
    if !fonts.is_empty() && needs_font {
        options.fontdb = cached_fontdb(fonts);
    }
    if needs_font && options.fontdb.faces().next().is_none() {
        return Err(RenderError::Unsupported(
            "含文字SVG须显式提供可用字体，原型不静默丢弃文字".into(),
        ));
    }
    let tree = usvg::Tree::from_data(source, &options)
        .map_err(|error| RenderError::Invalid(error.to_string()))?;
    let size = tree.size().to_int_size();
    if size.width() > 4096
        || size.height() > 4096
        || u64::from(size.width()) * u64::from(size.height()) > 16_777_216
    {
        return Err(RenderError::Invalid("SVG渲染尺寸超限".into()));
    }
    Ok(tree)
}

/// Standalone, validated SVG with text converted to outlines. No scripts,
/// external resources or viewer-installed fonts enter the PDF print path.
pub fn svg_to_vector(source:&[u8],fonts:&[Vec<u8>])->Result<Vec<u8>>{
    Ok(parsed_tree(source,fonts)?.to_string(&usvg::WriteOptions::default()).into_bytes())
}

pub fn svg_to_png(source: &[u8], fonts: &[Vec<u8>]) -> Result<Vec<u8>> {
    let tree=parsed_tree(source,fonts)?;
    let size=tree.size().to_int_size();
    let mut pixmap = tiny_skia::Pixmap::new(size.width(), size.height())
        .ok_or_else(|| RenderError::Invalid("SVG画布无法分配".into()))?;
    resvg::render(
        &tree,
        tiny_skia::Transform::identity(),
        &mut pixmap.as_mut(),
    );
    pixmap
        .encode_png()
        .map_err(|error| RenderError::Invalid(error.to_string()))
}
