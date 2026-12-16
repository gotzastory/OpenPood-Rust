import { defineConfig } from "vitest/config";

// Standalone vitest config so tests do not load vite.config.ts (Tauri dev server settings).
export default defineConfig({
  test: {
    include: ["src/**/*.test.ts"],
    // Cold ICU load under parallel workers on Windows CI can pass the 5s default.
    testTimeout: 15_000,
  },
});
