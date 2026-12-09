import { useEffect, useRef, useState } from "react";
import { Icon } from "../components/Icon";
import { icons } from "../lib/icons";
import type { HistoryEntry } from "../types";
import { BTN, EMPTY_STATE } from "../lib/uiClasses";
import { StatusToast } from "../components/StatusToast";
import { HistoryEntryCard } from "../components/HistoryEntryCard";
import { RUNTIME } from '../lib/runtimeConfig';
import { groupByDay } from "../lib/historyGroups";
import { keycapLabel } from "../lib/hotkey";

export function HistoryPage() {
  const [entries, setEntries] = useState<HistoryEntry[] | null>(null);
  const [status, setStatus] = useState("");
  const [loadError, setLoadError] = useState(false);
  const [copiedId, setCopiedId] = useState<string | null>(null);
  const copyResetTimer = useRef<number | null>(null);
  const statusTimer = useRef<number | null>(null);
  const [page, setPage] = useState(0);
  const [hotkey, setHotkey] = useState("");
  const [saveHistory, setSaveHistory] = useState(true);
  const pageCount = Math.max(1, Math.ceil((entries?.length ?? 0) / RUNTIME.historyPageSize));
  const currentPage = Math.min(page, pageCount - 1);
  const visibleEntries = entries?.slice(currentPage * RUNTIME.historyPageSize, (currentPage + 1) * RUNTIME.historyPageSize);

  // Toasts dismiss themselves so they never linger over the page.
  useEffect(() => {
    if (!status) return;
    if (statusTimer.current !== null) window.clearTimeout(statusTimer.current);
    statusTimer.current = window.setTimeout(() => {
      setStatus("");
      statusTimer.current = null;
    }, 2500);
  }, [status]);

  useEffect(() => {
    let active = true;
    let loadSequence = 0;

    const loadHistory = async () => {
      const sequence = ++loadSequence;
      try {
        const nextEntries = await window.typeless.listHistory();
        if (!active || sequence !== loadSequence) return;
        setEntries(nextEntries);
        setLoadError(false);
      } catch (err) {
        console.error(err);
        if (active && sequence === loadSequence) setLoadError(true);
      }
    };

    const unsubscribe = window.typeless.onHistoryUpdated(() => {
      void loadHistory();
    });
    void loadHistory();
    void window.typeless.getSettings().then((settings) => {
      if (!active) return;
      setSaveHistory(settings.saveHistory);
      setHotkey(settings.hotkey);
    }).catch(() => undefined);
    document.getElementById("content")?.focus({ preventScroll: true });

    return () => {
      active = false;
      unsubscribe();
      if (copyResetTimer.current !== null) {
        window.clearTimeout(copyResetTimer.current);
      }
      if (statusTimer.current !== null) {
        window.clearTimeout(statusTimer.current);
      }
    };
  }, []);

  const clearHistory = async () => {
    if (!confirm("ลบประวัติการอัดเสียงทั้งหมด? ทำย้อนกลับไม่ได้")) return;

    try {
      setEntries(await window.typeless.clearHistory());
      setPage(0);
      setStatus("ล้างประวัติแล้ว");
    } catch (err) {
      console.error(err);
      setStatus("ล้างประวัติไม่สำเร็จ กรุณาลองอีกครั้ง");
    }
  };

  const copyEntry = async (entry: HistoryEntry) => {
    try {
      await navigator.clipboard.writeText(entry.text);
      setCopiedId(entry.id);
      setStatus("คัดลอกข้อความแล้ว");
      if (copyResetTimer.current !== null) {
        window.clearTimeout(copyResetTimer.current);
      }
      copyResetTimer.current = window.setTimeout(() => {
        setCopiedId(null);
        copyResetTimer.current = null;
      }, 1200);
    } catch (err) {
      console.error(err);
      setStatus("คัดลอกไม่สำเร็จ กรุณาลองอีกครั้ง");
    }
  };

  return (
    <div className="mx-auto max-w-5xl">
      <header className="mb-5 flex items-start justify-between gap-4">
        <div className="min-w-0">
          <h1 className="text-3xl font-semibold tracking-tight">ประวัติการถอดเสียง</h1>
          <p className="mt-1 text-sm text-secondary">
            {/* Matches the Rust store: MAX_HISTORY_ENTRIES = 500, text sealed with DPAPI (src-tauri/src/crypto.rs). */}
            เก็บสูงสุด 500 รายการ เข้ารหัสในเครื่องด้วย Windows DPAPI · ปิดการบันทึกได้ที่ Settings
            {entries?.length ? <> · <span className="tabular-nums">{entries.length}</span> รายการ</> : null}
          </p>
        </div>
        <button
          type="button"
          className={`${BTN} history-clear-btn shrink-0`}
          disabled={!entries?.length}
          onClick={() => void clearHistory()}
        >
          <Icon svg={icons.trash} />
          <span>ล้างประวัติ</span>
        </button>
      </header>

      {!saveHistory && (
        <div role="status" className="alert alert-warning alert-soft mb-4 text-sm">
          การบันทึกประวัติถูกปิดอยู่ในการตั้งค่า
        </div>
      )}

      <StatusToast text={status} kind={status.includes("ไม่สำเร็จ") ? "error" : "success"} align="center" />

      {loadError ? (
        <div role="alert" className="alert alert-error alert-soft text-sm">
          โหลดประวัติไม่สำเร็จ กรุณาลองเปิดหน้านี้ใหม่อีกครั้ง
        </div>
      ) : entries === null ? (
        <div className={EMPTY_STATE} role="status">
          <span className="loading loading-spinner loading-sm mr-2 align-middle" aria-hidden="true" />
          กำลังโหลดประวัติ...
        </div>
      ) : entries.length === 0 ? (
        <div className={`${EMPTY_STATE} flex flex-col items-center gap-3`}>
          <span
            className="flex h-12 w-12 items-center justify-center rounded-full bg-primary/10 text-primary [&_svg]:h-6 [&_svg]:w-6"
            aria-hidden="true"
          >
            <Icon svg={icons.mic} />
          </span>
          <h2 className="text-base font-semibold text-base-content">ยังไม่มีประวัติการถอดเสียง</h2>
          <p className="max-w-md leading-relaxed text-secondary">
            {hotkey ? (
              <>
                กด <kbd className="kbd kbd-sm">{hotkey.split("+").map(keycapLabel).join("+")}</kbd> ค้างไว้แล้วพูด
              </>
            ) : (
              "กดปุ่มลัดค้างไว้แล้วพูด"
            )}{" "}
            ข้อความที่ถอดเสียงจะแสดงที่นี่
          </p>
        </div>
      ) : (
        <div className="flex flex-col gap-5">
          {groupByDay(visibleEntries ?? []).map((group) => (
            <section key={group.key} aria-label={group.label}>
              <h2 className="mb-2 text-xs font-medium text-secondary">{group.label}</h2>
              <ul className="flex flex-col gap-2.5">
                {group.entries.map((entry) => (
                  <HistoryEntryCard
                    key={entry.id}
                    entry={entry}
                    copied={copiedId === entry.id}
                    onCopy={() => void copyEntry(entry)}
                  />
                ))}
              </ul>
            </section>
          ))}
        </div>
      )}
      {!loadError && pageCount > 1 && (
        // Sits right under the last card (in flow, not pinned to the window bottom).
        <nav aria-label="หน้าประวัติ" className="mt-4 flex flex-wrap items-center justify-between gap-3 border-t border-base-300 pt-4">
          <p aria-live="polite" className="text-xs tabular-nums text-secondary">
            หน้า {currentPage + 1} จาก {pageCount} · รายการ {currentPage * RUNTIME.historyPageSize + 1}–
            {Math.min((currentPage + 1) * RUNTIME.historyPageSize, entries?.length ?? 0)} จาก {entries?.length ?? 0}
          </p>
          <div className="flex gap-2">
            <button type="button" className={BTN} disabled={currentPage === 0}
              onClick={() => setPage(currentPage - 1)}>
              <Icon svg={icons.chevronLeft} />
              <span>ก่อนหน้า</span>
            </button>
            <button type="button" className={BTN} disabled={currentPage + 1 >= pageCount}
              onClick={() => setPage(currentPage + 1)}>
              <span>ถัดไป</span>
              <Icon svg={icons.chevronRight} />
            </button>
          </div>
        </nav>
      )}
    </div>
  );
}
