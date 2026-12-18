# Architecture Overview

This is the code map and the structural rulebook for OpenPood-Rust. Humans and AI agents (Tech Lead, SWE, QA) read it before planning, changing or reviewing code. It follows the [architecture.md](https://architecture.md/) template.

- It describes the code **as it is**. Anything planned is marked **Target**.
- Why a decision was made lives in the [ADRs](architechture/adr/README.md). Agent workflow lives in [AGENTS.md](AGENTS.md). Visual design lives in [DESIGN.md](DESIGN.md).
- Update this file in the same PR that changes a module boundary, command, event, store or data flow.

## 1. Project Overview

OpenPood is a voice dictation app for Windows 10/11. The user presses a global hotkey, speaks, and the text is pasted at the cursor of the app they were using. It is a Tauri 2 + React port of the Electron OpenPood app.

| Capability | Summary |
|---|---|
| Dictate | Speech to text, optional AI polish, paste |
| Raw dictate | Speech to text without AI polish |
| Translate | Speech to text, then translation to a chosen language, paste |
| Speech engines | Cloud (OpenRouter, OpenAI, Gemini, ElevenLabs, custom OpenAI-compatible) or local models (whisper.cpp, ONNX Runtime) |
| Dashboard | Home, History, Dictionary, Apps (per-app profiles), Settings, Onboarding |
| Desktop | Tray, autostart, single instance, signed auto-update |

The app has no backend server. It runs on the user's machine and calls the chosen AI provider directly.

## 2. Project Structure

```text
OpenPood-Rust/
├── ARCHITECTURE.md             # This file
├── AGENTS.md                   # Working rules for AI agents
├── DESIGN.md                   # Visual design system
├── map/                        # System map: short cards on what a change touches (start at map/CONTEXT.md)
├── _tools/                     # links.py: checks that map links and cited lines still resolve
├── README.md
├── architechture/adr/          # Architecture Decision Records (folder name is spelled this way)
├── .agents/skills/             # Canonical agent skills, incl. verify-openpood, verify-cancel-paste
├── .github/workflows/          # ci.yml, release.yml
├── release-notes/              # One vX.Y.Z.md per release; shown in the What's New dialog
├── public/                     # Static assets
├── index.html                  # Single HTML entry for every window
├── package.json                # Frontend scripts and dependencies
├── vite.config.ts, vitest.config.ts, tsconfig.json
├── src/                        # Frontend: React + TypeScript
│   ├── app/                    # main.ts (picks the surface), shell.tsx (mounts the dashboard)
│   ├── pages/                  # home, history, dictionary, apps, settings, onboarding, dashboard
│   ├── components/             # Shared UI components
│   ├── lib/                    # Pure helpers, config, and openpood.ts (IPC facade)
│   ├── runtime/                # widget.ts, recorder.ts (audio capture)
│   ├── styles/                 # CSS per surface
│   └── types.d.ts              # Shared types, mirrored by Rust serde structs
└── src-tauri/                  # Backend: Rust + Tauri
    ├── Cargo.toml, build.rs, tauri.conf.json
    ├── capabilities/           # default.json, main-window.json (window permissions)
    ├── windows/                # Windows application manifest
    └── src/
        ├── main.rs             # Calls openpood_lib::run()
        ├── lib.rs              # Composition root: plugins, state, tray, command registration
        ├── app_state.rs        # AppState, RunSlots, WidgetState, event emitters
        ├── crypto.rs           # DPAPI encryption (OS-bound)
        ├── commands/           # Thin #[tauri::command] handlers
        ├── pipeline/           # Speech to final text, then paste
        ├── models/             # Local model catalog, downloads, inference engines
        ├── storage/            # Files on disk
        ├── runtime/            # Hotkeys, windows, updater, autostart, mic permission, limits
        └── windows_host/       # Win32 focus, clipboard, keystroke, paste (OS-bound)
```

Tests live beside the code: `*.test.ts` in `src/`, and `#[cfg(test)]` modules in Rust. There is no `platform/` folder yet; see [rule 6.1](#61-cross-platform-platform-isolation-rule).

## 3. High-Level System Diagram

```mermaid
flowchart LR
  user([User]) -->|global hotkey| hotkeys[runtime/hotkeys.rs]
  subgraph FE["Frontend (WebView2)"]
    widget["widget window<br/>runtime/widget.ts"]
    main["main window<br/>pages/*"]
    ipc["lib/openpood.ts"]
    widget --> ipc
    main --> ipc
  end
  subgraph BE["Backend (Rust)"]
    hotkeys
    commands["commands/*"]
    pipeline["pipeline/*"]
    models["models/*"]
    storage["storage/*"]
    host["windows_host/*"]
    updater["runtime/updater.rs"]
  end
  hotkeys -->|capture target window| host
  hotkeys -->|event| widget
  ipc -->|invoke| commands
  commands --> pipeline
  commands --> storage
  commands --> models
  commands --> updater
  pipeline --> models
  pipeline --> storage
  pipeline --> host
  pipeline -->|HTTPS| providers[(AI providers)]
  models -->|HTTPS| hf[(Hugging Face)]
  updater -->|HTTPS| gh[(GitHub Releases)]
  storage --> disk[(Local disk)]
  host -->|paste| target[Target app]
```

## 4. Core Components & Responsibilities

### 4.1 Frontend (`src/`)

React 19, TypeScript, Vite, Tailwind CSS v4, DaisyUI.

`src/app/main.ts` installs the IPC bridge, then picks one surface from the URL:

| Surface | Window label | Entry |
|---|---|---|
| Recording widget | `widget` (always on top, created at startup) | `mountWidget` in `src/runtime/widget.ts` |
| Dashboard | `main` (created on demand; closing hides it) | `mountShell` in `src/app/shell.tsx`, then `DashboardPage` |
| Onboarding | `main` with `?surface=onboarding` | `mountOnboarding` in `src/pages/onboarding.tsx` |

| Module | Owns |
|---|---|
| `src/lib/openpood.ts` | The only app IPC facade. Exposed as `window.openpood` by `installOpenPoodBridge` |
| `src/runtime/recorder.ts` | `MicRecorder`, silence check (`isSilentRecording`), WAV encoding (`encodeWav16kMono`) |
| `src/runtime/widget.ts` | Recording state machine and the transcription call |
| `src/pages/dashboard.tsx` | Hash routing, sidebar, theme, What's New dialog |
| `src/pages/` (others) | One screen each. `settings.tsx` covers provider, hotkeys, polish and local models |
| `src/lib/runtimeConfig.ts` | Frontend copy of shared limits (`RUNTIME`) |
| `src/lib/releaseNotes.ts` | Reads `release-notes/` for the What's New dialog |
| `src/lib/windowControls.ts` | Title-bar buttons through the Tauri window API |

Two files outside the facade touch Tauri directly: `windowControls.ts` (window API) and `AppMenu.tsx` (clipboard read for Paste). Do not add more.

### 4.2 Backend (`src-tauri/src/`)

| Module | Owns | Must not |
|---|---|---|
| `lib.rs` | Plugin setup, state creation, tray, background loops, `generate_handler!` | Hold business logic |
| `app_state.rs` | `AppState` (stores, HTTP client, recording state, target window), `RunSlots`, events to the UI | Run pipeline steps |
| `commands/` | Validate input from the UI, call a module, return a result | Hold business logic |
| `pipeline/` | Speech to text, text cleanup, polish, translate, final order of steps | Touch user files or OS APIs directly (the OpenRouter catalog cache is the one file it writes) |
| `models/` | Catalog, download and verify, load and unload, inference | Know about the UI |
| `storage/` | File formats, atomic writes, corrupt-file handling | Make network calls |
| `runtime/` | App lifecycle services and shared limits | Hold transcription logic |
| `windows_host/` | Win32 focus, clipboard, Ctrl+V, safe paste | Decide what text to paste |
| `crypto.rs` | `encrypt_api_key`, `decrypt_api_key`, `encrypt_blob`, `decrypt_blob` | Log plaintext |

**Pipeline files**

| File | Job |
|---|---|
| `pipeline/mod.rs` | Orchestrates one run: `run_transcription`, `run_post_stt`, `decide_post_process` |
| `pipeline/transcribe.rs` | Cloud speech to text and routing per provider |
| `pipeline/local_stt.rs` | Parses WAV and calls the local engine |
| `pipeline/fillers.rs`, `pipeline/text_cleanup.rs` | Filler words, Thai spacing, mai yamok, question marks |
| `pipeline/polish.rs`, `pipeline/translate.rs`, `pipeline/llm.rs` | Prompts and chat calls |
| `pipeline/provider.rs` | Shared HTTP client, timeouts, abort, response limits, error text |
| `pipeline/openrouter_models.rs`, `pipeline/openrouter_usage.rs` | OpenRouter catalog, connection test, credits |

**Local model files**

| File | Job |
|---|---|
| `models/catalog.rs` | Static `CATALOG`, checksums, licenses, `ALLOWED_DOWNLOAD_PREFIXES` |
| `models/manager.rs` | `ModelManager`: disk check, download, SHA-256 check, one loaded model at a time, idle unload |
| `models/engine.rs` | `LocalSttBackend` trait, `LocalSttDispatcher`, `WhisperEngine` (Vulkan or CPU), `OnnxEngine` (CPU) |
| `models/onnx_paxa.rs`, `models/onnx_fastconformer.rs`, `models/onnx_visai.rs` | Model-specific ONNX code |

**Runtime files**

| File | Job |
|---|---|
| `runtime/mod.rs` | Limits and timeouts, `ALLOWED_ROUTES`, `validate_api_base_url` |
| `runtime/hotkeys.rs` | Global shortcuts, Escape to cancel, target window capture |
| `runtime/window.rs` | Creates or focuses `main` |
| `runtime/widget.rs` | Widget window: puts it at its saved dock or position (checked every 2 s), decides click-through (`update_hit_test`), sends the target app category (`publish_category`), moves the widget while it is dragged and shows its context menu |
| `runtime/updater.rs` | `UpdaterManager`: schedule, download, install, What's New state |
| `runtime/autostart.rs` | Launch at startup |
| `runtime/mic_permission.rs` | Allows the microphone for the app's own origin in WebView2 |

### 4.3 IPC contract

**Commands** (36, registered in `lib.rs`):

| File in `commands/` | Commands |
|---|---|
| `settings.rs` | `get_settings`, `set_settings`, `fetch_openrouter_models`, `test_cloud_connection` |
| `transcription.rs` | `run_transcription`, `cancel_transcription`, `set_recording_state`, `report_recording_error` |
| `history.rs` | `list_history`, `history_stats`, `clear_history`, `delete_history_entry` |
| `usage.rs` | `get_usage` |
| `dictionary.rs` | `list_dictionary`, `set_dictionary`, `list_corrections`, `set_corrections` |
| `app_profiles.rs` | `list_app_profiles`, `upsert_app_profile`, `delete_app_profile` |
| `updater.rs` | `get_update_status`, `check_for_updates`, `download_update`, `install_update`, `get_whats_new`, `ack_whats_new` |
| `local_models.rs` | `list_local_models`, `download_local_model`, `cancel_local_model_download`, `delete_local_model`, `unload_local_model`, `get_local_runtime_info` |
| `window.rs` | `open_main_window`, `widget_drag_start`, `widget_drag_end`, `widget_show_menu` (the last three accept only the `widget` window) |

**Events** (backend to frontend):

| Event | Target | Meaning |
|---|---|---|
| `hotkey:toggle-recording` | `widget` | Start or stop; the payload is the mode |
| `hotkey:cancel-recording` | all | Escape was pressed |
| `nav:goto` | `main` | Open a route |
| `history:updated` | all | Reload history |
| `provider:changed` | all | Base URL or API key changed |
| `widget:changed` | all | Widget settings or a hotkey changed; listeners call `get_settings` |
| `widget:app-category` | `widget` | Kind of target app (`email`, `chat`, `code`, `docs`, `general`), sent only on change. Never the process name or window title |
| `widget:snap` | `widget` | `true` while a dragged widget is close enough to snap to a dock |
| `local-model:progress` | all | Download progress |
| `updater:status` | all | Updater state |

## 5. Data Flow & Lifecycle

### 5.1 Startup

1. `main.rs` calls `run()` in `lib.rs`, which registers plugins, including single instance. A second launch focuses the running app.
2. Setup loads `AppState`. A corrupt settings, dictionary or app-profile file is backed up and the user is told.
3. Setup starts the updater schedule and a 30-second loop that unloads idle local models.
4. Setup builds the tray, applies autostart, registers hotkeys, places the widget, starts the widget position check and allows the microphone.
5. If onboarding is not complete, the `main` window opens on `/onboarding`.

### 5.2 One dictation run

```mermaid
sequenceDiagram
  actor U as User
  participant H as runtime/hotkeys.rs
  participant W as widget.ts + recorder.ts
  participant C as commands/transcription.rs
  participant P as pipeline/mod.rs
  participant S as storage/history.rs
  participant O as windows_host/paste.rs
  U->>H: Press hotkey
  H->>H: capture_foreground() saves the target window
  H->>W: hotkey:toggle-recording (mode)
  W->>W: Record the microphone
  U->>H: Press hotkey again
  H->>W: hotkey:toggle-recording
  W->>W: Stop, silence check, encode 16 kHz mono WAV
  W->>C: run_transcription(requestId, audio, mode)
  C->>C: Validate payload, take the run slot
  C->>P: run_transcription
  P->>P: Speech to text (cloud or local)
  P->>P: Clean up, then polish, translate or skip
  P->>S: Save history (if enabled)
  P->>O: paste_at_cursor(text, target)
  O-->>P: PasteResult
  P-->>W: TranscribeResult
```

1. **Hotkey.** `runtime/hotkeys.rs` maps the shortcut to `dictate`, `dictate-raw` or `translate`. It records the target window before the widget reacts, and sends that app's category for the widget badge. The category stays until the run ends.
2. **Audio capture.** `MicRecorder` records through the browser API. Silent or too-short audio stops here. Cloud engines accept WebM if WAV encoding fails; local engines need WAV.
3. **Command.** `commands/transcription.rs` checks the ID, MIME type, duration and size. `RunSlots` allows one run at a time.
4. **Speech to text.** `settings.stt_engine` selects `transcribe_audio` (cloud) or `transcribe_local`. Dictionary words are passed as a hint where the engine supports it.
5. **Post-processing.** `run_post_stt` applies the enabled fillers and mai yamok cleanup, then Thai spacing. `decide_post_process` then picks one path:

   | Path | When | Steps | On failure |
   |---|---|---|---|
   | Translate | Mode is `translate`. A local engine also needs cloud enabled and an API key; otherwise the run fails | Corrections, then translate | Run fails; nothing is pasted |
   | Polish | Mode is `dictate`, and polish is enabled, allowed for the target app and supported by the provider | Polish, cleanup, corrections | Continue with unpolished text and set `polish_failed` |
   | Skip | Raw mode, or polish is not available | Cleanup, corrections | n/a |

6. **History, then paste.** When history is on, the entry is saved **before** the paste, so a failed paste does not lose the text. A history write error is reported but does not stop the paste.
7. **Auto-paste.** `paste_at_cursor` writes the text to the clipboard, brings the target window to the front if needed, sends Ctrl+V, then restores the old clipboard if it could be saved and nothing else changed it. If it cannot paste safely, the user gets a notification.

### 5.3 Cancel

Escape is registered only while a run is active. It sends `hotkey:cancel-recording`; the widget then calls `cancel_transcription` with the request ID. Network calls and local inference watch the same abort flag. If the paste step reports `aborted`, the saved history entry is deleted. A cancel that arrives before its run starts still counts.

### 5.4 Settings change

`set_settings` validates and saves the change, and registers the hotkeys again when they changed. If registration fails, it restores the old hotkeys. `get_settings` never returns the API key; it returns `hasApiKey`.

The `widget` object in `config.json` holds the dock, a position ratio and a monitor name, never pixels. A partial `widget` patch is merged and rejected as a whole if any value is invalid. An invalid `widget` on disk resets only itself. `runtime/widget.rs` computes the position from the target monitor's work area and scale; a missing monitor falls back to the primary one without changing the saved name.

The widget window is 380×104 and `focusable: false`, so clicking it does not take focus from the app being typed into. It is always shown; auto-hide only hides it in CSS, so `update_hit_test` makes it click-through while it is idle. With `display: always` it takes clicks, including on the clear area around the pill. A 500 ms loop updates the app badge while the widget is always visible and idle. Theme `auto` follows Windows through `prefers-color-scheme`.

Dragging (handle or pill, unless locked) runs in Rust, because a native window drag would take the focus. `widget_drag_start` starts one task that moves the window with the cursor every 16 ms and owns the drag until it ends; `widget_drag_end` only tells it the button is up. It then saves once: the dock within 36 logical px when snap is on, otherwise `custom` with a ratio, plus the current monitor. `place` does nothing during a drag. Travel under 4 px, a lost cursor or no release within 30 s saves nothing.

Right click opens a native menu (badges, lock, reset to bottom center) while no run is active, and the record hotkeys do nothing until it closes. Windows has to activate the widget to show the menu, so the previous foreground window is captured first and restored afterwards. Drag and menu save through `apply_settings`, the same path as `set_settings`.

The widget card on the Settings page saves each control at once, sending only that field, and reloads on `widget:changed`. It is kept out of the page's form, whose save button would write an old position back.

### 5.5 Update

`UpdaterManager` checks after startup, every two hours, after wake from sleep, and on request. Download and install need a user action. Install is refused while a recording or transcription is active. After an update the dashboard opens and shows What's New once.

## 6. Architectural Principles & Invariants

**BLOCK** means a PR that breaks the rule must not merge. **WARN** means fix it or explain it in the PR.

### 6.1 Cross-Platform `platform/` Isolation Rule

> **Rule.** Code bound directly to an OS (Win32 APIs, auto-paste, global hotkeys, window focus, OS permissions) must sit behind a platform trait or adapter. Core logic (`pipeline/`, `storage/`, `runtime/` and the UI) must not depend on an OS directly.

**Status: Target.** `src-tauri/src/platform/` does not exist yet. The first PR that needs it creates it.

```text
src-tauri/src/platform/
├── mod.rs        # OS-neutral types and functions; selects the OS file with cfg
├── windows.rs    # Win32, DPAPI, WebView2
├── macos.rs      # Future
└── linux.rs      # Future
```

How to apply it:

1. **New code (BLOCK).** New direct OS calls, `use windows::…` imports and OS `cfg` branches go in `platform/`, not in core modules.
2. **Existing code (WARN).** Move OS-bound code when a task already changes it. Do not start a whole-project rewrite. A small bug fix may stay in place if the PR names the follow-up.
3. **Separate moves from behavior (BLOCK).** Use one commit or PR to move code unchanged and another to change behavior.
4. **Neutral boundary (BLOCK).** `platform/mod.rs` must not expose Win32 types. Core code calls `platform::…`, never `platform::windows::…`.
5. **Keep it simple (WARN).** A `cfg`-selected module with the same functions on each OS is a valid adapter. `crypto.rs` and `windows_host/mod.rs` already use this pattern. Add a trait only when two implementations must exist at once or a test needs a fake.
6. **Fail safely (BLOCK).** An unsupported OS returns an error or "not available". It never pretends that a paste or encryption worked.
7. **Plugins count as adapters.** Cross-platform Tauri plugins (global shortcut, autostart, notification, clipboard text, updater) may stay in `runtime/`. Raw OS calls around them may not.

Migration map:

| Today | OS dependency | Core code that uses it | Target |
|---|---|---|---|
| `windows_host/mod.rs` | Window focus, clipboard, keystrokes | `app_state.rs`, `runtime/hotkeys.rs` | `platform/windows.rs`, with neutral types in `platform/mod.rs` |
| `windows_host/paste.rs` | Paste flow on top of the above | `pipeline/mod.rs` | Call through `platform/` |
| `crypto.rs` | DPAPI | `storage/settings.rs`, `storage/history.rs` | Move the `imp` module; keep the public helpers |
| `runtime/mic_permission.rs` | WebView2 permission API | `lib.rs`, `runtime/window.rs` | Move the native part; keep the origin checks |
| `models/manager.rs` (`available_disk_bytes`) | `GetDiskFreeSpaceExW` | Same file | Move the function |
| `runtime/hotkeys.rs` | None directly; uses the Tauri plugin | `lib.rs`, `commands/` | Stays; only its `capture_foreground` call moves to `platform/` |

`windows_host/mod.rs` also imports `normalize_process_name` from `storage/app_profiles.rs`. An adapter must not depend on storage, so fix this when the module moves.

### 6.2 Boundaries

- **BLOCK: one IPC facade.** Pages and components use `window.openpood`. A new command needs four matching parts: the Rust handler, registration in `lib.rs`, an `openpood.ts` method, and types in `types.d.ts`. See [ADR 0001](architechture/adr/0001-brownfield-ipc-typeless.md).
- **BLOCK: least privilege.** A new plugin or window API used by the frontend needs a permission in `capabilities/`, only for the window that needs it.
- **WARN: thin commands.** Handlers validate and delegate.
- **WARN: one source for limits.** Limits live in `runtime/mod.rs`. Change `src/lib/runtimeConfig.ts` in the same PR when the value exists in both.

### 6.3 Pipeline

- **BLOCK: one run at a time**, each with its own request ID and abort flag.
- **BLOCK: every slow step can be cancelled.** Provider calls go through `provider.rs`, which also applies timeouts and size limits.
- **BLOCK: history before paste.** A run cancelled before the keystroke leaves no history entry.
- **BLOCK: polish never loses the user's words.** If polish fails, use the unpolished text.
- **BLOCK: raw mode never calls the chat model.**
- **BLOCK: ElevenLabs is speech to text only.** Polish is skipped and translate is rejected.

### 6.4 Paste

- **BLOCK: paste only into the captured window.** If the target is unknown or cannot be brought to the front, do not send keystrokes.
- **BLOCK: never overwrite files on the clipboard.**
- **BLOCK: restore the clipboard only while it still holds our text.**

### 6.5 Data and secrets

- **BLOCK: no plaintext API key** on disk, in logs, in notifications or in data sent to the UI.
- **BLOCK: history text and clipboard content are private.** Do not log them.
- **BLOCK: user files are written with `write_atomic`.** Model downloads do their own temporary file and rename.
- **BLOCK: never overwrite a file that could not be read.** Back it up or stop saving.
- **BLOCK: never read or write the Electron app's folder** (`%APPDATA%\OpenPood`).
- **BLOCK: model downloads** must match the allowlist and the SHA-256 in the catalog.

### 6.6 Change control

- **BLOCK: structural changes need an ADR.** Add a new one and mark the old one superseded; do not rewrite accepted ADRs.
- **BLOCK: do not add `cdylib`** to `Cargo.toml`. See [ADR 0004](architechture/adr/0004-omit-cdylib.md).
- **BLOCK: version numbers, tags and releases change only in an approved release task.**
- **WARN: smallest change that solves the task.** No new dependency for a few lines of code.

## 7. Data Stores

All data is local. There is no database.

| Data | Location | Format | If the file is corrupt |
|---|---|---|---|
| Settings | `%APPDATA%\com.openpood.desktop\config.json` | JSON; API key encrypted with DPAPI | Backed up, defaults loaded |
| History | `history.json` in the same folder | DPAPI-encrypted; at most 500 entries or 4 MiB | Kept; saving stops until the user resets it |
| Dictionary | `dictionary.json` in the same folder | JSON | Backed up, empty dictionary loaded |
| App profiles | `app-profiles.json` in the same folder | JSON | Backed up, defaults loaded |
| Updater state | `updater-state.json` in the same folder | JSON | Not user content |
| OpenRouter catalog | `openrouter-catalog.json` in the same folder | JSON cache | Ignored and fetched again |
| Local models | `%LOCALAPPDATA%\com.openpood.desktop\models\` | `.bin` files or one folder per model | User deletes and downloads again |
| Theme, sidebar | WebView `localStorage` | Strings | Defaults |

The folder name comes from `APP_IDENTIFIER` in `storage/mod.rs`. It must match `identifier` in `tauri.conf.json`; a test checks this.

## 8. External Integrations

| Service | Purpose | Code |
|---|---|---|
| OpenRouter | Speech to text, chat, catalog, credits | `transcribe.rs`, `llm.rs`, `openrouter_models.rs`, `openrouter_usage.rs` |
| OpenAI or a compatible API | Speech to text, chat | `transcribe.rs`, `llm.rs` |
| Google Gemini | Speech to text, chat | `transcribe.rs`, `llm.rs` |
| ElevenLabs | Speech to text only | `transcribe.rs` |
| Hugging Face | Local model downloads | `models/catalog.rs`, `models/manager.rs` |
| GitHub Releases | Signed app updates | `runtime/updater.rs`, `tauri.conf.json` |

Users bring their own API key. With a local engine, speech to text stays on the device; polish and translate still use the cloud when enabled.

## 9. Deployment & Infrastructure

- **Package:** NSIS and MSI installers for Windows, built by Tauri.
- **CI** (`.github/workflows/ci.yml`): runs on pull requests and pushes to `master`. It runs type check, frontend tests, frontend build and Rust tests.
- **Release** (`.github/workflows/release.yml`): runs on a `v*` tag or a manual start. It publishes a **real** release, so never use it as a test.
- **Updates:** the app reads `latest.json` from the latest GitHub release and checks the signature with the public key in `tauri.conf.json`.

## 10. Security Considerations

- **Secrets:** the API key and history are encrypted with Windows DPAPI for the current user. See [ADR 0003](architechture/adr/0003-dpapi-api-key.md).
- **Network:** provider URLs must use HTTPS. Plain HTTP is allowed only for loopback addresses. The shared HTTP client does not follow redirects.
- **IPC:** treat UI input as untrusted. The backend checks the audio payload, settings values and provider URLs itself.
- **Permissions:** window permissions are split between `default.json` and `main-window.json`. Only the app's own origin gets the microphone automatically.
- **Known gap:** `csp` is `null` in `tauri.conf.json`, so no Content Security Policy is set. Do not load remote content in app windows.

## 11. Development & Testing

| Goal | Command |
|---|---|
| Install | `npm install` |
| Run the app | `npm run tauri dev` |
| Type check | `npm run typecheck` |
| Frontend tests | `npm test` |
| Frontend build | `npm run build` |
| Rust tests, as in CI | `cargo test --locked --no-default-features` in `src-tauri/` |

- The default Cargo feature `local-vulkan` needs the Vulkan SDK. CI turns it off.
- Prefer the MSVC Rust toolchain.
- `.agents/skills/verify-openpood/SKILL.md` drives the real dashboard. It moves user data aside first, so read it before use.
- Automated tests do not cover a live microphone, hotkeys or pasting into another app. Check those by hand when a change touches them.

Where to start:

| Task | Open first |
|---|---|
| Add or change a command | `src/lib/openpood.ts`, the matching file in `commands/`, `lib.rs` |
| Change the order of processing | `pipeline/mod.rs` |
| Add a cloud provider | `pipeline/transcribe.rs`, `pipeline/llm.rs`, `src/lib/transcriptionModels.ts` |
| Add a local model | `models/catalog.rs`, `models/engine.rs` |
| Add a setting | `storage/settings.rs`, `src/types.d.ts`, `src/pages/settings.tsx` |
| Fix paste or focus | `windows_host/paste.rs`, `windows_host/mod.rs`, rule 6.1 |

## 12. Future Considerations

- Move OS-bound code to `platform/` step by step (rule 6.1). macOS and Linux are not supported today; non-Windows branches are stubs.
- Record the `platform/` rule in a new ADR.
- Supersede [ADR 0005](architechture/adr/0005-updater-deferred.md). It says the updater is deferred, but the updater is live.
- Set a Content Security Policy.

## 13. Glossary

| Term | Meaning |
|---|---|
| STT | Speech to text |
| Polish | Optional AI rewrite that cleans up dictated text |
| Raw dictate | Dictation that never uses AI polish |
| Mai yamok | The Thai repetition mark (ๆ) |
| Widget | The small always-on-top recording window |
| Target window | The window that was in front when the hotkey was pressed |
| App profile | Polish settings for one target app |
| DPAPI | Windows Data Protection API |
| ADR | Architecture Decision Record |

## 14. Project Identification

- **Project:** OpenPood (Tauri)
- **Repository:** https://github.com/gotzastory/OpenPood-Rust
- **App identifier:** `com.openpood.desktop`
- **Verified against:** `master` at `9c36dc4` (after PR #20)
- **Last updated:** 2026-12-16
