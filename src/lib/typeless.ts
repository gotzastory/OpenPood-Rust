import { getVersion } from "@tauri-apps/api/app";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AppProfile,
  AppSettings,
  CorrectionRule,
  HistoryEntry,
  HistoryStats,
  RecordingMode,
  TranscribeResult,
  UsageResult,
  WidgetState,
} from "../types";
import type { UpdateStatus } from "./updateTypes";

// Auto-updater is Phase 2 of the Tauri port: report "disabled" with the real
// app version so the Settings update panel renders like the Electron one.
let idleUpdate: Promise<UpdateStatus> | undefined;
function idleUpdateStatus(): Promise<UpdateStatus> {
  idleUpdate ??= getVersion()
    .catch(() => "0.0.0")
    .then((currentVersion): UpdateStatus => ({ phase: "disabled", currentVersion, busy: false }));
  return idleUpdate;
}

function onEvent<T>(event: string, callback: (payload: T) => void): () => void {
  let unlisten: UnlistenFn | undefined;
  void listen<T>(event, (e) => callback(e.payload)).then((fn) => {
    unlisten = fn;
  });
  return () => {
    void unlisten?.();
  };
}

export const typeless = {
  cancelTranscription: (requestId: string): Promise<void> =>
    invoke("cancel_transcription", { requestId }),
  reportRecordingError: (): void => {
    void invoke("report_recording_error");
  },
  getUpdateStatus: idleUpdateStatus,
  checkForUpdates: idleUpdateStatus,
  downloadUpdate: idleUpdateStatus,
  installUpdate: idleUpdateStatus,
  onUpdateStatus: (_callback: (status: UpdateStatus) => void) => () => {},
  getSettings: (): Promise<AppSettings> => invoke("get_settings"),
  setSettings: (partial: Partial<AppSettings>): Promise<AppSettings> =>
    invoke("set_settings", { partial }),
  openMainWindow: (route = "/"): Promise<void> =>
    invoke("open_main_window", { route }),
  runTranscription: async (
    requestId: string,
    buffer: ArrayBuffer,
    mimeType: string,
    durationMs: number,
    mode: RecordingMode = "dictate",
  ): Promise<TranscribeResult> => {
    const audio = Array.from(new Uint8Array(buffer));
    return invoke("run_transcription", {
      requestId,
      audio,
      mimeType,
      durationMs,
      mode,
    });
  },
  onToggleRecording: (callback: (mode: RecordingMode) => void) =>
    onEvent<RecordingMode>("hotkey:toggle-recording", callback),
  onCancelRecording: (callback: () => void) =>
    onEvent<null>("hotkey:cancel-recording", () => callback()),
  setRecordingState: (state: WidgetState): void => {
    void invoke("set_recording_state", { state });
  },
  onNavigate: (callback: (route: string) => void) =>
    onEvent<string>("nav:goto", callback),
  onHistoryUpdated: (callback: () => void) =>
    onEvent<null>("history:updated", () => callback()),
  onProviderChanged: (callback: () => void) =>
    onEvent<null>("provider:changed", () => callback()),
  listHistory: (): Promise<HistoryEntry[]> => invoke("list_history"),
  historyStats: (): Promise<HistoryStats> => invoke("history_stats"),
  getUsage: (): Promise<UsageResult | null> => invoke("get_usage"),
  clearHistory: (): Promise<HistoryEntry[]> => invoke("clear_history"),
  listDictionary: (): Promise<string[]> => invoke("list_dictionary"),
  setDictionary: (words: string[]): Promise<string[]> =>
    invoke("set_dictionary", { words }),
  listCorrections: (): Promise<CorrectionRule[]> => invoke("list_corrections"),
  setCorrections: (rules: CorrectionRule[]): Promise<CorrectionRule[]> =>
    invoke("set_corrections", { rules }),
  listAppProfiles: async (): Promise<AppProfile[]> => [],
  setAppProfiles: async (profiles: AppProfile[]): Promise<AppProfile[]> =>
    profiles,
};

export type TypelessApi = typeof typeless;

export function installTypelessBridge(): void {
  window.typeless = typeless;
}
