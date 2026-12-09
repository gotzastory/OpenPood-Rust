import { getCurrentWindow, type Window } from "@tauri-apps/api/window";

// Buttons of the custom title bar (the main window has no system frame).
// Close goes through the normal close request, which Rust turns into "hide to tray".

function current(): Window | null {
  try {
    return getCurrentWindow();
  } catch {
    return null;
  }
}

function run(action: (win: Window) => Promise<unknown>): void {
  const win = current();
  if (win) void action(win).catch(() => {});
}

export const windowControls = {
  minimize: () => run((win) => win.minimize()),
  toggleMaximize: () => run((win) => win.toggleMaximize()),
  close: () => run((win) => win.close()),
  isMaximized: async (): Promise<boolean> => {
    const win = current();
    if (!win) return false;
    return win.isMaximized().catch(() => false);
  },
};
