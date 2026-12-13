use tauri::State;

use crate::app_state::AppState;
use crate::storage::history::{HistoryEntry, HistoryStats};

#[tauri::command]
pub fn list_history(state: State<'_, AppState>) -> Vec<HistoryEntry> {
    state.history.list()
}

#[tauri::command]
pub fn history_stats(state: State<'_, AppState>) -> HistoryStats {
    state.history.stats()
}

#[tauri::command]
pub fn clear_history(state: State<'_, AppState>) -> Result<Vec<HistoryEntry>, String> {
    let cleared = state.history.clear()?;
    state.emit_history_updated();
    Ok(cleared)
}

#[tauri::command]
pub fn delete_history_entry(
    state: State<'_, AppState>,
    id: String,
) -> Result<Vec<HistoryEntry>, String> {
    let remaining = state.history.delete(&id)?;
    state.emit_history_updated();
    Ok(remaining)
}