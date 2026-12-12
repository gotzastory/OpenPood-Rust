import { describe, expect, it } from "vitest";
import type { LocalModelInfo, LocalModelProgress } from "../types";
import {
  deriveModelCardState,
  describeRuntimeStatus,
  formatMb,
  formatSpeed,
  modelDisplayMeta,
} from "./LocalModelManager";

const BASE_MODEL: LocalModelInfo = {
  id: "large-v3-turbo-q5_0",
  filename: "ggml-large-v3-turbo-q5_0.bin",
  label: "Large v3 Turbo (Q5_0)",
  description: "default",
  sizeBytes: 574_041_195,
  ramMb: 1200,
  recommended: true,
  installed: false,
  downloading: false,
  partialBytes: 0,
};

describe("deriveModelCardState", () => {
  it("returns all 7 UI spec states accurately", () => {
    expect(deriveModelCardState(BASE_MODEL, "large-v3-turbo-q5_0")).toBe("not_downloaded");

    expect(
      deriveModelCardState({ ...BASE_MODEL, partialBytes: 100_000_000 }, "large-v3-turbo-q5_0"),
    ).toBe("partial");

    const downloading: LocalModelProgress = {
      modelId: BASE_MODEL.id,
      state: "downloading",
      downloadedBytes: 50_000_000,
      totalBytes: BASE_MODEL.sizeBytes,
      speedBps: 10_000_000,
    };
    expect(deriveModelCardState(BASE_MODEL, BASE_MODEL.id, downloading)).toBe("downloading");
    expect(deriveModelCardState({ ...BASE_MODEL, downloading: true }, BASE_MODEL.id)).toBe(
      "downloading",
    );

    const verifying: LocalModelProgress = {
      ...downloading,
      state: "verifying",
      downloadedBytes: BASE_MODEL.sizeBytes,
    };
    expect(deriveModelCardState(BASE_MODEL, BASE_MODEL.id, verifying)).toBe("verifying");

    expect(deriveModelCardState({ ...BASE_MODEL, installed: true }, "small-q5_1")).toBe("ready");
    expect(deriveModelCardState({ ...BASE_MODEL, installed: true }, BASE_MODEL.id)).toBe("active");

    const errored: LocalModelProgress = {
      ...downloading,
      state: "error",
      error: "SHA-256 ไม่ตรง",
    };
    expect(deriveModelCardState(BASE_MODEL, BASE_MODEL.id, errored)).toBe("error");
  });
});

describe("describeRuntimeStatus", () => {
  it("maps unloaded, vulkan, cpu fallback, and cpu-selected states", () => {
    expect(describeRuntimeStatus(null).dotClass).toBe("status-neutral");
    expect(
      describeRuntimeStatus({ compiledWithVulkan: true }).dotClass,
    ).toBe("status-neutral");

    const gpu = describeRuntimeStatus({
      compiledWithVulkan: true,
      activeBackend: "vulkan",
      loadedModelId: "large-v3-turbo-q5_0",
    });
    expect(gpu.dotClass).toBe("status-success");
    expect(gpu.text).toContain("Vulkan GPU");

    const fallback = describeRuntimeStatus({
      compiledWithVulkan: true,
      activeBackend: "cpu",
      loadedModelId: "large-v3-turbo-q5_0",
      fallbackReason: "VRAM ไม่พอ",
    });
    expect(fallback.dotClass).toBe("status-warning");
    expect(fallback.detail).toBe("VRAM ไม่พอ");

    const cpu = describeRuntimeStatus({
      compiledWithVulkan: true,
      activeBackend: "cpu",
      loadedModelId: "small-q5_1",
    });
    expect(cpu.dotClass).toBe("status-info");
    expect(cpu.detail).toBeUndefined();
  });
});

describe("formatters", () => {
  it("formats MB and download speeds cleanly", () => {
    expect(formatMb(0)).toBe("0 MB");
    expect(formatMb(574_041_195)).toBe("547 MB");
    expect(formatSpeed(0)).toBe("");
    expect(formatSpeed(14.2 * 1024 * 1024)).toBe("14.2 MB/s");
    expect(formatSpeed(512 * 1024)).toBe("512 KB/s");
  });
});

describe("modelDisplayMeta", () => {
  it("labels Thai fine-tuned models with Thai-only badges and sizes", () => {
    const typhoon = modelDisplayMeta({
      ...BASE_MODEL,
      id: "typhoon-whisper-turbo-q5_0",
      filename: "ggml-typhoon-whisper-turbo-q5_0.bin",
      label: "Typhoon Whisper Turbo (Q5_0)",
      recommended: false,
    });
    expect(typhoon.sizeLabel).toBe("~574 MB");
    expect(typhoon.badges.some((b) => b.text === "เฉพาะภาษาไทย" && b.accent)).toBe(true);

    const distill = modelDisplayMeta({
      ...BASE_MODEL,
      id: "distill-whisper-th-large-v3-q8_0",
      filename: "ggml-distill-th-large-v3-q8_0.bin",
      label: "Distill Whisper TH Large v3 (Q8_0)",
      sizeBytes: 874_188_075,
      ramMb: 1600,
      recommended: false,
    });
    expect(distill.sizeLabel).toBe("~874 MB");
    expect(distill.badges.some((b) => b.text === "เฉพาะภาษาไทย" && b.accent)).toBe(true);
  });
});
