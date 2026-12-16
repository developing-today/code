// #22076 (IDEA-0021): the fork/frozen limb of the peer/hosted
// equivalence fixture, pinned at the hosted layer on both hosted
// stores (the Durable Object store, src/bridge-store.ts, and the
// per-tenant D1 store, src/d1-bridge-store.ts).
//
// A fork is two validly signed events by one author at one sequence
// number with different ids. The store refuses to choose between
// them: the two lowest ids at the fork point become the durable fork
// proof, the chain freezes at that sequence (the applied prefix
// below the fork point survives; nothing at or above it is applied),
// later events above the fork point are refused as frozen, and
// re-delivery of either proof header is a duplicate, never a second
// decision. A third rival at the fork point re-forms the proof pair
// only if it displaces one of the two lowest ids; otherwise it is
// refused by the freeze.
//
// Oracle: the native decision procedure (ingest.rs `decide_in`),
// which bridge-store.ts mirrors step for step — the same procedure
// the shared fixture pins for the bounded ingest cut. The native
// fixture pin for this limb (shared signed fork bytes in
// pkgs/id/tests/fixtures/hosted-second-version-g1.json, asserted by
// pkgs/id/tests/bridge_fixtures.rs) is still owed; this suite pins
// the hosted half, with both hosted implementations held to identical
// outcomes and identical canonical state at every cut.
//
// Scope note: simulated adapter parity only — this is not a deployed
// Worker run, exactly as in the three-store suites.
import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { BRIDGE_SCHEMA, BridgeStore, type IngestOutcome } from "../src/bridge-store.ts";
import { D1BridgeStore, type D1Binding, type D1BoundStatement } from "../src/d1-bridge-store.ts";
import { importIdKey } from "../src/ed25519.ts";
import { signEvent, type SignedEvent } from "../src/event.ts";

const NOW = 1_000_000;
const text = (s: string) => new TextEncoder().encode(s);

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

function makeDurable(): BridgeStore {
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
  return new BridgeStore(sql as never);
}

async function makeD1(): Promise<D1BridgeStore> {
  const store = new D1BridgeStore(fakeD1Binding());
  await store.ensureSchema();
  return store;
}

/** A pair of hosted stores driven in lockstep: every batch must
 * produce the same outcome kinds on both, and both must land on the
 * same canonical state after every cut. */
async function makePair() {
  const durable = makeDurable();
  const d1 = await makeD1();
  const kindOf = (o: IngestOutcome): string =>
    o.kind === "refused" ? `refused:${o.reason}` : o.kind;
  const both = async (entries: SignedEvent[], nowMs: number): Promise<IngestOutcome[]> => {
    const expected = durable.ingestBatch(entries, nowMs);
    const actual = await d1.ingestBatch(entries, nowMs);
    assert.deepEqual(
      actual.map(kindOf),
      expected.map(kindOf),
      "hosted stores agree on outcome kinds at every cut",
    );
    assert.deepEqual(await d1.canonical(), durable.canonical(), "and land on the same canonical shape");
    return expected;
  };
  return { durable, d1, both };
}

const twoLowest = (ids: string[]): [string, string] => {
  const sorted = [...new Set(ids)].sort((a, b) => (a < b ? -1 : a > b ? 1 : 0));
  return [sorted[0], sorted[1]];
};

test("fork at seq 0: proof pair, frozen chain, frozen refusal, proof-header duplicates", async () => {
  const { durable, both } = await makePair();
  const author = await importIdKey(new Uint8Array(32).fill(61));
  const f1 = await signEvent(author, { seq: 0, kind: "message", body: text("fork one") });
  const f2 = await signEvent(author, { seq: 0, kind: "message", body: text("fork two") });
  assert.equal(f1.authorHex, f2.authorHex);
  assert.notEqual(f1.id, f2.id, "same author and seq, different signed bodies: a fork");

  assert.equal((await both([f1], NOW))[0].kind, "accepted");
  const forkOutcome = (await both([f2], NOW + 1))[0];
  assert.deepEqual(forkOutcome, { kind: "fork", author: f1.authorHex, seq: 0 });

  // The chain freezes at the fork point: nothing at seq 0 is applied,
  // the head is null, and the proof names the two lowest ids.
  const [low, high] = twoLowest([f1.id, f2.id]);
  const proof = `${f1.authorHex}:0:${low}:${high}`;
  assert.deepEqual(durable.canonical(), {
    chains: { [f1.authorHex]: { next_seq: 0, head: null, frozen: true } },
    applied: { [f1.authorHex]: [] },
    waiting: [],
    proofs: [proof],
  });

  // Above the fork point the chain is closed: a seq-1 event is
  // refused as frozen, whichever fork header it builds on.
  const next = await signEvent(author, {
    seq: 1,
    backlink: f1.idBytes,
    kind: "message",
    body: text("after the fork"),
  });
  const refused = (await both([next], NOW + 2))[0];
  assert.equal(refused.kind, "refused");
  assert.equal(refused.kind === "refused" && refused.reason, "frozen");

  // Re-delivery of either proof header is a duplicate, never a
  // second decision, and the canonical state does not move.
  const before = durable.canonical();
  assert.equal((await both([f1], NOW + 3))[0].kind, "duplicate");
  assert.equal((await both([f2], NOW + 4))[0].kind, "duplicate");
  assert.deepEqual(durable.canonical(), before);

  // A third rival at the fork point re-forms the proof pair only if
  // it displaces one of the two lowest ids; otherwise the freeze
  // refuses it and the recorded proof stands.
  const f3 = await signEvent(author, { seq: 0, kind: "message", body: text("fork three") });
  const [newLow, newHigh] = twoLowest([f1.id, f2.id, f3.id]);
  const third = (await both([f3], NOW + 5))[0];
  if (newLow === low && newHigh === high) {
    assert.equal(third.kind, "refused");
    assert.equal(third.kind === "refused" && third.reason, "frozen");
    assert.deepEqual(durable.canonical().proofs, [proof]);
  } else {
    assert.deepEqual(third, { kind: "fork", author: f1.authorHex, seq: 0 });
    assert.deepEqual(durable.canonical().proofs, [`${f1.authorHex}:0:${newLow}:${newHigh}`]);
  }
  assert.equal(durable.canonical().chains[f1.authorHex].frozen, true);
});

test("fork at seq 1: the applied prefix below the fork point survives the freeze", async () => {
  const { durable, both } = await makePair();
  const author = await importIdKey(new Uint8Array(32).fill(62));
  const e0 = await signEvent(author, { seq: 0, kind: "message", body: text("prefix") });
  const e1a = await signEvent(author, {
    seq: 1,
    backlink: e0.idBytes,
    kind: "message",
    body: text("contested one"),
  });
  const e1b = await signEvent(author, {
    seq: 1,
    backlink: e0.idBytes,
    kind: "message",
    body: text("contested two"),
  });
  assert.notEqual(e1a.id, e1b.id);

  assert.equal((await both([e0], NOW))[0].kind, "accepted");
  assert.equal((await both([e1a], NOW + 1))[0].kind, "accepted");
  const forkOutcome = (await both([e1b], NOW + 2))[0];
  assert.deepEqual(forkOutcome, { kind: "fork", author: e0.authorHex, seq: 1 });

  // next_seq stops at the fork point: seq 0 stays applied and remains
  // the head; the contested seq-1 events are proof, not projection.
  const [low, high] = twoLowest([e1a.id, e1b.id]);
  assert.deepEqual(durable.canonical(), {
    chains: { [e0.authorHex]: { next_seq: 1, head: e0.id, frozen: true } },
    applied: { [e0.authorHex]: [e0.id] },
    waiting: [],
    proofs: [`${e0.authorHex}:1:${low}:${high}`],
  });

  // A seq-2 event building on either contested header is refused as
  // frozen; the applied prefix is unchanged.
  const e2 = await signEvent(author, {
    seq: 2,
    backlink: e1a.idBytes,
    kind: "message",
    body: text("past the freeze"),
  });
  const refused = (await both([e2], NOW + 3))[0];
  assert.equal(refused.kind, "refused");
  assert.equal(refused.kind === "refused" && refused.reason, "frozen");
  assert.deepEqual(durable.canonical().applied, { [e0.authorHex]: [e0.id] });
});
