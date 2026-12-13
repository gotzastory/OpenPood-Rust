pub mod fillers;
pub mod llm;
pub mod local_stt;
pub mod openrouter_models;
pub mod openrouter_usage;
pub mod polish;
pub mod provider;
pub mod text_cleanup;
pub mod transcribe;
pub mod translate;

use serde::{Deserialize, Serialize};

use crate::storage::settings::{is_eleven_labs, SttEngine};
use crate::AppState;

use self::fillers::{normalize_thai_spacing, strip_fillers};
use self::polish::{polish_text, PolishPromptOptions};
use self::text_cleanup::{apply_thai_mai_yamok, strip_question_marks};
use self::translate::translate_text;
use self::transcribe::transcribe_audio;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RecordingMode {
    Dictate,
    #[serde(rename = "dictate-raw")]
    DictateRaw,
    Translate,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranscribeResult {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pasted: Option<bool>,
}

pub struct PipelineServices<'a> {
    pub state: &'a AppState,
    pub http: &'a reqwest::Client,
    /// This run's own abort flag (see `RunSlots`).
    pub abort: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

pub async fn run_transcription(
    services: PipelineServices<'_>,
    audio: Vec<u8>,
    mime_type: String,
    duration_ms: u64,
    mode: RecordingMode,
) -> TranscribeResult {
    let settings = services.state.settings.get();
    let dictionary = &services.state.dictionary;

    let target = services.state.pending_foreground.lock().clone();

    let abort = &services.abort;
    if abort.load(std::sync::atomic::Ordering::SeqCst) {
        return TranscribeResult {
            ok: false,
            text: None,
            error: Some("ยกเลิกการทำงานแล้ว".into()),
            pasted: None,
        };
    }

    let bias = dictionary.dictionary_prompt();
    let (text, history_model) = match settings.stt_engine {
        SttEngine::Local => {
            let t = match local_stt::transcribe_local(
                services.state.local_models.clone(),
                &audio,
                &mime_type,
                &settings,
                &bias,
                services.abort.clone(),
            )
            .await
            {
                Ok(t) => t,
                Err(err) => return fail(err.to_string()),
            };
            (t, format!("local/{}", settings.local_model_id))
        }
        SttEngine::Cloud => {
            let t = match transcribe_audio(services.http, &audio, &mime_type, &settings, &bias, abort).await {
                Ok(t) => t,
                Err(err) => return fail(err.to_string()),
            };
            (t, settings.model.clone())
        }
    };

    let mut text = text;
    if settings.strip_fillers_enabled {
        text = strip_fillers(&text);
    }
    if settings.thai_mai_yamok_enabled {
        text = apply_thai_mai_yamok(&text);
    }
    text = normalize_thai_spacing(&text);

    let app_ctx = services
        .state
        .app_profiles
        .resolve_for_process(target.as_ref().and_then(|t| t.process_name.as_deref()));

    match decide_post_process(mode, &settings, app_ctx.polish_enabled) {
        CloudPostProcessAction::TranslateBlockedCloudDisabled => {
            return fail(
                "ปิดใช้งาน Cloud API อยู่ — โหมดแปลภาษา (Translate) ต้องเปิดใช้งาน Cloud API ในหน้าตั้งค่า หรือใช้โหมด Dictate แบบออฟไลน์".into(),
            );
        }
        CloudPostProcessAction::TranslateBlockedNoKey => {
            return fail(
                "โหมดแปลภาษา (Translate) ต้องใช้ Cloud API Key — กรุณาเพิ่ม API Key ในหน้าตั้งค่า หรือใช้โหมด Dictate แบบออฟไลน์".into(),
            );
        }
        CloudPostProcessAction::Translate => {
            text = dictionary.apply_corrections(&text);
            text = match translate_text(services.http, &text, &settings, abort).await {
                Ok(t) => t,
                Err(err) => return fail(err.to_string()),
            };
        }
        CloudPostProcessAction::Polish => {
            text = polish_text(
                services.http,
                &text,
                &settings,
                &PolishPromptOptions {
                    category: app_ctx.category,
                    tone: app_ctx.tone,
                    thai_mai_yamok_enabled: settings.thai_mai_yamok_enabled,
                    allow_question_mark: settings.allow_question_mark,
                    polish_custom_rules: &settings.polish_custom_rules,
                },
                abort,
            )
            .await;
            if settings.thai_mai_yamok_enabled {
                text = apply_thai_mai_yamok(&text);
            }
            if !settings.allow_question_mark {
                text = strip_question_marks(&text);
            }
            text = dictionary.apply_corrections(&text);
        }
        CloudPostProcessAction::Skip => {
            if !settings.allow_question_mark {
                text = strip_question_marks(&text);
            }
            text = dictionary.apply_corrections(&text);
        }
    }

    if text.trim().is_empty() || text.len() > crate::runtime::MAX_TEXT_CHARS {
        return fail("ไม่พบข้อความที่ใช้ได้จากเสียง — ลองใหม่อีกครั้ง".into());
    }

    if settings.save_history {
        match services.state.history.add(text.clone(), duration_ms, &history_model) {
            Ok(_) => services.state.emit_history_updated(),
            Err(err) => {
                let _ = crate::notify_failure(&services.state.app_handle, "บันทึกประวัติไม่สำเร็จ", &err.to_string());
            }
        }
    }

    let paste_result = crate::windows_host::paste::paste_at_cursor(
        &text,
        target.as_ref(),
        abort,
        services.state.app_handle.clone(),
    )
    .await;

    maybe_notify_paste(&services.state, &paste_result);

    TranscribeResult {
        ok: true,
        text: Some(text),
        error: None,
        pasted: Some(paste_result.pasted),
    }
}

fn fail(err: String) -> TranscribeResult {
    TranscribeResult {
        ok: false,
        text: None,
        error: Some(err),
        pasted: None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CloudPostProcessAction {
    Translate,
    TranslateBlockedNoKey,
    TranslateBlockedCloudDisabled,
    Polish,
    Skip,
}

fn decide_post_process(
    mode: RecordingMode,
    settings: &crate::storage::settings::AppSettings,
    app_polish_enabled: bool,
) -> CloudPostProcessAction {
    let has_cloud_key = !settings.api_key.trim().is_empty();
    if mode == RecordingMode::Translate {
        if settings.stt_engine == SttEngine::Local {
            if !settings.cloud_api_enabled {
                return CloudPostProcessAction::TranslateBlockedCloudDisabled;
            }
            if !has_cloud_key {
                return CloudPostProcessAction::TranslateBlockedNoKey;
            }
        }
        return CloudPostProcessAction::Translate;
    }

    if mode == RecordingMode::DictateRaw {
        return CloudPostProcessAction::Skip;
    }

    let cloud_allowed = settings.stt_engine == SttEngine::Cloud || settings.cloud_api_enabled;
    if settings.ai_polish_enabled
        && !is_eleven_labs(settings)
        && app_polish_enabled
        && cloud_allowed
        && (settings.stt_engine == SttEngine::Cloud || has_cloud_key)
    {
        CloudPostProcessAction::Polish
    } else {
        CloudPostProcessAction::Skip
    }
}

fn maybe_notify_paste(state: &AppState, paste: &crate::windows_host::paste::PasteResult) {
    use tauri_plugin_notification::NotificationExt;
    const MANUAL: &str = "ข้อความอยู่ใน clipboard แล้ว กด Ctrl+V เพื่อวางเอง";
    let (title, body) = match paste.reason {
        Some("target-unknown" | "focus-changed") => ("ยืนยันหน้าต่างปลายทางไม่ได้", MANUAL),
        Some("clipboard-preserved") => (
            "เก็บ clipboard เดิมไว้แล้ว",
            "clipboard มีไฟล์ รูปแบบพิเศษ หรือถูกเปลี่ยน กรุณาคัดลอกข้อความจาก History",
        ),
        _ if !paste.pasted => ("วางข้อความไม่สำเร็จ", MANUAL),
        _ => return,
    };
    let _ = state
        .app_handle
        .notification()
        .builder()
        .title(title)
        .body(body)
        .show();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::settings::{AppSettings, ComputeDevice};

    fn sample_settings(stt_engine: SttEngine, cloud_api_enabled: bool, api_key: &str) -> AppSettings {
        AppSettings {
            api_key: api_key.to_string(),
            api_base_url: "https://openrouter.ai/api/v1".to_string(),
            model: "openai/whisper-large-v3-turbo".to_string(),
            hotkey: "Control+Space".to_string(),
            language: String::new(),
            mic_device_id: String::new(),
            launch_at_startup: false,
            play_sound: true,
            max_duration_sec: 120,
            onboarding_completed: true,
            strip_fillers_enabled: true,
            thai_mai_yamok_enabled: true,
            allow_question_mark: true,
            ai_polish_enabled: true,
            polish_custom_rules: String::new(),
            chat_model: "google/gemini-3.5-flash-lite".to_string(),
            raw_dictate_hotkey: String::new(),
            translate_hotkey: "Control+Alt+T".to_string(),
            translate_target_lang: "en".to_string(),
            save_history: true,
            stt_engine,
            local_model_id: "large-v3-turbo-q5_0".to_string(),
            local_compute_device: ComputeDevice::Auto,
            local_idle_unload_sec: 300,
            cloud_api_enabled,
        }
    }

    #[test]
    fn local_with_cloud_api_disabled_skips_polish_and_blocks_translate_even_with_key() {
        let s = sample_settings(SttEngine::Local, false, "sk-test-key");
        assert_eq!(
            decide_post_process(RecordingMode::Dictate, &s, true),
            CloudPostProcessAction::Skip
        );
        assert_eq!(
            decide_post_process(RecordingMode::Translate, &s, true),
            CloudPostProcessAction::TranslateBlockedCloudDisabled
        );
    }

    #[test]
    fn local_with_cloud_api_enabled_allows_polish_and_translate_when_key_present() {
        let with_key = sample_settings(SttEngine::Local, true, "sk-test-key");
        assert_eq!(
            decide_post_process(RecordingMode::Dictate, &with_key, true),
            CloudPostProcessAction::Polish
        );
        assert_eq!(
            decide_post_process(RecordingMode::Translate, &with_key, true),
            CloudPostProcessAction::Translate
        );

        let without_key = sample_settings(SttEngine::Local, true, "");
        assert_eq!(
            decide_post_process(RecordingMode::Dictate, &without_key, true),
            CloudPostProcessAction::Skip
        );
        assert_eq!(
            decide_post_process(RecordingMode::Translate, &without_key, true),
            CloudPostProcessAction::TranslateBlockedNoKey
        );
    }

    #[test]
    fn cloud_stt_mode_continues_using_cloud_polish_and_translate() {
        let s = sample_settings(SttEngine::Cloud, false, "sk-test-key");
        assert_eq!(
            decide_post_process(RecordingMode::Dictate, &s, true),
            CloudPostProcessAction::Polish
        );
        assert_eq!(
            decide_post_process(RecordingMode::Translate, &s, true),
            CloudPostProcessAction::Translate
        );
    }

    #[test]
    fn dictate_raw_always_skips_polish_even_when_global_and_profile_enabled() {
        let s = sample_settings(SttEngine::Cloud, true, "sk-test-key");
        assert_eq!(
            decide_post_process(RecordingMode::DictateRaw, &s, true),
            CloudPostProcessAction::Skip
        );
    }
}
