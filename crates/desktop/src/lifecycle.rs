use crate::{CommandError, require_main, tasks::Tasks};
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use tauri::{Emitter, Manager};
#[derive(Default)]
pub(crate) struct Lifecycle {
    dirty: AtomicBool,
    authorized: AtomicBool,
}
#[tauri::command]
pub(crate) fn unsaved_state(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, Lifecycle>,
    dirty: bool,
) -> Result<(), CommandError> {
    require_main(&window)?;
    state.dirty.store(dirty, Ordering::SeqCst);
    Ok(())
}
#[tauri::command]
pub(crate) fn app_state(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, Lifecycle>,
    tasks: tauri::State<'_, Arc<Tasks>>,
) -> Result<Value, CommandError> {
    require_main(&window)?;
    Ok(json!({"dirty":state.dirty.load(Ordering::SeqCst),"busy":tasks.active()}))
}
#[tauri::command]
pub(crate) fn app_exit(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    state: tauri::State<'_, Lifecycle>,
    tasks: tauri::State<'_, Arc<Tasks>>,
) -> Result<(), CommandError> {
    require_main(&window)?;
    if tasks.active() || state.dirty.load(Ordering::SeqCst) {
        return Err(CommandError {
            code: "exit_pending".into(),
            message: "请先保存编辑并等待任务完成".into(),
            details: None,
        });
    }
    state.authorized.store(true, Ordering::SeqCst);
    app.exit(0);
    Ok(())
}
pub(crate) fn window_event(window: &tauri::Window, event: &tauri::WindowEvent) {
    crate::export_service::viewer_event(window, event);
    if window.label() != "main" {
        return;
    }
    let Some(state) = window.app_handle().try_state::<Lifecycle>() else {
        return;
    };
    if state.authorized.load(Ordering::SeqCst) {
        return;
    }
    if let tauri::WindowEvent::CloseRequested { api, .. } = event {
        let busy = window
            .app_handle()
            .try_state::<Arc<Tasks>>()
            .is_some_and(|tasks| tasks.active());
        let dirty = state.dirty.load(Ordering::SeqCst);
        api.prevent_close();
        if busy || dirty {
            let _ = window.emit("close-requested", json!({"busy":busy,"dirty":dirty}));
        } else {
            state.authorized.store(true, Ordering::SeqCst);
            window.app_handle().exit(0);
        }
    }
}
