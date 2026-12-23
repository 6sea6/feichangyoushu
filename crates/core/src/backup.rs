use crate::{CoreError, Workspace, archive};
use regex::Regex;
use rusqlite::{Connection, OpenFlags};
use serde_json::{Value, json};
use std::{fs::File, io::Write, path::Path, time::Duration};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

pub(crate) fn database_snapshot(
    connection: &Connection,
    target: &Path,
) -> Result<(), CoreError> {
    let mut destination = Connection::open(target)?;
    {
        let backup = rusqlite::backup::Backup::new(connection, &mut destination)?;
        backup.run_to_completion(2048, Duration::ZERO, None)?;
    }
    crate::question_record::migrate_database(&destination)?;
    destination.execute_batch(crate::projection::DROP_REBUILDABLE_OBJECTS_SQL)?;
    destination.pragma_update(None, "journal_mode", "DELETE")?;
    destination
        .close()
        .map_err(|(_, error)| CoreError::Sqlite(error))?;
    Ok(())
}

fn invalid(message: impl Into<String>) -> CoreError {
    CoreError::InvalidInput(message.into())
}

pub(crate) enum RecoveryPoint {
    BeforeCourseImport,
    BeforeRestore,
}

enum Publication {
    New,
    Replace,
    Rescue,
}

pub(crate) fn create_recovery_snapshot(
    workspace: &Workspace,
    reason: RecoveryPoint,
    max_keep: usize,
    is_cancelled: &mut impl FnMut() -> bool,
) -> Result<Value, CoreError> {
    let recovery = workspace.config().recovery_path();
    let _directory_guard =
        archive::create_guarded_directory(&recovery).map_err(|error| invalid(error.to_string()))?;
    let (prefix, publication) = match reason {
        RecoveryPoint::BeforeCourseImport => ("课程导入前-", Publication::New),
        RecoveryPoint::BeforeRestore => ("before-restore-rescue-", Publication::Rescue),
    };
    let target = recovery.join(format!("{prefix}{}.zip", uuid::Uuid::new_v4().simple()));
    let summary = write_backup_zip(workspace, &target, is_cancelled, publication)?;
    rotate_recovery_snapshots(&recovery, prefix, &target, max_keep)?;
    Ok(summary)
}

fn rotate_recovery_snapshots(
    recovery: &Path,
    prefix: &str,
    keep_new: &Path,
    max_keep: usize,
) -> Result<(), CoreError> {
    if max_keep == 0 {
        return Ok(());
    }
    let mut existing = Vec::new();
    for entry in std::fs::read_dir(recovery)? {
        let entry = entry?;
        let path = entry.path();
        if path == keep_new {
            continue;
        }
        let Some(name) = path.file_name().and_then(|value| value.to_str()) else {
            continue;
        };
        if !name.starts_with(prefix) || !name.ends_with(".zip") {
            continue;
        }
        let metadata = std::fs::symlink_metadata(&path)?;
        if metadata.is_file() {
            existing.push((metadata.modified().ok(), name.to_owned(), path));
        }
    }
    existing.sort_by(|left, right| right.0.cmp(&left.0).then_with(|| right.1.cmp(&left.1)));
    for (_, _, stale) in existing.into_iter().skip(max_keep.saturating_sub(1)) {
        let _ = std::fs::remove_file(stale);
    }
    Ok(())
}

fn write_backup_zip(workspace:&Workspace,target:&Path,is_cancelled:&mut impl FnMut()->bool,publication:Publication)->Result<Value,CoreError> {
    let config = workspace.config();
    if is_cancelled() { return Err(CoreError::Cancelled); }
    let source = Connection::open_with_flags(config.database_path(), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    source.busy_timeout(Duration::from_secs(30))?;
    let parent = target.parent().ok_or(CoreError::InvalidWorkspace)?;
    let staging = tempfile::Builder::new().prefix("backup-").tempdir_in(parent)?;
    let database = staging.path().join("bank.sqlite3");
    database_snapshot(&source, &database)?;
    // Upgrade the backup snapshot independently of the live workspace.
    let mut snapshot = Connection::open(&database)?;
    snapshot.pragma_update(None, "foreign_keys", true)?;
    let tx = snapshot.transaction()?;
    crate::retrieval::edges::migrate(&tx)?;
    crate::retrieval::compress_legacy_drafts(&tx, true)?;
    crate::retrieval::edges::prune_dictionaries(&tx)?;
    tx.commit()?;
    snapshot.execute_batch("VACUUM")?;
    snapshot.close().map_err(|(_, error)| CoreError::Sqlite(error))?;
    let timestamp = time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .map_err(|error| invalid(error.to_string()))?;
    let manifest = json!({"format":"math-bank-backup","version":1,"taxonomy_version":2,"curriculum_version":1,"retrieval_version":1,"edges_version":3,"created_at":timestamp,"excludes":["private","exports"]});
    let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
    {
        let mut archive = ZipWriter::new(temporary.as_file_mut());
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        archive
            .start_file("manifest.json", options)
            .map_err(|error| invalid(error.to_string()))?;
        archive.write_all(serde_json::to_string(&manifest)?.as_bytes())?;
        archive
            .start_file("bank.sqlite3", options)
            .map_err(|error| invalid(error.to_string()))?;
        std::io::copy(&mut File::open(&database)?, &mut archive)?;
        for (directory, pattern, default_compression) in [
            (
                "assets",
                r"^[0-9a-f]{64}\.(png|jpg|gif|webp|svg)$",
                CompressionMethod::Stored,
            ),
            (
                "originals",
                r"^[0-9a-f]{64}\.pdf\.gz$",
                CompressionMethod::Stored,
            ),
        ] {
            let pattern = Regex::new(pattern).unwrap();
            let mut paths = std::fs::read_dir(config.root().join(directory))?
                .map(|entry| entry.map(|entry| entry.path()))
                .collect::<Result<Vec<_>, _>>()?;
            paths.sort();
            for path in paths {
                if is_cancelled() {
                    return Err(CoreError::Cancelled);
                }
                let name = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .filter(|name| pattern.is_match(name))
                    .ok_or_else(|| invalid("工作区包含不受支持的素材或原稿路径"))?;
                let compression = if directory == "assets" && name.ends_with(".svg") {
                    CompressionMethod::Deflated
                } else {
                    default_compression
                };
                let source = archive::AbsoluteFile::open(&path)
                    .map_err(|error| invalid(error.to_string()))?;
                archive
                    .start_file(
                        format!("{directory}/{name}"),
                        options.compression_method(compression),
                    )
                    .map_err(|error| invalid(error.to_string()))?;
                std::io::copy(
                    &mut source.reader().map_err(|error| invalid(error.to_string()))?,
                    &mut archive,
                )?;
            }
        }
        archive.finish().map_err(|error| invalid(error.to_string()))?;
    }
    if is_cancelled() {
        return Err(CoreError::Cancelled);
    }
    temporary.as_file().sync_all()?;
    let bytes = temporary.as_file().metadata()?.len();
    // Close the writable ZIP handle before the Windows restore reader pins it.
    let temporary = temporary.into_temp_path();
    // A restore can repair a workspace with missing media. Keep its readable
    // data under a separate recovery prefix even if it cannot itself restore.
    if !matches!(publication, Publication::Rescue) {
        let mut input = archive::AbsoluteFile::open(&temporary).map_err(|e| invalid(e.to_string()))?;
        crate::backup_restore::ValidatedBackup::verify_created(
            &mut input, staging.path(), workspace.backup_validator.as_deref(), &mut *is_cancelled,
        )?;
    }
    if is_cancelled() { return Err(CoreError::Cancelled); }
    if matches!(publication, Publication::Replace) { temporary.persist(target) } else { temporary.persist_noclobber(target) }
        .map_err(|error| CoreError::Io(error.error))?;
    Ok(json!({"filename":target.file_name().and_then(|name|name.to_str()).unwrap_or(""),"bytes":bytes}))
}

impl Workspace {
    pub fn backup_create_replacing(&self,target:&Path,mut is_cancelled:impl FnMut()->bool)->Result<Value,CoreError> {
        let _write_guard=self.connection()?;
        let _destination = crate::output::target_guard(self.config(), target, true)?;
        write_backup_zip(self,target,&mut is_cancelled,Publication::Replace)
    }
    pub fn backup_create(
        &self,
        target: &Path,
        mut is_cancelled: impl FnMut() -> bool,
    ) -> Result<Value, CoreError> {
        let _write_guard = self.connection()?;
        let _destination = crate::output::target_guard(self.config(), target, false)?;
        write_backup_zip(self,target,&mut is_cancelled,Publication::New)
    }
}
