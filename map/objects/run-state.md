# run-state

Status: verified 2026-12-18 @ de7df0d

The in-memory answer to "is the app busy, with what, and was it cancelled?"

## Why this shape

Run and cancel for one request id are two IPC calls that can arrive in either order. Whichever arrives first creates the abort flag, so an early cancel is not lost.

## Shape

- [`RunSlots`](../../src-tauri/src/app_state.rs#L45): one run at a time. [`begin`](../../src-tauri/src/app_state.rs#L53), [`cancel`](../../src-tauri/src/app_state.rs#L73), [`is_busy`](../../src-tauri/src/app_state.rs#L81)
- [`WidgetState`](../../src-tauri/src/app_state.rs#L20): idle, starting, recording, processing, skipped. [`from_str`](../../src-tauri/src/app_state.rs#L29) returns `None` for any other string.
- [`is_hotkey_pending`](../../src-tauri/src/app_state.rs#L111): hotkey pressed, widget not answered yet. Expires after [`HOTKEY_PENDING_TIMEOUT_MS`](../../src-tauri/src/runtime/mod.rs#L20).

## Connected to

- Written by [`set_recording_state`](../../src-tauri/src/commands/transcription.rs#L100), called from the widget's [`setState`](../../src/runtime/widget.ts#L144)
- Driven by [dictation-run](../processes/dictation-run.md)

## If you change this

Hits:

- [`RecorderState`](../../src/runtime/recorder.ts#L3) and [`WidgetState`](../../src/types.d.ts#L120): same strings, kept by hand in TypeScript
- [`handle_mode_hotkey`](../../src-tauri/src/runtime/hotkeys.rs#L109): decides start, stop or ignore
- [`is_app_busy`](../../src-tauri/src/runtime/updater.rs#L714): blocks an update during a run
- [`update_hit_test`](../../src-tauri/src/runtime/widget.rs#L60) and [`show_menu`](../../src-tauri/src/runtime/widget.rs#L393): widget clicks and menu
- [`unload_if_idle`](../../src-tauri/src/lib.rs#L97) and [`is_busy`](../../src-tauri/src/commands/local_models.rs#L33): local model unload and delete

Does not hit: microphone capture, history format, saved settings.

## See

ARCHITECTURE.md 5.2 and 5.3. Model check: `.agents/skills/verify-cancel-paste/`.
