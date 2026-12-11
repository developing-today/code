import { defineConfig } from "@playwright/test";

export default defineConfig({
  testDir: "./study",
  workers: 1,
  reporter: "list",
  use: { browserName: "chromium", baseURL: "http://127.0.0.1:18792" },
  webServer: {
    command: "python3 -m http.server 18792 --bind 127.0.0.1 --directory ..",
    url: "http://127.0.0.1:18792/apps/study/web/",
  },
});
