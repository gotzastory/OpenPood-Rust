use std::sync::atomic::{AtomicBool, Ordering};

use tauri::AppHandle;
use tauri_plugin_clipboard_manager::ClipboardExt;

use super::{
    check_abort, clipboard_state, known_foreground, restore_clipboard_snapshot, send_ctrl_v,
    snapshot_clipboard, ClipboardSnapshot, ForegroundWindow,
};
use crate::runtime::{CLIPBOARD_RESTORE_MS, CLIPBOARD_SETTLE_MS, MAX_CLIPBOARD_BYTES};

#[derive(Debug, Clone)]
pub struct PasteResult {
    pub pasted: bool,
    pub reason: Option<&'static str>,
}

fn early_abort(abort: &AtomicBool) -> Option<PasteResult> {
    if check_abort(abort).is_err() {
        Some(PasteResult {
            pasted: false,
            reason: Some("aborted"),
        })
    } else {
        None
    }
}

pub async fn paste_at_cursor(
    text: &str,
    target: Option<&ForegroundWindow>,
    abort: &AtomicBool,
    app: AppHandle,
) -> PasteResult {
    if let Some(res) = early_abort(abort) {
        return res;
    }

    let target = match target {
        Some(t) if known_foreground(t) => t,
        _ => {
            let _ = app.clipboard().write_text(text);
            return PasteResult {
                pasted: false,
                reason: Some("target-unknown"),
            };
        }
    };

    let before = match clipboard_state() {
        Ok(state) => state,
        Err(_) => {
            let _ = app.clipboard().write_text(text);
            return PasteResult {
                pasted: false,
                reason: Some("paste-failed"),
            };
        }
    };

    // Only file drops are kept; other formats get overwritten by the transcript.
    if before.has_files {
        return PasteResult {
            pasted: false,
            reason: Some("clipboard-preserved"),
        };
    }

    let previous = if before.has_unsupported {
        None
    } else {
        snapshot_clipboard(MAX_CLIPBOARD_BYTES).ok()
    };

    let after = match clipboard_state() {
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

    let written = match clipboard_state() {
        Ok(state) => state,
        Err(_) => {
            return PasteResult {
                pasted: false,
                reason: Some("paste-failed"),
            };
        }
    };

    if app.clipboard().read_text().ok().as_deref() != Some(text) || written.has_files {
        if let Some(snap) = &previous {
            let _ = restore_clipboard_snapshot(snap);
        }
        return PasteResult {
            pasted: false,
            reason: Some("clipboard-preserved"),
        };
    }

    tokio::time::sleep(std::time::Duration::from_millis(CLIPBOARD_SETTLE_MS)).await;
    if abort.load(Ordering::SeqCst) {
        if let Some(snap) = &previous {
            let _ = restore_clipboard(&app, snap, text, written.sequence);
        }
        return PasteResult {
            pasted: false,
            reason: Some("aborted"),
        };
    }

    match send_ctrl_v(target.hwnd, written.sequence) {
        Ok(reply) if reply == "clipboard-changed" => {
            if let Some(snap) = &previous {
                let _ = restore_clipboard(&app, snap, text, written.sequence);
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

    if let Some(snap) = &previous {
        tokio::time::sleep(std::time::Duration::from_millis(CLIPBOARD_RESTORE_MS)).await;
        let _ = restore_clipboard(&app, snap, text, written.sequence);
    }

    PasteResult {
        pasted: true,
        reason: None,
    }
}

fn restore_clipboard(
    app: &AppHandle,
    previous: &ClipboardSnapshot,
    owned_text: &str,
    owned_sequence: u32,
) -> Result<(), ()> {
    let current = clipboard_state().map_err(|_| ())?;
    if current.sequence == owned_sequence
        && app.clipboard().read_text().ok().as_deref() == Some(owned_text)
    {
        let _ = restore_clipboard_snapshot(previous);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn early_abort_returns_aborted_without_touching_clipboard() {
        let before_seq = clipboard_state().ok().map(|s| s.sequence);
        let abort = AtomicBool::new(true);
        let res = early_abort(&abort).expect("aborted flag must short-circuit paste");
        assert!(!res.pasted);
        assert_eq!(res.reason, Some("aborted"));
        let after_seq = clipboard_state().ok().map(|s| s.sequence);
        assert_eq!(before_seq, after_seq);
    }
}
