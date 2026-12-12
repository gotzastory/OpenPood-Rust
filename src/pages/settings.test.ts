import { describe, expect, it } from "vitest";
import {
  OPENROUTER_CHAT_MODELS,
  OPENROUTER_MODELS,
  OPENROUTER_MULTIMODAL_AUDIO_MODELS,
  isOpenRouterMultimodalAudioModel,
  mergeModelOptions,
} from "../lib/transcriptionModels";
import { isSettingsDirty, saveErrorMessage, type SettingsForm } from "./settings";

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
    aiPolishEnabled: false,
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
    expect(isSettingsDirty({ ...base, sttEngine: "local" }, base)).toBe(true);
    expect(isSettingsDirty({ ...base, localModelId: "small-q5_1" }, base)).toBe(true);
    expect(isSettingsDirty({ ...base, localComputeDevice: "cpu" }, base)).toBe(true);
    expect(isSettingsDirty({ ...base, cloudApiEnabled: false }, base)).toBe(true);
    expect(isSettingsDirty({ ...base, apiKey: "sk-x" }, base)).toBe(true);
    expect(isSettingsDirty({ ...base, apiKey: "   " }, base)).toBe(false);
  });
});

describe("OpenRouter model catalogs", () => {
  it("includes new OpenRouter STT models and removes retired IDs", () => {
    const ids = new Set(OPENROUTER_MODELS.map((m) => m.id));
    for (const id of [
      "microsoft/mai-transcribe-2.5",
      "cohere/transcribe-2",
      "cohere/transcribe-2-nano",
      "qwen/qwen-audio-3.1-asr-flash",
      "qwen/qwen-audio-3.1-asr-flash-filetrans",
      "mistralai/voxtral-small-transcribe-3-0:batch",
      "mistralai/voxtral-mini-transcribe-3-0:batch",
    ]) {
      expect(ids.has(id)).toBe(true);
    }
    expect(ids.has("qwen/qwen3-asr-flash-2026-02-10")).toBe(false);
    expect(ids.has("x-ai/grok-stt-1.0")).toBe(false);
  });

  it("distinguishes Dedicated STT from Multimodal Chat audio models", () => {
    expect(isOpenRouterMultimodalAudioModel("microsoft/mai-transcribe-2.5")).toBe(false);
    expect(isOpenRouterMultimodalAudioModel("cohere/transcribe-2")).toBe(false);
    expect(isOpenRouterMultimodalAudioModel("google/gemini-3.5-transcribe")).toBe(false);
    expect(isOpenRouterMultimodalAudioModel("google/gemini-2.5-flash-lite")).toBe(true);
    expect(isOpenRouterMultimodalAudioModel("openai/gpt-audio-mini")).toBe(true);
    expect(OPENROUTER_MULTIMODAL_AUDIO_MODELS.length).toBeGreaterThan(0);
    expect(OPENROUTER_CHAT_MODELS.map((m) => m.id)).toContain("google/gemini-2.5-flash-lite");
    expect(OPENROUTER_CHAT_MODELS.map((m) => m.id)).toContain("deepseek/deepseek-v3.2");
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
