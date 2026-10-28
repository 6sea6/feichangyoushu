use crate::{
    CoreError, archive,
    course_package::{ValidatedCoursePackage, file_digest},
    originals,
};
use regex::Regex;
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs::File,
    io::{Cursor, Read, Seek, Write},
    path::{Path, PathBuf},
};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct PublishedFile {
    path: String,
    sha256: String,
    bytes: u64,
    new: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Journal {
    version: u32,
    token: String,
    files: Vec<PublishedFile>,
    #[serde(default)]
    discard_unreferenced_new_assets: bool,
}

pub(crate) struct Publication {
    root: PathBuf,
    directory: PathBuf,
    journal: Journal,
    pub originals: HashMap<String, originals::OriginalMetadata>,
    _parent_guard: archive::DirectoryGuard,
    stage_guards: Vec<archive::DirectoryGuard>,
}

fn invalid(message: impl Into<String>) -> CoreError {
    CoreError::InvalidInput(message.into())
}

fn regular_metadata(path: &Path) -> Result<std::fs::Metadata, CoreError> {
    let metadata = std::fs::symlink_metadata(path)?;
    #[cfg(windows)]
    let reparse = {
        use std::os::windows::fs::MetadataExt;
        metadata.file_attributes() & 0x400 != 0
    };
    #[cfg(not(windows))]
    let reparse = metadata.file_type().is_symlink();
    if reparse || (!metadata.is_dir() && !metadata.is_file()) {
        return Err(invalid("课程发布暂存路径不允许重解析点或非常规目录"));
    }
    Ok(metadata)
}

fn regular_directory(path: &Path) -> Result<(), CoreError> {
    if !regular_metadata(path)?.is_dir() {
        return Err(invalid("课程发布暂存路径必须为常规目录"));
    }
    Ok(())
}

fn directory_guard(path: &Path) -> Result<archive::DirectoryGuard, CoreError> {
    archive::guard_directories(path).map_err(|error| invalid(error.to_string()))
}

// Keep the parent handle while removing individual entries. Missing children are
// normal after a process interruption; recursive deletion must never follow a
// replacement junction or require already deleted children to be present.
fn cleanup_stage(path: &Path) -> Result<(), CoreError> {
    let guard = directory_guard(path)?;
    for entry in std::fs::read_dir(path)? {
        let child = entry?.path();
        if regular_metadata(&child)?.is_dir() {
            cleanup_stage(&child)?;
        } else {
            std::fs::remove_file(child)?;
        }
    }
    drop(guard);
    std::fs::remove_dir(path)?;
    Ok(())
}

fn recovery_error(message: impl Into<String>) -> CoreError {
    CoreError::Io(std::io::Error::new(
        std::io::ErrorKind::InvalidData,
        message.into(),
    ))
}

fn marker(token: &str) -> String {
    format!("course_publication:{token}")
}

#[derive(Clone, Copy, PartialEq)]
enum PublicationState {
    Uncommitted,
    Committed,
    Cleanup,
}

fn publication_state(connection: &Connection, token: &str) -> Result<PublicationState, CoreError> {
    let value: Option<String> = connection
        .query_row(
            "SELECT value FROM workspace_meta WHERE key=?",
            [marker(token)],
            |row| row.get(0),
        )
        .optional()?;
    match value.as_deref() {
        Some("committed") => Ok(PublicationState::Committed),
        Some("cleanup") => Ok(PublicationState::Cleanup),
        None => Ok(PublicationState::Uncommitted),
        _ => Err(recovery_error("课程发布恢复状态无效，请恢复存储")),
    }
}

fn warn_uncommitted(connection: &Connection, token: &str) -> Result<(), CoreError> {
    connection.execute(
        "INSERT OR REPLACE INTO workspace_meta(key,value) VALUES (?,?)",
        [
            format!("course_recovery_warning:{token}"),
            "课程导入未提交且恢复记录不完整，已清理暂存；正式素材均保留，可能存在未引用的新素材"
                .into(),
        ],
    )?;
    Ok(())
}

fn reader(path: &Path) -> Result<File, CoreError> {
    archive::AbsoluteFile::open(path)
        .and_then(|file| file.reader())
        .map_err(|error| invalid(error.to_string()))
}

fn verify(path: &Path, entry: &PublishedFile) -> Result<(), CoreError> {
    let (digest, bytes) = file_digest(&mut reader(path)?)?;
    if digest != entry.sha256 || bytes != entry.bytes {
        return Err(invalid(format!("已有或暂存素材损坏：{}", entry.path)));
    }
    Ok(())
}

fn referenced(connection: &Connection, path: &str) -> Result<bool, CoreError> {
    for table in [
        "questions",
        "datasets",
        "snapshots",
        "baskets",
        "mistakes",
        "settings",
        "jobs",
    ] {
        if connection.query_row(
            &format!("SELECT EXISTS(SELECT 1 FROM {table} WHERE instr(payload,?)>0)"),
            [path],
            |row| row.get::<_, bool>(0),
        )? {
            return Ok(true);
        }
    }
    Ok(false)
}

impl Publication {
    pub fn prepare(root: &Path, package: &ValidatedCoursePackage) -> Result<Self, CoreError> {
        Self::prepare_binaries(
            root,
            package.binary_names().map(str::to_owned).collect(),
            false,
            |name| package.binary_reader(name),
        )
    }

    pub fn prepare_assets(
        root: &Path,
        assets: &BTreeMap<String, Vec<u8>>,
    ) -> Result<Self, CoreError> {
        let pattern = Regex::new(r"^assets/[0-9a-f]{64}\.(png|jpg|gif|webp|svg)$").unwrap();
        for (name, bytes) in assets {
            use sha2::{Digest, Sha256};
            if !pattern.is_match(name)
                || !name.starts_with(&format!("assets/{}.", hex::encode(Sha256::digest(bytes))))
            {
                return Err(invalid("编辑素材路径与原字节摘要不符"));
            }
        }
        Self::prepare_binaries(root, assets.keys().cloned().collect(), true, |name| {
            Ok(Cursor::new(assets.get(name).unwrap().as_slice()))
        })
    }

    fn prepare_binaries<R: Read + Seek>(
        root: &Path,
        names: Vec<String>,
        discard_unreferenced_new_assets: bool,
        mut binary_reader: impl FnMut(&str) -> Result<R, CoreError>,
    ) -> Result<Self, CoreError> {
        let parent = root.join(".course-imports");
        let parent_guard = archive::create_guarded_directory(&parent)
            .map_err(|error| invalid(error.to_string()))?;
        let directory = tempfile::Builder::new()
            .prefix("publication-")
            .tempdir_in(&parent)?;
        std::fs::create_dir(directory.path().join("assets"))?;
        std::fs::create_dir(directory.path().join("originals"))?;
        let stage_guards = [
            directory.path().to_path_buf(),
            directory.path().join("assets"),
            directory.path().join("originals"),
        ]
        .iter()
        .map(|path| directory_guard(path))
        .collect::<Result<Vec<_>, _>>()?;
        let mut originals = HashMap::new();
        let mut files = Vec::new();
        for name in &names {
            let mut input = binary_reader(name)?;
            let relative = if name.starts_with("assets/") {
                let path = directory.path().join(name);
                let mut options = std::fs::OpenOptions::new();
                options.write(true).create_new(true);
                #[cfg(windows)]
                {
                    use std::os::windows::fs::OpenOptionsExt;
                    options.share_mode(1).custom_flags(0x00200000);
                }
                let mut output = options.open(&path)?;
                std::io::copy(&mut input, &mut output)?;
                output.sync_all()?;
                name.to_owned()
            } else {
                let metadata = originals::store_original_stream(directory.path(), &mut input)
                    .map_err(|error| invalid(error.to_string()))?;
                let path = metadata.stored_file.clone();
                originals.insert(name.to_owned(), metadata);
                path
            };
            let (mut sha256, mut bytes) =
                file_digest(&mut reader(&directory.path().join(&relative))?)?;
            let target = root.join(&relative);
            let new = match std::fs::symlink_metadata(&target) {
                Ok(_) => false,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => true,
                Err(error) => return Err(error.into()),
            };
            if !new && name.starts_with("originals/") {
                let metadata = &originals[name];
                originals::verify_original(root, metadata, metadata.size)
                    .map_err(|error| invalid(error.to_string()))?;
                (sha256, bytes) = file_digest(&mut reader(&target)?)?;
            }
            let entry = PublishedFile {
                path: relative,
                sha256,
                bytes,
                new,
            };
            if !new {
                verify(&target, &entry)?;
            }
            files.push(entry);
        }
        let token = directory
            .path()
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .to_owned();
        let journal = Journal {
            version: 1,
            token,
            files,
            discard_unreferenced_new_assets,
        };
        // The final journal is the publication readiness boundary. A killed
        // writer leaves only a disposable temporary file, never a partial final.
        let mut record = tempfile::NamedTempFile::new_in(directory.path())?;
        record.write_all(serde_json::to_string(&journal)?.as_bytes())?;
        record.as_file().sync_all()?;
        record
            .persist_noclobber(directory.path().join("journal.json"))
            .map_err(|error| CoreError::Io(error.error))?
            .sync_all()?;
        Ok(Self {
            root: root.into(),
            directory: directory.keep(),
            journal,
            originals,
            _parent_guard: parent_guard,
            stage_guards,
        })
    }

    pub fn marker(&self) -> String {
        marker(&self.journal.token)
    }

    pub fn publish(&mut self) -> Result<(), CoreError> {
        for entry in &self.journal.files {
            let target = self.root.join(&entry.path);
            if !entry.new {
                verify(&target, entry)?;
                continue;
            }
            verify(&self.directory.join(&entry.path), entry)?;
            let parent = target.parent().unwrap();
            regular_directory(parent)?;
            let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
            std::io::copy(
                &mut reader(&self.directory.join(&entry.path))?,
                temporary.as_file_mut(),
            )?;
            temporary.as_file().sync_all()?;
            match temporary.persist_noclobber(&target) {
                Ok(file) => file.sync_all()?,
                Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error.error.into()),
            }
            verify(&target, entry)?;
        }
        Ok(())
    }

    pub fn rollback(&mut self, connection: &Connection) -> Result<(), CoreError> {
        for entry in &self.journal.files {
            if entry.new {
                let path = self.root.join(&entry.path);
                if std::fs::symlink_metadata(&path).is_ok() {
                    verify(&path, entry)?;
                    if !referenced(connection, &entry.path)? {
                        std::fs::remove_file(path)?;
                    }
                }
            }
        }
        self.remove_stage()
    }

    fn remove_stage(&mut self) -> Result<(), CoreError> {
        self.stage_guards.clear();
        cleanup_stage(&self.directory)
    }

    pub fn finish(&mut self, connection: &Connection) -> Result<(), CoreError> {
        for entry in &self.journal.files {
            let path = self.root.join(&entry.path);
            if self.journal.discard_unreferenced_new_assets
                && entry.new
                && !referenced(connection, &entry.path)?
            {
                // An interrupted edit cleanup may already have removed an
                // unused new file. Existing approved and referenced files must
                // always remain present and pass their original byte checks.
                match std::fs::symlink_metadata(&path) {
                    Ok(_) => {
                        verify(&path, entry)?;
                        std::fs::remove_file(path)?;
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(error) => return Err(error.into()),
                }
            } else {
                verify(&path, entry)?;
            }
        }
        // Once every committed target is verified, the stage becomes disposable.
        // Persist this phase before deleting even the journal, so a killed
        // cleanup is distinguishable from a damaged committed publication.
        if connection.execute(
            "UPDATE workspace_meta SET value='cleanup' WHERE key=? AND value='committed'",
            [self.marker()],
        )? != 1
        {
            return Err(recovery_error("课程发布清理状态无效"));
        }
        self.remove_stage()?;
        connection.execute("DELETE FROM workspace_meta WHERE key=?", [self.marker()])?;
        Ok(())
    }
}

pub(crate) fn recover(root: &Path, connection: &Connection) -> Result<(), CoreError> {
    let parent = root.join(".course-imports");
    let parent_guard = match std::fs::symlink_metadata(&parent) {
        Ok(_) => Some(directory_guard(&parent)?),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error.into()),
    };
    let pattern = Regex::new(
        r"^(assets/[0-9a-f]{64}\.(png|jpg|gif|webp|svg)|originals/[0-9a-f]{64}\.pdf\.gz)$",
    )
    .unwrap();
    let token_pattern = Regex::new(r"^publication-[A-Za-z0-9_-]+$").unwrap();
    let entries = if parent_guard.is_some() {
        std::fs::read_dir(&parent)?
            .map(|entry| entry.map(|entry| entry.path()))
            .collect::<Result<Vec<_>, _>>()?
    } else {
        Vec::new()
    };
    for path in entries {
        regular_directory(&path)?;
        let stage_guard = directory_guard(&path)?;
        let token = path
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| token_pattern.is_match(name))
            .ok_or_else(|| invalid("课程恢复记录身份无效"))?;
        let state = publication_state(connection, token)?;
        if state == PublicationState::Cleanup {
            drop(stage_guard);
            cleanup_stage(&path)?;
            connection.execute("DELETE FROM workspace_meta WHERE key=?", [marker(token)])?;
            continue;
        }
        let is_committed = state == PublicationState::Committed;
        let journal_path = path.join("journal.json");
        match std::fs::symlink_metadata(&journal_path) {
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                if is_committed {
                    return Err(recovery_error("已提交课程的发布记录缺失，请从备份恢复存储"));
                }
                drop(stage_guard);
                cleanup_stage(&path)?;
                continue;
            }
            Err(error) => return Err(error.into()),
        }
        use std::io::Read;
        let mut bytes = Vec::new();
        reader(&journal_path)?
            .take(64 * 1024 * 1024 + 1)
            .read_to_end(&mut bytes)?;
        let journal = (|| -> Result<Journal, CoreError> {
            let value = crate::strict_json::parse(&bytes, 64 * 1024 * 1024)?;
            let journal: Journal = serde_json::from_value(value)?;
            let mut paths = HashSet::new();
            if journal.version != 1
                || journal.token != token
                || journal.files.len() > 100_000
                || journal.files.iter().any(|file| {
                    !pattern.is_match(&file.path)
                        || !paths.insert(&file.path)
                        || file.sha256.len() != 64
                        || !file.sha256.bytes().all(|character| {
                            character.is_ascii_digit() || (b'a'..=b'f').contains(&character)
                        })
                })
            {
                return Err(invalid("课程恢复记录字段或路径无效"));
            }
            Ok(journal)
        })();
        let journal = match journal {
            Ok(journal) => journal,
            Err(_) if !is_committed => {
                // A legacy half-written journal never authorizes deletion of a
                // published target. Preserve targets and record the limitation.
                warn_uncommitted(connection, token)?;
                drop(stage_guard);
                cleanup_stage(&path)?;
                continue;
            }
            Err(error) => {
                return Err(recovery_error(format!(
                    "已提交课程的发布记录损坏，请从备份恢复存储：{error}"
                )));
            }
        };
        let mut publication = Publication {
            root: root.into(),
            directory: path,
            journal,
            originals: HashMap::new(),
            _parent_guard: directory_guard(&parent)?,
            stage_guards: vec![stage_guard],
        };
        if is_committed {
            publication.finish(connection)?;
        } else {
            publication.rollback(connection)?;
        }
    }
    // finish removes the stage first. If the process dies before deleting its
    // SQLite marker, the absence of the stage makes marker cleanup repeatable.
    let mut query = connection
        .prepare("SELECT key FROM workspace_meta WHERE key GLOB 'course_publication:*'")?;
    let keys = query
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    drop(query);
    for key in keys {
        let token = key.strip_prefix("course_publication:").unwrap();
        if !token_pattern.is_match(token) {
            return Err(recovery_error("课程发布恢复标记身份无效"));
        }
        match std::fs::symlink_metadata(parent.join(token)) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                if publication_state(connection, token)? == PublicationState::Uncommitted {
                    return Err(recovery_error("课程发布恢复标记状态无效"));
                }
                connection.execute("DELETE FROM workspace_meta WHERE key=?", [key])?;
            }
            Err(error) => return Err(error.into()),
            Ok(_) => {}
        }
    }
    Ok(())
}
