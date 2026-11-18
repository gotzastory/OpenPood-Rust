use std::sync::atomic::{AtomicBool, Ordering};

use tauri::AppHandle;
use tauri_plugin_clipboard_manager::ClipboardExt;

use super::ForegroundWindow;
use super::{check_abort, WinHost};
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
            let _ = app.clipboard().write_text(text);
            return PasteResult {
                pasted: false,
                reason: Some("target-unknown"),
            };
        }
    };

    let before = match host.get_clipboard_state().await {
        Ok(state) => state,
        Err(_) => {
            // Host probe failed — still deliver via clipboard.
            let _ = app.clipboard().write_text(text);
            return PasteResult {
                pasted: false,
                reason: Some("paste-failed"),
            };
        }
    };

    // Only file drops are sacred; "unsupported" / empty-text formats used to
    // abort here and left History full but nothing pasted or on the clipboard.
    if before.has_files {
        return PasteResult {
            pasted: false,
            reason: Some("clipboard-preserved"),
        };
    }

    let previous_text = app.clipboard().read_text().unwrap_or_default();
    let can_restore = !before.has_unsupported
        && !(before.has_formats && previous_text.is_empty());

    let after = match host.get_clipboard_state().await {
        Ok(state) => state,
        Err(_) => {
            let _ = app.clipboard().write_text(text);
            return PasteResult {
                pasted: false,
                reason: Some("paste-failed"),
            };
        }
    };
    if after.sequence != before.sequence {
        let _ = app.clipboard().write_text(text);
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
            return PasteResult {
                pasted: false,
                reason: Some("paste-failed"),
            };
        }
    };

    if app.clipboard().read_text().ok().as_deref() != Some(text) || written.has_files {
        if can_restore {
            let _ = app.clipboard().write_text(&previous_text);
        }
        return PasteResult {
            pasted: false,
            reason: Some("clipboard-preserved"),
        };
    }

    tokio::time::sleep(std::time::Duration::from_millis(CLIPBOARD_SETTLE_MS)).await;
    if abort.load(Ordering::SeqCst) {
        if can_restore {
            let _ = restore_clipboard(host, &app, &previous_text, text, &written.sequence).await;
        }
        return PasteResult {
            pasted: false,
            reason: Some("paste-failed"),
        };
    }

    match host
        .send_ctrl_v(&target.hwnd, &written.sequence)
        .await
    {
        Ok(reply) if reply == "clipboard-changed" => {
            if can_restore {
                let _ = restore_clipboard(host, &app, &previous_text, text, &written.sequence).await;
            }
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
        Ok(reply) if reply == "pasted" => {}
        Ok(_) | Err(_) => {
            return PasteResult {
                pasted: false,
                reason: Some("paste-failed"),
            };
        }
    }

    tokio::time::sleep(std::time::Duration::from_millis(CLIPBOARD_RESTORE_MS)).await;
    // shortcut: do not restore previous clipboard after paste — leave transcript so
    // Ctrl+V still works when SendInput reports ok but the target ignored it.
    // Upgrade when we have a reliable in-app paste ack.
    let _ = can_restore;

    PasteResult {
        pasted: true,
        reason: None,
    }
}

async fn restore_clipboard(
    host: &WinHost,
    app: &AppHandle,
    previous: &str,
    owned_text: &str,
    owned_sequence: &str,
) -> Result<(), ()> {
    let current = host.get_clipboard_state().await.map_err(|_| ())?;
    if current.sequence == owned_sequence
        && app.clipboard().read_text().ok().as_deref() == Some(owned_text)
    {
        let _ = app.clipboard().write_text(previous);
    }
    Ok(())
}
