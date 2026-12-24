// #29679: a consumer poll over a D1-resident log reads its leased range's
// event bytes in one query, not one per entry, and returns exactly what
// the per-entry read would.

import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { D1BridgeStore, type D1Binding, type D1BoundStatement } from "../src/d1-bridge-store.ts";
import { d1ConsumerSql } from "../src/log-consumers.ts";
import { handleLogRoute, type LogRouteStore } from "../src/log-routes.ts";
import { importIdKey, type IdKey } from "../src/ed25519.ts";
import { signEvent, type SignedEvent } from "../src/event.ts";

function fakeD1(): { binding: D1Binding; queries: string[] } {
  const db = new DatabaseSync(":memory:");
  const queries: string[] = [];
  const prepare = (query: string): D1BoundStatement => {
    queries.push(query);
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
        return {
          results: db.prepare(query).all(...(values as never[])) as T[],
        };
      },
      async first<T extends Record<string, unknown>>() {
        return (db.prepare(query).get(...(values as never[])) as T | undefined) ?? null;
      },
    };
    return statement;
  };
  return {
    queries,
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

const NOW = 1_000_000;

function routeStore(store: D1BridgeStore, ranged: boolean, calls: { eventAt: number; ranges: number }): LogRouteStore {
  return {
    logOffsetsReady: () => store.logOffsetsReady(),
    logHead: () => store.logHead(),
    logOffsetsAfter: (after, limit) => store.logOffsetsAfter(after, limit),
    eventAt: async (author, seq) => {
      calls.eventAt++;
      const event = await store.storedEvent(author, seq);
      return event === null ? null : { id: event.id, bytes: event.bytes };
    },
    ...(ranged
      ? {
          eventsInOffsetRange: (from: number, to: number) => {
            calls.ranges++;
            return store.eventsInOffsetRange(from, to);
          },
        }
      : {}),
  };
}

async function poll(store: LogRouteStore, binding: D1Binding, group: string) {
  const sql = d1ConsumerSql(binding as never);
  const put = new Request(`https://do/v1/log/groups/${group}`, {
    method: "PUT",
    body: "{}",
  });
  assert.equal((await handleLogRoute(put, new URL(put.url), store, sql, () => NOW))?.status, 201);
  const req = new Request(`https://do/v1/log/groups/${group}/poll`, {
    method: "POST",
    body: JSON.stringify({ member: "w1", max: 64 }),
  });
  const res = await handleLogRoute(req, new URL(req.url), store, sql, () => NOW);
  assert.equal(res?.status, 200);
  return (await res!.json()) as {
    entries: {
      offset: number;
      kind: string;
      id: string | null;
      bytes: string | null;
    }[];
  };
}

test("a D1 poll reads its leased range in one query and matches the per-entry read", async () => {
  const a = await importIdKey(new Uint8Array(32).fill(91));
  const b = await importIdKey(new Uint8Array(32).fill(92));
  const { binding, queries } = fakeD1();
  const store = new D1BridgeStore(binding);
  await store.ensureSchema();
  const aChain = await chainOf(a, 40);
  const [a0, a1, a2] = aChain;
  const [b0, b1] = await chainOf(b, 2);
  const rival = await signEvent(b, {
    seq: 1,
    backlink: b0.idBytes,
    kind: "message",
    body: new TextEncoder().encode("rival"),
  });
  for (const [i, batch] of [[b0, a0], [a1, a2], [b1], [rival]].entries()) await store.ingestBatch(batch, NOW + i);
  await store.ingestBatch(aChain.slice(3), NOW + 10);

  const perEntry = { eventAt: 0, ranges: 0 };
  const plain = await poll(routeStore(store, false, perEntry), binding, "plain");

  const rangedCalls = { eventAt: 0, ranges: 0 };
  queries.length = 0;
  const ranged = await poll(routeStore(store, true, rangedCalls), binding, "ranged");
  const rangeReads = queries.filter((q) => /FROM bridge_log_offsets o\s+JOIN bridge_events/.test(q)).length;
  const eventReads = queries.filter((q) => /SELECT id, bytes FROM bridge_events WHERE author/.test(q)).length;

  assert.deepEqual(ranged.entries, plain.entries);
  assert.equal(plain.entries.length, 43);
  assert.deepEqual(
    plain.entries.filter((e) => e.kind === "fork").map((e) => [e.id, e.bytes]),
    [[undefined, undefined]],
    "the one fork entry carries no id or bytes",
  );
  assert.equal(
    plain.entries.filter((e) => e.kind === "event").every((e) => e.bytes !== null),
    true,
  );
  assert.equal(perEntry.eventAt, 42);
  assert.deepEqual(rangedCalls, { eventAt: 0, ranges: 1 });
  assert.equal(rangeReads, 1);
  assert.equal(eventReads, 0);
});

test("the D1 range read returns events only, keyed by offset", async () => {
  const a = await importIdKey(new Uint8Array(32).fill(93));
  const { binding } = fakeD1();
  const store = new D1BridgeStore(binding);
  await store.ensureSchema();
  const events = await chainOf(a, 5);
  await store.ingestBatch(events, NOW);
  const range = await store.eventsInOffsetRange(2, 4);
  assert.deepEqual([...range.keys()], [2, 3, 4]);
  for (const [offset, event] of range) {
    const expected = await store.storedEvent(a.publicHex, offset - 1);
    assert.equal(event.id, expected?.id);
    assert.deepEqual([...event.bytes], [...(expected?.bytes ?? [])]);
  }
  assert.equal((await store.eventsInOffsetRange(6, 9)).size, 0);
});
