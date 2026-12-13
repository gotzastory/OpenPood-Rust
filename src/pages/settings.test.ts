import { describe, expect, it } from "vitest";
import {
  OPENROUTER_CHAT_MODELS,
  OPENROUTER_MODELS,
  OPENROUTER_MULTIMODAL_AUDIO_MODELS,
  isOpenRouterMultimodalAudioModel,
  mergeModelOptions,
} from "../lib/transcriptionModels";
import {
  isSettingsDirty,
  saveErrorMessage,
  shouldShowApiBaseUrl,
  type SettingsForm,
} from "./settings";

describe("saveErrorMessage", () => {
  it("keeps a Thai validation message from the main process", () => {
    const error = new Error(
      "Error invoking remote method 'settings:set': Error: ค่าการตั้งค่ายาวเกินขีดจำกัด",
    );
    expect(saveErrorMessage(error)).toBe("ค่าการตั้งค่ายาวเกินขีดจำกัด");
  });

  it("replaces an English IPC or system error with a Thai message", () => {
    const error = new Error("Error invoking remote method 'settings:set': Error: EPERM: operation not permitted");
    expect(saveErrorMessage(error)).toBe("บันทึกไม่สำเร็จ กรุณาลองใหม่อีกครั้ง");
  });

  it("falls back to the Thai message for non-Error values", () => {
    expect(saveErrorMessage("boom")).toBe("บันทึกไม่สำเร็จ กรุณาลองใหม่อีกครั้ง");
    expect(saveErrorMessage(undefined)).toBe("บันทึกไม่สำเร็จ กรุณาลองใหม่อีกครั้ง");
  });
});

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
