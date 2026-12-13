use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::pipeline::llm::chat_complete;
use crate::pipeline::openrouter_usage::{is_openrouter_provider, OPENROUTER_API_BASE};
use crate::pipeline::provider::{provider_json, provider_json_with_limit};
use crate::pipeline::transcribe::{is_openrouter_multimodal_audio_model, probe_transcription};
use crate::runtime::{validate_api_base_url, CHAT_TIMEOUT_MS};
use crate::storage::settings::{is_eleven_labs, AppSettings};
use crate::storage::{ensure_store_dir, store_directory};

const CATALOG_CACHE_FILENAME: &str = "openrouter-catalog.json";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OpenRouterModelItem {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OpenRouterCatalog {
    pub stt_models: Vec<OpenRouterModelItem>,
    pub multimodal_audio_models: Vec<OpenRouterModelItem>,
    pub chat_models: Vec<OpenRouterModelItem>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub stt_prompt_support: BTreeMap<String, bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fetched_at: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cached: Option<bool>,
}

struct CatalogCacheState {
    loaded: bool,
    catalog: Option<OpenRouterCatalog>,
}

static CATALOG_CACHE: OnceLock<Mutex<CatalogCacheState>> = OnceLock::new();

fn cache_mutex() -> &'static Mutex<CatalogCacheState> {
    CATALOG_CACHE.get_or_init(|| {
        Mutex::new(CatalogCacheState {
            loaded: false,
            catalog: None,
        })
    })
}

fn catalog_cache_path() -> PathBuf {
    store_directory().join(CATALOG_CACHE_FILENAME)
}

pub(crate) fn load_catalog_from_path(path: &Path) -> Option<OpenRouterCatalog> {
    let raw = std::fs::read_to_string(path).ok()?;
    let mut catalog: OpenRouterCatalog = serde_json::from_str(&raw).ok()?;
    catalog.cached = None;
    Some(catalog)
}

pub(crate) fn save_catalog_to_path(path: &Path, catalog: &OpenRouterCatalog) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut to_persist = catalog.clone();
    to_persist.cached = None;
    let json = serde_json::to_string(&to_persist)
        .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, json)?;
    std::fs::rename(&tmp, path)
}

pub(crate) fn get_cached_openrouter_catalog() -> Option<OpenRouterCatalog> {
    let mut guard = cache_mutex().lock().ok()?;
    if !guard.loaded {
        guard.loaded = true;
        guard.catalog = load_catalog_from_path(&catalog_cache_path());
    }
    guard.catalog.clone()
}

pub(crate) fn set_cached_openrouter_catalog(catalog: &OpenRouterCatalog) {
    let mut to_store = catalog.clone();
    to_store.cached = None;
    if let Ok(mut guard) = cache_mutex().lock() {
        guard.loaded = true;
        guard.catalog = Some(to_store.clone());
    }
    if let Ok(dir) = ensure_store_dir() {
        let _ = save_catalog_to_path(&dir.join(CATALOG_CACHE_FILENAME), &to_store);
    }
}

fn unix_ms_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudTestResult {
    pub ok: bool,
    pub summary: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stt_ok: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stt_detail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chat_ok: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chat_detail: Option<String>,
}

fn has_modality(arch: Option<&Value>, key: &str, target: &str) -> bool {
    arch.and_then(|a| a.get(key))
        .and_then(Value::as_array)
        .is_some_and(|arr| arr.iter().any(|v| v.as_str() == Some(target)))
}

fn parse_model_item(entry: &Value) -> Option<OpenRouterModelItem> {
    let id = entry.get("id")?.as_str()?.trim();
    if id.is_empty() {
        return None;
    }
    let name = entry
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(id);
    Some(OpenRouterModelItem {
        id: id.to_string(),
        name: name.to_string(),
    })
}

fn is_router_alias(id: &str) -> bool {
    let lower = id.to_ascii_lowercase();
    lower.starts_with('~') || lower == "openrouter/auto" || lower.starts_with("openrouter/auto-")
}

pub(crate) fn parse_openrouter_catalog(
    stt_json: &Value,
    all_json: &Value,
) -> OpenRouterCatalog {
    let mut stt_models = Vec::new();
    let mut stt_ids = HashSet::new();
    let mut stt_prompt_support = BTreeMap::new();

    if let Some(arr) = stt_json.get("data").and_then(Value::as_array) {
        for entry in arr {
            let Some(item) = parse_model_item(entry) else {
                continue;
            };
            let lower_id = item.id.to_ascii_lowercase();
            if !stt_ids.insert(lower_id.clone()) {
                continue;
            }
            if let Some(params) = entry.get("supported_parameters").and_then(Value::as_array) {
                if !params.is_empty() {
                    let supports_prompt = params.iter().any(|v| v.as_str() == Some("prompt"));
                    stt_prompt_support.insert(lower_id, supports_prompt);
                }
            }
            stt_models.push(item);
        }
    }

    let mut multimodal_audio_models = Vec::new();
    let mut chat_models = Vec::new();
    if let Some(arr) = all_json.get("data").and_then(Value::as_array) {
        for entry in arr {
            let Some(item) = parse_model_item(entry) else {
                continue;
            };
            if item.id.ends_with(":batch") || is_router_alias(&item.id) {
                continue;
            }
            let arch = entry.get("architecture");
            if !has_modality(arch, "output_modalities", "text") {
                continue;
            }
            if has_modality(arch, "input_modalities", "audio")
                && !stt_ids.contains(&item.id.to_ascii_lowercase())
            {
                multimodal_audio_models.push(item.clone());
            }
            chat_models.push(item);
        }
    }

    OpenRouterCatalog {
        stt_models,
        multimodal_audio_models,
        chat_models,
        stt_prompt_support,
        fetched_at: None,
        cached: None,
    }
}

pub(crate) fn merge_catalog_refresh(
    stt_json: Option<&Value>,
    all_json: Option<&Value>,
    prior_cache: Option<&OpenRouterCatalog>,
) -> OpenRouterCatalog {
    let parsed_stt = stt_json.map(|v| parse_openrouter_catalog(v, &Value::Null));
    let (stt_models, stt_prompt_support) = match parsed_stt {
        Some(fresh) => (fresh.stt_models, fresh.stt_prompt_support),
        None => match prior_cache {
            Some(cached) => (cached.stt_models.clone(), cached.stt_prompt_support.clone()),
            None => (Vec::new(), BTreeMap::new()),
        },
    };

    let stt_ids: HashSet<String> = stt_models
        .iter()
        .map(|m| m.id.to_ascii_lowercase())
        .collect();

    let (multimodal_audio_models, chat_models) = match all_json {
        Some(fresh_all) => {
            let parsed_all = parse_openrouter_catalog(&Value::Null, fresh_all);
            let multimodal = parsed_all
                .multimodal_audio_models
                .into_iter()
                .filter(|m| !stt_ids.contains(&m.id.to_ascii_lowercase()))
                .collect();
            (multimodal, parsed_all.chat_models)
        }
        None => match prior_cache {
            Some(cached) => {
                let multimodal = cached
                    .multimodal_audio_models
                    .iter()
                    .filter(|m| !stt_ids.contains(&m.id.to_ascii_lowercase()))
                    .cloned()
                    .collect();
                (multimodal, cached.chat_models.clone())
            }
            None => (Vec::new(), Vec::new()),
        },
    };

    OpenRouterCatalog {
        stt_models,
        multimodal_audio_models,
        chat_models,
        stt_prompt_support,
        fetched_at: None,
        cached: None,
    }
}

pub(crate) fn resolve_offline_fallback(
    cached: Option<OpenRouterCatalog>,
    err: String,
) -> Result<OpenRouterCatalog, String> {
    if let Some(mut catalog) = cached {
        catalog.cached = Some(true);
        Ok(catalog)
    } else {
        Err(err)
    }
}

pub async fn fetch_openrouter_catalog(http: &Client) -> Result<OpenRouterCatalog, String> {
    let abort = AtomicBool::new(false);
    let stt_req = http
        .get(format!("{OPENROUTER_API_BASE}/models?output_modalities=transcription"))
        .header("Accept", "application/json");
    let all_req = http
        .get(format!("{OPENROUTER_API_BASE}/models"))
        .header("Accept", "application/json");

    const MAX_MODELS_CATALOG_BYTES: usize = 4 * 1024 * 1024;
    let (stt_res, all_res) = tokio::join!(
        provider_json_with_limit(
            stt_req,
            "OpenRouter Models API",
            CHAT_TIMEOUT_MS,
            &abort,
            MAX_MODELS_CATALOG_BYTES,
        ),
        provider_json_with_limit(
            all_req,
            "OpenRouter Models API",
            CHAT_TIMEOUT_MS,
            &abort,
            MAX_MODELS_CATALOG_BYTES,
        ),
    );

    let mut catalog = match (stt_res, all_res) {
        (Ok(stt_json), Ok(all_json)) => parse_openrouter_catalog(&stt_json, &all_json),
        (Ok(stt_json), Err(_)) => {
            let prior = get_cached_openrouter_catalog();
            merge_catalog_refresh(Some(&stt_json), None, prior.as_ref())
        }
        (Err(_), Ok(all_json)) => {
            let prior = get_cached_openrouter_catalog();
            merge_catalog_refresh(None, Some(&all_json), prior.as_ref())
        }
        (Err(err), Err(_)) => {
            return resolve_offline_fallback(get_cached_openrouter_catalog(), err.to_string());
        }
    };

    catalog.fetched_at = Some(unix_ms_now());
    set_cached_openrouter_catalog(&catalog);
    Ok(catalog)
}

/// Generates a valid 0.5-second 16kHz mono 16-bit PCM WAV buffer for live STT probing.
pub(crate) fn build_silent_wav_16k_mono() -> Vec<u8> {
    let sample_rate: u32 = 16_000;
    let num_samples: u32 = sample_rate / 2; // 0.5s
    let data_bytes: u32 = num_samples * 2;
    let mut wav = Vec::with_capacity(44 + data_bytes as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes()); // PCM chunk size
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM format
    wav.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    wav.extend_from_slice(&(sample_rate * 2).to_le_bytes()); // byte rate
    wav.extend_from_slice(&2u16.to_le_bytes()); // block align
    wav.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());
    wav.resize(44 + data_bytes as usize, 0);
    wav
}

pub async fn test_cloud_connection(
    http: &Client,
    settings: &AppSettings,
    test_stt: bool,
    test_chat: bool,
) -> CloudTestResult {
    if let Some(err) = validate_api_base_url(settings.api_base_url.trim()) {
        return CloudTestResult {
            ok: false,
            summary: err.to_string(),
            stt_ok: None,
            stt_detail: None,
            chat_ok: None,
            chat_detail: None,
        };
    }

    let api_key: String = settings
        .api_key
        .chars()
        .filter(|c| !c.is_whitespace() && !c.is_control())
        .collect();
    if api_key.is_empty() {
        return CloudTestResult {
            ok: false,
            summary: "ยังไม่ได้ใส่ API Key — กรุณากรอก API Key ก่อนทดสอบ".into(),
            stt_ok: None,
            stt_detail: None,
            chat_ok: None,
            chat_detail: None,
        };
    }

    let mut clean_settings = settings.clone();
    clean_settings.api_key = api_key;
    let abort = AtomicBool::new(false);

    // For OpenRouter, verify key validity first so bad keys report cleanly.
    if is_openrouter_provider(&clean_settings.api_base_url) {
        let key_req = http
            .get(format!("{OPENROUTER_API_BASE}/key"))
            .bearer_auth(&clean_settings.api_key)
            .header("Accept", "application/json");
        if let Err(err) = provider_json(key_req, "OpenRouter Key API", CHAT_TIMEOUT_MS, &abort).await {
            return CloudTestResult {
                ok: false,
                summary: format!("ตรวจสอบ API Key ไม่ผ่าน: {err}"),
                stt_ok: None,
                stt_detail: None,
                chat_ok: None,
                chat_detail: None,
            };
        }
    }

    let mut stt_ok = None;
    let mut stt_detail = None;
    if test_stt {
        if clean_settings.model.trim().is_empty() {
            stt_ok = Some(false);
            stt_detail = Some("ยังไม่ได้เลือกหรือระบุ STT Model".into());
        } else {
            let wav = build_silent_wav_16k_mono();
            match probe_transcription(http, &wav, "audio/wav", &clean_settings, &abort).await {
                Ok(_) => {
                    let route = if is_openrouter_provider(&clean_settings.api_base_url)
                        && is_openrouter_multimodal_audio_model(&clean_settings.model)
                    {
                        "Multimodal Chat (/chat/completions)"
                    } else if is_openrouter_provider(&clean_settings.api_base_url) {
                        "Dedicated STT (/audio/transcriptions)"
                    } else {
                        "STT API"
                    };
                    stt_ok = Some(true);
                    stt_detail = Some(format!(
                        "โมเดล {} พร้อมใช้งาน ({route})",
                        clean_settings.model.trim()
                    ));
                }
                Err(err) => {
                    stt_ok = Some(false);
                    stt_detail = Some(err.to_string());
                }
            }
        }
    }

    let mut chat_ok = None;
    let mut chat_detail = None;
    if test_chat && !is_eleven_labs(&clean_settings) {
        if clean_settings.chat_model.trim().is_empty() {
            chat_ok = Some(false);
            chat_detail = Some("ยังไม่ได้เลือกหรือระบุ Chat Model".into());
        } else {
            match chat_complete(
                http,
                &clean_settings,
                "Reply with OK only.",
                "ping",
                &abort,
            )
            .await
            {
                Ok(_) => {
                    chat_ok = Some(true);
                    chat_detail = Some(format!(
                        "Chat model {} พร้อมใช้งาน",
                        clean_settings.chat_model.trim()
                    ));
                }
                Err(err) => {
                    chat_ok = Some(false);
                    chat_detail = Some(err.to_string());
                }
            }
        }
    }

    let all_ok = stt_ok.unwrap_or(true) && chat_ok.unwrap_or(true);
    let summary = if all_ok {
        match (&stt_detail, &chat_detail) {
            (Some(s), Some(c)) => format!("เชื่อมต่อสำเร็จ · {s} · {c}"),
            (Some(s), None) => format!("เชื่อมต่อสำเร็จ · {s}"),
            (None, Some(c)) => format!("เชื่อมต่อสำเร็จ · {c}"),
            (None, None) => "ตรวจสอบ API Key สำเร็จ".into(),
        }
    } else {
        let mut errs = Vec::new();
        if stt_ok == Some(false) {
            if let Some(d) = &stt_detail {
                errs.push(format!("STT: {d}"));
            }
        }
        if chat_ok == Some(false) {
            if let Some(d) = &chat_detail {
                errs.push(format!("Chat: {d}"));
            }
        }
        errs.join(" · ")
    };

    CloudTestResult {
        ok: all_ok,
        summary,
        stt_ok,
        stt_detail,
        chat_ok,
        chat_detail,
    }
}

#[cfg(test)]
mod tests {
    use super::{
        build_silent_wav_16k_mono, load_catalog_from_path, merge_catalog_refresh,
        parse_openrouter_catalog, resolve_offline_fallback, save_catalog_to_path,
    };
    use serde_json::json;

    #[test]
    fn builds_valid_16k_mono_wav_header() {
        let wav = build_silent_wav_16k_mono();
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(&wav[36..40], b"data");
        assert_eq!(wav.len(), 44 + 16_000); // 0.5s * 16kHz * 2 bytes
    }

    #[test]
    fn parses_stt_multimodal_and_chat_groups_from_openrouter_json() {
        let stt = json!({
            "data": [
                {
                    "id": "microsoft/mai-transcribe-2.5",
                    "name": "Microsoft AI: MAI-Transcribe 2.5",
                    "supported_parameters": ["language", "temperature"]
                },
                {
                    "id": "cohere/transcribe-2",
                    "name": "Cohere: Transcribe 2",
                    "supported_parameters": ["language", "prompt"]
                }
            ]
        });
        let all = json!({
            "data": [
                {
                    "id": "google/gemini-2.5-flash-lite",
                    "name": "Google: Gemini 2.5 Flash Lite",
                    "architecture": { "input_modalities": ["text", "audio"], "output_modalities": ["text"] }
                },
                {
                    "id": "xiaomi/mimo-v2.6-flash",
                    "name": "Xiaomi: MiMo v2.6 Flash",
                    "architecture": { "input_modalities": ["text", "audio"], "output_modalities": ["text"] }
                },
                {
                    "id": "thinkingmachines/inkling",
                    "name": "Thinking Machines: Inkling",
                    "architecture": { "input_modalities": ["text", "audio"], "output_modalities": ["text"] }
                },
                {
                    "id": "google/gemini-4-neon:batch",
                    "name": "Google: Gemini 4 Neon (batch)",
                    "architecture": { "input_modalities": ["text", "audio"], "output_modalities": ["text"] }
                },
                {
                    "id": "openrouter/auto",
                    "name": "OpenRouter Auto",
                    "architecture": { "input_modalities": ["text", "audio"], "output_modalities": ["text"] }
                },
                {
                    "id": "deepseek/deepseek-v3.2",
                    "name": "DeepSeek: V3.2",
                    "architecture": { "input_modalities": ["text"], "output_modalities": ["text"] }
                }
            ]
        });
        let catalog = parse_openrouter_catalog(&stt, &all);
        assert_eq!(catalog.stt_models.len(), 2);
        assert_eq!(catalog.stt_prompt_support.get("microsoft/mai-transcribe-2.5"), Some(&false));
        assert_eq!(catalog.stt_prompt_support.get("cohere/transcribe-2"), Some(&true));
        let multimodal_ids: Vec<&str> = catalog
            .multimodal_audio_models
            .iter()
            .map(|m| m.id.as_str())
            .collect();
        assert_eq!(
            multimodal_ids,
            vec![
                "google/gemini-2.5-flash-lite",
                "xiaomi/mimo-v2.6-flash",
                "thinkingmachines/inkling",
            ]
        );
        assert_eq!(catalog.chat_models.len(), 4);
    }

    #[test]
    fn persists_catalog_to_disk_and_resolves_offline_fallback() {
        let mut catalog = parse_openrouter_catalog(
            &json!({ "data": [{ "id": "microsoft/mai-transcribe-2.5", "name": "MAI 2.5" }] }),
            &json!({
                "data": [{
                    "id": "thinkingmachines/inkling",
                    "name": "Inkling",
                    "architecture": { "input_modalities": ["text", "audio"], "output_modalities": ["text"] }
                }]
            }),
        );
        catalog.fetched_at = Some(1_700_000_000_000);

        let temp_path = std::env::temp_dir()
            .join(format!("openpood-catalog-test-{}.json", std::process::id()));
        save_catalog_to_path(&temp_path, &catalog).expect("save catalog");
        let loaded = load_catalog_from_path(&temp_path).expect("load catalog");
        let _ = std::fs::remove_file(&temp_path);

        assert_eq!(loaded.stt_models.len(), 1);
        assert_eq!(loaded.multimodal_audio_models[0].id, "thinkingmachines/inkling");
        assert_eq!(loaded.fetched_at, Some(1_700_000_000_000));
        assert_eq!(loaded.cached, None);

        let offline = resolve_offline_fallback(Some(loaded), "offline".into()).expect("fallback");
        assert_eq!(offline.cached, Some(true));
        assert_eq!(offline.multimodal_audio_models[0].id, "thinkingmachines/inkling");

        let no_cache = resolve_offline_fallback(None, "offline".into());
        assert!(no_cache.is_err());
    }

    #[test]
    fn preserves_cached_general_models_when_all_endpoint_fails_on_partial_refresh() {
        let prior = parse_openrouter_catalog(
            &json!({
                "data": [{ "id": "microsoft/mai-transcribe-2.5", "name": "MAI 2.5" }]
            }),
            &json!({
                "data": [
                    {
                        "id": "xiaomi/mimo-v2.6-flash",
                        "name": "MiMo v2.6 Flash",
                        "architecture": { "input_modalities": ["text", "audio"], "output_modalities": ["text"] }
                    },
                    {
                        "id": "cohere/transcribe-2",
                        "name": "Cohere Transcribe 2",
                        "architecture": { "input_modalities": ["text", "audio"], "output_modalities": ["text"] }
                    },
                    {
                        "id": "deepseek/deepseek-v3.2",
                        "name": "DeepSeek V3.2",
                        "architecture": { "input_modalities": ["text"], "output_modalities": ["text"] }
                    }
                ]
            }),
        );

        let fresh_stt = json!({
            "data": [
                {
                    "id": "cohere/transcribe-2",
                    "name": "Cohere Transcribe 2",
                    "supported_parameters": ["language", "prompt"]
                }
            ]
        });

        let merged = merge_catalog_refresh(Some(&fresh_stt), None, Some(&prior));
        assert_eq!(merged.stt_models.len(), 1);
        assert_eq!(merged.stt_models[0].id, "cohere/transcribe-2");
        assert_eq!(merged.stt_prompt_support.get("cohere/transcribe-2"), Some(&true));
        // Cached multimodal models preserved, and newly-dedicated STT model deduplicated out.
        let multimodal_ids: Vec<&str> = merged
            .multimodal_audio_models
            .iter()
            .map(|m| m.id.as_str())
            .collect();
        assert_eq!(multimodal_ids, vec!["xiaomi/mimo-v2.6-flash"]);
        assert_eq!(merged.chat_models.len(), 3);
    }

    #[test]
    fn preserves_cached_stt_models_when_transcription_endpoint_fails_on_partial_refresh() {
        let prior = parse_openrouter_catalog(
            &json!({
                "data": [
                    {
                        "id": "microsoft/mai-transcribe-2.5",
                        "name": "MAI 2.5",
                        "supported_parameters": ["language"]
                    }
                ]
            }),
            &json!({
                "data": [
                    {
                        "id": "google/gemini-2.5-flash-lite",
                        "name": "Gemini 2.5 Flash Lite",
                        "architecture": { "input_modalities": ["text", "audio"], "output_modalities": ["text"] }
                    }
                ]
            }),
        );

        let fresh_all = json!({
            "data": [
                {
                    "id": "microsoft/mai-transcribe-2.5",
                    "name": "MAI 2.5",
                    "architecture": { "input_modalities": ["audio"], "output_modalities": ["text"] }
                },
                {
                    "id": "thinkingmachines/inkling",
                    "name": "Inkling",
                    "architecture": { "input_modalities": ["text", "audio"], "output_modalities": ["text"] }
                },
                {
                    "id": "openai/gpt-5-nano",
                    "name": "GPT-5 Nano",
                    "architecture": { "input_modalities": ["text"], "output_modalities": ["text"] }
                }
            ]
        });

        let merged = merge_catalog_refresh(None, Some(&fresh_all), Some(&prior));
        assert_eq!(merged.stt_models.len(), 1);
        assert_eq!(merged.stt_models[0].id, "microsoft/mai-transcribe-2.5");
        assert_eq!(
            merged.stt_prompt_support.get("microsoft/mai-transcribe-2.5"),
            Some(&false)
        );
        let multimodal_ids: Vec<&str> = merged
            .multimodal_audio_models
            .iter()
            .map(|m| m.id.as_str())
            .collect();
        assert_eq!(multimodal_ids, vec!["thinkingmachines/inkling"]);
        assert_eq!(merged.chat_models.len(), 3);
    }
}
