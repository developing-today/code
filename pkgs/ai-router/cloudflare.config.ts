import { bindings, defineConfig, triggers } from "cf/config";
import * as entrypoint from "./src/index.ts" with { type: "cf-worker" };

// ai-router deployment source of truth for the cf versions flow.
// Secrets are never here: fleet secrets hold them by name and a deploy
// uploads them with the new version (--secrets-file).
export default defineConfig({
  worker: {
    name: "ai-router",
    compatibilityDate: "2025-09-15",
    entrypoint,
    env: {
      AI: bindings.ai(),
      METER: bindings.kv({ id: "4a2e799ffaa34a25a74192a2ae4286e0" }),
      SERVICE_BASE: bindings.text("https://atlas-search.security.cab"),
      DAILY_CAP_USD: bindings.text("1"),
      VERSION: bindings.text(process.env.GITHUB_SHA ?? "unknown"),
      GEMINI_ENABLED: bindings.text("0"),
      PM_LIVE: bindings.worker({ worker: "pm-service", exportName: "LiveEventsEntrypoint" }),
    },
    triggers: [
      triggers.scheduled({ schedule: "*/5 * * * *" }),
      triggers.scheduled({ schedule: "7 * * * *" }),
    ],
  },
});
