---
name: verify-cancel-paste
description: TLA+ model check of OpenPood's promise that pressing Escape on a transcription means nothing gets pasted into the user's app. Use before merging any change to run_transcription / cancel_transcription (src-tauri/src/commands/transcription.rs), begin/end/cancel_transcription (src-tauri/src/app_state.rs), the abort checks in pipeline/mod.rs or windows_host/paste.rs, or finishRecording / cancelRecording in src/runtime/widget.ts.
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
- `current.cfg`: the code as it is. Use this one for every check.
- `fixed.cfg`: `FixRunIds = TRUE`, a candidate fix that is **not in the code**.
  - The widget tags run and cancel with one request id.
  - The backend remembers cancelled ids and checks its own id.
  - The busy check and begin happen as one atomic step.
- `fixed-broken.cfg`: the candidate fix with the abort check before Ctrl+V removed. It must fail. That proves the check can fail.
- `view.mjs`: plain-English labels for charts and bug paths.

## Run

Use the pstack `/statechart` skill. Point it at `CancelPaste.tla` with the chosen `.cfg` as the TLC config and `view.mjs` as the view, and write its output to a new folder outside the repo.

- It installs TLC and Java through `mise`. mise is installed with winget (`jdx.mise`). If `mise` is not on PATH in your shell, add `%LOCALAPPDATA%\Microsoft\WinGet\Packages\jdx.mise_Microsoft.Winget.Source_8wekyb3d8bbwe\mise\bin`.
- Each run takes about 10 seconds, with roughly 800 states at `MaxRecordings = 2`.
- Read every result through `/statechart`. Its report gives each broken rule's shortest path in plain words.

Expected results at the sync commit:

| Config | Result |
|---|---|
| `current.cfg` | Both rules **break** (known findings below). Exit 1. |
| `fixed.cfg` | Both rules hold. Exit 0. |
| `fixed-broken.cfg` | `NoPasteAfterCancel` breaks. Exit 1. |

## Known findings (current code, sync commit)

**F1: a cancel is lost when Escape lands before the backend starts.** `NoPasteAfterCancel` breaks.

1. You stop recording. The widget calls `runTranscription` (widget.ts `finishRecording`). The audio travels as a JSON number array, so a long recording takes a while to cross IPC.
2. You press Escape. The widget calls `cancel_transcription` (widget.ts `cancelRecording`).
3. `run_transcription` passes its busy check, because `active_transcriptions == 0`.
4. `cancel_transcription` sets `transcription_abort = true`. `active_transcriptions` is still 0, so it returns immediately and the pill goes idle.
5. `begin_transcription` sets `transcription_abort = false` (app_state.rs). The cancel is gone.
6. Both abort checks see false, and `paste_at_cursor` sends Ctrl+V. The cancelled text is pasted.

Replayed live on 2026-12-10 at `f501e8d`: 10 of 10 attempts lost the cancel.

- Setup: the `verify-openpood` harness with the seeded, key-less profile.
- Each attempt, from the `widget` page: `invoke("run_transcription", {audio, mimeType: "audio/webm", durationMs: 2000})`, not awaited, then `invoke("cancel_transcription")` on the next tick. Audio sizes were 4,000 and 2,000,000 bytes.
- Every run came back with the missing-API-key error from `transcribe_audio`, not `ยกเลิกการทำงานแล้ว`. So it got past the early abort check after the cancel had been sent.
- In 9 of 10 attempts, `cancel_transcription` resolved first. The pill would have gone idle while the run kept going.
- With a real key, the run would have gone on to paste.
- Each failed run shows a Windows "ทำงานไม่สำเร็จ" toast.

**F2: the busy check is not atomic.** Found by the model only, not replayed live. `OneAtATime` breaks.

- The check (`active_transcriptions > 0`) and `begin_transcription` are separate steps.
- After F1's early cancel return, you can record again. Both runs then pass the check before either one begins, and both run and paste.

Do not change product code to make these pass unless the user asks. `fixed.cfg` shows one design that satisfies both rules.

## Telling a real bug from a modeling error

A new break on `current.cfg`, or any break on `fixed.cfg`, means one of two things: the code changed, or the model is wrong.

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
| `BusyCheck`, `Begin`, `End` | `src-tauri/src/commands/transcription.rs` `run_transcription`; `src-tauri/src/app_state.rs` `begin_transcription`, `end_transcription` |
| `SetAbort`, `WaitIdle` | `src-tauri/src/commands/transcription.rs` `cancel_transcription`; `src-tauri/src/app_state.rs` `cancel_transcription` |
| `EarlyCheck` | `src-tauri/src/pipeline/mod.rs` `run_transcription` (first `abort.load`) |
| `LateCheck`, `Paste` | `src-tauri/src/windows_host/paste.rs` `paste_at_cursor` (`abort.load` before `send_ctrl_v`) |

**Sync commit: `f501e8d`.** The model was last confirmed against this commit.

- Before you trust a result, run `git diff f501e8d -- src/runtime/widget.ts src-tauri/src/commands/transcription.rs src-tauri/src/app_state.rs src-tauri/src/pipeline/mod.rs src-tauri/src/windows_host/paste.rs`.
- If that diff touches any function in the table, re-read it and update the model.
- Move the sync commit forward only after you confirm that the model matches the code at the new commit.
