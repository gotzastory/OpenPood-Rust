import { useEffect, useMemo, useRef, useState } from "react";
import { Icon } from "../components/Icon";
import { icons } from "../lib/icons";
import type { HistoryEntry } from "../types";
import { BTN, EMPTY_STATE } from "../lib/uiClasses";
import { ConfirmModal } from "../components/ConfirmModal";
import { StatusToast } from "../components/StatusToast";
import { HistoryEntryCard } from "../components/HistoryEntryCard";
import { RUNTIME } from "../lib/runtimeConfig";
import { groupByDay } from "../lib/historyGroups";
import { filterHistory, pageWindow } from "../lib/historyFilter";
import { keycapLabel } from "../lib/hotkey";

type ConfirmAction =
  | { kind: "clear" }
  | { kind: "delete"; entry: HistoryEntry };

export function canClearHistory(entries: HistoryEntry[] | null, unreadable: boolean): boolean {
  return unreadable || (entries !== null && entries.length > 0);
}

export function deleteConfirmDescription(text: string): string {
  const trimmed = text.trim();
  if (!trimmed) return "รายการนี้จะถูกลบออกจากประวัติ และกู้คืนไม่ได้";
  const preview = trimmed.length > 80 ? `${trimmed.slice(0, 80)}…` : trimmed;
  return `ข้อความ “${preview}” จะถูกลบออกจากประวัติ และกู้คืนไม่ได้`;
}

export function HistoryPage({ onQuickFix }: { onQuickFix?: (text: string) => void } = {}) {
  const [entries, setEntries] = useState<HistoryEntry[] | null>(null);
  const [historyUnreadable, setHistoryUnreadable] = useState(false);
  const [status, setStatus] = useState("");
  const [loadError, setLoadError] = useState(false);
  const [copiedId, setCopiedId] = useState<string | null>(null);
  const copyResetTimer = useRef<number | null>(null);
  const statusTimer = useRef<number | null>(null);
  const [page, setPage] = useState(0);
  const [hotkey, setHotkey] = useState("");
  const [saveHistory, setSaveHistory] = useState(true);
  const [query, setQuery] = useState("");
  const [confirmAction, setConfirmAction] = useState<ConfirmAction | null>(null);
  const [confirmBusy, setConfirmBusy] = useState(false);
  const searchRef = useRef<HTMLInputElement>(null);
  const filtered = useMemo(() => filterHistory(entries ?? [], query), [entries, query]);
  const { pageCount, currentPage, start, end } = pageWindow(filtered.length, page, RUNTIME.historyPageSize);
  const visibleEntries = filtered.slice(start, end);
  const searching = query.trim() !== "";

  const showStatus = (text: string) => {
    setStatus(text);
    if (statusTimer.current !== null) window.clearTimeout(statusTimer.current);
    statusTimer.current = window.setTimeout(() => {
      setStatus("");
      statusTimer.current = null;
    }, 2500);
  };

  // Ctrl+F focuses the search box (Figma keycap hint), except while a modal is open.
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (confirmAction !== null) return;
      if ((event.ctrlKey || event.metaKey) && !event.altKey && !event.shiftKey && event.key.toLowerCase() === "f") {
        if (!searchRef.current) return;
        event.preventDefault();
        searchRef.current.focus();
        searchRef.current.select();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [confirmAction]);

  useEffect(() => {
    let active = true;
    let loadSequence = 0;

    const loadHistory = async () => {
      const sequence = ++loadSequence;
      try {
        const [nextEntries, nextStats] = await Promise.all([
          window.typeless.listHistory(),
          window.typeless.historyStats().catch(() => null),
        ]);
        if (!active || sequence !== loadSequence) return;
        setEntries(nextEntries);
        setHistoryUnreadable(Boolean(nextStats?.unreadable));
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
    setConfirmBusy(true);
    try {
      setEntries(await window.typeless.clearHistory());
      setHistoryUnreadable(false);
      setPage(0);
      setQuery("");
      setConfirmAction(null);
      showStatus("ล้างประวัติแล้ว");
    } catch (err) {
      console.error(err);
      setConfirmAction(null);
      showStatus("ล้างประวัติไม่สำเร็จ กรุณาลองอีกครั้ง");
    } finally {
      setConfirmBusy(false);
    }
  };

  const deleteEntry = async (entry: HistoryEntry) => {
    setConfirmBusy(true);
    try {
      setEntries(await window.typeless.deleteHistoryEntry(entry.id));
      if (copiedId === entry.id) setCopiedId(null);
      setConfirmAction(null);
      showStatus("ลบรายการแล้ว");
    } catch (err) {
      console.error(err);
      setConfirmAction(null);
      showStatus("ลบรายการไม่สำเร็จ กรุณาลองอีกครั้ง");
    } finally {
      setConfirmBusy(false);
    }
  };

  const copyEntry = async (entry: HistoryEntry) => {
    try {
      await navigator.clipboard.writeText(entry.text);
      setCopiedId(entry.id);
      showStatus("คัดลอกข้อความแล้ว");
      if (copyResetTimer.current !== null) {
        window.clearTimeout(copyResetTimer.current);
      }
      copyResetTimer.current = window.setTimeout(() => {
        setCopiedId(null);
        copyResetTimer.current = null;
      }, 1200);
    } catch (err) {
      console.error(err);
      showStatus("คัดลอกไม่สำเร็จ กรุณาลองอีกครั้ง");
    }
  };

  const confirmProps = confirmAction?.kind === "delete"
    ? {
        title: "ลบรายการนี้?",
        description: deleteConfirmDescription(confirmAction.entry.text),
        confirmLabel: "ลบรายการ",
        onConfirm: () => void deleteEntry(confirmAction.entry),
      }
    : {
        title: historyUnreadable ? "ล้างไฟล์ประวัติที่เสียหาย?" : "ล้างประวัติทั้งหมด?",
        description: historyUnreadable
          ? "ไฟล์ประวัติเดิมอ่านไม่ได้ การล้างจะลบไฟล์ที่เสียหายทิ้งเพื่อให้บันทึกประวัติใหม่ได้ตามปกติ"
          : `ข้อความที่ถอดเสียงไว้ทั้ง ${entries?.length ?? 0} รายการจะถูกลบออกจากเครื่องนี้ และกู้คืนไม่ได้`,
        confirmLabel: historyUnreadable ? "ล้างไฟล์ประวัติ" : "ลบทั้งหมด",
        onConfirm: () => void clearHistory(),
      };

  return (
    <div className="mx-auto max-w-5xl">
      <header className="mb-5 flex items-start justify-between gap-4">
        <div className="min-w-0">
          <h1 className="text-3xl font-semibold tracking-tight">ประวัติการถอดเสียง</h1>
          <p className="mt-1 text-sm text-secondary">
            {/* Matches the Rust store: MAX_HISTORY_ENTRIES = 500, text sealed with DPAPI (src-tauri/src/crypto.rs). */}
            เก็บสูงสุด 500 รายการ เข้ารหัสในเครื่องด้วย Windows DPAPI · ปิดการบันทึกได้ที่ Settings
          </p>
        </div>
        <button
          type="button"
          className={`${BTN} history-clear-btn shrink-0`}
          disabled={!canClearHistory(entries, historyUnreadable)}
          onClick={() => setConfirmAction({ kind: "clear" })}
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

      {!loadError && historyUnreadable && (
        <div role="alert" className="alert alert-error alert-soft mb-4 flex flex-wrap items-center justify-between gap-3 text-sm">
          <span>
            อ่านไฟล์ประวัติที่เข้ารหัสไว้ไม่ได้ (ไฟล์อาจเสียหายหรือย้ายมาจากเครื่องอื่น) จึงยังไม่สามารถบันทึกประวัติใหม่ได้
          </span>
          <button
            type="button"
            className={`${BTN} btn-error btn-sm shrink-0`}
            onClick={() => setConfirmAction({ kind: "clear" })}
          >
            <Icon svg={icons.trash} />
            <span>ล้างไฟล์ประวัติที่เสียหาย</span>
          </button>
        </div>
      )}

      <ConfirmModal
        open={confirmAction !== null}
        title={confirmProps.title}
        description={confirmProps.description}
        confirmLabel={confirmProps.confirmLabel}
        cancelLabel="ยกเลิก"
        tone="danger"
        busy={confirmBusy}
        onConfirm={confirmProps.onConfirm}
        onCancel={() => {
          if (!confirmBusy) setConfirmAction(null);
        }}
      />

      <StatusToast text={status} kind={status.includes("ไม่สำเร็จ") ? "error" : "success"} align="center" />

      {!loadError && entries !== null && entries.length > 0 && (
        <div className="mb-5 flex items-center gap-4" role="search">
          <label className="input history-search min-w-0 flex-1">
            <span className="flex text-secondary [&_svg]:h-4 [&_svg]:w-4" aria-hidden="true">
              <Icon svg={icons.search} />
            </span>
            <input
              ref={searchRef}
              type="search"
              className="grow"
              value={query}
              aria-label="ค้นหาประวัติ"
              aria-keyshortcuts="Control+F"
              placeholder="ค้นหาข้อความ คำ หรือโมเดล..."
              onChange={(event) => {
                setQuery(event.target.value);
                setPage(0);
              }}
              onKeyDown={(event) => {
                if (event.key === "Escape" && query) {
                  event.preventDefault();
                  setQuery("");
                  setPage(0);
                }
              }}
            />
            <kbd className="kbd kbd-sm" aria-hidden="true">Ctrl F</kbd>
          </label>
          <p aria-live="polite" className="shrink-0 text-xs tabular-nums text-secondary">
            {searching ? `พบ ${filtered.length} จาก ${entries.length} รายการ` : `${entries.length} รายการ`}
          </p>
        </div>
      )}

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
                กด <kbd className="kbd kbd-sm">{hotkey.split("+").map(keycapLabel).join("+")}</kbd> เพื่อเริ่มพูด กดอีกครั้งเพื่อจบ
              </>
            ) : (
              "กดปุ่มลัดเพื่อเริ่มพูด กดอีกครั้งเพื่อจบ"
            )}{" "}
            ข้อความที่ถอดเสียงจะแสดงที่นี่
          </p>
        </div>
      ) : filtered.length === 0 ? (
        <div className={EMPTY_STATE} role="status">
          <p>ไม่พบรายการที่ตรงกับ “{query.trim()}”</p>
          <button
            type="button"
            className={`${BTN} mt-3`}
            onClick={() => {
              setQuery("");
              setPage(0);
              searchRef.current?.focus();
            }}
          >
            ล้างคำค้นหา
          </button>
        </div>
      ) : (
        <div className="flex flex-col gap-5">
          {groupByDay(visibleEntries).map((group) => (
            <section key={group.key} aria-label={group.label}>
              <h2 className="mb-2 text-xs font-medium text-secondary">{group.label}</h2>
              <ul className="flex flex-col gap-2.5">
                {group.entries.map((entry) => (
                  <HistoryEntryCard
                    key={entry.id}
                    entry={entry}
                    dayLabel={group.label}
                    copied={copiedId === entry.id}
                    onCopy={() => void copyEntry(entry)}
                    onDelete={() => setConfirmAction({ kind: "delete", entry })}
                    onQuickFix={onQuickFix}
                  />
                ))}
              </ul>
            </section>
          ))}
        </div>
      )}
      {!loadError && pageCount > 1 && (
        // Sits right under the last card (in flow, not pinned to the window bottom).
        <nav aria-label="หน้าประวัติ" className="mt-6 flex flex-wrap items-center justify-between gap-3">
          <p aria-live="polite" className="text-xs tabular-nums text-secondary">
            หน้า {currentPage + 1} จาก {pageCount}
          </p>
          {/* Figma: outlined buttons, icon first on both ("< ก่อนหน้า", "> ถัดไป"). */}
          <div className="flex gap-2">
            <button type="button" className={`${BTN} quiet-outline-btn`} disabled={currentPage === 0}
              onClick={() => setPage(currentPage - 1)}>
              <Icon svg={icons.chevronLeft} />
              <span>ก่อนหน้า</span>
            </button>
            <button type="button" className={`${BTN} quiet-outline-btn`} disabled={currentPage + 1 >= pageCount}
              onClick={() => setPage(currentPage + 1)}>
              <Icon svg={icons.chevronRight} />
              <span>ถัดไป</span>
            </button>
          </div>
        </nav>
      )}
    </div>
  );
}
