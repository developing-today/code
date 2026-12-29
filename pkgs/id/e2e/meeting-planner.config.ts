import { defineConfig } from "@playwright/test";

export default defineConfig({
  testDir: "./meeting-planner",
  workers: 1,
  reporter: "list",
  use: { browserName: "chromium", baseURL: "http://127.0.0.1:18791" },
  webServer: {
    command: "python3 ../apps/meeting-planner/planner.py serve --port 18791",
    url: "http://127.0.0.1:18791/meeting-planner",
  },
});
