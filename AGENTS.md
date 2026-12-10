# OpenPood

Windows voice dictation: hold a hotkey, speak, text pastes at the cursor. Tauri 2 + React port of the Electron OpenPood app. **Windows 10/11 only** for this MVP.

## Product boundary

In scope: dictate/translate hotkeys, floating widget, dashboard (Home, History, Dictionary, Settings, Onboarding), STT providers (OpenRouter, OpenAI, Gemini, ElevenLabs, custom OpenAI-compatible), Win32 paste host, tray/autostart/single-instance, DPAPI-encrypted API key + history.

Out of scope until asked: auto-updater (frontend stubs in `src/lib/typeless.ts` are intentional no-ops), app profiles page, OpenPud data migration.

## Layout

| Path | Role |
|------|------|
| `architechture/ARCHITECTURE.md` | System architecture map ([architecture.md](https://architecture.md/) template) |
| `architechture/adr/NNNN-*.md` | ADRs — why a structural choice was made; add one when that choice changes |
| `src/` | React 19 + TypeScript + Vite + Tailwind v4 + DaisyUI |
| `src/lib/typeless.ts` | Sole frontend IPC façade — add/change invokes here first |
| `src/types.d.ts` | Shared TS types mirrored by Rust serde shapes |
| `src-tauri/src/commands/` | `#[tauri::command]` handlers |
| `src-tauri/src/pipeline/` | STT → fillers → polish/translate → paste |
| `src-tauri/src/runtime/` | Hotkeys, windows, autostart |
| `src-tauri/src/storage/` | Settings, history, dictionary persistence |
| `src-tauri/src/windows_host/` | Win32 paste (direct calls, ADR 0006) |
| `src-tauri/src/crypto.rs` | DPAPI encrypt/decrypt for API keys |
| `src-tauri/capabilities/default.json` | Capability ACL — new plugin APIs need a permission here |
| `.agents/skills/` | Canonical Tauri (+ OpenSpec) skills for this repo |

## Commands

```bash
npm install
npm run tauri dev      # preferred daily loop
npm run tauri build   # NSIS under src-tauri/target/release/bundle/nsis/
npm run typecheck
```

Prefer MSVC Rust on Windows (`rustup default stable-x86_64-pc-windows-msvc`). Do **not** re-add `cdylib` to `src-tauri/Cargo.toml` — it blows MinGW debug link limits; `staticlib`+`rlib` is enough.

## Conventions

- **IPC**: Frontend talks only through `typeless`. New command → Rust handler + register in `lib.rs` + `typeless` method + types in `types.d.ts` when the shape is shared.
- **Settings**: `get_settings` redacts `apiKey` to `''` and sets `hasApiKey`. Never persist or log plaintext keys; use `crypto` helpers. `hasApiKey` is read-only from the UI.
- **Secrets**: Treat API keys, history text, and clipboard contents as sensitive. No secrets in commits, logs, notifications, or error strings sent to the UI beyond generic failure copy.
- **Windows**: Two labels — `widget` (always-on-top overlay) and `main` (dashboard, opened on demand). Capability windows list must stay in sync.
- **Providers**: ElevenLabs is STT-only; LLM polish/translate paths must reject it (see `pipeline/llm.rs`).
- **Diff discipline**: Smallest change that finishes the request. Reuse existing modules; no new dependencies for a few lines. Match surrounding naming (snake_case Rust / camelCase TS serde).
- **Language**: User-facing strings may be Thai; code identifiers and agent docs stay English.

## Skills (load when the branch matches)

Prefer **`.agents/skills/`** (not `.claude/skills/`) as the skill root for this repo.

- **Architecture / process model / IPC isolation**: `.agents/skills/tauri-concept`, then `architechture/ARCHITECTURE.md`.
- **Why a structural choice exists / changing one**: `architechture/adr/` (see `adr/README.md`); add a new ADR, do not rewrite Accepted ones.
- **Planning windows/state/events/plugins**: `.agents/skills/tauri-app-planning` (start here for design), then `tauri` router skill.
- **Tauri implementation** (commands, windows, plugins, capabilities, config): `.agents/skills/tauri/SKILL.md`, then the matching `tauri-*` / `tauri-app-*` skill under `.agents/skills/`.
- **OpenSpec** (propose / apply / archive / explore): `.agents/skills/openspec-*`.

## Done when

- Typecheck/build path for the touched side still works (`npm run typecheck` and/or `cargo check` in `src-tauri`).
- IPC pairs stay aligned (`typeless` ↔ commands ↔ capabilities).
- No plaintext API key left in settings JSON, logs, or UI payloads.
