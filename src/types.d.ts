import type { OpenPoodApi } from './lib/openpood';

export type SttEngine = "cloud" | "local";

export type ComputeDevice = "auto" | "gpu" | "cpu";

export type LocalEngineKind = "whisperGgml" | "paxaOnnx" | "fastConformerOnnx" | "visaiOnnx";

export interface LocalModelInfo {
  id: string;
  filename: string;
  label: string;
  description: string;
  sizeBytes: number;
  ramMb: number;
  recommended: boolean;
  installed: boolean;
  downloading: boolean;
  partialBytes: number;
  filePath?: string;
  engineKind?: LocalEngineKind;
  licenseId?: string;
  licenseAttribution?: string;
  licenseSourceUrl?: string;
  licenseNotice?: string;
}

export type LocalModelProgressState =
  | "downloading"
  | "verifying"
  | "ready"
  | "cancelled"
  | "error";

export interface LocalModelProgress {
  modelId: string;
  state: LocalModelProgressState;
  downloadedBytes: number;
  totalBytes: number;
  speedBps: number;
  error?: string;
}

export interface LocalRuntimeInfo {
  compiledWithVulkan: boolean;
  activeBackend?: string;
  loadedModelId?: string;
  fallbackReason?: string;
}

export type WidgetDock =
  | "top-left"
  | "top-center"
  | "top-right"
  | "bottom-left"
  | "bottom-center"
  | "bottom-right"
  | "custom";

export interface WidgetSettings {
  display: "auto-hide" | "always";
  dock: WidgetDock;
  /** 0–1 share of the free space; used when dock is "custom". */
  x: number;
  y: number;
  /** Monitor device name; "" is the primary monitor. */
  monitor: string;
  snap: boolean;
  locked: boolean;
  showModeBadge: boolean;
  showAppBadge: boolean;
  theme: "auto" | "light" | "dark";
}

export interface AppSettings {
  apiKey: string;
  /** Always true on reads: the main process redacts apiKey to '' and reports
   * whether one is saved via this flag. Never sent when saving. */
  hasApiKey: boolean;
  apiBaseUrl: string;
  model: string;
  hotkey: string;
  language: string;
  micDeviceId: string;
  launchAtStartup: boolean;
  playSound: boolean;
  maxDurationSec: number;
  onboardingCompleted: boolean;
  stripFillersEnabled: boolean;
  thaiMaiYamokEnabled: boolean;
  allowQuestionMark: boolean;
  aiPolishEnabled: boolean;
  polishCustomRules: string;
  chatModel: string;
  rawDictateHotkey: string;
  translateHotkey: string;
  translateTargetLang: string;
  /** When false, new transcripts are not written to history. Existing entries stay until cleared. */
  saveHistory: boolean;
  sttEngine?: SttEngine;
  localModelId?: string;
  localComputeDevice?: ComputeDevice;
  localIdleUnloadSec?: number;
  cloudApiEnabled?: boolean;
  widget?: WidgetSettings;
}

export type RecordingMode = "dictate" | "dictate-raw" | "translate";

export interface TranscribeResult {
  ok: boolean;
  text?: string;
  error?: string;
  /** false when the foreground window changed mid-request and the text was
   * left on the clipboard instead of pasted. */
  pasted?: boolean;
  polishFailed?: boolean;
}

export type WidgetState = "idle" | "starting" | "recording" | "processing" | "skipped";

export interface HistoryEntry {
  id: string;
  text: string;
  model: string;
  timestamp: number;
  durationMs: number;
  wordCount: number;
}

export interface HistoryStats {
  sessions: number;
  totalWords: number;
  totalMinutes: number;
  wpm: number;
  unreadable?: boolean;
}

/** Amounts are OpenRouter credits (1 credit = 1 USD). */
export interface OpenRouterUsage {
  daily: number;
  weekly: number;
  monthly: number;
  total: number;
  keyLimitRemaining: number | null;
  balance: number | null;
}

export type UsageResult =
  | { ok: true; usage: OpenRouterUsage }
  | { ok: false; error: string };

export interface OpenRouterModelItem {
  id: string;
  name: string;
}

export interface OpenRouterCatalog {
  sttModels: OpenRouterModelItem[];
  multimodalAudioModels: OpenRouterModelItem[];
  chatModels: OpenRouterModelItem[];
  sttPromptSupport?: Record<string, boolean>;
  fetchedAt?: number;
  cached?: boolean;
}

export interface TestCloudRequest {
  apiKey?: string;
  apiBaseUrl: string;
  model: string;
  chatModel: string;
  language?: string;
  testStt: boolean;
  testChat: boolean;
}

export interface CloudTestResult {
  ok: boolean;
  summary: string;
  sttOk?: boolean;
  sttDetail?: string;
  chatOk?: boolean;
  chatDetail?: string;
}

export interface CorrectionRule {
  from: string;
  to: string;
  spaceBetween?: boolean;
}

export type AppCategory = "email" | "chat" | "code" | "docs" | "general";

export type PolishTone = "default" | "formal" | "casual" | "concise";

export interface AppProfile {
  processName: string;
  displayName: string;
  category: AppCategory;
  polishEnabled: boolean;
  tone: PolishTone;
}

declare global {
  interface Window {
    openpood: OpenPoodApi;
  }
}
