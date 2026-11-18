import { installTypelessBridge } from "../lib/typeless";
import "../styles/style.css";
import "../types.d.ts";
import { mountWidget } from "../runtime/widget";

installTypelessBridge();

const app = document.querySelector<HTMLDivElement>("#app")!;

const DASHBOARD_ROUTES = ["/", "/history", "/dictionary", "/settings"];
const hash = location.hash.replace(/^#/, "");
const params = new URLSearchParams(location.search);
const surface = params.get("surface");

if (hash === "/onboarding" || surface === "onboarding") {
  void import("../styles/onboarding.css");
  void import("../pages/onboarding").then(({ mountOnboarding }) =>
    mountOnboarding(app),
  );
} else if (DASHBOARD_ROUTES.includes(hash) || surface === "main") {
  if (!hash || hash === "main") location.hash = "/";
  void import("../styles/dashboard.css");
  void import("./shell").then(({ mountShell }) => mountShell(app));
} else {
  mountWidget(app);
}
