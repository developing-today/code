import { describe, it } from "node:test";
import assert from "node:assert/strict";
import type { RangeBucket } from "../src/bridge-store.ts";
import type { RangeEntry, RangeParams } from "../src/range.ts";
import {
  AsyncIndexedRangeParty,
  IndexedRangeParty,
  LOAD_LIMIT,
  flightAuthorSpans,
  summarizeRangeBuckets,
} from "../src/range-index.ts";

function authorBound(byteVal: number): Uint8Array {
  return new Uint8Array(32).fill(byteVal);
}

describe("range-index scale, spans, and fast-path telemetry (1608z)", () => {
  it("validates loadLimit bounds on IndexedRangeParty and AsyncIndexedRangeParty", () => {
    assert.equal(LOAD_LIMIT, 4096);
    const dummySync = { rangeBuckets: () => [], bucketKeys: () => [] };
    const dummyAsync = {
      async: true as const,
      rangeBuckets: async () => [],
      bucketKeysMany: async () => new Map(),
    };

    for (const bad of [0, -1, 1.5, Number.NaN, Number.POSITIVE_INFINITY]) {
      assert.throws(() => new IndexedRangeParty(dummySync, bad), RangeError);
      assert.throws(() => new AsyncIndexedRangeParty(dummyAsync, bad), RangeError);
    }
  });

  it("summarizes empty and multi-author bucket shapes in one pass", () => {
    assert.deepEqual(summarizeRangeBuckets([]), {
      bucketCount: 0,
      totalKeys: 0,
      uniqueAuthors: 0,
      maxBucketCount: 0,
      minBucketCount: 0,
    });

    const buckets: RangeBucket[] = [
      { author: "11".repeat(32), bucket: 0, count: 12, fp: [1, 2, 3, 4] },
      { author: "11".repeat(32), bucket: 1, count: 64, fp: [5, 6, 7, 8] },
      { author: "22".repeat(32), bucket: 0, count: 5, fp: [9, 10, 11, 12] },
    ];
    assert.deepEqual(summarizeRangeBuckets(buckets), {
      bucketCount: 3,
      totalKeys: 81,
      uniqueAuthors: 2,
      maxBucketCount: 64,
      minBucketCount: 5,
    });
  });

  it("merges adjacent non-skip author spans and excludes skipped ranges", () => {
    const b10 = authorBound(0x10);
    const b20 = authorBound(0x20);
    const b30 = authorBound(0x30);
    const b40 = authorBound(0x40);
    const msg: RangeEntry[] = [
      { upper: b10, mode: { t: "skip" } },
      { upper: b20, mode: { t: "fp", fp: new Uint8Array(16), count: 1 } },
      { upper: b30, mode: { t: "fp", fp: new Uint8Array(16), count: 2 } },
      { upper: b40, mode: { t: "skip" } },
      { upper: null, mode: { t: "ids", ids: [] } },
    ];
    assert.deepEqual(flightAuthorSpans(msg), [
      { from: "10".repeat(32), to: "30".repeat(32) },
      { from: "40".repeat(32), to: null },
    ]);
  });

  it("answers an in-sync whole-range open via rangeTotal with zero bucket reads and records telemetry", async () => {
    const fpWords = [0x01020304, 0x05060708, 0x090a0b0c, 0x0d0e0f10];
    let bucketCalls = 0;
    let keyCalls = 0;
    const party = new AsyncIndexedRangeParty({
      async: true,
      rangeTotal: async () => ({ count: 128, fp: fpWords }),
      rangeBuckets: async () => {
        bucketCalls++;
        return [];
      },
      bucketKeysMany: async () => {
        keyCalls++;
        return new Map();
      },
    });

    assert.equal(party.lastFlightStats(), null);
    const full = await party.fullRange();
    assert.equal(full.upper, null);
    assert.equal(full.mode.t, "fp");

    const params: RangeParams = { k: 4, t: 32 };
    const learned = new Set<string>();
    const reply = await party.respond([full], params, learned);
    assert.deepEqual(reply, [{ upper: null, mode: { t: "skip" } }]);
    assert.equal(bucketCalls, 0);
    assert.equal(keyCalls, 0);
    assert.deepEqual(party.lastFlightStats(), {
      passes: 0,
      bucketsTotal: 0,
      bucketsFetched: 0,
      cacheHits: 0,
      cacheMisses: 0,
    });
  });
});
