use std::collections::HashMap;
use std::sync::atomic::Ordering;

use parking_lot::Mutex;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

use crate::app_state::{AppState, WidgetState};
use crate::runtime::tauri_accelerator;
use crate::windows_host::capture_foreground;

pub struct HotkeyRegistry {
    /// Keyed by `Shortcut::id()` — input strings like `Ctrl+Space` do not match
    /// `shortcut.to_string()` (`control+Space`), so string lookup silently no-ops.
    modes: Mutex<HashMap<u32, String>>,
}

impl HotkeyRegistry {
    pub fn new() -> Self {
        Self {
            modes: Mutex::new(HashMap::new()),
        }
    }

    pub fn mode_for(&self, shortcut: &Shortcut) -> Option<String> {
        self.modes.lock().get(&shortcut.id()).cloned()
    }

    fn set_binding(&self, shortcut: &Shortcut, mode: &str) {
        self.modes
            .lock()
            .insert(shortcut.id(), mode.to_string());
    }
}

pub fn register_hotkeys(app: AppHandle) -> Result<(), String> {
    let state = app.state::<AppState>();
    let settings = state.settings.get();
    let registry = app.state::<HotkeyRegistry>();
    let gs = app.global_shortcut();

    gs.unregister_all()
        .map_err(|_| "ปุ่มลัดไม่พร้อมใช้งาน คืนค่าปุ่มลัดเดิมแล้ว กรุณาเลือกปุ่มลัดใหม่".to_string())?;
    registry.modes.lock().clear();

    let bindings = [
        (settings.hotkey.clone(), "dictate"),
        (settings.translate_hotkey.clone(), "translate"),
    ];

    let mut failed = false;
    for (accel, mode) in bindings {
        if accel.trim().is_empty() {
            continue;
        }
        let parsed = tauri_accelerator(&accel);
        let Ok(shortcut) = parsed.parse::<Shortcut>() else {
            failed = true;
            continue;
        };
        if gs.register(shortcut).is_err() {
            failed = true;
            continue;
        }
        registry.set_binding(&shortcut, mode);
    }

    if failed {
        Err("ปุ่มลัดไม่พร้อมใช้งาน คืนค่าปุ่มลัดเดิมแล้ว กรุณาเลือกปุ่มลัดใหม่".into())
    } else {
        Ok(())
    }
}

pub fn on_shortcut(app: &AppHandle, shortcut: &Shortcut) {
    let registry = app.state::<HotkeyRegistry>();
    let Some(mode) = registry.mode_for(shortcut) else {
        if shortcut.to_string() == "Escape" {
            app.state::<AppState>().emit_cancel_recording();
        }
        return;
    };
    handle_mode_hotkey(app.clone(), mode);
}

fn handle_mode_hotkey(app: AppHandle, mode: String) {
    let state = app.state::<AppState>();
    let recording = *state.recording_state.lock();
    if state.hotkey_pending.load(Ordering::SeqCst)
        || matches!(
            recording,
            WidgetState::Starting | WidgetState::Processing
        )
        || state
            .active_transcriptions
            .load(Ordering::SeqCst)
            > 0
    {
        return;
    }

    let starting = matches!(recording, WidgetState::Idle | WidgetState::Skipped);
    state.hotkey_pending.store(true, Ordering::SeqCst);

    if starting {
        // Capture FG before the widget/recording UI can race the target app.
        let host = state.win_host.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let window = tauri::async_runtime::block_on(capture_foreground(&host));
            let _ = tx.send(window);
        });
        if let Ok(Some(window)) = rx.recv_timeout(std::time::Duration::from_millis(2_000)) {
            *state.pending_foreground.lock() = Some(window.clone());
            *state.last_foreground.lock() = Some(window);
        }
        let _ = set_escape_cancel(&app, true);
    }

    let _ = app.emit_to("widget", "hotkey:toggle-recording", mode.clone());
    let _ = app.emit("hotkey:toggle-recording", mode);
}

pub fn set_escape_cancel(app: &AppHandle, enabled: bool) -> Result<(), String> {
    let gs = app.global_shortcut();
    let escape = "Escape"
        .parse::<Shortcut>()
        .map_err(|_| "Failed to parse Escape".to_string())?;
    if enabled {
        if gs.is_registered(escape) {
            return Ok(());
        }
        gs.register(escape)
            .map_err(|_| "Failed to register Escape".to_string())?;
    } else if gs.is_registered(escape) {
        let _ = gs.unregister(escape);
    }
    Ok(())
}

pub fn on_global_shortcut_event(app: &AppHandle, shortcut: &Shortcut, event: ShortcutState) {
    if event != ShortcutState::Pressed {
        return;
    }
    on_shortcut(app, shortcut);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::tauri_accelerator;

    #[test]
    fn mode_lookup_survives_electron_style_accelerator() {
        let registry = HotkeyRegistry::new();
        let accel = tauri_accelerator("Control+Space");
        let shortcut: Shortcut = accel.parse().expect("parse Ctrl+Space");
        // Trap: input form ≠ Display form; id-based registry must still hit.
        assert_ne!(accel, shortcut.to_string());
        registry.set_binding(&shortcut, "dictate");
        assert_eq!(registry.mode_for(&shortcut).as_deref(), Some("dictate"));
    }
}