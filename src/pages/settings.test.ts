import { createElement, isValidElement, type ReactElement, type ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import type { WidgetSettings } from "../types";
import {
  OPENROUTER_CHAT_MODELS,
  OPENROUTER_MODELS,
  OPENROUTER_MULTIMODAL_AUDIO_MODELS,
  isOpenRouterMultimodalAudioModel,
  mergeModelOptions,
} from "../lib/transcriptionModels";
import {
  isSettingsDirty,
  shouldShowApiBaseUrl,
  WidgetCard,
  type SettingsForm,
} from "./settings";

describe("isSettingsDirty", () => {
  const base: SettingsForm = {
    apiKey: "",
    hasApiKey: true,
    apiBaseUrl: "https://openrouter.ai/api/v1",
    model: "m",
    language: "",
    translateTargetLang: "en",
    stripFillersEnabled: true,
    thaiMaiYamokEnabled: true,
    allowQuestionMark: true,
    aiPolishEnabled: false,
    polishCustomRules: "",
    chatModel: "c",
    micDeviceId: "",
    maxDurationSec: 120,
    playSound: true,
    launchAtStartup: false,
    saveHistory: true,
    sttEngine: "cloud",
    localModelId: "large-v3-turbo-q5_0",
    localComputeDevice: "auto",
    cloudApiEnabled: true,
  };

  it("is clean when nothing changed or before load", () => {
    expect(isSettingsDirty(base, { ...base })).toBe(false);
    expect(isSettingsDirty(null, base)).toBe(false);
    expect(isSettingsDirty(base, null)).toBe(false);
  });

  it("is dirty after a field change or a typed API key", () => {
    expect(isSettingsDirty({ ...base, maxDurationSec: 60 }, base)).toBe(true);
    expect(isSettingsDirty({ ...base, playSound: false }, base)).toBe(true);
    expect(isSettingsDirty({ ...base, thaiMaiYamokEnabled: false }, base)).toBe(true);
    expect(isSettingsDirty({ ...base, allowQuestionMark: false }, base)).toBe(true);
    expect(isSettingsDirty({ ...base, polishCustomRules: "ห้ามแก้ชื่อ" }, base)).toBe(true);
    expect(isSettingsDirty({ ...base, sttEngine: "local" }, base)).toBe(true);
    expect(isSettingsDirty({ ...base, localModelId: "small-q5_1" }, base)).toBe(true);
    expect(isSettingsDirty({ ...base, localComputeDevice: "cpu" }, base)).toBe(true);
    expect(isSettingsDirty({ ...base, cloudApiEnabled: false }, base)).toBe(true);
    expect(isSettingsDirty({ ...base, apiKey: "sk-x" }, base)).toBe(true);
    expect(isSettingsDirty({ ...base, apiKey: "   " }, base)).toBe(false);
  });
});

describe("OpenRouter model catalogs", () => {
  it("provides minimal OpenRouter offline fallback defaults", () => {
    expect(OPENROUTER_MODELS.map((m) => m.id)).toEqual(["microsoft/mai-transcribe-2.5"]);
    expect(OPENROUTER_MULTIMODAL_AUDIO_MODELS.map((m) => m.id)).toEqual([
      "google/gemini-2.5-flash-lite",
    ]);
    expect(OPENROUTER_CHAT_MODELS.map((m) => m.id)).toEqual([
      "google/gemini-2.5-flash-lite",
    ]);
  });

  it("distinguishes Dedicated STT from Multimodal Chat audio models using live catalog metadata", () => {
    expect(isOpenRouterMultimodalAudioModel("microsoft/mai-transcribe-2.5")).toBe(false);
    expect(isOpenRouterMultimodalAudioModel("cohere/transcribe-2")).toBe(false);
    expect(isOpenRouterMultimodalAudioModel("google/gemini-3.5-transcribe")).toBe(false);
    expect(isOpenRouterMultimodalAudioModel("google/gemini-2.5-flash-lite")).toBe(true);
    expect(isOpenRouterMultimodalAudioModel("openai/gpt-audio-mini")).toBe(true);

    const liveCatalog = {
      sttModels: [{ id: "microsoft/mai-transcribe-2.5", name: "MAI 2.5" }],
      multimodalAudioModels: [
        { id: "thinkingmachines/inkling", name: "Inkling" },
        { id: "xiaomi/mimo-v2.6-flash", name: "MiMo v2.6 Flash" },
      ],
    };
    expect(isOpenRouterMultimodalAudioModel("thinkingmachines/inkling", liveCatalog)).toBe(true);
    expect(isOpenRouterMultimodalAudioModel("xiaomi/mimo-v2.6-flash", liveCatalog)).toBe(true);
    expect(isOpenRouterMultimodalAudioModel("microsoft/mai-transcribe-2.5", liveCatalog)).toBe(false);
  });

  it("hides API Base URL for preset providers and shows it only for custom", () => {
    expect(shouldShowApiBaseUrl("openrouter")).toBe(false);
    expect(shouldShowApiBaseUrl("openai")).toBe(false);
    expect(shouldShowApiBaseUrl("gemini")).toBe(false);
    expect(shouldShowApiBaseUrl("elevenlabs")).toBe(false);
    expect(shouldShowApiBaseUrl("custom")).toBe(true);
  });

  it("merges live OpenRouter models without duplicating presets", () => {
    const merged = mergeModelOptions(
      [{ id: "microsoft/mai-transcribe-2.5", name: "Preset Label" }],
      [
        { id: "microsoft/mai-transcribe-2.5", name: "Live Label" },
        { id: "cohere/transcribe-2", name: "Cohere Live" },
      ],
    );
    expect(merged).toEqual([
      { id: "microsoft/mai-transcribe-2.5", name: "Preset Label" },
      { id: "cohere/transcribe-2", name: "Cohere Live" },
    ]);
  });
});

describe("WidgetCard", () => {
  const widget: WidgetSettings = {
    display: "auto-hide",
    dock: "bottom-center",
    x: 0.5,
    y: 1,
    monitor: "",
    snap: true,
    locked: false,
    showModeBadge: true,
    showAppBadge: true,
    theme: "auto",
  };

  type Element = ReactElement<Record<string, any>>;
  function elements(node: ReactNode, out: Element[] = []): Element[] {
    if (Array.isArray(node)) {
      for (const child of node) elements(child, out);
    } else if (isValidElement(node)) {
      const el = node as Element;
      out.push(el);
      elements(el.props.children, out);
    }
    return out;
  }

  const render = (patch: Partial<WidgetSettings> = {}) =>
    renderToStaticMarkup(
      createElement(WidgetCard, { widget: { ...widget, ...patch }, onChange: () => {} }),
    );

  it("marks the saved dock, and says when the position is custom", () => {
    const html = render({ dock: "top-right" });
    expect(html.match(/aria-pressed="true"/g)).toHaveLength(1);
    expect(html).toContain('aria-label="บนขวา" aria-pressed="true"');
    expect(html).not.toContain("ตำแหน่งกำหนดเอง");

    const custom = render({ dock: "custom" });
    expect(custom).not.toContain('aria-pressed="true"');
    expect(custom).toContain("ตำแหน่งกำหนดเอง");
  });

  it("sends only the field each control changes", () => {
    const onChange = vi.fn();
    const all = elements(WidgetCard({ widget, onChange }));
    const byId = (id: string) => all.find((el) => el.props.id === id)!;
    const byLabel = (label: string) => all.find((el) => el.props.label === label)!;
    const dock = all.find((el) => el.props["aria-label"] === "บนซ้าย")!;
    const reset = all.find(
      (el) => el.type === "button" && String(el.props.className).includes("btn-ghost"),
    )!;

    byId("settings-widget-display").props.onChange({ target: { value: "always" } });
    dock.props.onClick();
    reset.props.onClick();
    byLabel("Magnetic Snap").props.onChange(false);
    byLabel("ล็อกตำแหน่งวิดเจ็ต").props.onChange(true);
    byLabel("แสดงป้ายโหมด").props.onChange(false);
    byLabel("แสดงป้ายโปรไฟล์แอป").props.onChange(false);
    byId("settings-widget-theme").props.onChange({ target: { value: "dark" } });

    expect(onChange.mock.calls.map(([patch]) => patch)).toEqual([
      { display: "always" },
      { dock: "top-left" },
      { dock: "bottom-center", monitor: "" },
      { snap: false },
      { locked: true },
      { showModeBadge: false },
      { showAppBadge: false },
      { theme: "dark" },
    ]);
  });
});
