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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pipeline::transcribe::tests::{client, serve, test_settings};
    use crate::pipeline::translate::translate_text;
    use crate::runtime::{CANCELLED_MSG, ELEVENLABS_API_BASE, GEMINI_API_BASE};

    async fn chat_err(base: &str, key: &str) -> String {
        let mut s = test_settings(base, "m", "th");
        s.api_key = key.into();
        chat_complete(&client(), &s, "sys", "hi", &AtomicBool::new(true))
            .await
            .expect_err("must fail")
            .to_string()
    }

    #[tokio::test]
    async fn checks_elevenlabs_then_key_and_passes_cancel_through_verbatim() {
        assert_eq!(chat_err(ELEVENLABS_API_BASE, "").await, ELEVENLABS_STT_ONLY_MESSAGE);
        assert_eq!(chat_err(GEMINI_API_BASE, "").await, "ยังไม่ได้ตั้งค่า API key ในหน้า Settings");
        assert_eq!(chat_err(GEMINI_API_BASE, "k").await, CANCELLED_MSG);
        assert_eq!(chat_err("http://127.0.0.1:9/v1", "k").await, CANCELLED_MSG);

        let s = test_settings(GEMINI_API_BASE, "m", "th");
        let translated = translate_text(&client(), "hi", &s, &AtomicBool::new(true)).await;
        assert_eq!(translated.expect_err("cancelled").to_string(), CANCELLED_MSG);
    }

    #[tokio::test]
    async fn chat_sends_bearer_key_and_rejects_blank_content() {
        let (url, server) = serve(vec![
            r#"{"choices":[{"message":{"content":" ok "}}]}"#,
            r#"{"choices":[{"message":{"content":"  "}}]}"#,
        ])
        .await;
        let s = test_settings(&url, "m", "th");
        let abort = AtomicBool::new(false);
        let first = chat_complete(&client(), &s, "sys", "hi", &abort).await;
        assert_eq!(first.expect("content"), "ok");
        let blank = chat_complete(&client(), &s, "sys", "hi", &abort).await;
        assert_eq!(blank.expect_err("blank").to_string(), "ผู้ให้บริการส่งข้อความว่าง — ลองใหม่อีกครั้ง");

        let requests = server.await.expect("server");
        assert!(requests[0].starts_with("POST /v1/chat/completions HTTP/1.1"));
        assert!(requests[0].to_ascii_lowercase().contains("authorization: bearer sk-test"));
    }

    #[test]
    fn gemini_chat_text_rejects_a_part_without_text() {
        let ok = serde_json::json!({"candidates":[{"content":{"parts":[{"text":" a "},{"text":"b"}]}}]});
        assert_eq!(gemini_extract_text(&ok).expect("text"), "ab");
        let mixed = serde_json::json!({"candidates":[{"content":{"parts":[{"text":"a"},{"thought":true}]}}]});
        assert!(gemini_extract_text(&mixed).is_err());
        assert!(gemini_extract_text(&serde_json::json!({})).is_err());
    }
}
