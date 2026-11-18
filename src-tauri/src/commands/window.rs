use tauri::State;

use crate::app_state::AppState;
use crate::runtime::window::open_or_focus_main;

#[tauri::command]
pub async fn open_main_window(state: State<'_, AppState>, route: Option<String>) -> Result<(), String> {
    let route = route.unwrap_or_else(|| "/".to_string());
    open_or_focus_main(&state.app_handle, &route).await
}