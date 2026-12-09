---------------------------- MODULE CancelPaste ----------------------------
\* Promise: once you press Escape on a transcription, OpenPood never pastes it.
\* Code map (sync commit in SKILL.md):
\*   widget       src/runtime/widget.ts                    finishRecording, cancelRecording
\*   run handler  src-tauri/src/commands/transcription.rs  run_transcription (busy check, begin, end)
\*   cancel       src-tauri/src/commands/transcription.rs  cancel_transcription (set flag, wait idle)
\*   flag/count   src-tauri/src/app_state.rs               RunSlots::begin / end / cancel / is_busy
\*   early check  src-tauri/src/pipeline/mod.rs            run_transcription: abort.load before STT
\*   late check   src-tauri/src/windows_host/paste.rs      paste_at_cursor: abort.load before send_ctrl_v
\* Tauri runs async commands concurrently on a multi-thread runtime, so every
\* handler step below may interleave with any other.
\*
\* FixRunIds = TRUE models the code as it is: the widget tags run and cancel
\* with one request id, RunSlots keeps one abort flag per id (created by
\* whichever call arrives first), and RunSlots::begin does the busy check and
\* begin as one compare_exchange.
\* FixRunIds = FALSE models the code before that fix (one shared flag that
\* begin_transcription cleared), kept so the check can be seen failing.
\* LateCheckOn = FALSE removes the abort check before Ctrl+V (scratch break).
EXTENDS Naturals, Sequences

CONSTANTS MaxRecordings, FixRunIds, LateCheckOn

VARIABLES
  wstate,      \* widget pill: "idle" | "recording" | "processing" | "cancelling"
  stopPending, \* recorder.stop() not yet resolved in finishRecording
  recordings,  \* recordings started so far (bound)
  runs,        \* run_transcription invocations: [pc, doomed, pasted]
  wRun,        \* index of the run this processing pill waits on (0 = none yet)
  cancels,     \* cancel_transcription invocations: [pc, target]
  abort,       \* AppState.transcription_abort
  cancelledIds,\* FixRunIds only: ids whose RunSlots abort flag is set
  active       \* AppState.active_transcriptions

vars == <<wstate, stopPending, recordings, runs, wRun, cancels, abort, cancelledIds, active>>
backend == <<abort, cancelledIds, active>>

Init ==
  /\ wstate = "idle" /\ stopPending = FALSE /\ recordings = 0
  /\ runs = << >> /\ wRun = 0 /\ cancels = << >>
  /\ abort = FALSE /\ cancelledIds = {} /\ active = 0

\* Does run r see a cancel at an abort check?
Cancelled(r) == IF FixRunIds THEN r \in cancelledIds ELSE abort

\* ---- widget.ts ----
StartRecording ==  \* toggleFromHotkey -> beginRecording
  /\ wstate = "idle" /\ recordings < MaxRecordings
  /\ wstate' = "recording" /\ recordings' = recordings + 1 /\ wRun' = 0
  /\ UNCHANGED <<stopPending, runs, cancels, backend>>

StopRecording ==   \* finishRecording: setState("processing"); await recorder.stop()
  /\ wstate = "recording"
  /\ wstate' = "processing" /\ stopPending' = TRUE
  /\ UNCHANGED <<recordings, runs, wRun, cancels, backend>>

InvokeRun ==       \* stop resolved in the same session: typeless.runTranscription(...)
  /\ wstate = "processing" /\ stopPending
  /\ stopPending' = FALSE
  /\ runs' = Append(runs, [pc |-> "sent", doomed |-> FALSE, pasted |-> FALSE])
  /\ wRun' = Len(runs) + 1
  /\ UNCHANGED <<wstate, recordings, cancels, backend>>

PressEscape ==     \* cancelRecording while processing: ++session; cancelTranscription()
  /\ wstate = "processing"
  /\ wstate' = "cancelling"
  /\ stopPending' = FALSE   \* a later stop result fails the session check and is dropped
  /\ cancels' = Append(cancels, [pc |-> "sent", target |-> wRun])
  /\ UNCHANGED <<recordings, runs, wRun, backend>>

RunReplies ==      \* finally: setState("idle") once runTranscription returns
  /\ wstate = "processing" /\ wRun # 0 /\ runs[wRun].pc \in {"done", "rejected"}
  /\ wstate' = "idle"
  /\ UNCHANGED <<stopPending, recordings, runs, wRun, cancels, backend>>

CancelReplies ==   \* cancelTranscription().finally(setState("idle"))
  /\ wstate = "cancelling" /\ cancels[Len(cancels)].pc = "done"
  /\ wstate' = "idle"
  /\ UNCHANGED <<stopPending, recordings, runs, wRun, cancels, backend>>

\* ---- run_transcription, one handler per run r ----
SetPc(r, pc) == runs' = [runs EXCEPT ![r].pc = pc]

BusyCheck(r) ==    \* if active_transcriptions > 0 { return busy }
  /\ runs[r].pc = "sent"
  /\ IF active > 0 THEN SetPc(r, "rejected") /\ UNCHANGED active
     ELSE IF FixRunIds THEN SetPc(r, "begun") /\ active' = active + 1  \* atomic check+begin
     ELSE SetPc(r, "checked") /\ UNCHANGED active
  /\ UNCHANGED <<wstate, stopPending, recordings, wRun, cancels, abort, cancelledIds>>

Begin(r) ==        \* begin_transcription: abort := false; active += 1
  /\ runs[r].pc = "checked"
  /\ SetPc(r, "begun") /\ abort' = FALSE /\ active' = active + 1
  /\ UNCHANGED <<wstate, stopPending, recordings, wRun, cancels, cancelledIds>>

EarlyCheck(r) ==   \* pipeline::run_transcription: if abort { cancelled }
  /\ runs[r].pc = "begun"
  /\ SetPc(r, IF Cancelled(r) THEN "stopping" ELSE "working")
  /\ UNCHANGED <<wstate, stopPending, recordings, wRun, cancels, backend>>

LateCheck(r) ==    \* paste_at_cursor: if abort { restore clipboard; no paste }
  /\ runs[r].pc = "working"
  /\ SetPc(r, IF LateCheckOn /\ Cancelled(r) THEN "stopping" ELSE "committed")
  /\ UNCHANGED <<wstate, stopPending, recordings, wRun, cancels, backend>>

Paste(r) ==        \* send_ctrl_v into the foreground window
  /\ runs[r].pc = "committed"
  /\ runs' = [runs EXCEPT ![r].pc = "stopping", ![r].pasted = TRUE]
  /\ UNCHANGED <<wstate, stopPending, recordings, wRun, cancels, backend>>

End(r) ==          \* end_transcription: active -= 1
  /\ runs[r].pc = "stopping"
  /\ SetPc(r, "done") /\ active' = active - 1
  /\ UNCHANGED <<wstate, stopPending, recordings, wRun, cancels, abort, cancelledIds>>

\* ---- cancel_transcription, one handler per cancel c ----
\* Runs not yet past their last abort check: the ones Escape must stop.
Uncommitted == {"sent", "checked", "begun", "working"}

SetAbort(c) ==     \* cancel_transcription(): abort := true
  /\ cancels[c].pc = "sent"
  /\ cancels' = [cancels EXCEPT ![c].pc = "waiting"]
  /\ abort' = TRUE
  /\ cancelledIds' = IF cancels[c].target # 0 THEN cancelledIds \cup {cancels[c].target} ELSE cancelledIds
  /\ runs' = [r \in DOMAIN runs |->
               IF runs[r].pc \in Uncommitted THEN [runs[r] EXCEPT !.doomed = TRUE] ELSE runs[r]]
  /\ UNCHANGED <<wstate, stopPending, recordings, wRun, active>>

WaitIdle(c) ==     \* while active_transcriptions > 0 { sleep }; Ok(())
  /\ cancels[c].pc = "waiting" /\ active = 0
  /\ cancels' = [cancels EXCEPT ![c].pc = "done"]
  /\ UNCHANGED <<wstate, stopPending, recordings, runs, wRun, backend>>

Finished ==        \* all recordings used and everything settled
  /\ recordings = MaxRecordings /\ wstate = "idle"
  /\ \A r \in DOMAIN runs : runs[r].pc \in {"done", "rejected"}
  /\ \A c \in DOMAIN cancels : cancels[c].pc = "done"
  /\ UNCHANGED vars

\* One named action per handler step, so traces name the step.
BusyCheckAny == \E r \in DOMAIN runs : BusyCheck(r)
BeginAny == \E r \in DOMAIN runs : Begin(r)
EarlyCheckAny == \E r \in DOMAIN runs : EarlyCheck(r)
LateCheckAny == \E r \in DOMAIN runs : LateCheck(r)
PasteAny == \E r \in DOMAIN runs : Paste(r)
EndAny == \E r \in DOMAIN runs : End(r)
SetAbortAny == \E c \in DOMAIN cancels : SetAbort(c)
WaitIdleAny == \E c \in DOMAIN cancels : WaitIdle(c)

Next ==
  \/ StartRecording \/ StopRecording \/ InvokeRun \/ PressEscape
  \/ RunReplies \/ CancelReplies
  \/ BusyCheckAny
  \/ BeginAny
  \/ EarlyCheckAny
  \/ LateCheckAny
  \/ PasteAny
  \/ EndAny
  \/ SetAbortAny
  \/ WaitIdleAny
  \/ Finished

Spec == Init /\ [][Next]_vars

\* Rule 1: a transcription you cancel before it reaches Ctrl+V is never pasted.
NoPasteAfterCancel == \A r \in DOMAIN runs : runs[r].pasted => ~runs[r].doomed
\* Rule 2: the busy check keeps transcriptions one at a time.
OneAtATime == active <= 1
=============================================================================
