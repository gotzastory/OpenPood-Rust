use std::path::PathBuf;

use parking_lot::RwLock;
use serde::{Deserialize, Serialize};

use crate::crypto::{decrypt_api_key, encrypt_api_key};
use crate::runtime::{self, validate_api_base_url, MAX_RECORDING_SEC};

use crate::models::{find_model, DEFAULT_LOCAL_MODEL_ID};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SttEngine {
    #[default]
    Cloud,
    Local,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ComputeDevice {
    #[default]
    Auto,
    Gpu,
    Cpu,
}

fn default_local_model_id() -> String {
    DEFAULT_LOCAL_MODEL_ID.to_string()
}

pub fn sanitize_polish_custom_rules(raw: &str) -> String {
    let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
    normalized
        .chars()
        .filter(|&c| !c.is_control() || c == '\n' || c == '\t')
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WidgetDisplay {
    #[default]
    AutoHide,
    Always,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Dock {
    TopLeft,
    TopCenter,
    TopRight,
    BottomLeft,
    #[default]
    BottomCenter,
    BottomRight,
    Custom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WidgetTheme {
    #[default]
    Auto,
    Light,
    Dark,
}

/// The `widget` object in config.json.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct WidgetSettings {
    pub display: WidgetDisplay,
    pub dock: Dock,
    /// Share of the free space (work area minus window), used by `Dock::Custom`.
    pub x: f64,
    pub y: f64,
    /// Monitor device name; "" means the primary monitor.
    pub monitor: String,
    pub snap: bool,
    pub locked: bool,
    pub show_mode_badge: bool,
    pub show_app_badge: bool,
    pub theme: WidgetTheme,
}

impl Default for WidgetSettings {
    fn default() -> Self {
        Self {
            display: WidgetDisplay::AutoHide,
            dock: Dock::BottomCenter,
            x: 0.5,
            y: 1.0,
            monitor: String::new(),
            snap: true,
            locked: false,
            show_mode_badge: true,
            show_app_badge: true,
            theme: WidgetTheme::Auto,
        }
    }
}

impl WidgetSettings {
    fn is_valid(&self) -> bool {
        (0.0..=1.0).contains(&self.x) && (0.0..=1.0).contains(&self.y) && self.monitor.len() <= 2048
    }

    /// Overlay the fields present in `partial`; any bad value rejects all of it.
    fn merged(&self, partial: &serde_json::Value) -> Result<Self, String> {
        let invalid = || "ค่าการตั้งค่าวิดเจ็ตไม่ถูกต้อง".to_string();
        let patch = partial.as_object().ok_or_else(invalid)?;
        let mut value = serde_json::to_value(self).map_err(|_| invalid())?;
        for (key, field) in patch {
            value[key] = field.clone();
        }
        serde_json::from_value::<Self>(value)
            .ok()
            .filter(Self::is_valid)
            .ok_or_else(invalid)
    }
}

/// A bad `widget` resets only itself. Failing here would back up and reset the
/// whole config, API key included.
fn widget_or_default<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<WidgetSettings, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value)
        .ok()
        .filter(WidgetSettings::is_valid)
        .unwrap_or_default())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AppSettings {
    /// Decrypted key, in memory only: never written by serde.
    #[serde(skip)]
    pub api_key: String,
    pub api_base_url: String,
    pub model: String,
    pub hotkey: String,
    pub language: String,
    pub mic_device_id: String,
    pub launch_at_startup: bool,
    pub play_sound: bool,
    pub max_duration_sec: u32,
    pub onboarding_completed: bool,
    pub strip_fillers_enabled: bool,
    pub thai_mai_yamok_enabled: bool,
    pub allow_question_mark: bool,
    pub ai_polish_enabled: bool,
    pub polish_custom_rules: String,
    pub chat_model: String,
    pub raw_dictate_hotkey: String,
    pub translate_hotkey: String,
    pub translate_target_lang: String,
    pub save_history: bool,
    pub stt_engine: SttEngine,
    pub local_model_id: String,
    pub local_compute_device: ComputeDevice,
    pub local_idle_unload_sec: u32,
    pub cloud_api_enabled: bool,
    #[serde(deserialize_with = "widget_or_default")]
    pub widget: WidgetSettings,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            api_key: String::new(),
            api_base_url: "https://openrouter.ai/api/v1".into(),
            model: "microsoft/mai-transcribe-2.5".into(),
            hotkey: "Control+Space".into(),
            language: String::new(),
            mic_device_id: String::new(),
            launch_at_startup: false,
            play_sound: true,
            max_duration_sec: 120,
            onboarding_completed: false,
            strip_fillers_enabled: true,
            thai_mai_yamok_enabled: true,
            allow_question_mark: true,
            ai_polish_enabled: false,
            polish_custom_rules: String::new(),
            chat_model: "google/gemini-2.5-flash-lite".into(),
            raw_dictate_hotkey: String::new(),
            translate_hotkey: "Control+Alt+T".into(),
            translate_target_lang: "en".into(),
            save_history: true,
            stt_engine: SttEngine::Cloud,
            local_model_id: default_local_model_id(),
            local_compute_device: ComputeDevice::Auto,
            local_idle_unload_sec: 300,
            cloud_api_enabled: true,
            widget: WidgetSettings::default(),
        }
    }
}

/// What `get_settings` returns to the UI. `apiKey` is always "".
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RendererSettings {
    api_key: String,
    has_api_key: bool,
    #[serde(flatten)]
    rest: AppSettings,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredSettings {
    #[serde(default)]
    api_key_encrypted: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    api_key: Option<String>,
    #[serde(flatten)]
    rest: AppSettings,
}

fn default_stored() -> StoredSettings {
    StoredSettings {
        api_key_encrypted: String::new(),
        api_key: None,
        rest: AppSettings::default(),
    }
}

fn config_path() -> PathBuf {
    super::store_directory().join("config.json")
}

pub struct SettingsStore {
    path: PathBuf,
    stored: RwLock<StoredSettings>,
    load_warning: parking_lot::Mutex<Option<String>>,
    persist_blocked: bool,
}

/// Pasted keys often carry stray spaces or line breaks.
/// The one saved key belongs to the saved provider; never send it to another host.
pub(crate) fn check_saved_key_origin(saved: &AppSettings, url: &str) -> Result<(), String> {
    let origin = |raw: &str| url::Url::parse(raw.trim()).ok().map(|u| u.origin());
    if saved.api_key.is_empty() || origin(url) == origin(&saved.api_base_url) {
        return Ok(());
    }
    Err("เปลี่ยนผู้ให้บริการแล้ว กรุณาใส่ API Key ของผู้ให้บริการใหม่".into())
}

pub(crate) fn clean_api_key(raw: &str) -> String {
    raw.chars()
        .filter(|c| !c.is_whitespace() && !c.is_control())
        .collect()
}

impl SettingsStore {
    pub fn load() -> Self {
        let _ = super::ensure_store_dir();
        Self::load_from(config_path())
    }

    pub fn load_from(path: PathBuf) -> Self {
        let (stored, load_warning, persist_blocked) =
            super::load_json_or_backup::<StoredSettings>(&path, "config.json")
                .or_default(default_stored);
        let store = Self {
            path,
            stored: RwLock::new(stored),
            load_warning: parking_lot::Mutex::new(load_warning),
            persist_blocked,
        };
        store.migrate_legacy_api_key();
        store
    }

    pub fn take_load_warning(&self) -> Option<String> {
        self.load_warning.lock().take()
    }

    fn migrate_legacy_api_key(&self) {
        let mut stored = self.stored.write();
        let Some(ref legacy) = stored.api_key else {
            return;
        };
        let mut next = stored.clone();
        if !legacy.is_empty() && decrypt_api_key(&next.api_key_encrypted).is_empty() {
            let Ok(enc) = encrypt_api_key(legacy) else {
                return;
            };
            next.api_key_encrypted = enc;
        }
        next.api_key = None;
        let _ = self.persist(&next);
        *stored = next;
    }

    fn persist(&self, stored: &StoredSettings) -> Result<(), String> {
        if self.persist_blocked {
            return Err("ไฟล์ตั้งค่าเดิมอ่านไม่ได้ จึงไม่บันทึกทับ กรุณาตรวจสิทธิ์ไฟล์".to_string());
        }
        let json = serde_json::to_string_pretty(stored)
            .map_err(|_| "บันทึกการตั้งค่าไม่สำเร็จ กรุณาตรวจสอบพื้นที่และสิทธิ์เขียนไฟล์".to_string())?;
        super::write_atomic(&self.path, json.as_bytes())
            .map_err(|_| "บันทึกการตั้งค่าไม่สำเร็จ กรุณาตรวจสอบพื้นที่และสิทธิ์เขียนไฟล์".to_string())
    }

    fn to_app_settings(stored: &StoredSettings) -> AppSettings {
        // The key goes into this copy only; `stored.rest.api_key` stays empty.
        let mut s = stored.rest.clone();
        s.api_key = decrypt_api_key(&stored.api_key_encrypted);
        if s.max_duration_sec == 0 {
            s.max_duration_sec = 120;
        }
        s.max_duration_sec = s.max_duration_sec.min(MAX_RECORDING_SEC);
        if find_model(&s.local_model_id).is_none() {
            s.local_model_id = default_local_model_id();
        }
        s
    }

    pub fn get(&self) -> AppSettings {
        let stored = self.stored.read();
        Self::to_app_settings(&stored)
    }

    /// The widget settings alone, without decrypting the API key.
    pub fn widget(&self) -> WidgetSettings {
        self.stored.read().rest.widget.clone()
    }

    pub fn get_renderer(&self) -> RendererSettings {
        let mut rest = self.get();
        let has_api_key = !std::mem::take(&mut rest.api_key).is_empty();
        RendererSettings {
            api_key: String::new(),
            has_api_key,
            rest,
        }
    }

    pub fn set(&self, partial: serde_json::Value) -> Result<AppSettings, String> {
        let obj = partial
            .as_object()
            .ok_or_else(|| "invalid settings payload".to_string())?;
        // Held until the save is done, so two writers cannot drop each other's change.
        let mut current = self.stored.write();
        let mut stored = current.clone();

        if let Some(url) = obj.get("apiBaseUrl").and_then(|v| v.as_str()) {
            if obj.get("apiKey").and_then(|v| v.as_str()).is_none() {
                check_saved_key_origin(&Self::to_app_settings(&current), url)?;
            }
        }

        if let Some(api_key) = obj.get("apiKey").and_then(|v| v.as_str()) {
            let api_key = clean_api_key(api_key);
            if api_key.len() > 4096 {
                return Err("API key ยาวเกินขีดจำกัด".into());
            }
            stored.api_key_encrypted = encrypt_api_key(&api_key)?;
            stored.api_key = None;
        }

        macro_rules! str_field {
            ($key:expr, $field:ident) => {
                if let Some(value) = obj.get($key).and_then(|v| v.as_str()) {
                    if value.len() > 2048 {
                        return Err("ค่าการตั้งค่ายาวเกินขีดจำกัด".into());
                    }
                    stored.rest.$field = value.to_string();
                }
            };
        }

        macro_rules! bool_field {
            ($key:expr, $field:ident) => {
                if let Some(value) = obj.get($key).and_then(|v| v.as_bool()) {
                    stored.rest.$field = value;
                }
            };
        }

        if let Some(value) = obj.get("apiBaseUrl").and_then(|v| v.as_str()) {
            if value.len() > 2048 {
                return Err("ค่าการตั้งค่ายาวเกินขีดจำกัด".into());
            }
            if let Some(err) = validate_api_base_url(value) {
                return Err(err.into());
            }
            stored.rest.api_base_url = value.to_string();
        }

        str_field!("model", model);
        str_field!("hotkey", hotkey);
        str_field!("language", language);
        str_field!("micDeviceId", mic_device_id);
        bool_field!("launchAtStartup", launch_at_startup);
        bool_field!("playSound", play_sound);
        if let Some(raw) = obj.get("maxDurationSec") {
            let valid = raw
                .as_u64()
                .and_then(|v| u32::try_from(v).ok())
                .filter(|v| (1..=MAX_RECORDING_SEC).contains(v));
            let Some(val) = valid else {
                return Err(format!(
                    "เวลาอัดเสียงต้องอยู่ระหว่าง 1–{} วินาที",
                    MAX_RECORDING_SEC
                ));
            };
            stored.rest.max_duration_sec = val;
        }
        bool_field!("onboardingCompleted", onboarding_completed);
        bool_field!("stripFillersEnabled", strip_fillers_enabled);
        bool_field!("thaiMaiYamokEnabled", thai_mai_yamok_enabled);
        bool_field!("allowQuestionMark", allow_question_mark);
        bool_field!("aiPolishEnabled", ai_polish_enabled);
        if let Some(value) = obj.get("polishCustomRules").and_then(|v| v.as_str()) {
            let cleaned = sanitize_polish_custom_rules(value);
            if cleaned.chars().count() > 1000 {
                return Err("กฎพิเศษ AI Polish ต้องไม่เกิน 1,000 ตัวอักษร".into());
            }
            stored.rest.polish_custom_rules = cleaned;
        }
        str_field!("chatModel", chat_model);
        if let Some(value) = obj.get("rawDictateHotkey").and_then(|v| v.as_str()) {
            let trimmed = value.trim();
            if trimmed.len() > 64 {
                return Err("ปุ่มลัดยาวเกินขีดจำกัด".into());
            }
            stored.rest.raw_dictate_hotkey = trimmed.to_string();
        }
        str_field!("translateHotkey", translate_hotkey);
        str_field!("translateTargetLang", translate_target_lang);
        bool_field!("saveHistory", save_history);
        if let Some(val) = obj.get("sttEngine") {
            let parsed: SttEngine = serde_json::from_value(val.clone())
                .map_err(|_| "sttEngine ต้องเป็น 'cloud' หรือ 'local'".to_string())?;
            stored.rest.stt_engine = parsed;
        }
        if let Some(val) = obj.get("localModelId").and_then(|v| v.as_str()) {
            let trimmed = val.trim();
            if find_model(trimmed).is_none() {
                return Err(format!("ไม่พบโมเดลออฟไลน์ '{trimmed}' ในรายการ"));
            }
            stored.rest.local_model_id = trimmed.to_string();
        }
        if let Some(val) = obj.get("localComputeDevice") {
            let parsed: ComputeDevice = serde_json::from_value(val.clone())
                .map_err(|_| "localComputeDevice ต้องเป็น 'auto', 'gpu' หรือ 'cpu'".to_string())?;
            stored.rest.local_compute_device = parsed;
        }
        if let Some(val) = obj.get("localIdleUnloadSec").and_then(|v| v.as_u64()) {
            if val > 86_400 {
                return Err("localIdleUnloadSec ต้องไม่เกิน 86400 วินาที".to_string());
            }
            stored.rest.local_idle_unload_sec = val as u32;
        }
        bool_field!("cloudApiEnabled", cloud_api_enabled);
        if let Some(value) = obj.get("widget") {
            stored.rest.widget = stored.rest.widget.merged(value)?;
        }

        self.persist(&stored)?;
        let result = Self::to_app_settings(&stored);
        *current = stored;
        Ok(result)
    }
}

pub fn is_eleven_labs(settings: &AppSettings) -> bool {
    settings
        .api_base_url
        .trim_end_matches('/')
        .eq(runtime::ELEVENLABS_API_BASE)
}

pub fn is_gemini(settings: &AppSettings) -> bool {
    settings
        .api_base_url
        .trim_end_matches('/')
        .eq(runtime::GEMINI_API_BASE)
}

#[cfg(test)]
mod tests {
    use super::default_stored;

    /// Model picker catalog shared with the Electron app (src/lib/transcriptionModels.ts).
    const MODEL_CATALOG: &str = include_str!("../../../src/lib/transcriptionModels.ts");

    #[test]
    fn default_stt_model_is_in_the_openrouter_catalog() {
        let model = default_stored().rest.model;
        assert!(MODEL_CATALOG.contains(&format!("\"{model}\"")), "{model} missing");
    }

    #[test]
    fn catalog_contains_minimal_openrouter_fallback_defaults() {
        for id in [
            "microsoft/mai-transcribe-2.5",
            "google/gemini-2.5-flash-lite",
        ] {
            assert!(MODEL_CATALOG.contains(&format!("\"{id}\"")), "{id} missing");
        }
    }

    #[test]
    fn v010_config_without_local_stt_fields_deserializes_with_defaults() {
        let v010_json = r#"{
            "apiKeyEncrypted": "",
            "apiBaseUrl": "https://openrouter.ai/api/v1",
            "model": "openai/whisper-large-v3-turbo",
            "hotkey": "Control+Space",
            "language": "",
            "micDeviceId": "",
            "launchAtStartup": false,
            "playSound": true,
            "maxDurationSec": 120,
            "onboardingCompleted": true,
            "stripFillersEnabled": true,
            "aiPolishEnabled": false,
            "chatModel": "google/gemini-3.5-flash-lite",
            "translateHotkey": "Control+Alt+T",
            "translateTargetLang": "en",
            "saveHistory": true
        }"#;
        let stored: super::StoredSettings = serde_json::from_str(v010_json).expect("v0.1.0 json parses");
        assert_eq!(stored.rest.stt_engine, super::SttEngine::Cloud);
        assert_eq!(stored.rest.local_model_id, crate::models::DEFAULT_LOCAL_MODEL_ID);
        assert_eq!(stored.rest.local_compute_device, super::ComputeDevice::Auto);
        assert_eq!(stored.rest.local_idle_unload_sec, 300);
        assert!(stored.rest.cloud_api_enabled);
        assert!(stored.rest.thai_mai_yamok_enabled);
        assert!(stored.rest.allow_question_mark);
        assert_eq!(stored.rest.polish_custom_rules, "");
        assert_eq!(stored.rest.raw_dictate_hotkey, "");
    }

    #[test]
    fn cloud_api_enabled_false_persists_without_clearing_api_key() {
        let dir = std::env::temp_dir().join(format!("openpood_settings_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let path = dir.join("config.json");
        let mut initial = default_stored();
        initial.api_key_encrypted = "sealed-key-sentinel".to_string();
        let store = super::SettingsStore {
            path,
            stored: parking_lot::RwLock::new(initial),
            load_warning: parking_lot::Mutex::new(None),
            persist_blocked: false,
        };

        let updated = store
            .set(serde_json::json!({ "cloudApiEnabled": false }))
            .expect("set cloudApiEnabled false");
        assert!(!updated.cloud_api_enabled);
        assert_eq!(store.stored.read().api_key_encrypted, "sealed-key-sentinel");

        let raw = std::fs::read_to_string(&store.path).expect("read config.json");
        let reloaded: super::StoredSettings = serde_json::from_str(&raw).expect("parse config.json");
        assert!(!reloaded.rest.cloud_api_enabled);
        assert_eq!(reloaded.api_key_encrypted, "sealed-key-sentinel");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn saved_key_is_never_reused_for_another_origin() {
        let dir = std::env::temp_dir().join(format!("openpood_origin_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let store = super::SettingsStore::load_from(dir.join("config.json"));
        let set = |v: serde_json::Value| store.set(v);

        set(serde_json::json!({ "apiBaseUrl": "https://a.example/v1" })).expect("no key yet");
        set(serde_json::json!({ "apiKey": "sk-a" })).expect("save key");
        assert!(set(serde_json::json!({ "apiBaseUrl": "https://b.example/v1" })).is_err());
        assert_eq!(store.get().api_base_url, "https://a.example/v1");
        set(serde_json::json!({ "apiBaseUrl": "https://a.example/v2" })).expect("same origin");
        set(serde_json::json!({ "apiBaseUrl": "https://b.example/v1", "apiKey": "sk-b" }))
            .expect("new key");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn polish_custom_rules_counts_unicode_chars_up_to_1000() {
        let dir = std::env::temp_dir().join(format!("openpood_rules_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let path = dir.join("config.json");
        let store = super::SettingsStore {
            path,
            stored: parking_lot::RwLock::new(default_stored()),
            load_warning: parking_lot::Mutex::new(None),
            persist_blocked: false,
        };

        let valid_thai = "ก".repeat(1000);
        let updated = store
            .set(serde_json::json!({ "polishCustomRules": valid_thai }))
            .expect("1000 Thai chars (3000 UTF-8 bytes) should be accepted");
        assert_eq!(updated.polish_custom_rules.chars().count(), 1000);

        let too_long = "ข".repeat(1001);
        let err = store
            .set(serde_json::json!({ "polishCustomRules": too_long, "model": "changed" }))
            .expect_err("1001 Thai chars should be rejected");
        assert!(err.contains("1,000"));
        assert_ne!(store.get().model, "changed");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn loads_legacy_config_without_new_fields_and_preserves_encrypted_key() {
        let dir = std::env::temp_dir().join(format!("openpood_legacy_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let path = dir.join("config.json");
        std::fs::write(
            &path,
            r#"{"apiKeyEncrypted":"sealed-sentinel","model":"whisper-1"}"#,
        )
        .expect("write legacy config");

        let store = super::SettingsStore::load_from(path);
        assert!(store.take_load_warning().is_none());
        let s = store.get();
        assert_eq!(s.model, "whisper-1");
        assert_eq!(s.chat_model, "google/gemini-2.5-flash-lite");
        assert_eq!(s.translate_hotkey, "Control+Alt+T");
        assert!(s.save_history);
        assert!(!s.ai_polish_enabled);
        assert_eq!(store.stored.read().api_key_encrypted, "sealed-sentinel");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_config_creates_backup_and_warns_without_overwriting_until_set() {
        let dir = std::env::temp_dir().join(format!("openpood_corrupt_cfg_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let path = dir.join("config.json");
        std::fs::write(&path, b"{broken").expect("write broken config");

        let store = super::SettingsStore::load_from(path.clone());
        let warning = store.take_load_warning().expect("should emit backup warning");
        assert!(warning.contains("config.json.corrupt-"));
        assert_eq!(std::fs::read(&warning).expect("read backup"), b"{broken");
        assert!(!path.exists());

        store.set(serde_json::json!({ "model": "after-recover" })).expect("set after backup");
        assert!(path.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn persist_blocked_returns_err_when_backup_or_read_fails() {
        let dir = std::env::temp_dir().join(format!("openpood_blocked_cfg_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let path = dir.join("config.json");
        // Directory at config.json path cannot be read as a file -> LoadOutcome::Failed -> persist_blocked
        std::fs::create_dir_all(&path).expect("create dir sentinel");

        let store = super::SettingsStore::load_from(path);
        let err = store
            .set(serde_json::json!({ "model": "should-fail" }))
            .expect_err("persist should be blocked");
        assert!(err.contains("อ่านไม่ได้"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn max_duration_sec_rejects_u32_overflow() {
        let dir = std::env::temp_dir().join(format!("openpood_dur_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let store = super::SettingsStore::load_from(dir.join("config.json"));
        let err = store
            .set(serde_json::json!({ "maxDurationSec": 4294967297u64 }))
            .expect_err("overflow value must be rejected");
        assert!(err.contains("เวลาอัดเสียง"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn migrate_legacy_plaintext_only_encrypts_and_clears_on_disk() {
        let dir = std::env::temp_dir().join(format!("openpood_mig_plain_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let path = dir.join("config.json");
        std::fs::write(&path, r#"{"apiKey":"sk-legacy-plain"}"#).expect("write legacy");

        let store = super::SettingsStore::load_from(path.clone());
        assert_eq!(store.get().api_key, "sk-legacy-plain");
        let disk: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).expect("read migrated")).expect("json");
        assert!(disk.get("apiKey").is_none(), "apiKey must be removed on disk");
        assert!(
            disk.get("apiKeyEncrypted")
                .and_then(|v| v.as_str())
                .is_some_and(|s| !s.is_empty()),
            "apiKeyEncrypted must be persisted"
        );

        let before_reload = std::fs::read(&path).expect("read before reload");
        let reloaded = super::SettingsStore::load_from(path.clone());
        assert_eq!(reloaded.get().api_key, "sk-legacy-plain");
        assert_eq!(
            std::fs::read(&path).expect("read after reload"),
            before_reload,
            "reload must produce byte-identical file"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn migrate_legacy_keeps_valid_encrypted_and_replaces_invalid_encrypted() {
        let dir = std::env::temp_dir().join(format!("openpood_mig_both_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("create temp dir");

        let valid_enc = super::encrypt_api_key("sk-current-valid").expect("encrypt");
        let valid_path = dir.join("valid.json");
        std::fs::write(
            &valid_path,
            serde_json::json!({
                "apiKey": "sk-old-legacy",
                "apiKeyEncrypted": valid_enc,
            })
            .to_string(),
        )
        .expect("write valid both");
        let store_valid = super::SettingsStore::load_from(valid_path.clone());
        assert_eq!(store_valid.get().api_key, "sk-current-valid");
        let disk_valid: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&valid_path).expect("read valid")).expect("json");
        assert!(disk_valid.get("apiKey").is_none());

        let invalid_path = dir.join("invalid.json");
        std::fs::write(
            &invalid_path,
            r#"{"apiKey":"sk-rescue-legacy","apiKeyEncrypted":"not-valid-ciphertext"}"#,
        )
        .expect("write invalid both");
        let store_invalid = super::SettingsStore::load_from(invalid_path.clone());
        assert_eq!(store_invalid.get().api_key, "sk-rescue-legacy");
        let disk_invalid: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&invalid_path).expect("read invalid"))
                .expect("json");
        assert!(disk_invalid.get("apiKey").is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn migrate_legacy_empty_string_clears_and_missing_or_null_does_not_write() {
        let dir = std::env::temp_dir().join(format!("openpood_mig_empty_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("create temp dir");

        let empty_path = dir.join("empty.json");
        std::fs::write(&empty_path, r#"{"apiKey":""}"#).expect("write empty");
        let store_empty = super::SettingsStore::load_from(empty_path.clone());
        assert_eq!(store_empty.get().api_key, "");
        let disk_empty: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&empty_path).expect("read empty")).expect("json");
        assert!(disk_empty.get("apiKey").is_none());

        let missing_path = dir.join("missing.json");
        let _ = super::SettingsStore::load_from(missing_path.clone());
        assert!(!missing_path.exists(), "missing file must not be created");

        let null_path = dir.join("null.json");
        let raw_null = br#"{"apiKey":null,"model":"whisper-1"}"#;
        std::fs::write(&null_path, raw_null).expect("write null");
        let _ = super::SettingsStore::load_from(null_path.clone());
        assert_eq!(
            std::fs::read(&null_path).expect("read null"),
            raw_null,
            "null apiKey must not rewrite file"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn migrate_legacy_persists_in_memory_on_write_failure_then_cleans_on_next_set() {
        let dir = std::env::temp_dir().join(format!("openpood_mig_fail_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let path = dir.join("config.json");
        let tmp_blocker = dir.join("config.json.tmp");
        std::fs::write(&path, r#"{"apiKey":"sk-temp-blocked"}"#).expect("write legacy");
        std::fs::create_dir_all(&tmp_blocker).expect("create tmp blocker dir");

        let store = super::SettingsStore::load_from(path.clone());
        assert_eq!(store.get().api_key, "sk-temp-blocked");
        let raw_still_legacy = std::fs::read_to_string(&path).expect("read legacy");
        assert!(raw_still_legacy.contains("apiKey"));

        std::fs::remove_dir(&tmp_blocker).expect("remove tmp blocker dir");
        store
            .set(serde_json::json!({ "model": "whisper-1" }))
            .expect("set should now persist");
        let disk: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).expect("read cleaned")).expect("json");
        assert!(disk.get("apiKey").is_none());
        assert_eq!(
            super::SettingsStore::load_from(path).get().api_key,
            "sk-temp-blocked"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    const SENTINEL_KEY: &str = "sk-sentinel-never-leaks";

    fn temp_config(name: &str, raw: Option<&str>) -> (std::path::PathBuf, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("openpood_{name}_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let path = dir.join("config.json");
        if let Some(raw) = raw {
            std::fs::write(&path, raw).expect("write config");
        }
        (dir, path)
    }

    fn renderer_json(store: &super::SettingsStore) -> String {
        serde_json::to_string(&store.get_renderer()).expect("serialize renderer")
    }

    fn default_renderer_json() -> String {
        format!(
            r#"{{"apiKey":"","hasApiKey":false,"apiBaseUrl":"https://openrouter.ai/api/v1","model":"microsoft/mai-transcribe-2.5","hotkey":"Control+Space","language":"","micDeviceId":"","launchAtStartup":false,"playSound":true,"maxDurationSec":120,"onboardingCompleted":false,"stripFillersEnabled":true,"thaiMaiYamokEnabled":true,"allowQuestionMark":true,"aiPolishEnabled":false,"polishCustomRules":"","chatModel":"google/gemini-2.5-flash-lite","rawDictateHotkey":"","translateHotkey":"Control+Alt+T","translateTargetLang":"en","saveHistory":true,"sttEngine":"cloud","localModelId":"{}","localComputeDevice":"auto","localIdleUnloadSec":300,"cloudApiEnabled":true,"widget":{{"display":"auto-hide","dock":"bottom-center","x":0.5,"y":1.0,"monitor":"","snap":true,"locked":false,"showModeBadge":true,"showAppBadge":true,"theme":"auto"}}}}"#,
            crate::models::DEFAULT_LOCAL_MODEL_ID
        )
    }

    #[test]
    fn renderer_and_disk_json_keep_every_key_in_order_without_the_api_key() {
        let (dir, path) = temp_config("shape", None);
        let store = super::SettingsStore::load_from(path.clone());
        let model_id = crate::models::DEFAULT_LOCAL_MODEL_ID;
        // Every field gets a non-default value, so a swapped or dropped field shows up.
        store
            .set(serde_json::json!({
                "apiKey": SENTINEL_KEY, "apiBaseUrl": "https://example.com/v1", "model": "m",
                "hotkey": "h", "language": "th", "micDeviceId": "mic", "launchAtStartup": true,
                "playSound": false, "maxDurationSec": 60, "onboardingCompleted": true,
                "stripFillersEnabled": false, "thaiMaiYamokEnabled": false,
                "allowQuestionMark": false, "aiPolishEnabled": true, "polishCustomRules": "rules",
                "chatModel": "chat", "rawDictateHotkey": "raw", "translateHotkey": "tr",
                "translateTargetLang": "ja", "saveHistory": false, "sttEngine": "local",
                "localModelId": model_id, "localComputeDevice": "cpu", "localIdleUnloadSec": 7,
                "cloudApiEnabled": false,
                "widget": {
                    "display": "always", "dock": "custom", "x": 0.25, "y": 0.75,
                    "monitor": "DISPLAY2", "snap": false, "locked": true,
                    "showModeBadge": false, "showAppBadge": false, "theme": "dark",
                },
            }))
            .expect("set every field");
        assert_eq!(store.get().api_key, SENTINEL_KEY);

        let tail = format!(
            r#""apiBaseUrl":"https://example.com/v1","model":"m","hotkey":"h","language":"th","micDeviceId":"mic","launchAtStartup":true,"playSound":false,"maxDurationSec":60,"onboardingCompleted":true,"stripFillersEnabled":false,"thaiMaiYamokEnabled":false,"allowQuestionMark":false,"aiPolishEnabled":true,"polishCustomRules":"rules","chatModel":"chat","rawDictateHotkey":"raw","translateHotkey":"tr","translateTargetLang":"ja","saveHistory":false,"sttEngine":"local","localModelId":"{model_id}","localComputeDevice":"cpu","localIdleUnloadSec":7,"cloudApiEnabled":false,"widget":{{"display":"always","dock":"custom","x":0.25,"y":0.75,"monitor":"DISPLAY2","snap":false,"locked":true,"showModeBadge":false,"showAppBadge":false,"theme":"dark"}}}}"#
        );
        let renderer = renderer_json(&store);
        assert_eq!(renderer, format!(r#"{{"apiKey":"","hasApiKey":true,{tail}"#));
        assert_eq!(renderer.matches(r#""apiKey":"#).count(), 1);
        assert!(!renderer.contains(SENTINEL_KEY));

        let disk = std::fs::read_to_string(&path).expect("read config.json");
        assert!(!disk.contains(SENTINEL_KEY));
        let value: serde_json::Value = serde_json::from_str(&disk).expect("json");
        let sealed = value["apiKeyEncrypted"].as_str().expect("sealed key");
        assert!(!sealed.is_empty());
        // Pretty-printed disk format: same keys and order as the renderer, minus the key fields.
        let compact: String = disk.lines().map(str::trim).collect::<String>().replace("\": ", "\":");
        assert_eq!(compact, format!(r#"{{"apiKeyEncrypted":"{sealed}",{tail}"#));

        assert_eq!(renderer_json(&super::SettingsStore::load_from(path)), renderer);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn empty_and_legacy_configs_load_without_leaking_the_key() {
        let (dir, path) = temp_config("empty_obj", Some("{}"));
        let store = super::SettingsStore::load_from(path);
        assert!(store.take_load_warning().is_none());
        assert_eq!(renderer_json(&store), default_renderer_json());
        let _ = std::fs::remove_dir_all(&dir);

        let raw = format!(r#"{{"apiKey":"{SENTINEL_KEY}","unknownField":1}}"#);
        let (dir, path) = temp_config("legacy_leak", Some(&raw));
        let store = super::SettingsStore::load_from(path.clone());
        assert!(store.take_load_warning().is_none());
        assert_eq!(store.get().api_key, SENTINEL_KEY);
        assert_eq!(
            renderer_json(&store),
            default_renderer_json().replace(r#""hasApiKey":false"#, r#""hasApiKey":true"#)
        );
        let disk = std::fs::read_to_string(&path).expect("read migrated");
        assert!(!disk.contains(SENTINEL_KEY));
        assert!(!disk.contains(r#""apiKey":"#));
        assert!(!disk.contains("unknownField"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn wrong_field_type_backs_up_the_config_and_uses_defaults() {
        let raw = r#"{"model":"kept-in-backup","maxDurationSec":"120"}"#;
        let (dir, path) = temp_config("wrong_type", Some(raw));
        let store = super::SettingsStore::load_from(path.clone());
        let backup = store.take_load_warning().expect("backup warning");
        assert_eq!(std::fs::read_to_string(&backup).expect("read backup"), raw);
        assert_eq!(renderer_json(&store), default_renderer_json());
        assert!(!path.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn normalization_applies_on_read_and_is_never_written_back() {
        for (stored_sec, read_sec) in [(0, 120), (u32::MAX, super::MAX_RECORDING_SEC)] {
            let raw = format!(r#"{{"maxDurationSec":{stored_sec},"localModelId":"gone-model"}}"#);
            let (dir, path) = temp_config("normalize", Some(&raw));
            let store = super::SettingsStore::load_from(path.clone());
            let updated = store.set(serde_json::json!({ "model": "m" })).expect("set");
            for s in [updated, store.get()] {
                assert_eq!(s.max_duration_sec, read_sec);
                assert_eq!(s.local_model_id, crate::models::DEFAULT_LOCAL_MODEL_ID);
            }
            let disk: serde_json::Value =
                serde_json::from_slice(&std::fs::read(&path).expect("read")).expect("json");
            assert_eq!(disk["maxDurationSec"], stored_sec);
            assert_eq!(disk["localModelId"], "gone-model");
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn config_without_widget_gets_the_default_and_keeps_the_key() {
        let raw = r#"{"apiKeyEncrypted":"sealed-sentinel","model":"kept"}"#;
        let (dir, path) = temp_config("no_widget", Some(raw));
        let store = super::SettingsStore::load_from(path);
        assert!(store.take_load_warning().is_none());
        assert_eq!(store.widget(), super::WidgetSettings::default());
        assert_eq!(store.stored.read().api_key_encrypted, "sealed-sentinel");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bad_widget_on_disk_resets_only_the_widget() {
        for bad in [
            r#""nope""#,
            "null",
            "7",
            r#"{"dock":"middle"}"#,
            r#"{"snap":"yes"}"#,
            r#"{"x":1.5,"theme":"dark"}"#,
        ] {
            let raw = format!(
                r#"{{"apiKeyEncrypted":"sealed-sentinel","model":"kept","widget":{bad}}}"#
            );
            let (dir, path) = temp_config("bad_widget", Some(&raw));
            let store = super::SettingsStore::load_from(path.clone());
            assert!(store.take_load_warning().is_none(), "{bad}");
            assert_eq!(store.widget(), super::WidgetSettings::default(), "{bad}");
            assert_eq!(store.get().model, "kept");
            assert_eq!(store.stored.read().api_key_encrypted, "sealed-sentinel");
            assert_eq!(std::fs::read_to_string(&path).expect("read"), raw);
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn partial_widget_keeps_the_other_fields_and_bad_values_write_nothing() {
        let (dir, path) = temp_config("widget_set", None);
        let store = super::SettingsStore::load_from(path.clone());
        store
            .set(serde_json::json!({ "widget": { "dock": "top-left", "locked": true } }))
            .expect("first patch");
        store
            .set(serde_json::json!({ "widget": { "theme": "light" } }))
            .expect("second patch");
        let widget = store.widget();
        assert_eq!(widget.dock, super::Dock::TopLeft);
        assert!(widget.locked);
        assert_eq!(widget.theme, super::WidgetTheme::Light);

        let before = std::fs::read(&path).expect("read");
        for bad in [
            serde_json::json!("x"),
            serde_json::json!({ "dock": "middle" }),
            serde_json::json!({ "display": "sometimes" }),
            serde_json::json!({ "x": 1.01 }),
            serde_json::json!({ "y": -0.1 }),
            serde_json::json!({ "locked": "no" }),
        ] {
            store
                .set(serde_json::json!({ "model": "changed", "widget": bad }))
                .expect_err("invalid widget value");
        }
        assert_eq!(std::fs::read(&path).expect("read"), before);
        assert_eq!(store.widget(), widget);
        assert_ne!(store.get().model, "changed");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn concurrent_sets_do_not_drop_each_other() {
        let (dir, path) = temp_config("concurrent_set", None);
        let store = super::SettingsStore::load_from(path);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                for i in 0..50 {
                    let _ = store.set(serde_json::json!({ "model": format!("m{i}") }));
                }
            });
            scope.spawn(|| {
                for i in 0..50 {
                    let _ = store.set(serde_json::json!({ "language": format!("l{i}") }));
                }
            });
        });
        let settings = store.get();
        assert_eq!((settings.model.as_str(), settings.language.as_str()), ("m49", "l49"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn serialized_app_settings_has_no_api_key() {
        let settings = super::AppSettings {
            api_key: SENTINEL_KEY.into(),
            ..Default::default()
        };
        let value = serde_json::to_value(settings).expect("serialize");
        assert!(value.get("apiKey").is_none());
        assert!(!value.to_string().contains(SENTINEL_KEY));
    }

    #[test]
    fn stored_rest_never_holds_the_api_key_after_load_or_set() {
        let raw = format!(r#"{{"apiKey":"{SENTINEL_KEY}"}}"#);
        let (dir, path) = temp_config("rest_key", Some(&raw));
        let store = super::SettingsStore::load_from(path.clone());
        assert_eq!(store.get().api_key, SENTINEL_KEY);
        assert!(store.stored.read().rest.api_key.is_empty());
        let updated = store
            .set(serde_json::json!({ "apiKey": SENTINEL_KEY, "model": "m" }))
            .expect("set");
        assert_eq!(updated.api_key, SENTINEL_KEY);
        assert!(store.stored.read().rest.api_key.is_empty());
        assert!(super::SettingsStore::load_from(path).stored.read().rest.api_key.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
