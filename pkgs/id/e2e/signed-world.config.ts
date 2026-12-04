import { defineConfig, devices } from "@playwright/test";

// Separate fixture: used by the scheduled hosted E2E check and on demand.
// Run each spec/browser in its own invocation for an empty signed world.
const executable = process.env.ID_SIGNED_WORLD_E2E_BIN;
if (!executable) throw new Error("Set ID_SIGNED_WORLD_E2E_BIN to the built signed_world_e2e example");
const port = Number(process.env.ID_SIGNED_WORLD_E2E_PORT ?? "4187");
if (!Number.isSafeInteger(port) || port < 1 || port > 65535) throw new Error("Invalid loopback port");
const baseURL = `http://127.0.0.1:${port}`;
const quoted = "'" + executable.replaceAll("'", "'\\''") + "'";

// The default signed-world suite remains the structured screen fixture.
const fixture = process.env.ID_SIGNED_WORLD_E2E_PROGRAM ?? "screen";
if (fixture !== "screen" && fixture !== "text-counter") throw new Error("Unknown signed world fixture");

export default defineConfig({
  testDir: fixture === "text-counter" ? "./signed-world-text" : "./signed-world",
  workers: 1,
  retries: 0,
  reporter: "list",
  timeout: 45_000,
  projects: [
    // Match the default Nix E2E policy: Chromium crashes in the build sandbox.
    ...(!process.env.NIX_BUILD_TOP
      ? [{ name: "chromium", use: { ...devices["Desktop Chrome"], baseURL } }]
      : []),
    { name: "firefox", use: { ...devices["Desktop Firefox"], baseURL } },
  ],
  webServer: {
    command: `${quoted} ${port} ${fixture}`,
    url: `${baseURL}/world`,
    reuseExistingServer: false,
    timeout: 60_000,
    gracefulShutdown: { signal: "SIGINT", timeout: 5_000 },
  },
});
