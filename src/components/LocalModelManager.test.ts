import { describe, expect, it } from "vitest";
import type { LocalModelInfo, LocalModelProgress } from "../types";
import {
  deriveModelCardState,
  describeRuntimeStatus,
  formatMb,
  formatSpeed,
  modelDisplayMeta,
  modelLicenseView,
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

    const onnx = describeRuntimeStatus({
      compiledWithVulkan: true,
      activeBackend: "onnx-cpu",
      loadedModelId: "paxa-poopeyasr-50m-int8",
    });
    expect(onnx.dotClass).toBe("status-info");
    expect(onnx.text).toContain("ONNX Edge");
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

    const paxaModel: LocalModelInfo = {
      ...BASE_MODEL,
      id: "paxa-poopeyasr-50m-int8",
      filename: "paxa-poopeyasr-50m-int8",
      label: "Paxa PoopeyASR 50M (INT8)",
      sizeBytes: 57_252_391,
      ramMb: 320,
      recommended: false,
      engineKind: "paxaOnnx",
      licenseId: "CC-BY-SA-4.0",
      licenseAttribution: "Paxa Labs / PyThaiNLP",
      licenseSourceUrl: "https://huggingface.co/pythainlp/pythaiasr-paxa-poopeyasr-50m-onnx",
      licenseNotice: "น้ำหนักโมเดลใช้สัญญาอนุญาต CC-BY-SA-4.0",
    };
    const paxa = modelDisplayMeta(paxaModel);
    expect(paxa.sizeLabel).toBe("~57 MB");
    expect(paxa.badges.some((b) => b.text === "ไทย + อังกฤษ" && b.accent)).toBe(true);
    expect(paxa.badges.some((b) => b.text === "ONNX Edge (CPU)")).toBe(true);

    const license = modelLicenseView(paxaModel);
    expect(license).toEqual({
      licenseId: "CC-BY-SA-4.0",
      attribution: "Paxa Labs / PyThaiNLP",
      sourceUrl: "https://huggingface.co/pythainlp/pythaiasr-paxa-poopeyasr-50m-onnx",
      notice: "น้ำหนักโมเดลใช้สัญญาอนุญาต CC-BY-SA-4.0",
    });

    const typhoonEdgeModel: LocalModelInfo = {
      ...BASE_MODEL,
      id: "typhoon-asr-edge-int8",
      filename: "typhoon-asr-edge-int8",
      label: "Typhoon ASR Edge (INT8)",
      sizeBytes: 44_335_336,
      ramMb: 256,
      recommended: false,
      engineKind: "fastConformerOnnx",
      licenseId: "CC-BY-SA-4.0",
      licenseAttribution: "SCB 10X Typhoon / PyThaiNLP",
      licenseSourceUrl: "https://huggingface.co/pythainlp/pythaiasr-typhoon-asr-edge-onnx",
    };
    const typhoonEdge = modelDisplayMeta(typhoonEdgeModel);
    expect(typhoonEdge.sizeLabel).toBe("~44 MB");
    expect(typhoonEdge.badges.some((b) => b.text === "เฉพาะภาษาไทย" && b.accent)).toBe(true);
    expect(typhoonEdge.badges.some((b) => b.text === "ONNX Edge (CPU)")).toBe(true);
    expect(modelLicenseView(typhoonEdgeModel)?.licenseId).toBe("CC-BY-SA-4.0");

    const openThaiModel: LocalModelInfo = {
      ...BASE_MODEL,
      id: "openthai2.1-asr-edge",
      filename: "openthai2.1-asr-edge",
      label: "OpenThai2.1 ASR Edge",
      sizeBytes: 141_268_052,
      ramMb: 420,
      recommended: false,
      engineKind: "fastConformerOnnx",
      licenseId: "OpenThai Community 1.0 (< $10M/yr)",
      licenseAttribution: "iApp Technology / OpenThai",
      licenseSourceUrl: "https://huggingface.co/iapp/OpenThai2.1-ASR-Edge-20261205",
      licenseNotice: "ใช้ฟรีรวมเชิงพาณิชย์สำหรับองค์กรที่มีรายได้/งบประมาณไม่เกิน $10M USD/ปี",
    };
    const openThai = modelDisplayMeta(openThaiModel);
    expect(openThai.sizeLabel).toBe("~141 MB");
    expect(openThai.badges.some((b) => b.text === "เฉพาะภาษาไทย" && b.accent)).toBe(true);
    expect(openThai.badges.some((b) => b.text === "ONNX Edge (CPU)")).toBe(true);
    expect(modelLicenseView(openThaiModel)).toEqual({
      licenseId: "OpenThai Community 1.0 (< $10M/yr)",
      attribution: "iApp Technology / OpenThai",
      sourceUrl: "https://huggingface.co/iapp/OpenThai2.1-ASR-Edge-20261205",
      notice: "ใช้ฟรีรวมเชิงพาณิชย์สำหรับองค์กรที่มีรายได้/งบประมาณไม่เกิน $10M USD/ปี",
    });

    const visaiModel: LocalModelInfo = {
      ...BASE_MODEL,
      id: "visai-openspeech-offline-flash",
      filename: "visai-openspeech-offline-flash",
      label: "VISAI OpenSpeech (Flash CTC)",
      sizeBytes: 1_055_962_761,
      ramMb: 2400,
      recommended: false,
      engineKind: "visaiOnnx",
      licenseId: "CC-BY-SA-4.0",
      licenseAttribution: "VISAI OpenSpeech by VISAI AI",
      licenseSourceUrl: "https://huggingface.co/VISAI-AI/visai-openspeech-offline-flash-preview",
      licenseNotice:
        "น้ำหนักโมเดลใช้สัญญาอนุญาต CC-BY-SA-4.0 (ต้องระบุที่มา VISAI OpenSpeech by VISAI AI · Powered by VISAI OpenSpeech)",
    };
    const visai = modelDisplayMeta(visaiModel);
    expect(visai.sizeLabel).toBe("~1.01 GB (FP32)");
    expect(visai.badges.some((b) => b.text === "ไทย + อังกฤษ + จีน" && b.accent)).toBe(true);
    expect(visai.badges.some((b) => b.text === "ONNX Edge (CPU)")).toBe(true);
    expect(modelLicenseView(visaiModel)).toEqual({
      licenseId: "CC-BY-SA-4.0",
      attribution: "VISAI OpenSpeech by VISAI AI",
      sourceUrl: "https://huggingface.co/VISAI-AI/visai-openspeech-offline-flash-preview",
      notice:
        "น้ำหนักโมเดลใช้สัญญาอนุญาต CC-BY-SA-4.0 (ต้องระบุที่มา VISAI OpenSpeech by VISAI AI · Powered by VISAI OpenSpeech)",
    });

    expect(modelLicenseView(BASE_MODEL)).toBeNull();
  });
});
