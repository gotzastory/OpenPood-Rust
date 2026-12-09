import { Fragment, useEffect, useLayoutEffect, useState } from "react";
import { DashboardNavItem } from "../components/DashboardNavItem";
import { TitleBar } from "../components/TitleBar";
import { AboutDialog } from "../components/AboutDialog";
import type { AppMenuAction } from "../lib/appMenu";
import { UsageNavItem } from "../components/UsageNavItem";
import { icons } from "../lib/icons";
import {
  isNarrowWindow,
  isSidebarCollapsed,
  readSidebarCollapsed,
  SIDEBAR_NARROW_QUERY,
  toggleSidebar,
  writeSidebarCollapsed,
  type SidebarState,
} from "../lib/sidebar";
import { resolveInitialTheme, THEME_STORAGE_KEY, type Theme } from "../lib/theme";
import { DictionaryPage } from "./dictionary";
import { HistoryPage } from "./history";
import { HomePage } from "./home";
import { SettingsPage } from "./settings";

// "/apps" (per-app profiles) comes in Phase 2 of the Tauri port.
type Route = "/" | "/history" | "/dictionary" | "/settings";

const NAV_ITEMS: { route: Route; label: string; icon: string }[] = [
  { route: "/", label: "หน้าหลัก", icon: icons.home },
  { route: "/history", label: "ประวัติการถอดเสียง", icon: icons.history },
  { route: "/dictionary", label: "คำศัพท์", icon: icons.book },
];

export { resolveInitialTheme };

const SIDEBAR_ID = "dashboard-sidebar";

export function routeFromHash(hash: string): Route {
  const route = hash.replace(/^#/, "") || "/";
  if (
    route === "/history" ||
    route === "/dictionary" ||
    route === "/settings"
  ) {
    return route;
  }
  return "/";
}

export function DashboardPage() {
  const [navigation, setNavigation] = useState(() => ({
    route: routeFromHash(location.hash),
    refreshKey: 0,
  }));

  useEffect(() => {
    const showCurrentRoute = () => {
      setNavigation((current) => ({
        route: routeFromHash(location.hash),
        refreshKey: current.refreshKey + 1,
      }));
    };
    const unsubscribe = window.typeless.onNavigate((route) => {
      const nextHash = `#${route}`;
      if (location.hash === nextHash) showCurrentRoute();
      else location.hash = route;
    });

    window.addEventListener("hashchange", showCurrentRoute);
    return () => {
      window.removeEventListener("hashchange", showCurrentRoute);
      unsubscribe();
    };
  }, []);

  const [theme, setTheme] = useState<Theme>(resolveInitialTheme);

  useLayoutEffect(() => {
    document.documentElement.dataset.theme = theme;
    try {
      localStorage.setItem(THEME_STORAGE_KEY, theme);
    } catch {
      // Persistence is best-effort; the theme still applies for this session.
    }
  }, [theme]);

  const [sidebar, setSidebar] = useState<SidebarState>(() => ({
    stored: readSidebarCollapsed(),
    narrow: isNarrowWindow(),
    narrowOpen: false,
  }));
  const collapsed = isSidebarCollapsed(sidebar);

  useEffect(() => {
    const query = window.matchMedia?.(SIDEBAR_NARROW_QUERY);
    if (!query) return;
    // Crossing the width threshold resets a temporary "open" from the menu button.
    // The main window starts hidden, so its width can change before this effect runs
    // or while media-query events are not delivered: also re-check on resize and on mount.
    const sync = () =>
      setSidebar((current) =>
        current.narrow === query.matches ? current : { ...current, narrow: query.matches, narrowOpen: false },
      );
    query.addEventListener("change", sync);
    window.addEventListener("resize", sync);
    sync();
    return () => {
      query.removeEventListener("change", sync);
      window.removeEventListener("resize", sync);
    };
  }, []);

  const onToggleSidebar = () => {
    setSidebar((current) => {
      const next = toggleSidebar(current);
      if (next.stored !== current.stored) writeSidebarCollapsed(next.stored);
      return next;
    });
  };
  const expandSidebar = () => {
    if (collapsed) onToggleSidebar();
  };

  const [aboutOpen, setAboutOpen] = useState(false);
  // App menu (title-bar hamburger, Figma "Menu open"). Window and Edit
  // commands are handled in TitleBar / AppMenu; these are the app ones.
  const onMenuAction = (action: AppMenuAction) => {
    if (action === "toggleSidebar") onToggleSidebar();
    else if (action === "toggleTheme") setTheme((current) => (current === "light" ? "dark" : "light"));
    else if (action === "about") setAboutOpen(true);
    else if (action.startsWith("go:")) location.hash = action.slice(3);
  };

  const navItem = (label: string, icon: string, active: boolean, onSelect: () => void, pressed?: boolean) => (
    <li className={collapsed ? "tooltip tooltip-right" : undefined} data-tip={collapsed ? label : undefined}>
      <DashboardNavItem
        label={label}
        icon={icon}
        active={active}
        pressed={pressed}
        collapsed={collapsed}
        onSelect={onSelect}
      />
    </li>
  );

  return (
    <div className="dashboard-shell flex h-screen flex-col bg-base-200 text-base-content">
      <TitleBar
        menu={{
          context: { sidebarCollapsed: collapsed, theme, route: navigation.route },
          onAction: onMenuAction,
        }}
      />
      <div className="flex min-h-0 flex-1">
      {/* Quiet sidebar (Figma Desktop): same tone as the page, so the content cards lead.
          The logo lives in the title bar; View → "ยุบแถบด้านข้าง" in its menu folds this to a 64px rail. */}
      <aside
        id={SIDEBAR_ID}
        className={`dashboard-sidebar flex shrink-0 flex-col border-r border-base-300 bg-base-200 ${collapsed ? "w-16" : "w-60"}`}
        data-collapsed={collapsed}
        aria-label="เมนูหลัก"
      >
        {!collapsed && (
          <div className="px-3 pt-3">
            <p className="sidebar-tagline text-secondary">พูดให้เป็นข้อความ</p>
          </div>
        )}
        <ul className={`menu menu-vertical w-full flex-1 gap-1 px-3${collapsed ? " pt-3" : ""}`} aria-label="หน้าหลัก">
          {NAV_ITEMS.map((item) => (
            <Fragment key={item.route}>
              {navItem(item.label, item.icon, item.route === navigation.route, () => {
                location.hash = item.route;
              })}
            </Fragment>
          ))}
        </ul>
        <ul className="menu menu-vertical mt-auto w-full gap-1 px-3 py-3" aria-label="เครื่องมือ">
          <UsageNavItem key={navigation.refreshKey} collapsed={collapsed} onExpandSidebar={expandSidebar} />
          {navItem(
            "ธีมมืด",
            theme === "light" ? icons.moon : icons.sun,
            false,
            () => {
              setTheme((current) => (current === "light" ? "dark" : "light"));
            },
            theme === "dark",
          )}
          {navItem("การตั้งค่า", icons.settings, navigation.route === "/settings", () => {
            location.hash = "/settings";
          })}
          {/* PR #6 appends DashboardNavItem label="ออกจากโปรแกรม" here.
              The slot stays in the footer menu and takes no height until that item exists. */}
          <li id="sidebar-quit-slot" data-slot="quit" hidden />
        </ul>
      </aside>
      <main
        className="dashboard-scrollbar min-w-0 flex-1 overflow-y-auto px-4 py-5 outline-none lg:px-8 lg:py-6"
        id="content"
        tabIndex={-1}
      >
        {navigation.route === "/" ? (
          <HomePage key={navigation.refreshKey} />
        ) : navigation.route === "/history" ? (
          <HistoryPage key={navigation.refreshKey} />
        ) : navigation.route === "/dictionary" ? (
          <DictionaryPage key={navigation.refreshKey} />
        ) : (
          <SettingsPage key={navigation.refreshKey} />
        )}
      </main>
      </div>
      {aboutOpen && <AboutDialog onClose={() => setAboutOpen(false)} />}
    </div>
  );
}
