use crate::{CommandError,require_main,file_dialogs::{self,FileDialog}};
use math_bank_core::{CoreError,Workspace,archive::AbsoluteFile,content_exchange::{ContentExchange,MAX_BYTES}};
use serde_json::{Value,json};
use std::{io::Read,sync::Arc};

fn failed(error:impl std::fmt::Display)->CommandError {
    CommandError{code:"task_failed".into(),message:error.to_string(),details:None}
}

#[tauri::command]
pub(crate) async fn content_template_export(window:tauri::WebviewWindow,workspace:tauri::State<'_,Arc<Workspace>>,content:tauri::State<'_,Arc<ContentExchange>>,question_ids:Vec<i64>)->Result<Option<Value>,CommandError> {
    require_main(&window)?;
    let owner=window.hwnd().map_err(failed)?.0 as usize;
    let workspace=workspace.inner().clone();
    let content=content.inner().clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<Option<Value>,CoreError> {
        let Some(path)=file_dialogs::select(owner,FileDialog::TemplateSave("题目填写模板.json".into()))? else {return Ok(None);};
        let template=content.template(&workspace,&question_ids)?;
        let bytes=serde_json::to_vec_pretty(&template)?;
        let length=math_bank_core::output::write_atomic(workspace.config(),&path,&bytes,true)?;
        Ok(Some(json!({"filename":path.file_name().and_then(|name|name.to_str()).unwrap_or(""),"bytes":length,"count":template["questions"].as_array().map_or(0,Vec::len)})))
    }).await.map_err(failed)?.map_err(Into::into)
}

#[tauri::command]
pub(crate) async fn content_preview(window:tauri::WebviewWindow,workspace:tauri::State<'_,Arc<Workspace>>,content:tauri::State<'_,Arc<ContentExchange>>,tasks:tauri::State<'_,Arc<crate::tasks::Tasks>>)->Result<Option<Value>,CommandError> {
    require_main(&window)?;
    let owner=window.hwnd().map_err(failed)?.0 as usize;
    let workspace=workspace.inner().clone();
    let content=content.inner().clone();
    let Some(path)=file_dialogs::choose(owner,FileDialog::ContentOpen).await?else{return Ok(None);};
    tasks.inner().clone().run("content_preview",json!({}),move |task| -> Result<Option<Value>,CoreError> {
        task.checkpoint()?;task.stage("校验填写文件和公式",10);
        let input=AbsoluteFile::open(&path).map_err(|error|CoreError::InvalidInput(error.to_string()))?;
        let mut bytes=Vec::new();
        input.reader().map_err(|error|CoreError::InvalidInput(error.to_string()))?.take(MAX_BYTES as u64+1).read_to_end(&mut bytes)?;
        if bytes.len()>MAX_BYTES {return Err(CoreError::InvalidInput("填写结果超过16MiB输入限制".into()));}
        task.checkpoint()?;let preview=content.preview_with_renderer(&workspace,&bytes,&crate::course_files::NativeFormulaRenderer)?;if task.cancelled(){if let Some(token)=preview["preview_id"].as_str(){let _=content.cancel(token);}return Err(CoreError::Cancelled);}Ok(Some(preview))
    }).await
}

#[tauri::command]
pub(crate) async fn content_apply(window:tauri::WebviewWindow,workspace:tauri::State<'_,Arc<Workspace>>,content:tauri::State<'_,Arc<ContentExchange>>,workspace_session:String,patch:Value,tasks:tauri::State<'_,Arc<crate::tasks::Tasks>>)->Result<Value,CommandError> {
    require_main(&window)?;
    let content=content.inner().clone();
    let workspace=workspace.inner().clone();tasks.inner().clone().run("content_apply",json!({}),move|task|{task.checkpoint()?;task.saving()?;workspace.in_session(&workspace_session,|workspace|content.apply_with_renderer(workspace,&patch,&crate::course_files::NativeFormulaRenderer))}).await
}

#[tauri::command]
pub(crate) async fn content_cancel(window:tauri::WebviewWindow,content:tauri::State<'_,Arc<ContentExchange>>,preview_id:String)->Result<(),CommandError> {
    require_main(&window)?;
    content.cancel(&preview_id).map_err(Into::into)
}
