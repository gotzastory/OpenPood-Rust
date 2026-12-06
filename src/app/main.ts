import { installTypelessBridge } from "../lib/typeless";
import "../styles/style.css";
import "../types.d.ts";
import { mountWidget } from "../runtime/widget";

// Tauri has no preload script: expose the same window.typeless API the
// Electron renderer uses, backed by Tauri invoke/listen.
installTypelessBridge();

const app = document.querySelector<HTMLDivElement>("#app")!;

// "/apps" (per-app profiles) is not ported yet — Phase 2.
const DASHBOARD_ROUTES = ["/", "/history", "/dictionary", "/settings"];
const hash = location.hash.replace(/^#/, "");
// Tauri opens the main window as index.html?surface=main|onboarding#<route>.
const surface = new URLSearchParams(location.search).get("surface");

if (hash === "/onboarding" || surface === "onboarding") {
  import("../styles/onboarding.css");
  import("../pages/onboarding").then(({ mountOnboarding }) =>
    mountOnboarding(app),
  );
} else if (DASHBOARD_ROUTES.includes(hash) || surface === "main") {
  if (!hash) location.hash = "/";
  import("../styles/dashboard.css");
  import("./shell").then(({ mountShell }) => mountShell(app));
} else {
  mountWidget(app);
}
