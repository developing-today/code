// Two independent local Worker instances and two profiles. All writes
// use the receiving instance's normal authenticated graph API. Downloads
// cross the loopback HTTPS listener and confer no execution privilege.
import assert from "node:assert/strict";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { request } from "playwright-core";
import { launchLocal } from "../scripts/local-launchpad.mjs";
import { descriptor, digest } from "../graph/pack.mjs";
import { publishPack, loadPack } from "../graph/remote.mjs";
import { verifyPrimaryClaim } from "../src/namespace-registry.mjs";
import { signIn, ok } from "./launchpad-fixture.mjs";

const dir = await mkdtemp(join(tmpdir(), "local-peers-"));
const keys = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
const binary = new Uint8Array(await readFile("built/try/player/apps/bricks-web.wasm"));
const file = { kind: "file", label: "Bricks", format: "bytes", size: binary.length,
  hash: digest(binary), sources: [] };
const target = descriptor(file);
const pack = { objects: new Map([[target, file]]), blobs: new Map([[file.hash, binary]]) };
async function peer(id) {
  const { runtime, origin } = await launchLocal({ state: join(dir, String(id)), port: 18970 + id });
  const endpoint = origin + "/try/graph/api";
  const { cookie, actor } = await signIn(runtime, keys, origin);
  const other = await signIn(runtime, undefined, origin);
  const name = actor + "/apps/bricks";
  const client = await request.newContext({ ignoreHTTPSErrors: true });
  const get = async path => {
    assert.ok(path.startsWith("/try/graph/api?"));
    const res = await client.get(origin + path, { maxRedirects: 0, timeout: 4000 });
    return new Response(await res.body(), { status: res.status(), headers: res.headers() });
  };
  const post = (path, options) => runtime.dispatchFetch(origin + path, {
    method: "POST", headers: { ...options.headers, origin, cookie }, body: options.body,
  });
  function bind(who) {
    return runtime.dispatchFetch(endpoint + "?names=1", {
      method: "POST", headers: { "content-type": "application/json", origin, cookie: who },
      body: JSON.stringify({ name, target, version: "1.0" }),
    });
  }
  return {
    get, name, origin,
    publish: state => publishPack(state, true, post),
    async authorize() {
      assert.equal((await bind(other.cookie)).status, 403);
      const bound = await (await ok(bind(cookie))).json();
      const db = await runtime.getD1Database("GRAPH");
      const principal = await db.prepare("SELECT home FROM graph_namespaces WHERE owner=?").bind(actor).first();
      const claim = await (await ok(get("/try/graph/api?blob=" + bound.claimId))).json();
      assert.ok(await verifyPrimaryClaim(claim, principal.home));
      assert.equal(claim.event.actor, actor);
      return bound.namespaceId;
    },
    async target() {
      const result = await ok(get("/try/graph/api?" + new URLSearchParams({ name, version: "1.0" })));
      return (await result.json()).target;
    },
    async close() { await client.dispose(); await runtime.dispose(); },
  };
}

let a, b;
try {
  a = await peer(1);
  b = await peer(2);
  assert.equal(a.name, b.name);
  const root = await a.publish(pack);
  const homeA = await a.authorize();
  assert.equal(await a.target(), target);
  const missing = "/try/graph/api?blob=" + encodeURIComponent(target);
  assert.equal((await b.get(missing)).status, 404);
  const incoming = await loadPack(root, true, a.get);
  assert.deepEqual(incoming.blobs.get(file.hash), binary);
  await assert.rejects(loadPack(root, true, async path => {
    const damaged = new Uint8Array(await (await a.get(path)).arrayBuffer());
    damaged[damaged.length - 1] ^= 1;
    return new Response(damaged);
  }));
  assert.equal((await b.get(missing)).status, 404);
  assert.equal(await b.publish(incoming), root);
  // The local administrator cannot infer authority from identical bytes.
  // The owner authenticates again at the second home.
  const homeB = await b.authorize();
  assert.notEqual(homeA, homeB);
  await a.close();
  a = null;
  assert.equal(await b.target(), target);
  assert.deepEqual((await loadPack(root, true, b.get)).blobs.get(file.hash), binary);
  assert.equal((await b.get("/try/graph/api?blob=" + digest(new Uint8Array([90])))).status, 404);
  a = await peer(1);
  assert.equal(await a.target(), target);
  assert.deepEqual((await loadPack(root, true, a.get)).blobs.get(file.hash), binary);
  console.log("PASS independent homes, transfer, verified bytes after peer exit and rejoin", root, binary.length);
} finally {
  await Promise.all([a?.close(), b?.close()]);
  await rm(dir, { recursive: true, force: true });
}
