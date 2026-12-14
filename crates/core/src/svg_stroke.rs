//! Shared SVG geometric stroke measurement and display-size calibration.
//!
//! Used consistently across DOCX rasterization, native PDF vector export,
//! classroom HTML packaging, desktop continuous preview, and option audits.
//! Original stored assets are never mutated; calibration derives transient
//! render copies keyed by final physical/display dimensions.

use quick_xml::{
    Reader, Writer,
    events::{BytesStart, Event},
};
use std::collections::BTreeMap;

/// Unified paper main contour stroke width in PostScript points (1 pt = 25.4 / 72 mm).
pub const TARGET_PAPER_STROKE_PT: f64 = 0.70;
/// Unified classroom HTML (1600×900 design canvas) main contour stroke width in design px.
pub const TARGET_CLASSROOM_STROKE_PX: f64 = 2.42;
/// Unified desktop continuous preview main contour stroke width in CSS px.
pub const TARGET_PREVIEW_STROKE_PX: f64 = 1.64;

/// Calibration algorithm version included in cache keys when needed.
pub const CALIBRATION_REVISION: u32 = 1;

const MM_TO_PT: f64 = 72.0 / 25.4;
const DEADBAND_RATIO: f64 = 0.015;
const MIN_SAFE_SCALE: f64 = 0.30;
const MAX_SAFE_SCALE: f64 = 3.20;
const MAX_XML_DEPTH: usize = 128;

#[derive(Debug, Clone, PartialEq)]
pub struct SvgStrokeMeasurement {
    pub view_width: f64,
    pub view_height: f64,
    pub primary_stroke_width: f64,
    pub bands: Vec<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum StrokeCalibrationOutcome {
    Calibrated {
        bytes: Vec<u8>,
        primary_before: f64,
        scale_factor: f64,
    },
    Unchanged,
    Skipped(&'static str),
}

impl StrokeCalibrationOutcome {
    pub fn into_bytes_or_original<'a>(&'a self, original: &'a [u8]) -> &'a [u8] {
        match self {
            Self::Calibrated { bytes, .. } => bytes.as_slice(),
            Self::Unchanged | Self::Skipped(_) => original,
        }
    }
}

#[derive(Clone, Debug)]
struct InheritedState {
    stroke: String,
    stroke_width_user: f64,
    has_explicit_sw: bool,
    opacity: f64,
    stroke_opacity: f64,
    dashed: bool,
    non_scaling: bool,
    scale: f64,
    in_ignored_container: bool,
}

impl Default for InheritedState {
    fn default() -> Self {
        Self {
            stroke: "none".to_owned(),
            stroke_width_user: 1.0,
            has_explicit_sw: false,
            opacity: 1.0,
            stroke_opacity: 1.0,
            dashed: false,
            non_scaling: false,
            scale: 1.0,
            in_ignored_container: false,
        }
    }
}

#[derive(Default, Clone, Copy)]
struct BandStats {
    total_length: f64,
    max_single_length: f64,
    count: usize,
}

fn is_primitive_tag(tag: &str) -> bool {
    matches!(
        tag,
        "path" | "line" | "polyline" | "polygon" | "rect" | "circle" | "ellipse"
    )
}

fn is_ignored_container(tag: &str) -> bool {
    matches!(tag, "defs" | "clippath" | "mask" | "pattern" | "marker")
}

fn parse_color_rgb(raw: &str) -> Option<(u8, u8, u8)> {
    let s = raw.trim().to_ascii_lowercase();
    if s.is_empty() || matches!(s.as_str(), "none" | "transparent") {
        return None;
    }
    match s.as_str() {
        "black" | "currentcolor" => return Some((0, 0, 0)),
        "white" => return Some((255, 255, 255)),
        "red" => return Some((255, 0, 0)),
        "blue" => return Some((0, 0, 255)),
        "green" => return Some((0, 128, 0)),
        "gray" | "grey" => return Some((128, 128, 128)),
        "silver" => return Some((192, 192, 192)),
        "lightgray" | "lightgrey" => return Some((211, 211, 211)),
        "darkgray" | "darkgrey" => return Some((169, 169, 169)),
        _ => {}
    }
    if let Some(hex) = s.strip_prefix('#') {
        if hex.len() == 3 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
            let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
            let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
            return Some((r, g, b));
        }
        if hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            return Some((r, g, b));
        }
    }
    if let Some(inner) = s.strip_prefix("rgb(").and_then(|v| v.strip_suffix(')')) {
        let parts: Vec<&str> = inner.split([',', ' ']).filter(|p| !p.is_empty()).collect();
        if parts.len() >= 3 {
            let parse_chan = |part: &str| -> Option<u8> {
                if let Some(pct) = part.strip_suffix('%') {
                    let v = pct.parse::<f64>().ok()?;
                    Some((v * 2.55).round().clamp(0.0, 255.0) as u8)
                } else {
                    let v = part.parse::<f64>().ok()?;
                    Some(v.round().clamp(0.0, 255.0) as u8)
                }
            };
            if let (Some(r), Some(g), Some(b)) =
                (parse_chan(parts[0]), parse_chan(parts[1]), parse_chan(parts[2]))
            {
                return Some((r, g, b));
            }
        }
    }
    // Any other valid color token (e.g. named hues or url(#grad)) counts as visible dark ink.
    Some((0, 0, 0))
}

fn is_near_white(rgb: (u8, u8, u8)) -> bool {
    rgb.0 >= 245 && rgb.1 >= 245 && rgb.2 >= 245
}

fn is_light_gray(rgb: (u8, u8, u8)) -> bool {
    let max_c = rgb.0.max(rgb.1).max(rgb.2);
    let min_c = rgb.0.min(rgb.1).min(rgb.2);
    let chroma = max_c - min_c;
    let lum = 0.299 * f64::from(rgb.0) + 0.587 * f64::from(rgb.1) + 0.114 * f64::from(rgb.2);
    chroma <= 18 && lum >= 155.0
}

fn is_visible_non_white_stroke(stroke: &str) -> bool {
    parse_color_rgb(stroke).is_some_and(|rgb| !is_near_white(rgb))
}

fn parse_stroke_width_parts(raw: &str) -> Option<(f64, &str)> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let bytes = s.as_bytes();
    let mut end = 0;
    if end < bytes.len() && matches!(bytes[end], b'+' | b'-') {
        end += 1;
    }
    let mut saw_digit = false;
    while end < bytes.len() && bytes[end].is_ascii_digit() {
        saw_digit = true;
        end += 1;
    }
    if end < bytes.len() && bytes[end] == b'.' {
        end += 1;
        while end < bytes.len() && bytes[end].is_ascii_digit() {
            saw_digit = true;
            end += 1;
        }
    }
    if !saw_digit {
        return None;
    }
    if end < bytes.len() && matches!(bytes[end], b'e' | b'E') {
        let exp_start = end;
        end += 1;
        if end < bytes.len() && matches!(bytes[end], b'+' | b'-') {
            end += 1;
        }
        let mut exp_digits = false;
        while end < bytes.len() && bytes[end].is_ascii_digit() {
            exp_digits = true;
            end += 1;
        }
        if !exp_digits {
            end = exp_start;
        }
    }
    let value = s[..end].parse::<f64>().ok()?;
    if !value.is_finite() || value <= 0.0 {
        return None;
    }
    let unit = s[end..].trim();
    if !matches!(unit, "" | "px" | "pt" | "mm" | "cm" | "in") {
        return None;
    }
    Some((value, unit))
}

fn stroke_width_to_user_units(value: f64, unit: &str) -> f64 {
    match unit {
        "" | "px" => value,
        "pt" => value * (4.0 / 3.0),
        "mm" => value * (96.0 / 25.4),
        "cm" => value * (960.0 / 25.4),
        "in" => value * 96.0,
        _ => value,
    }
}

fn parse_numbers(raw: &str) -> Vec<f64> {
    let mut out = Vec::new();
    let bytes = raw.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len()
            && !bytes[i].is_ascii_digit()
            && !matches!(bytes[i], b'+' | b'-' | b'.')
        {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let start = i;
        if matches!(bytes[i], b'+' | b'-') {
            i += 1;
        }
        let mut saw_digit = false;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            saw_digit = true;
            i += 1;
        }
        if i < bytes.len() && bytes[i] == b'.' {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                saw_digit = true;
                i += 1;
            }
        }
        if !saw_digit {
            if i == start {
                i += 1;
            }
            continue;
        }
        if i < bytes.len() && matches!(bytes[i], b'e' | b'E') {
            let exp_start = i;
            i += 1;
            if i < bytes.len() && matches!(bytes[i], b'+' | b'-') {
                i += 1;
            }
            let mut exp_digits = false;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                exp_digits = true;
                i += 1;
            }
            if !exp_digits {
                i = exp_start;
            }
        }
        if let Ok(v) = raw[start..i].parse::<f64>()
            && v.is_finite()
        {
            out.push(v);
        }
    }
    out
}

fn parse_transform_scale(raw: &str) -> (f64, bool) {
    if raw.trim().is_empty() {
        return (1.0, false);
    }
    let mut scale = 1.0;
    let mut non_uniform = false;
    let mut rest = raw;
    while let Some(open) = rest.find('(') {
        let fn_name = rest[..open]
            .rsplit(|c: char| !c.is_ascii_alphabetic())
            .next()
            .unwrap_or("");
        let after = &rest[open + 1..];
        let Some(close) = after.find(')') else {
            break;
        };
        let args = parse_numbers(&after[..close]);
        match fn_name {
            "matrix" if args.len() >= 4 => {
                let (a, b, c, d) = (args[0], args[1], args[2], args[3]);
                let sx = a.hypot(b);
                let sy = c.hypot(d);
                let max_s = sx.max(sy);
                let dot = (a * c + b * d).abs();
                if max_s > 0.0
                    && ((sx - sy).abs() / max_s > 0.05 || dot > 0.05 * max_s * max_s)
                {
                    non_uniform = true;
                }
                scale *= 0.5 * (sx + sy);
            }
            "scale" if !args.is_empty() => {
                let sx = args[0].abs();
                let sy = args.get(1).copied().map(f64::abs).unwrap_or(sx);
                let max_s = sx.max(sy);
                if max_s > 0.0 && (sx - sy).abs() / max_s > 0.05 {
                    non_uniform = true;
                }
                scale *= 0.5 * (sx + sy);
            }
            "skewX" | "skewY" if args.first().is_some_and(|v| v.abs() > 1e-3) => {
                non_uniform = true;
            }
            _ => {}
        }
        rest = &after[close + 1..];
    }
    (scale, non_uniform)
}

fn approx_path_length(d: &str) -> f64 {
    let bytes = d.as_bytes();
    let mut i = 0;
    let mut cmd = b'\0';
    let (mut cx, mut cy, mut sx, mut sy) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
    let mut total = 0.0f64;

    let skip_sep = |idx: &mut usize| {
        while *idx < bytes.len()
            && (bytes[*idx].is_ascii_whitespace() || bytes[*idx] == b',')
        {
            *idx += 1;
        }
    };
    let read_num = |idx: &mut usize| -> Option<f64> {
        skip_sep(idx);
        if *idx >= bytes.len() {
            return None;
        }
        let start = *idx;
        if matches!(bytes[*idx], b'+' | b'-') {
            *idx += 1;
        }
        let mut saw_digit = false;
        while *idx < bytes.len() && bytes[*idx].is_ascii_digit() {
            saw_digit = true;
            *idx += 1;
        }
        if *idx < bytes.len() && bytes[*idx] == b'.' {
            *idx += 1;
            while *idx < bytes.len() && bytes[*idx].is_ascii_digit() {
                saw_digit = true;
                *idx += 1;
            }
        }
        if !saw_digit {
            *idx = start;
            return None;
        }
        if *idx < bytes.len() && matches!(bytes[*idx], b'e' | b'E') {
            let exp_start = *idx;
            *idx += 1;
            if *idx < bytes.len() && matches!(bytes[*idx], b'+' | b'-') {
                *idx += 1;
            }
            let mut exp_digits = false;
            while *idx < bytes.len() && bytes[*idx].is_ascii_digit() {
                exp_digits = true;
                *idx += 1;
            }
            if !exp_digits {
                *idx = exp_start;
            }
        }
        d[start..*idx].parse::<f64>().ok().filter(|v| v.is_finite())
    };
    let read_flag = |idx: &mut usize| -> Option<u8> {
        skip_sep(idx);
        if *idx < bytes.len() && matches!(bytes[*idx], b'0' | b'1') {
            let v = bytes[*idx] - b'0';
            *idx += 1;
            Some(v)
        } else {
            None
        }
    };

    while i < bytes.len() {
        skip_sep(&mut i);
        if i >= bytes.len() {
            break;
        }
        if bytes[i].is_ascii_alphabetic() {
            cmd = bytes[i];
            i += 1;
        }
        match cmd {
            b'Z' | b'z' => {
                total += (sx - cx).hypot(sy - cy);
                cx = sx;
                cy = sy;
                cmd = b'\0';
            }
            b'M' | b'm' => {
                let (Some(mut x), Some(mut y)) = (read_num(&mut i), read_num(&mut i)) else {
                    break;
                };
                if cmd == b'm' {
                    x += cx;
                    y += cy;
                }
                cx = x;
                cy = y;
                sx = x;
                sy = y;
                cmd = if cmd == b'M' { b'L' } else { b'l' };
            }
            b'L' | b'l' => {
                let (Some(mut x), Some(mut y)) = (read_num(&mut i), read_num(&mut i)) else {
                    break;
                };
                if cmd == b'l' {
                    x += cx;
                    y += cy;
                }
                total += (x - cx).hypot(y - cy);
                cx = x;
                cy = y;
            }
            b'H' | b'h' => {
                let Some(mut x) = read_num(&mut i) else {
                    break;
                };
                if cmd == b'h' {
                    x += cx;
                }
                total += (x - cx).abs();
                cx = x;
            }
            b'V' | b'v' => {
                let Some(mut y) = read_num(&mut i) else {
                    break;
                };
                if cmd == b'v' {
                    y += cy;
                }
                total += (y - cy).abs();
                cy = y;
            }
            b'C' | b'c' => {
                let (Some(mut x1), Some(mut y1), Some(mut x2), Some(mut y2), Some(mut x), Some(mut y)) = (
                    read_num(&mut i),
                    read_num(&mut i),
                    read_num(&mut i),
                    read_num(&mut i),
                    read_num(&mut i),
                    read_num(&mut i),
                ) else {
                    break;
                };
                if cmd == b'c' {
                    x1 += cx;
                    y1 += cy;
                    x2 += cx;
                    y2 += cy;
                    x += cx;
                    y += cy;
                }
                let chord = (x - cx).hypot(y - cy);
                let poly = (x1 - cx).hypot(y1 - cy)
                    + (x2 - x1).hypot(y2 - y1)
                    + (x - x2).hypot(y - y2);
                total += 0.5 * (chord + poly);
                cx = x;
                cy = y;
            }
            b'S' | b's' | b'Q' | b'q' => {
                let (Some(mut x1), Some(mut y1), Some(mut x), Some(mut y)) = (
                    read_num(&mut i),
                    read_num(&mut i),
                    read_num(&mut i),
                    read_num(&mut i),
                ) else {
                    break;
                };
                if matches!(cmd, b's' | b'q') {
                    x1 += cx;
                    y1 += cy;
                    x += cx;
                    y += cy;
                }
                let chord = (x - cx).hypot(y - cy);
                let poly = (x1 - cx).hypot(y1 - cy) + (x - x1).hypot(y - y1);
                total += 0.5 * (chord + poly);
                cx = x;
                cy = y;
            }
            b'T' | b't' => {
                let (Some(mut x), Some(mut y)) = (read_num(&mut i), read_num(&mut i)) else {
                    break;
                };
                if cmd == b't' {
                    x += cx;
                    y += cy;
                }
                total += (x - cx).hypot(y - cy);
                cx = x;
                cy = y;
            }
            b'A' | b'a' => {
                let (Some(_rx), Some(_ry), Some(_rot), Some(_laf), Some(_sf), Some(mut x), Some(mut y)) = (
                    read_num(&mut i),
                    read_num(&mut i),
                    read_num(&mut i),
                    read_flag(&mut i),
                    read_flag(&mut i),
                    read_num(&mut i),
                    read_num(&mut i),
                ) else {
                    break;
                };
                if cmd == b'a' {
                    x += cx;
                    y += cy;
                }
                total += (x - cx).hypot(y - cy) * 1.15;
                cx = x;
                cy = y;
            }
            _ => break,
        }
    }
    total
}

fn approx_primitive_length(tag: &str, attrs: &BTreeMap<String, String>) -> f64 {
    let num = |key: &str| {
        attrs
            .get(key)
            .and_then(|v| v.trim().parse::<f64>().ok())
            .filter(|v| v.is_finite())
            .unwrap_or(0.0)
    };
    match tag {
        "path" => attrs.get("d").map_or(0.0, |d| approx_path_length(d)),
        "line" => (num("x2") - num("x1")).hypot(num("y2") - num("y1")),
        "rect" => 2.0 * (num("width").abs() + num("height").abs()),
        "circle" => 2.0 * std::f64::consts::PI * num("r").abs(),
        "ellipse" => std::f64::consts::PI * (num("rx").abs() + num("ry").abs()),
        "polyline" | "polygon" => {
            let pts = attrs.get("points").map(|p| parse_numbers(p)).unwrap_or_default();
            let mut sum = 0.0;
            for pair in pts.chunks_exact(2).collect::<Vec<_>>().windows(2) {
                sum += (pair[1][0] - pair[0][0]).hypot(pair[1][1] - pair[0][1]);
            }
            if tag == "polygon" && pts.len() >= 4 {
                sum += (pts[pts.len() - 2] - pts[0]).hypot(pts[pts.len() - 1] - pts[1]);
            }
            sum
        }
        _ => 0.0,
    }
}

fn parse_inline_style(style: &str) -> Vec<(String, String)> {
    style
        .split(';')
        .filter_map(|decl| {
            let (k, v) = decl.split_once(':')?;
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim().to_owned();
            (!key.is_empty()).then_some((key, val))
        })
        .collect()
}

fn extract_style_and_attrs(
    element: &BytesStart<'_>,
    decoder: quick_xml::Decoder,
) -> Result<BTreeMap<String, String>, &'static str> {
    let mut map = BTreeMap::new();
    let mut style_decls = Vec::new();
    for attr in element.attributes() {
        let attr = attr.map_err(|_| "invalid_xml_attr")?;
        let local = attr.key.local_name();
        let key = String::from_utf8_lossy(local.as_ref()).to_ascii_lowercase();
        let val = attr
            .decode_and_unescape_value(decoder)
            .map_err(|_| "invalid_xml_attr")?
            .into_owned();
        if key == "style" {
            style_decls = parse_inline_style(&val);
        } else {
            map.insert(key, val);
        }
    }
    // Inline style declarations override presentation attributes in SVG/CSS.
    for (k, v) in style_decls {
        map.insert(k, v);
    }
    Ok(map)
}

fn apply_state(parent: &InheritedState, tag: &str, attrs: &BTreeMap<String, String>) -> (InheritedState, bool) {
    let mut next = parent.clone();
    if is_ignored_container(tag) {
        next.in_ignored_container = true;
    }
    if let Some(stroke) = attrs.get("stroke") {
        next.stroke = stroke.trim().to_owned();
    }
    if let Some(sw_raw) = attrs.get("stroke-width")
        && let Some((v, u)) = parse_stroke_width_parts(sw_raw)
    {
        next.stroke_width_user = stroke_width_to_user_units(v, u);
        next.has_explicit_sw = true;
    }
    if let Some(op) = attrs.get("opacity").and_then(|s| s.trim().parse::<f64>().ok())
        && op.is_finite()
    {
        next.opacity *= op.clamp(0.0, 1.0);
    }
    if let Some(op) = attrs
        .get("stroke-opacity")
        .and_then(|s| s.trim().parse::<f64>().ok())
        && op.is_finite()
    {
        next.stroke_opacity = op.clamp(0.0, 1.0);
    }
    if let Some(dash) = attrs.get("stroke-dasharray") {
        let low = dash.trim().to_ascii_lowercase();
        next.dashed = !low.is_empty() && low != "none" && low != "0";
    }
    if let Some(ve) = attrs.get("vector-effect") {
        next.non_scaling = ve.trim().eq_ignore_ascii_case("non-scaling-stroke");
    }
    let (local_scale, non_uniform) = attrs
        .get("transform")
        .map_or((1.0, false), |tf| parse_transform_scale(tf));
    next.scale *= local_scale;
    (next, non_uniform)
}

/// Measure an SVG's viewBox and primary geometric contour stroke width (in SVG viewBox units).
pub fn measure_primary_stroke(svg: &[u8]) -> Result<SvgStrokeMeasurement, &'static str> {
    let text = std::str::from_utf8(svg).map_err(|_| "non_utf8_svg")?;
    let mut reader = Reader::from_str(text);
    reader.config_mut().trim_text(false);

    let mut stack: Vec<InheritedState> = Vec::new();
    let mut root_seen = false;
    let mut in_style = false;
    let mut style_text = String::new();
    let mut view_width = 0.0f64;
    let mut view_height = 0.0f64;

    let mut primary_buckets: BTreeMap<u64, BandStats> = BTreeMap::new();
    let mut fallback_buckets: BTreeMap<u64, BandStats> = BTreeMap::new();

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let local = e.name().local_name();
                let tag = String::from_utf8_lossy(local.as_ref()).to_ascii_lowercase();
                let attrs = extract_style_and_attrs(&e, reader.decoder())?;
                if !root_seen {
                    if tag != "svg" {
                        return Err("not_svg_root");
                    }
                    root_seen = true;
                    if attrs.contains_key("data-body-font-size") {
                        return Err("body_text_panel");
                    }
                    if attrs
                        .get("preserveaspectratio")
                        .is_some_and(|v| v.trim().eq_ignore_ascii_case("none"))
                    {
                        return Err("non_uniform_aspect");
                    }
                    if let Some(vb) = attrs.get("viewbox") {
                        let nums = parse_numbers(vb);
                        if nums.len() != 4 || nums[2] <= 0.0 || nums[3] <= 0.0 {
                            return Err("invalid_viewbox");
                        }
                        view_width = nums[2];
                        view_height = nums[3];
                    } else if let (Some(w_raw), Some(h_raw)) = (attrs.get("width"), attrs.get("height"))
                        && let (Some((wv, wu)), Some((hv, hu))) =
                            (parse_stroke_width_parts(w_raw), parse_stroke_width_parts(h_raw))
                    {
                        view_width = stroke_width_to_user_units(wv, wu);
                        view_height = stroke_width_to_user_units(hv, hu);
                    } else {
                        return Err("missing_viewbox");
                    }
                }
                let parent = stack.last().cloned().unwrap_or_default();
                let (state, non_uniform) = apply_state(&parent, &tag, &attrs);
                if non_uniform {
                    return Err("non_uniform_transform");
                }
                if state.non_scaling {
                    return Err("non_scaling_stroke");
                }
                if tag == "style" {
                    in_style = true;
                    style_text.clear();
                } else if !state.in_ignored_container && is_primitive_tag(&tag) {
                    record_primitive(&tag, &attrs, &state, &mut primary_buckets, &mut fallback_buckets);
                }
                if stack.len() >= MAX_XML_DEPTH {
                    return Err("xml_too_deep");
                }
                stack.push(state);
            }
            Ok(Event::Empty(e)) => {
                let local = e.name().local_name();
                let tag = String::from_utf8_lossy(local.as_ref()).to_ascii_lowercase();
                let attrs = extract_style_and_attrs(&e, reader.decoder())?;
                if !root_seen {
                    return Err("empty_svg");
                }
                let parent = stack.last().cloned().unwrap_or_default();
                let (state, non_uniform) = apply_state(&parent, &tag, &attrs);
                if non_uniform {
                    return Err("non_uniform_transform");
                }
                if state.non_scaling {
                    return Err("non_scaling_stroke");
                }
                if !state.in_ignored_container && is_primitive_tag(&tag) {
                    record_primitive(&tag, &attrs, &state, &mut primary_buckets, &mut fallback_buckets);
                }
            }
            Ok(Event::Text(t)) if in_style => {
                if let Ok(decoded) = t.decode() {
                    style_text.push_str(&decoded);
                }
            }
            Ok(Event::CData(t)) if in_style => {
                if let Ok(decoded) = t.decode() {
                    style_text.push_str(&decoded);
                }
            }
            Ok(Event::End(e)) => {
                let local = e.name().local_name();
                if String::from_utf8_lossy(local.as_ref()).eq_ignore_ascii_case("style") {
                    if style_text.to_ascii_lowercase().contains("stroke-width") {
                        return Err("style_stroke_width");
                    }
                    in_style = false;
                    style_text.clear();
                }
                stack.pop();
            }
            Ok(Event::Eof) => break,
            Err(_) => return Err("malformed_svg"),
            _ => {}
        }
    }

    if !root_seen || view_width <= 0.0 || view_height <= 0.0 {
        return Err("missing_viewbox");
    }

    let chosen_map = if !primary_buckets.is_empty() {
        &primary_buckets
    } else {
        &fallback_buckets
    };
    if chosen_map.is_empty() {
        return Err("no_geometric_stroke");
    }

    let total_len: f64 = chosen_map.values().map(|s| s.total_length).sum();
    let diag = view_width.max(view_height);

    // Filter out tiny dot-outlines / tick-marks / decorative accents while keeping
    // real geometric contours (including main polygons plotted over long thin axes).
    let substantive: Vec<(u64, BandStats)> = chosen_map
        .iter()
        .filter(|(_, s)| {
            (total_len > 0.0 && s.total_length >= 0.12 * total_len && s.max_single_length >= 0.12 * diag)
                || (total_len > 0.0 && s.total_length >= 0.25 * total_len)
        })
        .map(|(&k, &v)| (k, v))
        .collect();

    let pool: Vec<(u64, BandStats)> = if !substantive.is_empty() {
        substantive
    } else {
        chosen_map.iter().map(|(&k, &v)| (k, v)).collect()
    };

    // Among substantive solid dark bands, the primary geometry contour is the
    // heaviest substantive stroke (thinner bands are axes, dimension lines,
    // right-angle symbols, or grids).
    let primary_key = pool
        .iter()
        .max_by_key(|(k, _)| *k)
        .map(|(k, _)| *k)
        .ok_or("no_geometric_stroke")?;

    let bands = fallback_buckets
        .keys()
        .map(|&k| (k as f64) / 1000.0)
        .collect();

    Ok(SvgStrokeMeasurement {
        view_width,
        view_height,
        primary_stroke_width: (primary_key as f64) / 1000.0,
        bands,
    })
}

fn record_primitive(
    tag: &str,
    attrs: &BTreeMap<String, String>,
    state: &InheritedState,
    primary_buckets: &mut BTreeMap<u64, BandStats>,
    fallback_buckets: &mut BTreeMap<u64, BandStats>,
) {
    let Some(rgb) = parse_color_rgb(&state.stroke) else {
        return;
    };
    if is_near_white(rgb) || state.opacity * state.stroke_opacity <= 0.05 {
        return;
    }
    let eff_sw = state.stroke_width_user * state.scale;
    if !eff_sw.is_finite() || eff_sw <= 0.0 {
        return;
    }
    let key = (eff_sw * 1000.0).round() as u64;
    if key == 0 {
        return;
    }
    let length = approx_primitive_length(tag, attrs) * state.scale;
    let update = |entry: &mut BandStats| {
        entry.total_length += length;
        entry.max_single_length = entry.max_single_length.max(length);
        entry.count += 1;
    };
    update(fallback_buckets.entry(key).or_default());
    if !state.dashed && !is_light_gray(rgb) {
        update(primary_buckets.entry(key).or_default());
    }
}

fn format_number(value: f64) -> String {
    let mut s = format!("{value:.4}");
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    if s.is_empty() || s == "-0" {
        "0".to_owned()
    } else {
        s
    }
}

fn maybe_scale_dasharray(raw: &str, alpha: f64, new_sw: f64) -> Option<String> {
    if alpha <= 1.25 {
        return None;
    }
    let nums = parse_numbers(raw);
    if nums.is_empty() {
        return None;
    }
    // Under round linecaps, gaps shorter than ~1.8 * new_sw risk closing into a solid line.
    let min_gap = nums
        .iter()
        .skip(1)
        .step_by(2)
        .copied()
        .fold(f64::INFINITY, f64::min);
    let min_val = if min_gap.is_finite() {
        min_gap
    } else {
        nums[0]
    };
    if min_val >= 1.8 * new_sw {
        return None;
    }
    Some(
        nums.into_iter()
            .map(|n| format_number(n * alpha))
            .collect::<Vec<_>>()
            .join(" "),
    )
}

#[derive(Clone)]
struct RewriteFrame {
    stroke: String,
    unscaled_sw: f64,
    ancestor_scaled_sw: bool,
    has_explicit_sw: bool,
    in_ignored: bool,
}

impl Default for RewriteFrame {
    fn default() -> Self {
        Self {
            stroke: "none".to_owned(),
            unscaled_sw: 1.0,
            ancestor_scaled_sw: false,
            has_explicit_sw: false,
            in_ignored: false,
        }
    }
}

fn rewrite_svg_strokes(svg: &[u8], alpha: f64) -> Result<Vec<u8>, &'static str> {
    let text = std::str::from_utf8(svg).map_err(|_| "non_utf8_svg")?;
    let mut reader = Reader::from_str(text);
    reader.config_mut().trim_text(false);
    let mut writer = Writer::new(Vec::with_capacity(svg.len() + 256));

    let mut stack: Vec<RewriteFrame> = Vec::new();
    let mut modified_any = false;

    let process_element = |e: &BytesStart<'_>,
                           parent: &RewriteFrame,
                           decoder: quick_xml::Decoder,
                           modified_any: &mut bool|
     -> Result<(BytesStart<'static>, RewriteFrame, bool), &'static str> {
        let local = e.name().local_name();
        let tag = String::from_utf8_lossy(local.as_ref()).to_ascii_lowercase();
        let in_ignored = parent.in_ignored || is_ignored_container(&tag);

        let mut own_stroke: Option<String> = None;
        let mut own_sw_attr: Option<(f64, String)> = None;
        let mut own_style_raw: Option<String> = None;
        let mut own_dash_attr: Option<String> = None;
        let mut raw_attrs: Vec<(String, String)> = Vec::new();

        for attr in e.attributes() {
            let attr = attr.map_err(|_| "invalid_xml_attr")?;
            let qname = String::from_utf8_lossy(attr.key.as_ref()).into_owned();
            let local_k = String::from_utf8_lossy(attr.key.local_name().as_ref()).to_ascii_lowercase();
            let val = attr
                .decode_and_unescape_value(decoder)
                .map_err(|_| "invalid_xml_attr")?
                .into_owned();
            match local_k.as_str() {
                "stroke" => own_stroke = Some(val.trim().to_owned()),
                "stroke-width" => {
                    if let Some((v, u)) = parse_stroke_width_parts(&val) {
                        own_sw_attr = Some((v, u.to_owned()));
                    }
                }
                "stroke-dasharray" => own_dash_attr = Some(val.clone()),
                "style" => own_style_raw = Some(val.clone()),
                _ => {}
            }
            raw_attrs.push((qname, val));
        }

        let mut style_decls = own_style_raw
            .as_deref()
            .map(parse_inline_style)
            .unwrap_or_default();
        let mut style_stroke: Option<String> = None;
        let mut style_sw: Option<(f64, String)> = None;
        let mut style_dash: Option<String> = None;
        for (k, v) in &style_decls {
            match k.as_str() {
                "stroke" => style_stroke = Some(v.trim().to_owned()),
                "stroke-width" => {
                    if let Some((num, unit)) = parse_stroke_width_parts(v) {
                        style_sw = Some((num, unit.to_owned()));
                    }
                }
                "stroke-dasharray" => style_dash = Some(v.clone()),
                _ => {}
            }
        }

        let eff_stroke = style_stroke
            .or(own_stroke)
            .unwrap_or_else(|| parent.stroke.clone());
        let is_non_white = is_visible_non_white_stroke(&eff_stroke);
        let explicitly_white_or_none =
            !is_non_white && (raw_attrs.iter().any(|(k, _)| k.eq_ignore_ascii_case("stroke"))
                || style_decls.iter().any(|(k, _)| k == "stroke"));

        let own_sw = style_sw.clone().or(own_sw_attr.clone());
        let unscaled_sw = own_sw
            .as_ref()
            .map(|(v, _)| *v)
            .unwrap_or(parent.unscaled_sw);

        let mut next = RewriteFrame {
            stroke: eff_stroke.clone(),
            unscaled_sw,
            ancestor_scaled_sw: parent.ancestor_scaled_sw,
            has_explicit_sw: parent.has_explicit_sw || own_sw.is_some(),
            in_ignored,
        };

        if in_ignored {
            return Ok((e.to_owned(), next, false));
        }

        let mut changed = false;
        let is_prim = is_primitive_tag(&tag);
        let should_scale_own_sw = own_sw.is_some() && !explicitly_white_or_none && (is_non_white || !is_prim);

        if should_scale_own_sw {
            next.ancestor_scaled_sw = true;
            if style_sw.is_some() {
                for (k, v) in &mut style_decls {
                    if k == "stroke-width"
                        && let Some((num, unit)) = parse_stroke_width_parts(v)
                    {
                        *v = format!("{}{}", format_number(num * alpha), unit);
                        changed = true;
                    }
                }
            }
            if let Some((num, ref unit)) = own_sw_attr {
                for (k, v) in &mut raw_attrs {
                    if k.eq_ignore_ascii_case("stroke-width") {
                        *v = format!("{}{}", format_number(num * alpha), unit);
                        changed = true;
                    }
                }
            }
        } else if is_prim && !is_non_white && own_sw.is_none() && parent.ancestor_scaled_sw {
            // Preserve unscaled stroke-width on white knockout child inside a scaled <g>.
            raw_attrs.push(("stroke-width".to_owned(), format_number(parent.unscaled_sw)));
            changed = true;
        } else if is_prim && is_non_white && !next.has_explicit_sw {
            // Primitive inherits default stroke-width="1" with no ancestor stroke-width.
            raw_attrs.push(("stroke-width".to_owned(), format_number(alpha)));
            changed = true;
        }

        if is_prim && is_non_white {
            let new_sw = unscaled_sw * alpha;
            if let Some(ref d) = style_dash
                && let Some(scaled_dash) = maybe_scale_dasharray(d, alpha, new_sw)
            {
                for (k, v) in &mut style_decls {
                    if k == "stroke-dasharray" {
                        *v = scaled_dash.clone();
                        changed = true;
                    }
                }
            } else if let Some(ref d) = own_dash_attr
                && let Some(scaled_dash) = maybe_scale_dasharray(d, alpha, new_sw)
            {
                for (k, v) in &mut raw_attrs {
                    if k.eq_ignore_ascii_case("stroke-dasharray") {
                        *v = scaled_dash.clone();
                        changed = true;
                    }
                }
            }
        }

        if !changed {
            return Ok((e.to_owned(), next, false));
        }

        *modified_any = true;
        if own_style_raw.is_some() {
            let rebuilt_style = style_decls
                .iter()
                .map(|(k, v)| format!("{k}:{v}"))
                .collect::<Vec<_>>()
                .join(";");
            for (k, v) in &mut raw_attrs {
                if k.eq_ignore_ascii_case("style") {
                    *v = rebuilt_style.clone();
                }
            }
        }

        let elem_name = String::from_utf8_lossy(e.name().as_ref()).into_owned();
        let mut rebuilt = BytesStart::new(elem_name);
        for (k, v) in &raw_attrs {
            rebuilt.push_attribute((k.as_str(), v.as_str()));
        }
        Ok((rebuilt, next, true))
    };

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let parent = stack.last().cloned().unwrap_or_default();
                let (rebuilt, frame, changed) =
                    process_element(&e, &parent, reader.decoder(), &mut modified_any)?;
                if changed {
                    writer
                        .write_event(Event::Start(rebuilt))
                        .map_err(|_| "xml_write_error")?;
                } else {
                    writer
                        .write_event(Event::Start(e))
                        .map_err(|_| "xml_write_error")?;
                }
                stack.push(frame);
            }
            Ok(Event::Empty(e)) => {
                let parent = stack.last().cloned().unwrap_or_default();
                let (rebuilt, _frame, changed) =
                    process_element(&e, &parent, reader.decoder(), &mut modified_any)?;
                if changed {
                    writer
                        .write_event(Event::Empty(rebuilt))
                        .map_err(|_| "xml_write_error")?;
                } else {
                    writer
                        .write_event(Event::Empty(e))
                        .map_err(|_| "xml_write_error")?;
                }
            }
            Ok(Event::End(e)) => {
                stack.pop();
                writer
                    .write_event(Event::End(e))
                    .map_err(|_| "xml_write_error")?;
            }
            Ok(Event::Eof) => break,
            Ok(other) => {
                writer.write_event(other).map_err(|_| "xml_write_error")?;
            }
            Err(_) => return Err("malformed_svg"),
        }
    }

    if !modified_any {
        return Err("no_stroke_rewritten");
    }
    Ok(writer.into_inner())
}

fn calibrate_with_scale(
    svg: &[u8],
    scale_to_target_units: f64,
    target_stroke: f64,
) -> StrokeCalibrationOutcome {
    if !scale_to_target_units.is_finite()
        || scale_to_target_units <= 0.0
        || !target_stroke.is_finite()
        || target_stroke <= 0.0
    {
        return StrokeCalibrationOutcome::Skipped("invalid_target_dimensions");
    }
    let measured = match measure_primary_stroke(svg) {
        Ok(m) => m,
        Err(reason) => return StrokeCalibrationOutcome::Skipped(reason),
    };
    let current = measured.primary_stroke_width * scale_to_target_units;
    if !current.is_finite() || current <= 0.0 {
        return StrokeCalibrationOutcome::Skipped("invalid_current_stroke");
    }
    let alpha = target_stroke / current;
    if !alpha.is_finite() || !(MIN_SAFE_SCALE..=MAX_SAFE_SCALE).contains(&alpha) {
        return StrokeCalibrationOutcome::Skipped("scale_out_of_safe_band");
    }
    if (alpha - 1.0).abs() <= DEADBAND_RATIO {
        return StrokeCalibrationOutcome::Unchanged;
    }
    match rewrite_svg_strokes(svg, alpha) {
        Ok(bytes) => StrokeCalibrationOutcome::Calibrated {
            bytes,
            primary_before: current,
            scale_factor: alpha,
        },
        Err(reason) => StrokeCalibrationOutcome::Skipped(reason),
    }
}

/// Calibrate geometric SVG strokes to `target_pt` on paper at physical print size (`width_mm × height_mm`).
pub fn calibrate_svg_for_paper(
    svg: &[u8],
    width_mm: f64,
    height_mm: f64,
    target_pt: f64,
) -> StrokeCalibrationOutcome {
    if !width_mm.is_finite() || !height_mm.is_finite() || width_mm <= 0.0 || height_mm <= 0.0 {
        return StrokeCalibrationOutcome::Skipped("invalid_paper_size");
    }
    let measured = match measure_primary_stroke(svg) {
        Ok(m) => m,
        Err(reason) => return StrokeCalibrationOutcome::Skipped(reason),
    };
    let sx = (width_mm * MM_TO_PT) / measured.view_width;
    let sy = (height_mm * MM_TO_PT) / measured.view_height;
    let paper_scale = (sx * sy).sqrt();
    calibrate_with_scale(svg, paper_scale, target_pt)
}

/// Calibrate geometric SVG strokes to `target_px` at explicit display box (`width_px × height_px`).
pub fn calibrate_svg_for_px(
    svg: &[u8],
    width_px: f64,
    height_px: f64,
    target_px: f64,
) -> StrokeCalibrationOutcome {
    if !width_px.is_finite() || !height_px.is_finite() || width_px <= 0.0 || height_px <= 0.0 {
        return StrokeCalibrationOutcome::Skipped("invalid_display_size");
    }
    let measured = match measure_primary_stroke(svg) {
        Ok(m) => m,
        Err(reason) => return StrokeCalibrationOutcome::Skipped(reason),
    };
    let sx = width_px / measured.view_width;
    let sy = height_px / measured.view_height;
    let px_scale = (sx * sy).sqrt();
    calibrate_with_scale(svg, px_scale, target_px)
}

/// Calibrate geometric SVG strokes to `target_px` when rendered aspect-preserving at `display_width_px`.
pub fn calibrate_svg_for_display_width_px(
    svg: &[u8],
    display_width_px: f64,
    target_px: f64,
) -> StrokeCalibrationOutcome {
    if !display_width_px.is_finite() || display_width_px <= 0.0 {
        return StrokeCalibrationOutcome::Skipped("invalid_display_width");
    }
    let measured = match measure_primary_stroke(svg) {
        Ok(m) => m,
        Err(reason) => return StrokeCalibrationOutcome::Skipped(reason),
    };
    let scale = display_width_px / measured.view_width;
    calibrate_with_scale(svg, scale, target_px)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn triangle_svg(vw: f64, vh: f64, sw: &str) -> Vec<u8> {
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="{vw}pt" height="{vh}pt" viewBox="0 0 {vw} {vh}"><path fill="none" stroke="#000" stroke-linecap="round" stroke-linejoin="round" stroke-width="{sw}" d="M10 90L100 10 190 90Z"/></svg>"##
        )
        .into_bytes()
    }

    #[test]
    fn single_stroke_calibrates_to_exact_paper_and_classroom_targets() {
        let svg = triangle_svg(200.0, 100.0, "1.594");
        // At 40mm × 20mm paper: scale = 40*72/25.4 / 200 = 0.56693 -> cur = 0.9037pt
        let outcome = calibrate_svg_for_paper(&svg, 40.0, 20.0, TARGET_PAPER_STROKE_PT);
        let StrokeCalibrationOutcome::Calibrated { bytes, .. } = outcome else {
            panic!("expected calibrated, got {outcome:?}");
        };
        let after = measure_primary_stroke(&bytes).unwrap();
        let paper_pt = after.primary_stroke_width * (40.0 * MM_TO_PT / 200.0);
        assert!((paper_pt - TARGET_PAPER_STROKE_PT).abs() < 0.002, "got {paper_pt}");

        // Classroom 360px × 180px -> target 2.42px
        let classroom = calibrate_svg_for_px(&svg, 360.0, 180.0, TARGET_CLASSROOM_STROKE_PX);
        let StrokeCalibrationOutcome::Calibrated { bytes: c_bytes, .. } = classroom else {
            panic!("expected classroom calibrated, got {classroom:?}");
        };
        let c_after = measure_primary_stroke(&c_bytes).unwrap();
        let c_px = c_after.primary_stroke_width * (360.0 / 200.0);
        assert!((c_px - TARGET_CLASSROOM_STROKE_PX).abs() < 0.01, "got {c_px}");
    }

    #[test]
    fn preserves_secondary_hierarchy_and_ignores_thin_axes_and_light_grid() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="200pt" height="200pt" viewBox="0 0 200 200">
            <path fill="none" stroke="#cccccc" stroke-width="0.4" d="M0 40H200M0 80H200M0 120H200M0 160H200M40 0V200M80 0V200M120 0V200M160 0V200"/>
            <path fill="none" stroke="#000" stroke-width="0.72" d="M5 100H195M100 5V195"/>
            <path fill="none" stroke="#000" stroke-width="1.50" d="M30 160L100 30L170 160Z"/>
            <path fill="none" stroke="#000" stroke-width="1.10" d="M92 160V152H100"/>
            <path fill="none" stroke="#000" stroke-dasharray="6 4" stroke-width="1.50" d="M100 30V160"/>
        </svg>"##;
        let m = measure_primary_stroke(svg).unwrap();
        assert!((m.primary_stroke_width - 1.50).abs() < 0.005, "got {}", m.primary_stroke_width);

        // Print at 46mm × 46mm -> scale = 0.65197 -> 1.50 * scale = 0.978pt -> alpha ≈ 0.7158
        let out = calibrate_svg_for_paper(svg, 46.0, 46.0, TARGET_PAPER_STROKE_PT);
        let StrokeCalibrationOutcome::Calibrated { bytes, scale_factor, .. } = out else {
            panic!("expected calibrated");
        };
        let after = measure_primary_stroke(&bytes).unwrap();
        let paper_pt = after.primary_stroke_width * (46.0 * MM_TO_PT / 200.0);
        assert!((paper_pt - TARGET_PAPER_STROKE_PT).abs() < 0.002);
        // Dasharray kept unchanged when thinning (alpha < 1)
        let s = std::str::from_utf8(&bytes).unwrap();
        assert!(s.contains(r#"stroke-dasharray="6 4""#));
        assert!(scale_factor < 0.8);
    }

    #[test]
    fn skips_white_knockout_emblems_and_preserves_white_halos() {
        let logo = br##"<svg xmlns="http://www.w3.org/2000/svg" width="91pt" height="89pt" viewBox="0 0 91 89">
            <path fill="#000" d="M10 10H80V80H10Z"/>
            <path fill="none" stroke="#fff" stroke-width="8.2203" d="M20 45H70"/>
        </svg>"##;
        assert_eq!(
            calibrate_svg_for_paper(logo, 25.5, 24.9, TARGET_PAPER_STROKE_PT),
            StrokeCalibrationOutcome::Skipped("no_geometric_stroke")
        );

        let mixed = br##"<svg xmlns="http://www.w3.org/2000/svg" width="200pt" height="100pt" viewBox="0 0 200 100">
            <path fill="none" stroke="#fff" stroke-width="4.5" d="M10 50H190"/>
            <path fill="none" stroke="#000" stroke-width="1.6" d="M10 90L100 10 190 90Z"/>
        </svg>"##;
        let out = calibrate_svg_for_paper(mixed, 40.0, 20.0, TARGET_PAPER_STROKE_PT);
        let StrokeCalibrationOutcome::Calibrated { bytes, .. } = out else {
            panic!("expected calibrated");
        };
        let s = std::str::from_utf8(&bytes).unwrap();
        assert!(s.contains(r##"stroke="#fff" stroke-width="4.5""##), "white halo must stay unscaled: {s}");
    }

    #[test]
    fn supports_group_inherited_and_implicit_default_strokes() {
        let grouped = br##"<svg xmlns="http://www.w3.org/2000/svg" width="200pt" height="100pt" viewBox="0 0 200 100">
            <g stroke="#000" stroke-width="1.6" fill="none">
                <path d="M10 90L100 10 190 90Z"/>
                <path stroke="#fff" d="M50 50H150"/>
            </g>
        </svg>"##;
        let out = calibrate_svg_for_paper(grouped, 40.0, 20.0, TARGET_PAPER_STROKE_PT);
        let StrokeCalibrationOutcome::Calibrated { bytes, .. } = out else {
            panic!("expected calibrated");
        };
        let after = measure_primary_stroke(&bytes).unwrap();
        let paper_pt = after.primary_stroke_width * (40.0 * MM_TO_PT / 200.0);
        assert!((paper_pt - TARGET_PAPER_STROKE_PT).abs() < 0.002);
        // White child inside scaled <g> preserved explicit unscaled 1.6
        let s = std::str::from_utf8(&bytes).unwrap();
        assert!(s.contains(r##"stroke="#fff" d="M50 50H150" stroke-width="1.6""##), "got {s}");

        let implicit = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 500 350">
            <path d="M10 300L200 20 490 300Z" fill="none" stroke="black"/>
        </svg>"##;
        let out2 = calibrate_svg_for_px(implicit, 457.0, 320.0, TARGET_CLASSROOM_STROKE_PX);
        let StrokeCalibrationOutcome::Calibrated { bytes: b2, .. } = out2 else {
            panic!("expected implicit calibrated, got {out2:?}");
        };
        let after2 = measure_primary_stroke(&b2).unwrap();
        let px = after2.primary_stroke_width * ((457.0_f64 / 500.0) * (320.0_f64 / 350.0)).sqrt();
        assert!((px - TARGET_CLASSROOM_STROKE_PX).abs() < 0.01, "got {px}");
    }

    #[test]
    fn skips_non_uniform_non_scaling_style_and_body_panels() {
        let non_uni = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><g transform="scale(2,1)"><path stroke="#000" stroke-width="1.5" d="M0 0L50 50"/></g></svg>"##;
        assert_eq!(
            calibrate_svg_for_paper(non_uni, 34.0, 34.0, TARGET_PAPER_STROKE_PT),
            StrokeCalibrationOutcome::Skipped("non_uniform_transform")
        );

        let non_scaling = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><path stroke="#000" stroke-width="1.5" vector-effect="non-scaling-stroke" d="M0 0L80 80"/></svg>"##;
        assert_eq!(
            calibrate_svg_for_paper(non_scaling, 34.0, 34.0, TARGET_PAPER_STROKE_PT),
            StrokeCalibrationOutcome::Skipped("non_scaling_stroke")
        );

        let body_panel = br##"<svg xmlns="http://www.w3.org/2000/svg" data-body-font-size="10.5" viewBox="0 0 500 100"><path stroke="#000" stroke-width="1.5" d="M0 0L80 80"/></svg>"##;
        assert_eq!(
            calibrate_svg_for_paper(body_panel, 175.0, 35.0, TARGET_PAPER_STROKE_PT),
            StrokeCalibrationOutcome::Skipped("body_text_panel")
        );

        let styled = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><style>.m{stroke:#000;stroke-width:1.5}</style><path class="m" d="M0 0L80 80"/></svg>"##;
        assert_eq!(
            calibrate_svg_for_paper(styled, 34.0, 34.0, TARGET_PAPER_STROKE_PT),
            StrokeCalibrationOutcome::Skipped("style_stroke_width")
        );
    }

    #[test]
    fn same_svg_at_two_print_widths_produces_identical_paper_stroke_and_identity_independent() {
        let a = br##"<svg id="fig-a" xmlns="http://www.w3.org/2000/svg" width="180pt" height="120pt" viewBox="0 0 180 120"><path fill="none" stroke="#000" stroke-width="1.2" d="M10 100L90 10 170 100Z"/></svg>"##;
        let b = br##"<svg id="renamed-q99" xmlns="http://www.w3.org/2000/svg" width="180pt" height="120pt" viewBox="0 0 180 120"><path fill="none" stroke="#000" stroke-width="1.2" d="M10 100L90 10 170 100Z"/></svg>"##;
        let StrokeCalibrationOutcome::Calibrated { bytes: small, .. } =
            calibrate_svg_for_paper(a, 29.0, 19.333, TARGET_PAPER_STROKE_PT)
        else {
            panic!("small");
        };
        let StrokeCalibrationOutcome::Calibrated { bytes: large, .. } =
            calibrate_svg_for_paper(a, 54.0, 36.0, TARGET_PAPER_STROKE_PT)
        else {
            panic!("large");
        };
        let StrokeCalibrationOutcome::Calibrated { bytes: renamed, .. } =
            calibrate_svg_for_paper(b, 54.0, 36.0, TARGET_PAPER_STROKE_PT)
        else {
            panic!("renamed");
        };
        let pt_small = measure_primary_stroke(&small).unwrap().primary_stroke_width * (29.0 * MM_TO_PT / 180.0);
        let pt_large = measure_primary_stroke(&large).unwrap().primary_stroke_width * (54.0 * MM_TO_PT / 180.0);
        let pt_renamed = measure_primary_stroke(&renamed).unwrap().primary_stroke_width * (54.0 * MM_TO_PT / 180.0);
        assert!((pt_small - TARGET_PAPER_STROKE_PT).abs() < 0.002);
        assert!((pt_large - TARGET_PAPER_STROKE_PT).abs() < 0.002);
        assert!((pt_large - pt_renamed).abs() < 1e-6);
    }

    #[test]
    fn deadband_returns_unchanged_and_thickening_protects_tight_dashes() {
        // Already 0.700pt at 40mm × 20mm (scale = 0.566929 -> sw = 1.2347)
        let exact = triangle_svg(200.0, 100.0, "1.235");
        assert_eq!(
            calibrate_svg_for_paper(&exact, 40.0, 20.0, TARGET_PAPER_STROKE_PT),
            StrokeCalibrationOutcome::Unchanged
        );

        // Hairline dashed figure thickened ~2x with tight gap 1.5 -> must expand dasharray
        let dashed = br##"<svg xmlns="http://www.w3.org/2000/svg" width="200pt" height="100pt" viewBox="0 0 200 100">
            <path fill="none" stroke="#000" stroke-width="0.6" d="M10 90L100 10 190 90Z"/>
            <path fill="none" stroke="#000" stroke-width="0.6" stroke-dasharray="2.5 1.5" d="M100 10V90"/>
        </svg>"##;
        let StrokeCalibrationOutcome::Calibrated { bytes, .. } =
            calibrate_svg_for_paper(dashed, 40.0, 20.0, TARGET_PAPER_STROKE_PT)
        else {
            panic!("expected calibrated");
        };
        let s = std::str::from_utf8(&bytes).unwrap();
        assert!(!s.contains(r#"stroke-dasharray="2.5 1.5""#), "tight dash gap should expand: {s}");
    }
}
