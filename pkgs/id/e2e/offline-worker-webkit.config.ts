import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { defineConfig, devices } from "@playwright/test";

// Opt-in Linux Playwright WebKit witness, not a claim about physical Safari/iOS.
// Use a fresh test server, built ID assets, and synthetic worker manifests.
// From e2e: playwright test --config=offline-worker-webkit.config.ts.
const port = 4478;
const baseURL = `http://localhost:${port}`;
const data = mkdtempSync(join(tmpdir(), "id-e2e-webkit-worker-"));

export default defineConfig({
  testDir: "./tests",
  testMatch: "offline-service-worker.spec.ts",
  grep: /a changed worker build clears old pages and keeps immutable bytes/,
  forbidOnly: true,
  retries: 0,
  workers: 1,
  reporter: "list",
  timeout: 45_000,
  projects: [{ name: "webkit", use: { ...devices["Desktop Safari"], baseURL } }],
  webServer: {
    command: `../target/debug/id --data-dir ${JSON.stringify(data)} serve --web --port ${port} --ephemeral --no-mdns --no-relay --no-gossip`,
    url: `${baseURL}/sw.js`,
    reuseExistingServer: false,
    timeout: 60_000,
    stdout: "pipe",
    stderr: "pipe",
  },
});
