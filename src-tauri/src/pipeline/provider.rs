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

pub async fn provider_json(
    request: RequestBuilder,
    label: &str,
    timeout_ms: u64,
    abort: &AtomicBool,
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
        return Err(ProviderRequestError::new(format!(
            "{label} error ({status}): {}",
            http_hint(status)
        )));
    }

    let bytes = response.bytes().await.map_err(|_| {
        ProviderRequestError::new(format!("{label} ส่งผลลัพธ์ไม่ถูกต้อง — ลองใหม่อีกครั้ง"))
    })?;
    if bytes.len() > MAX_RESPONSE_BYTES {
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