// #22076 (IDEA-0021): the sync-layer remainder of the peer/hosted
// equivalence fixture — the limbs test/three-store-equivalence.test.ts
// named as NOT covered there, pinned at the layer they live in:
//
// 1. Resume watermark ≠ server receipt. hosted-worker/src/sync-coord.ts
//    supplies per-peer resume watermarks while the bridge store decides
//    ingestion (Drew's spec, issue #22076 comment 7640896563: "A resume
//    watermark alone must never imply a server receipt"). A watermark
//    is a peer-asserted resume point SyncCoord durably stores; it can
//    claim events the store never received. The store's chain state is
//    the only receipt, and only the owning session's advance() may move
//    the durable resume point — a fresh session's asserted watermark
//    never rewrites it.
//
// 2. Denied pull. A bridge session that has not authenticated may not
//    pull: a want/range request before auth is refused with an
//    `auth_required` error frame and the session is closed, having
//    served no event data.
//
// 3. Unsupported envelope formats are explicitly flagged. An envelope
//    whose header version is not 1, or whose domain tag is not
//    id.events.v1, is refused at decode with the named Malformed
//    reason; decodeEntries carries that reason into an explicit
//    `refused: malformed` outcome on both hosted stores, and nothing
//    is stored. The refusals do not poison the store: a valid event
//    still ingests afterwards.
//
// Scope note: simulated adapter parity only — this is not a deployed
// Worker run, exactly as in the three-store suite.
import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { BRIDGE_SCHEMA, BridgeStore } from "../src/bridge-store.ts";
import { D1BridgeStore, type D1Binding, type D1BoundStatement } from "../src/d1-bridge-store.ts";
import { SYNC_COORD_SCHEMA, SyncCoord } from "../src/sync-coord.ts";
import { BridgeSessionServer, TAG, decodeEntries, type FrameTransport } from "../src/bridge-session.ts";
import { BridgeRevocationRegistry } from "../src/bridge-admission.ts";
import { importIdKey } from "../src/ed25519.ts";
import { decodeEvent, signEvent } from "../src/event.ts";
import { encodeCanonical, type CborValue } from "../../../hosted-primitives/src/canonical-cbor.ts";

const NOW = 1_000_000;
const BINDING = "aa".repeat(16);
const text = (s: string) => new TextEncoder().encode(s);

function fakeSql(db: DatabaseSync) {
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

test("resume watermark: a stored watermark never implies a server receipt", async () => {
  const db = new DatabaseSync(":memory:");
  const sql = fakeSql(db);
  for (const statement of BRIDGE_SCHEMA) sql.exec(statement);
  sql.exec("CREATE TABLE IF NOT EXISTS bridge_meta (key TEXT PRIMARY KEY, value TEXT NOT NULL)");
  for (const statement of SYNC_COORD_SCHEMA) sql.exec(statement);
  const store = new BridgeStore(sql as never);
  const coord = new SyncCoord(sql as never, "tenant-a", () => 5_000);

  const author = await importIdKey(new Uint8Array(32).fill(61));
  const note1 = await signEvent(author, { seq: 0, kind: "message", body: text("first note") });
  const note2 = await signEvent(author, {
    seq: 1,
    backlink: note1.idBytes,
    kind: "message",
    body: text("second note"),
  });

  // The peer's session advances its resume watermark over both events —
  // SyncCoord durably stores the assertion without consulting the store.
  coord.own("peer-a", "session-1", []);
  const claimed = [{ author: author.authorHex, next_seq: 2, head: note2.id }];
  coord.advance("peer-a", "session-1", claimed);
  assert.deepEqual(coord.get("peer-a")?.watermark, claimed);

  // The watermark alone is not a receipt: the store — the only place a
  // receipt can exist — has never seen either event.
  assert.deepEqual(store.chainOf(author.authorHex), { next_seq: 0, head: null, frozen: false });
  assert.deepEqual(store.canonical(), { chains: {}, applied: {}, waiting: [], proofs: [] });

  // Ingestion is what creates the receipt, and it lands in the store,
  // not in the watermark: after the real transfer the chain state —
  // and only the chain state — proves both events are held.
  const outcomes = store.ingestBatch([note1, note2], NOW);
  assert.deepEqual(
    outcomes.map((o) => o.kind),
    ["accepted", "accepted"],
  );
  assert.deepEqual(store.chainOf(author.authorHex), { next_seq: 2, head: note2.id, frozen: false });

  // A fresh session cannot move the resume point by assertion: it
  // resumes from the durable watermark, whatever it claims at own().
  coord.end("peer-a", "session-1");
  const resumed = coord.own("peer-a", "session-2", [{ author: author.authorHex, next_seq: 0, head: null }]);
  assert.deepEqual(resumed.watermark, claimed, "own() resumes from the durable watermark, not the asserted one");
});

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

test("denied pull: an unauthenticated session may not pull", async () => {
  const db = new DatabaseSync(":memory:");
  const sql = fakeSql(db);
  for (const statement of BRIDGE_SCHEMA) sql.exec(statement);
  const store = new BridgeStore(sql as never);
  new BridgeRevocationRegistry(store).synchronize([], {
    bindingId: BINDING,
    sequence: 1,
    issuedAtMs: NOW - 1_000,
    expiresAtMs: NOW + 3_600_000,
  });
  const peer = await importIdKey(new Uint8Array(32).fill(61));

  const serverEnd = new End();
  const clientEnd = new End();
  serverEnd.peer = clientEnd;
  clientEnd.peer = serverEnd;
  const received: Uint8Array[] = [];
  let clientClosed = false;
  clientEnd.onMessage((d) => {
    received.push(d);
  });
  clientEnd.onClose(() => {
    clientClosed = true;
  });
  new BridgeSessionServer({
    store,
    bindingId: BINDING,
    irohHex: peer.publicHex,
    transport: serverEnd,
    now: () => NOW,
  });

  // Before any auth frame, the client asks to pull (a want request).
  const want = new Uint8Array([TAG.want, ...text(JSON.stringify({ ids: [] }))]);
  clientEnd.send(want);
  for (let i = 0; i < 50 && !clientClosed; i++) {
    await new Promise((r) => setTimeout(r, 10));
  }

  // The session answered with its challenge and then exactly one
  // refusal — an auth_required error frame — and closed. No event
  // data was served to the unauthenticated peer.
  assert.equal(clientClosed, true, "the denied session is closed");
  assert.deepEqual(
    received.map((f) => f[0]),
    [TAG.challenge, TAG.error],
  );
  const error = JSON.parse(new TextDecoder().decode(received[1].subarray(1))) as { code: string };
  assert.equal(error.code, "auth_required");
});

const cu = (v: bigint): CborValue => ({ kind: "uint", value: v });
const cb = (v: Uint8Array): CborValue => ({ kind: "bytes", value: v });
const ct = (v: string): CborValue => ({ kind: "text", value: v });

/** A structurally complete envelope with a caller-chosen header
 * version and domain tag (seq 0, no payload). The signature bytes are
 * filler: both refusals below are structural and fire before the
 * signature is ever checked. */
function envelope(version: bigint, domain: string, author: Uint8Array): Uint8Array {
  const ext: CborValue = {
    kind: "map",
    value: [
      [ct("domain"), ct(domain)],
      [ct("kind"), ct("message")],
      [ct("group"), { kind: "null" }],
      [ct("after"), { kind: "array", value: [] }],
    ],
  };
  return encodeCanonical({
    kind: "array",
    value: [cu(version), cb(author), cb(new Uint8Array(64).fill(7)), cu(0n), cu(0n), ext],
  });
}

test("unsupported envelope formats are explicitly flagged and refused on both hosted stores", async () => {
  const author = await importIdKey(new Uint8Array(32).fill(61));
  const v2 = envelope(2n, "id.events.v1", author.publicRaw);
  const foreignDomain = envelope(1n, "id.events.v2", author.publicRaw);

  // Decode names the refusal: not version 1, or not our domain tag.
  await assert.rejects(() => decodeEvent(v2), /header version is not 1/);
  await assert.rejects(() => decodeEvent(foreignDomain), /domain tag id\.events\.v2 is not id\.events\.v1/);

  // The session ingress gate carries the named reasons through as
  // explicit malformed entries — flagged, never silently dropped.
  const entries = await decodeEntries([v2, foreignDomain]);
  assert.deepEqual(entries[0], { malformed: "header version is not 1" });
  assert.deepEqual(entries[1], { malformed: "domain tag id.events.v2 is not id.events.v1" });

  // Both hosted stores refuse them in place and store nothing.
  const db = new DatabaseSync(":memory:");
  const sql = fakeSql(db);
  for (const statement of BRIDGE_SCHEMA) sql.exec(statement);
  sql.exec("CREATE TABLE IF NOT EXISTS bridge_meta (key TEXT PRIMARY KEY, value TEXT NOT NULL)");
  const durable = new BridgeStore(sql as never);
  const durableOutcomes = durable.ingestBatch(entries, NOW);
  assert.deepEqual(
    durableOutcomes.map((o) => (o.kind === "refused" ? `${o.kind}:${o.reason}` : o.kind)),
    ["refused:malformed", "refused:malformed"],
  );
  assert.deepEqual(durable.canonical(), { chains: {}, applied: {}, waiting: [], proofs: [] });

  const d1 = new D1BridgeStore(fakeD1Binding());
  await d1.ensureSchema();
  const d1Outcomes = await d1.ingestBatch(entries, NOW);
  assert.deepEqual(
    d1Outcomes.map((o) => (o.kind === "refused" ? `${o.kind}:${o.reason}` : o.kind)),
    ["refused:malformed", "refused:malformed"],
  );
  assert.deepEqual((await d1.canonical()).chains, {});

  // The refusals do not poison either store: a valid event ingests.
  const note = await signEvent(author, { seq: 0, kind: "message", body: text("valid after refusals") });
  assert.equal(durable.ingestBatch([note], NOW)[0].kind, "accepted");
  assert.equal((await d1.ingestBatch([note], NOW))[0].kind, "accepted");
});
