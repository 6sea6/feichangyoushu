//! Workspace maintenance CLI: space diagnostics, safe two-stage offline GC, recovery rotation,
//! and unified full-resolution asset optimization, including optional SVGO app_safe_p4.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::Arc;

use crate::course_files::NativeCourseValidator;
use math_bank_core::asset_maintenance::{AssetMigrationNormalizer, MigratedAssetOutput};
use math_bank_core::{CoreError, Workspace, WorkspaceConfig};
use math_bank_render::{
    CourseAssetKind, DEFAULT_PHOTO_WEBP_QUALITY, LossyWebpEncoder, SvgOptimizer,
    normalize_question_asset_with_encoders, svg_to_png, validate_workspace_asset,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

fn invalid(msg: impl ToString) -> CoreError {
    CoreError::InvalidInput(msg.to_string())
}

fn absolute(raw: &str) -> Result<PathBuf, CoreError> {
    let p = PathBuf::from(raw);
    if !p.is_absolute() {
        return Err(invalid("工作区维护 CLI 要求绝对路径"));
    }
    Ok(p)
}

struct NativeAssetMigrator {
    webp_python: Option<PathBuf>,
    svg: Option<RefCell<SvgoWorker>>,
}

struct SvgoWorker {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    reply: String,
}

impl SvgoWorker {
    fn start(node: &Path, script: &Path, module: Option<&Path>) -> Result<Self, CoreError> {
        let mut command = Command::new(node);
        command
            .arg(script)
            .arg("--json-lines")
            .env("NODE_DISABLE_COMPILE_CACHE", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        if let Some(module) = module {
            command.arg("--svgo-module").arg(module);
        }
        let mut child = command.spawn()?;
        let input = child.stdin.take().expect("piped stdin");
        let output = BufReader::new(child.stdout.take().expect("piped stdout"));
        let mut worker = Self { child, input, output, reply: String::new() };
        worker.output.read_line(&mut worker.reply)?;
        if worker.reply.trim_end() != "true" {
            return Err(invalid("SVGO 助手初始化失败，请检查 Node、脚本和 SVGO 模块路径"));
        }
        Ok(worker)
    }

    fn optimize(&mut self, bytes: &[u8]) -> io::Result<Option<String>> {
        let source = std::str::from_utf8(bytes).map_err(io::Error::other)?;
        let request = serde_json::to_vec(source).map_err(io::Error::other)?;
        self.input.write_all(&request)?;
        self.input.write_all(b"\n")?;
        self.reply.clear();
        if self.output.read_line(&mut self.reply)? == 0 {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "SVGO 助手意外退出"));
        }
        serde_json::from_str(&self.reply).map_err(io::Error::other)
    }
}

impl Drop for SvgoWorker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn default_svg_script() -> Result<PathBuf, CoreError> {
    let exe = std::env::current_exe()?;
    let cwd = std::env::current_dir()?;
    exe.ancestors()
        .skip(1)
        .chain(cwd.ancestors())
        .map(|dir| dir.join("migration/svg-optimize/optimize-svg.mjs"))
        .find(|script| script.is_file())
        .ok_or_else(|| invalid("未找到 migration/svg-optimize/optimize-svg.mjs，请指定 --svgo-script"))
}

const PY_WEBP_HELPER: &str = "import sys, io\nfrom PIL import Image\nw, h, alpha, q = int(sys.argv[1]), int(sys.argv[2]), int(sys.argv[3]), int(round(float(sys.argv[4])))\nraw = sys.stdin.buffer.read()\nmode = 'RGBA' if alpha else 'RGB'\nim = Image.frombytes(mode, (w, h), raw)\nbuf = io.BytesIO()\nim.save(buf, format='WEBP', quality=q, method=6)\nsys.stdout.buffer.write(buf.getvalue())\n";

impl NativeAssetMigrator {
    fn encode_webp_via_python(
        python: &Path,
        pixels: &[u8],
        width: u32,
        height: u32,
        has_alpha: bool,
        quality: f32,
    ) -> math_bank_render::Result<Vec<u8>> {
        let mut child = Command::new(python)
            .args([
                "-B",
                "-c",
                PY_WEBP_HELPER,
                &width.to_string(),
                &height.to_string(),
                if has_alpha { "1" } else { "0" },
                &format!("{quality:.1}"),
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(pixels)?;
        }
        let output = child.wait_with_output()?;
        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr);
            return Err(math_bank_render::RenderError::Invalid(format!(
                "WebP q={quality} 编码助手失败：{err}"
            )));
        }
        Ok(output.stdout)
    }
}

impl AssetMigrationNormalizer for NativeAssetMigrator {
    fn normalize(&self, bytes: &[u8], extension: &str) -> Result<MigratedAssetOutput, CoreError> {
        let webp = |pixels: &[u8], w, h, alpha, q| {
            let python = self.webp_python.as_deref().expect("WebP callback enabled");
            Self::encode_webp_via_python(python, pixels, w, h, alpha, q)
        };
        let worker_error = RefCell::new(None);
        let svg = |source: &[u8]| {
            let worker = self.svg.as_ref().expect("SVG callback enabled");
            match worker.borrow_mut().optimize(source) {
                Ok(Some(candidate)) => Ok(candidate.into_bytes()),
                Ok(None) => Err(math_bank_render::RenderError::Invalid("SVGO 拒绝此 SVG".into())),
                Err(error) => {
                    *worker_error.borrow_mut() = Some(error.to_string());
                    Err(error.into())
                }
            }
        };
        let result = normalize_question_asset_with_encoders(
            bytes,
            extension,
            self.webp_python.as_ref().map(|_| &webp as &LossyWebpEncoder<'_>),
            self.svg.as_ref().map(|_| &svg as &SvgOptimizer<'_>),
        ).map_err(invalid)?;
        // An asset rejection uses the original; a broken worker aborts before any writes.
        if let Some(error) = worker_error.into_inner() {
            return Err(invalid(format!("SVGO 助手通信失败：{error}")));
        }

        let route = serde_json::to_value(result.route)
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_else(|| format!("{:?}", result.route));
        Ok(MigratedAssetOutput {
            bytes: result.bytes,
            extension: result.extension,
            route,
            locked_peaks: result.locked_shading_peaks,
            white_cutoff: result.white_cutoff,
        })
    }
}

fn emit_report(config:&WorkspaceConfig, report:&Value, output_path:Option<&Path>)->Result<(),Box<dyn std::error::Error>>{
    if let Some(path)=output_path {
        math_bank_core::output::write_atomic(config,path,&serde_json::to_vec_pretty(report)?,true)?;
    }
    println!("{}", serde_json::to_string_pretty(report)?);
    Ok(())
}

struct MapAssetReplacer {
    replacements: BTreeMap<String, Vec<u8>>,
    matched: RefCell<std::collections::BTreeSet<String>>,
}

impl MapAssetReplacer {
    fn from_map_file(path: &Path) -> Result<Self, CoreError> {
        let raw = std::fs::read_to_string(path)?;
        let entries: BTreeMap<String, String> =
            serde_json::from_str(&raw).map_err(|e| invalid(format!("替换映射 JSON 无效：{e}")))?;
        if entries.is_empty() {
            return Err(invalid("替换映射为空"));
        }
        let mut replacements = BTreeMap::new();
        for (old_name, svg_raw_path) in entries {
            let lower = old_name.to_ascii_lowercase();
            let valid_key = lower
                .strip_suffix(".png")
                .or_else(|| lower.strip_suffix(".svg"))
                .is_some_and(|stem| stem.len() == 64 && stem.bytes().all(|b| b.is_ascii_hexdigit()));
            if !valid_key {
                return Err(invalid(format!("替换映射键须为 64 位小写 SHA256.png 或 SHA256.svg：{old_name}")));
            }
            let svg_path = absolute(&svg_raw_path)?;
            if !svg_path.is_file() {
                return Err(invalid(format!("目标 SVG 文件不存在：{}", svg_path.display())));
            }
            let bytes = std::fs::read(&svg_path)?;
            let virtual_path = format!("assets/{}.svg", hex::encode(Sha256::digest(&bytes)));
            let checked = validate_workspace_asset(&bytes, &virtual_path).map_err(|e| {
                invalid(format!("目标 SVG 校验失败（{old_name} -> {}）：{e}", svg_path.display()))
            })?;
            if checked.kind != CourseAssetKind::Svg {
                return Err(invalid(format!("目标文件不是有效 SVG：{old_name}")));
            }
            let png = svg_to_png(&bytes, &[]).map_err(|e| {
                invalid(format!("目标 SVG 无法由 resvg 渲染或含未转曲文字（{old_name}）：{e}"))
            })?;
            if png.len() <= 8 {
                return Err(invalid(format!("目标 SVG 渲染结果为空：{old_name}")));
            }
            replacements.insert(lower, bytes);
        }
        Ok(Self {
            replacements,
            matched: RefCell::new(std::collections::BTreeSet::new()),
        })
    }

    fn unmatched_keys(&self) -> Vec<String> {
        let matched = self.matched.borrow();
        self.replacements
            .keys()
            .filter(|k| !matched.contains(*k))
            .cloned()
            .collect()
    }
}

fn static_ext(ext: &str) -> Result<&'static str, CoreError> {
    match ext.to_ascii_lowercase().as_str() {
        "png" => Ok("png"),
        "jpg" => Ok("jpg"),
        "gif" => Ok("gif"),
        "webp" => Ok("webp"),
        "svg" => Ok("svg"),
        other => Err(invalid(format!("不支持的资产扩展名：{other}"))),
    }
}

impl AssetMigrationNormalizer for MapAssetReplacer {
    fn normalize(&self, bytes: &[u8], extension: &str) -> Result<MigratedAssetOutput, CoreError> {
        let ext = static_ext(extension)?;
        let sha = hex::encode(Sha256::digest(bytes));
        let key = format!("{sha}.{ext}");
        if let Some(svg_bytes) = self.replacements.get(&key) {
            self.matched.borrow_mut().insert(key);
            return Ok(MigratedAssetOutput {
                bytes: svg_bytes.clone(),
                extension: "svg",
                route: if ext == "svg" { "svg_trim_1px" } else { "png_to_tikz_svg" }.into(),
                locked_peaks: Vec::new(),
                white_cutoff: None,
            });
        }
        Ok(MigratedAssetOutput {
            bytes: bytes.to_vec(),
            extension: ext,
            route: "unchanged".into(),
            locked_peaks: Vec::new(),
            white_cutoff: None,
        })
    }
}

pub(crate) fn run(args: &[String], resources: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let command = args
        .get(1)
        .ok_or_else(|| invalid("用法：workspace space-report|gc-assets|prune-recovery|optimize-assets|audit-option-figures|normalize-option-layouts|replace-assets|compact-db|backup --data-dir <绝对路径>"))?;

    let mut values: BTreeMap<String, String> = BTreeMap::new();
    let mut flags: Vec<String> = Vec::new();
    let mut i = 2usize;
    while i < args.len() {
        let item = &args[i];
        if matches!(
            item.as_str(),
            "--quarantine" | "--purge-quarantine" | "--apply" | "--dry-run" | "--overwrite"
        ) {
            flags.push(item.clone());
            i += 1;
            continue;
        }
        if matches!(
            item.as_str(),
            "--data-dir" | "--report" | "--restore" | "--keep" | "--webp-q92-python" | "--output"
                | "--svgo-node" | "--svgo-script" | "--svgo-module" | "--map"
        ) {
            if i + 1 >= args.len() {
                return Err(invalid(format!("{item} 缺少参数")).into());
            }
            if values.insert(item.clone(), args[i + 1].clone()).is_some() {
                return Err(invalid(format!("重复参数：{item}")).into());
            }
            i += 2;
            continue;
        }
        return Err(invalid(format!("不支持的 workspace 参数：{item}")).into());
    }

    let data_dir = absolute(
        values
            .get("--data-dir")
            .ok_or_else(|| invalid("缺少 --data-dir"))?,
    )?;
    let report_path = values.get("--report").map(|s| absolute(s)).transpose()?;
    let svgo_node = values.get("--svgo-node").map(|s| absolute(s)).transpose()?;
    let svgo_script = values.get("--svgo-script").map(|s| absolute(s)).transpose()?;
    let svgo_module = values.get("--svgo-module").map(|s| absolute(s)).transpose()?;
    if (svgo_script.is_some() || svgo_module.is_some()) && svgo_node.is_none() {
        return Err(invalid("--svgo-script 和 --svgo-module 需要 --svgo-node").into());
    }
    if svgo_node.is_some() && command != "optimize-assets" {
        return Err(invalid("SVGO 参数仅用于 workspace optimize-assets").into());
    }
    let config = WorkspaceConfig::new(data_dir)?;
    if command == "compact-db" {
        if values.keys().any(|key| !matches!(key.as_str(), "--data-dir" | "--report"))
            || flags.len() > 1
            || flags.first().is_some_and(|flag| !matches!(flag.as_str(), "--apply" | "--dry-run"))
        {
            return Err(invalid("compact-db 只接受 --data-dir、--report 和一个执行模式").into());
        }
        let out = if flags.iter().any(|flag| flag == "--apply") {
            Workspace::open(config.clone())?.compact_database(false)?
        } else {
            Workspace::compact_database_report(&config)?
        };
        return emit_report(&config,&out,report_path.as_deref());
    }
    let preview=||math_bank_core::ReadOnlySnapshot::open(config.clone());
    let writable=||Workspace::open(config.clone());
    let out = match command.as_str() {
        "audit-option-figures" => {
            if !flags.is_empty() || values.keys().any(|k|!matches!(k.as_str(),"--data-dir"|"--report")){
                return Err(invalid("只接受 --data-dir 和 --report").into());
            }
            preview()?.audit_option_figures(|bytes|svg_to_png(bytes,&[]).ok())?
        }
        "space-report" => preview()?.space_report()?,
        "gc-assets" => {
            if let Some(run_id) = values.get("--restore") {
                writable()?.gc_restore_quarantine(run_id)?
            } else if flags.iter().any(|f| f == "--purge-quarantine") {
                writable()?.gc_purge_quarantine()?
            } else {
                let quarantine = flags.iter().any(|f| f == "--quarantine");
                if quarantine {writable()?.gc_assets(true)?} else {preview()?.gc_preview()?}
            }
        }
        "prune-recovery" => {
            let keep: usize = values
                .get("--keep")
                .ok_or_else(|| invalid("prune-recovery 需要 --keep <N>"))?
                .parse()
                .map_err(invalid)?;
            let apply = flags.iter().any(|f| f == "--apply");
            if apply {writable()?.prune_recovery(keep,false)?} else {preview()?.prune_preview(keep)?}
        }
        "optimize-assets" => {
            let apply = flags.iter().any(|f| f == "--apply");
            let webp_python = values.get("--webp-q92-python").map(PathBuf::from);
            let svg = if let Some(node) = svgo_node {
                let script = match svgo_script {
                    Some(script) => script,
                    None => default_svg_script()?,
                };
                Some(RefCell::new(SvgoWorker::start(&node, &script, svgo_module.as_deref())?))
            } else {
                None
            };
            let migrator = NativeAssetMigrator { webp_python, svg };
            let mut report = if apply {writable()?.optimize_assets(&migrator,false)?} else {preview()?.optimize_preview(&migrator)?};
            if let Some(obj) = report.as_object_mut() {
                obj.insert(
                    "policy".into(),
                    json!({
                        "lineart": "adaptive_shading_locked_16_color_4bit_png",
                        "photo_color": if migrator.webp_python.is_some() {
                            format!("webp_q{:.0}", DEFAULT_PHOTO_WEBP_QUALITY)
                        } else {
                            "webp_vp8l_lossless_fallback".into()
                        },
                        "svg": if migrator.svg.is_some() { "svgo_app_safe_p4" } else { "untouched_original_bytes" },
                    }),
                );
            }
            report
        }
        "normalize-option-layouts" => {
            if values.keys().any(|k| !matches!(k.as_str(),"--data-dir"|"--report"))
                || flags.len()>1 || flags.iter().any(|f| !matches!(f.as_str(),"--apply"|"--dry-run")) {
                return Err(invalid("只接受 --data-dir、--report 和一个执行模式").into());
            }
            if flags.iter().any(|f|f=="--apply") {writable()?.normalize_option_layouts(false)?}
            else {preview()?.option_layout_preview()?}
        }
        "replace-assets" => {
            let map_path = absolute(
                values
                    .get("--map")
                    .ok_or_else(|| invalid("replace-assets 需要 --map <绝对JSON路径>"))?,
            )?;
            let apply = flags.iter().any(|f| f == "--apply");
            let replacer = MapAssetReplacer::from_map_file(&map_path)?;
            // Dry-run first when applying so unmatched keys abort before writing any file or DB row.
            let mut report=if apply {
                let ws=writable()?;
                let _ = ws.optimize_assets(&replacer, true)?;
                let unmatched = replacer.unmatched_keys();
                if !unmatched.is_empty() {
                    return Err(invalid(format!(
                        "替换映射中有 {} 项未命中当前在用资产，已中止写入（前 5 项：{}）",
                        unmatched.len(),
                        unmatched.iter().take(5).cloned().collect::<Vec<_>>().join(", ")
                    ))
                    .into());
                }
                replacer.matched.borrow_mut().clear();
                ws.optimize_assets(&replacer,false)?
            } else {preview()?.optimize_preview(&replacer)?};
            let unmatched = replacer.unmatched_keys();
            if let Some(obj) = report.as_object_mut() {
                obj.insert("mapped_entries".into(), json!(replacer.replacements.len()));
                obj.insert("unmatched_keys".into(), json!(unmatched));
            }
            report
        }
        "backup" => {
            let output = absolute(
                values
                    .get("--output")
                    .ok_or_else(|| invalid("backup 需要 --output <绝对zip路径>"))?,
            )?;
            let overwrite = flags.iter().any(|f| f == "--overwrite");
            let media = Arc::new(NativeCourseValidator::new(&resources.join("pdfium"))?);
            let verified_ws = writable()?.with_backup_validator(media);
            if overwrite {
                verified_ws.backup_create_replacing(&output, || false)?
            } else {
                verified_ws.backup_create(&output, || false)?
            }
        }
        _ => {
            return Err(invalid(format!("未知 workspace 子命令：{command}")).into());
        }
    };

    emit_report(&config,&out, report_path.as_deref())
}
