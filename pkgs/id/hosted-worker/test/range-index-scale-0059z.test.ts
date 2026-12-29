import assert from "node:assert/strict";
import test from "node:test";
import type { RangeBucket } from "../src/bridge-store.ts";
import { flightAuthorSpans, summarizeRangeBuckets } from "../src/range-index.ts";
import type { RangeEntry } from "../src/range.ts";

function authorBound(fillByte: number): Uint8Array {
  const bytes = new Uint8Array(32);
  bytes.fill(fillByte);
  return bytes;
}

test("flightAuthorSpans merges contiguous compared ranges and excludes skip-only gaps", () => {
  const b1 = authorBound(0x10);
  const b2 = authorBound(0x20);
  const b3 = authorBound(0x30);
  const b4 = authorBound(0x40);
  const fpMode = { t: "fp" as const, fp: new Uint8Array(16), count: 1 };
  const skipMode = { t: "skip" as const };

  assert.deepEqual(flightAuthorSpans([{ upper: null, mode: skipMode }]), []);
  assert.deepEqual(flightAuthorSpans([{ upper: null, mode: fpMode }]), [{ from: null, to: null }]);

  const entries: RangeEntry[] = [
    { upper: b1, mode: skipMode },
    { upper: b2, mode: fpMode },
    { upper: b3, mode: fpMode },
    { upper: b4, mode: skipMode },
    { upper: null, mode: fpMode },
  ];

  const spans = flightAuthorSpans(entries);
  assert.equal(spans.length, 2);
  assert.equal(spans[0].from, "10".repeat(32));
  assert.equal(spans[0].to, "30".repeat(32));
  assert.equal(spans[1].from, "40".repeat(32));
  assert.equal(spans[1].to, null);
});

test("summarizeRangeBuckets handles empty input and aggregates 1000 buckets in one linear pass", () => {
  assert.deepEqual(summarizeRangeBuckets([]), {
    bucketCount: 0,
    totalKeys: 0,
    uniqueAuthors: 0,
    maxBucketCount: 0,
    minBucketCount: 0,
  });

  const buckets: RangeBucket[] = [];
  for (let i = 0; i < 1000; i++) {
    const authorIdx = i % 50;
    buckets.push({
      author: authorIdx.toString(16).padStart(64, "0"),
      bucket: Math.floor(i / 50),
      count: (i % 25) + 1,
      fp: [0, 0, 0, 0],
    });
  }

  const summary = summarizeRangeBuckets(buckets);
  assert.equal(summary.bucketCount, 1000);
  assert.equal(summary.uniqueAuthors, 50);
  assert.equal(summary.minBucketCount, 1);
  assert.equal(summary.maxBucketCount, 25);
  // 40 cycles of 1..25 => 40 * (25 * 26 / 2) = 13000
  assert.equal(summary.totalKeys, 13000);
});
