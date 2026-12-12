mod application_paths;
mod business_commands;
mod course_files;
#[cfg(test)]
mod import_profile_tests;
#[cfg(test)]
mod course_roundtrip_tests;
#[cfg(test)]mod editing_roundtrip_tests;
mod course_commands;
mod content_commands;
mod backup_commands;
mod file_dialogs;
mod font_probe;
mod print_fonts;
mod export_service;
mod export_progress;
mod course_cli;
mod retrieval_cli;
mod retrieval_commands;
mod workspace_cli;
mod tasks;
mod lifecycle;
mod pdf;
mod layout_check;
#[cfg(any(test, feature = "test-install"))]
mod prototype_business;
#[cfg(any(test, feature = "test-install"))]
mod prototype_ui;
mod splash;

#[cfg(all(test, target_os = "windows", target_env = "gnu"))]
#[link(
    name = "libresource.a",
    kind = "static",
    modifiers = "-bundle,+verbatim"
)]
unsafe extern "C" {}

use application_paths::ApplicationPaths;
use math_bank_core::{CoreError, QuestionFilter, QuestionPage, Workspace, WorkspaceConfig};
use serde::Serialize;
use std::{path::{Path, PathBuf}, sync::Arc};
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

pub(crate) fn main_window_frame<R:tauri::Runtime,M:Manager<R>>(
    builder:WebviewWindowBuilder<'_,R,M>,
)->WebviewWindowBuilder<'_,R,M>{
    builder.decorations(false).shadow(true).resizable(true)
}

#[derive(Serialize)]
struct AppInfo {
    version: &'static str,
    source_revision: &'static str,
    phase: &'static str,
    packaged_protocol: bool,
}

#[derive(Debug, Serialize)]
struct CommandError {
    code: String,
    message: String,
    details: Option<serde_json::Value>,
}

impl From<CoreError> for CommandError {
    fn from(error: CoreError) -> Self {
        Self {
            code: error.code().into(),
            message: error.to_string(),
            details: error.details(),
        }
    }
}

fn trusted_application_url(url: &tauri::Url) -> bool {
    trusted_application_origin(
        url,
        cfg!(all(feature = "development", debug_assertions)) && tauri::is_dev(),
    )
}

fn trusted_application_origin(url: &tauri::Url, development: bool) -> bool {
    url.username().is_empty()
        && url.password().is_none()
        && ((url.port().is_none()
            && ((url.scheme() == "tauri" && url.host_str() == Some("localhost"))
                || (matches!(url.scheme(), "http" | "https")
                    && url.host_str() == Some("tauri.localhost"))))
            || (development
                && url.scheme() == "http"
                && url.host_str() == Some("127.0.0.1")
                && url.port() == Some(5173)))
}

fn require_main(window: &tauri::WebviewWindow) -> Result<(), CommandError> {
    if window.label() == "main" && window.url().is_ok_and(|url| trusted_application_url(&url)) {
        Ok(())
    } else {
        Err(CommandError {
            code: "access_denied".into(),
            message: "仅可信主窗口可访问题库".into(),
            details: None,
        })
    }
}

async fn query<ResultType: Send + 'static>(
    workspace: Arc<Workspace>,
    operation: impl FnOnce(&Workspace) -> Result<ResultType, CoreError> + Send + 'static,
) -> Result<ResultType, CommandError> {
    tauri::async_runtime::spawn_blocking(move || operation(&workspace))
        .await
        .map_err(|error| CommandError {
            code: "task_failed".into(),
            message: error.to_string(),
            details: None,
        })?
        .map_err(Into::into)
}

async fn query_in_session<T: Send+'static>(workspace:Arc<Workspace>,session:String,operation:impl FnOnce(&Workspace)->Result<T,CoreError>+Send+'static)->Result<T,CommandError>{
    query(workspace,move|workspace|workspace.in_session(&session,operation)).await
}

#[tauri::command]
async fn workspace_session(window:tauri::WebviewWindow,workspace:tauri::State<'_,Arc<Workspace>>)->Result<String,CommandError>{
    require_main(&window)?;
    query(workspace.inner().clone(),Workspace::workspace_session).await
}

#[tauri::command]
async fn questions_list(
    window: tauri::WebviewWindow,
    workspace: tauri::State<'_, Arc<Workspace>>,
    filter: QuestionFilter,
) -> Result<QuestionPage, CommandError> {
    require_main(&window)?;
    let result = query(workspace.inner().clone(), move |workspace| {
        workspace.questions_list_cards(&filter)
    })
    .await;
    if let Some(splash) = window.app_handle().try_state::<Arc<splash::DesktopSplash>>() {
        if !splash.is_revealed() {
            splash.mark("first_questions_list_ready");
            let splash = splash.inner().clone();
            let win = window.clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(35));
                splash.reveal_main_window(&win, "reveal_after_first_questions_paint");
            });
        }
    }
    result
}

#[tauri::command]
async fn question_get(
    window: tauri::WebviewWindow,
    workspace: tauri::State<'_, Arc<Workspace>>,
    id: i64,
) -> Result<serde_json::Value, CommandError> {
    require_main(&window)?;
    query(workspace.inner().clone(), move |workspace| {
        workspace.question_get(id)
    })
    .await
}

#[tauri::command]
async fn metadata_get(
    window: tauri::WebviewWindow,
    workspace: tauri::State<'_, Arc<Workspace>>,
) -> Result<serde_json::Value, CommandError> {
    require_main(&window)?;
    query(workspace.inner().clone(), Workspace::metadata).await
}

#[tauri::command]
fn app_info(window: tauri::WebviewWindow) -> Result<AppInfo, CommandError> {
    require_main(&window)?;
    Ok(AppInfo {
        version: env!("CARGO_PKG_VERSION"),
        source_revision: env!("MATH_BANK_BUILD_REVISION"),
        packaged_protocol: !tauri::is_dev(),
        phase: if cfg!(all(feature = "development", debug_assertions)) && tauri::is_dev() {
            "development"
        } else if cfg!(feature = "test-install") {
            "test-install-prototype-unreleased"
        } else {
            "prototype-unreleased"
        },
    })
}

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let context = application_context();
    validate_application_identity(&context.config().identifier, cfg!(feature = "test-install"))?;
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if arguments.first().is_some_and(|value|value=="retrieval"){
        let resources=std::env::current_exe()?.parent().ok_or("executable directory missing")?.join("resources");
        return retrieval_cli::run(&arguments,&resources,context);
    }
    if arguments.first().is_some_and(|value|value=="course"){
        let resources=std::env::current_exe()?.parent().ok_or("executable directory missing")?.join("resources");
        return course_cli::run(&arguments,&resources,context);
    }
    if arguments.first().is_some_and(|value|value=="workspace"){
        let resources=std::env::current_exe()?.parent().ok_or("executable directory missing")?.join("resources");
        return workspace_cli::run(&arguments,&resources);
    }
    let splash = Arc::new(splash::DesktopSplash::start_if_interactive(arguments.is_empty()));
    let install_smoke = test_install_report(&arguments)?;
    if arguments.first().is_some_and(|value| {
        matches!(
            value.as_str(),
            "--prototype-exports" | "--prototype-fallback-exports"
        )
    }) {
        if !matches!(arguments.len(),2|3) {
            return Err("export validation requires an absolute new output directory and optional ExportDocument JSON".into());
        }
        let output = PathBuf::from(&arguments[1]);
        if !output.is_absolute() || output.exists() {
            return Err("export prototype directory must be absolute and not exist".into());
        }
        let resources = std::env::current_exe()?
            .parent()
            .ok_or("executable directory missing")?
            .join("resources");
        let fonts = if arguments[0] == "--prototype-fallback-exports" {
            math_bank_render::ExportFonts::bundled(&resources.join("fonts"))?
        } else {
            math_bank_render::ExportFonts::default()
        };
        let document = prototype_export_document(&arguments)?;
        let html = math_bank_render::print_html_with_fonts(&document, &fonts)?;
        let docx = math_bank_render::docx_bytes_with_fonts(&document, &fonts)?;
        std::fs::create_dir_all(&output)?;
        std::fs::write(output.join("prototype-print.html"), html)?;
        std::fs::write(output.join("prototype.docx"), docx)?;
        return Ok(());
    }
    if arguments.first().is_some_and(|value| {
        matches!(
            value.as_str(),
            "--prototype-fonts" | "--prototype-bundled-fonts"
        )
    }) {
        use std::io::Write;
        if arguments.len() != 2 {
            return Err("--prototype-fonts requires an absolute new output file".into());
        }
        let path = PathBuf::from(&arguments[1]);
        if !path.is_absolute() {
            return Err("font report path must be absolute".into());
        }
        let mut report = if arguments[0] == "--prototype-bundled-fonts" {
            let resources = std::env::current_exe()?
                .parent()
                .ok_or("executable directory missing")?
                .join("resources/fonts");
            font_probe::probe_bundled(&resources)?
        } else {
            font_probe::probe()?
        };
        report["source_revision"] = env!("MATH_BANK_BUILD_REVISION").into();
        let bytes = serde_json::to_vec_pretty(&report)?;
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        return Ok(());
    }
    let prototype = arguments.first().is_some_and(|value| {
        matches!(
            value.as_str(),
            "--prototype-pdf" | "--prototype-fallback-pdf"
        )
    });
    #[cfg(any(test, feature = "test-install"))]
    let ui_probe = arguments
        .first()
        .is_some_and(|value| value == "--prototype-ui");
    #[cfg(not(any(test, feature = "test-install")))]
    let ui_probe = false;
    #[cfg(any(test, feature = "test-install"))]
    let business_probe = arguments
        .first()
        .is_some_and(|value| value == "--prototype-business");
    #[cfg(not(any(test, feature = "test-install")))]
    let business_probe = false;
    let fallback_fonts = arguments
        .first()
        .is_some_and(|value| value == "--prototype-fallback-pdf");
    if !arguments.is_empty()
        && !prototype
        && !ui_probe
        && !business_probe
        && install_smoke.is_none()
    {
        return Err("尚未实现该命令；课程CLI未通过迁移验收".into());
    }
    let output = if prototype || ui_probe || business_probe {
        if arguments.len() != 2 && !(prototype && arguments.len()==3) {
            return Err("PDF prototype requires exactly one absolute output directory".into());
        }
        let path = arguments
            .get(1)
            .ok_or("--prototype-pdf requires an absolute output directory")?;
        let path = PathBuf::from(path);
        if !path.is_absolute() {
            return Err("output directory must be absolute".into());
        }
        Some(path)
    } else {
        None
    };
    let resources = std::env::current_exe()?
        .parent()
        .ok_or("executable directory missing")?
        .join("resources");
    let pdfium = if prototype {
        Some(math_bank_render::PdfiumWorker::from_directory(
            &resources.join("pdfium"),
        )?)
    } else {
        None
    };
    let print_document = if prototype {
        let document = prototype_export_document(&arguments)?;
        let fonts = if fallback_fonts {
            math_bank_render::ExportFonts::bundled(&resources.join("fonts"))?
        } else {
            math_bank_render::ExportFonts::default()
        };
        math_bank_render::print_html_with_fonts(&document, &fonts)?.into_bytes()
    } else {
        Vec::new()
    };
    let builder = tauri::Builder::default()
        .on_window_event(lifecycle::window_event)
        .register_uri_scheme_protocol("math-result",|context,request|export_service::result_response(context.app_handle(),context.webview_label(),&request))
        .register_asynchronous_uri_scheme_protocol("math-assets",|context,request,responder| {
            let app=context.app_handle().clone();
            let label=context.webview_label().to_owned();
            tauri::async_runtime::spawn_blocking(move || {
                responder.respond(course_files::respond(&app,&label,&request));
            });
        })
        .register_uri_scheme_protocol("math-print", move |context, request| {
            if print_document.is_empty(){return export_service::print_response(context.app_handle(),context.webview_label(),&request);}
            tauri::http::Response::builder()
                .header("Content-Type", "text/html; charset=utf-8")
                .header("Content-Security-Policy", "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data:; font-src data:; connect-src 'none'; frame-src 'none'; object-src 'none'; base-uri 'none'")
                .body(print_document.clone())
                .unwrap()
        })
        .invoke_handler(tauri::generate_handler![
            app_info, workspace_session, questions_list, question_get, metadata_get,
            business_commands::question_update,
            business_commands::question_create,
            business_commands::questions_get_many,
            business_commands::question_delete,
            business_commands::recommendations_list,
            business_commands::baskets_list,
            business_commands::baskets_get,
            business_commands::baskets_questions,
            business_commands::baskets_create,
            business_commands::baskets_update,
            business_commands::baskets_delete,
            business_commands::mistakes_list,
            business_commands::mistakes_get,
            business_commands::mistakes_create,
            business_commands::mistakes_update,
            business_commands::mistakes_delete,
            business_commands::mistake_review,
            retrieval_commands::retrieval_anchors,
            retrieval_commands::retrieval_question,
            retrieval_commands::retrieval_preview,
            retrieval_commands::retrieval_apply,
            retrieval_commands::solution_review,
            retrieval_commands::recommendation_feedback,
            business_commands::curriculum_tree,
            business_commands::curriculum_question,
            business_commands::curriculum_browse,
            business_commands::curriculum_place,
            business_commands::curriculum_bind_lesson,
            business_commands::taxonomy_list,
            business_commands::taxonomy_create,
            business_commands::taxonomy_update,
            business_commands::taxonomy_reverse_lookup,
            business_commands::questions_batch_tag,
            business_commands::mistake_practice_list,
            business_commands::mistake_practice_update,
            course_commands::package_preview,
            course_commands::package_apply,
            course_commands::package_cancel,
            course_commands::catalog_get,
            course_commands::backup_create,
            course_commands::library_export,
            course_commands::original_download,
            content_commands::content_template_export,
            content_commands::content_preview,
            content_commands::content_apply,
            content_commands::content_cancel,
            backup_commands::backup_restore_preview,
            backup_commands::backup_restore_apply,
            backup_commands::backup_restore_cancel,
            export_service::export_start,
            export_service::export_open,
            tasks::tasks_list,tasks::task_cancel,
            lifecycle::unsaved_state,lifecycle::app_state,lifecycle::app_exit,
        ]);
    let builder = if prototype || ui_probe || business_probe {
        builder
    } else {
        builder.plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.show();
                let _ = window.set_focus();
            }
        }))
    };
    builder
        .setup(move |app| {
            if let Some(output) = output.clone() {
                #[cfg(any(test, feature = "test-install"))]
                {
                    if business_probe {
                        prototype_business::start(app, output)?;
                    } else if ui_probe {
                        prototype_ui::start(app, output)?;
                    } else {
                        pdf::start(app, output, pdfium.clone().unwrap(), fallback_fonts)?;
                    }
                }
                #[cfg(not(any(test, feature = "test-install")))]
                {
                    let _ = (business_probe, ui_probe);
                    pdf::start(app, output, pdfium.clone().unwrap(), fallback_fonts)?;
                }
            } else {
                splash.mark("setup_begin");
                app.manage(splash.clone());
                let paths = ApplicationPaths::resolve()?;
                app.manage(paths.initialize()?);
                let stale_cache_dirs = snapshot_stale_cache_dirs(&paths.cache);
                course_commands::initialize(app,&paths.cache,&resources)?;
                app.manage(Arc::new(export_service::ExportService::new(&resources,&paths.cache,&paths.webview)?));
                if !stale_cache_dirs.is_empty() {
                    std::thread::spawn(move || remove_stale_cache_dirs(stale_cache_dirs));
                }
                splash.mark("services_initialized");
                #[cfg(not(feature = "test-install"))]
                {
                    let seed_zip = resources.join("seed-workspace.zip");
                    if !paths.workspace.join("bank.sqlite3").exists() && seed_zip.is_file() {
                        splash.set_stage("首次启动：正在初始化内置题库…");
                        if Workspace::seed_if_empty(&paths.workspace, &seed_zip)? {
                            splash.mark("workspace_seeded");
                        }
                    }
                }
                splash.set_stage("正在打开本地题库…");
                let workspace=Arc::new(Workspace::open(WorkspaceConfig::new(
                    paths.workspace.clone(),
                )?)?.with_backup_validator(app.state::<Arc<course_files::NativeCourseValidator>>().inner().clone()));
                splash.mark("workspace_opened");
                splash.set_stage("正在准备教学工作台…");
                app.manage(Arc::new(tasks::Tasks::new(workspace.clone(),app.handle().clone())?));
                app.manage(lifecycle::Lifecycle::default());
                app.manage(workspace);
                let window =
                    main_window_frame(WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into())))
                        .on_navigation(trusted_application_url)
                        .title(if cfg!(feature = "development") {
                            "斐常有数 · 开发版"
                        } else if cfg!(feature = "test-install") {
                            "斐常有数 · 安装测试原型（功能未完成）"
                        } else {
                            "斐常有数 · 迁移原型"
                        })
                        .inner_size(1280.0, 860.0)
                        .min_inner_size(960.0, 640.0)
                        .background_color(tauri::window::Color(0xf7, 0xf8, 0xf4, 0xff))
                        .data_directory(paths.webview.clone());
                #[cfg(feature = "test-install")]
                let is_install_smoke = install_smoke.is_some();
                #[cfg(not(feature = "test-install"))]
                let is_install_smoke = false;

                #[cfg(feature = "test-install")]
                let window = if is_install_smoke {
                    window.initialization_script(prototype_ui::FETCH_PROBE_SCRIPT)
                } else {
                    configure_main_window_reveal(window, &splash)
                }
                .build()?;
                #[cfg(not(feature = "test-install"))]
                let window = configure_main_window_reveal(window, &splash).build()?;
                splash.mark("window_built");
                #[cfg(feature = "test-install")]
                if let Some(report) = install_smoke {
                    prototype_ui::start_install_smoke(app, window, paths, report)?;
                } else {
                    spawn_splash_safety_timeout(&splash, &window);
                }
                #[cfg(not(feature = "test-install"))]
                {
                    let _ = (is_install_smoke, install_smoke);
                    spawn_splash_safety_timeout(&splash, &window);
                }
            }
            Ok(())
        })
        .run(context)?;
    Ok(())
}

fn prototype_export_document(arguments:&[String])->Result<math_bank_render::ExportDocument,Box<dyn std::error::Error>> {
    use std::io::Read;
    let mut document=if let Some(path)=arguments.get(2) {
        let input=math_bank_core::archive::AbsoluteFile::open(PathBuf::from(path))?;
        let mut bytes=vec![];input.reader()?.take(64*1024*1024+1).read_to_end(&mut bytes)?;
        serde_json::from_value(math_bank_core::strict_json::parse(&bytes,64*1024*1024)?)?
    } else {math_bank_render::prototype_document()};
    document.generator_revision=env!("MATH_BANK_BUILD_REVISION").into();
    document.validate()?;Ok(document)
}

fn application_context() -> tauri::Context<tauri::Wry> {
    #[allow(unused_mut)]
    let mut context = tauri::generate_context!();
    #[cfg(feature = "test-install")]
    {
        context.config_mut().identifier = application_paths::TEST_IDENTIFIER.into();
        context.config_mut().product_name = Some("斐常有数测试版".into());
    }
    context
}

fn validate_application_identity(
    identifier: &str,
    test_install: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let expected = if test_install {
        application_paths::TEST_IDENTIFIER
    } else {
        "cn.feichang.mathbank"
    };
    if identifier != expected {
        return Err(
            "application configuration does not match the compiled data-isolation channel".into(),
        );
    }
    Ok(())
}

fn test_install_report(
    arguments: &[String],
) -> Result<Option<std::fs::File>, Box<dyn std::error::Error>> {
    if arguments
        .first()
        .is_none_or(|argument| argument != "--test-install-smoke")
    {
        return Ok(None);
    }
    if !cfg!(feature = "test-install") {
        return Err("test install smoke is available only in the test-install build".into());
    }
    if arguments.len() != 2 {
        return Err("--test-install-smoke requires an absolute new report file".into());
    }
    let report = PathBuf::from(&arguments[1]);
    if !report.is_absolute() {
        return Err("test install report path must be absolute".into());
    }
    Ok(Some(
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(report)?,
    ))
}

/// Snapshot existing subdirectories or files inside transient preview/export cache dirs before startup initialization.
fn snapshot_stale_cache_dirs(cache: &Path) -> Vec<PathBuf> {
    let mut entries = Vec::new();
    for subdir in ["course-previews", "backup-previews", "export-jobs"] {
        let dir = cache.join(subdir);
        let Ok(meta) = std::fs::symlink_metadata(&dir) else {
            continue;
        };
        if !meta.is_dir() || meta.file_type().is_symlink() {
            continue;
        }
        let Ok(read) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in read.flatten() {
            let path = entry.path();
            if let Ok(entry_meta) = std::fs::symlink_metadata(&path) {
                if !entry_meta.file_type().is_symlink() {
                    entries.push(path);
                }
            }
        }
    }
    entries
}

/// Remove stale cache entries from previous runs on a background thread without blocking startup.
fn remove_stale_cache_dirs(entries: Vec<PathBuf>) {
    for path in entries {
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            let _ = std::fs::remove_dir_all(&path);
        } else {
            let _ = std::fs::remove_file(&path);
        }
    }
}

fn configure_main_window_reveal<'a>(
    window: WebviewWindowBuilder<'a, tauri::Wry, tauri::App>,
    splash: &Arc<splash::DesktopSplash>,
) -> WebviewWindowBuilder<'a, tauri::Wry, tauri::App> {
    let splash_on_load = splash.clone();
    window
        .center()
        .visible(false)
        .on_page_load(move |win, payload| {
            if matches!(payload.event(), tauri::webview::PageLoadEvent::Finished) {
                splash_on_load.mark("page_load_finished");
                let splash_fallback = splash_on_load.clone();
                let win_clone = win.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(60));
                    splash_fallback.reveal_main_window(&win_clone, "reveal_after_page_load_settle");
                });
            }
        })
}

fn spawn_splash_safety_timeout(
    splash: &Arc<splash::DesktopSplash>,
    window: &tauri::WebviewWindow,
) {
    let splash_timeout = splash.clone();
    let win_timeout = window.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(2500));
        splash_timeout.reveal_main_window(&win_timeout, "reveal_on_safety_timeout");
    });
}

#[cfg(test)]
mod tests {
    use super::{test_install_report, trusted_application_url};

    #[test]
    fn development_origin_is_exact_and_disabled_for_packaged_applications() {
        let allowed: tauri::Url = "http://127.0.0.1:5173/index.html".parse().unwrap();
        assert!(super::trusted_application_origin(&allowed, true));
        assert!(!super::trusted_application_origin(&allowed, false));
        assert_eq!(
            trusted_application_url(&allowed),
            cfg!(all(feature = "development", debug_assertions)) && tauri::is_dev()
        );
        for denied in [
            "http://127.0.0.1:5174/",
            "https://127.0.0.1:5173/",
            "http://localhost:5173/",
            "http://127.0.0.1.evil.example:5173/",
            "http://user@127.0.0.1:5173/",
            "http://127.0.0.1/",
        ] {
            assert!(!super::trusted_application_origin(&denied.parse().unwrap(), true), "{denied}");
        }
    }

    #[test]
    fn test_install_context_has_distinct_application_identity() {
        let context = super::application_context();
        if cfg!(feature = "custom-protocol") {
            assert!(!tauri::is_dev());
        }
        if cfg!(feature = "test-install") {
            assert_eq!(
                context.config().identifier,
                super::application_paths::TEST_IDENTIFIER
            );
            assert_eq!(
                context.config().product_name.as_deref(),
                Some("斐常有数测试版")
            );
        }
    }

    #[test]
    fn test_overlay_without_test_feature_is_rejected_before_startup() {
        let mut context = super::application_context();
        context.config_mut().identifier = super::application_paths::TEST_IDENTIFIER.into();
        assert!(super::validate_application_identity(&context.config().identifier, false).is_err());
        assert!(super::validate_application_identity("cn.feichang.mathbank", false).is_ok());
        assert!(
            super::validate_application_identity(super::application_paths::TEST_IDENTIFIER, true)
                .is_ok()
        );
    }

    #[test]
    fn install_smoke_report_is_new_absolute_and_test_channel_only() {
        assert!(test_install_report(&[]).unwrap().is_none());
        assert!(
            test_install_report(&["--test-install-smoke".into(), "report.json".into()]).is_err()
        );
        let directory = tempfile::tempdir().unwrap();
        let report = directory.path().join("report.json");
        let arguments = [
            "--test-install-smoke".into(),
            report.to_string_lossy().into_owned(),
        ];
        if cfg!(feature = "test-install") {
            assert!(test_install_report(&arguments).unwrap().is_some());
            assert!(test_install_report(&arguments).is_err());
        } else {
            assert!(test_install_report(&arguments).is_err());
            assert!(!report.exists());
        }
    }

    #[test]
    fn application_permissions_never_trust_other_pages_or_origins() {
        for allowed in [
            "http://tauri.localhost/index.html",
            "https://tauri.localhost/",
            "tauri://localhost/",
        ] {
            assert!(trusted_application_url(&allowed.parse().unwrap()));
        }
        for denied in [
            "http://tauri.localhost:8000/",
            "http://evil.example/",
            "http://tauri.localhost.evil.example/",
            "math-print://localhost/",
            "about:blank",
            "file:///C:/test.html",
            "http://user@tauri.localhost/",
        ] {
            assert!(
                !trusted_application_url(&denied.parse().unwrap()),
                "{denied}"
            );
        }
    }

    #[test]
    fn stale_cache_dir_snapshot_removes_transient_subdirs_only() {
        let root = tempfile::tempdir().unwrap();
        let cache = root.path();
        for dir in ["course-previews", "backup-previews", "export-jobs", "keep-other"] {
            std::fs::create_dir_all(cache.join(dir).join("stale-item")).unwrap();
        }
        std::fs::write(cache.join("export-jobs").join("leftover.tmp"), b"x").unwrap();
        let stale = super::snapshot_stale_cache_dirs(cache);
        assert_eq!(stale.len(), 4);
        super::remove_stale_cache_dirs(stale);
        for dir in ["course-previews", "backup-previews", "export-jobs"] {
            assert_eq!(std::fs::read_dir(cache.join(dir)).unwrap().count(), 0);
        }
        assert!(cache.join("keep-other").join("stale-item").is_dir());
    }
}
