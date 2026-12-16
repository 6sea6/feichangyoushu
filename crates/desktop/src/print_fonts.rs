//! DirectWrite measurements and character fallback using only six named families.
use math_bank_core::{
    CoreError,
    export_tree::{Node, Tree},
};
use math_bank_render::{ExportFonts, FontFace, Math};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
    time::SystemTime,
};
use windows::{
    Win32::Graphics::DirectWrite::{
        DWRITE_FONT_METRICS, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_ITALIC,
        DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_NORMAL,
        DWRITE_TEXT_METRICS, DWRITE_WORD_WRAPPING_NO_WRAP, IDWriteFactory, IDWriteFont,
        IDWriteFontCollection, IDWriteTextFormat,
    },
    core::{BOOL, PCWSTR},
};

struct SendSync<T>(T);
// SAFETY: DirectWrite factory, font collection, font, and text-format COM interfaces
// are free-threaded / thread-safe read-only resources after initialization.
unsafe impl<T> Send for SendSync<T> {}
unsafe impl<T> Sync for SendSync<T> {}
impl<T: Clone> Clone for SendSync<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

fn invalid(error: impl std::fmt::Display) -> CoreError {
    CoreError::InvalidInput(format!("导出字体：{error}"))
}
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
fn chinese(character: char) -> bool {
    matches!(character as u32,0x2e80..=0x9fff|0xf900..=0xfaff|0xff00..=0xffef|0x20000..=0x323af)
}
fn han_ideograph(character: char) -> bool {
    matches!(character as u32,0x3400..=0x4dbf|0x4e00..=0x9fff|0xf900..=0xfaff|0x20000..=0x323af)
}
fn circled_number(character: char) -> bool {
    ('①'..='⑳').contains(&character)
}

#[derive(Clone)]
struct Face {
    family: &'static str,
    family_wide: Arc<[u16]>,
    is_private: bool,
    collection: SendSync<IDWriteFontCollection>,
    font: SendSync<IDWriteFont>,
    descent_per_em: Option<f64>,
    head_signature_bytes: Option<Arc<[u8]>>,
}

fn compute_head_signature_bytes(family_name: &'static str, font: &IDWriteFont) -> Option<Arc<[u8]>> {
    let mut out = Vec::with_capacity(256);
    out.extend_from_slice(family_name.as_bytes());
    for weight in [DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_BOLD] {
        for style in [DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STYLE_ITALIC] {
            let matched = unsafe {
                font.GetFontFamily()
                    .ok()?
                    .GetFirstMatchingFont(weight, DWRITE_FONT_STRETCH_NORMAL, style)
                    .ok()?
            };
            let face = unsafe { matched.CreateFontFace().ok()? };
            let mut data = std::ptr::null_mut();
            let mut size = 0;
            let mut context = std::ptr::null_mut();
            let mut exists = BOOL::default();
            unsafe {
                face.TryGetFontTable(
                    u32::from_le_bytes(*b"head"),
                    &mut data,
                    &mut size,
                    &mut context,
                    &mut exists,
                )
                .ok()?;
            }
            let valid = exists.as_bool() && !data.is_null() && (54..=65536).contains(&size);
            if valid {
                out.extend_from_slice(unsafe {
                    std::slice::from_raw_parts(data.cast::<u8>(), size as usize)
                });
            }
            if !context.is_null() {
                unsafe {
                    face.ReleaseFontTable(context);
                }
            }
            if !valid {
                return None;
            }
        }
    }
    Some(Arc::from(out))
}

fn family(
    collection: &IDWriteFontCollection,
    name: &'static str,
    is_private: bool,
) -> Result<Option<Face>, CoreError> {
    let mut index = 0;
    let mut exists = BOOL::default();
    let name_wide: Arc<[u16]> = Arc::from(wide(name));
    unsafe {
        collection
            .FindFamilyName(PCWSTR(name_wide.as_ptr()), &mut index, &mut exists)
            .map_err(invalid)?;
        if !exists.as_bool() {
            return Ok(None);
        }
        let font = collection
            .GetFontFamily(index)
            .map_err(invalid)?
            .GetFirstMatchingFont(
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
            )
            .map_err(invalid)?;
        let mut vertical = DWRITE_FONT_METRICS::default();
        font.GetMetrics(&mut vertical);
        let descent_per_em = (vertical.designUnitsPerEm != 0).then(|| {
            f64::from(vertical.descent) / f64::from(vertical.designUnitsPerEm)
        });
        let head_signature_bytes = compute_head_signature_bytes(name, &font);
        Ok(Some(Face {
            family: name,
            family_wide: name_wide,
            is_private,
            collection: SendSync(collection.clone()),
            font: SendSync(font),
            descent_per_em,
            head_signature_bytes,
        }))
    }
}

fn covers(face: &Face, character: char) -> bool {
    unsafe {
        face.font
            .0
            .HasCharacter(character as u32)
            .is_ok_and(|value| value.as_bool())
    }
}

type FormatKey = (&'static str, bool, bool, bool, u32);
type CharKey = (&'static str, bool, bool, bool, u64, bool, char);
type RunKey = (&'static str, bool, bool, bool, u64, bool, String);

#[derive(Default)]
struct MeasureCache {
    formats: HashMap<FormatKey, SendSync<IDWriteTextFormat>>,
    chars: HashMap<CharKey, Option<(f64, f64)>>,
    runs: HashMap<RunKey, Option<(f64, f64)>>,
}

struct SharedFontAssets {
    factory: SendSync<IDWriteFactory>,
    primary: Vec<Face>,
    fallback: Vec<(Face, Arc<FontFace>)>,
    base_fonts: ExportFonts,
    svg_key:[u8;32],
    svg_fonts: Arc<[Vec<u8>]>,
    circled_ok: bool,
    locale_zh_cn: Arc<[u16]>,
    measure_cache: Mutex<MeasureCache>,
}

type AssetKey = (PathBuf, [(u64, Option<SystemTime>); 3]);

fn bundled_meta_key(directory: &Path) -> Option<AssetKey> {
    let files = [
        "noto-serif-sc/NotoSerifSC-Regular.otf",
        "liberation-serif/LiberationSerif-Regular.ttf",
        "stix-two-math/STIXTwoMath-Regular.otf",
    ];
    let mut metas = [(0u64, None); 3];
    for (slot, rel) in metas.iter_mut().zip(files) {
        let meta = std::fs::metadata(directory.join(rel)).ok()?;
        *slot = (meta.len(), meta.modified().ok());
    }
    Some((directory.to_path_buf(), metas))
}

fn load_shared_assets(directory: &Path) -> Result<Arc<SharedFontAssets>, CoreError> {
    static CACHE: OnceLock<Mutex<HashMap<AssetKey, Arc<SharedFontAssets>>>> = OnceLock::new();
    let key = bundled_meta_key(directory);
    if let Some(ref k) = key {
        let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
        if let Some(found) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(k).cloned() {
            return Ok(found);
        }
    }

    let (factory, private, _) = crate::font_probe::private_fonts(directory).map_err(invalid)?;
    let mut system = None;
    unsafe {
        factory
            .GetSystemFontCollection(&mut system, false)
            .map_err(invalid)?;
    }
    let system = system.ok_or_else(|| invalid("系统字体集合不可用"))?;
    let bundled = ExportFonts::bundled(directory).map_err(invalid)?;
    let mut fallback = vec![];
    for face in [bundled.chinese, bundled.latin, bundled.math] {
        let measured =
            family(&private, face.family, true)?.ok_or_else(|| invalid("固定备用字体未加载"))?;
        fallback.push((measured, Arc::new(face)));
    }
    let mut primary = vec![];
    let mut missing = vec![];
    for (index, name) in ["宋体", "Times New Roman", "Cambria Math"]
        .into_iter()
        .enumerate()
    {
        let selected = family(&system, name, false)?;
        missing.push(selected.is_none());
        primary.push(selected.unwrap_or_else(|| fallback[index].0.clone()));
    }
    let base_fonts = ExportFonts::with_fallbacks(directory, missing[0], missing[1], missing[2])
        .map_err(invalid)?;

    let mut svg_fonts_vec: Vec<Vec<u8>> = fallback
        .iter()
        .filter_map(|(_, face)| face.data.clone())
        .collect();
    // Source-panel replacement numbers must use the same real regular/bold
    // Times faces as editable print numbers. Fonts remain local; only the
    // derived picture's outlines enter Word/PDF.
    if primary[1].family == "Times New Roman" {
        if let Some(windows) = std::env::var_os("WINDIR") {
            for name in ["times.ttf", "timesbd.ttf"] {
                if let Ok(bytes) = std::fs::read(PathBuf::from(&windows).join("Fonts").join(name)) {
                    svg_fonts_vec.push(bytes);
                }
            }
        }
    }
    let circled_ok = ('①'..='⑳').all(|c| covers(&fallback[2].0, c));
    let shared = Arc::new(SharedFontAssets {
        factory: SendSync(factory),
        primary,
        fallback,
        base_fonts,
        svg_key:crate::export_service::font_set_key(&svg_fonts_vec),
        svg_fonts: Arc::from(svg_fonts_vec),
        circled_ok,
        locale_zh_cn: Arc::from(wide("zh-CN")),
        measure_cache: Mutex::new(MeasureCache::default()),
    });
    if let Some(k) = key {
        let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
        cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(k, shared.clone());
    }
    Ok(shared)
}

pub(crate) struct PrintFonts {
    shared: Arc<SharedFontAssets>,
    primary: Vec<Face>,
    fallback: Vec<(Face, Arc<FontFace>)>,
    covered_primary: [HashSet<char>; 3],
    pub fonts: ExportFonts,
}

impl PrintFonts {
    /// The OpenType head table includes the full-font checksum adjustment and
    /// revision. Use real selected faces (including styles), not family names,
    /// to invalidate layout results after a font installation/update.
    pub fn layout_signature(&self) -> Option<String> {
        use sha2::{Digest, Sha256};
        let mut hash = Sha256::new();
        for base in self
            .primary
            .iter()
            .chain(self.fallback.iter().map(|(face, _)| face))
        {
            hash.update(base.head_signature_bytes.as_deref()?);
        }
        for (character, face) in &self.fonts.glyph_fallbacks {
            hash.update((*character as u32).to_le_bytes());
            hash.update(face.family.as_bytes());
        }
        Some(hex::encode(hash.finalize()))
    }

    pub fn svg_key(&self)->[u8;32]{self.shared.svg_key}
    pub fn svg_fonts_shared(&self) -> Arc<[Vec<u8>]> {
        self.shared.svg_fonts.clone()
    }

    #[allow(dead_code)]
    pub fn svg_fonts(&self) -> Vec<Vec<u8>> {
        self.shared.svg_fonts.to_vec()
    }

    pub fn new(directory: &Path) -> Result<Self, CoreError> {
        let shared = load_shared_assets(directory)?;
        Ok(Self {
            primary: shared.primary.clone(),
            fallback: shared.fallback.clone(),
            fonts: shared.base_fonts.clone(),
            covered_primary: std::array::from_fn(|_| HashSet::new()),
            shared,
        })
    }

    pub fn check_text(&mut self, text: &str, math: bool) -> Result<(), CoreError> {
        for character in text.chars().filter(|character| !character.is_whitespace()) {
            let relation = math_bank_render::relation_glyph(character);
            let character = relation.unwrap_or(character);
            if self.fonts.glyph_fallbacks.contains_key(&character) {
                continue;
            }
            let circled = circled_number(character);
            if circled {
                // The dedicated math face has the complete 1-20 family and
                // compact typographic leading. The CJK fallback's large line
                // box otherwise expands every numbered prose paragraph.
                let (face, data) = &self.fallback[2];
                let ok = if Arc::ptr_eq(&data, &self.shared.fallback[2].1) {
                    self.shared.circled_ok
                } else {
                    ('①'..='⑳').all(|c| covers(face, c))
                };
                if !ok {
                    return Err(invalid("圈号字体未覆盖完整编号族"));
                }
                self.fonts.glyph_fallbacks.insert(character, data.clone());
                continue;
            }
            let index = if relation.is_some() || han_ideograph(character) {
                0
            } else if math {
                2
            } else if chinese(character) {
                0
            } else {
                1
            };
            if self.covered_primary[index].contains(&character) {
                continue;
            }
            if covers(&self.primary[index], character) {
                self.covered_primary[index].insert(character);
                continue;
            }
            if math && chinese(character) && index != 0 {
                if self.covered_primary[0].contains(&character) {
                    continue;
                }
                if covers(&self.primary[0], character) {
                    self.covered_primary[0].insert(character);
                    continue;
                }
            }
            let order = if relation.is_some() || han_ideograph(character) {
                [0, 1, 2]
            } else if math {
                if chinese(character) {
                    [0, 2, 1]
                } else {
                    [2, 1, 0]
                }
            } else if chinese(character) {
                [0, 1, 2]
            } else {
                [1, 2, 0]
            };
            let found = order
                .into_iter()
                .find_map(|index| {
                    let (face, data) = &self.fallback[index];
                    if covers(face, character) {
                        Some(data.clone())
                    } else {
                        None
                    }
                })
                .ok_or_else(|| {
                    invalid(format!(
                        "没有可用字形：U+{:04X}（{character}）",
                        character as u32
                    ))
                })?;
            self.fonts.glyph_fallbacks.insert(character, found);
        }
        Ok(())
    }

    pub fn check_html(&mut self, html: &str) -> Result<(), CoreError> {
        fn visit(fonts: &mut PrintFonts, tree: &Tree, math: bool) -> Result<(), CoreError> {
            match tree {
                Tree::Text(text) => fonts.check_text(text, math),
                Tree::Element(node) => {
                    if math_bank_core::export_tree::SKIP_TAGS.contains(&node.tag.as_str()) {
                        return Ok(());
                    }
                    let math = math || node.tag == "math";
                    for child in &node.children {
                        visit(fonts, child, math)?;
                    }
                    Ok(())
                }
            }
        }
        visit(
            self,
            &math_bank_core::export_tree::parse(html).into(),
            false,
        )
    }

    #[inline]
    fn selected(&self, character: char, math: bool) -> &Face {
        if circled_number(character) {
            return &self.fallback[2].0;
        }
        if let Some(fallback) = self.fonts.glyph_fallbacks.get(&character) {
            if let Some((face, _)) = self
                .fallback
                .iter()
                .find(|(face, _)| face.family == fallback.family)
            {
                return face;
            }
        }
        let primary = if math_bank_render::relation_glyph(character).is_some() || han_ideograph(character) {
            0
        } else if math {
            if chinese(character)
                && !self.covered_primary[2].contains(&character)
                && (self.covered_primary[0].contains(&character)
                    || (!covers(&self.primary[2], character) && covers(&self.primary[0], character)))
            {
                0
            } else {
                2
            }
        } else if chinese(character) {
            0
        } else {
            1
        };
        &self.primary[primary]
    }

    fn measure_utf16_slice(
        &self,
        cache: &mut MeasureCache,
        face: &Face,
        utf16: &[u16],
        font: f64,
        baseline: bool,
        bold: bool,
        italic: bool,
    ) -> Option<(f64, f64)> {
        let dip = (font * 96. / 72.) as f32;
        let fmt_key: FormatKey = (face.family, face.is_private, bold, italic, dip.to_bits());
        let format = if let Some(existing) = cache.formats.get(&fmt_key) {
            existing.0.clone()
        } else {
            let created = unsafe {
                self.shared
                    .factory
                    .0
                    .CreateTextFormat(
                        PCWSTR(face.family_wide.as_ptr()),
                        &face.collection.0,
                        if bold {
                            DWRITE_FONT_WEIGHT_BOLD
                        } else {
                            DWRITE_FONT_WEIGHT_NORMAL
                        },
                        if italic {
                            DWRITE_FONT_STYLE_ITALIC
                        } else {
                            DWRITE_FONT_STYLE_NORMAL
                        },
                        DWRITE_FONT_STRETCH_NORMAL,
                        dip,
                        PCWSTR(self.shared.locale_zh_cn.as_ptr()),
                    )
                    .ok()?
            };
            unsafe {
                created.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP).ok()?;
            }
            if cache.formats.len() >= 4096 {
                cache.formats.clear();
            }
            cache.formats.insert(fmt_key, SendSync(created.clone()));
            created
        };
        let layout = unsafe {
            self.shared
                .factory
                .0
                .CreateTextLayout(utf16, &format, 1e7, 1e7)
                .ok()?
        };
        let mut metrics = DWRITE_TEXT_METRICS::default();
        unsafe {
            layout.GetMetrics(&mut metrics).ok()?;
        }
        if metrics.lineCount > 1 {
            return None;
        }
        let w = f64::from(metrics.widthIncludingTrailingWhitespace) * 72. / 96.;
        // Office readers may reserve a baseline descent outside the natural
        // text box. Budget it from this face's real metrics on every line,
        // rather than hiding accumulated leading in a page-wide constant.
        let descent = if baseline {
            face.descent_per_em? * font
        } else {
            0.
        };
        let h = f64::from(metrics.height) * 72. / 96. + descent;
        if w.is_finite() && h.is_finite() {
            Some((w, h))
        } else {
            None
        }
    }

    fn char_box(
        &self,
        ch: char,
        font: f64,
        math: bool,
        baseline: bool,
        bold: bool,
        italic: bool,
    ) -> Option<(f64, f64)> {
        if !font.is_finite() || font <= 0. {
            return None;
        }
        let relation = math_bank_render::relation_glyph(ch);
        let ch = relation.unwrap_or(ch);
        let italic = italic && relation.is_none();
        let face = self.selected(ch, math);
        let key: CharKey = (
            face.family,
            face.is_private,
            bold,
            italic,
            font.to_bits(),
            baseline,
            ch,
        );
        let mut cache = self
            .shared
            .measure_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if let Some(&cached) = cache.chars.get(&key) {
            return cached;
        }
        let mut buf = [0u16; 2];
        let utf16 = ch.encode_utf16(&mut buf);
        let measured =
            self.measure_utf16_slice(&mut cache, face, utf16, font, baseline, bold, italic);
        if cache.chars.len() >= 65536 {
            cache.chars.clear();
        }
        cache.chars.insert(key, measured);
        measured
    }

    fn text_box(&self, text: &str, font: f64, math: bool, baseline: bool) -> Option<(f64, f64)> {
        self.styled_text_box(text, font, math, baseline, false, false)
    }

    fn styled_text_box(
        &self,
        text: &str,
        font: f64,
        math: bool,
        baseline: bool,
        bold: bool,
        italic: bool,
    ) -> Option<(f64, f64)> {
        if text.is_empty() {
            return Some((0., 0.));
        }
        if !font.is_finite() || font <= 0. {
            return None;
        }
        let mut chars = text.chars();
        if let Some(only) = chars.next() {
            if chars.next().is_none() {
                return self.char_box(only, font, math, baseline, bold, italic);
            }
        }
        let mut runs = Vec::<(&Face, bool, String)>::new();
        for character in text.chars() {
            let relation = math_bank_render::relation_glyph(character);
            let character = relation.unwrap_or(character);
            let italic = italic && relation.is_none();
            let face = self.selected(character, math);
            if let Some((_, _, run_text)) = runs
                .last_mut()
                .filter(|(previous, previous_italic, _)| previous.family == face.family && previous.is_private == face.is_private && *previous_italic == italic)
            {
                run_text.push(character);
            } else {
                runs.push((face, italic, character.to_string()));
            }
        }
        let mut width = 0.;
        let mut height = 0f64;
        let mut cache = self
            .shared
            .measure_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        for (face, italic, run_text) in runs {
            let key: RunKey = (
                face.family,
                face.is_private,
                bold,
                italic,
                font.to_bits(),
                baseline,
                run_text,
            );
            let measured = if let Some(&cached) = cache.runs.get(&key) {
                cached
            } else {
                let utf16: Vec<u16> = key.6.encode_utf16().collect();
                let val = self.measure_utf16_slice(
                    &mut cache,
                    face,
                    &utf16,
                    font,
                    baseline,
                    bold,
                    italic,
                );
                if cache.runs.len() >= 65536 {
                    cache.runs.clear();
                }
                cache.runs.insert(key, val);
                val
            };
            let (w, h) = measured?;
            width += w;
            height = height.max(h);
        }
        if width.is_finite() && height.is_finite() {
            Some((width, height))
        } else {
            None
        }
    }

    fn width(&self, text: &str, font: f64, math: bool) -> Option<f64> {
        self.text_box(text, font, math, false).map(|value| value.0)
    }
    pub fn text_width(&self, text: &str, font: f64) -> Option<f64> {
        self.width(text, font, false)
    }
    pub fn styled_text_width(&self, text: &str, font: f64, bold: bool, italic: bool) -> Option<f64> {
        self.styled_text_box(text, font, false, false, bold, italic)
            .map(|s| s.0)
    }
    pub fn char_width(&self, ch: char, font: f64, bold: bool, italic: bool) -> Option<f64> {
        self.char_box(ch, font, false, false, bold, italic)
            .map(|s| s.0)
    }
    pub fn text_height(&self, text: &str, font: f64) -> Option<f64> {
        self.text_box(text, font, false, false).map(|value| value.1)
    }
    pub fn text_height_with_baseline(&self, text: &str, font: f64) -> Option<f64> {
        self.text_box(text, font, false, true).map(|value| value.1)
    }
    pub fn char_height(&self, ch: char, font: f64, baseline: bool) -> Option<f64> {
        self.char_box(ch, font, false, baseline, false, false)
            .map(|s| s.1)
    }
    /// Conservative physical estimate of the same editable formula tree. Font
    /// advances are DirectWrite; unsupported structures earn no space credit.
    pub fn math_size(&self, node: &Node, font: f64) -> Option<(f64, f64)> {
        self.measure_math_with_mode(
            &math_bank_render::parse_mathml(&node.serialize()).ok()?,
            font,
            false,
            false,
        )
    }
    pub fn office_math_size(&self, node: &Node, font: f64) -> Option<(f64, f64)> {
        self.measure_math_with_mode(
            &math_bank_render::parse_mathml(&node.serialize()).ok()?,
            font,
            true,
            false,
        )
    }
    pub fn office_inline_math_size(&self, node: &Node, font: f64) -> Option<(f64, f64)> {
        let math = math_bank_render::parse_mathml(&node.serialize()).ok()?;
        let mut root = &math;
        while let Math::Row { children } = root {
            if children.len() != 1 {
                break;
            }
            root = &children[0];
        }
        if let Math::Token {
            text,
            role: math_bank_render::MathTokenKind::Operator,
            ..
        } = root
        {
            // An isolated run has no internal operands. Surrounding text runs
            // already carry its explicit spacing in the saved DOCX.
            return Some((self.width(text, font, true)?, font * 1.2));
        }
        self.measure_math_with_mode(&math, font, true, true)
    }
    #[cfg(test)]
    fn measure_math(&self, math: &Math, font: f64, office: bool) -> Option<(f64, f64)> {
        self.measure_math_with_mode(math, font, office, false)
    }
    fn measure_math_with_mode(
        &self,
        math: &Math,
        font: f64,
        office: bool,
        inline_office: bool,
    ) -> Option<(f64, f64)> {
        let row = |children: &[Math]| -> Option<(f64, f64)> {
            let mut result = (0.0_f64, font);
            for child in children {
                let (width, height) =
                    self.measure_math_with_mode(child, font, office, inline_office)?;
                result.0 += width;
                result.1 = result.1.max(height);
            }
            Some(result)
        };
        Some(match math {
            Math::Token { text, role, .. } => {
                // MathML/OMML operators include mathematical side spacing in
                // addition to their glyph advance. Omitting it makes a long
                // option look narrow enough for a column which cannot hold it.
                let spacing = if *role == math_bank_render::MathTokenKind::Operator {
                    match text.as_str() {
                        "=" | "<" | ">" | "≤" | "≥" | "≠" | "≌" | "≅" | "∥" | "⊥" => 10. / 18.,
                        "+" | "−" | "-" | "×" | "÷" | "·" | "±" => 8. / 18.,
                        "," | ";" => 4. / 18.,
                        _ => 0.,
                    }
                } else {
                    0.
                };
                (self.width(text, font, true)? + spacing * font, font * 1.2)
            }
            Math::Row { children } => row(children)?,
            Math::Space { em } => (font * em, font),
            Math::Fraction {
                numerator,
                denominator,
            } => {
                let a =
                    self.measure_math_with_mode(numerator, font * 0.9, office, inline_office)?;
                let b =
                    self.measure_math_with_mode(denominator, font * 0.9, office, inline_office)?;
                // Inline Office fractions use script-size numerator and denominator.
                // Keep the conservative width, and retain the full budget for tall children,
                // while single-layer inline fractions containing scripts compress to script height.
                let simple = a.1.max(b.1) <= font * 0.9 * 1.2;
                let height = if office && simple {
                    font * (2. * 0.7 * 1.2 + 0.15)
                } else if inline_office
                    && !has_nested_vertical_math(numerator)
                    && !has_nested_vertical_math(denominator)
                {
                    let a_inline = self.measure_math_with_mode(numerator, font * 0.7, true, true)?;
                    let b_inline =
                        self.measure_math_with_mode(denominator, font * 0.7, true, true)?;
                    a_inline.1 + b_inline.1 + font * 0.25
                } else {
                    a.1 + b.1 + font * 0.35
                };
                (a.0.max(b.0) + font * 0.4, height)
            }
            Math::Radical { value, degree } => {
                let size = self.measure_math_with_mode(value, font, office, inline_office)?;
                let degree = degree
                    .as_ref()
                    .map(|degree| self.measure_math_with_mode(degree, font * 0.6, office, inline_office))
                    .transpose_option()?;
                // Cambria Math / Word OMML radicals wrapping a tall vertical structure
                // (e.g. `√(a/b)`) add extra vinculum and clearance beyond a flat radical (`√2`).
                let rad_extra_h = if office && size.1 > font * 1.5 {
                    font * 0.36
                } else {
                    font * 0.2
                };
                (
                    size.0 + font * 0.7 + degree.map(|size| size.0 * 0.5).unwrap_or(0.),
                    size.1 + rad_extra_h,
                )
            }
            Math::Script {
                base,
                subscript,
                superscript,
            } => {
                let trailing_plain_token = matches!(
                    base.as_ref(),
                    Math::Row { children } if matches!(children.last(), Some(Math::Token { .. }))
                );
                let has_script = subscript.is_some() || superscript.is_some();
                let base = self.measure_math_with_mode(base, font, office, inline_office)?;
                let mut extra = (0.0_f64, 0.0_f64);
                for value in [subscript, superscript].into_iter().flatten() {
                    let size =
                        self.measure_math_with_mode(value, font * 0.7, office, inline_office)?;
                    extra.0 = extra.0.max(size.0);
                    extra.1 += size.1 * 0.6;
                }
                let height = if inline_office && base.1 > font * 1.35 && trailing_plain_token {
                    base.1 + extra.1 * 0.25
                } else {
                    base.1 + extra.1
                };
                // MathML/OMML scripts carry italic-overhang and post-script sidebearing
                // advance in Cambria Math / MathJax beyond `base + 0.7 * script`.
                let script_gap = if has_script { font * 0.12 } else { 0.0 };
                (base.0 + extra.0 + script_gap, height)
            }
            Math::Fenced {
                children,
                open,
                close,
                separator,
            } => {
                let size = row(children)?;
                (
                    size.0
                        + self.width(open, font, true)?
                        + self.width(close, font, true)?
                        + self.width(separator, font, true)?
                            * children.len().saturating_sub(1) as f64,
                    size.1,
                )
            }
            Math::Matrix { rows, .. } => {
                let mut widths = vec![0.0_f64; rows.first()?.len()];
                let mut height = 0.;
                for row in rows {
                    let mut largest = font;
                    for (index, cell) in row.iter().enumerate() {
                        let size =
                            self.measure_math_with_mode(cell, font, office, inline_office)?;
                        widths[index] = widths[index].max(size.0);
                        largest = largest.max(size.1);
                    }
                    // An OMML matrix with the default single row spacing uses
                    // one em for a plain row. Complex rows retain their box height.
                    height += if office {
                        if largest <= font * 1.2 { font } else { largest }
                    } else {
                        largest + font * 0.4
                    };
                }
                (
                    widths.iter().sum::<f64>() + font * 0.8 * widths.len().saturating_sub(1) as f64,
                    height,
                )
            }
            Math::Bar { value, .. } | Math::Accent { value, .. } => {
                let size = self.measure_math_with_mode(value, font, office, inline_office)?;
                (size.0, size.1 + font * 0.2)
            }
            Math::Limit { value, label, .. } => {
                let base = self.measure_math_with_mode(value, font, office, inline_office)?;
                let annotation =
                    self.measure_math_with_mode(label, font * 0.75, office, inline_office)?;
                (base.0.max(annotation.0), base.1 + annotation.1 + font * 0.2)
            }
        })
    }
}

fn has_nested_vertical_math(math: &Math) -> bool {
    match math {
        Math::Fraction { .. } | Math::Matrix { .. } | Math::Limit { .. } => true,
        Math::Row { children } | Math::Fenced { children, .. } => {
            children.iter().any(has_nested_vertical_math)
        }
        Math::Radical { value, degree } => {
            has_nested_vertical_math(value)
                || degree.as_deref().is_some_and(has_nested_vertical_math)
        }
        Math::Script {
            base,
            subscript,
            superscript,
        } => {
            has_nested_vertical_math(base)
                || subscript.as_deref().is_some_and(has_nested_vertical_math)
                || superscript.as_deref().is_some_and(has_nested_vertical_math)
        }
        Math::Bar { value, .. } | Math::Accent { value, .. } => has_nested_vertical_math(value),
        Math::Token { .. } | Math::Space { .. } => false,
    }
}

trait TransposeOption<T> {
    fn transpose_option(self) -> Option<Option<T>>;
}
impl<T> TransposeOption<T> for Option<Option<T>> {
    fn transpose_option(self) -> Option<Option<T>> {
        match self {
            Some(Some(value)) => Some(Some(value)),
            Some(None) => None,
            None => Some(None),
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn styled_widths_use_the_requested_font_face_without_changing_regular_metrics() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/fonts");
        let fonts = super::PrintFonts::new(&root).unwrap();
        let regular = fonts.text_width("ABCD", 10.5).unwrap();
        let italic = fonts.styled_text_width("ABCD", 10.5, false, true).unwrap();
        let bold = fonts.styled_text_width("ABCD", 10.5, true, false).unwrap();
        assert_eq!(fonts.styled_text_width("ABCD", 10.5, false, false), Some(regular));
        assert!(
            italic < regular,
            "The Times italic capitals in variables have a narrower advance"
        );
        assert!(bold > regular, "The bold face must not reuse the regular measurement");
        assert!((fonts.styled_text_width("ABCD", 21., false, true).unwrap() / italic - 2.).abs() < 1e-6);
        assert_eq!(fonts.styled_text_width("ABCD", f64::NAN, false, true), None);
    }
    #[test]
    fn congruence_measurement_uses_the_canonical_upright_chinese_glyph() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/fonts");
        let mut fonts = super::PrintFonts::new(&root).unwrap();
        let alias = math_bank_core::export_tree::parse("<math><mi>x</mi><mo>≅</mo><mi>y</mi></math>");
        let canonical = math_bank_core::export_tree::parse("<math><mi>x</mi><mo>≌</mo><mi>y</mi></math>");
        for math in [false, true] {
            fonts.check_text("≅≌", math).unwrap();
            assert_eq!(fonts.selected('≌', math).family, fonts.primary[0].family);
        }
        assert_eq!(fonts.char_width('≅', 10.5, false, true), fonts.char_width('≌', 10.5, false, false));
        assert_eq!(fonts.styled_text_width("x≅y", 10.5, false, true), fonts.styled_text_width("x≌y", 10.5, false, true));
        assert_eq!(fonts.math_size(alias.children[0].element().unwrap(), 10.5), fonts.math_size(canonical.children[0].element().unwrap(), 10.5));
    }
    #[test]
    fn circled_number_family_uses_one_face_for_prose_and_math_in_any_order() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/fonts");
        for partial in [false, true] {
            let mut fonts = super::PrintFonts::new(&root).unwrap();
            if partial {
                fonts.primary[0] = fonts.fallback[2].0.clone();
            }
            let labels = ('①'..='⑳').rev().collect::<String>();
            fonts.check_text(&labels, true).unwrap();
            fonts.check_text(&labels, false).unwrap();
            let expected = fonts.selected('①', true).family;
            assert_eq!(expected, "STIX Two Math");
            assert!(fonts.text_height("①", 10.5).unwrap() <= 10.5 * 1.3);
            for c in '①'..='⑳' {
                for math in [false, true] {
                    assert_eq!(fonts.selected(c, math).family, expected);
                }
            }
            fonts.fonts.validate().unwrap();
        }
    }
    #[test]
    fn page_fit_uses_real_vertical_font_metrics() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/fonts");
        let fonts = super::PrintFonts::new(&root).unwrap();
        let height = fonts.text_height("国Ag", 10.5).unwrap();
        assert!(fonts.text_height_with_baseline("国Ag", 10.5).unwrap() > height);
        assert!(height >= 10.5 && height < 31.5);
        assert!((fonts.text_height("国Ag", 21.).unwrap() / height - 2.).abs() < 1e-6);
        assert_eq!(fonts.text_height("Ag", f64::NAN), None);
        println!("Measured CJK/Latin line box: {height:.4}pt before 1.2 line spacing");
    }
    #[test]
    fn formula_measurements_include_operator_spacing() {
        use math_bank_render::{Math, MathStyle, MathTokenKind};
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/fonts");
        let fonts = super::PrintFonts::new(&root).unwrap();
        for (symbol, em) in [
            ("=", 10. / 18.),
            ("+", 8. / 18.),
            ("−", 8. / 18.),
            (",", 4. / 18.),
            (";", 4. / 18.),
            ("(", 0.),
        ] {
            let token = |role| Math::Token {
                text: symbol.into(),
                style: MathStyle::Upright,
                role,
                form: None,
                stretchy: None,
            };
            let plain = fonts.measure_math(&token(MathTokenKind::Text), 10.5, false).unwrap().0;
            let measured = fonts
                .measure_math(&token(MathTokenKind::Operator), 10.5, false)
                .unwrap()
                .0;
            assert!((measured - plain - em * 10.5).abs() < 1e-8);
        }
    }
    #[test]
    fn emitted_office_operator_runs_do_not_repeat_surrounding_text_spacing() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/fonts");
        let fonts = super::PrintFonts::new(&root).unwrap();
        let node = |body: &str| {
            math_bank_core::export_tree::parse(&format!("<math>{body}</math>"))
                .children[0]
                .element()
                .unwrap()
                .clone()
        };
        for body in ["<mo>=</mo>", "<mrow><mrow><mo>=</mo></mrow></mrow>"] {
            let value = node(body);
            let emitted = fonts.office_inline_math_size(&value, 10.5).unwrap();
            assert_eq!(emitted.0, fonts.width("=", 10.5, true).unwrap());
            assert!(emitted.0 < fonts.office_math_size(&value, 10.5).unwrap().0);
        }
        for body in [
            "<mi>x</mi><mo>=</mo><mn>3</mn>",
            "<mfrac><mi>x</mi><mn>2</mn></mfrac>",
            "<msup><mi>x</mi><mn>2</mn></msup>",
        ] {
            let value = node(body);
            assert_eq!(
                fonts.office_inline_math_size(&value, 10.5),
                fonts.office_math_size(&value, 10.5)
            );
        }
    }
    #[test]
    fn inline_office_math_uses_its_fraction_and_matrix_heights() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/fonts");
        let fonts = super::PrintFonts::new(&root).unwrap();
        let font = 10.5;
        let fraction = "<mfrac><mi>x</mi><mn>2</mn></mfrac>";
        let matrix = |first: &str| {
            format!("<mtable><mtr><mtd>{first}</mtd></mtr><mtr><mtd><mi>y</mi></mtd></mtr></mtable>")
        };
        let measured = |body: &str| {
            let tree = math_bank_core::export_tree::parse(&format!("<math>{body}</math>"));
            let math = tree.children[0].element().unwrap();
            let office = fonts.office_math_size(math, font).unwrap();
            let pdf = fonts.math_size(math, font).unwrap();
            assert_eq!(office.0, pdf.0);
            assert!(office.1 < pdf.1);
            office.1
        };
        assert!(measured(fraction) > font);
        assert_eq!(measured(&matrix("<mi>x</mi>")), 2. * font);
        assert!(measured(&matrix(fraction)) > 2. * font);
    }
    #[test]
    fn fixed_private_fonts_cover_missing_characters_without_installing_fonts() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/fonts");
        let mut fonts = super::PrintFonts::new(&root).unwrap();
        fonts.check_text("数学xᵢ", false).unwrap();
        fonts.check_text("ᵢ", true).unwrap();
        assert!(fonts.text_width("数学xᵢ", 10.5).unwrap() > 0.);
        assert!(
            fonts
                .math_size(
                    &math_bank_core::export_tree::parse(
                        "<math><mfrac><mi>x</mi><mn>2</mn></mfrac></math>"
                    )
                    .children[0]
                        .element()
                        .unwrap(),
                    10.5
                )
                .unwrap()
                .1
                > 10.5
        );
        fonts.fonts.validate().unwrap();
        assert!(fonts.check_text("\u{10ffff}", false).is_err());
    }
    #[test]
    fn chinese_text_inside_math_uses_primary_chinese_font_without_embedding_noto_fallback() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/fonts");
        let mut a = super::PrintFonts::new(&root).unwrap();
        a.check_html("<p>分子的积作为积的分子。</p><p><math><mfrac><mtext>花种数量</mtext><mtext>撒播面积</mtext></mfrac></math></p>").unwrap();
        let mut b = super::PrintFonts::new(&root).unwrap();
        b.check_html("<p><math><mfrac><mtext>花种数量</mtext><mtext>撒播面积</mtext></mfrac></math></p><p>分子的积作为积的分子。</p>").unwrap();
        for fonts in [&a, &b] {
            assert!(
                !fonts.fonts.glyph_fallbacks.contains_key(&'积'),
                "Standard Han glyphs inside <math> must hit primary Chinese font, not embed Noto Serif SC"
            );
            assert!(
                fonts.fonts.faces().iter().all(|f| f.family != "Noto Serif SC"),
                "Primary-covered CJK in math must not trigger bundled Noto Serif SC embedding"
            );
            assert_eq!(fonts.selected('积', false).family, fonts.fonts.chinese.family);
            assert_eq!(fonts.selected('积', true).family, fonts.fonts.chinese.family);
            assert_eq!(fonts.selected('x', true).family, fonts.fonts.math.family);
        }
    }
    #[test]
    fn inline_office_scripted_fractions_and_tall_base_powers_avoid_display_stacking_inflation() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/fonts");
        let fonts = super::PrintFonts::new(&root).unwrap();
        let font = 10.5;
        let parse = |body: &str| {
            math_bank_core::export_tree::parse(&format!("<math>{body}</math>"))
                .children[0]
                .element()
                .unwrap()
                .clone()
        };

        let simple = parse("<mfrac><mi>x</mi><mn>2</mn></mfrac>");
        let simple_size = fonts.office_inline_math_size(&simple, font).unwrap();

        let scripted_frac = parse("<mfrac><msup><mi>b</mi><mn>2</mn></msup><mrow><mn>4</mn><msup><mi>a</mi><mn>2</mn></msup></mrow></mfrac>");
        let sf_cons = fonts.office_math_size(&scripted_frac, font).unwrap();
        let sf_inline = fonts.office_inline_math_size(&scripted_frac, font).unwrap();
        assert!((sf_inline.0 - sf_cons.0).abs() < 1e-8);
        assert!(
            sf_inline.1 < sf_cons.1 * 0.8 && sf_inline.1 < 28.0,
            "Single-layer scripted inline fraction height should stay compact (inline={:?}, conservative={:?})",
            sf_inline,
            sf_cons
        );
        assert!(sf_inline.1 >= simple_size.1);

        let base_frac = parse("<mfrac><mi>b</mi><mrow><mo>−</mo><mn>2</mn><mi>a</mi></mrow></mfrac>");
        let base_size = fonts.office_inline_math_size(&base_frac, font).unwrap();
        let row_paren_power =
            parse("<msup><mrow><mo>(</mo><mfrac><mi>b</mi><mrow><mo>−</mo><mn>2</mn><mi>a</mi></mrow></mfrac><mo>)</mo></mrow><mn>2</mn></msup>");
        let rp_cons = fonts.office_math_size(&row_paren_power, font).unwrap();
        let rp_inline = fonts.office_inline_math_size(&row_paren_power, font).unwrap();
        assert!((rp_inline.0 - rp_cons.0).abs() < 1e-8);
        assert!(
            rp_inline.1 > base_size.1 && rp_inline.1 < rp_cons.1,
            "Tall-base row shoulder superscript should stay below full conservative stacking (base={:?}, inline={:?}, cons={:?})",
            base_size,
            rp_inline,
            rp_cons
        );

        let fenced_power = parse("<msup><mfenced><mfrac><mi>b</mi><mrow><mo>−</mo><mn>2</mn><mi>a</mi></mrow></mfrac></mfenced><mn>2</mn></msup>");
        let fp_cons = fonts.office_math_size(&fenced_power, font).unwrap();
        let fp_inline = fonts.office_inline_math_size(&fenced_power, font).unwrap();
        assert_eq!(
            fp_inline, fp_cons,
            "Stretchy fenced tall base should retain full conservative stacking height"
        );

        let nested = parse("<mfrac><mn>1</mn><mrow><mn>1</mn><mo>+</mo><mfrac><mn>1</mn><mi>x</mi></mfrac></mrow></mfrac>");
        assert_eq!(
            fonts.office_inline_math_size(&nested, font),
            fonts.office_math_size(&nested, font),
            "Nested vertical fractions must retain full conservative height"
        );
    }

    #[test]
    fn scripts_include_sidebearing_and_office_radical_fractions_include_vinculum_clearance() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/fonts");
        let fonts = super::PrintFonts::new(&root).unwrap();
        let font = 10.5;
        let parse = |body: &str| {
            math_bank_core::export_tree::parse(&format!("<math>{body}</math>"))
                .children[0]
                .element()
                .unwrap()
                .clone()
        };

        let plain_a = parse("<mi>A</mi>");
        let sub_1 = parse("<mn>1</mn>");
        let sub_a1 = parse("<msub><mi>A</mi><mn>1</mn></msub>");
        let w_base = fonts.math_size(&plain_a, font).unwrap().0;
        let w_sub = fonts.math_size(&sub_1, font * 0.7).unwrap().0;
        let w_script = fonts.math_size(&sub_a1, font).unwrap().0;
        assert!(
            w_script > w_base + w_sub + font * 0.10,
            "Script width should include italic/sidebearing gap: script={w_script}, base+sub={}",
            w_base + w_sub
        );

        let rad_frac = parse("<msqrt><mfrac><mn>9</mn><mn>20</mn></mfrac></msqrt>");
        let rf_office = fonts.office_math_size(&rad_frac, font).unwrap();
        assert!(
            (rf_office.1 - font * 2.19).abs() < 0.05,
            "Office √(simple frac) height should be ~2.19 em (got {:.4} pt)",
            rf_office.1
        );
        let flat_rad = parse("<msqrt><mn>2</mn></msqrt>");
        let flat_office = fonts.office_math_size(&flat_rad, font).unwrap();
        assert!(
            (flat_office.1 - font * 1.40).abs() < 0.05,
            "Flat radical height must remain 1.40 em (got {:.4} pt)",
            flat_office.1
        );
    }
}
