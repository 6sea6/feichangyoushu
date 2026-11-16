use crate::{CoreError, Workspace, archive::AbsoluteFile};
use regex::Regex;
use rusqlite::{Connection, OpenFlags};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    fs::{File, OpenOptions},
    io::Write,
    path::Path,
};
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

fn invalid(message: impl std::fmt::Display) -> CoreError {
    CoreError::InvalidInput(message.to_string())
}

fn reject_reparse(path: &Path, metadata: &std::fs::Metadata) -> Result<(), CoreError> {
    #[cfg(windows)]
    let reparse = {
        use std::os::windows::fs::MetadataExt;
        metadata.file_attributes() & 0x400 != 0
    };
    #[cfg(not(windows))]
    let reparse = metadata.file_type().is_symlink();
    if reparse {
        return Err(invalid(format!("路径不允许符号链接或重解析点：{}", path.display())));
    }
    Ok(())
}

fn is_lower_hex_64(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn validate_seed_entry_name(name: &str, is_dir: bool) -> Result<bool, CoreError> {
    if is_dir {
        if matches!(name, "assets/" | "originals/") {
            return Ok(false);
        }
        return Err(invalid(format!("种子归档包含未授权目录条目：{name}")));
    }
    if name == "bank.sqlite3" {
        return Ok(true);
    }
    if let Some(asset_sub) = name.strip_prefix("assets/") {
        if !asset_sub.contains('/') {
            crate::course_validation::asset_name(name, false)?;
            return Ok(true);
        }
    }
    if let Some(orig_name) = name.strip_prefix("originals/") {
        if let Some(digest) = orig_name.strip_suffix(".pdf.gz") {
            if is_lower_hex_64(digest) {
                return Ok(true);
            }
        }
    }
    Err(invalid(format!("种子归档包含未授权条目：{name}")))
}

fn collect_referenced_media(
    database: &Path,
) -> Result<(BTreeSet<String>, BTreeSet<String>), CoreError> {
    let connection = Connection::open_with_flags(database, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let asset_pattern = Regex::new(r"[0-9a-f]{64}\.(?:png|jpg|gif|webp|svg)").unwrap();
    let mut assets = BTreeSet::new();
    for table in [
        "questions",
        "datasets",
        "baskets",
        "mistakes",
        "snapshots",
        "settings",
    ] {
        let query_sql = format!("SELECT payload FROM {table}");
        let mut statement = connection.prepare(&query_sql)?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            let payload: String = row.get(0)?;
            for matched in asset_pattern.find_iter(&payload) {
                let candidate = matched.as_str();
                if crate::course_validation::asset_name(&format!("assets/{candidate}"), false)
                    .is_ok()
                {
                    assets.insert(candidate.to_owned());
                }
            }
        }
    }

    let mut originals = BTreeSet::new();
    let mut statement = connection.prepare("SELECT payload FROM datasets ORDER BY rowid")?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let payload: String = row.get(0)?;
        let dataset: Value = serde_json::from_str(&payload)?;
        for original in dataset["originals"].as_array().into_iter().flatten() {
            let Some(sha256) = original["sha256"].as_str() else {
                continue;
            };
            if is_lower_hex_64(sha256) {
                originals.insert(format!("{sha256}.pdf.gz"));
            }
        }
    }
    drop(rows);
    drop(statement);
    connection
        .close()
        .map_err(|(_, error)| CoreError::Sqlite(error))?;
    Ok((assets, originals))
}

fn copy_entry_to_file(
    entry: &mut impl std::io::Read,
    destination: &Path,
) -> Result<(), CoreError> {
    match std::fs::symlink_metadata(destination) {
        Ok(metadata) => {
            reject_reparse(destination, &metadata)?;
            if !metadata.is_file() {
                return Err(invalid(format!(
                    "工作区目标位置不是普通文件：{}",
                    destination.display()
                )));
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(CoreError::Io(error)),
    }
    let mut out = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(destination)?;
    std::io::copy(entry, &mut out)?;
    out.flush()?;
    Ok(())
}

impl Workspace {
    /// Build a compact verified seed archive containing the active workspace
    /// SQLite database (with transient jobs cleared) and only referenced assets
    /// and originals, excluding unreferenced historical orphan files.
    pub fn build_seed_archive(&self, target_zip: &Path) -> Result<Value, CoreError> {
        let _destination = crate::output::target_guard(self.config(), target_zip, true)?;
        let parent = target_zip.parent().ok_or(CoreError::InvalidWorkspace)?;
        let staging = tempfile::Builder::new()
            .prefix("seed-snapshot-")
            .tempdir_in(parent)?;
        let seed_db = staging.path().join("bank.sqlite3");

        {
            let connection = self.connection()?;
            let _ = connection.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)");
            let escaped = seed_db.to_string_lossy().into_owned();
            connection.execute("VACUUM INTO ?", [escaped])?;
        }

        {
            let seed_conn = Connection::open(&seed_db)?;
            seed_conn.execute_batch(
                "PRAGMA foreign_keys=ON;
                 DELETE FROM job_index;
                 DELETE FROM jobs;
                 PRAGMA journal_mode=DELETE;
                 VACUUM;",
            )?;
            seed_conn
                .close()
                .map_err(|(_, error)| CoreError::Sqlite(error))?;
        }

        let (assets, originals) = collect_referenced_media(&seed_db)?;
        let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
        {
            let mut zip = ZipWriter::new(temporary.as_file_mut());
            let deflated =
                SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);

            zip.start_file("bank.sqlite3", deflated)
                .map_err(invalid)?;
            std::io::copy(&mut File::open(&seed_db)?, &mut zip)?;

            for name in &assets {
                let source = AbsoluteFile::open(self.config().assets_path().join(name))
                    .map_err(invalid)?;
                let options = if name.ends_with(".svg") {
                    deflated
                } else {
                    stored
                };
                zip.start_file(format!("assets/{name}"), options)
                    .map_err(invalid)?;
                std::io::copy(&mut source.reader().map_err(invalid)?, &mut zip)?;
            }

            for name in &originals {
                let source = AbsoluteFile::open(self.config().originals_path().join(name))
                    .map_err(invalid)?;
                zip.start_file(format!("originals/{name}"), stored)
                    .map_err(invalid)?;
                std::io::copy(&mut source.reader().map_err(invalid)?, &mut zip)?;
            }

            zip.finish().map_err(invalid)?;
        }
        temporary.as_file().sync_all()?;
        let bytes = temporary.as_file().metadata()?.len();
        crate::output::publish(temporary, target_zip, true)?;

        Ok(json!({
            "filename": target_zip.file_name().and_then(|s| s.to_str()).unwrap_or(""),
            "bytes": bytes,
            "assets": assets.len(),
            "originals": originals.len(),
        }))
    }

    /// Initialize an empty workspace from `seed_zip` on first launch.
    /// Never overwrites an existing `bank.sqlite3`; returns `Ok(false)` when
    /// already initialized or when `seed_zip` does not exist.
    pub fn seed_if_empty(workspace_dir: &Path, seed_zip: &Path) -> Result<bool, CoreError> {
        let db_path = workspace_dir.join("bank.sqlite3");
        match std::fs::symlink_metadata(&db_path) {
            Ok(_) => return Ok(false),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(CoreError::Io(error)),
        }
        match std::fs::symlink_metadata(seed_zip) {
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(CoreError::Io(error)),
        }

        let seed_file = AbsoluteFile::open(seed_zip).map_err(invalid)?;
        let _dir_guards = [
            crate::archive::create_guarded_directory(workspace_dir).map_err(invalid)?,
            crate::archive::create_guarded_directory(&workspace_dir.join("assets"))
                .map_err(invalid)?,
            crate::archive::create_guarded_directory(&workspace_dir.join("originals"))
                .map_err(invalid)?,
        ];

        // Re-check inside guarded workspace directory before unpacking.
        match std::fs::symlink_metadata(&db_path) {
            Ok(_) => return Ok(false),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(CoreError::Io(error)),
        }

        let mut archive = ZipArchive::new(seed_file.reader().map_err(invalid)?).map_err(invalid)?;
        let mut seen = BTreeSet::new();
        let mut db_index = None;
        let mut file_indices = Vec::new();
        for index in 0..archive.len() {
            let entry = archive.by_index(index).map_err(invalid)?;
            if entry.unix_mode().is_some_and(|mode| (mode & 0o170000) == 0o120000) {
                return Err(invalid(format!("种子归档不允许符号链接条目：{}", entry.name())));
            }
            let name = entry.name().to_owned();
            if validate_seed_entry_name(&name, entry.is_dir())? {
                if !seen.insert(name.to_ascii_lowercase()) {
                    return Err(invalid(format!("种子归档包含重复路径：{name}")));
                }
                if name == "bank.sqlite3" {
                    db_index = Some(index);
                } else {
                    file_indices.push((index, name));
                }
            }
        }
        let db_index = db_index.ok_or_else(|| invalid("种子归档缺少 bank.sqlite3"))?;

        for (index, relative) in file_indices {
            let mut entry = archive.by_index(index).map_err(invalid)?;
            let destination = workspace_dir.join(&relative);
            copy_entry_to_file(&mut entry, &destination)?;
        }

        let init_db = workspace_dir.join("bank.sqlite3.initializing");
        {
            let mut entry = archive.by_index(db_index).map_err(invalid)?;
            let mut out = OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .open(&init_db)?;
            std::io::copy(&mut entry, &mut out)?;
            out.sync_all()?;
        }
        std::fs::rename(&init_db, &db_path)?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::WorkspaceConfig;
    use flate2::{Compression, write::GzEncoder};
    use sha2::{Digest, Sha256};

    #[test]
    fn build_seed_excludes_orphan_assets_and_jobs_and_seeds_empty_workspace_without_overwriting() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let source_dir = root.join("source");
        let source = Workspace::open(WorkspaceConfig::new(&source_dir).unwrap()).unwrap();

        let svg = b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>";
        let asset_name = format!("{}.svg", hex::encode(Sha256::digest(svg)));
        std::fs::write(source.config().assets_path().join(&asset_name), svg).unwrap();

        let orphan = b"orphan png";
        let orphan_name = format!("{}.png", hex::encode(Sha256::digest(orphan)));
        std::fs::write(source.config().assets_path().join(&orphan_name), orphan).unwrap();

        let pdf = b"%PDF-1.4\n";
        let pdf_sha = hex::encode(Sha256::digest(pdf));
        let mut gz = GzEncoder::new(Vec::new(), Compression::default());
        gz.write_all(pdf).unwrap();
        let gz_bytes = gz.finish().unwrap();
        std::fs::write(
            source.config().originals_path().join(format!("{pdf_sha}.pdf.gz")),
            &gz_bytes,
        )
        .unwrap();

        let q = source
            .question_insert(json!({
                "source_key": "course:demo:q1",
                "course_id": "demo",
                "stem_html": format!("<p><img src=\"/assets/{asset_name}\"></p>"),
                "plain_text": "演示题目",
                "revision": 1
            }))
            .unwrap();
        let qid = q["id"].as_i64().unwrap();
        {
            let conn = source.connection().unwrap();
            let dataset = json!({
                "id": "demo",
                "chapters": [],
                "originals": [{"id": "o1", "title": "原卷", "sha256": pdf_sha, "size": pdf.len(), "stored_file": format!("originals/{pdf_sha}.pdf.gz")}]
            });
            conn.execute(
                "INSERT INTO datasets(id,payload) VALUES ('demo',?)",
                [serde_json::to_string(&dataset).unwrap()],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO jobs(payload) VALUES ('{\"task_id\":\"transient\",\"status\":\"done\"}')",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO baskets(payload) VALUES (?)",
                [serde_json::to_string(&json!({"name": "测试题篮", "question_ids": [qid]})).unwrap()],
            )
            .unwrap();
        }

        let seed_zip = root.join("seed-workspace.zip");
        let summary = source.build_seed_archive(&seed_zip).unwrap();
        assert_eq!(summary["assets"], 1);
        assert_eq!(summary["originals"], 1);

        let missing_zip = root.join("missing.zip");
        let dest_dir = root.join("dest");
        assert!(!Workspace::seed_if_empty(&dest_dir, &missing_zip).unwrap());

        assert!(Workspace::seed_if_empty(&dest_dir, &seed_zip).unwrap());
        assert!(dest_dir.join("bank.sqlite3").is_file());
        assert!(dest_dir.join("assets").join(&asset_name).is_file());
        assert!(!dest_dir.join("assets").join(&orphan_name).exists());
        assert!(
            dest_dir
                .join("originals")
                .join(format!("{pdf_sha}.pdf.gz"))
                .is_file()
        );

        let reopened = Workspace::open(WorkspaceConfig::new(&dest_dir).unwrap()).unwrap();
        assert_eq!(reopened.metadata().unwrap()["counts"]["questions"], 1);
        assert_eq!(reopened.metadata().unwrap()["counts"]["baskets"], 1);
        {
            let conn = reopened.connection().unwrap();
            let job_count: i64 = conn
                .query_row("SELECT COUNT(*) FROM jobs", [], |r| r.get(0))
                .unwrap();
            assert_eq!(job_count, 0);
        }
        reopened
            .question_update(
                qid,
                1,
                json!({"notes": "本地已保留修改"}).as_object().unwrap().clone(),
            )
            .unwrap();
        drop(reopened);

        // Must never overwrite an existing bank.sqlite3.
        assert!(!Workspace::seed_if_empty(&dest_dir, &seed_zip).unwrap());
        let after = Workspace::open(WorkspaceConfig::new(&dest_dir).unwrap()).unwrap();
        assert_eq!(after.question_get(qid).unwrap()["notes"], "本地已保留修改");
    }

    #[test]
    fn seed_if_empty_rejects_traversal_and_unexpected_entries() {
        let temp = tempfile::tempdir().unwrap();
        let bad_zip = temp.path().join("bad-seed.zip");
        {
            let mut zip = ZipWriter::new(File::create(&bad_zip).unwrap());
            let opts = SimpleFileOptions::default();
            zip.start_file("bank.sqlite3", opts).unwrap();
            zip.write_all(b"dummy").unwrap();
            zip.start_file("../escape.txt", opts).unwrap();
            zip.write_all(b"bad").unwrap();
            zip.finish().unwrap();
        }
        let target = temp.path().join("target");
        assert!(Workspace::seed_if_empty(&target, &bad_zip).is_err());
        assert!(!target.join("bank.sqlite3").exists());
    }
}
