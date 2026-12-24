// Range flights read only the buckets their compared ranges reach
// (#30222).
//
// Oracle: an indexed party whose source can read buckets by author
// answers every flight exactly as one that reads every bucket, and
// both reconcile to the exact symmetric difference.

import assert from "node:assert/strict";
import { test } from "node:test";
import { blake3 } from "../../../hosted-primitives/src/blake3.ts";
import { computeRangeBuckets } from "../src/bridge-store.ts";
import { bytesToHex } from "../src/ed25519.ts";
import { DEFAULT_RANGE_PARAMS, type RangeEntry, RangeParty, type RangeResponder, type SyncKey } from "../src/range.ts";
import { flightAuthorSpans, IndexedRangeParty, type RangeIndexSource } from "../src/range-index.ts";

function digestHex(seed: string): string {
  return bytesToHex(blake3(new TextEncoder().encode(seed)));
}

function keySet(seed: string, count: number, authors: number, stride = 7): SyncKey[] {
  const out: SyncKey[] = [];
  for (let n = 0; n < count; n++) {
    out.push({
      author: digestHex(`author-${n % authors}`),
      seq: Math.floor(n / authors) * stride,
      id: digestHex(`${seed}-${n}`),
    });
  }
  return out;
}

function sources(keys: SyncKey[]) {
  const buckets = computeRangeBuckets(keys);
  let read = 0;
  const bucketKeys = (author: string, bucket: number) =>
    keys.filter((k) => k.author === author && Math.floor(k.seq / 256) === bucket);
  const whole: RangeIndexSource = { rangeBuckets: () => buckets, bucketKeys };
  const narrow: RangeIndexSource = {
    rangeBuckets: () => {
      throw new Error("a flight read every bucket");
    },
    bucketKeys,
    rangeBucketsWithin(from, to) {
      const got = buckets.filter((b) => (from === null || b.author >= from) && (to === null || b.author <= to));
      read += got.length;
      return got;
    },
  };
  return { whole, narrow, buckets, read: () => read };
}

/** Runs the exchange with a responder that answers each flight both
 * ways and checks they agree. */
function twin(a: IndexedRangeParty, b: IndexedRangeParty): RangeResponder {
  return {
    fullRange: () => a.fullRange(),
    respond(msg: RangeEntry[], params, learned) {
      const shadow = new Set(learned);
      const want = a.respond(msg, params, shadow);
      const got = b.respond(msg, params, learned);
      assert.deepEqual(got, want);
      assert.deepEqual([...learned].sort(), [...shadow].sort());
      return got;
    },
  };
}

test("a flight read by author span answers as one read whole", async () => {
  const { simulateExchange } = await import("../src/range.ts");
  const base = keySet("base", 4000, 400, 3);
  const mine = base.filter((_, i) => i % 83 !== 4).concat(keySet("mine", 20, 7, 900));
  const theirs = base.filter((_, i) => i % 71 !== 2).concat(keySet("theirs", 15, 11, 300));
  for (const limit of [16, 64, 4096]) {
    const s = sources(mine);
    const party = twin(new IndexedRangeParty(s.whole, limit), new IndexedRangeParty(s.narrow, limit));
    const plain = new RangeParty(theirs);
    const params = { ...DEFAULT_RANGE_PARAMS };
    for (const opens of [true, false]) {
      const r = opens
        ? simulateExchange(party, params, plain, { ...params, k: 5, t: 9 })
        : simulateExchange(plain, { ...params, k: 5, t: 9 }, party, params);
      const learnedIndexed = opens ? r.learnedA : r.learnedB;
      const a = new Set(mine.map((k) => k.id));
      const b = new Set(theirs.map((k) => k.id));
      const diff = [...a].filter((x) => !b.has(x)).concat([...b].filter((x) => !a.has(x)));
      assert.deepEqual([...learnedIndexed].sort(), diff.sort(), `limit ${limit}`);
    }
  }
});

test("a nearly synced peer's flights read a small share of the buckets", async () => {
  const { simulateExchange } = await import("../src/range.ts");
  const base = keySet("near", 6000, 3000, 1);
  const s = sources(base);
  const party = new IndexedRangeParty(s.narrow, 64);
  // The peer lacks one event; the indexed side answers every flight.
  const theirs = base.filter((_, i) => i !== 1234);
  const r = simulateExchange(new RangeParty(theirs), DEFAULT_RANGE_PARAMS, party, DEFAULT_RANGE_PARAMS);
  assert.equal(r.learnedA.size, 1);
  // The opening full range reaches every bucket; the flights after it
  // reach a few, where each read every bucket before.
  const answered = Math.floor(r.flights / 2);
  assert.ok(answered >= 2, `answered ${answered} flights`);
  const later = s.read() - s.buckets.length;
  assert.ok(later * 10 < s.buckets.length * (answered - 1), `later flights read ${later} buckets`);
});

test("author spans merge, keep their order, and pad short bounds", () => {
  const a = (byte: number, len = 72) => new Uint8Array(len).fill(byte);
  const fp = { t: "fp" as const, fp: new Uint8Array(16), count: 1 };
  const skip = { t: "skip" as const };
  const hex = (byte: number) => byte.toString(16).padStart(2, "0").repeat(32);
  assert.deepEqual(
    flightAuthorSpans([
      { upper: a(0x10), mode: skip },
      { upper: a(0x20), mode: fp },
      { upper: a(0x30), mode: fp },
      { upper: a(0x40), mode: skip },
      { upper: a(0x50, 4), mode: fp },
      { upper: null, mode: skip },
    ]),
    [
      { from: hex(0x10), to: hex(0x30) },
      { from: hex(0x40), to: `${"50".repeat(4)}${"00".repeat(28)}` },
    ],
  );
  assert.deepEqual(flightAuthorSpans([{ upper: null, mode: fp }]), [{ from: null, to: null }]);
  assert.deepEqual(flightAuthorSpans([{ upper: null, mode: skip }]), []);
});

test("the DO store's author-span read matches its whole bucket list", async () => {
  const { DatabaseSync } = await import("node:sqlite");
  const { BRIDGE_SCHEMA, BridgeStore } = await import("../src/bridge-store.ts");
  const { importIdKey } = await import("../src/ed25519.ts");
  const { signEvent } = await import("../src/event.ts");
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
  for (let n = 1; n <= 6; n++) {
    const key = await importIdKey(new Uint8Array(32).fill(n * 17));
    store.ingestBatch(
      [await signEvent(key, { seq: 0, backlink: null, kind: "message", body: new TextEncoder().encode(`e${n}`) })],
      0,
    );
  }
  const all = store.rangeIndex().rangeBuckets();
  assert.equal(all.length, 6);
  assert.deepEqual(store.rangeBucketsWithin(null, null), all);
  const [lo, hi] = [all[1]!.author, all[3]!.author];
  assert.deepEqual(store.rangeBucketsWithin(lo, hi), all.slice(1, 4));
  assert.deepEqual(store.rangeBucketsWithin(lo, null), all.slice(1));
  assert.deepEqual(store.rangeBucketsWithin(null, hi), all.slice(0, 4));
});
