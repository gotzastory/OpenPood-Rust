# safe-paste

Status: verified 2026-12-18 @ 23b03ae

How the text gets into the other app without losing what the user had on the clipboard.

## Why this shape

Paste goes through the clipboard and a Ctrl+V, so the user's own clipboard is borrowed for a moment. The code saves it, writes the text, pastes, and gives it back only while the clipboard still holds our text. When it cannot be sure, it stops and tells the user instead of guessing. The rules are in ARCHITECTURE.md 6.4.

## Steps

1. Abort check: [`early_abort`](../../src-tauri/src/windows_host/paste.rs#L25) runs first in [`paste_at_cursor`](../../src-tauri/src/windows_host/paste.rs#L33).
2. Target: the window captured at hotkey time ([`known_foreground`](../../src-tauri/src/windows_host/paste.rs#L45)). An unknown target puts the text on the clipboard and returns `target-unknown`.
3. Clipboard check: [`clipboard_state`](../../src-tauri/src/windows_host/paste.rs#L52). Files on the clipboard return `clipboard-preserved` and nothing is written, unless History has no copy: then the transcript overwrites the file list and nothing is restored ([`has_files`](../../src-tauri/src/windows_host/paste.rs#L62)).
4. Save the old clipboard: [`snapshot_clipboard`](../../src-tauri/src/windows_host/paste.rs#L69). Types it cannot copy are not saved, so they are not restored.
5. Write the text and read it back ([`write_text`](../../src-tauri/src/windows_host/paste.rs#L84), [`read_text`](../../src-tauri/src/windows_host/paste.rs#L95)). A mismatch restores the old clipboard.
6. Short pause, then a second abort check ([`CLIPBOARD_SETTLE_MS`](../../src-tauri/src/windows_host/paste.rs#L102)).
7. Send the keys: [`send_ctrl_v`](../../src-tauri/src/windows_host/paste.rs#L110). It refuses if the clipboard changed or the target cannot be brought forward. See [`send_ctrl_v`](../../src-tauri/src/windows_host/mod.rs#L49).
8. Restore after a delay: [`CLIPBOARD_RESTORE_MS`](../../src-tauri/src/windows_host/paste.rs#L127) then [`restore_clipboard`](../../src-tauri/src/windows_host/paste.rs#L137), which restores only if the clipboard sequence and text are still ours.

## Connected to

- Called by [dictation-run](dictation-run.md) step 6, after the history entry is saved
- Reads the target saved by [`handle_mode_hotkey`](../../src-tauri/src/runtime/hotkeys.rs#L109)

## If you change this

Hits:

- [`maybe_notify_paste`](../../src-tauri/src/pipeline/mod.rs#L329): matches the reason strings (`target-unknown`, `focus-changed`, `clipboard-preserved`, `aborted`). A new or renamed reason shows the wrong message.
- [`Some("aborted")`](../../src-tauri/src/pipeline/mod.rs#L154): an aborted paste makes the pipeline delete the saved history entry
- [`pasted`](../../src/types.d.ts#L116): the result flag the UI sees
- [`restore_foreground`](../../src-tauri/src/runtime/widget.rs#L449): the widget menu uses the same focus code
- [`CLIPBOARD_RESTORE_MS`](../../src-tauri/src/runtime/mod.rs#L18): timing constants live in `runtime/mod.rs`

Does not hit: speech to text, polish and translate, settings.

## See

ARCHITECTURE.md 6.4 (paste rules) and 6.1 (platform rule). Automated tests do not paste into another app: check by hand (ARCHITECTURE.md 11). Model check: `.agents/skills/verify-cancel-paste/`.
