# OpenPood Rust Edition

Free, open-source voice typing for Windows 10/11. Press Ctrl+Space, speak Thai
or English, and the text is pasted at your cursor.

[Download](https://github.com/gotzastory/OpenPood-Rust/releases/latest) ·
[Website](https://openpood-rust.vercel.app/) · [ภาษาไทย](README.th.md)

## Features

- Cloud speech-to-text with your own API key: OpenRouter, OpenAI, Gemini,
  ElevenLabs, or a custom OpenAI-compatible endpoint
- Local speech-to-text with 9 downloadable models, including 6 Thai-focused models
- Optional AI Polish and translation (cloud, API key required; AI Polish is off by default)
- Per-app profiles and a custom dictionary
- API key encrypted with Windows DPAPI; encrypted history stored on your device

## Good to know

- Windows 10/11 x64 only. Microphone dictation only, not audio file transcription.
- Cloud is the default engine. For offline transcription, download a model, select
  the local engine, and turn off Cloud API. AI Polish and translation are then unavailable.
- The installer is not code-signed yet, so Windows SmartScreen may show a warning.
- The app is free. Your API provider may charge for usage.

## Local models

Models are downloaded separately from Hugging Face inside the app (not bundled with the installer).

| Model | Engine | Size | Languages | License |
| --- | --- | --- | --- | --- |
| Typhoon ASR Edge (INT8) | ONNX (FastConformer) | 44 MB | Thai | CC-BY-SA-4.0 (SCB 10X Typhoon / PyThaiNLP) |
| Paxa PoopeyASR 50M (INT8) | ONNX (Paxa) | 57 MB | Thai, English | CC-BY-SA-4.0 (Paxa Labs / PyThaiNLP) |
| OpenThai2.1 ASR Edge | ONNX (FastConformer) | 141 MB | Thai | OpenThai Community 1.0 (free for orgs < $10M/yr) |
| Typhoon Whisper Turbo (Q5_0) | Whisper GGML | 574 MB | Thai | Apache-2.0 (SCB 10X Typhoon / JoaoZaokk) |
| Distill Whisper TH Large v3 (Q8_0) | Whisper GGML | 874 MB | Thai | MIT (Biodatlab / ohmeet-com) |
| VISAI OpenSpeech (Flash CTC) | ONNX (VISAI) | ~1.06 GB | Thai, English, Chinese | CC-BY-SA-4.0 (VISAI OpenSpeech by VISAI AI) |
| Whisper Small (Q5_1) | Whisper GGML | 190 MB | Multilingual | MIT |
| Whisper Large v3 Turbo (Q5_0) *(default)* | Whisper GGML | 574 MB | Multilingual | MIT |
| Whisper Large v3 Turbo (Q8_0) | Whisper GGML | 874 MB | Multilingual | MIT |

## Stack

- Frontend: React 19, TypeScript, Vite, Tailwind CSS v4, DaisyUI
- Desktop: Tauri 2 (Rust)
- Platform: Windows 10/11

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

## License

[MIT](LICENSE). Individual downloadable speech models carry their own licenses listed in the table above.
