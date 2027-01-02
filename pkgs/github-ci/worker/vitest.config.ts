import { cloudflareTest } from "@cloudflare/vitest-plugin";
import { defineConfig } from "vitest/config";

// Cloudflare's Vitest plugin registers the Workers runtime as a Vite plugin;
// the legacy defineWorkersConfig + test.poolOptions.workers API is removed.
export default defineConfig({
  test: {
    setupFiles: ["./test/setup.ts"],
  },
  plugins: [
    cloudflareTest({
      wrangler: { configPath: "./wrangler.toml" },
      miniflare: {
        d1Databases: ["CHECK_TEST_DB"],
        bindings: {
          GITHUB_WEBHOOK_SECRET: "test-webhook-secret",
          TURSO_PLATFORM_TOKEN: "test-platform-token",
          TURSO_QUEUE_TOKEN: "test-queue-token",
          EVENTS_BROKER_URL: "",
          // The tests mock the Turso hosts; production uses d1gw:// URLs
          // (wrangler.toml) through the D1GW service binding.
          TURSO_PLATFORM_URL: "https://fleet-platform-dezren39.aws-us-east-1.turso.io",
          TURSO_QUEUE_URL: "https://fleet-queue-dezren39.aws-us-east-1.turso.io",
        },
        serviceBindings: {
          D1GW: () => new Response("d1-gateway is not used in tests", { status: 500 }),
        },
      },
    }),
  ],
});
