use tauri::{AppHandle, WebviewWindow};

use crate::runtime::widget::{self, WIDGET_LABEL};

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
