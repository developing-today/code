import { bindings, defineConfig, exports } from "cf/config";
import * as entrypoint from "./src/index.ts" with { type: "cf-worker" };

// pm-notify relay Worker (#8569 Phase 2) — deployment configuration
// for the repository-pinned cf CLI, mirroring wrangler.toml (kept
// for local dev). The relay's secrets (RELAY_SHARED_SECRET,
// VAPID_PRIVATE_KEY) are never here: uploaded versions carry the
// deployed secret values forward, and rotation stays a
// secrets-door operation.
export default defineConfig({
  worker: {
    name: "pm-notify",
    compatibilityDate: "2025-09-15",
    workersDev: true,
    entrypoint,
    exports: {
      // Existing v1 migration: retain the provisioned SQLite namespace.
      PmNotify: exports.durableObject({ storage: "sqlite" }),
    },
    env: {
      // The deployed commit the /version route names (#15793); cf
      // has no --var, so the config stamps it from the environment
      // at upload time (the fleet pattern).
      VERSION: bindings.text(process.env.GITHUB_SHA ?? "unknown"),
      PM_NOTIFY: bindings.durableObject({
        worker: "pm-notify",
        exportName: "PmNotify",
      }),
    },
  },
});
