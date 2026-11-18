# Architecture Overview

Living map for agents: how OpenPood is structured, where work lands, and which boundaries matter. Update this when the layout or major flows change. Template: [architecture.md](https://architecture.md/).

## 1. Project Structure

```
[OpenPood-Rust]/
├── src/                         # React WebView UI
│   ├── app/                     # App shell / routing
│   ├── components/              # Shared UI
│   ├── pages/                   # Dashboard pages (home, history, dictionary, settings, onboarding, …)
│   ├── runtime/                 # Mic recorder, widget UI runtime
│   ├── lib/                     # Helpers + typeless IPC façade
│   ├── styles/                  # Tailwind / DaisyUI
│   └── types.d.ts               # Shared TS types (mirror Rust serde shapes)
├── src-tauri/                   # Tauri 2 Rust core
│   ├── src/
│   │   ├── commands/            # #[tauri::command] IPC handlers
│   │   ├── pipeline/            # STT → fillers → polish/translate → paste
│   │   ├── runtime/             # Hotkeys, windows, autostart
│   │   ├── storage/             # config / history / dictionary JSON
│   │   ├── windows_host/        # Win32 paste + foreground window
│   │   ├── app_state.rs         # Managed shared state
│   │   ├── crypto.rs            # DPAPI for API key
│   │   ├── lib.rs               # App bootstrap, tray, invoke_handler
│   │   └── main.rs
│   ├── capabilities/            # Tauri v2 ACL (default.json)
│   └── tauri.conf.json
├── architechture/
│   ├── ARCHITECTURE.md          # This system map
│   └── adr/                     # Numbered ADRs (why we chose X)
├── .agents/skills/              # Canonical Tauri + OpenSpec skills
├── AGENTS.md                    # Always-on agent rules + pointers
├── README.md
└── package.json
```

## 2. High-Level System Diagram

```
[User]
   │ hold hotkey / speak / paste target app
   ▼
[Widget WebView] ──invoke/events──► [Rust core / AppState]
   │ mic capture (browser)              │
   │                                    ├─► [STT provider HTTP]  (OpenRouter / OpenAI / Gemini / ElevenLabs / custom)
   │                                    ├─► [LLM HTTP]           (polish / translate; not ElevenLabs)
   │                                    ├─► [DPAPI + JSON files] (settings, history, dictionary)
   │                                    └─► [WinHost PowerShell] (clipboard + paste into foreground HWND)
   │
[Main WebView] ──typeless──► same Rust core (dashboard CRUD, settings, open window)
   │
[Tray / single-instance / global-shortcut / autostart plugins]
```

Architectural boundaries:

- **WebView**: UI + audio capture only.
- **Rust core**: secrets, network to AI providers, OS integration, persistence.
- **IPC**: brownfield commands/events via `src/lib/typeless.ts` (not Isolation pattern).

## 3. Core Components

### 3.1. Frontend

**Name:** OpenPood WebView UI (`widget` + `main`)

**Description:** Floating recording widget and dashboard (Home, History, Dictionary, Settings, Onboarding). Captures microphone audio in the browser, then hands bytes to Rust for transcription. All backend calls go through `typeless`.

**Technologies:** React 19, TypeScript, Vite, Tailwind CSS v4, DaisyUI, `@tauri-apps/api` v2

**Deployment:** Bundled into the Tauri desktop app (`frontendDist` → NSIS installer). Not a separate web deploy.

### 3.2. Backend Services

#### 3.2.1. Tauri Rust core

**Name:** `openpood` / `openpood_lib`

**Description:** Process host: registers hotkeys, tray, windows; runs the dictate/translate pipeline; stores settings/history/dictionary; pastes text into the user’s focused app.

**Technologies:** Rust 2021, Tauri 2, Tokio, reqwest, serde, parking_lot, Windows DPAPI (`windows` crate)

**Deployment:** Local Windows desktop binary via `npm run tauri build` (NSIS, current-user install).

#### 3.2.2. Transcription pipeline

**Name:** `pipeline/`

**Description:** `run_transcription`: STT → optional filler strip / Thai spacing → dictionary corrections → optional polish or translate → paste → optional history. Abort via atomic flag; may leave text on clipboard if foreground window changed (`pasted: false`).

**Technologies:** reqwest multipart/JSON to provider APIs; provider detection from settings (`api_base_url` / model).

#### 3.2.3. Windows host

**Name:** `windows_host/`

**Description:** Resolves foreground window and performs paste through a PowerShell Win32 host so text lands at the user’s cursor outside the app.

**Technologies:** PowerShell + Win32; warmed on `AppState` startup.

## 4. Data Stores

### 4.1. Local JSON under app data

**Name:** OpenPood store directory (`dirs::data_dir()` + app folder)

**Type:** JSON files on disk

**Purpose:** Durable settings, history, and dictionary without a database for MVP.

**Key files:**

- `config.json` — settings; API key field encrypted (DPAPI blob as base64)
- `history.json` — past transcripts / stats inputs
- `dictionary.json` — bias words + correction rules

### 4.2. In-memory AppState

**Name:** `AppState` (Tauri `manage`)

**Type:** Process memory (Arc stores, mutexes, atomics)

**Purpose:** Live settings/history/dictionary handles, HTTP client, recording/widget state, transcription abort, pending/last foreground window for paste targeting.

## 5. External Integrations / APIs

| Service | Purpose | Integration |
|---------|---------|-------------|
| OpenRouter / OpenAI-compatible | STT + chat polish/translate | REST (`reqwest`), Bearer token |
| OpenAI | STT + chat | REST |
| Google Gemini | STT + chat | REST (`x-goog-api-key`) |
| ElevenLabs | STT only | REST (`xi-api-key`); LLM paths reject |
| Custom OpenAI-compatible base URL | Same as OpenAI shape | REST |

OS integrations (not HTTP APIs): global shortcuts, tray, notifications, clipboard, autostart, single-instance, Win32 paste.

## 6. Deployment & Infrastructure

**Cloud Provider:** None for the app itself (local desktop). AI inference is bring-your-own API keys against provider clouds.

**Key Services Used:** User-chosen STT/LLM providers only.

**CI/CD Pipeline:** Not defined in-repo for MVP (no required Actions layout yet).

**Monitoring & Logging:** Desktop notifications on failure (`notify_failure`); no centralized APM.

**Packaging:** `npm run tauri build` → `src-tauri/target/release/bundle/nsis/`. Prefer MSVC Rust toolchain on Windows. Crate types are `staticlib` + `rlib` only (no `cdylib` — MinGW debug link limits).

## 7. Security Considerations

**Authentication:** User-supplied API keys to AI providers (not end-user login).

**Authorization:** Tauri v2 capabilities ACL (`capabilities/default.json`) scoped to windows `widget` and `main`; grant new plugin permissions explicitly.

**Data Encryption:**

- At rest: API key via Windows DPAPI (`crypto.rs`); not Stronghold (Windows-only MVP).
- In IPC: `get_settings` redacts `apiKey` to `''` and exposes `hasApiKey`.
- In transit: HTTPS to providers (`reqwest` rustls).

**Key practices:** Never log or commit plaintext keys, history dumps, or clipboard contents; keep command surface thin for paste/hotkey privilege.

## 8. Development & Testing Environment

**Local setup:**

```bash
npm install
npm run tauri dev
```

See `README.md`. Typecheck: `npm run typecheck`. Rust check: `cargo check` in `src-tauri`.

**Testing Frameworks:** No first-class unit/E2E suite in MVP yet; verify via `tauri dev` dictate/translate paths.

**Code Quality Tools:** TypeScript (`tsc`); Rust compiler / Clippy as used locally.

**Agent skills:** Prefer `.agents/skills/` — start with `tauri` / `tauri-concept` / `tauri-app-planning` for Tauri work; OpenSpec skills for planned changes. Rules: `AGENTS.md`.

## 9. Future Considerations / Roadmap

- Auto-updater (frontend stubs in `typeless` are intentional no-ops).
- App profiles page.
- OpenPud data migration.
- Possible Stronghold or cross-platform secret store if leaving Windows-only.
- Formal tests for pipeline and IPC pairs.

## 10. Project Identification

**Project Name:** OpenPood (Tauri)

**Repository URL:** https://github.com/gotzastory/OpenPood-Rust.git

**Primary Contact/Team:** Gotzastory

**Date of Last Update:** 2026-11-18

## 11. Glossary / Acronyms

| Term | Meaning |
|------|---------|
| STT | Speech-to-text |
| DPAPI | Windows Data Protection API (per-user secret protect) |
| `typeless` | Frontend IPC façade (`src/lib/typeless.ts`) |
| Widget | Always-on-top recording overlay window (`label: widget`) |
| Main | Dashboard window (`label: main`); close hides, does not quit |
| Brownfield IPC | Default Tauri command/event bridge (vs Isolation pattern) |
| Pipeline | Rust path from audio bytes to pasted/translated text |
| Capability | Tauri v2 permission grant for a window/webview |
| ADR | Architecture Decision Record — why we chose X (see `adr/README.md`) |

## 12. Architecture Decision Records

Decisions kept for development history — one file per choice so we remember what we did and why. Index: [adr/README.md](adr/README.md).

| ID | Decision |
|----|----------|
| [0001](adr/0001-brownfield-ipc-typeless.md) | Brownfield IPC via `typeless` |
| [0002](adr/0002-multi-window-widget-main.md) | Multi-window widget + `main` |
| [0003](adr/0003-dpapi-api-key.md) | DPAPI for API keys |
| [0004](adr/0004-omit-cdylib.md) | Omit `cdylib` |
| [0005](adr/0005-updater-deferred.md) | Updater deferred |

When a structural choice changes, add `adr/NNNN-….md` and link it here. Do not silently edit an Accepted ADR — mark Superseded and point at the replacement.
