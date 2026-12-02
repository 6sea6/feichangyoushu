//! Native Rust integration only: this does not launch or approve the desktop UI.

use crate::course_files::{NativeCourseValidator, Resource, asset_bytes, resource_path};
use image::ImageEncoder;
use math_bank_core::{
    Workspace, WorkspaceConfig, archive::AbsoluteFile, backup_restore::ValidatedBackup,
    course_import::CourseImports, originals::OriginalMetadata,
};
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::File,
    io::Write,
    path::{Path, PathBuf},
};

fn one_page_pdf() -> Vec<u8> {
    let mut bytes = b"%PDF-1.4\n".to_vec();
    let mut offsets = vec![0];
    for (number, body) in [
        (1, "<< /Type /Catalog /Pages 2 0 R >>"),
        (2, "<< /Type /Pages /Kids [3 0 R] /Count 1 >>"),
        (
            3,
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 300] /Resources << >> /Contents 4 0 R >>",
        ),
        (4, "<< /Length 4 >>\nstream\nq Q\nendstream"),
    ] {
        offsets.push(bytes.len());
        write!(bytes, "{number} 0 obj\n{body}\nendobj\n").unwrap();
    }
    let xref = bytes.len();
    write!(bytes, "xref\n0 5\n0000000000 65535 f \n").unwrap();
    for offset in &offsets[1..] {
        writeln!(bytes, "{offset:010} 00000 n ").unwrap();
    }
    write!(
        bytes,
        "trailer\n<< /Size 5 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n"
    )
    .unwrap();
    bytes
}

fn fixture() -> (Value, BTreeMap<String, Vec<u8>>, Vec<u8>) {
    let rgba = [
        255, 40, 10, 255, 0, 80, 200, 255, 50, 120, 60, 255, 120, 30, 180, 128,
    ];
    let mut png = Vec::new();
    image::codecs::png::PngEncoder::new(&mut png)
        .write_image(&rgba, 2, 2, image::ExtendedColorType::Rgba8)
        .unwrap();
    let mut webp = Vec::new();
    image::codecs::webp::WebPEncoder::new_lossless(&mut webp)
        .write_image(&rgba, 2, 2, image::ExtendedColorType::Rgba8)
        .unwrap();
    let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="30"><rect x="1" y="2" width="10" height="12" fill="#257050"/></svg>"##.to_vec();
    let mut binaries = BTreeMap::new();
    let mut assets = Vec::new();
    let mut figures = Vec::new();
    for (index, (extension, bytes)) in [("svg", svg), ("png", png), ("webp", webp)]
        .into_iter()
        .enumerate()
    {
        let name = format!(
            "assets/{}.{}",
            hex::encode(Sha256::digest(&bytes)),
            extension
        );
        let identity = format!("a{index}");
        assets.push(json!({"id":identity,"file":name,"approved_revision":1}));
        figures.push(json!({"id":format!("f{index}"),"asset_id":identity,"src":format!("/{name}"),"alt":format!("真实{extension}素材")}));
        binaries.insert(name, bytes);
    }
    let pdf = one_page_pdf();
    let original = format!("originals/{}.pdf", hex::encode(Sha256::digest(&pdf)));
    binaries.insert(original.clone(), pdf.clone());
    let manifest = json!({
        "format":"math-bank-course","version":3,
        "course":{"id":"native-roundtrip","title":"原生素材往返合成课程","revision":1},
        "chapters":[{"id":"chapter","title":"章","lessons":[{"id":"lesson","title":"课","sections":[{"id":"section","title":"解答题","question_ids":["question"]}]}]}],
        "questions":[{"id":"question","source_key":"course:native-roundtrip:question","number":"原题号A","pages":[{"id":"page","html":"<p>求 <math xmlns=\"http://www.w3.org/1998/Math/MathML\"><msup><mi>x</mi><mn>2</mn></msup></math> 的值。</p>","figures":figures}],"answer_html":"<p>合成答案</p>","knowledge":["整式"],"difficulty":3}],
        "assets":assets,"originals":[{"id":"original","title":"原始PDF","file":original,"lesson_ids":["lesson"]}],
    });
    (manifest, binaries, pdf)
}

fn write_package(path: &Path, manifest: &Value, binaries: &BTreeMap<String, Vec<u8>>) {
    let mut zip = zip::ZipWriter::new(File::create(path).unwrap());
    zip.start_file("manifest.json", zip::write::SimpleFileOptions::default())
        .unwrap();
    zip.write_all(&serde_json::to_vec(manifest).unwrap())
        .unwrap();
    for (name, bytes) in binaries {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap();
}

fn payloads(config: &WorkspaceConfig) -> BTreeMap<String, Vec<(String, String)>> {
    let connection = Connection::open(config.database_path()).unwrap();
    [
        "questions",
        "datasets",
        "baskets",
        "snapshots",
        "mistakes",
        "jobs",
        "settings",
    ]
    .into_iter()
    .map(|table| {
        let identity = if table == "settings" { "key" } else { "id" };
        let mut query = connection
            .prepare(&format!(
                "SELECT CAST({identity} AS TEXT),payload FROM {table} ORDER BY {identity}"
            ))
            .unwrap();
        let rows = query
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        (table.to_owned(), rows)
    })
    .collect()
}

fn original_record(config: &WorkspaceConfig) -> (String, OriginalMetadata) {
    let connection = Connection::open(config.database_path()).unwrap();
    let raw: String = connection
        .query_row(
            "SELECT payload FROM datasets WHERE id='native-roundtrip'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let dataset: Value = serde_json::from_str(&raw).unwrap();
    (
        raw,
        serde_json::from_value(dataset["originals"][0].clone()).unwrap(),
    )
}

fn assert_managed_bytes(
    workspace: &Workspace,
    binaries: &BTreeMap<String, Vec<u8>>,
    compressed: &[u8],
    original: &OriginalMetadata,
) {
    for (name, expected) in binaries
        .iter()
        .filter(|(name, _)| name.starts_with("assets/"))
    {
        let file_name = name.strip_prefix("assets/").unwrap();
        assert_eq!(
            resource_path(&format!("/workspace/{file_name}")).unwrap(),
            Resource::Workspace {
                name: file_name.into()
            }
        );
        let path = workspace.config().root().join(name);
        let pin = AbsoluteFile::open(&path).unwrap();
        let actual = asset_bytes(pin.reader().unwrap()).unwrap();
        assert_eq!(&actual, expected);
        math_bank_render::validate_workspace_asset(&actual, name).unwrap();
        #[cfg(windows)]
        {
            assert!(std::fs::OpenOptions::new().write(true).open(&path).is_err());
            assert!(std::fs::rename(&path, path.with_extension("replacement")).is_err());
        }
    }
    assert_eq!(
        std::fs::read(workspace.config().root().join(&original.stored_file)).unwrap(),
        compressed
    );
}

#[test]
fn native_course_zip_original_download_and_v1_backup_restore_preserve_every_published_byte_and_personal_payload()
 {
    let temporary = tempfile::tempdir().unwrap();
    let resources = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/pdfium");
    let validator = NativeCourseValidator::new(&resources).unwrap();
    let source_config = WorkspaceConfig::new(temporary.path().join("source-workspace")).unwrap();
    let workspace = Workspace::open(source_config.clone()).unwrap()
        .with_backup_validator(std::sync::Arc::new(NativeCourseValidator::new(&resources).unwrap()));
    let staging = temporary.path().join("course-cache");
    std::fs::create_dir(&staging).unwrap();
    let imports = CourseImports::new(staging).unwrap();
    let (manifest, binaries, pdf) = fixture();
    let course_zip = temporary.path().join("course-v3.zip");
    write_package(&course_zip, &manifest, &binaries);
    let input_before = std::fs::read(&course_zip).unwrap();
    let preview = imports
        .preview(
            &workspace,
            &mut AbsoluteFile::open(&course_zip).unwrap(),
            &validator,
            || false,
        )
        .unwrap();
    assert_eq!(preview["counts"]["new"], 1);
    assert_eq!(workspace.workspace_revision().unwrap(), 0);
    assert_eq!(workspace.metadata().unwrap()["counts"]["questions"], 0);
    assert_eq!(
        std::fs::read_dir(source_config.assets_path())
            .unwrap()
            .count(),
        0
    );
    assert_eq!(
        std::fs::read_dir(source_config.originals_path())
            .unwrap()
            .count(),
        0
    );
    for (name, bytes) in binaries
        .iter()
        .filter(|(name, _)| name.starts_with("assets/"))
    {
        assert_eq!(
            asset_bytes(
                imports
                    .preview_asset(&workspace, preview["preview_id"].as_str().unwrap(), name)
                    .unwrap()
            )
            .unwrap(),
            *bytes
        );
    }
    let applied = imports
        .apply(
            &workspace,
            preview["preview_id"].as_str().unwrap(),
            &[],
            || false,
        )
        .unwrap();
    let identity = applied["question_ids"][0].as_i64().unwrap();
    assert_eq!(
        workspace.question_get(identity).unwrap()["number"],
        "原题号A"
    );
    assert!(
        workspace.question_get(identity).unwrap()["stem_html"]
            .as_str()
            .unwrap()
            .contains("<msup>")
    );
    let (_, original) = original_record(&source_config);
    let compressed = std::fs::read(source_config.root().join(&original.stored_file)).unwrap();
    assert_managed_bytes(&workspace, &binaries, &compressed, &original);

    let output = temporary.path().join("原始资料.pdf");
    std::fs::write(&output, b"previous user output").unwrap();
    workspace
        .original_download("native-roundtrip", "original", &output)
        .unwrap();
    assert_eq!(std::fs::read(&output).unwrap(), pdf);
    workspace
        .original_download("native-roundtrip", "original", &output)
        .unwrap();
    assert_eq!(std::fs::read(&output).unwrap(), pdf);
    let (dataset_raw, _) = original_record(&source_config);
    let fake_file = format!("originals/{}.pdf.gz", "0".repeat(64));
    std::fs::write(source_config.root().join(&fake_file), &compressed).unwrap();
    let mut bad: Value = serde_json::from_str(&dataset_raw).unwrap();
    bad["originals"][0]["sha256"] = "0".repeat(64).into();
    bad["originals"][0]["stored_file"] = fake_file.clone().into();
    let connection = Connection::open(source_config.database_path()).unwrap();
    connection
        .execute(
            "UPDATE datasets SET payload=? WHERE id='native-roundtrip'",
            [bad.to_string()],
        )
        .unwrap();
    std::fs::write(&output, b"keep existing output on bad raw hash").unwrap();
    assert!(
        workspace
            .original_download("native-roundtrip", "original", &output)
            .is_err()
    );
    assert_eq!(
        std::fs::read(&output).unwrap(),
        b"keep existing output on bad raw hash"
    );
    connection
        .execute(
            "UPDATE datasets SET payload=? WHERE id='native-roundtrip'",
            [&dataset_raw],
        )
        .unwrap();
    std::fs::remove_file(source_config.root().join(fake_file)).unwrap();
    drop(connection);

    let current = workspace.question_get(identity).unwrap();
    workspace
        .question_update(
            identity,
            current["revision"].as_i64().unwrap(),
            json!({"notes":"个人笔记保持"}).as_object().unwrap().clone(),
        )
        .unwrap();
    let connection = Connection::open(source_config.database_path()).unwrap();
    let raw: String = connection
        .query_row(
            "SELECT payload FROM questions WHERE id=?",
            [identity],
            |row| row.get(0),
        )
        .unwrap();
    let mut question: Value = serde_json::from_str(&raw).unwrap();
    question["future_private"] = json!({"null":null,"text":"未知题目字段"});
    connection
        .execute(
            "UPDATE questions SET payload=? WHERE id=?",
            params![question.to_string(), identity],
        )
        .unwrap();
    let mut dataset: Value = serde_json::from_str(&dataset_raw).unwrap();
    dataset["future_private"] = json!(["课程未知字段", null]);
    dataset["originals"][0]["future"] = true.into();
    connection
        .execute(
            "UPDATE datasets SET payload=? WHERE id='native-roundtrip'",
            [dataset.to_string()],
        )
        .unwrap();
    connection
        .execute(
            "INSERT INTO settings(key,payload) VALUES('future-settings',?)",
            [r#"{"unknown":18446744073709551616,"tiny":1e-400,"negative_zero":-0.0}"#],
        )
        .unwrap();
    drop(connection);
    let basket = workspace
        .basket_create(&json!({"name":"个人题篮","question_ids":[identity]}))
        .unwrap();
    // Historical data is a backup fixture, never created through a retired API.
    let connection=Connection::open(source_config.database_path()).unwrap();
    connection.execute("INSERT INTO snapshots(id,basket_id,payload) VALUES(77,?,?)",rusqlite::params![basket["id"].as_i64().unwrap(),json!({"basket_id":basket["id"],"questions":workspace.basket_questions(basket["id"].as_i64().unwrap()).unwrap(),"settings":basket["settings"]}).to_string()]).unwrap();
    let snapshot=json!({"id":77});drop(connection);
    let mistake = workspace
        .mistake_create(&json!({"question_id":identity,"notes":"错题笔记"}))
        .unwrap();
    workspace
        .mistake_review_append(
            mistake["id"].as_i64().unwrap(),
            &json!({"note":"个人复习记录","status":"已掌握"}),
        )
        .unwrap();
    let connection = Connection::open(source_config.database_path()).unwrap();
    for (table, id) in [
        ("baskets", basket["id"].as_i64().unwrap()),
        ("snapshots", snapshot["id"].as_i64().unwrap()),
        ("mistakes", mistake["id"].as_i64().unwrap()),
    ] {
        let raw: String = connection
            .query_row(
                &format!("SELECT payload FROM {table} WHERE id=?"),
                [id],
                |row| row.get(0),
            )
            .unwrap();
        let mut record: Value = serde_json::from_str(&raw).unwrap();
        record["future_personal"] = json!({"keep":[null,"个人未知字段"]});
        connection
            .execute(
                &format!("UPDATE {table} SET payload=? WHERE id=?"),
                params![record.to_string(), id],
            )
            .unwrap();
    }
    drop(connection);
    let before = payloads(&source_config);
    let mut bad_binaries = binaries.clone();
    let asset_name = bad_binaries
        .keys()
        .find(|name| name.ends_with(".png"))
        .unwrap()
        .clone();
    bad_binaries.insert(asset_name, b"bad bytes under approved hash".to_vec());
    let bad_zip = temporary.path().join("bad-hash-course.zip");
    write_package(&bad_zip, &manifest, &bad_binaries);
    assert!(
        imports
            .preview(
                &workspace,
                &mut AbsoluteFile::open(bad_zip).unwrap(),
                &validator,
                || false
            )
            .is_err()
    );
    assert_eq!(payloads(&source_config), before);
    assert_managed_bytes(&workspace, &binaries, &compressed, &original);

    let backup_zip = temporary.path().join("backup-v1.zip");
    workspace.backup_create(&backup_zip, || false).unwrap();
    let restore_staging = temporary.path().join("backup-cache");
    std::fs::create_dir(&restore_staging).unwrap();
    let backup = ValidatedBackup::open(
        &mut AbsoluteFile::open(backup_zip).unwrap(),
        &restore_staging,
        &validator,
        || false,
    )
    .unwrap();
    assert!(backup.summary().restore_ready);
    assert_eq!(backup.binary_counts(), (3, 1));
    let restored_config =
        WorkspaceConfig::new(temporary.path().join("restored-workspace")).unwrap();
    let restored = Workspace::open(restored_config.clone()).unwrap();
    restored.backup_restore(&backup, || false).unwrap();
    assert_eq!(payloads(&restored_config), before);
    assert_eq!(
        restored.question_get(identity).unwrap()["notes"],
        "个人笔记保持"
    );
    assert_eq!(
        restored.basket_get(basket["id"].as_i64().unwrap()).unwrap()["future_personal"]["keep"][1],
        "个人未知字段"
    );
    assert_eq!(
        restored
            .mistake_get(mistake["id"].as_i64().unwrap())
            .unwrap()["review_records"][0]["note"],
        "个人复习记录"
    );
    assert_managed_bytes(&restored, &binaries, &compressed, &original);
    restored
        .original_download("native-roundtrip", "original", &output)
        .unwrap();
    assert_eq!(std::fs::read(&output).unwrap(), pdf);
    assert_eq!(std::fs::read(course_zip).unwrap(), input_before);
}
