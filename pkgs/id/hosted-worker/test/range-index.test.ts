// The DO store's range index (#29782 slice 1): after any mix of
// in-order appends, out-of-order arrivals that wait and release,
// forks with superseded proof headers, waiting expiry and a rebuild,
// every bucket equals a recomputation over the sync set.

import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { BRIDGE_SCHEMA, BridgeStore, computeRangeBuckets, idWords } from "../src/bridge-store.ts";
import { bytesToHex, importIdKey, type IdKey } from "../src/ed25519.ts";
import { signEvent, type SignedEvent } from "../src/event.ts";
import { AsyncIndexedRangeParty, IndexedRangeParty, type RangeIndexSource } from "../src/range-index.ts";
import { DEFAULT_RANGE_PARAMS, RangeParty, simulateExchange, type SyncKey } from "../src/range.ts";
import { blake3 } from "../../../hosted-primitives/src/blake3.ts";

function fakeSql() {
  const db = new DatabaseSync(":memory:");
  return {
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
}

function freshStore(sql = fakeSql()) {
  for (const statement of BRIDGE_SCHEMA) sql.exec(statement);
  return { sql, store: new BridgeStore(sql as never) };
}

async function chainOf(key: IdKey, count: number, from = 0, prev?: SignedEvent): Promise<SignedEvent[]> {
  const events: SignedEvent[] = [];
  for (let seq = from; seq < from + count; seq++) {
    const back = seq === from ? prev : events[seq - from - 1];
    events.push(
      await signEvent(key, {
        seq,
        backlink: seq === 0 ? null : (back?.idBytes ?? new Uint8Array(32)),
        kind: "message",
        body: new TextEncoder().encode(`e${seq}`),
      }),
    );
  }
  return events;
}

test("idWords splits an id's first 16 bytes into four 32-bit words", () => {
  assert.deepEqual(
    idWords("0123456789abcdef" + "fedcba9876543210" + "00".repeat(16)),
    [0x01234567, 0x89abcdef, 0xfedcba98, 0x76543210],
  );
});

test("the range index tracks appends, waiting, release, forks and expiry", async () => {
  const { store } = freshStore();
  store.rebuildRangeIndex();
  assert.equal(store.rangeIndexReady(), true);
  const a = await importIdKey(new Uint8Array(32).fill(11));
  const b = await importIdKey(new Uint8Array(32).fill(12));
  // A chain that crosses a bucket boundary (256 positions a bucket).
  const long = await chainOf(a, 300);
  for (let i = 0; i < long.length; i += 50) store.ingestBatch(long.slice(i, i + 50), 1_000);
  assert.deepEqual(store.checkRangeIndex(), []);
  assert.equal(store.rangeBuckets().length, 2);

  // Out of order: seq 2 and 3 wait, then seq 1 releases them.
  const bc = await chainOf(b, 4);
  store.ingestBatch([bc[0], bc[3], bc[2]], 1_000);
  assert.deepEqual(store.checkRangeIndex(), []);
  store.ingestBatch([bc[1]], 1_000);
  assert.deepEqual(store.checkRangeIndex(), []);

  // A fork with two rivals beside the stored event: the superseded
  // header stays in the sync set, and so in the index.
  const rivals = await Promise.all(
    ["x", "y"].map((t) =>
      signEvent(b, { seq: 1, backlink: bc[0].idBytes, kind: "message", body: new TextEncoder().encode(t) }),
    ),
  );
  store.ingestBatch([rivals[0]], 1_000);
  store.ingestBatch([rivals[1]], 1_000);
  assert.deepEqual(store.checkRangeIndex(), []);

  // A waiting event that expires leaves the sync set and the index.
  const orphan = await signEvent(a, { seq: 400, backlink: new Uint8Array(32).fill(1), kind: "message" });
  store.ingestBatch([orphan], 1_000);
  assert.deepEqual(store.checkRangeIndex(), []);
  store.ingestBatch([], 10_000_000_000);
  assert.deepEqual(store.checkRangeIndex(), []);

  // The index is the same as a fresh computation, bucket by bucket.
  assert.deepEqual(store.rangeBuckets(), computeRangeBuckets(store.syncEntries()));
});

test("a store filled before its index existed is not ready until rebuilt", async () => {
  const { sql, store } = freshStore();
  const a = await importIdKey(new Uint8Array(32).fill(21));
  store.ingestBatch(await chainOf(a, 5), 1_000);
  // Simulate a store from before the index: drop what the triggers kept.
  sql.exec("DELETE FROM bridge_range_buckets");
  assert.equal(store.rangeIndexReady(), false);
  assert.notDeepEqual(store.checkRangeIndex(), []);
  store.rebuildRangeIndex();
  assert.equal(store.rangeIndexReady(), true);
  assert.deepEqual(store.checkRangeIndex(), []);
});

// ----- slice 2: answering flights from the index -----------------------

function digestHex(seed: string): string {
  return bytesToHex(blake3(new TextEncoder().encode(seed)));
}

/** Keys over a few authors, sequences spread across many buckets. */
function keySet(seed: string, count: number, authors = 3, stride = 7): SyncKey[] {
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

function memorySource(keys: SyncKey[]): RangeIndexSource {
  const buckets = computeRangeBuckets(keys);
  return {
    rangeBuckets: () => buckets,
    bucketKeys: (author, bucket) => keys.filter((k) => k.author === author && Math.floor(k.seq / 256) === bucket),
  };
}

function exchange(mine: SyncKey[], theirs: SyncKey[], indexedOpens: boolean, loadLimit: number) {
  const indexed = new IndexedRangeParty(memorySource(mine), loadLimit);
  const plain = new RangeParty(theirs);
  const params = { ...DEFAULT_RANGE_PARAMS };
  const result = indexedOpens
    ? simulateExchange(indexed, params, plain, { ...params, k: 5, t: 9 })
    : simulateExchange(plain, { ...params, k: 5, t: 9 }, indexed, params);
  const learnedIndexed = indexedOpens ? result.learnedA : result.learnedB;
  const learnedPlain = indexedOpens ? result.learnedB : result.learnedA;
  const a = new Set(mine.map((k) => k.id));
  const b = new Set(theirs.map((k) => k.id));
  const diff = new Set([...a].filter((x) => !b.has(x)).concat([...b].filter((x) => !a.has(x))));
  assert.deepEqual([...learnedIndexed].sort(), [...diff].sort(), "the indexed side learns the symmetric difference");
  assert.deepEqual([...learnedPlain].sort(), [...diff].sort(), "and so does its peer");
  return result;
}

test("an indexed party reconciles with an in-memory one to the exact symmetric difference", () => {
  const base = keySet("base", 6000);
  // Each side lacks a different scatter, and each has a few of its own.
  const mine = base.filter((_, i) => i % 97 !== 3).concat(keySet("mine", 40, 2, 1000));
  const theirs = base.filter((_, i) => i % 89 !== 5).concat(keySet("theirs", 30, 4, 500));
  for (const opens of [true, false]) {
    for (const limit of [64, 512, 4096]) exchange(mine, theirs, opens, limit);
  }
  // Equal sets finish on the first fingerprint.
  const same = exchange(base, base, true, 64);
  assert.equal(same.learnedA.size, 0);
  assert.ok(same.flights <= 2);
  // One side empty: everything is learned.
  exchange([], base.slice(0, 500), false, 64);
  exchange(base.slice(0, 500), [], true, 64);
});

test("the DO store answers flights from its index, without reading the whole set", async () => {
  const { store } = freshStore();
  const key = await importIdKey(new Uint8Array(32).fill(31));
  const chain = await chainOf(key, 700);
  for (let i = 0; i < chain.length; i += 64) store.ingestBatch(chain.slice(i, i + 64), 1_000);
  const theirs = store.syncEntries().filter((_, i) => i % 50 !== 7);
  const indexed = new IndexedRangeParty(store.rangeIndex(), 64);
  let wholeReads = 0;
  const original = store.syncEntries.bind(store);
  store.syncEntries = () => {
    wholeReads += 1;
    return original();
  };
  const result = simulateExchange(new RangeParty(theirs), DEFAULT_RANGE_PARAMS, indexed, DEFAULT_RANGE_PARAMS);
  assert.equal(wholeReads, 0, "the session never lists the whole sync set");
  assert.equal(result.learnedA.size, 14);
  store.syncEntries = original;
});

// ----- slice 3: the asynchronous (D1) party ----------------------------

test("the asynchronous indexed party reconciles exactly, reading a few batches a flight", async () => {
  const base = keySet("async", 5000);
  const mine = base.filter((_, i) => i % 61 !== 2).concat(keySet("amine", 25, 2, 900));
  const theirs = base.filter((_, i) => i % 53 !== 9);
  const memory = memorySource(mine);
  let reads = 0;
  const party = new AsyncIndexedRangeParty(
    {
      async: true,
      rangeBuckets: async () => memory.rangeBuckets(),
      bucketKeysMany: async (pairs) => {
        reads += 1;
        return new Map(pairs.map((p) => [`${p.author}/${p.bucket}`, memory.bucketKeys(p.author, p.bucket)]));
      },
    },
    64,
  );
  const plain = new RangeParty(theirs);
  const params = DEFAULT_RANGE_PARAMS;
  const learnedPlain = new Set<string>();
  const learnedIndexed = new Set<string>();
  let msg = [plain.fullRange()];
  let flights = 0;
  let maxReads = 0;
  for (let plainNext = false; ; plainNext = !plainNext) {
    flights += 1;
    assert.ok(flights < 64, "reconciliation terminates");
    if (msg.every((e) => e.mode.t === "skip")) break;
    if (plainNext) {
      msg = plain.respond(msg, params, learnedPlain);
    } else {
      const before = reads;
      msg = await party.respond(msg, params, learnedIndexed);
      maxReads = Math.max(maxReads, reads - before);
    }
  }
  const a = new Set(mine.map((k) => k.id));
  const b = new Set(theirs.map((k) => k.id));
  const diff = [...a]
    .filter((x) => !b.has(x))
    .concat([...b].filter((x) => !a.has(x)))
    .sort();
  assert.deepEqual([...learnedIndexed].sort(), diff);
  assert.deepEqual([...learnedPlain].sort(), diff);
  assert.ok(maxReads <= 3, `a flight read ${maxReads} batches`);
});

test("the DO rebuild in SQL matches a recomputation with forks, waiting and superseded headers", async () => {
  const { sql, store } = freshStore();
  const a = await importIdKey(new Uint8Array(32).fill(41));
  const chain = await chainOf(a, 300);
  for (let i = 0; i < chain.length; i += 100) store.ingestBatch(chain.slice(i, i + 100), 1_000);
  const rivals = await Promise.all(
    ["p", "q", "r"].map((t) =>
      signEvent(a, { seq: 299, backlink: chain[298].idBytes, kind: "message", body: new TextEncoder().encode(t) }),
    ),
  );
  for (const r of rivals) store.ingestBatch([r], 1_000);
  store.ingestBatch([await signEvent(a, { seq: 500, backlink: new Uint8Array(32).fill(9), kind: "message" })], 1_000);
  sql.exec("DELETE FROM bridge_range_index_state");
  sql.exec("UPDATE bridge_range_buckets SET count = count + 3, fa = 7");
  store.rebuildRangeIndex();
  assert.deepEqual(store.checkRangeIndex(), []);
  assert.deepEqual(store.rangeBuckets(), computeRangeBuckets(store.syncEntries()));
});
