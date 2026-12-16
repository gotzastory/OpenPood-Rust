# OpenPood (Tauri)

Voice dictation for Windows: hold a hotkey, speak, and the text is pasted at your cursor.

This is the Tauri 2 + React port of the Electron OpenPood app.

## Stack

- Frontend: React 19, TypeScript, Vite, Tailwind CSS v4, DaisyUI
- Desktop: Tauri 2 (Rust)
- Platform: Windows 10/11 (MVP)

## Develop

```bash
npm install
npm run tauri dev
```

On Windows, prefer the MSVC Rust toolchain when Visual Studio Build Tools are installed (`rustup default stable-x86_64-pc-windows-msvc`). MinGW works for release/dev after omitting `cdylib`, but MSVC avoids linker quirks.

## Build

```bash
npm run tauri build
```

Installer output is under `src-tauri/target/release/bundle/nsis/`.

## MVP features

- Dictate / Translate global hotkeys
- Floating recording widget
- Dashboard (Home, History, Dictionary, Apps with per-app profiles, Settings, Onboarding)
- STT providers: OpenRouter, OpenAI, Gemini, ElevenLabs, custom OpenAI-compatible
- Windows paste through direct Win32 calls
- Tray, autostart, single-instance, signed auto-update
- Encrypted API key (DPAPI) and history

## Out of scope (this MVP)

- OpenPud data migration
