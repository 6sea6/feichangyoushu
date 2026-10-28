use crate::{CoreError, Workspace, WorkspaceConfig, archive};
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
        backup.run_to_completion(64, Duration::from_millis(5), None)?;
    }
    crate::question_record::migrate_database(&destination)?;
    destination.execute_batch(
        "DROP TABLE IF EXISTS question_knowledge; DROP TABLE IF EXISTS question_methods; \
         DROP TABLE IF EXISTS question_index; DROP TABLE IF EXISTS question_catalog; DROP TABLE IF EXISTS workspace_meta; \
         DROP INDEX IF EXISTS snapshot_basket; DROP INDEX IF EXISTS mistake_question;",
    )?;
    destination.pragma_update(None, "journal_mode", "DELETE")?;
    destination
        .close()
        .map_err(|(_, error)| CoreError::Sqlite(error))?;
    Ok(())
}

fn invalid(message: impl Into<String>) -> CoreError {
    CoreError::InvalidInput(message.into())
}

pub(crate) fn create_from_path(
    config: &WorkspaceConfig,
    target: &Path,
    is_cancelled: &mut impl FnMut() -> bool,
) -> Result<Value, CoreError> {
    create_from_path_with_policy(config,target,is_cancelled,false)
}

fn create_from_path_with_policy(config:&WorkspaceConfig,target:&Path,is_cancelled:&mut impl FnMut()->bool,replace:bool)->Result<Value,CoreError> {
    let _destination_guard=crate::output::target_guard(config,target,replace)?;
    if is_cancelled() { return Err(CoreError::Cancelled); }
    let source = Connection::open_with_flags(config.database_path(), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    source.busy_timeout(Duration::from_secs(30))?;
    let parent = target.parent().ok_or(CoreError::InvalidWorkspace)?;
    let staging = tempfile::Builder::new().prefix("backup-").tempdir_in(parent)?;
    let database = staging.path().join("bank.sqlite3");
    database_snapshot(&source, &database)?;
    let timestamp = time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .map_err(|error| invalid(error.to_string()))?;
    let manifest = json!({"format":"math-bank-backup","version":1,"created_at":timestamp,"excludes":["private","exports"]});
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
        for (directory, pattern, compression) in [
            (
                "assets",
                r"^[0-9a-f]{64}\.(png|jpg|gif|webp|svg)$",
                CompressionMethod::Deflated,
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
    crate::output::publish(temporary,target,replace)?;
    Ok(json!({"filename":target.file_name().and_then(|name|name.to_str()).unwrap_or(""),"bytes":bytes}))
}

impl Workspace {
    pub fn backup_create_replacing(&self,target:&Path,mut is_cancelled:impl FnMut()->bool)->Result<Value,CoreError> {
        let _write_guard=self.connection()?;
        create_from_path_with_policy(self.config(),target,&mut is_cancelled,true)
    }
    pub fn backup_create(
        &self,
        target: &Path,
        mut is_cancelled: impl FnMut() -> bool,
    ) -> Result<Value, CoreError> {
        let _write_guard = self.connection()?;
        create_from_path(self.config(), target, &mut is_cancelled)
    }
}
