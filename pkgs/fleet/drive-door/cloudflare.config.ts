import { bindings, defineConfig } from "cf/config";
import * as entrypoint from "./src/index.ts" with { type: "cf-worker" };

// drive-door — deployment configuration for the repository-pinned
// cf CLI, mirroring wrangler.toml (kept for local dev). The caller
// table (CALLER_TOKEN_SHA256) and the service-account key
// (GOOGLE_SA_KEY_JSON) are installed secrets, never config: uploaded
// versions carry the deployed secret values forward, and caller
// provisioning stays a separate secrets-door operation.
export default defineConfig({
  worker: {
    name: "drive-door",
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
    },
  },
});
