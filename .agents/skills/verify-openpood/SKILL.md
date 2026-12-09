---
name: verify-openpood
description: Launch the real OpenPood Tauri desktop app (dev build) on Windows and drive its dashboard (Home, History, Dictionary, Settings) and widget through WebView2's DevTools protocol to prove a UI or IPC change works the way a user sees it, with screenshots and on-disk side effects as evidence. Use after changing anything under src/, src-tauri/src/commands or src-tauri/src/storage, or when asked to "run the app", "check it works", or "prove it".
---

# verify-openpood

Drives the real app: `npm run tauri dev` with WebView2 remote debugging on, then a no-dependency CDP script (`cdp.mjs`) reads and clicks the DOM of each window. All paths below are relative to the repo root.

## Hard facts (read once)

- **No side-by-side instances.** The single-instance plugin forwards any second launch to the running copy, and the data dir comes from `dirs::data_dir()` (Known Folder API), so `%APPDATA%` overrides do nothing. If the user already has OpenPood running, `doctor` refuses. Do not kill the user's copy. Ask them to quit it from the tray.
- **The user's real data is moved aside.** `launch` moves `%APPDATA%\com.openpood.desktop` to `%LOCALAPPDATA%\openpood-verify\data-backup` and seeds a fresh profile from `seed-config.json` (onboarding done, **no API key**, autostart off). `cleanup` puts it back. If a run dies, `doctor` reports the stranded backup and `cleanup` restores it. Never delete `data-backup`.
- **HKCU Run key.** The app calls autostart enable/disable on boot. `launch` snapshots any `*OpenPood*` value under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`. `cleanup` restores the snapshot.
- **Global hotkeys** (Ctrl+Space, Ctrl+Alt+T) are registered while it runs. Do not press them; there is no key and no mic path to drive here.
- **Not drivable here:** dictation/translate end to end (needs a real provider key, a microphone and a foreground target for the Win32 paste). Prove those layers with `cargo test` in `src-tauri` and `npm test`, and say the live path is unverified.

## Launch

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .agents/skills/verify-openpood/openpood-verify.ps1 launch
```

Runs `doctor` first, moves user data aside, starts `npm run tauri dev` hidden with `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9333`, and waits (up to 10 min for a cold cargo build) until the `widget` page shows on the CDP port. It prints `READY`. Log: `%LOCALAPPDATA%\openpood-verify\tauri-dev.log`. Port override: `$env:OPENPOOD_CDP_PORT`.

The dashboard window does not exist until a user opens it. Open it the way a user does, by launching the app again (single-instance focuses/opens the dashboard), then wait for it:

```bash
powershell -NoProfile -c "Start-Process .\src-tauri\target\debug\openpood.exe"
node .agents/skills/verify-openpood/cdp.mjs wait main 30
```

## Doctor

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .agents/skills/verify-openpood/openpood-verify.ps1 doctor
```

Read-only. Before launch it checks: no stranded backup, no foreign `openpood.exe`, ports 1420 and 9333 free. After launch it checks: our `openpood.exe` runs from this checkout, the CDP port listens, and lists the pages. Run it first whenever anything looks off.

## Drive

`node .agents/skills/verify-openpood/cdp.mjs <cmd>` (Node ≥ 22). Surfaces: `widget` (the pill, `http://localhost:1420/`), `main` (dashboard, `?surface=main#/<route>`), `onboarding` (`?surface=onboarding`).

| Command | Does |
|---|---|
| `list` | surface + URL of each page |
| `wait <surface> [sec]` | poll until that window exists |
| `eval <surface> '<js>'` | run JS in the page, await promises, print JSON |
| `shot <surface> <out.png>` | screenshot that window |

The page may be blank for a moment after `wait`; poll for the element you need inside `eval` rather than reading once.

Stable handles in this repo (UI copy is Thai; match exact text):

- Sidebar nav buttons by text: `หน้าหลัก` (Home), `ประวัติการถอดเสียง` (History), `คำศัพท์` (Dictionary), `การตั้งค่า` (Settings). Active item has `aria-current="page"`; `location.hash` becomes `#/`, `#/history`, `#/dictionary`, `#/settings`.
- Dictionary: `#dict-input`, `.dictionary-add-button`, chips' remove buttons `[aria-label="ลบคำ <word>"]`; tabs `#dictionary-tab-words`, `#dictionary-tab-rules`; rules `#corr-from-input`, `#corr-to-input`.
- Settings: `#settings-provider`, `#settings-api-key`, `#settings-base-url`, `#settings-model`, `#settings-language`, `#settings-translate`, `#settings-chat-model`, `#settings-mic`, `#settings-duration`; the save button is the button whose text is `บันทึกการตั้งค่า`; the result shows in a status toast (`บันทึกแล้ว` on success).
- History: search `[aria-label="ค้นหาประวัติ"]`, pager `nav[aria-label="หน้าประวัติ"]`.

Typing into a React-controlled input: set the value through the native setter, then fire `input`:

```js
const i = document.querySelector("#dict-input");
Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(i, "VerifyWord42");
i.dispatchEvent(new Event("input", { bubbles: true }));
```

For `<select>`, use `HTMLSelectElement.prototype` and fire `change`. Click buttons with `.click()`. Do not call `window.__TAURI_INTERNALS__.invoke` or `window.typeless` to cause the change under test: that skips the UI the user touches. Reading state through them after the fact is fine.

Per-feature recipes: `features/README.md`.

## Evidence

Write proof to `%LOCALAPPDATA%\openpood-verify\evidence\` (outside the repo; cleanup keeps it). A proof has:

1. A screenshot of the end state (`cdp.mjs shot main ...`), plus the `eval` output that asserts the element you expected.
2. The side effect on disk, copied **before cleanup** (cleanup swaps the user's data back): `dictionary.json`, `config.json` (it never holds a plaintext key; `apiKeyEncrypted` is DPAPI), `history.json` (encrypted). Files live in `%APPDATA%\com.openpood.desktop\`.
3. For a persistence claim, read the file on disk, then navigate to another page and back and re-read the UI. A relaunch cannot prove it here: `launch` reseeds the profile.

Never put the user's real history, API keys or clipboard contents into evidence. The run uses a seeded profile, so only screenshot pages from the verify run.

## Cleanup

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .agents/skills/verify-openpood/openpood-verify.ps1 cleanup
```

Kills the process tree it launched (`taskkill /T` on the recorded launcher PID), then any `openpood.exe` from this checkout and any vite/our process still on ports 1420/9333, restores the user data dir and Run key, and prints where evidence is. Run it after every attempt, including failed ones. Then run `doctor` and expect `doctor: OK`.

## Proven

Last full run (launch → doctor → open dashboard by second launch → add a Dictionary word → screenshot + `dictionary.json` → cleanup → user data hashes identical) passed on Windows 11 at commit `f501e8d`.
