use tauri::State;

use crate::app_state::AppState;
use crate::pipeline::openrouter_usage::{get_openrouter_usage, UsageResult};

#[tauri::command]
pub async fn get_usage(state: State<'_, AppState>) -> Result<Option<UsageResult>, String> {
    let settings = state.settings.get();
    let http = state.http.clone();
    Ok(get_openrouter_usage(&http, &settings).await)
}
