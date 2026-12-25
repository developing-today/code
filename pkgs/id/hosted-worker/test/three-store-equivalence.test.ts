// #22076 (IDEA-0021): the three-store equivalence fixture.
//
// Oracle set: the native EventStore (crates/id-events, pinned by
// pkgs/id/tests/bridge_fixtures.rs), the Durable Object store
// (src/bridge-store.ts, pinned by test/bridge-store.test.ts) and the
// per-tenant D1 store (src/d1-bridge-store.ts). Before this file the
// shared fixture (pkgs/id/tests/fixtures/hosted-second-version-g1.json)
// pinned only the first two; the D1 store was compared against the
// Durable Object store on synthetic scenarios only, never against the
// shared signed bytes. This suite drives the identical signed event
// bytes, policy snapshot and fixed clock through the D1 store and
// asserts the fixture's pinned outcomes, canonical shape and visible
// projection — the third store joins the same oracle.
//
// The second half replays Drew's loopback trace (issue #22076,
// comment 7640896563) on the hosted pair: client A saves a first note
// and syncs; A saves a second note while the primary path is
// unavailable (an interrupted batch); replica B saves its own reply;
// A and B reconcile with the second note arriving reordered; A
// returns to the primary and the last transfer is repeated — the
// projection must stay unchanged (the duplicate reply is a duplicate,
// never a second copy).
//
// Scope note: simulated adapter parity only — this is not a deployed
// Worker run. The sync-coord resume-watermark limb (a watermark alone
// must never imply a server receipt) and the denied-pull limb live in
// the sync layer, not the bridge store, and are NOT covered here.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";
import { BRIDGE_SCHEMA, BridgeStore, type IngestOutcome } from "../src/bridge-store.ts";
import { D1BridgeStore, type D1Binding, type D1BoundStatement } from "../src/d1-bridge-store.ts";
import { hexToBytes, importIdKey, type IdKey } from "../src/ed25519.ts";
import { decodeEvent, signEvent, type SignedEvent } from "../src/event.ts";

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

async function makeD1(limits?: { perAuthor: number; total: number; maxAgeMs: number }): Promise<D1BridgeStore> {
  const store = new D1BridgeStore(fakeD1Binding(), limits);
  await store.ensureSchema();
  return store;
}

function outcomeLabel(outcome: IngestOutcome): string {
  if (outcome.kind === "accepted") return `accepted+released:${outcome.released.join(",")}`;
  if (outcome.kind === "refused") return `refused:${outcome.reason}`;
  return outcome.kind;
}

test("three-store fixture: the D1 store matches the shared bounded ingest cut", async () => {
  // Same fixture, same bytes, same policy snapshot and fixed clock
  // the native and Durable Object suites are pinned to.
  const shared = JSON.parse(
    readFileSync(new URL("../../tests/fixtures/hosted-second-version-g1.json", import.meta.url), "utf8"),
  );
  const fixture = shared.bridge_equivalence;
  const vectors = shared.bridge_events.typescript_signed;
  const store = await makeD1({
    perAuthor: fixture.waiting_limits.per_author,
    total: fixture.waiting_limits.total,
    maxAgeMs: fixture.waiting_limits.max_age_ms,
  });
  const a = await decodeEvent(hexToBytes(vectors[0].bytes_hex));
  const b = await decodeEvent(hexToBytes(vectors[1].bytes_hex));
  const invalid = hexToBytes(fixture.invalid_signature_A_hex);
  const expectedInvalid = new Uint8Array(a.bytes);
  expectedInvalid[40] ^= 0xff;
  assert.deepEqual(invalid, expectedInvalid, "fixture changes only a signature byte");
  await assert.rejects(() => decodeEvent(invalid), /signature/);

  const first = await store.ingestBatch([b], fixture.now_ms);
  const second = await store.ingestBatch([a], fixture.now_ms);
  const duplicate = await store.ingestBatch([b], fixture.now_ms);
  const malformed = await store.ingestBatch([{ malformed: "signature does not verify" }], fixture.now_ms);
  assert.deepEqual(
    [outcomeLabel(first[0]), outcomeLabel(second[0]), outcomeLabel(duplicate[0]), outcomeLabel(malformed[0])],
    fixture.expected_outcomes,
  );
  const author = a.authorHex;
  const canonical = await store.canonical();
  assert.deepEqual(canonical, {
    chains: { [author]: { next_seq: 2, head: fixture.expected_applied[1], frozen: false } },
    applied: { [author]: fixture.expected_applied },
    waiting: fixture.expected_waiting,
    proofs: [],
  });
  // The visible projection in author-neutral list form — the same
  // record the native test builds from its canonical state.
  const byAuthor = (left: string, right: string) => (left < right ? -1 : left > right ? 1 : 0);
  assert.deepEqual(
    {
      chains: Object.entries(canonical.chains)
        .sort(([left], [right]) => byAuthor(left, right))
        .map(([chainAuthor, chain]) => ({
          author: chainAuthor,
          next_seq: chain.next_seq,
          head: chain.head,
          frozen: chain.frozen,
        })),
      applied: Object.entries(canonical.applied)
        .sort(([left], [right]) => byAuthor(left, right))
        .map(([appliedAuthor, ids]) => ({ author: appliedAuthor, ids })),
      waiting: canonical.waiting,
      proofs: canonical.proofs,
    },
    fixture.visible_projection,
  );
});

const NOW = 1_000_000;
const text = (s: string) => new TextEncoder().encode(s);

test("loopback trace: interrupted batch, reordered note, duplicate reply, repeated transfer", async () => {
  const clientA = await importIdKey(new Uint8Array(32).fill(61));
  const replicaB = await importIdKey(new Uint8Array(32).fill(62));
  const durable = (() => {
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
    return { sql, db };
  })();
  for (const statement of BRIDGE_SCHEMA) durable.sql.exec(statement);
  durable.sql.exec("CREATE TABLE IF NOT EXISTS bridge_meta (key TEXT PRIMARY KEY, value TEXT NOT NULL)");
  const primary = new BridgeStore(durable.sql as never);
  const d1 = await makeD1();

  const both = async (entries: SignedEvent[], nowMs: number): Promise<IngestOutcome[]> => {
    const expected = primary.ingestBatch(entries, nowMs);
    const actual = await d1.ingestBatch(entries, nowMs);
    assert.deepEqual(actual, expected, "hosted stores agree at every cut");
    assert.deepEqual(await d1.canonical(), primary.canonical(), "and land on the same canonical shape");
    return actual;
  };

  // A saves the first note and syncs to the primary.
  const note1 = await signEvent(clientA, { seq: 0, kind: "message", body: text("first note") });
  assert.equal((await both([note1], NOW))[0].kind, "accepted");
  // A saves the second note while the primary path is unavailable:
  // the batch is interrupted after its first entry (a re-delivery of
  // note1) and note2 never arrives in this transfer.
  const note2 = await signEvent(clientA, {
    seq: 1,
    backlink: note1.idBytes,
    kind: "message",
    body: text("second note"),
  });
  const interrupted = await both([note1], NOW + 1);
  assert.equal(interrupted[0].kind, "duplicate");
  // Replica B saves its own reply, after A's first note.
  const reply = await signEvent(replicaB, { seq: 0, kind: "message", after: [note1.idBytes], body: text("reply") });
  assert.equal((await both([reply], NOW + 2))[0].kind, "accepted");
  // A and B reconcile; A returns to the primary. The second note
  // arrives reordered behind B's reply, then the reply is delivered
  // a second time: a duplicate, never a second copy.
  assert.equal((await both([note2], NOW + 3))[0].kind, "accepted");
  const beforeRepeat = primary.canonical();
  assert.equal((await both([reply], NOW + 4))[0].kind, "duplicate");
  // Repeat the last transfer: the projection stays unchanged.
  assert.equal((await both([note2, reply], NOW + 5))[0].kind, "duplicate");
  assert.deepEqual(primary.canonical(), beforeRepeat, "repeated transfer leaves the projection unchanged");
  assert.deepEqual(await d1.canonical(), beforeRepeat);
});
