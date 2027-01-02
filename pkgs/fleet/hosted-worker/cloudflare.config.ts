import { bindings, defineConfig } from "cf/config";
import * as entrypoint from "./src/worker.ts" with { type: "cf-worker" };

// fleet-hosted — deployment configuration for the repository-pinned
// cf CLI, mirroring wrangler.toml (kept for local dev; the
// wrangler.kv-preview-*.toml fixtures are test-only and untouched).
// The */5 feed-builder cron is a trigger, not version content: it
// is already deployed, and cf applies trigger changes separately
// (`cf workers triggers deploy`), so it is not restated here.
// Door secrets (RP material, BRIDGE_PM_TOKEN,
// DECISION_EVENTS_WEBHOOK_SECRET, …) are installed per version by
// name and are never config: uploaded versions carry the deployed
// secret values forward.
export default defineConfig({
  worker: {
    name: "fleet-hosted",
    compatibilityDate: "2025-06-01",
    workersDev: true,
    entrypoint,
    env: {
      // The deployed commit the /version route names (#15793); cf
      // has no --var, so the config stamps it from the environment
      // at upload time (the fleet pattern).
      VERSION: bindings.text(process.env.GITHUB_SHA ?? "unknown"),
      RP_AUDIENCE: bindings.text("fleet-hosted"),
      DECISION_EVENTS_WEBHOOK_URL: bindings.text("https://decision-events.developing-today.workers.dev/events"),
      BRIDGE: bindings.worker({ worker: "message-bridge" }),
      DECISION_EVENTS: bindings.worker({ worker: "decision-events" }),
      PM_MANAGED_AUTHORITY: bindings.worker({ worker: "pm-service", exportName: "McpxPrivateAuthority" }),
      MCPX: bindings.worker({ worker: "mcpx", exportName: "McpxBootstrapEntrypoint" }),
      AI_ROUTER: bindings.worker({ worker: "ai-router" }),
      QUEUE_D1: bindings.d1({
        id: "c17186b0-e27f-4b0b-9429-54c1ecf2f4fb",
        name: "fleet-queue",
      }),
      FLEET_CONFIG_D1: bindings.d1({
        id: "71995a94-7184-4d69-a730-ff7604df02f1",
        name: "fleet-config",
      }),
      SECRETS_KV: bindings.kv({ id: "0f35f9bbfb6c4dd1b9416ee7b03cbe27" }),
      FEED_KV: bindings.kv({ id: "88d6c91485c9492bb51b04ba914fc76b" }),
    },
  },
});
