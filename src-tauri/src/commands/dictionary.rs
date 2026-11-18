use tauri::State;

use crate::app_state::AppState;
use crate::storage::dictionary::CorrectionRule;

#[tauri::command]
pub fn list_dictionary(state: State<'_, AppState>) -> Vec<String> {
    state.dictionary.list_words()
}

#[tauri::command]
pub fn set_dictionary(state: State<'_, AppState>, words: Vec<String>) -> Result<Vec<String>, String> {
    state.dictionary.set_words(words)
}

#[tauri::command]
pub fn list_corrections(state: State<'_, AppState>) -> Vec<CorrectionRule> {
    state.dictionary.list_corrections()
}

#[tauri::command]
pub fn set_corrections(
    state: State<'_, AppState>,
    rules: Vec<CorrectionRule>,
) -> Result<Vec<CorrectionRule>, String> {
    state.dictionary.set_corrections(rules)
}