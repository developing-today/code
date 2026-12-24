// #15538: the bridge sync session over the tenant D1 event log.
//
// Oracle: the same session against the Durable Object store
// (test/bridge-session.test.ts). Each scenario runs twice from the
// same starting data: once with the server's event log in the
// Durable Object store, once with it in a D1BridgeStore (session
// nonces and resume tokens stay in the Durable Object either way).
// Both runs must give the client the same result and leave both
// sides with the same canonical shape: the protocol code has no
// D1-only path, only a different event store behind it.
import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { BridgeRevocationRegistry } from "../src/bridge-admission.ts";
import { BRIDGE_SCHEMA, BridgeStore } from "../src/bridge-store.ts";
import { D1BridgeStore, type D1Binding, type D1BoundStatement } from "../src/d1-bridge-store.ts";
import { importIdKey, type IdKey } from "../src/ed25519.ts";
import { signEvent, type SignedEvent } from "../src/event.ts";
import {
  BridgeClient,
  BridgeSessionServer,
  type ClientSessionResult,
  type FrameTransport,
  type SyncEventStore,
} from "../src/bridge-session.ts";

const BINDING = "aa".repeat(16);
const NOW = 2_000_000;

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

function makeStore(): BridgeStore {
  const sql = fakeSql();
  for (const statement of BRIDGE_SCHEMA) sql.exec(statement);
  const store = new BridgeStore(sql as never);
  // Admission fails closed without a B02 snapshot; install an empty one.
  new BridgeRevocationRegistry(store).synchronize([], {
    bindingId: BINDING,
    sequence: 1,
    issuedAtMs: NOW - 1_000,
    expiresAtMs: NOW + 3_600_000,
  });
  return store;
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

class End implements FrameTransport {
  peer!: End;
  private msgCbs: ((d: Uint8Array) => void | Promise<void>)[] = [];
  private closeCbs: (() => void)[] = [];
  private pending: Uint8Array[] = [];
  private closedFlag = false;

  send(data: Uint8Array): void {
    const peer = this.peer;
    queueMicrotask(() => peer.receive(data));
  }

  private receive(data: Uint8Array): void {
    // Messages already sent are delivered even if close() raced
    // them, as a real socket flushes before its close completes.
    if (this.msgCbs.length === 0) {
      this.pending.push(data);
      return;
    }
    for (const cb of this.msgCbs) void cb(data);
  }

  onMessage(cb: (d: Uint8Array) => void | Promise<void>): void {
    this.msgCbs.push(cb);
    if (this.pending.length > 0) {
      const pending = this.pending.splice(0);
      queueMicrotask(() => pending.forEach((d) => this.receive(d)));
    }
  }

  onClose(cb: () => void): void {
    this.closeCbs.push(cb);
    if (this.closedFlag) queueMicrotask(cb);
  }

  close(): void {
    if (this.closedFlag) return;
    this.closedFlag = true;
    const peer = this.peer;
    peer.closedFlag = true;
    queueMicrotask(() => {
      for (const cb of this.closeCbs) cb();
      for (const cb of peer.closeCbs) cb();
    });
  }
}

function transportPair(): [End, End] {
  const a = new End();
  const b = new End();
  a.peer = b;
  b.peer = a;
  return [a, b];
}

async function chainOf(key: IdKey, from: number, count: number, prev: SignedEvent | null): Promise<SignedEvent[]> {
  const events: SignedEvent[] = [];
  let backlink = prev;
  for (let seq = from; seq < from + count; seq++) {
    const event = await signEvent(key, {
      seq,
      backlink: backlink ? backlink.idBytes : null,
      kind: "message",
      body: new TextEncoder().encode(`body ${seq}`),
    });
    events.push(event);
    backlink = event;
  }
  return events;
}

/** One server: its host store (nonces, tokens) and its event log. */
interface Server {
  host: BridgeStore;
  events: SyncEventStore;
  canonical(): Promise<unknown>;
  ingest(events: SignedEvent[]): Promise<void>;
}

async function durableServer(): Promise<Server> {
  const host = makeStore();
  return {
    host,
    events: host,
    canonical: async () => host.canonical(),
    ingest: async (events) => void host.ingestBatch(events, NOW),
  };
}

async function d1Server(): Promise<Server> {
  const host = makeStore();
  const d1 = new D1BridgeStore(fakeD1Binding());
  await d1.ensureSchema();
  return {
    host,
    events: d1,
    canonical: () => d1.canonical(),
    ingest: async (events) => void (await d1.ingestBatch(events, NOW)),
  };
}

async function sync(
  server: Server,
  client: BridgeStore,
  key: IdKey,
  resumeToken?: string | null,
): Promise<ClientSessionResult> {
  const [clientEnd, serverEnd] = transportPair();
  new BridgeSessionServer({
    store: server.host,
    events: server.events === server.host ? undefined : server.events,
    bindingId: BINDING,
    irohHex: key.publicHex,
    transport: serverEnd,
    now: () => NOW,
  });
  return new BridgeClient(clientEnd, { store: client, key, bindingId: BINDING, resumeToken, now: () => NOW }).sync();
}

/** Run a scenario against both servers and compare everything. */
async function bothWays(
  scenario: (server: Server, client: BridgeStore) => Promise<ClientSessionResult[]>,
): Promise<{ client: BridgeStore; server: Server }> {
  const durable = { server: await durableServer(), client: makeStore() };
  const d1 = { server: await d1Server(), client: makeStore() };
  const a = await scenario(durable.server, durable.client);
  const b = await scenario(d1.server, d1.client);
  const strip = (results: ClientSessionResult[]) => results.map((r) => ({ ...r, token: r.token !== null }));
  assert.deepEqual(strip(b), strip(a), "the client sees the same sessions");
  assert.deepEqual(d1.client.canonical(), durable.client.canonical(), "the client lands in the same place");
  assert.deepEqual(await d1.server.canonical(), await durable.server.canonical(), "so does the server's event log");
  assert.deepEqual(await d1.server.canonical(), d1.client.canonical(), "and the two sides converge");
  return d1;
}

test("D1 session: convergence in both directions in one session", async () => {
  const bound = await importIdKey(new Uint8Array(32).fill(61));
  const alice = await importIdKey(new Uint8Array(32).fill(62));
  const bob = await importIdKey(new Uint8Array(32).fill(63));
  const aliceEvents = await chainOf(alice, 0, 3, null);
  const bobEvents = await chainOf(bob, 0, 2, null);
  const { client, server } = await bothWays(async (server, client) => {
    client.ingestBatch(aliceEvents, NOW);
    await server.ingest([...bobEvents, aliceEvents[0]]);
    return [await sync(server, client, bound)];
  });
  for (const e of [...aliceEvents, ...bobEvents]) {
    assert.deepEqual((await server.events.heldEvent(e.id))?.bytes, e.bytes);
    assert.deepEqual(client.heldEvent(e.id)?.bytes, e.bytes);
  }
});

test("D1 session: an equal-height fork is found by proof exchange", async () => {
  const bound = await importIdKey(new Uint8Array(32).fill(61));
  const alice = await importIdKey(new Uint8Array(32).fill(64));
  const [e0] = await chainOf(alice, 0, 1, null);
  const a1 = await signEvent(alice, {
    seq: 1,
    backlink: e0.idBytes,
    kind: "message",
    body: new TextEncoder().encode("a"),
  });
  const b1 = await signEvent(alice, {
    seq: 1,
    backlink: e0.idBytes,
    kind: "message",
    body: new TextEncoder().encode("b"),
  });
  const { server } = await bothWays(async (server, client) => {
    client.ingestBatch([e0, a1], NOW);
    await server.ingest([e0, b1]);
    return [await sync(server, client, bound)];
  });
  const [first, second] = [a1.id, b1.id].sort();
  assert.deepEqual(await server.events.conflictReports(), [
    { id: `fork:${alice.publicHex}:1:${first}:${second}`, author: alice.publicHex, seq: 1, event_ids: [first, second] },
  ]);
});

test("D1 session: a resume token carries the next session", async () => {
  const bound = await importIdKey(new Uint8Array(32).fill(61));
  const alice = await importIdKey(new Uint8Array(32).fill(65));
  const head = await chainOf(alice, 0, 2, null);
  const tail = await chainOf(alice, 2, 2, head[1]);
  const { client } = await bothWays(async (server, client) => {
    await server.ingest(head);
    const first = await sync(server, client, bound);
    assert.ok(first.token);
    await server.ingest(tail);
    const resumed = await sync(server, client, bound, first.token);
    return [first, resumed];
  });
  assert.equal(client.chainOf(alice.publicHex).next_seq, 4);
});

test("D1 session: out-of-order arrivals wait in the D1 log until their backlink lands", async () => {
  const bound = await importIdKey(new Uint8Array(32).fill(61));
  const alice = await importIdKey(new Uint8Array(32).fill(66));
  const events = await chainOf(alice, 0, 4, null);
  await bothWays(async (server, client) => {
    // The server already holds the tail as waiting events; the client
    // brings the head, and the drain applies the rest in order.
    await server.ingest([events[3], events[2]]);
    client.ingestBatch([events[0], events[1]], NOW);
    return [await sync(server, client, bound)];
  });
});

test("D1 session: the wrong ID key is refused at AUTH", async () => {
  const bound = await importIdKey(new Uint8Array(32).fill(61));
  const impostor = await importIdKey(new Uint8Array(32).fill(67));
  const server = await d1Server();
  const [clientEnd, serverEnd] = transportPair();
  new BridgeSessionServer({
    store: server.host,
    events: server.events,
    bindingId: BINDING,
    irohHex: bound.publicHex,
    transport: serverEnd,
    now: () => NOW,
  });
  const client = new BridgeClient(clientEnd, { store: makeStore(), key: impostor, bindingId: BINDING, now: () => NOW });
  await assert.rejects(() => client.sync(), /auth_failed/);
});

test("D1 store reads match the native bridge store for signed chains and fork-truncated prefixes", async () => {
  const native = makeStore();
  const d1 = new D1BridgeStore(fakeD1Binding());
  await d1.ensureSchema();

  const alice = await importIdKey(new Uint8Array(32).fill(68));
  const bob = await importIdKey(new Uint8Array(32).fill(69));
  const aliceChain = await chainOf(alice, 0, 2, null);
  const [bobHead] = await chainOf(bob, 0, 1, null);
  const fork = await signEvent(alice, {
    seq: 1,
    backlink: aliceChain[0].idBytes,
    kind: "message",
    body: new TextEncoder().encode("rival"),
  });

  for (const batch of [[aliceChain[0], aliceChain[1], bobHead], [fork]]) {
    const expected = native.ingestBatch(batch, NOW);
    const actual = await d1.ingestBatch(batch, NOW);
    assert.deepEqual(actual, expected, "both stores must accept and fork the same signed events");
  }

  assert.deepEqual(await d1.canonical(), native.canonical(), "the fork truncates both applied prefixes equally");
  assert.deepEqual(await d1.heads(), native.heads(), "latest chain heads agree");
  assert.deepEqual(await d1.appliedEvents(), native.appliedEvents(), "stored event bytes agree exactly");
  assert.equal(await d1.storedBytes(), native.storedBytes(), "both stores count signed and proof bytes equally");

  const page = await d1.eventsFrom(new Map(), 20);
  const nativeSyncSet = native
    .heldEvents()
    .sort(
      (left, right) =>
        left.author.localeCompare(right.author) || left.seq - right.seq || left.id.localeCompare(right.id),
    );
  assert.deepEqual(page, { events: nativeSyncSet, more: false }, "ordered range reads include the same fork evidence");
});
