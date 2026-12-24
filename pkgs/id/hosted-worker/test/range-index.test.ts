// The DO store's range index (#29782 slice 1): after any mix of
// in-order appends, out-of-order arrivals that wait and release,
// forks with superseded proof headers, waiting expiry and a rebuild,
// every bucket equals a recomputation over the sync set.

import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { BRIDGE_SCHEMA, BridgeStore, computeRangeBuckets, idWords } from "../src/bridge-store.ts";
import { importIdKey, type IdKey } from "../src/ed25519.ts";
import { signEvent, type SignedEvent } from "../src/event.ts";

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
