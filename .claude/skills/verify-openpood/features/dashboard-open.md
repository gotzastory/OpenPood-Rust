# Open the dashboard

The widget is the only window at launch. The user opens the dashboard (`main` window) from the tray icon or by starting OpenPood again; both call `open_or_focus_main` in `src-tauri/src/runtime/window.rs`.

## Sub-features

- `open-second-launch` starting the exe again opens or focuses the dashboard (single-instance callback).
- `open-tray` left-click release on the tray icon, or tray menu `Open Dashboard`.
- `close-hides` closing the dashboard hides it; the app keeps running in the tray.

## How to get to it (user POV)

- Run OpenPood again from the Start menu / exe.
- Left-click the OpenPood tray icon, or right-click → `Open Dashboard`.

## Driving it with cdp.mjs

- **Open.** `powershell -NoProfile -c "Start-Process .\src-tauri\target\debug\openpood.exe"` then `node .agents/skills/verify-openpood/cdp.mjs wait main 30`. Prints `main ready`.
- **Assert.** `node .agents/skills/verify-openpood/cdp.mjs eval main 'new Promise(r=>{const f=()=>document.querySelector("[aria-current=page]")?r([location.hash,document.querySelector("[aria-current=page]").textContent.trim()]):setTimeout(f,200);f();})'` → `["#/","หน้าหลัก"]`.
- **Only one window.** Launch the exe a second time, then `cdp.mjs list`. Exactly one `main` line.
- **Proof.** `cdp.mjs shot main <evidence>\dashboard-open.png`.

## Gotchas

- `innerText` is empty for a moment after `wait main`; poll.
- The tray path needs a real mouse click on the notification area; CDP cannot reach it. Use the second launch, and report the tray path as not driven.
- Closing via the title bar X hides, not destroys: the CDP target stays listed after close.
