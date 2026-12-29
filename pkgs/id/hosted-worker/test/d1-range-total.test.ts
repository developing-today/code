// The D1 store's kept range total and span reads (#31321).
//
// Oracles: the kept row equals the fold of the bucket table; an
// in-sync open reads no bucket; and a reconciliation through the D1
// index learns exactly the symmetric difference, with the same flights
// as one that reads every bucket.

import assert from "node:assert/strict";
import { test } from "node:test";
import { DatabaseSync } from "node:sqlite";
import type { RangeBucket } from "../src/bridge-store.ts";
import { D1BridgeStore, type D1Binding, type D1BoundStatement } from "../src/d1-bridge-store.ts";
import { importIdKey, type IdKey } from "../src/ed25519.ts";
import { signEvent, type SignedEvent } from "../src/event.ts";
import { allSkip, DEFAULT_RANGE_PARAMS, type RangeEntry, RangeParty } from "../src/range.ts";
import { AsyncIndexedRangeParty, type AsyncRangeIndexSource } from "../src/range-index.ts";

const NOW = 2_000_000;

function fakeD1(): { binding: D1Binding; bucketQueries: () => number } {
  const db = new DatabaseSync(":memory:");
  let bucketQueries = 0;
  const prepare = (query: string): D1BoundStatement => {
    let values: unknown[] = [];
    const statement: D1BoundStatement = {
      bind(...bound: Array<string | number | null | Uint8Array | ArrayBuffer>) {
        values = bound;
        return statement;
      },
      async run() {
        db.prepare(query).run(...(values as never[]));
      },
      async all<T extends Record<string, unknown>>() {
        if (/^\s*SELECT author, bucket, count/.test(query)) bucketQueries++;
        return { results: db.prepare(query).all(...(values as never[])) as T[] };
      },
      async first<T extends Record<string, unknown>>() {
        return (db.prepare(query).get(...(values as never[])) as T | undefined) ?? null;
      },
    };
    return statement;
  };
  const binding: D1Binding = {
    prepare,
    async batch<T>(statements: D1BoundStatement[]) {
      db.exec("BEGIN");
      try {
        for (const statement of statements) await statement.run();
        db.exec("COMMIT");
      } catch (error) {
        db.exec("ROLLBACK");
        throw error;
      }
      return [] as T[];
    },
  };
  return { binding, bucketQueries: () => bucketQueries };
}

function fold(buckets: readonly RangeBucket[]) {
  const fp = [0, 0, 0, 0];
  let count = 0;
  for (const b of buckets) {
    count += b.count;
    for (let i = 0; i < 4; i++) fp[i] = (fp[i] ^ b.fp[i]) >>> 0;
  }
  return { count, fp };
}

async function event(key: IdKey, seq: number, backlink: SignedEvent | null, body: string) {
  return signEvent(key, {
    seq,
    backlink: backlink?.idBytes ?? null,
    kind: "message",
    body: new TextEncoder().encode(body),
  });
}

async function chain(key: IdKey, count: number, tag: string): Promise<SignedEvent[]> {
  const out: SignedEvent[] = [];
  for (let seq = 0; seq < count; seq++) out.push(await event(key, seq, out[seq - 1] ?? null, `${tag}-${seq}`));
  return out;
}

async function populated() {
  const d1 = fakeD1();
  const store = new D1BridgeStore(d1.binding);
  await store.ensureSchema();
  for (const n of [81, 82, 83, 84]) {
    await store.ingestBatch(await chain(await importIdKey(new Uint8Array(32).fill(n)), 4, `c${n}`), NOW);
  }
  const late = await importIdKey(new Uint8Array(32).fill(85));
  const [l0, l1, l2] = await chain(late, 3, "late");
  await store.ingestBatch([l0!, l2!], NOW);
  await store.ingestBatch([l1!], NOW);
  const forker = await importIdKey(new Uint8Array(32).fill(86));
  const f0 = await event(forker, 0, null, "f0");
  await store.ingestBatch([f0, await event(forker, 1, f0, "a"), await event(forker, 1, f0, "b")], NOW);
  return { store, d1 };
}

test("the D1 store's kept total follows its buckets and seeds when missing", async () => {
  const { store } = await populated();
  assert.deepEqual(await store.rangeTotal(), fold(await store.rangeBuckets()));
  assert.ok((await store.rangeTotal()).count > 0);
  await store.rebuildRangeIndex();
  assert.deepEqual(await store.rangeTotal(), fold(await store.rangeBuckets()));
});

async function reconcile(party: AsyncIndexedRangeParty, peer: RangeParty) {
  const learnedStore = new Set<string>();
  const learnedPeer = new Set<string>();
  const flights: RangeEntry[][] = [];
  let msg: RangeEntry[] = [peer.fullRange()];
  for (let n = 0; n < 64; n++) {
    const reply = await party.respond(msg, DEFAULT_RANGE_PARAMS, learnedStore);
    flights.push(reply);
    if (allSkip(reply)) return { learnedStore, learnedPeer, flights };
    msg = peer.respond(reply, DEFAULT_RANGE_PARAMS, learnedPeer);
    flights.push(msg);
    if (allSkip(msg)) return { learnedStore, learnedPeer, flights };
  }
  throw new Error("did not settle");
}

test("an in-sync open reads no bucket, and a peer that is behind reconciles exactly", async () => {
  const { store, d1 } = await populated();
  const index = await store.rangeIndex();
  const entries = await store.syncEntries();
  const before = d1.bucketQueries();
  const inSync = await reconcile(new AsyncIndexedRangeParty(index), new RangeParty(entries));
  assert.equal(d1.bucketQueries(), before, "an in-sync open read buckets");
  assert.equal(inSync.learnedStore.size + inSync.learnedPeer.size, 0);

  // The peer lacks one author's chain and holds two ids the store lacks.
  const lacking = entries[0]!.author;
  const extra = await chain(await importIdKey(new Uint8Array(32).fill(87)), 2, "extra");
  const peerKeys = [
    ...entries.filter((k) => k.author !== lacking),
    ...extra.map((e) => ({ author: e.authorHex, seq: e.seq, id: e.id })),
  ];
  const plain: AsyncRangeIndexSource = {
    async: true,
    rangeBuckets: () => index.rangeBuckets(),
    bucketKeysMany: (pairs) => index.bucketKeysMany(pairs),
  };
  const full = await reconcile(new AsyncIndexedRangeParty(index), new RangeParty(peerKeys));
  const ref = await reconcile(new AsyncIndexedRangeParty(plain), new RangeParty(peerKeys));
  assert.deepEqual(full.flights, ref.flights);
  // Either side may learn an id it differs on, in either direction:
  // together they learn exactly the symmetric difference.
  const learned = new Set([...full.learnedStore, ...full.learnedPeer]);
  const want = [...entries.filter((k) => k.author === lacking).map((k) => k.id), ...extra.map((e) => e.id)];
  assert.deepEqual([...learned].sort(), want.sort());
});
