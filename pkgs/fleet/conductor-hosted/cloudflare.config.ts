import { bindings, defineConfig } from "cf/config";
import * as entrypoint from "./src/index.ts" with { type: "cf-worker" };

// fleet-conductor-hosted — deployment configuration for the
// repository-pinned cf CLI, mirroring wrangler.toml (kept for local
// dev). The caller table (CALLER_TOKEN_SHA256) is an installed
// secret, never config: uploaded versions carry the deployed secret
// value forward, and caller provisioning stays a separate
// secrets-door operation. The */15 cron is a trigger, not version
// content: it is already deployed, and cf applies trigger changes
// separately (`cf workers triggers deploy`), so it is not restated
// here.
export default defineConfig({
  worker: {
    name: "fleet-conductor-hosted",
    compatibilityDate: "2025-09-15",
    workersDev: true,
    observability: { enabled: true },
    entrypoint,
    env: {
      // The deployed commit the /version route names (#15793); cf
      // has no --var, so the config stamps it from the environment
      // at upload time (the fleet pattern).
      VERSION: bindings.text(process.env.GITHUB_SHA ?? "unknown"),
      CF_VERSION_METADATA: bindings.versionMetadata(),
      DB: bindings.d1({
        id: "2b1edc83-5c7f-4bbe-ae87-589a8f06bdb8",
        name: "fleet-conductor",
      }),
    },
  },
});
