import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { SHOW_IDLE_UPDATE_SCHEDULE, UpdatePanel, updateStatusLine } from "./UpdatePanel";

const IDLE_SCHEDULE = "เช็กเวอร์ชันใหม่อัตโนมัติเมื่อเปิดแอป และทุก 6 ชั่วโมง";

describe("updateStatusLine", () => {
  it("hides the idle schedule until B8 turns the flag on", () => {
    expect(SHOW_IDLE_UPDATE_SCHEDULE).toBe(false);
    expect(updateStatusLine("idle")).toBeNull();
    expect(updateStatusLine("idle", true)).toBe(IDLE_SCHEDULE);
  });

  it("keeps every other phase's copy", () => {
    expect(updateStatusLine("checking")).toBe("กำลังเช็กเวอร์ชันใหม่…");
    expect(updateStatusLine("current")).toBe("คุณใช้เวอร์ชันล่าสุดแล้ว");
    expect(updateStatusLine("downloading")).toBe("กำลังดาวน์โหลด… ใช้แอปต่อได้");
    expect(updateStatusLine("disabled")).toBe("ตัวอัปเดตยังไม่ถูกเชื่อมกับ release");
  });
});

describe("UpdatePanel idle markup", () => {
  it("does not render the schedule line or a status dot before a status arrives", () => {
    const html = renderToStaticMarkup(createElement(UpdatePanel));
    expect(html).not.toContain(IDLE_SCHEDULE);
    expect(html).not.toContain('class="status');
    expect(html).toContain("อัปเดต OpenPood");
  });
});
