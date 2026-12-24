// #15538: rehome a Durable Object tenant's event log into its D1
// database by replay, with verification.
//
// The copy is a replay, never a table copy: every held event's
// exact signed bytes are decoded and signature-checked again, then
// ingested into the empty D1 store through the same decision
// procedure that built the source. Stored chain events go first in
// (author, seq) order, then fork proof headers, then waiting
// events, so the target rebuilds the same chains, the same fork
// proofs and the same waiting set. A delta pass then replays
// anything the source took while the snapshot ran. The rehome is
// verified, not assumed: the target's canonical shape and sync set
// must equal the source's, or it is refused and nothing flips.
//
// This module only moves and verifies the event log. The registry
// flip and draining the Durable Object's event tables after the
// retention interval are separate steps; neither happens here, and
// nothing here writes to the source (no dual-write).
//
// Oracle: the #15538 acceptance criterion — a DO-resident tenant is
// rehomed by export/replay with verification (snapshot + delta,
// signature check) and serves identically after the flip (heads,
// fork state).

import type { BridgeStore } from "./bridge-store.ts";
import type { D1BridgeStore } from "./d1-bridge-store.ts";
import { decodeEvent, Malformed, type SignedEvent } from "./event.ts";

export type RehomeRefusal = "rehome_target_not_empty" | "rehome_bad_signature" | "rehome_mismatch" | "rehome_aborted";

export class RehomeError extends Error {
  constructor(
    readonly code: RehomeRefusal,
    message: string,
  ) {
    super(message);
    this.name = "RehomeError";
  }
}

export interface RehomeProgress {
  phase: "snapshot_verify" | "snapshot_ingest" | "delta_verify" | "delta_ingest" | "verify_target";
  processed: number;
  total: number;
}

export interface RehomeReport {
  /** Events replayed from the snapshot. */
  snapshot: number;
  /** Events replayed by the delta pass. */
  delta: number;
  /** Authors whose chains, heads and fork state now match. */
  authors: number;
  /** Total target ingest batches executed across snapshot and delta passes. */
  batches?: number;
  /** Total elapsed wall time in milliseconds. */
  durationMs?: number;
  /** Wall time spent decoding and re-verifying signatures in milliseconds. */
  verifyDurationMs?: number;
  /** Wall time spent ingesting batches into the target D1 store in milliseconds. */
  ingestDurationMs?: number;
  /** Wall time spent verifying the target canonical state and adopting log offsets in milliseconds. */
  verifyTargetDurationMs?: number;
  /** Number of commit-order log offset rows adopted into the target D1 store. */
  adoptedOffsets?: number;
}

export interface RehomeOptions {
  /** Events per ingest batch on the target (positive safe integer, default 256). */
  batchSize?: number;
  /** Max concurrent signature verifications per chunk (positive safe integer, default 32). */
  verifyConcurrency?: number;
  /** Runs between the snapshot and the delta pass: the window in
   * which the source may still take writes until its fence lands. */
  beforeDelta?: () => Promise<void> | void;
  /** Optional abort signal checked between verification chunks and ingest batches. */
  signal?: AbortSignal;
  /** Optional progress telemetry callback emitted after each chunk or batch. */
  onProgress?: (progress: RehomeProgress) => void;
}

function throwIfAborted(signal: AbortSignal | undefined): void {
  if (signal?.aborted) {
    throw new RehomeError("rehome_aborted", "rehome aborted by caller signal");
  }
}

interface Held {
  author: string;
  seq: number;
  id: string;
  bytes: Uint8Array;
}

const byPosition = (a: Held, b: Held) =>
  a.author < b.author ? -1 : a.author > b.author ? 1 : a.seq - b.seq || (a.id < b.id ? -1 : a.id > b.id ? 1 : 0);

/** The source's held events not in `seen`, in replay order: stored
 * chain events by position, then waiting events in their original
 * arrival order (so a held rival is held before the event it forked
 * with arrives, as it was), then the remaining fork proof headers. */
function replayOrder(source: BridgeStore, seen: ReadonlySet<string>): Held[] {
  const applied = new Map(source.appliedEvents().map((e) => [e.id, e]));
  const waitingOrder = source.waitingByArrival();
  const waiting = new Set(waitingOrder);
  const stored: Held[] = [];
  const headers: Held[] = [];
  for (const entry of source.syncEntries()) {
    if (seen.has(entry.id) || waiting.has(entry.id)) continue;
    const appliedEvent = applied.get(entry.id);
    if (appliedEvent) {
      stored.push(appliedEvent);
      continue;
    }
    const headerEvent = source.heldEvent(entry.id);
    if (headerEvent) headers.push(headerEvent);
  }
  const held: Held[] = [];
  for (const id of waitingOrder) {
    if (seen.has(id)) continue;
    const event = source.heldEvent(id);
    if (event) held.push(event);
  }
  return [...stored.sort(byPosition), ...held, ...headers.sort(byPosition)];
}

async function verifyOne(held: Held): Promise<SignedEvent> {
  let event: SignedEvent;
  try {
    event = await decodeEvent(held.bytes);
  } catch (e) {
    const why = e instanceof Malformed ? e.message : "event failed to decode";
    throw new RehomeError("rehome_bad_signature", `held event ${held.id} does not verify: ${why}`);
  }
  if (event.id !== held.id) {
    throw new RehomeError("rehome_bad_signature", `held event ${held.id} decodes to ${event.id}`);
  }
  return event;
}

/** Decode and signature-check every event again in bounded concurrent
 * chunks; any failure refuses the whole rehome before the target is
 * touched for it, reporting the earliest failing event in replay order. */
async function verified(
  events: Held[],
  concurrency: number,
  phase: "snapshot_verify" | "delta_verify",
  signal: AbortSignal | undefined,
  onProgress: ((progress: RehomeProgress) => void) | undefined,
): Promise<SignedEvent[]> {
  const out: SignedEvent[] = new Array(events.length);
  for (let i = 0; i < events.length; i += concurrency) {
    throwIfAborted(signal);
    const end = Math.min(i + concurrency, events.length);
    const results = await Promise.allSettled(events.slice(i, end).map(verifyOne));
    for (let j = 0; j < results.length; j++) {
      const res = results[j]!;
      if (res.status === "rejected") throw res.reason;
      out[i + j] = res.value;
    }
    onProgress?.({ phase, processed: end, total: events.length });
  }
  return out;
}

function sameStringSet(a: readonly string[], b: readonly string[]): boolean {
  if (a.length !== b.length) return false;
  const setA = new Set(a);
  if (setA.size !== b.length) return false;
  for (const item of b) {
    if (!setA.has(item)) return false;
  }
  return true;
}

async function replay(
  target: D1BridgeStore,
  events: SignedEvent[],
  nowMs: number,
  batchSize: number,
  phase: "snapshot_ingest" | "delta_ingest",
  signal: AbortSignal | undefined,
  onProgress: ((progress: RehomeProgress) => void) | undefined,
): Promise<number> {
  let batches = 0;
  for (let i = 0; i < events.length; i += batchSize) {
    throwIfAborted(signal);
    const end = Math.min(i + batchSize, events.length);
    await target.ingestBatch(events.slice(i, end), nowMs);
    batches += 1;
    onProgress?.({ phase, processed: end, total: events.length });
  }
  return batches;
}

/** Replay a Durable Object tenant's event log into its empty D1
 * store and verify the result. Throws `RehomeError` on refusal. */
export async function rehomeEventLog(
  source: BridgeStore,
  target: D1BridgeStore,
  nowMs: number,
  options: RehomeOptions = {},
): Promise<RehomeReport> {
  const startedAt = Date.now();
  const batchSize = options.batchSize ?? 256;
  const verifyConcurrency = options.verifyConcurrency ?? 32;
  if (!Number.isSafeInteger(batchSize) || batchSize < 1) {
    throw new RangeError(`rehome batchSize must be a positive safe integer, got ${batchSize}`);
  }
  if (!Number.isSafeInteger(verifyConcurrency) || verifyConcurrency < 1) {
    throw new RangeError(`rehome verifyConcurrency must be a positive safe integer, got ${verifyConcurrency}`);
  }
  throwIfAborted(options.signal);
  if ((await target.syncEntries()).length > 0) {
    throw new RehomeError("rehome_target_not_empty", "the tenant D1 database already holds events");
  }
  let verifyDurationMs = 0;
  let ingestDurationMs = 0;
  let batches = 0;

  const snapVerifyStart = Date.now();
  const snapshot = await verified(
    replayOrder(source, new Set()),
    verifyConcurrency,
    "snapshot_verify",
    options.signal,
    options.onProgress,
  );
  verifyDurationMs += Math.max(0, Date.now() - snapVerifyStart);

  const snapIngestStart = Date.now();
  batches += await replay(target, snapshot, nowMs, batchSize, "snapshot_ingest", options.signal, options.onProgress);
  ingestDurationMs += Math.max(0, Date.now() - snapIngestStart);

  throwIfAborted(options.signal);
  await options.beforeDelta?.();
  throwIfAborted(options.signal);

  const seen = new Set(snapshot.map((e) => e.id));
  const deltaVerifyStart = Date.now();
  const delta = await verified(
    replayOrder(source, seen),
    verifyConcurrency,
    "delta_verify",
    options.signal,
    options.onProgress,
  );
  verifyDurationMs += Math.max(0, Date.now() - deltaVerifyStart);

  const deltaIngestStart = Date.now();
  batches += await replay(target, delta, nowMs, batchSize, "delta_ingest", options.signal, options.onProgress);
  ingestDurationMs += Math.max(0, Date.now() - deltaIngestStart);

  throwIfAborted(options.signal);
  const verifyTargetStart = Date.now();
  const authors = await verifyRehomed(source, target);
  const adoptedOffsets = await adoptLogOffsets(source, target, { signal: options.signal });
  const verifyTargetDurationMs = Math.max(0, Date.now() - verifyTargetStart);
  options.onProgress?.({ phase: "verify_target", processed: authors, total: authors });
  return {
    snapshot: snapshot.length,
    delta: delta.length,
    authors,
    batches,
    durationMs: Math.max(0, Date.now() - startedAt),
    verifyDurationMs,
    ingestDurationMs,
    verifyTargetDurationMs,
    adoptedOffsets,
  };
}

/** Check that the D1 store holds exactly the source's event log: the
 * same canonical shape (chains, applied ids, waiting set, fork
 * proofs) and the same sync set. Returns the number of authors;
 * throws `RehomeError("rehome_mismatch")` naming what differs. A
 * rehome run again after it succeeded uses this to confirm the
 * earlier copy instead of refusing the non-empty target. */
export async function verifyRehomed(source: BridgeStore, target: D1BridgeStore): Promise<number> {
  const expected = source.canonical();
  const actual = await target.canonical();
  const differing = (Object.keys(expected) as (keyof typeof expected)[]).filter(
    (part) => stableJson(actual[part]) !== stableJson(expected[part]),
  );
  if (differing.length > 0) {
    throw new RehomeError(
      "rehome_mismatch",
      `the D1 event log does not match the source after replay (${differing.join(", ")} differ)`,
    );
  }
  const sourceSync = source.syncEntries();
  const targetSync = await target.syncEntries();
  if (sourceSync.length !== targetSync.length) {
    throw new RehomeError("rehome_mismatch", "the D1 sync set does not match the source after replay");
  }
  const sourceIds = sourceSync.map((e) => e.id);
  const targetIds = targetSync.map((e) => e.id);
  if (!sameStringSet(sourceIds, targetIds)) {
    throw new RehomeError("rehome_mismatch", "the D1 sync set does not match the source after replay");
  }
  return Object.keys(expected.chains).length;
}

/** Give the D1 store the source's commit order (#22870), so a fan-out
 * reader's cursor means the same after the move. Replay numbered the
 * D1 log in replay order; this replaces that numbering with the
 * source's, after finishing the source's own backfill. Call it only
 * once the logs are verified equal; it is safe to call again. */
export interface AdoptLogOffsetsOptions {
  /** Rows per backfill/read page (positive safe integer, default 4096). */
  pageSize?: number;
  /** Optional abort signal checked between backfill and paging steps. */
  signal?: AbortSignal;
}

export async function adoptLogOffsets(
  source: BridgeStore,
  target: D1BridgeStore,
  options: AdoptLogOffsetsOptions = {},
): Promise<number> {
  const pageSize = options.pageSize ?? 4096;
  if (!Number.isSafeInteger(pageSize) || pageSize < 1) {
    throw new RangeError(`adoptLogOffsets pageSize must be a positive safe integer, got ${pageSize}`);
  }
  while (!source.logOffsetsReady()) {
    throwIfAborted(options.signal);
    source.backfillLogOffsets(pageSize);
  }
  const rows: { offset: number; author: string; seq: number; kind: "event" | "fork" }[] = [];
  for (let page = source.logOffsetsAfter(0, pageSize); page.length > 0; ) {
    throwIfAborted(options.signal);
    rows.push(...page);
    page = source.logOffsetsAfter(page[page.length - 1]!.offset, pageSize);
  }
  throwIfAborted(options.signal);
  await target.replaceLogOffsets(rows, source.logHead(), source.logReservedEnd());
  await target.importConsumerGroups(source.consumerGroupCursors(), Date.now());
  if (!(await target.logOffsetsReady()) || (await target.logHead()) !== source.logHead()) {
    throw new RehomeError("rehome_mismatch", "the D1 commit order does not match the source after adoption");
  }
  return rows.length;
}

/** JSON with object keys sorted at every level: the comparison is
 * about values, never about property order. */
function stableJson(value: unknown): string {
  if (Array.isArray(value)) return `[${value.map(stableJson).join(",")}]`;
  if (value !== null && typeof value === "object") {
    const entries = Object.entries(value as Record<string, unknown>).sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0));
    return `{${entries.map(([k, v]) => `${JSON.stringify(k)}:${stableJson(v)}`).join(",")}}`;
  }
  return JSON.stringify(value);
}
