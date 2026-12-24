// #15538: rehoming a Durable Object tenant's event log into its D1
// database by replay, with verification (src/d1-rehome.ts).
//
// Oracle: the #15538 acceptance criterion — snapshot + delta replay
// with a signature check, refusing anything that does not verify,
// and the rehomed store serves identically: same heads, same fork
// state, same held bytes, same canonical shape.
import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { BRIDGE_SCHEMA, BridgeStore, computeRangeBuckets } from "../src/bridge-store.ts";
import { D1BridgeStore, type D1Binding, type D1BoundStatement } from "../src/d1-bridge-store.ts";
import { rehomeEventLog, RehomeError } from "../src/d1-rehome.ts";
import { exportSetsToWire, produceTwoSourceExport } from "../src/export.ts";
import { DRAIN_RETENTION_MS, DrainError, drainDueAt, drainRehomedEventLog } from "../src/d1-drain.ts";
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

function fakeD1Binding(): D1Binding {
  const db = new DatabaseSync(":memory:");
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
        return { results: db.prepare(query).all(...(values as never[])) as T[] };
      },
      async first<T extends Record<string, unknown>>() {
        return (db.prepare(query).get(...(values as never[])) as T | undefined) ?? null;
      },
    };
    return statement;
  };
  return {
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
}

const NOW = 3_000_000;
const text = (s: string) => new TextEncoder().encode(s);

function source() {
  const sql = fakeSql();
  for (const statement of BRIDGE_SCHEMA) sql.exec(statement);
  sql.exec("CREATE TABLE IF NOT EXISTS bridge_meta (key TEXT PRIMARY KEY, value TEXT NOT NULL)");
  return { sql, store: new BridgeStore(sql as never) };
}

async function target(): Promise<D1BridgeStore> {
  const d1 = new D1BridgeStore(fakeD1Binding());
  await d1.ensureSchema();
  return d1;
}

async function chainOf(key: IdKey, count: number): Promise<SignedEvent[]> {
  const events: SignedEvent[] = [];
  for (let seq = 0; seq < count; seq++) {
    events.push(
      await signEvent(key, {
        seq,
        backlink: seq === 0 ? null : events[seq - 1].idBytes,
        kind: "message",
        body: text(`body ${seq}`),
      }),
    );
  }
  return events;
}

/** A source with plain chains, a three-rival fork with a stored
 * successor, a held rival, and waiting events on a missing dep. */
async function richSource() {
  const src = source();
  const alice = await importIdKey(new Uint8Array(32).fill(71));
  const bob = await importIdKey(new Uint8Array(32).fill(72));
  const carol = await importIdKey(new Uint8Array(32).fill(73));
  const dave = await importIdKey(new Uint8Array(32).fill(74));
  const aliceChain = await chainOf(alice, 4);
  src.store.ingestBatch(aliceChain, NOW);
  const [b0] = await chainOf(bob, 1);
  const rivals = await Promise.all(
    ["x", "y", "z"].map((b) => signEvent(bob, { seq: 1, backlink: b0.idBytes, kind: "message", body: text(b) })),
  );
  const b2 = await signEvent(bob, { seq: 2, backlink: rivals[0].idBytes, kind: "message" });
  src.store.ingestBatch([b0, rivals[0], b2], NOW);
  src.store.ingestBatch([rivals[1]], NOW);
  src.store.ingestBatch([rivals[2]], NOW);
  const [c0] = await chainOf(carol, 1);
  const missing = new Uint8Array(32).fill(97);
  const c1held = await signEvent(carol, { seq: 1, backlink: c0.idBytes, kind: "message", after: [missing] });
  src.store.ingestBatch([c0, c1held], NOW);
  const c1 = await signEvent(carol, { seq: 1, backlink: c0.idBytes, kind: "message", body: text("c") });
  src.store.ingestBatch([c1], NOW);
  const daveChain = await chainOf(dave, 3);
  src.store.ingestBatch([daveChain[2], daveChain[1]], NOW);
  const waitingOnDep = await signEvent(alice, {
    seq: 4,
    backlink: aliceChain[3].idBytes,
    kind: "message",
    after: [missing],
  });
  src.store.ingestBatch([waitingOnDep], NOW);
  return { ...src, keys: { alice, bob, carol, dave }, daveChain };
}

test("rehome replays the whole event log and serves identically", async () => {
  const src = await richSource();
  const shape = src.store.canonical();
  assert.ok(shape.proofs.length >= 2, "the source carries fork proofs");
  assert.ok(shape.waiting.length >= 2, "and waiting events");
  const d1 = await target();
  const report = await rehomeEventLog(src.store, d1, NOW + 1, { batchSize: 3 });
  assert.equal(report.delta, 0);
  assert.equal(report.snapshot, src.store.syncEntries().length);
  assert.equal(report.authors, 4);
  assert.deepEqual(await d1.canonical(), shape);
  assert.equal(await d1.storedBytes(), src.store.storedBytes(), "the D1 plane meters the same bytes");
  assert.deepEqual(await d1.heads(), src.store.heads());
  assert.deepEqual(await d1.conflictReports(), src.store.conflictReports());
  for (const entry of src.store.syncEntries()) {
    assert.deepEqual((await d1.heldEvent(entry.id))?.bytes, src.store.heldEvent(entry.id)?.bytes);
  }
  // Nothing was written to the source.
  assert.deepEqual(src.store.canonical(), shape);
  // The rehomed log keeps deciding the same way: the missing tail
  // of a waiting chain releases it on both sides.
  const [d0] = src.daveChain;
  const a = src.store.ingestBatch([d0], NOW + 2);
  const b = await d1.ingestBatch([d0], NOW + 2);
  assert.deepEqual(b, a);
  assert.deepEqual(await d1.canonical(), src.store.canonical());
  // The rehome target's range index is exact and is the source's
  // (#29782): the target was set up empty and the import filled the
  // index by trigger.
  const index = await d1.rangeIndex();
  const buckets = await index.rangeBuckets();
  assert.deepEqual(buckets, computeRangeBuckets(await d1.syncEntries()));
  assert.deepEqual(buckets, src.store.rangeIndex().rangeBuckets());
});

test("rehome replays the delta the source took during the snapshot", async () => {
  const src = await richSource();
  const erin = await importIdKey(new Uint8Array(32).fill(75));
  const late = await chainOf(erin, 2);
  const d1 = await target();
  const report = await rehomeEventLog(src.store, d1, NOW + 1, {
    beforeDelta: () => void src.store.ingestBatch(late, NOW + 1),
  });
  assert.equal(report.delta, 2);
  assert.deepEqual(await d1.canonical(), src.store.canonical());
  assert.equal((await d1.chainHead(erin.publicHex)).next_seq, 2);
});

test("rehome refuses a target that already holds events", async () => {
  const src = await richSource();
  const d1 = await target();
  const stray = await importIdKey(new Uint8Array(32).fill(76));
  await d1.ingestBatch(await chainOf(stray, 1), NOW);
  await assert.rejects(
    () => rehomeEventLog(src.store, d1, NOW + 1),
    (e: unknown) => e instanceof RehomeError && e.code === "rehome_target_not_empty",
  );
});

test("rehome refuses an event that no longer verifies, before writing anything", async () => {
  const src = await richSource();
  const [row] = src.sql.exec("SELECT id, bytes FROM bridge_events ORDER BY author, seq LIMIT 1").toArray();
  const bytes = new Uint8Array(row.bytes as Uint8Array);
  bytes[bytes.length - 1] ^= 0xff;
  src.sql.exec("UPDATE bridge_events SET bytes = ? WHERE id = ?", bytes, row.id);
  const d1 = await target();
  await assert.rejects(
    () => rehomeEventLog(src.store, d1, NOW + 1),
    (e: unknown) => e instanceof RehomeError && e.code === "rehome_bad_signature",
  );
  assert.deepEqual(await d1.syncEntries(), []);
});

test("rehome refuses when the replayed log does not match the source", async () => {
  const src = await richSource();
  const d1 = await target();
  const stray = await importIdKey(new Uint8Array(32).fill(77));
  const strayChain = await chainOf(stray, 1);
  await assert.rejects(
    () =>
      rehomeEventLog(src.store, d1, NOW + 1, {
        // Something other than the replay wrote to the target.
        beforeDelta: async () => void (await d1.ingestBatch(strayChain, NOW + 1)),
      }),
    (e: unknown) => e instanceof RehomeError && e.code === "rehome_mismatch",
  );
});

// #15538: "drain the DO's event tables after one retention interval"
// (src/d1-drain.ts). The drain runs only once the registry records
// the log as D1-resident, the interval has passed, and D1 holds every
// event the DO would drop.
const FLIPPED_AT = new Date(NOW).toISOString();
const D1_RESIDENT = { eventLog: "d1" as const, rehomedAt: FLIPPED_AT };

test("the drain empties the DO's event tables one retention interval after the flip", async () => {
  const src = await richSource();
  src.store.metaSet("nonce:abc", "1");
  const d1 = await target();
  await rehomeEventLog(src.store, d1, NOW + 1);
  const moved = await d1.canonical();
  const before = src.store.canonical();
  const storedCount = Number(src.sql.exec("SELECT COUNT(*) AS n FROM bridge_events").toArray()[0].n);
  assert.equal(drainDueAt(FLIPPED_AT), NOW + DRAIN_RETENTION_MS);
  assert.equal(DRAIN_RETENTION_MS, 30 * 24 * 60 * 60 * 1000, "the #5869 retention floor");

  const report = await drainRehomedEventLog(src.store, d1, D1_RESIDENT, NOW + DRAIN_RETENTION_MS);
  assert.equal(report.events, storedCount);
  assert.equal(report.waiting, before.waiting.length);
  assert.ok(report.proofHeaders > 0);
  assert.deepEqual(src.store.syncEntries(), [], "the DO holds no events");
  assert.deepEqual(src.store.heads(), []);
  assert.deepEqual(src.store.conflictReports(), []);
  assert.equal(src.store.waitingCount(), 0);
  assert.equal(src.store.metaGet("nonce:abc"), "1", "the session legs' rows stay");
  assert.deepEqual(await d1.canonical(), moved, "D1 is untouched by the drain");
});

test("the drain refuses a log the registry does not record as D1-resident, or before the interval", async () => {
  const src = await richSource();
  const d1 = await target();
  await rehomeEventLog(src.store, d1, NOW + 1);
  const shape = src.store.canonical();
  const due = NOW + DRAIN_RETENTION_MS;
  const cases: [Parameters<typeof drainRehomedEventLog>[2], number, string][] = [
    [null, due, "drain_not_rehomed"],
    [{ eventLog: "do", rehomedAt: null }, due, "drain_not_rehomed"],
    [{ eventLog: "d1", rehomedAt: null }, due, "drain_not_rehomed"],
    [{ eventLog: "d1", rehomedAt: "not a time" }, due, "drain_not_rehomed"],
    [D1_RESIDENT, due - 1, "drain_too_early"],
  ];
  for (const [residency, now, code] of cases) {
    await assert.rejects(
      () => drainRehomedEventLog(src.store, d1, residency, now),
      (e: unknown) => e instanceof DrainError && e.code === code,
    );
  }
  assert.deepEqual(src.store.canonical(), shape, "no refused drain touched the DO");
});

test("the drain refuses when the DO holds an event D1 lacks", async () => {
  const src = await richSource();
  const d1 = await target();
  await rehomeEventLog(src.store, d1, NOW + 1);
  const erin = await importIdKey(new Uint8Array(32).fill(77));
  src.store.ingestBatch(await chainOf(erin, 1), NOW + 2);
  const shape = src.store.canonical();
  await assert.rejects(
    () => drainRehomedEventLog(src.store, d1, D1_RESIDENT, NOW + DRAIN_RETENTION_MS),
    (e: unknown) => e instanceof DrainError && e.code === "drain_target_missing",
  );
  assert.deepEqual(src.store.canonical(), shape);
});

// #15538: "Make export two-source: events from tenant D1, KV/meta from
// the DO, both watermarks stamped." After a rehome the D1 store is the
// event source, and it yields exactly the sets the DO would have.
test("after a rehome, export reads its events from D1 and stamps both watermarks", async () => {
  const src = await richSource();
  const d1 = await target();
  await rehomeEventLog(src.store, d1, NOW + 1);
  const noBlobs = async () => null;
  const fromDo = await produceTwoSourceExport(
    { residency: "do", appliedEvents: () => src.store.appliedEvents() },
    7,
    [],
    noBlobs,
  );
  const fromD1 = await produceTwoSourceExport(
    { residency: "d1", appliedEvents: () => d1.appliedEvents() },
    7,
    [],
    noBlobs,
  );
  const { watermarks: doMarks, ...doSets } = fromDo;
  const { watermarks: d1Marks, ...d1Sets } = fromD1;
  assert.deepEqual(exportSetsToWire(d1Sets), exportSetsToWire(doSets), "the same sets from either store");
  assert.ok(d1Sets.object_count > 0);
  assert.deepEqual(d1Marks, { events: { residency: "d1", watermark: d1Sets.object_count }, state: 7 });
  assert.deepEqual(doMarks.events, { residency: "do", watermark: doSets.object_count });

  // The DO drained after the interval still exports completely: the
  // events come from D1, and the DO keeps no copy to fall back on.
  await drainRehomedEventLog(src.store, d1, D1_RESIDENT, NOW + DRAIN_RETENTION_MS);
  const afterDrain = await produceTwoSourceExport(
    { residency: "d1", appliedEvents: () => d1.appliedEvents() },
    8,
    [],
    noBlobs,
  );
  assert.equal(afterDrain.objects_digest, d1Sets.objects_digest);
  assert.deepEqual(src.store.appliedEvents(), []);

  await assert.rejects(
    () => produceTwoSourceExport({ residency: "d1", appliedEvents: () => d1.appliedEvents() }, -1, [], noBlobs),
    /state watermark/,
  );
});

test("drainDueAt and drainRehomedEventLog reject negative or non-finite retention and clock inputs", async () => {
  assert.equal(drainDueAt(FLIPPED_AT, -1), null);
  assert.equal(drainDueAt(FLIPPED_AT, Number.NaN), null);
  assert.equal(drainDueAt(FLIPPED_AT, Number.POSITIVE_INFINITY), null);

  const src = await richSource();
  const d1 = await target();
  await rehomeEventLog(src.store, d1, NOW + 1);
  const shape = src.store.canonical();

  await assert.rejects(
    () => drainRehomedEventLog(src.store, d1, D1_RESIDENT, Number.NaN),
    (e: unknown) => e instanceof DrainError && e.code === "drain_too_early",
  );
  await assert.rejects(
    () => drainRehomedEventLog(src.store, d1, D1_RESIDENT, NOW + DRAIN_RETENTION_MS, -1),
    (e: unknown) => e instanceof DrainError && e.code === "drain_not_rehomed",
  );
  assert.deepEqual(src.store.canonical(), shape, "refused drain must leave the DO untouched");
});

test("drainRehomedEventLog skips remote D1 syncEntries read when the DO event log is already empty", async () => {
  const src = await richSource();
  const d1 = await target();
  await rehomeEventLog(src.store, d1, NOW + 1);
  await drainRehomedEventLog(src.store, d1, D1_RESIDENT, NOW + DRAIN_RETENTION_MS);

  let d1Reads = 0;
  const guardedTarget = {
    async syncEntries() {
      d1Reads++;
      throw new Error("should not query D1 when DO has no events to drain");
    },
  } as unknown as Parameters<typeof drainRehomedEventLog>[1];

  const second = await drainRehomedEventLog(
    src.store,
    guardedTarget,
    D1_RESIDENT,
    NOW + DRAIN_RETENTION_MS + 1,
  );
  assert.equal(d1Reads, 0);
  assert.deepEqual(second, { events: 0, proofHeaders: 0, waiting: 0 });
});

test("rehomeEventLog rejects non-positive or non-integer batchSize and verifyConcurrency before touching target", async () => {
  const src = await richSource();
  const d1 = await target();
  for (const bad of [0, -1, 1.5, Number.NaN, Number.POSITIVE_INFINITY]) {
    await assert.rejects(() => rehomeEventLog(src.store, d1, NOW + 1, { batchSize: bad }), RangeError);
    await assert.rejects(() => rehomeEventLog(src.store, d1, NOW + 1, { verifyConcurrency: bad }), RangeError);
  }
  assert.equal((await d1.syncEntries()).length, 0);
});

test("rehomeEventLog produces identical state with bounded concurrent verification", async () => {
  const src = await richSource();
  const shape = src.store.canonical();
  const d1Concurrent = await target();
  const report = await rehomeEventLog(src.store, d1Concurrent, NOW + 1, {
    batchSize: 4,
    verifyConcurrency: 4,
  });
  assert.equal(report.snapshot, src.store.syncEntries().length);
  assert.equal(report.delta, 0);
  assert.equal(report.authors, 4);
  assert.deepEqual(await d1Concurrent.canonical(), shape);
});

test("drainDueAt and drainRehomedEventLog reject retention intervals that overflow Date range", async () => {
  assert.equal(drainDueAt(FLIPPED_AT, Number.MAX_VALUE), null);
  assert.equal(drainDueAt(FLIPPED_AT, 8_640_000_000_000_001), null);

  const src = await richSource();
  const d1 = await target();
  await rehomeEventLog(src.store, d1, NOW + 1);
  const shape = src.store.canonical();

  await assert.rejects(
    () => drainRehomedEventLog(src.store, d1, D1_RESIDENT, NOW + DRAIN_RETENTION_MS, Number.MAX_VALUE),
    (e: unknown) => e instanceof DrainError && e.code === "drain_not_rehomed",
  );
  assert.deepEqual(src.store.canonical(), shape, "overflowed retention must fail closed without touching the DO");
});

test("drainRehomedEventLog counts multiple missing DO events without dropping them", async () => {
  const src = await richSource();
  const d1 = await target();
  await rehomeEventLog(src.store, d1, NOW + 1);
  const frank = await importIdKey(new Uint8Array(32).fill(78));
  src.store.ingestBatch(await chainOf(frank, 3), NOW + 2);
  const shape = src.store.canonical();

  await assert.rejects(
    () => drainRehomedEventLog(src.store, d1, D1_RESIDENT, NOW + DRAIN_RETENTION_MS),
    (e: unknown) => e instanceof DrainError && e.code === "drain_target_missing" && /lacks 3 event\(s\)/.test(e.message),
  );
  assert.deepEqual(src.store.canonical(), shape);
});
