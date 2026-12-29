import { bindings, defineConfig } from "cf/config";

// Deployment configuration for the repository-pinned cf CLI, mirroring
// wrangler.jsonc (which stays for local dev and deploy.sh dry runs).
// The git.security.cab custom domain is a trigger, not version
// content: it is already deployed, and cf applies trigger changes
// separately (`cf workers triggers deploy`), so it is not restated
// here.
export default defineConfig({
  worker: {
    name: "fleet-git-rehost",
    compatibilityDate: "2026-10-25",
    entrypoint: "src/index.js",
    observability: { enabled: true },
    workersDev: true,
    env: {
      // The deployed commit the /version route names (#15793); cf has
      // no --var, so the config stamps it from the environment at
      // upload time (the fleet pattern).
      VERSION: bindings.text(process.env.GITHUB_SHA ?? "unknown"),
      // The publisher (bin/rehost_publish.py) writes refs.json + packs
      // into this bucket; the Worker only ever reads it.
      REHOST: bindings.r2({ name: "fleet-git-rehost" }),
    },
  },
});
