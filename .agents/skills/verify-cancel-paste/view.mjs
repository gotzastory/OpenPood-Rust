// Plain-English chart labels for CancelPaste.tla (used by pstack /statechart --view).
const runLabel = (r) =>
  !r ? "no transcription"
  : r.pasted ? (r.doomed ? "PASTED AFTER CANCEL" : "pasted")
  : { sent: "request in flight", checked: "passed busy check", begun: "transcribing", working: "transcribing",
      committed: "about to paste", stopping: "finishing", done: "finished", rejected: "rejected busy" }[r.pc];
const lastRun = (v) => { const ks = Object.keys(v.runs); return ks.length ? v.runs[ks[ks.length - 1]] : null; };
export const title = "Cancel vs paste in OpenPood";
export const state = (v) => ({
  Pill: { idle: "Pill idle", recording: "Recording", processing: "Processing", cancelling: "Cancel pressed" }[v.wstate],
  Transcription: runLabel(lastRun(v)),
});
export const step = (a) => ({
  StartRecording: "you press the hotkey", StopRecording: "you press the hotkey again",
  InvokeRun: "widget sends the audio", PressEscape: "you press Escape",
  RunReplies: "transcription returns", CancelReplies: "cancel returns",
  BusyCheck: "backend busy check", Begin: "backend starts (clears cancel flag)",
  EarlyCheck: "check cancel before STT", LateCheck: "check cancel before paste",
  Paste: "Ctrl+V into your app", End: "backend finishes",
  SetAbort: "backend sets cancel flag", WaitIdle: "cancel waits for idle", Finished: null,
}[a.replace(/\(.*$/, "").replace(/Any$/, "")] ?? a);
