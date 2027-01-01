// Usage: node test/live-launchpad-staged.mjs after build-starter.sh.
// Exercise the exact live suite against the release's local workerd and
// real staged assets, with empty local storage and no upstream services.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { build } from "esbuild";
import { runLiveE2E } from "../platforms/e2e/live/live_deployment_e2e.mjs";

if (process.argv.length !== 2) throw Error("Usage: node test/live-launchpad-staged.mjs");
const expectedSha = execFileSync("git", ["rev-parse", "HEAD"], { encoding: "utf8" }).trim();
assert.match(expectedSha, /^[a-f0-9]{40}$/);
const require = createRequire(import.meta.url);
const { Miniflare, convertV4MiniflareOptions } = createRequire(require.resolve("wrangler"))("miniflare");
const { outputFiles } = await build({
  entryPoints: ["src/public.ts"], format: "esm", bundle: true,
  write: false, external: ["cloudflare:*", "node:*"],
});
const types = {
  html: "text/html", js: "text/javascript", mjs: "text/javascript",
  css: "text/css", wasm: "application/wasm", json: "application/json",
};
async function assets(req) {
  let path = new URL(req.url).pathname;
  if (path.endsWith("/")) path += "index.html";
  if (!path.startsWith("/try/")) return new Response(null, {status: 404});
  const type = types[path.split(".").pop()] ?? "application/octet-stream";
  try {
    return new Response(await readFile("built" + path), {headers: {"content-type": type}});
  } catch (error) {
    if (error.code === "ENOENT") return new Response(null, {status: 404});
    throw error;
  }
}

const options = {
  host: "127.0.0.1", port: 0, cf: {},
  workers: [{
    name: "launchpad",
    modules: [{type: "ESModule", path: "public.mjs", contents: outputFiles[0].text}],
    compatibilityDate: "2026-10-01",
    compatibilityFlags: ["nodejs_compat"],
    bindings: {VERSION: expectedSha},
    durableObjects: {STORE: {className: "PublicLaunchpad", useSQLite: true}},
    serviceBindings: {STARTER: assets},
    outboundService: () => new Response(null, {status: 403}),
    d1Databases: {GRAPH: "demo-test"},
    r2Buckets: {GRAPH_BLOBS: "public-test", PACKAGES: "launchpad-test-packages"},
  }],
};
const mf = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
try {
  const report = await runLiveE2E({ baseUrl: (await mf.ready).origin, expectedSha });
  console.log("Staged Launchpad", expectedSha, report.summary);
  assert.equal(report.summary.ok, true);
} finally {
  await mf.dispose();
}
