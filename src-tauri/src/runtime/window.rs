use std::sync::atomic::{AtomicBool, Ordering};

use tauri::tray::{MouseButton, MouseButtonState};
use tauri::{
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, WebviewUrl, WebviewWindowBuilder,
};

use crate::runtime::ALLOWED_ROUTES;

pub(crate) const MAIN_LABEL: &str = "main";
/// Electron `BrowserWindow` width/height. Those are the outer window, not the webview.
pub const MAIN_OUTER_WIDTH: f64 = 1080.0;
pub const MAIN_OUTER_HEIGHT: f64 = 720.0;
pub const MAIN_MIN_OUTER_WIDTH: f64 = 760.0;
pub const MAIN_MIN_OUTER_HEIGHT: f64 = 520.0;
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

/// Set while the main window is being built. Callers run on different
/// threads (tray, single-instance, commands), and Tauri registers a new
/// window's label only after the build, so two callers could both see
/// "no main window" and build two of them.
static MAIN_WINDOW_CREATING: AtomicBool = AtomicBool::new(false);

/// Clears the flag when the build finishes or fails.
struct CreatingGuard<'a>(&'a AtomicBool);

impl<'a> CreatingGuard<'a> {
    fn try_acquire(flag: &'a AtomicBool) -> Option<Self> {
        flag.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .ok()
            .map(|_| Self(flag))
    }
}

impl Drop for CreatingGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// A left click on the tray icon sends `Click` twice: button down and
/// button up. Open the window only on release.
pub fn is_tray_open_click(button: MouseButton, state: MouseButtonState) -> bool {
    button == MouseButton::Left && state == MouseButtonState::Up
}

fn focus_main(app: &AppHandle, win: &tauri::WebviewWindow, route: &str) {
    let _ = win.show();
    let _ = win.unminimize();
    let _ = win.set_focus();
    let _ = app.emit_to(MAIN_LABEL, "nav:goto", route);
}

pub async fn open_or_focus_main(app: &AppHandle, route: &str) -> Result<(), String> {
    let route = if ALLOWED_ROUTES.contains(&route) {
        route
    } else {
        "/"
    };

    if let Some(win) = app.get_webview_window(MAIN_LABEL) {
        focus_main(app, &win, route);
        return Ok(());
    }

    // Only one caller builds the window; the others return, because the
    // window being built is shown and focused anyway.
    let Some(_creating) = CreatingGuard::try_acquire(&MAIN_WINDOW_CREATING) else {
        return Ok(());
    };
    // Another caller may have finished building between the check and the flag.
    if let Some(win) = app.get_webview_window(MAIN_LABEL) {
        focus_main(app, &win, route);
        return Ok(());
    }

    let url = main_window_url(route);
    let win = WebviewWindowBuilder::new(app, MAIN_LABEL, url)
        .title("OpenPood")
        .inner_size(MAIN_OUTER_WIDTH, MAIN_OUTER_HEIGHT)
        .min_inner_size(MAIN_MIN_OUTER_WIDTH, MAIN_MIN_OUTER_HEIGHT)
        .build()
        .map_err(|_| "เปิดแอปไม่สำเร็จ".to_string())?;
    // Menu first, then size: set_size is the webview, and the menu is part of
    // the chrome we subtract so the outer window is Electron's 1080×720.
    crate::runtime::menu::attach_main_menu(app, &win).map_err(|_| "เปิดแอปไม่สำเร็จ".to_string())?;
    apply_outer_bounds(&win);
    let fitted = win.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        apply_outer_bounds(&fitted);
    });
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

/// Inner size that yields `outer` once `chrome` (title bar, menu, borders) is added.
pub fn inner_size_for_outer(
    outer_w: f64,
    outer_h: f64,
    chrome_w: f64,
    chrome_h: f64,
) -> (f64, f64) {
    (
        (outer_w - chrome_w).max(320.0),
        (outer_h - chrome_h).max(240.0),
    )
}

fn apply_outer_bounds(win: &tauri::WebviewWindow) {
    let scale = win.scale_factor().unwrap_or(1.0);
    let (Ok(outer), Ok(inner)) = (win.outer_size(), win.inner_size()) else {
        return;
    };
    let chrome_w = (outer.width as f64 - inner.width as f64) / scale;
    let chrome_h = (outer.height as f64 - inner.height as f64) / scale;
    let (width, height) =
        inner_size_for_outer(MAIN_OUTER_WIDTH, MAIN_OUTER_HEIGHT, chrome_w, chrome_h);
    let (min_w, min_h) = inner_size_for_outer(
        MAIN_MIN_OUTER_WIDTH,
        MAIN_MIN_OUTER_HEIGHT,
        chrome_w,
        chrome_h,
    );
    let _ = win.set_size(LogicalSize::new(width, height));
    let _ = win.set_min_size(Some(LogicalSize::new(min_w, min_h)));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_opens_only_on_left_button_release() {
        // One physical left click = Down then Up; only one may open the window.
        let opens = [MouseButtonState::Down, MouseButtonState::Up]
            .into_iter()
            .filter(|s| is_tray_open_click(MouseButton::Left, *s))
            .count();
        assert_eq!(opens, 1);
        assert!(!is_tray_open_click(
            MouseButton::Right,
            MouseButtonState::Up
        ));
        assert!(!is_tray_open_click(
            MouseButton::Middle,
            MouseButtonState::Up
        ));
    }

    #[test]
    fn creating_guard_lets_one_caller_build_at_a_time() {
        let flag = AtomicBool::new(false);
        let first = CreatingGuard::try_acquire(&flag);
        assert!(first.is_some());
        assert!(CreatingGuard::try_acquire(&flag).is_none());
        drop(first);
        assert!(CreatingGuard::try_acquire(&flag).is_some());
    }

    #[test]
    fn creating_guard_allows_one_winner_across_threads() {
        use std::sync::{Arc, Barrier};
        let flag: &'static AtomicBool = Box::leak(Box::new(AtomicBool::new(false)));
        let barrier = Arc::new(Barrier::new(8));
        let winners: usize = (0..8)
            .map(|_| {
                let barrier = barrier.clone();
                std::thread::spawn(move || {
                    barrier.wait();
                    // Hold the guard while every thread has tried once.
                    let guard = CreatingGuard::try_acquire(flag);
                    let won = guard.is_some();
                    std::thread::sleep(std::time::Duration::from_millis(50));
                    drop(guard);
                    won as usize
                })
            })
            .collect::<Vec<_>>()
            .into_iter()
            .map(|h| h.join().unwrap())
            .sum();
        assert_eq!(winners, 1);
    }

    #[test]
    fn outer_1080_by_720_shrinks_the_webview_by_the_chrome() {
        assert_eq!(
            inner_size_for_outer(MAIN_OUTER_WIDTH, MAIN_OUTER_HEIGHT, 2.0, 58.0),
            (1078.0, 662.0)
        );
        assert_eq!(
            inner_size_for_outer(MAIN_MIN_OUTER_WIDTH, MAIN_MIN_OUTER_HEIGHT, 2.0, 58.0),
            (758.0, 462.0)
        );
        assert_eq!(
            inner_size_for_outer(MAIN_OUTER_WIDTH, MAIN_OUTER_HEIGHT, 0.0, 0.0),
            (1080.0, 720.0)
        );
    }
}
