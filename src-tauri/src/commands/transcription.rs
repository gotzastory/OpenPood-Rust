use tauri::ipc::{InvokeBody, Request};
use tauri::http::HeaderMap;
use tauri::State;

use crate::app_state::{AppState, WidgetState};
use crate::pipeline::{fail, run_transcription as pipeline_run, PipelineServices, RecordingMode, TranscribeResult};
use crate::runtime::{MAX_AUDIO_BYTES, MAX_RECORDING_SEC, MIN_RECORDING_MS, RECORDER_STOP_TIMEOUT_MS};
use crate::runtime::hotkeys::set_escape_cancel;
use crate::runtime::widget::update_hit_test;
use crate::storage::settings::is_eleven_labs;

/// The widget sends a `crypto.randomUUID()`; bound it so the abort map can't grow by huge keys.
fn valid_request_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64
}

const ALLOWED_MIME: &[&str] = &["audio/webm", "audio/webm;codecs=opus", "audio/wav"];

struct RunMeta {
    request_id: String,
    mime_type: String,
    duration_ms: u64,
    mode: RecordingMode,
}

/// The audio is the raw IPC body, so everything else travels in headers.
fn read_meta(headers: &HeaderMap) -> Option<RunMeta> {
    let text = |name: &str| headers.get(name)?.to_str().ok().map(str::to_string);
    Some(RunMeta {
        request_id: text("request-id")?,
        mime_type: text("mime-type")?,
        duration_ms: text("duration-ms")?.parse().ok()?,
        mode: serde_json::from_value(text("mode")?.into()).ok()?,
    })
}

#[tauri::command]
pub async fn run_transcription(
    state: State<'_, AppState>,
    request: Request<'_>,
) -> Result<TranscribeResult, String> {
    let (Some(meta), InvokeBody::Raw(audio)) = (read_meta(request.headers()), request.body()) else {
        return Ok(fail("invalid transcription payload".into()));
    };
    let RunMeta { request_id, mime_type, duration_ms, mode } = meta;
    let max_ms = u64::from(MAX_RECORDING_SEC) * 1000 + RECORDER_STOP_TIMEOUT_MS;
    if !valid_request_id(&request_id)
        || !ALLOWED_MIME.contains(&mime_type.as_str())
        || duration_ms < MIN_RECORDING_MS
        || duration_ms > max_ms
        || audio.is_empty()
        || audio.len() > MAX_AUDIO_BYTES
    {
        return Ok(fail("invalid transcription payload".into()));
    }

    let settings = state.settings.get();
    if mode == RecordingMode::Translate && is_eleven_labs(&settings) {
        return Ok(fail(crate::runtime::ELEVENLABS_STT_ONLY_MESSAGE.into()));
    }

    let Some(abort) = state.runs.begin(&request_id) else {
        return Ok(fail("กำลังทำงาน กรุณารอสักครู่".into()));
    };
    let services = PipelineServices {
        state: &state,
        http: &state.http,
        abort: abort.clone(),
    };

    let result = pipeline_run(services, audio.clone(), mime_type, duration_ms, mode).await;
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
    // Store before clearing pending: the idle app observer reads them in reverse.
    *app_state.recording_state.lock() = widget_state;
    app_state.set_hotkey_pending(false);
    update_hit_test(&app_state.app_handle);
    if widget_state == WidgetState::Idle {
        // Also covers a widget that was not listening yet at startup.
        app_state.widget.forget_category();
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_metadata_is_read_from_headers() {
        let mut headers = HeaderMap::new();
        for (name, value) in [
            ("request-id", "id-1"),
            ("mime-type", "audio/webm;codecs=opus"),
            ("duration-ms", "1500"),
            ("mode", "translate"),
        ] {
            headers.insert(name, value.parse().unwrap());
        }
        let meta = read_meta(&headers).expect("all headers present");
        assert_eq!((meta.request_id.as_str(), meta.duration_ms), ("id-1", 1500));
        assert_eq!(meta.mime_type, "audio/webm;codecs=opus");
        assert!(meta.mode == RecordingMode::Translate);

        headers.insert("duration-ms", "-1".parse().unwrap());
        assert!(read_meta(&headers).is_none());
    }
}
