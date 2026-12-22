# dictation-run

Status: verified 2026-12-18 @ de7df0d

One dictation, from the hotkey press to the pasted text, including cancel.

## Why this shape

Recording runs in the widget (browser audio), everything after that runs in Rust. History is saved before the paste so a failed paste still keeps the text. A cancel during the paste removes that history entry again.

## Steps

1. Hotkey arrives: [`handle_mode_hotkey`](../../src-tauri/src/runtime/hotkeys.rs#L109) ignores it when busy, remembers the target window with [`capture_foreground`](../../src-tauri/src/runtime/hotkeys.rs#L129), then emits [`hotkey:toggle-recording`](../../src-tauri/src/runtime/hotkeys.rs#L135).
2. Widget records: [`toggleFromHotkey`](../../src/runtime/widget.ts#L310) starts with [`beginRecording`](../../src/runtime/widget.ts#L176) and stops with [`finishRecording`](../../src/runtime/widget.ts#L246). A silent take ends here ([`isSilentRecording`](../../src/runtime/widget.ts#L260)).
3. Audio crosses IPC as raw bytes, with the request id, type, duration and mode in headers: [`runTranscription`](../../src/lib/openpood.ts#L62) calls [`run_transcription`](../../src-tauri/src/commands/transcription.rs#L38), which takes the run slot with [`begin`](../../src-tauri/src/commands/transcription.rs#L62).
4. Speech to text, then cleanup: [`run_transcription`](../../src-tauri/src/pipeline/mod.rs#L53) picks local or cloud, then [`run_post_stt`](../../src-tauri/src/pipeline/mod.rs#L173) strips fillers and polishes or translates. [`decide_post_process`](../../src-tauri/src/pipeline/mod.rs#L294) picks which.
5. History is saved first: [`history.add`](../../src-tauri/src/pipeline/mod.rs#L129).
6. Paste ([safe-paste](safe-paste.md)): [`paste_at_cursor`](../../src-tauri/src/pipeline/mod.rs#L145) calls [`paste_at_cursor`](../../src-tauri/src/windows_host/paste.rs#L33).
7. Slot released: [`end`](../../src-tauri/src/commands/transcription.rs#L72).

## Cancel

- Escape: [`Escape`](../../src-tauri/src/runtime/hotkeys.rs#L101) emits [`emit_cancel_recording`](../../src-tauri/src/app_state.rs#L162), and the widget runs [`cancelRecording`](../../src/runtime/widget.ts#L297).
- While processing it calls [`cancel_transcription`](../../src-tauri/src/commands/transcription.rs#L86), which sets the run's abort flag. See [run-state](../objects/run-state.md).
- Each step checks the flag ([`aborted`](../../src-tauri/src/pipeline/mod.rs#L267)). If the paste was aborted, [`history.delete`](../../src-tauri/src/pipeline/mod.rs#L156) removes the entry saved in step 5.

## Connected to

- [run-state](../objects/run-state.md): the busy flag and the abort flag
- [app-settings](../objects/app-settings.md): read once at the start of the run

## If you change this

Hits:

- run-state: a new step that blocks other work must show as busy
- History: the order of save and paste, and the delete on cancel
- [safe-paste](safe-paste.md): the paste result and its reason strings

Does not hit: saving settings, downloading models, the updater screen.

## See

ARCHITECTURE.md 5.2 (one dictation run) and 5.3 (cancel). Model check: `.agents/skills/verify-cancel-paste/`.
