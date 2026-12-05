import { describe, expect, it } from "vitest";
import { routeFromHash } from "./shell";

describe("routeFromHash", () => {
  it("accepts dashboard routes and falls back to home", () => {
    expect(routeFromHash("#/history")).toBe("/history");
    expect(routeFromHash("/settings")).toBe("/settings");
    // Apps page is Phase 2 of the Tauri port; until then it falls back home.
    expect(routeFromHash("/apps")).toBe("/");
    expect(routeFromHash("#/not-allowed")).toBe("/");
  });
});
