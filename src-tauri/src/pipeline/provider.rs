use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use reqwest::redirect::Policy;
use reqwest::{Client, RequestBuilder};
use serde_json::Value;

use crate::runtime::{CANCELLED_MSG, MAX_RESPONSE_BYTES};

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

pub(crate) async fn wait_for_abort(abort: &AtomicBool) {
    while !abort.load(Ordering::SeqCst) {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn send_and_read_json(
    request: RequestBuilder,
    label: &str,
    timeout_ms: u64,
    max_bytes: usize,
) -> Result<Value, ProviderRequestError> {
    let response = request
        .timeout(Duration::from_millis(timeout_ms))
        .send()
        .await
        .map_err(|err| {
            if err.is_timeout() {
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

pub async fn provider_json_with_limit(
    request: RequestBuilder,
    label: &str,
    timeout_ms: u64,
    abort: &AtomicBool,
    max_bytes: usize,
) -> Result<Value, ProviderRequestError> {
    if abort.load(Ordering::SeqCst) {
        return Err(ProviderRequestError::new(CANCELLED_MSG));
    }

    tokio::select! {
        biased;
        _ = wait_for_abort(abort) => Err(ProviderRequestError::new(CANCELLED_MSG)),
        res = send_and_read_json(request, label, timeout_ms, max_bytes) => res,
    }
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

    async fn assert_aborts_stalled_request(response_prefix: Option<&'static str>) {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;
        use std::time::{Duration, Instant};
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("local_addr");
        let (ready_tx, ready_rx) = tokio::sync::oneshot::channel::<()>();

        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.expect("accept");
            let mut req_buf = Vec::new();
            let mut tmp = [0u8; 256];
            loop {
                let n = socket.read(&mut tmp).await.expect("read req");
                if n == 0 {
                    break;
                }
                req_buf.extend_from_slice(&tmp[..n]);
                if req_buf.windows(4).any(|w| w == b"\r\n\r\n") {
                    break;
                }
            }
            if let Some(prefix) = response_prefix {
                socket.write_all(prefix.as_bytes()).await.expect("write prefix");
                socket.flush().await.expect("flush prefix");
            }
            let _ = ready_tx.send(());

            let mut sink = [0u8; 64];
            let closed = tokio::time::timeout(Duration::from_secs(1), async {
                loop {
                    match socket.read(&mut sink).await {
                        Ok(0) | Err(_) => return true,
                        Ok(_) => {}
                    }
                }
            })
            .await
            .unwrap_or(false);
            assert!(closed, "server must observe socket close after abort");
        });

        let abort = Arc::new(AtomicBool::new(false));
        let abort_trigger = Arc::clone(&abort);
        let trigger = tokio::spawn(async move {
            let _ = ready_rx.await;
            tokio::time::sleep(Duration::from_millis(20)).await;
            let at = Instant::now();
            abort_trigger.store(true, Ordering::SeqCst);
            at
        });

        let client = super::http_client();
        let url = format!("http://{addr}/v1/test");
        let res = super::provider_json_with_limit(client.get(url), "Test", 30_000, &abort, 1024).await;
        let abort_at = trigger.await.expect("trigger join");
        let err = res.expect_err("must abort");
        assert!(crate::runtime::is_cancelled(&err.to_string()), "got: {err}");
        assert!(
            abort_at.elapsed() < Duration::from_secs(1),
            "abort took too long: {:?}",
            abort_at.elapsed()
        );
        server.await.expect("server join");
    }

    #[tokio::test]
    async fn aborts_immediately_when_server_stalls_before_headers() {
        assert_aborts_stalled_request(None).await;
    }

    #[tokio::test]
    async fn aborts_immediately_when_server_stalls_mid_200_body() {
        assert_aborts_stalled_request(Some(
            "HTTP/1.1 200 OK\r\nContent-Length: 1000\r\nContent-Type: application/json\r\n\r\n{\"partial\":",
        ))
        .await;
    }

    #[tokio::test]
    async fn aborts_immediately_when_server_stalls_mid_500_body() {
        assert_aborts_stalled_request(Some(
            "HTTP/1.1 500 Internal Server Error\r\nContent-Length: 1000\r\nContent-Type: application/json\r\n\r\n{\"error\":",
        ))
        .await;
    }
}