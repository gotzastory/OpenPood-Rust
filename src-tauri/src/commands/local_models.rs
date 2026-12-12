use tauri::State;

use crate::app_state::AppState;
use crate::models::{LocalModelInfo, LocalRuntimeInfo};

#[tauri::command]
pub fn list_local_models(state: State<'_, AppState>) -> Vec<LocalModelInfo> {
    state.local_models.list_models()
}

#[tauri::command]
pub async fn download_local_model(
    state: State<'_, AppState>,
    model_id: String,
) -> Result<LocalModelInfo, String> {
    state
        .local_models
        .download_model(&state.http, &model_id, |progress| {
            state.emit_local_model_progress(&progress);
        })
        .await
}

#[tauri::command]
pub fn cancel_local_model_download(state: State<'_, AppState>, model_id: String) -> bool {
    state.local_models.cancel_download(&model_id)
}

#[tauri::command]
pub fn delete_local_model(state: State<'_, AppState>, model_id: String) -> Result<(), String> {
    state
        .local_models
        .delete_model(&model_id, state.runs.is_busy())
}

#[tauri::command]
pub fn unload_local_model(state: State<'_, AppState>) -> bool {
    state.local_models.unload_model()
}

#[tauri::command]
pub fn get_local_runtime_info(state: State<'_, AppState>) -> LocalRuntimeInfo {
    state.local_models.runtime_info()
}
