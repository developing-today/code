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

/** The longest validity a B02 snapshot may claim: the publisher
 * re-issues at least daily, so a lost publisher fails closed within a day. */
export const B02_SNAPSHOT_MAX_TTL_MS = 24 * 3600 * 1000;
/** How far ahead of this host's clock a snapshot's issue time may be. */
export const B02_SNAPSHOT_MAX_SKEW_MS = 5 * 60 * 1000;
/** Upper bound on a snapshot request body. */
export const B02_SNAPSHOT_MAX_BYTES = 256 * 1024;

/** The tenant binding and freshness window of one authoritative
 * B02 snapshot. The sequence is monotonic per tenant. */
export interface B02SnapshotHeader {
  readonly bindingId: string;
  readonly sequence: number;
  readonly issuedAtMs: number;
  readonly expiresAtMs: number;
}

/** A complete B02 revocation snapshot for one tenant. */
export interface B02Snapshot extends B02SnapshotHeader {
  readonly records: readonly B02BridgeRevocation[];
}

interface StoredSnapshot extends B02SnapshotHeader {
  readonly records: B02BridgeRevocation[];
}

const REVOCATION_REASONS: ReadonlySet<string> = new Set([
  "key_compromise",
  "peer_compromise",
  "administrative_disable",
]);

function validVisibleId(value: string): boolean {
  return value.length > 0 && value.length <= 255 && /^[\x21-\x7e]+$/.test(value);
}

function validateRevocation(record: B02BridgeRevocation): void {
  if (
    typeof record !== "object" ||
    record === null ||
    typeof record.recordId !== "string" ||
    typeof record.subject !== "object" ||
    record.subject === null ||
    typeof record.subject.value !== "string" ||
    !validVisibleId(record.recordId) ||
    !validVisibleId(record.subject.value)
  ) {
    throw new FailClosed(400, "invalid_bridge_revocation", "revocation identity is malformed");
  }
  if (
    (record.subject.kind !== "peer" && record.subject.kind !== "key") ||
    typeof record.reason !== "string" ||
    !REVOCATION_REASONS.has(record.reason)
  ) {
    throw new FailClosed(400, "invalid_bridge_revocation", "revocation subject kind or reason is not a B02 value");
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

/** The record with its fields in one fixed order, so two records
 * compare by their canonical JSON. */
function canonicalRevocation(record: B02BridgeRevocation): B02BridgeRevocation {
  return {
    recordId: record.recordId,
    subject: { kind: record.subject.kind, value: record.subject.value },
    effectiveFromMs: record.effectiveFromMs,
    effectiveUntilMs: record.effectiveUntilMs,
    reason: record.reason,
    recordedAtMs: record.recordedAtMs,
  };
}

function validateHeader(header: B02SnapshotHeader): void {
  if (
    typeof header.bindingId !== "string" ||
    !validVisibleId(header.bindingId) ||
    !Number.isSafeInteger(header.sequence) ||
    header.sequence < 1 ||
    !Number.isSafeInteger(header.issuedAtMs) ||
    header.issuedAtMs < 0 ||
    !Number.isSafeInteger(header.expiresAtMs) ||
    header.expiresAtMs <= header.issuedAtMs ||
    header.expiresAtMs - header.issuedAtMs > B02_SNAPSHOT_MAX_TTL_MS
  ) {
    throw new FailClosed(
      400,
      "invalid_bridge_revocation_snapshot",
      `B02 snapshot header is malformed (sequence >= 1, issued < expires, validity at most ${B02_SNAPSHOT_MAX_TTL_MS} ms)`,
    );
  }
}

/** Validates and canonicalizes a snapshot's records: unique IDs,
 * sorted by record ID. */
function canonicalRecords(records: readonly B02BridgeRevocation[]): B02BridgeRevocation[] {
  if (!Array.isArray(records)) {
    throw new FailClosed(400, "invalid_bridge_revocation_snapshot", "B02 snapshot records must be a list");
  }
  const ids = new Set<string>();
  const out: B02BridgeRevocation[] = [];
  for (const record of records) {
    validateRevocation(record);
    if (ids.has(record.recordId)) {
      throw new FailClosed(409, "bridge_revocation_conflict", "B02 snapshot contains duplicate record IDs");
    }
    ids.add(record.recordId);
    out.push(canonicalRevocation(record));
  }
  out.sort((left, right) => (left.recordId < right.recordId ? -1 : left.recordId > right.recordId ? 1 : 0));
  return out;
}

function encodeStored(snapshot: StoredSnapshot): string {
  return JSON.stringify({
    version: 2,
    synchronized: true,
    bindingId: snapshot.bindingId,
    sequence: snapshot.sequence,
    issuedAtMs: snapshot.issuedAtMs,
    expiresAtMs: snapshot.expiresAtMs,
    records: snapshot.records,
  });
}

function decodeStored(raw: string): StoredSnapshot {
  const value = JSON.parse(raw) as Partial<StoredSnapshot> & { version?: unknown; synchronized?: unknown };
  if (value.version !== 2 || value.synchronized !== true || !Array.isArray(value.records)) {
    throw new Error("snapshot envelope is invalid or not synchronized");
  }
  const header: B02SnapshotHeader = {
    bindingId: value.bindingId as string,
    sequence: value.sequence as number,
    issuedAtMs: value.issuedAtMs as number,
    expiresAtMs: value.expiresAtMs as number,
  };
  validateHeader(header);
  return { ...header, records: canonicalRecords(value.records) };
}

/** Parses the wire form of a B02 snapshot (`POST /v1/bridge/b02-snapshot`):
 * snake_case JSON mirroring the native `RevocationRecord` fields
 * (`record_id`, `subject`, `effective_from`, `effective_until`,
 * `reason`, `recorded_at`, in milliseconds) inside a tenant-bound,
 * sequenced, time-boxed envelope. */
export function parseB02SnapshotWire(body: Uint8Array): B02Snapshot {
  if (body.byteLength > B02_SNAPSHOT_MAX_BYTES) {
    throw new FailClosed(
      413,
      "bridge_revocation_snapshot_too_large",
      `B02 snapshot exceeds the ${B02_SNAPSHOT_MAX_BYTES}-byte limit`,
    );
  }
  let value: Record<string, unknown>;
  try {
    value = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(body)) as Record<string, unknown>;
  } catch {
    throw new FailClosed(400, "invalid_bridge_revocation_snapshot", "B02 snapshot body is not UTF-8 JSON");
  }
  if (typeof value !== "object" || value === null || value.version !== 1 || !Array.isArray(value.records)) {
    throw new FailClosed(
      400,
      "invalid_bridge_revocation_snapshot",
      "B02 snapshot must be a version 1 object with records",
    );
  }
  const records = (value.records as Record<string, unknown>[]).map((item): B02BridgeRevocation => {
    if (typeof item !== "object" || item === null) {
      throw new FailClosed(400, "invalid_bridge_revocation", "revocation record must be an object");
    }
    const subject = item.subject as Record<string, unknown> | null | undefined;
    return {
      recordId: item.record_id as string,
      subject: {
        kind: (subject?.kind ?? null) as "peer" | "key",
        value: (subject?.value ?? null) as string,
      },
      effectiveFromMs: item.effective_from_ms as number,
      effectiveUntilMs: (item.effective_until_ms ?? null) as number | null,
      reason: item.reason as B02BridgeRevocation["reason"],
      recordedAtMs: item.recorded_at_ms as number,
    };
  });
  const header: B02SnapshotHeader = {
    bindingId: value.binding_id as string,
    sequence: value.sequence as number,
    issuedAtMs: value.issued_at_ms as number,
    expiresAtMs: value.expires_at_ms as number,
  };
  validateHeader(header);
  return { ...header, records: canonicalRecords(records) };
}

/** Per-tenant durable projection of B02 key/peer revocations.
 *
 * The only production writer is the tenant-root-signed snapshot route
 * (`POST /v1/bridge/b02-snapshot`, #19800): each snapshot is bound to
 * the tenant's binding, carries a monotonic sequence and a validity
 * window, and replaces the whole projection in one write. Admission
 * rereads the projection before hooks and immediately before commit,
 * and refuses when it is missing, malformed, bound to another tenant
 * or past its validity. */
interface IndexedSnapshot {
  readonly raw: string;
  readonly snapshot: StoredSnapshot;
  readonly bySubject: ReadonlyMap<string, readonly B02BridgeRevocation[]>;
  readonly byKey: ReadonlyMap<string, readonly B02BridgeRevocation[]>;
}

function indexSnapshot(raw: string, snapshot: StoredSnapshot): IndexedSnapshot {
  const bySubject = new Map<string, B02BridgeRevocation[]>();
  const byKey = new Map<string, B02BridgeRevocation[]>();
  for (const record of snapshot.records) {
    const value = record.subject.value;
    let subjectList = bySubject.get(value);
    if (subjectList === undefined) {
      subjectList = [];
      bySubject.set(value, subjectList);
    }
    subjectList.push(record);
    if (record.subject.kind === "key") {
      let keyList = byKey.get(value);
      if (keyList === undefined) {
        keyList = [];
        byKey.set(value, keyList);
      }
      keyList.push(record);
    }
  }
  return { raw, snapshot, bySubject, byKey };
}

/** Non-throwing health and freshness snapshot for operator readiness probes. */
export interface BridgeRevocationStatus {
  readonly available: boolean;
  readonly bindingMatches: boolean;
  readonly sequence: number | null;
  readonly recordCount: number;
  readonly activeRecordCount: number;
  readonly remainingTtlMs: number;
  readonly expired: boolean;
}

export class BridgeRevocationRegistry {
  private cached: IndexedSnapshot | null = null;

  constructor(private readonly journal: Pick<BridgeStore, "metaGet" | "metaSet">) {}

  private loadIndexed(): IndexedSnapshot {
    const raw = this.journal.metaGet(B02_REVOCATIONS_KEY);
    if (raw === null) {
      this.cached = null;
      throw new FailClosed(
        503,
        "bridge_revocation_state_unavailable",
        "stored B02 revocation state is unreadable: no synchronized snapshot has been installed",
      );
    }
    if (this.cached !== null && this.cached.raw === raw) {
      return this.cached;
    }
    try {
      const snapshot = decodeStored(raw);
      const indexed = indexSnapshot(raw, snapshot);
      this.cached = indexed;
      return indexed;
    } catch (error) {
      this.cached = null;
      throw new FailClosed(
        503,
        "bridge_revocation_state_unavailable",
        `stored B02 revocation state is unreadable: ${error instanceof Error ? error.message : String(error)}`,
      );
    }
  }

  /** The installed snapshot, or a 503 refusal when none is readable. */
  snapshot(): StoredSnapshot {
    const loaded = this.loadIndexed().snapshot;
    return { ...loaded, records: loaded.records.slice() };
  }

  records(): B02BridgeRevocation[] {
    return this.loadIndexed().snapshot.records.slice();
  }

  /** Atomically installs a complete authoritative B02 snapshot for
   * `bindingId`. Refuses a snapshot for another tenant, one that is
   * already expired or issued in the future, a sequence at or below
   * the installed one (an exact resend is an idempotent no-op), and a
   * snapshot that drops or alters an installed revocation. An empty
   * list is valid only when the publisher explicitly sends it. */
  install(snapshot: B02Snapshot, bindingId: string, nowMs: number): { installed: boolean; sequence: number } {
    const header: B02SnapshotHeader = {
      bindingId: snapshot.bindingId,
      sequence: snapshot.sequence,
      issuedAtMs: snapshot.issuedAtMs,
      expiresAtMs: snapshot.expiresAtMs,
    };
    validateHeader(header);
    if (!Number.isSafeInteger(nowMs) || nowMs < 0) {
      throw new FailClosed(500, "invalid_bridge_clock", "current clock must be a non-negative safe integer");
    }
    if (header.bindingId !== bindingId) {
      throw new FailClosed(403, "bridge_revocation_snapshot_foreign", "B02 snapshot is bound to another tenant");
    }
    if (header.issuedAtMs > nowMs + B02_SNAPSHOT_MAX_SKEW_MS) {
      throw new FailClosed(400, "invalid_bridge_revocation_snapshot", "B02 snapshot is issued in the future");
    }
    if (header.expiresAtMs <= nowMs) {
      throw new FailClosed(409, "bridge_revocation_snapshot_stale", "B02 snapshot has already expired");
    }
    const next: StoredSnapshot = { ...header, records: canonicalRecords(snapshot.records) };
    const raw = this.journal.metaGet(B02_REVOCATIONS_KEY);
    let prior: StoredSnapshot | null = null;
    if (raw !== null) {
      try {
        prior = decodeStored(raw);
      } catch {
        // Unreadable prior state is replaced by the authoritative
        // snapshot; admission was refusing while it was unreadable.
        prior = null;
      }
    }
    if (prior !== null && prior.bindingId === bindingId) {
      if (next.sequence < prior.sequence) {
        throw new FailClosed(409, "bridge_revocation_snapshot_superseded", "a newer B02 snapshot is installed");
      }
      if (next.sequence === prior.sequence) {
        if (encodeStored(next) === encodeStored(prior)) return { installed: false, sequence: prior.sequence };
        throw new FailClosed(
          409,
          "bridge_revocation_conflict",
          "B02 snapshot sequence is already bound to other content",
        );
      }
      const byId = new Map(next.records.map((record) => [record.recordId, JSON.stringify(record)]));
      for (const record of prior.records) {
        if (byId.get(record.recordId) !== JSON.stringify(record)) {
          throw new FailClosed(
            409,
            "bridge_revocation_dropped",
            "a B02 snapshot must keep every installed revocation unchanged",
          );
        }
      }
    }
    const encoded = encodeStored(next);
    this.journal.metaSet(B02_REVOCATIONS_KEY, encoded);
    this.cached = indexSnapshot(encoded, next);
    return { installed: true, sequence: next.sequence };
  }

  /** In-process composition seam: installs `records` as a snapshot
   * with the given header, checked as of its issue time. */
  synchronize(records: readonly B02BridgeRevocation[], header: B02SnapshotHeader): void {
    this.install({ ...header, records }, header.bindingId, header.issuedAtMs);
  }

  /** Idempotent incremental update from the trusted synchronizer:
   * adds one record to the installed snapshot under the next sequence,
   * keeping its tenant binding and validity window. */
  record(record: B02BridgeRevocation): void {
    validateRevocation(record);
    const current = this.snapshot();
    const canonical = canonicalRevocation(record);
    const prior = current.records.find((item) => item.recordId === record.recordId);
    if (prior) {
      if (JSON.stringify(prior) !== JSON.stringify(canonical)) {
        throw new FailClosed(409, "bridge_revocation_conflict", "revocation record ID is already bound");
      }
      return;
    }
    const records = canonicalRecords([...current.records, canonical]);
    const next: StoredSnapshot = { ...current, sequence: current.sequence + 1, records };
    const encoded = encodeStored(next);
    this.journal.metaSet(B02_REVOCATIONS_KEY, encoded);
    this.cached = indexSnapshot(encoded, next);
  }

  /** Refuses a revoked peer or event author at `atMs`, and refuses
   * outright when the installed snapshot is for another tenant or
   * past its validity window. */
  check(peerId: string, authorKeys: readonly string[], atMs: number, bindingId: string): void {
    if (!Number.isSafeInteger(atMs) || atMs < 0) {
      throw new FailClosed(
        503,
        "bridge_revocation_clock_invalid",
        "admission clock must be a non-negative safe integer",
      );
    }
    const indexed = this.loadIndexed();
    const { snapshot, bySubject, byKey } = indexed;
    if (snapshot.bindingId !== bindingId) {
      throw new FailClosed(
        503,
        "bridge_revocation_state_unavailable",
        "stored B02 revocation state is bound to another tenant",
      );
    }
    if (atMs >= snapshot.expiresAtMs) {
      throw new FailClosed(
        503,
        "bridge_revocation_state_stale",
        "the installed B02 revocation snapshot has expired; the publisher must send a fresh one",
      );
    }
    const active = (record: B02BridgeRevocation): boolean =>
      atMs >= record.effectiveFromMs && (record.effectiveUntilMs === null || atMs < record.effectiveUntilMs);
    const peerMatches = bySubject.get(peerId);
    if (peerMatches !== undefined && peerMatches.some(active)) {
      throw new FailClosed(
        403,
        "bridge_peer_revoked",
        "the Bridge peer is disabled or its key is revoked at admission time",
      );
    }
    for (const authorKey of authorKeys) {
      const keyMatches = byKey.get(authorKey);
      if (keyMatches !== undefined && keyMatches.some(active)) {
        throw new FailClosed(403, "bridge_author_revoked", "an event-author key is revoked at admission time");
      }
    }
  }

  /**
   * Return cached freshness and cardinality telemetry for the installed B02
   * revocation snapshot at `atMs` without allocating record clones.
   */
  status(atMs: number): BridgeRevocationSnapshotStatus {
    if (!Number.isSafeInteger(atMs) || atMs < 0) {
      throw new FailClosed(400, "bridge_revocation_clock_invalid", "revocation clock must be a nonnegative safe integer");
    }
    const { snapshot, bySubject, byKey } = this.loadIndexed();
    const active = (record: B02BridgeRevocation): boolean =>
      atMs >= record.effectiveFromMs && (record.effectiveUntilMs === null || atMs < record.effectiveUntilMs);
    let activeRecords = 0;
    for (const record of snapshot.records) {
      if (active(record)) activeRecords += 1;
    }
    let activeRevokedPeers = 0;
    for (const matches of bySubject.values()) {
      if (matches.some(active)) activeRevokedPeers += 1;
    }
    let activeRevokedKeys = 0;
    for (const matches of byKey.values()) {
      if (matches.some(active)) activeRevokedKeys += 1;
    }
    const expired = atMs >= snapshot.expiresAtMs;
    return {
      bindingId: snapshot.bindingId,
      sequence: snapshot.sequence,
      issuedAtMs: snapshot.issuedAtMs,
      expiresAtMs: snapshot.expiresAtMs,
      remainingValidityMs: expired ? 0 : snapshot.expiresAtMs - atMs,
      expired,
      totalRecords: snapshot.records.length,
      activeRecords,
      activeRevokedPeers,
      activeRevokedKeys,
    };
  }

  /**
   * Return the subset of installed revocation records active at `atMs`
   * (`effectiveFromMs <= atMs < effectiveUntilMs` or unbounded).
   */
  activeRecordsAt(atMs: number): B02BridgeRevocation[] {
    if (!Number.isSafeInteger(atMs) || atMs < 0) {
      throw new FailClosed(400, "bridge_revocation_clock_invalid", "revocation clock must be a nonnegative safe integer");
    }
    const { snapshot } = this.loadIndexed();
    return snapshot.records
      .filter(
        (record) =>
          atMs >= record.effectiveFromMs && (record.effectiveUntilMs === null || atMs < record.effectiveUntilMs),
      )
      .map((record) => ({ ...record }));
  }
}

export interface BridgeRevocationSnapshotStatus {
  readonly bindingId: string;
  readonly sequence: number;
  readonly issuedAtMs: number;
  readonly expiresAtMs: number;
  readonly remainingValidityMs: number;
  readonly expired: boolean;
  readonly totalRecords: number;
  readonly activeRecords: number;
  readonly activeRevokedPeers: number;
  readonly activeRevokedKeys: number;
  /** Non-throwing readiness/observability snapshot of the installed B02
   * revocation state at `atMs` for `bindingId`, allowing operators to detect
   * approaching expiry before admission begins failing closed with 503. */
  status(atMs: number, bindingId: string): BridgeRevocationStatus {
    if (!Number.isSafeInteger(atMs) || atMs < 0) {
      return {
        available: false,
        bindingMatches: false,
        sequence: null,
        recordCount: 0,
        activeRecordCount: 0,
        remainingTtlMs: 0,
        expired: true,
      };
    }
    let snapshot: StoredSnapshot;
    try {
      snapshot = this.loadIndexed().snapshot;
    } catch {
      return {
        available: false,
        bindingMatches: false,
        sequence: null,
        recordCount: 0,
        activeRecordCount: 0,
        remainingTtlMs: 0,
        expired: true,
      };
    }
    const bindingMatches = snapshot.bindingId === bindingId;
    const remainingTtlMs = Math.max(0, snapshot.expiresAtMs - atMs);
    const expired = atMs >= snapshot.expiresAtMs;
    let activeRecordCount = 0;
    for (const record of snapshot.records) {
      if (atMs >= record.effectiveFromMs && (record.effectiveUntilMs === null || atMs < record.effectiveUntilMs)) {
        activeRecordCount += 1;
      }
    }
    return {
      available: true,
      bindingMatches,
      sequence: snapshot.sequence,
      recordCount: snapshot.records.length,
      activeRecordCount,
      remainingTtlMs,
      expired,
    };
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
  if (left.byteLength !== right.byteLength) return false;
  for (let i = 0; i < left.byteLength; i++) {
    if (left[i] !== right[i]) return false;
  }
  return true;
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
  return outcomes.some(
    (outcome) => outcome.kind === "accepted" || outcome.kind === "waiting" || outcome.kind === "fork",
  );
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
    journal.metaSet(
      key,
      JSON.stringify({ status: "pending", hookId: hook.id, eventId, operationId: input.operationId }),
    );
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
    throw new FailClosed(
      403,
      "bridge_receipt_invalid",
      error instanceof Error ? error.message : "invalid Bridge receipt",
    );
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
  revocations.check(receipt.peerId, authorKeys, nowMs, bindingId);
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
    throw new FailClosed(
      403,
      "bridge_receipt_changed",
      error instanceof Error ? error.message : "Bridge receipt changed",
    );
  }
  revocations.check(receipt.peerId, authorKeys, args.currentTimeMs?.() ?? Date.now(), bindingId);
  await args.beforeCommit?.(input);
  const outcomes = await eventStore.ingestVerifiedBatch(receipt, bindingId, topic, wireBatch, rawEvents, nowMs);

  const committed: OperationRecord = { ...admitted, state: "committed", outcomes: [...outcomes] };
  journal.metaSet(ledgerKey, JSON.stringify(committed));
  if (commitHasMutation(outcomes)) await args.afterCommit?.(outcomes);
  const pendingOutbox = await deliverOutbox(journal, orderedHooks(args.outboxHooks ?? []), input, outcomes);
  return { operationId, outcomes, replayed: false, pendingOutbox };
}
