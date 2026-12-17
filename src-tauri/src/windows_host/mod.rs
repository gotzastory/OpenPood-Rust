//! Win32 foreground window, clipboard probe and Ctrl+V, called directly (see ADR 0006).
pub mod paste;

use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Debug, Clone)]
pub struct ForegroundWindow {
    /// Raw HWND value; `HWND` itself is not `Send`, so it is rebuilt at the call site.
    pub hwnd: isize,
    /// Normalized lowercase executable stem (e.g. `"code"`, `"line"`), if readable.
    pub process_name: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ClipboardState {
    pub sequence: u32,
    pub has_files: bool,
    pub has_unsupported: bool,
}

pub fn known_foreground(window: &ForegroundWindow) -> bool {
    window.hwnd > 0
}

pub fn capture_foreground() -> Option<ForegroundWindow> {
    // GetForegroundWindow returns null while focus is switching; one retry covers it.
    let hwnd = (0..2).map(|_| native::foreground()).find(|&h| h > 0)?;
    let process_name = native::process_name_for_hwnd(hwnd);
    Some(ForegroundWindow { hwnd, process_name })
}

/// Bring a window captured earlier back to the front.
pub fn restore_foreground(hwnd: isize) -> bool {
    native::restore_foreground(hwnd)
}

pub fn clipboard_state() -> Result<ClipboardState, String> {
    let sequence = native::clipboard_sequence();
    let flags = native::clipboard_flags()?;
    Ok(ClipboardState {
        sequence,
        has_files: flags & FILES != 0,
        has_unsupported: flags & UNSUPPORTED != 0,
    })
}

/// Pastes only if the clipboard still holds `sequence` and `hwnd` can be brought forward.
/// Returns `pasted`, `clipboard-changed` or `focus-changed`.
pub fn send_ctrl_v(hwnd: isize, sequence: u32) -> Result<&'static str, String> {
    if hwnd <= 0 {
        return Err("invalid paste target".into());
    }
    if native::clipboard_sequence() != sequence {
        return Ok("clipboard-changed");
    }
    if native::foreground() != hwnd && !native::restore_foreground(hwnd) {
        return Ok("focus-changed");
    }
    native::ctrl_v()?;
    Ok("pasted")
}

#[derive(Debug, Clone, Default)]
pub struct ClipboardSnapshot {
    pub items: Vec<(u32, Vec<u8>)>,
}

pub fn snapshot_clipboard(max_bytes: usize) -> Result<ClipboardSnapshot, String> {
    native::snapshot_clipboard(max_bytes)
}

pub fn restore_clipboard_snapshot(snap: &ClipboardSnapshot) -> Result<(), String> {
    native::restore_clipboard_snapshot(snap)
}

pub fn check_abort(abort: &AtomicBool) -> Result<(), String> {
    if abort.load(Ordering::SeqCst) {
        Err(crate::runtime::CANCELLED_MSG.into())
    } else {
        Ok(())
    }
}

const FILES: u8 = 1;
const UNSUPPORTED: u8 = 2;
const ANY: u8 = 4;

/// Flags for one clipboard format. "Unsupported" means we could not restore it
/// after overwriting the clipboard with text.
fn classify_format(format: u32, name: &str, hint_allows: impl FnOnce() -> bool) -> u8 {
    const CF_HDROP: u32 = 15;
    // CF_TEXT, BITMAP, OEMTEXT, DIB, PALETTE, UNICODETEXT, ENHMETAFILE, LOCALE, DIBV5
    const PLAIN: [u32; 8] = [1, 2, 7, 8, 9, 13, 16, 17];
    let mut flags = ANY;
    if format == CF_HDROP {
        flags |= FILES;
    }
    if PLAIN.contains(&format) {
        return flags;
    }
    let restorable = matches!(
        name,
        "HTML Format"
            | "Rich Text Format"
            | "PNG"
            | "JFIF"
            | "Chromium internal source URL"
            | "Chromium internal source RFH token"
            | "DataObject"
            | "Ole Private Data"
    ) || (matches!(name, "CanIncludeInClipboardHistory" | "CanUploadToCloudClipboard")
        && hint_allows());
    if !restorable {
        flags |= UNSUPPORTED;
    }
    flags
}

#[cfg(windows)]
mod native {
    use std::ffi::c_void;

    use windows::core::PWSTR;
    use windows::Win32::Foundation::{
        CloseHandle, GetLastError, GlobalFree, SetLastError, HANDLE, HGLOBAL, HWND, WIN32_ERROR,
    };
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData,
        GetClipboardFormatNameW, GetClipboardSequenceNumber, OpenClipboard, SetClipboardData,
    };
    use windows::Win32::System::Memory::{
        GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
    };
    use windows::Win32::System::Threading::{
        AttachThreadInput, GetCurrentThreadId, OpenProcess, QueryFullProcessImageNameW,
        PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP,
        VIRTUAL_KEY, VK_CONTROL, VK_V,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        BringWindowToTop, GetForegroundWindow, GetWindowThreadProcessId, IsIconic, IsWindow,
        SetForegroundWindow, ShowWindow, SW_RESTORE,
    };

    pub fn foreground() -> isize {
        unsafe { GetForegroundWindow() }.0 as isize
    }

    pub fn process_name_for_hwnd(target: isize) -> Option<String> {
        let hwnd = HWND(target as *mut c_void);
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        if pid == 0 {
            return None;
        }
        let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = unsafe {
            QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len)
        };
        let _ = unsafe { CloseHandle(handle) };
        ok.ok()?;
        let raw = String::from_utf16_lossy(&buf[..len as usize]);
        let normalized = crate::storage::app_profiles::normalize_process_name(&raw);
        (!normalized.is_empty()).then_some(normalized)
    }

    pub fn clipboard_sequence() -> u32 {
        unsafe { GetClipboardSequenceNumber() }
    }

    /// Clipboard-history hint formats hold a DWORD; non-zero means "allowed".
    fn hint_allows(format: u32) -> bool {
        unsafe {
            let Ok(handle) = GetClipboardData(format) else {
                return false;
            };
            let mem = HGLOBAL(handle.0);
            let data = GlobalLock(mem);
            if data.is_null() {
                return false;
            }
            let allowed = GlobalSize(mem) >= 4 && std::ptr::read_unaligned(data as *const i32) != 0;
            let _ = GlobalUnlock(mem);
            allowed
        }
    }

    pub fn clipboard_flags() -> Result<u8, String> {
        unsafe { OpenClipboard(None) }.map_err(|_| "clipboard unavailable".to_string())?;
        let mut flags = 0;
        let mut format = 0;
        let result = loop {
            // EnumClipboardFormats returns 0 both at the end and on error; last error tells them apart.
            unsafe { SetLastError(WIN32_ERROR(0)) };
            format = unsafe { EnumClipboardFormats(format) };
            if format == 0 {
                break if unsafe { GetLastError() }.0 == 0 {
                    Ok(flags)
                } else {
                    Err("clipboard enumeration failed".to_string())
                };
            }
            let mut buf = [0u16; 256];
            let len = unsafe { GetClipboardFormatNameW(format, &mut buf) }.max(0) as usize;
            let name = String::from_utf16_lossy(&buf[..len]);
            flags |= super::classify_format(format, &name, || hint_allows(format));
        };
        let _ = unsafe { CloseClipboard() };
        result
    }

    pub fn snapshot_clipboard(max_bytes: usize) -> Result<super::ClipboardSnapshot, String> {
        unsafe { OpenClipboard(None) }.map_err(|_| "clipboard unavailable".to_string())?;
        let mut items = Vec::new();
        let mut total_bytes: usize = 0;
        let mut format = 0u32;
        let result = loop {
            unsafe { SetLastError(WIN32_ERROR(0)) };
            format = unsafe { EnumClipboardFormats(format) };
            if format == 0 {
                break if unsafe { GetLastError() }.0 == 0 {
                    Ok(super::ClipboardSnapshot { items })
                } else {
                    Err("clipboard enumeration failed".to_string())
                };
            }
            // Skip GDI-handle formats; Windows synthesizes them from CF_DIB / CF_DIBV5.
            if matches!(format, 2 | 3 | 9 | 14) {
                continue;
            }
            let Ok(handle) = (unsafe { GetClipboardData(format) }) else {
                continue;
            };
            let mem = HGLOBAL(handle.0);
            let ptr = unsafe { GlobalLock(mem) };
            if ptr.is_null() {
                continue;
            }
            let size = unsafe { GlobalSize(mem) };
            if total_bytes.saturating_add(size) > max_bytes {
                let _ = unsafe { GlobalUnlock(mem) };
                break Err("clipboard snapshot exceeds max bytes".to_string());
            }
            let bytes = if size == 0 {
                Vec::new()
            } else {
                unsafe { std::slice::from_raw_parts(ptr as *const u8, size) }.to_vec()
            };
            let _ = unsafe { GlobalUnlock(mem) };
            total_bytes += bytes.len();
            items.push((format, bytes));
        };
        let _ = unsafe { CloseClipboard() };
        result
    }

    pub fn restore_clipboard_snapshot(snap: &super::ClipboardSnapshot) -> Result<(), String> {
        unsafe { OpenClipboard(None) }.map_err(|_| "clipboard unavailable".to_string())?;
        if unsafe { EmptyClipboard() }.is_err() {
            let _ = unsafe { CloseClipboard() };
            return Err("empty clipboard failed".to_string());
        }
        for (format, bytes) in &snap.items {
            let Ok(hmem) = (unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes.len()) }) else {
                continue;
            };
            let ptr = unsafe { GlobalLock(hmem) };
            if ptr.is_null() {
                let _ = unsafe { GlobalFree(Some(hmem)) };
                continue;
            }
            if !bytes.is_empty() {
                unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr as *mut u8, bytes.len()) };
            }
            let _ = unsafe { GlobalUnlock(hmem) };
            if unsafe { SetClipboardData(*format, Some(HANDLE(hmem.0))) }.is_err() {
                let _ = unsafe { GlobalFree(Some(hmem)) };
            }
        }
        let _ = unsafe { CloseClipboard() };
        Ok(())
    }

    fn key(vk: VIRTUAL_KEY, up: bool) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) },
                    ..Default::default()
                },
            },
        }
    }

    pub fn ctrl_v() -> Result<(), String> {
        let inputs = [key(VK_CONTROL, false), key(VK_V, false), key(VK_V, true), key(VK_CONTROL, true)];
        let size = std::mem::size_of::<INPUT>() as i32;
        if unsafe { SendInput(&inputs, size) } != inputs.len() as u32 {
            // Release whatever went down so Ctrl is not left stuck.
            unsafe { SendInput(&inputs[2..], size) };
            return Err("input injection blocked".into());
        }
        Ok(())
    }

    /// Windows blocks a bare SetForegroundWindow from a background thread;
    /// attach to the target's and the current foreground's input queues first.
    pub fn restore_foreground(target: isize) -> bool {
        let hwnd = HWND(target as *mut c_void);
        unsafe {
            if !IsWindow(Some(hwnd)).as_bool() {
                return false;
            }
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
            let fg = GetForegroundWindow();
            let this_thread = GetCurrentThreadId();
            let target_thread = GetWindowThreadProcessId(hwnd, None);
            let fg_thread = if fg.is_invalid() { 0 } else { GetWindowThreadProcessId(fg, None) };
            let attached_target = target_thread != 0
                && target_thread != this_thread
                && AttachThreadInput(this_thread, target_thread, true).as_bool();
            let attached_fg = fg_thread != 0
                && fg_thread != this_thread
                && fg_thread != target_thread
                && AttachThreadInput(this_thread, fg_thread, true).as_bool();
            let _ = BringWindowToTop(hwnd);
            let ok = SetForegroundWindow(hwnd).as_bool();
            if attached_fg {
                let _ = AttachThreadInput(this_thread, fg_thread, false);
            }
            if attached_target {
                let _ = AttachThreadInput(this_thread, target_thread, false);
            }
            ok && GetForegroundWindow() == hwnd
        }
    }
}

#[cfg(not(windows))]
mod native {
    pub fn foreground() -> isize {
        0
    }
    pub fn process_name_for_hwnd(_: isize) -> Option<String> {
        None
    }
    pub fn clipboard_sequence() -> u32 {
        0
    }
    pub fn clipboard_flags() -> Result<u8, String> {
        Err("clipboard unavailable".into())
    }
    pub fn snapshot_clipboard(_max_bytes: usize) -> Result<super::ClipboardSnapshot, String> {
        Ok(super::ClipboardSnapshot::default())
    }
    pub fn restore_clipboard_snapshot(_snap: &super::ClipboardSnapshot) -> Result<(), String> {
        Ok(())
    }
    pub fn restore_foreground(_: isize) -> bool {
        false
    }
    pub fn ctrl_v() -> Result<(), String> {
        Err("input injection blocked".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_clipboard_formats() {
        let never = || -> bool { panic!("hint read for a non-hint format") };
        assert_eq!(classify_format(13, "", never), ANY);
        assert_eq!(classify_format(15, "", never), ANY | FILES | UNSUPPORTED);
        assert_eq!(classify_format(49_000, "HTML Format", never), ANY);
        assert_eq!(classify_format(49_001, "Custom App Data", never), ANY | UNSUPPORTED);
        assert_eq!(classify_format(49_002, "CanIncludeInClipboardHistory", || true), ANY);
        assert_eq!(
            classify_format(49_002, "CanIncludeInClipboardHistory", || false),
            ANY | UNSUPPORTED
        );
    }
}
