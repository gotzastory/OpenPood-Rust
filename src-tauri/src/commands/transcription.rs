use tauri::State;

use crate::app_state::{AppState, WidgetState};
use crate::pipeline::{run_transcription as pipeline_run, PipelineServices, RecordingMode, TranscribeResult};
use crate::runtime::{MAX_AUDIO_BYTES, MAX_RECORDING_SEC, MIN_RECORDING_MS, RECORDER_STOP_TIMEOUT_MS};
use crate::runtime::hotkeys::set_escape_cancel;
use crate::storage::settings::is_eleven_labs;
use crate::pipeline::llm::LlmError;

/// The widget sends a `crypto.randomUUID()`; bound it so the abort map can't grow by huge keys.
fn valid_request_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64
}

const ALLOWED_MIME: &[&str] = &["audio/webm", "audio/webm;codecs=opus", "audio/wav"];

#[tauri::command(rename_all = "camelCase")]
pub async fn run_transcription(
    state: State<'_, AppState>,
    request_id: String,
    audio: Vec<u8>,
    mime_type: String,
    duration_ms: u64,
    mode: Option<RecordingMode>,
) -> Result<TranscribeResult, String> {
    let max_ms = u64::from(MAX_RECORDING_SEC) * 1000 + RECORDER_STOP_TIMEOUT_MS;
    if !valid_request_id(&request_id)
        || !ALLOWED_MIME.contains(&mime_type.as_str())
        || duration_ms < MIN_RECORDING_MS
        || duration_ms > max_ms
        || audio.is_empty()
        || audio.len() > MAX_AUDIO_BYTES
    {
        return Ok(TranscribeResult {
            ok: false,
            text: None,
            error: Some("invalid transcription payload".into()),
            pasted: None,
            polish_failed: None,
        });
    }

    let mode = mode.unwrap_or(RecordingMode::Dictate);
    let settings = state.settings.get();
    if mode == RecordingMode::Translate && is_eleven_labs(&settings) {
        return Ok(TranscribeResult {
            ok: false,
            text: None,
            error: Some(LlmError::message(crate::runtime::ELEVENLABS_STT_ONLY_MESSAGE).to_string()),
            pasted: None,
            polish_failed: None,
        });
    }

    let Some(abort) = state.runs.begin(&request_id) else {
        return Ok(TranscribeResult {
            ok: false,
            text: None,
            error: Some("กำลังทำงาน กรุณารอสักครู่".into()),
            pasted: None,
            polish_failed: None,
        });
    };
    let services = PipelineServices {
        state: &state,
        http: &state.http,
        abort: abort.clone(),
    };

    let result = pipeline_run(services, audio, mime_type, duration_ms, mode).await;
    state.runs.end(&request_id);

    if !result.ok {
        if let Some(error) = &result.error {
            if !crate::runtime::is_cancelled(error) {
                let _ = crate::notify_failure(&state.app_handle, "ทำงานไม่สำเร็จ", error);
            }
        }
    }

    Ok(result)
}

#[tauri::command(rename_all = "camelCase")]
pub async fn cancel_transcription(state: State<'_, AppState>, request_id: String) -> Result<(), String> {
    if !valid_request_id(&request_id) {
        return Ok(());
    }
    state.runs.cancel(&request_id);
    let deadline = tokio::time::Instant::now()
        + std::time::Duration::from_millis(crate::runtime::CANCEL_WAIT_MS);
    while state.runs.is_running(&request_id) && tokio::time::Instant::now() < deadline {
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    Ok(())
}

#[tauri::command]
pub fn set_recording_state(app_state: State<'_, AppState>, state: String) -> Result<(), String> {
    let Some(widget_state) = WidgetState::from_str(&state) else {
        return Ok(());
    };
    app_state.set_hotkey_pending(false);
    *app_state.recording_state.lock() = widget_state;
    let needs_escape = matches!(
        widget_state,
        WidgetState::Starting | WidgetState::Recording | WidgetState::Processing
    );
    set_escape_cancel(&app_state.app_handle, needs_escape)?;
    Ok(())
}

#[tauri::command]
pub fn report_recording_error(state: State<'_, AppState>) -> Result<(), String> {
    crate::notify_failure(
        &state.app_handle,
        "อัดเสียงไม่สำเร็จ",
        "ตรวจสอบสิทธิ์ไมโครโฟนและอุปกรณ์ แล้วลองใหม่",
    )
}