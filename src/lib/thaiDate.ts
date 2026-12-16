/**
 * Cached `th-TH` formatters: building one per call is slow on a cold ICU load.
 * shortcut: the time zone is fixed at load, rebuild per call if it must follow a live OS change.
 */
function thaiFormatter(options: Intl.DateTimeFormatOptions): (date: Date) => string {
  const format = new Intl.DateTimeFormat("th-TH", options);
  // `format` throws on an invalid date; `toLocale*String` returned "Invalid Date".
  return (date) => (Number.isNaN(date.getTime()) ? "Invalid Date" : format.format(date));
}

export const formatThaiTime = thaiFormatter({ hour: "2-digit", minute: "2-digit" });
export const formatThaiDate = thaiFormatter({ day: "numeric", month: "short", year: "numeric" });
export const formatThaiShortDate = thaiFormatter({ day: "numeric", month: "short" });
