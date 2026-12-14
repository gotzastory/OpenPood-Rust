use tauri::{AppHandle, State};

use crate::runtime::updater::{UpdateStatus, UpdaterManager, WhatsNew};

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

#[tauri::command]
pub fn get_whats_new(updater: State<'_, UpdaterManager>) -> Option<WhatsNew> {
    updater.whats_new()
}

#[tauri::command]
pub fn ack_whats_new(
    version: String,
    updater: State<'_, UpdaterManager>,
) -> Result<(), String> {
    let trimmed = version.trim();
    if trimmed.is_empty() || trimmed.len() > 32 {
        return Err("เลขเวอร์ชันไม่ถูกต้อง".into());
    }
    updater.ack_whats_new(trimmed);
    Ok(())
}
