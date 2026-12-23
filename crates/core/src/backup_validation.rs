use crate::{
    originals::{self, OriginalMetadata},
    strict_json,
};
use flate2::read::MultiGzDecoder;
use regex::Regex;
use rusqlite::{Connection, OpenFlags, Row, types::ValueRef};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    fs::File,
    io::Read,
    path::{Component, Path, PathBuf},
};

#[derive(Clone, Copy, Debug, Serialize)]
pub struct BackupValidationLimits {
    pub maximum_manifest_bytes: usize,
    pub maximum_payload_bytes: usize,
    pub maximum_database_bytes: u64,
    pub maximum_file_bytes: u64,
    pub maximum_staged_bytes: u64,
    pub maximum_original_bytes: u64,
    pub maximum_original_total_bytes: u64,
    pub maximum_records: u64,
    pub maximum_files: u64,
}

impl Default for BackupValidationLimits {
    fn default() -> Self {
        Self {
            maximum_manifest_bytes: 1024 * 1024,
            maximum_payload_bytes: 64 * 1024 * 1024,
            maximum_database_bytes: 4 * 1024 * 1024 * 1024,
            maximum_file_bytes: 4 * 1024 * 1024 * 1024,
            maximum_staged_bytes: 4 * 1024 * 1024 * 1024,
            maximum_original_bytes: 4 * 1024 * 1024 * 1024,
            maximum_original_total_bytes: 4 * 1024 * 1024 * 1024,
            maximum_records: 1_000_000,
            maximum_files: 100_000,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum BackupValidationError {
    #[error("备份暂存区必须为无父级跳转的绝对目录")]
    InvalidStage,
    #[error("备份资源限制无效")]
    InvalidLimits,
    #[error("备份资源超出限制：{0}")]
    Limit(&'static str),
    #[error("备份暂存路径或对象不受支持：{0}")]
    UnsafePath(PathBuf),
    #[error("备份manifest必须为math-bank-backup整数版本1")]
    InvalidManifest,
    #[error("备份数据库结构不受支持：{0}")]
    Schema(String),
    #[error("备份数据库quick_check未通过")]
    IntegrityCheck,
    #[error("备份记录无效：{0}")]
    Record(String),
    #[error("备份素材SHA256不符：{0}")]
    AssetHash(PathBuf),
    #[error("备份JSON校验失败：{0}")]
    Json(#[from] strict_json::StrictJsonError),
    #[error("备份数据库读取失败：{0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("备份文件读取失败：{0}")]
    Io(#[from] std::io::Error),
    #[error("备份原稿完整性校验失败：{0}")]
    Original(#[from] originals::OriginalError),
}

#[derive(Debug, Serialize)]
pub struct BackupWarning {
    pub code: &'static str,
    pub count: u64,
    pub sample_record_ids: Vec<i64>,
}

#[derive(Debug, Serialize)]
pub struct AssetToValidate {
    pub relative_path: String,
    pub sha256: String,
    pub bytes: u64,
}

#[derive(Debug, Serialize)]
pub struct OriginalReference {
    pub course_id: String,
    pub original_id: String,
    pub lesson_ids: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct OriginalToValidate {
    pub metadata: OriginalMetadata,
    pub references: Vec<OriginalReference>,
}

#[derive(Debug, Serialize)]
pub struct BackupValidationSummary {
    pub manifest: Value,
    pub table_counts: BTreeMap<String, u64>,
    pub legacy_without_datasets: bool,
    pub ordinary_indexes: Vec<String>,
    pub staged_bytes: u64,
    pub decoded_original_bytes: u64,
    pub assets_requiring_format_validation: Vec<AssetToValidate>,
    pub originals_requiring_pdf_validation: Vec<OriginalToValidate>,
    pub warnings: Vec<BackupWarning>,
    pub limits: BackupValidationLimits,
    pub limits_are_new_resource_boundaries: bool,
    pub requires_question_content_semantic_validation: bool,
    pub restore_ready: bool,
}

type Result<T> = std::result::Result<T, BackupValidationError>;

const TABLES: [&str; 14] = [
    "questions",
    "baskets",
    "snapshots",
    "mistakes",
    "jobs",
    "settings",
    "datasets",
    "taxonomy_terms",
    "curriculum_nodes",
    "curriculum_bindings",
    "retrieval_profiles",
    "solution_drafts",
    "recommendation_feedback",
    "recommendation_edges",
];

struct Column {
    name: &'static str,
    kind: &'static str,
    not_null: i64,
    primary_key: i64,
}

fn expected_columns(table: &str) -> Vec<Column> {
    let id = Column {
        name: "id",
        kind: "INTEGER",
        not_null: 0,
        primary_key: 1,
    };
    let payload = Column {
        name: "payload",
        kind: "TEXT",
        not_null: 1,
        primary_key: 0,
    };
    match table {
        "questions" => vec![
            id,
            Column {
                name: "source_key",
                kind: "TEXT",
                not_null: 0,
                primary_key: 0,
            },
            payload,
        ],
        "snapshots" => vec![
            id,
            Column {
                name: "basket_id",
                kind: "INTEGER",
                not_null: 0,
                primary_key: 0,
            },
            payload,
        ],
        "mistakes" => vec![
            id,
            Column {
                name: "question_id",
                kind: "INTEGER",
                not_null: 0,
                primary_key: 0,
            },
            payload,
        ],
        "settings" => vec![
            Column {
                name: "key",
                kind: "TEXT",
                not_null: 0,
                primary_key: 1,
            },
            payload,
        ],
        "datasets" | "taxonomy_terms" | "curriculum_nodes" | "curriculum_bindings" | "retrieval_profiles" | "solution_drafts" | "recommendation_feedback" | "recommendation_edges" => vec![
            Column {
                name: "id",
                kind: "TEXT",
                not_null: 0,
                primary_key: 1,
            },
            payload,
        ],
        _ => vec![id, payload],
    }
}

fn file(path: &Path) -> Result<(crate::archive::AbsoluteFile, File)> {
    let guard = crate::archive::AbsoluteFile::open(path)
        .map_err(|_| BackupValidationError::UnsafePath(path.into()))?;
    Ok((guard, File::open(path)?))
}

fn bounded_read(path: &Path, maximum: u64) -> Result<Vec<u8>> {
    let (_guard, file) = file(path)?;
    if file.metadata()?.len() > maximum {
        return Err(BackupValidationError::Limit("file bytes"));
    }
    let mut bytes = Vec::new();
    let bounded = maximum
        .checked_add(1)
        .ok_or(BackupValidationError::InvalidLimits)?;
    file.take(bounded).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > maximum {
        return Err(BackupValidationError::Limit("actual file bytes"));
    }
    Ok(bytes)
}

fn regular_directory(path: &Path) -> Result<()> {
    let metadata = std::fs::symlink_metadata(path)?;
    #[cfg(windows)]
    let reparse = {
        use std::os::windows::fs::MetadataExt;
        metadata.file_attributes() & 0x400 != 0
    };
    #[cfg(not(windows))]
    let reparse = metadata.file_type().is_symlink();
    if !metadata.is_dir() || reparse {
        return Err(BackupValidationError::UnsafePath(path.into()));
    }
    Ok(())
}

pub(crate) fn immutable_uri(path: &Path) -> Result<String> {
    let text = path
        .to_str()
        .ok_or(BackupValidationError::InvalidStage)?
        .replace('\\', "/");
    let mut uri = String::from("file:");
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"/-._~:".contains(&byte) {
            uri.push(char::from(byte));
        } else {
            uri.push_str(&format!("%{byte:02X}"));
        }
    }
    uri.push_str("?mode=ro&immutable=1");
    Ok(uri)
}

fn validate_schema(connection: &Connection, edges_version: u8) -> Result<(bool, Vec<String>)> {
    use crate::retrieval::edges::{COMPACT_SCHEMA, COMPACT_SCHEMA_V2};
    let expected_compact = if edges_version == 2 {
        &COMPACT_SCHEMA_V2
    } else {
        &COMPACT_SCHEMA
    };
    let mut compact_objects = HashSet::new();
    let mut tables = HashSet::new();
    let unsupported_constraints =
        Regex::new(r"(?i)\b(?:CHECK|COLLATE|CONFLICT|DEFERRABLE|INITIALLY|STRICT|WITHOUT|MATCH)\b")
            .unwrap();
    let mut statement = connection.prepare("SELECT type,name,tbl_name,sql FROM sqlite_schema")?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let kind: String = row.get(0)?;
        let name: String = row.get(1)?;
        let table: String = row.get(2)?;
        let sql: Option<String> = row.get(3)?;
        if edges_version >= 2 {
            if let Some((_, expected_sql)) = expected_compact.iter().find(|(key, _)| *key == name) {
                let expected_type = if expected_sql.starts_with("CREATE TABLE") { "table" } else { "index" };
                if kind != expected_type || !sql.as_deref().is_some_and(|actual| {
                    actual.split_whitespace().eq(expected_sql.split_whitespace())
                }) {
                    return Err(BackupValidationError::Schema(name));
                }
                compact_objects.insert(name);
                continue;
            }
            if kind == "index" && sql.is_none() && table.starts_with("recommendation_edge")
                && name == format!("sqlite_autoindex_{table}_1")
                && expected_compact[..3].iter().any(|(expected, _)| *expected == table)
            {
                continue;
            }
            if table.starts_with("recommendation_edge") {
                return Err(BackupValidationError::Schema(name));
            }
        }
        match kind.as_str() {
            "table" if TABLES.contains(&name.as_str()) => {
                let sql = sql.ok_or_else(|| BackupValidationError::Schema(name.clone()))?;
                let words: Vec<_> = sql
                    .split_whitespace()
                    .take(2)
                    .map(str::to_ascii_uppercase)
                    .collect();
                if words != ["CREATE", "TABLE"]
                    || sql.contains("--")
                    || sql.contains("/*")
                    || sql.contains("*/")
                    || unsupported_constraints.is_match(&sql)
                {
                    return Err(BackupValidationError::Schema(name));
                }
                tables.insert(table);
            }
            "index" if TABLES.contains(&table.as_str()) => (),
            _ => return Err(BackupValidationError::Schema(format!("{kind}:{name}"))),
        }
    }
    if edges_version >= 2 && compact_objects.len() != expected_compact.len() {
        return Err(BackupValidationError::Schema("紧凑静态边数据库对象缺失".into()));
    }
    if TABLES[..6].iter().any(|name| !tables.contains(*name)) {
        return Err(BackupValidationError::Schema("缺少必需基础表".into()));
    }
    let mut ordinary = Vec::new();
    for table in &tables {
        let columns = expected_columns(table);
        let mut statement = connection.prepare(&format!("PRAGMA table_xinfo('{table}')"))?;
        let actual = statement
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, Option<String>>(4)?,
                    row.get::<_, i64>(5)?,
                    row.get::<_, i64>(6)?,
                ))
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        if actual.len() != columns.len()
            || actual.iter().zip(&columns).any(|(actual, expected)| {
                actual.0 != expected.name
                    || actual.1.to_ascii_uppercase() != expected.kind
                    || actual.2 != expected.not_null
                    || actual.3.is_some()
                    || actual.4 != expected.primary_key
                    || actual.5 != 0
            })
        {
            return Err(BackupValidationError::Schema(format!("{table}列定义")));
        }
        let mut foreign_keys =
            connection.prepare(&format!("PRAGMA foreign_key_list('{table}')"))?;
        let foreign_keys = foreign_keys
            .query_map([], |row| {
                Ok((
                    row.get::<_, i64>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                    row.get::<_, String>(6)?,
                    row.get::<_, String>(7)?,
                ))
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let expected_foreign = if table == "mistakes" {
            vec![(
                0,
                "questions".into(),
                "question_id".into(),
                "id".into(),
                "NO ACTION".into(),
                "NO ACTION".into(),
                "NONE".into(),
            )]
        } else {
            Vec::new()
        };
        if foreign_keys != expected_foreign {
            return Err(BackupValidationError::Schema(format!("{table}外键定义")));
        }
        let expected_unique = match table.as_str() {
            "questions" => Some(("source_key", "u")),
            "mistakes" => Some(("question_id", "u")),
            "settings" => Some(("key", "pk")),
            "datasets" | "taxonomy_terms" | "curriculum_nodes" | "curriculum_bindings" | "retrieval_profiles" | "solution_drafts" | "recommendation_feedback" | "recommendation_edges" => Some(("id", "pk")),
            _ => None,
        };
        let mut found_unique = false;
        let mut indexes = connection.prepare(&format!("PRAGMA index_list('{table}')"))?;
        for entry in indexes.query_map([], |row| {
            Ok((
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, i64>(4)?,
            ))
        })? {
            let (name, unique, origin, partial) = entry?;
            let escaped = name.replace('\'', "''");
            let mut info = connection.prepare(&format!("PRAGMA index_xinfo('{escaped}')"))?;
            let mut keys = Vec::new();
            for key in info.query_map([], |row| {
                Ok((
                    row.get::<_, i64>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, i64>(5)?,
                ))
            })? {
                let (identity, column, collation, is_key) = key?;
                if is_key == 0 {
                    continue;
                }
                let column = column
                    .ok_or_else(|| BackupValidationError::Schema(format!("{name}表达式索引")))?;
                if identity < 0
                    || !columns.iter().any(|expected| expected.name == column)
                    || !["BINARY", "NOCASE", "RTRIM"]
                        .contains(&collation.to_ascii_uppercase().as_str())
                    || (origin != "c" && !collation.eq_ignore_ascii_case("BINARY"))
                {
                    return Err(BackupValidationError::Schema(format!("{name}索引列")));
                }
                keys.push(column);
            }
            if partial != 0 || keys.is_empty() {
                return Err(BackupValidationError::Schema(format!("{name}局部或空索引")));
            }
            if origin == "c" && unique == 0 {
                ordinary.push(name);
            } else if let Some((column, required_origin)) = expected_unique {
                if unique != 1 || origin != required_origin || keys != [column] || found_unique {
                    return Err(BackupValidationError::Schema(format!("{name}唯一约束")));
                }
                found_unique = true;
            } else {
                return Err(BackupValidationError::Schema(format!("{name}意外索引")));
            }
        }
        if expected_unique.is_some() && !found_unique {
            return Err(BackupValidationError::Schema(format!(
                "{table}缺少唯一约束"
            )));
        }
    }
    ordinary.sort();
    Ok((!tables.contains("datasets"), ordinary))
}

fn payload(row: &Row<'_>, index: usize, limits: &BackupValidationLimits) -> Result<Value> {
    match row.get_ref(index)? {
        ValueRef::Text(bytes) => Ok(strict_json::parse(bytes, limits.maximum_payload_bytes)?),
        _ => Err(BackupValidationError::Record("payload不是TEXT".into())),
    }
}

fn object(value: &Value) -> Result<&serde_json::Map<String, Value>> {
    value
        .as_object()
        .ok_or_else(|| BackupValidationError::Record("基础记录必须为对象".into()))
}

fn optional_array<'a>(value: &'a Value, name: &str) -> Result<&'a [Value]> {
    match value.get(name) {
        None => Ok(&[]),
        Some(Value::Array(items)) => Ok(items),
        _ => Err(BackupValidationError::Record(format!("{name}不是数组"))),
    }
}

fn positive_id(value: &Value, field: &str) -> Result<i64> {
    value
        .as_i64()
        .filter(|identity| *identity > 0)
        .ok_or_else(|| BackupValidationError::Record(format!("{field}不是正整数ID")))
}

fn optional_column_id(value: &Value, name: &str, expected: Option<i64>) -> Result<()> {
    if let Some(value) = value.get(name) {
        if Some(positive_id(value, name)?) != expected {
            return Err(BackupValidationError::Record(format!(
                "{name}与数据库列不一致"
            )));
        }
    }
    Ok(())
}

fn question(value: &Value) -> Result<()> {
    object(value)?;
    for field in [
        "source_key",
        "stem_html",
        "answer_html",
        "latex",
        "notes",
    ] {
        if value.get(field).is_some_and(|value| !value.is_string()) {
            return Err(BackupValidationError::Record(format!("{field}不是文本")));
        }
    }
    for field in ["knowledge", "methods"] {
        if optional_array(value, field)?
            .iter()
            .any(|item| !item.is_string())
        {
            return Err(BackupValidationError::Record(format!(
                "{field}不是文本数组"
            )));
        }
    }
    for field in ["pages", "course_layout"] {
        if let Some(items) = value.get(field).filter(|value| !value.is_null()) {
            for page in items
                .as_array()
                .ok_or_else(|| BackupValidationError::Record(format!("{field}不是数组")))?
            {
                object(page)?;
                if page.get("html").is_some_and(|html| !html.is_string()) {
                    return Err(BackupValidationError::Record("正文页html不是文本".into()));
                }
            }
        }
    }
    Ok(())
}

fn warning(warnings: &mut Vec<BackupWarning>, code: &'static str, identity: i64) {
    if let Some(item) = warnings.iter_mut().find(|item| item.code == code) {
        item.count += 1;
        if item.sample_record_ids.len() < 16 {
            item.sample_record_ids.push(identity);
        }
    } else {
        warnings.push(BackupWarning {
            code,
            count: 1,
            sample_record_ids: vec![identity],
        });
    }
}

fn collect_references(value: &Value) -> Result<Vec<i64>> {
    let mut references = Vec::new();
    for value in optional_array(value, "question_ids")? {
        references.push(positive_id(value, "question_ids")?);
    }
    for item in optional_array(value, "items")? {
        object(item)?;
        references.push(positive_id(
            item.get("question_id").unwrap_or(&Value::Null),
            "question_id",
        )?);
    }
    Ok(references)
}

fn orphan_original(path: &Path, digest: &str, maximum: u64) -> Result<OriginalMetadata> {
    let (_guard, file) = file(path)?;
    let mut decoder = MultiGzDecoder::new(file).take(maximum + 1);
    let mut hasher = Sha256::new();
    let mut size = 0u64;
    let mut prefix = Vec::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let count = decoder.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        size += count as u64;
        if size > maximum {
            return Err(BackupValidationError::Limit("decoded original bytes"));
        }
        prefix.extend_from_slice(&buffer[..count.min(5usize.saturating_sub(prefix.len()))]);
        hasher.update(&buffer[..count]);
    }
    if prefix != b"%PDF-" || hex::encode(hasher.finalize()) != digest {
        return Err(BackupValidationError::Record(
            "未关联原稿的PDF头或SHA256不符".into(),
        ));
    }
    Ok(OriginalMetadata {
        sha256: digest.into(),
        size,
        stored_file: format!("originals/{digest}.pdf.gz"),
    })
}

pub fn validate_staged_v1(
    stage: &Path,
    limits: &BackupValidationLimits,
) -> Result<BackupValidationSummary> {
    if !stage.is_absolute()
        || stage
            .components()
            .any(|part| matches!(part, Component::ParentDir))
    {
        return Err(BackupValidationError::InvalidStage);
    }
    if limits.maximum_manifest_bytes == 0
        || limits.maximum_manifest_bytes as u64 == u64::MAX
        || limits.maximum_payload_bytes == 0
        || limits.maximum_database_bytes == 0
        || limits.maximum_file_bytes == 0
        || limits.maximum_file_bytes == u64::MAX
        || limits.maximum_original_bytes == 0
        || limits.maximum_original_bytes == u64::MAX
        || limits.maximum_original_total_bytes == 0
        || limits.maximum_staged_bytes == 0
        || limits.maximum_files == 0
        || limits.maximum_records == 0
    {
        return Err(BackupValidationError::InvalidLimits);
    }
    regular_directory(stage)?;
    let (manifest_guard, _) = file(&stage.join("manifest.json"))?;
    let manifest = strict_json::parse(
        &bounded_read(manifest_guard.path(), limits.maximum_manifest_bytes as u64)?,
        limits.maximum_manifest_bytes,
    )?;
    if manifest.get("format").and_then(Value::as_str) != Some("math-bank-backup")
        || manifest.get("version").and_then(Value::as_u64) != Some(1)
    {
        return Err(BackupValidationError::InvalidManifest);
    }
    let asset_pattern = Regex::new(r"^([0-9a-f]{64})\.(png|jpg|gif|webp|svg)$").unwrap();
    let original_pattern = Regex::new(r"^([0-9a-f]{64})\.pdf\.gz$").unwrap();
    let mut assets = Vec::new();
    let mut originals = BTreeMap::new();
    let mut staged_bytes = 0u64;
    let mut files = 0u64;
    for entry in std::fs::read_dir(stage)? {
        let entry = entry?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| BackupValidationError::UnsafePath(entry.path()))?;
        if name == "assets" || name == "originals" {
            regular_directory(&entry.path())?;
            for child in std::fs::read_dir(entry.path())? {
                let child = child?;
                let filename = child
                    .file_name()
                    .into_string()
                    .map_err(|_| BackupValidationError::UnsafePath(child.path()))?;
                let captures = if name == "assets" {
                    asset_pattern.captures(&filename)
                } else {
                    original_pattern.captures(&filename)
                }
                .ok_or_else(|| BackupValidationError::UnsafePath(child.path()))?;
                let (_guard, mut input) = file(&child.path())?;
                let bytes = input.metadata()?.len();
                files += 1;
                staged_bytes = staged_bytes
                    .checked_add(bytes)
                    .ok_or(BackupValidationError::Limit("staged bytes"))?;
                if bytes > limits.maximum_file_bytes
                    || staged_bytes > limits.maximum_staged_bytes
                    || files > limits.maximum_files
                {
                    return Err(BackupValidationError::Limit("staged files"));
                }
                if name == "assets" {
                    let mut hasher = Sha256::new();
                    let mut actual = 0u64;
                    let mut buffer = [0u8; 64 * 1024];
                    loop {
                        let count = input.read(&mut buffer)?;
                        if count == 0 {
                            break;
                        }
                        actual += count as u64;
                        if actual > limits.maximum_file_bytes {
                            return Err(BackupValidationError::Limit("asset bytes"));
                        }
                        hasher.update(&buffer[..count]);
                    }
                    if actual != bytes || hex::encode(hasher.finalize()) != captures[1] {
                        return Err(BackupValidationError::AssetHash(child.path()));
                    }
                    assets.push(AssetToValidate {
                        relative_path: format!("assets/{filename}"),
                        sha256: captures[1].into(),
                        bytes,
                    });
                } else {
                    originals.insert(captures[1].to_owned(), child.path());
                }
            }
        } else if name == "manifest.json" || name == "bank.sqlite3" {
            let (_guard, file) = file(&entry.path())?;
            let bytes = file.metadata()?.len();
            staged_bytes = staged_bytes
                .checked_add(bytes)
                .ok_or(BackupValidationError::Limit("staged bytes"))?;
            files += 1;
            if bytes > limits.maximum_file_bytes
                || staged_bytes > limits.maximum_staged_bytes
                || files > limits.maximum_files
                || (name == "bank.sqlite3" && bytes > limits.maximum_database_bytes)
            {
                return Err(BackupValidationError::Limit("staged files"));
            }
        } else {
            return Err(BackupValidationError::UnsafePath(entry.path()));
        }
    }
    let (_database_guard, _) = file(&stage.join("bank.sqlite3"))?;
    let connection = Connection::open_with_flags(
        immutable_uri(&stage.join("bank.sqlite3"))?,
        OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_URI
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    connection.pragma_update(None, "trusted_schema", false)?;
    connection.pragma_update(None, "query_only", true)?;
    let edge_schema = crate::retrieval::edges::schema_version(&connection)
        .map_err(|e| BackupValidationError::Schema(e.to_string()))?;
    if manifest.get("edges_version").is_some_and(|version| {
        !matches!(version.as_u64(), Some(1 | 2 | 3)) || version.as_u64() != Some(u64::from(edge_schema))
    }) || edge_schema >= 2 && manifest.get("edges_version").is_none() {
        return Err(BackupValidationError::Schema("静态边业务表缺失或版本无效".into()));
    }
    let (legacy_without_datasets, ordinary_indexes) = validate_schema(&connection, edge_schema)?;
    let has_taxonomy = crate::taxonomy::exists(&connection)?;
    let has_curriculum = crate::curriculum::exists(&connection,"curriculum_nodes").map_err(|e|BackupValidationError::Record(e.to_string()))?;

    if manifest.get("curriculum_version").is_some_and(|v|v.as_u64()!=Some(1)||!has_curriculum){return Err(BackupValidationError::Schema("教材业务表版本不符或缺失".into()));}
    if manifest.get("taxonomy_version").is_some_and(|version| version.as_u64() != Some(2) || !has_taxonomy) {
        return Err(BackupValidationError::Schema("词表版本或权威表缺失".into()));
    }
    let mut quick = connection.prepare("PRAGMA quick_check")?;
    let checked = quick
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    if checked != ["ok"] {
        return Err(BackupValidationError::IntegrityCheck);
    }
    let has_retrieval = crate::curriculum::exists(&connection,"retrieval_profiles").map_err(|e|BackupValidationError::Record(e.to_string()))?;
    if manifest.get("retrieval_version").is_some_and(|v|v.as_u64()!=Some(1)||!has_retrieval){return Err(BackupValidationError::Schema("检索描述业务表缺失或版本无效".into()));}
    let mut counts = BTreeMap::new();
    let mut total_records = 0u64;
    let dictionaries = ["recommendation_edge_bindings", "recommendation_edge_provenances"];
    for table in TABLES.into_iter().chain(dictionaries.into_iter().filter(|_| edge_schema >= 2)) {
        let count = if (table == "datasets" && legacy_without_datasets) || (table == "taxonomy_terms" && !has_taxonomy) || (table.starts_with("curriculum_") && !has_curriculum) || (crate::retrieval::TABLES.contains(&table) && !has_retrieval) || (table=="recommendation_edges" && !crate::curriculum::exists(&connection,table).map_err(|e|BackupValidationError::Record(e.to_string()))?) {
            0
        } else {
            connection.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                row.get::<_, u64>(0)
            })?
        };
        total_records = total_records
            .checked_add(count)
            .ok_or(BackupValidationError::Limit("records"))?;
        if total_records > limits.maximum_records {
            return Err(BackupValidationError::Limit("records"));
        }
        counts.insert(table.to_owned(), count);
    }
    crate::retrieval::validate_persisted(&connection, limits.maximum_payload_bytes)
        .map_err(|e| BackupValidationError::Record(e.to_string()))?;
    crate::curriculum::validate_persisted(&connection).map_err(|e|BackupValidationError::Record(e.to_string()))?;
    let mut warnings = Vec::new();
    if has_taxonomy {
        let mut query = connection.prepare("SELECT id,payload FROM taxonomy_terms")?;
        let mut rows = query.query([])?;
        let mut terms = Vec::new();
        while let Some(row) = rows.next()? {
            let term: crate::taxonomy::TaxonomyTerm = serde_json::from_value(payload(row, 1, limits)?)
                .map_err(|e| BackupValidationError::Record(e.to_string()))?;
            if term.id != row.get::<_, String>(0)? {
                return Err(BackupValidationError::Record("词表 ID 与内容不符".into()));
            }
            terms.push(term);
        }
        crate::taxonomy::validate(&terms).map_err(|e| BackupValidationError::Record(e.to_string()))?;
    }
    let mut question_ids = BTreeSet::new();
    let mut query = connection.prepare("SELECT id,source_key,payload FROM questions")?;
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        let identity: i64 = row.get(0)?;
        if identity <= 0 {
            return Err(BackupValidationError::Record("题目ID不是正整数".into()));
        }
        let source: Option<String> = row.get(1)?;
        if source.as_deref().is_none_or(str::is_empty) {
            return Err(BackupValidationError::Record("题目来源列无效".into()));
        }
        let mut value = payload(row, 2, limits)?;
        crate::hydrate_stem_html(&mut value);
        question(&value)?;
        if value
            .get("source_key")
            .and_then(Value::as_str)
            .is_some_and(|key| Some(key) != source.as_deref())
        {
            return Err(BackupValidationError::Record(
                "题目来源列与payload不一致".into(),
            ));
        }
        question_ids.insert(identity);
    }
    let mut basket_ids = BTreeSet::new();
    for table in ["baskets", "snapshots", "mistakes", "jobs", "settings"] {
        let selector = match table {
            "snapshots" => "id,basket_id,payload",
            "mistakes" => "id,question_id,payload",
            "settings" => "key,payload",
            _ => "id,payload",
        };
        let mut query = connection.prepare(&format!("SELECT {selector} FROM {table}"))?;
        let mut rows = query.query([])?;
        while let Some(row) = rows.next()? {
            let identity = if table == "settings" {
                let key: String = row.get(0)?;
                if key.is_empty() {
                    return Err(BackupValidationError::Record("设置key为空".into()));
                }
                0
            } else {
                let identity: i64 = row.get(0)?;
                if identity <= 0 {
                    return Err(BackupValidationError::Record(format!("{table} ID无效")));
                }
                identity
            };
            let payload_index = if matches!(table, "snapshots" | "mistakes") {
                2
            } else {
                1
            };
            let mut value = payload(row, payload_index, limits)?;
            if table == "snapshots" { crate::stem::hydrate_snapshot(&mut value); }
            if table == "settings" {
                if row.get::<_, String>(0)? == crate::workspace::QUESTION_SEQUENCE
                    && value.as_i64().is_none_or(|n| n < 0)
                {
                    return Err(BackupValidationError::Record("题号分配记录无效".into()));
                }
                continue;
            }
            object(&value)?;
            match table {
                "baskets" => {
                    basket_ids.insert(identity);
                    if collect_references(&value)?
                        .iter()
                        .any(|qid| !question_ids.contains(qid))
                    {
                        warning(
                            &mut warnings,
                            "basket_references_deleted_questions",
                            identity,
                        );
                    }
                }
                "snapshots" => {
                    let basket: Option<i64> = row.get(1)?;
                    optional_column_id(&value, "basket_id", basket)?;
                    if basket.is_some_and(|basket| !basket_ids.contains(&basket)) {
                        warning(
                            &mut warnings,
                            "snapshot_references_deleted_basket",
                            identity,
                        );
                    }
                    for frozen in optional_array(&value, "questions")? {
                        question(frozen)?;
                    }
                    if optional_array(&value, "questions")?
                        .iter()
                        .filter_map(|frozen| frozen.get("id").and_then(Value::as_i64))
                        .any(|qid| !question_ids.contains(&qid))
                    {
                        warning(
                            &mut warnings,
                            "snapshot_freezes_deleted_questions",
                            identity,
                        );
                    }
                }
                "mistakes" => {
                    let question: Option<i64> = row.get(1)?;
                    optional_column_id(&value, "question_id", question)?;
                    if question.is_none_or(|qid| !question_ids.contains(&qid)) {
                        return Err(BackupValidationError::Record("错题引用不存在的题目".into()));
                    }
                    for review in optional_array(&value, "review_records")? {
                        object(review)?;
                    }
                }
                _ => (),
            }
        }
    }
    let mut pending: BTreeMap<String, OriginalToValidate> = BTreeMap::new();
    let mut decoded_original_bytes = 0u64;
    if !legacy_without_datasets {
        let mut query = connection.prepare("SELECT id,payload FROM datasets")?;
        let mut rows = query.query([])?;
        while let Some(row) = rows.next()? {
            let course: String = row.get(0)?;
            if course.is_empty() {
                return Err(BackupValidationError::Record("课程ID为空".into()));
            }
            let value = payload(row, 1, limits)?;
            object(&value)?;
            if value
                .get("id")
                .is_some_and(|id| id.as_str() != Some(&course))
            {
                return Err(BackupValidationError::Record(
                    "课程ID列与payload不一致".into(),
                ));
            }
            let mut lessons = HashSet::new();
            for chapter in optional_array(&value, "chapters")? {
                object(chapter)?;
                for lesson in optional_array(chapter, "lessons")? {
                    let id = lesson
                        .get("id")
                        .and_then(Value::as_str)
                        .filter(|id| !id.is_empty())
                        .ok_or_else(|| BackupValidationError::Record("课时ID无效".into()))?;
                    if !lessons.insert(id.to_owned()) {
                        return Err(BackupValidationError::Record("课时ID重复".into()));
                    }
                }
            }
            let mut original_ids = HashSet::new();
            for original in optional_array(&value, "originals")? {
                let id = original
                    .get("id")
                    .and_then(Value::as_str)
                    .filter(|id| !id.is_empty())
                    .ok_or_else(|| BackupValidationError::Record("原稿ID无效".into()))?;
                if !original_ids.insert(id) {
                    return Err(BackupValidationError::Record("原稿ID重复".into()));
                }
                let metadata = OriginalMetadata {
                    sha256: original
                        .get("sha256")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .into(),
                    size: original.get("size").and_then(Value::as_u64).unwrap_or(0),
                    stored_file: original
                        .get("stored_file")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .into(),
                };
                let mut lesson_ids = Vec::new();
                for lesson in optional_array(original, "lesson_ids")? {
                    let lesson = lesson
                        .as_str()
                        .filter(|lesson| lessons.contains(*lesson))
                        .ok_or_else(|| {
                            BackupValidationError::Record("原稿关联课时不存在".into())
                        })?;
                    if lesson_ids.iter().any(|present| present == lesson) {
                        return Err(BackupValidationError::Record("原稿关联课时重复".into()));
                    }
                    lesson_ids.push(lesson.to_owned());
                }
                if lesson_ids.is_empty() {
                    return Err(BackupValidationError::Record("原稿没有关联课时".into()));
                }
                if let Some(existing) = pending.get_mut(&metadata.sha256) {
                    if existing.metadata != metadata {
                        return Err(BackupValidationError::Record(
                            "同SHA原稿完整性记录不一致".into(),
                        ));
                    }
                    existing.references.push(OriginalReference {
                        course_id: course.clone(),
                        original_id: id.into(),
                        lesson_ids,
                    });
                } else {
                    decoded_original_bytes = decoded_original_bytes
                        .checked_add(metadata.size)
                        .filter(|total| *total <= limits.maximum_original_total_bytes)
                        .ok_or(BackupValidationError::Limit("total decoded original bytes"))?;
                    originals::verify_original(stage, &metadata, limits.maximum_original_bytes)?;
                    pending.insert(
                        metadata.sha256.clone(),
                        OriginalToValidate {
                            metadata,
                            references: vec![OriginalReference {
                                course_id: course.clone(),
                                original_id: id.into(),
                                lesson_ids,
                            }],
                        },
                    );
                }
            }
        }
    }
    for (digest, path) in originals {
        if !pending.contains_key(&digest) {
            let remaining = limits.maximum_original_total_bytes - decoded_original_bytes;
            let metadata =
                orphan_original(&path, &digest, limits.maximum_original_bytes.min(remaining))?;
            decoded_original_bytes += metadata.size;
            pending.insert(
                digest,
                OriginalToValidate {
                    metadata,
                    references: Vec::new(),
                },
            );
            warning(&mut warnings, "unlinked_original_preserved", 0);
        }
    }
    assets.sort_by(|left, right| left.relative_path.cmp(&right.relative_path));
    Ok(BackupValidationSummary {
        manifest,
        table_counts: counts,
        legacy_without_datasets,
        ordinary_indexes,
        staged_bytes,
        decoded_original_bytes,
        assets_requiring_format_validation: assets,
        originals_requiring_pdf_validation: pending.into_values().collect(),
        warnings,
        limits: *limits,
        limits_are_new_resource_boundaries: true,
        requires_question_content_semantic_validation: true,
        restore_ready: false,
    })
}
