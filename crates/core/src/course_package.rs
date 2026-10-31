use crate::{CoreError, archive, course_merge, course_validation, strict_json};
use regex::Regex;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
    sync::OnceLock,
};

pub trait CourseBinaryValidator: Send + Sync {
    /// Renderer-owned compatibility check, in addition to core HTML safety.
    fn validate_formula_html(&self, _source: &str) -> Result<(), CoreError> { Ok(()) }
    fn validate_asset(&self, relative_path: &str, file: File) -> Result<(), CoreError>;
    fn validate_original(&self, relative_path: &str, file: File) -> Result<(), CoreError>;
    /// Called only after core checked the actual file bytes against their content address.
    fn validate_verified_asset(&self,path:&str,file:File)->Result<(),CoreError>{self.validate_asset(path,file)}
    fn validate_verified_original(&self,path:&str,file:File)->Result<(),CoreError>{self.validate_original(path,file)}
}

pub struct ValidatedCoursePackage {
    files: BTreeMap<String, archive::AbsoluteFile>,
    manifest: Value,
    digest: String,
    _staging: tempfile::TempDir,
}

fn invalid(message: impl Into<String>) -> CoreError {
    CoreError::InvalidInput(message.into())
}

fn archive_error(error: archive::ArchiveError) -> CoreError {
    match error {
        archive::ArchiveError::Cancelled => CoreError::Cancelled,
        error => invalid(error.to_string()),
    }
}

fn binary_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        Regex::new(r"^(?:assets/([0-9a-f]{64})\.(png|jpg|gif|webp|svg)|originals/([0-9a-f]{64})\.pdf)$")
            .unwrap()
    })
}

pub(crate) fn file_digest(file: &mut File) -> Result<(String, u64), CoreError> {
    file.seek(SeekFrom::Start(0))?;
    let mut digest = Sha256::new();
    let mut bytes = 0_u64;
    let mut buffer = [0; 64 * 1024];
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        bytes += count as u64;
        digest.update(&buffer[..count]);
    }
    file.seek(SeekFrom::Start(0))?;
    Ok((hex::encode(digest.finalize()), bytes))
}

impl ValidatedCoursePackage {
    pub fn open(
        input: &mut archive::AbsoluteFile,
        staging_parent: &Path,
        validator: &dyn CourseBinaryValidator,
        mut is_cancelled: impl FnMut() -> bool,
    ) -> Result<Self, CoreError> {
        Self::open_with_progress(input,staging_parent,validator,&mut is_cancelled,&mut|_,_|{})
    }

    pub fn open_with_progress(
        input:&mut archive::AbsoluteFile,staging_parent:&Path,validator:&dyn CourseBinaryValidator,
        mut is_cancelled:impl FnMut()->bool,progress:&mut dyn FnMut(&str,u8),
    )->Result<Self,CoreError>{
        if !staging_parent.is_absolute() {
            return Err(invalid("课程暂存目录必须为显式绝对路径"));
        }
        let staging = tempfile::Builder::new()
            .prefix("course-preview-")
            .tempdir_in(staging_parent)?;
        let extracted = staging.path().join("package");
        progress("解压并检查 ZIP 数据包",5);
        let summary = archive::extract_to_new_directory(
            input,
            &extracted,
            archive::ArchiveLimits::course(),
            &mut is_cancelled,
        )
        .map_err(archive_error)?;
        progress("检查清单与素材引用",20);
        let mut files = BTreeMap::new();
        for entry in summary.files {
            if entry.relative_path != "manifest.json"
                && !binary_pattern().is_match(&entry.relative_path)
            {
                return Err(invalid(format!(
                    "课程包包含不允许的文件：{}",
                    entry.relative_path
                )));
            }
            files.insert(
                entry.relative_path.clone(),
                archive::AbsoluteFile::open(extracted.join(&entry.relative_path))
                    .map_err(archive_error)?,
            );
        }
        let manifest_file = files
            .get("manifest.json")
            .ok_or_else(|| invalid("课程包缺少manifest.json"))?;
        let mut reader = manifest_file.reader().map_err(archive_error)?;
        const MANIFEST_LIMIT: usize = 64 * 1024 * 1024;
        let mut bytes = Vec::new();
        (&mut reader)
            .take(MANIFEST_LIMIT as u64 + 1)
            .read_to_end(&mut bytes)?;
        let manifest = strict_json::parse(&bytes, MANIFEST_LIMIT)
            .map_err(|error| invalid(error.to_string()))?;
        if manifest["version"].as_i64()!=Some(3){
            return Err(invalid("旧版课程数据包已停止导入，请使用新版 v3 数据包"));
        }
        course_validation::validate_manifest_structure(&manifest)?;
        for question in manifest["questions"].as_array().unwrap() {
            let check=|source:&str,part:&str| validator.validate_formula_html(source).map_err(|error|invalid(format!("题目 {}（原题号 {}）{part}的公式无法导出 Word：{error}",question["id"].as_str().unwrap_or(""),question["number"].as_str().unwrap_or(""))));
            for page in question["pages"].as_array().unwrap() {check(page["html"].as_str().unwrap(),page["id"].as_str().unwrap_or("正文"))?;}
            if let Some(body)=question["answer_html"].as_str(){check(body,"答案")?;}
        }
        let declared: BTreeSet<_> = manifest["assets"]
            .as_array()
            .unwrap()
            .iter()
            .chain(manifest["originals"].as_array().unwrap())
            .map(|item| item["file"].as_str().unwrap())
            .collect();
        let actual: BTreeSet<_> = files
            .keys()
            .map(String::as_str)
            .filter(|name| *name != "manifest.json")
            .collect();
        if declared != actual {
            return Err(invalid("素材清单含未引用文件或缺少素材/原稿"));
        }
        let total=actual.len();
        let asset_total=actual.iter().filter(|name|name.starts_with("assets/")).count();
        let(mut asset_done,mut original_done)=(0,0);
        for (index,name) in actual.into_iter().enumerate() {
            if is_cancelled() {
                return Err(CoreError::Cancelled);
            }
            let captures = binary_pattern().captures(name).unwrap();
            let expected = captures.get(1).or_else(|| captures.get(3)).unwrap();
            let mut reader = files[name].reader().map_err(archive_error)?;
            let (digest, _) = file_digest(&mut reader)?;
            if digest != expected.as_str() {
                return Err(invalid(format!("文件SHA256不符：{name}")));
            }
            if name.starts_with("assets/") {
                asset_done+=1;
                progress(&format!("校验题图 {asset_done}/{asset_total}"),25+(index*45/total.max(1)) as u8);
                validator.validate_verified_asset(name, reader)?;
            } else {
                original_done+=1;
                progress(&format!("校验 PDF 原稿 {original_done}/{}",total-asset_total),25+(index*45/total.max(1)) as u8);
                validator.validate_verified_original(name, reader)?;
            }
        }
        let digest = course_merge::baseline(&manifest)?;
        Ok(Self {
            files,
            manifest,
            digest,
            _staging: staging,
        })
    }

    pub fn manifest(&self) -> &Value {
        &self.manifest
    }

    pub fn records(&self, created_at: &str) -> Result<Vec<Value>, CoreError> {
        course_merge::records_from_validated(&self.manifest, created_at)
    }

    pub fn digest(&self) -> &str {
        &self.digest
    }

    pub fn binary_names(&self) -> impl Iterator<Item = &str> {
        self.files
            .keys()
            .map(String::as_str)
            .filter(|name| *name != "manifest.json")
    }

    pub fn binary_reader(&self, relative_path: &str) -> Result<File, CoreError> {
        if !binary_pattern().is_match(relative_path) {
            return Err(invalid("不是课程包中已校验的素材或原稿引用"));
        }
        let mut file = self
            .files
            .get(relative_path)
            .ok_or_else(|| invalid("课程包没有该素材或原稿"))?
            .reader()
            .map_err(archive_error)?;
        file.seek(SeekFrom::Start(0))?;
        Ok(file)
    }
}
