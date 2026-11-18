use std::sync::atomic::AtomicBool;

use reqwest::Client;
use serde::Serialize;
use serde_json::Value;

use crate::pipeline::provider::provider_json;
use crate::runtime::CHAT_TIMEOUT_MS;
use crate::storage::settings::AppSettings;

pub const OPENROUTER_API_BASE: &str = "https://openrouter.ai/api/v1";

/// Amounts are OpenRouter credits (1 credit = 1 USD).
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct OpenRouterUsage {
    pub daily: f64,
    pub weekly: f64,
    pub monthly: f64,
    pub total: f64,
    pub key_limit_remaining: Option<f64>,
    pub balance: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(untagged)]
pub enum UsageResult {
    Ok { ok: bool, usage: OpenRouterUsage },
    Err { ok: bool, error: String },
}

impl UsageResult {
    fn success(usage: OpenRouterUsage) -> Self {
        Self::Ok { ok: true, usage }
    }

    fn failure(error: impl Into<String>) -> Self {
        Self::Err {
            ok: false,
            error: error.into(),
        }
    }
}

pub fn is_openrouter_provider(api_base_url: &str) -> bool {
    api_base_url.trim_end_matches('/') == OPENROUTER_API_BASE
}

fn num(value: Option<&Value>) -> Option<f64> {
    value.and_then(Value::as_f64).filter(|n| n.is_finite())
}

fn usage_from_responses(
    key_json: &Value,
    credits_json: Option<&Value>,
) -> Result<OpenRouterUsage, String> {
    let data = key_json.get("data");
    let total = data.and_then(|d| num(d.get("usage")));
    let Some(data) = data else {
        return Err("OpenRouter usage API ส่งผลลัพธ์ไม่ถูกต้อง — ลองใหม่อีกครั้ง".into());
    };
    let Some(total) = total else {
        return Err("OpenRouter usage API ส่งผลลัพธ์ไม่ถูกต้อง — ลองใหม่อีกครั้ง".into());
    };

    let account = credits_json.and_then(|v| v.get("data"));
    let purchased = account.and_then(|d| num(d.get("total_credits")));
    let used = account.and_then(|d| num(d.get("total_usage")));

    Ok(OpenRouterUsage {
        daily: num(data.get("usage_daily")).unwrap_or(0.0),
        weekly: num(data.get("usage_weekly")).unwrap_or(0.0),
        monthly: num(data.get("usage_monthly")).unwrap_or(0.0),
        total,
        key_limit_remaining: num(data.get("limit_remaining")),
        balance: match (purchased, used) {
            (Some(p), Some(u)) => Some(p - u),
            _ => None,
        },
    })
}

/// `null` when the provider is not OpenRouter (nothing to show).
pub async fn get_openrouter_usage(http: &Client, settings: &AppSettings) -> Option<UsageResult> {
    if !is_openrouter_provider(&settings.api_base_url) {
        return None;
    }
    // Copy-paste often leaves whitespace / invisible controls that OpenRouter rejects as 401.
    let api_key: String = settings
        .api_key
        .chars()
        .filter(|c| !c.is_whitespace() && !c.is_control())
        .collect();
    if api_key.is_empty() {
        return Some(UsageResult::failure(
            "ยังไม่ได้ตั้งค่า API key ในหน้า Settings",
        ));
    }

    let abort = AtomicBool::new(false);
    let label = "OpenRouter usage API";
    let key_req = http
        .get(format!("{OPENROUTER_API_BASE}/key"))
        .bearer_auth(&api_key)
        .header("Accept", "application/json");
    let credits_req = http
        .get(format!("{OPENROUTER_API_BASE}/credits"))
        .bearer_auth(&api_key)
        .header("Accept", "application/json");

    // /credits may require a management key; account balance is optional.
    let (key, credits) = tokio::join!(
        provider_json(key_req, label, CHAT_TIMEOUT_MS, &abort),
        provider_json(credits_req, label, CHAT_TIMEOUT_MS, &abort),
    );

    match key {
        Err(err) => {
            let msg = err.to_string();
            // 401 here is almost always a bad/expired key, not a usage-API outage.
            let msg = if msg.contains("(401)") {
                "API key ไม่ถูกต้องหรือหมดอายุ — วาง key ใหม่ใน Settings แล้วบันทึก".into()
            } else {
                msg
            };
            Some(UsageResult::failure(msg))
        }
        Ok(key_json) => match usage_from_responses(&key_json, credits.ok().as_ref()) {
            Ok(usage) => Some(UsageResult::success(usage)),
            Err(msg) => Some(UsageResult::failure(msg)),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn detects_openrouter_base_url() {
        assert!(is_openrouter_provider(OPENROUTER_API_BASE));
        assert!(is_openrouter_provider(&format!("{OPENROUTER_API_BASE}/")));
        assert!(!is_openrouter_provider("https://api.openai.com/v1"));
    }

    #[test]
    fn combines_key_usage_with_account_balance() {
        let key = json!({
            "data": {
                "usage": 12.5,
                "usage_daily": 0.25,
                "usage_weekly": 1.0,
                "usage_monthly": 4.0,
                "limit_remaining": null
            }
        });
        let credits = json!({ "data": { "total_credits": 20.0, "total_usage": 12.5 } });
        assert_eq!(
            usage_from_responses(&key, Some(&credits)).unwrap(),
            OpenRouterUsage {
                daily: 0.25,
                weekly: 1.0,
                monthly: 4.0,
                total: 12.5,
                key_limit_remaining: None,
                balance: Some(7.5),
            }
        );
    }

    #[test]
    fn keeps_key_usage_when_credits_missing() {
        let key = json!({
            "data": { "usage": 3.0, "limit_remaining": 2.0 }
        });
        let usage = usage_from_responses(&key, None).unwrap();
        assert_eq!(usage.total, 3.0);
        assert_eq!(usage.key_limit_remaining, Some(2.0));
        assert_eq!(usage.balance, None);
    }
}
