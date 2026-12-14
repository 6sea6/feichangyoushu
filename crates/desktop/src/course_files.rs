use math_bank_core::{CoreError, course_package::CourseBinaryValidator};
use std::{fs::File, io::{Read, Seek, SeekFrom}, path::{Path,PathBuf}};
use tauri::Manager;

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum Resource {
    Workspace { name: String },
    Preview { token: String, name: String },
}

fn invalid(message: impl std::fmt::Display) -> CoreError {
    CoreError::InvalidInput(message.to_string())
}

fn lower_hex(value: &str,length:usize) -> bool {
    value.len()==length && value.bytes().all(|character|character.is_ascii_digit() || (b'a'..=b'f').contains(&character))
}

fn asset_name(value: &str) -> bool {
    value.rsplit_once('.').is_some_and(|(digest,extension)|lower_hex(digest,64) && matches!(extension,"png"|"webp"|"svg"|"jpg"|"gif"))
}

pub(crate) fn resource_path(path: &str) -> Result<Resource, CoreError> {
    let parts:Vec<_>=path.split('/').collect();
    match parts.as_slice() {
        ["","workspace",name] if asset_name(name) => Ok(Resource::Workspace{name:(*name).into()}),
        ["","preview",token,name] if lower_hex(token,32) && asset_name(name) => Ok(Resource::Preview{token:(*token).into(),name:(*name).into()}),
        _ => Err(invalid("素材请求不属于已批准的逻辑资源")),
    }
}

pub(crate) struct NativeCourseValidator {
    pdfium_directory: PathBuf,
    verified:std::sync::Mutex<std::collections::HashSet<String>>,
}

impl NativeCourseValidator {
    pub fn new(pdfium_directory: &Path) -> Result<Self, CoreError> {
        if !pdfium_directory.is_absolute() {return Err(invalid("PDFium目录必须为显式绝对路径"));}
        Ok(Self{pdfium_directory:pdfium_directory.into(),verified:std::sync::Mutex::default()})
    }
    fn known(&self,path:&str)->bool{self.verified.lock().is_ok_and(|cache|cache.contains(path))}
    fn remember(&self,path:&str){if let Ok(mut cache)=self.verified.lock(){if cache.len()>=4096{cache.clear();}cache.insert(path.into());}}
}

pub(crate) fn asset_bytes(mut file: File) -> Result<Vec<u8>,CoreError> {
    file.seek(SeekFrom::Start(0))?;
    const MAXIMUM: u64=512*1024*1024;
    if file.metadata()?.len()>MAXIMUM {return Err(invalid("素材超过512MiB安全读取上限"));}
    let mut bytes=Vec::new();
    file.take(MAXIMUM+1).read_to_end(&mut bytes)?;
    if bytes.len() as u64>MAXIMUM {return Err(invalid("素材超过512MiB安全读取上限"));}
    Ok(bytes)
}

const MAX_VERIFIED_WORKSPACE_ASSETS: usize = 4096;

#[derive(Hash, Eq, PartialEq)]
struct VerifiedAssetKey {
    digest: [u8;32], extension: String, validator_version: u8,
}

static VERIFIED_WORKSPACE_ASSETS: std::sync::LazyLock<
    std::sync::Mutex<std::collections::HashSet<VerifiedAssetKey>>,
> = std::sync::LazyLock::new(|| std::sync::Mutex::new(std::collections::HashSet::new()));

fn asset_cache_key(name: &str, bytes: &[u8]) -> Result<VerifiedAssetKey, CoreError> {
    use sha2::{Digest, Sha256};
    let (expected, extension) = name.rsplit_once('.').ok_or_else(||invalid("素材名称无效"))?;
    let digest = Sha256::digest(bytes);
    if format!("{digest:x}") != expected { return Err(invalid("素材摘要不匹配")); }
    Ok(VerifiedAssetKey { digest: digest.into(), extension: extension.into(), validator_version: 1 })
}

fn is_verified_workspace_asset(key: &VerifiedAssetKey) -> bool {
    VERIFIED_WORKSPACE_ASSETS
        .lock()
        .is_ok_and(|cache| cache.contains(key))
}

fn remember_verified_workspace_asset(key: VerifiedAssetKey) {
    if let Ok(mut cache) = VERIFIED_WORKSPACE_ASSETS.lock() {
        if cache.len() >= MAX_VERIFIED_WORKSPACE_ASSETS {
            cache.clear();
        }
        cache.insert(key);
    }
}

fn cache_control_header(is_ok: bool, is_workspace: bool) -> &'static str {
    if is_ok && is_workspace {
        "public, max-age=31536000, immutable"
    } else {
        "no-store"
    }
}

fn stroke_width_query(query: Option<&str>, is_svg: bool) -> Result<Option<u16>, CoreError> {
    let Some(raw) = query else {
        return Ok(None);
    };
    if !is_svg {
        return Err(invalid("非SVG素材不允许附带线宽查询参数"));
    }
    let Some(digits) = raw.strip_prefix("sw=") else {
        return Err(invalid("素材协议只允许受控线宽参数"));
    };
    if digits.is_empty() || digits.len() > 4 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(invalid("线宽校准显示宽度无效"));
    }
    let width = digits.parse::<u16>().map_err(invalid)?;
    if !(20..=4096).contains(&width) {
        return Err(invalid("线宽校准显示宽度超出范围"));
    }
    Ok(Some(width))
}

pub(crate) fn respond(app:&tauri::AppHandle,label:&str,request:&tauri::http::Request<Vec<u8>>)->tauri::http::Response<Vec<u8>> {
    let result=(|| -> Result<(String,Vec<u8>,bool),CoreError> {
        if label!="main" || request.method()!=tauri::http::Method::GET {
            return Err(invalid("素材协议只允许主窗口只读请求"));
        }
        let workspace=app.try_state::<std::sync::Arc<math_bank_core::Workspace>>().ok_or_else(||invalid("工作区尚未就绪"))?;
        let (name, file, is_workspace)=match resource_path(request.uri().path())? {
            Resource::Workspace{name} => {
                let asset_path = workspace.config().assets_path().join(&name);
                let file=math_bank_core::archive::AbsoluteFile::open(&asset_path).map_err(invalid)?.reader().map_err(invalid)?;
                (name, file, true)
            },
            Resource::Preview{token,name} => {
                let imports=app.try_state::<std::sync::Arc<math_bank_core::course_import::CourseImports>>().ok_or_else(||invalid("预览服务尚未就绪"))?;
                let file=imports.preview_asset(&workspace,&token,&format!("assets/{name}"))?;
                (name, file, false)
            },
        };
        let display_width_px = stroke_width_query(request.uri().query(), name.ends_with(".svg"))?;
        let bytes=asset_bytes(file)?;
        let path=format!("assets/{name}");
        if is_workspace {
            let key = asset_cache_key(&name, &bytes)?;
            if !is_verified_workspace_asset(&key) {
                math_bank_render::validate_workspace_asset_serving(&bytes, &path).map_err(invalid)?;
                remember_verified_workspace_asset(key);
            }
        } else {
            math_bank_render::validate_workspace_asset(&bytes, &path).map_err(invalid)?;
        }
        let bytes = if let Some(width_px) = display_width_px {
            let outcome = math_bank_core::svg_stroke::calibrate_svg_for_display_width_px(
                &bytes,
                f64::from(width_px),
                math_bank_core::svg_stroke::TARGET_PREVIEW_STROKE_PX,
            );
            match outcome {
                math_bank_core::svg_stroke::StrokeCalibrationOutcome::Calibrated {
                    bytes: calibrated,
                    ..
                } => calibrated,
                _ => bytes,
            }
        } else {
            bytes
        };
        let mime=match name.rsplit_once('.').unwrap().1 {"png"=>"image/png","webp"=>"image/webp","svg"=>"image/svg+xml","jpg"=>"image/jpeg","gif"=>"image/gif",_=>unreachable!()};
        Ok((mime.into(), bytes, is_workspace))
    })();
    let (status,mime,bytes,cache_control)=match result {
        Ok((mime,bytes,is_workspace))=>(200,mime,bytes,cache_control_header(true,is_workspace)),
        Err(_)=>(404,"text/plain; charset=utf-8".into(),b"Approved resource unavailable".to_vec(),cache_control_header(false,false)),
    };
    tauri::http::Response::builder().status(status)
        .header("Content-Type",mime).header("X-Content-Type-Options","nosniff")
        .header("Cache-Control",cache_control)
        .header("Content-Security-Policy","default-src 'none'; sandbox; base-uri 'none'")
        .body(bytes).unwrap()
}

pub(crate) struct NativeEditedAssetValidator;
pub(crate) struct NativeFormulaRenderer;

impl math_bank_core::question_edit::FormulaRenderer for NativeFormulaRenderer {
    fn render(&self,html:&str)->Result<math_bank_core::question_edit::RenderedFormulas,CoreError> {
        let result=math_bank_render::latex::render_formulas(html).map_err(invalid)?;
        Ok(math_bank_core::question_edit::RenderedFormulas{html:result.html,warnings:result.warnings,sources:result.sources})
    }
}

impl math_bank_core::question_edit::EditedAssetValidator for NativeEditedAssetValidator {
    fn validate(&self, bytes: &[u8], extension: &str) -> Result<(), CoreError> {
        use sha2::{Digest,Sha256};
        let path=format!("assets/{}.{}",hex::encode(Sha256::digest(bytes)),extension);
        math_bank_render::validate_workspace_asset(bytes,&path).map_err(invalid)?;
        Ok(())
    }
    fn normalize_inline(
        &self,
        bytes: Vec<u8>,
        extension: &'static str,
    ) -> Result<(Vec<u8>, &'static str), CoreError> {
        let normalized = math_bank_render::normalize_question_asset(&bytes, extension).map_err(invalid)?;
        Ok((normalized.bytes, normalized.extension))
    }
}

impl math_bank_core::backup_restore::BackupBinaryValidator for NativeCourseValidator {
    fn validate_asset(&self,path:&str,file:File)->Result<(),CoreError> {
        let bytes=asset_bytes(file)?;
        math_bank_render::validate_workspace_asset(&bytes,path).map_err(invalid)?;
        Ok(())
    }
    fn validate_original(&self,path:&str,file:File)->Result<(),CoreError> {
        CourseBinaryValidator::validate_original(self,path,file)
    }
}

impl CourseBinaryValidator for NativeCourseValidator {
    fn validate_formula_html(&self,source:&str)->Result<(),CoreError>{
        math_bank_render::validate_formula_html(source).map(|_|()).map_err(invalid)
    }
    fn validate_verified_asset(&self,path:&str,file:File)->Result<(),CoreError>{
        if !self.known(path){math_bank_render::inspect_course_asset(&asset_bytes(file)?,path).map_err(invalid)?;self.remember(path);}Ok(())
    }
    fn validate_verified_original(&self,path:&str,file:File)->Result<(),CoreError>{
        if !self.known(path){self.validate_original(path,file)?;self.remember(path);}Ok(())
    }
    fn validate_asset(&self, path: &str, file: File) -> Result<(), CoreError> {
        let bytes=asset_bytes(file)?;
        math_bank_render::validate_course_asset(&bytes,path,&math_bank_render::CourseAssetExpectation{asset_id:"validated-package",file:path}).map_err(invalid)?;
        Ok(())
    }
    fn validate_original(&self, path: &str, file: File) -> Result<(), CoreError> {
        let expected=path.strip_prefix("originals/").and_then(|name|name.strip_suffix(".pdf")).filter(|digest|lower_hex(digest,64)).ok_or_else(||invalid("原稿逻辑引用无效"))?;
        let worker=math_bank_render::PdfiumWorker::from_directory(&self.pdfium_directory).map_err(invalid)?;
        let result=worker.validate_file(file).map_err(invalid)?;
        if result.sha256!=expected {return Err(invalid("原稿校验摘要不符"));}
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn one_page_pdf() -> Vec<u8> {
        let mut bytes=b"%PDF-1.4\n".to_vec();
        let mut offsets=vec![0];
        for (number,body) in [
            (1,"<< /Type /Catalog /Pages 2 0 R >>"),
            (2,"<< /Type /Pages /Kids [3 0 R] /Count 1 >>"),
            (3,"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 300] /Resources << >> /Contents 4 0 R >>"),
            (4,"<< /Length 4 >>\nstream\nq Q\nendstream"),
        ] {
            offsets.push(bytes.len());
            write!(bytes,"{number} 0 obj\n{body}\nendobj\n").unwrap();
        }
        let xref=bytes.len();
        write!(bytes,"xref\n0 5\n0000000000 65535 f \n").unwrap();
        for offset in &offsets[1..] { writeln!(bytes,"{offset:010} 00000 n ").unwrap(); }
        write!(bytes,"trailer\n<< /Size 5 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n").unwrap();
        bytes
    }

    #[test]
    fn resource_paths_are_exact_read_only_identities_not_filesystem_paths() {
        let name = format!("{}.svg","a".repeat(64));
        assert_eq!(resource_path(&format!("/workspace/{name}")).unwrap(),Resource::Workspace{name:name.clone()});
        let token="b".repeat(32);
        assert_eq!(resource_path(&format!("/preview/{token}/{name}")).unwrap(),Resource::Preview{token,name});
        for path in ["/workspace/../bank.sqlite3","/workspace/%2e%2e/bank.sqlite3","/workspace/C:/data.svg","/preview/no-token/a.svg","/workspace/a.svg?path=C:/file","//workspace/a.svg","/originals/a.pdf","/workspace/aaaaaaaa.svg/"] {
            assert!(resource_path(path).is_err(),"{path}");
        }
    }

    #[test]
    fn course_validation_really_decodes_svg_and_uses_the_pinned_pdfium_worker() {
        use sha2::{Digest,Sha256};
        let resources=Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/pdfium");
        let validator=NativeCourseValidator::new(&resources).unwrap();
        let svg=b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"20\" height=\"30\"><rect width=\"10\" height=\"10\"/></svg>";
        let name=format!("assets/{}.svg",hex::encode(Sha256::digest(svg)));
        let mut file=tempfile::tempfile().unwrap(); file.write_all(svg).unwrap();
        validator.validate_asset(&name,file).unwrap();
        let mut bad=tempfile::tempfile().unwrap(); bad.write_all(b"<svg onload=\"alert(1)\"/>").unwrap();
        assert!(validator.validate_asset(&name,bad).is_err());
        let pdf=one_page_pdf();
        let mut file=tempfile::tempfile().unwrap(); file.write_all(&pdf).unwrap();
        let name=format!("originals/{}.pdf",hex::encode(Sha256::digest(&pdf)));
        validator.validate_original(&name,file).unwrap();
        let bad_bytes=b"%PDF-1.7\nnot a readable PDF";
        let mut bad=tempfile::tempfile().unwrap(); bad.write_all(bad_bytes).unwrap();
        let name=format!("originals/{}.pdf",hex::encode(Sha256::digest(bad_bytes)));
        assert!(validator.validate_original(&name,bad).is_err());
    }

    #[test]
    fn real_formula_edit_is_native_mathml_and_preserves_unconvertible_original_with_warning() {
        use math_bank_core::WorkspaceConfig;
        let directory=tempfile::tempdir().unwrap();
        let workspace=math_bank_core::Workspace::open(WorkspaceConfig::new(directory.path().join("库")).unwrap()).unwrap();
        let question=workspace.question_insert(serde_json::json!({"source_key":"test:q","title":"公式编辑","stem_html":"<p>原题</p>","revision":1,"notes":"原备注","answer_reviewed":true})).unwrap();
        let changes=serde_json::json!({"stem_html":"<p>求 $\\frac{x^2}{\\sqrt{2}}$ 与 $\\frac$</p>"});
        let result=workspace.question_update_with_renderers(question["id"].as_i64().unwrap(),1,changes.as_object().unwrap().clone(),&NativeEditedAssetValidator,&NativeFormulaRenderer).unwrap();
        let html=result["stem_html"].as_str().unwrap();
        assert!(html.contains("<mfrac>")&&html.contains("<msqrt>")&&html.contains("<msup>"));
        assert!(html.contains("$\\frac$"));
        assert_eq!(result["needs_formula_review"],true);
        assert!(result["notes"].as_str().unwrap().starts_with("原备注\n公式未能自动转换"));
        assert_eq!(result["latex"],"\\frac{x^2}{\\sqrt{2}}\n\\frac");
        assert_eq!(result["answer_reviewed"],false);
        assert_eq!(result["revision"],2);
    }

    #[test]
    fn workspace_asset_verification_cache_invalidates_on_file_mutation_and_sets_cache_headers() {
        assert_eq!(cache_control_header(true, true), "public, max-age=31536000, immutable");
        assert_eq!(cache_control_header(true, false), "no-store");
        assert_eq!(cache_control_header(false, true), "no-store");
        assert_eq!(cache_control_header(false, false), "no-store");

        use sha2::{Digest,Sha256};
        let a = b"<svg width='1' height='2'/>";
        let b = b"<svg width='2' height='1'/>";
        let name = format!("{:x}.svg",Sha256::digest(a));
        remember_verified_workspace_asset(asset_cache_key(&name,a).unwrap());
        assert!(is_verified_workspace_asset(&asset_cache_key(&name,a).unwrap()));
        assert!(asset_cache_key(&name,b).is_err());
    }

    #[test]
    fn stroke_width_query_accepts_only_bounded_svg_display_width() {
        assert_eq!(stroke_width_query(None, true).unwrap(), None);
        assert_eq!(stroke_width_query(None, false).unwrap(), None);
        assert_eq!(stroke_width_query(Some("sw=224"), true).unwrap(), Some(224));
        assert!(stroke_width_query(Some("sw=224"), false).is_err());
        for bad in ["", "sw=", "sw=0", "sw=19", "sw=4097", "sw=-10", "sw=224&x=1", "path=C:/x", "sw=224.5"] {
            assert!(stroke_width_query(Some(bad), true).is_err(), "{bad}");
        }
    }
}
