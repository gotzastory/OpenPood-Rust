use std::collections::HashMap;

use parking_lot::Mutex;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

use crate::app_state::{AppState, WidgetState};
use crate::runtime::tauri_accelerator;
use crate::runtime::widget::{publish_category, Source};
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

pub fn has_duplicate_hotkey(settings: &crate::storage::settings::AppSettings) -> bool {
    let mut seen = std::collections::HashSet::new();
    for accel in [&settings.hotkey, &settings.raw_dictate_hotkey, &settings.translate_hotkey] {
        let trimmed = accel.trim();
        if trimmed.is_empty() {
            continue;
        }
        let parsed = tauri_accelerator(trimmed);
        let key = parsed
            .parse::<Shortcut>()
            .map(|s| format!("id:{}", s.id()))
            .unwrap_or_else(|_| format!("str:{}", trimmed.to_ascii_lowercase()));
        if !seen.insert(key) {
            return true;
        }
    }
    false
}

pub fn register_hotkeys(app: AppHandle) -> Result<(), String> {
    let state = app.state::<AppState>();
    let settings = state.settings.get();
    if has_duplicate_hotkey(&settings) {
        return Err("ปุ่มลัดนี้ซ้ำกับโหมดอื่น กรุณาเลือกปุ่มลัดอื่น".into());
    }
    let registry = app.state::<HotkeyRegistry>();
    let gs = app.global_shortcut();

    gs.unregister_all()
        .map_err(|_| "ปุ่มลัดไม่พร้อมใช้งาน คืนค่าปุ่มลัดเดิมแล้ว กรุณาเลือกปุ่มลัดใหม่".to_string())?;
    registry.modes.lock().clear();

    let bindings = [
        (settings.hotkey.clone(), "dictate"),
        (settings.raw_dictate_hotkey.clone(), "dictate-raw"),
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
    if state.is_hotkey_pending()
        || matches!(
            recording,
            WidgetState::Starting | WidgetState::Processing
        )
        || state.runs.is_busy()
        || state.widget.is_menu_open()
    {
        return;
    }

    let starting = matches!(recording, WidgetState::Idle | WidgetState::Skipped);
    state.set_hotkey_pending(true);

    if starting {
        // Capture FG before the widget/recording UI can race the target app.
        // Always overwrite: a missed capture must not reuse the previous run's window.
        let target = capture_foreground();
        publish_category(&app, target.as_ref(), Source::Run);
        *state.pending_foreground.lock() = target;
        let _ = set_escape_cancel(&app, true);
    }

    if app.emit_to("widget", "hotkey:toggle-recording", mode).is_err() {
        state.set_hotkey_pending(false);
        if starting {
            let _ = set_escape_cancel(&app, false);
        }
    }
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