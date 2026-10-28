use flate2::{Compression, GzBuilder, read::MultiGzDecoder};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct OriginalMetadata {
    pub sha256: String,
    pub size: u64,
    pub stored_file: String,
}

#[derive(Debug, thiserror::Error)]
pub enum OriginalError {
    #[error("原稿工作区必须是无父级跳转的绝对目录")]
    InvalidWorkspace,
    #[error("原PDF完整性记录无效")]
    InvalidMetadata,
    #[error("原PDF保存路径无效")]
    InvalidStoredPath,
    #[error("原稿路径不允许符号链接、联接或重解析点：{0}")]
    UnsafePath(PathBuf),
    #[error("原稿路径类型不符：{0}")]
    UnexpectedFileType(PathBuf),
    #[error("原稿不是PDF文件；存储调用前还必须由PDF解析器校验")]
    InvalidPdfHeader,
    #[error("原PDF大小 {size} 超过本次读取上限 {maximum}")]
    SizeLimit { size: u64, maximum: u64 },
    #[error("原PDF大小校验失败，预期 {expected}，读取 {actual}")]
    SizeMismatch { expected: u64, actual: u64 },
    #[error("原PDF SHA256校验失败")]
    HashMismatch,
    #[error("已存在的原PDF与本次原始字节不一致")]
    ExistingContentMismatch,
    #[error("原PDF压缩文件损坏：{0}")]
    CorruptGzip(std::io::Error),
    #[error("原稿文件操作失败：{0}")]
    Io(#[from] std::io::Error),
}

struct DirectoryGuard {
    _handles: Vec<File>,
}

fn reject_reparse(path: &Path, metadata: &std::fs::Metadata) -> Result<(), OriginalError> {
    #[cfg(windows)]
    let reparse = {
        use std::os::windows::fs::MetadataExt;
        metadata.file_attributes() & 0x400 != 0
    };
    #[cfg(not(windows))]
    let reparse = metadata.file_type().is_symlink();
    if reparse {
        return Err(OriginalError::UnsafePath(path.into()));
    }
    Ok(())
}

fn open_directory(path: &Path) -> Result<File, OriginalError> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options
            .access_mode(0x80)
            .share_mode(0x1)
            .custom_flags(0x02000000 | 0x00200000);
    }
    let file = options.open(path)?;
    let metadata = file.metadata()?;
    reject_reparse(path, &metadata)?;
    if !metadata.is_dir() {
        return Err(OriginalError::UnexpectedFileType(path.into()));
    }
    Ok(file)
}

fn guard_directory(path: &Path, create: bool) -> Result<DirectoryGuard, OriginalError> {
    if !path.is_absolute()
        || path
            .components()
            .any(|component| matches!(component, Component::ParentDir))
    {
        return Err(OriginalError::InvalidWorkspace);
    }
    let mut prefix = PathBuf::new();
    let mut handles = Vec::new();
    for component in path.components() {
        prefix.push(component);
        if !prefix.is_absolute() {
            continue;
        }
        match std::fs::symlink_metadata(&prefix) {
            Ok(metadata) => reject_reparse(&prefix, &metadata)?,
            Err(error) if create && error.kind() == std::io::ErrorKind::NotFound => {
                match std::fs::create_dir(&prefix) {
                    Ok(()) => {}
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                    Err(error) => return Err(error.into()),
                }
            }
            Err(error) => return Err(error.into()),
        }
        handles.push(open_directory(&prefix)?);
    }
    Ok(DirectoryGuard { _handles: handles })
}

fn open_original(path: &Path) -> Result<File, OriginalError> {
    let metadata = std::fs::symlink_metadata(path)?;
    reject_reparse(path, &metadata)?;
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(0x1).custom_flags(0x00200000);
    }
    let file = options.open(path)?;
    let metadata = file.metadata()?;
    reject_reparse(path, &metadata)?;
    if !metadata.is_file() {
        return Err(OriginalError::UnexpectedFileType(path.into()));
    }
    Ok(file)
}

fn validated_path(
    workspace: &Path,
    metadata: &OriginalMetadata,
    maximum_size: u64,
) -> Result<(PathBuf, u64), OriginalError> {
    if metadata.sha256.len() != 64
        || !metadata
            .sha256
            .bytes()
            .all(|character| character.is_ascii_digit() || (b'a'..=b'f').contains(&character))
        || metadata.size == 0
    {
        return Err(OriginalError::InvalidMetadata);
    }
    let limit = metadata
        .size
        .checked_add(1)
        .ok_or(OriginalError::InvalidMetadata)?;
    if metadata.size > maximum_size {
        return Err(OriginalError::SizeLimit {
            size: metadata.size,
            maximum: maximum_size,
        });
    }
    let expected = format!("originals/{}.pdf.gz", metadata.sha256);
    if metadata.stored_file != expected {
        return Err(OriginalError::InvalidStoredPath);
    }
    Ok((
        workspace
            .join("originals")
            .join(format!("{}.pdf.gz", metadata.sha256)),
        limit,
    ))
}

fn consume_verified_original(
    workspace: &Path,
    metadata: &OriginalMetadata,
    maximum_size: u64,
    mut consume: impl FnMut(&[u8]) -> Result<(), OriginalError>,
) -> Result<(), OriginalError> {
    let (target, limit) = validated_path(workspace, metadata, maximum_size)?;
    let _guard = guard_directory(&workspace.join("originals"), false)?;
    let file = open_original(&target)?;
    let mut stream = MultiGzDecoder::new(file).take(limit);
    let mut digest = Sha256::new();
    let mut buffer = [0; 64 * 1024];
    let mut prefix = [0; 5];
    let mut prefix_length = 0;
    let mut actual = 0_u64;
    loop {
        let count = stream
            .read(&mut buffer)
            .map_err(OriginalError::CorruptGzip)?;
        if count == 0 {
            break;
        }
        actual = actual
            .checked_add(count as u64)
            .ok_or(OriginalError::InvalidMetadata)?;
        let needed = (prefix.len() - prefix_length).min(count);
        prefix[prefix_length..prefix_length + needed].copy_from_slice(&buffer[..needed]);
        prefix_length += needed;
        digest.update(&buffer[..count]);
        consume(&buffer[..count])?;
    }
    if actual != metadata.size {
        return Err(OriginalError::SizeMismatch {
            expected: metadata.size,
            actual,
        });
    }
    if hex::encode(digest.finalize()) != metadata.sha256 {
        return Err(OriginalError::HashMismatch);
    }
    if prefix_length != prefix.len() || &prefix != b"%PDF-" {
        return Err(OriginalError::InvalidPdfHeader);
    }
    Ok(())
}

pub fn read_original(
    workspace: &Path,
    metadata: &OriginalMetadata,
    maximum_size: u64,
) -> Result<Vec<u8>, OriginalError> {
    let mut bytes = Vec::new();
    consume_verified_original(workspace, metadata, maximum_size, |chunk| {
        bytes.extend_from_slice(chunk);
        Ok(())
    })?;
    Ok(bytes)
}

pub fn verify_original(
    workspace: &Path,
    metadata: &OriginalMetadata,
    maximum_size: u64,
) -> Result<(), OriginalError> {
    consume_verified_original(workspace, metadata, maximum_size, |_| Ok(()))
}

pub fn write_verified_original(
    workspace: &Path,
    metadata: &OriginalMetadata,
    maximum_size: u64,
    output: &mut impl Write,
) -> Result<(), OriginalError> {
    consume_verified_original(workspace,metadata,maximum_size,|chunk| {
        output.write_all(chunk)?;
        Ok(())
    })
}

pub fn store_original(workspace: &Path, raw: &[u8]) -> Result<OriginalMetadata, OriginalError> {
    if !raw.starts_with(b"%PDF-") {
        return Err(OriginalError::InvalidPdfHeader);
    }
    let digest = hex::encode(Sha256::digest(raw));
    let metadata = OriginalMetadata {
        stored_file: format!("originals/{digest}.pdf.gz"),
        sha256: digest,
        size: raw.len() as u64,
    };
    let (target, _) = validated_path(workspace, &metadata, metadata.size)?;
    let directory = workspace.join("originals");
    let _guard = guard_directory(&directory, true)?;
    match std::fs::symlink_metadata(&target) {
        Ok(existing) => {
            reject_reparse(&target, &existing)?;
            if read_original(workspace, &metadata, metadata.size)? != raw {
                return Err(OriginalError::ExistingContentMismatch);
            }
            return Ok(metadata);
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let mut temporary = tempfile::NamedTempFile::new_in(directory)?;
    {
        let mut encoder = GzBuilder::new()
            .mtime(0)
            .operating_system(255)
            .write(temporary.as_file_mut(), Compression::new(9));
        encoder.write_all(raw)?;
        encoder.finish()?.sync_all()?;
    }
    match temporary.persist_noclobber(&target) {
        Ok(file) => file.sync_all()?,
        Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => {
            if read_original(workspace, &metadata, metadata.size)? != raw {
                return Err(OriginalError::ExistingContentMismatch);
            }
        }
        Err(error) => return Err(error.error.into()),
    }
    Ok(metadata)
}

pub fn store_original_stream(
    workspace: &Path,
    input: &mut (impl Read + Seek),
) -> Result<OriginalMetadata, OriginalError> {
    input.seek(SeekFrom::Start(0))?;
    let mut prefix = [0; 5];
    input.read_exact(&mut prefix)?;
    if &prefix != b"%PDF-" {
        return Err(OriginalError::InvalidPdfHeader);
    }
    input.seek(SeekFrom::Start(0))?;
    let mut digest = Sha256::new();
    let mut size = 0_u64;
    let mut buffer = [0; 64 * 1024];
    loop {
        let count = input.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        digest.update(&buffer[..count]);
        size += count as u64;
    }
    let sha256 = hex::encode(digest.finalize());
    let metadata = OriginalMetadata {
        stored_file: format!("originals/{sha256}.pdf.gz"),
        sha256,
        size,
    };
    let (target, _) = validated_path(workspace, &metadata, metadata.size)?;
    let directory = workspace.join("originals");
    let _guard = guard_directory(&directory, true)?;
    if target.try_exists()? {
        verify_original(workspace, &metadata, metadata.size)?;
        return Ok(metadata);
    }
    input.seek(SeekFrom::Start(0))?;
    let mut temporary = tempfile::NamedTempFile::new_in(&directory)?;
    {
        let mut encoder = GzBuilder::new()
            .mtime(0)
            .operating_system(255)
            .write(temporary.as_file_mut(), Compression::new(9));
        std::io::copy(input, &mut encoder)?;
        encoder.finish()?.sync_all()?;
    }
    match temporary.persist_noclobber(&target) {
        Ok(file) => file.sync_all()?,
        Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error.error.into()),
    }
    verify_original(workspace, &metadata, metadata.size)?;
    Ok(metadata)
}
