// Hosted Bridge receipt lifecycle (#19800). This is the shared write
// boundary for HTTPS push and WebSocket BATCH: a sealed transport receipt
// and a fully decoded batch are required before replay, hooks, reauthorization
// and commit can run.

import { assertVerifiedBridgeBatch, bodyHashHex, type VerifiedBridgeBatch } from "./bridge-auth.ts";
import type { BridgeStore, IngestOutcome } from "./bridge-store.ts";
import { decodeEvent, type SignedEvent } from "./event.ts";
import { FailClosed } from "./routing.ts";

type Awaitable<T> = T | Promise<T>;

export interface BridgeEventSink {
  ingestVerifiedBatch(
    receipt: VerifiedBridgeBatch,
    bindingId: string,
    topic: "push" | "ws",
    wireBatch: Uint8Array,
    rawEvents: Uint8Array[],
    nowMs: number,
  ): Awaitable<IngestOutcome[]>;
}

export interface B02BridgeRevocation {
  readonly recordId: string;
  readonly subject: { readonly kind: "peer" | "key"; readonly value: string };
  readonly effectiveFromMs: number;
  readonly effectiveUntilMs: number | null;
  readonly reason: "key_compromise" | "peer_compromise" | "administrative_disable";
  readonly recordedAtMs: number;
}

const B02_REVOCATIONS_KEY = "bridge:b02:revocations:v1";
const OPERATION_PREFIX = "bridge:admission:operation:v1:";
const OUTBOX_PREFIX = "bridge:admission:outbox:v1:";

function validVisibleId(value: string): boolean {
  return value.length > 0 && value.length <= 255 && /^[\x21-\x7e]+$/.test(value);
}

function validateRevocation(record: B02BridgeRevocation): void {
  if (!validVisibleId(record.recordId) || !validVisibleId(record.subject.value)) {
    throw new FailClosed(400, "invalid_bridge_revocation", "revocation identity is malformed");
  }
  if (
    !Number.isSafeInteger(record.effectiveFromMs) ||
    record.effectiveFromMs < 0 ||
    !Number.isSafeInteger(record.recordedAtMs) ||
    record.recordedAtMs < 0 ||
    (record.effectiveUntilMs !== null &&
      (!Number.isSafeInteger(record.effectiveUntilMs) || record.effectiveUntilMs <= record.effectiveFromMs))
  ) {
    throw new FailClosed(400, "invalid_bridge_revocation", "revocation interval is malformed");
  }
}

/** Per-tenant durable projection of B02 key/peer revocations. The
 * revocation synchronizer writes full records; admission rereads the
 * projection before hooks and immediately before commit. */
export class BridgeRevocationRegistry {
  constructor(private readonly journal: Pick<BridgeStore, "metaGet" | "metaSet">) {}

  records(): B02BridgeRevocation[] {
    const raw = this.journal.metaGet(B02_REVOCATIONS_KEY);
    try {
      if (raw === null) throw new Error("no synchronized snapshot has been installed");
      const value = JSON.parse(raw) as { version?: unknown; synchronized?: unknown; records?: unknown };
      if (value.version !== 1 || value.synchronized !== true || !Array.isArray(value.records)) {
        throw new Error("snapshot envelope is invalid or not synchronized");
      }
      const records = value.records as B02BridgeRevocation[];
      for (const record of records) validateRevocation(record);
      return records;
    } catch (error) {
      throw new FailClosed(
        503,
        "bridge_revocation_state_unavailable",
        `stored B02 revocation state is unreadable: ${error instanceof Error ? error.message : String(error)}`,
      );
    }
  }

  /** Atomically installs a complete authoritative B02 snapshot. An
   * empty list is valid only when the synchronizer explicitly supplies it. */
  synchronize(records: readonly B02BridgeRevocation[]): void {
    const snapshot = [...records];
    const ids = new Set<string>();
    for (const record of snapshot) {
      validateRevocation(record);
      if (ids.has(record.recordId)) {
        throw new FailClosed(409, "bridge_revocation_conflict", "B02 snapshot contains duplicate record IDs");
      }
      ids.add(record.recordId);
    }
    snapshot.sort((left, right) => left.recordId.localeCompare(right.recordId));
    this.journal.metaSet(B02_REVOCATIONS_KEY, JSON.stringify({ version: 1, synchronized: true, records: snapshot }));
  }

  /** Idempotent write seam for incremental updates from the trusted B02 synchronizer. */
  record(record: B02BridgeRevocation): void {
    validateRevocation(record);
    const records = this.records();
    const prior = records.find((item) => item.recordId === record.recordId);
    if (prior) {
      if (JSON.stringify(prior) !== JSON.stringify(record)) {
        throw new FailClosed(409, "bridge_revocation_conflict", "revocation record ID is already bound");
      }
      return;
    }
    records.push(record);
    records.sort((left, right) => left.recordId.localeCompare(right.recordId));
    this.journal.metaSet(B02_REVOCATIONS_KEY, JSON.stringify({ version: 1, synchronized: true, records }));
  }

  check(peerId: string, authorKeys: readonly string[], atMs: number): void {
    const records = this.records();
    const active = (record: B02BridgeRevocation): boolean =>
      atMs >= record.effectiveFromMs &&
      (record.effectiveUntilMs === null || atMs < record.effectiveUntilMs);
    if (
      records.some(
        (record) =>
          (record.subject.kind === "peer" || record.subject.kind === "key") &&
          record.subject.value === peerId &&
          active(record),
      )
    ) {
      throw new FailClosed(403, "bridge_peer_revoked", "the Bridge peer is disabled or its key is revoked at admission time");
    }
    if (
      records.some(
        (record) =>
          record.subject.kind === "key" && authorKeys.includes(record.subject.value) && active(record),
      )
    ) {
      throw new FailClosed(403, "bridge_author_revoked", "an event-author key is revoked at admission time");
    }
  }
}

export interface BridgePrepareInput {
  readonly operationId: string;
  readonly receipt: VerifiedBridgeBatch;
  readonly bindingId: string;
  readonly topic: "push" | "ws";
  readonly eventIds: readonly string[];
  readonly authorKeys: readonly string[];
  readonly nowMs: number;
}

export interface BridgePrepareHook {
  readonly id: string;
  readonly priority: number;
  prepare(input: BridgePrepareInput): Awaitable<void>;
}

export interface BridgeOutboxHook {
  readonly id: string;
  readonly priority: number;
  deliver(eventId: string, input: BridgePrepareInput, outcomes: readonly IngestOutcome[]): Awaitable<void>;
}

export interface AdmitHostedBridgeBatchArgs {
  /** Local Durable Object store holding replay and outbox journals. */
  readonly journal: BridgeStore;
  /** Authoritative event log; may be the Durable Object or tenant D1 store. */
  readonly eventStore: BridgeEventSink;
  readonly receipt: VerifiedBridgeBatch;
  readonly bindingId: string;
  readonly topic: "push" | "ws";
  readonly wireBatch: Uint8Array;
  readonly rawEvents: Uint8Array[];
  readonly nowMs: number;
  readonly currentTimeMs?: () => number;
  readonly revocations?: BridgeRevocationRegistry;
  readonly prepareHooks?: readonly BridgePrepareHook[];
  readonly outboxHooks?: readonly BridgeOutboxHook[];
  /** Storage ceilings and other pre-commit checks run before prepare hooks. */
  readonly preflight?: (events: readonly SignedEvent[]) => Awaitable<void>;
  /** Called only after current-policy reauthorization and immediately before commit. */
  readonly beforeCommit?: (input: BridgePrepareInput) => Awaitable<void>;
  /** Commit the host watermark only after the event-store append succeeds. */
  readonly afterCommit?: (outcomes: readonly IngestOutcome[]) => Awaitable<void>;
}

export interface BridgeAdmissionOutcome {
  readonly operationId: string;
  readonly outcomes: readonly IngestOutcome[];
  readonly replayed: boolean;
  readonly pendingOutbox: readonly string[];
}

interface OperationRecord {
  version: 1;
  operationId: string;
  peerId: string;
  bindingId: string;
  topic: "push" | "ws";
  digest: string;
  eventIds: string[];
  state: "admitted" | "committed";
  outcomes?: IngestOutcome[];
}

function encodeBatch(events: readonly Uint8Array[]): Uint8Array {
  const length = 4 + events.reduce((total, event) => total + 4 + event.byteLength, 0);
  const out = new Uint8Array(length);
  const view = new DataView(out.buffer);
  view.setUint32(0, events.length);
  let offset = 4;
  for (const event of events) {
    view.setUint32(offset, event.byteLength);
    offset += 4;
    out.set(event, offset);
    offset += event.byteLength;
  }
  return out;
}

function sameBytes(left: Uint8Array, right: Uint8Array): boolean {
  return left.byteLength === right.byteLength && left.every((byte, index) => byte === right[index]);
}

function stableOperationId(receipt: VerifiedBridgeBatch, bindingId: string, topic: string): string {
  return bodyHashHex(
    new TextEncoder().encode(
      `id.bridge-operation.v1\n${receipt.peerId}\n${bindingId}\n${topic}\n${receipt.batchDigest}`,
    ),
  );
}

function parseOperation(raw: string, operationId: string): OperationRecord {
  try {
    const value = JSON.parse(raw) as OperationRecord;
    if (
      value.version !== 1 ||
      value.operationId !== operationId ||
      !Array.isArray(value.eventIds) ||
      (value.state !== "admitted" && value.state !== "committed")
    ) {
      throw new Error("operation record shape mismatch");
    }
    return value;
  } catch (error) {
    throw new FailClosed(
      503,
      "bridge_admission_ledger_unavailable",
      `stored Bridge operation is unreadable: ${error instanceof Error ? error.message : String(error)}`,
    );
  }
}

function orderedHooks<T extends { id: string; priority: number }>(hooks: readonly T[]): T[] {
  const ids = new Set<string>();
  for (const hook of hooks) {
    if (!validVisibleId(hook.id) || !Number.isFinite(hook.priority)) {
      throw new FailClosed(500, "bridge_hook_invalid", "Bridge lifecycle hook registration is malformed");
    }
    if (ids.has(hook.id)) throw new FailClosed(500, "bridge_hook_duplicate", "Bridge hook IDs must be unique");
    ids.add(hook.id);
  }
  return [...hooks].sort((left, right) => left.priority - right.priority || left.id.localeCompare(right.id));
}

function duplicateOutcomes(eventIds: readonly string[]): IngestOutcome[] {
  return eventIds.map((id) => ({ kind: "duplicate", id }));
}

function commitHasMutation(outcomes: readonly IngestOutcome[]): boolean {
  return outcomes.some((outcome) => outcome.kind === "accepted" || outcome.kind === "waiting" || outcome.kind === "fork");
}

async function deliverOutbox(
  journal: BridgeStore,
  hooks: readonly BridgeOutboxHook[],
  input: BridgePrepareInput,
  outcomes: readonly IngestOutcome[],
): Promise<string[]> {
  const pending: string[] = [];
  for (const hook of hooks) {
    const eventId = bodyHashHex(new TextEncoder().encode(`${input.operationId}\n${hook.id}`));
    const key = `${OUTBOX_PREFIX}${eventId}`;
    if (journal.metaGet(key) === "delivered") continue;
    // Persist before delivery. A crash after the callback runs is
    // retried by stable ID and therefore remains at-least-once.
    journal.metaSet(key, JSON.stringify({ status: "pending", hookId: hook.id, eventId, operationId: input.operationId }));
    try {
      await hook.deliver(eventId, input, outcomes);
      journal.metaSet(key, "delivered");
    } catch {
      pending.push(eventId);
    }
  }
  return pending;
}

/** Shared hosted admission boundary for HTTPS push and WebSocket BATCH. */
export async function admitHostedBridgeBatch(args: AdmitHostedBridgeBatchArgs): Promise<BridgeAdmissionOutcome> {
  const { receipt, bindingId, topic, wireBatch, rawEvents, nowMs, journal, eventStore } = args;
  try {
    assertVerifiedBridgeBatch(receipt, bindingId, topic, wireBatch);
  } catch (error) {
    throw new FailClosed(403, "bridge_receipt_invalid", error instanceof Error ? error.message : "invalid Bridge receipt");
  }
  if (!sameBytes(encodeBatch(rawEvents), wireBatch)) {
    throw new FailClosed(400, "bridge_batch_mismatch", "Bridge events do not match the receipted batch");
  }

  // The carrier is admitted as a whole. A bad member after a valid
  // prefix must never cause the prefix to be retained by a legacy batch
  // ingester.
  const events: SignedEvent[] = [];
  for (const bytes of rawEvents) {
    try {
      events.push(await decodeEvent(bytes));
    } catch (error) {
      throw new FailClosed(
        400,
        "bridge_batch_invalid",
        `the entire Bridge batch is refused before mutation: ${error instanceof Error ? error.message : String(error)}`,
      );
    }
  }
  const eventIds = events.map((event) => event.id);
  const authorKeys = events.map((event) => event.authorHex);
  const operationId = stableOperationId(receipt, bindingId, topic);
  const ledgerKey = `${OPERATION_PREFIX}${operationId}`;
  const priorRaw = journal.metaGet(ledgerKey);
  if (priorRaw !== null) {
    const prior = parseOperation(priorRaw, operationId);
    if (
      prior.peerId !== receipt.peerId ||
      prior.bindingId !== bindingId ||
      prior.topic !== topic ||
      prior.digest !== receipt.batchDigest ||
      JSON.stringify(prior.eventIds) !== JSON.stringify(eventIds)
    ) {
      throw new FailClosed(409, "bridge_operation_conflict", "operation identity is already bound to another batch");
    }
    if (prior.state === "committed") {
      const input: BridgePrepareInput = Object.freeze({
        operationId,
        receipt,
        bindingId,
        topic,
        eventIds: Object.freeze([...eventIds]),
        authorKeys: Object.freeze([...authorKeys]),
        nowMs,
      });
      const pendingOutbox = await deliverOutbox(
        journal,
        orderedHooks(args.outboxHooks ?? []),
        input,
        prior.outcomes ?? duplicateOutcomes(eventIds),
      );
      return { operationId, outcomes: duplicateOutcomes(eventIds), replayed: true, pendingOutbox };
    }
  }

  const input: BridgePrepareInput = Object.freeze({
    operationId,
    receipt,
    bindingId,
    topic,
    eventIds: Object.freeze([...eventIds]),
    authorKeys: Object.freeze([...authorKeys]),
    nowMs,
  });
  const revocations = args.revocations ?? new BridgeRevocationRegistry(journal);
  revocations.check(receipt.peerId, authorKeys, nowMs);
  await args.preflight?.(events);

  const admitted: OperationRecord = {
    version: 1,
    operationId,
    peerId: receipt.peerId,
    bindingId,
    topic,
    digest: receipt.batchDigest,
    eventIds,
    state: "admitted",
  };
  journal.metaSet(ledgerKey, JSON.stringify(admitted));

  for (const hook of orderedHooks(args.prepareHooks ?? [])) await hook.prepare(input);

  // Hooks may yield. Re-read current policy and re-verify the exact
  // transport evidence immediately before the store commit.
  try {
    assertVerifiedBridgeBatch(receipt, bindingId, topic, wireBatch);
  } catch (error) {
    throw new FailClosed(403, "bridge_receipt_changed", error instanceof Error ? error.message : "Bridge receipt changed");
  }
  revocations.check(receipt.peerId, authorKeys, args.currentTimeMs?.() ?? Date.now());
  await args.beforeCommit?.(input);
  const outcomes = await eventStore.ingestVerifiedBatch(receipt, bindingId, topic, wireBatch, rawEvents, nowMs);

  const committed: OperationRecord = { ...admitted, state: "committed", outcomes: [...outcomes] };
  journal.metaSet(ledgerKey, JSON.stringify(committed));
  if (commitHasMutation(outcomes)) await args.afterCommit?.(outcomes);
  const pendingOutbox = await deliverOutbox(journal, orderedHooks(args.outboxHooks ?? []), input, outcomes);
  return { operationId, outcomes, replayed: false, pendingOutbox };
}
