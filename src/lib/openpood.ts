import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AppCategory,
  AppProfile,
  AppSettings,
  CloudTestResult,
  CorrectionRule,
  HistoryEntry,
  HistoryStats,
  LocalModelInfo,
  LocalModelProgress,
  LocalRuntimeInfo,
  OpenRouterCatalog,
  RecordingMode,
  TestCloudRequest,
  TranscribeResult,
  UsageResult,
  WidgetState,
} from "../types";
import type { UpdateStatus } from "./updateTypes";

function onEvent<T>(event: string, callback: (payload: T) => void): () => void {
  let unlisten: UnlistenFn | undefined;
  let disposed = false;
  void listen<T>(event, (e) => callback(e.payload)).then((fn) => {
    // Cleanup can run before listen() resolves.
    if (disposed) void fn();
    else unlisten = fn;
  });
  return () => {
    disposed = true;
    void unlisten?.();
  };
}

export const openpood = {
  /** Cancels the run started with the same `requestId`, even if it has not reached the backend yet. */
  cancelTranscription: (requestId: string): Promise<void> =>
    invoke("cancel_transcription", { requestId }),
  reportRecordingError: (): void => {
    void invoke("report_recording_error");
  },
  getUpdateStatus: (): Promise<UpdateStatus> => invoke("get_update_status"),
  checkForUpdates: (): Promise<UpdateStatus> => invoke("check_for_updates"),
  downloadUpdate: (): Promise<UpdateStatus> => invoke("download_update"),
  installUpdate: (): Promise<UpdateStatus> => invoke("install_update"),
  getWhatsNew: (): Promise<{ version: string } | null> => invoke("get_whats_new"),
  ackWhatsNew: (version: string): Promise<void> => invoke("ack_whats_new", { version }),
  onUpdateStatus: (callback: (status: UpdateStatus) => void) =>
    onEvent<UpdateStatus>("updater:status", callback),
  getSettings: (): Promise<AppSettings> => invoke("get_settings"),
  /** `widget` may hold just the fields that change. */
  setSettings: (
    partial: Partial<Omit<AppSettings, "widget">> & { widget?: Partial<AppSettings["widget"]> },
  ): Promise<AppSettings> =>
    invoke("set_settings", { partial }),
  fetchOpenRouterModels: (): Promise<OpenRouterCatalog> =>
    invoke("fetch_openrouter_models"),
  testCloudConnection: (request: TestCloudRequest): Promise<CloudTestResult> =>
    invoke("test_cloud_connection", { request }),
  runTranscription: async (
    requestId: string,
    buffer: ArrayBuffer,
    mimeType: string,
    durationMs: number,
    mode: RecordingMode = "dictate",
  ): Promise<TranscribeResult> => {
    // Raw body: a JSON number array of a long recording is several times its size.
    return invoke("run_transcription", new Uint8Array(buffer), {
      headers: {
        "request-id": requestId,
        "mime-type": mimeType,
        "duration-ms": String(durationMs),
        mode,
      },
    });
  },
  onToggleRecording: (callback: (mode: RecordingMode) => void) =>
    onEvent<RecordingMode>("hotkey:toggle-recording", callback),
  onCancelRecording: (callback: () => void) =>
    onEvent<null>("hotkey:cancel-recording", () => callback()),
  /** Fires after widget settings or a hotkey change; re-read them with getSettings. */
  onWidgetChanged: (callback: () => void) =>
    onEvent<null>("widget:changed", () => callback()),
  onWidgetAppCategory: (callback: (category: AppCategory) => void) =>
    onEvent<AppCategory>("widget:app-category", callback),
  // Dragging and the context menu run in the backend, so the widget never takes focus.
  widgetDragStart: (): void => {
    void invoke("widget_drag_start");
  },
  widgetDragEnd: (): void => {
    void invoke("widget_drag_end");
  },
  widgetShowMenu: (): void => {
    void invoke("widget_show_menu");
  },
  /** True while a dragged widget is close enough to snap to a dock. */
  onWidgetSnap: (callback: (near: boolean) => void) =>
    onEvent<boolean>("widget:snap", callback),
  setRecordingState: (state: WidgetState): void => {
    void invoke("set_recording_state", { state });
  },
  onNavigate: (callback: (route: string) => void) =>
    onEvent<string>("nav:goto", callback),
  onHistoryUpdated: (callback: () => void) =>
    onEvent<null>("history:updated", () => callback()),
  /** Fires after a save changes the provider base URL or API key. */
  onProviderChanged: (callback: () => void) =>
    onEvent<null>("provider:changed", () => callback()),
  listHistory: (): Promise<HistoryEntry[]> => invoke("list_history"),
  historyStats: (): Promise<HistoryStats> => invoke("history_stats"),
  /** null when the provider is not OpenRouter. */
  getUsage: (): Promise<UsageResult | null> => invoke("get_usage"),
  clearHistory: (): Promise<HistoryEntry[]> => invoke("clear_history"),
  deleteHistoryEntry: (id: string): Promise<HistoryEntry[]> =>
    invoke("delete_history_entry", { id }),
  listDictionary: (): Promise<string[]> => invoke("list_dictionary"),
  setDictionary: (words: string[]): Promise<string[]> =>
    invoke("set_dictionary", { words }),
  listCorrections: (): Promise<CorrectionRule[]> => invoke("list_corrections"),
  setCorrections: (rules: CorrectionRule[]): Promise<CorrectionRule[]> =>
    invoke("set_corrections", { rules }),
  listAppProfiles: (): Promise<AppProfile[]> => invoke("list_app_profiles"),
  upsertAppProfile: (profile: AppProfile): Promise<AppProfile[]> =>
    invoke("upsert_app_profile", { profile }),
  deleteAppProfile: (processName: string): Promise<AppProfile[]> =>
    invoke("delete_app_profile", { processName }),
  listLocalModels: (): Promise<LocalModelInfo[]> => invoke("list_local_models"),
  downloadLocalModel: (modelId: string): Promise<LocalModelInfo> =>
    invoke("download_local_model", { modelId }),
  cancelLocalModelDownload: (modelId: string): Promise<boolean> =>
    invoke("cancel_local_model_download", { modelId }),
  deleteLocalModel: (modelId: string): Promise<void> =>
    invoke("delete_local_model", { modelId }),
  getLocalRuntimeInfo: (): Promise<LocalRuntimeInfo> =>
    invoke("get_local_runtime_info"),
  onLocalModelProgress: (callback: (progress: LocalModelProgress) => void) =>
    onEvent<LocalModelProgress>("local-model:progress", callback),
};

export type OpenPoodApi = typeof openpood;

export function installOpenPoodBridge(): void {
  window.openpood = openpood;
}
