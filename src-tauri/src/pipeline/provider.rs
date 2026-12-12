use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use reqwest::redirect::Policy;
use reqwest::{Client, RequestBuilder};
use serde_json::Value;

use crate::runtime::MAX_RESPONSE_BYTES;

#[derive(Debug)]
pub struct ProviderRequestError {
    message: String,
}

impl std::fmt::Display for ProviderRequestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl ProviderRequestError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

fn http_hint(status: u16) -> &'static str {
    if status == 401 || status == 403 {
        "ตรวจสอบ API key และสิทธิ์ใช้งาน"
    } else if status == 429 {
        "ตรวจสอบโควตาหรือรอสักครู่แล้วลองใหม่"
    } else if status >= 500 {
        "ผู้ให้บริการขัดข้อง ลองใหม่อีกครั้ง"
    } else {
        "ตรวจสอบโมเดลและการตั้งค่าแล้วลองใหม่"
    }
}

pub fn http_client() -> Client {
    Client::builder()
        .redirect(Policy::none())
        .build()
        .expect("reqwest client")
}

const MAX_ERROR_BODY_BYTES: usize = 64 * 1024;
const MAX_ERROR_DETAIL_CHARS: usize = 220;

fn sanitize_error_detail(raw: &str) -> Option<String> {
    let collapsed = raw
        .split_whitespace()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let trimmed = collapsed.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lowered = trimmed.to_ascii_lowercase();
    if lowered.starts_with("<!doctype") || lowered.starts_with("<html") {
        return None;
    }
    let mut out = String::new();
    for (idx, ch) in trimmed.chars().enumerate() {
        if idx >= MAX_ERROR_DETAIL_CHARS {
            out.push('…');
            break;
        }
        if !ch.is_control() {
            out.push(ch);
        }
    }
    let out = out.trim().to_string();
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

pub(crate) fn extract_provider_error_detail(body: &[u8]) -> Option<String> {
    if body.is_empty() {
        return None;
    }
    let slice = &body[..body.len().min(MAX_ERROR_BODY_BYTES)];
    if let Ok(json) = serde_json::from_slice::<Value>(slice) {
        if let Some(err) = json.get("error") {
            let msg = err
                .get("message")
                .and_then(Value::as_str)
                .and_then(sanitize_error_detail);
            let raw = err
                .get("metadata")
                .and_then(|m| m.get("raw"))
                .and_then(Value::as_str)
                .and_then(|raw_str| {
                    serde_json::from_str::<Value>(raw_str)
                        .ok()
                        .and_then(|inner| {
                            inner
                                .get("error")
                                .and_then(|e| e.get("message").or(Some(e)))
                                .or_else(|| inner.get("message"))
                                .or_else(|| inner.get("detail"))
                                .and_then(Value::as_str)
                                .map(str::to_string)
                        })
                        .or_else(|| Some(raw_str.to_string()))
                })
                .and_then(|s| sanitize_error_detail(&s));

            match (msg, raw) {
                (Some(m), Some(r)) if !m.eq_ignore_ascii_case(&r) && !m.contains(&r) => {
                    return sanitize_error_detail(&format!("{m} ({r})"));
                }
                (Some(m), _) => return Some(m),
                (None, Some(r)) => return Some(r),
                (None, None) => {
                    if let Some(s) = err.as_str().and_then(sanitize_error_detail) {
                        return Some(s);
                    }
                }
            }
        }
        if let Some(detail) = json.get("detail") {
            if let Some(s) = detail
                .as_str()
                .or_else(|| detail.get("message").and_then(Value::as_str))
                .and_then(sanitize_error_detail)
            {
                return Some(s);
            }
        }
        if let Some(s) = json
            .get("message")
            .and_then(Value::as_str)
            .and_then(sanitize_error_detail)
        {
            return Some(s);
        }
    }
    let text = String::from_utf8_lossy(slice);
    sanitize_error_detail(&text)
}

pub async fn provider_json(
    request: RequestBuilder,
    label: &str,
    timeout_ms: u64,
    abort: &AtomicBool,
) -> Result<Value, ProviderRequestError> {
    provider_json_with_limit(request, label, timeout_ms, abort, MAX_RESPONSE_BYTES).await
}

pub async fn provider_json_with_limit(
    request: RequestBuilder,
    label: &str,
    timeout_ms: u64,
    abort: &AtomicBool,
    max_bytes: usize,
) -> Result<Value, ProviderRequestError> {
    if abort.load(Ordering::SeqCst) {
        return Err(ProviderRequestError::new("ยกเลิกการทำงานแล้ว"));
    }

    let response = request
        .timeout(Duration::from_millis(timeout_ms))
        .send()
        .await
        .map_err(|err| {
            if abort.load(Ordering::SeqCst) {
                ProviderRequestError::new("ยกเลิกการทำงานแล้ว")
            } else if err.is_timeout() {
                ProviderRequestError::new(format!("{label} หมดเวลา — ลองใหม่อีกครั้ง"))
            } else {
                ProviderRequestError::new(format!(
                    "เชื่อมต่อ {label} ไม่สำเร็จ — ตรวจสอบเครือข่ายแล้วลองใหม่"
                ))
            }
        })?;

    if !response.status().is_success() {
        let status = response.status().as_u16();
        let body = response.bytes().await.unwrap_or_default();
        if let Some(detail) = extract_provider_error_detail(&body) {
            return Err(ProviderRequestError::new(format!(
                "{label} error ({status}): {detail}"
            )));
        }
        return Err(ProviderRequestError::new(format!(
            "{label} error ({status}): {}",
            http_hint(status)
        )));
    }

    let bytes = response.bytes().await.map_err(|_| {
        ProviderRequestError::new(format!("{label} ส่งผลลัพธ์ไม่ถูกต้อง — ลองใหม่อีกครั้ง"))
    })?;
    if bytes.len() > max_bytes {
        return Err(ProviderRequestError::new(format!(
            "{label} ส่งผลลัพธ์ใหญ่เกินขีดจำกัด"
        )));
    }

    serde_json::from_slice(&bytes).map_err(|_| {
        ProviderRequestError::new(format!("{label} ส่งผลลัพธ์ไม่ถูกต้อง — ลองใหม่อีกครั้ง"))
    })
}

pub fn response_text(value: Option<&Value>, label: &str) -> Result<String, ProviderRequestError> {
    let text = value.and_then(|v| v.as_str()).unwrap_or_default();
    if text.is_empty() || text.len() > crate::runtime::MAX_TEXT_CHARS {
        return Err(ProviderRequestError::new(format!(
            "{label} ส่งผลลัพธ์ไม่ถูกต้องหรือยาวเกินขีดจำกัด"
        )));
    }
    Ok(text.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::extract_provider_error_detail;

    #[test]
    fn extracts_openrouter_error_and_raw_metadata() {
        let body = br#"{"error":{"message":"Provider returned error","code":400,"metadata":{"raw":"{\"error\":{\"message\":\"Unsupported audio codec\"}}"}}}"#;
        assert_eq!(
            extract_provider_error_detail(body).as_deref(),
            Some("Provider returned error (Unsupported audio codec)")
        );
    }

    #[test]
    fn extracts_elevenlabs_detail_and_ignores_html_pages() {
        let body = br#"{"detail":{"message":"Invalid model_id"}}"#;
        assert_eq!(
            extract_provider_error_detail(body).as_deref(),
            Some("Invalid model_id")
        );
        assert_eq!(
            extract_provider_error_detail(b"<!DOCTYPE html><html><body>502 Bad Gateway</body></html>"),
            None
        );
    }

    #[test]
    fn truncates_overly_long_error_messages() {
        let long = format!(r#"{{"error":{{"message":"{}"}}}}"#, "x".repeat(400));
        let detail = extract_provider_error_detail(long.as_bytes()).expect("detail");
        assert!(detail.ends_with('…'));
        assert!(detail.chars().count() <= 221);
    }
}