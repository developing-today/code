// #22076 (IDEA-0021): the authorization-policy snapshot matrix.
//
// The shared equivalence fixture pins the same signed inputs and
// waiting-policy snapshots on the native store and both hosted stores.
// This suite drives its five matrix cells through the Durable Object
// store (src/bridge-store.ts) and per-tenant D1 store
// (src/d1-bridge-store.ts): generous limits, a per-author cap, a total
// cap, a zero cap, and a short waiting lifetime against an advancing
// clock. At every cell the hosted stores must match each other and the
// fixture's outcomes, canonical record, and application-visible graph.
//
// Oracle: fixture-pinned outcome labels for every delivery (waiting /
// waiting_full / accepted+released), the author-neutral canonical
// projection, and the application-visible events (author, sequence,
// ID, kind and backlink, in (author, seq) order). The expected outcomes
// are derived from native waiting semantics (crates/id-events +
// id-store waiting: a hold past its cap is refused waiting_full; a held
// event whose age reaches maxAgeMs is dropped, never applied).
//
// Scope note: simulated adapter parity only — this is not a deployed
// Worker run. The native side of these matrix cells is pinned by
// pkgs/id/tests/bridge_fixtures.rs.
import { readFileSync } from "node:fs";
import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { BRIDGE_SCHEMA, BridgeStore, type IngestOutcome, type WaitingLimits } from "../src/bridge-store.ts";
import { D1BridgeStore, type D1Binding, type D1BoundStatement } from "../src/d1-bridge-store.ts";
import { hexToBytes } from "../src/ed25519.ts";
import { decodeEvent, parseEvent, type SignedEvent } from "../src/event.ts";

type ApplicationProjectionEntry = {
  author: string;
  seq: number;
  id: string;
  kind: string;
  backlink: string | null;
};

type PolicyMatrixCell = {
  name: string;
  visible_projection: unknown;
  application_projection: ApplicationProjectionEntry[];
};

const policyMatrix = (
  JSON.parse(
    readFileSync(new URL("../../tests/fixtures/hosted-second-version-g1.json", import.meta.url), "utf8"),
  ) as { bridge_policy_matrix: { events: { name: string; bytes_hex: string }[]; cells: PolicyMatrixCell[] } }
).bridge_policy_matrix;
const policyMatrixEvents = new Map(policyMatrix.events.map(({ name, bytes_hex }) => [name, bytes_hex]));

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
  applicationProjection: () => Promise<ApplicationProjectionEntry[]>;
}

function applicationProjection(
  events: { author: string; seq: number; id: string; bytes: Uint8Array }[],
): ApplicationProjectionEntry[] {
  return events.map(({ author, seq, id, bytes }) => {
    const event = parseEvent(bytes);
    return { author, seq, id, kind: event.kind, backlink: event.backlinkHex };
  });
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
    applicationProjection: async () => {
      const durableProjection = applicationProjection(durable.appliedEvents());
      const d1Projection = applicationProjection(await d1.appliedEvents());
      assert.deepEqual(d1Projection, durableProjection, "hosted stores agree on application-visible events");
      return durableProjection;
    },
  };
}

type CanonicalProjection = {
  chains: Record<string, { next_seq: number; head: string; frozen: boolean }>;
  applied: Record<string, string[]>;
  waiting: unknown[];
  proofs: unknown[];
};

function toVisibleProjection(canonical: CanonicalProjection) {
  const byAuthor = (left: string, right: string) => (left < right ? -1 : left > right ? 1 : 0);
  return {
    chains: Object.entries(canonical.chains)
      .sort(([left], [right]) => byAuthor(left, right))
      .map(([author, chain]) => ({
        author,
        next_seq: chain.next_seq,
        head: chain.head,
        frozen: chain.frozen,
      })),
    applied: Object.entries(canonical.applied)
      .sort(([left], [right]) => byAuthor(left, right))
      .map(([author, ids]) => ({ author, ids })),
    waiting: canonical.waiting,
    proofs: canonical.proofs,
  };
}

async function assertFixtureProjection(pair: Pair, cellName: string): Promise<void> {
  const cell = policyMatrix.cells.find((candidate) => candidate.name === cellName);
  assert.ok(cell, `shared policy fixture contains ${cellName}`);
  assert.deepEqual(
    toVisibleProjection((await pair.canonical()) as CanonicalProjection),
    cell.visible_projection,
    `${cellName}: visible projection matches fixture`,
  );
  assert.deepEqual(
    await pair.applicationProjection(),
    cell.application_projection,
    `${cellName}: application-visible projection matches fixture`,
  );
}

const T = 1_000_000;

async function fixtureEvent(name: string): Promise<SignedEvent> {
  const bytesHex = policyMatrixEvents.get(name);
  assert.ok(bytesHex, `shared policy fixture contains event ${name}`);
  return decodeEvent(hexToBytes(bytesHex));
}

async function chain(seed: number) {
  const prefix = seed === 61 ? "a" : "b";
  const [e0, e1, e2] = await Promise.all([
    fixtureEvent(`${prefix}0`),
    fixtureEvent(`${prefix}1`),
    fixtureEvent(`${prefix}2`),
  ]);
  return { e0, e1, e2 };
}

test("policy matrix: generous snapshot holds then releases, as the shared fixture pins", async () => {
  const { e0, e1 } = await chain(61);
  const pair = await makePair({ perAuthor: 256, total: 4096, maxAgeMs: 7 * 24 * 3600 * 1000 });
  assert.deepEqual(await pair.both([e1], T), ["waiting"]);
  assert.deepEqual(await pair.both([e0], T), [`accepted+released:${e1.id}`]);
  const canonical = (await pair.canonical()) as { chains: Record<string, { next_seq: number }> };
  assert.equal(Object.values(canonical.chains)[0].next_seq, 2);
  await assertFixtureProjection(pair, "generous");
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
  await assertFixtureProjection(pair, "per_author_cap");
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
  await assertFixtureProjection(pair, "total_cap");
});

test("policy matrix: zero cap refuses every hold and nothing is parked", async () => {
  const { e0, e1 } = await chain(61);
  const pair = await makePair({ perAuthor: 0, total: 0, maxAgeMs: 7 * 24 * 3600 * 1000 });
  assert.deepEqual(await pair.both([e1], T), ["refused:waiting_full"]);
  const canonical = (await pair.canonical()) as { waiting: string[] };
  assert.deepEqual(canonical.waiting, []);
  assert.deepEqual(await pair.both([e0], T), ["accepted+released:"]);
  assert.deepEqual(await pair.both([e1], T + 1), ["accepted+released:"]);
  await assertFixtureProjection(pair, "zero_cap");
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
  await assertFixtureProjection(pair, "max_age");
});
