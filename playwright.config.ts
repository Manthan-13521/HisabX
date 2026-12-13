import { defineConfig } from "@playwright/test";

export default defineConfig({
  testDir: "./tests/browser",
  use: { baseURL: "http://127.0.0.1:14180" },
  webServer: {
    command: "pnpm exec vite --host 127.0.0.1 --port 14180 --strictPort",
    url: "http://127.0.0.1:14180",
  },
});
