use tauri::State;

use crate::app_state::AppState;
use crate::storage::settings::RendererSettings;

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> RendererSettings {
    state.renderer_settings()
}

#[tauri::command]
pub fn set_settings(
    state: State<'_, AppState>,
    partial: serde_json::Value,
) -> Result<RendererSettings, String> {
    let previous = state.settings.get();
    let api_key_changed = partial
        .get("apiKey")
        .and_then(|v| v.as_str())
        .is_some();
    let updated = state.settings.set(partial)?;

    if updated.hotkey != previous.hotkey || updated.translate_hotkey != previous.translate_hotkey {
        if let Err(err) = crate::runtime::hotkeys::register_hotkeys(state.app_handle.clone()) {
            let _ = state.settings.set(serde_json::json!({
                "hotkey": previous.hotkey,
                "translateHotkey": previous.translate_hotkey,
            }));
            let _ = crate::runtime::hotkeys::register_hotkeys(state.app_handle.clone());
            return Err(err);
        }
    }

    if updated.launch_at_startup != previous.launch_at_startup {
        crate::runtime::autostart::apply_launch_at_startup(&state.app_handle, updated.launch_at_startup);
    }

    if (previous.stt_engine == crate::storage::settings::SttEngine::Local
        && updated.stt_engine == crate::storage::settings::SttEngine::Cloud)
        || updated.local_model_id != previous.local_model_id
    {
        state.local_models.unload_model();
    }

    if updated.api_base_url != previous.api_base_url
        || api_key_changed
        || updated.cloud_api_enabled != previous.cloud_api_enabled
    {
        state.emit_provider_changed();
    }

    Ok(state.renderer_settings())
}