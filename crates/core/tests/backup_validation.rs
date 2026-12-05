use math_bank_core::backup_validation::{
    BackupValidationError, BackupValidationLimits, validate_staged_v1,
};
use math_bank_core::originals::{OriginalMetadata, store_original};
use rusqlite::Connection;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const SCHEMA: &str = "
CREATE TABLE questions(id INTEGER PRIMARY KEY,source_key TEXT UNIQUE,payload TEXT NOT NULL);
CREATE TABLE baskets(id INTEGER PRIMARY KEY,payload TEXT NOT NULL);
CREATE TABLE snapshots(id INTEGER PRIMARY KEY,basket_id INTEGER,payload TEXT NOT NULL);
CREATE TABLE mistakes(id INTEGER PRIMARY KEY,question_id INTEGER UNIQUE REFERENCES questions(id),payload TEXT NOT NULL);
CREATE TABLE jobs(id INTEGER PRIMARY KEY,payload TEXT NOT NULL);
CREATE TABLE settings(key TEXT PRIMARY KEY,payload TEXT NOT NULL);";

fn stage(datasets: bool) -> (tempfile::TempDir, PathBuf) {
    let temporary = tempfile::tempdir().unwrap();
    let stage = temporary.path().join("只读 中文 空格#暂存区");
    std::fs::create_dir(&stage).unwrap();
    std::fs::write(stage.join("manifest.json"), br#"{"format":"math-bank-backup","version":1,"future":{"$serde_json::private::Number":"123","null":null}}"#).unwrap();
    let connection = Connection::open(stage.join("bank.sqlite3")).unwrap();
    connection.execute_batch(SCHEMA).unwrap();
    if datasets {
        connection
            .execute_batch("CREATE TABLE datasets(id TEXT PRIMARY KEY,payload TEXT NOT NULL);")
            .unwrap();
    }
    connection.execute("INSERT INTO questions VALUES (1,'manual:one',?)", [r#"{"source_key":"manual:one","title":"中文 α √2","stem_html":"<p>x²</p>","pages":[],"course_layout":null,"knowledge":[],"methods":[],"unknown":{"$serde_json::private::Number":"999","big":18446744073709551616,"small":1e-400,"negative_zero":-0.0}}"#]).unwrap();
    drop(connection);
    (temporary, stage)
}

fn execute(stage: &Path, sql: &str) {
    Connection::open(stage.join("bank.sqlite3"))
        .unwrap()
        .execute_batch(sql)
        .unwrap();
}

#[test]
fn rejects_dangling_taxonomy_parent_and_missing_declared_authority() {
    let (_tmp, stage) = stage(true);
    std::fs::write(stage.join("manifest.json"),br#"{"format":"math-bank-backup","version":1,"taxonomy_version":2}"#).unwrap();
    assert!(matches!(validate_staged_v1(&stage,&BackupValidationLimits::default()),Err(BackupValidationError::Schema(_))));
    execute(&stage,r#"CREATE TABLE taxonomy_terms(id TEXT PRIMARY KEY,payload TEXT NOT NULL);
        INSERT INTO taxonomy_terms VALUES ('kid','{"id":"kid","name":"child","kind":"subtopic","parent_id":"missing","curriculum_tier":"core"}')"#);
    assert!(matches!(validate_staged_v1(&stage,&BackupValidationLimits::default()),Err(BackupValidationError::Record(_))));
}

fn dataset(stage: &Path, metadata: &OriginalMetadata, lesson: &str) {
    let record = json!({"id":"course-one","chapters":[{"id":"chapter-one","lessons":[{"id":"lesson-one"}]}],
        "originals":[{"id":"original-one","title":"原稿","lesson_ids":[lesson],
            "sha256":metadata.sha256,"size":metadata.size,"stored_file":metadata.stored_file}]});
    Connection::open(stage.join("bank.sqlite3"))
        .unwrap()
        .execute(
            "INSERT INTO datasets VALUES ('course-one',?)",
            [record.to_string()],
        )
        .unwrap();
}

fn asset(stage: &Path) -> PathBuf {
    let raw = b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"1\" height=\"1\"></svg>";
    std::fs::create_dir_all(stage.join("assets")).unwrap();
    let path = stage
        .join("assets")
        .join(format!("{}.svg", hex::encode(Sha256::digest(raw))));
    std::fs::write(&path, raw).unwrap();
    path
}

fn fingerprints(stage: &Path) -> BTreeMap<PathBuf, String> {
    let mut result = BTreeMap::new();
    for entry in std::fs::read_dir(stage).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            for child in std::fs::read_dir(path).unwrap() {
                let path = child.unwrap().path();
                result.insert(
                    path.strip_prefix(stage).unwrap().to_path_buf(),
                    hex::encode(Sha256::digest(std::fs::read(path).unwrap())),
                );
            }
        } else {
            result.insert(
                path.strip_prefix(stage).unwrap().to_path_buf(),
                hex::encode(Sha256::digest(std::fs::read(&path).unwrap())),
            );
        }
    }
    result
}

#[test]
fn validates_only_staged_integrity_preserves_history_bytes_and_explicit_remaining_gates() {
    let (_temporary, stage) = stage(true);
    asset(&stage);
    let raw = b"%PDF-1.7\nheader only: native parser must still reject this\n";
    let metadata = store_original(&stage, raw).unwrap();
    dataset(&stage, &metadata, "lesson-one");
    execute(
        &stage,
        r#"
        INSERT INTO baskets VALUES (5,'{"question_ids":[1,88],"items":[{"question_id":99}],"personal":null}');
        INSERT INTO snapshots VALUES (6,777,'{"basket_id":777,"questions":[{"id":88,"stem_html":"<p>冻结正文</p>"}]}');
        INSERT INTO mistakes VALUES (7,1,'{"question_id":1,"review_records":[{"unknown":null}]}');
        INSERT INTO jobs VALUES (8,'{"status":"running","future":[]}');
        INSERT INTO settings VALUES ('unknown','{"$serde_json::private::Number":"123","$serde_json::private::RawValue":"[1,2]"}');
        CREATE INDEX old_snapshot_basket ON snapshots(basket_id);
        CREATE INDEX old_mistake_lookup ON mistakes(question_id,id DESC);
        CREATE INDEX old_source_fold ON questions(source_key COLLATE NOCASE);
        CREATE INDEX old_source_trim ON questions(source_key COLLATE RTRIM);
    "#,
    );
    let before = fingerprints(&stage);
    let summary = validate_staged_v1(&stage, &BackupValidationLimits::default()).unwrap();
    assert_eq!(summary.table_counts["questions"], 1);
    assert_eq!(summary.table_counts["datasets"], 1);
    assert!(!summary.legacy_without_datasets);
    assert_eq!(
        summary.ordinary_indexes,
        [
            "old_mistake_lookup",
            "old_snapshot_basket",
            "old_source_fold",
            "old_source_trim"
        ]
    );
    assert_eq!(summary.decoded_original_bytes, raw.len() as u64);
    assert_eq!(summary.originals_requiring_pdf_validation.len(), 1);
    assert_eq!(
        summary.originals_requiring_pdf_validation[0].metadata,
        metadata
    );
    assert_eq!(
        summary.originals_requiring_pdf_validation[0].references[0].lesson_ids,
        ["lesson-one"]
    );
    assert_eq!(summary.assets_requiring_format_validation.len(), 1);
    assert_eq!(
        summary.manifest["future"]["$serde_json::private::Number"],
        "123"
    );
    assert!(summary.limits_are_new_resource_boundaries);
    assert!(summary.requires_question_content_semantic_validation);
    assert!(!summary.restore_ready);
    for code in [
        "basket_references_deleted_questions",
        "snapshot_references_deleted_basket",
        "snapshot_freezes_deleted_questions",
    ] {
        assert!(
            summary
                .warnings
                .iter()
                .any(|warning| warning.code == code && warning.count == 1)
        );
    }
    assert_eq!(fingerprints(&stage), before);
    assert!(!stage.join("bank.sqlite3-wal").exists());
    assert!(!stage.join("bank.sqlite3-shm").exists());
    assert!(!stage.join("bank.sqlite3-journal").exists());
}

#[test]
fn accepts_confirmed_six_table_history_and_preserves_unlinked_originals_as_pending() {
    let (_temporary, stage) = stage(false);
    let metadata = store_original(&stage, b"%PDF-1.4\norphan original\n").unwrap();
    execute(
        &stage,
        "INSERT INTO settings VALUES ('null-is-valid','null')",
    );
    let before = fingerprints(&stage);
    let summary = validate_staged_v1(&stage, &BackupValidationLimits::default()).unwrap();
    assert!(summary.legacy_without_datasets);
    assert_eq!(summary.table_counts["datasets"], 0);
    assert_eq!(
        summary.originals_requiring_pdf_validation[0].metadata,
        metadata
    );
    assert!(
        summary.originals_requiring_pdf_validation[0]
            .references
            .is_empty()
    );
    assert_eq!(summary.warnings[0].code, "unlinked_original_preserved");
    assert_eq!(fingerprints(&stage), before);
}

#[test]
fn rejects_executable_unexpected_or_changed_schema_without_rebuilding_anything() {
    for sql in [
        "CREATE TRIGGER surprise AFTER INSERT ON questions BEGIN DELETE FROM questions; END;",
        "CREATE VIEW surprise AS SELECT * FROM questions;",
        "CREATE TABLE question_projection(id INTEGER PRIMARY KEY);",
        "CREATE INDEX expression_index ON questions(lower(source_key));",
        "CREATE INDEX partial_index ON questions(source_key) WHERE id>0;",
        "CREATE UNIQUE INDEX extra_unique ON baskets(payload);",
        "ALTER TABLE baskets ADD COLUMN unexpected TEXT;",
        "DROP TABLE mistakes; CREATE TABLE mistakes(id INTEGER PRIMARY KEY,question_id INTEGER UNIQUE,payload TEXT NOT NULL);",
        "DROP TABLE baskets; CREATE TABLE baskets(id INTEGER PRIMARY KEY,payload TEXT NOT NULL CHECK(json_valid(payload)));",
    ] {
        let (_temporary, stage) = stage(true);
        execute(&stage, sql);
        let before = fingerprints(&stage);
        assert!(
            matches!(
                validate_staged_v1(&stage, &BackupValidationLimits::default()),
                Err(BackupValidationError::Schema(_))
            ),
            "{sql}"
        );
        assert_eq!(fingerprints(&stage), before);
    }
}

#[test]
fn rejects_changed_column_collation_and_commented_function_constraints() {
    let (_temporary, whitespace_stage) = stage(true);
    execute(
        &whitespace_stage,
        "DROP TABLE baskets; create \n table baskets(id integer primary key,payload text not null);",
    );
    assert!(validate_staged_v1(&whitespace_stage, &Default::default()).is_ok());
    let mut accepted = Vec::new();
    for (name, sql) in [
        (
            "column-collation",
            "DROP TABLE baskets; CREATE TABLE baskets(id INTEGER PRIMARY KEY,payload TEXT COLLATE NOCASE NOT NULL);",
        ),
        (
            "unique-collation",
            "DROP TABLE questions; CREATE TABLE questions(id INTEGER PRIMARY KEY,source_key TEXT COLLATE NOCASE UNIQUE,payload TEXT NOT NULL);",
        ),
        (
            "commented-check-function",
            "DROP TABLE baskets; CREATE TABLE baskets(id INTEGER PRIMARY KEY,payload TEXT NOT NULL CHECK/**/(json_valid(payload))); INSERT INTO baskets VALUES (1,'{}');",
        ),
    ] {
        let (_temporary, stage) = stage(true);
        execute(&stage, sql);
        if validate_staged_v1(&stage, &Default::default()).is_ok() {
            accepted.push(name);
        }
    }
    assert!(
        accepted.is_empty(),
        "unexpected accepted schema definitions: {accepted:?}"
    );
}

#[test]
fn strict_json_and_column_integrity_reject_ambiguous_inputs_but_not_unknown_fields() {
    for manifest in [
        r#"{"format":"math-bank-backup","version":2}"#,
        r#"{"format":"math-bank-backup","version":1.0}"#,
        r#"{"format":"math-bank-backup","version":1,"version":1}"#,
        r#"{"format":"math-bank-backup","version":1} trailing"#,
    ] {
        let (_temporary, stage) = stage(true);
        std::fs::write(stage.join("manifest.json"), manifest).unwrap();
        assert!(validate_staged_v1(&stage, &BackupValidationLimits::default()).is_err());
    }
    for payload in [
        r#"{"title":"one","\u0074itle":"two"}"#,
        r#"{"future":{"x":1,"x":2}}"#,
        r#"{"source_key":"wrong-column"}"#,
        r#"{"knowledge":null}"#,
        r#"{"pages":[{"html":7}]}"#,
    ] {
        let (_temporary, stage) = stage(true);
        Connection::open(stage.join("bank.sqlite3"))
            .unwrap()
            .execute("UPDATE questions SET payload=?", [payload])
            .unwrap();
        assert!(
            validate_staged_v1(&stage, &BackupValidationLimits::default()).is_err(),
            "{payload}"
        );
    }
    let (_temporary, stage) = stage(true);
    execute(
        &stage,
        "PRAGMA foreign_keys=OFF; INSERT INTO mistakes VALUES (1,999,'{}')",
    );
    assert!(matches!(
        validate_staged_v1(&stage, &BackupValidationLimits::default()),
        Err(BackupValidationError::Record(_))
    ));
}

#[test]
fn checks_asset_hash_original_integrity_and_course_association_before_readiness() {
    let (_temporary, asset_stage) = stage(true);
    let path = asset(&asset_stage);
    std::fs::write(path, b"different bytes").unwrap();
    assert!(matches!(
        validate_staged_v1(&asset_stage, &BackupValidationLimits::default()),
        Err(BackupValidationError::AssetHash(_))
    ));
    for failure in ["missing", "gzip", "size", "sha", "lesson"] {
        let (_temporary, stage) = stage(true);
        let mut metadata = store_original(&stage, b"%PDF-1.4\nimmutable source\n").unwrap();
        match failure {
            "missing" => std::fs::remove_file(stage.join(&metadata.stored_file)).unwrap(),
            "gzip" => std::fs::write(stage.join(&metadata.stored_file), b"invalid gzip").unwrap(),
            "size" => metadata.size += 1,
            "sha" => {
                let previous = stage.join(&metadata.stored_file);
                metadata.sha256 = "a".repeat(64);
                metadata.stored_file = format!("originals/{}.pdf.gz", metadata.sha256);
                std::fs::rename(previous, stage.join(&metadata.stored_file)).unwrap();
            }
            _ => (),
        }
        dataset(
            &stage,
            &metadata,
            if failure == "lesson" {
                "unknown-lesson"
            } else {
                "lesson-one"
            },
        );
        let before = fingerprints(&stage);
        assert!(
            validate_staged_v1(&stage, &BackupValidationLimits::default()).is_err(),
            "{failure}"
        );
        assert_eq!(fingerprints(&stage), before);
    }
}

#[test]
fn applies_explicit_adjustable_resource_limits_and_rejects_unexpected_paths() {
    let (_temporary, limited_stage) = stage(true);
    asset(&limited_stage);
    for limits in [
        BackupValidationLimits {
            maximum_manifest_bytes: 1,
            ..Default::default()
        },
        BackupValidationLimits {
            maximum_payload_bytes: 1,
            ..Default::default()
        },
        BackupValidationLimits {
            maximum_database_bytes: 1,
            ..Default::default()
        },
        BackupValidationLimits {
            maximum_staged_bytes: 1,
            ..Default::default()
        },
        BackupValidationLimits {
            maximum_files: 1,
            ..Default::default()
        },
        BackupValidationLimits {
            maximum_file_bytes: u64::MAX,
            ..Default::default()
        },
    ] {
        assert!(validate_staged_v1(&limited_stage, &limits).is_err());
    }
    execute(&limited_stage, "INSERT INTO jobs VALUES (1,'{}')");
    assert!(matches!(
        validate_staged_v1(
            &limited_stage,
            &BackupValidationLimits {
                maximum_records: 1,
                ..Default::default()
            }
        ),
        Err(BackupValidationError::Limit("records"))
    ));
    std::fs::write(
        limited_stage.join("unexpected.txt"),
        b"not part of v1 backup",
    )
    .unwrap();
    assert!(matches!(
        validate_staged_v1(&limited_stage, &BackupValidationLimits::default()),
        Err(BackupValidationError::UnsafePath(_))
    ));
    let (_temporary, original_stage) = stage(true);
    let first = store_original(&original_stage, b"%PDF-1.4\nfirst\n").unwrap();
    let second = store_original(&original_stage, b"%PDF-1.4\nsecond\n").unwrap();
    dataset(&original_stage, &first, "lesson-one");
    let limit = first.size + second.size - 1;
    assert!(matches!(
        validate_staged_v1(
            &original_stage,
            &BackupValidationLimits {
                maximum_original_total_bytes: limit,
                ..Default::default()
            }
        ),
        Err(BackupValidationError::Limit(_))
    ));
    assert!(
        validate_staged_v1(
            &original_stage,
            &BackupValidationLimits {
                maximum_original_bytes: first.size - 1,
                ..Default::default()
            }
        )
        .is_err()
    );
    assert!(matches!(
        validate_staged_v1(Path::new("relative-stage"), &Default::default()),
        Err(BackupValidationError::InvalidStage)
    ));
}

#[test]
fn curriculum_manifest_cannot_lose_business_authority_or_accept_broken_tree() {
    let (_tmp,stage)=stage(true);
    std::fs::write(stage.join("manifest.json"),br#"{"format":"math-bank-backup","version":1,"curriculum_version":1}"#).unwrap();
    assert!(validate_staged_v1(&stage,&BackupValidationLimits::default()).is_err());
    execute(&stage,"CREATE TABLE curriculum_nodes(id TEXT PRIMARY KEY,payload TEXT NOT NULL); CREATE TABLE curriculum_bindings(id TEXT PRIMARY KEY,payload TEXT NOT NULL);");
    let db=Connection::open(stage.join("bank.sqlite3")).unwrap();
    for n in math_bank_core::curriculum::seed(){db.execute("INSERT INTO curriculum_nodes VALUES (?,?)",rusqlite::params![n.id,serde_json::to_string(n).unwrap()]).unwrap();}
    drop(db);
    validate_staged_v1(&stage,&BackupValidationLimits::default()).unwrap();
    let db=Connection::open(stage.join("bank.sqlite3")).unwrap();
    db.execute("UPDATE curriculum_nodes SET payload=json_set(payload,'$.parent_id',id) WHERE id='pep:8a'",[]).unwrap();
    drop(db);
    assert!(validate_staged_v1(&stage,&BackupValidationLimits::default()).is_err());
}
