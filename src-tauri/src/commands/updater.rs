use tauri::{AppHandle, State};

use crate::runtime::updater::{UpdateStatus, UpdaterManager};

#[tauri::command]
pub fn get_update_status(
    app: AppHandle,
    updater: State<'_, UpdaterManager>,
) -> UpdateStatus {
    updater.status(&app)
}

#[tauri::command]
pub async fn check_for_updates(
    app: AppHandle,
    updater: State<'_, UpdaterManager>,
) -> Result<UpdateStatus, String> {
    Ok(updater.check_for_updates(&app).await)
}

#[tauri::command]
pub async fn download_update(
    app: AppHandle,
    updater: State<'_, UpdaterManager>,
) -> Result<UpdateStatus, String> {
    Ok(updater.download_update(&app).await)
}

#[tauri::command]
pub async fn install_update(
    app: AppHandle,
    updater: State<'_, UpdaterManager>,
) -> Result<UpdateStatus, String> {
    Ok(updater.install_update(&app).await)
}
