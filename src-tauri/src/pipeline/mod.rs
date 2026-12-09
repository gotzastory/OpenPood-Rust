pub mod fillers;
pub mod llm;
pub mod openrouter_usage;
pub mod polish;
pub mod provider;
pub mod transcribe;
pub mod translate;

use serde::{Deserialize, Serialize};

use crate::storage::settings::{is_eleven_labs, AppSettings};
use crate::windows_host::WinHost;
use crate::AppState;

use self::fillers::{normalize_thai_spacing, strip_fillers};
use self::llm::LlmError;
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
    pub win_host: &'a WinHost,
    pub http: &'a reqwest::Client,
    /// This run's own abort flag (see `RunSlots`).
    pub abort: &'a std::sync::atomic::AtomicBool,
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

    let target = services
        .state
        .pending_foreground
        .lock()
        .clone()
        .or_else(|| {
            services
                .state
                .last_foreground
                .lock()
                .clone()
        });

    let abort = services.abort;
    if abort.load(std::sync::atomic::Ordering::SeqCst) {
        return TranscribeResult {
            ok: false,
            text: None,
            error: Some("ยกเลิกการทำงานแล้ว".into()),
            pasted: None,
        };
    }

    if mode == RecordingMode::Translate && is_eleven_labs(&settings) {
        return fail(LlmError::message(crate::runtime::ELEVENLABS_STT_ONLY_MESSAGE).to_string());
    }

    let bias = dictionary.dictionary_prompt();
    let text = match transcribe_audio(services.http, &audio, &mime_type, &settings, &bias, &abort).await
    {
        Ok(t) => t,
        Err(err) => return fail(err.to_string()),
    };

    let mut text = text;
    if settings.strip_fillers_enabled {
        text = strip_fillers(&text);
    }
    text = normalize_thai_spacing(&text);

    if mode == RecordingMode::Translate {
        text = dictionary.apply_corrections(&text);
        text = match translate_text(services.http, &text, &settings, &abort).await {
            Ok(t) => t,
            Err(err) => return fail(err.to_string()),
        };
    } else if settings.ai_polish_enabled && !is_eleven_labs(&settings) {
        text = polish_text(services.http, &text, &settings, &abort).await;
        text = dictionary.apply_corrections(&text);
    } else {
        text = dictionary.apply_corrections(&text);
    }

    if text.trim().is_empty() || text.len() > crate::runtime::MAX_TEXT_CHARS {
        return fail("ไม่พบข้อความที่ใช้ได้จากเสียง — ลองใหม่อีกครั้ง".into());
    }

    if settings.save_history {
        let _ = services.state.history.add(text.clone(), duration_ms, &settings.model);
        services.state.emit_history_updated();
    }

    let paste_result = crate::windows_host::paste::paste_at_cursor(
        services.win_host,
        &text,
        target.as_ref(),
        &abort,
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
        error: Some(err.to_string()),
        pasted: None,
    }
}

fn maybe_notify_paste(state: &AppState, paste: &crate::windows_host::paste::PasteResult) {
    use tauri_plugin_notification::NotificationExt;
    let (title, body) = match paste.reason.as_deref() {
        Some("target-unknown") => (
            "ยืนยันหน้าต่างปลายทางไม่ได้",
            "ข้อความอยู่ใน clipboard แล้ว กด Ctrl+V เพื่อวางเอง",
        ),
        Some("focus-changed") => (
            "ยืนยันหน้าต่างปลายทางไม่ได้",
            "ข้อความอยู่ใน clipboard แล้ว กด Ctrl+V เพื่อวางเอง",
        ),
        Some("clipboard-preserved") => (
            "เก็บ clipboard เดิมไว้แล้ว",
            "clipboard มีไฟล์ รูปแบบพิเศษ หรือถูกเปลี่ยน กรุณาคัดลอกข้อความจาก History",
        ),
        Some("paste-failed") => (
            "วางข้อความไม่สำเร็จ",
            "ข้อความอยู่ใน clipboard แล้ว กด Ctrl+V เพื่อวางเอง",
        ),
        _ if !paste.pasted => ("วางข้อความไม่สำเร็จ", "ข้อความอยู่ใน clipboard แล้ว กด Ctrl+V เพื่อวางเอง"),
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

impl PipelineServices<'_> {
    pub fn check_provider(settings: &AppSettings) -> Result<(), String> {
        if settings.api_key.is_empty() {
            return Err("ยังไม่ได้ตั้งค่า API key ในหน้า Settings".into());
        }
        Ok(())
    }
}