# ADR-0006: Call Win32 directly for paste (no PowerShell host)

- **Status:** Accepted
- **Date:** 2026-12-10
- **Tags:** windows, paste, performance

## Context

Paste needs four Win32 jobs: read the foreground window, inspect the clipboard formats, bring the target window back to the front, and send Ctrl+V. The port first did this through a long-lived `powershell.exe` that compiled C# with `Add-Type` and answered line commands over stdin/stdout.

That host cost 60–80 MB of RAM and 1–3 s to start. Each paste made 3–4 round trips to it. Its restart logic had races: a dead host's reader could kill its replacement, and the host could stay marked ready after it died. A hotkey pressed before it warmed up lost the paste target after a 2 s timeout. The `windows` crate was already a dependency for DPAPI.

## Decision

Call the same Win32 APIs from Rust in `windows_host/mod.rs` with the `windows` crate. Keep the old host's behaviour: the same clipboard format rules and paste outcomes (`pasted`, `clipboard-changed`, `focus-changed`), and the same `AttachThreadInput` sequence before `SetForegroundWindow`. Each paired call (attach then detach, open then close the clipboard) runs inside one sync function with no `.await` in between, so both halves run on one thread. The window handle is stored as `isize`, because `HWND` is not `Send`.

## Consequences

- No child process, no warm-up, and no inter-process messages. The foreground capture on hotkey is a direct call, so the hotkey handler no longer needs its thread, channel and 2 s timeout.
- `SetForegroundWindow` now runs inside `openpood.exe` rather than a separate background process, so Windows' foreground-lock rules apply to the app itself. Verify the cross-window paste by hand on a real machine when this code changes.
- The clipboard-format classification is a pure function with a unit test. The Win32 calls themselves are only covered by manual testing.
