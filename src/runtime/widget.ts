import { encodeWav16kMono, isSilentRecording, MicRecorder, type RecorderState } from "./recorder";
import type { AppCategory, AppSettings, RecordingMode } from "../types";
import { icons } from "../lib/icons";
import { keycapLabel } from "../lib/hotkey";
import { RUNTIME } from '../lib/runtimeConfig';

const BAR_COUNT = 24;
// How long the "ไม่ได้ยินเสียง" hint stays up before the pill hides again.
const SKIPPED_HINT_MS = 900;

const MODE_BADGE: Record<RecordingMode, string> = {
  dictate: "Dictate",
  "dictate-raw": "Raw",
  translate: "Translate",
};

const APP_BADGE: Record<AppCategory, [icon: string, label: string]> = {
  email: [icons.mail, "Email"],
  chat: [icons.chat, "Chat"],
  code: [icons.code, "Code"],
  docs: [icons.doc, "Docs"],
  general: [icons.globe, "General"],
};

function beep(freq: number) {
  let context: AudioContext | null = null;
  try {
    const ctx = new AudioContext();
    context = ctx;
    const osc = ctx.createOscillator();
    const gain = ctx.createGain();
    osc.frequency.value = freq;
    gain.gain.setValueAtTime(0.08, ctx.currentTime);
    gain.gain.exponentialRampToValueAtTime(0.0001, ctx.currentTime + 0.12);
    osc.connect(gain);
    gain.connect(ctx.destination);
    osc.start();
    osc.stop(ctx.currentTime + 0.12);
    osc.onended = () => { void ctx.close().catch(() => undefined); };
  } catch {
    if (context) void context.close().catch(() => undefined);
    console.warn('Recording sound unavailable.');
  }
}

export function mountWidget(root: HTMLElement) {
  // Theme, visibility and caption side are data attributes styled in style.css.
  root.innerHTML = `
    <div id="pill-wrap" data-state="idle" data-display="auto-hide" data-theme="auto" data-flip="false" data-locked="false" data-snap="false" class="group">
      <div id="mic-label" class="truncate empty:hidden"></div>
      <div id="pill">
        <span id="drag-handle" title="ลากเพื่อย้าย" aria-hidden="true"></span>
        <img id="pill-logo" src="./brand/openpood-symbol.png" alt="" width="20" height="20" />
        <div id="pill-center">
          <div id="idle-content">
            <span id="ready-dot"></span><span>พร้อมอัด</span><kbd id="idle-hotkey"></kbd>
          </div>
          <canvas id="wave" width="144" height="28" class="hidden group-data-[state=recording]:block"></canvas>
          <div role="status" id="processing-content" class="hidden items-center gap-2 group-data-[state=processing]:flex">
            <span class="spinner animate-spin"></span>
            <span>กำลังถอดข้อความ...</span>
          </div>
          <div role="status" class="hidden group-data-[state=starting]:block">กำลังเปิดไมโครโฟน...</div>
          <div role="status" id="skipped-content" class="hidden items-center gap-1.5 group-data-[state=skipped]:flex">
            ${icons.warning}<span id="skipped-text">ไม่ได้ยินเสียง</span>
          </div>
        </div>
        <div id="badges">
          <span id="mode-badge" class="badge" data-mode="dictate">Dictate</span>
          <span id="app-badge" class="badge"></span>
        </div>
      </div>
    </div>
  `;

  const skippedText = document.getElementById("skipped-text")!;
  const pillWrap = document.getElementById("pill-wrap")!;
  const micLabel = document.getElementById("mic-label")!;
  const pill = document.getElementById("pill")!;
  const modeBadge = document.getElementById("mode-badge")!;
  const appBadge = document.getElementById("app-badge")!;
  const idleHotkey = document.getElementById("idle-hotkey")!;
  const canvas = document.getElementById("wave") as HTMLCanvasElement;
  const ctx = canvas.getContext("2d")!;

  const recorder = new MicRecorder(() => {
    ++session;
    stopWave();
    showMicError("ไมโครโฟนหยุดทำงาน");
  });
  let state: RecorderState = "idle";
  let rafId = 0;
  let analyser: AnalyserNode | null = null;
  let recordStartedAt = 0;
  let maxDurationTimer = 0;
  let skippedTimer = 0;
  let pendingMode: RecordingMode = "dictate";
  let session = 0;
  // Id of the run being processed; cancel names it so the backend aborts that run only.
  let processingRequestId = "";
  let playSound = false;
  let sttEngine: 'cloud' | 'local' = 'cloud';
  const waveData = new Uint8Array(32);
  let accent = "#f74c00";
  let settingsRead = 0;
  let locked = false;
  let dragging = false;

  function showMode(mode: RecordingMode) {
    modeBadge.textContent = MODE_BADGE[mode];
    modeBadge.dataset.mode = mode;
  }

  function showAppCategory(category: AppCategory) {
    const [icon, label] = APP_BADGE[category] ?? APP_BADGE.general;
    appBadge.innerHTML = `${icon}<span>${label}</span>`;
  }

  function applyWidgetSettings({ widget, hotkey }: AppSettings) {
    idleHotkey.textContent = (hotkey ?? "").split("+").map(keycapLabel).join("+");
    if (!widget) return;
    pillWrap.dataset.display = widget.display;
    pillWrap.dataset.theme = widget.theme;
    pillWrap.dataset.locked = String(widget.locked);
    locked = widget.locked;
    // The caption goes below the pill when the widget sits in the top half.
    pillWrap.dataset.flip = String(
      widget.dock.startsWith("top") || (widget.dock === "custom" && widget.y < 0.5),
    );
    modeBadge.hidden = !widget.showModeBadge;
    appBadge.hidden = !widget.showAppBadge;
  }

  async function refreshWidgetSettings() {
    const read = ++settingsRead;
    try {
      const settings = await window.openpood.getSettings();
      if (read === settingsRead) applyWidgetSettings(settings);
    } catch {
      // Keep what is on screen; the next change event reads again.
    }
  }

  function setState(next: RecorderState) {
    state = next;
    // Idle always describes the main hotkey, which is plain dictation.
    if (next === "idle") showMode("dictate");
    pillWrap.dataset.state = next;
    // Main grabs Escape during setup, recording, and processing.
    window.openpood.setRecordingState(next);
  }

  function drawLiveBars() {
    if (!analyser) return;
    const data = waveData;
    analyser.getByteFrequencyData(data);
    const w = canvas.width;
    const h = canvas.height;
    ctx.clearRect(0, 0, w, h);
    const barWidth = 3;
    const gap = 3;
    // Orange only while recording (the waveform is drawn only in that state).
    ctx.fillStyle = accent;
    for (let i = 0; i < BAR_COUNT; i++) {
      const v = data[Math.floor((i / BAR_COUNT) * data.length)] / 255;
      const barH = Math.max(3, v * h);
      const x = i * (barWidth + gap);
      const y = h / 2 - barH / 2;
      ctx.beginPath();
      ctx.roundRect(x, y, barWidth, barH, 1.5);
      ctx.fill();
    }
    rafId = requestAnimationFrame(drawLiveBars);
  }

  async function beginRecording() {
    const currentSession = ++session;
    clearTimeout(skippedTimer);
    try {
      setState('starting');
      // Inside the try: if this IPC call rejects, we still reach the catch's
      // setState("idle") instead of wedging the pill.
      const settings = await window.openpood.getSettings();
      if (currentSession !== session) return;
      playSound = settings.playSound;
      sttEngine = settings.sttEngine ?? 'cloud';
      let started;
      try {
        started = await recorder.start(settings.micDeviceId || undefined);
      } catch (err) {
        // Selected device may no longer exist (unplugged/changed) — fall back to the OS default mic.
        if (currentSession !== session) return;
        if (settings.micDeviceId && err && typeof err === 'object' && 'name' in err
          && ['NotFoundError', 'OverconstrainedError'].includes(String(err.name))) {
          started = await recorder.start();
        } else {
          throw err;
        }
      }
      if (currentSession !== session) return;
      analyser = started.analyser;
      recordStartedAt = Date.now();
      micLabel.textContent = started.deviceLabel;
      setState("recording");
      // The theme decides the orange; read it once per recording.
      accent = window.getComputedStyle?.(pillWrap).getPropertyValue("--w-accent").trim() || accent;
      drawLiveBars();
      if (playSound) beep(880);
      if (settings.maxDurationSec > 0) {
        maxDurationTimer = window.setTimeout(
          finishRecording,
          Math.min(settings.maxDurationSec, RUNTIME.maxRecordingSec) * 1000,
        );
      }
    } catch (err) {
      if (currentSession !== session) return;
      recorder.cancel();
      stopWave();
      showMicError(
        err && typeof err === 'object' && 'name' in err && err.name === 'NotFoundError'
          ? "ไม่พบไมโครโฟน"
          : "เปิดไมโครโฟนไม่สำเร็จ",
      );
    }
  }

  function showMicError(message: string) {
    showSkippedHint(message, 2000);
    window.openpood.reportRecordingError();
  }

  function stopWave() {
    cancelAnimationFrame(rafId);
    analyser = null;
    clearTimeout(maxDurationTimer);
  }

  function showSkippedHint(message = "ไม่ได้ยินเสียง", durationMs = SKIPPED_HINT_MS) {
    skippedText.textContent = message;
    setState("skipped");
    skippedTimer = window.setTimeout(() => {
      if (state === "skipped") setState("idle");
    }, durationMs);
  }

  async function finishRecording() {
    if (state !== "recording") return;
    const currentSession = session;
    const mode = pendingMode;
    const durationMs = Date.now() - recordStartedAt;
    const requestId = crypto.randomUUID();
    processingRequestId = requestId;
    stopWave();
    setState("processing");
    try {
      const { buffer, mimeType } = await recorder.stop();
      if (currentSession !== session) return;
      // Nothing said (or an accidental double-tap): skip the API entirely so
      // Whisper can't hallucinate text out of silence.
      if (isSilentRecording(recorder.peakLevel, durationMs)) {
        if (playSound) beep(220);
        showSkippedHint();
        return;
      }
      if (playSound) beep(440);
      let payloadBuffer = buffer;
      let payloadMime = mimeType;
      if (sttEngine === 'local') {
        payloadBuffer = await encodeWav16kMono(buffer);
        payloadMime = 'audio/wav';
      } else if (typeof AudioContext !== 'undefined') {
        try {
          payloadBuffer = await encodeWav16kMono(buffer);
          payloadMime = 'audio/wav';
        } catch {
          // Fall back to the recorded WebM container if browser decoding fails.
          payloadMime = mimeType.split(';')[0]?.trim() || 'audio/webm';
        }
      }
      const result = await window.openpood.runTranscription(requestId, payloadBuffer, payloadMime, durationMs, mode);
      if (currentSession === session && result?.polishFailed) {
        showSkippedHint("เกลาข้อความไม่สำเร็จ ใช้ข้อความดิบ", 2000);
      }
    } catch {
      if (currentSession === session) {
        recorder.cancel();
        window.openpood.reportRecordingError();
      }
    } finally {
      // Cast: TS narrowed `state` to "recording" at the top of the function
      // and can't see that setState() reassigns it. "skipped" must survive so
      // its hint timer, not this block, hides the pill.
      if (currentSession === session && (state as RecorderState) === "processing") setState("idle");
    }
  }

  function cancelRecording() {
    if (state !== "starting" && state !== "recording" && state !== 'processing') return;
    const currentSession = ++session;
    const processing = state === 'processing';
    stopWave();
    recorder.cancel();
    if (processing) {
      void window.openpood.cancelTranscription(processingRequestId).catch(() => undefined).finally(() => {
        if (session === currentSession) setState('idle');
      });
    } else setState("idle");
  }

  function toggleFromHotkey(mode: RecordingMode) {
    if (state === "idle" || state === "skipped") {
      pendingMode = mode;
      showMode(mode);
      beginRecording();
    } else if (state === "recording") {
      finishRecording();
    }
  }

  function endDrag() {
    if (!dragging) return;
    dragging = false;
    window.openpood.widgetDragEnd();
  }

  pill.addEventListener('pointerdown', (event) => {
    if (event.button !== 0 || locked || dragging) return;
    dragging = true;
    pill.setPointerCapture(event.pointerId);
    window.openpood.widgetDragStart();
  });
  pill.addEventListener('pointerup', endDrag);
  pill.addEventListener('pointercancel', endDrag);
  pill.addEventListener('lostpointercapture', endDrag);
  // A release that happened outside the webview still shows up here.
  pill.addEventListener('pointermove', (event) => {
    if (event.buttons === 0) endDrag();
  });
  // No browser menu anywhere in the window; the pill opens the native one.
  window.addEventListener('contextmenu', (event) => event.preventDefault());
  pill.addEventListener('contextmenu', () => window.openpood.widgetShowMenu());

  const unsubscribeToggle = window.openpood.onToggleRecording(toggleFromHotkey);
  const unsubscribeCancel = window.openpood.onCancelRecording(cancelRecording);
  const unsubscribeChanged = window.openpood.onWidgetChanged(() => void refreshWidgetSettings());
  const unsubscribeCategory = window.openpood.onWidgetAppCategory(showAppCategory);
  const unsubscribeSnap = window.openpood.onWidgetSnap((near) => {
    pillWrap.dataset.snap = String(near);
  });
  window.addEventListener('beforeunload', () => {
    ++session;
    stopWave();
    clearTimeout(skippedTimer);
    recorder.cancel();
    unsubscribeToggle();
    unsubscribeCancel();
    unsubscribeChanged();
    unsubscribeCategory();
    unsubscribeSnap();
  }, { once: true });
  showAppCategory("general");
  setState('idle');
  void refreshWidgetSettings();
}
