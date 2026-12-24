// The bridge at the Durable Object boundary (src/user-do.ts):
// the HTTPS push/pull legs with per-call ID-key proofs, the
// WebSocket leg end to end through the real route, and the
// fail-closed edges. Same harness style as usage.test.ts, plus a
// fake WebSocketPair for the session leg.
import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { HDR_BINDING, HDR_IROH, HDR_JURISDICTION, HDR_ROUTED, UserDO } from "../src/user-do.ts";
import { authTranscript, bodyHashHex } from "../src/bridge-auth.ts";
import { BridgeRevocationRegistry, type BridgeOutboxHook, type BridgePrepareHook } from "../src/bridge-admission.ts";
import { BridgeStore, BRIDGE_SCHEMA } from "../src/bridge-store.ts";
import { SyncCoord } from "../src/sync-coord.ts";
import { bytesToHex, importIdKey, type IdKey } from "../src/ed25519.ts";
import { signEvent, type SignedEvent } from "../src/event.ts";
import type { CborValue } from "../../../hosted-primitives/src/canonical-cbor.ts";
import {
  BridgeClient,
  decodeBatch,
  DEFAULT_BRIDGE_LIMITS,
  encodeBatch,
  type FrameTransport,
} from "../src/bridge-session.ts";

const BINDING = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

/** A B02 snapshot header for this test's tenant, valid for an hour. */
function freshHeader(sequence = 1, nowMs = Date.now()) {
  return { bindingId: BINDING, sequence, issuedAtMs: nowMs - 1_000, expiresAtMs: nowMs + 3_600_000 };
}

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

function fakeBucket() {
  const objects = new Map<string, Uint8Array>();
  return {
    objects,
    async head(key: string) {
      const v = objects.get(key);
      return v ? { size: v.byteLength } : null;
    },
    async get(key: string) {
      const v = objects.get(key);
      if (!v) return null;
      return {
        size: v.byteLength,
        body: new ReadableStream({
          start(c) {
            c.enqueue(v);
            c.close();
          },
        }),
      };
    },
    async put(key: string, value: ArrayBuffer | Uint8Array) {
      objects.set(key, value instanceof Uint8Array ? value : new Uint8Array(value));
    },
    async delete(key: string) {
      objects.delete(key);
    },
  };
}

function makeDO(env: Record<string, unknown> = {}, installEmptyB02Snapshot = true) {
  const bucket = fakeBucket();
  const sql = fakeSql();
  const state = {
    id: { name: BINDING },
    storage: { sql },
    blockConcurrencyWhile: async <T>(fn: () => Promise<T>): Promise<T> => fn(),
  };
  const doA = new UserDO(state as never, { BLOBS_US: bucket, ...env } as never);
  if (installEmptyB02Snapshot) {
    new BridgeRevocationRegistry(new BridgeStore(sql as never)).synchronize([], freshHeader());
  }
  return { doA, bucket, sql };
}

function routed(path: string, irohHex: string | null, init: RequestInit = {}): Request {
  const headers = new Headers(init.headers);
  headers.set(HDR_BINDING, BINDING);
  headers.set(HDR_JURISDICTION, "us");
  headers.set(HDR_ROUTED, "restricted");
  if (irohHex !== null) headers.set(HDR_IROH, irohHex);
  return new Request("https://do" + path, { ...init, headers });
}

async function challenge(doA: UserDO, irohHex: string): Promise<string> {
  const res = await doA.fetch(routed("/v1/bridge/challenge", irohHex));
  assert.equal(res.status, 200);
  const body = (await res.json()) as { nonce: string };
  return body.nonce;
}

async function proofHeaders(
  key: IdKey,
  nonce: string,
  context: "push" | "pull" | "heads" | "b02-snapshot",
  body: Uint8Array,
): Promise<Record<string, string>> {
  const transcript = authTranscript(BINDING, nonce, context, bodyHashHex(body));
  const signature = await key.sign(transcript);
  return { "x-id-nonce": nonce, "x-id-proof": bytesToHex(signature) };
}

async function chainOf(key: IdKey, count: number): Promise<SignedEvent[]> {
  const events: SignedEvent[] = [];
  for (let seq = 0; seq < count; seq++) {
    events.push(
      await signEvent(key, {
        seq,
        backlink: seq === 0 ? null : events[seq - 1].idBytes,
        kind: "message",
        body: new TextEncoder().encode(`body ${seq}`),
      }),
    );
  }
  return events;
}

test("HTTPS push/pull round trip with per-call proofs", async () => {
  const key = await importIdKey(new Uint8Array(32).fill(61));
  const author = await importIdKey(new Uint8Array(32).fill(62));
  const { doA } = makeDO();
  const events = await chainOf(author, 2);
  const batch = encodeBatch(events.map((e) => e.bytes));

  const nonce = await challenge(doA, key.publicHex);
  const headers = await proofHeaders(key, nonce, "push", batch);
  const push = await doA.fetch(
    routed("/v1/bridge/push", key.publicHex, { method: "POST", headers, body: batch as BodyInit }),
  );
  assert.equal(push.status, 200);
  const pushBody = (await push.json()) as { outcomes: { kind: string }[]; heads: { next_seq: number }[] };
  assert.deepEqual(
    pushBody.outcomes.map((o) => o.kind),
    ["accepted", "accepted"],
  );
  assert.equal(pushBody.heads[0].next_seq, 2);

  // Pull from position zero replays the store; from the head, nothing.
  const pullBody = new TextEncoder().encode(JSON.stringify({ positions: [{ author: author.publicHex, next_seq: 0 }] }));
  const pullNonce = await challenge(doA, key.publicHex);
  const pullHeaders = await proofHeaders(key, pullNonce, "pull", pullBody);
  const pull = await doA.fetch(
    routed("/v1/bridge/pull", key.publicHex, { method: "POST", headers: pullHeaders, body: pullBody as BodyInit }),
  );
  assert.equal(pull.status, 200);
  assert.equal(pull.headers.get("x-bridge-more"), "0");
  const pulled = decodeBatch(new Uint8Array(await pull.arrayBuffer()), {
    maxEventBytes: 65536,
    maxBatchEvents: 64,
    maxBatchBytes: 1 << 20,
    maxWantIds: 512,
  });
  assert.deepEqual(
    pulled,
    events.map((e) => e.bytes),
  );

  // Usage counts the bridge bytes.
  const usage = (await (await doA.fetch(routed("/v1/usage", null))).json()) as { bridge_bytes: number };
  assert.equal(
    usage.bridge_bytes,
    events.reduce((sum, e) => sum + e.bytes.length, 0),
  );
});

test("HTTP Bridge admission fails closed until a complete B02 snapshot is installed", async () => {
  const peer = await importIdKey(new Uint8Array(32).fill(73));
  const author = await importIdKey(new Uint8Array(32).fill(74));
  const { doA, sql } = makeDO({}, false);
  const event = (await chainOf(author, 1))[0];
  const batch = encodeBatch([event.bytes]);
  const nonce = await challenge(doA, peer.publicHex);
  const headers = await proofHeaders(peer, nonce, "push", batch);

  const response = await doA.fetch(
    routed("/v1/bridge/push", peer.publicHex, { method: "POST", headers, body: batch as BodyInit }),
  );

  assert.equal(response.status, 503, "missing authoritative policy state is unavailable, not an empty allow-list");
  assert.equal(new BridgeStore(sql as never).heldEvent(event.id), null);
});

test("bridge HTTPS legs fail closed: no key, no proof, wrong key, replayed nonce", async () => {
  const key = await importIdKey(new Uint8Array(32).fill(61));
  const wrong = await importIdKey(new Uint8Array(32).fill(63));
  const { doA } = makeDO();
  // No bound key in the routing context: even the challenge refuses.
  assert.equal((await doA.fetch(routed("/v1/bridge/challenge", null))).status, 503);
  // No proof headers: 401.
  const batch = encodeBatch([]);
  assert.equal(
    (await doA.fetch(routed("/v1/bridge/push", key.publicHex, { method: "POST", body: batch as BodyInit }))).status,
    401,
  );
  // A proof from the wrong key: 403.
  const nonce = await challenge(doA, key.publicHex);
  const badHeaders = await proofHeaders(wrong, nonce, "push", batch);
  assert.equal(
    (
      await doA.fetch(
        routed("/v1/bridge/push", key.publicHex, { method: "POST", headers: badHeaders, body: batch as BodyInit }),
      )
    ).status,
    403,
  );
  // A good proof works once; the same nonce replayed is refused.
  const nonce2 = await challenge(doA, key.publicHex);
  const good = await proofHeaders(key, nonce2, "push", batch);
  assert.equal(
    (
      await doA.fetch(
        routed("/v1/bridge/push", key.publicHex, { method: "POST", headers: good, body: batch as BodyInit }),
      )
    ).status,
    200,
  );
  assert.equal(
    (
      await doA.fetch(
        routed("/v1/bridge/push", key.publicHex, { method: "POST", headers: good, body: batch as BodyInit }),
      )
    ).status,
    403,
  );
});

test("HTTP push refuses an invalid member before mutating any event in its batch", async () => {
  // Oracle: a rejected signed-event batch leaves the retained event
  // snapshot unchanged, including valid members that precede the refusal.
  const peer = await importIdKey(new Uint8Array(32).fill(61));
  const alice = await importIdKey(new Uint8Array(32).fill(64));
  const bob = await importIdKey(new Uint8Array(32).fill(65));
  const { doA, sql } = makeDO();
  const acceptedCandidate = (await chainOf(alice, 1))[0];
  const invalidCandidate = (await chainOf(bob, 1))[0];
  const altered = new Uint8Array(invalidCandidate.bytes);
  altered[altered.length - 1] ^= 1;
  const batch = encodeBatch([acceptedCandidate.bytes, altered]);
  const nonce = await challenge(doA, peer.publicHex);
  const headers = await proofHeaders(peer, nonce, "push", batch);

  const response = await doA.fetch(
    routed("/v1/bridge/push", peer.publicHex, { method: "POST", headers, body: batch as BodyInit }),
  );

  assert.notEqual(response.status, 200, "an invalid event refuses the whole HTTP push");
  assert.deepEqual(new BridgeStore(sql as never).canonical(), {
    chains: {},
    applied: {},
    waiting: [],
    proofs: [],
  });
});

test("HTTP Bridge admission refuses a revoked peer or event author before mutation", async () => {
  const peer = await importIdKey(new Uint8Array(32).fill(66));
  const author = await importIdKey(new Uint8Array(32).fill(67));
  const event = (await chainOf(author, 1))[0];

  for (const revoked of [
    { kind: "peer" as const, value: peer.publicHex, recordId: "blocked-peer" },
    { kind: "key" as const, value: author.publicHex, recordId: "blocked-author" },
  ]) {
    const { doA, sql } = makeDO();
    const now = Date.now();
    new BridgeRevocationRegistry(new BridgeStore(sql as never)).record({
      recordId: revoked.recordId,
      subject: { kind: revoked.kind, value: revoked.value },
      effectiveFromMs: now - 1,
      effectiveUntilMs: null,
      reason: revoked.kind === "peer" ? "peer_compromise" : "key_compromise",
      recordedAtMs: now,
    });
    const batch = encodeBatch([event.bytes]);
    const nonce = await challenge(doA, peer.publicHex);
    const headers = await proofHeaders(peer, nonce, "push", batch);
    const response = await doA.fetch(
      routed("/v1/bridge/push", peer.publicHex, { method: "POST", headers, body: batch as BodyInit }),
    );

    assert.equal(response.status, 403, `${revoked.kind} revocation refuses the batch`);
    assert.equal(new BridgeStore(sql as never).heldEvent(event.id), null);
  }
});

test("HTTP admission reauthorizes B02 policy after deterministic prepare hooks", async () => {
  const peer = await importIdKey(new Uint8Array(32).fill(68));
  const author = await importIdKey(new Uint8Array(32).fill(69));
  let revocations: BridgeRevocationRegistry | null = null;
  const hooks: BridgePrepareHook[] = [
    {
      id: "revoke-during-prepare",
      priority: 10,
      prepare: () => {
        const now = Date.now();
        revocations!.record({
          recordId: "author-revoked-during-prepare",
          subject: { kind: "key", value: author.publicHex },
          effectiveFromMs: now - 1,
          effectiveUntilMs: null,
          reason: "key_compromise",
          recordedAtMs: now,
        });
      },
    },
  ];
  const { doA, sql } = makeDO({ BRIDGE_PREPARE_HOOKS: hooks });
  revocations = new BridgeRevocationRegistry(new BridgeStore(sql as never));
  const event = (await chainOf(author, 1))[0];
  const batch = encodeBatch([event.bytes]);
  const nonce = await challenge(doA, peer.publicHex);
  const headers = await proofHeaders(peer, nonce, "push", batch);

  const response = await doA.fetch(
    routed("/v1/bridge/push", peer.publicHex, { method: "POST", headers, body: batch as BodyInit }),
  );

  assert.equal(response.status, 403, "the current policy is rechecked after prepare");
  assert.equal(new BridgeStore(sql as never).heldEvent(event.id), null);
});

test("hosted admission orders prepare, commit and outbox and deduplicates exact replay", async () => {
  const peer = await importIdKey(new Uint8Array(32).fill(70));
  const alice = await importIdKey(new Uint8Array(32).fill(71));
  const bob = await importIdKey(new Uint8Array(32).fill(72));
  const trace: string[] = [];
  const prepareHooks: BridgePrepareHook[] = [
    { id: "z-last", priority: 20, prepare: () => void trace.push("prepare-z") },
    { id: "a-first", priority: 10, prepare: () => void trace.push("prepare-a") },
  ];
  const outboxHooks: BridgeOutboxHook[] = [
    { id: "audit", priority: 1, deliver: (eventId) => void trace.push(`outbox:${eventId}`) },
  ];
  const { doA, sql } = makeDO({ BRIDGE_PREPARE_HOOKS: prepareHooks, BRIDGE_OUTBOX_HOOKS: outboxHooks });
  const aliceEvent = (await chainOf(alice, 1))[0];
  const bobEvent = (await chainOf(bob, 1))[0];
  const batch = encodeBatch([aliceEvent.bytes, bobEvent.bytes]);
  const firstNonce = await challenge(doA, peer.publicHex);
  const firstHeaders = await proofHeaders(peer, firstNonce, "push", batch);
  const first = await doA.fetch(
    routed("/v1/bridge/push", peer.publicHex, { method: "POST", headers: firstHeaders, body: batch as BodyInit }),
  );
  assert.equal(first.status, 200);
  const firstOutcomes = (await first.json()) as { outcomes: { kind: string }[] };
  assert.deepEqual(
    firstOutcomes.outcomes.map((outcome) => outcome.kind),
    ["accepted", "accepted"],
  );
  assert.deepEqual(trace.slice(0, 2), ["prepare-a", "prepare-z"]);
  assert.match(trace[2] ?? "", /^outbox:/);

  const beforeReplay = new BridgeStore(sql as never).canonical();
  const secondNonce = await challenge(doA, peer.publicHex);
  const secondHeaders = await proofHeaders(peer, secondNonce, "push", batch);
  const second = await doA.fetch(
    routed("/v1/bridge/push", peer.publicHex, { method: "POST", headers: secondHeaders, body: batch as BodyInit }),
  );
  assert.equal(second.status, 200);
  const replayOutcomes = (await second.json()) as { outcomes: { kind: string }[] };
  assert.deepEqual(
    replayOutcomes.outcomes.map((outcome) => outcome.kind),
    ["duplicate", "duplicate"],
  );
  assert.deepEqual(new BridgeStore(sql as never).canonical(), beforeReplay);
  assert.equal(trace.length, 3, "exact replay skips prepare and delivered outbox hooks");
});

test("the storage ceiling refuses a push before anything is written", async () => {
  const key = await importIdKey(new Uint8Array(32).fill(61));
  const author = await importIdKey(new Uint8Array(32).fill(64));
  const { doA, sql } = makeDO({ USER_CEILING_BYTES: "10" });
  const events = await chainOf(author, 1);
  const batch = encodeBatch(events.map((e) => e.bytes));
  const nonce = await challenge(doA, key.publicHex);
  const headers = await proofHeaders(key, nonce, "push", batch);
  const res = await doA.fetch(
    routed("/v1/bridge/push", key.publicHex, { method: "POST", headers, body: batch as BodyInit }),
  );
  assert.equal(res.status, 413);
  const store = new BridgeStore(sql as never);
  void store;
  const rows = sql.exec("SELECT COUNT(*) AS n FROM bridge_events").toArray();
  assert.equal(Number(rows[0].n), 0);
});

// ----- the WebSocket leg ---------------------------------------------

class FakeSocket {
  peer!: FakeSocket;
  private listeners = new Map<string, ((ev: { data?: unknown }) => void)[]>();
  private pendingMessages: { data?: unknown }[] = [];
  private attachment: string | null = null;
  private isClosed = false;
  private closeEmitted = false;
  accepted = false;
  /** Set once the DO hands this socket to the hibernation API: the
   * runtime then delivers its events to whichever instance of the
   * object is current, one at a time, never to listeners. */
  host: (() => UserDO) | null = null;
  private chain: Promise<void> = Promise.resolve();

  accept(): void {
    this.accepted = true;
  }

  serializeAttachment(value: unknown): void {
    // Structured-clone semantics: the attachment is a copy.
    this.attachment = JSON.stringify(value);
  }

  deserializeAttachment(): unknown {
    return this.attachment === null ? null : JSON.parse(this.attachment);
  }

  send(data: Uint8Array): void {
    if (this.isClosed) return;
    const copy = new Uint8Array(data);
    const peer = this.peer;
    queueMicrotask(() => peer.emit("message", { data: copy.buffer }));
  }

  close(): void {
    if (this.isClosed) return;
    this.isClosed = true;
    const peer = this.peer;
    queueMicrotask(() => {
      if (!this.host) this.emit("close", {});
      peer.emit("close", {});
    });
  }

  addEventListener(type: string, cb: (ev: { data?: unknown }) => void): void {
    const list = this.listeners.get(type) ?? [];
    list.push(cb);
    this.listeners.set(type, list);
    // The DO's session sends its CHALLENGE as soon as the route
    // runs, before the client side has registered: messages with
    // no listener yet are buffered, not dropped.
    if (type === "message" && this.pendingMessages.length > 0) {
      const pending = this.pendingMessages.splice(0);
      queueMicrotask(() => pending.forEach((ev) => this.emit("message", ev)));
    }
  }

  emit(type: string, ev: { data?: unknown }): void {
    if (type === "close") {
      if (this.closeEmitted) return;
      this.closeEmitted = true;
    }
    const host = this.host;
    if (host) {
      this.chain = this.chain.then(async () => {
        if (type === "message") await host().webSocketMessage(this, ev.data as ArrayBuffer);
        else if (type === "close") await host().webSocketClose(this, 1000, "");
      });
      return;
    }
    const list = this.listeners.get(type) ?? [];
    if (type === "message" && list.length === 0) {
      this.pendingMessages.push(ev);
      return;
    }
    for (const cb of list) cb(ev);
  }

  settled(): Promise<void> {
    return this.chain;
  }
}

class FakeWebSocketPair {
  static instances: FakeWebSocketPair[] = [];
  0 = new FakeSocket();
  1 = new FakeSocket();
  constructor() {
    this[0].peer = this[1];
    this[1].peer = this[0];
    FakeWebSocketPair.instances.push(this);
  }
}

/** A DO whose state offers the hibernation API. With `evict`, every
 * frame the runtime delivers first replaces the object with a fresh
 * instance over the same storage, as an eviction would (#15484). */
function makeHibernatingDO(opts: { evict?: boolean } = {}) {
  const bucket = fakeBucket();
  const sql = fakeSql();
  const hibernated: FakeSocket[] = [];
  let evictions = 0;
  const state = {
    id: { name: BINDING },
    storage: { sql },
    blockConcurrencyWhile: async <T>(fn: () => Promise<T>): Promise<T> => fn(),
    acceptWebSocket(ws: FakeSocket) {
      hibernated.push(ws);
      ws.host = () => {
        if (opts.evict) {
          current = new UserDO(state as never, { BLOBS_US: bucket } as never);
          evictions++;
        }
        return current;
      };
    },
  };
  let current = new UserDO(state as never, { BLOBS_US: bucket } as never);
  new BridgeRevocationRegistry(new BridgeStore(sql as never)).synchronize([], freshHeader());
  return { doA: () => current, sql, hibernated, evictions: () => evictions };
}

/** Run `fn` with workerd's WebSocketPair and a Response that takes
 * status 101 (Node's refuses it; workerd's accepts it with a
 * webSocket). */
async function withWorkerdGlobals(fn: () => Promise<void>): Promise<void> {
  (globalThis as Record<string, unknown>).WebSocketPair = FakeWebSocketPair;
  const RealResponse = globalThis.Response;
  class TestResponse extends RealResponse {
    constructor(body?: BodyInit | null, init?: ResponseInit & { webSocket?: unknown }) {
      super(body, init?.status === 101 ? { ...init, status: 200 } : init);
      if (init?.status === 101) Object.defineProperty(this, "status", { value: 101 });
    }
  }
  (globalThis as Record<string, unknown>).Response = TestResponse;
  try {
    await fn();
  } finally {
    (globalThis as Record<string, unknown>).Response = RealResponse;
  }
}

function memorySql() {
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

/** Open the bridge socket on the DO; returns the client end. */
async function openWs(doA: UserDO, irohHex: string): Promise<{ client: FakeSocket; server: FakeSocket }> {
  const headers = new Headers();
  headers.set(HDR_BINDING, BINDING);
  headers.set(HDR_JURISDICTION, "us");
  headers.set(HDR_ROUTED, "restricted");
  headers.set(HDR_IROH, irohHex);
  headers.set("upgrade", "websocket");
  const res = await doA.fetch(new Request("https://do/v1/bridge/ws", { headers }));
  assert.equal(res.status, 101);
  const pair = FakeWebSocketPair.instances[FakeWebSocketPair.instances.length - 1];
  return { client: pair[0], server: pair[1] };
}

function clientTransport(clientSocket: FakeSocket): FrameTransport {
  return {
    send: (d) => clientSocket.send(d),
    onMessage: (cb) =>
      clientSocket.addEventListener("message", (ev) => {
        if (ev.data instanceof ArrayBuffer) cb(new Uint8Array(ev.data));
      }),
    onClose: (cb) => clientSocket.addEventListener("close", () => cb()),
    close: () => clientSocket.close(),
  };
}

function wsSessionRows(sql: ReturnType<typeof fakeSql>): number {
  return Number(sql.exec("SELECT COUNT(*) AS n FROM bridge_ws_sessions").toArray()[0].n);
}

test("the WebSocket leg runs a full session through the real DO route", async () => {
  await withWorkerdGlobals(() => runWsSession({ evict: false }));
});

test("a hibernating bridge session survives an eviction before every frame (#15484)", async () => {
  await withWorkerdGlobals(() => runWsSession({ evict: true }));
});

test("a WebSocket session rewrites its watermark only when the heads change (#30258)", async () => {
  await withWorkerdGlobals(async () => {
    const key = await importIdKey(new Uint8Array(32).fill(66));
    const author = await importIdKey(new Uint8Array(32).fill(67));
    const host = makeHibernatingDO();
    const events = await chainOf(author, 3);
    const clientSql = memorySql();
    for (const statement of BRIDGE_SCHEMA) clientSql.exec(statement);
    const clientStore = new BridgeStore(clientSql as never);
    clientStore.ingestBatch(events, Date.now());
    const sync = async () => {
      const { client: socket, server } = await openWs(host.doA(), key.publicHex);
      await new BridgeClient(clientTransport(socket), { store: clientStore, key, bindingId: BINDING }).sync();
      // Close, so the next session may take the row.
      socket.close();
      await new Promise((r) => setTimeout(r, 0));
      await server.settled();
    };
    const writes: string[] = [];
    const exec = host.sql.exec.bind(host.sql);
    (host.sql as { exec: typeof exec }).exec = (query: string, ...params: unknown[]) => {
      if (/^\s*(INSERT INTO|UPDATE) sync_coord/.test(query))
        writes.push(/watermark/.test(query) ? "watermark" : "touch");
      return exec(query, ...params);
    };
    await sync();
    const first = [...writes];
    assert.ok(first.includes("watermark"), "the session that brought the events writes them");
    // A second session with nothing new: one write when it takes the
    // row, then only touches.
    writes.length = 0;
    await sync();
    assert.equal(writes.filter((w) => w === "watermark").length, 1, writes.join(","));
    assert.ok(writes.filter((w) => w === "touch").length >= 2, writes.join(","));
    assert.deepEqual(new SyncCoord(host.sql as never, BINDING).get(key.publicHex)!.watermark, [
      { author: author.publicHex, next_seq: 3, head: events[2]!.id },
    ]);
  });
});

test("a WebSocket client with more than 256 authors can say HELLO and sync (#30578)", async () => {
  await withWorkerdGlobals(async () => {
    const key = await importIdKey(new Uint8Array(32).fill(68));
    const host = makeHibernatingDO({ evict: true });
    const clientSql = memorySql();
    for (const statement of BRIDGE_SCHEMA) clientSql.exec(statement);
    const clientStore = new BridgeStore(clientSql as never);
    const events: SignedEvent[] = [];
    for (let n = 0; n < 300; n++) {
      const seed = new Uint8Array(32);
      new DataView(seed.buffer).setUint32(0, 7000 + n);
      events.push(...(await chainOf(await importIdKey(seed), 1)));
    }
    clientStore.ingestBatch(events, Date.now());
    const { client: socket, server } = await openWs(host.doA(), key.publicHex);
    const result = await new BridgeClient(clientTransport(socket), {
      store: clientStore,
      key,
      bindingId: BINDING,
    }).sync();
    assert.ok(result.token);
    const doStore = new BridgeStore(host.sql as never);
    assert.equal(doStore.heads().length, 300);
    assert.deepEqual(doStore.canonical(), clientStore.canonical());
    // The stored session state does not carry the client's 300 heads.
    const rows = host.sql.exec("SELECT state FROM bridge_ws_sessions").toArray() as { state: string }[];
    assert.ok(rows.length > 0);
    for (const row of rows) assert.deepEqual((JSON.parse(row.state) as { announced: unknown[] }).announced, []);
    socket.close();
    await new Promise((r) => setTimeout(r, 0));
    await server.settled();
  });
});

test("paged HELLO and RESUME keep every frame small with thousands of authors (#30609)", async () => {
  await withWorkerdGlobals(async () => {
    const key = await importIdKey(new Uint8Array(32).fill(69));
    const host = makeHibernatingDO({ evict: true });
    // The object knows 5,000 authors' chains: one plain HELLO answer
    // would carry all of them in one frame.
    const insert = host.sql;
    for (let n = 0; n < 5000; n++) {
      insert.exec(
        "INSERT INTO bridge_chains (author, next_seq, head, frozen) VALUES (?, 0, NULL, 0)",
        n.toString(16).padStart(64, "0"),
      );
    }
    const clientSql = memorySql();
    for (const statement of BRIDGE_SCHEMA) clientSql.exec(statement);
    const clientStore = new BridgeStore(clientSql as never);
    const author = await importIdKey(new Uint8Array(32).fill(70));
    const events = await chainOf(author, 3);
    clientStore.ingestBatch(events, Date.now());
    const sync = async (resumeToken: string | null) => {
      const { client: socket, server } = await openWs(host.doA(), key.publicHex);
      const sizes: number[] = [];
      const base = clientTransport(socket);
      const transport: FrameTransport = {
        ...base,
        onMessage: (cb) =>
          base.onMessage((d) => {
            sizes.push(d.length);
            cb(d);
          }),
      };
      const result = await new BridgeClient(transport, {
        store: clientStore,
        key,
        bindingId: BINDING,
        pagedHeads: true,
        resumeToken,
      }).sync();
      socket.close();
      await new Promise((r) => setTimeout(r, 0));
      await server.settled();
      return { result, sizes };
    };
    const first = await sync(null);
    assert.ok(first.result.token);
    // Read at HELLO, before this session's events arrived.
    assert.equal(first.result.serverHeads.length, 5000);
    assert.ok(Math.max(...first.sizes) < 512 * 1024, `largest frame ${Math.max(...first.sizes)} bytes`);
    const doStore = new BridgeStore(host.sql as never);
    assert.equal(doStore.chainOf(author.publicHex).next_seq, 3);
    // A paged RESUME by token alone answers with the same heads.
    const again = await sync(first.result.token);
    assert.equal(again.result.serverHeads.length, 5001);
    assert.ok(Math.max(...again.sizes) < 512 * 1024);
    // A RESUME with an unknown token is refused as before.
    await assert.rejects(() => sync("not-a-token"), /resume_rejected/);
  });
});

async function runWsSession(opts: { evict: boolean }): Promise<void> {
  const key = await importIdKey(new Uint8Array(32).fill(61));
  const author = await importIdKey(new Uint8Array(32).fill(65));
  const host = makeHibernatingDO({ evict: opts.evict });
  const { sql } = host;
  const events = await chainOf(author, 3);

  // The client's own store starts with the events; the DO starts empty.
  const clientSql = memorySql();
  for (const statement of BRIDGE_SCHEMA) clientSql.exec(statement);
  const clientStore = new BridgeStore(clientSql as never);
  clientStore.ingestBatch(events, Date.now());

  const { client: clientSocket, server } = await openWs(host.doA(), key.publicHex);
  // Hibernating, never accepted in place: the object may be evicted
  // while the socket stays open.
  assert.equal(server.accepted, false);
  assert.deepEqual(host.hibernated, [server]);
  assert.equal(wsSessionRows(sql), 1);
  const client = new BridgeClient(clientTransport(clientSocket), {
    store: clientStore,
    key,
    bindingId: BINDING,
  });
  const result = await client.sync();
  assert.ok(result.token);
  if (opts.evict) {
    // Every frame woke a fresh instance with no session in memory.
    assert.ok(host.evictions() >= 5, `only ${host.evictions()} evictions`);
  }
  // The DO's store now holds the whole chain, byte for byte.
  const doStore = new BridgeStore(sql as never);
  assert.equal(doStore.chainOf(author.publicHex).next_seq, 3);
  assert.deepEqual(doStore.canonical(), clientStore.canonical());
  const activeCoord = sql
    .exec("SELECT tenant_id, peer_id, state, watermark FROM sync_coord WHERE peer_id = ?", key.publicHex)
    .toArray()[0];
  assert.equal(activeCoord.tenant_id, BINDING);
  assert.equal(activeCoord.state, "active");
  assert.deepEqual(new SyncCoord(sql as never, BINDING).get(key.publicHex)!.watermark, [
    { author: author.publicHex, next_seq: 3, head: events[2].id },
  ]);

  // Closing the socket releases ownership without discarding the watermark.
  clientSocket.close();
  await new Promise((r) => setTimeout(r, 0));
  await server.settled();
  assert.equal(wsSessionRows(sql), 0);
  const idleCoord = sql.exec("SELECT state, watermark FROM sync_coord WHERE peer_id = ?", key.publicHex).toArray()[0];
  assert.equal(idleCoord.state, "idle");
  assert.deepEqual(new SyncCoord(sql as never, BINDING).get(key.publicHex)!.watermark, [
    { author: author.publicHex, next_seq: 3, head: events[2].id },
  ]);

  // A reconnecting client resumes against the same DO state with its
  // token, and has nothing left to send.
  const next = await openWs(host.doA(), key.publicHex);
  const resumed = await new BridgeClient(clientTransport(next.client), {
    store: clientStore,
    key,
    bindingId: BINDING,
    resumeToken: result.token,
  }).sync();
  assert.ok(resumed.token);
  assert.deepEqual(
    resumed.serverHeads.map((h) => [h.author, h.next_seq]),
    [[author.publicHex, 3]],
  );
  assert.equal(new BridgeStore(sql as never).chainOf(author.publicHex).next_seq, 3);
}

test("a socket whose session state is gone is told session_lost and closed (#15484)", async () => {
  await withWorkerdGlobals(async () => {
    const key = await importIdKey(new Uint8Array(32).fill(61));
    const host = makeHibernatingDO({ evict: true });
    const { client, server } = await openWs(host.doA(), key.publicHex);
    const received: Uint8Array[] = [];
    let closed = false;
    client.addEventListener("message", (ev) => received.push(new Uint8Array(ev.data as ArrayBuffer)));
    client.addEventListener("close", () => {
      closed = true;
    });
    await new Promise((r) => setTimeout(r, 0));
    // The CHALLENGE arrived; then the row is lost while hibernating.
    assert.equal(received.length, 1);
    host.sql.exec("DELETE FROM bridge_ws_sessions");
    client.send(new Uint8Array([0x02, 0x7b, 0x7d]));
    await new Promise((r) => setTimeout(r, 0));
    await server.settled();
    await new Promise((r) => setTimeout(r, 0));
    assert.equal(received.length, 2);
    assert.equal(received[1][0], 0x1f);
    const body = JSON.parse(new TextDecoder().decode(received[1].subarray(1))) as { code: string };
    assert.equal(body.code, "session_lost");
    assert.ok(closed);
  });
});

test("a damaged session row fails closed the same way (#15484)", async () => {
  await withWorkerdGlobals(async () => {
    const key = await importIdKey(new Uint8Array(32).fill(61));
    const host = makeHibernatingDO({ evict: true });
    const { client, server } = await openWs(host.doA(), key.publicHex);
    const received: Uint8Array[] = [];
    client.addEventListener("message", (ev) => received.push(new Uint8Array(ev.data as ArrayBuffer)));
    await new Promise((r) => setTimeout(r, 0));
    host.sql.exec("UPDATE bridge_ws_sessions SET state = ?", JSON.stringify({ v: 1, authed: "yes" }));
    client.send(new Uint8Array([0x02, 0x7b, 0x7d]));
    await new Promise((r) => setTimeout(r, 0));
    await server.settled();
    await new Promise((r) => setTimeout(r, 0));
    const last = received[received.length - 1];
    assert.equal(last[0], 0x1f);
    assert.equal((JSON.parse(new TextDecoder().decode(last.subarray(1))) as { code: string }).code, "session_lost");
    assert.equal(wsSessionRows(host.sql), 0);
  });
});

test("without the hibernation API the WebSocket leg fails closed (#15484)", async () => {
  await withWorkerdGlobals(async () => {
    const key = await importIdKey(new Uint8Array(32).fill(61));
    const { doA } = makeDO();
    const headers = new Headers();
    headers.set(HDR_BINDING, BINDING);
    headers.set(HDR_JURISDICTION, "us");
    headers.set(HDR_ROUTED, "restricted");
    headers.set(HDR_IROH, key.publicHex);
    headers.set("upgrade", "websocket");
    const res = await doA.fetch(new Request("https://do/v1/bridge/ws", { headers }));
    assert.equal(res.status, 500);
    assert.equal(((await res.json()) as { error: string }).error, "websocket_hibernation_unavailable");
  });
});

// A checkpoint event padded to an exact byte size: the segment
// map tolerates extra entries, and the event tree caps each byte
// string at 512 bytes, so the pad is an array of 512-byte strings
// whose total the sizing loop tunes against the signed size.
async function sizedCheckpoint(
  key: IdKey,
  seq: number,
  prevEvent: SignedEvent | null,
  target: number,
): Promise<SignedEvent> {
  const T = (v: string): CborValue => ({ kind: "text", value: v });
  const B = (v: Uint8Array): CborValue => ({ kind: "bytes", value: v });
  const U = (v: bigint): CborValue => ({ kind: "uint", value: v });
  let padPayload = target - 400;
  for (let attempt = 0; attempt < 8; attempt++) {
    const parts: Uint8Array[] = [];
    let left = padPayload;
    while (left > 512) {
      parts.push(new Uint8Array(512));
      left -= 512;
    }
    if (left > 0) parts.push(new Uint8Array(left));
    const segment: CborValue = {
      kind: "map",
      value: [
        [T("segment_seq"), U(BigInt(seq))],
        [T("prev_checkpoint"), prevEvent ? B(prevEvent.idBytes) : { kind: "null" }],
        [T("root"), B(new Uint8Array(32).fill(2))],
        [T("zzpad"), { kind: "array", value: parts.map((p): CborValue => B(p)) }],
      ],
    };
    const header: CborValue = {
      kind: "map",
      value: [
        [T("session_id"), B(new Uint8Array(32).fill(1))],
        [T("purpose"), T("collab")],
      ],
    };
    const extra: [string, CborValue][] = [
      [
        "checkpoint",
        {
          kind: "map",
          value: [
            [T("header"), header],
            [T("segment"), segment],
          ],
        },
      ],
    ];
    const candidate = await signEvent(key, {
      seq,
      backlink: prevEvent ? prevEvent.idBytes : null,
      kind: "session.checkpoint",
      extra,
    });
    if (candidate.bytes.length === target) return candidate;
    padPayload += target - candidate.bytes.length;
  }
  throw new Error("checkpoint pad did not converge");
}

test("pull budgets the encoded batch size, not the payload sum", async () => {
  const key = await importIdKey(new Uint8Array(32).fill(61));
  const author = await importIdKey(new Uint8Array(32).fill(67));
  const { doA } = makeDO();
  // 64 checkpoint events of exactly 16,384 bytes: the payload sum
  // (64 x 16384) is exactly the 1 MiB bound, so payload accounting
  // answers one page whose encoded size (4 + 64 x 16388) crosses
  // the bound every conforming decoder enforces (#14644). Framed
  // accounting pages at 63 + 1.
  const events: SignedEvent[] = [];
  for (let seq = 0; seq < 64; seq++) {
    events.push(await sizedCheckpoint(author, seq, seq === 0 ? null : events[seq - 1], 16384));
  }
  assert.ok(events.every((e) => e.bytes.length === 16384));
  // Push in two batches that each fit the bound.
  for (const chunk of [events.slice(0, 32), events.slice(32)]) {
    const batch = encodeBatch(chunk.map((e) => e.bytes));
    const nonce = await challenge(doA, key.publicHex);
    const headers = await proofHeaders(key, nonce, "push", batch);
    const push = await doA.fetch(
      routed("/v1/bridge/push", key.publicHex, { method: "POST", headers, body: batch as BodyInit }),
    );
    assert.equal(push.status, 200);
  }
  const pulled: Uint8Array[] = [];
  const pageSizes: number[] = [];
  let nextSeq = 0;
  for (let page = 0; page < 4; page++) {
    const pullBody = new TextEncoder().encode(
      JSON.stringify({ positions: [{ author: author.publicHex, next_seq: nextSeq }] }),
    );
    const pullNonce = await challenge(doA, key.publicHex);
    const pullHeaders = await proofHeaders(key, pullNonce, "pull", pullBody);
    const pull = await doA.fetch(
      routed("/v1/bridge/pull", key.publicHex, {
        method: "POST",
        headers: pullHeaders,
        body: pullBody as BodyInit,
      }),
    );
    assert.equal(pull.status, 200);
    const raw = new Uint8Array(await pull.arrayBuffer());
    assert.ok(raw.length <= DEFAULT_BRIDGE_LIMITS.maxBatchBytes, "the page fits the encoded bound");
    const batchEvents = decodeBatch(raw, DEFAULT_BRIDGE_LIMITS);
    pageSizes.push(batchEvents.length);
    pulled.push(...batchEvents);
    nextSeq += batchEvents.length;
    if (pull.headers.get("x-bridge-more") === "0") break;
  }
  assert.deepEqual(pageSizes, [63, 1]);
  assert.deepEqual(
    pulled,
    events.map((e) => e.bytes),
  );
  // A caller that reads heads only at the end gets them on the last
  // page alone (#29894).
  const marks: [string | null, string | null][] = [];
  for (const next_seq of [0, 63]) {
    const pullBody = new TextEncoder().encode(JSON.stringify({ positions: [{ author: author.publicHex, next_seq }] }));
    const pullNonce = await challenge(doA, key.publicHex);
    const pull = await doA.fetch(
      routed("/v1/bridge/pull", key.publicHex, {
        method: "POST",
        headers: { ...(await proofHeaders(key, pullNonce, "pull", pullBody)), "x-bridge-heads-at-end": "1" },
        body: pullBody as BodyInit,
      }),
    );
    assert.equal(pull.status, 200);
    marks.push([pull.headers.get("x-bridge-heads-omitted"), pull.headers.get("x-bridge-heads")]);
  }
  assert.deepEqual(marks[0], ["1", null], "a page with more leaves the heads out");
  assert.equal(marks[1][0], null);
  assert.ok(marks[1][1]?.includes(events[63].id), "the last page carries them");
});

// ----- authoritative B02 snapshots (#19800) -----

interface WireRevocation {
  record_id: string;
  subject: { kind: "peer" | "key"; value: string };
  effective_from_ms: number;
  effective_until_ms: number | null;
  reason: "key_compromise" | "peer_compromise" | "administrative_disable";
  recorded_at_ms: number;
}

function snapshotBody(
  sequence: number,
  records: WireRevocation[],
  overrides: Record<string, unknown> = {},
): Uint8Array {
  const now = Date.now();
  return new TextEncoder().encode(
    JSON.stringify({
      version: 1,
      binding_id: BINDING,
      sequence,
      issued_at_ms: now - 1_000,
      expires_at_ms: now + 3_600_000,
      records,
      ...overrides,
    }),
  );
}

/** One fixed recording time, so a record resent in a later snapshot is byte-identical. */
const REVOCATION_RECORDED_AT_MS = Date.now() - 10_000;

function authorRevocation(id: string, keyHex: string): WireRevocation {
  return {
    record_id: id,
    subject: { kind: "key", value: keyHex },
    effective_from_ms: REVOCATION_RECORDED_AT_MS,
    effective_until_ms: null,
    reason: "key_compromise",
    recorded_at_ms: REVOCATION_RECORDED_AT_MS,
  };
}

async function publishSnapshot(
  doA: UserDO,
  root: IdKey,
  body: Uint8Array,
  context: "b02-snapshot" | "push" = "b02-snapshot",
): Promise<Response> {
  const nonce = await challenge(doA, root.publicHex);
  const headers = await proofHeaders(root, nonce, context, body);
  return await doA.fetch(
    routed("/v1/bridge/b02-snapshot", root.publicHex, { method: "POST", headers, body: body as BodyInit }),
  );
}

async function pushOne(doA: UserDO, root: IdKey, event: SignedEvent): Promise<Response> {
  const batch = encodeBatch([event.bytes]);
  const nonce = await challenge(doA, root.publicHex);
  const headers = await proofHeaders(root, nonce, "push", batch);
  return await doA.fetch(
    routed("/v1/bridge/push", root.publicHex, { method: "POST", headers, body: batch as BodyInit }),
  );
}

test("the tenant root installs a live B02 snapshot that admission enforces", async () => {
  const root = await importIdKey(new Uint8Array(32).fill(81));
  const revoked = await importIdKey(new Uint8Array(32).fill(82));
  const allowed = await importIdKey(new Uint8Array(32).fill(83));
  const { doA, sql } = makeDO({}, false);
  const revokedEvent = (await chainOf(revoked, 1))[0];
  const allowedEvent = (await chainOf(allowed, 1))[0];

  // No snapshot yet: admission is unavailable, not an empty allow-list.
  assert.equal((await pushOne(doA, root, allowedEvent)).status, 503);

  const published = snapshotBody(1, [authorRevocation("r1", revoked.publicHex)]);
  const install = await publishSnapshot(doA, root, published);
  assert.equal(install.status, 200);
  assert.deepEqual(await install.json(), {
    installed: true,
    sequence: 1,
    records: 1,
    expires_at_ms: JSON.parse(new TextDecoder().decode(published)).expires_at_ms,
  });

  assert.equal((await pushOne(doA, root, revokedEvent)).status, 403, "a revoked author is refused");
  assert.equal(new BridgeStore(sql as never).heldEvent(revokedEvent.id), null);
  assert.equal((await pushOne(doA, root, allowedEvent)).status, 200, "other authors are admitted");
});

test("a B02 snapshot needs the tenant root's proof under its own context", async () => {
  const root = await importIdKey(new Uint8Array(32).fill(84));
  const other = await importIdKey(new Uint8Array(32).fill(85));
  const author = await importIdKey(new Uint8Array(32).fill(86));
  const { doA } = makeDO({}, false);
  const body = snapshotBody(1, []);

  // An ordinary Bridge push proof over the same bytes is not policy authority.
  assert.equal((await publishSnapshot(doA, root, body, "push")).status, 403);
  // A key other than the bound root cannot publish.
  const nonce = await challenge(doA, root.publicHex);
  const headers = await proofHeaders(other, nonce, "b02-snapshot", body);
  const foreignKey = await doA.fetch(
    routed("/v1/bridge/b02-snapshot", root.publicHex, { method: "POST", headers, body: body as BodyInit }),
  );
  assert.equal(foreignKey.status, 403);
  // Nothing was installed.
  assert.equal((await pushOne(doA, root, (await chainOf(author, 1))[0])).status, 503);
});

test("a B02 snapshot bound to another tenant, expired or malformed is refused", async () => {
  const root = await importIdKey(new Uint8Array(32).fill(87));
  const author = await importIdKey(new Uint8Array(32).fill(88));
  const { doA } = makeDO({}, false);
  const now = Date.now();

  const foreign = await publishSnapshot(doA, root, snapshotBody(1, [], { binding_id: "c".repeat(32) }));
  assert.equal(foreign.status, 403);
  const expired = await publishSnapshot(
    doA,
    root,
    snapshotBody(1, [], { issued_at_ms: now - 7_200_000, expires_at_ms: now - 1 }),
  );
  assert.equal(expired.status, 409);
  const tooLong = await publishSnapshot(doA, root, snapshotBody(1, [], { expires_at_ms: now + 48 * 3_600_000 }));
  assert.equal(tooLong.status, 400);
  const badReason = await publishSnapshot(
    doA,
    root,
    snapshotBody(1, [{ ...authorRevocation("r1", author.publicHex), reason: "because" as never }]),
  );
  assert.equal(badReason.status, 400);
  const duplicate = await publishSnapshot(
    doA,
    root,
    snapshotBody(1, [authorRevocation("r1", author.publicHex), authorRevocation("r1", author.publicHex)]),
  );
  assert.equal(duplicate.status, 409);
  // Every refusal left admission unavailable.
  assert.equal((await pushOne(doA, root, (await chainOf(author, 1))[0])).status, 503);
});

test("B02 snapshots advance by sequence and never drop an installed revocation", async () => {
  const root = await importIdKey(new Uint8Array(32).fill(89));
  const first = await importIdKey(new Uint8Array(32).fill(90));
  const second = await importIdKey(new Uint8Array(32).fill(91));
  const { doA } = makeDO({}, false);
  const one = snapshotBody(2, [authorRevocation("r1", first.publicHex)]);

  assert.equal((await publishSnapshot(doA, root, one)).status, 200);
  const resend = await publishSnapshot(doA, root, one);
  assert.equal(resend.status, 200);
  assert.equal(((await resend.json()) as { installed: boolean }).installed, false, "an exact resend is a no-op");
  assert.equal((await publishSnapshot(doA, root, snapshotBody(1, []))).status, 409, "an older sequence is refused");
  assert.equal(
    (await publishSnapshot(doA, root, snapshotBody(2, []))).status,
    409,
    "the same sequence with other content is refused",
  );
  assert.equal(
    (await publishSnapshot(doA, root, snapshotBody(3, [authorRevocation("r2", second.publicHex)]))).status,
    409,
    "a snapshot that drops an installed revocation is refused",
  );
  const both = snapshotBody(3, [authorRevocation("r1", first.publicHex), authorRevocation("r2", second.publicHex)]);
  assert.equal((await publishSnapshot(doA, root, both)).status, 200);
  assert.equal((await pushOne(doA, root, (await chainOf(second, 1))[0])).status, 403);
  assert.equal((await pushOne(doA, root, (await chainOf(first, 1))[0])).status, 403);
});

test("admission refuses once the installed B02 snapshot is stale or lost, leaving state unchanged", async () => {
  const root = await importIdKey(new Uint8Array(32).fill(92));
  const author = await importIdKey(new Uint8Array(32).fill(93));
  const { doA, sql } = makeDO({}, false);
  const event = (await chainOf(author, 1))[0];
  const registry = new BridgeRevocationRegistry(new BridgeStore(sql as never));
  const issued = Date.now() - 7_200_000;

  // A snapshot that was valid when installed but has since expired.
  registry.synchronize([], { bindingId: BINDING, sequence: 1, issuedAtMs: issued, expiresAtMs: issued + 3_600_000 });
  const stale = await pushOne(doA, root, event);
  assert.equal(stale.status, 503);
  assert.equal(((await stale.json()) as { error: string }).error, "bridge_revocation_state_stale");
  assert.equal(new BridgeStore(sql as never).heldEvent(event.id), null);

  // A fresh snapshot restores admission.
  assert.equal((await publishSnapshot(doA, root, snapshotBody(2, []))).status, 200);
  assert.equal((await pushOne(doA, root, event)).status, 200);

  // Partially written or corrupted state is refused, not read as empty.
  new BridgeStore(sql as never).metaSet("bridge:b02:revocations:v1", '{"version":2,"synchronized":true');
  const second = (await chainOf(author, 2))[1];
  assert.equal((await pushOne(doA, root, second)).status, 503);
  assert.equal(new BridgeStore(sql as never).heldEvent(second.id), null);
});

test("a B02 snapshot installed during prepare is honoured at commit", async () => {
  const root = await importIdKey(new Uint8Array(32).fill(94));
  const author = await importIdKey(new Uint8Array(32).fill(95));
  let registry: BridgeRevocationRegistry | null = null;
  const hooks: BridgePrepareHook[] = [
    {
      id: "publisher-revokes-during-prepare",
      priority: 10,
      prepare: () => {
        const now = Date.now();
        registry!.install(
          {
            ...freshHeader(2, now),
            records: [
              {
                recordId: "revoked-in-flight",
                subject: { kind: "key", value: author.publicHex },
                effectiveFromMs: now - 1,
                effectiveUntilMs: null,
                reason: "key_compromise",
                recordedAtMs: now,
              },
            ],
          },
          BINDING,
          now,
        );
      },
    },
  ];
  const { doA, sql } = makeDO({ BRIDGE_PREPARE_HOOKS: hooks });
  registry = new BridgeRevocationRegistry(new BridgeStore(sql as never));
  const event = (await chainOf(author, 1))[0];
  assert.equal((await pushOne(doA, root, event)).status, 403);
  assert.equal(new BridgeStore(sql as never).heldEvent(event.id), null);
});

test("a leg that asks for the next nonce gets one, and the next leg needs no challenge (#29731)", async () => {
  const key = await importIdKey(new Uint8Array(32).fill(81));
  const author = await importIdKey(new Uint8Array(32).fill(82));
  const { doA } = makeDO();
  const events = await chainOf(author, 2);
  const batch = encodeBatch(events.map((e) => e.bytes));

  // A leg that does not ask gets no nonce back.
  const plain = await challenge(doA, key.publicHex);
  const heads = await doA.fetch(
    routed("/v1/bridge/heads", key.publicHex, { headers: await proofHeaders(key, plain, "heads", new Uint8Array(0)) }),
  );
  assert.equal(heads.status, 200);
  assert.equal(heads.headers.get("x-id-next-nonce"), null);

  const first = await challenge(doA, key.publicHex);
  const push = await doA.fetch(
    routed("/v1/bridge/push", key.publicHex, {
      method: "POST",
      headers: { ...(await proofHeaders(key, first, "push", batch)), "x-id-want-nonce": "1" },
      body: batch as BodyInit,
    }),
  );
  assert.equal(push.status, 200);
  const next = push.headers.get("x-id-next-nonce");
  assert.ok(next && /^[0-9a-f]{64}$/.test(next), "the push answer carries a fresh nonce");
  assert.notEqual(next, first);
  assert.ok(Date.parse(push.headers.get("x-id-next-nonce-expires-at") ?? "") > Date.now());

  // The handed nonce signs the pull, which hands on another one.
  const pullBody = new TextEncoder().encode(JSON.stringify({ positions: [{ author: author.publicHex, next_seq: 0 }] }));
  const pull = await doA.fetch(
    routed("/v1/bridge/pull", key.publicHex, {
      method: "POST",
      headers: { ...(await proofHeaders(key, next, "pull", pullBody)), "x-id-want-nonce": "1" },
      body: pullBody as BodyInit,
    }),
  );
  assert.equal(pull.status, 200);
  const third = pull.headers.get("x-id-next-nonce");
  assert.ok(third && third !== next);

  // A handed nonce is single-use like any other.
  const replay = await doA.fetch(
    routed("/v1/bridge/pull", key.publicHex, {
      method: "POST",
      headers: await proofHeaders(key, next, "pull", pullBody),
      body: pullBody as BodyInit,
    }),
  );
  assert.equal(replay.status, 403);

  // A failed proof hands out nothing, even when it asks.
  const wrong = await importIdKey(new Uint8Array(32).fill(83));
  const bad = await doA.fetch(
    routed("/v1/bridge/heads", key.publicHex, {
      headers: { ...(await proofHeaders(wrong, third, "heads", new Uint8Array(0))), "x-id-want-nonce": "1" },
    }),
  );
  assert.equal(bad.status, 403);
  assert.equal(bad.headers.get("x-id-next-nonce"), null);
});

test("a pull from a store with many authors leaves its heads out of the header (#29872)", async () => {
  const key = await importIdKey(new Uint8Array(32).fill(91));
  const { doA } = makeDO();
  // Enough authors that their heads pass the header bound.
  const authors = await Promise.all(
    Array.from({ length: 480 }, (_, i) => {
      const seed = new Uint8Array(32).fill(7);
      seed[0] = i & 0xff;
      seed[1] = i >> 8;
      return importIdKey(seed);
    }),
  );
  const events: SignedEvent[] = [];
  for (const author of authors) events.push(...(await chainOf(author, 1)));
  for (let i = 0; i < events.length; i += 64) {
    const batch = encodeBatch(events.slice(i, i + 64).map((e) => e.bytes));
    const nonce = await challenge(doA, key.publicHex);
    const push = await doA.fetch(
      routed("/v1/bridge/push", key.publicHex, {
        method: "POST",
        headers: await proofHeaders(key, nonce, "push", batch),
        body: batch as BodyInit,
      }),
    );
    assert.equal(push.status, 200);
  }
  // A body naming every author, larger than the old 64 KiB bound.
  const positions = authors.map((a) => ({ author: a.publicHex, next_seq: 0 }));
  for (let i = 0; i < 400; i++) positions.push({ author: (i + 1).toString(16).padStart(64, "0"), next_seq: 0 });
  const pullBody = new TextEncoder().encode(JSON.stringify({ positions }));
  assert.ok(pullBody.length > 64 * 1024);
  const nonce = await challenge(doA, key.publicHex);
  const pull = await doA.fetch(
    routed("/v1/bridge/pull", key.publicHex, {
      method: "POST",
      headers: await proofHeaders(key, nonce, "pull", pullBody),
      body: pullBody as BodyInit,
    }),
  );
  assert.equal(pull.status, 200);
  assert.equal(pull.headers.get("x-bridge-heads"), null);
  assert.equal(pull.headers.get("x-bridge-heads-omitted"), "1");
  // A store with few authors still sends them in the header.
  const small = makeDO();
  const one = await chainOf(authors[0], 1);
  const b = encodeBatch(one.map((e) => e.bytes));
  let n = await challenge(small.doA, key.publicHex);
  await small.doA.fetch(
    routed("/v1/bridge/push", key.publicHex, {
      method: "POST",
      headers: await proofHeaders(key, n, "push", b),
      body: b as BodyInit,
    }),
  );
  const empty = new TextEncoder().encode("{}");
  n = await challenge(small.doA, key.publicHex);
  const p2 = await small.doA.fetch(
    routed("/v1/bridge/pull", key.publicHex, {
      method: "POST",
      headers: await proofHeaders(key, n, "pull", empty),
      body: empty as BodyInit,
    }),
  );
  assert.ok(p2.headers.get("x-bridge-heads"));
  assert.equal(p2.headers.get("x-bridge-heads-omitted"), null);
});

test("a push can answer with its batch's authors' heads alone (#29956)", async () => {
  const key = await importIdKey(new Uint8Array(32).fill(92));
  const { doA } = makeDO();
  const [a, b, c] = await Promise.all([93, 94, 95].map((fill) => importIdKey(new Uint8Array(32).fill(fill))));
  const push = async (events: SignedEvent[], extra: Record<string, string> = {}) => {
    const batch = encodeBatch(events.map((e) => e.bytes));
    const nonce = await challenge(doA, key.publicHex);
    const res = await doA.fetch(
      routed("/v1/bridge/push", key.publicHex, {
        method: "POST",
        headers: { ...(await proofHeaders(key, nonce, "push", batch)), ...extra },
        body: batch as BodyInit,
      }),
    );
    assert.equal(res.status, 200);
    return ((await res.json()) as { heads: { author: string }[] }).heads.map((h) => h.author).sort();
  };
  const as = await chainOf(a, 2);
  const bs = await chainOf(b, 1);
  const cs = await chainOf(c, 1);
  assert.deepEqual(await push([...as.slice(0, 1), ...bs]), [a.publicHex, b.publicHex].sort());
  // Asked for the batch's authors: only c, though a and b are held.
  assert.deepEqual(await push(cs, { "x-bridge-heads-for": "batch" }), [c.publicHex]);
  assert.deepEqual(await push(as.slice(1), { "x-bridge-heads-for": "batch" }), [a.publicHex]);
  // Not asked: every author, as before.
  assert.deepEqual(await push(as.slice(1)), [a.publicHex, b.publicHex, c.publicHex].sort());
});

test("a push asking for its batch's heads gets its batch's conflicts alone (#30230)", async () => {
  const key = await importIdKey(new Uint8Array(32).fill(96));
  const { doA } = makeDO();
  const [a, c] = await Promise.all([97, 98].map((fill) => importIdKey(new Uint8Array(32).fill(fill))));
  const push = async (events: SignedEvent[], extra: Record<string, string> = {}) => {
    const batch = encodeBatch(events.map((e) => e.bytes));
    const nonce = await challenge(doA, key.publicHex);
    const res = await doA.fetch(
      routed("/v1/bridge/push", key.publicHex, {
        method: "POST",
        headers: { ...(await proofHeaders(key, nonce, "push", batch)), ...extra },
        body: batch as BodyInit,
      }),
    );
    assert.equal(res.status, 200);
    return ((await res.json()) as { conflicts: { author: string }[] }).conflicts.map((r) => r.author);
  };
  const other = (k: IdKey, body: string) =>
    signEvent(k, { seq: 0, backlink: null, kind: "message", body: new TextEncoder().encode(body) });
  await push([await other(a, "one")]);
  // a forks at seq 0.
  assert.deepEqual(await push([await other(a, "two")]), [a.publicHex]);
  // c's batch, asking for its own: a's fork is not repeated.
  assert.deepEqual(await push([await other(c, "one")], { "x-bridge-heads-for": "batch" }), []);
  // Not asked: every fork, as before.
  assert.deepEqual(await push([await other(c, "one")]), [a.publicHex]);
});
