use crate::{CommandError,require_main,course_files::NativeCourseValidator,file_dialogs::{self,FileDialog}};
use math_bank_core::{CoreError,Workspace,archive::AbsoluteFile,backup_previews::BackupRestores,content_exchange::ContentExchange,course_import::CourseImports};
use serde_json::Value;
use std::sync::Arc;

fn failed(error:impl std::fmt::Display)->CommandError {CommandError{code:"task_failed".into(),message:error.to_string(),details:None}}

#[tauri::command]
pub(crate) async fn backup_restore_preview(window:tauri::WebviewWindow,workspace:tauri::State<'_,Arc<Workspace>>,restores:tauri::State<'_,Arc<BackupRestores>>,validator:tauri::State<'_,Arc<NativeCourseValidator>>,tasks:tauri::State<'_,Arc<crate::tasks::Tasks>>)->Result<Option<Value>,CommandError> {
    require_main(&window)?;
    let owner=window.hwnd().map_err(failed)?.0 as usize;
    let workspace=workspace.inner().clone();let restores=restores.inner().clone();let validator=validator.inner().clone();
    let Some(path)=file_dialogs::choose(owner,FileDialog::BackupOpen).await?else{return Ok(None);};
    tasks.inner().clone().run("restore_preview",serde_json::json!({}),move |task| -> Result<Option<Value>,CoreError> {
        task.checkpoint()?;task.stage("在独立暂存区校验备份",10);
        let mut input=AbsoluteFile::open(path).map_err(|error|CoreError::InvalidInput(error.to_string()))?;
        let preview=restores.preview(&workspace,&mut input,validator.as_ref(),||task.cancelled())?;if task.cancelled(){if let Some(token)=preview["preview_id"].as_str(){let _=restores.cancel(token);}return Err(CoreError::Cancelled);}Ok(Some(preview))
    }).await
}

#[tauri::command]
pub(crate) async fn backup_restore_apply(window:tauri::WebviewWindow,workspace:tauri::State<'_,Arc<Workspace>>,restores:tauri::State<'_,Arc<BackupRestores>>,imports:tauri::State<'_,Arc<CourseImports>>,content:tauri::State<'_,Arc<ContentExchange>>,preview_id:String,workspace_session:String,tasks:tauri::State<'_,Arc<crate::tasks::Tasks>>)->Result<Value,CommandError> {
    require_main(&window)?;
    let restores=restores.inner().clone();let imports=imports.inner().clone();let content=content.inner().clone();
    let workspace=workspace.inner().clone();let manager=tasks.inner().clone();let recovery_tasks=manager.clone();manager.run("restore_apply",serde_json::json!({}),move |task| {
        task.checkpoint()?;task.stage("恢复备份，切换阶段将安全完成",10);
        let mut result=restores.apply_in_session(&workspace,&preview_id,&workspace_session,||task.cancelled())?;
        if let Err(error)=recovery_tasks.after_restore(){result["task_history_warning"]=error.to_string().into();}
        if let Err(error)=imports.clear().and_then(|()|content.clear()) {
            result["cache_cleanup_pending"]=true.into();result["cache_cleanup_message"]=error.to_string().into();
        }
        Ok(result)
    }).await
}

#[tauri::command]
pub(crate) async fn backup_restore_cancel(window:tauri::WebviewWindow,restores:tauri::State<'_,Arc<BackupRestores>>,preview_id:String)->Result<(),CommandError> {
    require_main(&window)?;
    restores.cancel(&preview_id).map_err(Into::into)
}
