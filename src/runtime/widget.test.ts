import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { mountWidget } from './widget';

const mocks = vi.hoisted(() => ({ start: vi.fn(), stop: vi.fn(), cancel: vi.fn() }));
vi.mock('./recorder', () => ({
  isSilentRecording: () => false,
  MicRecorder: class { start = mocks.start; stop = mocks.stop; cancel = mocks.cancel; peakLevel = 0.5; },
}));

let toggle: (mode: 'dictate' | 'translate') => void;
let cancel: () => void;
let unload: () => void;
let pill: { dataset: Record<string, string> };
let modeBadge: { textContent: string; hidden: boolean; dataset: Record<string, string> };
let appBadge: { innerHTML: string; hidden: boolean };
let idleHotkey: { textContent: string };
let widgetChanged: () => void;
let appCategory: (category: 'code' | 'chat') => void;
let skippedText: { textContent: string };
let api: {
  getSettings: ReturnType<typeof vi.fn>; setRecordingState: ReturnType<typeof vi.fn>; runTranscription: ReturnType<typeof vi.fn>;
  cancelTranscription: ReturnType<typeof vi.fn>; reportRecordingError: ReturnType<typeof vi.fn>;
};
const settings = { playSound: false, micDeviceId: '', maxDurationSec: 120 };
const analyser = { getByteFrequencyData: (data: Uint8Array) => data.fill(0) };

beforeEach(() => {
  vi.useFakeTimers(); vi.resetAllMocks();
  mocks.start.mockResolvedValue({ deviceLabel: 'Test mic', analyser });
  mocks.stop.mockResolvedValue({ buffer: new ArrayBuffer(10), mimeType: 'audio/webm' });
  api = {
    getSettings: vi.fn().mockResolvedValue(settings), setRecordingState: vi.fn(),
    runTranscription: vi.fn().mockResolvedValue({ ok: true }), cancelTranscription: vi.fn().mockResolvedValue(undefined), reportRecordingError: vi.fn(),
  };
  pill = { dataset: { state: 'idle' } };
  skippedText = { textContent: '' };
  modeBadge = { textContent: '', hidden: false, dataset: {} };
  appBadge = { innerHTML: '', hidden: false };
  idleHotkey = { textContent: '' };
  const elements: Record<string, unknown> = { 'pill-wrap': pill, 'mic-label': { textContent: '' }, 'skipped-text': skippedText,
    'mode-badge': modeBadge, 'app-badge': appBadge, 'idle-hotkey': idleHotkey, wave: {
    width: 160, height: 28, getContext: () => ({ clearRect: vi.fn(), beginPath: vi.fn(), roundRect: vi.fn(), fill: vi.fn() }),
  } };
  vi.stubGlobal('document', { getElementById: (id: string) => elements[id] });
  vi.stubGlobal('window', {
    setTimeout: (...args: Parameters<typeof setTimeout>) => setTimeout(...args),
    openpood: {
      ...api,
      onToggleRecording: (callback: typeof toggle) => { toggle = callback; return vi.fn(); },
      onCancelRecording: (callback: typeof cancel) => { cancel = callback; return vi.fn(); },
      onWidgetChanged: (callback: typeof widgetChanged) => { widgetChanged = callback; return vi.fn(); },
      onWidgetAppCategory: (callback: typeof appCategory) => { appCategory = callback; return vi.fn(); },
    },
    addEventListener: (_event: string, callback: typeof unload) => { unload = callback; },
  });
  vi.stubGlobal('requestAnimationFrame', vi.fn().mockReturnValue(1));
  vi.stubGlobal('cancelAnimationFrame', vi.fn());
  mountWidget({ innerHTML: '' } as HTMLElement);
  api.getSettings.mockClear(); // mount reads the widget settings once
});
afterEach(() => { unload(); vi.useRealTimers(); vi.unstubAllGlobals(); });

describe('widget asynchronous transitions', () => {
  it('locks the start state before settings/microphone await', async () => {
    let resolve!: (value: typeof settings) => void;
    api.getSettings.mockImplementation(() => new Promise((next) => { resolve = next; }));
    toggle('dictate'); toggle('translate');
    expect(api.getSettings).toHaveBeenCalledOnce();
    expect(pill.dataset.state).toBe('starting');
    resolve(settings);
    await vi.advanceTimersByTimeAsync(0);
    expect(mocks.start).toHaveBeenCalledOnce();
    expect(pill.dataset.state).toBe('recording');
  });
  it('does not open microphone when Escape cancels pending settings', async () => {
    let resolve!: (value: typeof settings) => void;
    api.getSettings.mockImplementation(() => new Promise((next) => { resolve = next; }));
    toggle('dictate'); cancel(); resolve(settings);
    await vi.advanceTimersByTimeAsync(0);
    expect(mocks.start).not.toHaveBeenCalled();
    expect(pill.dataset.state).toBe('idle');
  });
  it('releases recorder after a setup failure', async () => {
    mocks.start.mockRejectedValue(new Error('audio context failed'));
    toggle('dictate'); await vi.advanceTimersByTimeAsync(0);
    expect(mocks.cancel).toHaveBeenCalledOnce();
    expect(pill.dataset.state).toBe('skipped');
    expect(skippedText.textContent).toBe('เปิดไมโครโฟนไม่สำเร็จ');
    expect(api.reportRecordingError).toHaveBeenCalledOnce();
    await vi.advanceTimersByTimeAsync(2000);
    expect(pill.dataset.state).toBe('idle');
  });
  it('falls back only when the saved device is missing', async () => {
    api.getSettings.mockResolvedValue({ ...settings, micDeviceId: 'missing-device' });
    mocks.start.mockRejectedValueOnce(new DOMException('missing', 'NotFoundError'));
    toggle('dictate'); await vi.advanceTimersByTimeAsync(0);
    expect(mocks.start.mock.calls).toEqual([['missing-device'], []]);
    expect(pill.dataset.state).toBe('recording');
  });
  it('does not retry microphone permission denial', async () => {
    api.getSettings.mockResolvedValue({ ...settings, micDeviceId: 'device' });
    mocks.start.mockRejectedValue(new DOMException('denied', 'NotAllowedError'));
    toggle('dictate'); await vi.advanceTimersByTimeAsync(0);
    expect(mocks.start).toHaveBeenCalledOnce();
    expect(pill.dataset.state).toBe('skipped');
  });
  it('stops capture without waiting for another settings IPC', async () => {
    toggle('dictate'); await vi.advanceTimersByTimeAsync(0);
    await vi.advanceTimersByTimeAsync(500);
    toggle('dictate'); await vi.advanceTimersByTimeAsync(0);
    expect(api.getSettings).toHaveBeenCalledOnce();
    expect(mocks.stop).toHaveBeenCalledOnce();
    expect(api.runTranscription).toHaveBeenCalledOnce();
    expect(pill.dataset.state).toBe('idle');
  });
  it('waits for processing cancellation before allowing a new recording', async () => {
    let finish!: () => void;
    let cancelled!: () => void;
    api.runTranscription.mockImplementation(() => new Promise<void>((resolve) => { finish = resolve; }));
    api.cancelTranscription.mockImplementation(() => new Promise<void>((resolve) => { cancelled = resolve; }));
    toggle('dictate'); await vi.advanceTimersByTimeAsync(0);
    await vi.advanceTimersByTimeAsync(500);
    toggle('dictate'); await vi.advanceTimersByTimeAsync(0);
    cancel(); toggle('dictate');
    expect(api.cancelTranscription).toHaveBeenCalledWith(api.runTranscription.mock.calls[0][0]);
    expect(mocks.start).toHaveBeenCalledOnce();
    expect(pill.dataset.state).toBe('processing');
    finish(); cancelled(); await vi.advanceTimersByTimeAsync(0);
    expect(pill.dataset.state).toBe('idle');
    toggle('dictate'); await vi.advanceTimersByTimeAsync(0);
    expect(mocks.start).toHaveBeenCalledTimes(2);
  });
  it('shows polish-failed fallback hint for 2 seconds when polishFailed is true', async () => {
    api.runTranscription.mockResolvedValue({ ok: true, text: 'raw', pasted: true, polishFailed: true });
    toggle('dictate'); await vi.advanceTimersByTimeAsync(0);
    await vi.advanceTimersByTimeAsync(500);
    toggle('dictate'); await vi.advanceTimersByTimeAsync(0);
    expect(pill.dataset.state).toBe('skipped');
    expect(skippedText.textContent).toBe('เกลาข้อความไม่สำเร็จ ใช้ข้อความดิบ');
    await vi.advanceTimersByTimeAsync(1999);
    expect(pill.dataset.state).toBe('skipped');
    await vi.advanceTimersByTimeAsync(1);
    expect(pill.dataset.state).toBe('idle');
  });
  it('keeps the run mode on the badge and returns to Dictate when idle', async () => {
    toggle('translate'); await vi.advanceTimersByTimeAsync(0);
    expect(modeBadge.textContent).toBe('Translate');
    cancel();
    expect(modeBadge.textContent).toBe('Dictate');
  });
  it('shows the app category it is told', () => {
    expect(appBadge.innerHTML).toContain('General');
    appCategory('code');
    expect(appBadge.innerHTML).toContain('<span>Code</span>');
  });
  it('applies widget settings when they change', async () => {
    api.getSettings.mockResolvedValue({ ...settings, hotkey: 'Control+Space', widget: {
      display: 'always', theme: 'dark', dock: 'top-left', x: 0, y: 1, showModeBadge: false, showAppBadge: true,
    } });
    widgetChanged(); await vi.advanceTimersByTimeAsync(0);
    expect(pill.dataset).toMatchObject({ display: 'always', theme: 'dark', flip: 'true' });
    expect(modeBadge.hidden).toBe(true);
    expect(appBadge.hidden).toBe(false);
    expect(idleHotkey.textContent).toBe('Ctrl+Space');
  });
});
