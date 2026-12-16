/** Tauri rejects with the command's Err(String). Only Thai text is meant for users. */
export function ipcErrorText(error: unknown, fallback: string): string {
  const raw = typeof error === "string" ? error : error instanceof Error ? error.message : "";
  return /[\u0E00-\u0E7F]/.test(raw) ? raw.trim() : fallback;
}
