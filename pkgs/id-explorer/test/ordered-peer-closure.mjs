// Fleet only. This uses a real catalog-pinned Checklist module. The
// namespace ledger and admission keys are independent test authorities.
// Only the sender starts with the graph bytes. Both R2 homes restart.
import assert from "node:assert/strict";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { build } from "esbuild";
import { loadBatch } from "../graph/batch.mjs";
import { orderedHttp, orderedReads } from "../graph/ordered-reads.mjs";
import { MAX_ANSWER } from "../player/graph-read.mjs";
import { checkedGraphFile, observationStore } from "../src/graph-provenance.mjs";
import { closureArchive, stageClosure, verifyClosure } from "../src/public-closure.mjs";
import { bootReader } from "../src/release-boot.mjs";
import { builtIn } from "./builtin-fixture.mjs";
import { file, owner, sha } from "./release-fixture.mjs";

const require = createRequire(import.meta.url);
const { Miniflare, convertV4MiniflareOptions } = createRequire(require.resolve("wrangler"))("miniflare");

async function checklist(t) {
  const directory = process.env.ID_OWNED_PLAYER;
  assert.ok(directory, "ID_OWNED_PLAYER must contain the approved Checklist build and catalog");
  const catalog = JSON.parse(await readFile(join(directory, "catalog.json"), "utf8"));
  const rows = catalog.filter(row => row.id === "checklist");
  assert.equal(rows.length, 1);
  const bytes = new Uint8Array(await readFile(join(directory, "apps/checklist-web.wasm")));
  assert.equal(sha(bytes), rows[0].wasmSha256, "verify the local build before signing or dispatching");
  const source = new Uint8Array(await readFile("../id/apps/checklist/web/main.roc"));
  return builtIn(t, { bytes, source, checklist: true, maxBytes: 2 << 20, actions: [
    { op: "input", participant: 1, text: "add sample" },
    { op: "touch", participant: 1, text: "check sample" },
  ] });
}

async function start(directory, name, contents, channel) {
  const storage = join(directory, name);
  const options = { cf: {}, resourcePersistencePath: storage, isolatedResourcePersistencePath: storage,
    r2Persist: join(storage, "buckets"), workers: [{ name, compatibilityDate: "2026-10-01",
      modules: [{ type: "ESModule", path: name + ".mjs", contents }],
      bindings: { CHANNEL: channel }, r2Buckets: { MEMBERS: name + "-members" },
      outboundService: () => new Response(null, { status: 503 }),
    }] };
  const runtime = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
  try { return { runtime, bucket: await runtime.getR2Bucket("MEMBERS") }; }
  catch (error) { await runtime.dispose(); throw error; }
}

function reader(dispatch, allowed) {
  const peer = path => orderedHttp({ id: "sender", endpoint: "https://sender.test/" + path, transport: dispatch });
  const authorize = row => allowed.has(row.args.ref);
  const scalar = orderedReads({ node: "receiver", scope: "selected", policy: "approved", cache: new Map(),
    current: () => true, authorize, authority: () => null, verify: () => false,
    upstreams: [peer("ordered")], canForward: (_, args) => allowed.has(args.ref), maxHops: 1 });
  return async (id, limit) => {
    const descriptor = allowed.get(id);
    assert.ok(descriptor && descriptor.size <= limit);
    let bytes;
    if (descriptor.size <= MAX_ANSWER) {
      const reply = await scalar({ ref: id });
      if (reply.status !== "ok") return { status: "unavailable" };
      const { data, encoding } = reply.value;
      bytes = new Uint8Array(Buffer.from(data, encoding));
    } else {
      const { items: [row] } = await loadBatch({ policy: "approved", store: new Map(), authorize,
        items: [{ id: "member", priority: "boot", args: { ref: id } }], signal: AbortSignal.timeout(5000),
        budget: { effects: 1, maxObjectBytes: 2 << 20, inFlightBytes: 2 << 20,
          bandwidthBytes: 3 << 20, outputBytes: 2 << 20 },
        send: (batch, signal) => peer("batch").send(batch, signal, { visited: ["receiver"], left: 0 }) });
      if (row.status !== "ok") return { status: "unavailable" };
      bytes = row.bytes;
    }
    return checkedGraphFile(id, { file: descriptor, bytes }, limit);
  };
}

// A fresh opening uses the retained boot plan and independently rechecked
// local members. There is no fallback to the publisher's Map or boot server.
async function reopen(f, archive, query) {
  const read = id => archive.read(id);
  const spec = await read(f.spec.id);
  const [tag, plan] = JSON.parse(new TextDecoder().decode(spec.bytes));
  assert.equal(tag, "id.boot/v1");
  const store = new Map();
  for (const row of plan.rows) store.set(row.file.hash, (await read(row.object)).bytes);
  const openBoot = bootReader(() => ({ plan, store, authorize: () => "public",
    request: () => assert.fail("offline boot attempted a download") }));
  return f.open(query, { read, openBoot });
}

test("two persistent workers verify, lose and repair a signed Checklist release", async t => {
  const root = await mkdtemp(join(tmpdir(), "ordered-closure-"));
  let sender, receiver;
  t.after(async () => {
    await Promise.all([sender?.runtime.dispose(), receiver?.runtime.dispose()]);
    await rm(root, { recursive: true, force: true });
  });
  const channel = crypto.randomUUID();
  const { outputFiles } = await build({ entryPoints: ["test/ordered-closure-peer.mjs"],
    bundle: true, format: "esm", platform: "browser", write: false });
  const startSender = () => start(root, "sender", outputFiles[0].text, channel);
  const startReceiver = () => start(root, "receiver",
    "export default {fetch() {return new Response(null, {status: 403})}}", channel);
  sender = await startSender();
  receiver = await startReceiver();
  const f = await checklist(t);
  const pin = { binding: f.first.binding, target: f.first.manifest };
  const query = { version: f.first.version, pin };
  const { scope } = f.host.store;
  const { policy } = f.host;
  const allowed = new Map(), uploads = new Map(), calls = [];
  const write = ({ id, file, bytes }) => sender.bucket.put(id, bytes,
    { customMetadata: { file: JSON.stringify(file) } });
  // The release authority supplies the inventory separately. Follow all
  // reviewed edges once, including a shared cyclic dependency. Never send
  // private keys, unrelated ledger objects or unrestricted store handles.
  const members = new Set([pin.target, f.first.artifact, ...f.first.demos]);
  for (const id of members) {
    const decision = f.rows.get(id);
    assert.equal(decision.uploader, owner);
    for (const dependency of decision.dependencies) members.add(dependency);
    const packet = file("upload", await f.host.store.load(decision.upload), "record");
    uploads.set(id, packet.id);
    allowed.set(packet.id, packet.file);
    allowed.set(id, decision.file);
    await write(packet);
    await write(f.graph.get(id));
  }
  assert.ok(members.has(f.shared.id) && members.has(f.child.id) && members.has(f.platform.id));
  assert.ok(!members.has(f.plan.ledger));
  const dispatch = async (url, init) => {
    const { batch: { items: [{ args: { ref } }] } } = JSON.parse(init.body);
    calls.push(ref);
    if (!sender) throw Error("peer offline");
    return sender.runtime.dispatchFetch(url, { method: init.method, body: init.body,
      headers: { ...init.headers, "x-test-channel": channel }, redirect: "manual" });
  };
  function reopenHost() {
    const archive = closureArchive(receiver.bucket, scope);
    return { ...f.host, archive, verifier: closureArchive(receiver.bucket, scope),
      store: observationStore(receiver.bucket, scope), obtain: reader(dispatch, allowed),
      permitBinding: b => b.actor === owner && b.owner === owner && b.binding === pin.binding && b.object === pin.target };
  }
  let host = reopenHost();
  assert.equal(await host.archive.read(pin.target), null);
  await assert.rejects(stageClosure(f.first, { ...host, permitBinding: b => b.owner === "other" }), /closure-binding/);
  assert.deepEqual(calls, []);
  for (const [id, packet] of uploads) {
    const { bytes } = await host.obtain(packet, 16384);
    assert.ok(bytes instanceof Uint8Array, "ordered HTTPS read of the signed upload failed");
    const decision = f.rows.get(id);
    await host.store.retain({ id: decision.upload, bytes },
      { object: id, scope, hash: decision.file.hash }, policy);
  }
  calls.length = 0;
  const initial = await stageClosure(f.first, host);
  assert.deepEqual([...calls].sort(), [...members].sort());
  assert.deepEqual(f.transfers, [], "the publisher's in-memory obtain must not run");
  const original = await f.first.checkDemo(f.demo.id);
  assert.equal(original.summary.buildSha256, sha(f.wasm.bytes));
  assert.equal(original.summary.demo, f.demo.id);
  f.first.disconnect();
  f.graph.clear();
  f.store.clear();
  await sender.runtime.dispose();
  sender = null;
  await receiver.runtime.dispose();
  receiver = await startReceiver();
  host = reopenHost();
  calls.length = 0;
  const release = await reopen(f, host.archive, query);
  const replay = async proof => {
    assert.equal(proof.current(), true);
    assert.equal(release.binding, pin.binding);
    assert.equal(release.manifest, pin.target);
    assert.equal(sha((await proof.read(release.artifact)).bytes), release.buildSha256);
    const starts = f.status.workers;
    const demo = await release.checkDemo(f.demo.id);
    assert.deepEqual(demo.summary, original.summary);
    assert.ok(demo.summary.restored && demo.summary.replayed);
    assert.equal(f.status.workers - starts, 3, "run, restore and replay require fresh workers");
  };
  await replay(await verifyClosure(release, initial.id, host));
  assert.deepEqual(calls, [], "retained closure needs no peer");

  // Remove only the platform body, keeping the signed historical hold.
  const missing = f.platform.id;
  const key = "id-private/closure/v1/" + scope.slice(-64) + "/" + missing.slice(-64);
  await receiver.bucket.delete(key);
  assert.equal(await host.archive.read(missing), null);
  await assert.rejects(verifyClosure(release, initial.id, host), /closure-missing/);
  assert.deepEqual(calls, [], "verification must never repair silently");
  await assert.rejects(stageClosure(release, host), /closure-unavailable/);
  assert.deepEqual(calls.splice(0), [missing]);
  sender = await startSender();
  const retained = new Uint8Array(await (await sender.bucket.get(missing)).arrayBuffer());
  assert.deepEqual(retained, f.platform.bytes);
  const altered = retained.slice();
  altered[0] ^= 1;
  await write({ ...f.platform, bytes: altered });
  await assert.rejects(stageClosure(release, host), /closure-unavailable/);
  assert.deepEqual(calls.splice(0), [missing]);
  assert.equal(await host.archive.read(missing), null);
  await write({ ...f.platform, bytes: retained });
  const repaired = await stageClosure(release, host);
  assert.deepEqual(calls.splice(0), [missing]);
  assert.deepEqual((await repaired.read(missing)).bytes, f.platform.bytes);
  await replay(await verifyClosure(release, initial.id, host));
  f.hide();
  assert.equal(repaired.current(), false);
  await assert.rejects(repaired.read(release.artifact), /closure-stale/);
  await assert.rejects(verifyClosure(release, repaired.id, host), /closure-release/);
  assert.deepEqual(calls, []);
  t.diagnostic(JSON.stringify({ build: release.buildSha256, demo: f.demo.id,
    members: members.size, verifiedUploads: uploads.size, offlineRequests: 0, repairedMembers: 1 }));
});
