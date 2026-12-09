import { icons } from "../lib/icons";
import { Icon } from "./Icon";
import type { HistoryEntry } from "../types";

/** One history entry as a card row (Figma Desktop 02 · History). */
export function HistoryEntryCard({
  entry,
  copied,
  onCopy,
}: {
  entry: HistoryEntry;
  copied: boolean;
  onCopy: () => void;
}) {
  const date = new Date(entry.timestamp);
  return (
    <li
      className={`history-entry flex items-start gap-4 rounded-xl border bg-base-100 px-5 py-4 transition-colors motion-reduce:transition-none ${
        copied ? "border-primary" : "border-base-300"
      }`}
    >
      <time className="w-14 shrink-0 text-sm font-medium tabular-nums" dateTime={date.toISOString()}>
        {date.toLocaleTimeString("th-TH", { hour: "2-digit", minute: "2-digit" })}
      </time>
      <div className="min-w-0 flex-1">
        <p className="whitespace-pre-wrap break-words text-sm leading-relaxed">
          {entry.text || <i className="text-secondary">(ว่าง)</i>}
        </p>
        <p className="mt-1.5 flex flex-wrap items-center gap-x-2 gap-y-0.5 text-xs text-secondary">
          <span className="font-mono font-medium break-all text-primary">{entry.model || "ไม่ระบุโมเดล"}</span>
          <span aria-hidden="true">·</span>
          <span className="tabular-nums">{entry.wordCount} คำ</span>
          <span aria-hidden="true">·</span>
          <span className="tabular-nums">{(entry.durationMs / 1000).toFixed(1)} วิ</span>
        </p>
      </div>
      <button
        type="button"
        className={`btn btn-ghost btn-sm shrink-0 gap-1.5 ${copied ? "text-success" : "btn-square"}`}
        aria-label={copied ? "คัดลอกข้อความแล้ว" : "คัดลอกข้อความ"}
        title="คัดลอก"
        onClick={onCopy}
      >
        <Icon svg={copied ? icons.check : icons.copy} />
        {copied && <span className="text-xs">คัดลอกแล้ว</span>}
      </button>
    </li>
  );
}
