use crate::{RenderError, Result};
use resvg::{tiny_skia, usvg};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, OnceLock},
};

/// Rebuild embedded drawings from geometric primitives before either the
/// classroom DOM or the print asset resolver sees them.
pub(crate) fn inline_drawing(node: &math_bank_core::export_tree::Node) -> Result<math_bank_core::export_tree::Node> {
    use math_bank_core::export_tree::{Node, Tree};
    fn clean(n: &Node) -> Result<Node> {
        if !matches!(n.tag.as_str(), "svg"|"g"|"path"|"line"|"polyline"|"polygon"|"circle"|"ellipse"|"rect"|"text"|"defs"|"marker"|"title"|"desc") {
            return Err(RenderError::Unsupported(format!("内联 SVG 元素 {}", n.tag)));
        }
        let mut out = Node::new(&n.tag);
        for (key, value) in &n.attrs {
            let key = key.to_ascii_lowercase();
            let value = value.as_deref().unwrap_or("");
            let lower = value.to_ascii_lowercase();
            if key.starts_with("on") || key.ends_with("href") || key == "style" || lower.contains("javascript:") || value.contains(['\\',';']) || lower.contains("/*") || lower.contains("url") {
                return Err(RenderError::Unsupported("内联 SVG 不允许活动内容或资源引用".into()));
            }
            let key = match key.as_str() {
                "viewbox" => "viewBox",
                "id"|"width"|"height"|"d"|"x"|"y"|"x1"|"y1"|"x2"|"y2"|"cx"|"cy"|"r"|"rx"|"ry"|"points"|
                "fill"|"stroke"|"stroke-width"|"stroke-dasharray"|"stroke-linecap"|"stroke-linejoin"|"transform"|
                "opacity"|"text-anchor"|"dominant-baseline"|"font-family"|"font-style"|"font-size"|"font-weight" => &key,
                _ => continue,
            };
            out.set_attr(key, value);
        }
        for child in &n.children {
            match child {
                Tree::Element(e) => out.children.push(clean(e)?.into()),
                Tree::Text(t) if matches!(n.tag.as_str(),"text"|"title"|"desc") => out.children.push(Tree::Text(t.clone())),
                _ => {}
            }
        }
        Ok(out)
    }
    let mut svg = clean(node)?;
    svg.set_attr("xmlns","http://www.w3.org/2000/svg");
    Ok(svg)
}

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
    let needs_font = math_bank_core::svg_safety::validate(text,true).map_err(RenderError::Unsupported)?;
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
    rasterize(&tree, 1, false)
}

pub(crate) fn svg_to_opaque_png(source: &[u8], fonts: &[Vec<u8>]) -> Result<Vec<u8>> {
    let tree = parsed_tree(source, fonts)?;
    rasterize(&tree, 1, true)
}

/// DOCX readers commonly use the PNG fallback. SVG viewport units must not
/// limit its print resolution; original SVG bytes and physical size are kept.
/// An integer scale preserves the intrinsic aspect ratio exactly. The existing
/// 4096-edge / 16-Mpixel input bound also bounds this derived canvas.
/// Print PNGs are composited onto opaque white RGB (no alpha/tRNS) so Word/WPS
/// PDF export never splits transparent black backgrounds into dark SMask halos.
pub fn svg_to_print_png(source: &[u8], fonts: &[Vec<u8>]) -> Result<Vec<u8>> {
    let tree = parsed_tree(source, fonts)?;
    let size = tree.size().to_int_size();
    let scale = 2048_u32.div_ceil(size.width().max(size.height())).max(1);
    rasterize(&tree, scale, true)
}

/// Tiny exact-dimension placeholder PNG tagged with the source SVG SHA-256 for PDF-only exports,
/// avoiding expensive high-resolution rasterization when `print_html_with_vectors` substitutes the
/// outlined SVG vector directly.
pub fn svg_pdf_placeholder_png(width: u32, height: u32, raw_svg_sha256: &[u8; 32]) -> Result<Vec<u8>> {
    if width == 0 || height == 0 || width > 4096 || height > 4096 || u64::from(width) * u64::from(height) > 16_777_216 {
        return Err(RenderError::Invalid("SVG占位尺寸超限".into()));
    }
    let row_bytes = (width as usize).div_ceil(8);
    let data = vec![0xffu8; row_bytes * (height as usize)];
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Grayscale);
        encoder.set_depth(png::BitDepth::One);
        encoder.set_compression(png::Compression::Fast);
        encoder.set_filter(png::Filter::NoFilter);
        encoder
            .add_text_chunk("svg-sha256".into(), hex::encode(raw_svg_sha256))
            .map_err(|e| RenderError::Invalid(e.to_string()))?;
        let mut writer = encoder
            .write_header()
            .map_err(|e| RenderError::Invalid(e.to_string()))?;
        writer
            .write_image_data(&data)
            .map_err(|e| RenderError::Invalid(e.to_string()))?;
    }
    Ok(out)
}

fn rasterize(tree: &usvg::Tree, scale: u32, opaque_white: bool) -> Result<Vec<u8>> {
    let size = tree.size().to_int_size();
    let width = size.width() * scale;
    let height = size.height() * scale;
    let mut pixmap = tiny_skia::Pixmap::new(width, height)
        .ok_or_else(|| RenderError::Invalid("SVG画布无法分配".into()))?;
    if opaque_white {
        pixmap.fill(tiny_skia::Color::WHITE);
    }
    resvg::render(
        tree,
        tiny_skia::Transform::from_scale(scale as f32, scale as f32),
        &mut pixmap.as_mut(),
    );
    if !opaque_white {
        return pixmap
            .encode_png()
            .map_err(|error| RenderError::Invalid(error.to_string()));
    }
    // Every pixel is already composited over opaque white (alpha == 255), so
    // copying RGB bytes directly emits an opaque 8-bit RGB PNG with no alpha/tRNS.
    let rgba = pixmap.data();
    let mut rgb = Vec::with_capacity((width as usize) * (height as usize) * 3);
    for px in rgba.chunks_exact(4) {
        rgb.push(px[0]);
        rgb.push(px[1]);
        rgb.push(px[2]);
    }
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|error| RenderError::Invalid(error.to_string()))?;
        writer
            .write_image_data(&rgb)
            .map_err(|error| RenderError::Invalid(error.to_string()))?;
    }
    Ok(out)
}

#[cfg(test)]
mod inline_tests {
    use math_bank_core::export_tree::{parse,Tree};
    #[test]
    fn geometry_and_labels_survive_without_resource_or_event_attributes() {
        for (inner,ok) in [(r#"<text x="4" y="8">A</text>"#,true),("<foreignObject/>",false),("<path href='external'/>",false),("<path fill='url(other)'/>",false),("<line onload='x'/>",false)] {
            let root=parse(&format!("<svg viewBox='0 0 30 20'>{inner}</svg>"));
            let result=super::inline_drawing(root.children.iter().find_map(Tree::element).unwrap());
            assert_eq!(result.is_ok(),ok);
            if let Ok(svg)=result {assert_eq!(svg.attr("viewBox"),Some("0 0 30 20"));assert_eq!(svg.text(),"A");}
        }
    }
}

#[test]
fn shared_svg_safety_matrix(){
    let flat=format!("<svg width='10' height='10'>{}</svg>","<path d='M0 0L1 1'/>".repeat(150));
    let deep=format!("<svg>{}{}</svg>","<g>".repeat(128),"</g>".repeat(128));
    for sample in [&deep[..],"<svg/><svg/>","<svg><script/></svg>","<svg href='https://x'/>",
        "<svg fill='url(https://x)'/>","<!DOCTYPE svg><svg/>","outside<svg/>","<svg/><![CDATA[x]]>"]{
        assert!(math_bank_core::svg_safety::validate(sample,false).is_err());
        assert!(crate::course_assets::svg_dimensions(sample.as_bytes()).is_err());
        assert!(parsed_tree(sample.as_bytes(),&[]).is_err());
    }
    assert!(crate::course_assets::svg_dimensions(flat.as_bytes()).is_ok());
    assert!(parsed_tree(flat.as_bytes(),&[]).is_ok());
    assert!(parsed_tree(b"<svg><text>x</text></svg>",&[]).is_err());
}
