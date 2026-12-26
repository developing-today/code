// High-cardinality bucket summary and author-span merging tests for range-index (#5199, #29782).
import assert from "node:assert/strict";
import { test } from "node:test";
import type { RangeBucket } from "../src/bridge-store.ts";
import {
  flightAuthorSpans,
  LOAD_LIMIT,
  summarizeRangeBuckets,
} from "../src/range-index.ts";
import type { RangeEntry } from "../src/range.ts";

function authorHex(n: number): string {
  return n.toString(16).padStart(64, "0");
}

function boundBytes(n: number): Uint8Array {
  const out = new Uint8Array(32);
  out[31] = n & 0xff;
  out[30] = (n >> 8) & 0xff;
  return out;
}

test("summarizeRangeBuckets handles empty input and aggregates 5,000 buckets across 250 authors accurately", () => {
  assert.equal(LOAD_LIMIT, 4096);
  assert.deepEqual(summarizeRangeBuckets([]), {
    bucketCount: 0,
    totalKeys: 0,
    uniqueAuthors: 0,
    maxBucketCount: 0,
    minBucketCount: 0,
  });

  const buckets: RangeBucket[] = [];
  let expectedTotal = 0;
  for (let i = 0; i < 5_000; i++) {
    const count = (i % 17) + 1;
    expectedTotal += count;
    buckets.push({
      author: authorHex(i % 250),
      bucket: Math.floor(i / 250),
      count,
      fp: new Uint8Array(16),
    });
  }

  const summary = summarizeRangeBuckets(buckets);
  assert.equal(summary.bucketCount, 5_000);
  assert.equal(summary.totalKeys, expectedTotal);
  assert.equal(summary.uniqueAuthors, 250);
  assert.equal(summary.minBucketCount, 1);
  assert.equal(summary.maxBucketCount, 17);
});

test("flightAuthorSpans omits skipped ranges and merges adjacent compared spans in order", () => {
  const b1 = boundBytes(1);
  const b2 = boundBytes(2);
  const b3 = boundBytes(3);
  const b4 = boundBytes(4);

  const allSkip: RangeEntry[] = [
    { upper: b2, mode: { t: "skip" } },
    { upper: null, mode: { t: "skip" } },
  ];
  assert.deepEqual(flightAuthorSpans(allSkip), []);

  const mixed: RangeEntry[] = [
    { upper: b1, mode: { t: "skip" } },
    { upper: b2, mode: { t: "fp", fp: new Uint8Array(16) } },
    { upper: b3, mode: { t: "fp", fp: new Uint8Array(16) } },
    { upper: b4, mode: { t: "skip" } },
    { upper: null, mode: { t: "fp", fp: new Uint8Array(16) } },
  ];

  const spans = flightAuthorSpans(mixed);
  assert.equal(spans.length, 2);
  assert.deepEqual(spans[0], { from: authorHex(1), to: authorHex(3) });
  assert.deepEqual(spans[1], { from: authorHex(4), to: null });
});
