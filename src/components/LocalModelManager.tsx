import { useCallback, useEffect, useState } from "react";
import type {
  ComputeDevice,
  LocalModelInfo,
  LocalModelProgress,
  LocalRuntimeInfo,
} from "../types";
import { Icon } from "./Icon";
import { ConfirmModal } from "./ConfirmModal";
import { icons } from "../lib/icons";
import { BTN, BTN_PRIMARY, FIELD_LABEL, FIELD_SELECT } from "../lib/uiClasses";

export type ModelCardState =
  | "not_downloaded"
  | "partial"
  | "downloading"
  | "verifying"
  | "ready"
  | "active"
  | "error";

export interface RuntimeStatusView {
  dotClass: "status-success" | "status-warning" | "status-info" | "status-neutral";
  text: string;
  detail?: string;
}

interface ModelDisplayMeta {
  sizeLabel: string;
  memoryLabel: string;
  badges: { text: string; accent?: boolean }[];
}

const KNOWN_MODEL_META: Record<string, ModelDisplayMeta> = {
  "large-v3-turbo-q5_0": {
    sizeLabel: "~574 MB",
    memoryLabel: "VRAM/RAM ~0.8–1.2 GB",
    badges: [
      { text: "แนะนำ", accent: true },
      { text: "ไทยแม่น + เร็ว" },
    ],
  },
  "small-q5_1": {
    sizeLabel: "~190 MB",
    memoryLabel: "VRAM/RAM ~0.4–0.5 GB",
    badges: [{ text: "เบา · ประหยัด RAM" }],
  },
  "large-v3-turbo-q8_0": {
    sizeLabel: "~874 MB",
    memoryLabel: "VRAM/RAM ~1.2–1.6 GB",
    badges: [{ text: "แม่นสูงสุด · VRAM 4 GB+" }],
  },
  "typhoon-whisper-turbo-q5_0": {
    sizeLabel: "~574 MB",
    memoryLabel: "VRAM/RAM ~0.8–1.2 GB",
    badges: [
      { text: "เฉพาะภาษาไทย", accent: true },
      { text: "Typhoon · เร็ว" },
    ],
  },
  "distill-whisper-th-large-v3-q8_0": {
    sizeLabel: "~874 MB",
    memoryLabel: "VRAM/RAM ~1.2–1.6 GB",
    badges: [
      { text: "เฉพาะภาษาไทย", accent: true },
      { text: "Distilled · แม่นสูง" },
    ],
  },
  "paxa-poopeyasr-50m-int8": {
    sizeLabel: "~57 MB",
    memoryLabel: "RAM ~0.2–0.3 GB (CPU)",
    badges: [
      { text: "ไทย + อังกฤษ", accent: true },
      { text: "ONNX Edge (CPU)" },
    ],
  },
  "typhoon-asr-edge-int8": {
    sizeLabel: "~44 MB",
    memoryLabel: "RAM ~0.2–0.3 GB (CPU)",
    badges: [
      { text: "เฉพาะภาษาไทย", accent: true },
      { text: "ONNX Edge (CPU)" },
    ],
  },
  "openthai2.1-asr-edge": {
    sizeLabel: "~141 MB",
    memoryLabel: "RAM ~0.3–0.4 GB (CPU)",
    badges: [
      { text: "เฉพาะภาษาไทย", accent: true },
      { text: "ONNX Edge (CPU)" },
    ],
  },
  "visai-openspeech-offline-flash": {
    sizeLabel: "~1.01 GB (FP32)",
    memoryLabel: "RAM ~2.0–2.4 GB (CPU)",
    badges: [
      { text: "ไทย + อังกฤษ + จีน", accent: true },
      { text: "ONNX Edge (CPU)" },
    ],
  },
};

export function formatMb(bytes: number): string {
  if (bytes <= 0) return "0 MB";
  return `${Math.round(bytes / (1024 * 1024))} MB`;
}

export function formatSpeed(bps: number): string {
  if (bps <= 0) return "";
  const mbps = bps / (1024 * 1024);
  if (mbps >= 1) return `${mbps.toFixed(1)} MB/s`;
  const kbps = bps / 1024;
  return `${Math.round(kbps)} KB/s`;
}

export function deriveModelCardState(
  model: LocalModelInfo,
  selectedModelId: string,
  progress?: LocalModelProgress,
): ModelCardState {
  if (progress?.state === "verifying") return "verifying";
  if (progress?.state === "downloading" || model.downloading) return "downloading";
  if (progress?.state === "error") return "error";
  if (model.installed) {
    return model.id === selectedModelId ? "active" : "ready";
  }
  if (model.partialBytes > 0) return "partial";
  return "not_downloaded";
}

export function describeRuntimeStatus(info: LocalRuntimeInfo | null): RuntimeStatusView {
  if (!info || !info.activeBackend) {
    return {
      dotClass: "status-neutral",
      text: "ยังไม่โหลดเข้าหน่วยความจำ (จะโหลดอัตโนมัติเมื่อกด Dictate)",
    };
  }
  if (info.activeBackend === "vulkan") {
    return {
      dotClass: "status-success",
      text: "กำลังทำงานบน Vulkan GPU",
    };
  }
  if (info.activeBackend === "onnx-cpu") {
    return {
      dotClass: "status-info",
      text: "กำลังทำงานบน ONNX Edge (CPU)",
    };
  }
  if (info.fallbackReason) {
    return {
      dotClass: "status-warning",
      text: "สลับใช้ CPU อัตโนมัติ",
      detail: info.fallbackReason,
    };
  }
  return {
    dotClass: "status-info",
    text: "กำลังทำงานบน CPU",
  };
}

export function modelDisplayMeta(model: LocalModelInfo): ModelDisplayMeta {
  const known = KNOWN_MODEL_META[model.id];
  if (known) return known;
  return {
    sizeLabel: `~${formatMb(model.sizeBytes)}`,
    memoryLabel: `VRAM/RAM ~${(model.ramMb / 1024).toFixed(1)} GB`,
    badges: model.recommended ? [{ text: "แนะนำ", accent: true }] : [],
  };
}

export interface ModelLicenseView {
  licenseId: string;
  attribution: string;
  sourceUrl?: string;
  notice?: string;
}

export function modelLicenseView(model: LocalModelInfo): ModelLicenseView | null {
  if (!model.licenseId) return null;
  const safeUrl =
    model.licenseSourceUrl && model.licenseSourceUrl.startsWith("https://")
      ? model.licenseSourceUrl
      : undefined;
  return {
    licenseId: model.licenseId,
    attribution: model.licenseAttribution || model.licenseId,
    sourceUrl: safeUrl,
    notice: model.licenseNotice,
  };
}

function extractErrorText(error: unknown, fallback: string): string {
  if (typeof error === "string" && error.trim()) return error.trim();
  if (error instanceof Error && error.message.trim()) return error.message.trim();
  return fallback;
}

interface LocalModelManagerProps {
  computeDevice: ComputeDevice;
  selectedModelId: string;
  onChangeComputeDevice: (device: ComputeDevice) => void;
  onSelectModel: (modelId: string) => void;
}

export function LocalModelManager({
  computeDevice,
  selectedModelId,
  onChangeComputeDevice,
  onSelectModel,
}: LocalModelManagerProps) {
  const [models, setModels] = useState<LocalModelInfo[] | null>(null);
  const [runtimeInfo, setRuntimeInfo] = useState<LocalRuntimeInfo | null>(null);
  const [progressById, setProgressById] = useState<Record<string, LocalModelProgress>>({});
  const [busyActionId, setBusyActionId] = useState<string | null>(null);
  const [pendingDelete, setPendingDelete] = useState<LocalModelInfo | null>(null);
  const [loadError, setLoadError] = useState("");

  const refresh = useCallback(async () => {
    try {
      const [nextModels, nextRuntime] = await Promise.all([
        window.typeless.listLocalModels(),
        window.typeless.getLocalRuntimeInfo(),
      ]);
      setModels(nextModels);
      setRuntimeInfo(nextRuntime);
      setLoadError("");
    } catch (error: unknown) {
      console.error(error);
      setLoadError("โหลดรายการโมเดลออฟไลน์ไม่สำเร็จ กรุณาลองใหม่อีกครั้ง");
    }
  }, []);

  useEffect(() => {
    let active = true;
    void refresh();
    const unlisten = window.typeless.onLocalModelProgress((ev) => {
      if (!active) return;
      if (ev.state === "ready" || ev.state === "cancelled") {
        setProgressById((current) => {
          const next = { ...current };
          delete next[ev.modelId];
          return next;
        });
        void refresh();
        return;
      }
      setProgressById((current) => ({ ...current, [ev.modelId]: ev }));
      if (ev.state === "error") {
        void refresh();
      }
    });
    return () => {
      active = false;
      unlisten();
    };
  }, [refresh]);

  const startDownload = async (model: LocalModelInfo) => {
    setProgressById((current) => ({
      ...current,
      [model.id]: {
        modelId: model.id,
        state: "downloading",
        downloadedBytes: model.partialBytes,
        totalBytes: model.sizeBytes,
        speedBps: 0,
      },
    }));
    try {
      await window.typeless.downloadLocalModel(model.id);
      setProgressById((current) => {
        const next = { ...current };
        delete next[model.id];
        return next;
      });
      await refresh();
    } catch (error: unknown) {
      const text = extractErrorText(error, "ดาวน์โหลดโมเดลไม่สำเร็จ กรุณาลองใหม่");
      setProgressById((current) => {
        // If already cleared by a cancelled event, keep it cleared.
        if (!current[model.id] && text.includes("ยกเลิก")) {
          return current;
        }
        if (text.includes("ยกเลิก")) {
          const next = { ...current };
          delete next[model.id];
          return next;
        }
        return {
          ...current,
          [model.id]: {
            modelId: model.id,
            state: "error",
            downloadedBytes: current[model.id]?.downloadedBytes ?? model.partialBytes,
            totalBytes: model.sizeBytes,
            speedBps: 0,
            error: text,
          },
        };
      });
      await refresh();
    }
  };

  const cancelDownload = async (modelId: string) => {
    setBusyActionId(modelId);
    try {
      await window.typeless.cancelLocalModelDownload(modelId);
    } finally {
      setBusyActionId((current) => (current === modelId ? null : current));
    }
  };

  const executeDeleteModel = async (model: LocalModelInfo) => {
    setBusyActionId(model.id);
    try {
      await window.typeless.deleteLocalModel(model.id);
      setPendingDelete((current) => (current?.id === model.id ? null : current));
      setProgressById((current) => {
        const next = { ...current };
        delete next[model.id];
        return next;
      });
      await refresh();
    } catch (error: unknown) {
      const text = extractErrorText(error, "ลบไฟล์โมเดลไม่สำเร็จ");
      setPendingDelete((current) => (current?.id === model.id ? null : current));
      setProgressById((current) => ({
        ...current,
        [model.id]: {
          modelId: model.id,
          state: "error",
          downloadedBytes: model.partialBytes,
          totalBytes: model.sizeBytes,
          speedBps: 0,
          error: text,
        },
      }));
    } finally {
      setBusyActionId((current) => (current === model.id ? null : current));
    }
  };

  const deleteModel = (model: LocalModelInfo, isPartialOnly: boolean) => {
    if (!isPartialOnly) {
      setPendingDelete(model);
      return;
    }
    void executeDeleteModel(model);
  };

  const runtimeView = describeRuntimeStatus(runtimeInfo);

  return (
    <fieldset
      className="fieldset rounded-2xl border border-base-300 bg-base-100 p-5"
      aria-labelledby="local-models-title"
      aria-describedby="local-models-subtitle"
    >
      <legend id="local-models-title" className="fieldset-legend text-base font-semibold">
        Local Whisper &amp; โมเดลในเครื่อง
      </legend>
      <p id="local-models-subtitle" className="settings-card-subtitle">
        ดาวน์โหลดโมเดลครั้งเดียว ใช้งานออฟไลน์ได้ตลอด · เก็บใน %LOCALAPPDATA%
      </p>

      <label className={FIELD_LABEL} htmlFor="settings-compute-device">
        หน่วยประมวลผล (Compute Device)
      </label>
      <select
        id="settings-compute-device"
        className={FIELD_SELECT}
        value={computeDevice}
        onChange={(event) => onChangeComputeDevice(event.target.value as ComputeDevice)}
      >
        <option value="auto">Auto — Vulkan GPU + สลับ CPU อัตโนมัติ (แนะนำ)</option>
        <option value="gpu">Vulkan GPU เท่านั้น (RTX / Radeon / Arc)</option>
        <option value="cpu">CPU เท่านั้น (AVX2)</option>
      </select>
      <p className="mt-1 text-xs text-secondary">
        คืนหน่วยความจำอัตโนมัติเมื่อไม่ใช้งานเกิน 5 นาที (Idle Unload)
      </p>

      <div
        role="status"
        aria-live="polite"
        className="mt-3 flex items-start gap-2 rounded-lg border border-base-300 bg-base-200/50 px-3 py-2 text-xs"
      >
        <span className={`status ${runtimeView.dotClass} mt-1 shrink-0`} aria-hidden="true" />
        <div className="min-w-0 flex-1">
          <span className="font-medium text-base-content">{runtimeView.text}</span>
          {runtimeView.detail && (
            <span className="mt-0.5 block text-secondary">{runtimeView.detail}</span>
          )}
        </div>
      </div>

      <div className="mt-4">
        <div className="mb-2 flex items-center justify-between gap-2">
          <span className="text-sm font-medium text-base-content">
            รายการโมเดล (เลือกได้ 1 ตัว)
          </span>
          {models && models.length > 3 && (
            <span className="text-xs text-secondary tabular-nums">
              ทั้งหมด {models.length} โมเดล · เลื่อนดูเพิ่ม
            </span>
          )}
        </div>

        {loadError && (
          <div role="alert" className="alert alert-error alert-soft mb-3 px-3 py-2 text-xs">
            <span>{loadError}</span>
            <button type="button" className="btn btn-ghost btn-xs" onClick={() => void refresh()}>
              ลองใหม่
            </button>
          </div>
        )}

        {models === null && !loadError ? (
          <p className="text-xs text-secondary">กำลังโหลดรายการโมเดล…</p>
        ) : (
          <ul className="local-model-list flex flex-col gap-2.5">
            {(models ?? []).map((model) => {
              const progress = progressById[model.id];
              const state = deriveModelCardState(model, selectedModelId, progress);
              const meta = modelDisplayMeta(model);
              const license = modelLicenseView(model);
              const isBusy = busyActionId === model.id;
              const downloadedBytes = progress?.downloadedBytes ?? model.partialBytes;
              const totalBytes = progress?.totalBytes || model.sizeBytes;
              const pct =
                totalBytes > 0
                  ? Math.min(100, Math.round((downloadedBytes / totalBytes) * 100))
                  : 0;
              const speedText = formatSpeed(progress?.speedBps ?? 0);

              const cardBorder =
                state === "active"
                  ? "border-primary bg-primary/5"
                  : "border-base-300 bg-base-100";

              return (
                <li
                  key={model.id}
                  className={`rounded-xl border p-3.5 transition-colors ${cardBorder}`}
                >
                  <div className="flex flex-wrap items-start justify-between gap-2">
                    <div className="min-w-0 flex-1">
                      <div className="flex flex-wrap items-center gap-1.5">
                        <span className="text-sm font-semibold text-base-content">
                          {model.label}
                        </span>
                        {state === "active" && (
                          <span className="badge badge-primary badge-sm">กำลังใช้งาน</span>
                        )}
                        {state === "ready" && (
                          <span className="inline-flex items-center gap-1 text-xs text-secondary">
                            <span className="status status-success" aria-hidden="true" />
                            <span>พร้อมใช้</span>
                          </span>
                        )}
                        {meta.badges.map((badge) => (
                          <span
                            key={badge.text}
                            className={
                              badge.accent
                                ? "badge badge-sm accent-pill"
                                : "badge badge-ghost badge-sm"
                            }
                          >
                            {badge.text}
                          </span>
                        ))}
                      </div>
                      <p className="mt-1 text-xs text-secondary tabular-nums">
                        {meta.sizeLabel} · {meta.memoryLabel}
                      </p>
                      {model.description && (
                        <p
                          className="mt-0.5 line-clamp-1 text-xs text-secondary/85"
                          title={model.description}
                        >
                          {model.description}
                        </p>
                      )}
                      {license && (
                        <div
                          className="mt-1 flex flex-wrap items-center gap-1.5 text-[11px] text-secondary/80"
                          title={license.notice}
                        >
                          <span className="badge badge-outline badge-xs font-mono">
                            {license.licenseId}
                          </span>
                          {license.sourceUrl ? (
                            <a
                              href={license.sourceUrl}
                              target="_blank"
                              rel="noopener noreferrer"
                              className="underline decoration-dotted underline-offset-2 hover:text-base-content"
                            >
                              {license.attribution}
                            </a>
                          ) : (
                            <span>{license.attribution}</span>
                          )}
                        </div>
                      )}
                    </div>

                    <div className="flex shrink-0 flex-wrap items-center gap-1.5">
                      {state === "not_downloaded" && (
                        <button
                          type="button"
                          className={`${BTN} quiet-outline-btn`}
                          disabled={isBusy}
                          onClick={() => void startDownload(model)}
                        >
                          <Icon svg={icons.download} />
                          <span>ดาวน์โหลด</span>
                        </button>
                      )}

                      {state === "partial" && (
                        <>
                          <button
                            type="button"
                            className={`${BTN} quiet-outline-btn`}
                            disabled={isBusy}
                            onClick={() => void startDownload(model)}
                          >
                            <Icon svg={icons.download} />
                            <span>ดาวน์โหลดต่อ</span>
                          </button>
                          <button
                            type="button"
                            className="btn btn-ghost btn-xs text-secondary"
                            disabled={isBusy}
                            aria-label={`ล้างไฟล์ชั่วคราว ${model.label}`}
                            onClick={() => void deleteModel(model, true)}
                          >
                            ล้าง
                          </button>
                        </>
                      )}

                      {state === "downloading" && (
                        <button
                          type="button"
                          className={`${BTN} btn-ghost text-error`}
                          disabled={isBusy}
                          onClick={() => void cancelDownload(model.id)}
                        >
                          <Icon svg={icons.x} />
                          <span>ยกเลิก</span>
                        </button>
                      )}

                      {state === "verifying" && (
                        <button type="button" className={`${BTN} btn-ghost`} disabled>
                          <span className="loading loading-spinner loading-xs" aria-hidden="true" />
                          <span>กำลังตรวจสอบ…</span>
                        </button>
                      )}

                      {state === "ready" && (
                        <>
                          <button
                            type="button"
                            className={BTN_PRIMARY}
                            disabled={isBusy}
                            onClick={() => onSelectModel(model.id)}
                          >
                            <Icon svg={icons.check} />
                            <span>เลือกใช้</span>
                          </button>
                          <button
                            type="button"
                            className="btn btn-ghost btn-sm btn-square text-error"
                            disabled={isBusy}
                            aria-label={`ลบโมเดล ${model.label}`}
                            title="ลบไฟล์โมเดลออกจากเครื่อง"
                            onClick={() => void deleteModel(model, false)}
                          >
                            <Icon svg={icons.trash} />
                          </button>
                        </>
                      )}

                      {state === "active" && (
                        <button
                          type="button"
                          className="btn btn-ghost btn-sm btn-square text-error"
                          disabled={isBusy}
                          aria-label={`ลบโมเดล ${model.label}`}
                          title="ลบไฟล์โมเดลออกจากเครื่อง"
                          onClick={() => void deleteModel(model, false)}
                        >
                          <Icon svg={icons.trash} />
                        </button>
                      )}

                      {state === "error" && (
                        <button
                          type="button"
                          className={BTN}
                          disabled={isBusy}
                          onClick={() => void startDownload(model)}
                        >
                          <Icon svg={icons.refresh} />
                          <span>ลองใหม่</span>
                        </button>
                      )}
                    </div>
                  </div>

                  {state === "partial" && (
                    <p className="mt-2 text-xs text-secondary tabular-nums">
                      โหลดค้างไว้ {formatMb(model.partialBytes)} / {formatMb(model.sizeBytes)}
                    </p>
                  )}

                  {state === "downloading" && (
                    <div className="mt-2.5">
                      <progress
                        className="progress progress-primary w-full"
                        max={100}
                        value={pct}
                        aria-label={`ความคืบหน้าดาวน์โหลด ${model.label}`}
                      />
                      <p className="mt-1 text-xs text-secondary tabular-nums">
                        {pct}% · {formatMb(downloadedBytes)} / {formatMb(totalBytes)}
                        {speedText ? ` · ${speedText}` : ""}
                      </p>
                    </div>
                  )}

                  {state === "verifying" && (
                    <div className="mt-2.5">
                      <progress
                        className="progress progress-primary w-full"
                        max={100}
                        value={100}
                        aria-label={`กำลังตรวจสอบความถูกต้อง ${model.label}`}
                      />
                      <p className="mt-1 flex items-center gap-1.5 text-xs text-secondary">
                        <span className="loading loading-spinner loading-xs" aria-hidden="true" />
                        <span>กำลังตรวจสอบความถูกต้อง (SHA-256)…</span>
                      </p>
                    </div>
                  )}

                  {state === "error" && progress?.error && (
                    <div role="alert" className="alert alert-error alert-soft mt-2.5 px-3 py-2 text-xs">
                      {progress.error}
                    </div>
                  )}
                </li>
              );
            })}
          </ul>
        )}
      </div>
      <ConfirmModal
        open={pendingDelete !== null}
        title="ลบไฟล์โมเดลออกจากเครื่อง?"
        description={
          pendingDelete
            ? `ไฟล์โมเดล ${pendingDelete.label} (${modelDisplayMeta(pendingDelete).sizeLabel}) จะถูกลบออกจากเครื่อง และสามารถดาวน์โหลดใหม่ได้ภายหลัง`
            : ""
        }
        confirmLabel="ลบไฟล์โมเดล"
        cancelLabel="ยกเลิก"
        tone="danger"
        busy={pendingDelete !== null && busyActionId === pendingDelete.id}
        onCancel={() => setPendingDelete(null)}
        onConfirm={() => {
          if (pendingDelete) void executeDeleteModel(pendingDelete);
        }}
      />
    </fieldset>
  );
}
