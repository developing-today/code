import { defineConfig } from "@playwright/test";

export default defineConfig({
  testDir: "./atlas-notes",
  workers: 1,
  reporter: "list",
  use: { browserName: "chromium", trace: "retain-on-failure" },
});
