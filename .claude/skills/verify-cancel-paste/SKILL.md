---
name: verify-cancel-paste
description: TLA+ model check of OpenPood's promise that pressing Escape on a transcription means nothing gets pasted into the user's app. Use before merging any change to run_transcription / cancel_transcription (src-tauri/src/commands/transcription.rs), RunSlots (src-tauri/src/app_state.rs), the abort checks in pipeline/mod.rs or windows_host/paste.rs, or finishRecording / cancelRecording in src/runtime/widget.ts.
---

# verify-cancel-paste

## The promise

- **Rule 1, `NoPasteAfterCancel`.** If you press Escape before a transcription reaches its Ctrl+V step, the text is never pasted.
  - Harm: text you cancelled shows up in whatever app has focus, such as a chat box, a terminal or a form.
- **Rule 2, `OneAtATime`.** At most one transcription runs at a time, which is what the busy check in `run_transcription` is for.
  - Harm: two pastes race into the same window.

## Files

All files sit in this folder.

- `CancelPaste.tla`: the model. Each action names the code it stands for.
- `current.cfg`: the code as it is (`FixRunIds = TRUE`). Use this one for every check.
  - The widget tags run and cancel with one request id (`crypto.randomUUID()`).
  - `RunSlots` keeps one abort flag per id. Whichever IPC call arrives first, run or cancel, creates it.
  - `RunSlots::begin` does the busy check and begin as one `compare_exchange`.
- `before-fix.cfg`: the code before that fix, with one shared flag that `begin_transcription` cleared. It must fail.
- `no-late-check.cfg`: the current code with the abort check before Ctrl+V removed. It must fail. That proves the check can fail.
- `view.mjs`: plain-English labels for charts and bug paths.

## Run

Use the pstack `/statechart` skill. Point it at `CancelPaste.tla` with the chosen `.cfg` as the TLC config and `view.mjs` as the view, and write its output to a new folder outside the repo.

- It installs TLC and Java through `mise`. mise is installed with winget (`jdx.mise`). If `mise` is not on PATH in your shell, add `%LOCALAPPDATA%\Microsoft\WinGet\Packages\jdx.mise_Microsoft.Winget.Source_8wekyb3d8bbwe\mise\bin`.
- Each run takes about 10 seconds, with roughly 800 states at `MaxRecordings = 2`.
- Read every result through `/statechart`. Its report gives each broken rule's shortest path in plain words.

Expected results at the sync commit:

| Config | Result |
|---|---|
| `current.cfg` | Both rules hold. Exit 0. |
| `before-fix.cfg` | Both rules **break**. Exit 1. |
| `no-late-check.cfg` | `NoPasteAfterCancel` breaks. Exit 1. |

## Fixed findings

**F1: a cancel was lost when Escape landed before the backend started.** It broke `NoPasteAfterCancel`.

1. You stop recording, and the widget calls `runTranscription`. The audio travelled as a JSON number array then (raw bytes now), so a long recording took a while to cross IPC.
2. You press Escape, and the widget calls `cancel_transcription`.
3. The old `cancel_transcription` set the shared `transcription_abort`. Nothing was running yet, so it returned at once and the pill went idle.
4. The old `begin_transcription` then reset the shared flag to false. Both abort checks passed, and the cancelled text was pasted.

Replay, before and after the fix, using the `verify-openpood` harness with its seeded, key-less profile. Calls are made from the `widget` page.

- **Before (`f501e8d`):** `invoke("run_transcription", ...)` not awaited, then `invoke("cancel_transcription")` on the next tick. 10 of 10 runs went on to the missing-API-key error instead of `ยกเลิกการทำงานแล้ว`.
- **After, same request id:**
  - Cancel sent strictly before the run: 10 of 10 cancelled.
  - Racing, with 2,000,000-byte audio: 5 of 5 cancelled.
  - Racing, with 4,000-byte audio: 3 of 5 cancelled. In the other 2, the cancel landed after the early check (inferred). With no key, the run fails before it reaches the late check.
- **After, cancel with a different id:** the run went on 10 of 10, so a cancel only hits its own run.
- **Raw-body IPC (2026-12-22, uncommitted):** against a local fake provider that never replies, 2,000,000-byte audio, cancel on the same tick 5 of 5 and 100 ms later 5 of 5. Use a fake provider for this replay: with no key the run now fails before a racing cancel lands (0 of 5).
- Each failed run shows a Windows "ทำงานไม่สำเร็จ" toast.

**F2: the busy check was not atomic.** It broke `OneAtATime`. This was found by the model only. `RunSlots::begin` now takes the slot with one `compare_exchange`.

## Telling a real bug from a modeling error

Any break on `current.cfg` means one of two things: the code changed, or the model is wrong.

1. Replay the path one step at a time against the code. Use the file and function named in the comment next to each action in `CancelPaste.tla`.
2. If every step can happen in the code, it is a bug. Report it with the numbered path in the code's words.
3. If some step cannot happen, the model is wrong. Fix the model, and say what you fixed.
4. Never weaken a rule, or drop an action, just to get a pass.

## Scope and assumptions

- Bound: `MaxRecordings = 2`, which allows up to 2 runs and 2 cancels.
- Each handler step is atomic, as written in the code. Any interleaving across handlers is allowed, because Tauri runs async commands concurrently.
- Rule 1 only counts a cancel whose backend flag is set while the run has not yet passed the abort check before Ctrl+V. A cancel that lands after that check, during `send_ctrl_v`, cannot stop the paste, and the model does not claim it can.
- Left out:
  - Escape during `starting` or `recording`, where there is no backend work.
  - A cancel sent while `recorder.stop()` is still pending. The widget names an id that never reaches the backend, and the model sends no cancel there.
  - Provider-level abort checks in `pipeline/provider.rs`, which are the same flag as the early check.
  - Clipboard restore correctness.
  - Hotkey registration.
  - The `skipped` state.
  - Notifications.
  - History writes. History is saved before paste, so a cancelled run that reaches paste is also saved.

## Coverage record

| Model part | Code |
|---|---|
| `StopRecording`, `InvokeRun`, `RunReplies` | `src/runtime/widget.ts` `finishRecording` |
| `PressEscape`, `CancelReplies` | `src/runtime/widget.ts` `cancelRecording` |
| `BusyCheck`, `Begin`, `End` | `src-tauri/src/commands/transcription.rs` `run_transcription`; `src-tauri/src/app_state.rs` `RunSlots::begin`, `RunSlots::end` |
| `SetAbort`, `WaitIdle` | `src-tauri/src/commands/transcription.rs` `cancel_transcription`; `src-tauri/src/app_state.rs` `RunSlots::cancel`, `RunSlots::is_busy` |
| `EarlyCheck` | `src-tauri/src/pipeline/mod.rs` `run_transcription` (first `abort.load`) |
| `LateCheck`, `Paste` | `src-tauri/src/windows_host/paste.rs` `paste_at_cursor` (`abort.load` before `send_ctrl_v`) |

**Sync commit: `0b5a186`.** The model was last confirmed against this commit.

- Before you trust a result, run `git diff 0b5a186 -- src/runtime/widget.ts src-tauri/src/commands/transcription.rs src-tauri/src/app_state.rs src-tauri/src/pipeline/mod.rs src-tauri/src/windows_host/paste.rs`.
- If that diff touches any function in the table, re-read it and update the model.
- Move the sync commit forward only after you confirm that the model matches the code at the new commit.
