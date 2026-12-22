use serde::Deserialize;
use tauri::State;

use crate::app_state::AppState;
use crate::pipeline::openrouter_models::{
    fetch_openrouter_catalog, test_cloud_connection as run_cloud_test, CloudTestResult,
    OpenRouterCatalog,
};
use crate::storage::settings::{check_saved_key_origin, RendererSettings};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TestCloudRequest {
    pub api_key: Option<String>,
    pub api_base_url: String,
    pub model: String,
    pub chat_model: String,
    pub language: Option<String>,
    pub test_stt: bool,
    pub test_chat: bool,
}

#[tauri::command]
pub async fn fetch_openrouter_models(
    state: State<'_, AppState>,
) -> Result<OpenRouterCatalog, String> {
    let http = state.http.clone();
    fetch_openrouter_catalog(&http).await
}

#[tauri::command]
pub async fn test_cloud_connection(
    state: State<'_, AppState>,
    request: TestCloudRequest,
) -> Result<CloudTestResult, String> {
    let mut settings = state.settings.get();
    if let Some(key) = request
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|k| !k.is_empty())
    {
        settings.api_key = key.to_string();
    } else {
        check_saved_key_origin(&settings, &request.api_base_url)?;
    }
    settings.api_base_url = request.api_base_url.trim().to_string();
    settings.model = request.model.trim().to_string();
    settings.chat_model = request.chat_model.trim().to_string();
    if let Some(lang) = request.language {
        settings.language = lang;
    }
    let http = state.http.clone();
    Ok(run_cloud_test(&http, &settings, request.test_stt, request.test_chat).await)
}

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> RendererSettings {
    state.renderer_settings()
}

#[tauri::command]
pub fn set_settings(
    state: State<'_, AppState>,
    partial: serde_json::Value,
) -> Result<RendererSettings, String> {
    apply_settings(&state, partial)?;
    Ok(state.renderer_settings())
}

/// Save settings and apply what changed. The widget's drag and context menu use
/// this too, so a change behaves the same wherever it was made.
pub(crate) fn apply_settings(state: &AppState, partial: serde_json::Value) -> Result<(), String> {
    let previous = state.settings.get();
    let api_key_changed = partial
        .get("apiKey")
        .and_then(|v| v.as_str())
        .is_some();
    let updated = state.settings.set(partial)?;

    let hotkeys_changed = updated.hotkey != previous.hotkey
        || updated.raw_dictate_hotkey != previous.raw_dictate_hotkey
        || updated.translate_hotkey != previous.translate_hotkey;
    if hotkeys_changed {
        if let Err(err) = crate::runtime::hotkeys::register_hotkeys(state.app_handle.clone()) {
            let _ = state.settings.set(serde_json::json!({
                "hotkey": previous.hotkey,
                "rawDictateHotkey": previous.raw_dictate_hotkey,
                "translateHotkey": previous.translate_hotkey,
            }));
            let _ = crate::runtime::hotkeys::register_hotkeys(state.app_handle.clone());
            return Err(err);
        }
    }

    if updated.widget != previous.widget || hotkeys_changed {
        crate::runtime::widget::place(&state.app_handle);
        crate::runtime::widget::update_hit_test(&state.app_handle);
        state.emit_widget_changed();
    }

    if updated.launch_at_startup != previous.launch_at_startup {
        crate::runtime::autostart::apply_launch_at_startup(
            &state.app_handle,
            updated.launch_at_startup,
        );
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

    Ok(())
}
