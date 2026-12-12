// Exercise the public Worker, its real account session and isolated D1/R2.
// No production bindings, network clients or test-only authentication routes.
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import test from "node:test";
import { build } from "esbuild";

import { descriptor, digest, pack } from "../graph/pack.mjs";

const require = createRequire(import.meta.url);
const { Miniflare, convertV4MiniflareOptions } = createRequire(require.resolve("wrangler"))("miniflare");
const origin = "https://id.test";
const api = origin + "/try/graph/api";

async function worker(t) {
  const { outputFiles } = await build({
    entryPoints: ["src/public.ts"], format: "esm", bundle: true,
    write: false, external: ["cloudflare:*", "node:*"],
  });
  const options = {
    cf: {},
    workers: [{
      name: "launchpad",
      modules: [{ type: "ESModule", path: "public.mjs", contents: outputFiles[0].text }],
      compatibilityDate: "2026-10-01",
      compatibilityFlags: ["nodejs_compat"],
      durableObjects: { STORE: { className: "PublicLaunchpad", useSQLite: true } },
      d1Databases: { GRAPH: "graph-test" },
      r2Buckets: ["PACKAGES", "GRAPH_BLOBS"],
    }],
  };
  const mf = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
  t.after(() => mf.dispose());
  return mf;
}

async function ok(pending) {
  const response = await pending;
  if (!response.ok) assert.fail(response.status + " " + await response.text());
  return response;
}

async function signIn(mf) {
  const auth = command => ok(mf.dispatchFetch(origin + "/try/store/auth", {
    method: "POST", body: JSON.stringify(command), headers: { origin, "content-type": "application/json" },
  }));
  const { ticket, options } = await (await auth({ op: "key" })).json();
  const keys = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
  const id = Buffer.from(await crypto.subtle.exportKey("raw", keys.publicKey)).toString("hex");
  const signature = Buffer.from(await crypto.subtle.sign(
    "Ed25519", keys.privateKey, Buffer.from(options.challenge),
  )).toString("hex");
  const session = await auth({ op: "finish", ticket, response: { id, signature } });
  return { actor: "u-" + id, cookie: session.headers.get("set-cookie").split(";")[0] };
}

test("public graph in workerd preserves publisher, reply direction, pages and pack identity", async t => {
  const mf = await worker(t);
  const { actor, cookie } = await signIn(mf);
  const get = async (params, headers = {}) =>
    (await ok(mf.dispatchFetch(api + "?" + new URLSearchParams(params), { headers }))).json();
  const post = (message, headers = {}) => mf.dispatchFetch(api, {
    method: "POST", body: JSON.stringify(message),
    headers: { origin, cookie, "content-type": "application/json", ...headers },
  });
  const publish = async message => (await ok(post(message))).json();
  const message = { room: "chat", text: "Hello 🌿", nonce: crypto.randomUUID() };

  // Oracle: only the signed-in account at the correct origin can publish.
  const guest = await post(message, { cookie: "", "x-explorer-curator": actor });
  assert.ok([401, 403].includes(guest.status));
  assert.equal((await post(message, { origin: "https://other.test" })).status, 403);
  assert.deepEqual((await get({ room: "chat" })).items, []);
  const parent = await publish(message);
  assert.equal((await publish(message)).id, parent.id);
  const text = "long reply 🌿 ".repeat(400);
  const reply = await publish({ room: "chat", text, replyTo: parent.id, nonce: crypto.randomUUID() });

  // Oracle: replay is invisible, and authenticated and anonymous readers
  // see the same two messages with one stable descending cursor.
  const first = await get({ room: "chat", limit: 1 }, { cookie });
  assert.equal(first.viewer, actor);
  assert.equal(first.items.length, 1);
  const [latest] = first.items;
  assert.equal(latest.id, reply.id);
  assert.equal(latest.replyTo, parent.id);
  assert.equal(latest.text, undefined);
  assert.equal(first.next, latest.seq);
  const second = await get({ room: "chat", limit: 1, before: first.next });
  assert.equal(second.viewer, null);
  assert.equal(second.next, null);
  assert.deepEqual(second.items.map(item => item.id), [parent.id]);
  assert.equal(second.items[0].text, message.text);
  assert.equal(second.items[0].actor, actor);
  assert.deepEqual((await get({ room: "forum" })).items, []);

  // Oracle: canonical descriptor, bytes and both indexes agree.
  const stored = await get({ id: reply.id });
  assert.equal(descriptor(stored.object), reply.id);
  const bytes = await ok(mf.dispatchFetch(api + "?blob=" + encodeURIComponent(reply.id)));
  assert.equal(await bytes.text(), text);
  assert.equal(stored.object.hash, digest(new TextEncoder().encode(text)));
  const incoming = await get({ node: parent.id, direction: "in" });
  const outgoing = await get({ node: reply.id, direction: "out" });
  assert.equal(incoming.items.length, 1);
  assert.deepEqual(outgoing.items.map(item => item.id), [incoming.items[0].id]);
  const edge = incoming.items[0];
  assert.equal(descriptor(edge.object), edge.id);
  assert.deepEqual([edge.object.from, edge.object.relation, edge.object.to], [reply.id, "reply", parent.id]);
  assert.deepEqual((await get({ node: parent.id, direction: "out" })).items, []);

  // Oracle: metadata and full packs share one ID. A corrupt transfer
  // cannot hydrate references. The successful retry round-trips byte for byte.
  const payload = Uint8Array.from({ length: 8193 }, (_, i) => i % 256);
  const file = { kind: "file", format: "bytes", hash: digest(payload), size: payload.length,
    label: "sample", sources: [] };
  const state = {
    objects: new Map([[descriptor(file), file]]),
    blobs: new Map([[file.hash, payload]]),
  };
  const refs = pack(state), full = pack(state, true);
  const upload = body => mf.dispatchFetch(api + "?room=connections", {
    method: "POST", body, headers: { origin, cookie, "content-type": "application/octet-stream" },
  });
  const packId = digest(refs);
  const download = mode => mf.dispatchFetch(api + "?" + new URLSearchParams({ pack: packId, full: mode }));
  const read = async mode => new Uint8Array(await (await ok(download(mode))).arrayBuffer());
  assert.equal((await (await ok(upload(refs))).json()).id, packId);
  assert.deepEqual(await read(0), refs);
  const damaged = full.slice();
  damaged[damaged.length - 1] ^= 1;
  const rejected = await upload(damaged);
  assert.ok(rejected.status >= 400 && rejected.status < 500);
  assert.equal((await download(1)).ok, false);
  assert.equal((await (await ok(upload(full))).json()).id, packId);
  assert.deepEqual(await read(1), full);
  assert.deepEqual(await read(0), refs);
});
