use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::sync::atomic::{AtomicBool,Ordering};
use std::time::Duration;

use crate::projection::{self, QuestionFilter, QuestionPage};

const BASE_SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS questions(id INTEGER PRIMARY KEY, source_key TEXT UNIQUE, payload TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS baskets(id INTEGER PRIMARY KEY, payload TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS snapshots(id INTEGER PRIMARY KEY,basket_id INTEGER,payload TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS mistakes(id INTEGER PRIMARY KEY,question_id INTEGER UNIQUE REFERENCES questions(id),payload TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS jobs(id INTEGER PRIMARY KEY,payload TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS settings(key TEXT PRIMARY KEY,payload TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS datasets(id TEXT PRIMARY KEY,payload TEXT NOT NULL);
"#;

// A setting survives v1 backup/restore and seed creation, including when the
// last question has been deleted. Old databases can still have dangling IDs
// in personal papers and frozen snapshots, so reserve those on first open.
pub(crate) const QUESTION_SEQUENCE: &str = "math-bank.question-id-high-water";

fn initialize_question_sequence(db: &Connection) -> Result<(), CoreError> {
    let initialized: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM settings WHERE key=?)", [QUESTION_SEQUENCE], |r| r.get(0),
    )?;
    if !initialized {
        db.execute(
            "INSERT INTO settings(key,payload) SELECT ?, CAST(COALESCE(MAX(id),0) AS TEXT) FROM (
                SELECT MAX(id) AS id FROM questions
                UNION ALL SELECT CAST(j.value AS INTEGER) FROM baskets b, json_each(b.payload,'$.question_ids') j
                UNION ALL SELECT CAST(j.value->>'question_id' AS INTEGER) FROM baskets b, json_each(b.payload,'$.items') j
                UNION ALL SELECT CAST(j.value->>'id' AS INTEGER) FROM snapshots s, json_each(s.payload,'$.questions') j
            )", [QUESTION_SEQUENCE],
        )?;
    }
    Ok(())
}

/// Called inside the same write transaction as the insert and projections.
pub(crate) fn insert_question(db: &Connection, record: &Value) -> Result<i64, CoreError> {
    let stored: String = db.query_row("SELECT payload FROM settings WHERE key=?", [QUESTION_SEQUENCE], |r| r.get(0))?;
    let high: i64 = serde_json::from_str(&stored)?;
    let live: i64 = db.query_row("SELECT COALESCE(MAX(id),0) FROM questions", [], |r| r.get(0))?;
    let id = high.max(live).checked_add(1).ok_or_else(|| CoreError::InvalidInput("题号已用尽".into()))?;
    db.execute("INSERT INTO questions(id,source_key,payload) VALUES (?,?,?)",
        params![id, record["source_key"].as_str(), crate::stem::encode(record)?])?;
    db.execute("UPDATE settings SET payload=? WHERE key=?", params![id.to_string(), QUESTION_SEQUENCE])?;
    Ok(id)
}

#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error("工作区必须使用显式绝对路径")]
    InvalidWorkspace,
    #[error("无效输入：{0}")]
    InvalidInput(String),
    #[error("记录不存在：{0}")]
    NotFound(i64),
    #[error("题目 {id} 版本冲突，预期 {expected}，当前 {actual}")]
    RevisionConflict { id: i64, expected: i64, actual: i64 },
    #[error("课程版本冲突：{0}")]
    CourseVersionConflict(String),
    #[error("操作已取消")]
    Cancelled,
    #[error("{message}")]
    PartialExport { message:String, saved_files:Vec<Value> },
    #[error("该工作区已由另一个程序实例打开")]
    WorkspaceInUse,
    #[error("{message}")]
    ContentValidation { message: String, errors: Vec<Value> },
    #[error("{message}")]
    ContentConflict { message: String, errors: Vec<Value> },
    #[error("工作区已恢复，请重新打开编辑对象") ]
    WorkspaceSessionChanged,
    #[error("存储锁不可用")]
    LockUnavailable,
    #[error("文件操作失败：{0}")]
    Io(#[from] std::io::Error),
    #[error("数据库操作失败：{0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("数据格式无效：{0}")]
    Json(#[from] serde_json::Error),
    #[error("数据格式无效：{0}")]
    StrictJson(#[from] crate::strict_json::StrictJsonError),
}

impl CoreError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidWorkspace | Self::InvalidInput(_) | Self::ContentValidation { .. } => "invalid_input",
            Self::NotFound(_) => "not_found",
            Self::RevisionConflict { .. } | Self::CourseVersionConflict(_) | Self::ContentConflict { .. } => "version_conflict",
            Self::Cancelled => "cancelled",
            Self::PartialExport {..} => "export_partial",
            Self::WorkspaceInUse => "workspace_in_use",
            Self::WorkspaceSessionChanged => "workspace_session_changed",
            Self::LockUnavailable
            | Self::Io(_)
            | Self::Sqlite(_)
            | Self::Json(_)
            | Self::StrictJson(_) => "storage_error",
        }
    }

    pub fn details(&self) -> Option<Value> {
        match self {
            Self::PartialExport {saved_files,..} => Some(serde_json::json!({"saved_files":saved_files})),
            Self::ContentValidation {errors,..} | Self::ContentConflict {errors,..} => Some(json!({"errors":errors})),
            Self::RevisionConflict {
                id,
                expected,
                actual,
            } => Some(json!({"id":id,"expected_revision":expected,"actual_revision":actual})),
            _ => None,
        }
    }
}

impl Serialize for CoreError {
    fn serialize<Serializer>(
        &self,
        serializer: Serializer,
    ) -> Result<Serializer::Ok, Serializer::Error>
    where
        Serializer: serde::Serializer,
    {
        #[derive(Serialize)]
        struct SerializedError<'error> {
            code: &'error str,
            message: String,
            #[serde(skip_serializing_if = "Option::is_none")]
            details: Option<Value>,
        }
        SerializedError {
            code: self.code(),
            message: self.to_string(),
            details: self.details(),
        }
        .serialize(serializer)
    }
}

#[derive(Clone, Debug)]
pub struct WorkspaceConfig {
    root: PathBuf,
}

impl WorkspaceConfig {
    pub fn new(root: impl Into<PathBuf>) -> Result<Self, CoreError> {
        let root = root.into();
        if !root.is_absolute() {
            return Err(CoreError::InvalidWorkspace);
        }
        Ok(Self { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }
    pub fn database_path(&self) -> PathBuf {
        self.root.join("bank.sqlite3")
    }
    pub fn assets_path(&self) -> PathBuf {
        self.root.join("assets")
    }
    pub fn originals_path(&self) -> PathBuf {
        self.root.join("originals")
    }
    pub fn exports_path(&self) -> PathBuf {
        self.root.join("exports")
    }
    pub fn recovery_path(&self) -> PathBuf {
        self.root.join("recovery")
    }
}

pub struct Workspace {
    pub(crate) config: WorkspaceConfig,
    pub(crate) backup_validator: Option<std::sync::Arc<dyn crate::backup_restore::BackupBinaryValidator>>,
    connection: Mutex<Connection>,
    pub(crate) session: std::sync::RwLock<String>,
    _workspace_lock: std::fs::File,
    _directories: Mutex<Vec<crate::archive::DirectoryGuard>>,
    _database_file: Mutex<Option<std::fs::File>>,
    unavailable: AtomicBool,
    pub(crate) catalog_cache: Mutex<Option<(i64, Value)>>,
    pub(crate) ui_catalog_cache: Mutex<Option<(i64, Value)>>,
}

impl Drop for Workspace {
    fn drop(&mut self){
        if let Ok(db)=self.connection.get_mut(){let _=crate::retrieval::clear_read_cache(db);}
    }
}

/// Audit-only reader of an offline, checkpointed copy. No migration, recovery,
/// directory creation or SQLite journal initialization is performed.
pub struct ReadOnlySnapshot {
    workspace: Workspace,
    _source: crate::archive::AbsoluteFile,
}
impl ReadOnlySnapshot {
    pub fn open(config:WorkspaceConfig)->Result<Self,CoreError>{
        let unavailable=||CoreError::InvalidInput("数据库正在使用或存在未 checkpoint 的 WAL 日志，只读快照拒绝打开；请关闭数据库并对独立副本完成 checkpoint 后重试".into());
        let has_journal=|| -> Result<bool,CoreError> {
            for suffix in ["-wal","-shm","-journal"] {
                if config.root().join(format!("bank.sqlite3{suffix}")).try_exists()? { return Ok(true); }
            }
            Ok(false)
        };
        if has_journal()? { return Err(unavailable()); }
        std::fs::metadata(config.database_path()).map_err(|e|CoreError::InvalidInput(format!("无法读取只读快照数据库：{e}")))?;
        let source=crate::archive::AbsoluteFile::open(config.database_path())
            .map_err(|_|unavailable())?;
        // The Windows source handle denies writes/deletes for this reader's life.
        // Never use immutable=1 to ignore an active WAL or unfinished journal.
        if has_journal()? { return Err(unavailable()); }
        let uri=crate::backup_validation::immutable_uri(&config.database_path()).map_err(|e|CoreError::InvalidInput(e.to_string()))?;
        let connection=Connection::open_with_flags(uri,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_URI | rusqlite::OpenFlags::SQLITE_OPEN_NOFOLLOW)?;
        connection.pragma_update(None,"query_only","ON")?;
        connection.pragma_update(None,"trusted_schema","OFF")?;
        let version:Option<String>=connection.query_row("SELECT value FROM workspace_meta WHERE key='projection_version'",[],|r|r.get(0)).optional()?;
        if version.as_deref()!=Some(projection::VERSION){
            return Err(CoreError::InvalidInput("快照投影版本过旧，请先在独立可写副本完成升级并关闭后再审计".into()));
        }
        crate::retrieval::clear_read_cache(&connection)?;
        let guard=source.reader().map_err(|e|CoreError::InvalidInput(e.to_string()))?;
        let workspace=Workspace {
            config, backup_validator:None,connection:Mutex::new(connection),
            session:std::sync::RwLock::new(uuid::Uuid::new_v4().to_string()),
            _workspace_lock:guard,_directories:Mutex::new(vec![]),_database_file:Mutex::new(None),
            unavailable:AtomicBool::new(false),catalog_cache:Mutex::new(None),ui_catalog_cache:Mutex::new(None),
        };
        Ok(Self{workspace,_source:source})
    }
    pub fn space_report(&self)->Result<Value,CoreError>{self.workspace.space_report()}
    pub fn audit_option_figures(&self,render:impl Fn(&[u8])->Option<Vec<u8>>)->Result<Value,CoreError>{self.workspace.audit_option_figures(render)}
    pub fn option_layout_preview(&self)->Result<Value,CoreError>{self.workspace.normalize_option_layouts(true)}
    pub fn gc_preview(&self)->Result<Value,CoreError>{self.workspace.gc_assets(false)}
    pub fn prune_preview(&self,keep:usize)->Result<Value,CoreError>{self.workspace.prune_recovery(keep,true)}
    pub fn optimize_preview(&self,normalizer:&dyn crate::asset_maintenance::AssetMigrationNormalizer)->Result<Value,CoreError>{
        self.workspace.optimize_assets(normalizer,true)
    }
    pub fn recommendations_list(&self,id:i64,limit:i64)->Result<Value,CoreError>{
        self.workspace.recommendations_list(id,limit)
    }
    pub fn retrieval_question(&self,id:i64)->Result<Value,CoreError>{self.workspace.retrieval_question(id)}
    pub fn retrieval_validate_source(&self,s:&crate::retrieval::Sidecar)->Result<Value,CoreError>{self.workspace.retrieval_validate_source(s)}
    pub fn retrieval_candidates(&self,id:&[i64],top_k:usize)->Result<Value,CoreError>{self.workspace.retrieval_candidates(id,top_k)}
    pub fn retrieval_candidates_v2(&self,ids:&[i64],opts:crate::retrieval::CandidateOptions)->Result<Value,CoreError>{self.workspace.retrieval_candidates_v2(ids,opts)}
    pub fn retrieval_preclassify(&self,ids:&[i64])->Result<Value,CoreError>{self.workspace.retrieval_preclassify(ids)}
    pub fn retrieval_audit_graph(&self)->Result<Value,CoreError>{self.workspace.retrieval_audit_graph()}
    pub fn retrieval_edges_preview(&self,s:&crate::retrieval::edges::EdgeFile)->Result<Value,CoreError>{self.workspace.retrieval_edges_preview(s)}
    pub fn retrieval_edges_export(&self)->Result<Value,CoreError>{self.workspace.retrieval_edges_export()}

    pub fn taxonomy_reverse_lookup(&self,request:&crate::taxonomy_workflow::LookupRequest)->Result<Value,CoreError>{
        self.workspace.taxonomy_reverse_lookup(request)
    }
}

#[derive(Clone,Copy)]
enum Maintenance { Pages(fn(&mut Value,&Map<String,Value>)->Result<(),CoreError>), FigureCaptions, FigureCaptionAssets, FigureSplits, ClassroomPagination, VerifiedSourceRepair }

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct QuestionPatch {
    pub id: i64,
    pub expected_revision: i64,
    pub changes: Map<String, Value>,
}

fn regular_file(metadata: &std::fs::Metadata) -> Result<(), CoreError> {
    #[cfg(windows)]
    let reparse = { use std::os::windows::fs::MetadataExt; metadata.file_attributes() & 0x400 != 0 };
    #[cfg(not(windows))]
    let reparse = metadata.file_type().is_symlink();
    if reparse || !metadata.is_file() { return Err(CoreError::InvalidWorkspace); }
    Ok(())
}

fn managed_file(path: &Path) -> Result<std::fs::File, CoreError> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) => regular_file(&metadata)?,
        Err(error) if error.kind()==std::io::ErrorKind::NotFound => {},
        Err(error) => return Err(error.into()),
    }
    let mut options = std::fs::OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(windows)]
    { use std::os::windows::fs::OpenOptionsExt; options.share_mode(3).custom_flags(0x00200000); }
    let file = options.open(path)?;
    regular_file(&file.metadata()?)?;
    Ok(file)
}

pub(crate) fn decode_record(identity: i64, content: &str) -> Result<Value, CoreError> {
    let mut record = crate::strict_json::parse(content.as_bytes(), content.len())?;
    let object = record
        .as_object_mut()
        .ok_or_else(|| CoreError::InvalidInput("题目正文记录必须为对象".into()))?;
    object.insert("id".into(), identity.into());
    Ok(record)
}

pub(crate) fn decode_question(identity: i64, content: &str) -> Result<Value, CoreError> {
    let mut question = decode_record(identity, content)?;
    crate::hydrate_stem_html(&mut question);
    if question.get("revision").is_none() {
        question["revision"] = 1.into();
    }
    Ok(question)
}

fn validate_record(record: &Value) -> Result<(), CoreError> {
    if !record.is_object() {
        return Err(CoreError::InvalidInput("题目记录必须为对象".into()));
    }
    for field in ["source_key", "stem_html"] {
        if record
            .get(field)
            .and_then(Value::as_str)
            .is_none_or(|value| value.trim().is_empty())
        {
            return Err(CoreError::InvalidInput(format!("{field}必须为非空文本")));
        }
    }
    for field in [
        "group",
        "chapter",
        "lesson",
        "section",
        "notes",
        "plain_text",
    ] {
        if record.get(field).is_some_and(|value| !value.is_string()) {
            return Err(CoreError::InvalidInput(format!("{field}必须为文本")));
        }
    }
    for field in ["knowledge", "methods"] {
        if let Some(value) = record.get(field) {
            let tags = value
                .as_array()
                .ok_or_else(|| CoreError::InvalidInput(format!("{field}必须为数组")))?;
            if tags.len() > 100
                || tags.iter().any(|value| {
                    value
                        .as_str()
                        .is_none_or(|text| text.trim().is_empty() || text.chars().count() > 100)
                })
            {
                return Err(CoreError::InvalidInput(format!(
                    "{field}必须为最多100个非空短文本"
                )));
            }
        }
    }
    if let Some(value) = record.get("difficulty") {
        if value
            .as_i64()
            .is_none_or(|number| !(1..=5).contains(&number))
        {
            return Err(CoreError::InvalidInput("难度必须为1至5的整数".into()));
        }
    }
    if record
        .get("revision")
        .and_then(Value::as_i64)
        .is_none_or(|revision| revision < 1)
    {
        return Err(CoreError::InvalidInput("revision必须为正整数".into()));
    }
    Ok(())
}

pub(crate) fn bump_workspace_revision(connection: &Connection) -> Result<(), CoreError> {
    connection.execute(
        "INSERT INTO workspace_meta(key,value) VALUES ('revision','1') \
         ON CONFLICT(key) DO UPDATE SET value=CAST(CAST(value AS INTEGER)+1 AS TEXT)",
        [],
    )?;
    connection.execute(
        "INSERT INTO projection_state(key,value) VALUES ('schema_migration_version',?) \
         ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        [crate::question_record::SCHEMA_MIGRATION_VERSION],
    )?;
    Ok(())
}

pub(crate) fn bump_catalog_revision(connection: &Connection) -> Result<(), CoreError> {
    connection.execute(
        "INSERT INTO workspace_meta(key,value) VALUES ('catalog_revision','1') \
         ON CONFLICT(key) DO UPDATE SET value=CAST(CAST(value AS INTEGER)+1 AS TEXT)",
        [],
    )?;
    Ok(())
}

impl Workspace {
    fn directories(config:&WorkspaceConfig)->Result<Vec<crate::archive::DirectoryGuard>,CoreError> {
        let mut directories = Vec::new();
        for directory in [
            config.root().to_owned(),
            config.assets_path(),
            config.originals_path(),
            config.exports_path(),
            config.recovery_path(),
        ] {
            directories.push(crate::archive::create_guarded_directory(&directory)
                .map_err(|error|CoreError::InvalidInput(error.to_string()))?);
        }
        Ok(directories)
    }

    fn open_connection(config:&WorkspaceConfig)->Result<Connection,CoreError> {
        for suffix in ["-wal", "-shm", "-journal"] {
            let path = config.root().join(format!("bank.sqlite3{suffix}"));
            if let Ok(metadata) = std::fs::symlink_metadata(&path) { regular_file(&metadata)?; }
        }
        let mut connection = Connection::open_with_flags(config.database_path(),rusqlite::OpenFlags::default() | rusqlite::OpenFlags::SQLITE_OPEN_NOFOLLOW)?;
        connection.busy_timeout(Duration::from_secs(60))?;
        connection.pragma_update(None, "foreign_keys", "ON")?;
        connection.pragma_update(None, "trusted_schema", "OFF")?;
        connection.pragma_update(None, "journal_mode", "WAL")?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        transaction.execute_batch(BASE_SCHEMA)?;
        crate::taxonomy::initialize(&transaction)?;
        crate::curriculum::initialize(&transaction)?;
        crate::retrieval::initialize(&transaction)?;
        initialize_question_sequence(&transaction)?;
        transaction.execute_batch(projection::PROJECTION_SCHEMA)?;
        transaction.execute_batch(crate::tasks::JOB_INDEX_SCHEMA)?;
        crate::tasks::rebuild_job_index(&transaction)?;
        let migration_version: Option<String> = transaction
            .query_row(
                "SELECT value FROM projection_state WHERE key='schema_migration_version'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        let titles_removed = if migration_version.as_deref() == Some(crate::question_record::SCHEMA_MIGRATION_VERSION) {
            false
        } else {
            let changed = crate::question_record::migrate_database(&transaction)?;
            transaction.execute(
                "INSERT INTO projection_state(key,value) VALUES ('schema_migration_version',?) \
                 ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                [crate::question_record::SCHEMA_MIGRATION_VERSION],
            )?;
            changed
        };
        if titles_removed {
            bump_workspace_revision(&transaction)?;
            bump_catalog_revision(&transaction)?;
        }
        let version: Option<String> = transaction
            .query_row(
                "SELECT value FROM workspace_meta WHERE key='projection_version'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        let consistent: bool = transaction.query_row(
            "SELECT (SELECT COUNT(*) FROM questions)=(SELECT COUNT(*) FROM question_index) AND (SELECT COUNT(*) FROM questions)=(SELECT COUNT(*) FROM question_catalog) AND (SELECT COUNT(*) FROM questions)=(SELECT COUNT(*) FROM question_documents) AND (SELECT COUNT(*) FROM questions)=(SELECT COUNT(*) FROM question_geometry) AND (SELECT COUNT(*) FROM questions)=(SELECT COUNT(*) FROM question_features) AND (SELECT COUNT(*) FROM question_formulas)=(SELECT COUNT(*) FROM question_formula_roles)",
            [],
            |row| row.get(0),
        )?;
        if version.as_deref() != Some(projection::VERSION) || !consistent || titles_removed {
            projection::rebuild(&transaction)?;
        }
        transaction.execute(
            "INSERT OR IGNORE INTO workspace_meta(key,value) VALUES ('revision','0')",
            [],
        )?;
        transaction.execute(
            "INSERT OR IGNORE INTO workspace_meta(key,value) VALUES ('catalog_revision','1')",
            [],
        )?;
        transaction.commit()?;
        crate::course_publication::recover(config.root(), &connection)?;
        crate::retrieval::track_read_cache(&connection)?;
        Ok(connection)
    }

    pub fn open(config: WorkspaceConfig) -> Result<Self, CoreError> {
        let root_guard=crate::archive::create_guarded_directory(config.root()).map_err(|error|CoreError::InvalidInput(error.to_string()))?;
        let workspace_lock=managed_file(&config.root().join(".workspace.lock"))?;
        workspace_lock.try_lock().map_err(|_|CoreError::WorkspaceInUse)?;
        crate::backup_restore::recover_before_open(&config)?;
        let directories=Self::directories(&config)?;
        drop(root_guard);
        let database_file=managed_file(&config.database_path())?;
        let connection=Self::open_connection(&config)?;
        Ok(Self {
            config,
            backup_validator: None,
            connection: Mutex::new(connection),
            session: std::sync::RwLock::new(uuid::Uuid::new_v4().to_string()),
            _workspace_lock: workspace_lock,
            _directories: Mutex::new(directories),
            _database_file: Mutex::new(Some(database_file)),
            unavailable: AtomicBool::new(false),
            catalog_cache: Mutex::new(None),
            ui_catalog_cache: Mutex::new(None),
        })
    }

    pub fn config(&self) -> &WorkspaceConfig {
        &self.config
    }

    /// Required for manual or recovery backups of a workspace containing media.
    pub fn with_backup_validator(mut self, validator: std::sync::Arc<dyn crate::backup_restore::BackupBinaryValidator>) -> Self {
        self.backup_validator = Some(validator);
        self
    }

    pub fn backup_restore(&self,backup:&crate::backup_restore::ValidatedBackup,is_cancelled:impl FnMut()->bool)->Result<Value,CoreError> {
        self.backup_restore_checked(backup,None,None,is_cancelled)
    }

    pub fn backup_restore_if_revision(&self,backup:&crate::backup_restore::ValidatedBackup,expected_revision:i64,is_cancelled:impl FnMut()->bool)->Result<Value,CoreError> {
        self.backup_restore_checked(backup,Some(expected_revision),None,is_cancelled)
    }

    /// Retain the read gate through the entire operation, including queued database writes.
    pub fn in_session<T>(&self, expected: &str, operation: impl FnOnce(&Self)->Result<T,CoreError>)->Result<T,CoreError> {
        let session=self.session.read().map_err(|_|CoreError::LockUnavailable)?;
        if session.as_str()!=expected {return Err(CoreError::WorkspaceSessionChanged);}
        operation(self)
    }

    pub fn workspace_session(&self)->Result<String,CoreError> {
        Ok(self.session.read().map_err(|_|CoreError::LockUnavailable)?.clone())
    }

    pub fn backup_restore_in_session(&self,backup:&crate::backup_restore::ValidatedBackup,expected_revision:i64,expected_session:&str,is_cancelled:impl FnMut()->bool)->Result<Value,CoreError> {
        self.backup_restore_checked(backup,Some(expected_revision),Some(expected_session),is_cancelled)
    }

    fn backup_restore_checked(&self,backup:&crate::backup_restore::ValidatedBackup,expected_revision:Option<i64>,expected_session:Option<&str>,mut is_cancelled:impl FnMut()->bool)->Result<Value,CoreError> {
        let mut session=self.session.write().map_err(|_|CoreError::LockUnavailable)?;
        if expected_session.is_some_and(|expected|expected!=session.as_str()) {return Err(CoreError::WorkspaceSessionChanged);}
        if !backup.summary().restore_ready { return Err(CoreError::InvalidInput("备份未完成完整校验".into())); }
        let mut connection=self.connection()?;
        let current:i64=connection.query_row("SELECT CAST(value AS INTEGER) FROM workspace_meta WHERE key='revision'",[],|row|row.get(0))?;
        if expected_revision.is_some_and(|expected|expected<0||expected!=current) {return Err(CoreError::CourseVersionConflict("恢复预览后工作区已有新修改，请重新预览备份".into()));}
        let next_revision=current.checked_add(1).ok_or_else(||CoreError::InvalidInput("工作区修订号溢出".into()))?;
        if is_cancelled() { return Err(CoreError::Cancelled); }
        let previous_backup=crate::backup::create_recovery_snapshot(self,crate::backup::RecoveryPoint::BeforeRestore,2,&mut is_cancelled)?;
        if is_cancelled() { return Err(CoreError::Cancelled); }
        // Construct the placeholder first so allocation failure leaves the live session intact.
        let placeholder=Connection::open_in_memory()?;
        let mut database_file=self._database_file.lock().map_err(|_|CoreError::LockUnavailable)?;
        let mut directories=self._directories.lock().map_err(|_|CoreError::LockUnavailable)?;
        let mut catalog_cache=self.catalog_cache.lock().map_err(|_|CoreError::LockUnavailable)?;
        let mut ui_catalog_cache=self.ui_catalog_cache.lock().map_err(|_|CoreError::LockUnavailable)?;
        connection.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)")?;
        crate::retrieval::clear_read_cache(&connection)?;
        let old=std::mem::replace(&mut *connection,placeholder);
        if let Err((old,error))=old.close() { *connection=old;return Err(error.into()); }
        database_file.take();
        directories.clear();
        let operation=crate::backup_restore::apply_closed(&self.config,backup,&mut is_cancelled);
        // Switch identity as soon as publication succeeds, even if reopening or cleanup fails.
        if operation.is_ok() {*session=uuid::Uuid::new_v4().to_string();}
        let reopened=(|| {
            crate::backup_restore::recover_before_open(&self.config)?;
            let guarded=Self::directories(&self.config)?;
            let file=managed_file(&self.config.database_path())?;
            let reopened=Self::open_connection(&self.config)?;
            Ok::<_,CoreError>((guarded,file,reopened))
        })();
        match reopened {
            Ok((guarded,file,reopened))=>{
                *connection=reopened;*database_file=Some(file);*directories=guarded;
                *catalog_cache=None;
                *ui_catalog_cache=None;
                if operation.is_ok() {connection.execute("UPDATE workspace_meta SET value=? WHERE key='revision'",[next_revision.to_string()])?;}
            },
            Err(error)=>{
                self.unavailable.store(true,Ordering::Release);
                return Err(CoreError::Io(std::io::Error::other(format!("工作区恢复后未能重新打开，请重新启动以恢复完整工作区：{error}"))));
            }
        }
        let mut result=operation?;
        result["previous_backup"]=previous_backup;
        result["workspace_session"]=session.clone().into();
        Ok(result)
    }

    /// Explicit offline check. SQLite integrity_check also verifies index entries.
    pub fn check_projection_integrity(&self)->Result<Value,CoreError>{
        let mut db=self.connection()?;
        let tx=db.transaction()?;
        let status:String=tx.query_row("PRAGMA integrity_check",[],|r|r.get(0))?;
        if status!="ok"{return Err(CoreError::InvalidInput(status));}
        let mut counts=serde_json::json!({});
        for table in ["questions","question_index","question_catalog","question_documents","question_geometry","question_features","question_postings","question_tags","question_formulas","question_formula_roles","question_methods","question_knowledge","question_curriculum","question_search_entries","question_search_summary","practice_materials"] {
            let count:i64=tx.query_row(&format!("SELECT count(*) FROM {table}"),[],|r|r.get(0))?;
            counts[table]=count.into();
            if matches!(table,"question_index"|"question_catalog"|"question_documents"|"question_geometry"|"question_features") &&
                (counts[table]!=counts["questions"] || tx.query_row(&format!("SELECT EXISTS(SELECT id FROM questions EXCEPT SELECT question_id FROM {table})"),[],|r|r.get::<_,bool>(0))?) {
                return Err(CoreError::InvalidInput(format!("投影缺失 {table}")));
            }
        }
        for index in ["term_postings","tag_postings","question_reprints","formula_shapes","formula_reprints","curriculum_questions","search_entry_lookup"]{
            tx.query_row("SELECT 1 FROM sqlite_schema WHERE type='index' AND name=?",[index],|_|Ok(()))?;
        }
        Ok(counts)
    }

    pub(crate) fn connection(&self) -> Result<MutexGuard<'_, Connection>, CoreError> {
        let connection=self.connection
            .lock()
            .map_err(|_| CoreError::LockUnavailable)?;
        if self.unavailable.load(Ordering::Acquire) { return Err(CoreError::Io(std::io::Error::other("工作区需要重新启动完成恢复"))); }
        Ok(connection)
    }

    pub fn workspace_revision(&self) -> Result<i64, CoreError> {
        Ok(self.connection()?.query_row(
            "SELECT CAST(value AS INTEGER) FROM workspace_meta WHERE key='revision'",
            [],
            |row| row.get(0),
        )?)
    }

    pub fn rebuild_projections(&self) -> Result<(), CoreError> {
        let mut connection = self.connection()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        projection::rebuild(&transaction)?;
        bump_workspace_revision(&transaction)?;
        bump_catalog_revision(&transaction)?;
        transaction.commit()?;
        Ok(())
    }

    pub fn questions_list(&self, filter: &QuestionFilter) -> Result<QuestionPage, CoreError> {
        let connection = self.connection()?;
        projection::list(&connection, filter)
    }

    pub fn questions_list_cards(&self, filter: &QuestionFilter) -> Result<QuestionPage, CoreError> {
        let connection = self.connection()?;
        projection::list_cards(&connection, filter)
    }

    pub fn questions_get_many_cards(&self, ids: &[i64]) -> Result<Vec<Value>, CoreError> {
        let connection = self.connection()?;
        let map = projection::question_cards_map(&connection, ids)?;
        Ok(ids.iter().filter_map(|id| map.get(id).cloned()).collect())
    }

    pub fn metadata(&self) -> Result<Value, CoreError> {
        let connection = self.connection()?;
        let mut result = Map::new();
        for (field, table, column) in [
            ("knowledge", "question_knowledge", "value"),
            ("methods", "question_methods", "value"),
            ("groups", "question_index", "category"),
            ("chapters", "question_index", "chapter"),
            ("lessons", "question_index", "lesson"),
        ] {
            let mut statement = connection.prepare(&format!(
                "SELECT DISTINCT {column} FROM {table} WHERE {column}<>'' ORDER BY {column}"
            ))?;
            let values: Vec<String> = statement
                .query_map([], |row| row.get(0))?
                .collect::<Result<_, _>>()?;
            result.insert(field.into(), json!(values));
        }
        let types = ["选择题", "填空题", "解答题", "综合题", "待判断"];
        let mut type_counts: Map<String, Value> =
            types.iter().map(|kind| ((*kind).into(), json!(0))).collect();
        let mut type_statement = connection.prepare(
            "SELECT question_type,COUNT(*) FROM question_index GROUP BY question_type",
        )?;
        let mut type_rows = type_statement.query([])?;
        while let Some(row) = type_rows.next()? {
            let kind: String = row.get(0)?;
            let count: i64 = row.get(1)?;
            if type_counts.contains_key(&kind) {
                type_counts.insert(kind, count.into());
            }
        }
        drop(type_rows);
        drop(type_statement);
        let mut counts = Map::new();
        for table in ["questions", "baskets", "mistakes"] {
            let count: i64 =
                connection.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                    row.get(0)
                })?;
            counts.insert(table.into(), count.into());
        }
        let assets = std::fs::read_dir(self.config.assets_path())?
            .try_fold(0usize, |acc, entry| entry.map(|_| acc + 1))?;
        counts.insert("assets".into(), json!(assets));
        result.insert("question_types".into(), json!(types));
        result.insert("question_type_counts".into(), type_counts.into());
        result.insert("counts".into(), counts.into());
        result.insert("default_import_path".into(), "".into());
        let mut statement = connection.prepare("SELECT value FROM workspace_meta WHERE key LIKE 'course_recovery_warning:%' ORDER BY key")?;
        let warnings: Vec<Value> = statement.query_map([], |row|row.get::<_,String>(0))?
            .map(|message|message.map(|message|json!({"code":"course_recovery_incomplete","message":message})))
            .collect::<Result<_,_>>()?;
        result.insert("workspace_warnings".into(), warnings.into());
        Ok(result.into())
    }

    pub fn question_get(&self, identity: i64) -> Result<Value, CoreError> {
        let connection = self.connection()?;
        crate::learning::question_record(&connection, identity)
    }

    pub fn question_insert(&self, mut record: Value) -> Result<Value, CoreError> {
        crate::question_record::strip_title(&mut record);
        crate::hydrate_stem_html(&mut record);
        let original_stem=record["stem_html"].clone();
        crate::answer_slots::normalize_body(&mut record);
        crate::choice_text::repair_record(&mut record);
        if original_stem!=record["stem_html"] {record["plain_text"]=crate::course_validation::search_text(record["stem_html"].as_str().unwrap_or(""))?.into();}
        if let Some(object) = record.as_object_mut() {
            object.remove("id");
            object.entry("revision").or_insert(json!(1));
        }
        validate_record(&record)?;
        let mut connection = self.connection()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let identity = insert_question(&transaction, &record)?;
        projection::project_question(&transaction, identity, &record)?;
        bump_workspace_revision(&transaction)?;
        bump_catalog_revision(&transaction)?;
        transaction.commit()?;
        record["id"] = identity.into();
        Ok(record)
    }

    pub fn question_update(
        &self,
        identity: i64,
        expected_revision: i64,
        changes: Map<String, Value>,
    ) -> Result<Value, CoreError> {
        let patch = QuestionPatch {
            id: identity,
            expected_revision,
            changes,
        };
        Ok(self.questions_update(&[patch])?.remove(0))
    }

    pub fn question_create_with_renderers(&self,changes:Map<String,Value>,validator:&dyn crate::question_edit::EditedAssetValidator,renderer:&dyn crate::question_edit::FormulaRenderer)->Result<Value,CoreError>{
        let mut connection=self.connection()?;let transaction=connection.transaction_with_behavior(TransactionBehavior::Immediate)?;let mut publication=None;
        let result=(||{
            let now=time::OffsetDateTime::now_utc().format(&time::format_description::well_known::Rfc3339).map_err(|error|CoreError::InvalidInput(error.to_string()))?;
            let original=serde_json::json!({"source_key":format!("manual:{}",uuid::Uuid::new_v4().simple()),"group":"手工录入","chapter":"","lesson":"","pages":[],"stem_html":"","knowledge":[],"methods":[],"difficulty":3,"answer_html":"","latex":"","notes":"","reviewed":false,"answer_reviewed":false,"revision":1,"created_at":now});
            let(changes,assets)=crate::question_edit::prepare_inline_assets(&changes,validator)?;
            if !assets.is_empty(){publication=Some(crate::course_publication::Publication::prepare_assets(self.config.root(),&assets)?);publication.as_mut().unwrap().publish()?;}
            let mut record=crate::question_edit::normalize_question_edit_with_renderer(&original,&changes,&self.config.assets_path(),renderer)?;crate::question_edit::validate_question_edit_assets(&record,&self.config.assets_path(),validator)?;validate_record(&record)?;
            let id=insert_question(&transaction,&record)?;projection::project_question(&transaction,id,&record)?;bump_workspace_revision(&transaction)?;bump_catalog_revision(&transaction)?;if let Some(staged)=&publication{transaction.execute("INSERT INTO workspace_meta(key,value) VALUES (?,?)",params![staged.marker(),"committed"])?;}record["id"]=id.into();Ok::<_,CoreError>(record)
        })();
        let mut record=match result{Ok(record)=>{if let Err(error)=transaction.commit(){if let Some(staged)=&mut publication{staged.rollback(&connection)?;}return Err(error.into());}record},Err(error)=>{drop(transaction);if let Some(staged)=&mut publication{staged.rollback(&connection)?;}return Err(error);}};
        if let Some(staged)=&mut publication{if let Err(error)=staged.finish(&connection){record["storage_warning"]=format!("题目已创建，素材暂存将在下次启动重试清理：{error}").into();}}Ok(record)
    }

    pub fn questions_update(&self, patches: &[QuestionPatch]) -> Result<Vec<Value>, CoreError> {
        self.questions_update_checked(patches, None, None, false, None)
    }

    /// Explicit maintenance for verified presentation-only changes. Normal UI
    /// edits still invalidate review metadata; callers must verify content fidelity.
    pub fn question_update_preserving_review(&self, identity:i64, expected_revision:i64, changes:Map<String,Value>) -> Result<Value, CoreError> {
        let patches=[QuestionPatch{id:identity,expected_revision,changes}];
        Ok(self.questions_update_checked(&patches,None,None,true,None)?.remove(0))
    }
    pub fn questions_update_preserving_review(&self, patches:&[QuestionPatch]) -> Result<Vec<Value>,CoreError> {
        self.questions_update_checked(patches,None,None,true,None)
    }

    pub fn question_repaginate_classroom(&self, patch: QuestionPatch) -> Result<Value, CoreError> {
        Ok(self.questions_update_checked(&[patch], None, None, true, Some(Maintenance::ClassroomPagination))?.remove(0))
    }

    /// Presentation maintenance only: derive every byte from the existing body.
    /// Preserve source selection, review metadata, evidence and classroom geometry.
    pub fn questions_clean_answer_slots(&self,patches:&[QuestionPatch])->Result<Vec<Value>,CoreError>{
        self.questions_update_checked(patches,None,None,true,Some(Maintenance::Pages(|q,_|{crate::answer_slots::normalize_body(q);Ok(())})))
    }
    pub fn questions_repair_choice_answers(&self,patches:&[QuestionPatch])->Result<Vec<Value>,CoreError>{
        self.questions_update_checked(patches,None,None,true,Some(Maintenance::Pages(|q,_|{crate::choice_text::repair_record(q);Ok(())})))
    }
    /// Class-only verified continuation annotations, with normal atomic version
    /// checks and projection updates while retaining classroom and review data.
    pub fn questions_annotate_print_context(&self,patches:&[QuestionPatch])->Result<Vec<Value>,CoreError>{
        self.questions_update_checked(patches,None,None,true,Some(Maintenance::Pages(crate::print_content::annotations::apply)))
    }
    /// Verified source-data & print-metadata repair (preserves authored classroom geometry,
    /// source_pages, baselines and runs full validation + search/catalog projection updates).
    pub fn questions_apply_verified_source_repairs(&self, patches: &[QuestionPatch]) -> Result<Vec<Value>, CoreError> {
        self.questions_update_checked(patches, None, None, true, Some(Maintenance::VerifiedSourceRepair))
    }
    /// Source-verified caption-only repair, retaining authored geometry/review.
    pub fn questions_repair_figure_captions(&self,patches:&[QuestionPatch])->Result<Vec<Value>,CoreError>{
        self.questions_update_checked(patches,None,None,true,Some(Maintenance::FigureCaptions))
    }

    pub fn preview_external_figure_captions(&self,patch:&QuestionPatch)->Result<Value,CoreError>{
        let mut q=self.question_get(patch.id)?;let actual=q["revision"].as_i64().unwrap_or(1);
        if patch.expected_revision!=actual{return Err(CoreError::RevisionConflict{id:patch.id,expected:patch.expected_revision,actual});}
        crate::figure_caption_assets::apply(&mut q,&patch.changes,&self.config.assets_path())?;Ok(q)
    }
    pub fn questions_externalize_figure_captions(&self,patches:&[QuestionPatch])->Result<Vec<Value>,CoreError>{
        self.questions_update_checked(patches,None,None,true,Some(Maintenance::FigureCaptionAssets))
    }

    /// Read-only derivation of reviewed crops and optional faithful classroom pagination.
    pub fn preview_figure_splits(&self,patch:&QuestionPatch)->Result<Value,CoreError>{
        let mut q=self.question_get(patch.id)?;
        let actual=q["revision"].as_i64().unwrap_or(1);
        if patch.expected_revision!=actual{return Err(CoreError::RevisionConflict{id:patch.id,expected:patch.expected_revision,actual});}
        crate::figure_splits::apply(&mut q,&patch.changes,&self.config.assets_path())?;Ok(q)
    }
    /// Reviewed figure maintenance. Preserve review/source data and use the normal
    /// optimistic transaction, revision bump and search projection updates.
    pub fn questions_split_figures(&self,patches:&[QuestionPatch])->Result<Vec<Value>,CoreError>{
        self.questions_update_checked(patches,None,None,true,Some(Maintenance::FigureSplits))
    }

    pub fn question_update_with_asset_validator(
        &self,
        identity: i64,
        expected_revision: i64,
        changes: Map<String, Value>,
        validator: &dyn crate::question_edit::EditedAssetValidator,
    ) -> Result<Value, CoreError> {
        let patches = [QuestionPatch { id: identity, expected_revision, changes }];
        Ok(self.questions_update_checked(&patches,Some(validator),None,false,None)?.remove(0))
    }

    pub fn question_update_with_renderers(&self,identity:i64,expected_revision:i64,changes:Map<String,Value>,validator:&dyn crate::question_edit::EditedAssetValidator,renderer:&dyn crate::question_edit::FormulaRenderer)->Result<Value,CoreError> {
        let patches=[QuestionPatch{id:identity,expected_revision,changes}];
        Ok(self.questions_update_checked(&patches,Some(validator),Some(renderer),false,None)?.remove(0))
    }

    fn questions_update_checked(&self, patches: &[QuestionPatch], validator: Option<&dyn crate::question_edit::EditedAssetValidator>, renderer:Option<&dyn crate::question_edit::FormulaRenderer>, preserve_review:bool,maintenance:Option<Maintenance>) -> Result<Vec<Value>, CoreError> {
        let mut connection = self.connection()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut publications=Vec::<crate::course_publication::Publication>::new();
        let apply_result=(|| {
        let mut updated = Vec::new();
        let mut any_catalog_changed = false;
        let mut identities = std::collections::HashSet::new();
        for patch in patches {
            if patch.expected_revision < 1 || !identities.insert(patch.id) {
                return Err(CoreError::InvalidInput(
                    "必须提供正整数版本且批次题号不能重复".into(),
                ));
            }
            let record = crate::learning::question_record(&transaction, patch.id)?;
            let previous=&record;
            let actual = record["revision"].as_i64().filter(|revision| *revision > 0)
                .ok_or_else(|| CoreError::InvalidInput("现有revision无效或超出支持范围，拒绝覆盖".into()))?;
            if actual != patch.expected_revision {
                return Err(CoreError::RevisionConflict {
                    id: patch.id,
                    expected: patch.expected_revision,
                    actual,
                });
            }
            let changes=if let Some(validator)=validator {
                let (changes,assets)=crate::question_edit::prepare_inline_assets(&patch.changes,validator)?;
                if !assets.is_empty() {
                    publications.push(crate::course_publication::Publication::prepare_assets(self.config.root(),&assets)?);
                    publications.last_mut().unwrap().publish()?;
                }
                changes
            } else {patch.changes.clone()};
            let review=if preserve_review { Some(["reviewed","answer_reviewed","transcription_status","transcription"].map(|key|(key,record.get(key).cloned()))) } else { None };
            let mut record=if let Some(normalize)=maintenance {
                let mut cleaned=record.clone();
                match normalize {
                    Maintenance::Pages(f) => f(&mut cleaned,&changes)?,
                    Maintenance::FigureCaptions => crate::print_content::figure_captions::apply(&mut cleaned,&changes)?,
                    Maintenance::FigureCaptionAssets => crate::figure_caption_assets::apply(&mut cleaned,&changes,&self.config.assets_path())?,
                    Maintenance::FigureSplits => crate::figure_splits::apply(&mut cleaned,&changes,&self.config.assets_path())?,
                    Maintenance::ClassroomPagination => crate::question_edit::repaginate_classroom(&mut cleaned,&changes,&self.config.assets_path())?,
                    Maintenance::VerifiedSourceRepair => apply_verified_source_repair(&mut cleaned, &changes)?,
                }
                if matches!(normalize,Maintenance::Pages(_)) && (changes.len()!=1||changes.get("pages")!=cleaned.get("pages")) {
                    return Err(CoreError::InvalidInput("正文维护只能保存公共规则生成的正文页".into()));
                }
                let mut plain=crate::course_validation::search_text(cleaned["stem_html"].as_str().unwrap_or(""))?;
                if let Some(ocr)=cleaned["ocr_text"].as_str().filter(|s|!s.is_empty()){plain.push(' ');plain.push_str(ocr);}
                cleaned["plain_text"]=plain.into();cleaned
            }else{match renderer {
                Some(renderer)=>crate::question_edit::normalize_question_edit_with_renderer(&record,&changes,&self.config.assets_path(),renderer)?,
                None=>crate::question_edit::normalize_question_edit(&record,&changes,&self.config.assets_path())?,
            }};
            if let Some(review)=review {
                for (key,value) in review {
                    match value { Some(value)=>{record[key]=value;},None=>{record.as_object_mut().unwrap().remove(key);} }
                }
            }
            if let Some(validator) = validator {
                crate::question_edit::validate_question_edit_assets(&record,&self.config.assets_path(),validator)?;
            }
            let revision = actual
                .checked_add(1)
                .ok_or_else(|| CoreError::InvalidInput("revision溢出".into()))?;
            record["revision"] = revision.into();
            record["updated_at"] = time::OffsetDateTime::now_utc()
                .format(&time::format_description::well_known::Rfc3339)
                .map_err(|error| CoreError::InvalidInput(error.to_string()))?
                .into();
            validate_record(&record)?;
            record.as_object_mut().unwrap().remove("id");
            transaction.execute(
                "UPDATE questions SET payload=? WHERE id=?",
                params![crate::stem::encode(&record)?, patch.id],
            )?;
            if projection::project_edit(&transaction,patch.id,&record,Some(previous))? {
                any_catalog_changed = true;
            }
            record["id"] = patch.id.into();
            updated.push(record);
        }
        if !patches.is_empty() {
            bump_workspace_revision(&transaction)?;
            if any_catalog_changed {
                bump_catalog_revision(&transaction)?;
            }
        }
        for publication in &publications {transaction.execute("INSERT INTO workspace_meta(key,value) VALUES (?,?)",params![publication.marker(),"committed"])?;}
        Ok(updated)
        })();
        let mut updated=match apply_result {
            Ok(updated)=>{
                if let Err(error)=transaction.commit(){for publication in &mut publications{publication.rollback(&connection)?;}return Err(error.into());}
                updated
            },
            Err(error)=>{drop(transaction);for publication in &mut publications{publication.rollback(&connection)?;}return Err(error);}
        };
        for publication in &mut publications {
            if let Err(error)=publication.finish(&connection) {
                // The committed journal remains recoverable at next startup.
                for record in &mut updated {record["storage_warning"]=format!("题目已保存，素材暂存将在下次启动重试清理：{error}").into();}
            }
        }
        Ok(updated)
    }

    pub fn backup_base_database(&self, target: &Path) -> Result<(), CoreError> {
        if !target.is_absolute() || target.exists() {
            return Err(CoreError::InvalidInput(
                "备份目标必须为尚不存在的绝对文件路径".into(),
            ));
        }
        let parent = target.parent().ok_or(CoreError::InvalidWorkspace)?;
        let temporary = tempfile::NamedTempFile::new_in(parent)?.into_temp_path();
        let connection = self.connection()?;
        let mut backup_connection = Connection::open(&temporary)?;
        {
            let backup = rusqlite::backup::Backup::new(&connection, &mut backup_connection)?;
            backup.run_to_completion(2048, Duration::ZERO, None)?;
        }
        backup_connection.execute_batch(projection::DROP_REBUILDABLE_OBJECTS_SQL)?;
        backup_connection.pragma_update(None, "journal_mode", "DELETE")?;
        backup_connection
            .close()
            .map_err(|(_, error)| CoreError::Sqlite(error))?;
        temporary
            .persist_noclobber(target)
            .map_err(|error| CoreError::Io(error.error))?;
        Ok(())
    }
}

fn apply_verified_source_repair(record: &mut Value, changes: &Map<String, Value>) -> Result<(), CoreError> {
    if changes.is_empty()
        || !changes
            .keys()
            .all(|k| ["pages", "course_layout", "question_type", "print_layout"].contains(&k.as_str()))
    {
        return Err(CoreError::InvalidInput(
            "源题修复仅允许修改 pages、course_layout、question_type 或 print_layout".into(),
        ));
    }
    if let Some(pages_val) = changes.get("pages") {
        let previous = record["pages"]
            .as_array()
            .ok_or_else(|| CoreError::InvalidInput("原题缺少 pages".into()))?
            .clone();
        let pages = pages_val
            .as_array()
            .ok_or_else(|| CoreError::InvalidInput("pages 必须为数组".into()))?;
        if pages.len() != previous.len() {
            return Err(CoreError::InvalidInput("源题修复不得增删页数".into()));
        }
        for (old, new) in previous.iter().zip(pages) {
            if old["id"] != new["id"] {
                return Err(CoreError::InvalidInput("源题修复不得更改页 ID".into()));
            }
            if new["html"].as_str().is_none() {
                return Err(CoreError::InvalidInput("页 HTML 无效".into()));
            }
        }
        if let Some(layouts) = record.get_mut("course_layout").and_then(Value::as_array_mut) {
            if !changes.contains_key("course_layout") {
                for (old, new) in previous.iter().zip(pages) {
                    for layout in layouts.iter_mut() {
                        if layout["id"] == old["id"] && layout["html"] == old["html"] {
                            layout["html"] = new["html"].clone();
                        }
                    }
                }
            }
        }
        record["pages"] = pages_val.clone();
        record["stem_html"] = crate::reconstruct_stem_html(&record["pages"])
            .ok_or_else(|| CoreError::InvalidInput("无法重建 stem_html".into()))?
            .into();
    }
    if let Some(layouts_val) = changes.get("course_layout") {
        let previous = record["course_layout"]
            .as_array()
            .ok_or_else(|| CoreError::InvalidInput("原题缺少 course_layout".into()))?;
        let layouts = layouts_val
            .as_array()
            .ok_or_else(|| CoreError::InvalidInput("course_layout 必须为数组".into()))?;
        if layouts.len() != previous.len() {
            return Err(CoreError::InvalidInput("course_layout 页数不能改变".into()));
        }
        for (old, new) in previous.iter().zip(layouts) {
            if old["id"] != new["id"] || old["layout"] != new["layout"] || old["figures"] != new["figures"] {
                return Err(CoreError::InvalidInput(
                    "源题修复必须保留 course_layout 的页 ID、布局模式和题图定位".into(),
                ));
            }
        }
        record["course_layout"] = layouts_val.clone();
    }
    if let Some(qt) = changes.get("question_type") {
        let qts = qt
            .as_str()
            .ok_or_else(|| CoreError::InvalidInput("题型必须为字符串".into()))?;
        if !["选择题", "填空题", "解答题", "综合题", "待判断"].contains(&qts) {
            return Err(CoreError::InvalidInput(format!("无效题型：{qts}")));
        }
        record["question_type"] = qt.clone();
    }
    if let Some(pl) = changes.get("print_layout") {
        if let Some(layouts) = record.get("course_layout").and_then(Value::as_array) {
            crate::course_validation::validate_print_layout(pl, layouts)?;
        }
        record["print_layout"] = pl.clone();
    }
    Ok(())
}
