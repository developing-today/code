import { bindings, defineConfig } from "cf/config";
import * as entrypoint from "./src/index.ts" with { type: "cf-worker" };

// id-nav — deployment configuration for the repository-pinned cf
// CLI, mirroring wrangler.toml (kept for local dev). The
// ID_NAV_SERVICE_TOKEN secret is not restated here: uploaded
// versions inherit the serving version's secret_text bindings, and
// the release workflow sets it explicitly with --secrets-file.
export default defineConfig({
  worker: {
    name: "id-nav",
    compatibilityDate: "2026-08-01",
    workersDev: true,
    entrypoint,
    env: {
      // The deployed commit the /version route names; cf has no
      // --var, so the config stamps it from the environment at
      // upload time (the fleet pattern).
      VERSION: bindings.text(process.env.GITHUB_SHA ?? "unknown"),
      SNAPSHOTS: bindings.r2({ name: "id-nav-snapshots" }),
    },
  },
});
