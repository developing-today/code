import { bindings, defineConfig } from "cf/config";
import * as entrypoint from "./src/index.ts" with { type: "cf-worker" };

// github-ci Worker — deployment configuration for the
// repository-pinned cf CLI, mirroring wrangler.toml (kept for local
// dev). The cron triggers (*/5 and the daily 17 4) are not version
// content: they are already deployed, and cf applies trigger
// changes separately (`cf workers triggers deploy`), so they are
// not restated here.
export default defineConfig({
  worker: {
    name: "github-ci",
    compatibilityDate: "2025-09-15",
    workersDev: true,
    entrypoint,
    env: {
      // The deployed commit the /version route names (#15793); cf
      // has no --var, so the config stamps it from the environment
      // at upload time (the fleet pattern).
      VERSION: bindings.text(process.env.GITHUB_SHA ?? "unknown"),
      TURSO_PLATFORM_URL: bindings.text("d1gw://fleet-platform"),
      TURSO_QUEUE_URL: bindings.text("d1gw://fleet-queue"),
      EVENTS_BROKER_URL: bindings.text("https://queue-broker.security.cab"),
      CHECK_ORCHESTRATOR_ENABLED: bindings.text("on"),
      D1GW: bindings.worker({ worker: "d1-gateway", exportName: "Gateway" }),
    },
  },
});
