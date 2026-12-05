use tauri::{AppHandle, Manager, PhysicalPosition, WebviewUrl, WebviewWindowBuilder};
use tauri::Emitter;

use crate::runtime::ALLOWED_ROUTES;

const MAIN_LABEL: &str = "main";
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

pub async fn open_or_focus_main(app: &AppHandle, route: &str) -> Result<(), String> {
    let route = if ALLOWED_ROUTES.contains(&route) {
        route
    } else {
        "/"
    };

    if let Some(win) = app.get_webview_window(MAIN_LABEL) {
        let _ = win.show();
        let _ = win.unminimize();
        let _ = win.set_focus();
        let _ = app.emit_to(MAIN_LABEL, "nav:goto", route);
        return Ok(());
    }

    let url = main_window_url(route);
    let win = WebviewWindowBuilder::new(app, MAIN_LABEL, url)
        .title("OpenPood")
        .inner_size(1080.0, 720.0)
        .min_inner_size(760.0, 520.0)
        .build()
        .map_err(|_| "เปิดแอปไม่สำเร็จ".to_string())?;
    // Onboarding mic test and Settings mic list run in this window (Issue #2).
    crate::runtime::mic_permission::allow_app_microphone(&win);

    let handle = app.clone();
    win.on_window_event(move |event| {
        if let tauri::WindowEvent::CloseRequested { api, .. } = event {
            api.prevent_close();
            if let Some(window) = handle.get_webview_window(MAIN_LABEL) {
                let _ = window.hide();
            }
        }
    });

    Ok(())
}

fn main_window_url(route: &str) -> WebviewUrl {
    let (surface, hash) = if route == "/onboarding" {
        ("onboarding", "/onboarding")
    } else if route == "/" {
        ("main", "/")
    } else {
        ("main", route)
    };
    if cfg!(debug_assertions) {
        WebviewUrl::External(
            format!("http://localhost:1420/index.html?surface={surface}#{hash}")
                .parse()
                .expect("dev url"),
        )
    } else {
        WebviewUrl::App(format!("index.html?surface={surface}#{hash}").into())
    }
}

pub async fn ensure_onboarding_if_needed(app: &AppHandle, onboarding_completed: bool) {
    if !onboarding_completed {
        let _ = open_or_focus_main(app, "/onboarding").await;
    }
}