import { test } from "node:test";
import assert from "node:assert/strict";
import { AsyncIndexedRangeParty, IndexedRangeParty, type AsyncRangeIndexSource } from "../src/range-index.ts";
import { DEFAULT_RANGE_PARAMS, type SyncKey } from "../src/range.ts";
import { computeRangeBuckets } from "../src/bridge-store.ts";

test("IndexedRangeParty and AsyncIndexedRangeParty validate loadLimit and record flight stats", async () => {
  const emptySync = { rangeBuckets: () => [], bucketKeys: () => [] };
  assert.throws(() => new IndexedRangeParty(emptySync, 0), RangeError);
  assert.throws(() => new IndexedRangeParty(emptySync, -5), RangeError);

  const author = "11".repeat(32);
  const keys: SyncKey[] = [
    { author, seq: 1, id: "aa".repeat(32) },
    { author, seq: 2, id: "bb".repeat(32) },
  ];
  const buckets = computeRangeBuckets(keys);
  const asyncSource: AsyncRangeIndexSource = {
    async: true,
    async rangeBuckets() {
      return buckets;
    },
    async bucketKeysMany(pairs) {
      const m = new Map<string, SyncKey[]>();
      for (const p of pairs) m.set(`${p.author}/${p.bucket}`, keys);
      return m;
    },
  };

  assert.throws(() => new AsyncIndexedRangeParty(asyncSource, 0), RangeError);

  const party = new AsyncIndexedRangeParty(asyncSource, 16);
  assert.equal(party.lastFlightStats(), null);

  // Send a mismatched full-range fingerprint to trigger bucket loading replay.
  const learned = new Set<string>();
  const reply = await party.respond(
    [{ upper: null, mode: { t: "fp", fp: new Uint8Array(16), count: 0 } }],
    DEFAULT_RANGE_PARAMS,
    learned,
  );
  assert.ok(reply.length >= 1);

  const stats = party.lastFlightStats();
  assert.ok(stats !== null);
  assert.equal(stats.bucketsTotal, buckets.length);
  assert.equal(stats.bucketsFetched, buckets.length);
  assert.equal(stats.passes, 2);
  assert.ok(stats.cacheMisses >= 1);
  assert.ok(stats.cacheHits >= 1);
});
