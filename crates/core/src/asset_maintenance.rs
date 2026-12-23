//! Workspace space diagnostics, safe two-stage offline asset GC, recovery snapshot rotation,
//! and atomic referenced-asset optimization/migration.

mod options;
pub use options::{option_policy,OptionPolicy,OptionSlot, compute_option_slot};

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use regex::Regex;
use rusqlite::{Connection, TransactionBehavior, types::ValueRef};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::retrieval::{self, edges};
use crate::workspace::{CoreError, Workspace, bump_catalog_revision, bump_workspace_revision};

const QUARANTINE_DIR_NAME: &str = ".asset-quarantine";

#[derive(Clone, Debug)]
pub struct MigratedAssetOutput {
    pub bytes: Vec<u8>,
    pub extension: &'static str,
    pub route: String,
    pub locked_peaks: Vec<u8>,
    pub white_cutoff: Option<u8>,
}

pub trait AssetMigrationNormalizer {
    fn normalize(&self, bytes: &[u8], extension: &str) -> Result<MigratedAssetOutput, CoreError>;
}

fn invalid(message: impl Into<String>) -> CoreError {
    CoreError::InvalidInput(message.into())
}

fn asset_file_pattern() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[0-9a-f]{64}\.(png|jpg|gif|webp|svg)$").unwrap())
}

fn asset_path_pattern() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)assets(?:\\/|/|%2f)([0-9a-f]{64}\.(?:png|jpg|gif|webp|svg))").unwrap()
    })
}

fn bare_hex64_pattern() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)(?:^|[^0-9a-f])([0-9a-f]{64})(?:$|[^0-9a-f])").unwrap())
}

fn is_reparse_or_symlink(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}

fn sha256_file(path: &Path) -> Result<(String, u64), CoreError> {
    let bytes = fs::read(path)?;
    let len = bytes.len() as u64;
    Ok((hex::encode(Sha256::digest(&bytes)), len))
}

#[derive(Clone, Debug)]
struct DiskAsset {
    name: String,
    stem: String,
    ext: String,
    bytes: u64,
    path: PathBuf,
}

fn list_disk_assets(assets_dir: &Path) -> Result<(Vec<DiskAsset>, Vec<String>), CoreError> {
    let mut items = Vec::new();
    let mut anomalies = Vec::new();
    if !assets_dir.exists() {
        return Ok((items, anomalies));
    }
    let pat = asset_file_pattern();
    let mut entries: Vec<PathBuf> = fs::read_dir(assets_dir)?
        .map(|e| e.map(|x| x.path()))
        .collect::<Result<Vec<_>, _>>()?;
    entries.sort();
    for path in entries {
        let meta = fs::symlink_metadata(&path)?;
        let Some(name) = path.file_name().and_then(|n| n.to_str()).map(str::to_owned) else {
            anomalies.push(format!("非法资产文件名: {}", path.display()));
            continue;
        };
        if is_reparse_or_symlink(&meta) || !meta.is_file() {
            anomalies.push(format!("资产目录存在非普通文件或重解析点: {name}"));
            continue;
        }
        if !pat.is_match(&name) {
            anomalies.push(format!("资产目录存在非受管文件名: {name}"));
            continue;
        }
        let (stem, ext) = name.rsplit_once('.').unwrap();
        items.push(DiskAsset {
            name: name.clone(),
            stem: stem.to_owned(),
            ext: ext.to_owned(),
            bytes: meta.len(),
            path,
        });
    }
    Ok((items, anomalies))
}

fn collect_refs_from_text(
    text: &str,
    known_stems: &BTreeMap<String, Vec<String>>,
    found_names: &mut BTreeSet<String>,
) {
    if text.len() < 64 {
        return;
    }
    if text.contains("assets") || text.contains("ASSETS") {
        for cap in asset_path_pattern().captures_iter(text) {
            found_names.insert(cap[1].to_ascii_lowercase());
        }
        if text.contains("&#x") || text.contains("%2F") || text.contains("%2f") || text.contains("\\/") {
            let unescaped = text
                .replace("\\/", "/")
                .replace("%2F", "/")
                .replace("%2f", "/")
                .replace("&#47;", "/")
                .replace("&#x2f;", "/")
                .replace("&#x2F;", "/");
            for cap in asset_path_pattern().captures_iter(&unescaped) {
                found_names.insert(cap[1].to_ascii_lowercase());
            }
        }
    }
    // Also protect any bare 64-hex hash appearing anywhere in DB if it matches a disk asset stem
    for cap in bare_hex64_pattern().captures_iter(text) {
        let hex64 = cap[1].to_ascii_lowercase();
        if let Some(names) = known_stems.get(&hex64) {
            for n in names {
                found_names.insert(n.clone());
            }
        }
    }
}

fn scan_all_db_references(
    conn: &Connection,
    disk_assets: &[DiskAsset],
) -> Result<(BTreeSet<String>, BTreeMap<String, usize>), CoreError> {
    let mut known_stems: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for a in disk_assets {
        known_stems.entry(a.stem.clone()).or_default().push(a.name.clone());
    }
    let mut tables = Vec::new();
    {
        let mut stmt = conn.prepare(
            "SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name",
        )?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        for r in rows {
            tables.push(r?);
        }
    }

    let mut all_refs = BTreeSet::new();
    let mut table_hits: BTreeMap<String, usize> = BTreeMap::new();

    for tbl in &tables {
        let quoted = format!("\"{}\"", tbl.replace('"', "\"\""));
        let sql = format!("SELECT * FROM {quoted}");
        let mut stmt = conn.prepare(&sql)?;
        let col_count = stmt.column_count();
        let draft_payload = (tbl == "solution_drafts").then(|| stmt.column_index("payload")).transpose()?;
        let mut tbl_set = BTreeSet::new();
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            for c in 0..col_count {
                let value = row.get_ref(c)?;
                if draft_payload == Some(c) {
                    let text = retrieval::decode_draft_payload(value, retrieval::MAX_DRAFT_BYTES)?;
                    collect_refs_from_text(&text, &known_stems, &mut tbl_set);
                    continue;
                }
                match value {
                    ValueRef::Text(bytes) => {
                        if let Ok(s) = std::str::from_utf8(bytes) {
                            collect_refs_from_text(s, &known_stems, &mut tbl_set);
                        }
                    }
                    ValueRef::Blob(bytes) => {
                        if bytes.len() == 32 {
                            let h = hex::encode(bytes);
                            if let Some(names) = known_stems.get(&h) {
                                for n in names {
                                    tbl_set.insert(n.clone());
                                }
                            }
                        } else if let Ok(s) = std::str::from_utf8(bytes) {
                            collect_refs_from_text(s, &known_stems, &mut tbl_set);
                        }
                    }
                    _ => {}
                }
            }
        }
        if !tbl_set.is_empty() {
            table_hits.insert(tbl.clone(), tbl_set.len());
            all_refs.extend(tbl_set);
        }
    }
    Ok((all_refs, table_hits))
}

fn check_maintenance_blockers(
    root: &Path,
    conn: &Connection,
    anomalies: &[String],
) -> Result<Vec<String>, CoreError> {
    let mut blockers = anomalies.to_vec();
    for dir in [".course-imports", ".backup-restores"] {
        let p = root.join(dir);
        if p.exists() {
            let has_entries = fs::read_dir(&p)?
                .filter_map(Result::ok)
                .next()
                .is_some();
            if has_entries {
                blockers.push(format!("存在未清理的暂存目录: {dir}"));
            }
        }
    }
    let mut stmt = conn.prepare(
        "SELECT key FROM workspace_meta WHERE key GLOB 'course_publication:*' OR key GLOB 'course_recovery_warning:*'",
    )?;
    let keys = stmt
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    for key in keys {
        blockers.push(format!("存在未清理的发布/恢复标记: {key}"));
    }
    Ok(blockers)
}

fn dir_size_recursive(dir: &Path) -> u64 {
    if !dir.exists() {
        return 0;
    }
    let mut total = 0u64;
    if let Ok(read) = fs::read_dir(dir) {
        for entry in read.flatten() {
            let p = entry.path();
            if let Ok(meta) = fs::symlink_metadata(&p) {
                if is_reparse_or_symlink(&meta) {
                    continue;
                }
                if meta.is_dir() {
                    total += dir_size_recursive(&p);
                } else {
                    total += meta.len();
                }
            }
        }
    }
    total
}

fn list_recovery_zips(recovery_dir: &Path) -> Result<Vec<(String, PathBuf, u64, u64)>, CoreError> {
    let mut out = Vec::new();
    if !recovery_dir.exists() {
        return Ok(out);
    }
    for entry in fs::read_dir(recovery_dir)? {
        let path = entry?.path();
        let meta = fs::symlink_metadata(&path)?;
        if is_reparse_or_symlink(&meta) || !meta.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()).map(str::to_owned) else {
            continue;
        };
        if !name.ends_with(".zip") {
            continue;
        }
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs());
        out.push((name, path, meta.len(), mtime));
    }
    // Sort newest first (mtime desc, name desc)
    out.sort_by(|a, b| b.3.cmp(&a.3).then_with(|| b.0.cmp(&a.0)));
    Ok(out)
}

fn current_revision(conn: &Connection) -> Result<i64, CoreError> {
    Ok(conn.query_row(
        "SELECT CAST(value AS INTEGER) FROM workspace_meta WHERE key='revision'",
        [],
        |r| r.get(0),
    )?)
}

fn now_tag() -> String {
    let ts = time::OffsetDateTime::now_utc();
    format!(
        "{:04}{:02}{:02}-{:02}{:02}{:02}-{}",
        ts.year(),
        u8::from(ts.month()),
        ts.day(),
        ts.hour(),
        ts.minute(),
        ts.second(),
        &uuid::Uuid::new_v4().simple().to_string()[..8]
    )
}

fn replace_asset_refs_in_string(text: &str, old_to_new: &BTreeMap<String, String>) -> (String, bool) {
    if !text.contains("assets") || old_to_new.is_empty() {
        return (text.to_owned(), false);
    }
    let mut changed = false;
    let re = asset_path_pattern();
    let replaced = re.replace_all(text, |caps: &regex::Captures<'_>| {
        let full = caps.get(0).unwrap().as_str();
        let old_name = caps[1].to_ascii_lowercase();
        if let Some(new_name) = old_to_new.get(&old_name) {
            changed = true;
            // Preserve the exact prefix separator (`assets/`, `assets\/`, etc.)
            let prefix_len = full.len() - caps[1].len();
            format!("{}{}", &full[..prefix_len], new_name)
        } else {
            full.to_owned()
        }
    });
    if changed {
        (replaced.into_owned(), true)
    } else {
        (text.to_owned(), false)
    }
}

fn rewrite_json_asset_hashes(
    val: &mut Value,
    old_to_new: &BTreeMap<String, String>,
    new_sha_by_name: &BTreeMap<String, String>,
) -> bool {
    let mut changed = false;
    match val {
        Value::Object(map) => {
            for (k, v) in map.iter_mut() {
                if k == "asset_hashes" || k == "source_asset_hashes" || k == "target_asset_hashes" {
                    if let Some(hmap) = v.as_object_mut() {
                        let old_keys: Vec<String> = hmap.keys().cloned().collect();
                        for ok in old_keys {
                            let trimmed = ok.trim_start_matches('/');
                            if let Some(old_name) = trimmed.strip_prefix("assets/") {
                                let lower = old_name.to_ascii_lowercase();
                                if let Some(new_name) = old_to_new.get(&lower) {
                                    let prefix = if ok.starts_with('/') { "/assets/" } else { "assets/" };
                                    let new_key = format!("{prefix}{new_name}");
                                    let new_sha = new_sha_by_name
                                        .get(new_name)
                                        .cloned()
                                        .unwrap_or_else(|| new_name.rsplit_once('.').unwrap().0.to_owned());
                                    hmap.remove(&ok);
                                    hmap.insert(new_key, Value::String(new_sha));
                                    changed = true;
                                }
                            }
                        }
                    }
                } else if rewrite_json_asset_hashes(v, old_to_new, new_sha_by_name) {
                    changed = true;
                }
            }
        }
        Value::Array(arr) => {
            for item in arr.iter_mut() {
                if rewrite_json_asset_hashes(item, old_to_new, new_sha_by_name) {
                    changed = true;
                }
            }
        }
        _ => {}
    }
    changed
}

fn rewrite_transcription_evidence_assets(
    question: &mut Value,
    old_to_new: &BTreeMap<String, String>,
) -> bool {
    let Some(evidence) = question
        .pointer_mut("/transcription/evidence")
        .and_then(Value::as_array_mut)
    else {
        return false;
    };
    let mut changed = false;
    for entry in evidence {
        let Some(asset) = entry.get_mut("asset") else {
            continue;
        };
        // Legacy transcription stores a managed filename without the /assets/ prefix.
        if let Some(name) = asset.as_str().and_then(|name| old_to_new.get(name)) {
            *asset = Value::String(name.clone());
            changed = true;
        }
    }
    changed
}

fn check_compaction_blockers(root: &Path, conn: &Connection) -> Result<(), CoreError> {
    let blockers = check_maintenance_blockers(root, conn, &[])?;
    if !blockers.is_empty() {
        return Err(invalid(format!("工作区存在未完成维护：{}", blockers.join("；"))));
    }
    Ok(())
}

fn compact_stems(db: &Connection, apply: bool) -> Result<(usize, u64), CoreError> {
    let mut saved = 0;
    let mut select =
        db.prepare("SELECT id,payload FROM questions WHERE id>? ORDER BY id LIMIT 64")?;
    let mut last = i64::MIN;
    let mut count = 0;
    loop {
        let batch = select
            .query_map([last], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        if batch.is_empty() {
            return Ok((count, saved));
        }
        for (id, payload) in batch {
            last = id;
            let mut record = crate::strict_json::parse(payload.as_bytes(), payload.len())?;
            if crate::compact_stem_html(&mut record) {
                count += 1;
                let compact = serde_json::to_string(&record)?;
                saved += payload.len().saturating_sub(compact.len()) as u64;
                if apply {
                    db.prepare_cached("UPDATE questions SET payload=? WHERE id=?")?
                        .execute(rusqlite::params![compact, id])?;
                }
            }
        }
    }
}

fn compact_report(config: &crate::WorkspaceConfig, conn: &Connection, read_revision: i64) -> Result<Value, CoreError> {
    check_compaction_blockers(config.root(), conn)?;
    let database = config.database_path();
    let path = database.as_path();
    let schema = edges::schema_version(conn)?;
    let before = compact_status(conn, path, schema)?;
    let (drafts, draft_bytes) = retrieval::compress_legacy_drafts(conn, false)?;
    let edge_bytes: u64 = if schema == 1 {
        // Estimate payload and index savings. Exclude the retained edge text,
        // and allow 64 bytes per edge for compact records and dictionary storage.
        conn.query_row("SELECT COALESCE(SUM(MAX(0, length(CAST(id AS BLOB))*2
            + length(CAST(payload AS BLOB)) - 64 - length(CAST(
                json_extract(payload,'$.edge.reason_zh') || json_extract(payload,'$.edge.diff_zh')
                || json_extract(payload,'$.edge.source_scope') || json_extract(payload,'$.edge.target_scope')
                || json_extract(payload,'$.edge.tier') || json_extract(payload,'$.edge.judged_at')
                AS BLOB)))),0) FROM recommendation_edges", [], |r| r.get(0))?
    } else {
        0
    };
    let (stems,stem_bytes) = compact_stems(conn,false)?;
    let free = before["freelist_count"].as_u64().unwrap_or_default();
    let page_size: u64 = conn.pragma_query_value(None, "page_size", |row| row.get(0))?;
    Ok(json!({
        "mode": "dry_run",
        "compactable_stem_html_rows": stems,
        "revision": read_revision,
        "before": before,
        "estimated_reclaimable_bytes": stem_bytes + draft_bytes + edge_bytes + free * page_size,
        "solution_drafts_text_rows": drafts,
    }))
}

#[derive(Default)]
struct AssetRebindings {
    by_question: BTreeMap<i64, String>,
    by_source: BTreeMap<String, retrieval::AssetRebinding>,
}

impl AssetRebindings {
    fn rewrite_record(&self, table: &str, key: &str, record: &mut Value) -> Result<bool, CoreError> {
        match table {
            "retrieval_profiles" => match self.by_source.get(key) {
                Some(binding) => binding.refresh_profile(record),
                None => Ok(false),
            },
            "solution_drafts" => Ok(self.by_source.get(key).is_some_and(|binding| {
                binding.refresh_digest(&mut record["content_digest"])
            })),
            "recommendation_feedback" => {
                let mut changed = false;
                for (question, digest) in [("original", "original_digest"), ("candidate", "candidate_digest")] {
                    if let Some(binding) = record[question].as_i64()
                        .and_then(|id| self.by_question.get(&id))
                        .and_then(|key| self.by_source.get(key)) {
                        changed |= binding.refresh_digest(&mut record[digest]);
                    }
                }
                Ok(changed)
            }
            "recommendation_edges" => {
                let mut changed = false;
                let edge = &mut record["edge"];
                for (key, digest, hashes) in [
                    ("source_key", "source_digest", "source_asset_hashes"),
                    ("target_key", "target_digest", "target_asset_hashes"),
                ] {
                    if let Some(binding) = edge[key].as_str().and_then(|key| self.by_source.get(key))
                        && let Some(old) = edge[digest].as_str()
                        && let Ok(map) = serde_json::from_value(edge[hashes].clone())
                        && binding.matches_endpoint(old, &map)
                    {
                        changed |= binding.refresh_digest(&mut edge[digest]);
                        let next = serde_json::to_value(&binding.new_asset_hashes)?;
                        changed |= edge[hashes] != next;
                        edge[hashes] = next;
                    }
                }
                Ok(changed)
            }
            _ => Ok(false),
        }
    }
}

fn rewrite_compact_edges(
    tx: &rusqlite::Transaction<'_>,
    old_to_new: &BTreeMap<String, String>,
    new_sha_by_name: &BTreeMap<String, String>,
    rebindings: &AssetRebindings,
) -> Result<BTreeMap<String, usize>, CoreError> {
    let mut stmt = tx.prepare("SELECT id,source_key,content_digest,asset_hashes FROM recommendation_edge_bindings")?;
    let mut rows = stmt.query([])?;
    let mut bindings = Vec::new();
    while let Some(row) = rows.next()? {
        let key: String = row.get(1)?;
        let digest: String = row.get(2)?;
        let raw: String = row.get(3)?;
        let hashes = serde_json::from_str(&raw)?;
        if let Some(binding) = rebindings.by_source.get(&key)
            && binding.matches_endpoint(&digest, &hashes)
            && (digest != binding.new_digest || hashes != binding.new_asset_hashes)
        {
            bindings.push((row.get::<_, i64>(0)?, key, binding.new_digest.clone(), binding.new_asset_hashes.clone()));
            continue;
        }
        let mut wrapper = json!({"asset_hashes": hashes});
        if rewrite_json_asset_hashes(&mut wrapper, old_to_new, new_sha_by_name) {
            bindings.push((row.get::<_, i64>(0)?, key, digest,
                serde_json::from_value(wrapper["asset_hashes"].take())?));
        }
    }
    drop(rows);
    let mut counts = BTreeMap::new();
    if !bindings.is_empty() {
        counts.insert("recommendation_edge_bindings".into(), bindings.len());
        tx.execute_batch("CREATE TEMP TABLE edge_binding_rewrite(old_id INTEGER PRIMARY KEY,new_id INTEGER NOT NULL)")?;
        for (old_id, key, digest, assets) in bindings {
            let new_id = edges::intern_binding(tx, &key, &digest, &assets)?;
            tx.execute("INSERT INTO edge_binding_rewrite VALUES (?,?)", (old_id,new_id))?;
        }
        tx.execute_batch("UPDATE recommendation_edges SET
            source_binding_id=COALESCE((SELECT new_id FROM edge_binding_rewrite WHERE old_id=source_binding_id), source_binding_id),
            target_binding_id=COALESCE((SELECT new_id FROM edge_binding_rewrite WHERE old_id=target_binding_id), target_binding_id)
            WHERE source_binding_id IN (SELECT old_id FROM edge_binding_rewrite)
               OR target_binding_id IN (SELECT old_id FROM edge_binding_rewrite);
            DROP TABLE edge_binding_rewrite;")?;
    }

    // Preserve references if an explanation or provenance itself includes an asset path.
    let mut stmt = tx.prepare("SELECT rowid,reason_zh,diff_zh FROM recommendation_edges
        WHERE instr(reason_zh,'assets') OR instr(diff_zh,'assets')")?;
    let mut rows = stmt.query([])?;
    let mut explanations = Vec::new();
    while let Some(row) = rows.next()? {
        let (reason, reason_changed) = replace_asset_refs_in_string(&row.get::<_, String>(1)?, old_to_new);
        let (diff, diff_changed) = replace_asset_refs_in_string(&row.get::<_, String>(2)?, old_to_new);
        if reason_changed || diff_changed {
            explanations.push((reason, diff, row.get::<_, i64>(0)?));
        }
    }
    drop(rows);
    if !explanations.is_empty() {
        counts.insert("recommendation_edges".into(), explanations.len());
    }
    for update in explanations {
        tx.execute("UPDATE recommendation_edges SET reason_zh=?,diff_zh=? WHERE rowid=?", update)?;
    }

    let mut stmt = tx.prepare("SELECT id,provenance FROM recommendation_edge_provenances")?;
    let mut rows = stmt.query([])?;
    let mut provenances = Vec::new();
    while let Some(row) = rows.next()? {
        let (text, changed) = replace_asset_refs_in_string(&row.get::<_, String>(1)?, old_to_new);
        if changed {
            provenances.push((row.get::<_, i64>(0)?, text));
        }
    }
    drop(rows);
    if !provenances.is_empty() {
        counts.insert("recommendation_edge_provenances".into(), provenances.len());
        tx.execute_batch("CREATE TEMP TABLE edge_provenance_rewrite(old_id INTEGER PRIMARY KEY,new_id INTEGER NOT NULL)")?;
        for (old_id, text) in provenances {
            let new_id = edges::intern_provenance(tx, &text)?;
            tx.execute("INSERT INTO edge_provenance_rewrite VALUES (?,?)", (old_id,new_id))?;
        }
        tx.execute_batch("UPDATE recommendation_edges SET provenance_id=
            (SELECT new_id FROM edge_provenance_rewrite WHERE old_id=provenance_id)
            WHERE provenance_id IN (SELECT old_id FROM edge_provenance_rewrite);
            DROP TABLE edge_provenance_rewrite;")?;
    }
    edges::prune_dictionaries(tx)?;
    Ok(counts)
}

fn compact_status(conn: &Connection, path: &Path, schema: u8) -> Result<Value, CoreError> {
    let free: u64 = conn.pragma_query_value(None, "freelist_count", |row| row.get(0))?;
    let compressed: u64 = if crate::curriculum::exists(conn, "solution_drafts")? {
        conn.query_row("SELECT COUNT(*) FROM solution_drafts WHERE typeof(payload)='blob'", [], |row| row.get(0))?
    } else {
        0
    };
    Ok(json!({
        "database_bytes": fs::metadata(path)?.len(),
        "edges_schema": match schema { 1 => "v1", 2 => "v2", 3 => "v3", _ => "absent" },
        "solution_drafts_compressed_rows": compressed,
        "freelist_count": free,
    }))
}

fn checkpoint(conn: &Connection) -> Result<(), CoreError> {
    let busy: bool = conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| row.get(0))?;
    if busy {
        return Err(invalid("存在并发数据库访问，无法截断 WAL"));
    }
    Ok(())
}

impl Workspace {
    /// Read-only comprehensive workspace space breakdown & GC readiness report.
    pub fn space_report(&self) -> Result<Value, CoreError> {
        let conn = self.connection()?;
        let root = self.config.root();
        let (disk_assets, anomalies) = list_disk_assets(&self.config.assets_path())?;
        let blockers = check_maintenance_blockers(root, &conn, &anomalies)?;
        let (refs, table_hits) = scan_all_db_references(&conn, &disk_assets)?;

        let mut ref_by_ext: BTreeMap<String, (usize, u64)> = BTreeMap::new();
        let mut unref_by_ext: BTreeMap<String, (usize, u64)> = BTreeMap::new();
        let mut referenced_bytes = 0u64;
        let mut referenced_count = 0usize;
        let mut unreferenced_bytes = 0u64;
        let mut unreferenced_files = Vec::new();

        for a in &disk_assets {
            if refs.contains(&a.name) {
                referenced_count += 1;
                referenced_bytes += a.bytes;
                let e = ref_by_ext.entry(a.ext.clone()).or_insert((0, 0));
                e.0 += 1;
                e.1 += a.bytes;
            } else {
                unreferenced_bytes += a.bytes;
                let e = unref_by_ext.entry(a.ext.clone()).or_insert((0, 0));
                e.0 += 1;
                e.1 += a.bytes;
                unreferenced_files.push(json!({"name": a.name, "bytes": a.bytes}));
            }
        }

        let recovery = list_recovery_zips(&self.config.recovery_path())?;
        let recovery_total_bytes: u64 = recovery.iter().map(|x| x.2).sum();
        let recovery_list: Vec<Value> = recovery
            .iter()
            .map(|(name, _, bytes, mtime)| json!({"name": name, "bytes": bytes, "mtime_epoch": mtime}))
            .collect();

        let originals_dir = self.config.originals_path();
        let mut originals_count = 0usize;
        let mut originals_total_bytes = 0u64;
        if originals_dir.exists() {
            for entry in fs::read_dir(&originals_dir)? {
                let meta = entry?.metadata()?;
                if meta.is_file() {
                    originals_count += 1;
                    originals_total_bytes += meta.len();
                }
            }
        }

        let db_main = fs::metadata(self.config.database_path()).map_or(0, |m| m.len());
        let db_wal = fs::metadata(root.join("bank.sqlite3-wal")).map_or(0, |m| m.len());
        let db_shm = fs::metadata(root.join("bank.sqlite3-shm")).map_or(0, |m| m.len());
        let quarantine_bytes = dir_size_recursive(&root.join(QUARANTINE_DIR_NAME));

        let total_workspace_bytes = referenced_bytes
            + unreferenced_bytes
            + recovery_total_bytes
            + originals_total_bytes
            + db_main
            + db_wal
            + db_shm
            + quarantine_bytes;

        Ok(json!({
            "revision": current_revision(&conn)?,
            "safe_for_gc": blockers.is_empty(),
            "blockers": blockers,
            "total_workspace_bytes": total_workspace_bytes,
            "assets": {
                "total_files": disk_assets.len(),
                "total_bytes": referenced_bytes + unreferenced_bytes,
                "referenced_files": referenced_count,
                "referenced_bytes": referenced_bytes,
                "referenced_by_ext": ref_by_ext.into_iter().map(|(k,(c,b))| (k, json!({"count": c, "bytes": b}))).collect::<Map<String, Value>>(),
                "unreferenced_files": unreferenced_files.len(),
                "unreferenced_bytes": unreferenced_bytes,
                "unreferenced_by_ext": unref_by_ext.into_iter().map(|(k,(c,b))| (k, json!({"count": c, "bytes": b}))).collect::<Map<String, Value>>(),
                "table_reference_hits": table_hits,
            },
            "recovery": {
                "count": recovery_list.len(),
                "total_bytes": recovery_total_bytes,
                "files": recovery_list,
            },
            "originals": {
                "count": originals_count,
                "total_bytes": originals_total_bytes,
            },
            "database": {
                "sqlite_bytes": db_main,
                "wal_bytes": db_wal,
                "shm_bytes": db_shm,
            },
            "quarantine_bytes": quarantine_bytes,
        }))
    }

    /// Two-stage safe offline asset GC:
    /// - `quarantine == false`: read-only dry-run plan.
    /// - `quarantine == true`: verifies SHA-256 and moves 0-ref candidates into
    ///   `.asset-quarantine/gc-<tag>/` with a replayable rollback manifest.
    pub fn gc_assets(&self, quarantine: bool) -> Result<Value, CoreError> {
        let _session = self.session.write().map_err(|_| CoreError::LockUnavailable)?;
        let conn = self.connection()?;
        let root = self.config.root();
        let (disk_assets, anomalies) = list_disk_assets(&self.config.assets_path())?;
        let blockers = check_maintenance_blockers(root, &conn, &anomalies)?;
        if !blockers.is_empty() {
            return Err(invalid(format!(
                "工作区存在未完成维护或异常，拒绝执行资产清理：{}",
                blockers.join("；")
            )));
        }
        let revision = current_revision(&conn)?;
        let (refs, _) = scan_all_db_references(&conn, &disk_assets)?;

        let candidates: Vec<&DiskAsset> = disk_assets
            .iter()
            .filter(|a| !refs.contains(&a.name))
            .collect();
        let reclaimable_bytes: u64 = candidates.iter().map(|a| a.bytes).sum();

        if !quarantine || candidates.is_empty() {
            return Ok(json!({
                "mode": if quarantine { "quarantine" } else { "dry_run" },
                "revision": revision,
                "referenced_count": disk_assets.len() - candidates.len(),
                "candidate_count": candidates.len(),
                "reclaimable_bytes": reclaimable_bytes,
                "quarantined_count": 0,
                "quarantined_bytes": 0,
                "quarantine_id": Value::Null,
            }));
        }

        // Verify SHA-256 of every candidate before moving a single file
        let mut verified = Vec::with_capacity(candidates.len());
        for a in &candidates {
            let meta = fs::symlink_metadata(&a.path)?;
            if is_reparse_or_symlink(&meta) || !meta.is_file() {
                return Err(invalid(format!("拒绝处理非普通文件：{}", a.name)));
            }
            let (digest, len) = sha256_file(&a.path)?;
            if digest != a.stem {
                return Err(invalid(format!("资产 SHA-256 与文件名不符，中止清理：{}", a.name)));
            }
            verified.push((a, digest, len));
        }

        let run_id = format!("gc-{}", now_tag());
        let qdir = root.join(QUARANTINE_DIR_NAME).join(&run_id);
        fs::create_dir_all(&qdir)?;
        let manifest = json!({
            "version": 1,
            "kind": "gc_assets",
            "run_id": run_id,
            "revision": revision,
            "files": verified.iter().map(|(a, d, l)| json!({"name": a.name, "sha256": d, "bytes": l})).collect::<Vec<_>>(),
        });
        fs::write(qdir.join("manifest.json"), serde_json::to_vec_pretty(&manifest)?)?;

        let mut moved_bytes = 0u64;
        for (a, _, len) in &verified {
            fs::rename(&a.path, qdir.join(&a.name))?;
            moved_bytes += *len;
        }

        Ok(json!({
            "mode": "quarantine",
            "revision": revision,
            "referenced_count": disk_assets.len() - verified.len(),
            "candidate_count": verified.len(),
            "quarantined_count": verified.len(),
            "quarantined_bytes": moved_bytes,
            "quarantine_id": run_id,
            "quarantine_dir": qdir.to_string_lossy(),
        }))
    }

    /// Restore all files from a specific quarantine run back into `assets/` with SHA-256 verification.
    pub fn gc_restore_quarantine(&self, run_id: &str) -> Result<Value, CoreError> {
        let _session = self.session.write().map_err(|_| CoreError::LockUnavailable)?;
        if run_id.is_empty()
            || !run_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        {
            return Err(invalid("隔离批次 ID 非法"));
        }
        let qdir = self.config.root().join(QUARANTINE_DIR_NAME).join(run_id);
        let manifest_path = qdir.join("manifest.json");
        if !manifest_path.is_file() {
            return Err(invalid(format!("找不到隔离批次清单：{run_id}")));
        }
        let manifest: Value = serde_json::from_slice(&fs::read(&manifest_path)?)?;
        let files = manifest["files"]
            .as_array()
            .ok_or_else(|| invalid("隔离清单缺少 files 字段"))?;
        let pat = asset_file_pattern();
        let mut restored = 0usize;
        let mut restored_bytes = 0u64;
        for entry in files {
            let name = entry["name"]
                .as_str()
                .filter(|n| pat.is_match(n))
                .ok_or_else(|| invalid("隔离清单含非法文件名"))?;
            let expected_sha = entry["sha256"]
                .as_str()
                .ok_or_else(|| invalid("隔离清单缺少 sha256"))?;
            let src = qdir.join(name);
            let dst = self.config.assets_path().join(name);
            if src.exists() {
                let (actual_sha, len) = sha256_file(&src)?;
                if actual_sha != expected_sha {
                    return Err(invalid(format!("隔离文件哈希校验失败：{name}")));
                }
                if !dst.exists() {
                    fs::rename(&src, &dst)?;
                } else {
                    fs::remove_file(&src)?;
                }
                restored += 1;
                restored_bytes += len;
            }
        }
        let _ = fs::remove_file(&manifest_path);
        let _ = fs::remove_dir(&qdir);
        Ok(json!({
            "run_id": run_id,
            "restored_files": restored,
            "restored_bytes": restored_bytes,
        }))
    }

    /// Permanently delete all quarantined files after user verification.
    pub fn gc_purge_quarantine(&self) -> Result<Value, CoreError> {
        let _session = self.session.write().map_err(|_| CoreError::LockUnavailable)?;
        let qroot = self.config.root().join(QUARANTINE_DIR_NAME);
        if !qroot.exists() {
            return Ok(json!({"purged_bytes": 0, "purged": false}));
        }
        let meta = fs::symlink_metadata(&qroot)?;
        if is_reparse_or_symlink(&meta) || !meta.is_dir() {
            return Err(invalid("隔离目录异常，拒绝删除"));
        }
        let bytes = dir_size_recursive(&qroot);
        fs::remove_dir_all(&qroot)?;
        Ok(json!({"purged_bytes": bytes, "purged": true}))
    }

    /// Rotate historical `recovery/*.zip` snapshots, keeping the newest `keep` files.
    pub fn prune_recovery(&self, keep: usize, dry_run: bool) -> Result<Value, CoreError> {
        let _session = self.session.write().map_err(|_| CoreError::LockUnavailable)?;
        let zips = list_recovery_zips(&self.config.recovery_path())?;
        let to_remove = if zips.len() > keep { &zips[keep..] } else { &[] };
        let reclaimable_bytes: u64 = to_remove.iter().map(|x| x.2).sum();
        let names: Vec<Value> = to_remove
            .iter()
            .map(|(n, _, b, m)| json!({"name": n, "bytes": b, "mtime_epoch": m}))
            .collect();
        if !dry_run {
            for (_, path, _, _) in to_remove {
                fs::remove_file(path)?;
            }
        }
        Ok(json!({
            "mode": if dry_run { "dry_run" } else { "pruned" },
            "keep": keep,
            "total_before": zips.len(),
            "removed_count": names.len(),
            "reclaimed_bytes": reclaimable_bytes,
            "removed_files": names,
        }))
    }

    /// Read an offline, checkpointed workspace without opening it for writes.
    pub fn compact_database_report(config: &crate::WorkspaceConfig) -> Result<Value, CoreError> {
        let offline = || -> Result<(), CoreError> {
            for suffix in ["-wal", "-shm", "-journal"] {
                if config.root().join(format!("bank.sqlite3{suffix}")).try_exists()? {
                    return Err(invalid("数据库存在 SQLite 日志，请关闭工作区后重试"));
                }
            }
            Ok(())
        };
        offline()?;
        let path = config.database_path();
        let _guard = crate::archive::AbsoluteFile::open(&path).map_err(|e| invalid(e.to_string()))?;
        offline()?;
        let uri = crate::backup_validation::immutable_uri(&path).map_err(|e| invalid(e.to_string()))?;
        let conn = Connection::open_with_flags(uri,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_URI
                | rusqlite::OpenFlags::SQLITE_OPEN_NOFOLLOW)?;
        conn.pragma_update(None, "trusted_schema", false)?;
        compact_report(config, &conn, current_revision(&conn)?)
    }

    /// Normalize persisted retrieval storage and reclaim free SQLite pages.
    pub fn compact_database(&self, dry_run: bool) -> Result<Value, CoreError> {
        let _session = self.session.write().map_err(|_| CoreError::LockUnavailable)?;
        let mut conn = self.connection()?;
        let path = self.config.database_path();
        let read_revision = current_revision(&conn)?;
        if dry_run {
            return compact_report(&self.config, &conn, read_revision);
        }
        check_compaction_blockers(self.config.root(), &conn)?;

        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let schema = edges::schema_version(&tx)?;
        let before = compact_status(&tx, &path, schema)?;
        let migrated_edges = edges::migrate(&tx)?;
        let (compressed, _) = retrieval::compress_legacy_drafts(&tx, true)?;
        let (removed_bindings, removed_provenances) = edges::prune_dictionaries(&tx)?;
        let (stems,_) = compact_stems(&tx,true)?;
        if migrated_edges.is_some() || stems + compressed + removed_bindings + removed_provenances > 0 {
            bump_workspace_revision(&tx)?;
        }
        tx.commit()?;

        checkpoint(&conn)?;
        conn.execute_batch("VACUUM")?;
        checkpoint(&conn)?;
        let mut stmt = conn.prepare("PRAGMA integrity_check")?;
        let results = stmt.query_map([], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        if results != ["ok"] {
            return Err(invalid(format!("数据库完整性校验失败：{}", results.join("；"))));
        }
        let after = compact_status(&conn, &path, 3)?;
        let bytes = |status: &Value| status["database_bytes"].as_u64().unwrap_or_default();
        Ok(json!({
            "mode": "applied",
            "revision": current_revision(&conn)?,
            "before": before,
            "after": after,
            "saved_bytes": bytes(&before).saturating_sub(bytes(&after)),
            "migrated_edge_rows": migrated_edges.unwrap_or_default(),
            "compacted_stem_html_rows": stems,
            "compressed_draft_rows": compressed,
            "removed_orphan_bindings": removed_bindings,
            "removed_orphan_provenances": removed_provenances,
            "integrity_check": "ok",
        }))
    }

    /// Normalize all currently referenced assets in `assets/` via the supplied unified normalizer.
    /// Writes new content-addressed files atomically, rewrites all SQLite references in one
    /// IMMEDIATE transaction, rebuilds projections, and quarantines replaced old files safely.
    pub fn optimize_assets(
        &self,
        normalizer: &dyn AssetMigrationNormalizer,
        dry_run: bool,
    ) -> Result<Value, CoreError> {
        let _session = self.session.write().map_err(|_| CoreError::LockUnavailable)?;
        let mut conn = self.connection()?;
        let root = self.config.root().to_path_buf();
        let assets_dir = self.config.assets_path();

        let (disk_assets, anomalies) = list_disk_assets(&assets_dir)?;
        let blockers = check_maintenance_blockers(&root, &conn, &anomalies)?;
        if !blockers.is_empty() {
            return Err(invalid(format!(
                "工作区存在未完成维护或异常，拒绝执行资产优化：{}",
                blockers.join("；")
            )));
        }
        let revision = current_revision(&conn)?;
        let (refs, _) = scan_all_db_references(&conn, &disk_assets)?;

        let active_assets: Vec<&DiskAsset> = disk_assets
            .iter()
            .filter(|a| refs.contains(&a.name))
            .collect();

        let mut before_total = 0u64;
        let mut after_total = 0u64;
        let mut by_route: BTreeMap<String, (usize, u64, u64)> = BTreeMap::new();
        let mut old_to_new: BTreeMap<String, String> = BTreeMap::new();
        let mut new_sha_by_name: BTreeMap<String, String> = BTreeMap::new();
        let mut new_files_to_write: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        let mut mapping_report = Map::new();
        let mut peaks_locked_count = 0usize;

        for a in &active_assets {
            let raw = fs::read(&a.path)?;
            let actual_sha = hex::encode(Sha256::digest(&raw));
            if actual_sha != a.stem {
                return Err(invalid(format!("在用资产哈希损坏：{}", a.name)));
            }
            before_total += raw.len() as u64;
            let out = normalizer.normalize(&raw, &a.ext)?;
            let new_sha = hex::encode(Sha256::digest(&out.bytes));
            let new_name = format!("{new_sha}.{}", out.extension);
            let out_len = out.bytes.len() as u64;
            after_total += out_len;

            if !out.locked_peaks.is_empty() {
                peaks_locked_count += 1;
            }
            let stat = by_route.entry(out.route.clone()).or_insert((0, 0, 0));
            stat.0 += 1;
            stat.1 += raw.len() as u64;
            stat.2 += out_len;

            if new_name != a.name {
                old_to_new.insert(a.name.clone(), new_name.clone());
                new_sha_by_name.insert(new_name.clone(), new_sha.clone());
                new_files_to_write.entry(new_name.clone()).or_insert(out.bytes);
                mapping_report.insert(
                    format!("assets/{}", a.name),
                    json!({
                        "new_path": format!("assets/{new_name}"),
                        "new_sha256": new_sha,
                        "route": out.route,
                        "before_bytes": raw.len(),
                        "after_bytes": out_len,
                        "locked_peaks": out.locked_peaks,
                        "white_cutoff": out.white_cutoff,
                    }),
                );
            }
        }

        let by_route_json: Map<String, Value> = by_route
            .into_iter()
            .map(|(k, (c, b, a))| (k, json!({"count": c, "before_bytes": b, "after_bytes": a})))
            .collect();

        if dry_run || old_to_new.is_empty() {
            return Ok(json!({
                "mode": if dry_run { "dry_run" } else { "applied" },
                "revision": revision,
                "active_assets": active_assets.len(),
                "changed_assets": old_to_new.len(),
                "peaks_locked_images": peaks_locked_count,
                "before_bytes": before_total,
                "after_bytes": after_total,
                "saved_bytes": before_total.saturating_sub(after_total),
                "by_route": by_route_json,
                "old_to_new": mapping_report,
            }));
        }

        // 1. Atomically write all newly created content-addressed files into assets/
        for (new_name, bytes) in &new_files_to_write {
            let target = assets_dir.join(new_name);
            if target.exists() {
                let (existing_sha, _) = sha256_file(&target)?;
                let expected_sha = new_name.rsplit_once('.').unwrap().0;
                if existing_sha != expected_sha {
                    return Err(invalid(format!("目标资产文件哈希冲突：{new_name}")));
                }
                continue;
            }
            let mut tmp = tempfile::NamedTempFile::new_in(&assets_dir)?;
            tmp.write_all(bytes)?;
            tmp.as_file().sync_all()?;
            tmp.persist(&target).map_err(|e| CoreError::Io(e.error))?;
        }

        // 2. Rewrite all DB references in one IMMEDIATE transaction and rebuild projections
        let mut tables_updated: BTreeMap<String, usize> = BTreeMap::new();
        {
            let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;

            let compact_edges = edges::schema_version(&tx)? >= 2;
            let mut rebindings = AssetRebindings::default();

            // Tables with (id, payload) JSON columns
            for tbl in [
                "questions",
                "baskets",
                "mistakes",
                "snapshots",
                "solution_drafts",
                "jobs",
                "datasets",
                "retrieval_profiles",
                "recommendation_edges",
                "recommendation_feedback",
                "curriculum_bindings",
            ] {
                let exists: bool = tx.query_row(
                    "SELECT COUNT(*)>0 FROM sqlite_master WHERE type='table' AND name=?",
                    [tbl],
                    |r| r.get(0),
                )?;
                if !exists || (tbl == "recommendation_edges" && compact_edges) {
                    continue;
                }
                let mut updates: Vec<(rusqlite::types::Value, String)> = Vec::new();
                {
                    let mut stmt = tx.prepare(&format!("SELECT id, payload FROM \"{tbl}\""))?;
                    let mut rows = stmt.query([])?;
                    while let Some(row) = rows.next()? {
                        let id_val: rusqlite::types::Value = row.get(0)?;
                        let payload = if tbl == "solution_drafts" {
                            retrieval::decode_draft_payload(row.get_ref(1)?, retrieval::MAX_DRAFT_BYTES)?.into_owned()
                        } else {
                            row.get(1)?
                        };
                        let (mut next_payload, mut changed) = (payload, false);
                        let mut original_question = None;
                        if matches!(tbl, "questions" | "retrieval_profiles" | "recommendation_edges"
                            | "solution_drafts" | "recommendation_feedback")
                            && let Ok(mut parsed) = serde_json::from_str::<Value>(&next_payload)
                        {
                            if tbl == "questions" {
                                crate::hydrate_stem_html(&mut parsed);
                                original_question = Some(parsed.clone());
                                changed = rewrite_transcription_evidence_assets(&mut parsed, &old_to_new);
                            } else {
                                let key = match &id_val {
                                    rusqlite::types::Value::Text(key) => key.as_str(),
                                    _ => "",
                                };
                                changed = rebindings.rewrite_record(tbl, key, &mut parsed)?;
                                if matches!(tbl, "retrieval_profiles" | "recommendation_edges") {
                                    changed |= rewrite_json_asset_hashes(&mut parsed, &old_to_new, &new_sha_by_name);
                                }
                            }
                            if changed {
                                next_payload = serde_json::to_string(&parsed)?;
                            }
                        }
                        let (replaced, str_changed) =
                            replace_asset_refs_in_string(&next_payload, &old_to_new);
                        if str_changed {
                            next_payload = replaced;
                            changed = true;
                        }
                        if changed && let Some(before) = original_question {
                            let mut after: Value = serde_json::from_str(&next_payload)?;
                            crate::hydrate_stem_html(&mut after);
                            next_payload = crate::stem::encode(&after)?;
                            if let (Some(key), rusqlite::types::Value::Integer(id)) =
                                (before["source_key"].as_str(), &id_val)
                            {
                                let binding = retrieval::AssetRebinding::new(&before, &after, &assets_dir)?;
                                rebindings.by_question.insert(*id, key.to_owned());
                                rebindings.by_source.insert(key.to_owned(), binding);
                            }
                        }
                        if changed {
                            updates.push((id_val, next_payload));
                        }
                    }
                }
                if !updates.is_empty() {
                    let count = updates.len();
                    let mut upd = tx.prepare(&format!("UPDATE \"{tbl}\" SET payload=? WHERE id=?"))?;
                    for (id_val, payload) in updates {
                        if tbl == "solution_drafts" {
                            upd.execute(rusqlite::params![retrieval::encode_draft_payload(&payload)?, id_val])?;
                        } else {
                            upd.execute(rusqlite::params![payload, id_val])?;
                        }
                    }
                    tables_updated.insert(tbl.to_owned(), count);
                }
            }

            if compact_edges {
                tables_updated.extend(rewrite_compact_edges(&tx, &old_to_new, &new_sha_by_name, &rebindings)?);
            }
            crate::projection::rebuild(&tx)?;
            bump_workspace_revision(&tx)?;
            bump_catalog_revision(&tx)?;
            tx.commit()?;
        }

        retrieval::clear_read_cache(&conn)?;

        if let Ok(mut guard) = self.catalog_cache.lock() {
            *guard = None;
        }
        if let Ok(mut guard) = self.ui_catalog_cache.lock() {
            *guard = None;
        }

        // Flush WAL cleanly
        let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)");

        // 3. Re-scan references and quarantine replaced old asset files that are now 0-ref
        let (post_disk, _) = list_disk_assets(&assets_dir)?;
        let (post_refs, _) = scan_all_db_references(&conn, &post_disk)?;
        let run_id = format!("optimize-{}", now_tag());
        let qdir = root.join(QUARANTINE_DIR_NAME).join(&run_id);
        let mut quarantined_old = Vec::new();
        let mut quarantined_bytes = 0u64;

        for old_name in old_to_new.keys() {
            if post_refs.contains(old_name) {
                continue;
            }
            let old_path = assets_dir.join(old_name);
            if old_path.is_file() {
                let (sha, len) = sha256_file(&old_path)?;
                quarantined_old.push((old_name.clone(), old_path, sha, len));
            }
        }
        if !quarantined_old.is_empty() {
            fs::create_dir_all(&qdir)?;
            let manifest = json!({
                "version": 1,
                "kind": "optimize_assets_replaced",
                "run_id": run_id,
                "revision_before": revision,
                "files": quarantined_old.iter().map(|(n, _, s, l)| json!({"name": n, "sha256": s, "bytes": l})).collect::<Vec<_>>(),
            });
            fs::write(qdir.join("manifest.json"), serde_json::to_vec_pretty(&manifest)?)?;
            for (name, path, _, len) in &quarantined_old {
                fs::rename(path, qdir.join(name))?;
                quarantined_bytes += *len;
            }
        }

        Ok(json!({
            "mode": "applied",
            "revision_before": revision,
            "revision_after": current_revision(&conn)?,
            "active_assets": active_assets.len(),
            "changed_assets": old_to_new.len(),
            "peaks_locked_images": peaks_locked_count,
            "before_bytes": before_total,
            "after_bytes": after_total,
            "saved_bytes": before_total.saturating_sub(after_total),
            "tables_updated": tables_updated,
            "quarantined_old_files": quarantined_old.len(),
            "quarantined_old_bytes": quarantined_bytes,
            "quarantine_id": if quarantined_old.is_empty() { Value::Null } else { json!(run_id) },
            "by_route": by_route_json,
            "old_to_new": mapping_report,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::WorkspaceConfig;

    fn write_asset(ws: &Workspace, bytes: &[u8], ext: &str) -> String {
        let name = format!("{}.{ext}", hex::encode(Sha256::digest(bytes)));
        fs::write(ws.config.assets_path().join(&name), bytes).unwrap();
        name
    }

    #[test]
    fn space_report_and_two_stage_gc_preserve_source_pages_and_restore_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let ws = Workspace::open(WorkspaceConfig::new(dir.path().join("ws")).unwrap()).unwrap();
        let active_png = b"\x89PNG\r\n\x1a\nactive";
        let source_only_png = b"\x89PNG\r\n\x1a\nsource-only";
        let orphan_png = b"\x89PNG\r\n\x1a\norphan";
        let n_active = write_asset(&ws, active_png, "png");
        let n_source = write_asset(&ws, source_only_png, "png");
        let n_orphan = write_asset(&ws, orphan_png, "png");

        ws.question_insert(json!({
            "source_key": "test:gc:1",
            "question_type": "填空题",
            "stem_html": format!("<p><img src=\"/assets/{n_active}\"></p>"),
            "pages": [{"id": "p1", "html": format!("<p><img src=\"/assets/{n_active}\"></p>")}],
            "source_pages": [{"id": "sp1", "html": format!("<p><img src=\"/assets/{n_source}\"></p>")}],
            "difficulty": 3, "knowledge": [], "methods": [], "answer_html": "", "notes": "",
            "reviewed": false, "answer_reviewed": false
        }))
        .unwrap();

        let report = ws.space_report().unwrap();
        assert_eq!(report["safe_for_gc"], true);
        assert_eq!(report["assets"]["referenced_files"], 2);
        assert_eq!(report["assets"]["unreferenced_files"], 1);

        // Dry run keeps orphan
        let dry = ws.gc_assets(false).unwrap();
        assert_eq!(dry["candidate_count"], 1);
        assert!(ws.config.assets_path().join(&n_orphan).exists());

        // Quarantine moves ONLY orphan, preserves both active and source_pages asset
        let q = ws.gc_assets(true).unwrap();
        assert_eq!(q["quarantined_count"], 1);
        assert!(ws.config.assets_path().join(&n_active).exists());
        assert!(ws.config.assets_path().join(&n_source).exists());
        assert!(!ws.config.assets_path().join(&n_orphan).exists());

        // Rollback restores orphan cleanly
        let run_id = q["quarantine_id"].as_str().unwrap();
        let restored = ws.gc_restore_quarantine(run_id).unwrap();
        assert_eq!(restored["restored_files"], 1);
        assert!(ws.config.assets_path().join(&n_orphan).exists());
    }

    #[test]
    fn optimize_assets_rewrites_questions_rebuilds_projections_and_quarantines_old() {
        struct ShrinkNormalizer;
        impl AssetMigrationNormalizer for ShrinkNormalizer {
            fn normalize(&self, bytes: &[u8], _ext: &str) -> Result<MigratedAssetOutput, CoreError> {
                let out = if bytes.len() > 16 { b"\x89PNG\r\n\x1a\nmin".to_vec() } else { bytes.to_vec() };
                Ok(MigratedAssetOutput {
                    bytes: out,
                    extension: "png",
                    route: "test_shrink".into(),
                    locked_peaks: vec![242],
                    white_cutoff: Some(249),
                })
            }
        }

        let dir = tempfile::tempdir().unwrap();
        let ws = Workspace::open(WorkspaceConfig::new(dir.path().join("ws")).unwrap()).unwrap();
        let big = vec![b'A'; 128];
        let old_name = write_asset(&ws, &big, "png");
        let q = ws
            .question_insert(json!({
                "source_key": "test:opt:1",
                "question_type": "填空题",
                "stem_html": format!("<p><img src=\"/assets/{old_name}\"></p>"),
                "pages": [{"id": "p1", "html": format!("<p><img src=\"/assets/{old_name}\"></p>")}],
                "transcription": {"evidence": [{"asset": old_name, "page": 1}]},
                "difficulty": 3, "knowledge": [], "methods": [], "answer_html": "", "notes": "",
                "reviewed": false, "answer_reviewed": false
            }))
            .unwrap();
        let qid = q["id"].as_i64().unwrap();
        let old_sha = old_name.rsplit_once('.').unwrap().0.to_owned();
        {
            let conn = ws.connection().unwrap();
            let rp_payload = json!({
                "source_key": "test:opt:1",
                "profile": { "asset_hashes": { format!("/assets/{old_name}"): old_sha } }
            })
            .to_string();
            conn.execute(
                "INSERT INTO retrieval_profiles(id, payload) VALUES (1, ?)",
                [rp_payload],
            )
            .unwrap();
        }

        let expected_sha = hex::encode(Sha256::digest(b"\x89PNG\r\n\x1a\nmin"));
        let expected_new = format!("{expected_sha}.png");
        let old_ref = format!("/assets/{old_name}");
        let new_ref = format!("/assets/{expected_new}");
        {
            // This second key sorts between the old and new asset paths.
            let retained_hash = "a".repeat(64);
            let retained = (format!("/assets/{retained_hash}.png"), retained_hash);
            let old_map = BTreeMap::from([(old_ref.clone(), old_sha.clone()), retained.clone()]);
            let new_map = BTreeMap::from([(new_ref.clone(), expected_sha.clone()), retained]);
            let mut conn = ws.connection().unwrap();
            let tx = conn.transaction().unwrap();
            edges::migrate(&tx).unwrap();
            tx.commit().unwrap();
            let digest = "a".repeat(64);
            let old = edges::intern_binding(&conn, "test:opt:1", &digest,
                &old_map).unwrap();
            let existing = edges::intern_binding(&conn, "test:opt:1", &digest,
                &new_map).unwrap();
            let target = edges::intern_binding(&conn, "other", &digest, &BTreeMap::new()).unwrap();
            let provenance = edges::intern_provenance(&conn, "test").unwrap();
            for (binding, scope) in [(old, "整题"), (existing, "分问")] {
                conn.execute("INSERT INTO recommendation_edges(source_binding_id,source_scope,target_binding_id,target_scope,tier,reason_zh,diff_zh,judged_at,provenance_id) VALUES (?, ?, ?, '整题', 'related', ?, '', '2026', ?)",
                    rusqlite::params![binding, scope, target, format!("参照 {old_ref}"), provenance]).unwrap();
            }
            let draft_only = write_asset(&ws, b"draft-only", "png");
            let draft = json!({"draft": {"html": format!("<img src='/assets/{draft_only}'><img src='{old_ref}'>")}}).to_string();
            conn.execute("INSERT INTO solution_drafts VALUES (?,?)",
                ("draft-test", retrieval::encode_draft_payload(&draft).unwrap())).unwrap();
        }
        assert_eq!(ws.space_report().unwrap()["assets"]["referenced_files"], 2);
        let applied = ws.optimize_assets(&ShrinkNormalizer, false).unwrap();
        assert_eq!(applied["changed_assets"], 1);
        assert_eq!(applied["quarantined_old_files"], 1);
        assert!(!ws.config.assets_path().join(&old_name).exists());
        assert!(ws.config.assets_path().join(&expected_new).exists());
        {
            let conn = ws.connection().unwrap();
            let rp_after: String = conn
                .query_row("SELECT payload FROM retrieval_profiles WHERE id=1", [], |r| r.get(0))
                .unwrap();
            assert!(rp_after.contains(&expected_new));
            assert!(rp_after.contains(&expected_sha));
            assert!(!rp_after.contains(&old_sha));
            let binding_count: i64 = conn.query_row(
                "SELECT COUNT(DISTINCT source_binding_id) FROM recommendation_edges", [], |r| r.get(0)).unwrap();
            assert_eq!(binding_count, 1, "two historical bindings resolve to one current binding");
            edges::validate_persisted(&conn).unwrap();
            let stale: i64 = conn.query_row(
                "SELECT COUNT(*) FROM recommendation_edge_bindings WHERE instr(asset_hashes,?)",
                [&old_sha], |r| r.get(0)).unwrap();
            assert_eq!(stale, 0);
            conn.query_row("SELECT payload FROM solution_drafts WHERE id='draft-test'", [], |r| {
                let raw = r.get_ref(0)?;
                assert!(matches!(raw, ValueRef::Blob(_)));
                let draft = retrieval::decode_draft_payload(raw, retrieval::MAX_DRAFT_BYTES).unwrap();
                assert!(draft.contains(&new_ref));
                assert!(!draft.contains(&old_ref));
                Ok(())
            }).unwrap();
        }

        let reloaded = ws.question_get(qid).unwrap();
        assert!(reloaded["stem_html"].as_str().unwrap().contains(&expected_new));
        assert!(!reloaded["stem_html"].as_str().unwrap().contains(&old_name));
        assert_eq!(reloaded["transcription"]["evidence"][0]["asset"], expected_new);
        assert_eq!(reloaded["transcription"]["evidence"][0]["page"], 1);

        // Space report after migration shows 0 orphans
        let report = ws.space_report().unwrap();
        assert_eq!(report["assets"]["referenced_files"], 2);
        assert_eq!(report["assets"]["unreferenced_files"], 0);
    }

    #[test]
    fn optimize_assets_replaces_png_with_svg_and_rebinds_retrieval_v2_without_stale() {
        const SAMPLE_SVG: &[u8] = b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"64pt\" height=\"48pt\" viewBox=\"0 0 64 48\"><path d=\"M0 0H64V48Z\"/></svg>";
        struct PngToSvgNormalizer;
        impl AssetMigrationNormalizer for PngToSvgNormalizer {
            fn normalize(&self, bytes: &[u8], ext: &str) -> Result<MigratedAssetOutput, CoreError> {
                if ext == "png" {
                    Ok(MigratedAssetOutput {
                        bytes: SAMPLE_SVG.to_vec(),
                        extension: "svg",
                        route: "png_to_tikz_svg".into(),
                        locked_peaks: vec![],
                        white_cutoff: None,
                    })
                } else {
                    Ok(MigratedAssetOutput {
                        bytes: bytes.to_vec(),
                        extension: "svg",
                        route: "unchanged".into(),
                        locked_peaks: vec![],
                        white_cutoff: None,
                    })
                }
            }
        }

        let dir = tempfile::tempdir().unwrap();
        let ws = Workspace::open(WorkspaceConfig::new(dir.path().join("ws")).unwrap()).unwrap();
        let old_png = b"\x89PNG\r\n\x1a\nmath-diagram-payload";
        let old_name = write_asset(&ws, old_png, "png");
        let old_sha = old_name.rsplit_once('.').unwrap().0.to_owned();
        let q = ws
            .question_insert(json!({
                "source_key": "test:svgswap:1",
                "question_type": "解答题",
                "stem_html": format!("<p>如图：<img src=\"/assets/{old_name}\"></p>"),
                "pages": [{"id": "p1", "html": format!("<p>如图：<img src=\"/assets/{old_name}\"></p>")}],
                "transcription": {"evidence": [{"asset": old_name, "page": 1}]},
                "difficulty": 3, "knowledge": [], "methods": [], "answer_html": "", "notes": "",
                "reviewed": false, "answer_reviewed": false
            }))
            .unwrap();
        let qid = q["id"].as_i64().unwrap();
        let (old_digest, old_hashes) = retrieval::AssetRebinding::new(&q, &q, &ws.config.assets_path())
            .map(|r| (r.new_digest, r.new_asset_hashes))
            .unwrap();
        {
            let mut conn = ws.connection().unwrap();
            let tx = conn.transaction().unwrap();
            edges::migrate(&tx).unwrap();
            tx.commit().unwrap();
            let rp_payload = json!({
                "state": "current",
                "canonical_digest": old_digest,
                "profile": {
                    "source_key": "test:svgswap:1",
                    "expected_revision": 1,
                    "binding_mode": "exact",
                    "profile_revision": 1,
                    "content_digest": old_digest,
                    "asset_hashes": old_hashes,
                    "answer_digest": retrieval::answer_digest(&q),
                    "status": "usable",
                    "curriculum_nodes": [],
                    "entities": [],
                    "facts": [],
                    "parts": [],
                    "anchors": [],
                    "reasons": [],
                    "provenance": "test",
                    "solution_draft": null
                }
            })
            .to_string();
            conn.execute("INSERT INTO retrieval_profiles(id, payload) VALUES ('test:svgswap:1', ?)", [rp_payload]).unwrap();
            let draft_payload = json!({
                "source_key": "test:svgswap:1",
                "content_digest": old_digest,
                "draft": { "html": "<p>解：略</p>" }
            })
            .to_string();
            conn.execute(
                "INSERT INTO solution_drafts(id, payload) VALUES ('test:svgswap:1', ?)",
                rusqlite::params![retrieval::encode_draft_payload(&draft_payload).unwrap()],
            )
            .unwrap();
            let src_b = edges::intern_binding(&conn, "test:svgswap:1", &old_digest, &old_hashes).unwrap();
            let dst_b = edges::intern_binding(&conn, "other:1", &"b".repeat(64), &BTreeMap::new()).unwrap();
            let prov = edges::intern_provenance(&conn, "test").unwrap();
            conn.execute(
                "INSERT INTO recommendation_edges(source_binding_id,source_scope,target_binding_id,target_scope,tier,reason_zh,diff_zh,judged_at,provenance_id) VALUES (?, '整题', ?, '整题', 'related', '同构', '', '2026', ?)",
                rusqlite::params![src_b, dst_b, prov],
            )
            .unwrap();
        }

        let expected_sha = hex::encode(Sha256::digest(SAMPLE_SVG));
        let expected_svg = format!("{expected_sha}.svg");
        let applied = ws.optimize_assets(&PngToSvgNormalizer, false).unwrap();
        assert_eq!(applied["changed_assets"], 1);
        assert_eq!(applied["quarantined_old_files"], 1);
        assert!(!ws.config.assets_path().join(&old_name).exists());
        assert!(ws.config.assets_path().join(&expected_svg).exists());

        let reloaded = ws.question_get(qid).unwrap();
        assert!(reloaded["stem_html"].as_str().unwrap().contains(&expected_svg));
        assert!(!reloaded["stem_html"].as_str().unwrap().contains(&old_name));
        assert_eq!(reloaded["transcription"]["evidence"][0]["asset"], expected_svg);

        let (new_digest, new_hashes) =
            retrieval::AssetRebinding::new(&reloaded, &reloaded, &ws.config.assets_path())
                .map(|r| (r.new_digest, r.new_asset_hashes))
                .unwrap();
        assert_eq!(new_hashes.get(&format!("/assets/{expected_svg}")).map(String::as_str), Some(expected_sha.as_str()));

        let conn = ws.connection().unwrap();
        edges::validate_persisted(&conn).unwrap();
        let rp: Value = serde_json::from_str(
            &conn.query_row("SELECT payload FROM retrieval_profiles WHERE id='test:svgswap:1'", [], |r| r.get::<_, String>(0)).unwrap(),
        ).unwrap();
        assert_eq!(rp["canonical_digest"], new_digest);
        assert_eq!(rp["profile"]["content_digest"], new_digest);
        assert_eq!(rp["profile"]["asset_hashes"][format!("/assets/{expected_svg}")], expected_sha);
        let draft: Value = serde_json::from_str(
            &conn.query_row("SELECT payload FROM solution_drafts WHERE id='test:svgswap:1'", [], |r| {
                Ok(retrieval::decode_draft_payload(r.get_ref(0)?, retrieval::MAX_DRAFT_BYTES).unwrap().into_owned())
            }).unwrap(),
        ).unwrap();
        assert_eq!(draft["content_digest"], new_digest);
        let edge_digest: String = conn.query_row(
            "SELECT content_digest FROM recommendation_edge_bindings WHERE source_key='test:svgswap:1'",
            [],
            |r| r.get(0),
        ).unwrap();
        assert_eq!(edge_digest, new_digest);
        let old_refs: i64 = conn.query_row(
            "SELECT COUNT(*) FROM recommendation_edge_bindings WHERE instr(asset_hashes, ?)",
            [&old_sha],
            |r| r.get(0),
        ).unwrap();
        assert_eq!(old_refs, 0);
    }
}
