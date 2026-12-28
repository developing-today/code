import assert from "node:assert/strict";
import test from "node:test";
import { digest } from "../graph/pack.mjs";
import { observationStore, observeGraphFile } from "../src/graph-provenance.mjs";
import { closureArchive, stageClosure, verifyClosure } from "../src/public-closure.mjs";
import { encode, file, key, setup, owner, sha } from "./release-fixture.mjs";
import { prepareBootRelease } from "../src/release-boot.mjs";
import { CDC, storeChunkedObject } from "../graph/chunks.mjs";
import { publishedAppSearch } from "../src/release-search.mjs";
import { NamespaceAuthority } from "../src/namespace-registry.mjs";
import { NamespaceSignals } from "../src/namespace-signals.mjs";
import { RANK_SIGNALS } from "../src/namespace-ranking.mjs";
import { worker } from "./launchpad-fixture.mjs";

const hash = name => digest(encode(name));
const blob = name => file(name, encode(name));
function memory() {
  const data = new Map();
  return {
    get(k) {
      const bytes = data.get(k);
      return bytes && { size: bytes.length, arrayBuffer: () => bytes.slice().buffer } || null;
    },
    put(k, bytes, options) {
      assert.equal(options.onlyIf.etagDoesNotMatch, "*");
      if (!data.has(k)) data.set(k, bytes.slice());
    },
    data,
  };
}

async function scenario(t, bucket = memory()) {
  const f = await setup(t, "reviewed", true);
  const release = await f.open();
  const scope = hash("scope"), version = hash("policy");
  const store = observationStore(bucket, scope);
  const archive = closureArchive(bucket, scope);
  const verifier = closureArchive(bucket, scope);
  const uploader = await key(), server = await key();
  const signer = { actor: "archiver", grant: hash("retain"), scope, key: server.privateKey };
  const author = { actor: owner, grant: hash("author"), scope, key: uploader.privateKey };
  const policy = {
    maxBytes: 1 << 20, visible: () => true, retain: () => true,
    trust(record) {
      if (record.scope !== scope) return null;
      if (record.actor === owner && record.operation === "upload" && record.grant === author.grant)
        return uploader.publicKey;
      if (record.actor === signer.actor && record.operation === "hold" && record.grant === signer.grant)
        return server.publicKey;
    },
  };
  const verifierFile = blob("validator"), ledger = blob("ledger"), effect = blob("effect");
  const child = blob("child"), shared = blob("shared");
  const rows = new Map();
  async function add(item, roles, deps = []) {
    f.graph.set(item.id, item);
    const note = await observeGraphFile(item, "upload", [], author, policy);
    await store.retain(note, { scope, object: item.id, hash: item.file.hash }, policy);
    rows.set(item.id, { roles, dependencies: deps.map(x => x.id), upload: note.id, grant: author.grant,
      uploader: author.actor, visibility: "public", state: "active", transfer: true, retain: true });
  }
  await add(f.manifest, ["manifest"]);
  await add(f.wasm, ["build"], [shared]);
  await add(f.demo, ["demo"]);
  await add(verifierFile, ["validator"]);
  await add(ledger, ["ledger"]);
  await add(effect, ["effect"], [child]);
  await add(child, ["dependency"], [shared]);
  await add(shared, ["dependency"], [child]);
  const plan = { policy: version, purpose: "rank", validator: verifierFile.id,
    validatorSha256: sha(verifierFile.bytes), ledger: ledger.id, effects: [effect.id] };
  const transfers = [];
  let active = true;
  const host = {
    archive, store, verifier, policy, signer, plan: () => plan,
    current: versionId => active && versionId === version,
    names: { ...f.host, auditAllowed: () => true },
    permitBinding: binding => binding.actor === owner,
    describe: id => rows.get(id),
    obtain(id) { transfers.push(id); return f.graph.get(id); },
  };
  return { ...f, namesHost: f.host, host, release, plan, transfers, rows, add, shared, child, effect, verifierFile, bucket,
    stop() { active = false; }, stage: () => stageClosure(release, host) };
}

test("R2 retains a cyclic ranked closure, survives loss of the peer and excludes source", async t => {
  const mf = await worker(t);
  const f = await scenario(t, await mf.getR2Bucket("GRAPH_BLOBS"));
  const out = await f.stage();
  assert.equal(out.purpose, "rank");
  assert.equal(out.current(), true);
  assert.equal(f.transfers.length, 8);
  assert.equal(new Set(f.transfers).size, 8);
  assert.equal(await f.host.verifier.read(f.source.id), null);
  const record = await f.host.verifier.read(out.id);
  const doc = JSON.parse(new TextDecoder().decode(record.bytes));
  assert.equal(doc.objects.length, 8);
  assert.equal(doc.binding, f.pin.binding);
  assert.equal(doc.objects.find(x => x.roles.includes("validator")).sha256, f.plan.validatorSha256);
  f.host.obtain = () => assert.fail("original source unavailable");
  f.host.verifier = closureArchive(await mf.getR2Bucket("GRAPH_BLOBS"), f.host.store.scope);
  const restored = await verifyClosure(f.release, out.id, f.host);
  assert.deepEqual((await restored.read(f.shared.id)).bytes, f.shared.bytes);
  await assert.rejects(restored.read(f.source.id), /closure-denied/);
  f.stop();
  assert.equal(restored.current(), false);
  await assert.rejects(restored.read(f.wasm.id), /closure-stale/);
});

test("unknown, private, withdrawn or unauthorized transitive dependencies stop before any transfer", async t => {
  const f = await scenario(t);
  const row = f.rows.get(f.shared.id);
  f.rows.delete(f.shared.id);
  await assert.rejects(f.stage(), /closure-unknown/);
  for (const [decision, reason] of [
    [{ visibility: "group" }, "denied"], [{ state: "retracted" }, "retracted"],
    [{ roles: ["demo"] }, "denied"], [{ retain: false }, "denied"],
    [{ dependencies: [f.shared.id, f.shared.id] }, "edges"],
  ]) {
    f.rows.set(f.shared.id, { ...row, ...decision });
    await assert.rejects(f.stage(), new RegExp("closure-" + reason));
  }
  f.rows.set(f.shared.id, row);
  f.host.permitBinding = () => false;
  await assert.rejects(f.stage(), /closure-binding/);
  assert.deepEqual(f.transfers, []);
});

test("verified identity, disclosure, upload signature and current availability are independent gates", async t => {
  const f = await scenario(t);
  const row = f.rows.get(f.manifest.id);
  row.transfer = false;
  await assert.rejects(f.stage(), /closure-transfer-denied/);
  row.transfer = true;
  row.uploader = "peer";
  await assert.rejects(f.stage(), /closure-upload/);
  row.uploader = owner;
  f.host.obtain = () => null;
  await assert.rejects(f.stage(), /closure-missing/);
  f.host.obtain = () => ({ status: "denied" });
  await assert.rejects(f.stage(), /closure-denied/);
  f.host.obtain = () => f.demo;
  await assert.rejects(f.stage(), /invalid-graph-evidence/);
  f.host.obtain = id => f.graph.get(id);
  f.host.verifier = { ...f.host.verifier, read: () => null };
  await assert.rejects(f.stage(), /closure-unavailable/);
});

test("historical hold cannot replace deleted data, fresh consent or an exact validator", async t => {
  const f = await scenario(t);
  const receipt = await f.stage();
  f.transfers.length = 0;
  const check = () => verifyClosure(f.release, receipt.id, f.host);
  const expected = f.plan.validatorSha256;
  f.plan.validatorSha256 = "a".repeat(64);
  await assert.rejects(check(), /closure-validator/);
  f.plan.validatorSha256 = expected;
  f.rows.get(f.shared.id).state = "retracted";
  await assert.rejects(check(), /closure-retracted/);
  f.rows.get(f.shared.id).state = "active";
  const k = [...f.bucket.data.keys()].find(key => key.endsWith(f.shared.id.slice(-64)));
  assert.ok(f.bucket.data.delete(k));
  await assert.rejects(check(), /closure-missing/);
  assert.deepEqual(f.transfers, []);
});

test("publication evidence carries no score claim. Cross-purpose and forged releases fail", async t => {
  const f = await scenario(t);
  f.plan.purpose = "publish";
  const receipt = await f.stage();
  assert.equal(receipt.purpose, "publish");
  assert.equal(f.transfers.includes(f.verifierFile.id), false);
  f.plan.purpose = "rank";
  await assert.rejects(verifyClosure(f.release, receipt.id, f.host), /closure-purpose/);
  await assert.rejects(stageClosure({ ...f.release }, f.host), /closure-release/);
  f.plan.purpose = "publish";
  f.host.current = () => false;
  await assert.rejects(f.stage(), /closure-stale/);
});

test("revocation during a peer fetch prevents the corresponding write", async t => {
  const f = await scenario(t);
  f.host.obtain = id => { f.stop(); return f.graph.get(id); };
  await assert.rejects(f.stage(), /closure-stale/);
  assert.equal(await f.host.archive.read(f.manifest.id), null);
});

test("the pinned boot plan, exact wire bytes and all members survive a verified publication", async t => {
  const f = await scenario(t);
  const pair = await key();
  const prepared = await prepareBootRelease({
    ...f.payload, host: f.namesHost, release: { ...f.status.packet, bytes: f.wasm.bytes },
    signer: { role: "publisher", actor: "release", issued: Date.now(), key: pair.privateKey },
    authorize: () => "public", resolve: id => f.graph.get(id)?.file,
    read: hash => [...f.graph.values()].find(x => x.file.hash === hash)?.bytes,
  });
  const { manifest, bundle, plan } = prepared;
  const wire = file("bundle", bundle.bytes);
  const spec = file("boot", encode(JSON.stringify(["id.boot/v1", plan])), "record");
  assert.equal(spec.file.hash, prepared.id);
  assert.equal(wire.file.hash, plan.hash);
  await f.publish(manifest);
  await f.add(manifest, ["manifest"], [spec]);
  await f.add(spec, ["dependency"], [wire, f.wasm, f.demo]);
  await f.add(wire, ["dependency"]);
  f.rows.get(f.wasm.id).roles.push("dependency");
  f.rows.get(f.demo.id).roles.push("dependency");
  f.rows.get(manifest.id).bootObject = spec.id;
  f.rows.get(spec.id).bundle = wire.id;
  f.plan.purpose = "publish";
  const release = await f.open();
  const evidence = await stageClosure(release, f.host);
  assert.deepEqual((await evidence.read(wire.id)).bytes, bundle.bytes);
  assert.equal(await f.host.verifier.read(f.source.id), null);
  f.rows.get(spec.id).dependencies = [wire.id, f.wasm.id];
  await assert.rejects(verifyClosure(release, evidence.id, f.host), /closure-boot/);
});

async function publicationIndex(t, prepare) {
  const f = await scenario(t);
  if (prepare) await prepare(f);
  f.plan.purpose = "publish";
  const { id } = await f.stage();
  const authority = new NamespaceAuthority(f.db);
  const { namespace, name } = f.query;
  const scope = { current: true, online: true };
  const trust = {
    index: () => [{ namespace, path: name, binding: f.pin.binding }],
    policy: () => hash("ranking"),
    weights: () => ({ version: hash("v1"), values: Object.fromEntries(RANK_SIGNALS.map(k => [k, 1])) }),
    exists: target => f.graph.has(target), ceiling: () => "public",
    normalize: raw => ({ raw, normalized: raw, skeleton: raw }),
    eligible: ns => ns === namespace,
    social: () => { scope.onScore?.(); return {}; },
    evidence: () => assert.fail("executable lookup may not fall back"),
  };
  trust.signals = new NamespaceSignals(authority, trust);
  const search = publishedAppSearch(authority, trust, () => scope.online && {
    release: f.release, host: f.host, id, permitted: (base, actor) => scope.current && actor === owner &&
      base.policy === hash("ranking") && base.binding === f.pin.binding,
  });
  const resolve = (actor = owner, query = {}, options) => search.resolve({ name, kind: "app", ...query }, actor, options);
  return { ...f, scope, resolve };
}

test("typed search ranks a verified executable without exposing the scoped receipts", async t => {
  const f = await publicationIndex(t);
  f.host.obtain = () => assert.fail("unavailable peer");
  const answer = await f.resolve();
  assert.equal(answer.winner.target, f.manifest.id);
  assert.equal(answer.winner.binding, f.pin.binding);
  assert.equal(JSON.stringify(answer).includes(f.rows.get(f.wasm.id).upload), false);
  assert.equal((await f.resolve(owner, { namespace: f.query.namespace }, { pin: f.pin })).winner.target, f.manifest.id);
  assert.equal((await f.resolve(owner, { kind: "text" })).winner, null);
  assert.equal((await f.resolve("u-" + "a".repeat(64))).winner, null);
  f.scope.online = false;
  assert.equal((await f.resolve()).winner, null);
});

test("retraction and access changes invalidate app ranking, including while social signals are scored", async t => {
  const f = await publicationIndex(t);
  f.rows.get(f.shared.id).state = "retracted";
  await assert.rejects(f.resolve(), /closure-retracted/);
  f.rows.get(f.shared.id).state = "active";
  f.scope.onScore = () => { f.scope.current = false; };
  await assert.rejects(f.resolve(), { code: "stale" });
  assert.equal((await f.resolve()).winner, null);
});

async function streamDependency(f, size) {
  const data = new Map();
  const chunks = {
    putNode(id, file, bytes) { data.set(id, bytes.slice()); },
    putChunk(id, bytes) { data.set(id, bytes.slice()); },
    getNode: id => data.get(id), getChunk: id => data.get(id),
  };
  function* input() {
    const page = new Uint8Array(64 << 10).fill(31);
    for (let at = 0; at < size; at += page.length) yield page.subarray(0, Math.min(size - at, page.length));
  }
  const { id, file } = await storeChunkedObject(input(), chunks, { maxBytes: size });
  f.host.policy.maxBytes = Math.max(size, f.host.policy.maxBytes);
  f.host.policy.observe = (object, operation) => object === id && operation === "upload";
  await f.add({ id, file, chunks }, ["dependency"]);
  f.rows.get(f.shared.id).dependencies.push(id);
  return { id, data };
}

test("a dependency above the pack limit survives peer loss with bounded reads and verified search", async t => {
  const size = (16 << 20) + 199;
  let tree;
  const f = await publicationIndex(t, async ctx => { tree = await streamDependency(ctx, size); });
  tree.data.clear();
  f.host.obtain = () => assert.fail("peer offline");
  assert.equal((await f.resolve()).winner.target, f.manifest.id);
  const root = [...f.bucket.data.keys()].find(k => k.endsWith(tree.id.slice(-64)));
  assert.ok(f.bucket.data.get(root).length < 1024);
  const bodies = [...f.bucket.data.keys()].filter(k => k.includes("/body/"));
  assert.ok(bodies.length > 0 && bodies.every(k => f.bucket.data.get(k).length <= CDC.max));
  f.bucket.data.get(bodies[0])[0] ^= 1;
  await assert.rejects(f.resolve(), /chunk|digest/i);
});

test("workerd R2 serves only the requested range, stops on revocation and requires every chunk", async t => {
  const mf = await worker(t);
  const bucket = await mf.getR2Bucket("GRAPH_BLOBS");
  const f = await scenario(t, bucket);
  const size = CDC.max * 2 + 19;
  const tree = await streamDependency(f, size);
  const claim = await f.stage();
  tree.data.clear();
  const item = await claim.read(tree.id);
  assert.equal(item.bytes, undefined);
  assert.equal(item.chunks, undefined);
  const out = [];
  for await (const part of item.range({ start: CDC.max - 4, end: CDC.max + 7 })) out.push(...part);
  assert.deepEqual(out, new Array(11).fill(31));
  const iterator = item.range();
  assert.ok((await iterator.next()).value.length <= CDC.max);
  const body = (await bucket.list({ prefix: "id-private/closure-chunks/" })).objects.find(x => x.key.includes("/body/"));
  await bucket.delete(body.key);
  await assert.rejects(verifyClosure(f.release, claim.id, f.host), /closure-tree/);
  f.stop();
  await assert.rejects(iterator.next(), /closure-stale/);
});
