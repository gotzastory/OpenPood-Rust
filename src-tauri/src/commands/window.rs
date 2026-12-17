use tauri::{AppHandle, State, WebviewWindow};

use crate::app_state::AppState;
use crate::runtime::widget::{self, WIDGET_LABEL};
use crate::runtime::window::open_or_focus_main;

// Not async: a sync command runs in the order it was sent, so a quick release
// can never overtake its press.
#[tauri::command]
pub fn widget_drag_start(app: AppHandle, window: WebviewWindow) {
    if window.label() == WIDGET_LABEL {
        widget::start_drag(&app);
    }
}

#[tauri::command]
pub fn widget_drag_end(app: AppHandle, window: WebviewWindow) {
    if window.label() == WIDGET_LABEL {
        widget::end_drag(&app);
    }
}

#[tauri::command]
pub fn widget_show_menu(app: AppHandle, window: WebviewWindow) {
    if window.label() == WIDGET_LABEL {
        widget::show_menu(&app);
    }
}

#[tauri::command]
pub async fn open_main_window(state: State<'_, AppState>, route: Option<String>) -> Result<(), String> {
    let route = route.unwrap_or_else(|| "/".to_string());
    open_or_focus_main(&state.app_handle, &route).await
}