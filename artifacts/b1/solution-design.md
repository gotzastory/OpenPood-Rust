# B1 solution design — paste / clipboard parity (F16, F17)

Phase 1. Implementation waits for the owner to approve this design. No version change (`0.1.0` stays). No Electron data import.

Acceptance is the owner checklist at `/cursor/stores/bot/openpood-rust/openpood-rust-windows-5min-checklist.md`. Every box is mapped in [Checklist](#checklist) below. Hotkeys stay the defaults: dictate `Ctrl+Space` (`Control+Space` in settings), translate `Ctrl+Alt+T`. The spoken sentence is `ทดสอบ OpenPood หนึ่ง สอง สาม`.

## Decision

The paste path keeps the PowerShell host for format flags and for `SendInput`. Snapshot and restore move into the Rust process with `windows` 0.61 (`windows-rs`), which is already the DPAPI dependency (`src-tauri/Cargo.toml` lines 39–44).

`clipboard-win` can set `CF_UNICODETEXT` and `CF_BITMAP`, and it retries `OpenClipboard`. It has no CF_HTML header support and no `CF_DIB` / `PNG` / `JFIF` round-trip. A Chrome copy is HTML plus a PNG or DIB, so `clipboard-win` would still need a second writer. One writer is `windows-rs`.

`tauri-plugin-clipboard-manager` `write_text` stays available for other callers. `paste.rs` stops using it. That call empties the clipboard and stores Unicode text only, which is why HTML, RTF, and images disappear today.

New feature flags on the existing `windows` dependency, Windows-only:

- `Win32_System_DataExchange` — `OpenClipboard`, `EmptyClipboard`, `SetClipboardData`, `GetClipboardData`, `EnumClipboardFormats`, `GetClipboardFormatNameW`, `RegisterClipboardFormatW`, `GetClipboardSequenceNumber`
- `Win32_Graphics_Gdi` — `GetDIBits` / `GetObject` when the only image is an `HBITMAP` (`CF_BITMAP`)

`Win32_System_Memory` is already enabled (`GlobalAlloc`, `GlobalLock`, `GlobalSize`). Clipboard memory is `GMEM_MOVEABLE`.

No new crate. No IPC change. No capability change. No ADR: the clipboard stays inside `windows_host`, and the plugin remains registered.

## Flow

```
hotkey down
  pending_foreground = None
  capture hwnd (existing worker, before the widget event)
  pending_foreground = Some(hwnd) only if hwnd matches ^[1-9]\d*$
record → STT / translate
  failure or silence → return, clipboard untouched
history add (existing, before delivery)
paste_at_cursor(transcript, pending_foreground only)
  unknown hwnd → target-unknown, no clipboard call
  host flags files|unsupported, snapshot error, lock, oversize, sequence change
    → clipboard-preserved, no write
  EmptyClipboard + CF_UNICODETEXT(transcript)     // one sequence bump
  re-read; mismatch → clipboard-preserved (restore snapshot if this paste owns it)
  sleep 40 ms
  host: if hwnd moved, RestoreForeground; else Ctrl+V once
  focus-changed / injection blocked → leave transcript, paste-failed or focus-changed
  pasted → sleep 1000 ms
  if sequence still owned and text still the transcript → put the snapshot back
widget leaves "processing" only after that return
```

The pill going idle means the 1000 ms grace period has finished. Checklist item 6 is a Ctrl+V after the pill is idle. A Ctrl+V during that second still pastes the transcript, which is what gives Notepad, LINE, Chrome, and VS Code time to read it.

## Snapshot

New module `src-tauri/src/windows_host/clipboard.rs`.

`FormatClass` is a pure function of `(format_id, registered_name, hint_dword)` so unit tests run on Linux:

| Class | Formats |
| --- | --- |
| `FileDrop` | id `15` `CF_HDROP` |
| `Restorable` | ids `1, 2, 7, 8, 9, 13, 16, 17`; names `HTML Format`, `Rich Text Format`, `PNG`, `JFIF` |
| `Ignore` | `Chromium internal source URL`, `Chromium internal source RFH token`, `DataObject`, `Ole Private Data`; the two clipboard-history hint names when the first DWORD is non-zero |
| `Unsupported` | everything else, including a zero history/cloud hint |

This is the same table as `ClipboardFlags` in `src-tauri/src/windows_host/mod.rs` lines 68–77 and `electron/winHost.ts` lines 72–84. The host probe stays. The Rust classifier is a second check at snapshot time so a format the host missed still refuses the overwrite.

`Snapshot` holds, in enumeration order, `{ format_id, bytes }` for every restorable format. Ignored formats are omitted on purpose (Electron loses them on `clipboard.write` too).

- `CF_UNICODETEXT`, `CF_TEXT`, `CF_OEMTEXT`, `CF_LOCALE`, `HTML Format`, `Rich Text Format`, `PNG`, `JFIF`, `CF_DIB`, `CF_DIBV5`: copy the `HGLOBAL` bytes. HTML is copied raw, header included (`Version`, `StartHTML`, `StartFragment`, …), so Chrome’s offsets survive.
- `CF_BITMAP`: `GetDIBits` into a `CF_DIB` blob stored under id `8`. If that fails, the snapshot errors.
- `CF_PALETTE`: copy palette entries into a restorable blob. If that fails, the snapshot errors.
- Image with zero size, or a DIB/PNG/JFIF global of length 0: error `unreadable`, same outcome as Electron `pasteText.ts` line 29.
- Size cap, matching Electron `pasteText.ts` lines 26–34. `CF_DIB`, `CF_DIBV5`, `PNG`, and `JFIF` are representations of one image, so they contribute once. Accounted bytes are `byte_length(plain text) + byte_length(HTML) + byte_length(RTF) + image_estimate`. Plain text is one payload (`CF_UNICODETEXT`, otherwise `CF_TEXT`, otherwise `CF_OEMTEXT`), the same way Electron has a single `text/plain`. HTML is the `HTML Format` payload. RTF is the `Rich Text Format` payload. `image_estimate` is the largest `width * height * 4` among `CF_DIB` and `CF_DIBV5` (including a `CF_BITMAP` converted to DIB). When no DIB is present, it is the decoded PNG or JFIF `width * height * 4`. The other image formats are still stored for restore and are not added again. `CF_LOCALE` and `CF_PALETTE` are stored and are not added. Over `MAX_CLIPBOARD_BYTES` (32 MiB) is error `too-large`. Engineering Lead approved this rule. Summing the globals would put a 1440p snip (DIB + DIBV5 + PNG) near 30 MiB and a 4K snip over 32 MiB, so dictation would refuse a normal screenshot. A 3840×2160 image counted once is 33,177,600 bytes, under 33,554,432.
- `FileDrop` or `Unsupported`: the snapshot is not taken; the caller returns `clipboard-preserved`.
- Host says `has_formats` and every enumerated format was `Ignore` or unreadable: `clipboard-preserved` (Electron’s “unexposed” case, `pasteText.ts` line 20).
- Host says `has_formats == false` and enumeration is empty: snapshot is empty. Paste is allowed. Restore is `EmptyClipboard`. That is Electron’s “genuinely empty clipboard” test.

### Clipboard locked

`OpenClipboard` is retried 10 times, 10 ms apart (the `clipboard-win` `new_attempts` pattern, about 100 ms). If it is still busy, snapshot and write both fail closed: `clipboard-preserved`, no `EmptyClipboard`, notification as below. The Win32 error is not shown and the clipboard bytes are not logged.

### Transcript write

One clipboard open:

1. `EmptyClipboard`
2. `SetClipboardData(CF_UNICODETEXT, utf-16-le transcript plus NUL)`

No `CF_TEXT`. Thai text in an ANSI format is where mojibake comes from. No HTML leftover from the previous Chrome copy, so the target pastes the spoken sentence rather than rich text.

### Restore

One clipboard open, only when `GetClipboardSequenceNumber` equals the sequence returned after the transcript write and `CF_UNICODETEXT` still equals the transcript:

1. `EmptyClipboard`
2. `SetClipboardData` for each saved format, in the original order

A user copy during the grace period bumps the sequence, including a copy of the same characters. Restore does nothing. That is `electron/pasteText.test.ts` “does not overwrite a user copy after injection, even with identical text”.

If the transcript write itself fails, nothing is restored because the previous contents are still there.

If the post-write read shows a different owner, and this paste did change the clipboard, restore the snapshot before returning `clipboard-preserved`.

## Injection timing (unchanged)

Host `CtrlV` (`src-tauri/src/windows_host/mod.rs` lines 89–101, Electron `winHost.ts` lines 96–108):

| Step | Timing |
| --- | --- |
| Transcript is on the clipboard | sequence captured |
| `CLIPBOARD_SETTLE_MS` | 40 ms, then inject (`runtime/mod.rs` line 16) |
| `SendInput` | 4 events, no sleep between them: Ctrl down, V down, V up, Ctrl up. `VK_V = 0x56`, not the letter, so Thai Kedmanee still pastes |
| Enter, Ctrl+Enter, Shift+Insert | absent. LINE must not send |
| Partial `SendInput` | release V and Ctrl so a stuck Ctrl cannot combine with a later Enter in LINE |
| `CLIPBOARD_RESTORE_MS` | 1000 ms after the host returns `pasted`, then restore (`runtime/mod.rs` line 17) |
| Retries | none on `pasted`. One injection, so Notepad does not get the sentence twice |

`RestoreForeground` stays (`mod.rs` lines 102–122 and 150–156). It runs only when `GetForegroundWindow` is not the captured hwnd. The widget is `focus: false`, and capture happens before the widget event; this call is the safety net when focus still moves during speech-to-text. Electron would refuse the paste (`winHost.ts` lines 138–139). Refusing fails checklist items 1–5. Pulling the captured window forward, then sending one Ctrl+V, matches the sentence “paste into the app that was focused when the hotkey went down”.

`RestoreForeground` does not send keys, so it does not open the VS Code command palette or press Enter in LINE.

## Target unknown (F17)

`paste_at_cursor` receives only `pending_foreground` for this hotkey (`pipeline/mod.rs` lines 56–67 drop the `last_foreground` fallback).

`hotkeys.rs` lines 105–116: at the start of a new recording, set `pending_foreground` to `None`, then set it only when capture returns an hwnd matching `^[1-9]\d*$`. A timeout or hwnd `0` stays `None`.

`last_foreground` is written and never read. Delete the field and the write in the same change so the build has no dead field.

Unknown target:

- no `OpenClipboard`, no `write_text`, no `send_ctrl_v`
- `pasted: false`, `reason: target-unknown`
- history already contains the transcript

Notification body changes in `maybe_notify_paste` (`pipeline/mod.rs` lines 149–152). Title stays. Full table, copied from `electron/main.ts` lines 563–570:

| Reason | Title | Body |
| --- | --- | --- |
| `target-unknown` | `ยืนยันหน้าต่างปลายทางไม่ได้` | `ไม่พบหน้าต่างปลายทาง กรุณาคัดลอกข้อความจาก History` |
| `focus-changed` | `ยืนยันหน้าต่างปลายทางไม่ได้` | `ข้อความอยู่ใน clipboard แล้ว กด Ctrl+V เพื่อวางเอง` |
| `clipboard-preserved` | `เก็บ clipboard เดิมไว้แล้ว` | `clipboard มีไฟล์ รูปแบบพิเศษ หรือถูกเปลี่ยน กรุณาคัดลอกข้อความจาก History` |
| `paste-failed` | `วางข้อความไม่สำเร็จ` | `ข้อความอยู่ใน clipboard แล้ว กด Ctrl+V เพื่อวางเอง` |

`focus-changed` and `paste-failed` still leave the transcript on the clipboard. That is the manual Ctrl+V path, including the elevated-window case below.

## Edge cases

| Case | Result |
| --- | --- |
| Empty clipboard | Paste, then `EmptyClipboard` on restore. `CLIP-ORIGINAL` is not this case; the checklist copies real text first. |
| Image (Snipping Tool, screenshot) | DIB / DIBV5 / PNG / JFIF bytes restored together. The cap counts that image once (`width * height * 4`), so a 4K snip still pastes. Bitmap-only clipboard is converted to DIB or the paste is refused. Checklist 6b: Win+Shift+S, dictate in Notepad, Ctrl+V in Paint shows the same image. |
| HTML from Chrome or Edge | Raw `HTML Format` plus `CF_UNICODETEXT` restored. Chromium source-URL formats stay in the ignore list, so a copy from the browser does not set `has_unsupported` and does not block dictation. During the grace period the clipboard is plain Unicode, so the page’s input receives the spoken sentence. |
| Very large HTML or image | Text + HTML + RTF byte lengths, plus one image estimate, over 32 MiB → `clipboard-preserved`. A 10000×10000 image is over the cap. A 3840×2160 image stored as DIB, DIBV5, and PNG is under it. History has the transcript. Notification tells the user to copy from History. |
| Clipboard locked | Retries for ~100 ms, then `clipboard-preserved`. No overwrite. |
| Another app copies during snapshot | Sequence mismatch → `clipboard-preserved`, no write. |
| Another app copies during the 1000 ms | Sequence mismatch → keep their copy. |
| File drop (`CF_HDROP`) | `clipboard-preserved` before any write. No attempt to round-trip the drop. |
| Custom format / zero history hint | `clipboard-preserved` before any write. |
| Abort after the transcript write, before `SendInput` | Restore the snapshot (`paste.rs` already tries this on the settle-abort path; it will restore all formats). |
| Abort after `SendInput` returned `pasted` | Keep `pasted: true`. Do not pull the text back out of the target. |
| Elevated target | See the WARN row in the checklist. |
| LINE compose box | Ctrl+V only. The message stays in the input until the user presses Enter. |
| VS Code | One top-level hwnd for the window. Ctrl+V goes to whichever control inside that hwnd has focus. The test clicks the editor and leaves it focused. The host sends no chord that opens the terminal or the command palette. |
| Browser input | Same hwnd capture. Ctrl+V into the omnibox or a textarea. |
| Translate | Same `paste_at_cursor` after `translate_text`. The clipboard grace period still ends in a restore, so item 6 sees `CLIP-ORIGINAL` after the English sentence has been pasted. |

Secrets: snapshot bytes live in memory for the duration of `paste_at_cursor` and are dropped after restore. Logs, notifications, and error strings stay the fixed Thai sentences. No clipboard preview.

## Checklist

Source: `openpood-rust-windows-5min-checklist.md`. BLOCK items fail the chunk. WARN is recorded and does not fail it. The manual pass is on an installed Windows build after the implementation PR. This design does not claim that pass.

Sentence under test: `ทดสอบ OpenPood หนึ่ง สอง สาม`.

| # | Checklist | Design | Test |
| --- | --- | --- | --- |
| 0a | Install, tray icon, API key saved | Unchanged. Per-user NSIS, existing tray. Precondition for the manual pass. | Manual M0. No new unit test. |
| 0b | Copy `CLIP-ORIGINAL` before starting | That string is `CF_UNICODETEXT`. Success path restores it after each of items 1–5. | U2 restores that exact string. Manual M6. |
| 1 | Notepad: hold dictate, widget and wave, Thai sentence at the caret within ~5 s, no mojibake, no double paste | Capture hwnd on key-down. STT then one `SendInput` of Ctrl+V. Transcript is `CF_UNICODETEXT` only. 40 ms settle is inside the 5 s budget. 1000 ms restore happens before the command returns, so the pill idles after Notepad has read the clipboard. No second `send_ctrl_v`. Widget wave is unchanged (`src/runtime/widget.ts`). | U14 Unicode write. U13 single Ctrl+V and no Enter in `HOST_SCRIPT`. Manual M1. |
| 2 | LINE desktop, own chat compose box, text lands in the box, Enter is not sent | Same injection. Key list is Ctrl, V, V, Ctrl. `RestoreForeground` sends no keys. Stuck-Ctrl release stays. | U13 asserts `HOST_SCRIPT` has `VK_V` and no `VK_RETURN`. Manual M2. |
| 3 | Chrome or Edge: Google search box or any textarea receives the sentence | Same injection into the browser hwnd captured at key-down. Chromium helper formats stay ignored, so a prior copy from the page does not block the paste. After the grace period that HTML snapshot is restored, which is what item 6 checks if the user had copied `CLIP-ORIGINAL` as plain text (plain text has no HTML). | U3 restores HTML+RTF+image together. U4 does not treat Chromium source URL as unsupported. Manual M3. |
| 4 | VS Code: paste into the editor, not the terminal and not the command palette | Capture the Code hwnd while the editor control is focused. Do not fall back to `last_foreground` (that could be Notepad from item 1, or a terminal-focused moment from an older run). No extra chord. If focus has left Code entirely, `RestoreForeground` brings that hwnd back and Ctrl+V hits the control that still owns focus inside it. | U15 `choose_target` ignores a stale hwnd. Manual M4: click the editor, leave the terminal and command palette closed, then speak. |
| 5 | Notepad, hold `Ctrl+Alt+T`, Thai speech, English text pasted | Existing translate hotkey and `translate_text`. Delivery is the same `paste_at_cursor`. One paste of the English result, then restore. | Manual M5. Unit tests cover the shared paste machine, not the translator. |
| 6 | After 1–5, Ctrl+V in Notepad yields `CLIP-ORIGINAL`, not the spoken sentence | G1. Restore runs on `pasted` when this paste still owns the clipboard. Wait until the pill is idle so the 1000 ms has elapsed. | U2, U3, U6 (a copy during the grace period is kept). Manual M6. |
| 6b | Win+Shift+S a region, dictate once in Notepad, Ctrl+V in Paint shows that same image | Snip clipboard (DIB, DIBV5, PNG) is snapshotted, replaced for one Ctrl+V, then restored. The size cap counts the image once, so a 4K region stays under 32 MiB. | U3 restores every image format. U17 keeps 3840×2160 DIB + DIBV5 + PNG under the cap. Manual M6b. |
| 7a | Tap the hotkey and release without speech: nothing pasted, app does not stick | Existing gate: `isSilentRecording` (`src/runtime/recorder.ts` lines 5–7, `widget.ts` lines 177–182) returns before `runTranscription`. No clipboard write. Widget goes to `skipped` and then idle. | Existing `src/runtime/recorder.test.ts` lines 4–17. Manual M7a. |
| 7b | Network off, or a bad API key: Thai error, no garbage pasted, then turn the network back on | `provider_json` returns before `paste_at_cursor` (`pipeline/mod.rs` returns `fail` at lines 84–88). Notification title `ทำงานไม่สำเร็จ` (`commands/transcription.rs` lines 65–68). Bodies, unchanged: offline `เชื่อมต่อ Transcription API ไม่สำเร็จ — ตรวจสอบเครือข่ายแล้วลองใหม่`; HTTP 401 `Transcription API error (401): ตรวจสอบ API key และสิทธิ์ใช้งาน`; empty key `ยังไม่ได้ตั้งค่า API key ในหน้า Settings`. | U16 string table. Manual M7b. Paste tests are not invoked on this path. |
| WARN | Notepad “Run as administrator” does not receive the paste when OpenPood is not elevated | Accepted UIPI limit. Medium-integrity `SendInput` cannot target a high-integrity window. `RestoreForeground` fails the same way. Result is `focus-changed` or `paste-failed` (`input injection blocked` in the host). Transcript stays on the clipboard; the elevated Notepad can Ctrl+V by hand. The app does not request administrator and does not relaunch elevated. Do not use this window for item 6: `CLIP-ORIGINAL` is intentionally replaced so the manual paste still works. | U8 leaves the transcript when injection returns an error. Manual W1, recorded, not a fail. |
| WARN | Seconds from key-up to text | No code change. The 40 ms and 1000 ms sleeps sit inside paste, before the pill goes idle. The owner writes the measured seconds on the sheet. | Manual W2. |

Item 6 is invalid if any of items 1–5 took the `paste-failed` / `focus-changed` path, because those paths keep the transcript on purpose. The manual sheet should mark that and still treat a failed paste as a BLOCK under items 1–5.

## Unit tests

Linux `cargo test` in `src-tauri`. The state machine and the format classifier take traits (`ClipboardIo`, `PasteHost`). Win32 `OpenClipboard` is `cfg(windows)` and is not required for these tests.

Mirror `electron/pasteText.test.ts`:

| Id | Case | Expect |
| --- | --- | --- |
| U1 | target `None` and hwnd `0` | `target-unknown`, zero clipboard writes, zero `send_ctrl_v` |
| U2 | plain text `CLIP-ORIGINAL`, host returns `pasted` | one transcript write, one `send_ctrl_v(hwnd, new_sequence)`, one restore of `CLIP-ORIGINAL` |
| U3 | text + HTML + RTF + PNG | restore contains all four; one clipboard open on restore |
| U4 | `CF_HDROP`, custom name, oversized image (10000×10000×4 > 32 MiB, counted once), `has_unsupported`, Chromium source URL alone with HTML | `clipboard-preserved`, no transcript write. Chromium URL plus HTML is restorable |
| U5 | sequence changes between the two pre-write reads | no transcript write |
| U6 | sequence changes during the 1000 ms (same text or different) | no restore |
| U7 | host returns `focus-changed` | transcript left, no restore |
| U8 | host errors `input injection blocked` | `paste-failed`, transcript left |
| U9 | `OpenClipboard` / host probe fails | `clipboard-preserved`, no transcript write |
| U10 | empty clipboard (`has_formats` false) | `pasted`, restore is empty |
| U11 | abort after transcript write, before inject | snapshot restored, `send_ctrl_v` not called |
| U12 | notification table | four titles and four bodies, byte-for-byte with the table above |
| U13 | `HOST_SCRIPT` | contains `VK_CONTROL` and `VK_V`; does not contain `VK_RETURN` |
| U14 | transcript write format list | `CF_UNICODETEXT` only |
| U15 | `choose_target(pending, last)` | `None` when pending is missing, including when `last` is `Some` |
| U16 | provider sentences | offline, 401, and empty-key strings as in the checklist row 7b |
| U17 | 3840×2160 image present as `CF_DIB`, `CF_DIBV5`, and `PNG` | accounted size is one `3840 * 2160 * 4` (33,177,600), under 32 MiB; paste is allowed and all three formats are in the snapshot |

Existing frontend test `src/runtime/recorder.test.ts` stays the silence gate. No new frontend test for B1.

`cargo test` plus `npm run typecheck` are the local checks. This environment is Linux, so the Win32 snapshot is not executed here. The manual checklist is the Windows proof.

## Manual Windows checklist (owner)

Build under test: installed NSIS, not `tauri dev`, so the process integrity matches a real user. Fill in SHA, installer name, and Windows 10 or 11 on the sheet.

- M0. Tray icon visible, API key saved, `CLIP-ORIGINAL` copied.
- M1. Notepad caret, hold `Ctrl+Space`, wave moves, release after the sentence. Thai text once, at the caret, pill idle.
- M2. LINE, own-chat compose box focused. Same dictate. Text in the box. Chat does not gain a sent message.
- M3. Chrome or Edge, Google search box or a textarea. Same dictate. Text in that field.
- M4. VS Code, click inside a `.txt` or `.md` editor. Terminal hidden, command palette closed. Same dictate. Text at the editor caret.
- M5. Notepad, hold `Ctrl+Alt+T`, speak Thai. English text at the caret. Pill idle.
- M6. Notepad, Ctrl+V. Result is `CLIP-ORIGINAL`.
- M6b. Win+Shift+S a region, then dictate once in Notepad. After the pill is idle, Ctrl+V in Paint shows that same image.
- M7a. Tap `Ctrl+Space` and release at once. No new characters. Pill returns to idle.
- M7b. Disable the network or replace the API key with a wrong one. Speak. A Thai notification appears (`ทำงานไม่สำเร็จ` plus one of the three bodies). The document gains no new characters. `CLIP-ORIGINAL` is still what Ctrl+V pastes. Restore the network and the real key.
- W1. Notepad launched with “Run as administrator”, app left as a normal user. Dictate. Text does not appear by itself. Record WARN. Optional: Ctrl+V inside that Notepad pastes the transcript. Skip M6 until `CLIP-ORIGINAL` is copied again.
- W2. Write down the seconds from key release to text.

Screenshots or a clip for any BLOCK failure, plus SHA and Windows version, as the sheet asks.

## Files to change (implementation, after approval)

| File | Change |
| --- | --- |
| `src-tauri/Cargo.toml` | Add the two `windows` features. No new dependency. |
| `src-tauri/src/windows_host/clipboard.rs` | New. Classifier, snapshot, transcript write, restore. Win32 behind `cfg(windows)`. |
| `src-tauri/src/windows_host/mod.rs` | `pub mod clipboard`. Host script unchanged (`ClipboardFlags`, `CtrlV`, `RestoreForeground`). |
| `src-tauri/src/windows_host/paste.rs` | State machine: no write on unknown target, unsupported, files, lock, oversize, or probe failure. Restore all formats after `pasted`. Post-write check includes `has_unsupported`. |
| `src-tauri/src/pipeline/mod.rs` | Paste target is `pending_foreground` only. `target-unknown` body replaced with the Electron sentence. |
| `src-tauri/src/runtime/hotkeys.rs` | Clear `pending_foreground` at the start of capture. Remove `last_foreground`. |
| `src-tauri/src/app_state.rs` | Remove `last_foreground`. |
| `src-tauri/src/windows_host/clipboard.rs` tests and `paste.rs` tests | U1–U17. U17 is the 3840×2160 DIB + DIBV5 + PNG cap case. |

Untouched: `src/` UI, `typeless.ts`, capabilities, `tauri.conf.json` version, updater, Electron import, filler pipeline, history-error notification (those are other chunks).

## Owner approval

Engineering Lead approved the size-cap rule: one image estimate (`width * height * 4`), with text, HTML, and RTF still counted by byte length. Got’s approval of the other five points is still pending.

1. Snapshot and restore with `windows-rs`, leaving the PowerShell host on flags and `SendInput`.
2. Keep `RestoreForeground` so items 1–5 still paste if focus moved, which is a deliberate difference from Electron’s `focus-changed` refusal.
3. Notification strings in the table, especially the `target-unknown` body.
4. Fail closed (no overwrite) for files, unknown formats, oversize, lock, and probe failure. Oversize uses the approved one-image estimate.
5. Elevated Notepad stays a documented WARN.

After that, implementation is a separate change and a PR. This phase stops here.
