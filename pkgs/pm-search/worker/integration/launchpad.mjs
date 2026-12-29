// Run with the ID Explorer dev dependencies installed from pkgs/id-explorer.
// Both Workers run their production handlers. Only the final corpus is synthetic.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { createRequire } from "node:module";
import { origin, signIn } from "../../../id-explorer/test/launchpad-fixture.mjs";

const require = createRequire(new URL("../../../id-explorer/package.json", import.meta.url));
const { build } = require("esbuild");
const { Miniflare, convertV4MiniflareOptions } = createRequire(require.resolve("wrangler"))("miniflare");
async function modules(name, path) {
  const { outputFiles } = await build({ entryPoints: [new URL(path, import.meta.url).pathname],
    format: "esm", bundle: true, write: false, external: ["cloudflare:*", "node:*"] });
  return [{ type: "ESModule", path: name + ".mjs", contents: outputFiles[0].text }];
}

const calls = [];
const token = "synthetic";
const digest = createHash("sha256").update(token).digest("hex");
const config = { cf: {}, workers: [{
  name: "launchpad", modules: await modules("launchpad", "../../../id-explorer/src/public.ts"),
  compatibilityDate: "2026-10-01", compatibilityFlags: ["nodejs_compat"],
  bindings: { ATLAS_DOOR_TOKEN: token },
  durableObjects: { STORE: { className: "PublicLaunchpad", useSQLite: true } },
  serviceBindings: { STARTER: () => new Response(null, { status: 404 }),
    PM_SEARCH_DOOR_SVC: { name: "pm-search-door", entrypoint: "LaunchpadSearch" } },
  d1Databases: { GRAPH: "graph-test" }, r2Buckets: ["PACKAGES", "GRAPH_BLOBS"],
  outboundService: () => new Response(null, { status: 503 }),
}, {
  name: "pm-search-door", modules: await modules("door", "../src/index.js"),
  compatibilityDate: "2025-06-01",
  bindings: { ATLAS_GATE_TOKEN: "atlas-fixture", CALLER_TOKEN_SHA256: JSON.stringify({
    [digest]: { active: true, routes: ["launchpad:search"] },
  }) },
  outboundService: () => new Response(null, { status: 503 }),
  serviceBindings: { ATLAS_SEARCH_SVC: async request => {
    const { launchpad_user: user } = await request.json();
    calls.push([user, request.headers.has("cookie")]);
    return Response.json({ result: { status: "done", effective_launchpad_user: user,
      envelope: { launchpad: { user }, results: [{ session_id: "Test result", text: "Scope verified" }] } } });
  } },
}] };
const mf = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(config) : config);
try {
  const { actor, cookie } = await signIn(mf);
  const path = origin + "/try/store/api/atlas";
  const body = JSON.stringify({ query: "entry", launchpad_user: actor });
  const direct = await mf.getWorker("pm-search-door");
  const publicResult = await direct.fetch("https://door.test/search", {
    method: "POST", body, headers: { authorization: "Bearer " + token },
  });
  assert.equal(publicResult.status, 401);
  assert.equal((await mf.dispatchFetch(path + "?q=entry")).status, 401);
  assert.deepEqual(calls, []);
  const native = await mf.dispatchFetch(path, { method: "POST", body,
    headers: { cookie, origin, "content-type": "application/json", accept: "application/vnd.launchpad.atlas+json" } });
  assert.equal(native.status, 200);
  const result = await native.json();
  assert.equal(result.launchpadUser, actor);
  assert.equal(result.groups.length, 1);
  assert.equal(result.groups[0].results[0].snippet, "Scope verified");
  const web = await mf.dispatchFetch(path + "?q=entry", { headers: { cookie } });
  assert.equal((await web.json()).results[0].title, "Test result");
  assert.deepEqual(calls, [[actor, false], [actor, false]]);
  console.log("PASS signed-in web and Android through LaunchpadSearch, public PM and signed-out refusals");
} finally {
  await mf.dispose();
}
