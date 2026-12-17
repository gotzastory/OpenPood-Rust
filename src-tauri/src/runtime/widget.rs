//! The floating recording widget window.

use tauri::{AppHandle, Manager, PhysicalPosition};

const WIDGET_LABEL: &str = "widget";
/// Gap above the taskbar / work-area bottom edge.
const WIDGET_BOTTOM_MARGIN_LOGICAL: f64 = 16.0;

/// Pin the always-on-top recording pill to the bottom-center of the current monitor work area.
pub fn place_widget_bottom_center(app: &AppHandle) {
    let Some(win) = app.get_webview_window(WIDGET_LABEL) else {
        return;
    };
    let Ok(Some(monitor)) = win.current_monitor() else {
        return;
    };
    let Ok(size) = win.outer_size() else {
        return;
    };
    let work = monitor.work_area();
    let margin = (WIDGET_BOTTOM_MARGIN_LOGICAL * monitor.scale_factor()).round() as i32;
    let x = work.position.x + (work.size.width as i32 - size.width as i32) / 2;
    let y = work.position.y + work.size.height as i32 - size.height as i32 - margin;
    let _ = win.set_position(PhysicalPosition::new(x, y.max(work.position.y)));
}
