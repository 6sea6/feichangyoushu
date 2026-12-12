use math_bank_core::{
    CoreError, QuestionFilter, Workspace, WorkspaceConfig,
    archive::AbsoluteFile,
    course_import::CourseImports,
    course_package::{CourseBinaryValidator, ValidatedCoursePackage},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
};

// Structural fixture validators only. The desktop command uses its real native
// image/PDF validator for the ZIP before publishing it.
struct Validator;
impl math_bank_core::backup_restore::BackupBinaryValidator for Validator {
    fn validate_asset(&self, path: &str, file: File) -> Result<(), CoreError> {
        CourseBinaryValidator::validate_asset(self, path, file)
    }
    fn validate_original(&self, path: &str, file: File) -> Result<(), CoreError> {
        CourseBinaryValidator::validate_original(self, path, file)
    }
}
impl CourseBinaryValidator for Validator {
    fn validate_asset(&self, _: &str, mut file: File) -> Result<(), CoreError> {
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        assert!(bytes.starts_with(b"<svg"));
        Ok(())
    }
    fn validate_original(&self, _: &str, mut file: File) -> Result<(), CoreError> {
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        assert!(bytes.starts_with(b"%PDF-"));
        Ok(())
    }
}
fn workspace(path: &Path) -> Workspace {
    Workspace::open(WorkspaceConfig::new(path.to_path_buf()).unwrap()).unwrap().with_backup_validator(std::sync::Arc::new(Validator))
}
fn import(imports: &CourseImports, workspace: &Workspace, path: &Path) -> Value {
    let preview = imports
        .preview(
            workspace,
            &mut AbsoluteFile::open(path).unwrap(),
            &Validator,
            || false,
        )
        .unwrap();
    let adopt = preview["changes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["kind"] == "conflict")
        .map(|c| c["key"].as_str().unwrap().into())
        .collect::<Vec<_>>();
    imports
        .apply(
            workspace,
            preview["preview_id"].as_str().unwrap(),
            &adopt,
            || false,
        )
        .unwrap()
}
fn original_pdf() -> Vec<u8> {
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>",
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] /Contents 4 0 R >>",
        "<< /Length 0 >>\nstream\n\nendstream",
    ];
    let mut bytes = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (index, object) in objects.iter().enumerate() {
        offsets.push(bytes.len());
        write!(bytes, "{} 0 obj\n{}\nendobj\n", index + 1, object).unwrap();
    }
    let xref = bytes.len();
    write!(bytes, "xref\n0 5\n0000000000 65535 f \n").unwrap();
    for offset in offsets {
        writeln!(bytes, "{offset:010} 00000 n ").unwrap();
    }
    write!(
        bytes,
        "trailer\n<< /Size 5 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n"
    )
    .unwrap();
    bytes
}
fn fixture(path: &Path, course: &str, with_original: bool) {
    fixture_with_path(path, course, with_original, None)
}
fn fixture_with_path(path: &Path, course: &str, with_original: bool, catalog_path: Option<Value>) {
    let svg=b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"10\" height=\"10\"><path d=\"M0 0L10 10\"/></svg>";
    let file = format!("assets/{}.svg", hex::encode(Sha256::digest(svg)));
    let pdf = original_pdf();
    let original = format!("originals/{}.pdf", hex::encode(Sha256::digest(&pdf)));
    let mut manifest = json!({"format":"math-bank-course","version":3,"course":{"id":course,"title":format!("资料 {course}"),"revision":1},
        "chapters":[{"id":"ch","title":"章","lessons":[{"id":"lesson","title":"课时","sections":[{"id":"section","title":"解答题","question_ids":["q"]}]}]}],
        "questions":[{"id":"q","source_key":format!("course:{course}:q"),"number":"7","pages":[{"id":"p","html":"<p>合成正文</p>","layout":"right","figures":[{"id":"f","asset_id":"asset","src":format!("/{file}")}]}],
            "answer_html":"<p>合成答案</p>","knowledge":["整式"],"methods":["化简"],"difficulty":3,
            "print_layout":{"figures":[{"id":"f","role":"diagram","width_mm":30}]}}],
        "assets":[{"id":"asset","file":file,"approved_revision":1}],"originals":[]});
    if with_original {
        manifest["questions"][0]["score"] = json!(6.5);
        manifest["originals"] =
            json!([{"id":"pdf","title":"原始资料","file":original,"lesson_ids":["lesson"]}]);
    }
    if let Some(path) = catalog_path {
        manifest["course"]["catalog"] = json!({"source":{"id":course,"title":course},"paths":{"section":path}});
    }
    let mut zip = zip::ZipWriter::new(File::create(path).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    zip.start_file("manifest.json", options).unwrap();
    zip.write_all(serde_json::to_string(&manifest).unwrap().as_bytes())
        .unwrap();
    zip.start_file(&file, options).unwrap();
    zip.write_all(svg).unwrap();
    if with_original {
        zip.start_file(&original, options).unwrap();
        zip.write_all(&pdf).unwrap();
    }
    zip.finish().unwrap();
}

#[test]
fn historical_and_explicit_terms_round_trip_with_baskets_and_repeat_lesson_ids() {
    use math_bank_core::{backup_restore::ValidatedBackup, export_input::{ExportFormat, ExportRequest, ExportSource}};
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let bank = workspace(&root.join("bank"));
    std::fs::create_dir(root.join("cache")).unwrap();
    let imports = CourseImports::new(root.join("cache")).unwrap();
    let legacy = json!([
        {"id":"math-weekend-and-lesson-practice-20261012:weekend-homework","kind":"course","title":"周末作业"},
        {"id":"chapter","kind":"chapter","title":"章"},{"id":"lesson","kind":"lesson","title":"周测"},
        {"id":"section","kind":"section","title":"解答题"}
    ]);
    let mut future = legacy.clone();
    future.as_array_mut().unwrap().insert(0, json!({"id":"future","kind":"term","title":"下一学期"}));
    let mut unrelated = legacy.clone();
    unrelated[0]["id"] = json!("independent-category");
    let mut ids = Vec::new();
    for (course, path) in [("old", &legacy), ("new", &future), ("unrelated", &unrelated)] {
        let file = root.join(format!("{course}.zip"));
        fixture_with_path(&file, course, false, Some(path.clone()));
        let id = import(&imports, &bank, &file)["question_ids"][0].as_i64().unwrap();
        ids.push(id);
        assert_eq!(&bank.question_get(id).unwrap()["catalog_path"], path);
    }
    let tree = bank.catalog_ui_get().unwrap();
    let roots = tree["sources"].as_array().unwrap();
    assert_eq!(roots.len(), 3);
    for (id, title) in ids.iter().zip(["2026～2027八上","下一学期","周末作业"]) {
        assert!(roots.iter().any(|n| n["title"] == title && n["question_ids"] == json!([id])));
    }
    let select = ExportRequest { source: ExportSource::Catalog { question_ids: ids[..2].to_vec() },
        format: ExportFormat::Docx, teacher: false, settings: None, title: None };
    let output = bank.export_input(&select).unwrap();
    assert_eq!(output.download_files().len(), 2);
    let basket = bank.basket_create(&json!({"name":"跨学期组卷","question_ids":ids})).unwrap();
    let saved_basket = basket["id"].as_i64().unwrap();
    let basket_input = bank.export_input(&ExportRequest { source: ExportSource::Basket { basket_id: saved_basket, draft: None }, ..select }).unwrap();
    assert_eq!(basket_input.download_files().len(), 1);
    let archive = root.join("library.zip");
    bank.library_export(&archive, &Validator, || false).unwrap();
    let copied = workspace(&root.join("library-copy"));
    import(&imports, &copied, &archive);
    let copied_tree = copied.catalog_ui_get().unwrap();
    let titles = |value: &Value| value["sources"].as_array().unwrap().iter().map(|n| n["title"].as_str().unwrap().to_owned()).collect::<std::collections::BTreeSet<_>>();
    assert_eq!(titles(&tree), titles(&copied_tree));
    let backup = root.join("backup.zip");
    bank.backup_create(&backup, || false).unwrap();
    let valid = ValidatedBackup::open(&mut AbsoluteFile::open(backup).unwrap(), root, &Validator, || false).unwrap();
    let restored = workspace(&root.join("restored"));
    restored.backup_restore(&valid, || false).unwrap();
    assert_eq!(restored.catalog_ui_get().unwrap(), tree);
    assert_eq!(restored.basket_get(saved_basket).unwrap()["question_ids"], json!(ids));
}

#[test]
fn all_courses_edits_assets_originals_and_uncatalogued_questions_round_trip_without_duplicates() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let source = workspace(&root.join("source"));
    std::fs::create_dir(root.join("cache")).unwrap();
    let imports = CourseImports::new(root.join("cache")).unwrap();
    fixture(&root.join("a.zip"), "course-a", true);
    fixture(&root.join("b.zip"), "course-b", false);
    let first = import(&imports, &source, &root.join("a.zip"));
    import(&imports, &source, &root.join("b.zip"));
    let id = first["question_ids"][0].as_i64().unwrap();
    source.question_update(id,1,json!({"stem_html":"<p>本地修改正文</p>","notes":"本地备注","answer_html":"<p>修改答案</p>"}).as_object().unwrap().clone()).unwrap();
    source.question_insert(json!({"source_key":"manual:loose","stem_html":"<p>无目录题目</p>","plain_text":"无目录题目","group":"","chapter":"","lesson":"","revision":1,"knowledge":[],"methods":[],"difficulty":3,"notes":"【网页模型分类】【题型：填空题】"})).unwrap();
    let before = source.workspace_revision().unwrap();
    let report = source
        .library_export(&root.join("全部题库.zip"), &Validator, || false)
        .unwrap();
    assert_eq!(report["count"], 3);
    assert_eq!(report["assets"], 1);
    assert_eq!(report["originals"], 1);
    assert_eq!(source.workspace_revision().unwrap(), before);
    if let Ok(output) = std::env::var("MATH_BANK_LIBRARY_EXPORT_FIXTURE") {
        assert!(Path::new(&output).is_absolute());
        std::fs::copy(root.join("全部题库.zip"), output).unwrap();
    }
    let mut input = AbsoluteFile::open(root.join("全部题库.zip")).unwrap();
    let checked =
        ValidatedCoursePackage::open(&mut input, &root.join("cache"), &Validator, || false)
            .unwrap();
    assert!(
        checked.manifest()["questions"]
            .as_array()
            .unwrap()
            .iter()
            .all(|q| q.get("title").is_none())
    );
    let scores = checked.manifest()["questions"].as_array().unwrap().iter()
        .filter_map(|q| q.get("score")).collect::<Vec<_>>();
    assert_eq!(scores, vec![&json!(6.5)]);
    for invalid in [json!("5"), json!(true), json!(-0.5), json!(1001)] {
        let mut bad = checked.manifest().clone();
        bad["questions"][0]["score"] = invalid;
        assert!(math_bank_core::course_validation::validate_manifest_structure(&bad).is_err());
    }
    let mut bad = checked.manifest().clone();
    bad["questions"][0]["current_content"]["title"] = "禁止恢复标题".into();
    assert!(math_bank_core::course_validation::validate_manifest_structure(&bad).is_err());
    let mut bad = checked.manifest().clone();
    bad["questions"][1]["source_key"] = bad["questions"][0]["source_key"].clone();
    assert!(math_bank_core::course_validation::validate_manifest_structure(&bad).is_err());
    let mut bad = checked.manifest().clone();
    bad["questions"][0]["current_content"]["stem_html"] =
        format!("<img src=\"/assets/{}.svg\">", "0".repeat(64)).into();
    assert!(math_bank_core::course_validation::validate_manifest_structure(&bad).is_err());
    let target = workspace(&root.join("target"));
    let saved = import(&imports, &target, &root.join("全部题库.zip"));
    assert_eq!(saved["new"], 3);
    let saved_scores: Vec<_> = saved["question_ids"].as_array().unwrap().iter().map(|id|
        target.question_get(id.as_i64().unwrap()).unwrap()).filter_map(|q| q["score"].as_f64()).collect();
    assert_eq!(saved_scores, [6.5]);
    let questions = target
        .questions_list(&QuestionFilter::default())
        .unwrap()
        .items;
    let edited = questions
        .iter()
        .find(|q| q["source_key"] == "course:course-a:q")
        .unwrap();
    let edited = target.question_get(edited["id"].as_i64().unwrap()).unwrap();
    assert_eq!(edited["pages"][0]["html"], "<p>本地修改正文</p>");
    assert_eq!(edited["notes"], ""); // Personal notes belong to backups.
    assert_eq!(edited["answer_html"], "<p>修改答案</p>");
    assert_eq!(edited["body_edited"],false);
    assert_eq!(edited["content_version"],3);
    assert_eq!(target.question_get(questions.iter().find(|q|q["source_key"]=="manual:loose").unwrap()["id"].as_i64().unwrap()).unwrap()["question_type"],"填空题");
    assert_eq!(edited["catalog_path"][0]["title"], "资料 course-a");
    let original = questions
        .iter()
        .find(|q| q["source_key"] == "course:course-b:q")
        .unwrap();
    let original = target
        .question_get(original["id"].as_i64().unwrap())
        .unwrap();
    assert_eq!(
        original["pages"],
        math_bank_core::course_merge::compatibility_pages(
            original["course_layout"].as_array().unwrap()
        )
        .unwrap()
    );
    let repeated = import(&imports, &target, &root.join("全部题库.zip"));
    assert_eq!(repeated["new"], 0);
    assert_eq!(repeated["updated"], 0);
    let same_library = import(&imports, &source, &root.join("全部题库.zip"));
    assert_eq!(same_library["new"], 0);
    assert_eq!(source.question_get(id).unwrap()["notes"],"本地备注");
    let original_id=questions.iter().find(|q|q["source_key"]=="course:course-b:q").unwrap()["id"].as_i64().unwrap();
    assert_eq!(source.question_get(original_id).unwrap()["course_layout"][0]["figures"][0]["asset_id"],"asset");
    target
        .library_export(&root.join("再次导出.zip"), &Validator, || false)
        .unwrap();
    let again = import(&imports, &target, &root.join("再次导出.zip"));
    assert_eq!(again["new"], 0);
    assert_eq!(again["updated"],0);
    assert_eq!(again["kept_local"],0);
    assert_eq!(target.metadata().unwrap()["counts"]["questions"], 3);
    let originals = target.catalog_get().unwrap().to_string();
    assert!(originals.contains("原始资料"));
}

#[test]
fn empty_cancelled_and_failed_exports_leave_existing_destination_untouched() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let source = workspace(&root.join("source"));
    let target = root.join("existing.zip");
    std::fs::write(&target, b"keep-existing").unwrap();
    assert!(
        source
            .library_export(&target, &Validator, || false)
            .is_err()
    );
    source.question_insert(json!({"source_key":"manual:test","stem_html":"<p>正文</p>","plain_text":"正文","revision":1})).unwrap();
    assert!(matches!(
        source.library_export(&target, &Validator, || true),
        Err(CoreError::Cancelled)
    ));
    let mut checks = 0;
    assert!(matches!(
        source.library_export(&target, &Validator, || {
            checks += 1;
            checks >= 3
        }),
        Err(CoreError::Cancelled)
    ));
    assert_eq!(std::fs::read(&target).unwrap(), b"keep-existing");
    source.question_insert(json!({"source_key":"manual:bad","stem_html":format!("<img src=\"/assets/{}.svg\">","0".repeat(64)),"plain_text":"","revision":1})).unwrap();
    assert!(
        source
            .library_export(&target, &Validator, || false)
            .is_err()
    );
    assert_eq!(std::fs::read(&target).unwrap(), b"keep-existing");
}

#[test]
fn streamed_original_hash_failure_preserves_existing_export_and_database() {
    let temp=tempfile::tempdir().unwrap();
    let root=temp.path();
    let source=workspace(&root.join("source"));
    let staging=root.join("staging");std::fs::create_dir(&staging).unwrap();
    let imports=CourseImports::new(&staging).unwrap();
    let package=root.join("with-original.zip");fixture(&package,"stream-check",true);
    let saved=import(&imports,&source,&package);
    let id=saved["question_ids"][0].as_i64().unwrap();let before=source.question_get(id).unwrap();
    let original=original_pdf();
    let name=format!("{}.pdf.gz",hex::encode(Sha256::digest(&original)));
    let mut altered=original.clone();altered[10]^=1;
    let mut encoder=flate2::write::GzEncoder::new(Vec::new(),flate2::Compression::default());
    encoder.write_all(&altered).unwrap();
    std::fs::write(source.config().originals_path().join(name),encoder.finish().unwrap()).unwrap();
    let target=root.join("keep.zip");std::fs::write(&target,b"previous export").unwrap();
    assert!(source.library_export(&target,&Validator,||false).is_err());
    assert_eq!(std::fs::read(&target).unwrap(),b"previous export");
    assert_eq!(source.question_get(id).unwrap(),before);
}

#[test]
fn final_package_validation_rejects_invalid_content_and_binary_before_publication() {
    struct RejectBinary;
    impl CourseBinaryValidator for RejectBinary {
        fn validate_asset(&self, _: &str, _: File) -> Result<(), CoreError> {
            Err(CoreError::InvalidInput("native asset rejected".into()))
        }
        fn validate_original(&self, _: &str, _: File) -> Result<(), CoreError> {
            Err(CoreError::InvalidInput("native original rejected".into()))
        }
    }
    let temp=tempfile::tempdir().unwrap();
    let source=workspace(&temp.path().join("source"));
    let staging=temp.path().join("staging");std::fs::create_dir(&staging).unwrap();
    let imports=CourseImports::new(&staging).unwrap();
    let package=temp.path().join("valid.zip");fixture(&package,"final-check",false);
    let saved=import(&imports,&source,&package);
    let id=saved["question_ids"][0].as_i64().unwrap();let before=source.question_get(id).unwrap();
    let target=temp.path().join("keep.zip");std::fs::write(&target,b"previous export").unwrap();
    for html in ["<script>bad()</script>","<img src=\"/../outside.svg\">"] {
        assert!(source.library_export_with_pages(&target,&Validator,||false,&mut |_| {
            Ok(json!({"pages":[{"id":"p","layout":"authored","html":html}]}))
        }).is_err());
        assert_eq!(std::fs::read(&target).unwrap(),b"previous export");
    }
    let error=source.library_export(&target,&RejectBinary,||false).unwrap_err();
    assert!(error.to_string().contains("native asset rejected"));
    assert_eq!(std::fs::read(&target).unwrap(),b"previous export");
    assert_eq!(source.question_get(id).unwrap(),before);
}

#[test]
fn single_course_export_preserves_course_identity_edits_and_originals() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let source = workspace(&root.join("source"));
    let staging = root.join("cache");
    std::fs::create_dir(&staging).unwrap();
    let imports = CourseImports::new(&staging).unwrap();
    fixture(&root.join("a.zip"), "course-a", true);
    fixture(&root.join("b.zip"), "course-b", false);
    let saved_a = import(&imports, &source, &root.join("a.zip"));
    import(&imports, &source, &root.join("b.zip"));
    let qid = saved_a["question_ids"][0].as_i64().unwrap();
    source
        .question_update(
            qid,
            1,
            json!({"stem_html": "<p>单课修订正文</p>", "answer_html": "<p>单课答案</p>"})
                .as_object()
                .unwrap()
                .clone(),
        )
        .unwrap();

    let exported = root.join("course-a.zip");
    let report = source
        .course_export("course-a", &exported, &Validator, || false)
        .unwrap();
    assert_eq!(report["count"], 1);
    assert_eq!(report["originals"], 1);
    assert!(source.course_export("missing-course", &exported, &Validator, || false).is_err());

    let target = workspace(&root.join("target"));
    let imported = import(&imports, &target, &exported);
    assert_eq!(imported["new"], 1);
    let target_qid = imported["question_ids"][0].as_i64().unwrap();
    let record = target.question_get(target_qid).unwrap();
    assert_eq!(record["course_id"], "course-a");
    assert_eq!(record["pages"][0]["html"], "<p>单课修订正文</p>");
    assert_eq!(record["answer_html"], "<p>单课答案</p>");
    assert_eq!(target.catalog_get().unwrap()["sources"][0]["title"], "资料 course-a");
}
