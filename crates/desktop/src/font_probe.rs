use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    ffi::c_void,
    fs,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use windows::{
    Win32::Foundation::{E_FAIL, E_NOTIMPL, E_POINTER},
    Win32::Graphics::DirectWrite::{
        DWRITE_FACTORY_TYPE_ISOLATED, DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL,
        DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_GLYPH_RUN,
        DWRITE_GLYPH_RUN_DESCRIPTION, DWRITE_MATRIX, DWRITE_MEASURING_MODE, DWRITE_STRIKETHROUGH,
        DWRITE_TEXT_METRICS, DWRITE_UNDERLINE, DWRITE_WORD_WRAPPING_NO_WRAP, DWriteCreateFactory,
        IDWriteFactory, IDWriteFactory5, IDWriteFont, IDWriteFontCollection, IDWriteInlineObject,
        IDWriteLocalizedStrings, IDWritePixelSnapping_Impl, IDWriteTextRenderer,
        IDWriteTextRenderer_Impl,
    },
    core::{BOOL, Error, IUnknown, Interface, PCWSTR, Ref, implement},
};

const FONT_SIZE_PT: f32 = 12.0;
const DIP_PER_INCH: f64 = 96.0;
const PT_PER_INCH: f64 = 72.0;

struct FontSpec {
    family: &'static str,
    role: &'static str,
    sample_kind: &'static str,
    text: &'static str,
    locale: &'static str,
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(Some(0)).collect()
}

fn checked<ResultType>(
    operation: &str,
    result: windows::core::Result<ResultType>,
) -> Result<ResultType, String> {
    result.map_err(|error| format!("{operation}: {error}"))
}

fn localized_names(strings: &IDWriteLocalizedStrings) -> Result<Vec<Value>, String> {
    let mut names = Vec::new();
    for index in 0..unsafe { strings.GetCount() } {
        let name_length =
            checked("GetStringLength", unsafe { strings.GetStringLength(index) })? as usize;
        let locale_length = checked("GetLocaleNameLength", unsafe {
            strings.GetLocaleNameLength(index)
        })? as usize;
        let mut name = vec![0; name_length + 1];
        let mut locale = vec![0; locale_length + 1];
        checked("GetString", unsafe { strings.GetString(index, &mut name) })?;
        checked("GetLocaleName", unsafe {
            strings.GetLocaleName(index, &mut locale)
        })?;
        names.push(json!({
            "locale": String::from_utf16(&locale[..locale_length])
                .map_err(|error| error.to_string())?,
            "name": String::from_utf16(&name[..name_length])
                .map_err(|error| error.to_string())?,
        }));
    }
    Ok(names)
}

fn measure(
    factory: &IDWriteFactory,
    collection: &IDWriteFontCollection,
    font: &IDWriteFont,
    spec: &FontSpec,
) -> Result<Value, String> {
    let mut missing_characters = Vec::new();
    for character in spec.text.chars() {
        if !checked("HasCharacter", unsafe {
            font.HasCharacter(character as u32)
        })?
        .as_bool()
        {
            let codepoint = format!("U+{:04X}", character as u32);
            if !missing_characters.contains(&codepoint) {
                missing_characters.push(codepoint);
            }
        }
    }
    if !missing_characters.is_empty() {
        return Ok(json!({
            "status": "not_measured_missing_characters",
            "kind": spec.sample_kind,
            "text": spec.text,
            "missing_codepoints": missing_characters,
        }));
    }
    let family_name = wide(spec.family);
    let locale = wide(spec.locale);
    let font_size_dip = FONT_SIZE_PT * DIP_PER_INCH as f32 / PT_PER_INCH as f32;
    let format = checked("CreateTextFormat", unsafe {
        factory.CreateTextFormat(
            PCWSTR(family_name.as_ptr()),
            collection,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            font_size_dip,
            PCWSTR(locale.as_ptr()),
        )
    })?;
    checked("SetWordWrapping", unsafe {
        format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)
    })?;
    let text: Vec<u16> = spec.text.encode_utf16().collect();
    let layout = checked("CreateTextLayout", unsafe {
        factory.CreateTextLayout(&text, &format, 4096.0, 4096.0)
    })?;
    let mut metrics = DWRITE_TEXT_METRICS::default();
    checked("GetMetrics", unsafe { layout.GetMetrics(&mut metrics) })?;
    if !metrics.width.is_finite()
        || !metrics.height.is_finite()
        || metrics.width <= 0.0
        || metrics.height <= 0.0
        || metrics.lineCount != 1
    {
        return Err("DirectWrite returned invalid single-line text metrics".into());
    }
    Ok(json!({
        "status": "measured",
        "kind": spec.sample_kind,
        "text": spec.text,
        "locale": spec.locale,
        "font_size_pt": FONT_SIZE_PT,
        "font_size_dip": font_size_dip,
        "width_dip": metrics.width,
        "height_dip": metrics.height,
        "width_pt": metrics.width as f64 * PT_PER_INCH / DIP_PER_INCH,
        "height_pt": metrics.height as f64 * PT_PER_INCH / DIP_PER_INCH,
        "width_including_trailing_whitespace_pt":
            metrics.widthIncludingTrailingWhitespace as f64 * PT_PER_INCH / DIP_PER_INCH,
        "line_count": metrics.lineCount,
        "sample_character_coverage": "complete_for_selected_face",
        "glyph_run_family_verification": "pending",
    }))
}

fn probe_family(
    factory: &IDWriteFactory,
    collection: &IDWriteFontCollection,
    spec: &FontSpec,
) -> Result<Value, String> {
    let requested = wide(spec.family);
    let mut family_index = 0;
    let mut exists = BOOL::default();
    checked("FindFamilyName", unsafe {
        collection.FindFamilyName(PCWSTR(requested.as_ptr()), &mut family_index, &mut exists)
    })?;
    let mut report = json!({
        "requested_family": spec.family,
        "role": spec.role,
        "sample_kind": spec.sample_kind,
        "exists": exists.as_bool(),
        "actual_family": null,
        "actual_family_names": [],
        "status": "not_passed_missing_family",
        "measurement": null,
    });
    if !exists.as_bool() {
        return Ok(report);
    }
    let family = checked("GetFontFamily", unsafe {
        collection.GetFontFamily(family_index)
    })?;
    let names = localized_names(&checked("GetFamilyNames", unsafe {
        family.GetFamilyNames()
    })?)?;
    let actual_family = names
        .iter()
        .find(|name| {
            name["locale"]
                .as_str()
                .is_some_and(|locale| locale.eq_ignore_ascii_case("en-us"))
        })
        .or_else(|| names.first())
        .and_then(|name| name["name"].as_str())
        .ok_or("DirectWrite family contains no readable name")?
        .to_owned();
    let font = checked("GetFirstMatchingFont", unsafe {
        family.GetFirstMatchingFont(
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            DWRITE_FONT_STYLE_NORMAL,
        )
    })?;
    let face_names = localized_names(&checked("GetFaceNames", unsafe { font.GetFaceNames() })?)?;
    let measurement = measure(factory, collection, &font, spec)?;
    report["actual_family"] = json!(actual_family);
    report["actual_family_names"] = json!(names);
    report["selected_face"] = json!({
        "names": face_names,
        "weight": unsafe { font.GetWeight().0 },
        "style": unsafe { font.GetStyle().0 },
        "stretch": unsafe { font.GetStretch().0 },
        "simulations": unsafe { font.GetSimulations().0 },
    });
    report["status"] = if measurement["status"] == "measured" {
        json!("measured")
    } else {
        json!("not_passed_missing_characters")
    };
    report["measurement"] = measurement;
    Ok(report)
}

pub fn probe() -> Result<Value, String> {
    let factory: IDWriteFactory = checked("DWriteCreateFactory", unsafe {
        DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)
    })?;
    let mut collection = None;
    checked("GetSystemFontCollection", unsafe {
        factory.GetSystemFontCollection(&mut collection, false)
    })?;
    let collection = collection.ok_or("DirectWrite returned no system font collection")?;
    let mut families = Vec::new();
    for (family, role, sample_kind, text, locale) in [
        ("宋体", "primary", "chinese", "数学课堂：勾股定理", "zh-CN"),
        (
            "Times New Roman",
            "primary",
            "latin",
            "Math lesson: a2 + b2 = c2",
            "en-US",
        ),
        (
            "Cambria Math",
            "primary",
            "math",
            "x² + y² = z²; ∑ aᵢ",
            "en-US",
        ),
        (
            "Noto Serif SC",
            "fallback",
            "chinese",
            "数学课堂：勾股定理",
            "zh-CN",
        ),
        (
            "Liberation Serif",
            "fallback",
            "latin",
            "Math lesson: a2 + b2 = c2",
            "en-US",
        ),
        (
            "STIX Two Math",
            "fallback",
            "math",
            "x² + y² = z²; ∑ aᵢ",
            "en-US",
        ),
    ] {
        let spec = FontSpec {
            family,
            role,
            sample_kind,
            text,
            locale,
        };
        families.push(probe_family(&factory, &collection, &spec)?);
    }
    let missing_fallback_families: Vec<&str> = families
        .iter()
        .filter(|family| family["role"] == "fallback" && family["exists"] == false)
        .filter_map(|family| family["requested_family"].as_str())
        .collect();
    let fallback_measured = families
        .iter()
        .filter(|family| family["role"] == "fallback")
        .all(|family| family["status"] == "measured");
    Ok(json!({
        "schema_version": 1,
        "engine": "DirectWrite",
        "windows_binding_version": "0.61.3",
        "status": if families.iter().all(|family| family["status"] == "measured") {
            "measured"
        } else {
            "incomplete"
        },
        "units": {
            "dip_per_inch": DIP_PER_INCH,
            "pt_per_inch": PT_PER_INCH,
            "dip_to_pt": PT_PER_INCH / DIP_PER_INCH,
            "metrics": "DWRITE_TEXT_METRICS layout dimensions, not ink bounds",
            "screen_dpi_scaling_applied": false,
        },
        "fallback_probe_status": if fallback_measured {
            "measured_approval_pending"
        } else {
            "not_passed"
        },
        "missing_fallback_families": missing_fallback_families,
        "font_release_gate": "not_passed",
        "license_review": "pending",
        "font_embedding": "not_implemented",
        "webview2_font_integration": "pending",
        "families": families,
    }))
}

const BUNDLED_MANIFEST: &str = include_str!("../../../migration/font-assets.json");
const BUNDLED_FILES: [(&str, &str); 3] = [
    ("Noto Serif SC", "noto-serif-sc/NotoSerifSC-Regular.otf"),
    (
        "Liberation Serif",
        "liberation-serif/LiberationSerif-Regular.ttf",
    ),
    ("STIX Two Math", "stix-two-math/STIXTwoMath-Regular.otf"),
];

fn verified_bundled_files(fonts_directory: &Path) -> Result<Vec<(PathBuf, Value)>, String> {
    if !fonts_directory.is_absolute() {
        return Err("bundled fonts directory must be absolute".into());
    }
    let root = fonts_directory
        .canonicalize()
        .map_err(|error| format!("bundled fonts directory: {error}"))?;
    let manifest: Value =
        serde_json::from_str(BUNDLED_MANIFEST).map_err(|error| error.to_string())?;
    let assets = manifest["assets"]
        .as_array()
        .ok_or("bundled font manifest contains no assets")?;
    if assets.len() != BUNDLED_FILES.len() {
        return Err("bundled font manifest asset count changed without probe review".into());
    }
    let mut verified = Vec::new();
    for (family, relative_path) in BUNDLED_FILES {
        let asset = assets
            .iter()
            .find(|asset| asset["family"] == family)
            .ok_or_else(|| format!("bundled manifest has no {family}"))?;
        let manifest_path = format!("crates/desktop/resources/fonts/{relative_path}");
        if asset["path"] != manifest_path {
            return Err(format!("bundled manifest path mismatch for {family}"));
        }
        let path = root
            .join(relative_path)
            .canonicalize()
            .map_err(|error| format!("{relative_path}: {error}"))?;
        if !path.starts_with(&root) {
            return Err(format!(
                "bundled font resolves outside explicit root: {relative_path}"
            ));
        }
        let metadata = fs::metadata(&path).map_err(|error| error.to_string())?;
        let expected_bytes = asset["bytes"]
            .as_u64()
            .ok_or("bundled manifest contains no byte length")?;
        if !metadata.is_file() || metadata.len() != expected_bytes {
            return Err(format!("bundled font size mismatch: {relative_path}"));
        }
        let bytes = fs::read(&path).map_err(|error| error.to_string())?;
        let sha256 = format!("{:x}", Sha256::digest(&bytes));
        if asset["sha256"] != sha256 {
            return Err(format!("bundled font SHA256 mismatch: {relative_path}"));
        }
        verified.push((
            path,
            json!({
                "family": family,
                "relative_path": relative_path,
                "bytes": bytes.len(),
                "sha256": sha256,
                "release_version": asset["release_version"],
                "name_id_5": asset["name_id_5"],
                "source": asset["source"],
                "integrity": "verified_against_embedded_manifest",
            }),
        ));
    }
    Ok(verified)
}

#[implement(IDWriteTextRenderer)]
struct GlyphRunProbe {
    collection: IDWriteFontCollection,
    expected_family: &'static str,
    runs: Arc<Mutex<Vec<Value>>>,
}

#[allow(non_snake_case)]
impl IDWritePixelSnapping_Impl for GlyphRunProbe_Impl {
    fn IsPixelSnappingDisabled(&self, _context: *const c_void) -> windows::core::Result<BOOL> {
        Ok(true.into())
    }

    fn GetCurrentTransform(
        &self,
        _context: *const c_void,
        transform: *mut DWRITE_MATRIX,
    ) -> windows::core::Result<()> {
        if transform.is_null() {
            return Err(Error::from_hresult(E_POINTER));
        }
        unsafe {
            transform.write(DWRITE_MATRIX {
                m11: 1.0,
                m22: 1.0,
                ..Default::default()
            });
        }
        Ok(())
    }

    fn GetPixelsPerDip(&self, _context: *const c_void) -> windows::core::Result<f32> {
        Ok(1.0)
    }
}

#[allow(non_snake_case)]
impl IDWriteTextRenderer_Impl for GlyphRunProbe_Impl {
    fn DrawGlyphRun(
        &self,
        _context: *const c_void,
        _baseline_x: f32,
        _baseline_y: f32,
        _mode: DWRITE_MEASURING_MODE,
        glyph_run: *const DWRITE_GLYPH_RUN,
        description: *const DWRITE_GLYPH_RUN_DESCRIPTION,
        _effect: Ref<'_, IUnknown>,
    ) -> windows::core::Result<()> {
        let glyph_run =
            unsafe { glyph_run.as_ref() }.ok_or_else(|| Error::from_hresult(E_POINTER))?;
        let face = glyph_run
            .fontFace
            .as_ref()
            .ok_or_else(|| Error::from_hresult(E_POINTER))?;
        if glyph_run.glyphCount == 0 || glyph_run.glyphIndices.is_null() {
            return Err(Error::new(E_FAIL, "glyph run contains no glyph indices"));
        }
        let indices = unsafe {
            std::slice::from_raw_parts(glyph_run.glyphIndices, glyph_run.glyphCount as usize)
        };
        if indices.contains(&0) {
            return Err(Error::new(
                E_FAIL,
                "glyph run contains the missing-glyph index",
            ));
        }
        let font = unsafe { self.collection.GetFontFromFontFace(face) }?;
        let family = unsafe { font.GetFontFamily() }?;
        let strings = unsafe { family.GetFamilyNames() }?;
        let names = localized_names(&strings).map_err(|error| Error::new(E_FAIL, error))?;
        if !names.iter().any(|name| {
            name["name"]
                .as_str()
                .is_some_and(|name| name.eq_ignore_ascii_case(self.expected_family))
        }) {
            return Err(Error::new(
                E_FAIL,
                "glyph run used an unexpected font family",
            ));
        }
        let expected_dip = FONT_SIZE_PT * DIP_PER_INCH as f32 / PT_PER_INCH as f32;
        if !glyph_run.fontEmSize.is_finite() || (glyph_run.fontEmSize - expected_dip).abs() > 0.0001
        {
            return Err(Error::new(E_FAIL, "glyph run used an unexpected font size"));
        }
        let text_position = unsafe { description.as_ref() }.map(|value| value.textPosition);
        let text_length = unsafe { description.as_ref() }.map(|value| value.stringLength);
        self.runs
            .lock()
            .map_err(|_| Error::new(E_FAIL, "glyph run report lock poisoned"))?
            .push(json!({
                "actual_family_names": names,
                "matches_requested_family": true,
                "face_belongs_to_verified_private_collection": true,
                "glyph_count": glyph_run.glyphCount,
                "missing_glyph_count": 0,
                "font_em_size_dip": glyph_run.fontEmSize,
                "font_em_size_pt": glyph_run.fontEmSize as f64 * PT_PER_INCH / DIP_PER_INCH,
                "text_position_utf16": text_position,
                "text_length_utf16": text_length,
            }));
        Ok(())
    }

    fn DrawUnderline(
        &self,
        _context: *const c_void,
        _baseline_x: f32,
        _baseline_y: f32,
        _underline: *const DWRITE_UNDERLINE,
        _effect: Ref<'_, IUnknown>,
    ) -> windows::core::Result<()> {
        Err(Error::from_hresult(E_NOTIMPL))
    }

    fn DrawStrikethrough(
        &self,
        _context: *const c_void,
        _baseline_x: f32,
        _baseline_y: f32,
        _strikethrough: *const DWRITE_STRIKETHROUGH,
        _effect: Ref<'_, IUnknown>,
    ) -> windows::core::Result<()> {
        Err(Error::from_hresult(E_NOTIMPL))
    }

    fn DrawInlineObject(
        &self,
        _context: *const c_void,
        _origin_x: f32,
        _origin_y: f32,
        _inline_object: Ref<'_, IDWriteInlineObject>,
        _sideways: BOOL,
        _right_to_left: BOOL,
        _effect: Ref<'_, IUnknown>,
    ) -> windows::core::Result<()> {
        Err(Error::from_hresult(E_NOTIMPL))
    }
}

fn inspect_glyph_runs(
    factory: &IDWriteFactory,
    collection: &IDWriteFontCollection,
    spec: &FontSpec,
) -> Result<Vec<Value>, String> {
    let family_name = wide(spec.family);
    let locale = wide(spec.locale);
    let format = checked("CreateTextFormat for glyph run inspection", unsafe {
        factory.CreateTextFormat(
            PCWSTR(family_name.as_ptr()),
            collection,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            FONT_SIZE_PT * DIP_PER_INCH as f32 / PT_PER_INCH as f32,
            PCWSTR(locale.as_ptr()),
        )
    })?;
    checked("SetWordWrapping for glyph run inspection", unsafe {
        format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)
    })?;
    let text: Vec<u16> = spec.text.encode_utf16().collect();
    let layout = checked("CreateTextLayout for glyph run inspection", unsafe {
        factory.CreateTextLayout(&text, &format, 4096.0, 4096.0)
    })?;
    let runs = Arc::new(Mutex::new(Vec::new()));
    let renderer: IDWriteTextRenderer = GlyphRunProbe {
        collection: collection.clone(),
        expected_family: spec.family,
        runs: runs.clone(),
    }
    .into();
    checked("Draw for glyph run inspection", unsafe {
        layout.Draw(None, &renderer, 0.0, 0.0)
    })?;
    let runs = runs.lock().map_err(|error| error.to_string())?.clone();
    if runs.is_empty() {
        return Err("DirectWrite returned no glyph runs for a non-empty sample".into());
    }
    Ok(runs)
}

fn bundled_character_coverage(
    collection: &IDWriteFontCollection,
    character: char,
) -> Result<Vec<Value>, String> {
    let mut coverage = Vec::new();
    for (family_name, _) in BUNDLED_FILES {
        let requested = wide(family_name);
        let mut index = 0;
        let mut exists = BOOL::default();
        checked("FindFamilyName for extended coverage", unsafe {
            collection.FindFamilyName(PCWSTR(requested.as_ptr()), &mut index, &mut exists)
        })?;
        if !exists.as_bool() {
            return Err(format!("private collection has no {family_name}"));
        }
        let family = checked("GetFontFamily for extended coverage", unsafe {
            collection.GetFontFamily(index)
        })?;
        let font = checked("GetFirstMatchingFont for extended coverage", unsafe {
            family.GetFirstMatchingFont(
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
            )
        })?;
        let has_character = checked("HasCharacter for extended coverage", unsafe {
            font.HasCharacter(character as u32)
        })?
        .as_bool();
        coverage.push(json!({
            "family": family_name,
            "codepoint": format!("U+{:04X}", character as u32),
            "has_character": has_character,
        }));
    }
    Ok(coverage)
}

pub(crate) fn private_fonts(fonts_directory:&Path)->Result<(IDWriteFactory,IDWriteFontCollection,Vec<(PathBuf,Value)>),String>{
    let verified = verified_bundled_files(fonts_directory)?;
    let factory5: IDWriteFactory5 = checked("DWriteCreateFactory<IDWriteFactory5>", unsafe {
        DWriteCreateFactory(DWRITE_FACTORY_TYPE_ISOLATED)
    })?;
    let factory: IDWriteFactory = checked("IDWriteFactory5 cast to base factory", factory5.cast())?;
    let builder = checked("CreateFontSetBuilder", unsafe {
        factory5.CreateFontSetBuilder()
    })?;
    for (path, _) in &verified {
        let mut path_wide: Vec<u16> = path.as_os_str().encode_wide().collect();
        if path_wide.contains(&0) {
            return Err("bundled font path contains a null character".into());
        }
        path_wide.push(0);
        let file = checked("CreateFontFileReference", unsafe {
            factory.CreateFontFileReference(PCWSTR(path_wide.as_ptr()), None)
        })?;
        checked("AddFontFile", unsafe { builder.AddFontFile(&file) })?;
    }
    let set = checked("CreateFontSet", unsafe { builder.CreateFontSet() })?;
    let collection = checked("CreateFontCollectionFromFontSet", unsafe {
        factory5.CreateFontCollectionFromFontSet(&set)
    })?;
    let collection: IDWriteFontCollection = checked("private collection cast", collection.cast())?;
    let family_count = unsafe { collection.GetFontFamilyCount() };
    if family_count != BUNDLED_FILES.len() as u32 {
        return Err(format!(
            "private font family count mismatch: {family_count}"
        ));
    }
    Ok((factory,collection,verified))
}
pub fn probe_bundled(fonts_directory: &Path) -> Result<Value, String> {
    let(factory,collection,verified)=private_fonts(fonts_directory)?;
    let family_count=unsafe{collection.GetFontFamilyCount()};
    let mut families = Vec::new();
    for (family, sample_kind, text, locale) in [
        ("Noto Serif SC", "chinese", "数学课堂：勾股定理", "zh-CN"),
        (
            "Liberation Serif",
            "latin",
            "Math lesson: a2 + b2 = c2",
            "en-US",
        ),
        ("STIX Two Math", "math", "x² + y² = z²; ∑ a", "en-US"),
    ] {
        let spec = FontSpec {
            family,
            role: "bundled",
            sample_kind,
            text,
            locale,
        };
        let mut report = probe_family(&factory, &collection, &spec)?;
        if report["status"] == "measured" {
            let runs = inspect_glyph_runs(&factory, &collection, &spec)?;
            report["measurement"]["glyph_run_family_verification"] = json!("verified");
            report["measurement"]["glyph_runs"] = json!(runs);
        }
        families.push(report);
    }
    let basic_measured = families.iter().all(|family| family["status"] == "measured");
    let extended_spec = FontSpec {
        family: "STIX Two Math",
        role: "bundled_extended_coverage",
        sample_kind: "extended_math",
        text: "x² + y² = z²; ∑ aᵢ",
        locale: "en-US",
    };
    let extended_report = probe_family(&factory, &collection, &extended_spec)?;
    let extension_complete = extended_report["status"] == "measured";
    let character_coverage = bundled_character_coverage(&collection, 'ᵢ')?;
    let any_bundled_face_covers_subscript_i = character_coverage
        .iter()
        .any(|coverage| coverage["has_character"] == true);
    let all_measured = basic_measured && extension_complete;
    let assets: Vec<&Value> = verified.iter().map(|(_, report)| report).collect();
    Ok(json!({
        "schema_version": 1,
        "engine": "DirectWrite",
        "windows_binding_version": "0.61.3",
        "collection": "private_fixed_bundled_files",
        "font_factory": "IDWriteFactory5 isolated",
        "fonts_directory": fonts_directory,
        "status": if all_measured { "measured" } else { "incomplete" },
        "basic_measurement_status": if basic_measured { "passed" } else { "not_passed" },
        "private_family_count": family_count,
        "assets": assets,
        "families": families,
        "extended_coverage": {
            "status": if extension_complete { "covered" } else { "missing_from_requested_family" },
            "requested_family_report": extended_report,
            "subscript_i_coverage_by_bundled_family": character_coverage,
            "any_bundled_face_covers_subscript_i": any_bundled_face_covers_subscript_i,
            "cross_family_fallback_policy": "not_implemented",
        },
        "units": {
            "dip_per_inch": DIP_PER_INCH,
            "pt_per_inch": PT_PER_INCH,
            "dip_to_pt": PT_PER_INCH / DIP_PER_INCH,
            "metrics": "DWRITE_TEXT_METRICS layout dimensions, not ink bounds",
            "screen_dpi_scaling_applied": false,
        },
        "fallback_probe_status": if all_measured { "measured_approval_pending" } else { "not_passed" },
        "font_release_gate": "not_passed",
        "visible_rendering_acceptance": "pending",
        "font_embedding": "not_implemented",
        "webview2_font_integration": "pending",
        "style_coverage": "Regular only; real bold and italic faces not bundled or tested",
        "system_font_installation": "not_performed",
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Seek, SeekFrom, Write};

    #[test]
    fn private_collection_measures_bundled_families_and_real_glyph_runs() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/fonts");
        let report = probe_bundled(&root).unwrap();
        assert_eq!(report["basic_measurement_status"], "passed", "{report:#}");
        assert_eq!(report["status"], "incomplete");
        assert_eq!(report["fallback_probe_status"], "not_passed");
        assert_eq!(
            report["extended_coverage"]["status"],
            "missing_from_requested_family"
        );
        assert_eq!(
            report["extended_coverage"]["requested_family_report"]["measurement"]["missing_codepoints"],
            json!(["U+1D62"])
        );
        assert_eq!(report["private_family_count"], 3);
        assert_eq!(report["font_release_gate"], "not_passed");
        for family in report["families"].as_array().unwrap() {
            let measurement = &family["measurement"];
            assert_eq!(measurement["glyph_run_family_verification"], "verified");
            assert_eq!(measurement["font_size_pt"], 12.0);
            assert_eq!(measurement["font_size_dip"], 16.0);
            for (dip_key, pt_key) in [("width_dip", "width_pt"), ("height_dip", "height_pt")] {
                let dip = measurement[dip_key].as_f64().unwrap();
                let pt = measurement[pt_key].as_f64().unwrap();
                assert!(pt > 0.0);
                assert!((pt - dip * 0.75).abs() < 0.0001);
            }
            let runs = measurement["glyph_runs"].as_array().unwrap();
            assert!(!runs.is_empty());
            for run in runs {
                assert_eq!(run["matches_requested_family"], true);
                assert_eq!(run["face_belongs_to_verified_private_collection"], true);
                assert_eq!(run["missing_glyph_count"], 0);
                assert_eq!(run["font_em_size_pt"], 12.0);
            }
        }
    }

    #[test]
    fn bundled_probe_rejects_missing_and_modified_resources_before_loading() {
        assert!(
            probe_bundled(Path::new("resources/fonts"))
                .unwrap_err()
                .contains("absolute")
        );
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "math-bank-font-probe-{}-{unique}",
            std::process::id()
        ));
        assert!(probe_bundled(&root).is_err());
        let destination = root.join(BUNDLED_FILES[0].1);
        fs::create_dir_all(destination.parent().unwrap()).unwrap();
        let original = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("resources/fonts")
            .join(BUNDLED_FILES[0].1);
        fs::copy(original, &destination).unwrap();
        let mut file = fs::OpenOptions::new()
            .write(true)
            .open(&destination)
            .unwrap();
        file.seek(SeekFrom::Start(0)).unwrap();
        file.write_all(b"BAD!").unwrap();
        drop(file);
        let result = probe_bundled(&root);
        fs::remove_file(&destination).unwrap();
        fs::remove_dir(destination.parent().unwrap()).unwrap();
        fs::remove_dir(&root).unwrap();
        assert!(result.unwrap_err().contains("SHA256 mismatch"));
    }
}
