// #15538: the ingest decision over the per-tenant D1 event store.
//
// Oracle: the Durable Object store (src/bridge-store.ts), itself
// mirrored on crates/id-events' ingest decision procedure. Every
// scenario below drives a `BridgeStore` and a `D1BridgeStore` with
// the same signed events, at the same times and under the same
// waiting limits, and asserts identical outcomes (accepted with the
// same released ids, duplicate, fork, waiting, refused with the same
// reason and message) and an identical canonical shape after every
// batch. The scenarios are the bridge-store suite's own, so a change
// to either store that breaks parity fails here.
import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import {
  BRIDGE_SCHEMA,
  BridgeStore,
  computeRangeBuckets,
  type IngestOutcome,
  type WaitingLimits,
} from "../src/bridge-store.ts";
import { D1BridgeStore, type D1Binding, type D1BoundStatement } from "../src/d1-bridge-store.ts";
import { importIdKey, type IdKey } from "../src/ed25519.ts";
import { signEvent, type SignedEvent } from "../src/event.ts";
import type { CborValue } from "../../../hosted-primitives/src/canonical-cbor.ts";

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

/** Both stores, fed together; every batch must agree. */
async function pair(limits?: WaitingLimits) {
  const sql = fakeSql();
  for (const statement of BRIDGE_SCHEMA) sql.exec(statement);
  sql.exec("CREATE TABLE IF NOT EXISTS bridge_meta (key TEXT PRIMARY KEY, value TEXT NOT NULL)");
  const durable = new BridgeStore(sql as never, limits);
  const binding = fakeD1Binding();
  const d1 = new D1BridgeStore(binding, limits);
  await d1.ensureSchema();
  const ids = async (query: string) =>
    (await binding.prepare(query).bind().all<{ id: unknown }>()).results.map((row) => String(row.id));
  return {
    durable,
    d1,
    async ingest(entries: (SignedEvent | { malformed: string })[], nowMs: number): Promise<IngestOutcome[]> {
      const expected = durable.ingestBatch(entries, nowMs);
      const actual = await d1.ingestBatch(entries, nowMs);
      assert.deepEqual(actual, expected, "the D1 store decides exactly as the Durable Object store");
      assert.deepEqual(await d1.canonical(), durable.canonical(), "and lands on the same canonical shape");
      // The trigger-kept ready set is exactly the releasable rows (#29890).
      assert.deepEqual(
        await ids("SELECT id FROM bridge_waiting_ready ORDER BY id"),
        await ids(
          `SELECT id FROM bridge_waiting w WHERE w.parked = 0
             AND NOT EXISTS (SELECT 1 FROM bridge_waiting_by_dep d WHERE d.id = w.id) ORDER BY id`,
        ),
        "the ready set matches the waiting set",
      );
      // The trigger-kept count of entries without an offset (#29940).
      const [kept] = await ids("SELECT n AS id FROM bridge_unnumbered");
      const [counted] = await ids(
        `SELECT (SELECT COUNT(*) FROM bridge_events e WHERE NOT EXISTS (SELECT 1 FROM bridge_log_offsets o
                   WHERE o.author = e.author AND o.seq = e.seq AND o.kind = 'event'))
              + (SELECT COUNT(*) FROM bridge_forks f WHERE NOT EXISTS (SELECT 1 FROM bridge_log_offsets o
                   WHERE o.author = f.author AND o.seq = f.seq AND o.kind = 'fork')) AS id`,
      );
      assert.equal(kept, counted, "the unnumbered count matches the entries");
      return actual;
    },
  };
}

const NOW = 1_000_000;
const text = (s: string) => new TextEncoder().encode(s);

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

async function rivalsAt1(key: IdKey, base: SignedEvent, bodies: string[]): Promise<SignedEvent[]> {
  return Promise.all(
    bodies.map((b) => signEvent(key, { seq: 1, backlink: base.idBytes, kind: "message", body: text(b) })),
  );
}

test("parity: in-order chain, re-delivery and a decode refusal", async () => {
  const key = await importIdKey(new Uint8Array(32).fill(41));
  const stores = await pair();
  const events = await chainOf(key, 3);
  const first = await stores.ingest(events, NOW);
  assert.deepEqual(
    first.map((o) => o.kind),
    ["accepted", "accepted", "accepted"],
  );
  const again = await stores.ingest([events[1], { malformed: "bad signature" }], NOW + 1);
  assert.deepEqual(
    again.map((o) => o.kind),
    ["duplicate", "refused"],
  );
});

test("parity: out-of-order delivery waits, then releases in chain order", async () => {
  const key = await importIdKey(new Uint8Array(32).fill(42));
  const stores = await pair();
  const [e0, e1, e2, e3] = await chainOf(key, 4);
  await stores.ingest([e3, e2], NOW);
  await stores.ingest([e1], NOW + 1);
  const outcome = await stores.ingest([e0], NOW + 2);
  assert.equal(outcome[0].kind, "accepted");
  if (outcome[0].kind === "accepted") assert.deepEqual(outcome[0].released, [e1.id, e2.id, e3.id]);
});

test("parity: an after-dependency holds the dependent until the dep lands", async () => {
  const key = await importIdKey(new Uint8Array(32).fill(43));
  const other = await importIdKey(new Uint8Array(32).fill(44));
  const stores = await pair();
  const [dep] = await chainOf(other, 1);
  const dependent = await signEvent(key, { seq: 0, kind: "message", after: [dep.idBytes] });
  assert.equal((await stores.ingest([dependent], NOW))[0].kind, "waiting");
  assert.equal((await stores.ingest([dep], NOW + 1))[0].kind, "accepted");
});

test("parity: an equal-height fork freezes; a successor and third rivals follow the two-lowest rule", async () => {
  const key = await importIdKey(new Uint8Array(32).fill(45));
  const stores = await pair();
  const [e0] = await chainOf(key, 1);
  const [a1, b1, c1, d1] = await rivalsAt1(key, e0, ["a", "b", "c", "d"]);
  await stores.ingest([e0, a1], NOW);
  assert.equal((await stores.ingest([b1], NOW + 1))[0].kind, "fork");
  const a2 = await signEvent(key, { seq: 2, backlink: a1.idBytes, kind: "message" });
  const refused = await stores.ingest([a2], NOW + 2);
  assert.equal(refused[0].kind, "refused");
  // Whichever way each later rival falls (fork or frozen), both
  // stores must agree on it and on the proof pair.
  await stores.ingest([c1], NOW + 3);
  await stores.ingest([d1, a1, b1], NOW + 4);
});

test("parity: a held rival forks with the newcomer, and a fork releases nothing frozen", async () => {
  const key = await importIdKey(new Uint8Array(32).fill(46));
  const stores = await pair();
  const [e0] = await chainOf(key, 1);
  const missing = new Uint8Array(32).fill(98);
  const a1 = await signEvent(key, { seq: 1, backlink: e0.idBytes, kind: "message", after: [missing] });
  const b1 = await signEvent(key, { seq: 1, backlink: e0.idBytes, kind: "message", body: text("b") });
  const b2 = await signEvent(key, { seq: 2, backlink: b1.idBytes, kind: "message" });
  await stores.ingest([b2], NOW);
  await stores.ingest([e0, a1], NOW + 1);
  assert.equal((await stores.ingest([b1], NOW + 2))[0].kind, "fork");
});

test("parity: a fork proof header is present for dependencies and duplicates", async () => {
  const key = await importIdKey(new Uint8Array(32).fill(47));
  const other = await importIdKey(new Uint8Array(32).fill(48));
  const stores = await pair();
  const [e0] = await chainOf(key, 1);
  const [a1, b1] = await rivalsAt1(key, e0, ["a", "b"]);
  await stores.ingest([e0, a1, b1], NOW);
  assert.equal((await stores.ingest([a1], NOW + 1))[0].kind, "duplicate");
  const dependent = await signEvent(other, { seq: 0, kind: "message", after: [b1.idBytes] });
  assert.equal((await stores.ingest([dependent], NOW + 2))[0].kind, "accepted");
  // A successor whose backlink is a proof header parks, then stays
  // put when the drain runs again.
  const onProof = await signEvent(other, { seq: 1, backlink: b1.idBytes, kind: "message" });
  await stores.ingest([onProof], NOW + 3);
  await stores.ingest([(await chainOf(await importIdKey(new Uint8Array(32).fill(49)), 1))[0]], NOW + 4);
});

test("parity: waiting caps refuse with waiting_full", async () => {
  const stores = await pair({ perAuthor: 1, total: 2, maxAgeMs: 60_000 });
  const missing = new Uint8Array(32).fill(77);
  const keys = await Promise.all([51, 52, 53].map((n) => importIdKey(new Uint8Array(32).fill(n))));
  const k = keys[0];
  const w1 = await signEvent(k, { seq: 0, kind: "message", after: [missing] });
  const w2 = await signEvent(k, { seq: 1, backlink: w1.idBytes, kind: "message", after: [missing] });
  const capped = await stores.ingest([w1, w2], NOW);
  assert.deepEqual(
    capped.map((o) => o.kind),
    ["waiting", "refused"],
  );
  const total = await stores.ingest(
    [
      await signEvent(keys[1], { seq: 0, kind: "message", after: [missing] }),
      await signEvent(keys[2], { seq: 0, kind: "message", after: [missing] }),
    ],
    NOW,
  );
  assert.deepEqual(
    total.map((o) => o.kind),
    ["waiting", "refused"],
  );
});

test("parity: waiting entries expire at the age cap, before the batch decides", async () => {
  const key = await importIdKey(new Uint8Array(32).fill(54));
  const stores = await pair({ perAuthor: 10, total: 100, maxAgeMs: 1_000 });
  const [e0, e1, e2] = await chainOf(key, 3);
  await stores.ingest([e2], NOW);
  await stores.ingest([e1], NOW + 500);
  // e2 expired at NOW + 1000; e1 survives and is released by e0.
  const outcome = await stores.ingest([e0], NOW + 1_000);
  if (outcome[0].kind === "accepted") assert.deepEqual(outcome[0].released, [e1.id]);
});

const T = (v: string): CborValue => ({ kind: "text", value: v });
const B = (v: Uint8Array): CborValue => ({ kind: "bytes", value: v });
const U = (v: bigint): CborValue => ({ kind: "uint", value: v });

function checkpointDraft(segmentSeq: bigint, prev: Uint8Array | null, headerFill = 1) {
  const header: CborValue = {
    kind: "map",
    value: [
      [T("session_id"), B(new Uint8Array(32).fill(headerFill))],
      [T("purpose"), T("collab")],
    ],
  };
  const segment: CborValue = {
    kind: "map",
    value: [
      [T("segment_seq"), U(segmentSeq)],
      [T("prev_checkpoint"), prev ? B(prev) : { kind: "null" }],
      [T("root"), B(new Uint8Array(32).fill(2))],
    ],
  };
  return [
    [
      "checkpoint",
      {
        kind: "map",
        value: [
          [T("header"), header],
          [T("segment"), segment],
        ],
      },
    ],
  ] as [string, CborValue][];
}

test("parity: checkpoint predecessors accept, refuse a skip or a foreign session, and wait on a gap", async () => {
  const key = await importIdKey(new Uint8Array(32).fill(55));
  const stores = await pair();
  const cp0 = await signEvent(key, { seq: 0, kind: "session.checkpoint", extra: checkpointDraft(0n, null) });
  const cp1 = await signEvent(key, {
    seq: 1,
    backlink: cp0.idBytes,
    kind: "session.checkpoint",
    extra: checkpointDraft(1n, cp0.idBytes),
  });
  const cpSkip = await signEvent(key, {
    seq: 2,
    backlink: cp1.idBytes,
    kind: "session.checkpoint",
    extra: checkpointDraft(5n, cp1.idBytes),
  });
  // cp1 arrives first and waits on its predecessor, then releases.
  assert.equal((await stores.ingest([cp1], NOW))[0].kind, "waiting");
  assert.equal((await stores.ingest([cp0], NOW + 1))[0].kind, "accepted");
  assert.equal((await stores.ingest([cpSkip], NOW + 2))[0].kind, "refused");
  const other = await importIdKey(new Uint8Array(32).fill(56));
  const orphan = await signEvent(other, {
    seq: 0,
    kind: "session.checkpoint",
    extra: checkpointDraft(1n, new Uint8Array(32).fill(57)),
  });
  assert.equal((await stores.ingest([orphan], NOW + 3))[0].kind, "waiting");
  const third = await importIdKey(new Uint8Array(32).fill(58));
  const foreign = await signEvent(third, {
    seq: 0,
    kind: "session.checkpoint",
    extra: checkpointDraft(1n, cp0.idBytes),
  });
  assert.equal((await stores.ingest([foreign], NOW + 4))[0].kind, "refused");
});

test("a D1 ingest reads an accepted event's decision in one round trip (#29749)", async () => {
  const inner = fakeD1Binding();
  let trips = 0;
  let batching = false;
  const counting: D1Binding = {
    prepare(query: string) {
      const statement = inner.prepare(query);
      const wrap: D1BoundStatement = {
        bind(...bound) {
          statement.bind(...bound);
          return wrap;
        },
        async run() {
          if (!batching) trips += 1;
          return statement.run();
        },
        async all<T extends Record<string, unknown>>() {
          trips += 1;
          return statement.all<T>();
        },
        async first<T extends Record<string, unknown>>() {
          trips += 1;
          return statement.first<T>();
        },
      };
      return wrap;
    },
    async batch<T>(statements: D1BoundStatement[]) {
      trips += 1;
      batching = true;
      try {
        return await inner.batch<T>(statements);
      } finally {
        batching = false;
      }
    },
  };
  const key = await importIdKey(new Uint8Array(32).fill(47));
  const chain: SignedEvent[] = [];
  for (let seq = 0; seq < 10; seq++) {
    chain.push(
      await signEvent(key, { seq, backlink: seq === 0 ? undefined : chain[seq - 1].idBytes, kind: "message" }),
    );
  }
  const d1 = new D1BridgeStore(counting);
  await d1.ingestBatch([chain[0]], 1_000);
  trips = 0;
  const outcomes = await d1.ingestBatch(chain.slice(1), 1_000);
  assert.deepEqual(
    outcomes.map((o) => o.kind),
    Array(9).fill("accepted"),
  );
  // The chain arrives in order, so the first event's probe decides
  // the run and one guarded write stores it (#29908), plus the batch's
  // own reads. Before the probe this was 91 (#29749), 46 before the
  // append read its proof and head together (#29755), 37 before the
  // append reused the probe's read (#29880), 19 before runs, and 4
  // before the batch read its readiness and expiry together (#29993).
  assert.ok(trips <= 3, `${trips} round trips for 9 accepted events`);
});

test("a D1 ingest writes an in-order run a chunk per batch (#29908)", async () => {
  const inner = fakeD1Binding();
  let trips = 0;
  let batching = false;
  const counting: D1Binding = {
    prepare(query: string) {
      const statement = inner.prepare(query);
      const wrap: D1BoundStatement = {
        bind(...bound) {
          statement.bind(...bound);
          return wrap;
        },
        async run() {
          if (!batching) trips += 1;
          return statement.run();
        },
        async all<T extends Record<string, unknown>>() {
          trips += 1;
          return statement.all<T>();
        },
        async first<T extends Record<string, unknown>>() {
          trips += 1;
          return statement.first<T>();
        },
      };
      return wrap;
    },
    async batch<T>(statements: D1BoundStatement[]) {
      trips += 1;
      batching = true;
      try {
        return await inner.batch<T>(statements);
      } finally {
        batching = false;
      }
    },
  };
  const key = await importIdKey(new Uint8Array(32).fill(61));
  const chain: SignedEvent[] = [];
  for (let seq = 0; seq < 31; seq++) {
    chain.push(
      await signEvent(key, { seq, backlink: seq === 0 ? undefined : chain[seq - 1].idBytes, kind: "message" }),
    );
  }
  const d1 = new D1BridgeStore(counting);
  await d1.ingestBatch([chain[0]], 1_000);
  trips = 0;
  const outcomes = await d1.ingestBatch(chain.slice(1), 1_000);
  assert.deepEqual(
    outcomes.map((o) => o.kind),
    Array(30).fill("accepted"),
  );
  // The first event's probe, then three writes of up to 12 events,
  // plus the batch's own reads. One at a time this was 61.
  assert.ok(trips <= 1 + 3 + 2, `${trips} round trips for a run of 30`);
  assert.deepEqual(await d1.chainHead(key.publicHex), { next_seq: 31, head: chain[30].id });
});

test("parity: in-order runs broken by another author, a dependency and a gap (#29908)", async () => {
  const stores = await pair();
  const a = await importIdKey(new Uint8Array(32).fill(62));
  const b = await importIdKey(new Uint8Array(32).fill(63));
  const chainOf = async (key: IdKey, n: number, after?: SignedEvent) => {
    const out: SignedEvent[] = [];
    for (let seq = 0; seq < n; seq++) {
      out.push(
        await signEvent(key, {
          seq,
          backlink: seq === 0 ? undefined : out[seq - 1].idBytes,
          after: seq === 3 && after ? [after.idBytes] : undefined,
          kind: "message",
        }),
      );
    }
    return out;
  };
  const bs = await chainOf(b, 4);
  const as = await chainOf(a, 20, bs[3]);
  // a0..a2 run; b0..b1 interleave; a3 names b3, not yet held, so it
  // waits and the rest of a's chain waits behind it; b2, b3 then land
  // and release them.
  await stores.ingest([...as.slice(0, 3), bs[0], bs[1], ...as.slice(3, 15)], NOW);
  await stores.ingest([bs[2], bs[3], ...as.slice(15)], NOW + 1);
  // A redelivered run is all duplicates.
  await stores.ingest(as.slice(0, 5), NOW + 2);
  // A run with a gap stops at the gap.
  const c = await importIdKey(new Uint8Array(32).fill(64));
  const cs = await chainOf(c, 6);
  await stores.ingest([cs[0], cs[1], cs[3], cs[2], cs[4], cs[5]], NOW + 3);
});

test("a D1 ingest writes a run across many authors a chunk per batch (#29978)", async () => {
  const inner = fakeD1Binding();
  let trips = 0;
  let batching = false;
  const counting: D1Binding = {
    prepare(query: string) {
      const statement = inner.prepare(query);
      const wrap: D1BoundStatement = {
        bind(...bound) {
          statement.bind(...bound);
          return wrap;
        },
        async run() {
          if (!batching) trips += 1;
          return statement.run();
        },
        async all<T extends Record<string, unknown>>() {
          trips += 1;
          return statement.all<T>();
        },
        async first<T extends Record<string, unknown>>() {
          trips += 1;
          return statement.first<T>();
        },
      };
      return wrap;
    },
    async batch<T>(statements: D1BoundStatement[]) {
      trips += 1;
      batching = true;
      try {
        return await inner.batch<T>(statements);
      } finally {
        batching = false;
      }
    },
  };
  // Thirty authors: ten already hold a first event, so each sends its
  // second; twenty send their first.
  const keys = await Promise.all(Array.from({ length: 30 }, (_, i) => importIdKey(new Uint8Array(32).fill(100 + i))));
  const firsts = await Promise.all(keys.map((key) => signEvent(key, { seq: 0, kind: "message" })));
  const d1 = new D1BridgeStore(counting);
  await d1.ingestBatch(firsts.slice(0, 10), 1_000);
  const seconds = await Promise.all(
    keys.slice(0, 10).map((key, i) => signEvent(key, { seq: 1, backlink: firsts[i].idBytes, kind: "message" })),
  );
  trips = 0;
  const outcomes = await d1.ingestBatch([...seconds, ...firsts.slice(10)], 1_000);
  assert.deepEqual(
    outcomes.map((o) => o.kind),
    Array(30).fill("accepted"),
  );
  // The first event's probe, one read of the other authors' chains,
  // three writes of ten, plus the batch's own reads. One at a time this
  // was 61.
  assert.ok(trips <= 1 + 1 + 3 + 2, `${trips} round trips for 30 events across 30 authors`);
  for (let i = 0; i < 10; i++) {
    assert.deepEqual(await d1.chainHead(keys[i].publicHex), { next_seq: 2, head: seconds[i].id });
  }
});

test("parity: runs across authors stop at a fork, a gap, a wrong link and a missing dependency (#29978)", async () => {
  const stores = await pair();
  const keys = await Promise.all([140, 141, 142, 143, 144].map((fill) => importIdKey(new Uint8Array(32).fill(fill))));
  const [a, b, c, d, e] = keys;
  const a0 = await signEvent(a, { seq: 0, kind: "message" });
  const a0b = await signEvent(a, { seq: 0, kind: "message", body: new TextEncoder().encode("rival") });
  const b0 = await signEvent(b, { seq: 0, kind: "message" });
  const b1 = await signEvent(b, { seq: 1, backlink: b0.idBytes, kind: "message" });
  const c0 = await signEvent(c, { seq: 0, kind: "message" });
  const c2 = await signEvent(c, { seq: 2, backlink: c0.idBytes, kind: "message" });
  const d0 = await signEvent(d, { seq: 0, kind: "message" });
  const d1x = await signEvent(d, { seq: 1, backlink: c0.idBytes, kind: "message" });
  const e0 = await signEvent(e, { seq: 0, after: [d0.idBytes, b1.idBytes], kind: "message" });
  const e1 = await signEvent(e, { seq: 1, backlink: e0.idBytes, after: [c2.idBytes], kind: "message" });
  // a forks first; then a mixed batch: b's chain, a's frozen chain, c's
  // gap, d's wrong link, and e's dependencies in and out of the run.
  await stores.ingest([a0, a0b], NOW);
  await stores.ingest([b0, b1, d0, e0, e1, c0, c2, d1x], NOW + 1);
  await stores.ingest([b0, d0, e0, b1], NOW + 2);
});

test("a D1 run whose chunk finds the store moved writes nothing and goes one at a time (#29908)", async () => {
  const inner = fakeD1Binding();
  const queries = new WeakMap<D1BoundStatement, string>();
  const other = new D1BridgeStore(inner);
  let interleave: (() => Promise<void>) | null = null;
  const racing: D1Binding = {
    prepare(query: string) {
      const statement = inner.prepare(query);
      queries.set(statement, query);
      return statement;
    },
    async batch<T>(statements: D1BoundStatement[]) {
      if (queries.get(statements[0])?.includes("INSERT INTO bridge_append_guard")) {
        const run = interleave;
        interleave = null;
        if (run) await run();
      }
      return inner.batch<T>(statements);
    },
  };
  const key = await importIdKey(new Uint8Array(32).fill(65));
  const other_key = await importIdKey(new Uint8Array(32).fill(66));
  const chain: SignedEvent[] = [];
  for (let seq = 0; seq < 5; seq++) {
    chain.push(
      await signEvent(key, { seq, backlink: seq === 0 ? undefined : chain[seq - 1].idBytes, kind: "message" }),
    );
  }
  const o0 = await signEvent(other_key, { seq: 0, kind: "message" });
  const o1 = await signEvent(other_key, { seq: 1, backlink: o0.idBytes, after: [chain[2].idBytes], kind: "message" });
  const d1 = new D1BridgeStore(racing);
  await d1.ensureSchema();
  await other.ingestBatch([o0], 1_000);
  // While the run is written, another writer holds an event that
  // waits on the run's third event: it must still be released.
  interleave = async () => {
    assert.equal((await other.ingestBatch([o1], 1_000))[0].kind, "waiting");
  };
  const outcomes = await d1.ingestBatch(chain, 1_000);
  assert.deepEqual(
    outcomes.map((o) => o.kind),
    Array(5).fill("accepted"),
  );
  assert.deepEqual(
    outcomes.flatMap((o) => (o.kind === "accepted" ? o.released : [])),
    [o1.id],
  );
  assert.deepEqual(await d1.chainHead(key.publicHex), { next_seq: 5, head: chain[4].id });
  assert.deepEqual(await d1.chainHead(other_key.publicHex), { next_seq: 2, head: o1.id });
  assert.equal(await d1.waitingCount(), 0);
});

test("a D1 release drain stores each released event in two round trips (#29899)", async () => {
  const inner = fakeD1Binding();
  let trips = 0;
  let batching = false;
  const counting: D1Binding = {
    prepare(query: string) {
      const statement = inner.prepare(query);
      const wrap: D1BoundStatement = {
        bind(...bound) {
          statement.bind(...bound);
          return wrap;
        },
        async run() {
          if (!batching) trips += 1;
          return statement.run();
        },
        async all<T extends Record<string, unknown>>() {
          trips += 1;
          return statement.all<T>();
        },
        async first<T extends Record<string, unknown>>() {
          trips += 1;
          return statement.first<T>();
        },
      };
      return wrap;
    },
    async batch<T>(statements: D1BoundStatement[]) {
      trips += 1;
      batching = true;
      try {
        return await inner.batch<T>(statements);
      } finally {
        batching = false;
      }
    },
  };
  const key = await importIdKey(new Uint8Array(32).fill(53));
  const chain: SignedEvent[] = [];
  for (let seq = 0; seq < 10; seq++) {
    chain.push(
      await signEvent(key, { seq, backlink: seq === 0 ? undefined : chain[seq - 1].idBytes, kind: "message" }),
    );
  }
  const d1 = new D1BridgeStore(counting);
  // The successors arrive first and wait for the first event.
  const held = await d1.ingestBatch(chain.slice(1), 1_000);
  assert.ok(held.every((o) => o.kind === "waiting"));
  trips = 0;
  const [outcome] = await d1.ingestBatch([chain[0]], 1_000);
  assert.equal(outcome.kind, "accepted");
  assert.equal(outcome.kind === "accepted" ? outcome.released.length : 0, 9);
  // The first event's probe and write, then per release the ready
  // seek, the probe and the write, plus the batch's own reads; the
  // last release finds nothing else waiting and ends the drain.
  // Before the drained row stayed held while decided, each release
  // also spent a write to take it out first.
  assert.ok(trips <= 2 + 9 * 3 + 2, `${trips} round trips to release 9 events`);
  assert.deepEqual(await d1.chainHead(key.publicHex), { next_seq: 10, head: chain[9].id });
});

test("a D1 hold reads its state and dependencies in two queries (#29935)", async () => {
  const inner = fakeD1Binding();
  let trips = 0;
  let batching = false;
  const counting: D1Binding = {
    prepare(query: string) {
      const statement = inner.prepare(query);
      const wrap: D1BoundStatement = {
        bind(...bound) {
          statement.bind(...bound);
          return wrap;
        },
        async run() {
          if (!batching) trips += 1;
          return statement.run();
        },
        async all<T extends Record<string, unknown>>() {
          trips += 1;
          return statement.all<T>();
        },
        async first<T extends Record<string, unknown>>() {
          trips += 1;
          return statement.first<T>();
        },
      };
      return wrap;
    },
    async batch<T>(statements: D1BoundStatement[]) {
      trips += 1;
      batching = true;
      try {
        return await inner.batch<T>(statements);
      } finally {
        batching = false;
      }
    },
  };
  const key = await importIdKey(new Uint8Array(32).fill(67));
  const missing = await Promise.all(
    [0, 1, 2].map(async (i) =>
      signEvent(await importIdKey(new Uint8Array(32).fill(90 + i)), { seq: 0, kind: "message" }),
    ),
  );
  // Each event names three dependencies the store does not hold yet.
  const held: SignedEvent[] = [];
  for (let i = 0; i < 9; i++) {
    held.push(
      await signEvent(await importIdKey(new Uint8Array(32).fill(70 + i)), {
        seq: 0,
        after: missing.map((e) => e.idBytes),
        kind: "message",
      }),
    );
  }
  const d1 = new D1BridgeStore(counting);
  await d1.ingestBatch([await signEvent(key, { seq: 0, kind: "message" })], 1_000);
  trips = 0;
  const outcomes = await d1.ingestBatch(held, 1_000);
  assert.deepEqual(
    outcomes.map((o) => o.kind),
    Array(9).fill("waiting"),
  );
  // Per event: the decision probe, the hold's state read, its
  // dependency read and its write, plus the batch's own reads. With a
  // read per count and per dependency this was 73.
  assert.ok(trips <= 9 * 4 + 2, `${trips} round trips to hold 9 events`);
});

test("a D1 append decided from its probe notices the store moved and still releases (#29880)", async () => {
  const inner = fakeD1Binding();
  const queries = new WeakMap<D1BoundStatement, string>();
  const other = new D1BridgeStore(inner);
  let interleave: (() => Promise<void>) | null = null;
  let guarded = 0;
  const racing: D1Binding = {
    prepare(query: string) {
      const statement = inner.prepare(query);
      queries.set(statement, query);
      return statement;
    },
    async batch<T>(statements: D1BoundStatement[]) {
      if (queries.get(statements[0])?.includes("INSERT INTO bridge_append_guard")) {
        guarded += 1;
        const run = interleave;
        interleave = null;
        // Another writer lands between the probe and the write.
        if (run) await run();
      }
      return inner.batch<T>(statements);
    },
  };
  const key = await importIdKey(new Uint8Array(32).fill(49));
  const first = await signEvent(key, { seq: 0, kind: "message" });
  const second = await signEvent(key, { seq: 1, backlink: first.idBytes, kind: "message" });
  const d1 = new D1BridgeStore(racing);
  await d1.ensureSchema();
  // While the first event is being written, its successor arrives
  // and waits for it: the write must see that and release it.
  interleave = async () => {
    assert.equal((await other.ingestBatch([second], 1_000))[0].kind, "waiting");
  };
  const [outcome] = await d1.ingestBatch([first], 1_000);
  assert.ok(guarded >= 1);
  assert.equal(outcome.kind, "accepted");
  assert.deepEqual(outcome.kind === "accepted" ? outcome.released : null, [second.id]);
  assert.deepEqual(await d1.chainHead(key.publicHex), { next_seq: 2, head: second.id });
  assert.equal(await d1.waitingCount(), 0);
});

test("parity: a pull page over many authors reads them in groups and matches the DO store (#29765)", async () => {
  const p = await pair();
  const keys = await Promise.all(Array.from({ length: 30 }, (_, i) => importIdKey(new Uint8Array(32).fill(100 + i))));
  const chains: SignedEvent[][] = [];
  for (let i = 0; i < keys.length; i++) chains.push(await chainOf(keys[i], 1 + (i % 4)));
  await p.ingest(chains.flat(), NOW);
  // A fork at one author and a waiting event at another: the sync
  // set's extra rows past the sequence tops. Two rivals beside the
  // stored event, so a superseded proof header stays behind; both
  // stores keep it in the sync set, as the native store does (#29766).
  const [r1, r2] = await rivalsAt1(keys[3], chains[3][0], ["x", "y"]);
  await p.ingest([r1, r2], NOW);
  const orphan = await signEvent(keys[5], { seq: 9, backlink: chains[5][0].idBytes, kind: "message" });
  await p.ingest([orphan], NOW);

  const authors = keys.map((k) => k.publicHex).sort();
  const shape = (page: { events: { author: string; seq: number; id: string }[]; more: boolean }) => ({
    events: page.events.map((e) => [e.author, e.seq, e.id]),
    more: page.more,
  });
  let seed = 7;
  const rand = (n: number) => {
    seed = (seed * 1103515245 + 12345) % 2 ** 31;
    return seed % n;
  };
  for (let round = 0; round < 40; round++) {
    const positions = new Map<string, number>();
    for (const author of authors) if (rand(3) > 0) positions.set(author, rand(6));
    const max = 1 + rand(25);
    assert.deepEqual(
      shape(await p.d1.eventsFrom(positions, max)),
      shape(p.durable.eventsFrom(positions, max)),
      `round ${round}, max ${max}`,
    );
  }
  const keyed = (entries: { author: string; seq: number; id: string }[]) =>
    entries.map((e) => `${e.author}/${e.seq}/${e.id}`).sort();
  assert.deepEqual(keyed(await p.d1.syncEntries()), keyed(p.durable.syncEntries()), "the same sync set");
  // A full replay pages through every author and ends where the DO does.
  let positions = new Map<string, number>();
  for (;;) {
    const page = await p.d1.eventsFrom(positions, 7);
    assert.deepEqual(shape(page), shape(p.durable.eventsFrom(positions, 7)));
    for (const e of page.events) positions.set(e.author, Math.max(positions.get(e.author) ?? 0, e.seq + 1));
    if (!page.more) break;
    positions = new Map(positions);
  }
});

test("parity: the D1 range index equals the DO's and a recomputation (#29782)", async () => {
  const p = await pair();
  const key = await importIdKey(new Uint8Array(32).fill(140));
  const other = await importIdKey(new Uint8Array(32).fill(141));
  const chain = await chainOf(key, 300);
  for (let i = 0; i < chain.length; i += 60) await p.ingest(chain.slice(i, i + 60), NOW);
  const oc = await chainOf(other, 5);
  await p.ingest([oc[0], oc[4], oc[3]], NOW);
  await p.ingest([oc[1]], NOW);
  await p.ingest([oc[2]], NOW);
  const [r1, r2] = await rivalsAt1(other, oc[0], ["x", "y"]);
  await p.ingest([r1], NOW);
  await p.ingest([r2], NOW);
  const orphan = await signEvent(key, { seq: 900, backlink: new Uint8Array(32).fill(3), kind: "message" });
  await p.ingest([orphan], NOW);
  const index = await p.d1.rangeIndex();
  const d1Buckets = await index.rangeBuckets();
  assert.deepEqual(d1Buckets, computeRangeBuckets(await p.d1.syncEntries()), "the D1 triggers kept the index");
  assert.deepEqual(d1Buckets, p.durable.rangeIndex().rangeBuckets(), "and it is the DO's");
  // The waiting orphan expires on both.
  await p.ingest([], NOW + 10_000_000);
  assert.deepEqual(await index.rangeBuckets(), p.durable.rangeIndex().rangeBuckets());
  assert.deepEqual(p.durable.checkRangeIndex(), []);
});

test("a D1 store that held a sync set before its index is rebuilt to the exact index (#29782)", async () => {
  const inner = fakeD1Binding();
  const d1 = new D1BridgeStore(inner);
  await d1.ensureSchema();
  const keys = await Promise.all([150, 151, 152].map((n) => importIdKey(new Uint8Array(32).fill(n))));
  for (const key of keys) await d1.ingestBatch(await chainOf(key, 280), NOW);
  // As if the index arrived after these events: no ready row, and
  // buckets that do not add up.
  await inner.prepare("DELETE FROM bridge_range_index_state").bind().run();
  await inner.prepare("UPDATE bridge_range_buckets SET count = count + 7, fa = 1").bind().run();
  await d1.ensureSchema();
  const index = await d1.rangeIndex();
  const want = computeRangeBuckets(await d1.syncEntries());
  assert.deepEqual(await index.rangeBuckets(), want);
  // In runs of one author at a time, the same.
  await inner.prepare("UPDATE bridge_range_buckets SET count = count + 7, fa = 1").bind().run();
  await d1.rebuildRangeIndex(100);
  assert.deepEqual(await d1.rangeBuckets(), want);
});

test("parity: applied events page in (author, seq) order on both stores (#29830)", async () => {
  const p = await pair();
  const keys = await Promise.all([160, 161, 162].map((n) => importIdKey(new Uint8Array(32).fill(n))));
  for (const [i, key] of keys.entries()) await p.ingest(await chainOf(key, 3 + i), NOW);
  const all = p.durable.appliedEvents().map((e) => `${e.author}:${e.seq}`);
  assert.equal(await p.d1.appliedCount(), all.length);
  assert.equal(p.durable.appliedCount(), all.length);
  for (const limit of [1, 4, 100]) {
    for (const store of ["durable", "d1"] as const) {
      const seen: string[] = [];
      let cursor: { author: string; seq: number } | null = null;
      for (;;) {
        const page =
          store === "durable"
            ? p.durable.appliedEventsAfter(cursor, limit)
            : await p.d1.appliedEventsAfter(cursor, limit);
        seen.push(...page.map((e) => `${e.author}:${e.seq}`));
        if (page.length < limit) break;
        const last = page[page.length - 1];
        cursor = { author: last.author, seq: last.seq };
      }
      assert.deepEqual(seen, all, `${store}, limit ${limit}`);
    }
  }
});
