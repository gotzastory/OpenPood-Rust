# app-settings

Status: verified 2026-12-18 @ de7df0d

What the user configured, saved to disk. The API key is stored encrypted and never leaves Rust in plain form.

## Why this shape

One struct is used in three forms, so the key cannot leak by accident. [`AppSettings`](../../src-tauri/src/storage/settings.rs#L139) is what Rust code reads, with the key decrypted in memory. [`RendererSettings`](../../src-tauri/src/storage/settings.rs#L207) is what the UI gets, with the key blanked. [`StoredSettings`](../../src-tauri/src/storage/settings.rs#L216) is what goes to disk, with the key encrypted.

## Shape

- [`Default`](../../src-tauri/src/storage/settings.rs#L171): the value for a new or missing field.
- [`get`](../../src-tauri/src/storage/settings.rs#L325): decrypts the key into a copy.
- [`set`](../../src-tauri/src/storage/settings.rs#L345): takes a partial JSON object and copies each known key by hand.
- Trap: `set` reads fields one by one. A new field that is not added there is dropped with no error, and the UI shows the old value after save.

## Connected to

- Written by [`apply_settings`](../../src-tauri/src/commands/settings.rs#L73), which also re-registers hotkeys, moves the widget and toggles autostart
- Read at the start of each run by [dictation-run](../processes/dictation-run.md)

## If you change this

Hits:

- [`AppSettings`](../../src/types.d.ts#L75): TypeScript copy of the shape, kept by hand
- [`initialForm`](../../src/pages/settings.tsx#L117): copies saved values into the form
- [`saveWidget`](../../src/pages/settings.tsx#L328): saves only the widget fields
- [`isSettingsDirty`](../../src/pages/settings.tsx#L989): decides whether the save bar shows
- [`sample_settings`](../../src-tauri/src/pipeline/mod.rs#L356): a test builds `AppSettings` field by field, so a new field stops it compiling
- [`renderer_and_disk_json_keep_every_key_in_order_without_the_api_key`](../../src-tauri/src/storage/settings.rs#L840): fails when the key list changes

The Settings page [`save`](../../src/pages/settings.tsx#L339) also lists every field by hand in its [`setSettings`](../../src/pages/settings.tsx#L344) payload. Add the new field there too.

Does not hit: dictionary, app profiles, history.

## See

ARCHITECTURE.md 5.4 (settings change), 6.5 (data and secrets) and 7 (data stores), and the "Settings" rule in AGENTS.md. Never put a key value in this card.
