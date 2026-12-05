use crate::{CommandError, query, query_in_session, require_main};
use math_bank_core::{Workspace, taxonomy::TaxonomyTerm, taxonomy_workflow::{LookupRequest,BatchTagRequest}};
use serde_json::{Map, Value, json};
use std::sync::Arc;

#[tauri::command]
pub(crate) async fn question_create(window:tauri::WebviewWindow,workspace:tauri::State<'_,Arc<Workspace>>,workspace_session:String,changes:Map<String,Value>)->Result<Value,CommandError>{require_main(&window)?;query_in_session(workspace.inner().clone(),workspace_session,move|workspace|workspace.question_create_with_renderers(changes,&crate::course_files::NativeEditedAssetValidator,&crate::course_files::NativeFormulaRenderer)).await}

#[tauri::command]
pub(crate) async fn question_update(
    window: tauri::WebviewWindow,
    workspace: tauri::State<'_, Arc<Workspace>>,
    workspace_session: String,
    id: i64,
    expected_revision: i64,
    changes: Map<String, Value>,
) -> Result<Value, CommandError> {
    require_main(&window)?;
    query_in_session(workspace.inner().clone(), workspace_session, move |workspace| {
        workspace.question_update_with_renderers(id, expected_revision, changes, &crate::course_files::NativeEditedAssetValidator,&crate::course_files::NativeFormulaRenderer)
    })
    .await
}

#[tauri::command]
pub(crate) async fn question_delete(
    window: tauri::WebviewWindow,
    workspace: tauri::State<'_, Arc<Workspace>>,
    workspace_session: String,
    id: i64,
) -> Result<Value, CommandError> {
    require_main(&window)?;
    query_in_session(workspace.inner().clone(), workspace_session, move |workspace| {
        workspace.question_delete(id)
    })
    .await
}

#[tauri::command]
pub(crate) async fn recommendations_list(
    window: tauri::WebviewWindow,
    workspace: tauri::State<'_, Arc<Workspace>>,
    question_id: i64,
    limit: i64,
) -> Result<Value, CommandError> {
    require_main(&window)?;
    query(workspace.inner().clone(), move |workspace| {
        workspace.recommendations_list(question_id, limit)
    })
    .await
}

macro_rules! read_command {
    ($command:ident, $method:ident) => {
        #[tauri::command]
        pub(crate) async fn $command(
            window: tauri::WebviewWindow,
            workspace: tauri::State<'_, Arc<Workspace>>,
        ) -> Result<Value, CommandError> {
            require_main(&window)?;
            query(workspace.inner().clone(), move |workspace| {
                Ok(json!(workspace.$method()?))
            })
            .await
        }
    };
}
macro_rules! identity_command {
    ($command:ident, $method:ident) => {
        #[tauri::command]
        pub(crate) async fn $command(
            window: tauri::WebviewWindow,
            workspace: tauri::State<'_, Arc<Workspace>>,
            workspace_session: String,
            id: i64,
        ) -> Result<Value, CommandError> {
            require_main(&window)?;
            query_in_session(workspace.inner().clone(), workspace_session, move |workspace| {
                workspace.$method(id)
            })
            .await
        }
    };
}
macro_rules! create_command {
    ($command:ident, $method:ident) => {
        #[tauri::command]
        pub(crate) async fn $command(
            window: tauri::WebviewWindow,
            workspace: tauri::State<'_, Arc<Workspace>>,
            workspace_session: String,
            patch: Value,
        ) -> Result<Value, CommandError> {
            require_main(&window)?;
            query_in_session(workspace.inner().clone(), workspace_session, move |workspace| {
                workspace.$method(&patch)
            })
            .await
        }
    };
}
macro_rules! patch_command {
    ($command:ident, $method:ident) => {
        #[tauri::command]
        pub(crate) async fn $command(
            window: tauri::WebviewWindow,
            workspace: tauri::State<'_, Arc<Workspace>>,
            workspace_session: String,
            id: i64,
            patch: Value,
        ) -> Result<Value, CommandError> {
            require_main(&window)?;
            query_in_session(workspace.inner().clone(), workspace_session, move |workspace| {
                workspace.$method(id, &patch)
            })
            .await
        }
    };
}

read_command!(taxonomy_list, taxonomy_list);

#[tauri::command]
pub(crate) async fn taxonomy_create(
    window: tauri::WebviewWindow, workspace: tauri::State<'_, Arc<Workspace>>,
    workspace_session: String, term: TaxonomyTerm,
) -> Result<Value, CommandError> {
    require_main(&window)?;
    query_in_session(workspace.inner().clone(), workspace_session, move |workspace| {
        workspace.taxonomy_create(term)?; Ok(json!({"ok":true}))
    }).await
}

#[tauri::command]
pub(crate) async fn taxonomy_update(
    window: tauri::WebviewWindow, workspace: tauri::State<'_, Arc<Workspace>>,
    workspace_session: String, term_id: String, term: TaxonomyTerm,
) -> Result<Value, CommandError> {
    require_main(&window)?;
    query_in_session(workspace.inner().clone(), workspace_session, move |workspace| {
        workspace.taxonomy_update(&term_id,term)?; Ok(json!({"ok":true}))
    }).await
}

#[tauri::command]
pub(crate) async fn taxonomy_reverse_lookup(
    window: tauri::WebviewWindow, workspace: tauri::State<'_, Arc<Workspace>>,
    workspace_session: String, request: LookupRequest,
) -> Result<Value, CommandError> {
    require_main(&window)?;
    query_in_session(workspace.inner().clone(), workspace_session, move |workspace| {
        workspace.taxonomy_reverse_lookup(&request)
    }).await
}

#[tauri::command]
pub(crate) async fn questions_batch_tag(
    window: tauri::WebviewWindow, workspace: tauri::State<'_, Arc<Workspace>>,
    workspace_session: String, request: BatchTagRequest,
) -> Result<Value, CommandError> {
    require_main(&window)?;
    query_in_session(workspace.inner().clone(), workspace_session, move |workspace| {
        workspace.questions_batch_tag(&request)
    }).await
}

read_command!(baskets_list, baskets_list);
identity_command!(baskets_get, basket_get);
create_command!(baskets_create, basket_create);
patch_command!(baskets_update, basket_update);
identity_command!(baskets_delete, basket_delete);
identity_command!(mistakes_get, mistake_get);
create_command!(mistakes_create, mistake_create);
patch_command!(mistakes_update, mistake_update);
patch_command!(mistake_review, mistake_review_append);
identity_command!(mistakes_delete, mistake_delete);

#[tauri::command]
pub(crate) async fn mistake_practice_list(
    window: tauri::WebviewWindow,
    workspace: tauri::State<'_, Arc<Workspace>>,
    workspace_session: String,
    mistake_id: i64,
) -> Result<Value, CommandError> {
    require_main(&window)?;
    query_in_session(workspace.inner().clone(), workspace_session, move |workspace| {
        workspace.mistake_practice_list(mistake_id)
    }).await
}

#[tauri::command]
pub(crate) async fn mistake_practice_update(
    window: tauri::WebviewWindow,
    workspace: tauri::State<'_, Arc<Workspace>>,
    workspace_session: String,
    mistake_id: i64,
    patch: Value,
) -> Result<Value, CommandError> {
    require_main(&window)?;
    query_in_session(workspace.inner().clone(), workspace_session, move |workspace| {
        workspace.mistake_practice_update(mistake_id, &patch)
    }).await
}

#[tauri::command]
pub(crate) async fn baskets_questions(
    window: tauri::WebviewWindow,
    workspace: tauri::State<'_, Arc<Workspace>>,
    id: i64,
) -> Result<Value, CommandError> {
    require_main(&window)?;
    query(workspace.inner().clone(), move |workspace| {
        Ok(json!(workspace.basket_questions_cards(id)?))
    })
    .await
}

#[tauri::command]
pub(crate) async fn questions_get_many(
    window: tauri::WebviewWindow,
    workspace: tauri::State<'_, Arc<Workspace>>,
    ids: Vec<i64>,
) -> Result<Value, CommandError> {
    require_main(&window)?;
    query(workspace.inner().clone(), move |workspace| {
        Ok(json!(workspace.questions_get_many_cards(&ids)?))
    })
    .await
}

#[tauri::command]
pub(crate) async fn mistakes_list(
    window: tauri::WebviewWindow,
    workspace: tauri::State<'_, Arc<Workspace>>,
    status: String,
) -> Result<Value, CommandError> {
    require_main(&window)?;
    query(workspace.inner().clone(), move |workspace| {
        Ok(json!(workspace.mistakes_list_cards(&status)?))
    })
    .await
}

read_command!(curriculum_tree, curriculum_tree);
#[tauri::command]
pub(crate) async fn curriculum_question(window:tauri::WebviewWindow,workspace:tauri::State<'_,Arc<Workspace>>,id:i64)->Result<Value,CommandError>{require_main(&window)?;query(workspace.inner().clone(),move|w|w.curriculum_question(id)).await}
#[tauri::command]
pub(crate) async fn curriculum_browse(window:tauri::WebviewWindow,workspace:tauri::State<'_,Arc<Workspace>>,id:i64,limit:i64)->Result<Value,CommandError>{require_main(&window)?;query(workspace.inner().clone(),move|w|w.curriculum_browse(id,limit)).await}
#[tauri::command]
pub(crate) async fn curriculum_place(window:tauri::WebviewWindow,workspace:tauri::State<'_,Arc<Workspace>>,workspace_session:String,request:math_bank_core::curriculum::PlacementRequest)->Result<Value,CommandError>{require_main(&window)?;query_in_session(workspace.inner().clone(),workspace_session,move|w|w.curriculum_place(&request)).await}
#[tauri::command]
pub(crate) async fn curriculum_bind_lesson(window:tauri::WebviewWindow,workspace:tauri::State<'_,Arc<Workspace>>,workspace_session:String,request:math_bank_core::curriculum::LessonRequest)->Result<Value,CommandError>{require_main(&window)?;query_in_session(workspace.inner().clone(),workspace_session,move|w|w.curriculum_bind_lesson(&request)).await}
