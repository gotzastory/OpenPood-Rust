use std::sync::atomic::{AtomicBool, Ordering};

use tauri::AppHandle;
use tauri_plugin_clipboard_manager::ClipboardExt;

use super::{check_abort, WinHost};
use super::ForegroundWindow;
use crate::runtime::{CLIPBOARD_RESTORE_MS, CLIPBOARD_SETTLE_MS};

#[derive(Debug, Clone)]
pub struct PasteResult {
    pub pasted: bool,
    pub reason: Option<&'static str>,
}

pub async fn paste_at_cursor(
    host: &WinHost,
    text: &str,
    target: Option<&ForegroundWindow>,
    abort: &AtomicBool,
    app: AppHandle,
) -> PasteResult {
    if check_abort(abort).is_err() {
        return PasteResult {
            pasted: false,
            reason: Some("paste-failed"),
        };
    }

    let target = match target {
        Some(t) if regex::Regex::new(r"^[1-9]\d*$").unwrap().is_match(&t.hwnd) => t,
        _ => {
            return PasteResult {
                pasted: false,
                reason: Some("target-unknown"),
            };
        }
    };

    let before = match host.get_clipboard_state().await {
        Ok(state) => state,
        Err(_) => {
            return PasteResult {
                pasted: false,
                reason: Some("clipboard-preserved"),
            };
        }
    };

    if before.has_files || before.has_unsupported {
        return PasteResult {
            pasted: false,
            reason: Some("clipboard-preserved"),
        };
    }

    let previous_text = match app.clipboard().read_text() {
        Ok(text) => text,
        Err(_) => String::new(),
    };

    if before.has_formats && previous_text.is_empty() {
        return PasteResult {
            pasted: false,
            reason: Some("clipboard-preserved"),
        };
    }

    let after = match host.get_clipboard_state().await {
        Ok(state) => state,
        Err(_) => {
            return PasteResult {
                pasted: false,
                reason: Some("clipboard-preserved"),
            };
        }
    };
    if after.sequence != before.sequence {
        return PasteResult {
            pasted: false,
            reason: Some("clipboard-preserved"),
        };
    }

    if app.clipboard().write_text(text).is_err() {
        return PasteResult {
            pasted: false,
            reason: Some("paste-failed"),
        };
    }

    let written = match host.get_clipboard_state().await {
        Ok(state) => state,
        Err(_) => {
            let _ = app.clipboard().write_text(&previous_text);
            return PasteResult {
                pasted: false,
                reason: Some("paste-failed"),
            };
        }
    };

    if app.clipboard().read_text().ok().as_deref() != Some(text)
        || written.has_files
        || written.has_unsupported
    {
        let _ = app.clipboard().write_text(&previous_text);
        return PasteResult {
            pasted: false,
            reason: Some("clipboard-preserved"),
        };
    }

    tokio::time::sleep(std::time::Duration::from_millis(CLIPBOARD_SETTLE_MS)).await;
    if abort.load(Ordering::SeqCst) {
        let _ = restore_clipboard(host, &app, &previous_text, &written.sequence).await;
        return PasteResult {
            pasted: false,
            reason: Some("paste-failed"),
        };
    }

    let mut sent = false;
    match host
        .send_ctrl_v(&target.hwnd, &written.sequence)
        .await
    {
        Ok(reply) if reply == "clipboard-changed" => {
            let _ = restore_clipboard(host, &app, &previous_text, &written.sequence).await;
            return PasteResult {
                pasted: false,
                reason: Some("clipboard-preserved"),
            };
        }
        Ok(reply) if reply == "focus-changed" => {
            return PasteResult {
                pasted: false,
                reason: Some("focus-changed"),
            };
        }
        Ok(reply) if reply == "pasted" => {
            sent = true;
        }
        Ok(_) => {
            return PasteResult {
                pasted: false,
                reason: Some("paste-failed"),
            };
        }
        Err(_) => {
            return PasteResult {
                pasted: false,
                reason: Some("paste-failed"),
            };
        }
    }

    tokio::time::sleep(std::time::Duration::from_millis(CLIPBOARD_RESTORE_MS)).await;
    let _ = restore_clipboard(host, &app, &previous_text, &written.sequence).await;

    PasteResult {
        pasted: sent,
        reason: if sent { None } else { Some("paste-failed") },
    }
}

async fn restore_clipboard(
    host: &WinHost,
    app: &AppHandle,
    previous: &str,
    owned_sequence: &str,
) -> Result<(), ()> {
    let current = host.get_clipboard_state().await.map_err(|_| ())?;
    if current.sequence == owned_sequence {
        if app.clipboard().read_text().ok().as_deref() == Some("") {
            let _ = app.clipboard().write_text(previous);
        } else if let Ok(now) = app.clipboard().read_text() {
            if now != previous {
                return Ok(());
            }
            let _ = app.clipboard().write_text(previous);
        }
    }
    Ok(())
}