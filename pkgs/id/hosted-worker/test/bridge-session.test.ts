// Bridge session acceptance (src/bridge-session.ts): the #3818
// acceptance list driven over an in-memory transport pair — the
// same protocol code the Durable Object serves over WebSocket.
//
// Oracle: the #2276 proof of concept's session scenarios
// (tests/bridge_poc.rs), restated against the production store:
// convergence is canonical-shape equality, forks are proof
// equality, withholding is the evidence record.
import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { BRIDGE_SCHEMA, BridgeStore } from "../src/bridge-store.ts";
import { BridgeRevocationRegistry } from "../src/bridge-admission.ts";
import { importIdKey, type IdKey } from "../src/ed25519.ts";
import { parseEvent, signEvent, type SignedEvent } from "../src/event.ts";
import {
  BridgeClient,
  BridgeSessionServer,
  decodeBatch,
  DEFAULT_BRIDGE_LIMITS,
  encodeBatch,
  encodedBatchBytes,
  parseJson,
  splitBatches,
  syncWithRetry,
  TAG,
  type BridgeLimits,
  type FrameTransport,
} from "../src/bridge-session.ts";
import { DEFAULT_RANGE_PARAMS } from "../src/range.ts";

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
  new BridgeRevocationRegistry(store).synchronize([], {
    bindingId: BINDING,
    sequence: 1,
    issuedAtMs: NOW - 1_000,
    expiresAtMs: NOW + 3_600_000,
  });
  return store;
}

function captureBatchReceipts(store: BridgeStore): unknown[] {
  const receipts: unknown[] = [];
  const mutable = store as unknown as { ingestVerifiedBatch: (...args: unknown[]) => unknown };
  const original = mutable.ingestVerifiedBatch.bind(store);
  mutable.ingestVerifiedBatch = (...args) => {
    receipts.push(args[0]);
    return original(...args);
  };
  return receipts;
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

async function chainOf(key: IdKey, count: number, store?: BridgeStore): Promise<SignedEvent[]> {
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
  if (store) store.ingestBatch(events, NOW);
  return events;
}

function serve(
  store: BridgeStore,
  boundKey: IdKey,
  transport: FrameTransport,
  params = DEFAULT_RANGE_PARAMS,
): BridgeSessionServer {
  return new BridgeSessionServer({
    store,
    bindingId: BINDING,
    irohHex: boundKey.publicHex,
    transport,
    params,
    now: () => NOW,
  });
}

async function runSession(
  clientStore: BridgeStore,
  serverStore: BridgeStore,
  clientKey: IdKey,
  boundKey: IdKey,
  clientTransport?: FrameTransport,
): Promise<Awaited<ReturnType<BridgeClient["sync"]>>> {
  const [clientEnd, serverEnd] = transportPair();
  serve(serverStore, boundKey, serverEnd);
  const client = new BridgeClient(clientTransport ?? clientEnd, {
    store: clientStore,
    key: clientKey,
    bindingId: BINDING,
    now: () => NOW,
  });
  return client.sync();
}

test("convergence in both directions in one session", async () => {
  const bound = await importIdKey(new Uint8Array(32).fill(51));
  const alice = await importIdKey(new Uint8Array(32).fill(41));
  const bob = await importIdKey(new Uint8Array(32).fill(42));
  const clientStore = makeStore();
  const serverStore = makeStore();
  const aliceEvents = await chainOf(alice, 3, clientStore);
  const bobEvents = await chainOf(bob, 2, serverStore);
  // One event exists on both sides already (a prior partial sync).
  serverStore.ingestBatch([aliceEvents[0]], NOW);

  const result = await runSession(clientStore, serverStore, bound, bound);
  assert.deepEqual(clientStore.canonical(), serverStore.canonical());
  assert.equal(clientStore.chainOf(alice.publicHex).next_seq, 3);
  assert.equal(clientStore.chainOf(bob.publicHex).next_seq, 2);
  assert.ok(result.token, "a resume token is issued");
  assert.deepEqual(result.withholding, []);
  // Every accepted object kept its original bytes and signature.
  for (const e of [...aliceEvents, ...bobEvents]) {
    assert.deepEqual(serverStore.heldEvent(e.id)?.bytes, e.bytes);
    assert.deepEqual(clientStore.heldEvent(e.id)?.bytes, e.bytes);
  }
});

test("authenticated WebSocket BATCH passes its verified receipt to the store", async () => {
  const bound = await importIdKey(new Uint8Array(32).fill(51));
  const alice = await importIdKey(new Uint8Array(32).fill(61));
  const clientStore = makeStore();
  const serverStore = makeStore();
  await chainOf(alice, 1, clientStore);
  const receipts = captureBatchReceipts(serverStore);

  await runSession(clientStore, serverStore, bound, bound);

  assert.ok(receipts.length > 0, "the session received at least one BATCH");
  for (const receipt of receipts) {
    assert.ok(receipt && typeof receipt === "object", "the store receives a verified batch receipt");
    const fields = receipt as Record<string, unknown>;
    assert.equal(fields.bindingId, BINDING);
    assert.equal(fields.topic, "ws");
    assert.equal(typeof fields.peerId, "string");
    assert.equal(typeof fields.batchDigest, "string");
  }
});

test("a verified receipt cannot be paired with event bytes from another batch", async () => {
  const bound = await importIdKey(new Uint8Array(32).fill(51));
  const alice = await importIdKey(new Uint8Array(32).fill(62));
  const mallory = await importIdKey(new Uint8Array(32).fill(63));
  const clientStore = makeStore();
  const serverStore = makeStore();
  const [expected] = await chainOf(alice, 1, clientStore);
  const [substitute] = await chainOf(mallory, 1);
  const mutable = serverStore as unknown as {
    ingestVerifiedBatch: (...args: unknown[]) => unknown;
  };
  const original = mutable.ingestVerifiedBatch.bind(serverStore);
  mutable.ingestVerifiedBatch = (receipt, bindingId, topic, wireBatch, rawEvents, nowMs) => {
    const altered = [...(rawEvents as Uint8Array[])];
    altered[0] = substitute.bytes;
    return original(receipt, bindingId, topic, wireBatch, altered, nowMs);
  };

  await assert.rejects(runSession(clientStore, serverStore, bound, bound), /do not match the receipted batch/);
  assert.equal(serverStore.heldEvent(expected.id), null, "mismatched event bytes do not reach storage");
});

test("an equal-height fork is detected by proof exchange, not heights", async () => {
  const bound = await importIdKey(new Uint8Array(32).fill(51));
  const alice = await importIdKey(new Uint8Array(32).fill(43));
  const clientStore = makeStore();
  const serverStore = makeStore();
  const [e0] = await chainOf(alice, 1);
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
  clientStore.ingestBatch([e0, a1], NOW);
  serverStore.ingestBatch([e0, b1], NOW);
  await runSession(clientStore, serverStore, bound, bound);
  assert.deepEqual(clientStore.canonical(), serverStore.canonical());
  const chain = clientStore.chainOf(alice.publicHex);
  assert.equal(chain.frozen, true);
  assert.equal(chain.next_seq, 1);
  const [first, second] = [a1.id, b1.id].sort();
  assert.deepEqual(clientStore.canonical().proofs, [`${alice.publicHex}:1:${first}:${second}`]);
});

test("withholding is detected from heads and the frontier", async () => {
  const bound = await importIdKey(new Uint8Array(32).fill(51));
  const alice = await importIdKey(new Uint8Array(32).fill(44));
  const mallory = await importIdKey(new Uint8Array(32).fill(45));
  const clientStore = makeStore();
  const serverStore = makeStore();
  await chainOf(alice, 2, serverStore);
  const malloryEvents = await chainOf(mallory, 4, serverStore);

  // A relay that strips Mallory's events from batches in flight.
  const [clientEnd, serverEnd] = transportPair();
  serve(serverStore, bound, serverEnd);
  const relay: FrameTransport = {
    send: (d) => clientEnd.send(d),
    onMessage: (cb) =>
      clientEnd.onMessage((d) => {
        if (d[0] === TAG.batch) {
          const events = decodeBatch(d.subarray(1), DEFAULT_BRIDGE_LIMITS).filter(
            (raw) => parseEvent(raw).authorHex !== mallory.publicHex,
          );
          const out = new Uint8Array(1 + encodeBatch(events).length);
          out[0] = TAG.batch;
          out.set(encodeBatch(events), 1);
          cb(out);
        } else {
          cb(d);
        }
      }),
    onClose: (cb) => clientEnd.onClose(cb),
    close: () => clientEnd.close(),
  };
  const client = new BridgeClient(relay, {
    store: clientStore,
    key: bound,
    bindingId: BINDING,
    now: () => NOW,
  });
  const result = await client.sync();
  assert.equal(clientStore.chainOf(alice.publicHex).next_seq, 2, "honest author converged");
  assert.equal(result.withholding.length, 1);
  const record = result.withholding[0];
  assert.equal(record.author, mallory.publicHex);
  assert.equal(record.announced_next_seq, 4);
  assert.equal(record.announced_head, malloryEvents[3].id);
  assert.equal(record.actual_next_seq, 0);
  assert.deepEqual(record.undelivered, [malloryEvents[3].id]);
});

test("replay into empty stores yields identical tables, both directions", async () => {
  const bound = await importIdKey(new Uint8Array(32).fill(51));
  const alice = await importIdKey(new Uint8Array(32).fill(46));
  const source = makeStore();
  const [e0] = await chainOf(alice, 1, source);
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
  source.ingestBatch([a1, b1], NOW);
  // A waiting event whose dependency never arrives.
  const waiting = await signEvent(alice, { seq: 0, kind: "message", after: [new Uint8Array(32).fill(99)] });
  const other = await importIdKey(new Uint8Array(32).fill(47));
  const waiting2 = await signEvent(other, { seq: 0, kind: "message", after: [waiting.idBytes] });
  source.ingestBatch([waiting2], NOW);

  const emptyA = makeStore();
  await runSession(emptyA, source, bound, bound);
  assert.deepEqual(emptyA.canonical(), source.canonical());
  const emptyB = makeStore();
  await runSession(emptyB, emptyA, bound, bound);
  assert.deepEqual(emptyB.canonical(), source.canonical());
});

test("a dropped session retries, resumes, and never duplicates", async () => {
  const bound = await importIdKey(new Uint8Array(32).fill(51));
  const alice = await importIdKey(new Uint8Array(32).fill(48));
  const clientStore = makeStore();
  const serverStore = makeStore();
  await chainOf(alice, 4, serverStore);

  let attempts = 0;
  const result = await syncWithRetry(
    () => {
      attempts += 1;
      const [clientEnd, serverEnd] = transportPair();
      serve(serverStore, bound, serverEnd);
      if (attempts === 1) {
        // Kill the link as the first batch crosses.
        const killer: FrameTransport = {
          send: (d) => clientEnd.send(d),
          onMessage: (cb) =>
            clientEnd.onMessage((d) => {
              cb(d);
              if (d[0] === TAG.batch) clientEnd.close();
            }),
          onClose: (cb) => clientEnd.onClose(cb),
          close: () => clientEnd.close(),
        };
        return killer;
      }
      return clientEnd;
    },
    { store: clientStore, key: bound, bindingId: BINDING, now: () => NOW },
    { attempts: 3, baseDelayMs: 1, sleep: async () => {} },
  );
  assert.equal(attempts, 2);
  assert.equal(clientStore.chainOf(alice.publicHex).next_seq, 4);
  assert.deepEqual(clientStore.canonical(), serverStore.canonical());
  assert.ok(result.token);
  // Re-delivery of the whole journal is all duplicates.
  const again = clientStore.ingestBatch(
    serverStore.heldEvents().map((h) => parseEvent(h.bytes)),
    NOW,
  );
  assert.ok(again.every((o) => o.kind === "duplicate"));
});

test("a resume token carries the next session; a stale one falls back to HELLO", async () => {
  const bound = await importIdKey(new Uint8Array(32).fill(51));
  const alice = await importIdKey(new Uint8Array(32).fill(49));
  const clientStore = makeStore();
  const serverStore = makeStore();
  await chainOf(alice, 2, serverStore);
  const first = await runSession(clientStore, serverStore, bound, bound);
  assert.ok(first.token);
  // New events land on the server; the resumed session picks them up.
  const more = await chainOf(alice, 4, serverStore);
  void more;
  const [clientEnd, serverEnd] = transportPair();
  serve(serverStore, bound, serverEnd);
  const resumed = await new BridgeClient(clientEnd, {
    store: clientStore,
    key: bound,
    bindingId: BINDING,
    resumeToken: first.token,
    now: () => NOW,
  }).sync();
  assert.equal(clientStore.chainOf(alice.publicHex).next_seq, 4);
  assert.ok(resumed.token);
  // A bogus token: the retry wrapper clears it and syncs via HELLO.
  const carol = await importIdKey(new Uint8Array(32).fill(50));
  await chainOf(carol, 1, serverStore);
  const recovered = await syncWithRetry(
    () => {
      const [c, s] = transportPair();
      serve(serverStore, bound, s);
      return c;
    },
    { store: clientStore, key: bound, bindingId: BINDING, resumeToken: "ff".repeat(32), now: () => NOW },
    { attempts: 3, baseDelayMs: 1, sleep: async () => {} },
  );
  assert.equal(clientStore.chainOf(carol.publicHex).next_seq, 1);
  assert.ok(recovered.token);
});

test("the wrong ID key is refused at AUTH", async () => {
  const bound = await importIdKey(new Uint8Array(32).fill(51));
  const impostor = await importIdKey(new Uint8Array(32).fill(52));
  const clientStore = makeStore();
  const serverStore = makeStore();
  await assert.rejects(() => runSession(clientStore, serverStore, impostor, bound), /auth_failed/);
});

test("a blown range budget ends the session with a named error", async () => {
  const bound = await importIdKey(new Uint8Array(32).fill(51));
  const alice = await importIdKey(new Uint8Array(32).fill(53));
  const clientStore = makeStore();
  const serverStore = makeStore();
  await chainOf(alice, 30, serverStore);
  const [clientEnd, serverEnd] = transportPair();
  serve(serverStore, bound, serverEnd, { ...DEFAULT_RANGE_PARAMS, sessionBudget: 300 });
  const client = new BridgeClient(clientEnd, {
    store: clientStore,
    key: bound,
    bindingId: BINDING,
    now: () => NOW,
  });
  await assert.rejects(() => client.sync(), /budget_exceeded/);
});

test("batch bounds are enforced by the codec", () => {
  const tooMany = Array.from({ length: DEFAULT_BRIDGE_LIMITS.maxBatchEvents + 1 }, () => new Uint8Array([1]));
  assert.throws(() => decodeBatch(encodeBatch(tooMany), DEFAULT_BRIDGE_LIMITS), /over the .* bound/);
  const one = encodeBatch([new Uint8Array([7, 8, 9])]);
  assert.deepEqual(decodeBatch(one, DEFAULT_BRIDGE_LIMITS), [new Uint8Array([7, 8, 9])]);
  const trailed = new Uint8Array([...one, 0]);
  assert.throws(() => decodeBatch(trailed, DEFAULT_BRIDGE_LIMITS), /trailing/);
});

// ----- batch framing accounting (#14644) -------------------------
//
// Senders used to budget the payload sum while decodeBatch bounds
// the encoded batch (4-byte count + 4-byte length per event), so an
// honest peer could emit a batch its peer was bound to reject.

function serveWithLimits(
  store: BridgeStore,
  boundKey: IdKey,
  transport: FrameTransport,
  limits: BridgeLimits,
): BridgeSessionServer {
  return new BridgeSessionServer({
    store,
    bindingId: BINDING,
    irohHex: boundKey.publicHex,
    transport,
    limits,
    now: () => NOW,
  });
}

test("splitBatches budgets the encoded size, not the payload sum", () => {
  const limits = { ...DEFAULT_BRIDGE_LIMITS, maxBatchBytes: 100 };
  const ev = (n: number) => new Uint8Array(n);
  // Exactly fitting: 4 + (4 + 44) + (4 + 44) = 100 stays one batch.
  assert.deepEqual(
    splitBatches([ev(44), ev(44)], limits).map((b) => b.length),
    [2],
  );
  // First overflow: the third event opens a new batch.
  assert.deepEqual(
    splitBatches([ev(44), ev(44), ev(44)], limits).map((b) => b.length),
    [2, 1],
  );
  // Payload-only accounting would pair these (48 + 48 <= 100); the
  // encoded size (4 + 52 + 52 = 108) must not.
  assert.deepEqual(
    splitBatches([ev(48), ev(48)], limits).map((b) => b.length),
    [1, 1],
  );
  // The count bound still closes batches.
  const counted = { ...limits, maxBatchBytes: 1 << 20, maxBatchEvents: 2 };
  assert.deepEqual(
    splitBatches([ev(1), ev(1), ev(1)], counted).map((b) => b.length),
    [2, 1],
  );
  // An event that cannot fit any batch is a named error.
  assert.throws(() => splitBatches([ev(200)], limits), /cannot fit the 100-byte batch bound/);
});

test("the default-limit 16 x 64 KiB case splits at 15 and every batch decodes", () => {
  const events = Array.from({ length: 16 }, () => new Uint8Array(65536));
  const batches = splitBatches(events, DEFAULT_BRIDGE_LIMITS);
  assert.deepEqual(
    batches.map((b) => b.length),
    [15, 1],
  );
  for (const batch of batches) {
    assert.ok(encodedBatchBytes(batch) <= DEFAULT_BRIDGE_LIMITS.maxBatchBytes);
    assert.deepEqual(decodeBatch(encodeBatch(batch), DEFAULT_BRIDGE_LIMITS), batch);
  }
});

test("property: every emitted batch is accepted by the decoder under the same limits", () => {
  // Oracle (#14644): for generated size sequences and limit sets,
  // each batch splitBatches emits decodes under the same limits,
  // and the concatenation preserves the original sequence.
  let state = 0x2f6e2b1;
  const rand = (n: number): number => {
    state = (state * 1103515245 + 12345) & 0x7fffffff;
    return state % n;
  };
  for (let trial = 0; trial < 200; trial++) {
    const limits = {
      maxEventBytes: 4096,
      maxBatchEvents: 1 + rand(8),
      maxBatchBytes: 64 + rand(2048),
      maxWantIds: 512,
    };
    const events = Array.from({ length: rand(24) }, () => new Uint8Array(1 + rand(200)));
    const fittable = events.filter((e) => encodedBatchBytes([e]) <= limits.maxBatchBytes);
    const batches = splitBatches(fittable, limits);
    assert.deepEqual(batches.flat(), fittable);
    for (const batch of batches) {
      assert.ok(batch.length <= limits.maxBatchEvents);
      assert.ok(encodedBatchBytes(batch) <= limits.maxBatchBytes);
      assert.deepEqual(decodeBatch(encodeBatch(batch), limits), batch);
    }
  }
});

test("sessions converge when only the encoded size separates the batches", async () => {
  const bound = await importIdKey(new Uint8Array(32).fill(51));
  const alice = await importIdKey(new Uint8Array(32).fill(71));
  const bob = await importIdKey(new Uint8Array(32).fill(72));
  const clientStore = makeStore();
  const serverStore = makeStore();
  const aliceEvents = await chainOf(alice, 4, clientStore);
  const bobEvents = await chainOf(bob, 4, serverStore);
  // Events from seq 1 on share one size (seq 0 carries no backlink
  // and is shorter); the bound below is set from that shared size.
  const size = aliceEvents[1].bytes.length;
  assert.ok(aliceEvents.slice(1).every((e) => e.bytes.length === size));
  assert.ok(bobEvents.slice(1).every((e) => e.bytes.length === size));
  // Two events fit by payload sum (2 * size <= bound) but not by
  // encoded size (4 + 2 * (4 + size) > bound): payload accounting
  // emits batches both decoders are bound to reject.
  const limits = { ...DEFAULT_BRIDGE_LIMITS, maxBatchBytes: 2 * size + 4 };
  const [clientEnd, serverEnd] = transportPair();
  serveWithLimits(serverStore, bound, serverEnd, limits);
  const client = new BridgeClient(clientEnd, {
    store: clientStore,
    key: bound,
    bindingId: BINDING,
    limits,
    now: () => NOW,
  });
  const result = await client.sync();
  assert.deepEqual(clientStore.canonical(), serverStore.canonical());
  assert.deepEqual(result.withholding, []);
});

test("a held event that cannot fit any batch fails the session by name", async () => {
  const bound = await importIdKey(new Uint8Array(32).fill(51));
  const alice = await importIdKey(new Uint8Array(32).fill(73));
  const clientStore = makeStore();
  const serverStore = makeStore();
  const events = await chainOf(alice, 2, serverStore);
  const size = events[0].bytes.length;
  // One event's framed size (4 + 4 + size) crosses the bound.
  const limits = { ...DEFAULT_BRIDGE_LIMITS, maxBatchBytes: size + 7 };
  const [clientEnd, serverEnd] = transportPair();
  serveWithLimits(serverStore, bound, serverEnd, limits);
  const client = new BridgeClient(clientEnd, {
    store: clientStore,
    key: bound,
    bindingId: BINDING,
    limits,
    now: () => NOW,
  });
  await assert.rejects(() => client.sync(), /event_too_large/);
});

test("a client answer event that cannot fit any batch fails by name", async () => {
  const bound = await importIdKey(new Uint8Array(32).fill(51));
  const alice = await importIdKey(new Uint8Array(32).fill(74));
  const clientStore = makeStore();
  const serverStore = makeStore();
  const events = await chainOf(alice, 2, clientStore);
  const size = events[0].bytes.length;
  const limits = { ...DEFAULT_BRIDGE_LIMITS, maxBatchBytes: size + 7 };
  const [clientEnd, serverEnd] = transportPair();
  serveWithLimits(serverStore, bound, serverEnd, limits);
  const client = new BridgeClient(clientEnd, {
    store: clientStore,
    key: bound,
    bindingId: BINDING,
    limits,
    now: () => NOW,
  });
  await assert.rejects(() => client.sync(), /cannot fit the .* batch bound/);
});

// Note: the 16 x 64 KiB default-limit scenario is covered at the
// sender level by "the default-limit 16 x 64 KiB case splits at 15
// and every batch decodes" — senders batch raw bytes, and a signed
// event cannot be padded to exactly 64 KiB (event-tree byte strings
// cap at 512 bytes and extension keys are a closed set), so no
// end-to-end session variant of that exact size exists to run.

test("a duplicated key in a Head frame is refused and names the key", () => {
  // #16360: a bridge frame is frontier evidence, so the hosted leg
  // takes the duplicate-key refusal too (#6520) — a duplicated
  // `next_seq` must not collapse last-wins into the announced head.
  const dup = new TextEncoder().encode('[{"author":"abc","next_seq":5,"next_seq":9000,"head":null}]');
  assert.throws(() => parseJson(dup), /duplicate JSON object key "next_seq"/);

  // A duplicate at any depth is refused, naming that key.
  const nested = new TextEncoder().encode('{"outer":{"b":1,"b":2}}');
  assert.throws(() => parseJson(nested), /duplicate JSON object key "b"/);

  // The same frame with each key written once parses as before.
  const clean = new TextEncoder().encode('[{"author":"abc","next_seq":5,"head":null}]');
  assert.deepEqual(parseJson(clean), [{ author: "abc", next_seq: 5, head: null }]);
});

test("onWant rejects non-string want IDs and deduplicates repeated IDs", async () => {
  const bound = await importIdKey(new Uint8Array(32).fill(81));
  const alice = await importIdKey(new Uint8Array(32).fill(82));
  const serverStore = makeStore();
  const [event] = await chainOf(alice, 1, serverStore);

  // 1. Non-string want entry fails closed with want_invalid.
  {
    const [clientEnd, serverEnd] = transportPair();
    const received: Uint8Array[] = [];
    clientEnd.onMessage((d) => {
      received.push(d);
    });
    new BridgeSessionServer({
      store: serverStore,
      bindingId: BINDING,
      irohHex: bound.publicHex,
      transport: serverEnd,
      now: () => NOW,
    });
    await new Promise((r) => setTimeout(r, 10));
    const nonce = new TextDecoder().decode(received[0].subarray(1));
    const { authTranscript, bodyHashHex } = await import("../src/bridge-auth.ts");
    const { bytesToHex } = await import("../src/ed25519.ts");
    const sig = await bound.sign(authTranscript(BINDING, nonce, "ws", bodyHashHex(new Uint8Array(0))));
    const authPayload = new TextEncoder().encode(JSON.stringify({ nonce, signature: bytesToHex(sig) }));
    const authFrame = new Uint8Array(1 + authPayload.length);
    authFrame[0] = TAG.auth;
    authFrame.set(authPayload, 1);
    clientEnd.send(authFrame);
    const badWantPayload = new TextEncoder().encode(JSON.stringify([event.id, 123]));
    const badWantFrame = new Uint8Array(1 + badWantPayload.length);
    badWantFrame[0] = TAG.want;
    badWantFrame.set(badWantPayload, 1);
    clientEnd.send(badWantFrame);
    await new Promise((r) => setTimeout(r, 20));
    const errFrame = received.find((f) => f[0] === TAG.error);
    assert.ok(errFrame, "expected TAG.error for non-string want entry");
    const errBody = parseJson(errFrame.subarray(1)) as { code: string };
    assert.equal(errBody.code, "want_invalid");
  }

  // 2. Repeated IDs in one TAG.want only query heldEvent once per unique ID.
  {
    const [clientEnd, serverEnd] = transportPair();
    const received: Uint8Array[] = [];
    clientEnd.onMessage((d) => {
      received.push(d);
    });
    let heldCalls = 0;
    const origHeld = serverStore.heldEvent.bind(serverStore);
    const eventsProxy = {
      heads: (authors?: string[]) => serverStore.heads(authors),
      syncEntries: () => serverStore.syncEntries(),
      heldEvent: async (id: string) => {
        heldCalls += 1;
        return origHeld(id);
      },
      ingestBatch: serverStore.ingestBatch.bind(serverStore),
      ingestVerifiedBatch: serverStore.ingestVerifiedBatch.bind(serverStore),
      conflictReports: serverStore.conflictReports.bind(serverStore),
    };
    new BridgeSessionServer({
      store: serverStore,
      events: eventsProxy,
      bindingId: BINDING,
      irohHex: bound.publicHex,
      transport: serverEnd,
      now: () => NOW,
    });
    await new Promise((r) => setTimeout(r, 10));
    const nonce = new TextDecoder().decode(received[0].subarray(1));
    const { authTranscript, bodyHashHex } = await import("../src/bridge-auth.ts");
    const { bytesToHex } = await import("../src/ed25519.ts");
    const sig = await bound.sign(authTranscript(BINDING, nonce, "ws", bodyHashHex(new Uint8Array(0))));
    const authPayload = new TextEncoder().encode(JSON.stringify({ nonce, signature: bytesToHex(sig) }));
    const authFrame = new Uint8Array(1 + authPayload.length);
    authFrame[0] = TAG.auth;
    authFrame.set(authPayload, 1);
    clientEnd.send(authFrame);
    const dupWantPayload = new TextEncoder().encode(JSON.stringify([event.id, event.id, event.id]));
    const dupWantFrame = new Uint8Array(1 + dupWantPayload.length);
    dupWantFrame[0] = TAG.want;
    dupWantFrame.set(dupWantPayload, 1);
    clientEnd.send(dupWantFrame);
    await new Promise((r) => setTimeout(r, 20));
    assert.equal(heldCalls, 1, "duplicate want IDs must be deduplicated before heldEvent lookup");
    const batchFrames = received.filter((f) => f[0] === TAG.batch);
    assert.equal(batchFrames.length, 1);
    assert.equal(decodeBatch(batchFrames[0].subarray(1), DEFAULT_BRIDGE_LIMITS).length, 1);
  }
});

test("onBatch preflight deduplicates repeated events in a batch before guardBatch accounting", async () => {
  const bound = await importIdKey(new Uint8Array(32).fill(83));
  const alice = await importIdKey(new Uint8Array(32).fill(84));
  const serverStore = makeStore();
  const [event] = await chainOf(alice, 1, makeStore());
  const observedBytes: number[] = [];
  const [clientEnd, serverEnd] = transportPair();
  const received: Uint8Array[] = [];
  clientEnd.onMessage((d) => {
    received.push(d);
  });
  new BridgeSessionServer({
    store: serverStore,
    bindingId: BINDING,
    irohHex: bound.publicHex,
    transport: serverEnd,
    now: () => NOW,
    guardBatch: (newBytes) => {
      observedBytes.push(newBytes);
      return true;
    },
  });
  await new Promise((r) => setTimeout(r, 10));
  const nonce = new TextDecoder().decode(received[0].subarray(1));
  const { authTranscript, bodyHashHex } = await import("../src/bridge-auth.ts");
  const { bytesToHex } = await import("../src/ed25519.ts");
  const sig = await bound.sign(authTranscript(BINDING, nonce, "ws", bodyHashHex(new Uint8Array(0))));
  const authPayload = new TextEncoder().encode(JSON.stringify({ nonce, signature: bytesToHex(sig) }));
  const authFrame = new Uint8Array(1 + authPayload.length);
  authFrame[0] = TAG.auth;
  authFrame.set(authPayload, 1);
  clientEnd.send(authFrame);
  const wireBatch = encodeBatch([event.bytes, event.bytes]);
  const batchFrame = new Uint8Array(1 + wireBatch.length);
  batchFrame[0] = TAG.batch;
  batchFrame.set(wireBatch, 1);
  clientEnd.send(batchFrame);
  await new Promise((r) => setTimeout(r, 30));
  assert.deepEqual(observedBytes, [event.bytes.length]);
});

test("the server never lists its sync set to answer range flights", async () => {
  const bound = await importIdKey(new Uint8Array(32).fill(52));
  const keys = await Promise.all(Array.from({ length: 12 }, (_, i) => importIdKey(new Uint8Array(32).fill(150 + i))));
  const clientStore = makeStore();
  const serverStore = makeStore();
  for (const [i, key] of keys.entries()) await chainOf(key, 6, i % 2 === 0 ? clientStore : serverStore);
  const loadSet = serverStore.syncEntries.bind(serverStore);
  let loads = 0;
  serverStore.syncEntries = () => {
    loads++;
    return loadSet();
  };
  const [clientEnd, serverEnd] = transportPair();
  let flights = 0;
  const countingEnd: FrameTransport = {
    send: (data) => serverEnd.send(data),
    onMessage: (cb) =>
      serverEnd.onMessage((data) => {
        if (data[0] === TAG.range) flights++;
        return cb(data);
      }),
    onClose: (cb) => serverEnd.onClose(cb),
    close: () => serverEnd.close(),
  };
  // Small k and t force several range rounds.
  serve(serverStore, bound, countingEnd, { ...DEFAULT_RANGE_PARAMS, k: 2, t: 2 });
  const client = new BridgeClient(clientEnd, {
    store: clientStore,
    key: bound,
    params: { ...DEFAULT_RANGE_PARAMS, k: 2, t: 2 },
    bindingId: BINDING,
    now: () => NOW,
  });
  await client.sync();
  assert.deepEqual(clientStore.canonical(), serverStore.canonical());
  assert.ok(flights > 2, `expected several range flights, got ${flights}`);
  // Before the cache, every flight but the closing one reloaded it;
  // with the range index (#29782) the server never lists it at all,
  // not even to build the index.
  assert.equal(loads, 0, `expected no sync-set load across ${flights} range flights, got ${loads}`);
});

test("a pushed batch's ack names only its own authors' conflicts", async () => {
  const bound = await importIdKey(new Uint8Array(32).fill(51));
  const alice = await importIdKey(new Uint8Array(32).fill(71));
  const bob = await importIdKey(new Uint8Array(32).fill(72));
  const clientStore = makeStore();
  const serverStore = makeStore();
  // The server already holds a fork proof for Alice.
  const [e0] = await chainOf(alice, 1);
  const forkOf = (body: string) =>
    signEvent(alice, { seq: 1, backlink: e0.idBytes, kind: "message", body: new TextEncoder().encode(body) });
  serverStore.ingestBatch([e0, await forkOf("a"), await forkOf("b")], NOW);
  assert.equal(serverStore.conflictReports().length, 1);
  // The client pushes Bob's chain only.
  await chainOf(bob, 2, clientStore);
  const [clientEnd, serverEnd] = transportPair();
  serve(serverStore, bound, serverEnd);
  const acks: { conflicts: { author: string }[] }[] = [];
  const relay: FrameTransport = {
    send: (d) => clientEnd.send(d),
    onMessage: (cb) =>
      clientEnd.onMessage((d) => {
        if (d[0] === TAG.ack) acks.push(JSON.parse(new TextDecoder().decode(d.subarray(1))));
        return cb(d);
      }),
    onClose: (cb) => clientEnd.onClose(cb),
    close: () => clientEnd.close(),
  };
  await new BridgeClient(relay, { store: clientStore, key: bound, bindingId: BINDING, now: () => NOW }).sync();
  assert.equal(serverStore.chainOf(bob.publicHex).next_seq, 2);
  assert.ok(acks.length >= 1);
  assert.deepEqual(
    acks.map((a) => a.conflicts.map((c) => c.author)),
    acks.map(() => []),
  );
});
