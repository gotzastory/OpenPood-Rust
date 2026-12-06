/**
 * Where the main window goes when onboarding ends (Issue #6).
 *
 * Tauri opens onboarding as `index.html?surface=onboarding#/onboarding`.
 * main.ts picks the page from `surface`, so changing only the hash and
 * reloading lands on onboarding step 1 again. Switch the surface to
 * `main` and the route to the Dashboard home.
 */
export function dashboardUrlAfterOnboarding(href: string): string {
  const url = new URL(href);
  url.searchParams.set("surface", "main");
  url.hash = "/";
  return url.toString();
}

/** Leave onboarding for the Dashboard without an app restart. */
export function goToDashboardAfterOnboarding(
  loc: Pick<Location, "href" | "replace"> = location,
): void {
  // replace(): onboarding should not stay in the window's back history.
  loc.replace(dashboardUrlAfterOnboarding(loc.href));
}
