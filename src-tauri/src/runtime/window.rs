use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};
use tauri::Emitter;

use crate::runtime::ALLOWED_ROUTES;

const MAIN_LABEL: &str = "main";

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
        .inner_size(1100.0, 720.0)
        .min_inner_size(760.0, 520.0)
        .build()
        .map_err(|_| "เปิดแอปไม่สำเร็จ".to_string())?;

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