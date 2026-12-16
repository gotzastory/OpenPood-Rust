import { describe, expect, it } from "vitest";
import { updateSubtitle } from "./UpdatePanel";

describe("updateSubtitle", () => {
  it("states the 2 hour check interval of the updater", () => {
    expect(updateSubtitle("idle")).toContain("2 ชั่วโมง");
    expect(updateSubtitle("idle")).not.toContain("6 ชั่วโมง");
    expect(updateSubtitle("disabled")).toContain("ยังไม่เช็กอัปเดตเอง");
  });
});
