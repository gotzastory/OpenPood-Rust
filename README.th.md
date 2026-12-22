# OpenPood Rust Edition

โปรแกรมพิมพ์ด้วยเสียงฟรีและ Open-Source สำหรับ Windows 10/11 กด Ctrl+Space พูดภาษาไทย
หรืออังกฤษ แล้วข้อความจะถูกวางตรง cursor

[ดาวน์โหลด](https://github.com/gotzastory/OpenPood-Rust/releases/latest) ·
[เว็บไซต์](https://openpood-rust.vercel.app/) · [English](README.md)

## ความสามารถ

- ถอดเสียงผ่าน Cloud ด้วย API key ของคุณเอง: OpenRouter, OpenAI, Gemini,
  ElevenLabs หรือ endpoint แบบ OpenAI-compatible
- ถอดเสียงในเครื่องด้วยโมเดลที่ดาวน์โหลดเพิ่มได้ 9 ตัว รวมโมเดลที่เน้นภาษาไทย 6 ตัว
- มี AI Polish และการแปลภาษาเป็นตัวเลือกเสริม (ใช้ Cloud และต้องมี API key โดย AI Polish ปิดเป็นค่าเริ่มต้น)
- โปรไฟล์รายแอปและพจนานุกรมคำเฉพาะ
- API key เข้ารหัสด้วย Windows DPAPI และเก็บประวัติแบบเข้ารหัสไว้ในเครื่อง

## ข้อควรรู้

- รองรับ Windows 10/11 x64 เท่านั้น และใช้สำหรับพิมพ์ด้วยเสียงจากไมโครโฟน ไม่ใช่ถอดไฟล์เสียง
- ค่าเริ่มต้นคือ Cloud ถ้าต้องการถอดเสียงแบบ Offline ให้ดาวน์โหลดโมเดล เลือกเครื่องยนต์ในเครื่อง
  และปิด Cloud API ในหน้าตั้งค่า เมื่อปิดแล้วจะใช้ AI Polish และการแปลภาษาไม่ได้
- ตัวติดตั้งยังไม่มี Windows code signing จึงอาจขึ้นคำเตือน SmartScreen ให้ดาวน์โหลดจาก GitHub Releases ของโปรเจกต์เท่านั้น
- ตัวแอปใช้งานฟรี แต่ผู้ให้บริการ API อาจคิดค่าใช้งานตามปริมาณ

## โมเดลในเครื่อง

โมเดลจะถูกดาวน์โหลดแยกจาก Hugging Face ภายในแอป (ไม่ได้มากับตัวติดตั้ง)

| โมเดล | Engine | ขนาด | ภาษา | License |
| --- | --- | --- | --- | --- |
| Typhoon ASR Edge (INT8) | ONNX (FastConformer) | 44 MB | ไทย | CC-BY-SA-4.0 (SCB 10X Typhoon / PyThaiNLP) |
| Paxa PoopeyASR 50M (INT8) | ONNX (Paxa) | 57 MB | ไทย, อังกฤษ | CC-BY-SA-4.0 (Paxa Labs / PyThaiNLP) |
| OpenThai2.1 ASR Edge | ONNX (FastConformer) | 141 MB | ไทย | OpenThai Community 1.0 (ฟรีสำหรับองค์กรรายได้ไม่เกิน $10M/ปี) |
| Typhoon Whisper Turbo (Q5_0) | Whisper GGML | 574 MB | ไทย | Apache-2.0 (SCB 10X Typhoon / JoaoZaokk) |
| Distill Whisper TH Large v3 (Q8_0) | Whisper GGML | 874 MB | ไทย | MIT (Biodatlab / ohmeet-com) |
| VISAI OpenSpeech (Flash CTC) | ONNX (VISAI) | ~1.06 GB | ไทย, อังกฤษ, จีน | CC-BY-SA-4.0 (VISAI OpenSpeech by VISAI AI) |
| Whisper Small (Q5_1) | Whisper GGML | 190 MB | หลายภาษา | MIT |
| Whisper Large v3 Turbo (Q5_0) *(ค่าเริ่มต้น)* | Whisper GGML | 574 MB | หลายภาษา | MIT |
| Whisper Large v3 Turbo (Q8_0) | Whisper GGML | 874 MB | หลายภาษา | MIT |

## Stack

- Frontend: React 19, TypeScript, Vite, Tailwind CSS v4, DaisyUI
- Desktop: Tauri 2 (Rust)
- Platform: Windows 10/11

## การพัฒนา

```bash
npm install
npm run tauri dev
```

บน Windows แนะนำให้ใช้ toolchain MSVC ของ Rust เมื่อติดตั้ง Visual Studio Build Tools แล้ว (`rustup default stable-x86_64-pc-windows-msvc`) MinGW ใช้ได้สำหรับ release/dev หลังนำ `cdylib` ออก แต่ MSVC ช่วยเลี่ยงปัญหา linker

## การ Build

```bash
npm run tauri build
```

ไฟล์ตัวติดตั้งจะอยู่ที่ `src-tauri/target/release/bundle/nsis/`

## License

[MIT](LICENSE) โดยโมเดลที่ดาวน์โหลดแยกแต่ละตัวใช้สัญญาอนุญาตตามตารางด้านบน
