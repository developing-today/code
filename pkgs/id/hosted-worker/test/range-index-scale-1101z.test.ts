// Scale, telemetry, and O(1) fast-path tests for range-index (#5199).
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  AsyncIndexedRangeParty,
  LOAD_LIMIT,
  flightAuthorSpans,
  summarizeRangeBuckets,
  type AsyncRangeIndexSource,
} from "../src/range-index.ts";
import type { RangeBucket } from "../src/bridge-store.ts";
import type { RangeEntry, RangeParams } from "../src/range.ts";

function boundForAuthorByte(byteVal: number): Uint8Array {
  const b = new Uint8Array(32);
  b[0] = byteVal;
  return b;
}

function authorHex(byteVal: number): string {
  return byteVal.toString(16).padStart(2, "0") + "00".repeat(31);
}

test("flightAuthorSpans returns empty for all-skip and merges adjacent/overlapping compared spans", () => {
  const allSkip: RangeEntry[] = [
    { upper: boundForAuthorByte(0x10), mode: { t: "skip" } },
    { upper: null, mode: { t: "skip" } },
  ];
  assert.deepEqual(flightAuthorSpans(allSkip), []);

  const fullOpen: RangeEntry[] = [
    { upper: null, mode: { t: "fp", fp: new Uint8Array(16), count: 0 } },
  ];
  assert.deepEqual(flightAuthorSpans(fullOpen), [{ from: null, to: null }]);

  const mixed: RangeEntry[] = [
    { upper: boundForAuthorByte(0x10), mode: { t: "skip" } },
    { upper: boundForAuthorByte(0x20), mode: { t: "fp", fp: new Uint8Array(16), count: 3 } },
    { upper: boundForAuthorByte(0x30), mode: { t: "fp", fp: new Uint8Array(16), count: 4 } },
    { upper: boundForAuthorByte(0x50), mode: { t: "skip" } },
    { upper: boundForAuthorByte(0x60), mode: { t: "fp", fp: new Uint8Array(16), count: 2 } },
    { upper: null, mode: { t: "skip" } },
  ];
  assert.deepEqual(flightAuthorSpans(mixed), [
    { from: authorHex(0x10), to: authorHex(0x30) },
    { from: authorHex(0x50), to: authorHex(0x60) },
  ]);
});

test("summarizeRangeBuckets computes exact aggregates across 1,000 buckets and 50 authors", () => {
  assert.deepEqual(summarizeRangeBuckets([]), {
    bucketCount: 0,
    totalKeys: 0,
    uniqueAuthors: 0,
    maxBucketCount: 0,
    minBucketCount: 0,
  });

  const buckets: RangeBucket[] = [];
  let expectedTotal = 0;
  for (let i = 0; i < 1000; i++) {
    const count = (i % 37) + 1;
    expectedTotal += count;
    buckets.push({
      author: (i % 50).toString(16).padStart(64, "0"),
      bucket: Math.floor(i / 50),
      count,
      fp: [i, i + 1, i + 2, i + 3],
    });
  }

  const summary = summarizeRangeBuckets(buckets);
  assert.equal(summary.bucketCount, 1000);
  assert.equal(summary.totalKeys, expectedTotal);
  assert.equal(summary.uniqueAuthors, 50);
  assert.equal(summary.minBucketCount, 1);
  assert.equal(summary.maxBucketCount, 37);
});

test("AsyncIndexedRangeParty validates loadLimit and short-circuits in-sync fullRange via rangeTotal", async () => {
  assert.equal(LOAD_LIMIT, 4096);

  let rangeBucketsCalls = 0;
  let bucketKeysManyCalls = 0;
  let rangeTotalCalls = 0;

  const source: AsyncRangeIndexSource = {
    async: true,
    async rangeBuckets() {
      rangeBucketsCalls += 1;
      return [];
    },
    async rangeTotal() {
      rangeTotalCalls += 1;
      return { count: 128, fp: [0x01020304, 0x05060708, 0x090a0b0c, 0x0d0e0f10] };
    },
    async bucketKeysMany() {
      bucketKeysManyCalls += 1;
      return new Map();
    },
  };

  for (const badLimit of [0, -1, 1.5, Number.NaN]) {
    assert.throws(() => new AsyncIndexedRangeParty(source, badLimit), RangeError);
  }

  const party = new AsyncIndexedRangeParty(source);
  assert.equal(party.lastFlightStats(), null);

  const open = await party.fullRange();
  assert.equal(open.upper, null);
  assert.equal(open.mode.t, "fp");
  assert.equal(rangeTotalCalls, 1);

  const params: RangeParams = { k: 4, t: 8 };
  const learned = new Set<string>();
  const reply = await party.respond([open], params, learned);
  assert.deepEqual(reply, [{ upper: null, mode: { t: "skip" } }]);
  assert.equal(rangeBucketsCalls, 0);
  assert.equal(bucketKeysManyCalls, 0);
  assert.deepEqual(party.lastFlightStats(), {
    passes: 0,
    bucketsTotal: 0,
    bucketsFetched: 0,
    cacheHits: 0,
    cacheMisses: 0,
  });
});
