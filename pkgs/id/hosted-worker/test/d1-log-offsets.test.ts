// #22870 slice 1 for the D1 store: the same dense commit order as the
// Durable Object store, kept across the D1 rehome (design
// doc/2026-12-23T21-08-00Z_design_hosted_journal_fanout_cursors).

import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { BRIDGE_SCHEMA, BridgeStore } from "../src/bridge-store.ts";
import { D1_BRIDGE_SCHEMA, D1BridgeStore, type D1Binding, type D1BoundStatement } from "../src/d1-bridge-store.ts";
import { adoptLogOffsets, rehomeEventLog } from "../src/d1-rehome.ts";
import { importIdKey, type IdKey } from "../src/ed25519.ts";
import { signEvent, type SignedEvent } from "../src/event.ts";

function fakeD1(): { binding: D1Binding; db: DatabaseSync } {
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
    db,
    binding: {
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
    },
  };
}

async function d1Store(): Promise<{ store: D1BridgeStore; db: DatabaseSync }> {
  const { binding, db } = fakeD1();
  const store = new D1BridgeStore(binding);
  await store.ensureSchema();
  return { store, db };
}

function doStore(): BridgeStore {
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
  return new BridgeStore(sql as never);
}

const NOW = 1_000_000;

async function chainOf(key: IdKey, count: number, label = "m"): Promise<SignedEvent[]> {
  const events: SignedEvent[] = [];
  for (let seq = 0; seq < count; seq++) {
    events.push(
      await signEvent(key, {
        seq,
        backlink: seq === 0 ? null : events[seq - 1].idBytes,
        kind: "message",
        body: new TextEncoder().encode(`${label} ${seq}`),
      }),
    );
  }
  return events;
}

const shape = (rows: { offset: number; author: string; seq: number; kind: string }[]) =>
  rows.map((r) => [r.offset, r.author, r.seq, r.kind]);

/** Two authors interleaved, an out-of-order pair that waits, and a fork. */
async function mixedBatches(): Promise<SignedEvent[][]> {
  const a = await importIdKey(new Uint8Array(32).fill(81));
  const b = await importIdKey(new Uint8Array(32).fill(82));
  const [a0, a1, a2] = await chainOf(a, 3);
  const [b0, b1] = await chainOf(b, 2);
  const rival = await signEvent(b, {
    seq: 1,
    backlink: b0.idBytes,
    kind: "message",
    body: new TextEncoder().encode("rival"),
  });
  return [[b0, a0], [a2, a1], [b1], [rival]];
}

test("the D1 store numbers the log exactly as the Durable Object store does", async () => {
  const batches = await mixedBatches();
  const durable = doStore();
  const { store: d1 } = await d1Store();
  for (const [i, batch] of batches.entries()) {
    durable.ingestBatch(batch, NOW + i);
    await d1.ingestBatch(batch, NOW + i);
  }
  assert.equal(await d1.logOffsetsReady(), true);
  assert.equal(await d1.logHead(), durable.logHead());
  assert.deepEqual(shape(await d1.logOffsetsAfter(0)), shape(durable.logOffsetsAfter(0)));
  assert.deepEqual(
    (await d1.logOffsetsAfter(0)).map((r) => r.kind),
    ["event", "event", "event", "event", "event", "fork"],
  );
});

test("an existing D1 log is numbered by pages below the offsets new appends take", async () => {
  const a = await importIdKey(new Uint8Array(32).fill(83));
  const { store, db } = await d1Store();
  const events = await chainOf(a, 4);
  await store.ingestBatch(events.slice(0, 3), NOW);
  db.exec("DELETE FROM bridge_log_offsets");
  db.exec("DELETE FROM bridge_meta WHERE key LIKE 'log_offset%'");

  const reopened = new D1BridgeStore(fakeD1Wrap(db));
  assert.equal(await reopened.logOffsetsReady(), false);
  assert.equal(await reopened.backfillLogOffsets(2), false);
  assert.equal(await reopened.logHead(), 3);
  await reopened.ingestBatch(events.slice(3), NOW + 1);
  assert.equal(await reopened.logOffsetsReady(), true);
  assert.deepEqual(
    (await reopened.logOffsetsAfter(0)).map((r) => [r.offset, r.seq]),
    [
      [1, 0],
      [2, 1],
      [3, 2],
      [4, 3],
    ],
  );
});

test("an entry written without an offset after the backfill takes the next live one", async () => {
  const a = await importIdKey(new Uint8Array(32).fill(84));
  const { store, db } = await d1Store();
  const events = await chainOf(a, 2);
  await store.ingestBatch(events, NOW);
  // As if a writer without offsets (an older tenant script) had
  // appended seq 1 after the reservation.
  db.exec("DELETE FROM bridge_log_offsets WHERE seq = 1");
  const unnumbered = () => Number((db.prepare("SELECT n FROM bridge_unnumbered").get() as { n: unknown }).n);
  assert.equal(unnumbered(), 1, "the kept count sees the entry without an offset (#29940)");
  const fresh = new D1BridgeStore(fakeD1Wrap(db));
  assert.equal(await fresh.logOffsetsReady(), false);
  assert.equal(await fresh.backfillLogOffsets(), true);
  assert.equal(unnumbered(), 0);
  assert.deepEqual(
    (await fresh.logOffsetsAfter(0)).map((r) => [r.offset, r.seq]),
    [
      [1, 0],
      [3, 1],
    ],
  );
  assert.equal(await fresh.logHead(), 3);
});

test("the D1 rehome keeps the Durable Object's offsets, and D1 numbers on", async () => {
  const batches = await mixedBatches();
  const source = doStore();
  for (const [i, batch] of batches.entries()) source.ingestBatch(batch, NOW + i);
  const { store: target, db } = await d1Store();
  await rehomeEventLog(source, target, NOW + 10);
  assert.deepEqual(shape(await target.logOffsetsAfter(0)), shape(source.logOffsetsAfter(0)));
  // Replacing the offsets wholesale keeps the kept count exact (#29940).
  assert.equal(Number((db.prepare("SELECT n FROM bridge_unnumbered").get() as { n: unknown }).n), 0);
  assert.equal(await target.logHead(), source.logHead());
  assert.deepEqual(db.prepare("SELECT group_id FROM bridge_consumer_groups").all(), []);
  // Adoption again is harmless.
  assert.equal(await adoptLogOffsets(source, target), source.logOffsetsAfter(0).length);
  const c = await importIdKey(new Uint8Array(32).fill(85));
  const [c0] = await chainOf(c, 1);
  await target.ingestBatch([c0], NOW + 11);
  const last = (await target.logOffsetsAfter(source.logHead())).map((r) => [r.offset, r.author]);
  assert.deepEqual(last, [[source.logHead() + 1, c.publicHex]]);
});

/** A second D1BridgeStore over the same database, as a new isolate sees it. */
function fakeD1Wrap(db: DatabaseSync): D1Binding {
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

test("the D1 rehome copies consumer-group cursors without their leases", async () => {
  const batches = await mixedBatches();
  const sourceDb = new DatabaseSync(":memory:");
  const sql = {
    exec(query: string, ...params: unknown[]) {
      const stmt = sourceDb.prepare(query);
      if (/^\s*select/i.test(query)) {
        const rows = stmt.all(...(params as never[])) as Record<string, unknown>[];
        return { toArray: () => rows };
      }
      stmt.run(...(params as never[]));
      return { toArray: () => [] as Record<string, unknown>[] };
    },
  };
  for (const statement of BRIDGE_SCHEMA) sql.exec(statement);
  const source = new BridgeStore(sql as never);
  for (const [i, batch] of batches.entries()) source.ingestBatch(batch, NOW + i);
  sql.exec(
    `INSERT INTO bridge_consumer_groups (group_id, committed, lease_id, lease_holder, lease_until, lease_from, lease_to, created_ms, updated_ms)
     VALUES ('search', 3, 'l1', 'w1', ${NOW + 60_000}, 4, 5, ${NOW}, ${NOW}), ('meter', 0, NULL, NULL, NULL, NULL, NULL, ${NOW}, ${NOW})`,
  );
  const { store: target, db } = await d1Store();
  await rehomeEventLog(source, target, NOW + 10);
  assert.deepEqual(
    db
      .prepare("SELECT group_id, committed, lease_id FROM bridge_consumer_groups ORDER BY group_id")
      .all()
      .map((r) => ({ ...r })),
    [
      { group_id: "meter", committed: 0, lease_id: null },
      { group_id: "search", committed: 3, lease_id: null },
    ],
  );
});

test("the D1 canonical shape reads each author's chain in one query, not one per event", async () => {
  const a = await importIdKey(new Uint8Array(32).fill(86));
  const { binding } = fakeD1();
  let queries = 0;
  const counted: D1Binding = {
    prepare(query: string) {
      queries++;
      return binding.prepare(query);
    },
    batch: (statements) => binding.batch(statements),
  };
  const store = new D1BridgeStore(counted);
  await store.ensureSchema();
  const events = await chainOf(a, 40);
  await store.ingestBatch(events, NOW);
  queries = 0;
  const shape = await store.canonical();
  assert.equal(shape.applied[a.publicHex].length, 40);
  assert.equal(shape.applied[a.publicHex][39], events[39].id);
  assert.ok(queries < 12, `expected a bounded number of queries for canonical(), got ${queries}`);
});

test("a D1 pull queries only the authors with something past the caller's frontier", async () => {
  const { binding } = fakeD1();
  let queries = 0;
  const counted: D1Binding = {
    prepare(query: string) {
      queries++;
      return binding.prepare(query);
    },
    batch: (statements) => binding.batch(statements),
  };
  const store = new D1BridgeStore(counted);
  await store.ensureSchema();
  const keys = await Promise.all(Array.from({ length: 30 }, (_, i) => importIdKey(new Uint8Array(32).fill(100 + i))));
  const chains = await Promise.all(keys.map((k) => chainOf(k, 2)));
  await store.ingestBatch(chains.flat(), NOW);
  const positions = new Map(keys.map((k) => [k.publicHex, 2]));
  const behind = keys[7].publicHex;
  positions.set(behind, 1);
  queries = 0;
  const page = await store.eventsFrom(positions, 10);
  assert.deepEqual(
    page.events.map((e) => [e.author, e.seq]),
    [[behind, 1]],
  );
  assert.equal(page.more, false);
  assert.ok(queries <= 3, `expected a pull to skip caught-up authors, got ${queries} queries`);
  // A full page at one author's end still reports a later author's events.
  positions.set(keys[20].publicHex, 0);
  const sorted = [behind, keys[20].publicHex].sort();
  const full = await store.eventsFrom(positions, 1);
  assert.equal(full.events[0].author, sorted[0]);
  assert.equal(full.more, true);
});

test("a D1 log set up before the offset tables gains them on first use", async () => {
  const { binding, db } = fakeD1();
  // The schema a tenant rehomed before #22870 was created with.
  for (const statement of D1_BRIDGE_SCHEMA) {
    if (!statement.includes("bridge_log_offsets") && !statement.includes("bridge_consumer_groups")) db.exec(statement);
  }
  const a = await importIdKey(new Uint8Array(32).fill(87));
  // The UserDO opens the store per request without ensureSchema.
  const store = new D1BridgeStore(binding);
  const outcomes = await store.ingestBatch(await chainOf(a, 2), NOW);
  assert.deepEqual(
    outcomes.map((o) => o.kind),
    ["accepted", "accepted"],
  );
  assert.equal(await store.logHead(), 2);
  assert.equal(await new D1BridgeStore(binding).logOffsetsReady(), true);
});

test("the D1 stored-bytes meter is kept by triggers and always equals a full recount", async () => {
  const { binding, db } = fakeD1();
  const a = await importIdKey(new Uint8Array(32).fill(88));
  const b = await importIdKey(new Uint8Array(32).fill(89));
  // A database that already held events before the meter existed.
  for (const statement of D1_BRIDGE_SCHEMA) {
    if (!statement.includes("stored_bytes")) db.exec(statement);
  }
  const old = new D1BridgeStore(binding);
  const aChain = await chainOf(a, 4);
  await old.ingestBatch(aChain.slice(0, 2), NOW);
  db.exec("DELETE FROM bridge_meta WHERE key = 'stored_bytes'");
  for (const t of [
    "events_ins",
    "events_del",
    "proofs_ins",
    "proofs_del",
    "waiting_pre",
    "waiting_ins",
    "waiting_del",
  ]) {
    db.exec(`DROP TRIGGER IF EXISTS bridge_bytes_${t}`);
  }
  const store = new D1BridgeStore(fakeD1Wrap(db));
  await store.ensureSchema();
  assert.equal(await store.storedBytes(), await store.sumStoredBytes());

  // Waiting, release, a fork and expiry all move the meter.
  const bChain = await chainOf(b, 3);
  await store.ingestBatch([bChain[2], bChain[1]], NOW + 1);
  assert.equal(await store.storedBytes(), await store.sumStoredBytes());
  await store.ingestBatch([bChain[0], ...aChain.slice(2)], NOW + 2);
  const rival = await signEvent(a, {
    seq: 3,
    backlink: aChain[2].idBytes,
    kind: "message",
    body: new TextEncoder().encode("rival"),
  });
  await store.ingestBatch([rival], NOW + 3);
  assert.equal(await store.storedBytes(), await store.sumStoredBytes());
  const c = await importIdKey(new Uint8Array(32).fill(90));
  const cChain = await chainOf(c, 2);
  await store.ingestBatch([cChain[1]], NOW + 4);
  await store.expireWaiting(NOW + 4 + 8 * 24 * 3600 * 1000);
  assert.equal(await store.storedBytes(), await store.sumStoredBytes());
  assert.ok((await store.storedBytes()) > 0);
});

test("a D1 pull and a HELLO read no table of events in full", async () => {
  const { binding, db } = fakeD1();
  const seen: string[] = [];
  const watched: D1Binding = {
    prepare(query: string) {
      seen.push(query);
      return binding.prepare(query);
    },
    batch: (statements) => binding.batch(statements),
  };
  const store = new D1BridgeStore(watched);
  await store.ensureSchema();
  const keys = await Promise.all([91, 92, 93].map((f) => importIdKey(new Uint8Array(32).fill(f))));
  for (const k of keys) await store.ingestBatch(await chainOf(k, 3), NOW);
  seen.length = 0;
  await store.heads();
  await store.eventsFrom(new Map(keys.map((k) => [k.publicHex, 3])), 10);
  const scans = seen
    .filter((q) => /^\s*select/i.test(q))
    .flatMap((q) => {
      const plan = db.prepare(`EXPLAIN QUERY PLAN ${q}`).all(...new Array((q.match(/\?/g) ?? []).length).fill("")) as {
        detail: string;
      }[];
      return plan.map((p) => p.detail).filter((d) => /^SCAN (bridge_events|e)\b/.test(d));
    });
  assert.deepEqual(scans, []);
});

test("the D1 pull page matches the whole-set pull it replaced, page by page", async () => {
  const { store } = await d1Store();
  for (const [i, batch] of (await mixedBatches()).entries()) await store.ingestBatch(batch, NOW + i);
  const entries = await store.syncEntries();
  const authors = [...new Set(entries.map((e) => e.author))];
  for (const positions of [
    new Map<string, number>(),
    new Map([[authors[0], 1]]),
    new Map(authors.map((a) => [a, 2])),
  ]) {
    const all = entries
      .filter((e) => e.seq >= (positions.get(e.author) ?? 0))
      .sort((a, b) =>
        a.author < b.author ? -1 : a.author > b.author ? 1 : a.seq - b.seq || (a.id < b.id ? -1 : a.id > b.id ? 1 : 0),
      )
      .map((e) => e.id);
    for (let max = 1; max <= all.length + 1; max++) {
      const page = await store.eventsFrom(positions, max);
      assert.deepEqual(
        page.events.map((e) => e.id),
        all.slice(0, max),
      );
      assert.equal(page.more, all.length > max);
    }
  }
});

test("readiness is one row read once the log is numbered (#29940)", async () => {
  const a = await importIdKey(new Uint8Array(32).fill(86));
  const { store, db } = await d1Store();
  await store.ingestBatch(await chainOf(a, 3), NOW);
  const queries: string[] = [];
  const inner = fakeD1Wrap(db);
  const watching: typeof inner = {
    ...inner,
    prepare(query: string) {
      queries.push(query);
      return inner.prepare(query);
    },
  };
  const fresh = new D1BridgeStore(watching);
  await fresh.ensureSchema();
  queries.length = 0;
  assert.equal(await fresh.logOffsetsReady(), true);
  assert.equal(queries.length, 1);
  assert.match(queries[0], /bridge_unnumbered/);
  assert.doesNotMatch(queries[0], /COUNT/);
});
