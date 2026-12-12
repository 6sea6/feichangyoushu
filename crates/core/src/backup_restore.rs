//! Full v1 backup validation and recoverable replacement of the three managed
//! workspace entries. Closed operations require the caller to retain the
//! workspace exclusion lock and close all SQLite/file handles first.

use crate::{
    CoreError, WorkspaceConfig,
    archive::{self, AbsoluteFile},
    backup_validation::{self, BackupValidationSummary},
    content_exchange, projection, question_edit, strict_json,
};
use flate2::read::MultiGzDecoder;
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs::File,
    io::{Read, Write},
    path::Path,
};

const MANAGED: [&str; 3] = ["bank.sqlite3", "assets", "originals"];

fn invalid(message: impl Into<String>) -> CoreError {
    CoreError::InvalidInput(message.into())
}
fn storage(message: impl Into<String>) -> CoreError {
    CoreError::Io(std::io::Error::new(
        std::io::ErrorKind::InvalidData,
        message.into(),
    ))
}
fn guard(path: &Path) -> Result<archive::DirectoryGuard, CoreError> {
    archive::guard_directories(path).map_err(|error| invalid(error.to_string()))
}
fn checked(path: &Path) -> Result<Option<std::fs::Metadata>, CoreError> {
    let metadata = match std::fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    #[cfg(windows)]
    let reparse = {
        use std::os::windows::fs::MetadataExt;
        metadata.file_attributes() & 0x400 != 0
    };
    #[cfg(not(windows))]
    let reparse = metadata.file_type().is_symlink();
    if reparse || (!metadata.is_file() && !metadata.is_dir()) {
        return Err(storage("恢复路径不允许链接、重解析点或非常规文件"));
    }
    Ok(Some(metadata))
}
fn cleanup(path: &Path) -> Result<(), CoreError> {
    let directory = guard(path)?;
    for entry in std::fs::read_dir(path)? {
        let path = entry?.path();
        if checked(&path)?.is_some_and(|metadata| metadata.is_dir()) {
            cleanup(&path)?;
        } else {
            std::fs::remove_file(path)?;
        }
    }
    drop(directory);
    std::fs::remove_dir(path)?;
    Ok(())
}
fn cancel(is_cancelled: &mut impl FnMut() -> bool) -> Result<(), CoreError> {
    if is_cancelled() {
        Err(CoreError::Cancelled)
    } else {
        Ok(())
    }
}
fn immutable(path: &Path) -> Result<Connection, CoreError> {
    let uri = format!(
        "file:{}?mode=ro&immutable=1",
        path.to_str()
            .ok_or_else(|| invalid("恢复路径不是Unicode"))?
            .replace('\\', "/")
            .replace('%', "%25")
            .replace('#', "%23")
            .replace('?', "%3F")
    );
    let connection = Connection::open_with_flags(
        uri,
        OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_URI
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    connection.pragma_update(None, "trusted_schema", false)?;
    connection.pragma_update(None, "query_only", true)?;
    Ok(connection)
}

fn validate_question(record: &Value, assets: &Path) -> Result<(), CoreError> {
    for field in ["stem_html", "answer_html"] {
        if let Some(html) = record.get(field) {
            content_exchange::validate_stored_html(
                html.as_str().ok_or_else(|| invalid("恢复正文不是文本"))?,
                assets,
                field == "stem_html",
            )?;
        }
    }
    for field in ["pages", "course_layout", "source_pages"] {
        if let Some(pages) = record.get(field).filter(|value| !value.is_null()) {
            for page in pages
                .as_array()
                .ok_or_else(|| invalid("恢复正文页不是数组"))?
            {
                if let Some(html) = page.get("html") {
                    content_exchange::validate_stored_html(
                        html.as_str()
                            .ok_or_else(|| invalid("恢复正文页HTML不是文本"))?,
                        assets,
                        true,
                    )?;
                }
            }
        }
    }
    if let Some(html) = record.get("print_layout").and_then(|plan| plan.get("html")) {
        content_exchange::validate_answer_html(
            html.as_str()
                .ok_or_else(|| invalid("恢复打印HTML不是文本"))?,
            assets,
        )?;
    }
    let mut copy = record.clone();
    copy.as_object_mut()
        .ok_or_else(|| invalid("恢复题目必须为对象"))?
        .entry("stem_html")
        .or_insert_with(|| "".into());
    question_edit::validate_edited_question_content(&copy, assets)
}

pub trait BackupBinaryValidator: Send + Sync {
    /// Decode the actual historical PNG/JPEG/GIF/WEBP/SVG container without rewriting it.
    fn validate_asset(&self, relative_path: &str, file: File) -> Result<(), CoreError>;
    /// Parse the decompressed original PDF and reject encrypted or zero-page documents.
    fn validate_original(&self, relative_path: &str, file: File) -> Result<(), CoreError>;
}

pub struct ValidatedBackup {
    files: BTreeMap<String, AbsoluteFile>,
    summary: BackupValidationSummary,
    _staging: tempfile::TempDir,
}

impl ValidatedBackup {
    pub fn open(
        input: &mut AbsoluteFile,
        staging_parent: &Path,
        validator: &dyn BackupBinaryValidator,
        is_cancelled: impl FnMut() -> bool,
    ) -> Result<Self, CoreError> {
        Self::inspect(input, staging_parent, Some(validator), is_cancelled)
    }

    pub(crate) fn verify_created(
        input: &mut AbsoluteFile,
        staging_parent: &Path,
        validator: Option<&dyn BackupBinaryValidator>,
        is_cancelled: impl FnMut() -> bool,
    ) -> Result<(), CoreError> {
        Self::inspect(input, staging_parent, validator, is_cancelled).map(drop)
    }

    fn inspect(
        input: &mut AbsoluteFile,
        staging_parent: &Path,
        validator: Option<&dyn BackupBinaryValidator>,
        mut is_cancelled: impl FnMut() -> bool,
    ) -> Result<Self, CoreError> {
        let _parent = guard(staging_parent)?;
        cancel(&mut is_cancelled)?;
        let staging = tempfile::Builder::new()
            .prefix("backup-validation-")
            .tempdir_in(staging_parent)?;
        let package = staging.path().join("package");
        let extracted = archive::extract_to_new_directory(
            input,
            &package,
            archive::ArchiveLimits::backup(),
            &mut is_cancelled,
        )
        .map_err(|error| match error {
            archive::ArchiveError::Cancelled => CoreError::Cancelled,
            error => invalid(error.to_string()),
        })?;
        let mut files = BTreeMap::new();
        for entry in extracted.files {
            cancel(&mut is_cancelled)?;
            files.insert(
                entry.relative_path.clone(),
                AbsoluteFile::open(package.join(entry.relative_path))
                    .map_err(|error| invalid(error.to_string()))?,
            );
        }
        let mut summary = backup_validation::validate_staged_v1(&package, &Default::default())
            .map_err(|error| invalid(error.to_string()))?;
        for asset in &summary.assets_requiring_format_validation {
            cancel(&mut is_cancelled)?;
            let validator = validator.ok_or_else(|| invalid("备份包含题图，必须提供素材校验器"))?;
            validator.validate_asset(
                &asset.relative_path,
                files[&asset.relative_path]
                    .reader()
                    .map_err(|error| invalid(error.to_string()))?,
            )?;
        }
        for original in &summary.originals_requiring_pdf_validation {
            cancel(&mut is_cancelled)?;
            let validator = validator.ok_or_else(|| invalid("备份包含原稿，必须提供 PDF 校验器"))?;
            let metadata = &original.metadata;
            let mut compressed = MultiGzDecoder::new(
                files[&metadata.stored_file]
                    .reader()
                    .map_err(|error| invalid(error.to_string()))?,
            )
            .take(metadata.size + 1);
            let mut raw = tempfile::NamedTempFile::new_in(staging.path())?;
            let bytes = std::io::copy(&mut compressed, &mut raw)?;
            if bytes != metadata.size {
                return Err(invalid("原稿解压大小在校验后变化"));
            }
            raw.as_file().sync_all()?;
            let raw_path = raw.into_temp_path();
            let pinned =
                AbsoluteFile::open(&raw_path).map_err(|error| invalid(error.to_string()))?;
            validator.validate_original(
                metadata.stored_file.trim_end_matches(".gz"),
                pinned
                    .reader()
                    .map_err(|error| invalid(error.to_string()))?,
            )?;
        }
        let connection = immutable(&package.join("bank.sqlite3"))?;
        for (table, frozen) in [("questions", false), ("snapshots", true)] {
            let mut query =
                connection.prepare(&format!("SELECT payload FROM {table} ORDER BY id"))?;
            let mut rows = query.query([])?;
            while let Some(row) = rows.next()? {
                cancel(&mut is_cancelled)?;
                let payload: String = row.get(0)?;
                let mut record =
                    strict_json::parse(payload.as_bytes(), summary.limits.maximum_payload_bytes)?;
                if frozen {
                    crate::stem::hydrate_snapshot(&mut record);
                    for question in record
                        .get("questions")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                    {
                        validate_question(question, &package.join("assets"))?;
                    }
                } else {
                    crate::hydrate_stem_html(&mut record);
                    validate_question(&record, &package.join("assets"))?;
                }
            }
        }
        cancel(&mut is_cancelled)?;
        summary.requires_question_content_semantic_validation = false;
        summary.restore_ready = true;
        summary.assets_requiring_format_validation.clear();
        summary.originals_requiring_pdf_validation.clear();
        Ok(Self {
            files,
            summary,
            _staging: staging,
        })
    }

    pub fn summary(&self) -> &BackupValidationSummary {
        &self.summary
    }

    pub fn binary_counts(&self) -> (usize, usize) {
        (
            self.files
                .keys()
                .filter(|name| name.starts_with("assets/"))
                .count(),
            self.files
                .keys()
                .filter(|name| name.starts_with("originals/"))
                .count(),
        )
    }
}

#[derive(Clone, Copy, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Phase {
    Installing,
    Committed,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Journal {
    version: u32,
    token: String,
    phase: Phase,
}

fn write_journal(stage: &Path, journal: &Journal, first: bool) -> Result<(), CoreError> {
    let mut temporary = tempfile::NamedTempFile::new_in(stage)?;
    temporary.write_all(&serde_json::to_vec(journal)?)?;
    temporary.as_file().sync_all()?;
    let file = if first {
        temporary.persist_noclobber(stage.join("journal.json"))
    } else {
        temporary.persist(stage.join("journal.json"))
    }
    .map_err(|error| CoreError::Io(error.error))?;
    file.sync_all()?;
    Ok(())
}
fn move_new(source: &Path, target: &Path) -> Result<(), CoreError> {
    checked(source)?.ok_or_else(|| storage("恢复切换源缺失"))?;
    if checked(target)?.is_some() {
        return Err(storage("恢复切换目标已存在，拒绝覆盖"));
    }
    std::fs::rename(source, target)?;
    Ok(())
}
fn rollback(root: &Path, stage: &Path) -> Result<(), CoreError> {
    // A leaf check does not protect a junction in old/ or new/. Hold both
    // existing parents throughout state inference and every rename. A missing
    // parent is valid after a previously completed rollback began cleanup.
    let mut parents = Vec::new();
    for name in ["old", "new"] {
        let path = stage.join(name);
        if let Some(metadata) = checked(&path)? {
            if !metadata.is_dir() {
                return Err(storage("恢复槽必须为常规目录"));
            }
            parents.push(guard(&path)?);
        }
    }
    // Reject a bad later item before moving an earlier good one.
    for name in MANAGED {
        for path in [
            stage.join("old").join(name),
            stage.join("new").join(name),
            root.join(name),
        ] {
            if let Some(metadata) = checked(&path)? {
                if (name == "bank.sqlite3") != metadata.is_file() {
                    return Err(storage("恢复槽中的受管项类型不符"));
                }
            }
        }
    }
    for name in MANAGED {
        let old = stage.join("old").join(name);
        let new = stage.join("new").join(name);
        let target = root.join(name);
        if checked(&old)?.is_some() {
            if checked(&target)?.is_some() {
                move_new(&target, &new)?;
            }
            move_new(&old, &target)?;
        } else if checked(&target)?.is_none() {
            return Err(storage(format!(
                "恢复旧工作区不完整，缺少{name}；请保留恢复日志"
            )));
        }
    }
    Ok(())
}

// Mark the entire stage disposable in one rename before deleting any of its
// contents, including journal.json. Restart can then resume cleanup even when
// old/, new/, or the journal itself was already removed.
fn dispose(config: &WorkspaceConfig, stage: &Path) -> Result<(), CoreError> {
    verify_installed(config)?;
    let token = stage
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_prefix("restore-"))
        .ok_or_else(|| storage("恢复清理目录身份无效"))?;
    let target = stage
        .parent()
        .ok_or_else(|| storage("恢复清理父目录缺失"))?
        .join(format!("cleanup-{token}"));
    move_new(stage, &target)?;
    cleanup(&target)
}

fn verify_installed(config: &WorkspaceConfig) -> Result<(), CoreError> {
    for name in MANAGED {
        let metadata = checked(&config.root().join(name))?
            .ok_or_else(|| storage("已提交恢复的受管文件缺失，保留旧数据副本"))?;
        if (name == "bank.sqlite3") != metadata.is_file() {
            return Err(storage("已提交恢复的受管项类型不符，保留旧数据副本"));
        }
    }
    let connection = immutable(&config.database_path())?;
    let quick: String = connection.query_row("PRAGMA quick_check", [], |row| row.get(0))?;
    if quick != "ok" {
        return Err(storage("已提交恢复的数据库损坏，保留旧数据副本"));
    }
    Ok(())
}
fn candidate_database(path: &Path) -> Result<(), CoreError> {
    let connection = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    connection.pragma_update(None, "trusted_schema", false)?;
    connection.pragma_update(None, "foreign_keys", true)?;
    connection.pragma_update(None, "journal_mode", "DELETE")?;
    connection.execute_batch("BEGIN IMMEDIATE; CREATE TABLE IF NOT EXISTS datasets(id TEXT PRIMARY KEY,payload TEXT NOT NULL);")?;
    crate::taxonomy::initialize(&connection)?;
    crate::curriculum::initialize(&connection)?;
    crate::retrieval::initialize(&connection)?;
    connection.execute_batch(projection::PROJECTION_SCHEMA)?;
    crate::question_record::migrate_database(&connection)?;
    projection::rebuild(&connection)?;
    connection.execute(
        "INSERT OR IGNORE INTO workspace_meta(key,value) VALUES('revision','0')",
        [],
    )?;
    connection.execute_batch("COMMIT")?;
    let quick: String = connection.query_row("PRAGMA quick_check", [], |row| row.get(0))?;
    if quick != "ok" {
        return Err(storage("恢复候选数据库完整性校验失败"));
    }
    connection
        .close()
        .map_err(|(_, error)| CoreError::Sqlite(error))?;
    Ok(())
}

/// Call only while the workspace remains exclusively locked and its live
/// connection and managed-directory/file handles have been closed.
pub fn apply_closed(
    config: &WorkspaceConfig,
    backup: &ValidatedBackup,
    mut is_cancelled: impl FnMut() -> bool,
) -> Result<Value, CoreError> {
    cancel(&mut is_cancelled)?;
    recover_before_open(config)?;
    for name in MANAGED {
        let metadata =
            checked(&config.root().join(name))?.ok_or_else(|| storage("恢复前工作区缺少受管项"))?;
        if (name == "bank.sqlite3") != metadata.is_file() {
            return Err(storage("恢复前受管项类型不符"));
        }
    }
    for name in [
        "bank.sqlite3-wal",
        "bank.sqlite3-shm",
        "bank.sqlite3-journal",
    ] {
        if checked(&config.root().join(name))?.is_some() {
            return Err(storage("恢复前须关闭SQLite连接并清理活动日志"));
        }
    }
    let parent = config.root().join(".backup-restores");
    let _parent =
        archive::create_guarded_directory(&parent).map_err(|error| invalid(error.to_string()))?;
    let stage = parent.join(format!("restore-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir(&stage)?;
    let stage_guard = guard(&stage)?;
    let prepared = (|| {
        std::fs::create_dir(stage.join("old"))?;
        std::fs::create_dir(stage.join("new"))?;
        std::fs::create_dir(stage.join("new/assets"))?;
        std::fs::create_dir(stage.join("new/originals"))?;
        let copy_guards = ["new", "new/assets", "new/originals", "old"]
            .iter()
            .map(|name| guard(&stage.join(name)))
            .collect::<Result<Vec<_>, _>>()?;
        let mut database_pin = None;
        for (name, source) in &backup.files {
            if name == "manifest.json" {
                continue;
            }
            cancel(&mut is_cancelled)?;
            let mut options = std::fs::OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(windows)]
            {
                use std::os::windows::fs::OpenOptionsExt;
                // The newly created database handle stays alive while SQLite
                // writes its projections. Share writing with SQLite, and deny
                // deletion/renaming so the copied leaf cannot be replaced.
                options
                    .share_mode(if name == "bank.sqlite3" { 3 } else { 1 })
                    .custom_flags(0x00200000);
            }
            let mut target = options.open(stage.join("new").join(name))?;
            std::io::copy(
                &mut source
                    .reader()
                    .map_err(|error| invalid(error.to_string()))?,
                &mut target,
            )?;
            target.sync_all()?;
            if name == "bank.sqlite3" {
                database_pin = Some(target);
            }
        }
        candidate_database(&stage.join("new/bank.sqlite3"))?;
        drop(database_pin);
        drop(copy_guards);
        cancel(&mut is_cancelled)?;
        let mut journal = Journal {
            version: 1,
            token: stage.file_name().unwrap().to_str().unwrap().into(),
            phase: Phase::Installing,
        };
        write_journal(&stage, &journal, true)?;
        // Only children of these slots move; the slot directories themselves
        // remain fixed until publication/rollback has finished.
        let _swap_guards = [guard(&stage.join("old"))?, guard(&stage.join("new"))?];
        for name in MANAGED {
            cancel(&mut is_cancelled)?;
            move_new(&config.root().join(name), &stage.join("old").join(name))?;
        }
        for name in MANAGED {
            cancel(&mut is_cancelled)?;
            move_new(&stage.join("new").join(name), &config.root().join(name))?;
        }
        cancel(&mut is_cancelled)?;
        journal.phase = Phase::Committed;
        write_journal(&stage, &journal, false)?;
        Ok::<_, CoreError>(())
    })();
    if let Err(error) = prepared {
        let rollback_result = rollback(config.root(), &stage);
        drop(stage_guard);
        if let Err(rollback_error) = rollback_result {
            return Err(storage(format!(
                "恢复未完成且旧数据回滚待恢复：{rollback_error}；原错误：{error}"
            )));
        }
        if let Err(cleanup_error) = dispose(config, &stage) {
            return Err(storage(format!(
                "旧数据已恢复，恢复暂存清理失败：{cleanup_error}；原错误：{error}"
            )));
        }
        return Err(error);
    }
    drop(stage_guard);
    let mut result = json!({"ok":true,"message":"恢复完成","counts":backup.summary.table_counts,"warnings":backup.summary.warnings});
    if let Err(error) = dispose(config, &stage) {
        result["cleanup_pending"] = true.into();
        result["cleanup_message"] = error.to_string().into();
    }
    Ok(result)
}

/// Run with the workspace exclusion lock, before opening SQLite or creating
/// managed subdirectories. Only fixed names below .backup-restores are examined.
pub fn recover_before_open(config: &WorkspaceConfig) -> Result<(), CoreError> {
    let parent = config.root().join(".backup-restores");
    if checked(&parent)?.is_none() {
        return Ok(());
    }
    let _parent = guard(&parent)?;
    let pattern = regex::Regex::new(r"^(restore|cleanup)-[0-9a-f]{32}$").unwrap();
    for entry in std::fs::read_dir(&parent)? {
        let stage = entry?.path();
        let stage_guard = guard(&stage)?;
        let token = stage
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| pattern.is_match(name))
            .ok_or_else(|| storage("恢复日志目录身份无效"))?;
        if token.starts_with("cleanup-") {
            verify_installed(config)?;
            drop(stage_guard);
            cleanup(&stage)?;
            continue;
        }
        let journal = stage.join("journal.json");
        if checked(&journal)?.is_none() {
            let old = stage.join("old");
            if checked(&old)?.is_some() && std::fs::read_dir(&old)?.next().is_some() {
                return Err(storage("恢复日志缺失且含旧数据，必须保留并人工恢复"));
            }
            for name in MANAGED {
                if checked(&config.root().join(name))?.is_none() {
                    return Err(storage("恢复日志缺失且工作区不完整"));
                }
            }
        } else {
            let pinned =
                AbsoluteFile::open(&journal).map_err(|error| storage(error.to_string()))?;
            let mut bytes = Vec::new();
            pinned
                .reader()
                .map_err(|error| storage(error.to_string()))?
                .take(4097)
                .read_to_end(&mut bytes)?;
            let record: Journal = serde_json::from_value(strict_json::parse(&bytes, 4096)?)?;
            if record.version != 1 || record.token != token {
                return Err(storage("恢复日志版本或身份无效"));
            }
            if record.phase == Phase::Installing {
                rollback(config.root(), &stage)?;
            }
        }
        drop(stage_guard);
        dispose(config, &stage)?;
    }
    Ok(())
}
