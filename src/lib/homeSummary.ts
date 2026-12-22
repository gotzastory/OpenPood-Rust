import { detectProvider, type ProviderKey } from "./transcriptionModels";
import { formatThaiShortDate, formatThaiTime } from "./thaiDate";
import type { AppSettings, HistoryEntry } from "../types";

/** Rows shown in the Home "recent transcripts" card (Figma: 4 rows). */
export const HOME_RECENT_LIMIT = 4;

const PROVIDER_NAMES: Record<ProviderKey, string> = {
  openai: "OpenAI",
  openrouter: "OpenRouter",
  gemini: "Gemini",
  elevenlabs: "ElevenLabs",
  custom: "กำหนดเอง",
};

/** Provider name for the Home hero, from the saved base URL. */
export function providerName(apiBaseUrl: string): string {
  return PROVIDER_NAMES[detectProvider(apiBaseUrl)];
}

/** Same wording as the language select in Settings. */
export function languageName(language: string): string {
  if (language === "th") return "ไทยเท่านั้น";
  if (language === "en") return "อังกฤษเท่านั้น";
  return "ไทย + อังกฤษ";
}

export interface HomeMeta {
  provider: string;
  model: string;
  language: string;
  privacy: string;
}

export function homeMeta(
  settings: Pick<
    AppSettings,
    "apiBaseUrl" | "model" | "language" | "sttEngine" | "localModelId" | "cloudApiEnabled" | "hasApiKey"
  >,
): HomeMeta {
  const language = languageName(settings.language);
  if (settings.sttEngine === "local") {
    // Polish/translate still send the text out when cloud is on and a key is saved.
    const textMayLeave = settings.cloudApiEnabled !== false && settings.hasApiKey;
    return {
      provider: "ในเครื่อง (ออฟไลน์)",
      model: settings.localModelId || "ยังไม่ได้เลือกโมเดล",
      language,
      privacy: textMayLeave
        ? "เสียงถอดในเครื่อง แต่ข้อความอาจถูกส่งไปเกลาหรือแปลกับผู้ให้บริการ ประวัติถูกเข้ารหัสเก็บในเครื่อง"
        : "เสียงและข้อความไม่ออกจากเครื่องนี้ ประวัติถูกเข้ารหัสเก็บในเครื่อง",
    };
  }
  return {
    provider: providerName(settings.apiBaseUrl),
    model: settings.model || "ยังไม่ได้เลือกโมเดล",
    language,
    privacy: "เสียงส่งไปยังผู้ให้บริการที่คุณเลือก ประวัติถูกเข้ารหัสเก็บในเครื่อง",
  };
}

/** Newest first, at most `limit` rows. */
export function recentEntries(entries: readonly HistoryEntry[], limit = HOME_RECENT_LIMIT): HistoryEntry[] {
  return [...entries].sort((a, b) => b.timestamp - a.timestamp).slice(0, limit);
}

/** "14:32" for today, "6 ธ.ค." style short date otherwise. */
export function recentTimeLabel(timestamp: number, now: number = Date.now()): string {
  const date = new Date(timestamp);
  const today = new Date(now);
  const sameDay =
    date.getFullYear() === today.getFullYear() &&
    date.getMonth() === today.getMonth() &&
    date.getDate() === today.getDate();
  return sameDay ? formatThaiTime(date) : formatThaiShortDate(date);
}
