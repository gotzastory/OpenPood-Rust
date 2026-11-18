use tauri::AppHandle;
use tauri_plugin_autostart::ManagerExt;

pub fn apply_launch_at_startup(app: &AppHandle, enabled: bool) {
    let autostart = app.autolaunch();
    if enabled {
        let _ = autostart.enable();
    } else {
        let _ = autostart.disable();
    }
}