use std::sync::atomic::AtomicBool;
use std::sync::OnceLock;

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use regex::Regex;
use reqwest::multipart::{Form, Part};
use reqwest::Client;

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
    static UNEXPECTED: OnceLock<Regex> = OnceLock::new();
    static VIET: OnceLock<Regex> = OnceLock::new();
    let unexpected = UNEXPECTED.get_or_init(|| {
        Regex::new(
            r"[\u0400-\u04FF\u0600-\u06FF\u0900-\u097F\u0E80-\u0EFF\u3040-\u30FF\u4E00-\u9FFF\uAC00-\uD7AF]",
        )
        .unwrap()
    });
    let vietnamese = VIET.get_or_init(|| {
        Regex::new(r"[àáạảãâầấậẩẫăằắặẳẵèéẹẻẽêềếệểễìíịỉĩòóọỏõôồốộổỗơờớợởỡùúụủũưừứựửữỳýỵỷỹđĐ]")
            .unwrap()
    });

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
        if unexpected.is_match(&ch.to_string()) {
            unexpected_count += 1;
        }
        if vietnamese.is_match(&ch.to_string()) {
            viet_count += 1;
        }
    }
    let len = letters.chars().count() as f64;
    if viet_count >= 2 || viet_count as f64 / len >= 0.08 {
        return true;
    }
    unexpected_count >= 3 || unexpected_count as f64 / len >= 0.2
}

fn api_language(settings: &AppSettings) -> String {
    if settings.language.is_empty() {
        "th".to_string()
    } else {
        settings.language.clone()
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

    let language = api_language(settings);
    let mut text = request_transcription(
        client,
        audio,
        mime_type,
        settings,
        prompt_bias,
        &language,
        abort,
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

async fn request_transcription(
    client: &Client,
    audio: &[u8],
    mime_type: &str,
    settings: &AppSettings,
    prompt_bias: &str,
    language: &str,
    abort: &AtomicBool,
) -> Result<String, TranscriptionError> {
    request_provider_transcription(client, audio, mime_type, settings, prompt_bias, language, abort)
        .await
        .map(|text| strip_special_tokens(&text))
}

async fn request_provider_transcription(
    client: &Client,
    audio: &[u8],
    mime_type: &str,
    settings: &AppSettings,
    prompt_bias: &str,
    language: &str,
    abort: &AtomicBool,
) -> Result<String, TranscriptionError> {
    if is_eleven_labs(settings) {
        return eleven_labs_transcribe(client, audio, mime_type, settings, language, abort)
            .await
            .map_err(|e| TranscriptionError::new(e.to_string()));
    }
    if is_gemini(settings) {
        return gemini_transcribe(client, audio, mime_type, settings, prompt_bias, language, abort)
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
    )
    .await
    .map_err(|e| TranscriptionError::new(e.to_string()))
}

async fn openai_compatible_transcribe(
    client: &Client,
    audio: &[u8],
    mime_type: &str,
    settings: &AppSettings,
    prompt_bias: &str,
    language: &str,
    abort: &AtomicBool,
) -> Result<String, ProviderRequestError> {
    let ext = if mime_type.contains("webm") {
        "webm"
    } else {
        "wav"
    };
    let part = Part::bytes(audio.to_vec())
        .file_name(format!("audio.{ext}"))
        .mime_str(mime_type)
        .map_err(|_| ProviderRequestError::new("invalid audio mime"))?;
    let form = Form::new()
        .part("file", part)
        .text("model", settings.model.clone())
        .text("language", language.to_string())
        .text("prompt", build_prompt(prompt_bias));

    let url = format!(
        "{}/audio/transcriptions",
        settings.api_base_url.trim_end_matches('/')
    );
    let req = client
        .post(&url)
        .header("Authorization", format!("Bearer {}", settings.api_key))
        .multipart(form);

    let data = provider_json(req, "Transcription API", runtime::STT_TIMEOUT_MS, abort).await?;
    response_text(data.get("text"), "Transcription API")
}

async fn eleven_labs_transcribe(
    client: &Client,
    audio: &[u8],
    mime_type: &str,
    settings: &AppSettings,
    language: &str,
    abort: &AtomicBool,
) -> Result<String, ProviderRequestError> {
    let ext = if mime_type.contains("webm") {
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
        .mime_str(mime_type)
        .map_err(|_| ProviderRequestError::new("invalid audio mime"))?;
    let form = Form::new()
        .part("file", part)
        .text("model_id", model)
        .text("language_code", language.to_string())
        .text("tag_audio_events", "false")
        .text("diarize", "false")
        .text("timestamps_granularity", "none");

    let url = format!(
        "{}/speech-to-text",
        settings.api_base_url.trim_end_matches('/')
    );
    let req = client.post(&url).header("xi-api-key", &settings.api_key).multipart(form);

    let data = provider_json(req, "ElevenLabs STT", runtime::STT_TIMEOUT_MS, abort).await?;
    response_text(data.get("text"), "ElevenLabs STT")
}

async fn gemini_transcribe(
    client: &Client,
    audio: &[u8],
    mime_type: &str,
    settings: &AppSettings,
    prompt_bias: &str,
    language: &str,
    abort: &AtomicBool,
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
            out.push_str(&response_text(part.get("text"), "Gemini API")?);
        }
    }
    if out.trim().is_empty() {
        return Err(ProviderRequestError::new(
            "Gemini ไม่พบข้อความหรือปฏิเสธคำขอ — ลองใหม่อีกครั้ง",
        ));
    }
    Ok(out.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::{looks_wrong_language, strip_special_tokens};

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
}