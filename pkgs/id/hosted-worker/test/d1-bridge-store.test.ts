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
import { readFileSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";
import { hexToBytes } from "../src/ed25519.ts";
import { decodeEvent } from "../src/event.ts";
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

test("topic authors match the shared native TopicStore fixture before and after a fork", async () => {
  const fixture = JSON.parse(
    readFileSync(new URL("../../tests/fixtures/tenant-d1-topic-author.json", import.meta.url), "utf8"),
  ) as {
    schema: string;
    topic_hex: string;
    other_topic_hex: string;
    expected: {
      topic_before_fork: string[];
      topic_after_fork: string[];
      other_topic_before_fork: string[];
      other_topic_after_fork: string[];
    };
    events: { name: string; bytes_hex: string }[];
  };
  assert.equal(fixture.schema, "tenant-d1-topic-author/v1");

  const events = await Promise.all(
    fixture.events.map(async ({ name, bytes_hex }) => ({ name, event: await decodeEvent(hexToBytes(bytes_hex)) })),
  );
  const byName = new Map(events.map(({ name, event }) => [name, event]));
  const d1 = new D1BridgeStore(fakeD1Binding());
  await d1.ensureSchema();

  const beforeFork = events.filter(({ name }) => name !== "alice_rival1").map(({ event }) => event);
  assert.ok((await d1.ingestBatch(beforeFork, 0)).every((outcome) => outcome.kind === "accepted"));
  const topic = hexToBytes(fixture.topic_hex);
  const otherTopic = hexToBytes(fixture.other_topic_hex);
  assert.deepEqual(await d1.authorsIn(topic), fixture.expected.topic_before_fork);
  assert.deepEqual(await d1.authorsIn(otherTopic), fixture.expected.other_topic_before_fork);

  const rival = byName.get("alice_rival1");
  assert.ok(rival);
  assert.deepEqual(await d1.ingestBatch([rival], 1), [{ kind: "fork", author: rival.authorHex, seq: 1 }]);
  assert.deepEqual(await d1.authorsIn(topic), fixture.expected.topic_after_fork);
  assert.deepEqual(await d1.authorsIn(otherTopic), fixture.expected.other_topic_after_fork);
  await assert.rejects(d1.authorsIn(new Uint8Array(31)), /32-byte hash/);
});

// Oracle: the same fixture the native store-traits test consumes; every listed operation must
// reject with the declared code, operation id, and reason at the hosted D1 boundary.
test("unsupported store-trait operations use the shared typed refusal contract", async () => {
  const fixture = JSON.parse(
    readFileSync(new URL("../../tests/fixtures/tenant-d1-topic-author.json", import.meta.url), "utf8"),
  ) as {
    unsupported_trait_contract: {
      schema: string;
      operations: {
        operation: string;
        hosted_method: string;
        native_result: string;
        hosted_code: string;
        reason: string;
      }[];
    };
  };
  const contract = fixture.unsupported_trait_contract;
  assert.equal(contract.schema, "tenant-d1-store-traits-unsupported/v1");
  assert.equal(contract.operations.length, 5, "matrix covers every unsupported trait method");
  const store = new D1BridgeStore(fakeD1Binding());
  const args: Record<string, unknown[]> = {
    pruneEntriesTx: [AUTHOR, 0],
    associateTx: [new Uint8Array(32), AUTHOR],
    removeTx: [new Uint8Array(32), AUTHOR],
    resolveTopics: [AUTHOR],
    topics: [],
  };
  const dynamicStore = store as unknown as Record<string, (...args: unknown[]) => Promise<unknown>>;

  for (const operation of contract.operations) {
    assert.equal(operation.native_result, "TraitStoreError::Unsupported");
    const method = dynamicStore[operation.hosted_method];
    if (typeof method !== "function") {
      assert.fail(`${operation.hosted_method} is exposed at the D1 boundary`);
    }
    await assert.rejects(
      method.apply(store, args[operation.hosted_method] ?? []),
      (error: unknown) => {
        if (!(error instanceof Error)) return false;
        const typed = error as Error & { code?: unknown; operation?: unknown; reason?: unknown };
        return (
          typed.code === operation.hosted_code &&
          typed.operation === operation.operation &&
          typed.reason === operation.reason
        );
      },
      `${operation.hosted_method} returns the shared typed unsupported refusal`,
    );
  }
});

const RIVAL_ID = "ff".repeat(32);
const RIVAL_BYTES = new TextEncoder().encode("aa-1-rival");

test("a recorded fork keeps both headers, freezes the chain and is reported (#15538 fork state)", async () => {
  const store = await seeded();
  const stored = await store.storedEvent(AUTHOR, 1);
  assert.ok(stored !== null);

  const head = await store.recordFork(
    AUTHOR,
    1,
    { id: stored.id, bytes: stored.bytes },
    { id: RIVAL_ID, bytes: RIVAL_BYTES },
  );
  assert.deepEqual(head, { next_seq: 1, head: eventId(AUTHOR, 0) }, "the applied prefix stops before the fork");
  assert.deepEqual(await store.chainHead(AUTHOR), head);
  assert.equal(await store.isFrozen(AUTHOR), true);
  assert.equal(await store.isFrozen(AUTHOR_B), false);

  assert.deepEqual(await store.conflictReports(), [
    {
      id: `fork:${AUTHOR}:1:${eventId(AUTHOR, 1)}:${RIVAL_ID}`,
      author: AUTHOR,
      seq: 1,
      event_ids: [eventId(AUTHOR, 1), RIVAL_ID],
    },
  ]);
  assert.equal(await store.isPresent(RIVAL_ID), true, "a proof header is present");
  assert.equal(await store.isPresent(eventId(AUTHOR, 2)), true, "events past the fork stay stored");
  assert.equal(await store.isPresent("ee".repeat(32)), false);

  // The sync set carries the rival header once, beside the stored
  // events, so a pulling peer learns of the fork.
  const page = await store.eventsFrom(new Map([[AUTHOR_B, 3]]), 10);
  assert.deepEqual(
    page.events.map((e) => [e.seq, e.id]),
    [
      [0, eventId(AUTHOR, 0)],
      [1, eventId(AUTHOR, 1)],
      [1, RIVAL_ID],
      [2, eventId(AUTHOR, 2)],
    ],
  );
  assert.deepEqual(page.events[2].bytes, RIVAL_BYTES);
  assert.equal(page.more, false);
  assert.equal((await store.eventsFrom(new Map([[AUTHOR_B, 3]]), 2)).more, true);

  await assert.rejects(
    store.appendEvent({ author: AUTHOR, seq: 3, id: "ee".repeat(32), bytes: RIVAL_BYTES }),
    /frozen/,
  );
});

test("a fork ahead of the stored run lets the prefix grow up to it, then refuses (#15538 fork state)", async () => {
  const store = await seeded();
  const ahead = { id: "e1".repeat(32), bytes: new TextEncoder().encode("cc-5-a") };
  const rival = { id: "e2".repeat(32), bytes: new TextEncoder().encode("cc-5-b") };
  assert.deepEqual(await store.recordFork(AUTHOR_B, 5, ahead, rival), { next_seq: 3, head: eventId(AUTHOR_B, 2) });

  for (const seq of [3, 4]) {
    await store.appendEvent({ author: AUTHOR_B, seq, id: eventId(AUTHOR_B, seq), bytes: new Uint8Array([seq]) });
  }
  assert.deepEqual(await store.chainHead(AUTHOR_B), { next_seq: 5, head: eventId(AUTHOR_B, 4) });
  await assert.rejects(store.appendEvent({ author: AUTHOR_B, seq: 5, id: ahead.id, bytes: ahead.bytes }), /frozen/);

  // A lower fork moves the freeze point down.
  const low = await store.recordFork(
    AUTHOR_B,
    2,
    { id: eventId(AUTHOR_B, 2), bytes: new TextEncoder().encode("cc-2") },
    { id: "e3".repeat(32), bytes: new TextEncoder().encode("cc-2-rival") },
  );
  assert.deepEqual(low, { next_seq: 2, head: eventId(AUTHOR_B, 1) });
  assert.deepEqual(
    (await store.conflictReports()).map((r) => r.seq),
    [2, 5],
  );
});

test("a malformed fork is refused and records nothing (#15538 fork state)", async () => {
  const store = await seeded();
  const one = { id: RIVAL_ID, bytes: RIVAL_BYTES };
  await assert.rejects(store.recordFork(AUTHOR, 1, one, one), /two distinct/);
  await assert.rejects(store.recordFork(AUTHOR, -1, one, { id: "e4".repeat(32), bytes: RIVAL_BYTES }), /malformed/);
  await assert.rejects(store.recordFork(AUTHOR, 1, one, { id: "e4".repeat(32), bytes: new Uint8Array() }), /malformed/);
  assert.deepEqual(await store.conflictReports(), []);
  assert.equal(await store.isFrozen(AUTHOR), false);
});

const AUTHOR_W = "dd".repeat(32);
const waitingEvent = (seq: number, id: string) => ({
  author: AUTHOR_W,
  seq,
  id,
  bytes: new TextEncoder().encode(`dd-${seq}-${id.slice(0, 2)}`),
});

test("a held event waits only for missing dependencies and is released when they arrive (#15538 waiting)", async () => {
  const store = await seeded();
  const presentDep = eventId(AUTHOR, 0);
  const missingDep = "e7".repeat(32);
  const held = waitingEvent(0, "d0".repeat(32));

  assert.equal(await store.holdEvent(held, [presentDep, missingDep, missingDep], false, 1_000), "held");
  assert.equal(await store.holdEvent(held, [missingDep], false, 2_000), "already");
  let row = await store.waitingEvent(held.id);
  assert.ok(row !== null);
  assert.deepEqual(row.deps, [missingDep], "a present dependency is not waited for");
  assert.equal(row.arrivedAt, 1_000);
  assert.equal(await store.isPresent(held.id), false, "a waiting event is not present");
  assert.deepEqual(await store.releasable(), []);

  // The waiting event is in the sync set and its author is known.
  assert.ok((await store.knownAuthors()).includes(AUTHOR_W));
  const page = await store.eventsFrom(
    new Map([
      [AUTHOR, 3],
      [AUTHOR_B, 3],
    ]),
    10,
  );
  assert.deepEqual(
    page.events.map((e) => e.id),
    [held.id],
  );

  // The dependency arrives as a fork proof header: present, so the
  // held event becomes releasable.
  await store.recordFork(
    AUTHOR_B,
    9,
    { id: missingDep, bytes: new Uint8Array([1]) },
    { id: "e8".repeat(32), bytes: new Uint8Array([2]) },
  );
  row = await store.waitingEvent(held.id);
  assert.deepEqual(row?.deps, []);
  assert.deepEqual(
    (await store.releasable()).map((e) => e.id),
    [held.id],
  );

  // Applying it ends its wait.
  await store.appendEvent(held);
  assert.equal(await store.waitingEvent(held.id), null);
  assert.deepEqual(await store.releasable(), []);
  assert.equal(await store.isPresent(held.id), true);
});

test("releasable events come in arrival order; parked ones and stored dependencies are handled (#15538 waiting)", async () => {
  const store = await seeded();
  const dep = waitingEvent(0, "d0".repeat(32));
  const later = waitingEvent(1, "d1".repeat(32));
  const parked = waitingEvent(2, "d2".repeat(32));
  const first = waitingEvent(3, "d3".repeat(32));
  assert.equal(await store.holdEvent(later, [dep.id], false, 10), "held");
  assert.equal(await store.holdEvent(parked, [], true, 11), "held");
  assert.equal(await store.holdEvent(first, [dep.id], false, 12), "held");
  assert.deepEqual(await store.releasable(), [], "both wait for the same dependency; the parked one never releases");

  await store.appendEvent(dep);
  assert.deepEqual(
    (await store.releasable()).map((e) => e.seq),
    [1, 3],
    "arrival order, not sequence order of arrival",
  );
  const arrivals = (await store.releasable()).map((e) => e.arrival);
  assert.ok(arrivals[0] < arrivals[1]);
  assert.equal((await store.waitingEvent(parked.id))?.parked, true);

  await store.dropWaiting(later.id);
  assert.deepEqual(
    (await store.releasable()).map((e) => e.seq),
    [3],
  );
});

test("the waiting set honours the per-author and total limits and expires by age (#15538 waiting)", async () => {
  const store = await seeded();
  const limits = { perAuthor: 2, total: 3, maxAgeMs: 100 };
  assert.equal(await store.holdEvent(waitingEvent(5, "a5".repeat(32)), [], true, 0, limits), "held");
  assert.equal(await store.holdEvent(waitingEvent(6, "a6".repeat(32)), [], true, 50, limits), "held");
  assert.equal(await store.holdEvent(waitingEvent(7, "a7".repeat(32)), [], true, 60, limits), "full", "per author");
  const other = { ...waitingEvent(4, "b4".repeat(32)), author: "ee".repeat(32) };
  assert.equal(await store.holdEvent(other, [], true, 70, limits), "held");
  const third = { ...waitingEvent(4, "c4".repeat(32)), author: "ef".repeat(32) };
  assert.equal(await store.holdEvent(third, [], true, 80, limits), "full", "total");

  assert.deepEqual(await store.expireWaiting(120, limits.maxAgeMs), ["a5".repeat(32)]);
  assert.equal(await store.waitingEvent("a5".repeat(32)), null);
  assert.ok((await store.waitingEvent("a6".repeat(32))) !== null);
  assert.equal(await store.holdEvent(third, [], true, 130, limits), "held", "expiry frees room");
});

test("ensureSchema batches DDL and heads/heldEvent/releasable avoid N+1 D1 queries", async () => {
  const inner = fakeD1Binding();
  let prepares = 0;
  let batches = 0;
  const counting: D1Binding = {
    prepare(query: string) {
      prepares += 1;
      return inner.prepare(query);
    },
    batch<T>(statements: D1BoundStatement[]) {
      batches += 1;
      return inner.batch<T>(statements);
    },
  };
  const store = new D1BridgeStore(counting);
  await store.ensureSchema();
  assert.equal(batches, 1, "ensureSchema should send all DDL statements in one batch");

  const authorC = "dd".repeat(32);
  for (const author of [AUTHOR, AUTHOR_B, authorC]) {
    await store.appendEvent({ author, seq: 0, id: eventId(author, 0), bytes: EVENT_BYTES });
  }
  await store.holdEvent({ author: AUTHOR, seq: 2, id: "e2".repeat(32), bytes: EVENT_BYTES }, [], false, 10);
  await store.holdEvent({ author: AUTHOR_B, seq: 2, id: "e3".repeat(32), bytes: EVENT_BYTES }, [], false, 11);

  prepares = 0;
  const allHeads = await store.heads();
  assert.equal(allHeads.length, 3);
  assert.equal(prepares, 2, "heads() should run knownAuthors + bridge_chains without N+1 queries");

  prepares = 0;
  const subsetHeads = await store.heads([authorC, AUTHOR, "ff".repeat(32)]);
  assert.equal(subsetHeads.length, 3);
  assert.equal(subsetHeads[0].next_seq, 1);
  assert.equal(subsetHeads[2].next_seq, 0);
  assert.equal(prepares, 1, "heads(authors) should resolve multiple authors in one IN query");

  prepares = 0;
  const held = await store.heldEvent("e3".repeat(32));
  assert.ok(held !== null);
  assert.equal(held.author, AUTHOR_B);
  assert.equal(prepares, 1, "heldEvent() should probe all three tables in one UNION ALL query");

  prepares = 0;
  const ready = await store.releasable();
  assert.equal(ready.length, 2);
  assert.deepEqual(ready[0].deps, []);
  assert.equal(prepares, 1, "releasable() should fetch all ready waiting rows in one query");
});

test("heldIds checks a whole batch in one query per 99 ids (#29742, #29915)", async () => {
  const inner = fakeD1Binding();
  let prepares = 0;
  const counting: D1Binding = {
    prepare(query: string) {
      prepares += 1;
      return inner.prepare(query);
    },
    batch<T>(statements: D1BoundStatement[]) {
      return inner.batch<T>(statements);
    },
  };
  const store = new D1BridgeStore(counting);
  await store.ensureSchema();
  await store.appendEvent({ author: AUTHOR, seq: 0, id: eventId(AUTHOR, 0), bytes: EVENT_BYTES });
  await store.holdEvent({ author: AUTHOR_B, seq: 2, id: "e3".repeat(32), bytes: EVENT_BYTES }, [], false, 11);
  await inner
    .prepare("INSERT INTO bridge_proof_headers (id, author, seq, bytes) VALUES (?, ?, ?, ?)")
    .bind("e4".repeat(32), AUTHOR_B, 5, EVENT_BYTES)
    .run();

  const absent = Array.from({ length: 110 }, (_, i) => i.toString(16).padStart(64, "0"));
  const asked = [eventId(AUTHOR, 0), ...absent, "e3".repeat(32), "e4".repeat(32), eventId(AUTHOR, 0)];
  prepares = 0;
  const held = await store.heldIds(asked);
  assert.deepEqual([...held].sort(), [eventId(AUTHOR, 0), "e3".repeat(32), "e4".repeat(32)].sort());
  assert.equal(prepares, 2, "113 distinct ids are two queries, not one per id");
  prepares = 0;
  await store.heldIds(asked.slice(0, 64));
  assert.equal(prepares, 1, "a 64-event push is one query");
  for (const id of asked) assert.equal(held.has(id), (await store.heldEvent(id)) !== null, id);
  assert.equal((await store.heldIds([])).size, 0);
});

test("heldEventsById reads a whole want with its bytes, as heldEvent would (#29745)", async () => {
  const inner = fakeD1Binding();
  let prepares = 0;
  const counting: D1Binding = {
    prepare(query: string) {
      prepares += 1;
      return inner.prepare(query);
    },
    batch<T>(statements: D1BoundStatement[]) {
      return inner.batch<T>(statements);
    },
  };
  const store = new D1BridgeStore(counting);
  await store.ensureSchema();
  await store.appendEvent({ author: AUTHOR, seq: 0, id: eventId(AUTHOR, 0), bytes: EVENT_BYTES });
  await store.holdEvent(
    { author: AUTHOR_B, seq: 2, id: "e3".repeat(32), bytes: new Uint8Array([3, 3]) },
    [],
    false,
    11,
  );
  await inner
    .prepare("INSERT INTO bridge_proof_headers (id, author, seq, bytes) VALUES (?, ?, ?, ?)")
    .bind("e4".repeat(32), AUTHOR_B, 5, new Uint8Array([4]))
    .run();
  // The same id as a proof header and a waiting event: the header wins.
  await inner
    .prepare("INSERT INTO bridge_proof_headers (id, author, seq, bytes) VALUES (?, ?, ?, ?)")
    .bind("e3".repeat(32), AUTHOR_B, 2, new Uint8Array([9]))
    .run();

  const absent = Array.from({ length: 100 }, (_, i) => i.toString(16).padStart(64, "0"));
  const asked = ["e3".repeat(32), ...absent, eventId(AUTHOR, 0), "e4".repeat(32)];
  prepares = 0;
  const found = await store.heldEventsById(asked);
  assert.equal(prepares, 2, "103 ids are two queries");
  assert.equal(found.size, 3);
  for (const id of asked) assert.deepEqual(found.get(id) ?? null, await store.heldEvent(id), id);
  assert.deepEqual([...(found.get("e3".repeat(32))?.bytes ?? [])], [9]);
});

test("a pull page over 30 authors is one tops read and one group read, not 31 (#29765, #30045)", async () => {
  const inner = fakeD1Binding();
  let prepares = 0;
  const counting: D1Binding = {
    prepare(query: string) {
      prepares += 1;
      return inner.prepare(query);
    },
    batch<T>(statements: D1BoundStatement[]) {
      return inner.batch<T>(statements);
    },
  };
  const store = new D1BridgeStore(counting);
  await store.ensureSchema();
  const authors = Array.from({ length: 30 }, (_, i) => (i + 16).toString(16).repeat(32));
  for (const author of authors) {
    await store.appendEvent({ author, seq: 0, id: eventId(author, 0), bytes: EVENT_BYTES });
  }
  prepares = 0;
  const page = await store.eventsFrom(new Map(), 64);
  assert.equal(page.events.length, 30);
  assert.equal(page.more, false);
  assert.deepEqual(
    page.events.map((e) => e.author),
    [...authors].sort(),
  );
  assert.equal(prepares, 2);
});

test("a pull page over 120 authors is one tops read and three group reads (#30045)", async () => {
  const inner = fakeD1Binding();
  let prepares = 0;
  const counting: D1Binding = {
    prepare(query: string) {
      prepares += 1;
      return inner.prepare(query);
    },
    batch<T>(statements: D1BoundStatement[]) {
      return inner.batch<T>(statements);
    },
  };
  const store = new D1BridgeStore(counting);
  await store.ensureSchema();
  const authors = Array.from({ length: 120 }, (_, i) => (i + 16).toString(16).repeat(32));
  for (const author of authors) {
    await store.appendEvent({ author, seq: 0, id: eventId(author, 0), bytes: EVENT_BYTES });
    await store.appendEvent({ author, seq: 1, id: eventId(author, 1), bytes: EVENT_BYTES });
  }
  // Frontiers past seq 0 for half the authors: each part still reads
  // only its own author from its own frontier.
  const positions = new Map(authors.filter((_, i) => i % 2 === 0).map((a) => [a, 1]));
  prepares = 0;
  const page = await store.eventsFrom(positions, 512);
  assert.equal(prepares, 4);
  assert.equal(page.more, false);
  const expected = [...authors].sort().flatMap((a) => (positions.has(a) ? [`${a}:1`] : [`${a}:0`, `${a}:1`]));
  assert.deepEqual(
    page.events.map((e) => `${e.author}:${e.seq}`),
    expected,
  );
  // A page that fills mid-group stops there and says more remains.
  const short = await store.eventsFrom(positions, 70);
  assert.equal(short.events.length, 70);
  assert.equal(short.more, true);
  assert.deepEqual(
    short.events.map((e) => `${e.author}:${e.seq}`),
    expected.slice(0, 70),
  );
});

test("bucketKeysMany reads 33 buckets a query, each bound once (#30012)", async () => {
  const inner = fakeD1Binding();
  let prepares = 0;
  const counting: D1Binding = {
    prepare(query: string) {
      prepares += 1;
      return inner.prepare(query);
    },
    batch<T>(statements: D1BoundStatement[]) {
      return inner.batch<T>(statements);
    },
  };
  const store = new D1BridgeStore(counting);
  await store.ensureSchema();
  const authors = Array.from({ length: 40 }, (_, i) => (i + 1).toString(16).padStart(64, "a"));
  const idOf = (author: string) => `e${author.slice(1)}`;
  for (const author of authors) {
    await store.appendEvent({ author, seq: 0, id: idOf(author), bytes: EVENT_BYTES });
  }
  prepares = 0;
  const keys = await store.bucketKeysMany(authors.map((author) => ({ author, bucket: 0 })));
  assert.equal(prepares, 2, "40 buckets are two queries");
  for (const author of authors) {
    assert.deepEqual(keys.get(`${author}/0`), [{ author, seq: 0, id: idOf(author) }]);
  }
  assert.deepEqual((await store.bucketKeysMany([{ author: authors[0], bucket: 1 }])).get(`${authors[0]}/1`), []);
});
