import { bindings, defineConfig } from "cf/config";
import * as entrypoint from "./src/index.ts" with { type: "cf-worker" };

// desktop-commander Worker — deployment source of truth for the cf
// versions flow (see README.md). Mirrors wrangler.toml, kept in step
// as the human-readable config record. The Worker's secrets
// (ACCESS_CLIENT_ID, ACCESS_CLIENT_SECRET, MACHINE_BEARER) are never
// here: fleet secrets hold them by name, and a publish uploads them
// with the new version (cf workers versions create --secrets-file) so
// no version ever deploys without its credentials.
export default defineConfig({
  worker: {
    name: "desktop-commander",
    compatibilityDate: "2025-09-15",
    entrypoint,
    env: {
      BRIDGE_BASE: bindings.text("https://commander-link.security.cab"),
      ACCESS_TEAM_DOMAIN: bindings.text("snowy-sun-58a9.cloudflareaccess.com"),
      // Audience of the Access app scoped to /authorize.
      ACCESS_AUD: bindings.text("c6ddf0a5c0ba8742c0a3c74d12495bf5c4fe9bf6f01f604d62583cb2ed353879"),
      OAUTH_KV: bindings.kv({ id: "ea675d3c7d5b4f3b9f1cecae82e57d1b" }),
      REGISTRATION_LIMITER: bindings.rateLimit({ namespace: "33013", simple: { limit: 5, period: 60 } }),
      // The deployed commit the /version route names (#15793). This
      // config runs at build time in the automatic release workflow, whose
      // upload path sets GITHUB_SHA (upload-version.mjs), so each
      // uploaded version names the commit it was built from; a build
      // without it answers "unknown", honestly.
      VERSION: bindings.text(process.env.GITHUB_SHA ?? "unknown"),
    },
  },
});
