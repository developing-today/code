// #22076 (IDEA-0021): the authorization-policy snapshot matrix.
//
// The shared equivalence fixture pins ONE policy snapshot (the
// waiting limits + fixed clock of the bounded ingest cut) on the
// native store and both hosted stores. This suite is the matrix the
// fixture does not carry: the SAME signed inputs driven through the
// Durable Object store (src/bridge-store.ts) and the per-tenant D1
// store (src/d1-bridge-store.ts) under varying waiting-policy
// snapshots — generous limits, a per-author cap, a total cap, a
// zero cap, and a short waiting lifetime against an advancing
// clock. At every cell the two hosted stores must produce identical
// ingest outcomes and land on identical canonical records: the
// policy snapshot is an input to the equivalence, not a constant.
//
// Oracle: the two hosted decision procedures held against each
// other cell by cell, with the expected outcome label of every
// delivery pinned in the cell itself (waiting / waiting_full /
// accepted+released), derived from the native waiting semantics
// (crates/id-events + id-store waiting: a hold past its cap is
// refused waiting_full; a held event whose age reaches maxAgeMs is
// dropped, never applied).
//
// Scope note: simulated adapter parity only — this is not a
// deployed Worker run. The native side of these cells is pinned
// for the single shared snapshot by
// pkgs/id/tests/bridge_fixtures.rs; extending the shared fixture
// itself to a matrix is the remaining native limb.
import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { BRIDGE_SCHEMA, BridgeStore, type IngestOutcome, type WaitingLimits } from "../src/bridge-store.ts";
import { D1BridgeStore, type D1Binding, type D1BoundStatement } from "../src/d1-bridge-store.ts";
import { importIdKey } from "../src/ed25519.ts";
import { signEvent, type SignedEvent } from "../src/event.ts";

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

function makeDurable(limits: WaitingLimits): BridgeStore {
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
  sql.exec("CREATE TABLE IF NOT EXISTS bridge_meta (key TEXT PRIMARY KEY, value TEXT NOT NULL)");
  return new BridgeStore(sql as never, limits);
}

async function makeD1(limits: WaitingLimits): Promise<D1BridgeStore> {
  const store = new D1BridgeStore(fakeD1Binding(), limits);
  await store.ensureSchema();
  return store;
}

function outcomeLabel(outcome: IngestOutcome): string {
  if (outcome.kind === "accepted") return `accepted+released:${outcome.released.join(",")}`;
  if (outcome.kind === "refused") return `refused:${outcome.reason}`;
  return outcome.kind;
}

interface Pair {
  both: (entries: SignedEvent[], nowMs: number) => Promise<string[]>;
  canonical: () => Promise<unknown>;
}

async function makePair(limits: WaitingLimits): Promise<Pair> {
  const durable = makeDurable(limits);
  const d1 = await makeD1(limits);
  return {
    both: async (entries, nowMs) => {
      const expected = durable.ingestBatch(entries, nowMs);
      const actual = await d1.ingestBatch(entries, nowMs);
      assert.deepEqual(actual, expected, "hosted stores agree on outcomes at this cell");
      assert.deepEqual(await d1.canonical(), durable.canonical(), "and on the canonical record");
      return expected.map(outcomeLabel);
    },
    canonical: async () => durable.canonical(),
  };
}

const T = 1_000_000;
const text = (s: string) => new TextEncoder().encode(s);

async function chain(seed: number) {
  const key = await importIdKey(new Uint8Array(32).fill(seed));
  const e0 = await signEvent(key, { seq: 0, kind: "message", body: text("first") });
  const e1 = await signEvent(key, { seq: 1, backlink: e0.idBytes, kind: "message", body: text("second") });
  const e2 = await signEvent(key, { seq: 2, backlink: e1.idBytes, kind: "message", body: text("third") });
  return { key, e0, e1, e2 };
}

test("policy matrix: generous snapshot holds then releases, as the shared fixture pins", async () => {
  const { e0, e1 } = await chain(61);
  const pair = await makePair({ perAuthor: 256, total: 4096, maxAgeMs: 7 * 24 * 3600 * 1000 });
  assert.deepEqual(await pair.both([e1], T), ["waiting"]);
  assert.deepEqual(await pair.both([e0], T), [`accepted+released:${e1.id}`]);
  const canonical = (await pair.canonical()) as { chains: Record<string, { next_seq: number }> };
  assert.equal(Object.values(canonical.chains)[0].next_seq, 2);
});

test("policy matrix: per-author cap refuses the second hold, not the release", async () => {
  const { e0, e1, e2 } = await chain(61);
  const pair = await makePair({ perAuthor: 1, total: 4096, maxAgeMs: 7 * 24 * 3600 * 1000 });
  assert.deepEqual(await pair.both([e1], T), ["waiting"]);
  // e2's predecessor is not stored, so e2 would wait — but this
  // author already holds one event, so the snapshot refuses it.
  assert.deepEqual(await pair.both([e2], T), ["refused:waiting_full"]);
  assert.deepEqual(await pair.both([e0], T), [`accepted+released:${e1.id}`]);
  // The refused event was never held: redelivered after its
  // predecessor lands, it is accepted on its own merits.
  assert.deepEqual(await pair.both([e2], T + 1), ["accepted+released:"]);
  const canonical = (await pair.canonical()) as { chains: Record<string, { next_seq: number }> };
  assert.equal(Object.values(canonical.chains)[0].next_seq, 3);
});

test("policy matrix: total cap counts holds across authors", async () => {
  const a = await chain(61);
  const b = await chain(62);
  const pair = await makePair({ perAuthor: 256, total: 1, maxAgeMs: 7 * 24 * 3600 * 1000 });
  assert.deepEqual(await pair.both([a.e1], T), ["waiting"]);
  // Author B holds nothing, but the single total slot is taken.
  assert.deepEqual(await pair.both([b.e1], T), ["refused:waiting_full"]);
  assert.deepEqual(await pair.both([b.e0], T), ["accepted+released:"]);
  assert.deepEqual(await pair.both([b.e1], T + 1), ["accepted+released:"]);
  assert.deepEqual(await pair.both([a.e0], T + 2), [`accepted+released:${a.e1.id}`]);
});

test("policy matrix: zero cap refuses every hold and nothing is parked", async () => {
  const { e0, e1 } = await chain(61);
  const pair = await makePair({ perAuthor: 0, total: 0, maxAgeMs: 7 * 24 * 3600 * 1000 });
  assert.deepEqual(await pair.both([e1], T), ["refused:waiting_full"]);
  const canonical = (await pair.canonical()) as { waiting: string[] };
  assert.deepEqual(canonical.waiting, []);
  assert.deepEqual(await pair.both([e0], T), ["accepted+released:"]);
  assert.deepEqual(await pair.both([e1], T + 1), ["accepted+released:"]);
});

test("policy matrix: a held event older than maxAgeMs is dropped, never applied", async () => {
  const { e0, e1 } = await chain(61);
  const pair = await makePair({ perAuthor: 256, total: 4096, maxAgeMs: 100 });
  assert.deepEqual(await pair.both([e1], T), ["waiting"]);
  // At T+100 the held event has reached its lifetime: the next
  // ingest drops it, so e0 releases nothing.
  assert.deepEqual(await pair.both([e0], T + 100), ["accepted+released:"]);
  const canonical = (await pair.canonical()) as { waiting: string[]; chains: Record<string, { next_seq: number }> };
  assert.deepEqual(canonical.waiting, []);
  assert.equal(Object.values(canonical.chains)[0].next_seq, 1);
  // Redelivered inside a fresh lifetime, e1 is accepted normally.
  assert.deepEqual(await pair.both([e1], T + 100), ["accepted+released:"]);
});
