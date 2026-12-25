// Scale span-pruning and bucket-summary telemetry tests for range-index (#29782, #30222, #20785).
import assert from "node:assert/strict";
import { test } from "node:test";
import type { RangeBucket } from "../src/bridge-store.ts";
import { hexToBytes } from "../src/ed25519.ts";
import { flightAuthorSpans, LOAD_LIMIT, summarizeRangeBuckets } from "../src/range-index.ts";
import type { RangeEntry } from "../src/range.ts";

function authorHex(n: number): string {
  return n.toString(16).padStart(64, "0");
}

test("flightAuthorSpans handles empty, all-skip, unbounded, and 500-entry alternating flights", () => {
  assert.equal(LOAD_LIMIT, 4096);
  assert.deepEqual(flightAuthorSpans([]), []);

  const allSkip: RangeEntry[] = [
    { upper: hexToBytes(authorHex(1)), mode: { t: "skip" } },
    { upper: null, mode: { t: "skip" } },
  ];
  assert.deepEqual(flightAuthorSpans(allSkip), []);

  const unboundedSingle: RangeEntry[] = [
    { upper: null, mode: { t: "fp", fp: new Uint8Array(16), count: 10 } },
  ];
  assert.deepEqual(flightAuthorSpans(unboundedSingle), [{ from: null, to: null }]);

  // 500 entries: alternating skip and fp produces 250 disjoint spans.
  const entries: RangeEntry[] = [];
  for (let i = 1; i <= 500; i++) {
    const upper = i === 500 ? null : hexToBytes(authorHex(i));
    if (i % 2 === 1) {
      entries.push({ upper, mode: { t: "skip" } });
    } else {
      entries.push({ upper, mode: { t: "fp", fp: new Uint8Array(16), count: i } });
    }
  }
  const spans = flightAuthorSpans(entries);
  assert.equal(spans.length, 250);
  assert.deepEqual(spans[0], { from: authorHex(1), to: authorHex(2) });
  assert.deepEqual(spans[249], { from: authorHex(499), to: null });
});

test("summarizeRangeBuckets aggregates empty, single, and 2,000-bucket multi-author inputs in one pass", () => {
  assert.deepEqual(summarizeRangeBuckets([]), {
    bucketCount: 0,
    totalKeys: 0,
    uniqueAuthors: 0,
    maxBucketCount: 0,
    minBucketCount: 0,
  });

  const single: RangeBucket[] = [
    { author: authorHex(1), bucket: 0, count: 17, fp: [0, 0, 0, 0] },
  ];
  assert.deepEqual(summarizeRangeBuckets(single), {
    bucketCount: 1,
    totalKeys: 17,
    uniqueAuthors: 1,
    maxBucketCount: 17,
    minBucketCount: 17,
  });

  const buckets: RangeBucket[] = [];
  let expectedTotal = 0;
  for (let i = 0; i < 2000; i++) {
    const count = (i % 97) + 1;
    expectedTotal += count;
    buckets.push({
      author: authorHex((i % 40) + 1),
      bucket: Math.floor(i / 40),
      count,
      fp: [0, 0, 0, 0],
    });
  }
  assert.deepEqual(summarizeRangeBuckets(buckets), {
    bucketCount: 2000,
    totalKeys: expectedTotal,
    uniqueAuthors: 40,
    maxBucketCount: 97,
    minBucketCount: 1,
  });
});
