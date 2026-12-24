// Kept per-author tops and the proof-id author index (#30211): a DO
// pull page reads one row per author instead of three index probes,
// and an author's proof headers by index instead of every fork's.
//
// Oracle: the tops are what the recomputation over the rows says
// (`checkAuthorTops`), and a pull returns the same pages with the kept
// tops built late as with them kept from the start.

import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { test } from "node:test";
import { BRIDGE_SCHEMA, BridgeStore, type WaitingLimits } from "../src/bridge-store.ts";
import { type IdKey, importIdKey } from "../src/ed25519.ts";
import { type SignedEvent, signEvent } from "../src/event.ts";

function makeStore(limits?: WaitingLimits) {
  const db = new DatabaseSync(":memory:");
  const queries: string[] = [];
  const sql = {
    exec(query: string, ...params: unknown[]) {
      queries.push(query);
      const stmt = db.prepare(query);
      if (/^\s*(select|with|explain)/i.test(query)) {
        const rows = stmt.all(...(params as never[])) as Record<string, unknown>[];
        return { toArray: () => rows };
      }
      stmt.run(...(params as never[]));
      return { toArray: () => [] as Record<string, unknown>[] };
    },
  };
  for (const statement of BRIDGE_SCHEMA) sql.exec(statement);
  return { db, queries, sql, store: new BridgeStore(sql as never, limits) };
}

async function key(n: number): Promise<IdKey> {
  return importIdKey(new Uint8Array(32).fill(n));
}

async function chain(k: IdKey, count: number, tag = "b"): Promise<SignedEvent[]> {
  const events: SignedEvent[] = [];
  for (let seq = 0; seq < count; seq++) {
    events.push(
      await signEvent(k, {
        seq,
        backlink: seq === 0 ? null : events[seq - 1]!.idBytes,
        kind: "message",
        body: new TextEncoder().encode(`${tag} ${seq}`),
      }),
    );
  }
  return events;
}

function pullAll(store: BridgeStore, maxEvents: number): string[] {
  const positions = new Map<string, number>();
  const ids: string[] = [];
  for (let page = 0; page < 1000; page++) {
    const { events, more } = store.eventsFrom(positions, maxEvents);
    for (const e of events) {
      ids.push(`${e.author}/${e.seq}/${e.id}`);
      positions.set(e.author, e.seq + 1);
    }
    if (!more) return ids;
  }
  throw new Error("the pull did not end");
}

function topOf(store: BridgeStore, author: string): number | undefined {
  return store.authorTops().find((t) => t.author === author)?.top;
}

test("kept tops follow stores, waits, releases, forks and expiry", async () => {
  const limits: WaitingLimits = { perAuthor: 256, total: 8192, maxAgeMs: 1000 };
  const { store } = makeStore(limits);
  const [a, b, c] = [await key(1), await key(2), await key(3)];
  const ca = await chain(a, 5);
  const cb = await chain(b, 4);
  const cc = await chain(c, 3);
  // a: in order. b: seq 3 waits for 1 and 2, then is released.
  store.ingestBatch(ca, 0);
  store.ingestBatch([cb[0]!, cb[3]!], 0);
  assert.deepEqual(store.checkAuthorTops(), []);
  assert.equal(topOf(store, b.publicHex), 3);
  store.ingestBatch([cb[1]!, cb[2]!], 0);
  assert.deepEqual(store.checkAuthorTops(), []);
  // A fork at a's seq 2.
  const fork = await chain(a, 3, "other");
  store.ingestBatch([fork[2]!], 0);
  assert.deepEqual(store.checkAuthorTops(), []);
  assert.equal(topOf(store, a.publicHex), 4);
  // c: only seq 2 arrives and waits, then expires, so c's top falls.
  store.ingestBatch([cc[2]!], 0);
  assert.equal(topOf(store, c.publicHex), 2);
  store.ingestBatch([cc[0]!], 5000);
  assert.deepEqual(store.checkAuthorTops(), []);
  assert.equal(topOf(store, c.publicHex), 0);
});

test("a store from before the kept tops builds them on its first pull, with the same pages", async () => {
  const kept = makeStore();
  const late = makeStore();
  const all: SignedEvent[] = [];
  for (let n = 1; n <= 12; n++) all.push(...(await chain(await key(n), n % 4 === 0 ? 1 : 6)));
  // Out of order, so some wait first.
  const shuffled = [...all].reverse();
  kept.store.ingestBatch(shuffled, 0);
  late.store.ingestBatch(shuffled, 0);
  // Wipe the late store's tops, as a store from before #30211 has none.
  late.sql.exec("DELETE FROM bridge_author_tops");
  late.sql.exec("DELETE FROM bridge_author_tops_state");
  const lateStore = new BridgeStore(late.sql as never);
  assert.equal(late.db.prepare("SELECT COUNT(*) AS n FROM bridge_author_tops").get()!.n, 0);
  for (const page of [1, 5, 7, 64]) {
    assert.deepEqual(pullAll(lateStore, page), pullAll(kept.store, page), `page size ${page}`);
  }
  assert.deepEqual(lateStore.checkAuthorTops(), []);
  assert.equal(late.db.prepare("SELECT COUNT(*) AS n FROM bridge_author_tops_state").get()!.n, 1);
});

test("a pull page reads the kept tops, not per-author maxima", async () => {
  const { store, queries } = makeStore();
  for (let n = 1; n <= 20; n++) store.ingestBatch(await chain(await key(n), 2), 0);
  store.eventsFrom(new Map(), 8); // builds the tops
  queries.length = 0;
  store.eventsFrom(new Map(), 8);
  assert.equal(queries.filter((q) => /MAX\(seq\)/.test(q)).length, 0);
  assert.equal(queries.filter((q) => /bridge_author_tops/.test(q)).length, 1);
});

test("an author's proof headers are read by the author index", () => {
  const { db } = makeStore();
  const plan = db
    .prepare(
      "EXPLAIN QUERY PLAN SELECT p.author AS author, h.id AS id, h.bytes AS bytes FROM bridge_proof_headers h JOIN bridge_proof_ids p ON p.id = h.id WHERE p.author = ?",
    )
    .all("a")
    .map((r) => String((r as { detail: string }).detail));
  assert.ok(
    plan.some((d) => /bridge_proof_ids_author/.test(d)),
    plan.join("\n"),
  );
});
