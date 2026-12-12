//! Unified question-asset normalization engine (full original resolution, zero downsampling).
//!
//! Routing rules:
//! 1. Vector SVG -> security-validated, with optional guarded SVGO app_safe_p4.
//! 2. Protected rasters (ICC profile, >8-bit source, already-lossy VP8 WebP, or
//!    opaque-check failing true transparency on B&W diagrams) -> safe preservation /
//!    lossless handling without degrading metadata or alpha.
//! 3. Color images & continuous-tone grayscale photographs -> full-resolution near-lossless
//!    WebP q=92 (when a lossy WebP encoder callback is provided, or preserved when already
//!    lossy VP8 WebP from frontend WebView2/packaging), with pure-Rust lossless VP8L WebP
//!    fallback when no lossy encoder is supplied.
//! 4. Black-and-white mathematical line art & shaded diagrams -> full-resolution adaptive
//!    shading-peak-locked 16-color (4-bit) indexed PNG via `png = 0.18.1`:
//!    - Estimates outer paper white (`bg_med`, `bg_p05`) and sweeps 8-connected outer paper.
//!    - Detects closed, spatially smooth interior shading fills darker than outer paper by
//!      at least 6 gray levels (area >= max(400 px, 0.15%)) and locks their exact centroids
//!      into the custom 16-entry `PLTE` palette while raising the white cutoff safely above
//!      the lightest locked shading peak (so faint 3D/geometric faces like Y=243 stay solid).
//!    - Falls back to original bytes if the output is not smaller (for already-allowed PNG/WebP).

use std::collections::VecDeque;
use std::io::Cursor;

use image::codecs::webp::WebPEncoder;
use image::{ColorType, DynamicImage, ImageDecoder, ImageEncoder, ImageReader, RgbImage, RgbaImage};
use quick_xml::{Reader, events::Event};
use resvg::usvg;
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::course_assets::{CourseAssetKind, svg_dimensions, validate_workspace_asset};
use crate::{RenderError, Result};

pub const DEFAULT_LINEART_COLORS: usize = 16;
pub const DEFAULT_PHOTO_WEBP_QUALITY: f32 = 92.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NormalizationRoute {
    SvgUntouched,
    SvgOptimizedP4,
    PreservedOriginal,
    AlreadyLossyWebp,
    MathLineartIndexed16Png,
    ColorPhotoWebpLossy,
    ColorPhotoWebpLossless,
    GrayPhotoWebpLossy,
    GrayPhotoWebpLossless,
    TransparentLosslessPng,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct NormalizedAsset {
    pub bytes: Vec<u8>,
    pub extension: &'static str,
    pub route: NormalizationRoute,
    pub width: u32,
    pub height: u32,
    pub original_bytes: usize,
    pub output_bytes: usize,
    pub locked_shading_peaks: Vec<u8>,
    pub white_cutoff: Option<u8>,
}

/// Optional callback for lossy WebP encoding (e.g., `q=92` via bundled/external libwebp).
/// Arguments: `(rgb_or_rgba_bytes, width, height, has_alpha, quality)`.
pub type LossyWebpEncoder<'a> = dyn Fn(&[u8], u32, u32, bool, f32) -> Result<Vec<u8>> + 'a;

/// Optional app_safe_p4 encoder. Rejected output and encoder errors retain the original.
pub type SvgOptimizer<'a> = dyn Fn(&[u8]) -> Result<Vec<u8>> + 'a;

#[derive(Default)]
struct SvgPanel {
    font_size: Option<String>,
    view_box: Option<[f64; 4]>,
    transformed_group: bool,
    uses: Vec<PanelUse>,
}

struct PanelUse {
    in_defs: bool,
    text: Option<String>,
    matrix: Option<[f64; 6]>,
}

fn svg_numbers<const N: usize>(value: &str) -> Option<[f64; N]> {
    let mut parts = value.split(|c: char| c == ',' || c.is_whitespace()).filter(|s| !s.is_empty());
    let mut numbers = [0.0; N];
    for number in &mut numbers {
        *number = parts.next()?.parse::<f64>().ok().filter(|v| v.is_finite())?;
    }
    parts.next().is_none().then_some(numbers)
}

fn glyph_matrix(transform: &str) -> Option<[f64; 6]> {
    let m = svg_numbers::<6>(transform.strip_prefix("matrix(")?.strip_suffix(')')?)?;
    (m[0] > 0.0 && m[1] == 0.0 && m[2] == 0.0 && m[3] < 0.0).then_some(m)
}

fn svg_panel(bytes: &[u8]) -> Option<SvgPanel> {
    let mut reader = Reader::from_str(std::str::from_utf8(bytes).ok()?);
    let mut panel = SvgPanel::default();
    let mut root = true;
    let mut defs = 0usize;
    loop {
        let event = reader.read_event().ok()?;
        let empty = matches!(event, Event::Empty(_));
        match event {
            Event::Start(element) | Event::Empty(element) => {
                let local = element.local_name();
                let name = local.as_ref();
                if root {
                    for attr in element.attributes() {
                        let attr = attr.ok()?;
                        match attr.key.as_ref() {
                            b"viewBox" => {
                                panel.view_box = svg_numbers(&attr.decode_and_unescape_value(reader.decoder()).ok()?);
                            }
                            b"data-body-font-size" => {
                                panel.font_size = Some(attr.decode_and_unescape_value(reader.decoder()).ok()?.into_owned());
                            }
                            _ => {}
                        }
                    }
                    root = false;
                    if panel.font_size.is_none() {
                        return Some(panel);
                    }
                } else if name == b"svg" {
                    // Renumbering reads every SVG element as a panel header.
                    return None;
                }
                if name == b"defs" {
                    if empty && defs == 0 {
                        // Renumbering expects a matching closing tag for a defs section.
                        return None;
                    }
                    defs += usize::from(!empty);
                }
                if name == b"g" && defs == 0 {
                    panel.transformed_group |= element.try_get_attribute("transform").ok()?.is_some();
                }
                if name == b"use" {
                    let get = |key| -> Option<String> {
                        Some(element.try_get_attribute(key).ok()??.decode_and_unescape_value(reader.decoder()).ok()?.into_owned())
                    };
                    panel.uses.push(PanelUse {
                        in_defs: defs > 0,
                        text: get("data-text"),
                        matrix: get("transform").as_deref().and_then(glyph_matrix),
                    });
                }
            }
            Event::End(element) if element.local_name().as_ref() == b"defs" => {
                defs = defs.checked_sub(1)?;
            }
            Event::DocType(_) | Event::PI(_) => return None,
            Event::Eof => return Some(panel),
            _ => {}
        }
    }
}

fn preserves_svg_panel(original: &[u8], candidate: &[u8]) -> Option<()> {
    let original = svg_panel(original)?;
    let Some(font_size) = original.font_size else {
        return Some(());
    };
    let candidate = svg_panel(candidate)?;
    let [x, y, width, height] = candidate.view_box?;
    let [old_x, old_y, old_width, old_height] = original.view_box?;
    if x != 0.0 || y != 0.0 || width <= 0.0 || height <= 0.0
        || x != old_x || y != old_y
        || (width - old_width).abs() > old_width * 0.001
        || (height - old_height).abs() > old_height * 0.001
        || candidate.font_size.as_ref() != Some(&font_size)
        || !font_size.parse::<f64>().is_ok_and(|size| size.is_finite() && size > 0.0)
        || candidate.transformed_group
        || original.uses.len() != candidate.uses.len()
    {
        return None;
    }
    original.uses.iter().zip(&candidate.uses).all(|(before, after)| {
        before.in_defs == after.in_defs && before.text == after.text
            && before.matrix.is_none_or(|mat| {
                after.matrix.is_some_and(|new| {
                    mat.iter().zip(new).all(|(a, b)| (a - b).abs() <= 0.02)
                })
            })
    }).then_some(())
}

fn optimized_svg(original: &[u8], optimize: &SvgOptimizer<'_>) -> Option<Vec<u8>> {
    let candidate = optimize(original).ok()?;
    if candidate.len() >= original.len() {
        return None;
    }
    preserves_svg_panel(original, &candidate)?;
    // The shared security validator rejects active content before native parsing.
    svg_dimensions(&candidate).ok()?;
    let options = usvg::Options {
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _| None),
            resolve_string: Box::new(|_, _| None),
        },
        ..usvg::Options::default()
    };
    // The shared validator reports integer dimensions. Compare fractional native sizes here.
    let old = usvg::Tree::from_data(original, &options).ok()?.size();
    let new = usvg::Tree::from_data(&candidate, &options).ok()?.size();
    let within_tolerance = |a: f32, b: f32| (a - b).abs() <= a * 0.001;
    (within_tolerance(old.width(), new.width()) && within_tolerance(old.height(), new.height()))
        .then_some(candidate)
}

fn invalid(message: impl Into<String>) -> RenderError {
    RenderError::Invalid(format!("素材规范化：{}", message.into()))
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// Detect whether a WEBP RIFF container already carries a lossy `VP8 ` bitstream.
pub fn is_lossy_webp(bytes: &[u8]) -> bool {
    if bytes.len() < 12 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WEBP" {
        return false;
    }
    let mut pos = 12usize;
    while pos + 8 <= bytes.len() {
        let chunk = &bytes[pos..pos + 4];
        let len = u32::from_le_bytes(bytes[pos + 4..pos + 8].try_into().unwrap()) as usize;
        if chunk == b"VP8 " {
            return true;
        }
        let Some(end) = pos.checked_add(8).and_then(|v| v.checked_add(len)) else {
            break;
        };
        let Some(next) = end.checked_add(len % 2) else {
            break;
        };
        if next > bytes.len() {
            break;
        }
        pos = next;
    }
    false
}

/// Recognize opaque indexed grayscale PNGs whose palette already fits in four bits.
fn is_already_indexed16_gray_png(bytes: &[u8]) -> bool {
    let Some(mut input) = bytes.strip_prefix(b"\x89PNG\r\n\x1a\n") else {
        return false;
    };
    let mut depth = None;
    let mut palette = false;
    while let Some(header) = input.get(..8) {
        let size = u32::from_be_bytes(header[..4].try_into().unwrap()) as usize;
        let kind = &header[4..];
        let Some(body) = input.get(8..).and_then(|rest| rest.get(..size)) else {
            return false;
        };
        let Some(next) = size.checked_add(12).and_then(|end| input.get(end..)) else {
            return false;
        };
        match kind {
            b"IHDR" if depth.is_none() && size == 13 && body[9] == 3 && matches!(body[8], 1 | 2 | 4) => {
                depth = Some(body[8]);
            }
            b"IHDR" | b"tRNS" => return false,
            b"PLTE" => {
                let Some(depth) = depth else { return false; };
                if palette || size == 0 || size % 3 != 0 || size / 3 > 1 << depth
                    || !body.chunks_exact(3).all(|rgb| rgb[0] == rgb[1] && rgb[1] == rgb[2])
                {
                    return false;
                }
                palette = true;
            }
            b"IEND" => return depth.is_some() && palette && size == 0 && next.is_empty(),
            _ => {}
        }
        input = next;
    }
    false
}

/// Normalize any supported question asset using pure Rust (4-bit indexed PNG for B&W math
/// diagrams, lossless VP8L fallback for color/photo unless already lossy WebP).
pub fn normalize_question_asset(bytes: &[u8], extension: &str) -> Result<NormalizedAsset> {
    normalize_question_asset_with_webp(bytes, extension, None)
}

/// Normalize any supported question asset with an optional lossy WebP `q=92` encoder callback.
pub fn normalize_question_asset_with_webp(
    bytes: &[u8],
    extension: &str,
    lossy_webp: Option<&LossyWebpEncoder<'_>>,
) -> Result<NormalizedAsset> {
    normalize_question_asset_with_encoders(bytes, extension, lossy_webp, None)
}

/// Normalize question assets with optional WebP and SVG encoders.
pub fn normalize_question_asset_with_encoders(
    bytes: &[u8],
    extension: &str,
    lossy_webp: Option<&LossyWebpEncoder<'_>>,
    svg_optimizer: Option<&SvgOptimizer<'_>>,
) -> Result<NormalizedAsset> {
    let ext_lower = extension.to_ascii_lowercase();
    let canonical_in_ext: &'static str = match ext_lower.as_str() {
        "png" => "png",
        "webp" => "webp",
        "svg" => "svg",
        "jpg" | "jpeg" => "jpg",
        "gif" => "gif",
        _ => return Err(invalid("仅支持 PNG/WEBP/SVG/JPG/GIF 题图")),
    };
    let in_path = format!("assets/{}.{}", sha256_hex(bytes), canonical_in_ext);
    let checked = validate_workspace_asset(bytes, &in_path)?;

    if checked.kind == CourseAssetKind::Svg {
        let (output, route) = match svg_optimizer.and_then(|optimizer| optimized_svg(bytes, optimizer)) {
            Some(candidate) => (candidate, NormalizationRoute::SvgOptimizedP4),
            None => (bytes.to_vec(), NormalizationRoute::SvgUntouched),
        };
        return Ok(NormalizedAsset {
            output_bytes: output.len(),
            bytes: output,
            extension: "svg",
            route,
            width: checked.width,
            height: checked.height,
            original_bytes: bytes.len(),
            locked_shading_peaks: vec![],
            white_cutoff: None,
        });
    }

    let allowed_as_is = matches!(checked.kind, CourseAssetKind::Png | CourseAssetKind::Webp);

    // Never re-encode an already-lossy VP8 WebP (prevents generation loss).
    if checked.kind == CourseAssetKind::Webp && is_lossy_webp(bytes) {
        return Ok(NormalizedAsset {
            bytes: bytes.to_vec(),
            extension: "webp",
            route: NormalizationRoute::AlreadyLossyWebp,
            width: checked.width,
            height: checked.height,
            original_bytes: bytes.len(),
            output_bytes: bytes.len(),
            locked_shading_peaks: vec![],
            white_cutoff: None,
        });
    }

    // Preserve already-quantized grayscale palettes and color-managed images.
    if (checked.kind == CourseAssetKind::Png && is_already_indexed16_gray_png(bytes))
        || (checked.icc_profile_bytes > 0 && allowed_as_is)
    {
        return Ok(NormalizedAsset {
            bytes: bytes.to_vec(),
            extension: canonical_in_ext,
            route: NormalizationRoute::PreservedOriginal,
            width: checked.width,
            height: checked.height,
            original_bytes: bytes.len(),
            output_bytes: bytes.len(),
            locked_shading_peaks: vec![],
            white_cutoff: None,
        });
    }

    let decoder = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| invalid(e.to_string()))?
        .into_decoder()
        .map_err(RenderError::Image)?;
    let orig_color_type = decoder.color_type();
    let is_high_bit_depth = matches!(
        orig_color_type,
        ColorType::L16 | ColorType::La16 | ColorType::Rgb16 | ColorType::Rgba16
    );
    if is_high_bit_depth && allowed_as_is {
        return Ok(NormalizedAsset {
            bytes: bytes.to_vec(),
            extension: canonical_in_ext,
            route: NormalizationRoute::PreservedOriginal,
            width: checked.width,
            height: checked.height,
            original_bytes: bytes.len(),
            output_bytes: bytes.len(),
            locked_shading_peaks: vec![],
            white_cutoff: None,
        });
    }

    let decoded = DynamicImage::from_decoder(decoder)?;
    let (width, height) = (decoded.width(), decoded.height());

    // Check actual pixel transparency (35/985 workspace PNGs are RGBA with all alpha==255).
    let has_real_alpha = match &decoded {
        DynamicImage::ImageRgba8(img) => img.pixels().any(|p| p[3] < 255),
        DynamicImage::ImageLumaA8(img) => img.pixels().any(|p| p[1] < 255),
        DynamicImage::ImageRgba16(img) => img.pixels().any(|p| p[3] < 65535),
        DynamicImage::ImageLumaA16(img) => img.pixels().any(|p| p[1] < 65535),
        _ => false,
    };

    if has_real_alpha {
        // Keep alpha intact. For color/photo with alpha, try lossy WebP if encoder available,
        // else keep lossless PNG (or original if smaller and already PNG/WebP).
        let rgba: RgbaImage = decoded.into_rgba8();
        let (candidate, out_ext, route) = if let Some(enc) = lossy_webp {
            if is_color_rgba(&rgba) {
                let webp_bytes = enc(rgba.as_raw(), width, height, true, DEFAULT_PHOTO_WEBP_QUALITY)?;
                (webp_bytes, "webp", NormalizationRoute::ColorPhotoWebpLossy)
            } else {
                let png_bytes = encode_rgba_png(&rgba)?;
                (png_bytes, "png", NormalizationRoute::TransparentLosslessPng)
            }
        } else {
            let png_bytes = encode_rgba_png(&rgba)?;
            (png_bytes, "png", NormalizationRoute::TransparentLosslessPng)
        };
        return finalize_candidate(
            bytes,
            canonical_in_ext,
            allowed_as_is,
            candidate,
            out_ext,
            route,
            width,
            height,
            vec![],
            None,
        );
    }

    let rgb: RgbImage = decoded.into_rgb8();
    let y = rgb_to_luma(&rgb);
    let kind = classify_opaque_raster(&rgb, &y, width, height);

    match kind {
        RasterCategory::Color | RasterCategory::GrayPhoto => {
            let (candidate, out_ext, route) = if let Some(enc) = lossy_webp {
                let webp_bytes = enc(rgb.as_raw(), width, height, false, DEFAULT_PHOTO_WEBP_QUALITY)?;
                let route = if kind == RasterCategory::Color {
                    NormalizationRoute::ColorPhotoWebpLossy
                } else {
                    NormalizationRoute::GrayPhotoWebpLossy
                };
                (webp_bytes, "webp", route)
            } else {
                let webp_bytes = encode_vp8l_rgb(&rgb)?;
                let route = if kind == RasterCategory::Color {
                    NormalizationRoute::ColorPhotoWebpLossless
                } else {
                    NormalizationRoute::GrayPhotoWebpLossless
                };
                (webp_bytes, "webp", route)
            };
            finalize_candidate(
                bytes,
                canonical_in_ext,
                allowed_as_is,
                candidate,
                out_ext,
                route,
                width,
                height,
                vec![],
                None,
            )
        }
        RasterCategory::MathLineart => {
            let encoded = encode_smart_lineart_indexed16_png(&y, width, height)?;
            finalize_candidate(
                bytes,
                canonical_in_ext,
                allowed_as_is,
                encoded.png_bytes,
                "png",
                NormalizationRoute::MathLineartIndexed16Png,
                width,
                height,
                encoded.locked_peaks,
                Some(encoded.white_cutoff),
            )
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn finalize_candidate(
    orig_bytes: &[u8],
    orig_ext: &'static str,
    allowed_as_is: bool,
    candidate: Vec<u8>,
    cand_ext: &'static str,
    route: NormalizationRoute,
    width: u32,
    height: u32,
    locked_shading_peaks: Vec<u8>,
    white_cutoff: Option<u8>,
) -> Result<NormalizedAsset> {
    if allowed_as_is && candidate.len() >= orig_bytes.len() {
        return Ok(NormalizedAsset {
            bytes: orig_bytes.to_vec(),
            extension: orig_ext,
            route: NormalizationRoute::PreservedOriginal,
            width,
            height,
            original_bytes: orig_bytes.len(),
            output_bytes: orig_bytes.len(),
            locked_shading_peaks: vec![],
            white_cutoff: None,
        });
    }
    let out_path = format!("assets/{}.{}", sha256_hex(&candidate), cand_ext);
    let verified = validate_workspace_asset(&candidate, &out_path)?;
    if verified.width != width || verified.height != height {
        return Err(invalid("规范化输出图像尺寸与原图不符"));
    }
    let output_bytes = candidate.len();
    Ok(NormalizedAsset {
        bytes: candidate,
        extension: cand_ext,
        route,
        width,
        height,
        original_bytes: orig_bytes.len(),
        output_bytes,
        locked_shading_peaks,
        white_cutoff,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RasterCategory {
    Color,
    GrayPhoto,
    MathLineart,
}

fn rgb_to_luma(rgb: &RgbImage) -> Vec<u8> {
    let raw = rgb.as_raw();
    let mut y = Vec::with_capacity(raw.len() / 3);
    for px in raw.chunks_exact(3) {
        // BT.601 integer approximation matching Pillow convert("L")
        let l = (299u32 * u32::from(px[0]) + 587u32 * u32::from(px[1]) + 114u32 * u32::from(px[2]) + 500) / 1000;
        y.push(l.min(255) as u8);
    }
    y
}

fn is_color_rgba(rgba: &RgbaImage) -> bool {
    let n_pix = (rgba.width() as usize) * (rgba.height() as usize);
    let mut color_px = 0usize;
    for px in rgba.as_raw().chunks_exact(4) {
        if px[3] == 0 {
            continue;
        }
        let mx = px[0].max(px[1]).max(px[2]);
        let mn = px[0].min(px[1]).min(px[2]);
        if mx - mn > 20 {
            color_px += 1;
        }
    }
    color_px >= 120 || color_px.saturating_mul(10_000) > n_pix
}

fn classify_opaque_raster(rgb: &RgbImage, y: &[u8], width: u32, height: u32) -> RasterCategory {
    let w = width as usize;
    let h = height as usize;
    let n_pix = w * h;

    // 1. Color check: max(RGB) - min(RGB) > 20
    let mut color_px = 0usize;
    for px in rgb.as_raw().chunks_exact(3) {
        let mx = px[0].max(px[1]).max(px[2]);
        let mn = px[0].min(px[1]).min(px[2]);
        if mx - mn > 20 {
            color_px += 1;
        }
    }
    if color_px >= 120 || color_px.saturating_mul(10_000) > n_pix {
        return RasterCategory::Color;
    }

    // 2. Continuous-tone grayscale photo check (separable 3x3 min/max range)
    let rng3 = box_range(y, w, h, 1);
    let mut mid_smooth = 0usize;
    let mut white_cnt = 0usize;
    let mut bins32 = [0usize; 32];
    for (&v, &r) in y.iter().zip(rng3.iter()) {
        if v >= 245 {
            white_cnt += 1;
        }
        if (25..=235).contains(&v) && r <= 18 {
            mid_smooth += 1;
        }
        bins32[(v >> 3) as usize] += 1;
    }
    let threshold = (n_pix * 3) / 1000;
    let occ_bins_03 = bins32[3..30].iter().filter(|&&c| c >= threshold).count();
    let mid_smooth_pct = (mid_smooth as f64) * 100.0 / (n_pix.max(1) as f64);
    let white_pct = (white_cnt as f64) * 100.0 / (n_pix.max(1) as f64);

    if (mid_smooth_pct >= 20.0 && occ_bins_03 >= 8) || (white_pct < 50.0 && occ_bins_03 >= 8) {
        return RasterCategory::GrayPhoto;
    }

    RasterCategory::MathLineart
}

/// Fast separable (2*radius+1)x(2*radius+1) max - min range with edge clamping.
fn box_range(y: &[u8], w: usize, h: usize, radius: usize) -> Vec<u8> {
    let n = w * h;
    let mut h_min = vec![0u8; n];
    let mut h_max = vec![0u8; n];
    for row in 0..h {
        let base = row * w;
        for col in 0..w {
            let c0 = col.saturating_sub(radius);
            let c1 = (col + radius).min(w - 1);
            let mut mn = 255u8;
            let mut mx = 0u8;
            for c in c0..=c1 {
                let v = y[base + c];
                if v < mn {
                    mn = v;
                }
                if v > mx {
                    mx = v;
                }
            }
            h_min[base + col] = mn;
            h_max[base + col] = mx;
        }
    }
    let mut range = vec![0u8; n];
    for row in 0..h {
        let r0 = row.saturating_sub(radius);
        let r1 = (row + radius).min(h - 1);
        let base = row * w;
        for col in 0..w {
            let mut mn = 255u8;
            let mut mx = 0u8;
            for r in r0..=r1 {
                let idx = r * w + col;
                let a = h_min[idx];
                let b = h_max[idx];
                if a < mn {
                    mn = a;
                }
                if b > mx {
                    mx = b;
                }
            }
            range[base + col] = mx - mn;
        }
    }
    range
}

fn erode_3x3(mask: &[bool], w: usize, h: usize) -> Vec<bool> {
    let mut out = vec![false; w * h];
    for row in 0..h {
        let r0 = row.saturating_sub(1);
        let r1 = (row + 1).min(h - 1);
        let base = row * w;
        for col in 0..w {
            if !mask[base + col] {
                continue;
            }
            let c0 = col.saturating_sub(1);
            let c1 = (col + 1).min(w - 1);
            let mut all_true = true;
            'outer: for r in r0..=r1 {
                let rb = r * w;
                for c in c0..=c1 {
                    if !mask[rb + c] {
                        all_true = false;
                        break 'outer;
                    }
                }
            }
            out[base + col] = all_true;
        }
    }
    out
}

fn dilate_3x3_masked(seed: &[bool], allowed: &[bool], w: usize, h: usize) -> Vec<bool> {
    let mut out = vec![false; w * h];
    for row in 0..h {
        let r0 = row.saturating_sub(1);
        let r1 = (row + 1).min(h - 1);
        let base = row * w;
        for col in 0..w {
            if !allowed[base + col] {
                continue;
            }
            let c0 = col.saturating_sub(1);
            let c1 = (col + 1).min(w - 1);
            let mut any_true = false;
            'outer: for r in r0..=r1 {
                let rb = r * w;
                for c in c0..=c1 {
                    if seed[rb + c] {
                        any_true = true;
                        break 'outer;
                    }
                }
            }
            out[base + col] = any_true;
        }
    }
    out
}

fn outer_paper_background(y: &[u8], w: usize, h: usize) -> (Vec<bool>, u8, u8) {
    // 4px frame bright pixels (>= 230)
    let mut bright_border = Vec::with_capacity((w + h) * 8);
    let frame = 4usize;
    for row in 0..h {
        let on_tb = row < frame || row + frame >= h;
        let base = row * w;
        if on_tb {
            for col in 0..w {
                let v = y[base + col];
                if v >= 230 {
                    bright_border.push(v);
                }
            }
        } else {
            for col in 0..frame.min(w) {
                let v = y[base + col];
                if v >= 230 {
                    bright_border.push(v);
                }
            }
            let right_start = w.saturating_sub(frame).max(frame.min(w));
            for col in right_start..w {
                let v = y[base + col];
                if v >= 230 {
                    bright_border.push(v);
                }
            }
        }
    }

    let (bg_med, bg_p05) = if bright_border.len() >= 20 {
        bright_border.sort_unstable();
        let med = bright_border[bright_border.len() / 2];
        let p05 = bright_border[(bright_border.len() - 1) * 5 / 100];
        (med, p05)
    } else {
        (255u8, 255u8)
    };

    let flood_lo = if bg_med >= 255 && bg_p05 >= 254 {
        250u8
    } else {
        bg_p05.saturating_sub(4).clamp(240, 248)
    };

    let mut vis = vec![false; w * h];
    let mut q = VecDeque::new();
    let push = |idx: usize, vis: &mut [bool], q: &mut VecDeque<usize>| {
        if !vis[idx] && y[idx] >= flood_lo {
            vis[idx] = true;
            q.push_back(idx);
        }
    };
    for col in 0..w {
        push(col, &mut vis, &mut q);
        if h > 1 {
            push((h - 1) * w + col, &mut vis, &mut q);
        }
    }
    for row in 1..h.saturating_sub(1) {
        push(row * w, &mut vis, &mut q);
        if w > 1 {
            push(row * w + (w - 1), &mut vis, &mut q);
        }
    }
    while let Some(idx) = q.pop_front() {
        let r = idx / w;
        let c = idx % w;
        let r0 = r.saturating_sub(1);
        let r1 = (r + 1).min(h - 1);
        let c0 = c.saturating_sub(1);
        let c1 = (c + 1).min(w - 1);
        for nr in r0..=r1 {
            let nb = nr * w;
            for nc in c0..=c1 {
                let nidx = nb + nc;
                if !vis[nidx] && y[nidx] >= flood_lo {
                    vis[nidx] = true;
                    q.push_back(nidx);
                }
            }
        }
    }
    (vis, bg_med, bg_p05)
}

struct EncodedLineart {
    png_bytes: Vec<u8>,
    locked_peaks: Vec<u8>,
    white_cutoff: u8,
}

fn encode_smart_lineart_indexed16_png(y: &[u8], width: u32, height: u32) -> Result<EncodedLineart> {
    let w = width as usize;
    let h = height as usize;
    let n_pix = w * h;
    let rng5 = box_range(y, w, h, 2);
    let (outer_bg, bg_med, bg_p05) = outer_paper_background(y, w, h);

    // 1. Interior smooth shading candidates (not outer paper, 5x5 range <= 10, darker than paper by >= 6)
    let max_shade_y = bg_med.saturating_sub(6).min(249);
    let mut smooth_int = vec![false; n_pix];
    for i in 0..n_pix {
        if !outer_bg[i] && rng5[i] <= 10 && y[i] >= 30 && y[i] <= max_shade_y {
            smooth_int[i] = true;
        }
    }

    // 2. Filter to coherent components via 3x3 erosion + 8-connected BFS (rejects 1px text halos)
    let smooth_core = erode_3x3(&smooth_int, w, h);
    let min_comp_area = 400usize.max(n_pix * 15 / 10_000);
    let mut comp_vis = vec![false; n_pix];
    let mut valid_core = vec![false; n_pix];
    let mut comp_buf = Vec::new();
    let mut q = VecDeque::new();
    for start in 0..n_pix {
        if !smooth_core[start] || comp_vis[start] {
            continue;
        }
        comp_buf.clear();
        comp_vis[start] = true;
        q.push_back(start);
        while let Some(idx) = q.pop_front() {
            comp_buf.push(idx);
            let r = idx / w;
            let c = idx % w;
            let r0 = r.saturating_sub(1);
            let r1 = (r + 1).min(h - 1);
            let c0 = c.saturating_sub(1);
            let c1 = (c + 1).min(w - 1);
            for nr in r0..=r1 {
                let nb = nr * w;
                for nc in c0..=c1 {
                    let nidx = nb + nc;
                    if smooth_core[nidx] && !comp_vis[nidx] {
                        comp_vis[nidx] = true;
                        q.push_back(nidx);
                    }
                }
            }
        }
        if comp_buf.len() >= min_comp_area {
            for &idx in &comp_buf {
                valid_core[idx] = true;
            }
        }
    }
    let valid_shade_mask = dilate_3x3_masked(&valid_core, &smooth_int, w, h);

    // 3. Extract up to 4 locked shading histogram peaks
    let mut hist = [0u64; 256];
    for i in 0..n_pix {
        if valid_shade_mask[i] {
            hist[y[i] as usize] += 1;
        }
    }
    let min_peak_area = 600u64.max((n_pix as u64) * 2 / 1000);
    let mut work_hist = hist;
    let mut peak_vals: Vec<u8> = Vec::new();
    for _ in 0..4 {
        let mut best_v = 0usize;
        let mut best_sum = 0u64;
        for v in 32..=(max_shade_y as usize) {
            let lo = v.saturating_sub(3);
            let hi = (v + 3).min(255);
            let s: u64 = work_hist[lo..=hi].iter().sum();
            if s > best_sum {
                best_sum = s;
                best_v = v;
            }
        }
        if best_sum < min_peak_area {
            break;
        }
        let lo = best_v.saturating_sub(3);
        let hi = (best_v + 3).min(255);
        let mut num = 0u64;
        let mut den = 0u64;
        for v in lo..=hi {
            num += (v as u64) * work_hist[v];
            den += work_hist[v];
        }
        let centroid = ((num + den / 2) / den).min(255) as usize;
        peak_vals.push(centroid as u8);
        let sup_lo = centroid.saturating_sub(8);
        let sup_hi = (centroid + 8).min(255);
        for slot in &mut work_hist[sup_lo..=sup_hi] {
            *slot = 0;
        }
    }
    peak_vals.sort_unstable();
    peak_vals.dedup();

    // 4. Adaptive white cutoff
    let base_w = if bg_med >= 255 && bg_p05 >= 254 {
        248u8
    } else {
        bg_p05.saturating_sub(5).clamp(242, 246)
    };
    let w_clean = if let Some(&lightest_peak) = peak_vals.last() {
        let mid = ((u16::from(lightest_peak) + u16::from(bg_med) + 1) / 2) as u8;
        base_w
            .max(mid.min(bg_med.saturating_sub(2)))
            .max(lightest_peak.saturating_add(4).min(253))
    } else {
        base_w
    };

    // 5. Build custom 16-entry grayscale palette
    let palette_vals = build_custom_gray_palette(&peak_vals, w_clean, DEFAULT_LINEART_COLORS);
    let last_idx = (palette_vals.len() - 1) as u8;

    // 6. Build 256-entry LUT and map pixels
    let mut lut = [0u8; 256];
    for g in 0..=255u8 {
        lut[g as usize] = if g <= 16 {
            0
        } else if g >= w_clean {
            last_idx
        } else {
            let mut best_i = 0usize;
            let mut best_d = 255u8;
            for (i, &pv) in palette_vals.iter().enumerate() {
                let d = g.abs_diff(pv);
                if d < best_d {
                    best_d = d;
                    best_i = i;
                }
            }
            best_i as u8
        };
    }

    let mut idx_map = vec![0u8; n_pix];
    for i in 0..n_pix {
        idx_map[i] = if outer_bg[i] { last_idx } else { lut[y[i] as usize] };
    }
    // Snap smooth interior pixels within +/-4 of each locked shading peak directly to the peak
    for &pv in &peak_vals {
        if let Some(pidx) = palette_vals.iter().position(|&v| v == pv) {
            let pidx = pidx as u8;
            for i in 0..n_pix {
                if valid_shade_mask[i] && y[i].abs_diff(pv) <= 4 {
                    idx_map[i] = pidx;
                }
            }
        }
    }

    let png_bytes = encode_indexed4_png(&idx_map, &palette_vals, width, height)?;
    Ok(EncodedLineart {
        png_bytes,
        locked_peaks: peak_vals,
        white_cutoff: w_clean,
    })
}

fn build_custom_gray_palette(peak_vals: &[u8], w_clean: u8, n_colors: usize) -> Vec<u8> {
    let mut fixed = vec![0u8, 255u8];
    fixed.extend_from_slice(peak_vals);
    fixed.sort_unstable();
    fixed.dedup();

    let mut palette = fixed.clone();
    let remaining = n_colors.saturating_sub(fixed.len());
    if remaining > 0 {
        let mut anchors = vec![0u8, w_clean];
        anchors.extend_from_slice(peak_vals);
        anchors.sort_unstable();
        anchors.dedup();
        if anchors.len() >= 2 {
            let gaps: Vec<(usize, u8, u8)> = anchors
                .windows(2)
                .map(|pair| ((pair[1] - pair[0]) as usize, pair[0], pair[1]))
                .collect();
            let total_gap: usize = gaps.iter().map(|g| g.0).sum::<usize>().max(1);
            let mut alloc: Vec<usize> = gaps
                .iter()
                .map(|g| ((remaining * g.0) as f64 / total_gap as f64).round() as usize)
                .collect();
            while alloc.iter().sum::<usize>() > remaining {
                if let Some((j, _)) = alloc.iter().enumerate().max_by_key(|&(_, &v)| v) {
                    alloc[j] -= 1;
                }
            }
            while alloc.iter().sum::<usize>() < remaining {
                if let Some((j, _)) = gaps.iter().enumerate().max_by(|&(ia, a), &(ib, b)| {
                    let ra = a.0 as f64 / (alloc[ia] + 1) as f64;
                    let rb = b.0 as f64 / (alloc[ib] + 1) as f64;
                    ra.total_cmp(&rb)
                }) {
                    alloc[j] += 1;
                }
            }
            for (&(_, a, b), &k) in gaps.iter().zip(alloc.iter()) {
                for s in 1..=k {
                    let v = (f64::from(a) + f64::from(b - a) * (s as f64) / ((k + 1) as f64))
                        .round()
                        .clamp(0.0, 255.0) as u8;
                    palette.push(v);
                }
            }
        }
    }
    palette.sort_unstable();
    palette.dedup();
    while palette.len() > n_colors {
        let mut best_remove = None;
        let mut best_min_dist = 256u16;
        for (i, &v) in palette.iter().enumerate() {
            if fixed.contains(&v) {
                continue;
            }
            let prev_d = if i > 0 { u16::from(v - palette[i - 1]) } else { 255 };
            let next_d = if i + 1 < palette.len() { u16::from(palette[i + 1] - v) } else { 255 };
            let d = prev_d.min(next_d);
            if d < best_min_dist {
                best_min_dist = d;
                best_remove = Some(i);
            }
        }
        if let Some(idx) = best_remove {
            palette.remove(idx);
        } else {
            break;
        }
    }
    palette
}

fn encode_indexed4_png(idx_map: &[u8], palette_vals: &[u8], width: u32, height: u32) -> Result<Vec<u8>> {
    debug_assert!(palette_vals.len() <= 16);
    let w = width as usize;
    let h = height as usize;
    let row_bytes = w.div_ceil(2);
    let mut packed = vec![0u8; row_bytes * h];
    for row in 0..h {
        let src_row = &idx_map[row * w..(row + 1) * w];
        let dst_row = &mut packed[row * row_bytes..(row + 1) * row_bytes];
        for (pair_idx, pair) in src_row.chunks(2).enumerate() {
            let hi = (pair[0] & 0x0f) << 4;
            let lo = if pair.len() > 1 { pair[1] & 0x0f } else { 0 };
            dst_row[pair_idx] = hi | lo;
        }
    }
    let mut plte = Vec::with_capacity(palette_vals.len() * 3);
    for &v in palette_vals {
        plte.push(v);
        plte.push(v);
        plte.push(v);
    }

    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Indexed);
        encoder.set_depth(png::BitDepth::Four);
        encoder.set_compression(png::Compression::High);
        encoder.set_filter(png::Filter::NoFilter);
        encoder.set_palette(plte);
        let mut writer = encoder
            .write_header()
            .map_err(|e| invalid(format!("写入索引PNG头失败：{e}")))?;
        writer
            .write_image_data(&packed)
            .map_err(|e| invalid(format!("写入索引PNG数据失败：{e}")))?;
    }
    Ok(out)
}

fn encode_rgba_png(rgba: &RgbaImage) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, rgba.width(), rgba.height());
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::High);
        let mut writer = encoder
            .write_header()
            .map_err(|e| invalid(format!("写入RGBA PNG头失败：{e}")))?;
        writer
            .write_image_data(rgba.as_raw())
            .map_err(|e| invalid(format!("写入RGBA PNG数据失败：{e}")))?;
    }
    Ok(out)
}

fn encode_vp8l_rgb(rgb: &RgbImage) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let encoder = WebPEncoder::new_lossless(&mut out);
    encoder.write_image(
        rgb.as_raw(),
        rgb.width(),
        rgb.height(),
        image::ExtendedColorType::Rgb8,
    )?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_rgb_png(img: &RgbImage) -> Vec<u8> {
        let mut buf = Cursor::new(Vec::new());
        DynamicImage::ImageRgb8(img.clone())
            .write_to(&mut buf, image::ImageFormat::Png)
            .unwrap();
        buf.into_inner()
    }

    #[test]
    fn opaque_four_bit_grayscale_png_preserves_original_bytes() {
        let grayscale = encode_indexed4_png(&[0, 1, 1, 0], &[0, 255], 2, 2).unwrap();
        let result = normalize_question_asset(&grayscale, "png").unwrap();
        assert_eq!(result.route, NormalizationRoute::PreservedOriginal);
        assert_eq!(result.bytes, grayscale);

        for (palette, transparency) in [
            (vec![255, 0, 0, 255, 255, 255], None),
            (vec![0, 0, 0, 255, 255, 255], Some(vec![0, 255])),
        ] {
            let mut output = Vec::new();
            {
                let mut encoder = png::Encoder::new(&mut output, 2, 2);
                encoder.set_color(png::ColorType::Indexed);
                encoder.set_depth(png::BitDepth::Four);
                encoder.set_palette(palette);
                if let Some(alpha) = transparency {
                    encoder.set_trns(alpha);
                }
                encoder.write_header().unwrap().write_image_data(&[0x01, 0x10]).unwrap();
            }
            assert!(!is_already_indexed16_gray_png(&output));
        }
    }

    #[test]
    fn svg_stays_byte_identical() {
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="30" viewBox="0 0 40 30"><path d="M2 26L20 3L38 26Z" stroke="black" fill="none"/></svg>"#;
        let res = normalize_question_asset(svg, "svg").unwrap();
        assert_eq!(res.route, NormalizationRoute::SvgUntouched);
        assert_eq!(res.extension, "svg");
        assert_eq!(res.bytes, svg);
    }

    const PANEL: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="30" viewBox="0 0 40 30" data-body-font-size="4"><defs><path id="a" d="M0 0L1 0L1 1Z"/></defs><use data-text="1" href="#a" transform="matrix(4,0,0,-4,2.01,5)"/><use data-text="." href="#a" transform="matrix(4,0,0,-4,6,5)"/></svg>"##;

    fn candidate_result(candidate: &str) -> (NormalizedAsset, String) {
        let original = PANEL
            .replace("2.01,5", "2.013,5")
            .replace("</svg>", &format!("<!--{}--></svg>", " padding ".repeat(100)));
        let callback = |_: &[u8]| Ok(candidate.as_bytes().to_vec());
        let result = normalize_question_asset_with_encoders(
            original.as_bytes(), "svg", None, Some(&callback),
        ).unwrap();
        (result, original)
    }

    #[test]
    fn smaller_svg_preserves_numbering_and_native_size() {
        let (result, _) = candidate_result(PANEL);
        assert_eq!(result.route, NormalizationRoute::SvgOptimizedP4);
        assert_eq!(serde_json::to_value(result.route).unwrap(), "svg_optimized_p4");
        assert_eq!(result.bytes, PANEL.as_bytes());
        assert_eq!((result.width, result.height), (40, 30));
    }

    #[test]
    fn svg_growth_and_incompatible_candidates_keep_the_original_bytes() {
        let candidates = [
            PANEL.replace("</svg>", &format!("<!--{}--></svg>", " padding ".repeat(101))),
            PANEL.replace(" data-text=\"1\"", ""),
            PANEL.replace("data-text=\"1\"", "data-text=\"9\""),
            PANEL.replace("data-body-font-size=\"4\"", "data-body-font-size=\"5\""),
            PANEL.replace("viewBox=\"0 0 40 30\"", "viewBox=\"1 0 40 30\""),
            PANEL.replace("</defs>", "</defs><g transform=\"translate(1)\">").replace("</svg>", "</g></svg>"),
            PANEL.replace("matrix(4,0,0,-4,2.01,5)", "translate(2,5) scale(4,-4)"),
            PANEL.replace("2.01,5", "2.04,5"),
            PANEL.replace("width=\"40\"", "width=\"40.1\""),
            PANEL.replace("</svg>", ""),
            PANEL.replace("http://www.w3.org/2000/svg", "urn:wrong"),
            format!("<?test forbidden?>{PANEL}"),
            format!("<!DOCTYPE svg>{PANEL}"),
        ];
        for candidate in candidates {
            let (result, original) = candidate_result(&candidate);
            assert_eq!(result.route, NormalizationRoute::SvgUntouched, "{candidate}");
            assert_eq!(result.bytes, original.as_bytes(), "{candidate}");
        }
    }

    #[test]
    fn faint_enclosed_shading_like_s3_is_locked_and_preserved_in_4bit_png() {
        // Odd-width 301x200 synthetic stairs diagram: pure 255 outer paper, crisp black box
        // enclosing a smooth faint-gray face at Y=243..244 (like S3).
        let (w, h) = (301u32, 200u32);
        let mut img = RgbImage::from_pixel(w, h, image::Rgb([255, 255, 255]));
        // Add tiny outer border noise? Keep spotless 255 like S3.
        for y in 40..160 {
            for x in 50..250 {
                let border = y <= 42 || y >= 157 || x <= 52 || x >= 247;
                if border {
                    img.put_pixel(x, y, image::Rgb([0, 0, 0]));
                } else {
                    // Faint shading face Y=243 with +/-1 scan noise
                    let v = 243u8 + ((x + y) % 2) as u8;
                    img.put_pixel(x, y, image::Rgb([v, v, v]));
                }
            }
        }
        // Add random +/-2 scan noise to make original PNG larger than 4-bit output
        for y in 4..36 {
            for x in 4..296 {
                let v = 254u8 + ((x * 7 + y * 13) % 2) as u8;
                img.put_pixel(x, y, image::Rgb([v, v, v]));
            }
        }
        let raw = make_rgb_png(&img);
        let res = normalize_question_asset(&raw, "png").unwrap();
        assert_eq!(res.route, NormalizationRoute::MathLineartIndexed16Png);
        assert_eq!(res.extension, "png");
        assert_eq!((res.width, res.height), (w, h));
        assert!(res.output_bytes < res.original_bytes);
        assert!(
            res.locked_shading_peaks.iter().any(|&p| (242..=245).contains(&p)),
            "expected locked shading peak near 243, got {:?}",
            res.locked_shading_peaks
        );

        // Verify decoded pixels inside the faint face are NOT bleached to 255!
        let dec = image::load_from_memory(&res.bytes).unwrap().into_rgb8();
        let center = dec.get_pixel(150, 100)[0];
        assert!(
            (242..=245).contains(&center),
            "faint shading face should stay ~243, got {center}"
        );
        // Verify outer paper became exact 255
        assert_eq!(dec.get_pixel(20, 20)[0], 255);
        // Verify black border stayed exact 0
        assert_eq!(dec.get_pixel(51, 100)[0], 0);
    }

    #[test]
    fn dirty_paper_noise_lineart_like_s4_cleans_to_pure_white() {
        let (w, h) = (300u32, 200u32);
        let mut img = RgbImage::from_fn(w, h, |x, y| {
            let v = 252u8 + ((x * 17 + y * 31) % 4) as u8;
            image::Rgb([v, v, v])
        });
        for x in 30..270 {
            for dy in 0..3 {
                img.put_pixel(x, 100 + dy, image::Rgb([0, 0, 0]));
            }
        }
        let raw = make_rgb_png(&img);
        let res = normalize_question_asset(&raw, "png").unwrap();
        assert_eq!(res.route, NormalizationRoute::MathLineartIndexed16Png);
        assert!(res.locked_shading_peaks.is_empty());
        assert!(res.output_bytes < res.original_bytes);
        let dec = image::load_from_memory(&res.bytes).unwrap().into_rgb8();
        assert_eq!(dec.get_pixel(10, 10)[0], 255);
        assert_eq!(dec.get_pixel(150, 101)[0], 0);
    }

    #[test]
    fn color_and_gray_photo_route_to_webp() {
        // Color gradient image
        let color_img = RgbImage::from_fn(128, 128, |x, y| {
            image::Rgb([(x * 2) as u8, (y * 2) as u8, ((x + y) % 256) as u8])
        });
        let raw_color = make_rgb_png(&color_img);
        let res_color = normalize_question_asset(&raw_color, "png").unwrap();
        assert!(matches!(
            res_color.route,
            NormalizationRoute::ColorPhotoWebpLossless | NormalizationRoute::PreservedOriginal
        ));

        // Continuous-tone grayscale photo (broad dark/mid gradient like S1)
        let photo_img = RgbImage::from_fn(200, 200, |x, y| {
            let v = (30 + ((x * 180) / 200) + ((y * 30) / 200)).min(220) as u8;
            image::Rgb([v, v, v])
        });
        let raw_photo = make_rgb_png(&photo_img);
        let res_photo = normalize_question_asset(&raw_photo, "png").unwrap();
        assert!(matches!(
            res_photo.route,
            NormalizationRoute::GrayPhotoWebpLossless | NormalizationRoute::PreservedOriginal
        ));
    }

    #[test]
    fn real_transparency_is_never_stripped() {
        let mut rgba = RgbaImage::from_pixel(64, 64, image::Rgba([0, 0, 0, 0]));
        for y in 16..48 {
            for x in 16..48 {
                rgba.put_pixel(x, y, image::Rgba([10, 10, 10, 128]));
            }
        }
        let mut buf = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(rgba)
            .write_to(&mut buf, image::ImageFormat::Png)
            .unwrap();
        let raw = buf.into_inner();
        let res = normalize_question_asset(&raw, "png").unwrap();
        let dec = image::load_from_memory(&res.bytes).unwrap().into_rgba8();
        assert_eq!(dec.get_pixel(0, 0)[3], 0);
        assert_eq!(dec.get_pixel(32, 32)[3], 128);
    }
}
