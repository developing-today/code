// Pull windows (#31335): a caller with many authors sends only one
// window of positions a page and follows `x-bridge-next-from`.
//
// Oracle: the events a windowed pull loop receives through the real
// `/v1/bridge/pull` route equal the sync set beyond the caller's
// frontiers, each exactly once, for window and page sizes that cut
// authors and windows at every point.

import assert from "node:assert/strict";
import { test } from "node:test";
import { DatabaseSync } from "node:sqlite";
import { authTranscript, bodyHashHex } from "../src/bridge-auth.ts";
import { BridgeRevocationRegistry } from "../src/bridge-admission.ts";
import { decodeBatch } from "../src/bridge-session.ts";
import { BRIDGE_SCHEMA, BridgeStore } from "../src/bridge-store.ts";
import { D1BridgeStore, type D1Binding, type D1BoundStatement } from "../src/d1-bridge-store.ts";
import { bytesToHex, importIdKey, type IdKey } from "../src/ed25519.ts";
import { parseEvent, signEvent, type SignedEvent } from "../src/event.ts";
import { HDR_BINDING, HDR_IROH, HDR_JURISDICTION, HDR_ROUTED, UserDO } from "../src/user-do.ts";

const BINDING = "cccccccccccccccccccccccccccccccc";
const LIMITS = { maxEventBytes: 65536, maxBatchEvents: 512, maxBatchBytes: 1 << 20, maxWantIds: 512 };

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

function routed(path: string, irohHex: string, init: RequestInit = {}): Request {
  const headers = new Headers(init.headers);
  headers.set(HDR_BINDING, BINDING);
  headers.set(HDR_JURISDICTION, "us");
  headers.set(HDR_ROUTED, "restricted");
  headers.set(HDR_IROH, irohHex);
  return new Request("https://do" + path, { ...init, headers });
}

async function chainOf(key: IdKey, count: number): Promise<SignedEvent[]> {
  const events: SignedEvent[] = [];
  for (let seq = 0; seq < count; seq++) {
    events.push(
      await signEvent(key, {
        seq,
        backlink: seq === 0 ? null : events[seq - 1]!.idBytes,
        kind: "message",
        body: new TextEncoder().encode(`body ${seq}`),
      }),
    );
  }
  return events;
}

async function world() {
  const sql = fakeSql();
  const doA = new UserDO(
    {
      id: { name: BINDING },
      storage: { sql },
      blockConcurrencyWhile: async <T>(fn: () => Promise<T>): Promise<T> => fn(),
    } as never,
    {} as never,
  );
  const store = new BridgeStore(sql as never);
  const nowMs = Date.now();
  new BridgeRevocationRegistry(store).synchronize([], {
    bindingId: BINDING,
    sequence: 1,
    issuedAtMs: nowMs - 1_000,
    expiresAtMs: nowMs + 3_600_000,
  });
  const all: SignedEvent[] = [];
  for (let n = 0; n < 24; n++) {
    const chain = await chainOf(await importIdKey(new Uint8Array(32).fill(100 + n)), 1 + (n % 4));
    store.ingestBatch(chain, nowMs);
    all.push(...chain);
  }
  return { doA, all, key: await importIdKey(new Uint8Array(32).fill(99)) };
}

async function pull(doA: UserDO, key: IdKey, body: unknown) {
  const raw = new TextEncoder().encode(JSON.stringify(body));
  const c = await doA.fetch(routed("/v1/bridge/challenge", key.publicHex));
  const { nonce } = (await c.json()) as { nonce: string };
  const signature = await key.sign(authTranscript(BINDING, nonce, "pull", bodyHashHex(raw)));
  const res = await doA.fetch(
    routed("/v1/bridge/pull", key.publicHex, {
      method: "POST",
      headers: { "x-id-nonce": nonce, "x-id-proof": bytesToHex(signature), "x-bridge-heads-at-end": "1" },
      body: raw as BodyInit,
    }),
  );
  assert.equal(res.status, 200, await res.clone().text());
  return {
    events: decodeBatch(new Uint8Array(await res.arrayBuffer()), LIMITS).map((b) => parseEvent(b)),
    more: res.headers.get("x-bridge-more") === "1",
    nextFrom: res.headers.get("x-bridge-next-from"),
  };
}

test("a windowed pull loop receives exactly the events beyond its frontiers", async () => {
  const { doA, all, key } = await world();
  const authors = [...new Set(all.map((e) => e.authorHex))].sort();
  // The caller holds every third author, part way along.
  const held = new Map<string, number>();
  authors.forEach((a, i) => {
    if (i % 3 === 0) held.set(a, i % 2);
  });
  const due = all.filter((e) => e.seq >= (held.get(e.authorHex) ?? 0)).map((e) => e.id);
  for (const [windowSize, maxEvents] of [
    [1, 1],
    [2, 3],
    [3, 5],
    [50, 4],
    [2, 512],
  ] as const) {
    const positions = new Map(held);
    const received: string[] = [];
    let from: string | null = null;
    for (let calls = 0; ; calls++) {
      assert.ok(calls < 500, "the loop did not end");
      const mine = [...positions.keys()].sort().filter((a) => from === null || a >= from);
      const window = mine.slice(0, windowSize);
      const until = mine[windowSize];
      const page = await pull(doA, key, {
        positions: window.map((author) => ({ author, next_seq: positions.get(author) })),
        max_events: maxEvents,
        ...(from === null ? {} : { from }),
        ...(until === undefined ? {} : { until }),
      });
      for (const e of page.events) {
        received.push(e.id);
        positions.set(e.authorHex, Math.max(positions.get(e.authorHex) ?? 0, e.seq + 1));
      }
      if (!page.more) break;
      assert.ok(page.nextFrom !== null, "a page with more names where the next starts");
      from = page.nextFrom;
    }
    assert.deepEqual(received.slice().sort(), due.slice().sort(), `window ${windowSize}, page ${maxEvents}`);
    assert.equal(new Set(received).size, received.length, "an event arrived twice");
  }
});

test("a pull without a window is answered as before, and a bad window is refused", async () => {
  const { doA, all, key } = await world();
  const page = await pull(doA, key, { positions: [] });
  assert.equal(page.events.length, all.length);
  assert.equal(page.more, false);
  for (const bad of [{ from: 7 }, { until: ["x"] }, { from: "b", until: "a" }, { from: "a".repeat(300) }]) {
    const raw = new TextEncoder().encode(JSON.stringify({ positions: [], ...bad }));
    const c = await doA.fetch(routed("/v1/bridge/challenge", key.publicHex));
    const { nonce } = (await c.json()) as { nonce: string };
    const signature = await key.sign(authTranscript(BINDING, nonce, "pull", bodyHashHex(raw)));
    const res = await doA.fetch(
      routed("/v1/bridge/pull", key.publicHex, {
        method: "POST",
        headers: { "x-id-nonce": nonce, "x-id-proof": bytesToHex(signature) },
        body: raw as BodyInit,
      }),
    );
    assert.equal(res.status, 400, JSON.stringify(bad));
  }
});

function fakeD1(): D1Binding {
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

test("the D1 store pages a window as the Durable Object store does", async () => {
  const sql = fakeSql();
  for (const statement of BRIDGE_SCHEMA) sql.exec(statement);
  const durable = new BridgeStore(sql as never);
  const d1 = new D1BridgeStore(fakeD1());
  await d1.ensureSchema();
  const all: SignedEvent[] = [];
  for (let n = 0; n < 12; n++) {
    const chain = await chainOf(await importIdKey(new Uint8Array(32).fill(140 + n)), 1 + (n % 3));
    durable.ingestBatch(chain, Date.now());
    await d1.ingestBatch(chain, Date.now());
    all.push(...chain);
  }
  const authors = [...new Set(all.map((e) => e.authorHex))].sort();
  for (let trial = 0; trial < 30; trial++) {
    const positions = new Map(authors.filter((_, i) => (i + trial) % 2 === 0).map((a, i) => [a, (i + trial) % 3]));
    const lo = trial % authors.length;
    const hi = lo + 1 + (trial % 5);
    const window = {
      ...(trial % 3 === 0 ? {} : { from: authors[lo]! }),
      ...(hi < authors.length && trial % 4 !== 0 ? { until: authors[hi]! } : {}),
    };
    const max = 1 + (trial % 6);
    const a = durable.eventsFrom(positions, max, window);
    const b = await d1.eventsFrom(positions, max, window);
    assert.deepEqual(
      b.events.map((e) => `${e.author}/${e.seq}`),
      a.events.map((e) => `${e.author}/${e.seq}`),
      `trial ${trial}`,
    );
    assert.equal(b.more, a.more, `trial ${trial} more`);
  }
});
