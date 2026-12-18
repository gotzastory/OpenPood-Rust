# OpenPood

Windows voice dictation: press a hotkey, speak, press again, text pastes at the cursor. Tauri 2 + React port of the Electron OpenPood app. **Windows 10/11 only** for this MVP.

## Product boundary

In scope: dictate/translate hotkeys, floating widget, dashboard (Home, History, Dictionary, Apps (per-app profiles), Settings, Onboarding), STT providers (OpenRouter, OpenAI, Gemini, ElevenLabs, custom OpenAI-compatible), Win32 paste host, tray/autostart/single-instance, signed auto-update, DPAPI-encrypted API key + history.

Out of scope until asked: OpenPud data migration.

## Where to go

| You want to | Open |
|---|---|
| Change code and see what it hits | `map/CONTEXT.md`, then one card |
| Find a file, command or event | `ARCHITECTURE.md`, the named section only |
| Know why a structural choice was made | `architechture/adr/` |
| Follow a procedure | One skill in `.agents/skills/` |

## Commands

```bash
npm install
npm run tauri dev      # preferred daily loop
npm run tauri build   # NSIS under src-tauri/target/release/bundle/nsis/
npm run typecheck
```

Prefer MSVC Rust on Windows (`rustup default stable-x86_64-pc-windows-msvc`). Do **not** re-add `cdylib` to `src-tauri/Cargo.toml` — it blows MinGW debug link limits; `staticlib`+`rlib` is enough.

## Conventions

- **IPC**: Frontend talks only through `openpood`. New command → Rust handler + register in `lib.rs` + `openpood` method + types in `types.d.ts` when the shape is shared.
- **Settings**: `get_settings` redacts `apiKey` to `''` and sets `hasApiKey`. Never persist or log plaintext keys; use `crypto` helpers. `hasApiKey` is read-only from the UI.
- **Secrets**: Treat API keys, history text, and clipboard contents as sensitive. No secrets in commits, logs, notifications, or error strings sent to the UI beyond generic failure copy.
- **Windows**: Two labels — `widget` (always-on-top overlay) and `main` (dashboard, opened on demand). Capability windows list must stay in sync. A new plugin API needs a permission in `src-tauri/capabilities/default.json`.
- **Providers**: ElevenLabs is STT-only; LLM polish/translate paths must reject it (see `pipeline/llm.rs`).
- **Diff discipline**: Smallest change that finishes the request. Reuse existing modules; no new dependencies for a few lines. Match surrounding naming (snake_case Rust / camelCase TS serde).
- **Language**: User-facing strings may be Thai; code identifiers and agent docs stay English.

## Skills (load when the branch matches)

Prefer **`.agents/skills/`** (not `.claude/skills/`) as the skill root for this repo.

- **Architecture / process model / IPC isolation**: `.agents/skills/tauri-concept`, then `ARCHITECTURE.md`.
- **Why a structural choice exists / changing one**: `architechture/adr/` (see `adr/README.md`); add a new ADR, do not rewrite Accepted ones.
- **Planning windows/state/events/plugins**: `.agents/skills/tauri-app-planning` (start here for design), then `tauri` router skill.
- **Tauri implementation** (commands, windows, plugins, capabilities, config): `.agents/skills/tauri/SKILL.md`, then the matching `tauri-*` / `tauri-app-*` skill under `.agents/skills/`.
- **OpenSpec** (propose / apply / archive / explore): `.agents/skills/openspec-*`.

## Done when

- Typecheck/build path for the touched side still works (`npm run typecheck` and/or `cargo check` in `src-tauri`).
- IPC pairs stay aligned (`openpood` ↔ commands ↔ capabilities).
- No plaintext API key left in settings JSON, logs, or UI payloads.
- If you moved or renamed a line the map cites, update the card and run `python -I _tools/links.py`.
