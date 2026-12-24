// In-memory release Worker used by the explicit staged artifact tests.
import { readFileSync } from "node:fs";
import { basename, resolve } from "node:path";
import { createRequire } from "node:module";
import { build } from "esbuild";
import { origin, signIn } from "./launchpad-fixture.mjs";

const require = createRequire(import.meta.url);
const { Miniflare, convertV4MiniflareOptions } = createRequire(require.resolve("wrangler"))("miniflare");
export const revision = "e".repeat(40);

export async function launchRelease(t) {
  const wasm = [];
  const { outputFiles } = await build({
    entryPoints: ["src/realms-release.ts"], bundle: true, format: "esm", write: false,
    external: ["cloudflare:*", "node:*"],
    plugins: [{ name: "compiled-release", setup(builder) {
      builder.onResolve({ filter: /\.wasm$/ }, ({ path, resolveDir }) => {
        const name = basename(path);
        wasm.push({ type: "CompiledWasm", path: name, contents: readFileSync(resolve(resolveDir, path)) });
        return { path: "./" + name, external: true };
      });
    } }],
  });
  const options = { cf: {}, workers: [{
    name: "launchpad", compatibilityDate: "2026-10-01", compatibilityFlags: ["nodejs_compat"],
    modules: [{ type: "ESModule", path: "release.mjs", contents: outputFiles[0].text }, ...wasm],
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
