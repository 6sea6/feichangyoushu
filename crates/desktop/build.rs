use sha2::{Digest, Sha256};
use std::{fs, path::Path};

fn collect(root: &Path, directory: &Path, files: &mut Vec<std::path::PathBuf>) {
    for entry in fs::read_dir(directory).expect("source directory").flatten() {
        let path = entry.path();
        if path.is_dir() {
            if !matches!(
                entry.file_name().to_str(),
                Some("target" | "node_modules" | "dist" | "gen" | "provenance")
            ) {
                collect(root, &path, files);
            }
        } else if path.strip_prefix(root).is_ok() {
            files.push(path);
        }
    }
}

fn main() {
    println!("cargo::rustc-check-cfg=cfg(feichang_standalone_splash)");
    let root = Path::new("../..");
    let development = std::env::var_os("CARGO_FEATURE_DEVELOPMENT").is_some();
    let mut files = Vec::new();
    for directory in [
        "crates/core/src",
        "crates/core/resources",
        "crates/render/src",
        "crates/render/resources",
        "crates/desktop/src",
        "crates/desktop/icons",
        "crates/desktop/installer",
        "crates/desktop/resources",
        "frontend/src",
        "frontend/dist",
    ] {
        if development && directory.starts_with("frontend/") {
            continue;
        }
        collect(root, &root.join(directory), &mut files);
    }
    for name in [
        "Cargo.toml",
        "Cargo.lock",
        "frontend/package.json",
        "frontend/package-lock.json",
        "frontend/vite.config.ts",
        "crates/core/Cargo.toml",
        "crates/render/Cargo.toml",
        "crates/desktop/Cargo.toml",
        "crates/desktop/build.rs",
        "crates/desktop/tauri.conf.json",
        "crates/desktop/tauri.test.conf.json",
        "crates/desktop/tauri.dev.conf.json",
        "crates/desktop/tauri.personal.conf.json",
        "crates/desktop/capabilities/main.json",
        "content/knowledge-taxonomy.seed.json",
        "content/curriculum.pep-supplied-6vol.seed.json",
        "content/retrieval.anchors.seed.json",
        "content/retrieval.schema.json",
        "migration/font-assets.json",
    ] {
        let path = root.join(name);
        if path.exists() {
            files.push(path);
        }
    }
    files.sort();
    if !development {
        println!("cargo:rerun-if-changed=../../frontend/dist");
    }
    println!("cargo:rerun-if-changed=tauri.test.conf.json");
    let mut digest = Sha256::new();
    for name in [
        "CARGO_FEATURE_TEST_INSTALL",
        "CARGO_FEATURE_CUSTOM_PROTOCOL",
        "CARGO_FEATURE_DEVELOPMENT",
        "TAURI_CONFIG",
    ] {
        println!("cargo:rerun-if-env-changed={name}");
        digest.update(name);
        digest.update([0]);
        digest.update(std::env::var(name).unwrap_or_default());
        digest.update([0]);
    }
    let out_directory = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    let executable_directory = out_directory
        .ancestors()
        .nth(3)
        .expect("Cargo output profile directory");
    for path in files {
        println!("cargo:rerun-if-changed={}", path.display());
        digest.update(
            path.strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/"),
        );
        digest.update([0]);
        digest.update(Sha256::digest(fs::read(&path).expect("source file")));
        if let Ok(relative) = path.strip_prefix(root.join("crates/desktop/resources")) {
            let target = executable_directory.join("resources").join(relative);
            let unchanged = fs::metadata(&target).ok().zip(fs::metadata(&path).ok()).is_some_and(|(dst, src)| dst.len() == src.len())
                && fs::read(&target).ok().zip(fs::read(&path).ok()).is_some_and(|(dst, src)| dst == src);
            if !unchanged {
                fs::create_dir_all(target.parent().unwrap()).expect("resource directory");
                fs::copy(&path, target).expect("application resource");
            }
        }
    }
    println!(
        "cargo:rustc-env=MATH_BANK_BUILD_REVISION={}",
        hex::encode(digest.finalize())
    );
    let icon = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("app.ico");
    fs::copy("icons/icon.ico", &icon).expect("application icon");
    // tauri-winres canonicalizes icon paths, undoing a mapped Cargo drive.
    // Only this small compiler input needs an ASCII temporary path for GNU.
    let temporary_icon = if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu")
        && !fs::canonicalize(&icon).expect("icon path").to_string_lossy().is_ascii()
    {
        let directory = std::env::temp_dir().join(format!(
            "math-bank-icon-{}-{}", std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        assert!(directory.to_string_lossy().is_ascii(), "GNU resource compilation needs an ASCII temporary directory");
        fs::create_dir(&directory).expect("temporary icon directory");
        let path = directory.join("app.ico");
        fs::copy(&icon, &path).expect("temporary compiler icon");
        Some(path)
    } else { None };
    let attributes = tauri_build::Attributes::new()
        .app_manifest(tauri_build::AppManifest::new().commands(&[
            "app_info",
            "workspace_session",
            "questions_list",
            "questions_get_many",
            "question_get",
            "metadata_get",
            "question_update",
            "question_create","export_start","export_open","tasks_list","task_cancel","unsaved_state","app_state","app_exit",
            "question_delete",
            "recommendations_list",
            "baskets_list",
            "baskets_get",
            "baskets_questions",
            "baskets_create",
            "baskets_update",
            "baskets_delete",
            "mistakes_list",
            "mistakes_get",
            "mistakes_create",
            "mistakes_update",
            "mistakes_delete",
            "mistake_review",
            "retrieval_anchors",
            "retrieval_question",
            "retrieval_preview",
            "retrieval_apply",
            "solution_review",
            "recommendation_feedback",
            "curriculum_tree",
            "curriculum_question",
            "curriculum_browse",
            "curriculum_place",
            "curriculum_bind_lesson",
            "taxonomy_list",
            "taxonomy_create",
            "taxonomy_update",
            "taxonomy_reverse_lookup",
            "questions_batch_tag",
            "mistake_practice_list",
            "mistake_practice_update",
            "package_preview",
            "package_apply",
            "package_cancel",
            "catalog_get",
            "backup_create",
            "library_export",
            "original_download",
            "content_template_export",
            "content_preview",
            "content_apply",
            "content_cancel",
            "backup_restore_preview",
            "backup_restore_apply",
            "backup_restore_cancel",
        ]))
        .windows_attributes(tauri_build::WindowsAttributes::new().window_icon_path(temporary_icon.as_ref().unwrap_or(&icon)));
    let resource_result = tauri_build::try_build(attributes);
    if let Some(path) = temporary_icon {
        let _ = fs::remove_file(&path);
        let _ = fs::remove_dir(path.parent().unwrap());
    }
    resource_result.expect("Tauri build resources");
    println!("cargo:rustc-link-search=native={}", out_directory.display());
}
