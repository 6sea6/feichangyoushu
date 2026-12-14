//! One local export path for desktop requests and the course CLI.
use crate::{
    CommandError,
    file_dialogs::{self, FileDialog},
    print_fonts::PrintFonts,
    require_main,
};
use math_bank_core::{
    CoreError, Workspace, WorkspaceConfig,
    export_input::{ExportFormat, ExportInput, ExportRequest},
    export_tree::Node,
    print_rules::{CachedMetrics, PrintMetrics},
};
use math_bank_render::{
    CourseAssetKind, ExportDocument,
    classroom::{ClassroomAsset, ClassroomDocument},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    cell::RefCell,
    collections::{HashMap,HashSet},
    io::Cursor,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{Arc, Mutex, mpsc},
    time::Duration,
};
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};
fn invalid(error: impl std::fmt::Display) -> CoreError {
    CoreError::InvalidInput(error.to_string())
}
fn failed(error: impl std::fmt::Display) -> CommandError {
    CommandError {
        code: "export_failed".into(),
        message: error.to_string(),
        details: None,
    }
}

const CONVERTED_PNG_BUDGET_BYTES: usize = 128 * 1024 * 1024;
const CONVERTED_VECTOR_BUDGET_BYTES: usize = 64 * 1024 * 1024;
const VERIFIED_ASSET_CAP: usize = 4096;

struct ByteBudgetCache<K, V> {
    map: HashMap<K, (V, usize, u64)>,
    total_bytes: usize,
    max_bytes: usize,
    hits:u64, misses:u64, evictions:u64,
    clock: u64,
}

impl<K: Eq + std::hash::Hash + Clone, V: Clone> ByteBudgetCache<K, V> {
    fn new(max_bytes: usize) -> Self {
        Self {
            map: HashMap::new(),
            total_bytes: 0,
            max_bytes,
            hits:0,misses:0,evictions:0,clock: 0,
        }
    }
    fn get(&mut self, key: &K) -> Option<V> {
        self.clock = self.clock.wrapping_add(1);
        let tick = self.clock;
        let Some(entry)=self.map.get_mut(key) else {self.misses+=1;return None;};
        self.hits+=1;
        entry.2 = tick;
        Some(entry.0.clone())
    }
    fn insert(&mut self, key: K, value: V, bytes: usize) {
        if bytes > self.max_bytes {
            return;
        }
        if let Some((_, old_bytes, _)) = self.map.remove(&key) {
            self.total_bytes = self.total_bytes.saturating_sub(old_bytes);
        }
        while self.total_bytes.checked_add(bytes).is_none_or(|n|n>self.max_bytes) {
            let Some(oldest) = self
                .map
                .iter()
                .min_by_key(|(_, (_, _, tick))| *tick)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            if let Some((_, removed_bytes, _)) = self.map.remove(&oldest) {
                self.evictions+=1;
                self.total_bytes = self.total_bytes.saturating_sub(removed_bytes);
            }
        }
        self.clock = self.clock.wrapping_add(1);
        self.total_bytes += bytes;
        self.map.insert(key, (value, bytes, self.clock));
    }
}

struct ConvertedAssetCache {
    pngs: Mutex<ByteBudgetCache<([u8; 32], [u8; 32]), math_bank_render::PngBytes>>,
    vectors: Mutex<ByteBudgetCache<([u8; 32], [u8; 32]), Vec<u8>>>,
    verified_assets: Mutex<HashMap<([u8;32],String,u32),math_bank_render::ValidatedCourseAsset>>,
}

impl Default for ConvertedAssetCache {
    fn default() -> Self {
        Self {
            pngs: Mutex::new(ByteBudgetCache::new(CONVERTED_PNG_BUDGET_BYTES)),
            vectors: Mutex::new(ByteBudgetCache::new(CONVERTED_VECTOR_BUDGET_BYTES)),
            verified_assets: Mutex::new(HashMap::new()),
        }
    }
}

pub(crate) fn font_set_key(fonts: &[Vec<u8>]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update((fonts.len() as u64).to_le_bytes());
    for font in fonts {
        hasher.update((font.len() as u64).to_le_bytes());
        hasher.update(font);
    }
    hasher.finalize().into()
}

struct Asset {
    bytes: Arc<[u8]>,
    raw_sha256: [u8; 32],
    mime: &'static str,
    width: u32,
    height: u32,
    kind: CourseAssetKind,
    png: RefCell<Option<math_bank_render::PngBytes>>,
}
struct Assets<'a> {
    root: PathBuf,
    font_key:[u8;32],
    fonts: Arc<[Vec<u8>]>,
    cache: RefCell<HashMap<String, Rc<Asset>>>,
    converted: Option<&'a ConvertedAssetCache>,
}
impl Assets<'_> {
    #[cfg(test)]
    fn verify_vectors(&self,vectors:&std::collections::BTreeMap<String,Vec<u8>>)->Result<(),CoreError>{
        for asset in self.cache.borrow().values().filter(|a|a.kind==CourseAssetKind::Svg){
            if let Some(png)=asset.png.borrow().as_ref() && !vectors.contains_key(&png.sha256_hex()){
                return Err(invalid("PDF矢量占位图映射缺失或冲突"));
            }
        }
        Ok(())
    }
    fn read(&self, source: &str) -> Result<Rc<Asset>, CoreError> {
        if let Some(asset) = self.cache.borrow().get(source) {
            return Ok(asset.clone());
        }
        let (bytes, name) = if let Some(data) = source.strip_prefix("data:") {
            let (header, body) = data
                .split_once(',')
                .ok_or_else(|| invalid("内嵌题图格式无效"))?;
            if body.len() > 90 * 1024 * 1024 {
                return Err(invalid("内嵌题图超过读取预算"));
            }
            let mime = header.strip_suffix(";base64").unwrap_or(header);
            let extension = match mime {
                "image/png" => "png",
                "image/webp" => "webp",
                "image/svg+xml" => "svg",
                "image/jpeg" => "jpg",
                "image/gif" => "gif",
                _ => return Err(invalid("内嵌题图格式不受支持")),
            };
            let bytes = if header.ends_with(";base64") {
                use base64::Engine;
                base64::engine::general_purpose::STANDARD
                    .decode(body)
                    .map_err(invalid)?
            } else {
                let mut bytes = vec![];
                let raw = body.as_bytes();
                let mut index = 0;
                while index < raw.len() {
                    if raw[index] == b'%' {
                        if index + 2 >= raw.len() {
                            return Err(invalid("内嵌题图编码无效"));
                        }
                        let hex =
                            std::str::from_utf8(&raw[index + 1..index + 3]).map_err(invalid)?;
                        bytes.push(u8::from_str_radix(hex, 16).map_err(invalid)?);
                        index += 3;
                    } else {
                        bytes.push(raw[index]);
                        index += 1;
                    }
                }
                bytes
            };
            let name = format!("{}.{}", hex::encode(Sha256::digest(&bytes)), extension);
            (bytes, name)
        } else {
            let name = source
                .strip_prefix("/assets/")
                .ok_or_else(|| invalid("导出只读取受管素材或历史内嵌图片"))?;
            let crate::course_files::Resource::Workspace { name } =
                crate::course_files::resource_path(&format!("/workspace/{name}"))?
            else {
                return Err(invalid("导出素材引用无效"));
            };
            let file = math_bank_core::archive::AbsoluteFile::open(self.root.join(&name))
                .map_err(invalid)?
                .reader()
                .map_err(invalid)?;
            (crate::course_files::asset_bytes(file)?, name)
        };
        let raw_sha256: [u8; 32] = Sha256::digest(&bytes).into();
        let is_managed = !source.starts_with("data:");
        // Cache only after full validation. Exact filename includes format and path binding.
        const VALIDATOR_VERSION:u32=1;
        let key=(raw_sha256,name.clone(),VALIDATOR_VERSION);
        let cache=self.converted.filter(|_|is_managed);
        let cached=cache.and_then(|c|c.verified_assets.lock().ok()?.get(&key).cloned());
        let validation=if let Some(hit)=cached {hit} else {
            let checked=math_bank_render::validate_workspace_asset_export(&bytes,&format!("assets/{name}"),true).map_err(invalid)?;
            if let Some(c)=cache && let Ok(mut guard)=c.verified_assets.lock(){
                if guard.len()>=VERIFIED_ASSET_CAP {guard.clear();}
                guard.insert(key,checked.clone());
            }
            checked
        };
        let mime = match validation.kind {
            CourseAssetKind::Png => "image/png",
            CourseAssetKind::Webp => "image/webp",
            CourseAssetKind::Svg => "image/svg+xml",
            CourseAssetKind::Jpeg => "image/jpeg",
            CourseAssetKind::Gif => "image/gif",
        };
        let total = self
            .cache
            .borrow()
            .values()
            .map(|asset| asset.bytes.len())
            .sum::<usize>();
        if total + bytes.len() > 512 * 1024 * 1024 {
            return Err(invalid("本次导出素材超过缓存预算"));
        }
        let asset = Rc::new(Asset {
            bytes: Arc::from(bytes),
            raw_sha256,
            mime,
            width: validation.width,
            height: validation.height,
            kind: validation.kind,
            png: RefCell::new(None),
        });
        self.cache.borrow_mut().insert(source.into(), asset.clone());
        Ok(asset)
    }
    fn pdf_figure_shared(&self, source: &str) -> Result<math_bank_render::PngBytes, CoreError> {
        let asset = self.read(source)?;
        if asset.kind != CourseAssetKind::Svg {
            return self.png_shared(source);
        }
        if let Some(bytes) = asset.png.borrow().as_ref() {
            return Ok(bytes.clone());
        }
        let raw_bytes = math_bank_render::svg_pdf_placeholder_png(
            asset.width,
            asset.height,
            &asset.raw_sha256,
        )
        .map_err(invalid)?;
        let sha: [u8; 32] = Sha256::digest(&raw_bytes).into();
        let shared = math_bank_render::PngBytes::from_verified_arc_with_sha256(
            Arc::from(raw_bytes),
            sha,
        );
        *asset.png.borrow_mut() = Some(shared.clone());
        Ok(shared)
    }
    /// Calibrate every SVG figure in the settled `ExportDocument` to `TARGET_PAPER_STROKE_PT`
    /// at its final physical `(width_mm, height_mm)`, then materialize either high-res DOCX
    /// PNGs or outlined native-PDF vector SVGs keyed without cross-size collisions.
    fn materialize_calibrated_svgs(
        &self,
        document: &mut ExportDocument,
        is_pdf_output: bool,
        cancelled: &(impl Fn() -> bool + Sync),
    ) -> Result<(std::collections::BTreeMap<String, Vec<u8>>, Value), CoreError> {
        use math_bank_core::svg_stroke::{
            StrokeCalibrationOutcome, TARGET_PAPER_STROKE_PT, calibrate_svg_for_paper,
        };
        let mut by_placeholder: HashMap<[u8; 32], Rc<Asset>> = HashMap::new();
        for asset in self.cache.borrow().values() {
            if asset.kind == CourseAssetKind::Svg
                && let Some(placeholder) = asset.png.borrow().as_ref()
            {
                by_placeholder.insert(*placeholder.sha256(), asset.clone());
            }
        }

        type VariantKey = ([u8; 32], u32, u32);
        let quantize = |mm: f64| -> u32 { (mm * 10.0).round().clamp(1.0, 100_000.0) as u32 };
        let mut variants: std::collections::BTreeMap<VariantKey, (Rc<Asset>, f64, f64)> =
            std::collections::BTreeMap::new();
        let mut svg_instances = 0usize;
        document.visit_figures_mut(|fig| {
            if let Some(asset) = by_placeholder.get(fig.png.sha256()) {
                svg_instances += 1;
                let key = (asset.raw_sha256, quantize(fig.width_mm), quantize(fig.height_mm));
                variants
                    .entry(key)
                    .or_insert_with(|| (asset.clone(), fig.width_mm, fig.height_mm));
            }
        });

        let mut calibrated_svgs: HashMap<VariantKey, (Arc<[u8]>, [u8; 32])> = HashMap::new();
        let mut calibrated_count = 0usize;
        let mut unchanged_count = 0usize;
        let mut skipped_count = 0usize;
        for (vkey, (asset, w_mm, h_mm)) in &variants {
            if cancelled() {
                return Err(CoreError::Cancelled);
            }
            let outcome = calibrate_svg_for_paper(&asset.bytes, *w_mm, *h_mm, TARGET_PAPER_STROKE_PT);
            let (svg_bytes, svg_sha) = match outcome {
                StrokeCalibrationOutcome::Calibrated { bytes, .. } => {
                    calibrated_count += 1;
                    let sha: [u8; 32] = Sha256::digest(&bytes).into();
                    (Arc::from(bytes), sha)
                }
                StrokeCalibrationOutcome::Unchanged => {
                    unchanged_count += 1;
                    (asset.bytes.clone(), asset.raw_sha256)
                }
                StrokeCalibrationOutcome::Skipped(_) => {
                    skipped_count += 1;
                    (asset.bytes.clone(), asset.raw_sha256)
                }
            };
            calibrated_svgs.insert(*vkey, (svg_bytes, svg_sha));
        }

        let report = json!({
            "target_paper_pt": TARGET_PAPER_STROKE_PT,
            "svg_instances": svg_instances,
            "unique_size_variants": variants.len(),
            "calibrated_variants": calibrated_count,
            "unchanged_variants": unchanged_count,
            "skipped_variants": skipped_count,
        });

        if !is_pdf_output {
            // Deduplicate by calibrated SVG digest so identical results rasterize once.
            let mut by_digest: std::collections::BTreeMap<[u8; 32], Arc<[u8]>> =
                std::collections::BTreeMap::new();
            for (svg_bytes, svg_sha) in calibrated_svgs.values() {
                by_digest.entry(*svg_sha).or_insert_with(|| svg_bytes.clone());
            }
            let mut resolved_pngs: HashMap<[u8; 32], math_bank_render::PngBytes> = HashMap::new();
            let mut pending: Vec<([u8; 32], Arc<[u8]>)> = Vec::new();
            for (svg_sha, svg_bytes) in by_digest {
                if cancelled() {
                    return Err(CoreError::Cancelled);
                }
                let cache_key = (svg_sha, self.font_key);
                if let Some(hit) = self
                    .converted
                    .and_then(|c| c.pngs.lock().ok()?.get(&cache_key))
                {
                    resolved_pngs.insert(svg_sha, hit);
                } else {
                    pending.push((svg_sha, svg_bytes));
                }
            }
            let fonts = &self.fonts;
            let convert = |index: usize| {
                let raw =
                    math_bank_render::svg_to_print_png(&pending[index].1, fonts).map_err(invalid)?;
                if cancelled() {
                    return Err(CoreError::Cancelled);
                }
                let sha = Sha256::digest(&raw).into();
                let size = raw.len();
                Ok((
                    index,
                    math_bank_render::PngBytes::from_verified_arc_with_sha256(raw.into(), sha),
                    size,
                ))
            };
            let mut results = match pending.len() {
                0 => Vec::new(),
                1 => vec![convert(0)?],
                _ => {
                    let next = std::sync::atomic::AtomicUsize::new(0);
                    let worker = || {
                        let mut done = Vec::new();
                        loop {
                            if cancelled() {
                                return Err(CoreError::Cancelled);
                            }
                            let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            if i >= pending.len() {
                                return Ok(done);
                            }
                            done.push(convert(i)?);
                        }
                    };
                    std::thread::scope(|scope| {
                        let other = scope.spawn(&worker);
                        let mut done = worker()?;
                        done.extend(other.join().map_err(|_| invalid("SVG 转换线程异常"))??);
                        Ok::<_, CoreError>(done)
                    })?
                }
            };
            results.sort_unstable_by_key(|r| r.0);
            for (i, png, size) in results {
                if cancelled() {
                    return Err(CoreError::Cancelled);
                }
                let svg_sha = pending[i].0;
                if let Some(mut cache) = self.converted.and_then(|c| c.pngs.lock().ok()) {
                    cache.insert((svg_sha, self.font_key), png.clone(), size);
                }
                resolved_pngs.insert(svg_sha, png);
            }
            document.visit_figures_mut(|fig| {
                if let Some(asset) = by_placeholder.get(fig.png.sha256()) {
                    let vkey = (asset.raw_sha256, quantize(fig.width_mm), quantize(fig.height_mm));
                    if let Some((_, svg_sha)) = calibrated_svgs.get(&vkey)
                        && let Some(png) = resolved_pngs.get(svg_sha)
                    {
                        fig.png = png.clone();
                    }
                }
            });
            return Ok((std::collections::BTreeMap::new(), report));
        }

        // Native PDF vector path: build outlined SVG vectors keyed by per-variant placeholder hash.
        let mut vectors = std::collections::BTreeMap::new();
        let mut variant_placeholders: HashMap<VariantKey, math_bank_render::PngBytes> =
            HashMap::new();
        for (vkey, (asset, _, _)) in &variants {
            if cancelled() {
                return Err(CoreError::Cancelled);
            }
            let (svg_bytes, svg_sha) = &calibrated_svgs[vkey];
            let cache_key = (*svg_sha, self.font_key);
            let vector_svg = if let Some(shared) = self
                .converted
                .and_then(|c| c.vectors.lock().ok().and_then(|mut m| m.get(&cache_key)))
            {
                shared
            } else {
                let rendered =
                    math_bank_render::svg_to_vector(svg_bytes, &self.fonts).map_err(invalid)?;
                if let Some(conv) = self.converted
                    && let Ok(mut guard) = conv.vectors.lock()
                {
                    let len = rendered.len();
                    guard.insert(cache_key, rendered.clone(), len);
                }
                rendered
            };
            let placeholder = if *svg_sha == asset.raw_sha256 {
                asset
                    .png
                    .borrow()
                    .clone()
                    .ok_or_else(|| invalid("PDF矢量占位图缺失"))?
            } else {
                let raw = math_bank_render::svg_pdf_placeholder_png(
                    asset.width,
                    asset.height,
                    svg_sha,
                )
                .map_err(invalid)?;
                let sha: [u8; 32] = Sha256::digest(&raw).into();
                math_bank_render::PngBytes::from_verified_arc_with_sha256(Arc::from(raw), sha)
            };
            vectors.insert(placeholder.sha256_hex(), vector_svg);
            variant_placeholders.insert(*vkey, placeholder);
        }
        // Protect raster assets from ever colliding with vector placeholder hashes.
        for asset in self
            .cache
            .borrow()
            .values()
            .filter(|a| a.kind != CourseAssetKind::Svg)
        {
            if asset.kind == CourseAssetKind::Png {
                vectors.remove(&hex::encode(asset.raw_sha256));
            } else if let Some(png) = asset.png.borrow().as_ref() {
                vectors.remove(&png.sha256_hex());
            }
        }
        let mut missing_vector = false;
        document.visit_figures_mut(|fig| {
            if let Some(asset) = by_placeholder.get(fig.png.sha256()) {
                let vkey = (asset.raw_sha256, quantize(fig.width_mm), quantize(fig.height_mm));
                if let Some(placeholder) = variant_placeholders.get(&vkey) {
                    fig.png = placeholder.clone();
                    if !vectors.contains_key(&fig.png.sha256_hex()) {
                        missing_vector = true;
                    }
                }
            }
        });
        if missing_vector {
            return Err(invalid("PDF矢量占位图映射缺失或冲突"));
        }
        Ok((vectors, report))
    }
    // Only immutable input bytes cross threads. Publish cache entries in digest order.
    #[cfg(test)]
    fn prepare_svgs(&self, cancelled: &(impl Fn() -> bool + Sync)) -> Result<(), CoreError> {
        let mut groups = std::collections::BTreeMap::new();
        for asset in self.cache.borrow().values() {
            if asset.kind == CourseAssetKind::Svg && asset.png.borrow().is_none() {
                groups
                    .entry((asset.raw_sha256, self.font_key))
                    .or_insert_with(Vec::new)
                    .push(asset.clone());
            }
        }
        let mut pending = Vec::new();
        for (key, assets) in groups {
            if cancelled() {
                return Err(CoreError::Cancelled);
            }
            if let Some(hit) = self.converted.and_then(|c| c.pngs.lock().ok()?.get(&key)) {
                for asset in assets {
                    *asset.png.borrow_mut() = Some(hit.clone());
                }
            } else {
                pending.push((key, assets));
            }
        }
        let inputs: Vec<_> = pending.iter().map(|(_, a)| a[0].bytes.clone()).collect();
        let fonts = &self.fonts;
        let convert = |index: usize| {
            let raw = math_bank_render::svg_to_print_png(&inputs[index], fonts).map_err(invalid)?;
            if cancelled() {
                return Err(CoreError::Cancelled);
            }
            let sha = Sha256::digest(&raw).into();
            let size = raw.len();
            Ok((
                index,
                math_bank_render::PngBytes::from_verified_arc_with_sha256(raw.into(), sha),
                size,
            ))
        };
        let mut results = match inputs.len() {
            0 => return Ok(()),
            1 => vec![convert(0)?],
            _ => {
                let next = std::sync::atomic::AtomicUsize::new(0);
                let worker = || {
                    let mut done = Vec::new();
                    loop {
                        if cancelled() {
                            return Err(CoreError::Cancelled);
                        }
                        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        if i >= inputs.len() {
                            return Ok(done);
                        }
                        done.push(convert(i)?);
                    }
                };
                std::thread::scope(|scope| {
                    let other = scope.spawn(&worker);
                    let mut done = worker()?;
                    done.extend(other.join().map_err(|_| invalid("SVG 转换线程异常"))??);
                    Ok::<_, CoreError>(done)
                })?
            }
        };
        results.sort_unstable_by_key(|r| r.0);
        for (i, png, size) in results {
            if cancelled() {
                return Err(CoreError::Cancelled);
            }
            let (key, assets) = &pending[i];
            if let Some(mut cache) = self.converted.and_then(|c| c.pngs.lock().ok()) {
                cache.insert(*key, png.clone(), size);
            }
            for asset in assets {
                *asset.png.borrow_mut() = Some(png.clone());
            }
        }
        Ok(())
    }

    fn png_shared(&self, source: &str) -> Result<math_bank_render::PngBytes, CoreError> {
        let asset = self.read(source)?;
        if asset.kind == CourseAssetKind::Png {
            return Ok(math_bank_render::PngBytes::from_verified_arc_with_sha256(
                asset.bytes.clone(),
                asset.raw_sha256,
            ));
        }
        if let Some(bytes) = asset.png.borrow().as_ref() {
            return Ok(bytes.clone());
        }
        let cache_key = (
            asset.raw_sha256,
            if asset.kind == CourseAssetKind::Svg {
                self.font_key
            } else {
                [0u8; 32]
            },
        );
        if let Some(shared) = self
            .converted
            .and_then(|c| c.pngs.lock().ok().and_then(|mut m| m.get(&cache_key)))
        {
            *asset.png.borrow_mut() = Some(shared.clone());
            return Ok(shared);
        }
        let raw_bytes = if asset.kind == CourseAssetKind::Svg {
            math_bank_render::svg_to_print_png(&asset.bytes, &self.fonts).map_err(invalid)?
        } else {
            use image::{ImageDecoder, ImageEncoder};
            let mut decoder = image::ImageReader::new(Cursor::new(asset.bytes.as_ref()))
                .with_guessed_format()
                .map_err(invalid)?
                .into_decoder()
                .map_err(invalid)?;
            let profile = decoder.icc_profile().map_err(invalid)?;
            let image = image::DynamicImage::from_decoder(decoder)
                .map_err(invalid)?
                .into_rgba8();
            let mut bytes = vec![];
            let mut encoder = image::codecs::png::PngEncoder::new(&mut bytes);
            if let Some(profile) = profile {
                encoder.set_icc_profile(profile).map_err(invalid)?;
            }
            encoder
                .write_image(
                    image.as_raw(),
                    image.width(),
                    image.height(),
                    image::ExtendedColorType::Rgba8,
                )
                .map_err(invalid)?;
            bytes
        };
        let sha: [u8; 32] = Sha256::digest(&raw_bytes).into();
        let len = raw_bytes.len();
        let shared = math_bank_render::PngBytes::from_verified_arc_with_sha256(
            Arc::from(raw_bytes),
            sha,
        );
        if let Some(conv) = self.converted {
            if let Ok(mut guard) = conv.pngs.lock() {
                guard.insert(cache_key, shared.clone(), len);
            }
        }
        *asset.png.borrow_mut() = Some(shared.clone());
        Ok(shared)
    }
    #[allow(dead_code)]
    fn png(&self, source: &str) -> Result<Vec<u8>, CoreError> {
        self.png_shared(source).map(|p| p.to_vec())
    }
    fn classroom(&self, source: &str) -> math_bank_render::Result<ClassroomAsset> {
        let asset = self
            .read(source)
            .map_err(|error| math_bank_render::RenderError::Invalid(error.to_string()))?;
        Ok(ClassroomAsset {
            bytes: asset.bytes.to_vec(),
            mime: asset.mime.into(),
            width: f64::from(asset.width),
            height: f64::from(asset.height),
        })
    }
}
struct Metrics<'a> {
    assets: &'a Assets<'a>,
    fonts: &'a PrintFonts,
}
impl PrintMetrics for Metrics<'_> {
    fn text_width_pt(&self, text: &str, font: f64) -> Option<f64> {
        self.fonts.text_width(text, font)
    }
    fn styled_text_width_pt(&self,text:&str,font:f64,bold:bool,italic:bool)->Option<f64>{self.fonts.styled_text_width(text,font,bold,italic)}
    fn char_width_pt(&self, ch: char, font: f64, bold: bool, italic: bool) -> Option<f64> {
        self.fonts.char_width(ch, font, bold, italic)
    }
    fn text_height_pt(&self,text:&str,font:f64)->Option<f64>{self.fonts.text_height(text,font)}
    fn text_height_with_baseline_pt(&self,text:&str,font:f64)->Option<f64>{self.fonts.text_height_with_baseline(text,font)}
    fn char_height_pt(&self, ch: char, font: f64, with_baseline: bool) -> Option<f64> {
        self.fonts.char_height(ch, font, with_baseline)
    }
    fn math_size_pt(&self, node: &Node, font: f64) -> Option<(f64, f64)> {
        self.fonts.math_size(node, font)
    }
    fn office_math_size_pt(&self, node: &Node, font: f64) -> Option<(f64, f64)> {
        self.fonts.office_math_size(node, font)
    }
    fn office_inline_math_size_pt(&self, node: &Node, font: f64) -> Option<(f64, f64)> {
        self.fonts.office_inline_math_size(node, font)
    }
    fn image_size_px(&self, source: &str) -> Option<(f64, f64)> {
        self.assets
            .read(source)
            .ok()
            .map(|asset| (f64::from(asset.width), f64::from(asset.height)))
    }
}

pub(crate) struct ExportService {
    resources: PathBuf,
    cache: PathBuf,
    webview: PathBuf,
    pages: Mutex<HashMap<String, Arc<[u8]>>>,
    pdf_lock: Mutex<()>,
    pdfium: std::sync::OnceLock<math_bank_render::PdfiumWorker>,
    layout_engine: math_bank_render::LayoutEngine,
    converted_assets: ConvertedAssetCache,
    outputs: Mutex<Vec<OutputFile>>,
    viewers: Mutex<HashMap<String, (String, Arc<[u8]>)>>,
}

#[cfg(test)]
mod restore_print_tests {
    use super::*;
    #[test]
    fn missing_vector_fails(){
        let assets=Assets{root:PathBuf::new(),font_key:[0;32],fonts:Arc::from(Vec::new()),cache:RefCell::new(HashMap::new()),converted:None};
        let asset=Asset{bytes:Arc::from(Vec::new()),raw_sha256:[1;32],mime:"image/svg+xml",width:10,height:10,kind:CourseAssetKind::Svg,png:RefCell::new(None)};
        assets.cache.borrow_mut().insert("fixture".into(),Rc::new(asset));
        assets.pdf_figure_shared("fixture").unwrap();
        assert!(assets.verify_vectors(&Default::default()).is_err());
    }
    #[test]
    fn svg_cache_invalidates_for_text_and_paths(){
        let fonts=PrintFonts::new(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/fonts")).unwrap();
        let shared=fonts.svg_fonts_shared();
        let cache=ConvertedAssetCache::default();
        for key in [fonts.svg_key(),fonts.svg_key(),[42;32]] {
            let assets=Assets{root:PathBuf::new(),font_key:key,fonts:shared.clone(),cache:RefCell::new(HashMap::new()),converted:Some(&cache)};
            for body in [r#"<path d="M1 1L20 20" stroke="black"/>"#,r#"<text x="2" y="20">x</text>"#]{
                let bytes=format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="40">{body}</svg>"#).into_bytes();
                let asset=Asset{raw_sha256:Sha256::digest(&bytes).into(),bytes:bytes.into(),mime:"image/svg+xml",width:40,height:40,kind:CourseAssetKind::Svg,png:RefCell::new(None)};
                assets.cache.borrow_mut().insert(body.into(),Rc::new(asset));
                assets.png_shared(body).unwrap();
            }
        }
        let cache=cache.pngs.lock().unwrap();
        assert_eq!((cache.hits,cache.misses),(2,4));
    }
    #[test]
    fn parallel_svg_bytes_and_cancel() {
        let cache = ConvertedAssetCache::default();
        let assets = Assets {
            root: PathBuf::new(),
            font_key: [0; 32],
            fonts: Arc::from(Vec::new()),
            cache: RefCell::new(HashMap::new()),
            converted: Some(&cache),
        };
        for (i, color) in ["red", "blue", "red", "green"].iter().enumerate() {
            let bytes=format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="40"><circle cx="20" cy="20" r="10" fill="{color}"/></svg>"#).into_bytes();
            assets.cache.borrow_mut().insert(
                i.to_string(),
                Rc::new(Asset {
                    raw_sha256: Sha256::digest(&bytes).into(),
                    bytes: bytes.into(),
                    mime: "image/svg+xml",
                    width: 40,
                    height: 40,
                    kind: CourseAssetKind::Svg,
                    png: RefCell::new(None),
                }),
            );
        }
        assets.prepare_svgs(&|| false).unwrap();
        for asset in assets.cache.borrow().values() {
            let serial = math_bank_render::svg_to_print_png(&asset.bytes, &[]).unwrap();
            assert_eq!(asset.png.borrow().as_ref().unwrap().to_vec(), serial);
            asset.png.replace(None);
        }
        assets.prepare_svgs(&|| false).unwrap();
        let stats = cache.pngs.lock().unwrap();
        assert_eq!((stats.hits, stats.misses), (3, 3));
        drop(stats);
        let cold = Assets {
            converted: None,
            ..assets
        };
        for a in cold.cache.borrow().values() {
            a.png.replace(None);
        }
        let calls = std::sync::atomic::AtomicUsize::new(0);
        assert!(matches!(
            cold.prepare_svgs(&|| calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst) >= 5),
            Err(CoreError::Cancelled)
        ));
        assert!(
            cold.cache
                .borrow()
                .values()
                .all(|a| a.png.borrow().is_none())
        );
    }

    #[test]
    fn conversion_key_and_budget(){
        let mut fonts=vec![vec![1;256]];
        let first=font_set_key(&fonts);
        fonts[0][128]=2;
        assert_ne!(first,font_set_key(&fonts));
        let mut c=ByteBudgetCache::new(10);
        c.insert(1,1,5);c.insert(2,2,5);c.insert(1,1,4);
        assert_eq!(c.get(&2),Some(2));
        c.insert(3,3,5);
        assert_eq!(c.get(&1),None);
        assert_eq!((c.total_bytes,c.hits,c.misses,c.evictions),(10,1,1,1));
    }

    #[test]
    fn materialize_calibrated_svgs_handles_multi_size_docx_and_pdf_and_skips_logos() {
        use math_bank_render::{Block, Figure, QuestionKind};
        let geom = br##"<svg xmlns="http://www.w3.org/2000/svg" width="200pt" height="100pt" viewBox="0 0 200 100"><path fill="none" stroke="#000" stroke-width="1.6" d="M10 90L100 10 190 90Z"/></svg>"##.to_vec();
        let logo = br##"<svg xmlns="http://www.w3.org/2000/svg" width="91pt" height="89pt" viewBox="0 0 91 89"><path fill="#000" d="M10 10H80V80H10Z"/><path fill="none" stroke="#fff" stroke-width="8.2203" d="M20 45H70"/></svg>"##.to_vec();
        let cache = ConvertedAssetCache::default();
        let make_assets = || {
            let a = Assets {
                root: PathBuf::new(),
                font_key: [0; 32],
                fonts: Arc::from(Vec::new()),
                cache: RefCell::new(HashMap::new()),
                converted: Some(&cache),
            };
            for (src, raw, w, h) in [
                ("geom", &geom, 267u32, 133u32),
                ("logo", &logo, 121u32, 119u32),
            ] {
                let sha: [u8; 32] = Sha256::digest(raw).into();
                a.cache.borrow_mut().insert(
                    src.into(),
                    Rc::new(Asset {
                        bytes: Arc::from(raw.clone()),
                        raw_sha256: sha,
                        mime: "image/svg+xml",
                        width: w,
                        height: h,
                        kind: CourseAssetKind::Svg,
                        png: RefCell::new(None),
                    }),
                );
            }
            a
        };
        let build_doc = |assets: &Assets<'_>| {
            let p_geom = assets.pdf_figure_shared("geom").unwrap();
            let p_logo = assets.pdf_figure_shared("logo").unwrap();
            let mut doc = math_bank_render::prototype_document();
            doc.questions.truncate(1);
            doc.questions[0].kind = QuestionKind::Solution;
            doc.questions[0].blocks = vec![
                Block::Figure {
                    value: Figure {
                        png: p_geom.clone(),
                        width_mm: 30.0,
                        height_mm: 15.0,
                        alt: "small".into(),
                    },
                },
                Block::Figure {
                    value: Figure {
                        png: p_geom,
                        width_mm: 50.0,
                        height_mm: 25.0,
                        alt: "large".into(),
                    },
                },
                Block::Figure {
                    value: Figure {
                        png: p_logo,
                        width_mm: 25.5,
                        height_mm: 24.9,
                        alt: "logo".into(),
                    },
                },
            ];
            doc
        };

        // 1. Native PDF vector mode
        let assets_pdf = make_assets();
        let mut doc_pdf = build_doc(&assets_pdf);
        let (vectors, report_pdf) = assets_pdf
            .materialize_calibrated_svgs(&mut doc_pdf, true, &|| false)
            .unwrap();
        assert_eq!(report_pdf["calibrated_variants"], 2);
        assert_eq!(report_pdf["skipped_variants"], 1);
        assert_eq!(vectors.len(), 3);
        let figs_pdf: Vec<&Figure> = doc_pdf.questions[0]
            .blocks
            .iter()
            .filter_map(|b| match b {
                Block::Figure { value } => Some(value),
                _ => None,
            })
            .collect();
        assert_ne!(figs_pdf[0].png.sha256_hex(), figs_pdf[1].png.sha256_hex());
        for (fig, expected_pt) in [(figs_pdf[0], 0.70_f64), (figs_pdf[1], 0.70_f64)] {
            let vec_svg = &vectors[&fig.png.sha256_hex()];
            let m = math_bank_core::svg_stroke::measure_primary_stroke(vec_svg).unwrap();
            let paper_pt = m.primary_stroke_width * (fig.width_mm * 72.0 / 25.4 / m.view_width);
            assert!((paper_pt - expected_pt).abs() < 0.01, "pdf paper_pt={paper_pt}");
        }

        // 2. DOCX rasterized PNG mode
        let assets_docx = make_assets();
        let mut doc_docx = build_doc(&assets_docx);
        let (vectors_docx, report_docx) = assets_docx
            .materialize_calibrated_svgs(&mut doc_docx, false, &|| false)
            .unwrap();
        assert!(vectors_docx.is_empty());
        assert_eq!(report_docx["calibrated_variants"], 2);
        assert_eq!(report_docx["skipped_variants"], 1);
        let figs_docx: Vec<&Figure> = doc_docx.questions[0]
            .blocks
            .iter()
            .filter_map(|b| match b {
                Block::Figure { value } => Some(value),
                _ => None,
            })
            .collect();
        // Same SVG at 30mm vs 50mm yields distinct calibrated high-res PNGs; logo matches raw resvg PNG.
        assert_ne!(figs_docx[0].png.sha256(), figs_docx[1].png.sha256());
        let raw_logo_png = math_bank_render::svg_to_print_png(&logo, &[]).unwrap();
        assert_eq!(figs_docx[2].png.as_slice(), raw_logo_png.as_slice());
    }
    #[test]
    fn page_fit_native_fonts_reach_both_outputs(){
        use math_bank_render::{Block,Inline,Table,TableCell,TableRole,TextStyle};
        let fonts=PrintFonts::new(&std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/fonts")).unwrap();
        let temporary=tempfile::tempdir().unwrap();
        let assets=Assets{root:temporary.path().to_path_buf(),font_key:[0;32],fonts:Arc::from(Vec::new()),cache:RefCell::new(HashMap::new()),converted:None};
        let metrics=math_bank_core::print_rules::CachedMetrics::new(Metrics{assets:&assets,fonts:&fonts},256,65536);
        let mut outputs=std::collections::BTreeSet::new();
        // With the current native font metrics, spacing recovery is below
        // 159.5 mm. The former 160..225 mm sweep only exercised scaling.
        // Keep two physical fixtures, with an explicit expectation per path.
        for (expected,height) in [("spacing",157.),("scaled",160.)]{
            let mut doc=math_bank_render::prototype_document();doc.questions.truncate(1);doc.teacher=false;doc.title="Independent print test".into();
            let mut image=doc.questions[0].blocks.iter().find_map(|block|if let Block::Figure{value}=block{Some(value.clone())}else{None}).unwrap();
            image.width_mm=20.;image.height_mm=height;
            doc.questions[0].answer=None;doc.questions[0].answer_lines=0;
            let mut last=doc.questions[0].clone();last.stable_id="other-independent-identity".into();
            let paragraph=|text:&str|Block::Paragraph{content:vec![Inline::Text{text:text.into(),style:TextStyle::Normal}]};
            let cell=|height:f64|{let mut picture=image.clone();picture.width_mm=30.;picture.height_mm=height;TableCell{content:vec![Block::Figure{value:picture},Block::Caption{content:vec![Inline::StyledText{text:"Diagram label".into(),formatting:math_bank_render::TextFormatting{size_pt:Some(9.),..Default::default()}}]}],column_span:1,row_span:1,header:false}};
            let mut first=last.clone();first.stable_id="group-first".into();first.figure_group_start=true;first.blocks=vec![paragraph("An additional independent condition.")];
            let mut middle=last.clone();middle.stable_id="group-middle".into();middle.blocks=vec![paragraph("Given the diagram, calculate the result.")];
            let mut extra=last.clone();extra.stable_id="group-additional".into();extra.blocks=vec![paragraph("Use the stated lengths and angles.")];
            last.figure_group_end=true;
            last.blocks=vec![Block::Table{value:Table{role:TableRole::Figures,caption:None,columns_mm:vec![87.5,87.5],rows:vec![vec![cell(34.),cell(13.)]]}}];
            doc.questions[0].blocks=vec![Block::Figure{value:image}];doc.questions.extend([first,middle,extra,last]);
            for q in &mut doc.questions{q.tail_policy=math_bank_render::TailPolicy::AutoFigures;}
            let original=doc.clone();
            let report=math_bank_render::fit_print_pages(&mut doc,&metrics);
            let adjustment=report["whole_page_tail"]["adjustments"].as_array().and_then(|items|items.first()).expect("fixture must recover an overflowing picture row");
            let name=if adjustment["picture_scale_percent"]==100{"spacing"}else{"scaled"};
            assert_eq!(name,expected,"{report}");
            assert!(outputs.insert(name));
            assert!(adjustment["spacing_reduction_percent"].as_u64().unwrap()>0);
            assert_eq!(report["whole_page_tail"]["baseline_pages"],json!([2,1]));
            assert_eq!(adjustment["answer_tail_after_page"],json!([1,1]));
            assert!(report["whole_page_tail"]["trials"].as_array().unwrap().iter().any(|t|t["accepted"]==true && t["picture_scale_percent"]==adjustment["picture_scale_percent"]));
            // Verify committed geometry, not just the report's label. The
            // prefix picture stays fixed and only the overflowing row may scale.
            assert_eq!(doc.questions[0].blocks,original.questions[0].blocks);
            let row_sizes=|d:&math_bank_render::ExportDocument|{
                let Block::Table{value}=&d.questions[4].blocks[0] else{panic!("picture row")};
                value.rows[0].iter().map(|cell|{let Block::Figure{value}=&cell.content[0] else{panic!("picture")};(value.width_mm,value.height_mm,value.png.clone())}).collect::<Vec<_>>()
            };
            for (before,after) in row_sizes(&original).iter().zip(row_sizes(&doc)){
                assert_eq!(before.2,after.2);
                let ratio=adjustment["picture_scale_percent"].as_f64().unwrap()/100.;
                assert!((after.0-before.0*ratio).abs()<1e-6);
                assert!((after.1-before.1*ratio).abs()<1e-6);
            }
            if let Some(root)=std::env::var_os("MATH_BANK_PAGE_FIT_NATIVE_OUTPUTS"){
                let root=std::path::PathBuf::from(root);assert!(root.is_absolute());std::fs::create_dir_all(&root).unwrap();
                std::fs::write(root.join(format!("{name}.docx")),math_bank_render::docx_bytes_with_fonts(&doc,&fonts.fonts).unwrap()).unwrap();
                std::fs::write(root.join(format!("{name}.html")),math_bank_render::print_html_with_fonts(&doc,&fonts.fonts).unwrap()).unwrap();
                std::fs::write(root.join(format!("{name}-report.json")),serde_json::to_vec_pretty(&report).unwrap()).unwrap();
            }
        }
        assert_eq!(outputs.len(),2);
    }
    #[test]
    fn mixed_vector_raster_options_keep_physical_sizes_and_inputs() {
        use math_bank_render::Block;
        fn pictures(blocks: &[Block], sizes: &mut Vec<(f64, f64)>) {
            for block in blocks {
                match block {
                    Block::Figure { value } => sizes.push((value.width_mm, value.height_mm)),
                    Block::Table { value } => for cell in value.rows.iter().flatten() {
                        pictures(&cell.content, sizes);
                    },
                    _ => {},
                }
            }
        }
        let fonts = PrintFonts::new(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/fonts")).unwrap();
        let temporary = tempfile::tempdir().unwrap();
        let mut observed = vec![];
        for (identity, dimensions) in [
            (17, [(40,30),(1200,900),(80,40),(120,240)]),
            (9821, [(400,300),(120,90),(800,400),(600,1200)]),
        ] {
            let mut originals = vec![];
            let mut html = String::from("<p>Compare the four diagrams.</p><div class=\"graphic-options\">");
            for (index,(w,h)) in dimensions.into_iter().enumerate() {
                let (bytes,extension) = if index % 2 == 0 {
                    (format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"0 0 80 60\"><path d=\"M5 55L40 5L75 55Z\" fill=\"none\" stroke=\"black\"/></svg>").into_bytes(),"svg")
                } else {
                    let raster=image::RgbImage::from_fn(w,h,|x,y|if x<w/20 || y<h/20 {image::Rgb([0,0,0])}else{image::Rgb([255,255,255])});
                    let mut png=Cursor::new(vec![]);
                    image::DynamicImage::ImageRgb8(raster).write_to(&mut png,image::ImageFormat::Png).unwrap();
                    (png.into_inner(),"png")
                };
                let name=format!("{}.{}",hex::encode(Sha256::digest(&bytes)),extension);
                let path=temporary.path().join(&name);
                std::fs::write(&path,&bytes).unwrap();
                originals.push((path,bytes));
                html.push_str(&format!("<div class=\"figure-group option-figure\" data-figure-id=\"figure-{identity}-{index}\"><img src=\"/assets/{name}\" alt=\"approved diagram\"><div class=\"figure-caption\">{}</div></div>",char::from(b'A'+index as u8)));
            }
            html.push_str("</div>");
            let source=json!({"id":identity,"source_key":format!("independent:{identity}"),"number":identity,"question_type":"选择题","chapter":format!("source-{identity}"),"lesson":"Arbitrary source","body_edited":true,"stem_html":html,"pages":[{"id":format!("page-{identity}"),"html":html}],"answer_html":""});
            let before=source.clone();
            let assets=Assets{root:temporary.path().into(),font_key:fonts.svg_key(),fonts:fonts.svg_fonts_shared(),cache:RefCell::new(HashMap::new()),converted:None};
            let metrics=Metrics{assets:&assets,fonts:&fonts};
            for format in [ExportFormat::Docx,ExportFormat::Pdf] {
                let input=ExportInput{request:ExportRequest{source:math_bank_core::export_input::ExportSource::Catalog{question_ids:vec![identity]},format,teacher:false,title:None,settings:None},title:"Mixed images".into(),filename:"test".into(),settings:json!({}),questions:vec![source.clone()]};
                let prepared=math_bank_core::print_content::prepare_print_questions(&input.questions,&input.settings,&metrics,&mut |src|assets.read(src).map(|a|a.bytes.to_vec())).unwrap();
                let mut doc=ExportDocument::from_prepared_shared_with_spec_and_progress(&input,&prepared.questions,"test",math_bank_render::PrintLayoutSpec::standard_a4(),&mut |src|assets.png_shared(src).map_err(|e|math_bank_render::RenderError::Invalid(e.to_string())),&mut |_,_|{}).unwrap();
                math_bank_render::fit_print_pages(&mut doc,&metrics);
                let mut sizes=vec![];
                pictures(&doc.questions[0].blocks,&mut sizes);
                assert_eq!(sizes.len(),4);
                for ((width,height),(w,h)) in sizes.iter().zip(dimensions) {
                    assert!((width.max(*height)-28.9).abs()<1e-5,"{sizes:?}");
                    assert!((width/height-f64::from(w)/f64::from(h)).abs()<1e-6);
                }
                observed.push(sizes);
                assert_eq!(input.questions,vec![before.clone()]);
            }
            assert_eq!(source,before);
            for (path,bytes) in originals { assert_eq!(std::fs::read(path).unwrap(),bytes); }
        }
        assert!(observed.windows(2).all(|pair|pair[0]==pair[1]));
    }
    #[test]
    #[ignore="requires an explicit read-only QA input snapshot"]
    fn inspect_selected_print_snapshot(){
        let root=std::path::PathBuf::from(std::env::var_os("MATH_BANK_PRINT_QA_ROOT").expect("explicit QA root"));
        assert!(root.is_absolute()&&root.ends_with("qa/restore-print-20261027"));
        let questions:Vec<Value>=serde_json::from_slice(&std::fs::read(root.join("selected-input.json")).unwrap()).unwrap();
        let asset_root=std::path::PathBuf::from(std::env::var_os("MATH_BANK_PRINT_QA_ASSETS").expect("read-only assets"));
        let mut fonts=PrintFonts::new(&std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/fonts")).unwrap();
        for q in &questions{fonts.check_html(q["stem_html"].as_str().unwrap_or("")).unwrap();}
        let assets=Assets{root:asset_root,font_key:fonts.svg_key(),fonts:fonts.svg_fonts_shared(),cache:RefCell::new(HashMap::new()),converted:None};
        let metrics=Metrics{assets:&assets,fonts:&fonts};
        let settings=json!({"space_mode":"auto","answer_space":3});
        let mut prepared=math_bank_core::print_content::prepare_print_questions(&questions,&settings,&metrics,&mut|source|assets.read(source).map(|a|a.bytes.to_vec())).unwrap();
        math_bank_core::print_rules::short_figure_rows::defer_auto_figure_rows(&mut prepared.questions,&questions,false).unwrap();
        std::fs::write(root.join("prepared.json"),serde_json::to_vec_pretty(&prepared.questions).unwrap()).unwrap();
        let input=ExportInput{request:ExportRequest{source:math_bank_core::export_input::ExportSource::Catalog{question_ids:vec![1]},format:ExportFormat::Docx,teacher:false,title:None,settings:None},title:"第2周周末作业".into(),filename:"第2周周末作业.docx".into(),settings,questions};
        let document=ExportDocument::from_prepared(&input,&prepared.questions,"restore-print",&mut|source|assets.png(source).map_err(|e|math_bank_render::RenderError::Invalid(e.to_string()))).unwrap();
        std::fs::write(root.join("native-raw.docx"),math_bank_render::docx_bytes_with_fonts(&document,&fonts.fonts).unwrap()).unwrap();
        std::fs::write(root.join("native-raw-print.html"),math_bank_render::print_html_with_fonts(&document,&fonts.fonts).unwrap()).unwrap();
    }

    #[test]
    #[ignore="requires explicit independent QA snapshots; does not open user workspace"]
    fn inspect_table_layout_snapshots(){
        let root=PathBuf::from(std::env::var_os("MATH_BANK_TABLE_QA_ROOT").expect("explicit QA directory"));
        let approved=PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../qa").canonicalize().unwrap();
        assert!(root.is_absolute()&&root.canonicalize().unwrap().starts_with(approved));
        let cases:Vec<Value>=serde_json::from_slice(&std::fs::read(root.join("cases.json")).unwrap()).unwrap();
        for case in cases {
            let name=case["name"].as_str().unwrap();assert!(name.chars().all(|c|c.is_ascii_alphanumeric()||c=='-'));
            let output=root.join("accepted");std::fs::create_dir_all(&output).unwrap();
            let target=output.join(format!("{name}.docx"));assert!(!target.exists(),"QA output must be new");
            let resolved=case["workspace"].as_str().map(|path|{
                let path=PathBuf::from(path);assert!(path.is_absolute()&&path.canonicalize().unwrap().starts_with(root.canonicalize().unwrap()));
                let workspace=Workspace::open(math_bank_core::WorkspaceConfig::new(path).unwrap()).unwrap();
                workspace.export_input(&serde_json::from_value(case["request"].clone()).unwrap()).unwrap()
            });
            let questions=resolved.as_ref().map(|i|i.questions.clone()).unwrap_or_else(||case["questions"].as_array().unwrap().clone());let before=questions.clone();
            let settings=resolved.as_ref().map(|i|i.settings.clone()).unwrap_or_else(||json!({"space_mode":"auto","answer_space":3}));
            let mut fonts=PrintFonts::new(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/fonts")).unwrap();
            for q in &questions {fonts.check_html(q["stem_html"].as_str().unwrap_or("")).unwrap();}
            let assets=Assets{root:root.join("assets"),font_key:fonts.svg_key(),fonts:fonts.svg_fonts_shared(),cache:RefCell::new(HashMap::new()),converted:None};
            let metrics=Metrics{assets:&assets,fonts:&fonts};
            let mut prepared=math_bank_core::print_content::prepare_print_questions(&questions,&settings,&metrics,&mut|source|assets.read(source).map(|a|a.bytes.to_vec())).unwrap();
            math_bank_core::print_rules::short_figure_rows::defer_auto_figure_rows(&mut prepared.questions,&questions,false).unwrap();
            let input=resolved.unwrap_or_else(||ExportInput{request:ExportRequest{source:math_bank_core::export_input::ExportSource::Catalog{question_ids:questions.iter().map(|q|q["id"].as_i64().unwrap()).collect()},format:ExportFormat::Docx,teacher:false,title:None,settings:None},title:case["title"].as_str().unwrap().into(),filename:format!("{name}.docx"),settings,questions});
            let mut document=ExportDocument::from_prepared(&input,&prepared.questions,"table-qa",&mut|source|assets.png(source).map_err(|e|math_bank_render::RenderError::Invalid(e.to_string()))).unwrap();
            if case["fit_pages"]==true {
                let cached=CachedMetrics::new(Metrics{assets:&assets,fonts:&fonts},8192,2*1024*1024);
                let report=math_bank_render::fit_print_pages_for_output(&mut document,&cached,true);
                std::fs::write(output.join(format!("{name}-fit.json")),serde_json::to_vec_pretty(&report).unwrap()).unwrap();
            }
            assert_eq!(input.questions,before);
            std::fs::write(&target,math_bank_render::docx_bytes_with_fonts(&document,&fonts.fonts).unwrap()).unwrap();
            std::fs::write(output.join(format!("{name}-model.json")),serde_json::to_vec_pretty(&document).unwrap()).unwrap();
            std::fs::write(output.join(format!("{name}-print.html")),math_bank_render::print_html_with_fonts(&document,&fonts.fonts).unwrap()).unwrap();
        }
    }
    #[test]
    #[ignore="creates explicitly requested independent high-fidelity QA only"]
    fn prepare_high_fidelity_fixture(){
        let root=PathBuf::from(std::env::var_os("MATH_BANK_EXPORT_QA_ROOT").unwrap());
        let approved=PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../qa").canonicalize().unwrap();
        assert!(root.is_absolute()&&root.canonicalize().unwrap().starts_with(approved));
        let path=root.join("quality-workspace");assert!(!path.exists());
        let workspace=Workspace::open(WorkspaceConfig::new(path.clone()).unwrap()).unwrap();
        let svg=br#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="30" viewBox="0 0 40 30"><path d="M2 26L20 3L38 26Z M20 3L20 26" stroke="black" stroke-width="0.15" fill="none"/><text x="19" y="3" font-family="Times New Roman" font-size="3">A</text><text x="0" y="29" font-family="Times New Roman" font-size="3">B</text><text x="37" y="29" font-family="Times New Roman" font-size="3">C</text></svg>"#;
        let raster=image::RgbImage::from_fn(1800,900,|x,y|if x%100<2||y%100<2{image::Rgb([0,0,0])}else{image::Rgb([255,255,255])});
        let mut png=Cursor::new(vec![]);image::DynamicImage::ImageRgb8(raster).write_to(&mut png,image::ImageFormat::Png).unwrap();
        let mut ids=vec![];
        for (index,bytes,extension) in [(0,svg.as_slice(),"svg"),(1,png.get_ref().as_slice(),"png")]{
            let name=format!("{}.{}",hex::encode(Sha256::digest(bytes)),extension);
            std::fs::write(workspace.config().assets_path().join(&name),bytes).unwrap();
            let html=format!("<p>高清输出通用验收：保留图形细线、文字及原始像素。已知 <math><mfrac><mn>1</mn><mn>2</mn></mfrac><mo>+</mo><msup><mi>x</mi><mn>2</mn></msup></math>，观察下图。</p><div class=\"figure-group\" data-figure-id=\"quality-{index}\"><img src=\"/assets/{name}\"></div>");
            let q=workspace.question_insert(json!({"source_key":format!("synthetic:quality:{index}"),"question_type":"解答题","group":"独立验收","chapter":"高保真输出","lesson":"通用边界","body_edited":true,"stem_html":html,"pages":[{"id":format!("quality-{index}"),"html":html}],"print_layout":{"figures":[{"id":format!("quality-{index}"),"role":"diagram","width_mm":60}]},"difficulty":3,"knowledge":[],"methods":[],"answer_html":"","notes":"","reviewed":false,"answer_reviewed":false})).unwrap();
            ids.push(q["id"].clone());
        }
        let requests=root.join("requests.json");let mut cases:Vec<Value>=serde_json::from_slice(&std::fs::read(&requests).unwrap()).unwrap();
        for format in ["docx","pdf"]{cases.push(json!({"name":format!("quality-{format}"),"workspace":path,"request":{"source":{"kind":"catalog","question_ids":ids},"format":format,"teacher":false,"title":"矢量及高分辨率题图验收"}}));}
        std::fs::write(requests,serde_json::to_vec_pretty(&cases).unwrap()).unwrap();
    }
    #[test]
    #[ignore="creates explicitly requested independent layout QA questions only"]
    fn prepare_figure_choice_boundary_fixture(){
        let root=PathBuf::from(std::env::var_os("MATH_BANK_TABLE_QA_ROOT").unwrap());
        let approved=PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../qa").canonicalize().unwrap();
        assert!(root.is_absolute()&&root.canonicalize().unwrap().starts_with(approved));
        assert!(!root.join("boundary-fixture.json").exists());
        let workspace=Workspace::open(WorkspaceConfig::new(root.join("workspace")).unwrap()).unwrap();
        let mut ids=vec![];
        let cases=[("shared",vec![30.,30.],vec![1,1]),("individual",vec![10.,10.],vec![60,60]),("mixed",vec![20.,20.,50.],vec![1,1,100]),("four",vec![20.;4],vec![1;4])];
        for(case,heights,lengths)in cases{
            let marker_html=format!("<p>候选比较验收：{case}，保持原图尺寸。</p>");
            let marker=workspace.question_insert(json!({"source_key":format!("synthetic:figure-choices:{case}:heading"),"question_type":"填空题","stem_html":marker_html,"pages":[{"id":format!("heading-{case}"),"html":marker_html}],"difficulty":3,"knowledge":[],"methods":[],"answer_html":"","notes":"","reviewed":false,"answer_reviewed":false})).unwrap();
            ids.push(marker["id"].clone());
            for(index,(height,length))in heights.iter().zip(lengths).enumerate(){
                let svg=format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"400\" height=\"{}\" viewBox=\"0 0 400 {}\"><rect width=\"400\" height=\"100%\" fill=\"white\"/><path d=\"M 30 30 L 370 30 L 200 {} Z\" fill=\"none\" stroke=\"black\" stroke-width=\"3\"/></svg>",height*400./34.,height*400./34.,height*400./34.-30.);
                let name=format!("{}.svg",hex::encode(Sha256::digest(svg.as_bytes())));
                for path in [workspace.config().assets_path(),root.join("assets")]{std::fs::write(path.join(&name),svg.as_bytes()).unwrap();}
                let fid=format!("{case}-{index}");let src=format!("/assets/{name}");
                let (kind,options)=if case=="mixed" {("填空题","")}else{("选择题","<div class=\"options\"><div>A.1</div><div>B.2</div><div>C.3</div><div>D.4</div></div>")};
                let html=format!("<p>{}</p>{options}<div class=\"figure-group\" data-figure-id=\"{fid}\"><img src=\"{src}\"></div>","完整条件".repeat(length));
                let q=workspace.question_insert(json!({"source_key":format!("synthetic:figure-choices:{case}:{index}"),"question_type":kind,"group":"独立验收","chapter":"候选比较","lesson":"图组联合选型","section":case,"body_edited":true,"stem_html":html,"pages":[{"id":fid,"html":html}],"print_layout":{"figures":[{"id":fid,"role":"diagram","complexity":"standard","width_mm":34}]},"difficulty":3,"knowledge":[],"methods":[],"answer_html":"","notes":"","reviewed":false,"answer_reviewed":false})).unwrap();
                ids.push(q["id"].clone());
            }
        }
        std::fs::write(root.join("boundary-fixture.json"),serde_json::to_vec_pretty(&json!({"question_ids":ids})).unwrap()).unwrap();
    }
    #[test]
    #[ignore="explicit independent export requests; hidden native rendering only"]
    fn inspect_workspace_export_requests(){
        let root=PathBuf::from(std::env::var_os("MATH_BANK_EXPORT_QA_ROOT").expect("explicit QA directory"));
        let project=PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let approved=["qa",".build/verify-exam-fixes",".build/verify-exam-fixes-r2"].map(|dir|project.join(dir).canonicalize());
        let directory=root.canonicalize().unwrap();
        assert!(root.is_absolute() && approved.iter().flatten().any(|base|directory.starts_with(base)));
        let cases:Vec<Value>=serde_json::from_slice(&std::fs::read(root.join("requests.json")).unwrap()).unwrap();
        let resources=PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources");
        let service=Arc::new(ExportService::new(&resources,&root.join("service-cache"),&root.join("service-webview")).unwrap());
        let completed=Arc::new(std::sync::atomic::AtomicBool::new(false));let completion=completed.clone();
        let output=root.join("service-exports");std::fs::create_dir(&output).unwrap();
        let exit=tauri::Builder::default().any_thread()
            .register_uri_scheme_protocol("math-print",|context,request|crate::export_service::print_response(context.app_handle(),context.webview_label(),&request))
            .setup(move|app|{
                app.manage(service.clone());let handle=app.handle().clone();
                std::thread::spawn(move||{
                    let result=(||->Result<Value,CoreError>{
                        let mut reports=vec![];
                        for case in cases{
                            let name=case["name"].as_str().unwrap();assert!(name.chars().all(|c|c.is_ascii_alphanumeric()||c=='-'));
                            let path=PathBuf::from(case["workspace"].as_str().unwrap());assert!(path.is_absolute()&&path.canonicalize().unwrap().starts_with(root.canonicalize().unwrap()));
                            let workspace=Arc::new(Workspace::open(WorkspaceConfig::new(path)?)?);
                            let mut request_value=case["request"].clone();
                            if let Some(ids)=case.get("basket_question_ids") {
                                let settings=case.get("basket_settings").cloned().unwrap_or_else(||json!({"space_mode":"auto","answer_space":3}));
                                let basket=workspace.basket_create(&json!({"name":"独立图表验收","question_ids":ids,"settings":settings}))?;
                                request_value["source"]=json!({"kind":"basket","basket_id":basket["id"]});
                            }
                            let request:ExportRequest=serde_json::from_value(request_value).map_err(invalid)?;
                            let input=workspace.export_input(&request)?;
                            let target=if input.is_multi_file_download(){let path=output.join(name);std::fs::create_dir(&path)?;path}else{output.join(format!("{name}.{}",input.request.format.extension()))};
                            if case["track_progress"]==true{
                                use tauri::Listener;
                                let events=Arc::new(Mutex::new(vec![]));let captured=events.clone();
                                let listener=handle.listen("task-progress",move|event|{if let Ok(value)=serde_json::from_str::<Value>(event.payload()){captured.lock().unwrap().push(value);}});
                                let tasks=Arc::new(crate::tasks::Tasks::new(workspace.clone(),handle.clone())?);
                                let service=service.clone();let app=handle.clone();let record=serde_json::to_value(&input.request)?;let tracked_workspace=workspace.clone();
                                let result=tauri::async_runtime::block_on(tasks.run("export",record,move|task|service.export_downloads(&app,tracked_workspace.config(),&input,&target,false,Some(&task)))).map_err(|e|invalid(e.message));
                                handle.unlisten(listener);
                                std::fs::write(output.join(format!("{name}-progress.json")),serde_json::to_vec_pretty(&*events.lock().unwrap())?)?;
                                reports.push(result?);
                            }else if case["capture_layout"]==true{
                                assert_eq!(input.download_files().len(),1);
                                reports.push(service.export_for_layout_review(&handle,workspace.config(),&input,&target,false,&root.join("diagnostics").join(name))?);
                            }else{reports.push(service.export_downloads(&handle,workspace.config(),&input,&target,false,None)?);}
                        }
                        Ok(json!({"exports":reports,"visible_windows_created":false}))
                    })();
                    let success=result.is_ok();let report=result.unwrap_or_else(|e|json!({"error":e.to_string()}));
                    let written=std::fs::write(output.join("report.json"),serde_json::to_vec_pretty(&report).unwrap()).is_ok();
                    completion.store(success&&written,std::sync::atomic::Ordering::SeqCst);handle.exit(if success&&written{0}else{1});
                });Ok(())
            }).build(crate::application_context()).unwrap().run_return(|_,event|{
                if let tauri::RunEvent::ExitRequested{code:None,api,..}=event{api.prevent_exit();}
            });
        assert_eq!(exit,0);assert!(completed.load(std::sync::atomic::Ordering::SeqCst));
    }
}
#[derive(Clone)]
struct OutputFile {
    id: String,
    path: PathBuf,
    format: ExportFormat,
    sha256: String,
}
impl ExportService {
    pub fn export_library(&self,workspace:&Workspace,target:&Path,validator:&dyn math_bank_core::course_package::CourseBinaryValidator,mut cancel:impl FnMut()->bool)->Result<Value,CoreError>{
        let fonts=PrintFonts::new(&self.resources.join("fonts"))?;
        let assets=Assets{root:workspace.config().assets_path(),font_key:fonts.svg_key(),fonts:fonts.svg_fonts_shared(),cache:RefCell::new(HashMap::new()),converted:Some(&self.converted_assets)};
        workspace.library_export_with_pages(target,validator,&mut cancel,&mut|question|{
            if question["content_version"]==3 && question["body_edited"]!=true {
                if let Some(pages)=question["course_layout"].as_array().filter(|p|!p.is_empty()) {
                      if math_bank_core::course_merge::matches_compatibility_pages(&question["pages"],pages)? {
                        return Ok(json!({"number":question["number"],"pages":pages}));
                    }
                }
            }
            let input=ExportInput{request:ExportRequest{source:math_bank_core::export_input::ExportSource::Catalog{question_ids:vec![]},format:ExportFormat::Html,teacher:false,title:None,settings:None},title:"题库".into(),filename:"题库.html".into(),settings:json!({}),questions:vec![question.clone()]};
            let document=ClassroomDocument::from_input(&input,env!("MATH_BANK_BUILD_REVISION"),"canonical-library").map_err(invalid)?;
            let mut pages=math_bank_render::classroom::canonical_classroom_pages(&document,&mut|source|{let a=assets.read(source).map_err(|e|math_bank_render::RenderError::Invalid(e.to_string()))?;Ok(ClassroomAsset{bytes:a.bytes.to_vec(),mime:a.mime.into(),width:a.width as f64,height:a.height as f64})}).map_err(invalid)?;
            pages.pop().ok_or_else(||invalid("题目没有可发布课堂页"))
        })
    }
    pub fn new(resources: &Path, cache: &Path, webview: &Path) -> Result<Self, CoreError> {
        let cache = cache.join("export-jobs");
        std::fs::create_dir_all(&cache)?;
        let pdfium_dir = resources.join("pdfium");
        if !pdfium_dir.is_absolute() {
            return Err(invalid("PDFium资源目录必须为绝对路径"));
        }
        let pdfium_dll = pdfium_dir.join("pdfium.dll");
        let metadata = std::fs::symlink_metadata(&pdfium_dll).map_err(invalid)?;
        if !metadata.is_file() || metadata.file_type().is_symlink() {
            return Err(invalid("PDFium必须为资源目录中的常规文件"));
        }
        Ok(Self {
            resources: resources.into(),
            cache,
            webview: webview.join("printing"),
            pages: Mutex::new(HashMap::new()),
            pdf_lock: Mutex::new(()),
            pdfium: std::sync::OnceLock::new(),
            layout_engine: math_bank_render::LayoutEngine::default(),
            converted_assets: ConvertedAssetCache::default(),
            outputs: Mutex::new(vec![]),
            viewers: Mutex::new(HashMap::new()),
        })
    }
    fn pdfium(&self) -> Result<&math_bank_render::PdfiumWorker, CoreError> {
        if let Some(worker) = self.pdfium.get() {
            return Ok(worker);
        }
        let worker = math_bank_render::PdfiumWorker::from_directory(&self.resources.join("pdfium"))
            .map_err(invalid)?;
        let _ = self.pdfium.set(worker);
        self.pdfium.get().ok_or_else(|| invalid("PDFium工作线程初始化失败"))
    }
    pub fn export(
        &self,
        app: &tauri::AppHandle,
        config: &WorkspaceConfig,
        input: &ExportInput,
        target: &Path,
        replace: bool,
        task: Option<&crate::tasks::Task>,
    ) -> Result<Value, CoreError> {
        self.export_inner(app,config,input,target,replace,task,None)
    }
    /// `target` is a folder for a multi-lesson printed download, otherwise a file.
    #[cfg(test)]
    pub(crate) fn export_downloads(&self,app:&tauri::AppHandle,config:&WorkspaceConfig,input:&ExportInput,target:&Path,replace:bool,task:Option<&crate::tasks::Task>)->Result<Value,CoreError>{
        self.export_downloads_with_diagnostics(app,config,input,target,replace,task,None)
    }
    pub(crate) fn export_downloads_with_diagnostics(&self,app:&tauri::AppHandle,config:&WorkspaceConfig,input:&ExportInput,target:&Path,replace:bool,task:Option<&crate::tasks::Task>,diagnostics:Option<&Path>)->Result<Value,CoreError>{
        self.export_batch(app,config,input,target,replace,task,diagnostics,None)
    }
    fn export_batch(&self,app:&tauri::AppHandle,config:&WorkspaceConfig,input:&ExportInput,target:&Path,replace:bool,task:Option<&crate::tasks::Task>,diagnostics:Option<&Path>,session:Option<(&Workspace,&str)>)->Result<Value,CoreError>{
        let groups;
        let files=if input.is_multi_file_download(){groups=input.download_files();groups.as_slice()}else{std::slice::from_ref(input)};
        if files.len()>1&&!target.is_dir(){return Err(invalid("分别保存需要选择已有文件夹"));}
        let mut saved=vec![];let mut used=HashSet::new();
        for (index,file) in files.iter().enumerate(){
            publish_file(session,&mut saved,files.len(),||{
                let path=if files.len()==1{target.to_path_buf()}else{download_target(target,&file.filename,replace,&mut used)};
                if let Some(task)=task {task.export_file(index,files.len(),file.request.format.extension(),&path.file_name().unwrap().to_string_lossy());task.checkpoint()?;}
                let directory=diagnostics.map(|root| if files.len()==1 { root.to_path_buf() } else { root.join((index+1).to_string()) });
                match directory {
                    Some(root)=>self.export_inner(app,config,file,&path,replace,task,Some(&root)),
                    None=>self.export(app,config,file,&path,replace,task),
                }
            })?;
            if let Some(task)=task{task.export_saved();}
        }
        if files.len()==1{saved[0]["file_count"]=1.into();return Ok(saved.remove(0));}
        Ok(json!({"file_count":files.len(),"files":saved,"questions":input.questions.len(),"source_revision":env!("MATH_BANK_BUILD_REVISION")}))
    }
    pub fn export_for_layout_review(&self,app:&tauri::AppHandle,config:&WorkspaceConfig,input:&ExportInput,target:&Path,replace:bool,diagnostics:&Path)->Result<Value,CoreError>{
        self.export_inner(app,config,input,target,replace,None,Some(diagnostics))
    }
    fn export_inner(&self,app:&tauri::AppHandle,config:&WorkspaceConfig,input:&ExportInput,target:&Path,replace:bool,task:Option<&crate::tasks::Task>,diagnostics:Option<&Path>)->Result<Value,CoreError>{
        let export_started=std::time::Instant::now();
        if let Some(task) = task {
            task.checkpoint()?;
            task.stage("读取字体和素材", 3);
        }
        let mut fonts = PrintFonts::new(&self.resources.join("fonts"))?;
        fonts.check_text(&input.title, false)?;
        let assets = Assets {
            root: config.assets_path(),
            font_key:fonts.svg_key(),fonts: fonts.svg_fonts_shared(),
            cache: RefCell::new(HashMap::new()),
            converted: Some(&self.converted_assets),
        };
        let mut report = json!({});
        let mut streamed=None;
        let bytes = if input.request.format == ExportFormat::Html {
            let document = ClassroomDocument::from_input(
                input,
                env!("MATH_BANK_BUILD_REVISION"),
                &format!("math-bank-{}", uuid::Uuid::new_v4().simple()),
            )
            .map_err(invalid)?;
            for (index,question) in document.questions.iter().enumerate() {
                if let Some(task)=task{task.work("整理课堂题目",5+(index*45/document.questions.len().max(1))as u8,Some((index,document.questions.len())));task.checkpoint()?;}
                fonts.check_text(&question.label, false)?;
                for entry in &question.path {
                    fonts.check_text(&entry.title, false)?;
                }
                fonts.check_text(&question.source.title, false)?;
                for page in &question.pages {
                    fonts.check_html(&page.html)?;
                    for figure in &page.figures {
                        fonts.check_text(&figure.label, false)?;
                    }
                }
                if document.teacher {
                    fonts.check_html(&question.answer_html)?;
                }
            }
            if let Some(task)=task{task.stage("生成HTML课件",75);}
            math_bank_render::classroom::classroom_html(&document, &fonts.fonts, &mut |source| {
                assets.classroom(source)
            })
            .map_err(invalid)?
            .into_bytes()
        } else {
            let t_export_start = std::time::Instant::now();
            if math_bank_core::answer_slots::enabled(&input.settings)? {fonts.check_html("<p>▲</p>")?;}
            for (index,question) in input.questions.iter().enumerate() {
                if let Some(task)=task{task.work("检查题目字体",5+(index*10/input.questions.len().max(1))as u8,Some((index,input.questions.len())));task.checkpoint()?;}
                for field in ["stem_html", "answer_html"] {
                    if field != "answer_html"
                        || input.request.teacher
                    {
                        if let Some(html) = question[field].as_str() {
                            fonts.check_html(html)?;
                        }
                    }
                }
                for page in question
                    .get("pages")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    if let Some(html) = page["html"].as_str() {
                        fonts.check_html(html)?;
                    }
                }
            }
            let t_fonts = t_export_start.elapsed();
            let t_prepare_start = std::time::Instant::now();
            let metrics = CachedMetrics::new(
                Metrics {
                    assets: &assets,
                    fonts: &fonts,
                },
                8192,
                2 * 1024 * 1024,
            );
            let layout_spec = math_bank_render::PrintLayoutSpec::from_export_settings(&input.settings).map_err(invalid)?;
            let inline_teacher = input.request.teacher && !matches!(input.settings["answer_layout"].as_str(),Some("end_full"|"end_compact"));
            let mut prepared = math_bank_core::print_content::prepare_print_questions_for_edition(
                &input.questions,
                &input.settings,
                &metrics,
                &mut |source| assets.read(source).map(|asset| asset.bytes.to_vec()),
                layout_spec.figure_area(),
                inline_teacher,
                || task.is_some_and(|task| task.cancelled()),
                &mut |done,total|if let Some(task)=task{task.work("整理打印题目",15+(done*10/total.max(1))as u8,Some((done,total)));},
            )?;
            drop(metrics);
            let old_fallbacks = fonts.fonts.glyph_fallbacks.len();
            for question in &prepared.questions {
                fonts.check_html(question["stem_html"].as_str().unwrap_or(""))?;
            }
            if fonts.fonts.glyph_fallbacks.len() != old_fallbacks {
                let metrics = CachedMetrics::new(
                    Metrics {
                        assets: &assets,
                        fonts: &fonts,
                    },
                    8192,
                    2 * 1024 * 1024,
                );
                prepared = math_bank_core::print_content::prepare_print_questions_for_edition(
                    &input.questions,
                    &input.settings,
                    &metrics,
                    &mut |source| assets.read(source).map(|asset| asset.bytes.to_vec()),
                    layout_spec.figure_area(),
                    inline_teacher,
                    ||task.is_some_and(|task|task.cancelled()),
                    &mut |done,total|if let Some(task)=task{task.work("复核题目字体",25+(done*5/total.max(1))as u8,Some((done,total)));},
                )?;
            }
            report = prepared.report;
            math_bank_core::print_rules::short_figure_rows::defer_auto_figure_rows_in(
                &mut prepared.questions,
                &input.questions,
                input.request.teacher,
                layout_spec.figure_area(),
            )?;
            let t_prepare = t_prepare_start.elapsed();
            let t_doc_start = std::time::Instant::now();
            let is_pdf_output = input.request.format == ExportFormat::Pdf;
            let metrics=CachedMetrics::new(Metrics{assets:&assets,fonts:&fonts},8192,2*1024*1024);
            let cancelled=||task.is_some_and(|t|t.cancelled());
            let render_error=|error|if cancelled(){CoreError::Cancelled}else{invalid(error)};
            let mut document = ExportDocument::from_prepared_cancellable(
                input,
                &prepared.questions,
                env!("MATH_BANK_BUILD_REVISION"),
                layout_spec,
                &mut |source| {
                    // Use fast exact-dimension SVG placeholders during layout; final
                    // stroke-calibrated DOCX PNGs / PDF vectors are materialized after
                    // page_fit settles every figure's physical width_mm × height_mm.
                    assets
                        .pdf_figure_shared(source)
                        .map_err(|error| math_bank_render::RenderError::Invalid(error.to_string()))
                },
                Some(&metrics),
                &mut |done,total|if let Some(task)=task{task.work("生成图文内容",30+(done*5/total.max(1))as u8,Some((done,total)));},
                &cancelled,
            )
            .map_err(render_error)?;
            let t_doc = t_doc_start.elapsed();
            let t_layout_start = std::time::Instant::now();
            let font_signature=fonts.layout_signature();
            let word_layout = input.request.format == ExportFormat::Docx;
            let level = if diagnostics.is_some() { math_bank_render::LayoutReportLevel::Detailed } else { math_bank_render::LayoutReportLevel::Summary };
            report["page_fit"]=self.layout_engine.layout_cancellable(&mut document,&metrics,font_signature.as_deref(),word_layout,level,&mut |p|if let Some(task)=task{task.work(p.stage,35+p.percent/2,Some((p.done,p.total)));},&cancelled).map_err(render_error)?;
            let t_layout = t_layout_start.elapsed();
            if let Some(directory)=diagnostics{
                std::fs::create_dir_all(directory)?;
                let structure=document.questions.iter().map(|q|json!({"id":q.stable_id,"kind":q.kind,"answer_lines":q.answer_lines,"group_start":q.figure_group_start,"group_end":q.figure_group_end,"keep_group":q.keep_figure_group,"tail_policy":q.tail_policy,"spacing_reduction":q.spacing_reduction,"tight_line_spacing":q.tight_line_spacing,"compact_spacing":q.compact_spacing,"keep_short_intro":q.keep_short_intro})).collect::<Vec<_>>();
                std::fs::write(directory.join("question-layout.json"),serde_json::to_vec_pretty(&structure)?)?;
            }
            if let Some(task)=task{task.checkpoint()?;}
            let t_output_start = std::time::Instant::now();
            let (vectors, stroke_report) =
                assets.materialize_calibrated_svgs(&mut document, is_pdf_output, &cancelled)?;
            report["stroke_calibration"] = stroke_report;
            let rendered_bytes = if input.request.format == ExportFormat::Docx {
                if let Some(directory)=diagnostics{std::fs::write(directory.join("print.html"),math_bank_render::print_html_with_fonts(&document,&fonts.fonts).map_err(invalid)?)?;}
                if let Some(task)=task{task.stage("写入Word文档",88);}
                streamed=Some(math_bank_core::output::write_atomic_stream(config,target,replace,|file|{
                    use std::io::Seek;
                    math_bank_render::stream_docx(&document,&fonts.fonts,&mut *file).map_err(invalid)?;
                    file.rewind()?;
                    let mut digest=Sha256::new();
                    std::io::copy(file,&mut digest)?;
                    if let Some(task)=task {task.saving()?;}
                    Ok(hex::encode(digest.finalize()))
                })?);
                Vec::new()
            } else {
                report["pdf_quality"]=json!({"profile":"high-fidelity","vector_assets":vectors.len(),"svg_text":"outlined","raster_images":"original-pixels-lossless-PNG","downsample":false,"whole_page_rasterization":false});
                let html = math_bank_render::print_html_with_vectors(&document, &fonts.fonts,&vectors)
                    .map_err(invalid)?;
                if let Some(directory)=diagnostics{std::fs::write(directory.join("print.html"),&html)?;}
                self.pdf(app, html.into_bytes(), task,&mut report)?
            };
            let t_output = t_output_start.elapsed();
            report["timing_ms"] = json!({
                "fonts_ms": t_fonts.as_millis() as u64,
                "prepare_ms": t_prepare.as_millis() as u64,
                "document_ms": t_doc.as_millis() as u64,
                "layout_ms": t_layout.as_millis() as u64,
                "output_ms": t_output.as_millis() as u64,
                "total_ms": t_export_start.elapsed().as_millis() as u64,
                "unique_assets": assets.cache.borrow().len(),
            });
            rendered_bytes
        };
        // Layout inspection is opt-in; ordinary exports follow the AI-reviewed layout.
        if input.request.format==ExportFormat::Html && let Some(directory)=diagnostics {
            let mut checked=self.check_classroom(app,bytes.clone(),directory,input.questions.len(),task)?;
            for page in checked["pages"].as_array_mut().unwrap(){
                if let Some(id)=page["question"].as_str(){
                    if let Some(question)=input.questions.iter().find(|q|q["id"].as_str().map(str::to_owned).unwrap_or_else(||q["id"].to_string())==id){
                        page["source_key"]=question["source_key"].clone();
                        page["source_question_id"]=question["source_question_id"].clone();
                    }
                }
            }
            checked["html_sha256"]=hex::encode(Sha256::digest(&bytes)).into();
            let report_path=directory.join("layout-report.json");
            std::fs::write(&report_path,serde_json::to_vec_pretty(&checked)?)?;
            report["layout"]=json!({"passed":checked["passed"],"rules_revision":checked["rules_revision"],"pages_checked":checked["pages"].as_array().unwrap().len()});
            report["layout"]["report"]=report_path.to_string_lossy().as_ref().into();
        }
        let publish=std::time::Instant::now();
        let (length,sha256)=if let Some(output)=streamed{output}else{
            if let Some(task)=task {task.saving()?;}
            (math_bank_core::output::write_atomic(config,target,&bytes,replace)?,hex::encode(Sha256::digest(&bytes)))
        };
        if report["pdf_ms"].is_object(){report["pdf_ms"]["publish"]=publish.elapsed().as_millis().into();}
        if let (Ok(p),Ok(v))=(self.converted_assets.pngs.lock(),self.converted_assets.vectors.lock()){
            report["conversion_cache_lifetime"]=json!({"hits":p.hits+v.hits,"misses":p.misses+v.misses,"evictions":p.evictions+v.evictions,"bytes":p.total_bytes+v.total_bytes});
        }
        report["saved_path"] = target.to_string_lossy().as_ref().into();
        report["filename"] = target
            .file_name()
            .unwrap()
            .to_string_lossy()
            .as_ref()
            .into();
        report["questions"] = input.questions.len().into();
        report["bytes"] = length.into();
        report["elapsed_ms"] = export_started.elapsed().as_millis().into();
        report["source_revision"] = env!("MATH_BANK_BUILD_REVISION").into();
        let output = OutputFile {
            id: uuid::Uuid::new_v4().simple().to_string(),
            path: target.into(),
            format: input.request.format.clone(),
            sha256,
        };
        report["output_id"] = output.id.clone().into();
        let mut outputs = self
            .outputs
            .lock()
            .map_err(|_| CoreError::LockUnavailable)?;
        outputs.push(output);
        if outputs.len() > 32 {
            outputs.remove(0);
        }
        Ok(report)
    }
    fn acquire_pdf_lock(&self, task: Option<&crate::tasks::Task>) -> Result<std::sync::MutexGuard<'_, ()>, CoreError> {
        loop {
            if let Some(task) = task { task.checkpoint()?; }
            match self.pdf_lock.try_lock() {
                Ok(guard) => return Ok(guard),
                Err(std::sync::TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(100)),
                Err(_) => return Err(CoreError::LockUnavailable),
            }
        }
    }
    fn check_classroom(&self,app:&tauri::AppHandle,html:Vec<u8>,output:&Path,questions:usize,task:Option<&crate::tasks::Task>)->Result<Value,CoreError>{
        if let Some(task)=task{task.stage("检查课堂布局",65);}
        let _serial = self.acquire_pdf_lock(task)?;
        let token=uuid::Uuid::new_v4().simple().to_string();
        self.pages.lock().map_err(|_|CoreError::LockUnavailable)?.insert(token.clone(),html.into());
        struct Guard<'a>{service:&'a ExportService,token:String,window:Option<tauri::WebviewWindow>}
        impl Drop for Guard<'_>{fn drop(&mut self){if let Some(window)=&self.window{let _=window.close();}if let Ok(mut pages)=self.service.pages.lock(){pages.remove(&self.token);}}}
        let mut guard=Guard{service:self,token:token.clone(),window:None};
        let handle=app.clone();let profile=self.webview.join("layout");let (sender,receiver)=mpsc::channel();
        app.run_on_main_thread(move||{
            let url=tauri::Url::parse(&format!("math-print://localhost/{token}")).unwrap();
            let result=WebviewWindowBuilder::new(&handle,format!("layout-check-{token}"),WebviewUrl::CustomProtocol(url))
                .title("课堂布局检查").inner_size(1280.,720.).visible(false).data_directory(profile)
                .on_navigation(move|url|url.path()==format!("/{token}")&&url.username().is_empty()&&url.password().is_none()&&url.port().is_none()
                    &&((url.scheme()=="math-print"&&url.host_str()==Some("localhost"))||(matches!(url.scheme(),"http"|"https")&&url.host_str()==Some("math-print.localhost"))))
                .build().map_err(|e|e.to_string());
            if let Err(mpsc::SendError(Ok(window)))=sender.send(result){let _=window.close();}
        }).map_err(invalid)?;
        guard.window=Some(receiver.recv_timeout(Duration::from_secs(20)).map_err(invalid)?.map_err(invalid)?);
        crate::layout_check::inspect(guard.window.as_ref().unwrap(),output,questions,||task.is_some_and(|t|t.cancelled()))
    }
    fn pdf(
        &self,
        app: &tauri::AppHandle,
        html: Vec<u8>,
        task: Option<&crate::tasks::Task>,
        report:&mut Value,
    ) -> Result<Vec<u8>, CoreError> {
        if let Some(task) = task {
            task.stage("等待PDF渲染", 86);
        }
        let queued=std::time::Instant::now();
        let _serial = self.acquire_pdf_lock(task)?;
        let building=std::time::Instant::now();
        let temporary = tempfile::Builder::new()
            .prefix("export-")
            .tempdir_in(&self.cache)?;
        let temporary=Arc::new(temporary);
        let token = uuid::Uuid::new_v4().simple().to_string();
        self.pages
            .lock()
            .map_err(|_| CoreError::LockUnavailable)?
            .insert(token.clone(), html.into());
        struct PageGuard<'a> {
            service: &'a ExportService,
            token: String,
        }
        impl Drop for PageGuard<'_> {
            fn drop(&mut self) {
                if let Ok(mut pages) = self.service.pages.lock() {
                    pages.remove(&self.token);
                }
            }
        }
        let _page = PageGuard {
            service: self,
            token: token.clone(),
        };
        let handle = app.clone();
        let profile = self.webview.clone();
        let (sender, receiver) = mpsc::channel();
        app.run_on_main_thread(move || {
            let label = format!("print-export-{token}");
            let url = tauri::Url::parse(&format!("math-print://localhost/{token}"))
                .expect("fixed print URI");
            let result = WebviewWindowBuilder::new(&handle, label, WebviewUrl::CustomProtocol(url))
                .title("打印导出")
                .inner_size(794., 1123.)
                .visible(false)
                .data_directory(profile)
                .on_navigation(move |url| {
                    url.path() == format!("/{token}")
                        && url.username().is_empty()
                        && url.password().is_none()
                        && url.port().is_none()
                        && ((url.scheme() == "math-print" && url.host_str() == Some("localhost"))
                            || (matches!(url.scheme(), "http" | "https")
                                && url.host_str() == Some("math-print.localhost")))
                })
                .build()
                .map_err(|error| error.to_string());
            if let Err(mpsc::SendError(Ok(window))) = sender.send(result) {
                let _ = window.close();
            }
        })
        .map_err(invalid)?;
        let window = receiver
            .recv_timeout(Duration::from_secs(20))
            .map_err(invalid)?
            .map_err(invalid)?;
        if let Some(task) = task {
            task.stage("渲染及校验PDF", 90);
        }
        struct WindowGuard(tauri::WebviewWindow);
        impl Drop for WindowGuard {fn drop(&mut self){let _=self.0.close();}}
        let guard=WindowGuard(window.clone());
        let built=building.elapsed();
        let pdfium = self.pdfium()?;
        let result = crate::pdf::print(&window, temporary.path().into(), pdfium, || {
            task.is_some_and(|task| task.cancelled())
        },Some(temporary.clone()))
        .map_err(invalid);
        drop(guard);
        if let Some(task) = task {
            task.checkpoint()?;
        }
        let mut validation=result?;
        report["pdf_ms"]=validation["timing_ms"].take();
        report["pdf_pages"]=validation["pages"].take();
        report["pdf_ms"]["queue"]=(building-queued).as_millis().into();
        report["pdf_ms"]["window"]=built.as_millis().into();
        std::fs::read(temporary.path().join("prototype.pdf")).map_err(Into::into)
    }
}

#[tauri::command]
pub(crate) async fn export_open(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    service: tauri::State<'_, Arc<ExportService>>,
    output_id: String,
) -> Result<(), CommandError> {
    require_main(&window)?;
    let owner = window.hwnd().map_err(failed)?.0 as usize;
    let service = service.inner().clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<(), CoreError> {
        let output = service
            .outputs
            .lock()
            .map_err(|_| CoreError::LockUnavailable)?
            .iter()
            .find(|output| output.id == output_id)
            .cloned()
            .ok_or_else(|| invalid("成果标识已过期，请从保存位置打开文件"))?;
        if output.format == ExportFormat::Docx {
            let input = math_bank_core::archive::AbsoluteFile::open(&output.path).map_err(invalid)?;
            let metadata = input.reader().map_err(invalid)?.metadata()?;
            if !metadata.is_file() || metadata.len() == 0 || metadata.len() > 512 * 1024 * 1024 {
                return Err(invalid("成果已被修改或覆盖，请从保存位置打开最新文件"));
            }
            return crate::file_dialogs::open_word(owner, &output.path);
        }
        use std::io::Read;
        let input = math_bank_core::archive::AbsoluteFile::open(&output.path).map_err(invalid)?;
        let mut bytes = vec![];
        input
            .reader()
            .map_err(invalid)?
            .take(512 * 1024 * 1024 + 1)
            .read_to_end(&mut bytes)?;
        drop(input);
        if bytes.len() > 512 * 1024 * 1024 || hex::encode(Sha256::digest(&bytes)) != output.sha256 {
            return Err(invalid("成果已被修改或覆盖，请从保存位置打开最新文件"));
        }
        let label = format!("export-view-{}", output.id);
        if let Some(window) = app.get_webview_window(&label) {
            window.show().map_err(invalid)?;
            window.set_focus().map_err(invalid)?;
            return Ok(());
        }
        let mime = if output.format == ExportFormat::Html {
            "text/html; charset=utf-8"
        } else {
            "application/pdf"
        };
        service
            .viewers
            .lock()
            .map_err(|_| CoreError::LockUnavailable)?
            .insert(output.id.clone(), (mime.into(), bytes.into()));
        let handle = app.clone();
        let failed_service = service.clone();
        let id = output.id;
        let profile = service.webview.clone();
        let (sender, receiver) = mpsc::channel();
        app.run_on_main_thread(move || {
            let token = id.clone();
            let title = output
                .path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("导出成果");
            let url = tauri::Url::parse(&format!("math-result://localhost/{id}"))
                .expect("fixed result URI");
            let result = WebviewWindowBuilder::new(&handle, label, WebviewUrl::CustomProtocol(url))
                .title(title)
                .inner_size(1200., 800.)
                .data_directory(profile)
                .on_navigation(move |url| {
                    url.path() == format!("/{token}")
                        && ((url.scheme() == "math-result" && url.host_str() == Some("localhost"))
                            || (matches!(url.scheme(), "http" | "https")
                                && url.host_str() == Some("math-result.localhost")))
                })
                .build()
                .map_err(|error| error.to_string());
            if result.is_err() {
                if let Ok(mut viewers) = failed_service.viewers.lock() {
                    viewers.remove(&id);
                }
            }
            if let Err(mpsc::SendError(Ok(window))) = sender.send(result) {
                let _ = window.close();
            }
        })
        .map_err(invalid)?;
        receiver
            .recv_timeout(Duration::from_secs(20))
            .map_err(invalid)?
            .map_err(invalid)?;
        Ok(())
    })
    .await
    .map_err(failed)?
    .map_err(Into::into)
}
pub(crate) fn result_response(
    app: &tauri::AppHandle,
    label: &str,
    request: &tauri::http::Request<Vec<u8>>,
) -> tauri::http::Response<Vec<u8>> {
    let token = request.uri().path().strip_prefix('/').unwrap_or("");
    let result = if request.method() == tauri::http::Method::GET
        && request.uri().query().is_none()
        && label == format!("export-view-{token}")
    {
        app.try_state::<Arc<ExportService>>().and_then(|service| {
            service
                .viewers
                .lock()
                .ok()
                .and_then(|viewers| viewers.get(token).cloned())
        })
    } else {
        None
    };
    let (status, mime, bytes) = result.map(|(mime, bytes)| (200, mime, bytes.to_vec())).unwrap_or((
        404,
        "text/plain".into(),
        vec![],
    ));
    tauri::http::Response::builder().status(status).header("Content-Type",mime).header("Content-Security-Policy","default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data: blob:; font-src data:; connect-src 'none'; frame-src 'none'; object-src 'none'; base-uri 'none'").body(bytes).unwrap()
}
pub(crate) fn viewer_event(window: &tauri::Window, event: &tauri::WindowEvent) {
    if matches!(event, tauri::WindowEvent::Destroyed) {
        if let Some(token) = window.label().strip_prefix("export-view-") {
            if let Some(service) = window.app_handle().try_state::<Arc<ExportService>>() {
                if let Ok(mut viewers) = service.viewers.lock() {
                    viewers.remove(token);
                }
            }
        }
    }
}
pub(crate) fn print_response(
    app: &tauri::AppHandle,
    label: &str,
    request: &tauri::http::Request<Vec<u8>>,
) -> tauri::http::Response<Vec<u8>> {
    let token = request.uri().path().strip_prefix('/').unwrap_or("");
    let bytes = if request.method() == tauri::http::Method::GET
        && request.uri().query().is_none()
        && (label == format!("print-export-{token}") || label==format!("layout-check-{token}"))
    {
        app.try_state::<Arc<ExportService>>().and_then(|service| {
            service
                .pages
                .lock()
                .ok()
                .and_then(|pages| pages.get(token).cloned())
        })
    } else {
        None
    };
    tauri::http::Response::builder().status(if bytes.is_some(){200}else{404}).header("Content-Type","text/html; charset=utf-8").header("Content-Security-Policy","default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data: blob:; font-src data:; connect-src 'none'; frame-src 'none'; object-src 'none'; base-uri 'none'").body(bytes.unwrap_or_default().to_vec()).unwrap()
}
#[tauri::command]
pub(crate) async fn export_start(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    workspace: tauri::State<'_, Arc<Workspace>>,
    service: tauri::State<'_, Arc<ExportService>>,
    tasks: tauri::State<'_, Arc<crate::tasks::Tasks>>,
    request: ExportRequest,
    workspace_session: Option<String>,
) -> Result<Option<Value>, CommandError> {
    require_main(&window)?;
    let owner = window.hwnd().map_err(failed)?.0 as usize;
    let workspace = workspace.inner().clone();
    let service = service.inner().clone();
    let tasks = tasks.inner().clone();
    let request_record = serde_json::to_value(&request).map_err(failed)?;
    let selected = tauri::async_runtime::spawn_blocking(move || {
        let session=match workspace_session { Some(value)=>value,None=>workspace.workspace_session()? };
        let start=std::time::Instant::now();
        let input = workspace.in_session(&session,|ws|ws.export_input(&request))?;
        let input_ms=start.elapsed().as_millis();
        let Some(target) = file_dialogs::select(
            owner,
            if input.is_multi_file_download() {FileDialog::ExportFolder}else{FileDialog::ExportSave(input.filename.clone(), request.format.clone())},
        )?
        else {
            return Ok::<_, CoreError>(None);
        };
        workspace.in_session(&session, |_|Ok(()))?;
        Ok(Some((workspace, input, target, session,input_ms)))
    })
    .await
    .map_err(failed)?
    .map_err(CommandError::from)?;
    let Some((workspace, input, target, session,input_ms)) = selected else {
        return Ok(None);
    };
    let queued=std::time::Instant::now();
    tasks
        .run("export", request_record, move |task| {
            let replace=!input.is_multi_file_download();
            workspace.in_session(&session, |_|Ok(()))?;
            let queue_ms=queued.elapsed().as_millis();
            let mut result=service.export_batch(&app, workspace.config(), &input, &target, replace, Some(&task), None, Some((&workspace,&session)))?;
            result["queue_ms"]=queue_ms.into();
            result["input_ms"]=input_ms.into();
            Ok(result)
        })
        .await
        .map(Some)
}

fn publish_file(session:Option<(&Workspace,&str)>,saved:&mut Vec<Value>,total:usize,render:impl FnOnce()->Result<Value,CoreError>)->Result<(),CoreError>{
    let result=match session {
        Some((ws,expected))=>ws.in_session(expected, |_|render()),
        None=>render(),
    };
    match result {
        Ok(report)=>{saved.push(report);Ok(())},
        Err(error) if saved.is_empty()=>Err(error),
        Err(error)=>Err(CoreError::PartialExport{message:format!("已保存 {} / {} 个文件；其余导出未完成：{error}",saved.len(),total),saved_files:std::mem::take(saved)}),
    }
}

fn download_target(directory:&Path,filename:&str,replace:bool,used:&mut HashSet<PathBuf>)->PathBuf{
    let name=Path::new(filename);let stem=name.file_stem().unwrap().to_string_lossy();let extension=name.extension().unwrap().to_string_lossy();
    let mut index=1;
    loop {
        let candidate=directory.join(if index==1{filename.to_owned()}else{format!("{stem}（{index}）.{extension}")});
        // Case-insensitive collisions must also be distinct on Windows.
        let key=PathBuf::from(candidate.to_string_lossy().to_lowercase());
        if !used.contains(&key)&&(replace||!candidate.exists()){used.insert(key);return candidate;}
        index+=1;
    }
}

#[cfg(test)]
mod batch_download_tests {
    use super::*;
    #[test]
    fn restore_between_files_rejects_stale_publication(){
        use math_bank_core::{archive::AbsoluteFile,backup_restore::ValidatedBackup};
        let dir=tempfile::tempdir().unwrap();
        let root=dir.path();
        let validator=Arc::new(crate::course_files::NativeCourseValidator::new(root).unwrap());
        let ws=Workspace::open(WorkspaceConfig::new(root.join("workspace")).unwrap()).unwrap().with_backup_validator(validator.clone());
        let session=ws.workspace_session().unwrap();
        let backup=root.join("backup.zip");
        ws.backup_create(&backup,||false).unwrap();
        let mut input=AbsoluteFile::open(&backup).unwrap();
        let checked=ValidatedBackup::open(&mut input,root,validator.as_ref(),||false).unwrap();
        let mut saved=vec![];
        let guard=Some((&ws,session.as_str()));
        publish_file(guard,&mut saved,2,||Ok(json!({"saved_path":"first"}))).unwrap();
        ws.backup_restore(&checked,||false).unwrap();
        assert!(matches!(publish_file(guard,&mut vec![],1,||panic!("stale dialog")),Err(CoreError::WorkspaceSessionChanged)));
        let error=publish_file(guard,&mut saved,2,||panic!("stale batch")).unwrap_err();
        assert!(matches!(error,CoreError::PartialExport{saved_files,..} if saved_files==vec![json!({"saved_path":"first"})]));
    }
    #[test]
    fn batch_download_names_do_not_overwrite_or_merge_same_titles(){
        let dir=tempfile::tempdir().unwrap();std::fs::write(dir.path().join("试卷.docx"),b"existing").unwrap();
        let mut used=HashSet::new();let one=download_target(dir.path(),"试卷.docx",false,&mut used);let two=download_target(dir.path(),"试卷.docx",false,&mut used);
        assert_eq!(one.file_name().unwrap(),"试卷（2）.docx");assert_eq!(two.file_name().unwrap(),"试卷（3）.docx");
        assert_eq!(std::fs::read(dir.path().join("试卷.docx")).unwrap(),b"existing");
        let a=download_target(dir.path(),"Paper.pdf",false,&mut used);let b=download_target(dir.path(),"paper.pdf",false,&mut used);assert_ne!(a.to_string_lossy().to_lowercase(),b.to_string_lossy().to_lowercase());
    }
}
