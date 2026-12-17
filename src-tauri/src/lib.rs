mod app_state;
mod commands;
mod crypto;
mod models;
mod pipeline;
mod runtime;
mod storage;
mod windows_host;

use app_state::AppState;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{TrayIconBuilder, TrayIconEvent};
use tauri::Manager;

pub fn notify_failure(app: &tauri::AppHandle, title: &str, body: &str) -> Result<(), String> {
    use tauri_plugin_notification::NotificationExt;
    app.notification()
        .builder()
        .title(title)
        .body(body)
        .show()
        .map_err(|e| e.to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let mut builder = tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_autostart::Builder::new().build())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    runtime::hotkeys::on_global_shortcut_event(app, shortcut, event.state);
                })
                .build(),
        )
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            let handle = app.clone();
            handle
                .state::<runtime::updater::UpdaterManager>()
                .trigger(runtime::updater::CheckReason::TrayOpen);
            tauri::async_runtime::spawn(async move {
                let _ = runtime::window::open_or_focus_main(&handle, "/").await;
            });
        }));

    builder = builder.setup(|app| {
        let handle = app.handle().clone();
        let state = AppState::new(handle.clone());
        let settings_warning = state.settings.take_load_warning();
        let profiles_warning = state.app_profiles.take_load_warning();
        let dictionary_warning = state.dictionary.take_load_warning();
        app.manage(state);
        if let Some(backup_path) = settings_warning {
            eprintln!("[settings] corrupt config backed up to {backup_path}");
            let _ = notify_failure(
                &handle,
                "ไฟล์ตั้งค่าเสียหาย",
                &format!("คืนค่าเริ่มต้นแล้ว สำรองไฟล์เดิมไว้ที่ {backup_path}"),
            );
        }
        if let Some(backup_path) = profiles_warning {
            eprintln!("[app_profiles] corrupt profiles backed up to {backup_path}");
            let _ = notify_failure(
                &handle,
                "โปรไฟล์แอปเสียหาย",
                &format!("คืนค่าเริ่มต้นแล้ว สำรองไฟล์เดิมไว้ที่ {backup_path}"),
            );
        }
        if let Some(backup_path) = dictionary_warning {
            eprintln!("[dictionary] corrupt dictionary backed up to {backup_path}");
            let _ = notify_failure(
                &handle,
                "ไฟล์พจนานุกรมเสียหาย",
                &format!("เริ่มพจนานุกรมว่างแล้ว สำรองไฟล์เดิมไว้ที่ {backup_path}"),
            );
        }
        app.manage(runtime::hotkeys::HotkeyRegistry::new());
        let initial_onboarding_completed = app.state::<AppState>().settings.get().onboarding_completed;
        app.manage(runtime::updater::UpdaterManager::new(
            app.package_info().version.to_string(),
            initial_onboarding_completed,
        ));
        runtime::updater::UpdaterManager::start_background_checks(handle.clone());

        // Periodically unload idle local Whisper models to reclaim RAM/VRAM.
        tauri::async_runtime::spawn(async move {
            let mut interval = tokio::time::interval(std::time::Duration::from_secs(30));
            interval.tick().await;
            loop {
                interval.tick().await;
                let state = handle.state::<AppState>();
                let idle_sec = state.settings.get().local_idle_unload_sec;
                if idle_sec > 0 {
                    state.local_models.unload_if_idle(
                        std::time::Duration::from_secs(u64::from(idle_sec)),
                        state.runs.is_busy(),
                    );
                }
            }
        });

        let open_item = MenuItem::with_id(app, "open_dashboard", "เปิดแอป", true, None::<&str>)?;
        let settings_item = MenuItem::with_id(app, "open_settings", "ตั้งค่า", true, None::<&str>)?;
        let update_item = MenuItem::with_id(app, "open_update", "อัปเดตเวอร์ชัน", true, None::<&str>)?;
        app.state::<runtime::updater::UpdaterManager>()
            .set_tray_update_item(update_item.clone());
        let separator = PredefinedMenuItem::separator(app)?;
        let quit_item = MenuItem::with_id(app, "quit", "ออกจากโปรแกรม", true, None::<&str>)?;
        let tray_menu = Menu::with_items(
            app,
            &[&open_item, &settings_item, &update_item, &separator, &quit_item],
        )?;

        let mut tray_builder = TrayIconBuilder::with_id("main-tray")
            .menu(&tray_menu)
            .tooltip("OpenPood")
            .show_menu_on_left_click(false);
        if let Some(icon) = app.default_window_icon() {
            tray_builder = tray_builder.icon(icon.clone());
        }
        let _tray = tray_builder
            .on_menu_event(|app, event| {
                let (route, reason) = match event.id.as_ref() {
                    "open_dashboard" => ("/", runtime::updater::CheckReason::TrayOpen),
                    "open_settings" => ("/settings", runtime::updater::CheckReason::TrayOpen),
                    "open_update" => ("/settings", runtime::updater::CheckReason::Manual),
                    "quit" => return app.exit(0),
                    _ => return,
                };
                app.state::<runtime::updater::UpdaterManager>()
                    .trigger(reason);
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    let _ = runtime::window::open_or_focus_main(&app, route).await;
                });
            })
            .on_tray_icon_event(|tray, event| {
                // One left click sends Click twice (down + up); open on release only.
                if let TrayIconEvent::Click {
                    button,
                    button_state,
                    ..
                } = event
                {
                    if !runtime::window::is_tray_open_click(button, button_state) {
                        return;
                    }
                    let app = tray.app_handle().clone();
                    app.state::<runtime::updater::UpdaterManager>()
                        .trigger(runtime::updater::CheckReason::TrayOpen);
                    tauri::async_runtime::spawn(async move {
                        let _ = runtime::window::open_or_focus_main(&app, "/").await;
                    });
                }
            })
            .build(app)?;

        let settings = app.state::<AppState>().settings.get();
        runtime::autostart::apply_launch_at_startup(app.handle(), settings.launch_at_startup);
        let _ = runtime::hotkeys::register_hotkeys(app.handle().clone());
        runtime::widget::place(app.handle());
        runtime::widget::update_hit_test(app.handle());
        runtime::widget::start_tick(app.handle().clone());
        // The widget records audio; grant our own origin the mic (Issue #2).
        if let Some(widget) = app.get_webview_window("widget") {
            runtime::mic_permission::allow_app_microphone(&widget);
        }
        tauri::async_runtime::block_on(runtime::window::ensure_onboarding_if_needed(
            app.handle(),
            settings.onboarding_completed,
        ));
        let current_version = app.package_info().version.to_string();
        if settings.onboarding_completed
            && app
                .state::<runtime::updater::UpdaterManager>()
                .take_open_after_update(&current_version)
        {
            let _ = tauri::async_runtime::block_on(runtime::window::open_or_focus_main(
                app.handle(),
                "/",
            ));
        }
        Ok(())
    });

    builder
        .invoke_handler(tauri::generate_handler![
            commands::settings::get_settings,
            commands::settings::set_settings,
            commands::settings::fetch_openrouter_models,
            commands::settings::test_cloud_connection,
            commands::transcription::run_transcription,
            commands::transcription::cancel_transcription,
            commands::transcription::set_recording_state,
            commands::transcription::report_recording_error,
            commands::history::list_history,
            commands::history::history_stats,
            commands::history::clear_history,
            commands::history::delete_history_entry,
            commands::usage::get_usage,
            commands::dictionary::list_dictionary,
            commands::dictionary::set_dictionary,
            commands::dictionary::list_corrections,
            commands::dictionary::set_corrections,
            commands::app_profiles::list_app_profiles,
            commands::app_profiles::upsert_app_profile,
            commands::app_profiles::delete_app_profile,
            commands::updater::get_update_status,
            commands::updater::check_for_updates,
            commands::updater::download_update,
            commands::updater::install_update,
            commands::updater::get_whats_new,
            commands::updater::ack_whats_new,
            commands::local_models::list_local_models,
            commands::local_models::download_local_model,
            commands::local_models::cancel_local_model_download,
            commands::local_models::delete_local_model,
            commands::local_models::unload_local_model,
            commands::local_models::get_local_runtime_info,
            commands::window::open_main_window,
            commands::window::widget_drag_start,
            commands::window::widget_drag_end,
            commands::window::widget_show_menu,
        ])
        // Also sees tray ids; `widget_` ids are the widget's context menu.
        .on_menu_event(|app, event| runtime::widget::on_menu_event(app, event.id.as_ref()))
        .on_window_event(|window, event| {
            // Windows may move the window itself after a DPI change; place it
            // again once that handler has returned.
            if let tauri::WindowEvent::ScaleFactorChanged { .. } = event {
                if window.label() == runtime::widget::WIDGET_LABEL {
                    let app = window.app_handle().clone();
                    tauri::async_runtime::spawn(async move { runtime::widget::place(&app) });
                }
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "main" {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}