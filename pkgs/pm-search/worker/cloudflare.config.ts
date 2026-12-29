import { bindings, defineConfig } from "cf/config";

// pm-search-door — deployment configuration for the
// repository-pinned cf CLI, mirroring wrangler.toml (kept for local
// dev). The */10 cron is a trigger, not version content: it is
// already deployed, and cf applies trigger changes separately
// (`cf workers triggers deploy`), so it is not restated here.
export default defineConfig({
  worker: {
    name: "pm-search-door",
    compatibilityDate: "2025-06-01",
    workersDev: true,
    observability: { enabled: true },
    entrypoint: "src/index.js",
    env: {
      // The deployed commit the /version route names (#15793); cf
      // has no --var, so the config stamps it from the environment
      // at upload time (the fleet pattern).
      VERSION: bindings.text(process.env.GITHUB_SHA ?? "unknown"),
      CF_VERSION_METADATA: bindings.versionMetadata(),
      DRIVE_DOOR_SVC: bindings.worker({ worker: "drive-door" }),
      ATLAS_SEARCH_SVC: bindings.worker({ worker: "atlas-search" }),
      DRIVE_LISTINGS_KV: bindings.kv({
        id: "b28655b021c445849fe1297f3c3423a8",
      }),
    },
  },
});
