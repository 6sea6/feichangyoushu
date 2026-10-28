use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};
use zip::{
    CompressionMethod, ZipArchive,
    read::{ArchiveOffset, Config},
};

const MIB: u64 = 1024 * 1024;

#[derive(Clone, Copy, Debug)]
pub struct ArchiveLimits {
    pub maximum_input_bytes: Option<u64>,
    pub maximum_expanded_bytes: u64,
    pub maximum_entries: u64,
    pub maximum_directory_bytes: u64,
    pub maximum_name_bytes: usize,
    pub maximum_path_depth: usize,
    pub maximum_path_index_bytes: u64,
}

impl ArchiveLimits {
    pub const fn course() -> Self {
        Self {
            maximum_input_bytes: Some(512 * MIB),
            maximum_expanded_bytes: 2 * 1024 * MIB,
            maximum_entries: 100_000,
            maximum_directory_bytes: 64 * MIB,
            maximum_name_bytes: 4096,
            maximum_path_depth: 64,
            maximum_path_index_bytes: 64 * MIB,
        }
    }

    pub const fn backup() -> Self {
        Self {
            maximum_input_bytes: None,
            maximum_expanded_bytes: 4 * 1024 * MIB,
            ..Self::course()
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ArchiveError {
    #[error("ZIP和目标必须使用无父级跳转的绝对路径")]
    InvalidAbsolutePath,
    #[error("路径不允许符号链接、联接或重解析点：{0}")]
    UnsafeFilesystemPath(PathBuf),
    #[error("路径不是需要的常规文件或目录：{0}")]
    UnexpectedFileType(PathBuf),
    #[error("目标目录已存在，不允许覆盖：{0}")]
    DestinationExists(PathBuf),
    #[error("ZIP输入大小 {actual} 超过上限 {maximum}")]
    InputLimit { actual: u64, maximum: u64 },
    #[error("ZIP实际累计展开 {actual} 字节，超过上限 {maximum}")]
    ExpandedLimit { actual: u64, maximum: u64 },
    #[error("ZIP元数据超过限制：{0}")]
    MetadataLimit(&'static str),
    #[error("ZIP结构无效：{0}")]
    InvalidArchive(&'static str),
    #[error("ZIP路径不安全或不受支持：{0}")]
    InvalidEntryPath(String),
    #[error("ZIP重复或大小写碰撞路径：{0}")]
    DuplicatePath(String),
    #[error("ZIP只接受未加密的常规文件：{0}")]
    UnsupportedEntry(String),
    #[error("ZIP条目实际大小与声明不一致：{name}，声明 {declared}，实际 {actual}")]
    EntrySizeMismatch {
        name: String,
        declared: u64,
        actual: u64,
    },
    #[error("ZIP操作已取消")]
    Cancelled,
    #[error("ZIP操作失败且暂存目录清理失败：{path}；原错误：{original}；清理错误：{cleanup}")]
    Cleanup {
        path: PathBuf,
        original: Box<ArchiveError>,
        cleanup: std::io::Error,
    },
    #[error("ZIP解析失败：{0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("ZIP文件操作失败：{0}")]
    Io(#[from] std::io::Error),
}

pub(crate) struct DirectoryGuard {
    _handles: Vec<File>,
}

pub struct AbsoluteFile {
    path: PathBuf,
    file: File,
    _directories: DirectoryGuard,
}

#[derive(Debug, Eq, PartialEq)]
pub struct ExtractedFile {
    pub relative_path: String,
    pub bytes: u64,
}

#[derive(Debug, Eq, PartialEq)]
pub struct ArchiveSummary {
    pub files: Vec<ExtractedFile>,
    pub expanded_bytes: u64,
}

fn absolute(path: &Path) -> Result<(), ArchiveError> {
    if !path.is_absolute()
        || path
            .components()
            .any(|part| matches!(part, Component::ParentDir))
    {
        return Err(ArchiveError::InvalidAbsolutePath);
    }
    Ok(())
}

fn reject_reparse(path: &Path, metadata: &std::fs::Metadata) -> Result<(), ArchiveError> {
    #[cfg(windows)]
    let reparse = {
        use std::os::windows::fs::MetadataExt;
        metadata.file_attributes() & 0x400 != 0
    };
    #[cfg(not(windows))]
    let reparse = metadata.file_type().is_symlink();
    if reparse {
        return Err(ArchiveError::UnsafeFilesystemPath(path.into()));
    }
    Ok(())
}

fn directory_handle(path: &Path) -> Result<File, ArchiveError> {
    let before = std::fs::symlink_metadata(path)?;
    reject_reparse(path, &before)?;
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options
            .access_mode(0x80)
            .share_mode(1)
            .custom_flags(0x02000000 | 0x00200000);
    }
    let handle = options.open(path)?;
    let metadata = handle.metadata()?;
    reject_reparse(path, &metadata)?;
    if !metadata.is_dir() {
        return Err(ArchiveError::UnexpectedFileType(path.into()));
    }
    Ok(handle)
}

pub(crate) fn guard_directories(path: &Path) -> Result<DirectoryGuard, ArchiveError> {
    absolute(path)?;
    let mut prefix = PathBuf::new();
    let mut handles = Vec::new();
    for part in path.components() {
        prefix.push(part);
        if prefix.is_absolute() {
            handles.push(directory_handle(&prefix)?);
        }
    }
    Ok(DirectoryGuard { _handles: handles })
}

pub(crate) fn create_guarded_directory(path: &Path) -> Result<DirectoryGuard, ArchiveError> {
    absolute(path)?;
    let mut prefix = PathBuf::new();
    let mut handles = Vec::new();
    for part in path.components() {
        if let Component::Normal(value) = part {
            validate_component(value.to_str().ok_or(ArchiveError::InvalidAbsolutePath)?)?;
        }
        prefix.push(part);
        if !prefix.is_absolute() { continue; }
        match std::fs::symlink_metadata(&prefix) {
            Ok(metadata) => reject_reparse(&prefix,&metadata)?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                match std::fs::create_dir(&prefix) {
                    Ok(()) => {},
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {},
                    Err(error) => return Err(error.into()),
                }
            },
            Err(error) => return Err(error.into()),
        }
        handles.push(directory_handle(&prefix)?);
    }
    Ok(DirectoryGuard { _handles: handles })
}

impl AbsoluteFile {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, ArchiveError> {
        let path = path.as_ref();
        absolute(path)?;
        for part in path.components() {
            if let Component::Normal(value) = part {
                let value = value.to_str().ok_or(ArchiveError::InvalidAbsolutePath)?;
                validate_component(value)?;
            }
        }
        let directories =
            guard_directories(path.parent().ok_or(ArchiveError::InvalidAbsolutePath)?)?;
        let before = std::fs::symlink_metadata(path)?;
        reject_reparse(path, &before)?;
        let mut options = OpenOptions::new();
        options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(1).custom_flags(0x00200000);
        }
        let file = options.open(path)?;
        let metadata = file.metadata()?;
        reject_reparse(path, &metadata)?;
        if !metadata.is_file() {
            return Err(ArchiveError::UnexpectedFileType(path.into()));
        }
        Ok(Self {
            path: path.into(),
            file,
            _directories: directories,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn reader(&self) -> Result<File, ArchiveError> {
        Ok(Self::open(&self.path)?.file)
    }
}

pub(crate) fn validate_component(component: &str) -> Result<(), ArchiveError> {
    let base = component
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end_matches(' ')
        .to_ascii_uppercase();
    let reserved = matches!(
        base.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CLOCK$" | "CONIN$" | "CONOUT$"
    ) || ["COM", "LPT"].iter().any(|prefix| {
        base.strip_prefix(prefix).is_some_and(|suffix| {
            matches!(
                suffix,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
    });
    if component.is_empty()
        || matches!(component, "." | "..")
        || component.ends_with(['.', ' '])
        || reserved
        || component.chars().any(|character| {
            character < ' ' || character == '\u{007f}' || "\\/:*?\"<>|".contains(character)
        })
    {
        return Err(ArchiveError::InvalidEntryPath(component.into()));
    }
    Ok(())
}

#[derive(Default)]
struct PathRegistry {
    spellings: HashMap<String, String>,
    files: HashSet<String>,
    directories: HashSet<String>,
    index_bytes: u64,
}

impl PathRegistry {
    fn register(&mut self, name: &str, limits: ArchiveLimits) -> Result<(), ArchiveError> {
        let mut prefix = String::new();
        let components: Vec<_> = name.split('/').collect();
        if components.len() > limits.maximum_path_depth {
            return Err(ArchiveError::MetadataLimit("路径层数"));
        }
        for (index, component) in components.iter().enumerate() {
            validate_component(component)?;
            if index > 0 {
                prefix.push('/');
            }
            prefix.push_str(component);
            let identity = crate::projection::casefold(&prefix);
            if self
                .spellings
                .get(&identity)
                .is_some_and(|previous| previous != &prefix)
            {
                return Err(ArchiveError::DuplicatePath(name.into()));
            }
            if !self.spellings.contains_key(&identity) {
                self.index_bytes = self
                    .index_bytes
                    .checked_add(256 + 2 * identity.len() as u64 + prefix.len() as u64)
                    .filter(|total| *total <= limits.maximum_path_index_bytes)
                    .ok_or(ArchiveError::MetadataLimit("规范路径索引字节数"))?;
            }
            self.spellings.insert(identity.clone(), prefix.clone());
            let last = index + 1 == components.len();
            if self.files.contains(&identity) || last && self.directories.contains(&identity) {
                return Err(ArchiveError::DuplicatePath(name.into()));
            }
            if last {
                self.files.insert(identity);
            } else {
                self.directories.insert(identity);
            }
        }
        Ok(())
    }
}

struct CentralEntry {
    name: String,
    raw_name: Vec<u8>,
    flags: u16,
    compression: u16,
}

struct CentralDirectory {
    start: u64,
    ending: u64,
    length: u64,
    zip64_record: Option<u64>,
    entries: Vec<CentralEntry>,
}

struct VerifiedZipReader<'a> {
    source: &'a mut File,
    directory: &'a CentralDirectory,
    metadata_only: &'a Cell<bool>,
    position: u64,
    discovering: bool,
    discovered: bool,
}

impl Read for VerifiedZipReader<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let available = self.directory.length.saturating_sub(self.position);
        let count = buffer.len().min(available.try_into().unwrap_or(usize::MAX));
        if count == 0 {
            return Ok(0);
        }
        if self.metadata_only.get() && self.discovering {
            buffer[..count].fill(0);
            for (index, byte) in b"PK\x05\x06".iter().enumerate() {
                let offset = self.directory.ending + index as u64;
                if offset >= self.position && offset - self.position < count as u64 {
                    buffer[(offset - self.position) as usize] = *byte;
                }
            }
            self.discovered |= self.position <= self.directory.ending
                && self.position + count as u64 >= self.directory.ending + 4;
            self.position += count as u64;
            return Ok(count);
        }
        if self.metadata_only.get() && self.position < self.directory.start {
            return Err(std::io::Error::other(
                "ZIP metadata reader escaped verified directory",
            ));
        }
        self.source.seek(SeekFrom::Start(self.position))?;
        let read = self.source.read(&mut buffer[..count])?;
        self.position += read as u64;
        Ok(read)
    }
}

impl Seek for VerifiedZipReader<'_> {
    fn seek(&mut self, position: SeekFrom) -> std::io::Result<u64> {
        let target = match position {
            SeekFrom::Start(target) => Some(target),
            SeekFrom::Current(change) => self.position.checked_add_signed(change),
            SeekFrom::End(change) => self.directory.length.checked_add_signed(change),
        }
        .ok_or_else(|| std::io::Error::other("ZIP seek overflow"))?;
        if self.metadata_only.get() {
            if self.discovering {
                if self.discovered
                    && matches!(position, SeekFrom::Start(_))
                    && target == self.directory.ending
                {
                    self.discovering = false;
                }
            } else if target != self.position
                && target != self.directory.start
                && target != self.directory.ending
                && !self
                    .directory
                    .zip64_record
                    .is_some_and(|record| target == record || target == self.directory.ending - 20)
            {
                return Err(std::io::Error::other(
                    "ZIP attempted an unverified footer candidate",
                ));
            }
        }
        self.position = target;
        Ok(target)
    }
}

fn open_verified_archive<'a>(
    source: &'a mut File,
    directory: &'a CentralDirectory,
    metadata_only: &'a Cell<bool>,
) -> Result<ZipArchive<VerifiedZipReader<'a>>, ArchiveError> {
    let archive = ZipArchive::with_config(
        Config {
            archive_offset: ArchiveOffset::Known(0),
        },
        VerifiedZipReader {
            source,
            directory,
            metadata_only,
            position: 0,
            discovering: true,
            discovered: false,
        },
    )?;
    metadata_only.set(false);
    Ok(archive)
}

fn number16(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes(bytes[offset..offset + 2].try_into().unwrap())
}

fn number32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn number64(bytes: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes(bytes[offset..offset + 8].try_into().unwrap())
}

fn bounds(start: u64, length: u64, maximum: u64) -> Result<u64, ArchiveError> {
    start
        .checked_add(length)
        .filter(|end| *end <= maximum)
        .ok_or(ArchiveError::InvalidArchive("ZIP字节边界越界"))
}

fn cancelled(check: &mut impl FnMut() -> bool) -> Result<(), ArchiveError> {
    if check() {
        return Err(ArchiveError::Cancelled);
    }
    Ok(())
}

fn preflight(
    file: &mut File,
    length: u64,
    limits: ArchiveLimits,
    check: &mut impl FnMut() -> bool,
) -> Result<CentralDirectory, ArchiveError> {
    cancelled(check)?;
    let tail_length = length.min(65_557) as usize;
    if tail_length < 22 {
        return Err(ArchiveError::InvalidArchive("缺少ZIP结束记录"));
    }
    file.seek(SeekFrom::Start(length - tail_length as u64))?;
    let mut tail = vec![0; tail_length];
    file.read_exact(&mut tail)?;
    let ending = (0..=tail.len() - 22)
        .rev()
        .find(|index| {
            &tail[*index..*index + 4] == b"PK\x05\x06"
                && *index + 22 + number16(&tail, *index + 20) as usize == tail.len()
        })
        .ok_or(ArchiveError::InvalidArchive("ZIP结束记录或注释边界无效"))?;
    let record = &tail[ending..];
    let ending_position = length - tail_length as u64 + ending as u64;
    if number16(record, 4) != 0
        || number16(record, 6) != 0
        || number16(record, 8) != number16(record, 10)
    {
        return Err(ArchiveError::InvalidArchive("不支持多卷ZIP"));
    }
    let mut count = u64::from(number16(record, 10));
    let mut size = u64::from(number32(record, 12));
    let mut start = u64::from(number32(record, 16));
    let mut directory_end = ending_position;
    let mut zip64_record = None;
    if count == u16::MAX as u64 || size == u32::MAX as u64 || start == u32::MAX as u64 {
        let locator_position = ending_position
            .checked_sub(20)
            .ok_or(ArchiveError::InvalidArchive("ZIP64 locator缺失"))?;
        file.seek(SeekFrom::Start(locator_position))?;
        let mut locator = [0; 20];
        file.read_exact(&mut locator)?;
        if &locator[..4] != b"PK\x06\x07"
            || number32(&locator, 4) != 0
            || number32(&locator, 16) != 1
        {
            return Err(ArchiveError::InvalidArchive("ZIP64 locator或卷数无效"));
        }
        let position = number64(&locator, 8);
        bounds(position, 56, locator_position)?;
        file.seek(SeekFrom::Start(position))?;
        let mut extended = [0; 56];
        file.read_exact(&mut extended)?;
        if number64(&extended, 4) > limits.maximum_directory_bytes.saturating_sub(12) {
            return Err(ArchiveError::MetadataLimit("ZIP64结束记录字节数"));
        }
        if &extended[..4] != b"PK\x06\x06"
            || number64(&extended, 4) < 44
            || bounds(
                position,
                number64(&extended, 4)
                    .checked_add(12)
                    .ok_or(ArchiveError::InvalidArchive("ZIP64长度溢出"))?,
                locator_position,
            )? != locator_position
            || number32(&extended, 16) != 0
            || number32(&extended, 20) != 0
            || number64(&extended, 24) != number64(&extended, 32)
        {
            return Err(ArchiveError::InvalidArchive("ZIP64记录或卷数无效"));
        }
        count = number64(&extended, 32);
        size = number64(&extended, 40);
        start = number64(&extended, 48);
        directory_end = position;
        zip64_record = Some(position);
    }
    if size > limits.maximum_directory_bytes {
        return Err(ArchiveError::MetadataLimit("中央目录字节数"));
    }
    if count > limits.maximum_entries {
        return Err(ArchiveError::MetadataLimit("条目数"));
    }
    if bounds(start, size, directory_end)? != directory_end || count > size / 46 {
        return Err(ArchiveError::InvalidArchive("中央目录位置或条目数无效"));
    }
    file.seek(SeekFrom::Start(start))?;
    let mut entries = Vec::new();
    let mut registry = PathRegistry::default();
    for _ in 0..count {
        cancelled(check)?;
        bounds(file.stream_position()?, 46, directory_end)?;
        let mut header = [0; 46];
        file.read_exact(&mut header)?;
        if &header[..4] != b"PK\x01\x02" || number16(&header, 34) != 0 {
            return Err(ArchiveError::InvalidArchive("中央目录条目或卷号无效"));
        }
        let name_length = number16(&header, 28) as usize;
        if name_length > limits.maximum_name_bytes {
            return Err(ArchiveError::MetadataLimit("路径字节数"));
        }
        let remaining = name_length as u64
            + u64::from(number16(&header, 30))
            + u64::from(number16(&header, 32));
        let next = bounds(file.stream_position()?, remaining, directory_end)?;
        let mut raw_name = vec![0; name_length];
        file.read_exact(&mut raw_name)?;
        let name = std::str::from_utf8(&raw_name)
            .map_err(|_| ArchiveError::InvalidArchive("路径必须为UTF-8或ASCII"))?
            .to_owned();
        registry.register(&name, limits)?;
        let flags = number16(&header, 8);
        let compression = number16(&header, 10);
        let unix_type = (number32(&header, 38) >> 16) & 0o170000;
        if flags & !0x080e != 0
            || !matches!(compression, 0 | 8)
            || number32(&header, 38) & 0x418 != 0
            || matches!(header[5], 3 | 19) && !matches!(unix_type, 0 | 0o100000)
        {
            return Err(ArchiveError::UnsupportedEntry(name));
        }
        entries.push(CentralEntry {
            name,
            raw_name,
            flags,
            compression,
        });
        file.seek(SeekFrom::Start(next))?;
    }
    if file.stream_position()? != directory_end {
        return Err(ArchiveError::InvalidArchive("中央目录包含未解释字节"));
    }
    Ok(CentralDirectory {
        start,
        ending: ending_position,
        length,
        zip64_record,
        entries,
    })
}

struct FilePlan {
    index: usize,
    name: String,
    declared: u64,
}

fn plans(
    source: &mut File,
    directory: &CentralDirectory,
    check: &mut impl FnMut() -> bool,
) -> Result<Vec<FilePlan>, ArchiveError> {
    let mut local_reader = source.try_clone()?;
    let metadata_only = Cell::new(true);
    let mut archive = open_verified_archive(source, directory, &metadata_only)?;
    if archive.offset() != 0
        || archive.central_directory_start() != directory.start
        || archive.len() != directory.entries.len()
    {
        return Err(ArchiveError::InvalidArchive("ZIP库与原始中央目录不一致"));
    }
    let mut plans = Vec::new();
    let mut ranges = Vec::new();
    for (index, expected) in directory.entries.iter().enumerate() {
        cancelled(check)?;
        let entry = archive.by_index_raw(index)?;
        if entry.name() != expected.name
            || entry.name_raw() != expected.raw_name
            || !entry.is_file()
            || entry.encrypted()
            || entry
                .unix_mode()
                .is_some_and(|mode| !matches!(mode & 0o170000, 0 | 0o100000))
            || !matches!(
                entry.compression(),
                CompressionMethod::Stored | CompressionMethod::Deflated
            )
        {
            return Err(ArchiveError::UnsupportedEntry(expected.name.clone()));
        }
        let header_start = entry.header_start();
        let data_start = entry.data_start();
        let end = bounds(data_start, entry.compressed_size(), directory.start)?;
        let compressed = entry.compressed_size();
        let declared = entry.size();
        let crc = entry.crc32();
        drop(entry);
        bounds(header_start, 30, directory.start)?;
        local_reader.seek(SeekFrom::Start(header_start))?;
        let mut local = [0; 30];
        local_reader.read_exact(&mut local)?;
        let name_length = number16(&local, 26) as usize;
        if &local[..4] != b"PK\x03\x04"
            || number16(&local, 6) != expected.flags
            || number16(&local, 8) != expected.compression
            || name_length != expected.raw_name.len()
            || bounds(
                header_start,
                30 + name_length as u64 + u64::from(number16(&local, 28)),
                directory.start,
            )? != data_start
        {
            return Err(ArchiveError::InvalidArchive("本地头与中央目录不一致"));
        }
        let mut raw_name = vec![0; name_length];
        local_reader.read_exact(&mut raw_name)?;
        if raw_name != expected.raw_name {
            return Err(ArchiveError::InvalidArchive("本地路径与中央目录不一致"));
        }
        if expected.flags & 8 == 0
            && (number32(&local, 14) != crc
                || number32(&local, 18) != u32::MAX
                    && u64::from(number32(&local, 18)) != compressed
                || number32(&local, 22) != u32::MAX && u64::from(number32(&local, 22)) != declared)
        {
            return Err(ArchiveError::InvalidArchive(
                "本地大小或CRC与中央目录不一致",
            ));
        }
        ranges.push((header_start, end));
        plans.push(FilePlan {
            index,
            name: expected.name.clone(),
            declared,
        });
    }
    ranges.sort_unstable();
    if ranges.windows(2).any(|pair| pair[0].1 > pair[1].0) {
        return Err(ArchiveError::InvalidArchive("ZIP条目压缩数据重叠"));
    }
    Ok(plans)
}

struct NewDirectory {
    path: PathBuf,
    _parent: DirectoryGuard,
    handles: Vec<File>,
    directories: HashSet<PathBuf>,
    owned: bool,
}

impl NewDirectory {
    fn create(path: &Path) -> Result<Self, ArchiveError> {
        absolute(path)?;
        let parent = guard_directories(path.parent().ok_or(ArchiveError::InvalidAbsolutePath)?)?;
        for part in path.components() {
            if let Component::Normal(value) = part {
                validate_component(value.to_str().ok_or(ArchiveError::InvalidAbsolutePath)?)?;
            }
        }
        match std::fs::create_dir(path) {
            Ok(()) => (),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                return Err(ArchiveError::DestinationExists(path.into()));
            }
            Err(error) => return Err(error.into()),
        }
        let mut result = Self {
            path: path.into(),
            _parent: parent,
            handles: Vec::new(),
            directories: HashSet::new(),
            owned: true,
        };
        result.handles.push(directory_handle(path)?);
        Ok(result)
    }

    fn file(&mut self, relative: &str) -> Result<File, ArchiveError> {
        let components: Vec<_> = relative.split('/').collect();
        let mut target = self.path.clone();
        for component in &components[..components.len() - 1] {
            target.push(component);
            if self.directories.insert(target.clone()) {
                std::fs::create_dir(&target)?;
                self.handles.push(directory_handle(&target)?);
            }
        }
        target.push(components.last().unwrap());
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(1).custom_flags(0x00200000);
        }
        Ok(options.open(target)?)
    }

    fn cleanup(&mut self) -> std::io::Result<()> {
        self.handles.clear();
        std::fs::remove_dir_all(&self.path)?;
        self.owned = false;
        Ok(())
    }
}

impl Drop for NewDirectory {
    fn drop(&mut self) {
        if self.owned {
            let _ = self.cleanup();
        }
    }
}

pub fn extract_to_new_directory(
    input: &mut AbsoluteFile,
    destination: &Path,
    limits: ArchiveLimits,
    mut is_cancelled: impl FnMut() -> bool,
) -> Result<ArchiveSummary, ArchiveError> {
    cancelled(&mut is_cancelled)?;
    let input_bytes = input.file.metadata()?.len();
    if let Some(maximum) = limits.maximum_input_bytes {
        if input_bytes > maximum {
            return Err(ArchiveError::InputLimit {
                actual: input_bytes,
                maximum,
            });
        }
    }
    let directory = preflight(&mut input.file, input_bytes, limits, &mut is_cancelled)?;
    let plans = plans(&mut input.file, &directory, &mut is_cancelled)?;
    cancelled(&mut is_cancelled)?;
    let mut staging = NewDirectory::create(destination)?;
    let result = (|| {
        let metadata_only = Cell::new(true);
        let mut archive = open_verified_archive(&mut input.file, &directory, &metadata_only)?;
        let mut expanded_bytes = 0_u64;
        let mut files = Vec::new();
        let mut buffer = [0; 64 * 1024];
        for plan in plans {
            cancelled(&mut is_cancelled)?;
            let mut entry = archive.by_index(plan.index)?;
            let mut output = staging.file(&plan.name)?;
            let mut actual = 0_u64;
            loop {
                cancelled(&mut is_cancelled)?;
                let available = limits
                    .maximum_expanded_bytes
                    .saturating_sub(expanded_bytes)
                    .saturating_add(1)
                    .min(buffer.len() as u64) as usize;
                let count = entry.read(&mut buffer[..available])?;
                if count == 0 {
                    break;
                }
                expanded_bytes = expanded_bytes.checked_add(count as u64).ok_or(
                    ArchiveError::ExpandedLimit {
                        actual: u64::MAX,
                        maximum: limits.maximum_expanded_bytes,
                    },
                )?;
                if expanded_bytes > limits.maximum_expanded_bytes {
                    return Err(ArchiveError::ExpandedLimit {
                        actual: expanded_bytes,
                        maximum: limits.maximum_expanded_bytes,
                    });
                }
                actual += count as u64;
                output.write_all(&buffer[..count])?;
            }
            if actual != plan.declared {
                return Err(ArchiveError::EntrySizeMismatch {
                    name: plan.name,
                    declared: plan.declared,
                    actual,
                });
            }
            output.sync_all()?;
            files.push(ExtractedFile {
                relative_path: plan.name,
                bytes: actual,
            });
        }
        Ok(ArchiveSummary {
            files,
            expanded_bytes,
        })
    })();
    match result {
        Ok(summary) => {
            staging.owned = false;
            Ok(summary)
        }
        Err(original) => match staging.cleanup() {
            Ok(()) => Err(original),
            Err(cleanup) => Err(ArchiveError::Cleanup {
                path: destination.into(),
                original: Box::new(original),
                cleanup,
            }),
        },
    }
}
