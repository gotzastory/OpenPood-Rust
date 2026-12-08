# B1 analysis — paste / clipboard parity (F16, F17)

Phase 1 only. No implementation in this document.

Pins:

- Electron: `gotzastory/OpenPood` @ `4cc594f`. `electron/pasteText.ts` and `electron/winHost.ts` are byte-identical at `main` `9ed1ba5` (the pin in the parity plan), so this comparison holds for both.
- Rust: `gotzastory/OpenPood-Rust` @ `d824b2b` (this workspace).

Owner decisions already in force: no Electron import (B7 cut), version stays `0.1.0`.

## What “done” means

After a successful dictate or translate, the target app receives the transcript once via Ctrl+V, then the clipboard returns to what the user had copied, including HTML, RTF, and images. If the target window is unknown, the clipboard is left untouched and the notification text matches Electron. File drops and other unrestorable formats are detected and block the overwrite. The owner’s Windows checklist (`openpood-rust-windows-5min-checklist.md`) is the acceptance bar; the mapping lives in `artifacts/b1/solution-design.md`.

## Electron behaviour

### Snapshot, then one Ctrl+V, then restore

`electron/pasteText.ts` `snapshotClipboard` (lines 14–35) reads the formats Electron can round-trip:

- `text/plain`, `text/html`, `text/rtf`
- `image/png`, `image/jpeg`, `image/bmp`

Any other name exposed by `clipboard.availableFormats()` throws `unsupported clipboard format` (line 19). If the native host says the clipboard is non-empty and Electron sees no formats, it throws `unexposed clipboard format` (line 20). An empty image throws (line 29). The size check (`pasteText.ts` lines 26–34) adds `Buffer.byteLength` of plain text, HTML, and RTF, then adds the image once as `width * height * 4`. A clipboard that also holds `CF_DIB`, `CF_DIBV5`, `PNG`, and `JFIF` is still one image in that formula. Anything over `RUNTIME.maxClipboardBytes` (`src/lib/runtimeConfig.ts`, 32 MiB) throws `clipboard snapshot too large` (line 34). B1 uses that same accounting. Summing those image formats would put a 1440p snip near the cap and a 4K snip over it, and dictation would refuse to paste.

`pasteAtCursor` (lines 38–93):

1. Missing target or an hwnd that fails `^[1-9]\d*$` returns `target-unknown` immediately (line 41). The comment on line 40 states the clipboard must not be touched. Tests in `electron/pasteText.test.ts` assert `writeText` is not called.
2. Host flags: `hasFiles` or `hasUnsupported` returns `clipboard-preserved` before any write (line 50). A thrown snapshot, a sequence change between the two host reads (lines 52–53), or a failed host read (lines 54–56) does the same.
3. `clipboard.writeText(text)` (line 59) replaces the clipboard with the transcript.
4. The following host read must still be plain text equal to the transcript, with neither files nor unsupported formats (line 73). Otherwise `clipboard-preserved`.
5. Wait `clipboardSettleMs` (40) and `sendCtrlV(hwnd, sequence)` (lines 74–76).
6. `clipboard-changed` and `focus-changed` return without restoring (lines 77–78). `focus-changed` leaves the transcript on the clipboard so the user can paste it. `clipboard-changed` leaves the other app’s new copy alone: `restoreIfOwned` (lines 62–66) writes back only when the sequence is still the one this paste owns and `readText()` is still the transcript.
7. On `pasted`, wait `clipboardRestoreMs` (1000) and restore the whole snapshot with one `clipboard.write({ text, html, rtf, image })` (lines 82–83).
8. If injection was already sent and a later step throws, the result stays `pasted: true` (lines 90–92). The paste cannot be undone. If the abort happens before injection, the snapshot is restored (lines 86–88).

### Format probe (same skip list the Rust host already has)

`electron/winHost.ts` `ClipboardFlags` (lines 59–86), returned as bit flags `files=1`, `unsupported=2`, `nonempty=4`:

| Format | Treatment |
| --- | --- |
| `15` `CF_HDROP` | files. Never snapshotted. `writeBuffer('CF_HDROP')` would register a different name, and `FileNameW` is not the drop Explorer pastes (`pasteText.ts` lines 45–49). |
| `1` `CF_TEXT`, `2` `CF_BITMAP`, `7` `CF_OEMTEXT`, `8` `CF_DIB`, `9` `CF_PALETTE`, `13` `CF_UNICODETEXT`, `16` `CF_LOCALE`, `17` `CF_DIBV5` | restorable via Electron |
| `HTML Format`, `Rich Text Format`, `PNG`, `JFIF` | restorable |
| `Chromium internal source URL`, `Chromium internal source RFH token` | ignored (Chrome/Edge copies add these; losing them on restore is harmless) |
| `DataObject`, `Ole Private Data` | ignored (payload lives in the standard formats) |
| `CanIncludeInClipboardHistory`, `CanUploadToCloudClipboard` | ignored only when the DWORD hint is non-zero (line 83). A zero hint is a password-manager opt-out and counts as unsupported, so dictation does not re-enable clipboard history. |
| anything else | unsupported → do not touch the clipboard |

`OpenClipboard` failure throws `clipboard unavailable` (line 60), which `pasteAtCursor` turns into `clipboard-preserved` with no write.

### Ctrl+V

`CtrlV` (lines 96–108) sends four `INPUT` events in one `SendInput`: Ctrl down, V down, V up, Ctrl up. Virtual-key codes `VK_CONTROL = 0x11` and `VK_V = 0x56`, not characters, so a Thai Kedmanee layout still produces a paste. There is no delay between the four events and no Enter. A short injection releases the two key-ups so Ctrl cannot stick. The `paste` command (lines 132–143) checks the sequence, then the foreground hwnd. A mismatch returns `focus-changed` and does not call `SetForegroundWindow`.

### Notifications (exact strings)

`electron/main.ts` lines 563–570, after history has already been saved (lines 546–560):

| Reason | Title | Body |
| --- | --- | --- |
| `target-unknown` | `ยืนยันหน้าต่างปลายทางไม่ได้` | `ไม่พบหน้าต่างปลายทาง กรุณาคัดลอกข้อความจาก History` |
| `focus-changed` | `ยืนยันหน้าต่างปลายทางไม่ได้` | `ข้อความอยู่ใน clipboard แล้ว กด Ctrl+V เพื่อวางเอง` |
| `clipboard-preserved` | `เก็บ clipboard เดิมไว้แล้ว` | `clipboard มีไฟล์ รูปแบบพิเศษ หรือถูกเปลี่ยน กรุณาคัดลอกข้อความจาก History` |
| `paste-failed` | `วางข้อความไม่สำเร็จ` | `ข้อความอยู่ใน clipboard แล้ว กด Ctrl+V เพื่อวางเอง` |

Pipeline failures use title `ทำงานไม่สำเร็จ` and the error message as the body (lines 573–576). Empty or oversized transcripts throw `ไม่พบข้อความที่ใช้ได้จากเสียง — ลองใหม่อีกครั้ง` (line 545) before paste.

History is written before delivery so a preserved clipboard still has a copy in History.

### Tests that define the contract

`electron/pasteText.test.ts` (present on `main`; the cases below are the contract B1 has to meet):

- unknown target (`null` or hwnd `0`): no `writeText`, no `sendCtrlV`, previous text unchanged
- success: `sendCtrlV(hwnd, newSequence)` and `clipboard.write` of the previous text
- `focus-changed`: transcript left in place, no restore
- html + rtf + png restored together in one `write`
- file drop, custom format, oversized image (10000×10000), unsupported flag, native formats hidden from Electron: no write, no `sendCtrlV`
- sequence bump after injection (user copied again, even the same text): no restore
- genuinely empty clipboard (`hasFormats: false`): paste is allowed
- sequence change while snapshotting: no write
- host down before write: `clipboard-preserved`, no write
- host down after write: `paste-failed`, transcript left
- abort after write and before injection: snapshot restored

## Rust behaviour today

### Paste state machine drops the restore

`src-tauri/src/windows_host/paste.rs`:

- Unknown hwnd writes the transcript with `app.clipboard().write_text` and returns `target-unknown` (lines 30–38).
- Only `has_files` refuses the overwrite (lines 53–60). The comment says unsupported formats and empty-text formats used to abort and “left History full but nothing pasted”.
- `can_restore` is false when `has_unsupported`, or when the clipboard has formats and the text read is empty (lines 62–64). That treats an image-only or HTML-only clipboard as “do not restore”, then the code still overwrites it.
- After a successful `pasted` reply it sleeps `CLIPBOARD_RESTORE_MS` (1000) and then deliberately does not restore (lines 150–154). `can_restore` is discarded.
- `restore_clipboard` (lines 162–175) writes text only, and only when the sequence and text still match. It runs on abort and on `clipboard-changed`, not on success.
- A failed host probe still writes the transcript and returns `paste-failed` (lines 41–49 and 66–73).
- The post-write check (line 101) looks at text and `has_files`. It does not look at `has_unsupported`. Electron does (`pasteText.ts` line 73).

`MAX_CLIPBOARD_BYTES` exists (`src-tauri/src/runtime/mod.rs` line 18, 32 MiB, same as Electron) and is never read by `paste.rs`.

The Tauri clipboard plugin is text-only here (`clipboard-manager:allow-read-text` / `allow-write-text` in `src-tauri/capabilities/default.json`). `write_text` empties the clipboard and sets Unicode text, so HTML, RTF, and images are discarded on the way in and cannot be put back.

### Host probe matches Electron; injection does not

`src-tauri/src/windows_host/mod.rs` `ClipboardFlags` (lines 55–80) uses the same format ids, the same ignore names, and the same hint rule as `electron/winHost.ts` lines 59–86. Flag parsing in `get_clipboard_state` (lines 254–268) matches.

`CtrlV` (lines 89–101) matches Electron: four events, `VK_CONTROL` / `VK_V`, release on partial injection, no Enter.

The `paste` command (lines 145–161) differs. When the foreground hwnd is not the captured one, Rust calls `RestoreForeground` (lines 102–122: `AttachThreadInput`, `BringWindowToTop`, `SetForegroundWindow`) and, if that succeeds, still sends Ctrl+V. Electron returns `focus-changed` and does not inject (`electron/winHost.ts` lines 136–142).

### Target and notification

`src-tauri/src/pipeline/mod.rs` lines 56–67 take `pending_foreground`, and if that is empty, `last_foreground` from a previous dictation. `src-tauri/src/runtime/hotkeys.rs` lines 105–116 set `pending_foreground` only when capture succeeds. A failed capture leaves the previous hwnd in place, so the next dictate can paste into the previous app.

`maybe_notify_paste` (lines 146–166) uses the right title for `target-unknown` and the wrong body. It uses the `focus-changed` sentence (`ข้อความอยู่ใน clipboard แล้ว กด Ctrl+V เพื่อวางเอง`) because the code really did put the text on the clipboard.

The other three bodies match Electron.

### Paths the checklist also touches (already present, outside the clipboard bug)

- Hotkeys: `Control+Space` → `Ctrl+Space`, translate `Ctrl+Alt+T` (`hotkeys.rs` lines 46–49, `tauri_accelerator` in `runtime/mod.rs`).
- Foreground is captured on a worker before the widget event (`hotkeys.rs` lines 105–116). The widget window is created with `"focus": false` (`src-tauri/tauri.conf.json` lines 16–28).
- Tap with no speech: `isSilentRecording` (`src/runtime/recorder.ts` lines 5–7) is checked in `src/runtime/widget.ts` lines 177–182 and returns before `runTranscription`. Tests: `src/runtime/recorder.test.ts` lines 4–17.
- Network and bad key fail inside `provider_json` (`src-tauri/src/pipeline/provider.rs` lines 61–78) before `paste_at_cursor`. `run_transcription` notifies title `ทำงานไม่สำเร็จ` (`src-tauri/src/commands/transcription.rs` lines 65–68).
  - Offline: `เชื่อมต่อ Transcription API ไม่สำเร็จ — ตรวจสอบเครือข่ายแล้วลองใหม่` (`provider.rs` lines 68–69, label from `transcribe.rs` line 258).
  - HTTP 401/403: `Transcription API error (401): ตรวจสอบ API key และสิทธิ์ใช้งาน` (`provider.rs` lines 29–31 and 76–78).
  - Empty key: `ยังไม่ได้ตั้งค่า API key ในหน้า Settings` (`transcribe.rs` lines 139–142).
- Empty transcript: `ไม่พบข้อความที่ใช้ได้จากเสียง — ลองใหม่อีกครั้ง` (`pipeline/mod.rs` lines 109–111) before paste. Same sentence as Electron `main.ts` line 545.
- Per-user NSIS install (`tauri.conf.json` `installMode: currentUser`). The process is medium integrity. `SendInput` into an elevated window is blocked by UIPI; the host reports `input injection blocked`.

## Gaps (F16, F17)

| # | Electron | Rust at `d824b2b` | Checklist item |
| --- | --- | --- | --- |
| G1 | After `pasted`, wait 1000 ms and restore text, HTML, RTF, and image together if this paste still owns the clipboard | Sleeps 1000 ms and leaves the transcript (`paste.rs` 150–154). Restore writes text only, and only on the failure paths | 6, `CLIP-ORIGINAL` |
| G2 | Snapshot refuses unknown formats, unreadable images, and a size over 32 MiB, and does not write. The 32 MiB check is text + HTML + RTF byte lengths plus one `width * height * 4` for the image (`pasteText.ts` lines 26–34), not the sum of every image format | `has_unsupported` only clears `can_restore`. Size cap is unused. Image/HTML bytes are never read | 6, 6b, Chrome/Edge copy |
| G3 | `target-unknown` does not write. Body is `ไม่พบหน้าต่างปลายทาง กรุณาคัดลอกข้อความจาก History` | Writes the transcript. Body says the text is already on the clipboard (`pipeline/mod.rs` 149–152) | 6 when capture fails |
| G4 | This hotkey’s hwnd only. No hwnd means do not paste | Failed capture keeps the previous `pending_foreground`, and paste also falls back to `last_foreground` (`pipeline/mod.rs` 56–67) | 4 (wrong window) |
| G5 | Host read failure before the write preserves the clipboard | Host read failure writes the transcript and returns `paste-failed` (`paste.rs` 41–49) | 6 |
| G6 | Post-write check includes `hasUnsupported` | Post-write check includes `has_files` only (`paste.rs` 101) | 6 |
| G7 | Ctrl+V is one `SendInput` of four events, no Enter. Rust already matches this part | Same key sequence, plus `RestoreForeground` when the hwnd moved | 1–5, LINE, WARN |

G7 is a behaviour difference, and it is not the F16/F17 bug. The design keeps `RestoreForeground` so a widget focus change during speech-to-text still pastes into the window captured at key-down. Electron would return `focus-changed` and leave the transcript on the clipboard, which fails checklist items 1–5.

## What already matches and stays

- Format classification in the PowerShell host, including the Chrome/Edge ignore list from the v1.0.3 clipboard fix.
- Settle 40 ms, restore delay 1000 ms, 32 MiB cap constant (image counted once, as Electron does), virtual-key Ctrl+V, partial-injection key release.
- `focus-changed`, `clipboard-preserved`, and `paste-failed` notification copy.
- History saved before paste (`pipeline/mod.rs` lines 113–116), so a preserved clipboard can still be copied from History.
- Silence skip, Thai provider errors, and “no paste on pipeline failure”.
