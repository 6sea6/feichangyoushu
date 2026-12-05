use crate::{
    CommandError,
    file_dialogs::{self, FileDialog},
    require_main,
};
use math_bank_core::{
    CoreError, Workspace,
    retrieval::{self, Feedback, Review, Sidecar},
};
use serde_json::{Value, json};
use std::{io::Read, sync::Arc};
fn failed(e: impl std::fmt::Display) -> CommandError {
    CommandError {
        code: "task_failed".into(),
        message: e.to_string(),
        details: None,
    }
}
#[tauri::command]
pub(crate) async fn retrieval_anchors(window: tauri::WebviewWindow) -> Result<Value, CommandError> {
    require_main(&window)?;
    Ok(retrieval::anchors().clone())
}
#[tauri::command]
pub(crate) async fn retrieval_question(
    window: tauri::WebviewWindow,
    workspace: tauri::State<'_, Arc<Workspace>>,
    id: i64,
) -> Result<Value, CommandError> {
    require_main(&window)?;
    let w = workspace.inner().clone();
    tauri::async_runtime::spawn_blocking(move || w.retrieval_question(id))
        .await
        .map_err(failed)?
        .map_err(Into::into)
}
#[tauri::command]
pub(crate) async fn retrieval_preview(
    window: tauri::WebviewWindow,
    workspace: tauri::State<'_, Arc<Workspace>>,
) -> Result<Option<Value>, CommandError> {
    require_main(&window)?;
    let owner = window.hwnd().map_err(failed)?.0 as usize;
    let w = workspace.inner().clone();
    let Some(path) = file_dialogs::choose(owner, FileDialog::RetrievalOpen).await? else {
        return Ok(None);
    };
    tauri::async_runtime::spawn_blocking(move || -> Result<Option<Value>, CoreError> {
        let file = math_bank_core::archive::AbsoluteFile::open(&path)
            .map_err(|e| CoreError::InvalidInput(e.to_string()))?;
        let mut bytes = vec![];
        file.reader()
            .map_err(|e| CoreError::InvalidInput(e.to_string()))?
            .take(16 * 1024 * 1024 + 1)
            .read_to_end(&mut bytes)?;
        let sidecar = retrieval::parse(&bytes)?;
        let plan = w.retrieval_preview(&sidecar)?;
        Ok(Some(json!({"sidecar":sidecar,"plan":plan})))
    })
    .await
    .map_err(failed)?
    .map_err(Into::into)
}
#[tauri::command]
pub(crate) async fn retrieval_apply(
    window: tauri::WebviewWindow,
    workspace: tauri::State<'_, Arc<Workspace>>,
    workspace_session: String,
    sidecar: Sidecar,
    token: String,
) -> Result<Value, CommandError> {
    require_main(&window)?;
    let w = workspace.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        w.in_session(&workspace_session, |w| w.retrieval_apply(&sidecar, &token))
    })
    .await
    .map_err(failed)?
    .map_err(Into::into)
}
#[tauri::command]
pub(crate) async fn solution_review(
    window: tauri::WebviewWindow,
    workspace: tauri::State<'_, Arc<Workspace>>,
    workspace_session: String,
    request: Review,
) -> Result<Value, CommandError> {
    require_main(&window)?;
    let w = workspace.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        w.in_session(&workspace_session, |w| w.solution_review(&request))
    })
    .await
    .map_err(failed)?
    .map_err(Into::into)
}
#[tauri::command]
pub(crate) async fn recommendation_feedback(
    window: tauri::WebviewWindow,
    workspace: tauri::State<'_, Arc<Workspace>>,
    workspace_session: String,
    request: Feedback,
) -> Result<Value, CommandError> {
    require_main(&window)?;
    let w = workspace.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        w.in_session(&workspace_session, |w| w.recommendation_feedback(&request))
    })
    .await
    .map_err(failed)?
    .map_err(Into::into)
}
