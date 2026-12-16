use std::sync::atomic::AtomicBool;
use std::sync::OnceLock;

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use regex::Regex;
use reqwest::multipart::{Form, Part};
use reqwest::Client;

use crate::pipeline::openrouter_models::{get_cached_openrouter_catalog, OpenRouterCatalog};
use crate::pipeline::openrouter_usage::is_openrouter_provider;
use crate::runtime::{self, TH_EN_PROMPT_BIAS};
use crate::storage::settings::{is_eleven_labs, is_gemini, AppSettings};

use super::provider::{provider_json, response_text, ProviderRequestError};

#[derive(Debug)]
pub struct TranscriptionError {
    message: String,
}

impl std::fmt::Display for TranscriptionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl TranscriptionError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

/// Some STT models emit special tokens such as `<|speaker:0|>` (Fish Audio
/// Transcribe 2 Pro) or Whisper-style `<|en|>` / `<|0.00|>`. They are never
/// part of what the user said, so drop them (plus the space after each)
/// before anything else sees the text. Same rule as Electron
/// `stripSpecialTokens` (OpenPood PR #16 / Issue #17).
pub fn strip_special_tokens(text: &str) -> String {
    static TOKEN: OnceLock<Regex> = OnceLock::new();
    if !text.contains("<|") {
        return text.to_string();
    }
    let token = TOKEN.get_or_init(|| Regex::new(r"<\|[^|<>\r\n]{0,64}\|>[ \t]*").unwrap());
    token.replace_all(text, "").trim().to_string()
}

fn looks_wrong_language(text: &str) -> bool {
    const VIETNAMESE: &str = "àáạảãâầấậẩẫăằắặẳẵèéẹẻẽêềếệểễìíịỉĩòóọỏõôồốộổỗơờớợởỡùúụủũưừứựửữỳýỵỷỹđĐ";
    // Cyrillic, Arabic, Devanagari, Lao, kana, CJK, Hangul.
    let unexpected = |ch: char| {
        matches!(ch, '\u{0400}'..='\u{04FF}' | '\u{0600}'..='\u{06FF}' | '\u{0900}'..='\u{097F}'
            | '\u{0E80}'..='\u{0EFF}' | '\u{3040}'..='\u{30FF}' | '\u{4E00}'..='\u{9FFF}'
            | '\u{AC00}'..='\u{D7AF}')
    };

    let letters: String = text
        .chars()
        .filter(|ch| !ch.is_whitespace() && !ch.is_numeric() && !ch.is_ascii_punctuation())
        .collect();
    if letters.chars().count() < 4 {
        return false;
    }
    let mut unexpected_count = 0;
    let mut viet_count = 0;
    for ch in letters.chars() {
        if unexpected(ch) {
            unexpected_count += 1;
        }
        if VIETNAMESE.contains(ch) {
            viet_count += 1;
        }
    }
    let len = letters.chars().count() as f64;
    if viet_count >= 2 || viet_count as f64 / len >= 0.08 {
        return true;
    }
    unexpected_count >= 3 || unexpected_count as f64 / len >= 0.2
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SttMultipartPlan {
    pub clean_mime: String,
    pub ext: &'static str,
    pub language: Option<String>,
    pub prompt: Option<String>,
}

/// True when an OpenRouter model expects `/chat/completions` with `input_audio`
/// rather than the dedicated `/audio/transcriptions` endpoint.
/// Consults the live/cached OpenRouter catalog first so newly added multimodal
/// models route automatically without hardcoded prefix updates.
pub(crate) fn is_openrouter_multimodal_audio_model(model: &str) -> bool {
    let cached = get_cached_openrouter_catalog();
    is_openrouter_multimodal_audio_model_with_catalog(model, cached.as_ref())
}

pub(crate) fn is_openrouter_multimodal_audio_model_with_catalog(
    model: &str,
    catalog: Option<&OpenRouterCatalog>,
) -> bool {
    let id = model.trim().to_ascii_lowercase();
    if id.is_empty() {
        return false;
    }
    if let Some(cat) = catalog {
        if cat
            .stt_models
            .iter()
            .any(|item| item.id.trim().eq_ignore_ascii_case(&id))
        {
            return false;
        }
        if cat
            .multimodal_audio_models
            .iter()
            .any(|item| item.id.trim().eq_ignore_ascii_case(&id))
        {
            return true;
        }
    }
    if id.contains("transcribe")
        || id.contains("whisper")
        || id.contains("scribe")
        || id.contains("asr")
        || id.contains("-stt")
        || id.contains("stt-")
        || id.contains("parakeet")
        || id.contains("chirp")
        || id.contains("nova-")
        || id.contains("azure-llm-speech")
        || id.contains("universal-")
    {
        return false;
    }
    id.starts_with("google/gemini-")
        || id.starts_with("openai/gpt-audio")
        || id.starts_with("openai/gpt-6")
        || id.starts_with("mistralai/voxtral-small-24b-2507")
        || id.starts_with("qwen/qwen3.8-omni")
        || id.starts_with("meta/muse-")
        || id.starts_with("xiaomi/mimo-")
        || id.starts_with("nvidia/nemotron-3-nano-omni")
}

/// Whisper-compatible `prompt` biasing is rejected or unsupported by several
/// OpenRouter dedicated STT providers (e.g., Microsoft MAI-Transcribe 2.5 via Azure).
/// Prefers `supported_parameters` from the cached OpenRouter catalog when present,
/// falling back to known provider-family heuristics.
pub(crate) fn supports_whisper_prompt(api_base_url: &str, model: &str) -> bool {
    let cached = get_cached_openrouter_catalog();
    supports_whisper_prompt_with_catalog(api_base_url, model, cached.as_ref())
}

pub(crate) fn supports_whisper_prompt_with_catalog(
    api_base_url: &str,
    model: &str,
    catalog: Option<&OpenRouterCatalog>,
) -> bool {
    if !is_openrouter_provider(api_base_url) {
        return true;
    }
    let id = model.trim().to_ascii_lowercase();
    if let Some(&supported) = catalog.and_then(|cat| cat.stt_prompt_support.get(&id)) {
        return supported;
    }
    id.starts_with("openai/whisper")
        || id.starts_with("openai/gpt-")
        || id.starts_with("google/gemini-")
        || id.starts_with("mistralai/voxtral-")
}

pub(crate) fn build_stt_multipart_plan(
    settings: &AppSettings,
    mime_type: &str,
    requested_language: &str,
    prompt_bias: &str,
) -> SttMultipartPlan {
    let clean_mime = mime_type
        .split(';')
        .next()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("audio/wav")
        .to_string();
    let ext = if clean_mime.contains("webm") {
        "webm"
    } else {
        "wav"
    };
    let use_prompt = supports_whisper_prompt(&settings.api_base_url, &settings.model);
    let trimmed_lang = requested_language.trim();
    let language = if !trimmed_lang.is_empty() {
        Some(trimmed_lang.to_string())
    } else if is_openrouter_provider(&settings.api_base_url) && !use_prompt {
        // Let multilingual models with built-in language ID / code-switching auto-detect.
        None
    } else {
        Some("th".to_string())
    };
    let prompt = if use_prompt {
        Some(build_prompt(prompt_bias))
    } else {
        None
    };

    SttMultipartPlan {
        clean_mime,
        ext,
        language,
        prompt,
    }
}

fn build_prompt(prompt_bias: &str) -> String {
    let extra = prompt_bias.trim();
    if extra.is_empty() {
        TH_EN_PROMPT_BIAS.to_string()
    } else {
        format!("{TH_EN_PROMPT_BIAS} {extra}")
    }
}

fn build_gemini_prompt(prompt_bias: &str, language: &str) -> String {
    let lang_hint = match language {
        "en" => "Transcribe in English only.".to_string(),
        "th" => {
            "Transcribe primarily in Thai. Keep English words the speaker says in Latin script (do not transliterate them into Thai)."
                .to_string()
        }
        _ => "The speaker mixes Thai and English. Write Thai in Thai script and English loanwords in Latin script."
            .to_string(),
    };
    let terms = prompt_bias.trim();
    [
        "Transcribe the speech to plain text.",
        &lang_hint,
        "Output ONLY the transcript — no titles, timestamps, speaker labels, or commentary.",
        &format!("Language sample / spelling bias: {TH_EN_PROMPT_BIAS}"),
        &if terms.is_empty() {
            String::new()
        } else {
            format!("Preferred spellings / terms: {terms}")
        },
    ]
    .into_iter()
    .filter(|line| !line.is_empty())
    .collect::<Vec<_>>()
    .join("\n")
}

pub async fn transcribe_audio(
    client: &Client,
    audio: &[u8],
    mime_type: &str,
    settings: &AppSettings,
    prompt_bias: &str,
    abort: &AtomicBool,
) -> Result<String, TranscriptionError> {
    if settings.api_key.is_empty() {
        return Err(TranscriptionError::new(
            "ยังไม่ได้ตั้งค่า API key ในหน้า Settings",
        ));
    }

    let language = settings.language.trim().to_string();
    let mut text = request_transcription(
        client,
        audio,
        mime_type,
        settings,
        prompt_bias,
        &language,
        abort,
        false,
    )
    .await?;

    if looks_wrong_language(&text) && language != "en" {
        let retry_bias = format!("{prompt_bias} {TH_EN_PROMPT_BIAS}");
        text = request_transcription(
            client,
            audio,
            mime_type,
            settings,
            &retry_bias,
            "th",
            abort,
            false,
        )
        .await?;
    }

    if text.trim().is_empty() {
        return Err(TranscriptionError::new(
            "ไม่พบข้อความจากเสียง — ลองพูดใหม่อีกครั้ง",
        ));
    }
    Ok(text)
}

/// Runs a single live probe against the configured STT model using a short WAV sample.
/// An empty transcript on HTTP 200 is treated as success because the probe audio is silent.
pub async fn probe_transcription(
    client: &Client,
    audio: &[u8],
    mime_type: &str,
    settings: &AppSettings,
    abort: &AtomicBool,
) -> Result<String, TranscriptionError> {
    if settings.api_key.is_empty() {
        return Err(TranscriptionError::new(
            "ยังไม่ได้ตั้งค่า API key ในหน้า Settings",
        ));
    }
    let language = settings.language.trim();
    request_transcription(client, audio, mime_type, settings, "", language, abort, true).await
}

#[allow(clippy::too_many_arguments)]
async fn request_transcription(
    client: &Client,
    audio: &[u8],
    mime_type: &str,
    settings: &AppSettings,
    prompt_bias: &str,
    language: &str,
    abort: &AtomicBool,
    allow_empty: bool,
) -> Result<String, TranscriptionError> {
    request_provider_transcription(
        client,
        audio,
        mime_type,
        settings,
        prompt_bias,
        language,
        abort,
        allow_empty,
    )
    .await
    .map(|text| strip_special_tokens(&text))
}

#[allow(clippy::too_many_arguments)]
async fn request_provider_transcription(
    client: &Client,
    audio: &[u8],
    mime_type: &str,
    settings: &AppSettings,
    prompt_bias: &str,
    language: &str,
    abort: &AtomicBool,
    allow_empty: bool,
) -> Result<String, TranscriptionError> {
    if is_eleven_labs(settings) {
        return eleven_labs_transcribe(client, audio, mime_type, settings, language, abort, allow_empty)
            .await
            .map_err(|e| TranscriptionError::new(e.to_string()));
    }
    if is_gemini(settings) {
        return gemini_transcribe(client, audio, mime_type, settings, prompt_bias, language, abort, allow_empty)
            .await
            .map_err(|e| TranscriptionError::new(e.to_string()));
    }
    if is_openrouter_provider(&settings.api_base_url)
        && is_openrouter_multimodal_audio_model(&settings.model)
    {
        return openrouter_chat_audio_transcribe(
            client,
            audio,
            mime_type,
            settings,
            prompt_bias,
            language,
            abort,
            allow_empty,
        )
        .await
        .map_err(|e| TranscriptionError::new(e.to_string()));
    }
    openai_compatible_transcribe(
        client,
        audio,
        mime_type,
        settings,
        prompt_bias,
        language,
        abort,
        allow_empty,
    )
    .await
    .map_err(|e| TranscriptionError::new(e.to_string()))
}

#[allow(clippy::too_many_arguments)]
async fn openai_compatible_transcribe(
    client: &Client,
    audio: &[u8],
    mime_type: &str,
    settings: &AppSettings,
    prompt_bias: &str,
    language: &str,
    abort: &AtomicBool,
    allow_empty: bool,
) -> Result<String, ProviderRequestError> {
    let plan = build_stt_multipart_plan(settings, mime_type, language, prompt_bias);
    let part = Part::bytes(audio.to_vec())
        .file_name(format!("audio.{}", plan.ext))
        .mime_str(&plan.clean_mime)
        .map_err(|_| ProviderRequestError::new("invalid audio mime"))?;
    let mut form = Form::new()
        .part("file", part)
        .text("model", settings.model.clone());
    if let Some(lang) = plan.language {
        form = form.text("language", lang);
    }
    if let Some(prompt) = plan.prompt {
        form = form.text("prompt", prompt);
    }

    let url = format!(
        "{}/audio/transcriptions",
        settings.api_base_url.trim_end_matches('/')
    );
    let req = client
        .post(&url)
        .header("Authorization", format!("Bearer {}", settings.api_key))
        .multipart(form);

    let data = provider_json(req, "Transcription API", runtime::STT_TIMEOUT_MS, abort).await?;
    if allow_empty && data.get("text").and_then(|v| v.as_str()).is_some() {
        return Ok(data
            .get("text")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .trim()
            .to_string());
    }
    response_text(data.get("text"), "Transcription API")
}

#[allow(clippy::too_many_arguments)]
async fn openrouter_chat_audio_transcribe(
    client: &Client,
    audio: &[u8],
    mime_type: &str,
    settings: &AppSettings,
    prompt_bias: &str,
    language: &str,
    abort: &AtomicBool,
    allow_empty: bool,
) -> Result<String, ProviderRequestError> {
    let clean_mime = mime_type.split(';').next().unwrap_or("audio/wav").trim();
    let format = if clean_mime.contains("webm") {
        "webm"
    } else {
        "wav"
    };
    let prompt = build_gemini_prompt(prompt_bias, language);
    let url = format!(
        "{}/chat/completions",
        settings.api_base_url.trim_end_matches('/')
    );
    let body = serde_json::json!({
        "model": settings.model,
        "messages": [{
            "role": "user",
            "content": [
                { "type": "text", "text": prompt },
                {
                    "type": "input_audio",
                    "input_audio": {
                        "data": STANDARD.encode(audio),
                        "format": format
                    }
                }
            ]
        }],
        "temperature": 0.1
    });
    let req = client
        .post(&url)
        .header("Authorization", format!("Bearer {}", settings.api_key))
        .header("Content-Type", "application/json")
        .json(&body);

    let data = provider_json(req, "OpenRouter Audio API", runtime::STT_TIMEOUT_MS, abort).await?;
    let content = data
        .get("choices")
        .and_then(|c| c.as_array())
        .and_then(|arr| arr.first())
        .and_then(|c| c.get("message"))
        .and_then(|m| m.get("content"));
    if allow_empty && content.and_then(|v| v.as_str()).is_some() {
        return Ok(content
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .trim()
            .to_string());
    }
    response_text(content, "OpenRouter Audio API")
}

#[allow(clippy::too_many_arguments)]
async fn eleven_labs_transcribe(
    client: &Client,
    audio: &[u8],
    mime_type: &str,
    settings: &AppSettings,
    language: &str,
    abort: &AtomicBool,
    allow_empty: bool,
) -> Result<String, ProviderRequestError> {
    let clean_mime = mime_type.split(';').next().unwrap_or("audio/wav").trim();
    let ext = if clean_mime.contains("webm") {
        "webm"
    } else {
        "wav"
    };
    let model = if settings.model.is_empty() {
        runtime::ELEVENLABS_DEFAULT_MODEL.to_string()
    } else {
        settings.model.clone()
    };
    let part = Part::bytes(audio.to_vec())
        .file_name(format!("audio.{ext}"))
        .mime_str(clean_mime)
        .map_err(|_| ProviderRequestError::new("invalid audio mime"))?;
    let lang = if language.is_empty() { "th" } else { language };
    let form = Form::new()
        .part("file", part)
        .text("model_id", model)
        .text("language_code", lang.to_string())
        .text("tag_audio_events", "false")
        .text("diarize", "false")
        .text("timestamps_granularity", "none");

    let url = format!(
        "{}/speech-to-text",
        settings.api_base_url.trim_end_matches('/')
    );
    let req = client.post(&url).header("xi-api-key", &settings.api_key).multipart(form);

    let data = provider_json(req, "ElevenLabs STT", runtime::STT_TIMEOUT_MS, abort).await?;
    if allow_empty && data.get("text").and_then(|v| v.as_str()).is_some() {
        return Ok(data
            .get("text")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .trim()
            .to_string());
    }
    response_text(data.get("text"), "ElevenLabs STT")
}

#[allow(clippy::too_many_arguments)]
async fn gemini_transcribe(
    client: &Client,
    audio: &[u8],
    mime_type: &str,
    settings: &AppSettings,
    prompt_bias: &str,
    language: &str,
    abort: &AtomicBool,
    allow_empty: bool,
) -> Result<String, ProviderRequestError> {
    if audio.len() > 18 * 1024 * 1024 {
        return Err(ProviderRequestError::new(
            "ไฟล์เสียงใหญ่เกินขีดจำกัดของ Gemini inline upload (~18 MB) — ลองอัดสั้นลง",
        ));
    }
    let model = if settings.model.is_empty() {
        "gemini-3.5-flash".to_string()
    } else {
        settings.model.trim_start_matches("google/").to_string()
    };
    let prompt = build_gemini_prompt(prompt_bias, language);
    let mime = mime_type.split(';').next().unwrap_or("audio/webm").trim();
    let url = format!("{}/models/{model}:generateContent", runtime::GEMINI_API_BASE);
    let body = serde_json::json!({
        "contents": [{
            "role": "user",
            "parts": [
                { "text": prompt },
                { "inlineData": { "mimeType": mime, "data": STANDARD.encode(audio) } }
            ]
        }],
        "generationConfig": { "temperature": 0.1 }
    });
    let req = client
        .post(&url)
        .header("Content-Type", "application/json")
        .header("x-goog-api-key", &settings.api_key)
        .json(&body);

    let data = provider_json(req, "Gemini API", runtime::STT_TIMEOUT_MS, abort).await?;
    let parts = data
        .get("candidates")
        .and_then(|c| c.as_array())
        .and_then(|arr| arr.first())
        .and_then(|c| c.get("content"))
        .and_then(|c| c.get("parts"))
        .and_then(|p| p.as_array());
    let mut out = String::new();
    if let Some(parts) = parts {
        for part in parts {
            if let Some(t) = part.get("text").and_then(|v| v.as_str()) {
                out.push_str(t);
            }
        }
    }
    if out.trim().is_empty() && !allow_empty {
        return Err(ProviderRequestError::new(
            "Gemini ไม่พบข้อความหรือปฏิเสธคำขอ — ลองใหม่อีกครั้ง",
        ));
    }
    Ok(out.trim().to_string())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::{
        probe_transcription, transcribe_audio,
        build_stt_multipart_plan, is_openrouter_multimodal_audio_model,
        is_openrouter_multimodal_audio_model_with_catalog, looks_wrong_language,
        strip_special_tokens, supports_whisper_prompt, supports_whisper_prompt_with_catalog,
    };
    use crate::pipeline::openrouter_models::{OpenRouterCatalog, OpenRouterModelItem};
    use crate::storage::settings::{AppSettings, ComputeDevice, SttEngine};
    use crate::runtime::{CANCELLED_MSG, ELEVENLABS_API_BASE, GEMINI_API_BASE};
    use std::collections::BTreeMap;
    use std::sync::atomic::AtomicBool;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    pub(crate) fn test_settings(base_url: &str, model: &str, language: &str) -> AppSettings {
        AppSettings {
            api_key: "sk-test".into(),
            api_base_url: base_url.into(),
            model: model.into(),
            hotkey: "Control+Space".into(),
            language: language.into(),
            mic_device_id: String::new(),
            launch_at_startup: false,
            play_sound: true,
            max_duration_sec: 120,
            onboarding_completed: true,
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
            local_model_id: "large-v3-turbo-q5_0".into(),
            local_compute_device: ComputeDevice::Auto,
            local_idle_unload_sec: 300,
            cloud_api_enabled: true,
        }
    }

    #[test]
    fn mai_transcribe_skips_prompt_auto_language_and_strips_codec_mime() {
        let s = test_settings("https://openrouter.ai/api/v1", "microsoft/mai-transcribe-2.5", "");
        assert!(!is_openrouter_multimodal_audio_model(&s.model));
        assert!(!supports_whisper_prompt(&s.api_base_url, &s.model));

        let auto_plan = build_stt_multipart_plan(&s, "audio/webm;codecs=opus", "", "OpenPood");
        assert_eq!(auto_plan.clean_mime, "audio/webm");
        assert_eq!(auto_plan.ext, "webm");
        assert_eq!(auto_plan.language, None);
        assert_eq!(auto_plan.prompt, None);

        let wav_th_plan = build_stt_multipart_plan(&s, "audio/wav", "th", "OpenPood");
        assert_eq!(wav_th_plan.clean_mime, "audio/wav");
        assert_eq!(wav_th_plan.ext, "wav");
        assert_eq!(wav_th_plan.language.as_deref(), Some("th"));
        assert_eq!(wav_th_plan.prompt, None);
    }

    #[test]
    fn whisper_models_keep_prompt_and_default_th_language() {
        let s = test_settings("https://openrouter.ai/api/v1", "openai/whisper-large-v3-turbo", "");
        assert!(!is_openrouter_multimodal_audio_model(&s.model));
        assert!(supports_whisper_prompt(&s.api_base_url, &s.model));

        let plan = build_stt_multipart_plan(&s, "audio/wav", "", "OpenPood");
        assert_eq!(plan.language.as_deref(), Some("th"));
        assert!(plan.prompt.as_deref().unwrap_or_default().contains("OpenPood"));
    }

    #[test]
    fn detects_openrouter_multimodal_chat_audio_models() {
        assert!(is_openrouter_multimodal_audio_model("google/gemini-2.5-flash-lite"));
        assert!(is_openrouter_multimodal_audio_model("google/gemini-3.5-flash-lite"));
        assert!(is_openrouter_multimodal_audio_model("openai/gpt-audio-mini"));
        assert!(!is_openrouter_multimodal_audio_model("microsoft/mai-transcribe-2.5"));
        assert!(!is_openrouter_multimodal_audio_model("google/gemini-3.5-transcribe"));
        assert!(!is_openrouter_multimodal_audio_model("qwen/qwen-audio-3.1-asr-flash"));
        assert!(!is_openrouter_multimodal_audio_model("cohere/transcribe-2"));
    }

    #[test]
    fn uses_catalog_metadata_for_non_prefixed_multimodal_and_prompt_support() {
        let mut stt_prompt_support = BTreeMap::new();
        stt_prompt_support.insert("custom-vendor/custom-stt".into(), true);
        stt_prompt_support.insert("openai/whisper-large-v3-turbo".into(), false);
        let catalog = OpenRouterCatalog {
            stt_models: vec![OpenRouterModelItem {
                id: "microsoft/mai-transcribe-2.5".into(),
                name: "MAI 2.5".into(),
            }],
            multimodal_audio_models: vec![
                OpenRouterModelItem {
                    id: "thinkingmachines/inkling".into(),
                    name: "Inkling".into(),
                },
                OpenRouterModelItem {
                    id: "xiaomi/mimo-v2.6-flash".into(),
                    name: "MiMo v2.6 Flash".into(),
                },
            ],
            chat_models: vec![],
            stt_prompt_support,
            fetched_at: None,
            cached: None,
        };

        assert!(is_openrouter_multimodal_audio_model_with_catalog(
            "thinkingmachines/inkling",
            Some(&catalog)
        ));
        assert!(is_openrouter_multimodal_audio_model_with_catalog(
            "xiaomi/mimo-v2.6-flash",
            Some(&catalog)
        ));
        assert!(!is_openrouter_multimodal_audio_model_with_catalog(
            "microsoft/mai-transcribe-2.5",
            Some(&catalog)
        ));
        assert!(supports_whisper_prompt_with_catalog(
            "https://openrouter.ai/api/v1",
            "custom-vendor/custom-stt",
            Some(&catalog)
        ));
        assert!(!supports_whisper_prompt_with_catalog(
            "https://openrouter.ai/api/v1",
            "openai/whisper-large-v3-turbo",
            Some(&catalog)
        ));
    }

    #[test]
    fn detects_vietnamese_diacritics() {
        assert!(looks_wrong_language("Chưa chị, hãy nảy"));
    }

    #[test]
    fn strips_special_tokens() {
        let cases = [
            ("<|speaker:0|> Hello, this is OpenPood.", "Hello, this is OpenPood."),
            ("<|speaker:0|>Hello", "Hello"),
            ("<|speaker:0|> Hi there.\n<|speaker:1|> Hello back.", "Hi there.\nHello back."),
            ("Hello <|speaker:1|> world", "Hello world"),
            ("<|en|><|transcribe|><|0.00|> text <|2.50|>", "text"),
            ("<|speaker:0|> สวัสดี ครับ", "สวัสดี ครับ"),
            ("<|speaker:0|>", ""),
        ];
        for (input, expected) in cases {
            assert_eq!(strip_special_tokens(input), expected, "input: {input:?}");
        }
    }

    #[test]
    fn leaves_normal_text_untouched() {
        for input in [
            "plain text stays the same",
            "a < b and c > d",
            "x <| not closed",
            "use || or | pipes",
            "<b>html-like</b> stays",
            "  raw spacing  kept  ",
        ] {
            assert_eq!(strip_special_tokens(input), input, "input: {input:?}");
        }
    }

    const OPENROUTER: &str = "https://openrouter.ai/api/v1";

    pub(crate) fn client() -> reqwest::Client {
        reqwest::Client::builder().no_proxy().build().expect("client")
    }

    /// Loopback stand-in for an OpenAI-compatible provider: answers one connection
    /// per body, then stops listening. Returns the base URL and the raw requests.
    pub(crate) async fn serve(
        bodies: Vec<&'static str>,
    ) -> (String, tokio::task::JoinHandle<Vec<String>>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let url = format!("http://{}/v1", listener.local_addr().expect("addr"));
        let server = tokio::spawn(async move {
            let mut requests = Vec::new();
            for body in bodies {
                let (mut socket, _) = listener.accept().await.expect("accept");
                let mut raw = Vec::new();
                let mut chunk = [0u8; 1024];
                loop {
                    let n = socket.read(&mut chunk).await.expect("read");
                    raw.extend_from_slice(&chunk[..n]);
                    let text = String::from_utf8_lossy(&raw).to_ascii_lowercase();
                    let complete = text.find("\r\n\r\n").is_some_and(|end| {
                        let length = text[..end]
                            .lines()
                            .find_map(|l| l.strip_prefix("content-length: "))
                            .and_then(|v| v.parse::<usize>().ok())
                            .unwrap_or(0);
                        raw.len() >= end + 4 + length
                    });
                    if n == 0 || complete {
                        break;
                    }
                }
                requests.push(String::from_utf8_lossy(&raw).into_owned());
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                socket.write_all(response.as_bytes()).await.expect("write");
            }
            requests
        });
        (url, server)
    }

    async fn transcribe_err(base: &str, model: &str, audio: &[u8], mime: &str, abort: bool) -> String {
        let s = test_settings(base, model, "th");
        transcribe_audio(&client(), audio, mime, &s, "", &AtomicBool::new(abort))
            .await
            .expect_err("must fail before any network traffic")
            .to_string()
    }

    // `abort = true` stops every provider before it sends anything.
    #[tokio::test]
    async fn routes_each_provider_and_passes_cancel_through_verbatim() {
        let big = vec![0u8; 18 * 1024 * 1024 + 1];
        // Only the multipart providers validate the mime type.
        let bad = "not a mime";

        let gemini = transcribe_err(GEMINI_API_BASE, "", &big, "audio/wav", true).await;
        assert!(gemini.contains("Gemini inline upload"), "got: {gemini}");
        assert_eq!(transcribe_err(GEMINI_API_BASE, "", &[1], bad, true).await, CANCELLED_MSG);

        assert_eq!(transcribe_err(ELEVENLABS_API_BASE, "", &big, bad, true).await, "invalid audio mime");
        assert_eq!(transcribe_err(ELEVENLABS_API_BASE, "", &big, "audio/wav", true).await, CANCELLED_MSG);

        let multimodal = "google/gemini-3.5-flash";
        assert_eq!(transcribe_err(OPENROUTER, multimodal, &[1], bad, true).await, CANCELLED_MSG);
        assert_eq!(
            transcribe_err(OPENROUTER, "openai/whisper-1", &[1], bad, true).await,
            "invalid audio mime"
        );
        assert_eq!(transcribe_err(OPENROUTER, "openai/whisper-1", &[1], "audio/wav", true).await, CANCELLED_MSG);
    }

    #[tokio::test]
    async fn missing_api_key_is_reported_before_any_provider_work() {
        for base in [GEMINI_API_BASE, ELEVENLABS_API_BASE, OPENROUTER] {
            let mut s = test_settings(base, "m", "th");
            s.api_key = String::new();
            let abort = AtomicBool::new(true);
            let spoken = transcribe_audio(&client(), &[1], "audio/wav", &s, "", &abort).await;
            let probe = probe_transcription(&client(), &[1], "audio/wav", &s, &abort).await;
            for result in [spoken, probe] {
                assert_eq!(result.expect_err("no key").to_string(), "ยังไม่ได้ตั้งค่า API key ในหน้า Settings");
            }
        }
    }

    #[tokio::test]
    async fn openai_compatible_sends_bearer_key_and_strips_special_tokens() {
        let (url, server) = serve(vec![r#"{"text":"<|en|> hello "}"#]).await;
        let s = test_settings(&url, "whisper-1", "en");
        let text = transcribe_audio(&client(), &[1], "audio/webm;codecs=opus", &s, "", &AtomicBool::new(false))
            .await
            .expect("transcript");
        assert_eq!(text, "hello");

        let requests = server.await.expect("server");
        assert!(requests[0].starts_with("POST /v1/audio/transcriptions HTTP/1.1"));
        assert!(requests[0].to_ascii_lowercase().contains("authorization: bearer sk-test"));
        assert!(requests[0].contains("filename=\"audio.webm\""));
        assert!(!requests[0].lines().next().unwrap().contains("sk-test"));
    }

    #[tokio::test]
    async fn empty_transcript_passes_the_probe_but_fails_real_speech() {
        let (url, server) = serve(vec![r#"{"text":""}"#, r#"{"text":""}"#]).await;
        let s = test_settings(&url, "whisper-1", "th");
        let abort = AtomicBool::new(false);
        let probe = probe_transcription(&client(), &[1], "audio/wav", &s, &abort).await;
        assert_eq!(probe.expect("probe"), "");
        let spoken = transcribe_audio(&client(), &[1], "audio/wav", &s, "", &abort).await;
        assert_eq!(
            spoken.expect_err("empty").to_string(),
            "Transcription API ส่งผลลัพธ์ไม่ถูกต้องหรือยาวเกินขีดจำกัด"
        );
        server.await.expect("server");
    }

    #[tokio::test]
    async fn wrong_language_is_retried_once_in_thai_unless_english() {
        const VIET: &str = r#"{"text":"Chưa chị, hãy nảy"}"#;
        let abort = AtomicBool::new(false);

        // A third request would fail: the server stops listening after two.
        let (url, server) = serve(vec![VIET, VIET]).await;
        let s = test_settings(&url, "whisper-1", "");
        let text = transcribe_audio(&client(), &[1], "audio/wav", &s, "Pood", &abort).await;
        assert_eq!(text.expect("second answer is kept"), "Chưa chị, hãy nảy");
        let requests = server.await.expect("server");
        assert!(requests[1].contains("name=\"language\"\r\n\r\nth"));
        assert_eq!(requests[1].matches("Pood ").count(), requests[0].matches("Pood ").count() + 1);

        let (url, server) = serve(vec![VIET]).await;
        let s = test_settings(&url, "whisper-1", "en");
        let text = transcribe_audio(&client(), &[1], "audio/wav", &s, "", &abort).await;
        assert_eq!(text.expect("no retry"), "Chưa chị, hãy nảy");
        assert_eq!(server.await.expect("server").len(), 1);
    }
}
