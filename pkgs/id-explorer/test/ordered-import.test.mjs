import assert from "node:assert/strict";
import test from "node:test";
import { androidObjects } from "../graph/android-ordered.mjs";
import { publicOrderedCache } from "../graph/ordered-cache.mjs";
import { orderedKey } from "../graph/ordered-reads.mjs";
import { descriptor, digest, pack } from "../graph/pack.mjs";
import { MAX_ANSWER } from "../player/graph-read.mjs";

const scope = "anonymous-v1";
const key = id => orderedKey(scope, "public", id);
function source(label, bytes) {
  const file = { label, format: "bytes", kind: "file", sources: [], hash: digest(bytes), size: bytes.length };
  return { bytes, file, refs: [descriptor(file), file.hash] };
}
const first = source("first", new Uint8Array(120).fill(1));
const other = source("other", new Uint8Array(120).fill(2));
const alias = source("same bytes", first.bytes);
const bundle = (...items) => pack({
  objects: new Map(items.map(({ refs, file }) => [refs[0], file])),
  blobs: new Map(items.map(({ refs, bytes }) => [refs[1], bytes])),
}, true);
const select = ({ refs }, keep = false) => ({
  refs, keep, authorize: row => row.policy === "public" && row.scope === scope && refs.includes(row.ref),
});

function backing() {
  let rows = new Map();
  const store = {
    get: key => structuredClone(rows.get(key)),
    async transaction(job) {
      const next = structuredClone(rows);
      const result = await job({
        get: key => next.get(key),
        put(key, value) { next.set(key, value); store.afterPut?.(key); },
        delete: key => next.delete(key),
      });
      rows = next;
      return result;
    },
  };
  return { store, snapshot: () => structuredClone(rows),
    open: (options = {}) => publicOrderedCache({ store, scope, bytes: 700, ...options }) };
}

test("only selected public bytes and descriptors enter the cache, independently of shared hashes", async () => {
  assert.throws(() => androidObjects(), /offline-player-required/);
  const { open } = backing();
  const input = bundle(first, alias, other), refs = first.refs.slice();
  const job = open().importPack(input, { ...select(first), refs });
  refs[0] = other.refs[0];
  input.fill(0);
  assert.equal(await job, 0);
  const cache = open();
  assert.deepEqual(await cache.get(key(first.refs[0])), { file: first.file });
  assert.deepEqual(await cache.get(key(first.refs[1])), first.bytes);
  for (const id of [alias.refs[0], ...other.refs]) assert.equal(await cache.get(key(id)), undefined);
  assert.equal(await cache.importPack(bundle(other), select(other)), 2);
  for (const id of first.refs) assert.equal(await cache.get(key(id)), undefined);
});

test("partial, damaged, oversized and unauthorized imports leave no rows", async () => {
  const { open, snapshot } = backing();
  const cache = open(), input = bundle(first);
  const damaged = input.slice();
  damaged[damaged.length - 1] ^= 1;
  const metadata = pack({ objects: new Map([[first.refs[0], first.file]]) });
  for (const invalid of [damaged, metadata, bundle(other)])
    await assert.rejects(cache.importPack(invalid, select(first)));
  for (const refs of [[], ["newest"], [first.refs[0]], Array(257).fill(first.refs[1])])
    await assert.rejects(cache.importPack(input, { refs, authorize: () => true }));
  for (const authorize of [undefined, async () => true, row => row.kind === "file", row => row.kind === "bytes"])
    await assert.rejects(cache.importPack(input, { refs: first.refs, authorize }));
  const big = source("big", new Uint8Array(MAX_ANSWER + 1));
  await assert.rejects(cache.importPack(bundle(big), select(big)), /result_too_large/);
  await assert.rejects(open({ scope: "private" }).importPack(input, { refs: first.refs, authorize: () => true }));
  assert.equal(snapshot().size, 0);
});

test("quota refusal leaves prior pins intact and an ordinary reimport never unpins them", async () => {
  const { open, snapshot } = backing();
  await open().importPack(bundle(first), select(first, true));
  const before = snapshot();
  assert.equal(await open().importPack(bundle(first), select(first)), 0);
  await assert.rejects(open().importPack(bundle(other), select(other, true)), /quota/);
  await assert.rejects(open({ bytes: 400 }).importPack(bundle(other), select(other)), /quota/);
  for (const id of first.refs) await assert.rejects(open().set(key(id), null), /kept/);
  assert.deepEqual(snapshot(), before);
  for (const id of first.refs) await open().remove(id);
  assert.equal(await open().importPack(bundle(other), select(other, true)), 0);
});

test("failure or lost authorization after eviction rolls back both records and the inventory", async () => {
  const { open, snapshot, store } = backing();
  await open().importPack(bundle(first), select(first));
  const before = snapshot();
  for (const reason of ["write", "policy", "foreground"]) {
    let live = true;
    store.afterPut = id => {
      if (id !== key(other.refs[1])) return;
      if (reason === "write") throw Error("interrupted");
      live = false;
    };
    const cache = open({ current: () => reason !== "foreground" || live });
    await assert.rejects(cache.importPack(bundle(other), {
      ...select(other, true), authorize: () => reason !== "policy" || live,
    }), /interrupted|not authorized|invalid public cache/);
    assert.deepEqual(snapshot(), before);
  }
});
