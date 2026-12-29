// In-memory release Worker used by the explicit staged artifact tests.
import { createRequire } from "node:module";
import { releaseModules } from "../scripts/launchpad-release-bundle.mjs";
import { origin, signIn } from "./launchpad-fixture.mjs";

const require = createRequire(import.meta.url);
const { Miniflare, convertV4MiniflareOptions } = createRequire(require.resolve("wrangler"))("miniflare");
export const revision = "e".repeat(40);

export async function launchRelease(t) {
  const options = { cf: {}, workers: [{
    name: "launchpad", compatibilityDate: "2026-10-01", compatibilityFlags: ["nodejs_compat"],
    modules: await releaseModules(),
    bindings: { VERSION: revision, RUN_ISSUER_ORIGIN: origin },
    durableObjects: { STORE: { className: "PublicLaunchpad", useSQLite: true } },
    d1Databases: { GRAPH: "graph-test" }, r2Buckets: ["PACKAGES", "GRAPH_BLOBS"],
    serviceBindings: { STARTER: () => new Response("Unavailable", { status: 404 }) },
  }] };
  const mf = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
  t.after(() => mf.dispose());
  const account = await signIn(mf);
  return { mf, account };
}
