// Shared limits and timing policy (frontend copies live in src/lib/runtimeConfig.ts).
pub mod autostart;
pub mod hotkeys;
pub mod mic_permission;
pub mod updater;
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

pub fn is_loopback_host(host: &str) -> bool {
    host == "localhost" || host == "127.0.0.1" || host == "::1" || host == "[::1]"
}

fn parse_scheme_host(raw: &str) -> Option<(&str, &str)> {
    let (scheme, rest) = raw
        .strip_prefix("https://")
        .map(|r| ("https", r))
        .or_else(|| raw.strip_prefix("http://").map(|r| ("http", r)))?;
    let host = rest.split(['/', '?', '#']).next()?.trim();
    if host.is_empty() {
        return None;
    }
    Some((scheme, host))
}

pub fn validate_api_base_url(raw: &str) -> Option<&'static str> {
    let Some((scheme, host)) = parse_scheme_host(raw) else {
        return Some("API Base URL ไม่ใช่ URL ที่ถูกต้อง");
    };
    if scheme == "https" {
        return None;
    }
    if scheme == "http" && is_loopback_host(host) {
        return None;
    }
    Some("API Base URL ต้องเป็น https:// (อนุญาต http:// เฉพาะ localhost)")
}

/// Electron uses `Control+Space`; Tauri global shortcuts expect `Ctrl+Space`.
pub fn tauri_accelerator(electron_style: &str) -> String {
    electron_style
        .replace("Control+", "Ctrl+")
        .replace("Command+", "Cmd+")
        .replace("Super+", "Super+")
        .replace("Meta+", "Super+")
        .replace("Option+", "Alt+")
}