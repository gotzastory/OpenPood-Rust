# effects

Status: verified 2026-12-18 @ 23b03ae

What else to check when you change something that has no card. One row per change. Rows with a card link to the card only.

| You change | Also check |
|---|---|
| A setting | Card: [app-settings](objects/app-settings.md) |
| Busy, cancel or recording state | Card: [run-state](objects/run-state.md) |
| Order of steps from hotkey to paste | Card: [dictation-run](processes/dictation-run.md) |
| Clipboard, focus or the paste result | Card: [safe-paste](processes/safe-paste.md) |
| History entries (what is saved, when it is deleted) | Written by [`add`](../src-tauri/src/storage/history.rs#L256), removed by [`delete`](../src-tauri/src/storage/history.rs#L239). Pages refresh on [`emit_history_updated`](../src-tauri/src/app_state.rs#L146), heard in [`onHistoryUpdated`](../src/pages/history.tsx#L94) and [`onHistoryUpdated`](../src/pages/home.tsx#L82). TypeScript copy: [`HistoryEntry`](../src/types.d.ts#L122) |
| A hotkey, or how it is registered | [`register_hotkeys`](../src-tauri/src/runtime/hotkeys.rs#L55) runs again from [`apply_settings`](../src-tauri/src/commands/settings.rs#L73) and rolls the old keys back if it fails. Escape is switched on and off in [`set_escape_cancel`](../src-tauri/src/runtime/hotkeys.rs#L143) |
| Where the widget sits or shows | [`place`](../src-tauri/src/runtime/widget.rs#L270) and the menu in [`show_menu`](../src-tauri/src/runtime/widget.rs#L393). The page hears [`emit_widget_changed`](../src-tauri/src/app_state.rs#L154) through [`onWidgetChanged`](../src/lib/openpood.ts#L84) |
| Add a local model | Catalog: [`find_model`](../src-tauri/src/models/catalog.rs#L408). A saved id is checked in [`find_model`](../src-tauri/src/storage/settings.rs#L446) and falls back to the default in [`find_model`](../src-tauri/src/storage/settings.rs#L319). Engine files are in `src-tauri/src/models/` |
| Cloud provider behaviour | Provider tests: [`is_eleven_labs`](../src-tauri/src/storage/settings.rs#L474) and [`is_gemini`](../src-tauri/src/storage/settings.rs#L481). Used by [`transcribe_audio`](../src-tauri/src/pipeline/transcribe.rs#L267) and the polish code in [`is_eleven_labs`](../src-tauri/src/pipeline/llm.rs#L17), which must reject ElevenLabs for polish and translate |
| A new IPC command | Register it in [`generate_handler`](../src-tauri/src/lib.rs#L190), add the method next to [`getSettings`](../src/lib/openpood.ts#L52), and check [`permissions`](../src-tauri/capabilities/default.json#L6) in default.json |
| Per-app profile (polish by app) | Looked up by [`resolve_for_process`](../src-tauri/src/storage/app_profiles.rs#L232), called by [`resolve_for_process`](../src-tauri/src/pipeline/mod.rs#L110) with the captured window's process name |

Rules stay in ARCHITECTURE.md. Do not copy them here.
