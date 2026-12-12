pub mod fillers;
pub mod llm;
pub mod local_stt;
pub mod openrouter_usage;
pub mod polish;
pub mod provider;
pub mod transcribe;
pub mod translate;

use serde::{Deserialize, Serialize};

use crate::storage::settings::{is_eleven_labs, SttEngine};
use crate::AppState;

use self::fillers::{normalize_thai_spacing, strip_fillers};
use self::polish::polish_text;
use self::translate::translate_text;
use self::transcribe::transcribe_audio;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RecordingMode {
    Dictate,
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
    text = normalize_thai_spacing(&text);

    let app_ctx = services
        .state
        .app_profiles
        .resolve_for_process(target.as_ref().and_then(|t| t.process_name.as_deref()));

    let has_cloud_key = !settings.api_key.trim().is_empty();
    if mode == RecordingMode::Translate {
        if settings.stt_engine == SttEngine::Local && !has_cloud_key {
            return fail(
                "โหมดแปลภาษา (Translate) ต้องใช้ Cloud API Key — กรุณาเพิ่ม API Key ในหน้าตั้งค่า หรือใช้โหมด Dictate แบบออฟไลน์".into(),
            );
        }
        text = dictionary.apply_corrections(&text);
        text = match translate_text(services.http, &text, &settings, abort).await {
            Ok(t) => t,
            Err(err) => return fail(err.to_string()),
        };
    } else if settings.ai_polish_enabled
        && !is_eleven_labs(&settings)
        && app_ctx.polish_enabled
        && (settings.stt_engine == SttEngine::Cloud || has_cloud_key)
    {
        text = polish_text(
            services.http,
            &text,
            &settings,
            app_ctx.category,
            app_ctx.tone,
            abort,
        )
        .await;
        text = dictionary.apply_corrections(&text);
    } else {
        text = dictionary.apply_corrections(&text);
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
