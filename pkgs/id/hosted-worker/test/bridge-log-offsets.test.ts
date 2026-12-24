// #22870 slice 1: the bridge log's dense commit order for fan-out
// readers (design doc/2026-12-23T21-08-00Z_design_hosted_journal_
// fanout_cursors).

import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { BRIDGE_SCHEMA, BridgeStore, type LogOffset } from "../src/bridge-store.ts";
import { importIdKey, type IdKey } from "../src/ed25519.ts";
import { signEvent, type SignedEvent } from "../src/event.ts";
import { readMigratedTables, writeMigratedTables } from "../src/migration-snapshot.ts";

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

type Sql = ReturnType<typeof fakeSql>;

function open(sql: Sql): BridgeStore {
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

const brief = (rows: LogOffset[]) => rows.map((r) => `${r.offset}:${r.author.slice(0, 4)}:${r.seq}:${r.kind}`);

test("offsets are dense and follow commit order across authors", async () => {
  const a = await importIdKey(new Uint8Array(32).fill(61));
  const b = await importIdKey(new Uint8Array(32).fill(62));
  const store = open(fakeSql());
  const [a0, a1] = await chainOf(a, 2);
  const [b0, b1] = await chainOf(b, 2);
  store.ingestBatch([a0, b0], NOW);
  store.ingestBatch([b1, a1], NOW + 1);
  assert.equal(store.logOffsetsReady(), true);
  assert.equal(store.logHead(), 4);
  const rows = store.logOffsetsAfter(0);
  assert.deepEqual(
    rows.map((r) => [r.offset, r.author, r.seq, r.kind]),
    [
      [1, a.publicHex, 0, "event"],
      [2, b.publicHex, 0, "event"],
      [3, b.publicHex, 1, "event"],
      [4, a.publicHex, 1, "event"],
    ],
  );
  assert.deepEqual(
    store.logOffsetsAfter(2, 1).map((r) => r.offset),
    [3],
  );
});

test("a fresh store reserves nothing and is ready after its first batch", async () => {
  const store = open(fakeSql());
  assert.equal(store.logOffsetsReady(), false);
  store.ingestBatch([], NOW);
  assert.equal(store.logOffsetsReady(), true);
  assert.equal(store.logHead(), 0);
});

test("a duplicate takes no offset", async () => {
  const a = await importIdKey(new Uint8Array(32).fill(63));
  const store = open(fakeSql());
  const [a0] = await chainOf(a, 1);
  store.ingestBatch([a0], NOW);
  store.ingestBatch([a0], NOW + 1);
  assert.equal(store.logHead(), 1);
  assert.equal(store.logOffsetsAfter(0).length, 1);
});

test("a waiting event takes its offset when it is released, in release order", async () => {
  const a = await importIdKey(new Uint8Array(32).fill(64));
  const store = open(fakeSql());
  const [e0, e1, e2] = await chainOf(a, 3);
  store.ingestBatch([e2, e1], NOW);
  assert.equal(store.logHead(), 0);
  store.ingestBatch([e0], NOW + 1);
  assert.deepEqual(
    store.logOffsetsAfter(0).map((r) => [r.offset, r.seq]),
    [
      [1, 0],
      [2, 1],
      [3, 2],
    ],
  );
});

test("a fork takes one fork offset, and a replacing pair takes none", async () => {
  const a = await importIdKey(new Uint8Array(32).fill(65));
  const store = open(fakeSql());
  const [e0] = await chainOf(a, 1);
  const rival = (body: string) =>
    signEvent(a, { seq: 1, backlink: e0.idBytes, kind: "message", body: new TextEncoder().encode(body) });
  const [x1, y1, z1] = [await rival("x"), await rival("y"), await rival("z")];
  store.ingestBatch([e0, x1], NOW);
  assert.equal(store.ingestBatch([y1], NOW + 1)[0].kind, "fork");
  store.ingestBatch([z1], NOW + 2);
  assert.deepEqual(
    store.logOffsetsAfter(0).map((r) => [r.offset, r.seq, r.kind]),
    [
      [1, 0, "event"],
      [2, 1, "event"],
      [3, 1, "fork"],
    ],
  );
  assert.equal(store.logHead(), 3);
});

test("an existing log is numbered by pages below the offsets new appends take", async () => {
  const a = await importIdKey(new Uint8Array(32).fill(66));
  const b = await importIdKey(new Uint8Array(32).fill(67));
  const sql = fakeSql();
  const store = open(sql);
  const events = [...(await chainOf(a, 3)), ...(await chainOf(b, 2))];
  store.ingestBatch(events, NOW);
  // Make it a log written before offsets existed.
  sql.exec("DELETE FROM bridge_log_offsets");
  sql.exec("DELETE FROM bridge_meta WHERE key LIKE 'log_offset%'");

  const reopened = open(sql);
  assert.equal(reopened.logOffsetsReady(), false);
  assert.equal(reopened.logHead(), 0);
  // The first page reserves 1..5 for the old entries.
  assert.deepEqual(reopened.backfillLogOffsets(2), { numbered: 2, done: false });
  assert.equal(reopened.logHead(), 5);
  assert.equal(reopened.logOffsetsReady(), false);
  // An append during the backfill numbers after the reserved range.
  const [a3] = (await chainOf(a, 4)).slice(3);
  // ingestBatch backfills one more page before its own append.
  reopened.ingestBatch([a3], NOW + 1);
  assert.equal(reopened.logOffsetsReady(), true);
  const [lo, hi] = a.publicHex < b.publicHex ? ["a", "b"] : ["b", "a"];
  const keyOf: Record<string, string> = { a: a.publicHex.slice(0, 4), b: b.publicHex.slice(0, 4) };
  const old = [
    ...(lo === "a" ? [0, 1, 2].map((s) => `${keyOf.a}:${s}`) : [0, 1].map((s) => `${keyOf.b}:${s}`)),
    ...(hi === "a" ? [0, 1, 2].map((s) => `${keyOf.a}:${s}`) : [0, 1].map((s) => `${keyOf.b}:${s}`)),
  ];
  assert.deepEqual(brief(reopened.logOffsetsAfter(0)), [
    ...old.map((p, i) => `${i + 1}:${p}:event`),
    `6:${keyOf.a}:3:event`,
  ]);
  assert.equal(reopened.logHead(), 6);
});

test("a reopened store keeps its offsets and its counter", async () => {
  const a = await importIdKey(new Uint8Array(32).fill(68));
  const sql = fakeSql();
  const store = open(sql);
  const events = await chainOf(a, 3);
  store.ingestBatch(events.slice(0, 2), NOW);
  const reopened = open(sql);
  reopened.ingestBatch(events.slice(2), NOW + 1);
  assert.deepEqual(
    reopened.logOffsetsAfter(0).map((r) => [r.offset, r.seq]),
    [
      [1, 0],
      [2, 1],
      [3, 2],
    ],
  );
});

test("the drain clears the offsets with the log", async () => {
  const a = await importIdKey(new Uint8Array(32).fill(69));
  const sql = fakeSql();
  const store = open(sql);
  store.ingestBatch(await chainOf(a, 2), NOW);
  store.drainEventLog();
  assert.equal(store.logOffsetsAfter(0).length, 0);
  assert.equal(store.logOffsetsReady(), false);
  assert.equal(store.logHead(), 0);
  const reopened = open(sql);
  reopened.ingestBatch((await chainOf(a, 1, "again")).slice(0, 1), NOW + 1);
  assert.equal(reopened.logOffsetsReady(), true);
  assert.equal(reopened.logHead(), 1);
});

test("a Durable Object migration carries the offsets, and the target numbers on", async () => {
  const a = await importIdKey(new Uint8Array(32).fill(70));
  const events = await chainOf(a, 3);
  const sourceSql = fakeSql();
  sourceSql.exec("CREATE TABLE kv (k TEXT PRIMARY KEY, v BLOB)");
  sourceSql.exec("CREATE TABLE blobs (hash TEXT PRIMARY KEY, size INTEGER)");
  const source = open(sourceSql);
  source.ingestBatch(events.slice(0, 2), NOW);
  const tables = readMigratedTables(sourceSql as never);
  assert.equal(tables.bridge_log_offsets.length, 2);

  const targetSql = fakeSql();
  targetSql.exec("CREATE TABLE kv (k TEXT PRIMARY KEY, v BLOB)");
  targetSql.exec("CREATE TABLE blobs (hash TEXT PRIMARY KEY, size INTEGER)");
  for (const statement of BRIDGE_SCHEMA) targetSql.exec(statement);
  writeMigratedTables(targetSql as never, tables);
  const target = new BridgeStore(targetSql as never);
  assert.equal(target.logOffsetsReady(), true);
  target.ingestBatch(events.slice(2), NOW + 1);
  assert.deepEqual(
    target.logOffsetsAfter(0).map((r) => [r.offset, r.seq]),
    [
      [1, 0],
      [2, 1],
      [3, 2],
    ],
  );
});

test("an append reads only the rows past the chain's run, not the whole chain", async () => {
  const a = await importIdKey(new Uint8Array(32).fill(71));
  const sql = fakeSql();
  let rowsRead = 0;
  const counted = {
    exec(query: string, ...params: unknown[]) {
      const res = sql.exec(query, ...params);
      if (/FROM bridge_events WHERE author/.test(query)) rowsRead += res.toArray().length;
      return res;
    },
  };
  const store = open(counted as never);
  const events = await chainOf(a, 60);
  store.ingestBatch(events.slice(0, 59), NOW);
  rowsRead = 0;
  store.ingestBatch([events[59]], NOW + 1);
  assert.ok(rowsRead <= 3, `expected a bounded read for one append, got ${rowsRead} rows`);
  assert.equal(store.chainOf(a.publicHex).next_seq, 60);
  assert.equal(store.chainOf(a.publicHex).head, events[59].id);
});

test("a fork below the head freezes the chain with the right head", async () => {
  const a = await importIdKey(new Uint8Array(32).fill(72));
  const store = open(fakeSql());
  const events = await chainOf(a, 4);
  store.ingestBatch(events, NOW);
  const rival = await signEvent(a, {
    seq: 1,
    backlink: events[0].idBytes,
    kind: "message",
    body: new TextEncoder().encode("rival"),
  });
  assert.equal(store.ingestBatch([rival], NOW + 1)[0].kind, "fork");
  const chain = store.chainOf(a.publicHex);
  assert.deepEqual([chain.next_seq, chain.head, chain.frozen], [1, events[0].id, true]);
});

test("the Durable Object pull page matches the whole-set pull it replaced, page by page", async () => {
  const store = open(fakeSql());
  const keys = await Promise.all([73, 74, 75].map((f) => importIdKey(new Uint8Array(32).fill(f))));
  const [x, y, z] = await Promise.all(keys.map((k) => chainOf(k, 4)));
  store.ingestBatch([...x, ...y.slice(0, 2), z[3], z[2]], NOW);
  const rival = await signEvent(keys[0], {
    seq: 2,
    backlink: x[1].idBytes,
    kind: "message",
    body: new TextEncoder().encode("rival"),
  });
  store.ingestBatch([rival], NOW + 1);
  // The model: the old route's whole-set filter, sorted by (author, seq, id).
  const model = (positions: Map<string, number>) =>
    store
      .syncEntries()
      .filter((e) => e.seq >= (positions.get(e.author) ?? 0))
      .sort((a, b) =>
        a.author < b.author ? -1 : a.author > b.author ? 1 : a.seq - b.seq || (a.id < b.id ? -1 : a.id > b.id ? 1 : 0),
      )
      .map((e) => e.id);
  for (const positions of [
    new Map<string, number>(),
    new Map([[keys[0].publicHex, 2]]),
    new Map(keys.map((k) => [k.publicHex, 3])),
    new Map(keys.map((k) => [k.publicHex, 9])),
  ]) {
    const all = model(positions);
    for (let max = 1; max <= all.length + 1; max++) {
      const page = store.eventsFrom(positions, max);
      assert.deepEqual(
        page.events.map((e) => e.id),
        all.slice(0, max),
      );
      assert.equal(page.more, all.length > max, `more for max ${max}`);
      for (const e of page.events) assert.deepEqual(e.bytes, store.heldEvent(e.id)?.bytes);
    }
  }
});

test("a Durable Object HELLO and pull read no table of events in full", async () => {
  const db = new DatabaseSync(":memory:");
  const seen: string[] = [];
  const sql = {
    exec(query: string, ...params: unknown[]) {
      seen.push(query);
      const stmt = db.prepare(query);
      if (/^\s*select/i.test(query)) {
        const rows = stmt.all(...(params as never[])) as Record<string, unknown>[];
        return { toArray: () => rows };
      }
      stmt.run(...(params as never[]));
      return { toArray: () => [] as Record<string, unknown>[] };
    },
  };
  const store = open(sql as never);
  const keys = await Promise.all([76, 77, 78].map((f) => importIdKey(new Uint8Array(32).fill(f))));
  for (const k of keys) store.ingestBatch(await chainOf(k, 3), NOW);
  seen.length = 0;
  store.heads();
  store.eventsFrom(new Map(keys.map((k) => [k.publicHex, 3])), 10);
  const scans = seen
    .filter((q) => /^\s*select/i.test(q))
    .flatMap((q) =>
      (
        db.prepare(`EXPLAIN QUERY PLAN ${q}`).all(...new Array((q.match(/\?/g) ?? []).length).fill("")) as {
          detail: string;
        }[]
      )
        .map((p) => p.detail)
        .filter((d) => /^SCAN (bridge_events|e)\b/.test(d)),
    );
  assert.deepEqual(scans, []);
});
