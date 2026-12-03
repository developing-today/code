// Slice 3 of #15538: the D1 bridge store appends and reads an event
// plus its chain head through an explicit per-tenant D1 binding, and
// a second tenant binding cannot read the first tenant's event.
//
// Oracle: the #15538 acceptance criterion — exact event bytes and
// chain head are returned only by the binding used for append. The
// fake below implements the same async prepare/bind/run/all/first
// surface as a D1 binding, backed by two independent in-memory
// SQLite databases, so "the other tenant's database" is a separate
// object by construction, exactly as per-tenant D1 databases are.
import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { D1BridgeStore, type D1Binding, type D1BoundStatement } from "../src/d1-bridge-store.ts";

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
        const results = db.prepare(query).all(...(values as never[])) as T[];
        return { results };
      },
      async first<T extends Record<string, unknown>>() {
        const row = db.prepare(query).get(...(values as never[])) as T | undefined;
        return row ?? null;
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

const AUTHOR = "aa".repeat(32);
const EVENT_ID = "bb".repeat(32);
const EVENT_BYTES = new TextEncoder().encode("signed-event-bytes-0");

test("append/read/head round trip through one tenant binding; the other binding reads nothing", async () => {
  const tenantA = new D1BridgeStore(fakeD1Binding());
  const tenantB = new D1BridgeStore(fakeD1Binding());
  await tenantA.ensureSchema();
  await tenantB.ensureSchema();

  const head = await tenantA.appendEvent({ author: AUTHOR, seq: 0, id: EVENT_ID, bytes: EVENT_BYTES });
  assert.deepEqual(head, { next_seq: 1, head: EVENT_ID });

  const stored = await tenantA.storedEvent(AUTHOR, 0);
  assert.ok(stored !== null, "tenant A binding must read the appended event");
  assert.equal(stored.id, EVENT_ID);
  assert.deepEqual(stored.bytes, EVENT_BYTES);

  const headA = await tenantA.chainHead(AUTHOR);
  assert.deepEqual(headA, { next_seq: 1, head: EVENT_ID });

  // The isolation oracle: the second tenant's binding — a separate
  // database — holds no event and no head for this author.
  assert.equal(await tenantB.storedEvent(AUTHOR, 0), null);
  assert.deepEqual(await tenantB.chainHead(AUTHOR), { next_seq: 0, head: null });
});

test("a non-contiguous append is refused, never silently stored", async () => {
  const store = new D1BridgeStore(fakeD1Binding());
  await store.ensureSchema();
  await assert.rejects(store.appendEvent({ author: AUTHOR, seq: 1, id: EVENT_ID, bytes: EVENT_BYTES }), /sequence_gap/);
  assert.equal(await store.storedEvent(AUTHOR, 1), null);
});

const AUTHOR_B = "cc".repeat(32);

function eventId(author: string, seq: number): string {
  return `${author.slice(0, 2)}${seq.toString(16).padStart(2, "0")}`.repeat(16);
}

async function seeded(): Promise<D1BridgeStore> {
  const store = new D1BridgeStore(fakeD1Binding());
  await store.ensureSchema();
  // Appended out of author order: the reads must sort, not echo.
  for (const author of [AUTHOR_B, AUTHOR]) {
    for (let seq = 0; seq < 3; seq++) {
      await store.appendEvent({
        author,
        seq,
        id: eventId(author, seq),
        bytes: new TextEncoder().encode(`${author.slice(0, 2)}-${seq}`),
      });
    }
  }
  return store;
}

test("known authors and heads cover every author, sorted (#15538 pull leg)", async () => {
  const store = await seeded();
  assert.deepEqual(await store.knownAuthors(), [AUTHOR, AUTHOR_B]);
  assert.deepEqual(await store.heads(), [
    { author: AUTHOR, next_seq: 3, head: eventId(AUTHOR, 2) },
    { author: AUTHOR_B, next_seq: 3, head: eventId(AUTHOR_B, 2) },
  ]);
  const unknown = "dd".repeat(32);
  assert.deepEqual(await store.heads([unknown]), [{ author: unknown, next_seq: 0, head: null }]);
});

test("eventsFrom pages stored events beyond each frontier in (author, seq) order (#15538 pull leg)", async () => {
  const store = await seeded();
  const keys = (page: { events: { author: string; seq: number }[] }) =>
    page.events.map((e) => `${e.author.slice(0, 2)}:${e.seq}`);

  let page = await store.eventsFrom(new Map(), 10);
  assert.deepEqual(keys(page), ["aa:0", "aa:1", "aa:2", "cc:0", "cc:1", "cc:2"]);
  assert.equal(page.more, false);
  assert.equal(new TextDecoder().decode(page.events[4].bytes), "cc-1");

  page = await store.eventsFrom(new Map([[AUTHOR, 2]]), 2);
  assert.deepEqual(keys(page), ["aa:2", "cc:0"]);
  assert.equal(page.more, true, "cc:1 and cc:2 remain");

  // A full page ending exactly at one author's tail still reports the
  // next author's events as more.
  page = await store.eventsFrom(new Map(), 3);
  assert.deepEqual(keys(page), ["aa:0", "aa:1", "aa:2"]);
  assert.equal(page.more, true);

  page = await store.eventsFrom(
    new Map([
      [AUTHOR, 3],
      [AUTHOR_B, 1],
    ]),
    2,
  );
  assert.deepEqual(keys(page), ["cc:1", "cc:2"]);
  assert.equal(page.more, false, "the page ends at the last stored event");

  page = await store.eventsFrom(
    new Map([
      [AUTHOR, 3],
      [AUTHOR_B, 3],
    ]),
    5,
  );
  assert.deepEqual(page, { events: [], more: false });

  await assert.rejects(store.eventsFrom(new Map(), 0), /maxEvents/);
});

test("eventsFrom reads only the binding it was given (#15538)", async () => {
  const store = await seeded();
  const other = new D1BridgeStore(fakeD1Binding());
  await other.ensureSchema();
  assert.equal((await store.eventsFrom(new Map(), 100)).events.length, 6);
  assert.deepEqual(await other.eventsFrom(new Map(), 100), { events: [], more: false });
  assert.deepEqual(await other.knownAuthors(), []);
});
