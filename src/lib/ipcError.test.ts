import { describe, expect, it } from "vitest";
import { ipcErrorText } from "./ipcError";

const FALLBACK = "บันทึกไม่สำเร็จ กรุณาลองใหม่อีกครั้ง";

describe("ipcErrorText", () => {
  it("keeps a Thai message from a command, as a string or an Error", () => {
    const reason = "ค่าการตั้งค่ายาวเกินขีดจำกัด";
    expect(ipcErrorText(reason, FALLBACK)).toBe(reason);
    expect(ipcErrorText(new Error(reason), FALLBACK)).toBe(reason);
  });

  it("replaces English and non-text errors with the fallback", () => {
    expect(ipcErrorText("EPERM: operation not permitted", FALLBACK)).toBe(FALLBACK);
    expect(ipcErrorText(undefined, FALLBACK)).toBe(FALLBACK);
    expect(ipcErrorText({ message: "ไทย" }, FALLBACK)).toBe(FALLBACK);
  });
});
