import { defineConfig } from "vitest/config";

// Standalone vitest config so tests do not load vite.config.ts (Tauri dev server settings).
export default defineConfig({
  test: {
    include: ["src/**/*.test.ts"],
  },
});
