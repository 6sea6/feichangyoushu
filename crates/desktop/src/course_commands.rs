use crate::{CommandError, require_main, query, course_files::NativeCourseValidator, file_dialogs::{self,FileDialog}};
use math_bank_core::{Workspace, CoreError, archive::AbsoluteFile, course_import::CourseImports};
use serde_json::Value;
use std::{path::Path,sync::Arc};
use tauri::Manager;

pub(crate) fn initialize(app:&mut tauri::App,cache:&Path,resources:&Path)->Result<(),Box<dyn std::error::Error>> {
    let staging=cache.join("course-previews");
    std::fs::create_dir_all(&staging)?;
    app.manage(Arc::new(CourseImports::new(staging)?));
    app.manage(Arc::new(math_bank_core::content_exchange::ContentExchange::new()));
    let restore_staging=cache.join("backup-previews");
    std::fs::create_dir_all(&restore_staging)?;
    app.manage(Arc::new(math_bank_core::backup_previews::BackupRestores::new(&restore_staging)?));
    app.manage(Arc::new(NativeCourseValidator::new(&resources.join("pdfium"))?));
    Ok(())
}

fn failed(error:impl std::fmt::Display)->CommandError {
    CommandError{code:"task_failed".into(),message:error.to_string(),details:None}
}

#[tauri::command]
pub(crate) async fn package_preview(
    window:tauri::WebviewWindow,
    workspace:tauri::State<'_,Arc<Workspace>>,
    imports:tauri::State<'_,Arc<CourseImports>>,
    validator:tauri::State<'_,Arc<NativeCourseValidator>>,
    tasks:tauri::State<'_,Arc<crate::tasks::Tasks>>,
)->Result<Option<Value>,CommandError> {
    require_main(&window)?;
    let owner=window.hwnd().map_err(failed)?.0 as usize;
    let workspace=workspace.inner().clone();
    let imports=imports.inner().clone();
    let validator=validator.inner().clone();
    let Some(path)=file_dialogs::choose(owner,FileDialog::CourseOpen).await?else{return Ok(None);};
    tasks.inner().clone().run("package_preview",serde_json::json!({}),move |task| {
        task.checkpoint()?;task.stage("读取数据包",2);
        let mut input=AbsoluteFile::open(path).map_err(|error|CoreError::InvalidInput(error.to_string()))?;
        let mut last=std::time::Instant::now();let mut previous=0;
        let preview=imports.preview_with_progress(&workspace,&mut input,validator.as_ref(),||task.cancelled(),&mut|stage,percent|{
            if percent!=previous || last.elapsed()>=std::time::Duration::from_millis(150){task.stage(stage,percent);previous=percent;last=std::time::Instant::now();}
        })?;
        if task.cancelled(){if let Some(token)=preview["preview_id"].as_str(){let _=imports.cancel(token);}return Err(CoreError::Cancelled);}Ok(Some(preview))
    }).await
}

#[tauri::command]
pub(crate) async fn package_apply(
    window:tauri::WebviewWindow,
    workspace:tauri::State<'_,Arc<Workspace>>,
    imports:tauri::State<'_,Arc<CourseImports>>,
    workspace_session:String,
    preview_id:String,
    use_incoming:Vec<String>,
    tasks:tauri::State<'_,Arc<crate::tasks::Tasks>>,
)->Result<Value,CommandError> {
    require_main(&window)?;
    let imports=imports.inner().clone();
    let workspace=workspace.inner().clone();tasks.inner().clone().run("package_apply",serde_json::json!({}),move|task|{task.checkpoint()?;task.stage("导入课程，写入将串行完成",10);workspace.in_session(&workspace_session,|workspace|imports.apply(workspace,&preview_id,&use_incoming,||task.cancelled()))}).await
}

#[tauri::command]
pub(crate) async fn package_cancel(window:tauri::WebviewWindow,imports:tauri::State<'_,Arc<CourseImports>>,preview_id:String)->Result<(),CommandError> {
    require_main(&window)?;
    imports.cancel(&preview_id).map_err(Into::into)
}

#[tauri::command]
pub(crate) async fn catalog_get(window:tauri::WebviewWindow,workspace:tauri::State<'_,Arc<Workspace>>)->Result<Value,CommandError> {
    require_main(&window)?;
    query(workspace.inner().clone(),Workspace::catalog_ui_get).await
}

#[tauri::command]
pub(crate) async fn library_export(window:tauri::WebviewWindow,workspace:tauri::State<'_,Arc<Workspace>>,validator:tauri::State<'_,Arc<NativeCourseValidator>>,exports:tauri::State<'_,Arc<crate::export_service::ExportService>>,tasks:tauri::State<'_,Arc<crate::tasks::Tasks>>)->Result<Option<Value>,CommandError> {
    require_main(&window)?;
    let owner=window.hwnd().map_err(failed)?.0 as usize;
    let workspace=workspace.inner().clone();let validator=validator.inner().clone();
    let exports=exports.inner().clone();
    let Some(path)=file_dialogs::choose(owner,FileDialog::CourseSave("全部题库.zip".into())).await?else{return Ok(None);};
    tasks.inner().clone().run("library_export",serde_json::json!({}),move|task|{
        task.checkpoint()?;task.stage("导出全部题目、目录、题图和原稿",10);
        exports.export_library(&workspace,&path,validator.as_ref(),||task.cancelled()).map(Some)
    }).await
}

#[tauri::command]
pub(crate) async fn backup_create(window:tauri::WebviewWindow,workspace:tauri::State<'_,Arc<Workspace>>,tasks:tauri::State<'_,Arc<crate::tasks::Tasks>>)->Result<Option<Value>,CommandError> {
    require_main(&window)?;
    let owner=window.hwnd().map_err(failed)?.0 as usize;
    let workspace=workspace.inner().clone();
    let Some(path)=file_dialogs::choose(owner,FileDialog::BackupSave("数学题库备份.zip".into())).await?else{return Ok(None);};tasks.inner().clone().run("backup_create",serde_json::json!({}),move|task|{task.checkpoint()?;task.stage("创建一致性快照并打包素材",10);workspace.backup_create_replacing(&path,||task.cancelled()).map(Some)}).await
}

#[tauri::command]
pub(crate) async fn original_download(window:tauri::WebviewWindow,workspace:tauri::State<'_,Arc<Workspace>>,course_id:String,original_id:String)->Result<Option<Value>,CommandError> {
    require_main(&window)?;
    let owner=window.hwnd().map_err(failed)?.0 as usize;
    let workspace=workspace.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let Some(path)=file_dialogs::select(owner,FileDialog::OriginalSave("原始资料.pdf".into()))? else {return Ok(None);};
        workspace.original_download(&course_id,&original_id,&path).map(Some)
    }).await.map_err(failed)?.map_err(Into::into)
}
