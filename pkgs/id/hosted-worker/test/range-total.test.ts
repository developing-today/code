// The kept whole-range total (#31302).
//
// Oracle: the kept row always equals the fold (count sum, XOR of
// fingerprints) of the bucket table, which `checkRangeIndex` already
// ties to the sync set; an in-sync opening flight is answered from the
// row alone, as the bucket-reading answer would be.

import assert from "node:assert/strict";
import { test } from "node:test";
import { DatabaseSync } from "node:sqlite";
import { BRIDGE_SCHEMA, BridgeStore, type RangeBucket } from "../src/bridge-store.ts";
import { BridgeRevocationRegistry } from "../src/bridge-admission.ts";
import { importIdKey, type IdKey } from "../src/ed25519.ts";
import { signEvent, type SignedEvent } from "../src/event.ts";
import { DEFAULT_RANGE_PARAMS, RangeParty } from "../src/range.ts";
import { IndexedRangeParty } from "../src/range-index.ts";

const BINDING = "aa".repeat(16);
const NOW = 2_000_000;

function makeStore(): BridgeStore {
  const db = new DatabaseSync(":memory:");
  const sql = {
    exec(query: string, ...params: unknown[]) {
      const stmt = db.prepare(query);
      if (/^\s*select/i.test(query)) {
        const rows = stmt.all(...(params as never[])) as Record<string, unknown>[];
        return { toArray: () => rows };
      }
      stmt.run(...(params as never[]));
      return { toArray: () => [] as Record<string, unknown>[] };
    },
  };
  for (const statement of BRIDGE_SCHEMA) sql.exec(statement);
  const store = new BridgeStore(sql as never);
  new BridgeRevocationRegistry(store).synchronize([], {
    bindingId: BINDING,
    sequence: 1,
    issuedAtMs: NOW - 1_000,
    expiresAtMs: NOW + 3_600_000,
  });
  return store;
}

function fold(buckets: readonly RangeBucket[]) {
  const fp = [0, 0, 0, 0];
  let count = 0;
  for (const b of buckets) {
    count += b.count;
    for (let i = 0; i < 4; i++) fp[i] = (fp[i] ^ b.fp[i]) >>> 0;
  }
  return { count, fp };
}

async function event(key: IdKey, seq: number, backlink: SignedEvent | null, body: string) {
  return signEvent(key, {
    seq,
    backlink: backlink?.idBytes ?? null,
    kind: "message",
    body: new TextEncoder().encode(body),
  });
}

test("the kept total follows every change to the buckets", async () => {
  const store = makeStore();
  const check = (what: string) => {
    assert.deepEqual(store.rangeTotal(), fold(store.rangeBuckets()), what);
    assert.deepEqual(store.checkRangeIndex(), [], what);
  };
  check("empty");
  const keys = await Promise.all([61, 62, 63].map((n) => importIdKey(new Uint8Array(32).fill(n))));
  // In-order chains.
  for (const key of keys) {
    const chain: SignedEvent[] = [];
    for (let seq = 0; seq < 5; seq++) chain.push(await event(key, seq, chain[seq - 1] ?? null, `${seq}`));
    store.ingestBatch(chain, NOW);
  }
  check("chains");
  // Out of order: the later event waits, then is released.
  const late = await importIdKey(new Uint8Array(32).fill(64));
  const l0 = await event(late, 0, null, "0");
  const l1 = await event(late, 1, l0, "1");
  const l2 = await event(late, 2, l1, "2");
  store.ingestBatch([l0, l2], NOW);
  check("waiting");
  store.ingestBatch([l1], NOW);
  check("released");
  // A fork adds a proof header.
  const forker = await importIdKey(new Uint8Array(32).fill(65));
  const f0 = await event(forker, 0, null, "0");
  store.ingestBatch([f0, await event(forker, 1, f0, "a"), await event(forker, 1, f0, "b")], NOW);
  check("fork");
  // A rebuild deletes and refills every bucket.
  store.rebuildRangeIndex();
  check("rebuild");
  assert.ok(store.rangeTotal().count > 0);
});

test("a store whose total row is missing seeds it from the buckets", async () => {
  const store = makeStore();
  const key = await importIdKey(new Uint8Array(32).fill(66));
  const e0 = await event(key, 0, null, "0");
  store.ingestBatch([e0, await event(key, 1, e0, "1")], NOW);
  const sql = (store as unknown as { sql: { exec(q: string): unknown } }).sql;
  sql.exec("DELETE FROM bridge_range_total");
  assert.deepEqual(store.rangeTotal(), fold(store.rangeBuckets()));
  assert.equal(store.rangeTotal().count, 2);
});

test("an in-sync opening flight is answered from the total, with no bucket read", async () => {
  const store = makeStore();
  for (const n of [67, 68]) {
    const key = await importIdKey(new Uint8Array(32).fill(n));
    const e0 = await event(key, 0, null, "0");
    store.ingestBatch([e0, await event(key, 1, e0, "1")], NOW);
  }
  const peer = new RangeParty(store.syncEntries());
  let bucketReads = 0;
  const counted = {
    rangeBuckets: () => {
      bucketReads++;
      return store.rangeBuckets();
    },
    rangeBucketsWithin: (from: string | null, to: string | null) => {
      bucketReads++;
      return store.rangeBucketsWithin(from, to);
    },
    bucketKeys: (author: string, bucket: number) => store.bucketKeys(author, bucket),
    rangeTotal: () => store.rangeTotal(),
  };
  const indexed = new IndexedRangeParty(counted);
  assert.deepEqual(indexed.fullRange(), peer.fullRange());
  const reply = indexed.respond([peer.fullRange()], DEFAULT_RANGE_PARAMS, new Set());
  assert.deepEqual(reply, [{ upper: null, mode: { t: "skip" } }]);
  assert.equal(bucketReads, 0);
  // A peer that is behind still gets the bucket-read answer.
  const behind = new RangeParty(store.syncEntries().slice(1));
  const answer = indexed.respond([behind.fullRange()], DEFAULT_RANGE_PARAMS, new Set());
  assert.ok(bucketReads > 0);
  assert.notDeepEqual(answer, [{ upper: null, mode: { t: "skip" } }]);
});
