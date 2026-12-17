// Shared limits and timing policy (frontend copies live in src/lib/runtimeConfig.ts).
pub mod autostart;
pub mod hotkeys;
pub mod mic_permission;
pub mod updater;
pub mod widget;
pub mod window;

pub const STT_TIMEOUT_MS: u64 = 120_000;
pub const CHAT_TIMEOUT_MS: u64 = 45_000;
pub const MAX_RESPONSE_BYTES: usize = 1024 * 1024;
pub const MAX_TEXT_CHARS: usize = 100_000;
pub const MAX_AUDIO_BYTES: usize = 50 * 1024 * 1024;
pub const MIN_RECORDING_MS: u64 = 400;
pub const RECORDER_STOP_TIMEOUT_MS: u64 = 5_000;
pub const MAX_RECORDING_SEC: u32 = 600;
pub const CLIPBOARD_SETTLE_MS: u64 = 40;
pub const CLIPBOARD_RESTORE_MS: u64 = 1_000;
pub const CANCEL_WAIT_MS: u64 = 3_000;
pub const HOTKEY_PENDING_TIMEOUT_MS: u64 = 2_000;
pub const MAX_CLIPBOARD_BYTES: usize = 32 * 1024 * 1024;
pub const MAX_HISTORY_ENTRIES: usize = 500;
pub const MAX_HISTORY_BYTES: usize = 4 * 1024 * 1024;

/// Widget window size; must match `tauri.conf.json`.
pub const WIDGET_WIDTH_LOGICAL: f64 = 380.0;
pub const WIDGET_HEIGHT_LOGICAL: f64 = 104.0;
/// Gap between a docked widget window and the work-area edge.
pub const WIDGET_MARGIN_LOGICAL: f64 = 16.0;
/// How close to a dock a dropped widget must be to snap to it.
#[cfg_attr(not(test), allow(dead_code))]
pub const WIDGET_SNAP_DISTANCE_LOGICAL: f64 = 36.0;
/// Pointer travel below this is a click, not a drag.
pub const WIDGET_DRAG_THRESHOLD_LOGICAL: f64 = 4.0;
pub const WIDGET_DRAG_FRAME_MS: u64 = 16;
/// A drag whose release never arrives is dropped after this long.
pub const WIDGET_DRAG_MAX_SECS: u64 = 30;
pub const WIDGET_TICK_MS: u64 = 500;
/// The widget is re-placed every 4th tick (2 s).
pub const WIDGET_PLACE_EVERY_TICKS: u32 = 4;

pub const CANCELLED_MSG: &str = "ยกเลิกการทำงานแล้ว";

pub fn is_cancelled(msg: &str) -> bool {
    msg == CANCELLED_MSG
}

pub const TH_EN_PROMPT_BIAS: &str =
    "สวัสดีครับ วันนี้คุยกันเป็นภาษาไทยและภาษาอังกฤษ เช่น hello world project API";

pub const ELEVENLABS_API_BASE: &str = "https://api.elevenlabs.io/v1";
pub const ELEVENLABS_DEFAULT_MODEL: &str = "scribe_v2";
pub const ELEVENLABS_STT_ONLY_MESSAGE: &str =
    "ElevenLabs รองรับเฉพาะถอดเสียงใน OpenPood — AI polish และ Translate ต้องเลือก provider อื่น";

pub const GEMINI_API_BASE: &str = "https://generativelanguage.googleapis.com/v1beta";

pub const ALLOWED_ROUTES: &[&str] = &["/", "/history", "/dictionary", "/apps", "/settings", "/onboarding"];

pub fn validate_api_base_url(raw: &str) -> Option<&'static str> {
    let Ok(parsed) = url::Url::parse(raw) else {
        return Some("API Base URL ไม่ใช่ URL ที่ถูกต้อง");
    };
    match (parsed.scheme(), parsed.host_str()) {
        ("https", Some(_)) => None,
        ("http", Some("localhost" | "127.0.0.1" | "[::1]")) => None,
        ("http", Some(_)) => {
            Some("API Base URL ต้องเป็น https:// (อนุญาต http:// เฉพาะ localhost)")
        }
        _ => Some("API Base URL ไม่ใช่ URL ที่ถูกต้อง"),
    }
}

/// Electron uses `Control+Space`; Tauri global shortcuts expect `Ctrl+Space`.
pub fn tauri_accelerator(electron_style: &str) -> String {
    electron_style
        .replace("Control+", "Ctrl+")
        .replace("Command+", "Cmd+")
        .replace("Meta+", "Super+")
        .replace("Option+", "Alt+")
}

#[cfg(test)]
mod tests {
    use super::validate_api_base_url;

    #[test]
    fn validate_api_base_url_accepts_https_and_loopback_http_with_ports() {
        let accepted = [
            "https://openrouter.ai/api/v1",
            "https://api.openai.com/v1",
            "https://example.com:8443/v1",
            "http://localhost/v1",
            "http://localhost:11434/v1",
            "http://127.0.0.1/v1",
            "http://127.0.0.1:1234/v1",
            "http://[::1]/v1",
            "http://[::1]:8080/v1",
        ];
        for url in accepted {
            assert_eq!(validate_api_base_url(url), None, "expected accept for {url}");
        }
    }

    #[test]
    fn validate_api_base_url_rejects_non_loopback_http_and_malformed_urls() {
        let rejected = [
            "http://localhost:x@evil.com",
            "http://localhost.evil.com:80",
            "http://localhost@evil.com",
            "http://localhost:99999/v1",
            "http://192.168.1.5:11434/v1",
            "http://0.0.0.0:1/v1",
            "http://example.com/v1",
            "https://",
            "http://",
            "localhost:11434/v1",
            "ftp://localhost/v1",
            "",
        ];
        for url in rejected {
            assert!(
                validate_api_base_url(url).is_some(),
                "expected reject for {url}"
            );
        }
    }
}