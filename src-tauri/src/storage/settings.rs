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

fn default_local_idle_unload_sec() -> u32 {
    300
}

fn default_true() -> bool {
    true
}

pub fn sanitize_polish_custom_rules(raw: &str) -> String {
    let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
    normalized
        .chars()
        .filter(|&c| !c.is_control() || c == '\n' || c == '\t')
        .collect()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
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
    #[serde(default = "default_true")]
    pub thai_mai_yamok_enabled: bool,
    #[serde(default = "default_true")]
    pub allow_question_mark: bool,
    pub ai_polish_enabled: bool,
    #[serde(default)]
    pub polish_custom_rules: String,
    pub chat_model: String,
    #[serde(default)]
    pub raw_dictate_hotkey: String,
    pub translate_hotkey: String,
    pub translate_target_lang: String,
    pub save_history: bool,
    #[serde(default)]
    pub stt_engine: SttEngine,
    #[serde(default = "default_local_model_id")]
    pub local_model_id: String,
    #[serde(default)]
    pub local_compute_device: ComputeDevice,
    #[serde(default = "default_local_idle_unload_sec")]
    pub local_idle_unload_sec: u32,
    #[serde(default = "default_true")]
    pub cloud_api_enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RendererSettings {
    pub api_key: String,
    pub has_api_key: bool,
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
    #[serde(default = "default_true")]
    pub thai_mai_yamok_enabled: bool,
    #[serde(default = "default_true")]
    pub allow_question_mark: bool,
    pub ai_polish_enabled: bool,
    #[serde(default)]
    pub polish_custom_rules: String,
    pub chat_model: String,
    #[serde(default)]
    pub raw_dictate_hotkey: String,
    pub translate_hotkey: String,
    pub translate_target_lang: String,
    pub save_history: bool,
    #[serde(default)]
    pub stt_engine: SttEngine,
    #[serde(default = "default_local_model_id")]
    pub local_model_id: String,
    #[serde(default)]
    pub local_compute_device: ComputeDevice,
    #[serde(default = "default_local_idle_unload_sec")]
    pub local_idle_unload_sec: u32,
    #[serde(default = "default_true")]
    pub cloud_api_enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredSettings {
    #[serde(default)]
    api_key_encrypted: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    api_key: Option<String>,
    #[serde(flatten)]
    rest: AppSettingsSansKey,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct AppSettingsSansKey {
    api_base_url: String,
    model: String,
    hotkey: String,
    language: String,
    mic_device_id: String,
    launch_at_startup: bool,
    play_sound: bool,
    max_duration_sec: u32,
    onboarding_completed: bool,
    strip_fillers_enabled: bool,
    #[serde(default = "default_true")]
    thai_mai_yamok_enabled: bool,
    #[serde(default = "default_true")]
    allow_question_mark: bool,
    ai_polish_enabled: bool,
    #[serde(default)]
    polish_custom_rules: String,
    chat_model: String,
    #[serde(default)]
    raw_dictate_hotkey: String,
    translate_hotkey: String,
    translate_target_lang: String,
    save_history: bool,
    #[serde(default)]
    stt_engine: SttEngine,
    #[serde(default = "default_local_model_id")]
    local_model_id: String,
    #[serde(default)]
    local_compute_device: ComputeDevice,
    #[serde(default = "default_local_idle_unload_sec")]
    local_idle_unload_sec: u32,
    #[serde(default = "default_true")]
    cloud_api_enabled: bool,
}

impl Default for AppSettingsSansKey {
    fn default() -> Self {
        default_stored().rest
    }
}

fn default_stored() -> StoredSettings {
    StoredSettings {
        api_key_encrypted: String::new(),
        api_key: None,
        rest: AppSettingsSansKey {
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
            local_idle_unload_sec: default_local_idle_unload_sec(),
            cloud_api_enabled: true,
        },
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
        let mut duration = stored.rest.max_duration_sec;
        if duration == 0 {
            duration = 120;
        }
        duration = duration.min(MAX_RECORDING_SEC);
        let api_key = decrypt_api_key(&stored.api_key_encrypted);
        AppSettings {
            api_key,
            api_base_url: stored.rest.api_base_url.clone(),
            model: stored.rest.model.clone(),
            hotkey: stored.rest.hotkey.clone(),
            language: stored.rest.language.clone(),
            mic_device_id: stored.rest.mic_device_id.clone(),
            launch_at_startup: stored.rest.launch_at_startup,
            play_sound: stored.rest.play_sound,
            max_duration_sec: duration,
            onboarding_completed: stored.rest.onboarding_completed,
            strip_fillers_enabled: stored.rest.strip_fillers_enabled,
            thai_mai_yamok_enabled: stored.rest.thai_mai_yamok_enabled,
            allow_question_mark: stored.rest.allow_question_mark,
            ai_polish_enabled: stored.rest.ai_polish_enabled,
            polish_custom_rules: stored.rest.polish_custom_rules.clone(),
            chat_model: stored.rest.chat_model.clone(),
            raw_dictate_hotkey: stored.rest.raw_dictate_hotkey.clone(),
            translate_hotkey: stored.rest.translate_hotkey.clone(),
            translate_target_lang: stored.rest.translate_target_lang.clone(),
            save_history: stored.rest.save_history,
            stt_engine: stored.rest.stt_engine,
            local_model_id: if find_model(&stored.rest.local_model_id).is_some() { stored.rest.local_model_id.clone() } else { default_local_model_id() },
            local_compute_device: stored.rest.local_compute_device,
            local_idle_unload_sec: stored.rest.local_idle_unload_sec,
            cloud_api_enabled: stored.rest.cloud_api_enabled,
        }
    }

    pub fn get(&self) -> AppSettings {
        let stored = self.stored.read();
        Self::to_app_settings(&stored)
    }

    pub fn get_renderer(&self) -> RendererSettings {
        let s = self.get();
        RendererSettings {
            api_key: String::new(),
            has_api_key: !s.api_key.is_empty(),
            api_base_url: s.api_base_url,
            model: s.model,
            hotkey: s.hotkey,
            language: s.language,
            mic_device_id: s.mic_device_id,
            launch_at_startup: s.launch_at_startup,
            play_sound: s.play_sound,
            max_duration_sec: s.max_duration_sec,
            onboarding_completed: s.onboarding_completed,
            strip_fillers_enabled: s.strip_fillers_enabled,
            thai_mai_yamok_enabled: s.thai_mai_yamok_enabled,
            allow_question_mark: s.allow_question_mark,
            ai_polish_enabled: s.ai_polish_enabled,
            polish_custom_rules: s.polish_custom_rules,
            chat_model: s.chat_model,
            raw_dictate_hotkey: s.raw_dictate_hotkey,
            translate_hotkey: s.translate_hotkey,
            translate_target_lang: s.translate_target_lang,
            save_history: s.save_history,
            stt_engine: s.stt_engine,
            local_model_id: s.local_model_id,
            local_compute_device: s.local_compute_device,
            local_idle_unload_sec: s.local_idle_unload_sec,
            cloud_api_enabled: s.cloud_api_enabled,
        }
    }

    pub fn set(&self, partial: serde_json::Value) -> Result<AppSettings, String> {
        let obj = partial
            .as_object()
            .ok_or_else(|| "invalid settings payload".to_string())?;
        let mut stored = self.stored.read().clone();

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

        self.persist(&stored)?;
        let result = Self::to_app_settings(&stored);
        *self.stored.write() = stored;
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
            r#"{{"apiKey":"","hasApiKey":false,"apiBaseUrl":"https://openrouter.ai/api/v1","model":"microsoft/mai-transcribe-2.5","hotkey":"Control+Space","language":"","micDeviceId":"","launchAtStartup":false,"playSound":true,"maxDurationSec":120,"onboardingCompleted":false,"stripFillersEnabled":true,"thaiMaiYamokEnabled":true,"allowQuestionMark":true,"aiPolishEnabled":false,"polishCustomRules":"","chatModel":"google/gemini-2.5-flash-lite","rawDictateHotkey":"","translateHotkey":"Control+Alt+T","translateTargetLang":"en","saveHistory":true,"sttEngine":"cloud","localModelId":"{}","localComputeDevice":"auto","localIdleUnloadSec":300,"cloudApiEnabled":true}}"#,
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
            }))
            .expect("set every field");
        assert_eq!(store.get().api_key, SENTINEL_KEY);

        let tail = format!(
            r#""apiBaseUrl":"https://example.com/v1","model":"m","hotkey":"h","language":"th","micDeviceId":"mic","launchAtStartup":true,"playSound":false,"maxDurationSec":60,"onboardingCompleted":true,"stripFillersEnabled":false,"thaiMaiYamokEnabled":false,"allowQuestionMark":false,"aiPolishEnabled":true,"polishCustomRules":"rules","chatModel":"chat","rawDictateHotkey":"raw","translateHotkey":"tr","translateTargetLang":"ja","saveHistory":false,"sttEngine":"local","localModelId":"{model_id}","localComputeDevice":"cpu","localIdleUnloadSec":7,"cloudApiEnabled":false}}"#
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
}
