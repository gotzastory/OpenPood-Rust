use std::sync::atomic::AtomicBool;

use reqwest::Client;

use crate::runtime::{self, ELEVENLABS_STT_ONLY_MESSAGE};
use crate::storage::settings::{is_eleven_labs, is_gemini, AppSettings};

use super::provider::{provider_json, response_text, ProviderRequestError};

#[derive(Debug)]
pub struct LlmError {
    message: String,
}

impl std::fmt::Display for LlmError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl LlmError {
    pub fn message(text: impl Into<String>) -> Self {
        Self {
            message: text.into(),
        }
    }
}

pub async fn chat_complete(
    client: &Client,
    settings: &AppSettings,
    system_prompt: &str,
    user_text: &str,
    abort: &AtomicBool,
) -> Result<String, LlmError> {
    if is_eleven_labs(settings) {
        return Err(LlmError::message(ELEVENLABS_STT_ONLY_MESSAGE));
    }
    if settings.api_key.is_empty() {
        return Err(LlmError::message(
            "ยังไม่ได้ตั้งค่า API key ในหน้า Settings",
        ));
    }

    if is_gemini(settings) {
        return gemini_chat_complete(client, settings, system_prompt, user_text, abort).await;
    }

    let url = format!(
        "{}/chat/completions",
        settings.api_base_url.trim_end_matches('/')
    );
    let body = serde_json::json!({
        "model": settings.chat_model,
        "messages": [
            { "role": "system", "content": system_prompt },
            { "role": "user", "content": user_text },
        ],
        "temperature": 0.3,
    });

    let req = client
        .post(&url)
        .header("Authorization", format!("Bearer {}", settings.api_key))
        .header("Content-Type", "application/json")
        .json(&body);

    let data = provider_json(
        req,
        "Chat completion API",
        runtime::CHAT_TIMEOUT_MS,
        abort,
    )
    .await
    .map_err(|e| LlmError::message(e.to_string()))?;

    let text = data
        .get("choices")
        .and_then(|c| c.as_array())
        .and_then(|arr| arr.first())
        .and_then(|c| c.get("message"))
        .and_then(|m| m.get("content"));
    let text = response_text(text, "Chat completion API")
        .map_err(|e| LlmError::message(e.to_string()))?;
    if text.is_empty() {
        return Err(LlmError::message(
            "ผู้ให้บริการส่งข้อความว่าง — ลองใหม่อีกครั้ง",
        ));
    }
    Ok(text)
}

async fn gemini_chat_complete(
    client: &Client,
    settings: &AppSettings,
    system_prompt: &str,
    user_text: &str,
    abort: &AtomicBool,
) -> Result<String, LlmError> {
    let model = settings
        .chat_model
        .trim()
        .trim_start_matches("google/")
        .to_string();
    let model = if model.is_empty() {
        "gemini-3.5-flash-lite".to_string()
    } else {
        model
    };
    let url = format!("{}/models/{model}:generateContent", runtime::GEMINI_API_BASE);
    let body = serde_json::json!({
        "contents": [{ "role": "user", "parts": [{ "text": user_text }] }],
        "systemInstruction": { "parts": [{ "text": system_prompt.trim() }] },
        "generationConfig": { "temperature": 0.3 }
    });
    let req = client
        .post(&url)
        .header("Content-Type", "application/json")
        .header("x-goog-api-key", &settings.api_key)
        .json(&body);

    let data = provider_json(req, "Gemini API", runtime::CHAT_TIMEOUT_MS, abort)
    .await
    .map_err(|e| LlmError::message(e.to_string()))?;

    gemini_extract_text(&data).map_err(|e| LlmError::message(e.to_string()))
}

fn gemini_extract_text(data: &serde_json::Value) -> Result<String, ProviderRequestError> {
    let parts = data
        .get("candidates")
        .and_then(|c| c.as_array())
        .and_then(|arr| arr.first())
        .and_then(|c| c.get("content"))
        .and_then(|c| c.get("parts"))
        .and_then(|p| p.as_array())
        .cloned()
        .unwrap_or_default();
    let mut out = String::new();
    for part in parts {
        let piece = response_text(part.get("text"), "Gemini API")?;
        out.push_str(&piece);
    }
    if out.trim().is_empty() {
        return Err(ProviderRequestError::new(
            "Gemini ไม่พบข้อความหรือปฏิเสธคำขอ — ลองใหม่อีกครั้ง",
        ));
    }
    Ok(out.trim().to_string())
}