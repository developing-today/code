import assert from "node:assert/strict";
import test from "node:test";
import { zstdCompressSync } from "node:zlib";
import { assembleBundle } from "../graph/bundle.mjs";
import { createBundleScratch, repairBundle } from "../graph/bundle-repair.mjs";
import { readChunkedObject, readChunkGroup, readChunkManifest, storeChunkedObject } from "../graph/chunks.mjs";
import { descriptor, digest } from "../graph/pack.mjs";
import { PARTIAL_DISCREPANCY, partialStore } from "../graph/partial.mjs";
import { createPullSource } from "../graph/read-pull.mjs";
import { createGraphReader, MAX_ANSWER } from "../player/graph-read.mjs";

const encode = s => new TextEncoder().encode(s);
const key = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
const identity = { actor: "example", role: "publisher", authority: digest(encode("assembly-grant")) };
const signer = { ...identity, issued: 500, key: key.privateKey };
const trust = { ...identity, key: key.publicKey };
const authorize = () => "public";
const limit = 4 << 20;
function text(title, compressed = false) {
  const bytes = encode(title);
  const file = { kind: "file", format: "text", label: "title", hash: digest(bytes), size: bytes.length, sources: [] };
  return { file, bytes, object: descriptor(file), compressed };
}
const treeFor = (bytes, map) => storeChunkedObject([bytes], partialStore(map), { maxBytes: limit });
const assemble = (items, options) => assembleBundle({ items, signer, authorize, ...options });

// A real compressed file avoids highly repetitive test chunks. The member
// has its own CDC tree distinct from the outer transport's CDC tree.
async function media() {
  const data = new Uint8Array(2 << 20);
  let value = 0x359672b;
  for (let i = 0; i < data.length; i++) {
    value ^= value << 13;
    value ^= value >>> 17;
    value ^= value << 5;
    data[i] = value;
  }
  const bytes = new Uint8Array(zstdCompressSync(data));
  const { file, id: object } = await treeFor(bytes, new Map());
  return { bytes, file, object, compressed: true };
}
const asset = await media();
const title = text("Offline checklist");
const release = () => assemble([title, asset]);

async function entries(tree, map) {
  const store = partialStore(map);
  const root = await readChunkManifest(store, tree.id, tree.file, limit);
  const rows = [];
  for (const [i, [group]] of root.groups.entries()) {
    for (const [hash, length] of await readChunkGroup(store, root, i))
      rows.push({ hash, length, group, index: rows.length });
  }
  return rows;
}

async function fixture(bundle, scope, changeTree) {
  const remote = new Map(), scratch = createBundleScratch(scope), store = new Map();
  const tree = await treeFor(bundle.bytes, remote);
  if (changeTree) await changeTree(tree, remote);
  const rows = await entries(tree, remote);
  const source = createPullSource({ maxObjectBytes: limit, authorize: id => id === tree.id,
    lookup: () => ({ file: tree.file, store: partialStore(remote) }) });
  const reads = [], reports = [];
  const options = {
    tree, hash: bundle.hash, receipt: bundle.receipt, trust, scope, authorize,
    authorizeTransfer: ({ hash, object }, viewer) => hash === bundle.hash && object === tree.id && viewer === scope,
    store, scratch, report: record => reports.push(record),
    async pull(query, signal) {
      const frame = await source(query, signal);
      reads.push({ kind: query.kind, index: query.index, length: frame.bytes.length });
      return frame;
    },
  };
  return { options, tree, rows, scratch, store, remote, reads, reports,
    run: overrides => repairBundle({ ...options, ...overrides }) };
}

// Compare counters against bytes actually returned by the pull source,
// independently of the receiver's reservations or plan.
function transfer(h, result, expected) {
  const { metering } = result;
  const measured = rows => rows.reduce((total, row) => total + row.length, 0);
  const data = h.reads.filter(r => r.kind === "chunk");
  assert.deepEqual([...new Set(data.map(r => r.index))], expected.map(r => r.index));
  assert.equal(measured(data), measured(expected));
  assert.equal(metering.dataBytes, measured(data));
  assert.equal(metering.metadataBytes, measured(h.reads) - measured(data));
  assert.equal(metering.bandwidthBytes, measured(h.reads));
  assert.equal(metering.transferredChunks, expected.length);
  assert.equal(metering.reusedChunks, h.rows.length - expected.length);
  assert.equal(h.scratch.size, 0);
}

test("oracle: one damaged chunk and an evicted group cost exactly that chunk and its manifest path", async t => {
  const bundle = await release();
  const h = await fixture(bundle);
  await treeFor(bundle.bytes, h.scratch);
  const damaged = h.rows.find(row => row.index > 0 && row.length > MAX_ANSWER);
  assert.ok(damaged);
  h.scratch.get(damaged.hash)[17] ^= 1;
  const pathBytes = h.scratch.get(damaged.group).file.size;
  h.scratch.delete(damaged.group);
  const result = await h.run();
  transfer(h, result, [damaged]);
  assert.equal(result.metering.metadataBytes, pathBytes);
  assert.equal(result.hash, bundle.hash);
  assert.deepEqual(result.objects, [title.object, asset.object].sort());
  assert.ok(!("bytes" in result));
  assert.ok(!h.store.has(bundle.object) && !h.store.has(bundle.hash) && !h.store.has(h.tree.id));
  t.diagnostic(JSON.stringify({ wire: bundle.file.size, repaired: result.metering }));

  // Remove every source and even the whole nested member. Its extracted
  // CDC tree must still reproduce the exact precompressed input offline.
  h.remote.clear();
  bundle.bytes.fill(0);
  const read = createGraphReader({ objects: h.store, descriptor, digest, upstreams: [] });
  assert.equal((await read({ ref: title.object })).ref, title.file.hash);
  assert.deepEqual(h.store.get(title.file.hash), title.bytes);
  assert.deepEqual(h.store.get(asset.file.hash), asset.bytes);
  h.store.delete(asset.file.hash);
  const parts = [];
  for await (const part of readChunkedObject(partialStore(h.store), asset.object,
    h.store.get(asset.object).file, { maxBytes: limit })) parts.push(part);
  assert.deepEqual(new Uint8Array(Buffer.concat(parts)), asset.bytes);
});

test("oracle: a changed release root pulls exactly the difference of the old and pinned chunk sets", async t => {
  const old = await assemble([text("Prior release"), asset]), target = await release();
  const map = new Map(), previous = await treeFor(old.bytes, map);
  const prior = new Set((await entries(previous, map)).map(row => row.hash));
  const h = await fixture(target);
  assert.notEqual(h.tree.manifest, previous.manifest);
  const changed = h.rows.filter(row => !prior.has(row.hash));
  assert.ok(changed.length > 0 && changed.length < h.rows.length);
  const result = await h.run({ held: old.bytes });
  transfer(h, result, changed);
  assert.ok(result.metering.metadataBytes > 0 && result.metering.dataBytes < target.bytes.length);
  assert.deepEqual(h.store.get(asset.file.hash), asset.bytes);
  assert.deepEqual(h.store.get(title.file.hash), title.bytes);
  assert.equal(result.hash, target.hash);
  t.diagnostic(JSON.stringify({ wire: target.file.size, changed: result.metering }));
});

test("oracle: an interrupted transfer resumes from verified chunks only, then discards the workspace", async () => {
  const h = await fixture(await release());
  await assert.rejects(h.run({ pull(query, signal) {
    if (query.kind === "chunk" && query.index === 1) throw Object.assign(Error("offline"), { code: "interrupted" });
    return h.options.pull(query, signal);
  } }), { code: "interrupted" });
  assert.ok(h.scratch.has(h.rows[0].hash));
  assert.equal(h.store.size, 0);
  h.reads.length = 0;
  const result = await h.run();
  transfer(h, result, h.rows.slice(1));
  assert.deepEqual(h.store.get(asset.file.hash), asset.bytes);
});

test("oracle: signed member extraction still requires scope, transfer, per-item and signer authority", async () => {
  const scope = "opaque-session";
  const custom = await assemble([title, text("private entry")], { scope, authorize: () => "scoped" });
  const h = await fixture(custom, scope);
  await assert.rejects(h.run({ authorizeTransfer: () => false }), { code: "forbidden" });
  assert.equal(h.reads.length, 0);
  const local = { held: custom.bytes, pull: undefined, authorize: () => "scoped" };
  await assert.rejects(h.run({ ...local, authorize: row => row.object === title.object ? "public" : false }),
    { code: "forbidden" });
  await assert.rejects(h.run({ ...local, trust: { ...trust, accept: () => false } }), { code: "untrusted" });
  const receipt = structuredClone(custom.receipt);
  ++receipt.record.issued;
  await assert.rejects(h.run({ ...local, receipt }), { code: "signature" });
  const other = await fixture(custom, "other-session");
  await assert.rejects(other.run(local), { code: "forbidden" });
  assert.equal(h.store.size + h.scratch.size + other.store.size + other.scratch.size, 0);
  const accepted = await h.run(local);
  assert.equal(accepted.metering.pulls, 0);
  assert.equal(h.scratch.size, 0);
  assert.deepEqual(h.store.get(title.file.hash), title.bytes);
});

test("oracle: missing fragments, transfer limits and revocation stop without a whole-container fallback", async () => {
  const h = await fixture(await assemble([title]));
  await assert.rejects(h.run({ pull: undefined }), { code: "not-held" });
  await assert.rejects(h.run({ budget: { bandwidthBytes: 0 } }), { code: "bandwidthBytes" });
  await assert.rejects(h.run({ budget: { wireBytes: 1 } }), { code: "budget" });
  assert.equal(h.reads.length, 0);
  await assert.rejects(h.run({ authorizeTransfer: () => h.reads.length === 0 }), { code: "forbidden" });
  assert.equal(h.reads.length, 1);
  assert.equal(h.scratch.size + h.store.size, 0);
  await assert.rejects(h.run({ scratch: h.store }), { code: "store" });
});

test("oracle: valid chunks under a lying root cause one durable discrepancy and no automatic retry", async () => {
  const actual = await assemble([text("old", true)]), pinned = await assemble([text("new", true)]);
  assert.equal(actual.bytes.length, pinned.bytes.length);
  const h = await fixture(actual, undefined, async (tree, map) => {
    // All graph IDs and lengths are valid. Only the final assembly
    // contradicts the independently signed whole-container commitment.
    const root = JSON.parse(new TextDecoder().decode(await partialStore(map).getNode(tree.manifest)));
    root.hash = pinned.hash;
    const bytes = encode(JSON.stringify(root));
    const file = { ...map.get(tree.manifest).file, hash: digest(bytes) };
    tree.manifest = descriptor(file);
    await partialStore(map).putNode(tree.manifest, file, bytes);
    tree.file = { ...tree.file, hash: pinned.hash, sources: ["id:chunks/v1/" + tree.manifest] };
    tree.id = descriptor(tree.file);
  });
  const options = { hash: pinned.hash, receipt: pinned.receipt, authorizeTransfer: () => true };
  await assert.rejects(h.run(options), { code: "discrepancy" });
  const count = h.reads.length;
  assert.ok(count > 0);
  assert.equal(h.scratch.size, 0);
  assert.equal(h.reports.length, 1);
  const [record] = h.reports;
  assert.equal(record.reason, "whole-hash");
  assert.equal(record.expectedHash, pinned.hash);
  assert.equal(record.actualHash, actual.hash);
  assert.equal(h.store.size, 1);
  assert.ok([...h.store.keys()][0].startsWith(PARTIAL_DISCREPANCY));
  await assert.rejects(h.run({ ...options, scratch: createBundleScratch() }), { code: "discrepancy" });
  assert.equal(h.reports.length, 1);
  assert.equal(h.reads.length, count);
});

test("oracle: an interrupted private workspace remains bounded to its viewer and clears on sign-out", async () => {
  const scope = "private-session";
  const h = await fixture(await assemble([title], { scope }), scope);
  const lease = new AbortController();
  await assert.rejects(h.run({ signal: lease.signal, pull(query, signal) {
    if (query.kind === "chunk") throw Object.assign(Error("offline"), { code: "interrupted" });
    return h.options.pull(query, signal);
  } }), { code: "interrupted" });
  assert.ok(h.scratch.size > 0);
  await assert.rejects(h.run({ scope: "another-session" }), { code: "store" });
  assert.ok(h.scratch.size > 0);
  lease.abort();
  assert.equal(h.scratch.size + h.store.size, 0);
});
