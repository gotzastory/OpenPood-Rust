use std::sync::atomic::AtomicBool;

use reqwest::Client;

use crate::storage::settings::AppSettings;

use super::llm::chat_complete;
use super::provider::ProviderRequestError;

pub const TRANSLATE_LANGUAGES: &[(&str, &str)] = &[
    ("en", "English"),
    ("th", "Thai"),
    ("ja", "Japanese"),
    ("zh", "Chinese"),
    ("ko", "Korean"),
    ("fr", "French"),
    ("de", "German"),
    ("es", "Spanish"),
    ("vi", "Vietnamese"),
];

pub async fn translate_text(
    client: &Client,
    text: &str,
    settings: &AppSettings,
    abort: &AtomicBool,
) -> Result<String, ProviderRequestError> {
    if text.trim().is_empty() {
        return Ok(text.to_string());
    }
    let target = TRANSLATE_LANGUAGES
        .iter()
        .find(|(code, _)| *code == settings.translate_target_lang)
        .map(|(_, name)| *name)
        .unwrap_or(settings.translate_target_lang.as_str());
    let system = format!(
        "แปลข้อความต่อไปนี้เป็นภาษา {target}\n\
รักษาโทนและความหมายเดิมให้มากที่สุด\n\
ตอบเฉพาะคำแปลเท่านั้น ห้ามใส่คำอธิบายหรือข้อความต้นฉบับซ้ำ"
    );
  let result = chat_complete(client, settings, &system, text, abort).await?;
  Ok(if result.trim().is_empty() {
    text.to_string()
  } else {
    result
  })
}