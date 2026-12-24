// Scale, span-pruning, and multi-author flight tests for range-index (#29782, #30222, #20785).
import assert from "node:assert/strict";
import { test } from "node:test";
import { computeRangeBuckets } from "../src/bridge-store.ts";
import { hexToBytes } from "../src/ed25519.ts";
import {
  AsyncIndexedRangeParty,
  flightAuthorSpans,
  IndexedRangeParty,
  type AsyncRangeIndexSource,
  type RangeIndexSource,
} from "../src/range-index.ts";
import { DEFAULT_RANGE_PARAMS, type RangeEntry, type SyncKey } from "../src/range.ts";

function authorHex(n: number): string {
  return n.toString(16).padStart(64, "0");
}

function keyIdHex(authorNum: number, seq: number): string {
  return `${authorNum.toString(16).padStart(16, "0")}${seq.toString(16).padStart(48, "0")}`;
}

test("flightAuthorSpans merges contiguous non-skip ranges and excludes skip-only gaps", () => {
  const b1 = hexToBytes(authorHex(0x10));
  const b2 = hexToBytes(authorHex(0x20));
  const b3 = hexToBytes(authorHex(0x30));
  const b4 = hexToBytes(authorHex(0x40));

  const msg: RangeEntry[] = [
    { upper: b1, mode: { t: "skip" } },
    { upper: b2, mode: { t: "fp", fp: new Uint8Array(16), count: 0 } },
    { upper: b3, mode: { t: "fp", fp: new Uint8Array(16), count: 0 } },
    { upper: b4, mode: { t: "skip" } },
    { upper: null, mode: { t: "fp", fp: new Uint8Array(16), count: 0 } },
  ];

  const spans = flightAuthorSpans(msg);
  assert.deepEqual(spans, [
    { from: authorHex(0x10), to: authorHex(0x30) },
    { from: authorHex(0x40), to: null },
  ]);

  assert.deepEqual(flightAuthorSpans([{ upper: null, mode: { t: "skip" } }]), []);
});

test("IndexedRangeParty uses rangeBucketsWithin to skip untouched authors at scale", () => {
  const keys: SyncKey[] = [];
  for (let a = 1; a <= 12; a++) {
    const author = authorHex(a);
    for (let seq = 1; seq <= 8; seq++) {
      keys.push({ author, seq, id: keyIdHex(a, seq) });
    }
  }
  const allBuckets = computeRangeBuckets(keys);
  const queriedSpans: Array<{ from: string | null; to: string | null }> = [];
  const loadedAuthors = new Set<string>();

  const source: RangeIndexSource = {
    rangeBuckets: () => allBuckets,
    rangeBucketsWithin(from, to) {
      queriedSpans.push({ from, to });
      return allBuckets.filter((b) => (from === null || b.author >= from) && (to === null || b.author <= to));
    },
    bucketKeys(author, bucket) {
      loadedAuthors.add(author);
      return keys.filter((k) => k.author === author && Math.floor(k.seq / 256) === bucket);
    },
  };

  const party = new IndexedRangeParty(source, 64);
  const full = party.fullRange();
  assert.equal(full.mode.t, "fp");
  assert.equal(full.mode.count, 96);

  // Only compare the middle slice [author 5, author 6]; authors outside must not be loaded.
  const msg: RangeEntry[] = [
    { upper: hexToBytes(authorHex(5)), mode: { t: "skip" } },
    { upper: hexToBytes(authorHex(7)), mode: { t: "fp", fp: new Uint8Array(16), count: 0 } },
    { upper: null, mode: { t: "skip" } },
  ];
  const learned = new Set<string>();
  const reply = party.respond(msg, DEFAULT_RANGE_PARAMS, learned);
  assert.ok(reply.length >= 1);
  assert.equal(queriedSpans.length, 1);
  assert.equal(loadedAuthors.has(authorHex(1)), false);
  assert.equal(loadedAuthors.has(authorHex(12)), false);
});

test("AsyncIndexedRangeParty reports accurate multi-bucket flight stats", async () => {
  const keys: SyncKey[] = [];
  for (let a = 1; a <= 6; a++) {
    const author = authorHex(a);
    for (let seq = 1; seq <= 4; seq++) {
      keys.push({ author, seq, id: keyIdHex(a, seq) });
    }
  }
  const buckets = computeRangeBuckets(keys);
  const source: AsyncRangeIndexSource = {
    async: true,
    async rangeBuckets() {
      return buckets;
    },
    async bucketKeysMany(pairs) {
      const result = new Map<string, SyncKey[]>();
      for (const p of pairs) {
        result.set(
          `${p.author}/${p.bucket}`,
          keys.filter((k) => k.author === p.author && Math.floor(k.seq / 256) === p.bucket),
        );
      }
      return result;
    },
  };

  const party = new AsyncIndexedRangeParty(source, 64);
  const reply = await party.respond(
    [{ upper: null, mode: { t: "fp", fp: new Uint8Array(16), count: 0 } }],
    DEFAULT_RANGE_PARAMS,
    new Set<string>(),
  );
  assert.ok(reply.length >= 1);
  const stats = party.lastFlightStats();
  assert.ok(stats !== null);
  assert.equal(stats.bucketsTotal, buckets.length);
  assert.equal(stats.bucketsFetched, buckets.length);
  assert.equal(stats.passes, 2);
});
