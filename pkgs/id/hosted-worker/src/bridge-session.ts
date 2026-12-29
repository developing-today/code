// The bridge wire protocol: authenticated push/pull sessions
// between a native node (or the reference client below) and the
// hosted per-user store, over one ordered binary message channel —
// a WebSocket in production.
//
// A session is the #2276 proof of concept's session, hardened into
// the production shape the #2046 investigation requires:
//
//   CHALLENGE / AUTH   the ID-key proof (bridge-auth.ts); nothing
//                      moves before it verifies.
//   HELLO              each side announces its chain heads — the
//                      frontier evidence withholding detection reads.
//   RESUME / RESUMED   a returning client may present the token of
//                      its last completed session plus its positions;
//                      the token is checked, the positions are
//                      evidence only, and the range exchange below
//                      re-derives the truth either way.
//   RANGE flights      range.ts reconciliation over the sync set.
//                      Because fork-blindness is real (the
//                      investigation, finding 2), the exchange is
//                      the proof-carrying range protocol, never a
//                      height comparison.
//   WANT / BATCH /     each side asks for the ids it learned it is
//   WANT_END / ACK     missing; batches are bounded in count and
//                      bytes, and every batch is acknowledged with
//                      its ingest outcomes, so a sender can retry
//                      exactly what was refused — and a re-sent event
//                      is a duplicate, never a second copy.
//   DONE / TOKEN       both sides done; the store issues the resume
//                      token for the next session.
//
// Withholding is detectable, not silent: if a peer announces a head
// it never delivers, `detectWithholding` produces the evidence
// record (announced head vs applied frontier) at session end.
//
// Bounds, all enforced on receipt: event bytes, batch count, batch
// bytes, want count, frame size, and the range session budget from
// range.ts. A session that breaks a bound ends with a named error.

import {
  authTranscript,
  bodyHashHex,
  checkResumeToken,
  issueNonce,
  issueResumeToken,
  mintVerifiedBridgeBatch,
  restoreVerifiedBridgePeer,
  verifyProof,
  type VerifiedBridgePeer,
} from "./bridge-auth.ts";
import {
  admitHostedBridgeBatch,
  BridgeRevocationRegistry,
  type BridgeOutboxHook,
  type BridgePrepareHook,
} from "./bridge-admission.ts";
import type { BridgeStore, ConflictReport, HeldEvent, IngestOutcome } from "./bridge-store.ts";
import { FailClosed } from "./routing.ts";
import { bytesToHex, type IdKey } from "./ed25519.ts";
import { decodeEvent, Malformed, type SignedEvent } from "./event.ts";
import {
  allSkip,
  decodeFrame,
  decodeFlight,
  frameEntryCount,
  frameFlight,
  RangeParty,
  type RangeEntry,
  type RangeParams,
  type RangeResponder,
  DEFAULT_RANGE_PARAMS,
  ENTRY_CHARGE,
} from "./range.ts";
import {
  AsyncIndexedRangeParty,
  IndexedRangeParty,
  type AsyncRangeIndexSource,
  type RangeIndexSource,
} from "./range-index.ts";

export const TAG = {
  challenge: 0x01,
  auth: 0x02,
  hello: 0x10,
  range: 0x11,
  want: 0x12,
  batch: 0x13,
  done: 0x14,
  resume: 0x15,
  resumed: 0x16,
  token: 0x17,
  ack: 0x18,
  wantEnd: 0x19,
  /** HELLO without the client's heads; the server answers in HEADS
   * pages (#30609). */
  helloPaged: 0x1a,
  /** RESUME by token alone; the server answers in HEADS pages (#30609). */
  resumePaged: 0x1b,
  /** One page of the server's heads: `{ heads, more }` (#30609). */
  heads: 0x1c,
  error: 0x1f,
} as const;

/** Heads one HEADS page carries: about 340 KB of JSON, well under the
 * 1 MiB message the hosted socket takes, whatever the author count. */
export const HEADS_PAGE = 2048;

export interface BridgeLimits {
  maxEventBytes: number;
  maxBatchEvents: number;
  maxBatchBytes: number;
  maxWantIds: number;
}

export const DEFAULT_BRIDGE_LIMITS: BridgeLimits = {
  maxEventBytes: 64 * 1024,
  maxBatchEvents: 64,
  maxBatchBytes: 1024 * 1024,
  maxWantIds: 512,
};

export interface Head {
  author: string;
  next_seq: number;
  head: string | null;
}

export interface Withholding {
  author: string;
  announced_next_seq: number;
  announced_head: string | null;
  actual_next_seq: number;
  undelivered: string[];
}

/** Withholding evidence, the investigation's shape: for each
 * announced head the store cannot apply, the events the peer
 * authored (from what arrived, plus the announced head itself when
 * it is among the missing) that never became held here. An author
 * whose events arrived but wait on a withheld dependency is not
 * itself withholding — its own head applies or waits on another
 * author's gap, and the record names the author actually missing. */
export function detectWithholding(
  announced: Head[],
  store: BridgeStore,
  authored: { author: string; id: string }[],
  missing: Set<string>,
): Withholding[] {
  const held = new Set(store.syncEntries().map((e) => e.id));
  const out: Withholding[] = [];
  for (const head of announced) {
    const chain = store.chainOf(head.author);
    if (chain.next_seq >= head.next_seq) continue;
    const undelivered = new Set<string>();
    for (const pair of authored) {
      if (pair.author === head.author && !held.has(pair.id)) undelivered.add(pair.id);
    }
    if (head.head && missing.has(head.head)) undelivered.add(head.head);
    if (undelivered.size > 0) {
      out.push({
        author: head.author,
        announced_next_seq: head.next_seq,
        announced_head: head.head,
        actual_next_seq: chain.next_seq,
        undelivered: [...undelivered].sort(),
      });
    }
  }
  return out;
}

// ----- batch codec ---------------------------------------------------

/** Bytes one event occupies inside an encoded batch: its 4-byte
 * length prefix plus its payload. Senders budget this framed size —
 * receivers enforce maxBatchBytes against the encoded batch, not
 * the payload sum (#14644). */
export function encodedEventBytes(event: Uint8Array): number {
  return 4 + event.length;
}

/** The encoded size of a batch of `events`: the 4-byte count prefix
 * plus every event's framed size — exactly what encodeBatch emits
 * and what decodeBatch bounds. */
export function encodedBatchBytes(events: Uint8Array[]): number {
  let size = 4;
  for (const e of events) size += encodedEventBytes(e);
  return size;
}

/** Splits `events` into batches that each fit `limits` by count and
 * by encoded size, preserving order: a batch closes before the
 * first event that would cross either bound. An event whose framed
 * size alone exceeds maxBatchBytes can never be sent under these
 * limits — that is a named error, never an oversized batch. */
export function splitBatches(events: Uint8Array[], limits: BridgeLimits): Uint8Array[][] {
  const batches: Uint8Array[][] = [];
  let batch: Uint8Array[] = [];
  let batchBytes = 4; // the encoded count prefix
  for (const event of events) {
    const framed = encodedEventBytes(event);
    if (batch.length > 0 && (batch.length >= limits.maxBatchEvents || batchBytes + framed > limits.maxBatchBytes)) {
      batches.push(batch);
      batch = [];
      batchBytes = 4;
    }
    if (batchBytes + framed > limits.maxBatchBytes) {
      throw new Error(`event of ${event.length} bytes cannot fit the ${limits.maxBatchBytes}-byte batch bound`);
    }
    batch.push(event);
    batchBytes += framed;
  }
  if (batch.length > 0) batches.push(batch);
  return batches;
}

export function encodeBatch(events: Uint8Array[]): Uint8Array<ArrayBuffer> {
  const out = new Uint8Array(encodedBatchBytes(events));
  const view = new DataView(out.buffer);
  view.setUint32(0, events.length);
  let at = 4;
  for (const e of events) {
    view.setUint32(at, e.length);
    at += 4;
    out.set(e, at);
    at += e.length;
  }
  return out;
}

export function decodeBatch(bytes: Uint8Array, limits: BridgeLimits): Uint8Array[] {
  if (bytes.length > limits.maxBatchBytes) {
    throw new Error(`batch of ${bytes.length} bytes is over the ${limits.maxBatchBytes}-byte bound`);
  }
  if (bytes.length < 4) throw new Error("batch is truncated");
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const count = view.getUint32(0);
  if (count > limits.maxBatchEvents) {
    throw new Error(`batch of ${count} events is over the ${limits.maxBatchEvents}-event bound`);
  }
  const events: Uint8Array[] = [];
  let at = 4;
  for (let i = 0; i < count; i++) {
    if (at + 4 > bytes.length) throw new Error("batch is truncated");
    const len = view.getUint32(at);
    at += 4;
    if (len > limits.maxEventBytes) {
      throw new Error(`event of ${len} bytes is over the ${limits.maxEventBytes}-byte bound`);
    }
    if (at + len > bytes.length) throw new Error("batch is truncated");
    events.push(bytes.subarray(at, at + len));
    at += len;
  }
  if (at !== bytes.length) throw new Error("trailing bytes after the batch");
  return events;
}

/** Hosted signed-event ingress gate for the existing LogSync/range-sync
 * representation: every event is structurally/semantically decoded and its
 * author signature verified before BridgeStore can admit it. The enclosing
 * bridge session separately authenticates the bound peer key and tenant; the
 * store then enforces replay, chain order and fork evidence. Invalid events
 * become explicit refusals, never partially admitted data. */
export async function decodeEntries(
  rawEvents: Uint8Array[],
): Promise<(Awaited<ReturnType<typeof decodeEvent>> | { malformed: string })[]> {
  const entries: (Awaited<ReturnType<typeof decodeEvent>> | { malformed: string })[] = [];
  for (const raw of rawEvents) {
    try {
      entries.push(await decodeEvent(raw));
    } catch (e) {
      entries.push({ malformed: e instanceof Malformed ? e.message : "event failed to decode" });
    }
  }
  return entries;
}

export function summarizeOutcomes(outcomes: readonly IngestOutcome[]): Record<string, number> {
  const summary: Record<string, number> = {
    received: outcomes.length,
    accepted: 0,
    duplicate: 0,
    fork: 0,
    waiting: 0,
    refused: 0,
  };
  for (const o of outcomes) summary[o.kind] += 1;
  return summary;
}

// ----- transport -----------------------------------------------------

export interface FrameTransport {
  send(data: Uint8Array): void;
  onMessage(cb: (data: Uint8Array) => void | Promise<void>): void;
  onClose(cb: () => void): void;
  close(): void;
}

function frame(tag: number, payload: Uint8Array): Uint8Array {
  const out = new Uint8Array(1 + payload.length);
  out[0] = tag;
  out.set(payload, 1);
  return out;
}

const TEXT_ENCODER = new TextEncoder();
const TEXT_DECODER = new TextDecoder();
const HELD_EVENT_CONCURRENCY = 32;

async function fetchHeldEventsInChunks(events: SyncEventStore, ids: readonly string[]): Promise<(HeldEvent | null)[]> {
  if (events.heldEventsById) {
    const found = await events.heldEventsById(ids);
    return ids.map((id) => found.get(id) ?? null);
  }
  const out: (HeldEvent | null)[] = new Array(ids.length);
  for (let i = 0; i < ids.length; i += HELD_EVENT_CONCURRENCY) {
    const slice = ids.slice(i, i + HELD_EVENT_CONCURRENCY);
    const results = await Promise.all(slice.map((id) => events.heldEvent(id)));
    for (let j = 0; j < results.length; j++) {
      out[i + j] = results[j];
    }
  }
  return out;
}

function jsonFrame(tag: number, value: unknown): Uint8Array {
  return frame(tag, TEXT_ENCODER.encode(JSON.stringify(value)));
}

/**
 * Parses one peer bridge frame, refusing a duplicated object key at
 * any depth (#16360, contract #6520): `JSON.parse` collapses a
 * duplicate last-wins, and a bridge frame is frontier evidence — the
 * document this leg acts on must be the document as written. The
 * refusal names the repeated key, in the native gate's vocabulary.
 */
export function parseJson(payload: Uint8Array): unknown {
  const text = TEXT_DECODER.decode(payload);
  const value: unknown = JSON.parse(text);
  assertNoDuplicateKeys(text);
  return value;
}

const STRING_ESCAPES: Record<string, string> = {
  '"': '"',
  "\\": "\\",
  "/": "/",
  b: "\b",
  f: "\f",
  n: "\n",
  r: "\r",
  t: "\t",
};

/**
 * Refuses a duplicated object key at any depth in `text`, naming the
 * key. The text has already parsed, so it is well-formed JSON; this
 * pass only tracks each object's key set. Keys are compared after
 * escape decoding, as `JSON.parse` compares them.
 */
function assertNoDuplicateKeys(text: string): void {
  interface ObjectFrame {
    keys: Set<string>;
    expectingKey: boolean;
  }
  const stack: (ObjectFrame | null)[] = []; // null: an array frame
  let i = 0;
  const readString = (): string => {
    // text[i] is the opening quote; returns the decoded string and
    // leaves i just past the closing quote.
    let out = "";
    i += 1;
    while (text[i] !== '"') {
      const ch = text[i];
      if (ch === "\\") {
        const esc = text[i + 1];
        if (esc === "u") {
          out += String.fromCharCode(parseInt(text.slice(i + 2, i + 6), 16));
          i += 6;
        } else {
          out += STRING_ESCAPES[esc] ?? esc;
          i += 2;
        }
      } else {
        out += ch;
        i += 1;
      }
    }
    i += 1;
    return out;
  };
  while (i < text.length) {
    const ch = text[i];
    if (ch === "{") {
      stack.push({ keys: new Set<string>(), expectingKey: true });
      i += 1;
    } else if (ch === "[") {
      stack.push(null);
      i += 1;
    } else if (ch === "}" || ch === "]") {
      stack.pop();
      i += 1;
    } else if (ch === ",") {
      const top = stack[stack.length - 1];
      if (top) top.expectingKey = true;
      i += 1;
    } else if (ch === '"') {
      const top = stack[stack.length - 1];
      if (top && top.expectingKey) {
        const key = readString();
        if (top.keys.has(key)) {
          throw new Error(`duplicate JSON object key ${JSON.stringify(key)}`);
        }
        top.keys.add(key);
        top.expectingKey = false;
      } else {
        readString(); // a value string: skipped, its decode unused
      }
    } else {
      i += 1; // whitespace, ":", and scalar characters
    }
  }
}

// ----- the server session (the hosted store side) --------------------

type Awaitable<T> = T | Promise<T>;

/** The event log a server session syncs against (#15538). The
 * Durable Object's `BridgeStore` answers synchronously; the tenant's
 * `D1BridgeStore` answers through D1's async binding. The session
 * awaits every call, so the same protocol code serves either. */
export interface SyncEventStore {
  heads(authors?: string[]): Awaitable<Head[]>;
  syncEntries(): Awaitable<{ author: string; seq: number; id: string }[]>;
  heldEvent(id: string): Awaitable<HeldEvent | null>;
  /** The ids among `ids` this store holds, in fewer round trips
   * than one `heldEvent` each. Optional: a store without it is asked
   * id by id (#29742). */
  heldIds?(ids: readonly string[]): Awaitable<Set<string>>;
  /** The store's range index, built first if it has none yet; a store
   * without one answers range flights from `syncEntries` (#29782). */
  rangeIndex?(): Awaitable<RangeIndexSource | AsyncRangeIndexSource>;
  /** The events among `ids` this store holds, with their bytes, in
   * fewer round trips than one `heldEvent` each. Optional (#29745). */
  heldEventsById?(ids: readonly string[]): Awaitable<Map<string, HeldEvent>>;
  ingestBatch(entries: (SignedEvent | { malformed: string })[], nowMs: number): Awaitable<IngestOutcome[]>;
  ingestVerifiedBatch(
    receipt: import("./bridge-auth.ts").VerifiedBridgeBatch,
    bindingId: string,
    topic: "push" | "ws",
    wireBatch: Uint8Array,
    rawEvents: Uint8Array[],
    nowMs: number,
  ): Awaitable<IngestOutcome[]>;
  /** Open fork reports; given authors, only theirs (#30230). */
  conflictReports(authors?: readonly string[]): Awaitable<ConflictReport[]>;
}

export interface ServerSessionOptions {
  /** The host's own store: session nonces and resume tokens live
   * here, and so does the event log unless `events` names another. */
  store: BridgeStore;
  /** Where the event log of record lives, when it is not `store`:
   * the tenant's D1 database (#15538). */
  events?: SyncEventStore;
  bindingId: string;
  /** The bound ID key (hex) from the binding record. */
  irohHex: string;
  transport: FrameTransport;
  params?: RangeParams;
  limits?: BridgeLimits;
  now?: () => number;
  /** Pre-commit guard: given the bytes a valid batch would add, return
   * true to continue, false to refuse it as over the storage ceiling,
   * or a named migration refusal. This check never commits. */
  guardBatch?: (newBytes: number) => Awaitable<boolean | { code: string; message: string }>;
  /** Deterministically ordered hosted Bridge lifecycle hooks. */
  prepareHooks?: readonly BridgePrepareHook[];
  outboxHooks?: readonly BridgeOutboxHook[];
  /** Durable-store watermark callbacks around the lifecycle commit edge. */
  beforeBatchCommit?: () => Awaitable<void>;
  afterBatchCommit?: (outcomes: readonly IngestOutcome[]) => Awaitable<void>;
  /** #15484: continue a session from a snapshot instead of starting
   * one. The CHALLENGE is not re-sent: the peer is mid-session. */
  resume?: BridgeSessionSnapshot;
  /** #15484: called with the session's snapshot after every message
   * it handles, so a host that may be evicted between messages (a
   * hibernating WebSocket) can persist it. */
  onSettled?: (snapshot: BridgeSessionSnapshot) => void;
}

/** Everything a server session keeps between messages (#15484).
 * Plain JSON, so a hibernating host can store it and rebuild the
 * session after its object is evicted. */
export interface BridgeSessionSnapshot {
  v: 1;
  authed: boolean;
  peerReceiptId?: string | null;
  /** Kept for the version-1 shape and always written empty (#30578):
   * the server never reads a peer's announced heads, and storing them
   * rewrote every one on each message. */
  announced: Head[];
  learned: string[];
  /** The frames of a range flight still arriving, hex-encoded. */
  rangeFlight: string[];
  spent: number;
  closed: boolean;
  tokenIssued: boolean;
}

function hexToBytes(hex: string): Uint8Array {
  if (hex.length % 2 !== 0 || !/^[0-9a-f]*$/.test(hex)) throw new Error("not lowercase hex");
  const out = new Uint8Array(hex.length / 2);
  for (let i = 0; i < out.length; i++) out[i] = parseInt(hex.slice(i * 2, i * 2 + 2), 16);
  return out;
}

/** Heads a HELLO or RESUME may name. A message is at most 1 MiB, which
 * holds fewer heads than this, so the message bound is the real one
 * (#30578): at 256, a device holding more authors could not sync. */
export const MAX_ANNOUNCED_HEADS = 32_768;

function parseHeads(raw: unknown): Head[] {
  if (!Array.isArray(raw) || raw.length > MAX_ANNOUNCED_HEADS) {
    throw new Error(`announced heads must be an array of at most ${MAX_ANNOUNCED_HEADS} entries`);
  }
  return raw.map((item) => {
    if (!item || typeof item !== "object" || Array.isArray(item)) {
      throw new Error("each head must be an object");
    }
    const h = item as Record<string, unknown>;
    if (
      typeof h.author !== "string" ||
      h.author.length === 0 ||
      h.author.length > 128 ||
      typeof h.next_seq !== "number" ||
      !Number.isSafeInteger(h.next_seq) ||
      h.next_seq < 0 ||
      (h.head !== null && (typeof h.head !== "string" || h.head.length > 128))
    ) {
      throw new Error("invalid head entry");
    }
    return { author: h.author, next_seq: h.next_seq, head: h.head as string | null };
  });
}

/** Parse a stored snapshot; throws on anything that is not exactly
 * a version-1 snapshot, so a damaged row never half-restores. */
export function parseSessionSnapshot(value: unknown): BridgeSessionSnapshot {
  const s = value as Partial<BridgeSessionSnapshot> | null;
  if (
    !s ||
    typeof s !== "object" ||
    s.v !== 1 ||
    typeof s.authed !== "boolean" ||
    (s.peerReceiptId !== undefined && s.peerReceiptId !== null && typeof s.peerReceiptId !== "string") ||
    !Array.isArray(s.announced) ||
    !Array.isArray(s.learned) ||
    !s.learned.every((id) => typeof id === "string") ||
    !Array.isArray(s.rangeFlight) ||
    !s.rangeFlight.every((f) => typeof f === "string") ||
    typeof s.spent !== "number" ||
    !Number.isFinite(s.spent) ||
    s.spent < 0 ||
    typeof s.closed !== "boolean" ||
    typeof s.tokenIssued !== "boolean"
  ) {
    throw new Error("not a bridge session snapshot");
  }
  parseHeads(s.announced);
  for (const f of s.rangeFlight) hexToBytes(f);
  return s as BridgeSessionSnapshot;
}

export class BridgeSessionServer {
  private authed = false;
  private verifiedPeer: VerifiedBridgePeer | null = null;
  private learned = new Set<string>();
  private rangeFlight: Uint8Array[] = [];
  /** The sync set's range party, built once per session and rebuilt
   * only after this session ingests a batch: loading and sorting the
   * whole set on every flight cost O(n log n) per round. Other writers'
   * events reach the next session, as they would have if they had
   * landed a moment later. Not snapshotted: a resumed session rebuilds. */
  private rangeParty: RangeResponder | AsyncIndexedRangeParty | null = null;
  private spent = 0;
  private closed = false;
  private tokenIssued = false;
  private resumePeerPending: Promise<VerifiedBridgePeer | null> | null = null;
  private queue: Promise<void> = Promise.resolve();

  constructor(private opts: ServerSessionOptions) {
    // Messages are handled strictly in arrival order: an async
    // handler (batch ingest verifies signatures) must not let a
    // later message overtake an earlier one. The returned promise
    // settles once this message is handled and its snapshot taken.
    this.opts.transport.onMessage((data) => {
      this.queue = this.queue.then(async () => {
        if (this.resumePeerPending) {
          const peer = await this.resumePeerPending;
          this.resumePeerPending = null;
          if (!peer) return this.fail("auth_resume_failed", "the stored WebSocket peer proof is invalid");
          this.verifiedPeer = peer;
          this.authed = true;
        }
        await this.onMessage(data);
        if (!this.opts.onSettled) return;
        try {
          this.opts.onSettled(this.snapshot());
        } catch (e) {
          // A session whose state cannot be kept cannot survive an
          // eviction either: end it now rather than lose it later.
          if (!this.closed) this.fail("session_error", e instanceof Error ? e.message : "session state not saved");
        }
      });
      return this.queue;
    });
    this.opts.transport.onClose(() => {
      this.closed = true;
    });
    const resume = this.opts.resume;
    if (resume) {
      if (resume.authed) {
        this.resumePeerPending = restoreVerifiedBridgePeer(
          this.opts.store,
          resume.peerReceiptId ?? "",
          this.opts.bindingId,
          this.opts.irohHex,
          "ws",
        );
      }
      this.learned = new Set(resume.learned);
      this.rangeFlight = resume.rangeFlight.map(hexToBytes);
      this.spent = resume.spent;
      this.closed = resume.closed;
      this.tokenIssued = resume.tokenIssued;
      return;
    }
    const { nonce } = issueNonce(this.opts.store, this.now());
    this.send(frame(TAG.challenge, TEXT_ENCODER.encode(nonce)));
  }

  /** The session's state between messages (#15484). */
  snapshot(): BridgeSessionSnapshot {
    return {
      v: 1,
      authed: this.authed,
      peerReceiptId: this.verifiedPeer?.receiptId ?? null,
      announced: [],
      learned: [...this.learned],
      rangeFlight: this.rangeFlight.map((f) => bytesToHex(f)),
      spent: this.spent,
      closed: this.closed,
      tokenIssued: this.tokenIssued,
    };
  }

  private get params(): RangeParams {
    return this.opts.params ?? DEFAULT_RANGE_PARAMS;
  }

  private get limits(): BridgeLimits {
    return this.opts.limits ?? DEFAULT_BRIDGE_LIMITS;
  }

  private now(): number {
    return this.opts.now ? this.opts.now() : Date.now();
  }

  private get events(): SyncEventStore {
    return this.opts.events ?? this.opts.store;
  }

  private send(data: Uint8Array): void {
    if (!this.closed) this.opts.transport.send(data);
  }

  private fail(code: string, message: string): void {
    this.send(jsonFrame(TAG.error, { code, message }));
    this.closed = true;
    this.opts.transport.close();
  }

  private async onMessage(data: Uint8Array): Promise<void> {
    if (this.closed || data.length === 0) return;
    const tag = data[0];
    const payload = data.subarray(1);
    try {
      if (!this.authed) {
        if (tag !== TAG.auth) return this.fail("auth_required", "the session is not authenticated");
        await this.onAuth(payload);
        return;
      }
      switch (tag) {
        case TAG.hello:
          // Checked, and not kept: nothing reads the peer's heads.
          parseHeads(parseJson(payload));
          this.send(jsonFrame(TAG.hello, await this.events.heads()));
          return;
        case TAG.resume:
          await this.onResume(payload);
          return;
        case TAG.helloPaged:
          // The client sends no heads: nothing here reads them.
          this.sendHeadsPages(await this.events.heads());
          return;
        case TAG.resumePaged:
          await this.onResumePaged(payload);
          return;
        case TAG.range:
          await this.onRangeFrame(payload);
          return;
        case TAG.want:
          await this.onWant(payload);
          return;
        case TAG.batch:
          await this.onBatch(payload);
          return;
        case TAG.wantEnd:
          this.onClientWantEnd();
          return;
        case TAG.done:
          this.onDone();
          return;
        default:
          return this.fail("unknown_tag", `unknown message tag ${tag}`);
      }
    } catch (e) {
      if (e instanceof FailClosed) return this.fail(e.code, e.message);
      return this.fail("session_error", e instanceof Error ? e.message : "session failed");
    }
  }

  private async onAuth(payload: Uint8Array): Promise<void> {
    const body = parseJson(payload) as { nonce: string; signature: string };
    const peer = await verifyProof(this.opts.store, {
      bindingId: this.opts.bindingId,
      irohHex: this.opts.irohHex,
      context: "ws",
      body: new Uint8Array(0),
      nonce: body.nonce,
      signatureHex: body.signature,
      nowMs: this.now(),
      persistPeer: true,
    });
    if (!peer) return this.fail("auth_failed", "the ID-key proof did not verify");
    if (this.opts.store.metaGet("bridge:b02:revocations:v1") !== null) {
      try {
        new BridgeRevocationRegistry(this.opts.store).check(this.opts.irohHex, [], this.now(), this.opts.bindingId);
      } catch {
        this.opts.store.metaDelete?.(`bridge:verified-peer:${peer.receiptId}`);
        return this.fail("bridge_peer_revoked", "peer is revoked under the installed B02 snapshot");
      }
    }
    this.verifiedPeer = peer;
    this.authed = true;
  }

  private async onResume(payload: Uint8Array): Promise<void> {
    const body = parseJson(payload) as { token?: unknown; positions?: unknown };
    if (typeof body?.token !== "string" || body.token.length === 0 || body.token.length > 128) {
      return this.fail("resume_rejected", "the resume token is unknown or expired");
    }
    const positions = parseHeads(body.positions);
    if (!checkResumeToken(this.opts.store, body.token, this.opts.bindingId, this.now())) {
      return this.fail("resume_rejected", "the resume token is unknown or expired");
    }
    this.send(
      jsonFrame(TAG.resumed, {
        positions: await this.events.heads(positions.map((p) => p.author)),
      }),
    );
  }

  /** RESUME by token alone (#30609): every head, in pages, so neither
   * side sends a frame that grows past the message limit. */
  private async onResumePaged(payload: Uint8Array): Promise<void> {
    const body = parseJson(payload) as { token?: unknown };
    if (
      typeof body?.token !== "string" ||
      body.token.length === 0 ||
      body.token.length > 128 ||
      !checkResumeToken(this.opts.store, body.token, this.opts.bindingId, this.now())
    ) {
      return this.fail("resume_rejected", "the resume token is unknown or expired");
    }
    this.sendHeadsPages(await this.events.heads());
  }

  private sendHeadsPages(heads: Head[]): void {
    for (let i = 0; i === 0 || i < heads.length; i += HEADS_PAGE) {
      const page = heads.slice(i, i + HEADS_PAGE);
      this.send(jsonFrame(TAG.heads, { heads: page, more: i + HEADS_PAGE < heads.length }));
    }
  }

  private async onRangeFrame(payload: Uint8Array): Promise<void> {
    this.spent += payload.length + frameEntryCount(payload) * ENTRY_CHARGE;
    if (this.spent > this.params.sessionBudget) {
      return this.fail("budget_exceeded", "the range session budget is spent");
    }
    this.rangeFlight.push(new Uint8Array(payload));
    const last = decodeFrame(payload);
    if (last.more) return;
    const flight = decodeFlight(this.rangeFlight);
    this.rangeFlight = [];
    if (allSkip(flight)) {
      // The peer is done; echo the all-skip flight so it can finish
      // too (the simulate loop's closing flight).
      this.send(frame(TAG.range, frameFlight([{ upper: null, mode: { t: "skip" } }], this.params.frameBudget)[0]));
      return;
    }
    // A store with a range index answers from it (#29782), so the
    // session never holds the whole sync set; one without it builds
    // the set in memory as before.
    if (this.rangeParty === null) {
      const index = this.events.rangeIndex ? await this.events.rangeIndex() : null;
      this.rangeParty =
        index === null
          ? new RangeParty(await this.events.syncEntries())
          : "async" in index
            ? new AsyncIndexedRangeParty(index)
            : new IndexedRangeParty(index);
    }
    const reply = await this.rangeParty.respond(flight, this.params, this.learned);
    for (const wire of frameFlight(reply, this.params.frameBudget)) {
      this.send(frame(TAG.range, wire));
    }
  }

  private async onWant(payload: Uint8Array): Promise<void> {
    const rawIds = parseJson(payload);
    if (!Array.isArray(rawIds) || rawIds.length > this.limits.maxWantIds) {
      return this.fail("want_too_large", `a want may name at most ${this.limits.maxWantIds} ids`);
    }
    if (!rawIds.every((id): id is string => typeof id === "string")) {
      return this.fail("want_invalid", "every want entry must be a string event id");
    }
    const uniqueIds = [...new Set(rawIds)];
    const lookedUp = await fetchHeldEventsInChunks(this.events, uniqueIds);
    const held: Uint8Array[] = [];
    for (const event of lookedUp) {
      if (event) held.push(event.bytes);
    }
    this.sendBatches(held);
    this.send(frame(TAG.wantEnd, new Uint8Array(0)));
    // Answering done: now the store asks for what it learned it is
    // missing (bounded like any want). The client answers with
    // batches and its own WANT_END, then closes with DONE.
    const learnedIds = [...this.learned];
    const missing: string[] = [];
    for (let i = 0; i < learnedIds.length && missing.length < this.limits.maxWantIds; i += HELD_EVENT_CONCURRENCY) {
      const chunk = learnedIds.slice(i, i + HELD_EVENT_CONCURRENCY);
      const held = this.events.heldIds ? await this.events.heldIds(chunk) : null;
      const results = held ? null : await Promise.all(chunk.map((id) => this.events.heldEvent(id)));
      for (let j = 0; j < chunk.length && missing.length < this.limits.maxWantIds; j++) {
        if (held ? !held.has(chunk[j]) : !results?.[j]) missing.push(chunk[j]);
      }
    }
    this.send(jsonFrame(TAG.want, missing));
  }

  private sendBatches(events: Uint8Array[]): void {
    let batches: Uint8Array[][];
    try {
      batches = splitBatches(events, this.limits);
    } catch (e) {
      // A held event that cannot fit any batch under these limits:
      // name it and close, rather than emit a batch the peer's
      // decoder is bound to reject (#14644).
      return this.fail("event_too_large", e instanceof Error ? e.message : "an event cannot fit the batch bound");
    }
    for (const batch of batches) {
      this.send(frame(TAG.batch, encodeBatch(batch)));
    }
  }

  private async onBatch(payload: Uint8Array): Promise<void> {
    if (!this.verifiedPeer) return this.fail("auth_required", "the session has no verified peer receipt");
    const rawEvents = decodeBatch(payload, this.limits);
    const receipt = mintVerifiedBridgeBatch(this.verifiedPeer, payload);
    // #30972: the ack names the conflicts of this batch's authors, not
    // every fork the store holds. A replayed batch skips preflight and
    // keeps the full list, as before.
    let batchAuthors: Set<string> | null = null;
    const admission = await admitHostedBridgeBatch({
      journal: this.opts.store,
      eventStore: this.events,
      receipt,
      bindingId: this.opts.bindingId,
      topic: "ws",
      wireBatch: payload,
      rawEvents,
      nowMs: this.now(),
      currentTimeMs: () => this.now(),
      revocations: new BridgeRevocationRegistry(this.opts.store),
      prepareHooks: this.opts.prepareHooks,
      outboxHooks: this.opts.outboxHooks,
      preflight: async (events) => {
        batchAuthors = new Set(events.map((event) => event.authorHex));
        if (!this.opts.guardBatch) return;
        const uniqueEvents: SignedEvent[] = [];
        const seenIds = new Set<string>();
        for (const event of events) {
          if (!seenIds.has(event.id)) {
            seenIds.add(event.id);
            uniqueEvents.push(event);
          }
        }
        const ids = uniqueEvents.map((event) => event.id);
        const heldIds = this.events.heldIds ? await this.events.heldIds(ids) : null;
        const existing = heldIds ? null : await fetchHeldEventsInChunks(this.events, ids);
        let newBytes = 0;
        for (let i = 0; i < uniqueEvents.length; i++) {
          if (heldIds ? !heldIds.has(ids[i]) : !existing?.[i]) newBytes += uniqueEvents[i].bytes.length;
        }
        const verdict = await this.opts.guardBatch(newBytes);
        if (verdict === false) {
          throw new FailClosed(413, "storage_ceiling", "the batch would exceed the storage ceiling");
        }
        if (verdict !== true) throw new FailClosed(409, verdict.code, verdict.message);
      },
      beforeCommit: this.opts.beforeBatchCommit,
      afterCommit: this.opts.afterBatchCommit,
    });
    const outcomes = admission.outcomes;
    this.rangeParty = null;
    this.send(
      jsonFrame(TAG.ack, {
        ...summarizeOutcomes(outcomes),
        conflicts: await this.events.conflictReports(batchAuthors === null ? undefined : [...batchAuthors]),
      }),
    );
  }

  private onClientWantEnd(): void {
    // The client's answer is complete; nothing remains but DONE.
  }

  private onDone(): void {
    if (!this.tokenIssued) {
      this.tokenIssued = true;
      const token = issueResumeToken(this.opts.store, this.opts.bindingId, this.now());
      this.send(jsonFrame(TAG.token, { token }));
    }
    this.send(frame(TAG.done, new Uint8Array(0)));
  }
}

// ----- the reference client (the native side, in TypeScript) ---------

export interface ClientSessionResult {
  token: string | null;
  withholding: Withholding[];
  acks: Record<string, number>[];
  serverHeads: Head[];
}

export interface ClientOptions {
  store: BridgeStore;
  key: IdKey;
  bindingId: string;
  params?: RangeParams;
  limits?: BridgeLimits;
  resumeToken?: string | null;
  now?: () => number;
  /** Ask for the server's heads in pages and send none of ours (#30609),
   * so the opening frames stay small however many authors either side
   * holds. Needs a server that knows the paged tags. */
  pagedHeads?: boolean;
}

/** Drives one full session over a transport. The transport is a
 * message channel; production native nodes speak the same frames
 * from Rust, and the acceptance tests drive this client against the
 * server session over an in-memory pair (and the DO over a fake
 * socket) — the protocol code is identical either way. */
export class BridgeClient {
  private inbox: (Uint8Array | null)[] = [];
  private waiters: ((data: Uint8Array | null) => void)[] = [];
  private closed = false;

  constructor(
    private transport: FrameTransport,
    private opts: ClientOptions,
  ) {
    transport.onMessage((data) => this.deliver(data));
    transport.onClose(() => {
      this.closed = true;
      this.deliver(null);
    });
  }

  private get params(): RangeParams {
    return this.opts.params ?? DEFAULT_RANGE_PARAMS;
  }

  private get limits(): BridgeLimits {
    return this.opts.limits ?? DEFAULT_BRIDGE_LIMITS;
  }

  private now(): number {
    return this.opts.now ? this.opts.now() : Date.now();
  }

  private deliver(data: Uint8Array | null): void {
    const waiter = this.waiters.shift();
    if (waiter) waiter(data);
    else this.inbox.push(data);
  }

  private async next(): Promise<Uint8Array> {
    const data =
      this.inbox.length > 0
        ? (this.inbox.shift() as Uint8Array | null)
        : await new Promise<Uint8Array | null>((resolve) => this.waiters.push(resolve));
    if (data === null) throw new Error("the transport closed mid-session");
    return data;
  }

  private async nextTag(tag: number): Promise<Uint8Array> {
    const data = await this.next();
    if (data[0] === TAG.error) {
      const body = parseJson(data.subarray(1)) as { code: string; message: string };
      throw new Error(`bridge session error ${body.code}: ${body.message}`);
    }
    if (data[0] !== tag) {
      throw new Error(`expected tag ${tag}, got ${data[0]}`);
    }
    return data.subarray(1);
  }

  async sync(): Promise<ClientSessionResult> {
    const store = this.opts.store;
    // AUTH: answer the server's challenge with the ID-key proof.
    const challenge = await this.nextTag(TAG.challenge);
    const nonce = TEXT_DECODER.decode(challenge);
    const transcriptBytes = authTranscript(this.opts.bindingId, nonce, "ws", bodyHashHex(new Uint8Array(0)));
    const signature = await this.opts.key.sign(transcriptBytes);
    this.transport.send(jsonFrame(TAG.auth, { nonce, signature: bytesToHex(signature) }));

    // HELLO or RESUME.
    let serverHeads: Head[];
    if (this.opts.pagedHeads) {
      this.transport.send(
        this.opts.resumeToken
          ? jsonFrame(TAG.resumePaged, { token: this.opts.resumeToken })
          : jsonFrame(TAG.helloPaged, {}),
      );
      serverHeads = [];
      for (;;) {
        const page = parseJson(await this.nextTag(TAG.heads)) as { heads: Head[]; more: boolean };
        serverHeads.push(...page.heads);
        if (!page.more) break;
      }
    } else if (this.opts.resumeToken) {
      const positions = store.heads();
      this.transport.send(jsonFrame(TAG.resume, { token: this.opts.resumeToken, positions }));
      const resumed = parseJson(await this.nextTag(TAG.resumed)) as { positions: Head[] };
      serverHeads = resumed.positions;
    } else {
      this.transport.send(jsonFrame(TAG.hello, store.heads()));
      serverHeads = parseJson(await this.nextTag(TAG.hello)) as Head[];
    }

    // RANGE: ping-pong flights until both sides have sent all-skip.
    const learned = new Set<string>();
    const authored: { author: string; id: string }[] = [];
    let spent = 0;
    const myParty = new RangeParty(store.syncEntries());
    let msg: RangeEntry[] = [myParty.fullRange()];
    let sentSkip = false;
    let receivedSkip = false;
    for (let round = 0; round < 64 && !(sentSkip && receivedSkip); round++) {
      for (const wire of frameFlight(msg, this.params.frameBudget)) {
        this.transport.send(frame(TAG.range, wire));
      }
      sentSkip = allSkip(msg);
      // Read one flight back.
      const flightFrames: Uint8Array[] = [];
      for (;;) {
        const payload = await this.nextTag(TAG.range);
        spent += payload.length + frameEntryCount(payload) * ENTRY_CHARGE;
        if (spent > this.params.sessionBudget) throw new Error("range session budget exceeded");
        flightFrames.push(payload);
        if (!decodeFrame(payload).more) break;
      }
      const flight = decodeFlight(flightFrames);
      receivedSkip = allSkip(flight);
      if (receivedSkip && sentSkip) break;
      if (receivedSkip) {
        msg = [{ upper: null, mode: { t: "skip" } }];
        continue;
      }
      msg = myParty.respond(flight, this.params, learned);
    }

    // WANT: ask for everything learned that the store does not hold.
    const missing = [...learned].filter((id) => !store.heldEvent(id));
    this.transport.send(jsonFrame(TAG.want, missing.slice(0, this.limits.maxWantIds)));
    const acks: Record<string, number>[] = [];
    const received = new Set<string>();
    for (;;) {
      const data = await this.next();
      if (data[0] === TAG.batch) {
        const rawEvents = decodeBatch(data.subarray(1), this.limits);
        const entries = await decodeEntries(rawEvents);
        for (const entry of entries) {
          if (!("malformed" in entry)) {
            received.add(entry.id);
            authored.push({ author: entry.authorHex, id: entry.id });
          }
        }
        const outcomes = store.ingestBatch(entries, this.now());
        acks.push(summarizeOutcomes(outcomes));
      } else if (data[0] === TAG.wantEnd) {
        break;
      } else if (data[0] === TAG.error) {
        const body = parseJson(data.subarray(1)) as { code: string; message: string };
        throw new Error(`bridge session error ${body.code}: ${body.message}`);
      } else {
        throw new Error(`unexpected tag ${data[0]} during transfer`);
      }
    }

    // The server's WANT: answer with batches, then WANT_END.
    const serverWant = parseJson(await this.nextTag(TAG.want)) as string[];
    const answer: Uint8Array[] = [];
    for (const id of serverWant) {
      const held = store.heldEvent(id);
      if (held) answer.push(held.bytes);
    }
    // Batches are cut on the encoded size (splitBatches throws
    // on an event that cannot fit any batch under these limits).
    for (const batch of splitBatches(answer, this.limits)) {
      this.transport.send(frame(TAG.batch, encodeBatch(batch)));
    }
    this.transport.send(frame(TAG.wantEnd, new Uint8Array(0)));
    // The server's ACK for our answer batches may arrive; drain one
    // ack per batch sent (acks are informational for the client).
    // (The server sends its DONE only after our DONE below, so any
    // pending ack is read opportunistically before DONE.)
    this.transport.send(frame(TAG.done, new Uint8Array(0)));
    let token: string | null = null;
    for (;;) {
      const data = await this.next();
      if (data[0] === TAG.token) {
        token = (parseJson(data.subarray(1)) as { token: string }).token;
      } else if (data[0] === TAG.done) {
        break;
      } else if (data[0] === TAG.ack) {
        continue;
      } else if (data[0] === TAG.error) {
        const body = parseJson(data.subarray(1)) as { code: string; message: string };
        throw new Error(`bridge session error ${body.code}: ${body.message}`);
      }
    }

    const stillMissing = new Set(missing.filter((id) => !received.has(id) && !store.heldEvent(id)));
    const withholding = detectWithholding(serverHeads, store, authored, stillMissing);
    return { token, withholding, acks, serverHeads };
  }
}

/** Retry with backoff around `sync`: a dropped session resumes with
 * the last token when one exists. Positions come from the store, so
 * a retry never re-sends what already landed — re-sent events are
 * duplicates by construction. */
export async function syncWithRetry(
  makeTransport: () => FrameTransport,
  opts: ClientOptions,
  retry: { attempts: number; baseDelayMs: number; sleep?: (ms: number) => Promise<void> },
): Promise<ClientSessionResult> {
  const sleep = retry.sleep ?? ((ms: number) => new Promise((r) => setTimeout(r, ms)));
  let token = opts.resumeToken ?? null;
  let lastError: unknown = null;
  for (let attempt = 0; attempt < retry.attempts; attempt++) {
    try {
      const client = new BridgeClient(makeTransport(), { ...opts, resumeToken: token });
      const result = await client.sync();
      return result;
    } catch (e) {
      lastError = e;
      // A rejected resume is not a failure of the sync itself: the
      // token is stale, so the next attempt opens with HELLO and
      // re-derives everything through the range exchange.
      if (e instanceof Error && e.message.includes("resume_rejected")) token = null;
      if (attempt + 1 < retry.attempts) {
        await sleep(retry.baseDelayMs * 2 ** attempt);
      }
    }
  }
  throw lastError;
}
