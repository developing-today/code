import { defineConfig, devices } from "@playwright/test";

// Separate fixture: used by the scheduled hosted E2E check and on demand.
// Run each spec/browser in its own invocation for an empty signed world.
//
// VM mode (#19744): the NixOS Playwright VM test starts the signed fixture
// as a service on each server VM and points a browser VM at it with
// PLAYWRIGHT_VM_TEST=1 and ID_SIGNED_WORLD_BASE_URL. Playwright then starts
// no server of its own; the fixture service is still the only server.
const vmBaseURL = process.env.ID_SIGNED_WORLD_BASE_URL;
if (vmBaseURL && !process.env.PLAYWRIGHT_VM_TEST) {
  throw new Error("ID_SIGNED_WORLD_BASE_URL is only for the NixOS VM test (PLAYWRIGHT_VM_TEST=1)");
}
if (vmBaseURL && new URL(vmBaseURL).protocol !== "http:") throw new Error("Invalid signed world VM URL");
const executable = process.env.ID_SIGNED_WORLD_E2E_BIN;
if (!vmBaseURL && !executable) throw new Error("Set ID_SIGNED_WORLD_E2E_BIN to the built signed_world_e2e example");
const port = Number(process.env.ID_SIGNED_WORLD_E2E_PORT ?? "4187");
if (!Number.isSafeInteger(port) || port < 1 || port > 65535) throw new Error("Invalid loopback port");
const baseURL = vmBaseURL ? vmBaseURL.replace(/\/+$/, "") : `http://127.0.0.1:${port}`;
const quoted = "'" + (executable ?? "").replaceAll("'", "'\\''") + "'";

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
    // In VM mode, non-loopback plain-HTTP origins are not secure contexts by
    // default, which hides crypto.subtle needed for release verification.
    ...(!process.env.NIX_BUILD_TOP
      ? [
          {
            name: "chromium",
            use: {
              ...devices["Desktop Chrome"],
              baseURL,
              ...(vmBaseURL
                ? { launchOptions: { args: [`--unsafely-treat-insecure-origin-as-secure=${baseURL}`] } }
                : {}),
            },
          },
        ]
      : []),
    {
      name: "firefox",
      use: {
        ...devices["Desktop Firefox"],
        baseURL,
        ...(vmBaseURL
          ? { launchOptions: { firefoxUserPrefs: { "dom.securecontext.allowlist": new URL(baseURL).hostname } } }
          : {}),
      },
    },
  ],
  webServer: vmBaseURL
    ? undefined
    : {
        command: `${quoted} ${port} ${fixture}`,
        url: `${baseURL}/world`,
        reuseExistingServer: false,
        timeout: 60_000,
        gracefulShutdown: { signal: "SIGINT", timeout: 5_000 },
      },
});
