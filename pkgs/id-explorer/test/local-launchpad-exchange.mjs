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

import { replicaSender, replicaPackPath, replicaPackReader } from "../src/replica-sender.mjs";
import { replicaReceipts, receiptPath } from "../src/replica-receipts.mjs";
import { copyPublicFile } from "../src/public-replica.mjs";
import { observationStore, observeGraphFile, reviewObservations } from "../src/graph-provenance.mjs";

const mode = process.env.ID_EXCHANGE_REPLAY;
assert.ok(mode === undefined || mode === "local" || mode === "cloudflare", "Invalid ID_EXCHANGE_REPLAY");
const app = mode ? "reversi" : "bricks";
const keys = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
const binary = new Uint8Array(await readFile("built/try/player/apps/" + app + "-web.wasm"));
const file = { kind: "file", label: mode ? "Reversi" : "Bricks", format: "bytes", size: binary.length,
  hash: digest(binary), sources: [] };
const target = descriptor(file);
const pack = { objects: new Map([[target, file]]), blobs: new Map([[file.hash, binary]]) };
// Ephemeral private channel for this pair of local test instances only.
let receive, serve;
const channel = crypto.randomUUID();
async function peer(id) {
  const { runtime, origin } = await launchLocal({
    servePack: id === 1 ? request => serve(request) : undefined,
    receipts: id === 1 ? request => receive(request) : undefined, state: join(dir, String(id)), port: 18970 + id });
  const endpoint = origin + "/try/graph/api";
  const { cookie, actor } = await signIn(runtime, keys, origin);
  const other = await signIn(runtime, undefined, origin);
  const name = actor + "/apps/" + app;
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
    async privatePost(req, authenticated = true) {
      assert.ok([origin + receiptPath, origin + replicaPackPath].includes(req.url));
      const reply = await client.post(req.url, { data: await req.text(), maxRedirects: 0, timeout: 4000,
        headers: { "content-type": "application/json", ...(authenticated && { "x-test-channel": channel }) } });
      return new Response(await reply.body(), { status: reply.status(), headers: reply.headers() });
    },
    get, post, name, origin, bucket: await runtime.getR2Bucket("GRAPH_BLOBS"),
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

const replay = mode ? await (await import("./adapter-replay.mjs")).adapterReplay(binary, mode) : null;
const dir = await mkdtemp(join(tmpdir(), "local-peers-"));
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
  await replay?.verify("peer", incoming.blobs.get(file.hash));
  await assert.rejects(loadPack(root, true, async path => {
    const damaged = new Uint8Array(await (await a.get(path)).arrayBuffer());
    damaged[damaged.length - 1] ^= 1;
    return new Response(damaged);
  }));
  assert.equal((await b.get(missing)).status, 404);
  const scope = digest(new TextEncoder().encode("private proof"));
  const subject = { scope, object: target, hash: file.hash };
  const item = { id: target, file, bytes: binary };
  let visible = true, writable = true;
  const people = new Map();
  async function signer(actor, operations) {
    const key = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
    const grant = digest(new TextEncoder().encode(actor + ":local-selection"));
    people.set(actor, { grant, operations, pub: key.publicKey });
    return { actor, grant, scope, key: key.privateKey };
  }
  const owner = await signer("uploader", ["upload"]);
  const sender = await signer("source", ["serve"]);
  const receiver = await signer("destination", ["pull", "hold"]);
  const policy = {
    maxBytes: 8 << 20,
    trust(row) {
      const user = people.get(row.actor);
      return user && row.scope === scope && row.object === target && row.hash === file.hash &&
        row.grant === user.grant && user.operations.includes(row.operation) ? user.pub : null;
    },
    retain: () => true, visible: () => visible,
  };
  const left = observationStore(a.bucket, scope);
  const right = observationStore(b.bucket, scope);
  const upload = await observeGraphFile(item, "upload", [], owner, policy);
  await left.retain(upload, subject, policy);
  let writes = 0, allowed = true, delivered = 0;
  const reader = { current: () => allowed };
  ({ receipts: receive, serve } = replicaSender({ store: left, policy, signer: sender, read: a.get,
    select: (who, selected) => who === reader && selected === root && { ...subject, previous: [upload.id] },
    permit: (who, pick) => who === reader && pick.object === target && visible,
    session: request => request.headers.get("x-test-channel") === channel ? reader : null,
    allow: (who, pick) => who === reader && pick.scope === scope && pick.object === target && pick.hash === file.hash,
  }));
  const getTrail = (peer, authenticated = true) => replicaReceipts({ origin: peer.origin, actor: sender.actor,
    policy, current: () => visible, dispatch: request => peer.privatePost(request, authenticated) });
  await assert.rejects(getTrail(a)(subject), /replica-receipts-unavailable/);
  await assert.rejects(getTrail(b)(subject), /replica-receipts-unavailable/);
  for (const [peer, authenticated] of [[a, false], [b, true]]) {
    const read = replicaPackReader({ origin: peer.origin, dispatch: req => peer.privatePost(req, authenticated) });
    await assert.rejects(loadPack(root, true, read), /replica-pack-unavailable/);
  }
  const source = {
    actor: sender.actor,
    read: replicaPackReader({ origin: a.origin, dispatch: request => a.privatePost(request) }),
    async receipts(pick) {
      const trail = await getTrail(a)(pick);
      delivered++;
      return trail;
    },
  };
  const destination = {
    read: b.get,
    write(path, options) { writes++; return b.post(path, options); },
  };
  const selection = { root, object: target, hash: file.hash };
  const host = { scope, policy, signer: receiver, store: right, source, destination,
    authorize: (_, action) => visible && (action !== "publish" || writable) };
  // Possession of the bytes and a valid chain cannot override a local
  // refusal. A mismatched server must not be credited with delivery.
  writable = false;
  await assert.rejects(copyPublicFile(selection, host), /public-replica-refused/);
  assert.equal(delivered, 1);
  await assert.rejects(getTrail(a, false)(subject), /replica-receipts-unavailable/);
  allowed = false;
  await assert.rejects(copyPublicFile(selection, host), /replica-pack-unavailable/);
  await assert.rejects(getTrail(a)(subject), /replica-receipts-unavailable/);
  allowed = true;
  writable = true;
  await assert.rejects(copyPublicFile(selection, { ...host, source: { ...source, actor: "other" } }),
    /public-replica-refused/);
  assert.equal(writes, 0);
  assert.equal((await b.get(missing)).status, 404);
  const retained = await copyPublicFile(selection, host);
  assert.equal(retained.upstream, "verified");
  assert.equal(delivered, 3);
  assert.equal(retained.root, root);
  assert.equal(writes, 1);
  // Unsigned peers and partial histories stay usable for explicitly
  // authorized transfers. Neither one can assert a complete upstream.
  const silent = await copyPublicFile(selection, { ...host, source: { read: source.read } });
  assert.equal(silent.upstream, "unsigned");
  const partial = await copyPublicFile(selection, { ...host, source: { ...source,
    async receipts() {
      const unknown = digest(new TextEncoder().encode("not held"));
      return [await observeGraphFile(item, "serve", [unknown], sender, policy)];
    },
  } });
  assert.equal(partial.upstream, "missing");
  const gap = await reviewObservations(subject, [partial.hold], right, policy);
  assert.equal(gap.status, "missing");
  const unlinked = await copyPublicFile(selection, { ...host, source: { ...source,
    async receipts() { return [await observeGraphFile(item, "serve", [], sender, policy)]; },
  } });
  assert.equal(unlinked.upstream, "incomplete");
  // Without an independent readback there must be no additional hold.
  let holds = 0;
  await assert.rejects(copyPublicFile(selection, { ...host,
    destination: { ...destination, read: async () => new Response(null, { status: 503 }) },
    policy: { ...policy, retain(row) { if (row.operation === "hold") holds++; return true; } },
  }));
  assert.equal(holds, 0);
  const audit = () => reviewObservations(subject, [retained.hold], observationStore(b.bucket, scope), policy);
  visible = false;
  assert.deepEqual(await audit(), { status: "withheld" });
  visible = true;
  // The local administrator cannot infer authority from identical bytes.
  // The owner authenticates again at the second home.
  const homeB = await b.authorize();
  assert.notEqual(homeA, homeB);
  await a.close();
  a = null;
  await b.close();
  b = await peer(2);
  const report = await audit();
  assert.equal(report.status, "verified");
  assert.deepEqual(report.observations.map(row => row.operation), ["hold", "pull", "serve", "upload"]);
  assert.deepEqual(report.observations.map(row => row.actor), ["destination", "destination", "source", "uploader"]);
  assert.doesNotMatch(JSON.stringify(report), /cookie|privateKey|Bricks|Reversi/);
  assert.equal(await b.target(), target);
  const restart = (await loadPack(root, true, b.get)).blobs.get(file.hash);
  assert.deepEqual(restart, binary);
  await replay?.verify("restart", restart);
  assert.equal((await b.get("/try/graph/api?blob=" + digest(new Uint8Array([90])))).status, 404);
  a = await peer(1);
  assert.equal(await a.target(), target);
  const rejoin = (await loadPack(root, true, a.get)).blobs.get(file.hash);
  assert.deepEqual(rejoin, binary);
  await replay?.verify("rejoin", rejoin);
  await replay?.finish();
  console.log("PASS independent homes, transfer, private HTTPS receipts, signed custody after receiver restart, verified bytes after peer exit and rejoin", root, binary.length);
} finally {
  await Promise.all([a?.close(), b?.close()]);
  await rm(dir, { recursive: true, force: true });
}
