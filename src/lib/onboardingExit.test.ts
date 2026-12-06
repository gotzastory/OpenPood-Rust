import { describe, expect, it, vi } from "vitest";
import {
  dashboardUrlAfterOnboarding,
  goToDashboardAfterOnboarding,
} from "./onboardingExit";

describe("dashboardUrlAfterOnboarding (Issue #6)", () => {
  it("switches the production onboarding URL to the Dashboard", () => {
    expect(
      dashboardUrlAfterOnboarding(
        "http://tauri.localhost/index.html?surface=onboarding#/",
      ),
    ).toBe("http://tauri.localhost/index.html?surface=main#/");
  });

  it("drops the /onboarding route as well", () => {
    expect(
      dashboardUrlAfterOnboarding(
        "http://tauri.localhost/index.html?surface=onboarding#/onboarding",
      ),
    ).toBe("http://tauri.localhost/index.html?surface=main#/");
  });

  it("works for the dev server URL and keeps other query params", () => {
    expect(
      dashboardUrlAfterOnboarding(
        "http://localhost:1420/index.html?surface=onboarding&x=1#/onboarding",
      ),
    ).toBe("http://localhost:1420/index.html?surface=main&x=1#/");
  });

  it("never leaves surface=onboarding in the result", () => {
    const out = new URL(
      dashboardUrlAfterOnboarding("http://tauri.localhost/index.html?surface=onboarding"),
    );
    expect(out.searchParams.get("surface")).toBe("main");
    expect(out.hash).toBe("#/");
  });
});

describe("goToDashboardAfterOnboarding", () => {
  it("navigates with location.replace to the Dashboard URL", () => {
    const replace = vi.fn();
    goToDashboardAfterOnboarding({
      href: "http://tauri.localhost/index.html?surface=onboarding#/",
      replace,
    });
    expect(replace).toHaveBeenCalledOnce();
    expect(replace).toHaveBeenCalledWith(
      "http://tauri.localhost/index.html?surface=main#/",
    );
  });
});
