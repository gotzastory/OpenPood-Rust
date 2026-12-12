use tauri::State;

use crate::app_state::AppState;
use crate::storage::app_profiles::AppProfile;

#[tauri::command]
pub fn list_app_profiles(state: State<'_, AppState>) -> Vec<AppProfile> {
    state.app_profiles.list()
}

#[tauri::command]
pub fn upsert_app_profile(
    state: State<'_, AppState>,
    profile: AppProfile,
) -> Result<Vec<AppProfile>, String> {
    state.app_profiles.upsert(profile)
}

#[tauri::command(rename_all = "camelCase")]
pub fn delete_app_profile(
    state: State<'_, AppState>,
    process_name: String,
) -> Result<Vec<AppProfile>, String> {
    state.app_profiles.remove(&process_name)
}
