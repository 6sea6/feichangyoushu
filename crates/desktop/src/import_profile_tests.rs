//! Opt-in diagnostic against an isolated snapshot, never the user's workspace.
#[test]
#[ignore = "requires isolated compact-db before and after backups"]
fn verify_compact_backups() {
    use math_bank_core::{
        Workspace, WorkspaceConfig, archive::AbsoluteFile, backup_restore::ValidatedBackup,
    };
    let root = std::path::PathBuf::from(std::env::var_os("MATH_BANK_COMPACT_QA").unwrap());
    assert!(root.is_absolute());
    let resources = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/pdfium");
    let validator =
        std::sync::Arc::new(crate::course_files::NativeCourseValidator::new(&resources).unwrap());
    let cache = tempfile::tempdir_in(&root).unwrap();
    let db = rusqlite::Connection::open_with_flags(
        root.join("base/bank.sqlite3"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    let mut query = db
        .prepare("SELECT id,payload FROM questions ORDER BY id")
        .unwrap();
    let mut baseline = vec![];
    for name in ["old", "new"] {
        let checked = ValidatedBackup::open(
            &mut AbsoluteFile::open(root.join(format!("{name}.zip"))).unwrap(),
            cache.path(),
            validator.as_ref(),
            || false,
        )
        .unwrap();
        let ws = Workspace::open(WorkspaceConfig::new(cache.path().join(name)).unwrap())
            .unwrap()
            .with_backup_validator(validator.clone());
        ws.backup_restore(&checked, || false).unwrap();
        let mut count = 0;
        let mut recommendations = vec![];
        let mut states = [0, 0];
        for row in query
            .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))
            .unwrap()
        {
            let (id, payload) = row.unwrap();
            let mut expected: serde_json::Value = serde_json::from_str(&payload).unwrap();
            expected["id"] = id.into();
            assert_eq!(ws.question_get(id).unwrap(), expected);
            let info = ws.retrieval_question(id).unwrap();
            for (i, key) in ["profile", "draft"].iter().enumerate() {
                if info[*key].is_object() {
                    states[i] += 1;
                    assert_ne!(info[*key]["state"], "stale");
                }
            }
            if count % 200 == 0 {
                recommendations.push(ws.recommendations_list(id, 12).unwrap());
            }
            count += 1;
        }
        println!(
            "{name}: {count} records {states:?}, {} recommendations",
            recommendations.len()
        );
        assert_eq!(count, 2160);
        if name == "old" {
            baseline = recommendations;
        } else {
            assert_eq!(baseline, recommendations);
        }
    }
}

#[test]
#[ignore = "requires an explicit isolated snapshot and package"]
fn preview_exported_package_with_persisted_progress(){
    use math_bank_core::{Workspace,WorkspaceConfig,archive::AbsoluteFile,course_import::CourseImports};
    use serde_json::json;
    use std::{path::PathBuf,time::Instant};
    let root=PathBuf::from(std::env::var_os("MATH_BANK_PREVIEW_LOCK_ROOT").expect("isolated QA root"));
    assert!(root.is_absolute()&&root.ends_with("qa/import-preview-lock-20261027"));
    let package=PathBuf::from(std::env::var_os("MATH_BANK_PREVIEW_LOCK_PACKAGE").expect("package"));
    let resources=PathBuf::from(std::env::var_os("MATH_BANK_PREVIEW_LOCK_RESOURCES").expect("resources"));
    let workspace_root=root.join("snapshot/workspace");assert!(workspace_root.join("bank.sqlite3").is_file());
    let workspace=Workspace::open(WorkspaceConfig::new(workspace_root).unwrap()).unwrap();
    let staging=tempfile::tempdir_in(&root).unwrap();let imports=CourseImports::new(staging.path()).unwrap();
    let validator=crate::course_files::NativeCourseValidator::new(&resources.join("pdfium")).unwrap();
    let before=workspace.workspace_revision().unwrap();
    let before_counts=workspace.metadata().unwrap()["counts"].clone();
    let task=workspace.task_create("package_preview",json!({})).unwrap();let id=task["task_id"].as_str().unwrap();
    let start=Instant::now();let mut stages=Vec::new();let(mut last,mut previous)=(Instant::now(),0);
    let report=imports.preview_with_progress(&workspace,&mut AbsoluteFile::open(&package).unwrap(),&validator,||false,&mut|stage,percent|{
        if percent!=previous||last.elapsed().as_millis()>=150 {
            // Use the real persistent progress writer, as Tasks::stage does.
            workspace.task_update(id,"running",stage,percent,true,None).unwrap();
            stages.push(json!({"seconds":start.elapsed().as_secs_f64(),"stage":stage,"progress":percent}));
            previous=percent;last=Instant::now();
        }
    }).unwrap();
    let seconds=start.elapsed().as_secs_f64();
    assert_eq!(report["counts"]["new"],0);
    assert_eq!(workspace.workspace_revision().unwrap(),before);
    assert_eq!(workspace.metadata().unwrap()["counts"],before_counts);
    assert!(stages.iter().any(|stage|stage["progress"]==75));
    assert!(stages.windows(2).all(|pair|pair[0]["progress"].as_u64()<=pair[1]["progress"].as_u64()));
    workspace.task_update(id,"succeeded","预览完成",100,false,None).unwrap();
    imports.cancel(report["preview_id"].as_str().unwrap()).unwrap();
    std::fs::write(root.join("actual-preview.json"),serde_json::to_vec_pretty(&json!({"package":package,"seconds":seconds,"counts":report["counts"],"stages":stages,"workspace_revision_unchanged":true,"metadata_counts_unchanged":true,"persisted_progress":true,"native_image_pdf_validation":true,"scope":"isolated SQLite snapshot; preview only; no apply"})).unwrap()).unwrap();
    println!("Actual package preview completed in {seconds:.3}s: {}",report["counts"]);
}

#[test]
#[ignore="requires an explicit isolated pre-upgrade backup"]
fn restore_preupgrade_snapshot(){
    use math_bank_core::{Workspace,WorkspaceConfig,archive::AbsoluteFile,backup_restore::ValidatedBackup};
    use std::{path::PathBuf,io::Read};
    let root=PathBuf::from(std::env::var_os("MATH_BANK_V3_QA_ROOT").expect("explicit QA root"));
    assert!(root.is_absolute()&&root.ends_with("qa/library-v3-20261027"));
    let backup=PathBuf::from(std::env::var_os("MATH_BANK_SOURCE_BACKUP").expect("pre-upgrade QA backup"));assert!(backup.starts_with(&root));
    let resources=PathBuf::from(std::env::var_os("MATH_BANK_V3_QA_RESOURCES").expect("resources"));
    let cache=tempfile::tempdir_in(&root).unwrap();
    let validator=crate::course_files::NativeCourseValidator::new(&resources.join("pdfium")).unwrap();
    let checked=ValidatedBackup::open(&mut AbsoluteFile::open(&backup).unwrap(),cache.path(),&validator,||false).unwrap();
    let restored=Workspace::open(WorkspaceConfig::new(root.join("reviewed-source/workspace")).unwrap()).unwrap().with_backup_validator(std::sync::Arc::new(crate::course_files::NativeCourseValidator::new(&resources.join("pdfium")).unwrap()));
    restored.backup_restore(&checked,||false).unwrap();
    let mut archive=zip::ZipArchive::new(std::fs::File::open(&backup).unwrap()).unwrap();let mut bytes=vec![];archive.by_name("bank.sqlite3").unwrap().read_to_end(&mut bytes).unwrap();
    let sqlite=cache.path().join("reference.sqlite3");std::fs::write(&sqlite,bytes).unwrap();let db=rusqlite::Connection::open(sqlite).unwrap();
    let mut query=db.prepare("SELECT id,payload FROM questions ORDER BY id").unwrap();let mut count=0;
    for row in query.query_map([],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,String>(1)?))).unwrap(){let(id,payload)=row.unwrap();let mut expected:serde_json::Value=serde_json::from_str(&payload).unwrap();expected["id"]=id.into();assert_eq!(restored.question_get(id).unwrap(),expected);count+=1;}
    assert_eq!(count,1288);
    let copied=rusqlite::Connection::open(restored.config().database_path()).unwrap();
    for table in ["baskets","snapshots","mistakes","settings"] {
        let sql=format!("SELECT * FROM {table} ORDER BY rowid");
        fn rows(db:&rusqlite::Connection,sql:&str)->Vec<Vec<rusqlite::types::Value>>{let mut q=db.prepare(sql).unwrap();let n=q.column_count();let rows=q.query_map([],|r|(0..n).map(|i|r.get(i)).collect::<Result<Vec<_>,_>>()).unwrap().map(Result::unwrap).collect();rows}
        assert_eq!(rows(&db,&sql),rows(&copied,&sql));
    }
    std::fs::write(root.join("source-restore-proof.json"),serde_json::to_vec_pretty(&serde_json::json!({"questions":count,"all_payloads_equal":true,"personal_tables_equal":true,"native_image_and_pdf_validation":true,"source_backup":backup})).unwrap()).unwrap();
}

#[test]
#[ignore = "requires a fully migrated isolated v3 snapshot"]
fn verify_v3_backup_restore(){
    use math_bank_core::{Workspace,WorkspaceConfig,archive::AbsoluteFile,backup_restore::ValidatedBackup};
    use std::path::PathBuf;
    let root=PathBuf::from(std::env::var_os("MATH_BANK_V3_QA_ROOT").expect("explicit QA root"));
    assert!(root.is_absolute()&&root.ends_with("qa/library-v3-20261027"));
    let resources=PathBuf::from(std::env::var_os("MATH_BANK_V3_QA_RESOURCES").expect("resources"));
    let source=Workspace::open(WorkspaceConfig::new(root.join("staging-final/workspace")).unwrap()).unwrap().with_backup_validator(std::sync::Arc::new(crate::course_files::NativeCourseValidator::new(&resources.join("pdfium")).unwrap()));
    let path=root.join("v3-complete-backup.zip");source.backup_create(&path,||false).unwrap();
    let cache=tempfile::tempdir_in(&root).unwrap();
    let validator=crate::course_files::NativeCourseValidator::new(&resources.join("pdfium")).unwrap();
    let checked=ValidatedBackup::open(&mut AbsoluteFile::open(&path).unwrap(),cache.path(),&validator,||false).unwrap();
    let restored=Workspace::open(WorkspaceConfig::new(root.join("restored/workspace")).unwrap()).unwrap().with_backup_validator(std::sync::Arc::new(crate::course_files::NativeCourseValidator::new(&resources.join("pdfium")).unwrap()));
    restored.backup_restore(&checked,||false).unwrap();
    let db=rusqlite::Connection::open(source.config().database_path()).unwrap();
    let mut query=db.prepare("SELECT id FROM questions ORDER BY id").unwrap();
    let ids=query.query_map([],|r|r.get::<_,i64>(0)).unwrap().map(Result::unwrap).collect::<Vec<_>>();
    assert_eq!(ids.len(),1288);
    for id in &ids{assert_eq!(source.question_get(*id).unwrap(),restored.question_get(*id).unwrap());}
    for table in ["baskets","snapshots","mistakes","settings"] {
        let copied=rusqlite::Connection::open(restored.config().database_path()).unwrap();
        let sql=format!("SELECT * FROM {table} ORDER BY rowid");
        fn rows(db:&rusqlite::Connection,sql:&str)->Vec<Vec<rusqlite::types::Value>> {
            let mut q=db.prepare(sql).unwrap();let n=q.column_count();q.query_map([],|r|(0..n).map(|i|r.get(i)).collect::<Result<Vec<_>,_>>()).unwrap().map(Result::unwrap).collect()
        }
        assert_eq!(rows(&db,&sql),rows(&copied,&sql));
    }
    std::fs::write(root.join("backup-restore-proof.json"),serde_json::to_vec_pretty(&serde_json::json!({"questions":ids.len(),"all_question_payloads_equal":true,"personal_tables_equal":true,"native_image_and_pdf_validation":true,"backup":path})).unwrap()).unwrap();
}

#[test]
#[ignore = "requires an explicit QA snapshot and package paths"]
fn profile_actual_import() {
    use math_bank_core::{Workspace,WorkspaceConfig,archive::AbsoluteFile,course_import::CourseImports,course_merge};
    use std::{path::PathBuf,time::Instant,collections::HashMap};
    use serde_json::{Value,json};
    let root=PathBuf::from(std::env::var_os("MATH_BANK_IMPORT_PROBE_ROOT").expect("QA root"));
    assert!(root.is_absolute() && root.ends_with("qa/import-performance-20261027"));
    let package=PathBuf::from(std::env::var_os("MATH_BANK_IMPORT_PROBE_PACKAGE").expect("package"));
    let original=PathBuf::from(std::env::var_os("MATH_BANK_IMPORT_PROBE_ORIGINAL").expect("original"));
    let resources=PathBuf::from(std::env::var_os("MATH_BANK_IMPORT_PROBE_RESOURCES").expect("resources"));
    let workspace=Workspace::open(WorkspaceConfig::new(root.join("snapshot/workspace")).unwrap()).unwrap().with_backup_validator(std::sync::Arc::new(crate::course_files::NativeCourseValidator::new(&resources.join("pdfium")).unwrap()));
    let staging=root.join("probe-cache");std::fs::create_dir_all(&staging).unwrap();let imports=CourseImports::new(staging).unwrap();
    let validator=crate::course_files::NativeCourseValidator::new(&resources.join("pdfium")).unwrap();
    let before=workspace.metadata().unwrap()["counts"]["questions"].clone();
    let mut timings=Vec::new();
    for run in ["cold","warm"] {
        let start=Instant::now();let mut stages=Vec::new();
        let report=imports.preview_with_progress(&workspace,&mut AbsoluteFile::open(&package).unwrap(),&validator,||false,&mut|stage,progress|stages.push(json!({"seconds":start.elapsed().as_secs_f64(),"stage":stage,"progress":progress}))).unwrap();
        let seconds=start.elapsed().as_secs_f64();assert_eq!(report["counts"]["new"],0);
        assert!(stages.windows(2).all(|v|v[0]["progress"].as_u64()<=v[1]["progress"].as_u64()));
        std::fs::write(root.join(format!("{run}-preview.json")),serde_json::to_vec(&report).unwrap()).unwrap();
        timings.push(json!({"run":run,"seconds":seconds,"counts":report["counts"],"stages":stages}));imports.cancel(report["preview_id"].as_str().unwrap()).unwrap();
    }
    fn manifest(path:&std::path::Path)->Value{let mut z=zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();serde_json::from_reader(z.by_name("manifest.json").unwrap()).unwrap()}
    let first=course_merge::records(&manifest(&original),"2026-10-27T00:00:00Z").unwrap();
    let revised=course_merge::records(&manifest(&package),"2026-10-27T00:00:00Z").unwrap();
    let by_key:HashMap<_,_>=first.iter().map(|q|(q["source_key"].as_str().unwrap(),q)).collect();let mut counts=HashMap::new();
    for q in &revised{let kind=course_merge::classify(by_key.get(q["source_key"].as_str().unwrap()).copied(),q).unwrap();*counts.entry(format!("{kind:?}")).or_insert(0)+=1;}
    assert_eq!(counts.get("Updated"),Some(&1));assert_eq!(counts.get("Unchanged"),Some(&1262));assert_eq!(counts.len(),2);
    assert_eq!(workspace.metadata().unwrap()["counts"]["questions"],before);
    let patch=root.parent().unwrap().parent().unwrap().join("题库数据包/第7周周末作业-第23题-单题修正包.zip");
    let patch_report=imports.preview(&workspace,&mut AbsoluteFile::open(patch).unwrap(),&validator,||false).unwrap();
    assert_eq!(patch_report["counts"]["new"],0);assert_eq!(patch_report["changes"].as_array().unwrap().len(),1);
    std::fs::write(root.join("single-correction-preview.json"),serde_json::to_vec(&patch_report).unwrap()).unwrap();
    let result=json!({"preview_timings":timings,"original_to_revision":counts,"snapshot_questions_unchanged":before,"single_correction":patch_report["counts"]});
    std::fs::write(root.join("import-profile.json"),serde_json::to_vec_pretty(&result).unwrap()).unwrap();
    println!("cold/warm preview and one-question revision verified");
}
