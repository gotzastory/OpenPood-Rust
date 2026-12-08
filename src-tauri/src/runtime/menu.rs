//! English File / Edit / View / Window bar, matching Electron 43's default
//! Windows menu, plus the Thai tray menu from Electron's `createTray`.

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::{AppHandle, Manager, WebviewWindow};

use super::window::MAIN_LABEL;

const ZOOM_MIN: f64 = 0.5;
const ZOOM_MAX: f64 = 3.0;
const ZOOM_STEP: f64 = 0.1;

static ZOOM_MILLI: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1_000);

/// Top-level menus and their item labels, in Electron 43's Windows order.
pub fn main_menu_layout() -> &'static [(&'static str, &'static [&'static str])] {
    &[
        ("File", &["Exit"]),
        (
            "Edit",
            &[
                "Undo",
                "Redo",
                "—",
                "Cut",
                "Copy",
                "Paste",
                "Delete",
                "—",
                "Select All",
            ],
        ),
        (
            "View",
            &[
                "Reload",
                "Force Reload",
                "Toggle Developer Tools",
                "—",
                "Actual Size",
                "Zoom In",
                "Zoom Out",
                "—",
                "Toggle Full Screen",
            ],
        ),
        ("Window", &["Minimize", "Zoom", "Close"]),
    ]
}

/// Tray rows. Settings and Check for updates both open Settings, as Electron does.
pub fn tray_layout() -> &'static [(&'static str, &'static str)] {
    &[
        ("open_app", "เปิดแอป"),
        ("open_settings", "ตั้งค่า"),
        ("open_update", "อัปเดตเวอร์ชัน"),
        ("quit", "ออกจากโปรแกรม"),
    ]
}

pub enum TrayAction {
    OpenHome,
    OpenSettings,
    Quit,
}

pub fn tray_action(id: &str) -> Option<TrayAction> {
    match id {
        "open_app" => Some(TrayAction::OpenHome),
        "open_settings" | "open_update" => Some(TrayAction::OpenSettings),
        "quit" => Some(TrayAction::Quit),
        _ => None,
    }
}

pub fn install_tray(app: &tauri::App) -> tauri::Result<()> {
    let rows = tray_layout();
    let open = MenuItem::with_id(app, rows[0].0, rows[0].1, true, None::<&str>)?;
    let settings = MenuItem::with_id(app, rows[1].0, rows[1].1, true, None::<&str>)?;
    let update = MenuItem::with_id(app, rows[2].0, rows[2].1, true, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, rows[3].0, rows[3].1, true, None::<&str>)?;
    let tray_menu = Menu::with_items(app, &[&open, &settings, &update, &separator, &quit])?;

    let mut tray_builder = tauri::tray::TrayIconBuilder::new()
        .menu(&tray_menu)
        .tooltip("OpenPood")
        .show_menu_on_left_click(false);
    if let Some(icon) = app.default_window_icon() {
        tray_builder = tray_builder.icon(icon.clone());
    }
    let _tray = tray_builder
        .on_menu_event(|app, event| dispatch_tray(app, event.id.as_ref()))
        .on_tray_icon_event(|tray, event| {
            if let tauri::tray::TrayIconEvent::Click {
                button,
                button_state,
                ..
            } = event
            {
                if !super::window::is_tray_open_click(button, button_state) {
                    return;
                }
                let app = tray.app_handle().clone();
                tauri::async_runtime::spawn(async move {
                    let _ = super::window::open_or_focus_main(&app, "/").await;
                });
            }
        })
        .build(app)?;
    Ok(())
}

fn dispatch_tray(app: &AppHandle, id: &str) {
    match tray_action(id) {
        Some(TrayAction::OpenHome) => {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                let _ = super::window::open_or_focus_main(&app, "/").await;
            });
        }
        Some(TrayAction::OpenSettings) => {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                let _ = super::window::open_or_focus_main(&app, "/settings").await;
            });
        }
        Some(TrayAction::Quit) => app.exit(0),
        None => {}
    }
}

pub fn attach_main_menu(app: &AppHandle, window: &WebviewWindow) -> tauri::Result<()> {
    let menu = build_main_menu(app)?;
    window.set_menu(menu)?;
    let handle = app.clone();
    window.on_menu_event(move |_window, event| {
        handle_view_or_window(&handle, event.id.as_ref());
    });
    Ok(())
}

fn build_main_menu(app: &AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    let layout = main_menu_layout();
    let exit = PredefinedMenuItem::quit(app, Some(layout[0].1[0]))?;
    let file = Submenu::with_items(app, layout[0].0, true, &[&exit])?;

    let edit_items = layout[1].1;
    let undo = PredefinedMenuItem::undo(app, Some(edit_items[0]))?;
    let redo = PredefinedMenuItem::redo(app, Some(edit_items[1]))?;
    let sep_edit_1 = PredefinedMenuItem::separator(app)?;
    let cut = PredefinedMenuItem::cut(app, Some(edit_items[3]))?;
    let copy = PredefinedMenuItem::copy(app, Some(edit_items[4]))?;
    let paste = PredefinedMenuItem::paste(app, Some(edit_items[5]))?;
    let delete = MenuItem::with_id(app, "edit-delete", edit_items[6], true, None::<&str>)?;
    let sep_edit_2 = PredefinedMenuItem::separator(app)?;
    let select_all = PredefinedMenuItem::select_all(app, Some(edit_items[8]))?;
    let edit = Submenu::with_items(
        app,
        layout[1].0,
        true,
        &[
            &undo,
            &redo,
            &sep_edit_1,
            &cut,
            &copy,
            &paste,
            &delete,
            &sep_edit_2,
            &select_all,
        ],
    )?;

    let view_items = layout[2].1;
    let reload = MenuItem::with_id(app, "view-reload", view_items[0], true, Some("CmdOrCtrl+R"))?;
    let force = MenuItem::with_id(
        app,
        "view-force-reload",
        view_items[1],
        true,
        Some("Shift+CmdOrCtrl+R"),
    )?;
    let devtools = MenuItem::with_id(
        app,
        "view-devtools",
        view_items[2],
        true,
        Some("CmdOrCtrl+Shift+I"),
    )?;
    let sep_view_1 = PredefinedMenuItem::separator(app)?;
    let actual = MenuItem::with_id(
        app,
        "view-actual-size",
        view_items[4],
        true,
        Some("CmdOrCtrl+0"),
    )?;
    let zoom_in = MenuItem::with_id(
        app,
        "view-zoom-in",
        view_items[5],
        true,
        Some("CmdOrCtrl+Plus"),
    )?;
    let zoom_out = MenuItem::with_id(
        app,
        "view-zoom-out",
        view_items[6],
        true,
        Some("CmdOrCtrl+Minus"),
    )?;
    let sep_view_2 = PredefinedMenuItem::separator(app)?;
    let fullscreen = PredefinedMenuItem::fullscreen(app, Some(view_items[8]))?;
    let view = Submenu::with_items(
        app,
        layout[2].0,
        true,
        &[
            &reload,
            &force,
            &devtools,
            &sep_view_1,
            &actual,
            &zoom_in,
            &zoom_out,
            &sep_view_2,
            &fullscreen,
        ],
    )?;

    let window_items = layout[3].1;
    let minimize = PredefinedMenuItem::minimize(app, Some(window_items[0]))?;
    let zoom = MenuItem::with_id(app, "window-zoom", window_items[1], true, None::<&str>)?;
    let close = PredefinedMenuItem::close_window(app, Some(window_items[2]))?;
    let window_menu = Submenu::with_items(app, layout[3].0, true, &[&minimize, &zoom, &close])?;

    Menu::with_items(app, &[&file, &edit, &view, &window_menu])
}

fn handle_view_or_window(app: &AppHandle, id: &str) {
    let Some(webview) = app.get_webview_window(MAIN_LABEL) else {
        return;
    };
    match id {
        "view-reload" | "view-force-reload" => {
            let _ = webview.eval("location.reload()");
        }
        "view-devtools" => {
            if webview.is_devtools_open() {
                webview.close_devtools();
            } else {
                webview.open_devtools();
            }
        }
        "view-actual-size" => set_zoom(&webview, 1.0),
        "view-zoom-in" => step_zoom(&webview, ZOOM_STEP),
        "view-zoom-out" => step_zoom(&webview, -ZOOM_STEP),
        "window-zoom" => {
            if webview.is_maximized().unwrap_or(false) {
                let _ = webview.unmaximize();
            } else {
                let _ = webview.maximize();
            }
        }
        "edit-delete" => {
            let _ = webview.eval("document.execCommand('delete')");
        }
        _ => {}
    }
}

fn set_zoom(webview: &WebviewWindow, factor: f64) {
    let factor = factor.clamp(ZOOM_MIN, ZOOM_MAX);
    ZOOM_MILLI.store(
        (factor * 1000.0).round() as u32,
        std::sync::atomic::Ordering::Relaxed,
    );
    let _ = webview.set_zoom(factor);
}

fn step_zoom(webview: &WebviewWindow, delta: f64) {
    let current = ZOOM_MILLI.load(std::sync::atomic::Ordering::Relaxed) as f64 / 1000.0;
    set_zoom(webview, current + delta);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn main_menu_matches_electron_43_windows_roles() {
        let layout = main_menu_layout();
        assert_eq!(
            layout.iter().map(|(label, _)| *label).collect::<Vec<_>>(),
            vec!["File", "Edit", "View", "Window"]
        );
        assert_eq!(layout[0].1, &["Exit"]);
        assert_eq!(
            layout[1].1,
            &[
                "Undo",
                "Redo",
                "—",
                "Cut",
                "Copy",
                "Paste",
                "Delete",
                "—",
                "Select All"
            ]
        );
        assert_eq!(
            layout[2].1,
            &[
                "Reload",
                "Force Reload",
                "Toggle Developer Tools",
                "—",
                "Actual Size",
                "Zoom In",
                "Zoom Out",
                "—",
                "Toggle Full Screen",
            ]
        );
        assert_eq!(layout[3].1, &["Minimize", "Zoom", "Close"]);
    }

    #[test]
    fn tray_is_four_thai_items_and_update_opens_settings() {
        let labels: Vec<_> = tray_layout().iter().map(|(_, label)| *label).collect();
        assert_eq!(
            labels,
            vec!["เปิดแอป", "ตั้งค่า", "อัปเดตเวอร์ชัน", "ออกจากโปรแกรม"]
        );
        assert!(matches!(
            tray_action("open_app"),
            Some(TrayAction::OpenHome)
        ));
        assert!(matches!(
            tray_action("open_settings"),
            Some(TrayAction::OpenSettings)
        ));
        assert!(matches!(
            tray_action("open_update"),
            Some(TrayAction::OpenSettings)
        ));
        assert!(matches!(tray_action("quit"), Some(TrayAction::Quit)));
        assert!(tray_action("nope").is_none());
    }
}
