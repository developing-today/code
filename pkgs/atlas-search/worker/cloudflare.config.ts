import { bindings, defineConfig, exports } from "cf/config";
import * as entrypoint from "./src/index.ts" with { type: "cf-worker" };

const hotCacheDatabaseId = process.env.HOT_CACHE_DATABASE_ID ?? "38a3e95d-163b-49f9-abf4-eeea4cf77cbb";

// atlas-search Worker — deployment source of truth for the cf versions
// flow (see README.md). Mirrors wrangler.toml, which drives local dev
// and tests; keep the two in step. The Worker's secrets (GATE_TOKEN,
// SERVICE_TOKEN, ACCESS_CLIENT_ID, ACCESS_CLIENT_SECRET) are never
// here: fleet secrets hold them by name, and a deploy uploads them
// with the new version (cf workers versions create --secrets-file)
// so no version ever deploys without its gate and service tokens.
export default defineConfig({
  worker: {
    name: "atlas-search",
    compatibilityDate: "2025-09-15",
    entrypoint,
    exports: {
      QueryCache: exports.durableObject({ storage: "sqlite" }),
    },
    env: {
      QUERY_CACHE: bindings.durableObject({ worker: "atlas-search", exportName: "QueryCache" }),
      SERVICE_BASE: bindings.text("https://atlas-search.security.cab"),
      // D1 tenant hot cache (#9134 §5, #13100): mirrors the
      // wrangler.toml binding; this database also stores the deploy
      // registry. The cache remains flag-off by default.
      HOT_CACHE: bindings.d1({ name: "atlas-hot-cache", id: hotCacheDatabaseId }),
      HOT_CACHE_ENABLED: bindings.text("false"),
      // The deployed commit the /version route names (#15793). This
      // config runs at build time in the cf versions flow: hand it
      // GITHUB_SHA and each uploaded version names the commit it was
      // built from; a build without it answers "unknown", honestly.
      VERSION: bindings.text(process.env.GITHUB_SHA ?? "unknown"),
      // Cloudflare version metadata (G4, #18610): mirrors the
      // wrangler.toml [version_metadata] binding; /version reports
      // the version id and tag beside the stamped commit above.
      CF_VERSION_METADATA: bindings.versionMetadata(),
    },
  },
});
