use std::io::Cursor;

use image::codecs::{gif::GifDecoder, jpeg::JpegDecoder, png::PngDecoder, webp::WebPDecoder};
use image::{AnimationDecoder, DynamicImage, ImageDecoder, Limits};
use quick_xml::Reader;
use quick_xml::events::Event;
use resvg::usvg;
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::{RenderError, Result};

const MAX_ASSET_BYTES: usize = 512 * 1024 * 1024;
const MAX_SVG_BYTES: usize = 16 * 1024 * 1024;
const MAX_DIMENSION: u32 = 32_768;
const MAX_PIXELS: u64 = 64 * 1024 * 1024;
const MAX_DECODE_BYTES: u64 = 512 * 1024 * 1024;
const MAX_METADATA_BYTES: u64 = 32 * 1024 * 1024;
const MAX_ICC_BYTES: usize = 16 * 1024 * 1024;
const MAX_XML_DEPTH: usize = 128;
const MAX_XML_ELEMENTS: usize = 200_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CourseAssetKind {
    Png,
    Webp,
    Svg,
    Jpeg,
    Gif,
}

pub struct CourseAssetExpectation<'asset> {
    pub asset_id: &'asset str,
    pub file: &'asset str,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ValidatedCourseAsset {
    pub kind: CourseAssetKind,
    pub sha256: String,
    pub byte_length: u64,
    pub width: u32,
    pub height: u32,
    pub rgba_sha256: Option<String>,
    pub icc_profile_sha256: Option<String>,
    pub icc_profile_bytes: u64,
    pub requires_fonts: bool,
}

fn invalid(message: &str) -> RenderError {
    RenderError::Invalid(format!("课程素材：{message}"))
}

fn digest(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn dimensions(width: u32, height: u32) -> Result<()> {
    if width == 0
        || height == 0
        || width > MAX_DIMENSION
        || height > MAX_DIMENSION
        || u64::from(width) * u64::from(height) > MAX_PIXELS
    {
        return Err(invalid("图像尺寸超过安全解码限额"));
    }
    Ok(())
}

fn limits(allocation: u64) -> Limits {
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_DIMENSION);
    limits.max_image_height = Some(MAX_DIMENSION);
    limits.max_alloc = Some(allocation);
    limits
}

const fn crc_table() -> [u32; 256] {
    let mut table = [0; 256];
    let mut index = 0;
    while index < table.len() {
        let mut value = index as u32;
        let mut bit = 0;
        while bit < 8 {
            value = if value & 1 != 0 {
                0xedb8_8320 ^ (value >> 1)
            } else {
                value >> 1
            };
            bit += 1;
        }
        table[index] = value;
        index += 1;
    }
    table
}

fn crc32(bytes: &[u8]) -> u32 {
    const TABLE: [u32; 256] = crc_table();
    let mut state = u32::MAX;
    for byte in bytes {
        state = TABLE[((state ^ u32::from(*byte)) & 0xff) as usize] ^ (state >> 8);
    }
    !state
}

fn png_container(bytes: &[u8]) -> Result<bool> {
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err(invalid("PNG扩展名与实际容器不符"));
    }
    let mut position = 8usize;
    let mut first = true;
    let mut has_icc = false;
    while position < bytes.len() {
        let header = bytes
            .get(position..position.saturating_add(8))
            .ok_or_else(|| invalid("PNG数据块被截断"))?;
        let length = u32::from_be_bytes(header[..4].try_into().unwrap()) as usize;
        let content_start = position + 8;
        let content_end = content_start
            .checked_add(length)
            .ok_or_else(|| invalid("PNG数据块长度溢出"))?;
        let next = content_end
            .checked_add(4)
            .filter(|next| *next <= bytes.len())
            .ok_or_else(|| invalid("PNG数据块越界"))?;
        let chunk = &header[4..];
        let expected = u32::from_be_bytes(bytes[content_end..next].try_into().unwrap());
        if crc32(&bytes[position + 4..content_end]) != expected {
            return Err(invalid("PNG数据块CRC校验失败"));
        }
        if first {
            if chunk != b"IHDR" || length != 13 {
                return Err(invalid("PNG缺少有效首部"));
            }
            dimensions(
                u32::from_be_bytes(bytes[content_start..content_start + 4].try_into().unwrap()),
                u32::from_be_bytes(
                    bytes[content_start + 4..content_start + 8]
                        .try_into()
                        .unwrap(),
                ),
            )?;
            first = false;
        } else if chunk == b"IHDR" {
            return Err(invalid("PNG首部重复"));
        }
        if matches!(chunk, b"acTL" | b"fcTL" | b"fdAT") {
            return Err(invalid("题图须为静态图片，不能丢弃APNG动画帧"));
        }
        if chunk == b"iCCP" {
            if has_icc || length > MAX_ICC_BYTES {
                return Err(invalid("PNG颜色配置重复或超过安全限额"));
            }
            has_icc = true;
        }
        if chunk == b"IEND" {
            if length != 0 || next != bytes.len() {
                return Err(invalid("PNG结束数据块或尾部无效"));
            }
            return Ok(has_icc);
        }
        position = next;
    }
    Err(invalid("PNG缺少结束数据块"))
}

fn webp_container(bytes: &[u8]) -> Result<Option<&[u8]>> {
    if bytes.len() < 12 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WEBP" {
        return Err(invalid("WEBP扩展名与实际容器不符"));
    }
    let total = u64::from(u32::from_le_bytes(bytes[4..8].try_into().unwrap())) + 8;
    if total != bytes.len() as u64 {
        return Err(invalid("WEBP容器长度或尾部无效"));
    }
    let mut profile = None;
    let mut position = 12usize;
    while position < bytes.len() {
        let header = bytes
            .get(position..position.saturating_add(8))
            .ok_or_else(|| invalid("WEBP数据块被截断"))?;
        let length = u32::from_le_bytes(header[4..].try_into().unwrap()) as usize;
        let content_start = position + 8;
        let content_end = content_start
            .checked_add(length)
            .filter(|end| *end <= bytes.len())
            .ok_or_else(|| invalid("WEBP数据块越界"))?;
        let next = content_end
            .checked_add(length % 2)
            .filter(|next| *next <= bytes.len())
            .ok_or_else(|| invalid("WEBP填充字节被截断"))?;
        let chunk = &header[..4];
        if matches!(chunk, b"ANIM" | b"ANMF")
            || (chunk == b"VP8X" && bytes.get(content_start).is_some_and(|flags| flags & 2 != 0))
        {
            return Err(invalid("题图须为静态图片，不能丢弃WEBP动画帧"));
        }
        if chunk == b"ICCP" {
            if profile.is_some() || length > MAX_ICC_BYTES {
                return Err(invalid("WEBP颜色配置重复或超过安全限额"));
            }
            profile = Some(&bytes[content_start..content_end]);
        }
        position = next;
    }
    Ok(profile)
}

fn validate_raster_headers(
    decoder: &impl ImageDecoder,
    profile: Option<&[u8]>,
) -> Result<(u32, u32, Option<String>, u64)> {
    let (width, height) = decoder.dimensions();
    dimensions(width, height)?;
    if decoder.total_bytes() > MAX_DECODE_BYTES {
        return Err(invalid("栅格解码输出超过安全限额"));
    }
    if profile.is_some_and(|profile| profile.len() > MAX_ICC_BYTES) {
        return Err(invalid("颜色配置超过安全限额"));
    }
    Ok((
        width,
        height,
        profile.map(digest),
        profile.map_or(0, |profile| profile.len() as u64),
    ))
}

fn raster_report(
    decoder: impl ImageDecoder,
    profile: Option<&[u8]>,
    decode_pixels: bool,
    pixel_report: bool,
) -> Result<(u32, u32, Option<String>, Option<String>, u64)> {
    let (width, height, icc_sha256, icc_bytes) = validate_raster_headers(&decoder, profile)?;
    let rgba_sha256 = if decode_pixels {
        let decoded = DynamicImage::from_decoder(decoder)?;
        pixel_report.then(|| digest(decoded.into_rgba8().as_raw()))
    } else {
        None
    };
    Ok((width, height, rgba_sha256, icc_sha256, icc_bytes))
}

fn css_unescape(source: &str) -> Result<String> {
    let mut output = String::with_capacity(source.len());
    let mut characters = source.chars().peekable();
    while let Some(character) = characters.next() {
        if character != '\\' {
            output.push(character);
            continue;
        }
        let Some(next) = characters.peek().copied() else {
            return Err(invalid("SVG样式转义不完整"));
        };
        if next.is_ascii_hexdigit() {
            let mut codepoint = String::new();
            while codepoint.len() < 6 && characters.peek().is_some_and(char::is_ascii_hexdigit) {
                codepoint.push(characters.next().unwrap());
            }
            if characters.peek().is_some_and(char::is_ascii_whitespace) {
                if characters.next() == Some('\r') && characters.peek() == Some(&'\n') {
                    characters.next();
                }
            }
            let number = u32::from_str_radix(&codepoint, 16).unwrap();
            output.push(char::from_u32(number).unwrap_or('\u{fffd}'));
        } else if matches!(next, '\n' | '\r' | '\u{c}') {
            characters.next();
            if next == '\r' && characters.peek() == Some(&'\n') {
                characters.next();
            }
        } else {
            output.push(characters.next().unwrap());
        }
    }
    Ok(output)
}

fn css_without_comments(source: &str) -> Result<String> {
    let mut output = String::with_capacity(source.len());
    let mut characters = source.chars().peekable();
    let mut quote = None;
    while let Some(character) = characters.next() {
        if let Some(current) = quote {
            output.push(character);
            if character == current {
                quote = None;
            }
        } else if matches!(character, '\'' | '"') {
            quote = Some(character);
            output.push(character);
        } else if character == '/' && characters.peek() == Some(&'*') {
            characters.next();
            let mut closed = false;
            while let Some(comment) = characters.next() {
                if comment == '*' && characters.peek() == Some(&'/') {
                    characters.next();
                    closed = true;
                    break;
                }
            }
            if !closed {
                return Err(invalid("SVG样式注释不完整"));
            }
        } else {
            output.push(character);
        }
    }
    Ok(output)
}

fn local_fragment(value: &str) -> bool {
    let value = value.trim();
    value.starts_with('#')
        && !value
            .chars()
            .any(|character| character.is_control() || matches!(character, '<' | '>' | '"' | '\''))
}

fn safe_css(source: &str) -> Result<()> {
    let decoded = css_unescape(source)?;
    let normalized = css_without_comments(&decoded)?.to_ascii_lowercase();
    let compact = normalized
        .chars()
        .filter(|character| !character.is_ascii_whitespace())
        .collect::<String>();
    if [
        "@import",
        "@font-face",
        "@keyframes",
        "@-webkit-keyframes",
        "expression(",
        "javascript:",
        "vbscript:",
        "behavior:",
        "-moz-binding",
        "image-set(",
        "image(",
        "src(",
        "animation:",
        "animation-",
        "transition:",
        "transition-",
    ]
    .iter()
    .any(|pattern| compact.contains(pattern))
    {
        return Err(invalid("SVG样式含外部或动态内容"));
    }
    let mut remaining = normalized.as_str();
    while let Some(position) = remaining.find("url") {
        remaining = &remaining[position + 3..];
        let after = remaining.trim_start();
        let Some(argument) = after.strip_prefix('(') else {
            continue;
        };
        let end = argument
            .find(')')
            .ok_or_else(|| invalid("SVG URL语法无效"))?;
        let value = argument[..end].trim();
        let value = if value.starts_with('\'') || value.starts_with('"') {
            let quote = value.as_bytes()[0] as char;
            value
                .strip_prefix(quote)
                .and_then(|value| value.strip_suffix(quote))
                .ok_or_else(|| invalid("SVG URL引号无效"))?
        } else {
            value
        };
        if !local_fragment(value) {
            return Err(invalid("SVG URL只允许本地片段"));
        }
        remaining = &argument[end + 1..];
    }
    Ok(())
}

fn svg_dimensions(bytes: &[u8]) -> Result<(u32, u32, bool)> {
    if bytes.len() > MAX_SVG_BYTES {
        return Err(invalid("SVG超过16MiB安全限额"));
    }
    let source = std::str::from_utf8(bytes).map_err(|_| invalid("SVG须为UTF-8 XML"))?;
    let mut reader = Reader::from_str(source);
    let mut depth = 0usize;
    let mut elements = 0usize;
    let mut root_seen = false;
    let mut style_depth = None;
    let mut style = String::new();
    let mut requires_fonts = false;
    loop {
        let event = reader.read_event()?;
        let empty = matches!(&event, Event::Empty(_));
        match event {
            Event::Start(element) | Event::Empty(element) => {
                let local = element.local_name();
                let name = String::from_utf8_lossy(local.as_ref()).to_ascii_lowercase();
                if depth == 0 {
                    if root_seen || name != "svg" {
                        return Err(invalid("SVG须为单一svg根元素"));
                    }
                    root_seen = true;
                }
                if style_depth.is_some() {
                    return Err(invalid("SVG样式元素不能嵌套其他元素"));
                }
                if matches!(
                    name.as_str(),
                    "script"
                        | "foreignobject"
                        | "iframe"
                        | "object"
                        | "embed"
                        | "animate"
                        | "animatetransform"
                        | "animatemotion"
                        | "animatecolor"
                        | "set"
                        | "discard"
                        | "handler"
                        | "listener"
                        | "audio"
                        | "video"
                        | "img"
                        | "link"
                        | "meta"
                        | "base"
                        | "input"
                        | "source"
                        | "track"
                        | "frame"
                        | "frameset"
                        | "applet"
                        | "portal"
                        | "fencedframe"
                        | "form"
                        | "body"
                ) {
                    return Err(invalid("SVG含执行内容、嵌入网页或动画"));
                }
                requires_fonts |= matches!(name.as_str(), "text" | "tspan" | "textpath");
                for attribute in element.attributes() {
                    let attribute = attribute.map_err(|_| invalid("SVG属性无效或重复"))?;
                    let local = attribute.key.local_name();
                    let key = String::from_utf8_lossy(local.as_ref()).to_ascii_lowercase();
                    let value = attribute.decode_and_unescape_value(reader.decoder())?;
                    if key.starts_with("on")
                        || key == "base"
                        || (matches!(key.as_str(), "href" | "src") && !local_fragment(&value))
                    {
                        return Err(invalid("SVG属性含执行内容或外部引用"));
                    }
                    safe_css(&value)?;
                }
                elements += 1;
                if elements > MAX_XML_ELEMENTS || depth + 1 > MAX_XML_DEPTH {
                    return Err(invalid("SVG结构超过安全限额"));
                }
                if !empty {
                    depth += 1;
                    if name == "style" {
                        style_depth = Some(depth);
                        style.clear();
                    }
                }
            }
            Event::End(_) => {
                if style_depth == Some(depth) {
                    safe_css(&style)?;
                    style_depth = None;
                    style.clear();
                }
                depth = depth
                    .checked_sub(1)
                    .ok_or_else(|| invalid("SVG结束元素不匹配"))?;
            }
            Event::Text(text) => {
                let text = text.decode().map_err(|_| invalid("SVG文字编码无效"))?;
                if style_depth.is_some() {
                    style.push_str(&text);
                } else if depth == 0 && !text.trim().is_empty() {
                    return Err(invalid("SVG根元素外含非空文字"));
                }
            }
            Event::CData(text) => {
                let text = text.decode().map_err(|_| invalid("SVG文字编码无效"))?;
                if style_depth.is_some() {
                    style.push_str(&text);
                } else if depth == 0 {
                    return Err(invalid("SVG根元素外含CDATA"));
                }
            }
            Event::GeneralRef(reference) => {
                let character =
                    reference
                        .resolve_char_ref()?
                        .or_else(|| match reference.as_ref() {
                            b"amp" => Some('&'),
                            b"lt" => Some('<'),
                            b"gt" => Some('>'),
                            b"quot" => Some('"'),
                            b"apos" => Some('\''),
                            _ => None,
                        });
                let character = character.ok_or_else(|| invalid("SVG不允许自定义实体"))?;
                if style_depth.is_some() {
                    style.push(character);
                }
            }
            Event::DocType(_) | Event::PI(_) => {
                return Err(invalid("SVG不允许DTD或处理指令"));
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if !root_seen || depth != 0 {
        return Err(invalid("SVG结构不完整"));
    }
    let options = usvg::Options {
        resources_dir: None,
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _| None),
            resolve_string: Box::new(|_, _| None),
        },
        ..usvg::Options::default()
    };
    let tree = usvg::Tree::from_data(bytes, &options)
        .map_err(|error| RenderError::Invalid(format!("课程SVG解析失败：{error}")))?;
    let size = tree.size().to_int_size();
    dimensions(size.width(), size.height())?;
    Ok((size.width(), size.height(), requires_fonts))
}

pub fn validate_course_asset(
    bytes: &[u8],
    zip_path: &str,
    expected: &CourseAssetExpectation<'_>,
) -> Result<ValidatedCourseAsset> {
    validate_asset(bytes, zip_path, expected, false, true, true)
}

/// Import inspection still fully decodes the image; it does not need a pixel-report hash.
pub fn inspect_course_asset(bytes:&[u8],path:&str)->Result<ValidatedCourseAsset>{
    validate_asset(bytes,path,&CourseAssetExpectation{asset_id:"validated-package",file:path},false,true,false)
}

fn validate_asset(
    bytes: &[u8],
    zip_path: &str,
    expected: &CourseAssetExpectation<'_>,
    historical: bool,
    decode_pixels: bool,
    pixel_report: bool,
) -> Result<ValidatedCourseAsset> {
    if bytes.is_empty() || bytes.len() > MAX_ASSET_BYTES {
        return Err(invalid("素材为空或超过512MiB输入限额"));
    }
    if expected.asset_id.is_empty()
        || !expected
            .asset_id
            .bytes()
            .all(|character| character.is_ascii_alphanumeric() || b"_.-".contains(&character))
        || expected.file != zip_path
    {
        return Err(invalid("批准素材身份或清单路径不一致"));
    }
    let file = zip_path
        .strip_prefix("assets/")
        .ok_or_else(|| invalid("素材必须位于assets目录"))?;
    let (name, extension) = file
        .rsplit_once('.')
        .ok_or_else(|| invalid("素材文件名无效"))?;
    if name.len() != 64
        || !name
            .bytes()
            .all(|character| character.is_ascii_digit() || (b'a'..=b'f').contains(&character))
    {
        return Err(invalid("素材文件名必须为小写SHA256"));
    }
    let sha256 = digest(bytes);
    if sha256 != name {
        return Err(invalid("素材SHA256与文件名不符"));
    }
    let (kind, width, height, rgba_sha256, icc_profile_sha256, icc_profile_bytes, requires_fonts) =
        match extension {
            "png" => {
                let has_icc = png_container(bytes)?;
                let mut decoder =
                    PngDecoder::with_limits(Cursor::new(bytes), limits(MAX_METADATA_BYTES))?;
                if decoder.is_apng()? {
                    return Err(invalid("题图须为静态PNG"));
                }
                let profile = decoder.icc_profile()?;
                if has_icc && profile.is_none() {
                    return Err(invalid("PNG颜色配置无法无损读取"));
                }
                decoder.set_limits(limits(MAX_DECODE_BYTES))?;
                let (width, height, rgba, icc, icc_bytes) =
                    raster_report(decoder, profile.as_deref(), decode_pixels, pixel_report)?;
                (
                    CourseAssetKind::Png,
                    width,
                    height,
                    rgba,
                    icc,
                    icc_bytes,
                    false,
                )
            }
            "webp" => {
                let profile = webp_container(bytes)?;
                let mut decoder = WebPDecoder::new(Cursor::new(bytes))?;
                if decoder.has_animation() {
                    return Err(invalid("题图须为静态WEBP"));
                }
                decoder.set_limits(limits(MAX_DECODE_BYTES))?;
                let (width, height, rgba, icc, icc_bytes) =
                    raster_report(decoder, profile, decode_pixels, pixel_report)?;
                (
                    CourseAssetKind::Webp,
                    width,
                    height,
                    rgba,
                    icc,
                    icc_bytes,
                    false,
                )
            }
            "svg" => {
                let (width, height, requires_fonts) = svg_dimensions(bytes)?;
                (
                    CourseAssetKind::Svg,
                    width,
                    height,
                    None,
                    None,
                    0,
                    requires_fonts,
                )
            }
            "jpg" if historical => {
                let mut decoder = JpegDecoder::new(Cursor::new(bytes))?;
                decoder.set_limits(limits(MAX_DECODE_BYTES))?;
                let profile = decoder.icc_profile()?;
                let (width, height, rgba, icc, icc_bytes) =
                    raster_report(decoder, profile.as_deref(), decode_pixels, pixel_report)?;
                (CourseAssetKind::Jpeg,width,height,rgba,icc,icc_bytes,false)
            }
            "gif" if historical => {
                let mut decoder = GifDecoder::new(Cursor::new(bytes))?;
                let (width,height) = decoder.dimensions();
                dimensions(width,height)?;
                decoder.set_limits(limits(MAX_DECODE_BYTES))?;
                let profile = decoder.icc_profile()?;
                if profile.as_ref().is_some_and(|value|value.len()>MAX_ICC_BYTES) {
                    return Err(invalid("颜色配置超过安全限额"));
                }
                let mut frames = decoder.into_frames();
                let first = frames.next().transpose()?.ok_or_else(||invalid("GIF没有图像帧"))?;
                if frames.next().transpose()?.is_some() { return Err(invalid("题图须为静态GIF")); }
                let rgba_sha256 = (decode_pixels && pixel_report).then(|| digest(first.buffer().as_raw()));
                (CourseAssetKind::Gif,width,height,rgba_sha256,profile.as_deref().map(digest),profile.as_ref().map_or(0,|value|value.len() as u64),false)
            }
            _ => return Err(invalid("v2课程素材仅支持PNG、WEBP、SVG")),
        };
    Ok(ValidatedCourseAsset {
        kind,
        sha256,
        byte_length: bytes.len() as u64,
        width,
        height,
        rgba_sha256,
        icc_profile_sha256,
        icc_profile_bytes,
        requires_fonts,
    })
}

/// Historical workspaces permit static JPEG/GIF; the course v2 allowlist stays unchanged.
pub fn validate_workspace_asset(bytes: &[u8], path: &str) -> Result<ValidatedCourseAsset> {
    validate_asset(bytes, path, &CourseAssetExpectation { asset_id: "workspace", file: path }, true, true, true)
}

/// Fast header + container + hash validation for workspace asset HTTP serving without full RGBA decode.
pub fn validate_workspace_asset_serving(bytes: &[u8], path: &str) -> Result<()> {
    validate_asset(bytes, path, &CourseAssetExpectation { asset_id: "workspace", file: path }, true, false, false)?;
    Ok(())
}

/// Retain approved PNG/WEBP/SVG bytes; convert only legacy static JPEG/GIF.
pub fn prepare_course_asset(bytes:&[u8])->Result<(Vec<u8>,&'static str)>{
    let extension=match image::guess_format(bytes){Ok(image::ImageFormat::Png)=>"png",Ok(image::ImageFormat::WebP)=>"webp",Ok(image::ImageFormat::Jpeg)=>"jpg",Ok(image::ImageFormat::Gif)=>"gif",Ok(_)=>return Err(invalid("不支持的素材编码")),Err(_)=>"svg"};
    let checked=validate_workspace_asset(bytes,&format!("assets/{}.{}",digest(bytes),extension))?;
    if ["png","webp","svg"].contains(&extension){return Ok((bytes.to_vec(),extension));}
    use image::ImageEncoder;
    let mut decoder=image::ImageReader::new(Cursor::new(bytes)).with_guessed_format()?.into_decoder()?;let icc=decoder.icc_profile()?;let picture=DynamicImage::from_decoder(decoder)?.into_rgba8();let mut output=vec![];let mut encoder=image::codecs::png::PngEncoder::new(&mut output);if let Some(icc)=icc{encoder.set_icc_profile(icc).map_err(image::ImageError::Unsupported)?;}encoder.write_image(picture.as_raw(),picture.width(),picture.height(),image::ExtendedColorType::Rgba8)?;
    let converted=validate_workspace_asset(&output,&format!("assets/{}.png",digest(&output)))?;
    if (checked.width,checked.height,&checked.rgba_sha256,&checked.icc_profile_sha256)!=(converted.width,converted.height,&converted.rgba_sha256,&converted.icc_profile_sha256){return Err(invalid("静态图片无损转换未通过尺寸、RGBA或ICC校验"));}Ok((output,"png"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::ImageEncoder;

    #[test]
    fn import_inspection_decodes_without_pixel_report_and_rejects_corruption() {
        for (extension,bytes) in [("png",png(b"profile")),("webp",webp(b"profile"))]{
            let path=format!("assets/{}.{}",digest(&bytes),extension);
            let report=inspect_course_asset(&bytes,&path).unwrap();
            assert_eq!((report.width,report.height),(2,1));assert!(report.rgba_sha256.is_none());
            let truncated=&bytes[..bytes.len()/2];let bad=format!("assets/{}.{}",digest(truncated),extension);
            assert!(inspect_course_asset(truncated,&bad).is_err());
            assert!(inspect_course_asset(&bytes,&format!("assets/{}.{}","0".repeat(64),extension)).is_err());
        }
    }

    #[test]
    fn historical_static_jpeg_gif_decode_without_changing_course_v2_allowlist() {
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new(&mut jpeg)
            .encode(&[250, 10, 30, 50, 60, 70], 2, 1, image::ExtendedColorType::Rgb8).unwrap();
        let mut gif = Vec::new();
        {
            let mut encoder = image::codecs::gif::GifEncoder::new(&mut gif);
            encoder.encode_frame(image::Frame::new(image::RgbaImage::from_pixel(2,1,image::Rgba([50,60,70,255])))).unwrap();
        }
        for (extension, bytes, kind) in [("jpg", jpeg, CourseAssetKind::Jpeg), ("gif", gif, CourseAssetKind::Gif)] {
            let original = bytes.clone();
            let path = format!("assets/{}.{}", digest(&bytes), extension);
            let result = validate_workspace_asset(&bytes, &path).unwrap();
            assert_eq!((result.kind,result.width,result.height),(kind,2,1));
            assert!(result.rgba_sha256.is_some());
            let(packed,extension)=prepare_course_asset(&bytes).unwrap();assert_eq!(extension,"png");let converted=validate(&packed,"png").unwrap();assert_eq!((converted.width,converted.height,converted.rgba_sha256,converted.icc_profile_sha256),(result.width,result.height,result.rgba_sha256.clone(),result.icc_profile_sha256.clone()));
            assert_eq!(bytes,original);
            assert!(validate(&bytes,extension).is_err());
            assert!(validate_workspace_asset(&bytes,&format!("assets/{}.{}","0".repeat(64),extension)).is_err());
            assert!(validate_workspace_asset(&bytes[..bytes.len()/2],&format!("assets/{}.{}",digest(&bytes[..bytes.len()/2]),extension)).is_err());
        }
        let mut animation = Vec::new();
        {
            let mut encoder = image::codecs::gif::GifEncoder::new(&mut animation);
            for colour in [10,20] {
                encoder.encode_frame(image::Frame::new(image::RgbaImage::from_pixel(2,1,image::Rgba([colour,60,70,255])))).unwrap();
            }
        }
        assert!(validate_workspace_asset(&animation,&format!("assets/{}.gif",digest(&animation))).is_err());
    }

    fn validate(bytes: &[u8], extension: &str) -> Result<ValidatedCourseAsset> {
        let file = format!("assets/{}.{}", digest(bytes), extension);
        validate_course_asset(
            bytes,
            &file,
            &CourseAssetExpectation {
                asset_id: "approved-asset",
                file: &file,
            },
        )
    }

    fn png(profile: &[u8]) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut encoder = image::codecs::png::PngEncoder::new(&mut bytes);
        encoder.set_icc_profile(profile.to_vec()).unwrap();
        encoder
            .write_image(
                &[255, 0, 0, 0, 1, 2, 3, 255],
                2,
                1,
                image::ExtendedColorType::Rgba8,
            )
            .unwrap();
        bytes
    }

    fn webp(profile: &[u8]) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut encoder = image::codecs::webp::WebPEncoder::new_lossless(&mut bytes);
        encoder.set_icc_profile(profile.to_vec()).unwrap();
        encoder
            .write_image(
                &[255, 0, 0, 0, 1, 2, 3, 255],
                2,
                1,
                image::ExtendedColorType::Rgba8,
            )
            .unwrap();
        bytes
    }

    fn png_chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut chunk = Vec::new();
        chunk.extend_from_slice(&(data.len() as u32).to_be_bytes());
        chunk.extend_from_slice(kind);
        chunk.extend_from_slice(data);
        chunk.extend_from_slice(&crc32(&chunk[4..]).to_be_bytes());
        chunk
    }

    #[test]
    fn raster_decode_preserves_original_bytes_transparency_and_icc() {
        let profile = b"ICC bytes with metadata <svg><script>not executable</script></svg>";
        for (extension, bytes) in [("png", png(profile)), ("webp", webp(profile))] {
            let original = bytes.clone();
            let report = validate(&bytes, extension).unwrap();
            assert_eq!((report.width, report.height), (2, 1));
            assert_eq!(
                report.rgba_sha256,
                Some(digest(&[255, 0, 0, 0, 1, 2, 3, 255]))
            );
            assert_eq!(report.icc_profile_sha256, Some(digest(profile)));
            assert_eq!(report.icc_profile_bytes, profile.len() as u64);
            assert_eq!(bytes, original);
            assert!(!report.requires_fonts);
        }
    }

    #[test]
    fn manifest_hash_container_and_truncation_must_all_agree() {
        let png = png(&[]);
        let file = format!("assets/{}.png", digest(&png));
        let expected = CourseAssetExpectation {
            asset_id: "approved",
            file: &file,
        };
        assert!(
            validate_course_asset(&png, &format!("assets/{}.png", "a".repeat(64)), &expected)
                .is_err()
        );
        assert!(validate_course_asset(&png, "../escape.png", &expected).is_err());
        assert!(validate(&png, "webp").is_err());
        assert!(validate(&webp(&[]), "png").is_err());
        assert!(validate(&png, "jpg").is_err());
        assert!(validate(&png[..png.len() - 1], "png").is_err());
        let mut corrupted = png.clone();
        corrupted[20] ^= 1;
        assert!(validate(&corrupted, "png").is_err());
        let mut trailing = png;
        trailing.push(0);
        assert!(validate(&trailing, "png").is_err());
        let mut trailing = webp(&[]);
        trailing.push(0);
        assert!(validate(&trailing, "webp").is_err());
    }

    #[test]
    fn declared_animation_and_oversized_dimensions_are_rejected_before_pixel_allocation() {
        let original = png(&[]);
        let mut animated = original[..33].to_vec();
        animated.extend(png_chunk(b"acTL", &[0, 0, 0, 2, 0, 0, 0, 0]));
        animated.extend_from_slice(&original[33..]);
        assert!(validate(&animated, "png").is_err());
        let mut oversized = original.clone();
        oversized[16..20].copy_from_slice(&(MAX_DIMENSION + 1).to_be_bytes());
        let crc = crc32(&oversized[12..29]);
        oversized[29..33].copy_from_slice(&crc.to_be_bytes());
        assert!(validate(&oversized, "png").is_err());
        let mut animated = webp(&[]);
        animated.extend_from_slice(b"ANIM\x06\x00\x00\x00\x00\x00\x00\x00\x00\x00");
        let size = animated.len() as u32 - 8;
        animated[4..8].copy_from_slice(&size.to_le_bytes());
        assert!(validate(&animated, "webp").is_err());
    }

    #[test]
    fn svg_static_features_local_references_and_text_remain_accepted() {
        let source = br##"<?xml version="1.0"?><svg xmlns="http://www.w3.org/2000/svg" width="120" height="60"><defs><linearGradient id="g"><stop offset="0" stop-color="red"/><stop offset="1" stop-color="blue"/></linearGradient><path id="shape" d="M0 0h20v20z"/></defs><style>.shape { fill: url('#g'); stroke: black; }</style><use href="#shape" class="shape"/><text x="10" y="40">A &amp; B</text></svg>"##;
        let original = source.to_vec();
        let report = validate(source, "svg").unwrap();
        assert_eq!(report.kind, CourseAssetKind::Svg);
        assert_eq!((report.width, report.height), (120, 60));
        assert!(report.requires_fonts);
        assert_eq!(source.as_slice(), original);
        assert!(report.rgba_sha256.is_none());
        assert!(safe_css("fill: url( '#local' );stroke:black").is_ok());
        assert!(safe_css(r"fill:u\72l(\23 local)").is_ok());
    }

    #[test]
    fn svg_execution_external_references_entities_and_dynamic_css_are_rejected() {
        let cases = [
            "<script>alert(1)</script>",
            "<foreignObject><div>HTML</div></foreignObject>",
            "<animate attributeName='x' values='0;1'/>",
            "<path onload='alert(1)'/>",
            "<image href='file:///secret.png'/>",
            "<use xmlns:xlink='http://www.w3.org/1999/xlink' xlink:href='https://example.invalid/a.svg#id'/>",
            "<path style='fill:url(https://example.invalid/a)'/>",
            r"<path style='fill:u\72l(https://example.invalid/a)'/>",
            "<style>@im/**/port 'https://example.invalid/a.css';</style>",
            "<style><![CDATA[@import 'https://example.invalid/a.css';]]></style>",
            "<style>@font-face {font-family: remote;src: url('#font')}</style>",
            "<g xml:base='https://example.invalid/'><use href='#local'/></g>",
            "<path style='fill: url(&#104;ttps://example.invalid/a)'/>",
            "<style>.shape {mask-image: image-set('https://example.invalid/a.png' 1x)}</style>",
            "<style>.shape {animation : slide 1s}</style>",
            "<html:img xmlns:html='http://www.w3.org/1999/xhtml' srcset='https://example.invalid/a.png 1x'/>",
        ];
        for body in cases {
            let source = format!(
                "<svg xmlns='http://www.w3.org/2000/svg' width='10' height='10'>{body}</svg>"
            );
            assert!(validate(source.as_bytes(), "svg").is_err(), "{body}");
        }
        for source in [
            "<!DOCTYPE svg [<!ENTITY evil SYSTEM 'file:///secret'>]><svg>&evil;</svg>",
            "<?xml-stylesheet href='https://example.invalid/a.css'?><svg/>",
            "<svg><path></svg>",
            "<svg/><svg/>",
            "<svg width='1000000' height='1000000'/>",
        ] {
            assert!(validate(source.as_bytes(), "svg").is_err(), "{source}");
        }
    }

    #[test]
    fn workspace_asset_serving_validates_hash_headers_and_static_flags_without_full_decode() {
        let mut raw = png(&[]);
        let path = format!("assets/{}.png", digest(&raw));
        validate_workspace_asset_serving(&raw, &path).unwrap();

        let corrupt_hash = format!("assets/{}.png", "0".repeat(64));
        assert!(validate_workspace_asset_serving(&raw, &corrupt_hash).is_err());

        let last = raw.len() - 1;
        raw[last] ^= 0xff;
        assert!(validate_workspace_asset_serving(&raw, &path).is_err());

        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"/>"#;
        let svg_path = format!("assets/{}.svg", digest(svg));
        validate_workspace_asset_serving(svg, &svg_path).unwrap();

        let bad_svg = br#"<svg xmlns="http://www.w3.org/2000/svg" onload="alert(1)"/>"#;
        let bad_svg_path = format!("assets/{}.svg", digest(bad_svg));
        assert!(validate_workspace_asset_serving(bad_svg, &bad_svg_path).is_err());
    }
}
