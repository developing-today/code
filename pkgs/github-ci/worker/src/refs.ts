/**
 * Branch/tag/PR ref tracking and delivery-ID idempotency helpers
 * for Epic #32234 (M1 event ingestion).
 *
 * All writes use typed args via the Turso/D1 pipeline client.
 * Ref updates are guarded by event timestamp (using SQLite
 * strftime('%Y-%m-%dT%H:%M:%fZ', ...) comparison so mixed ISO-8601
 * representations such as `.999Z`, `.100Z`, `Z`, and TZ offsets compare
 * chronologically to the millisecond) so out-of-order deliveries never
 * regress a newer ref oid or resurrect a deleted ref.
 */
import { Turso, iArg, tArg, type TursoArg } from "./turso";
import { queueNow, type SinkEnv } from "./sink";

export type RefKind = "head" | "tag" | "pull" | "other";

export const DEFAULT_REF_STALE_AFTER_SECONDS = 3600;

export interface Stmt {
  sql: string;
  args?: TursoArg[];
}

export const EVENT_INGEST_DDL: string[] = [
  `CREATE TABLE IF NOT EXISTS github_webhook_deliveries (
     delivery_id TEXT PRIMARY KEY,
     event TEXT NOT NULL,
     repo TEXT,
     action TEXT,
     received_at TEXT NOT NULL,
     status TEXT NOT NULL,
     payload_hash TEXT NOT NULL)`,
  `CREATE INDEX IF NOT EXISTS github_webhook_deliveries_received
     ON github_webhook_deliveries(received_at)`,
  `CREATE TABLE IF NOT EXISTS github_mirror_refs (
     repo TEXT NOT NULL,
     ref_name TEXT NOT NULL,
     oid TEXT,
     kind TEXT NOT NULL,
     deleted INTEGER NOT NULL DEFAULT 0,
     last_event_at TEXT NOT NULL,
     last_delivery_id TEXT,
     stale_after_seconds INTEGER NOT NULL DEFAULT 3600,
     source_provenance TEXT NOT NULL,
     updated_at TEXT NOT NULL,
     PRIMARY KEY (repo, ref_name))`,
  `CREATE INDEX IF NOT EXISTS github_mirror_refs_repo_kind
     ON github_mirror_refs(repo, kind, deleted)`,
];

export function isZeroSha(sha: string | null | undefined): boolean {
  if (!sha || typeof sha !== "string") return false;
  return /^0+$/.test(sha);
}

/**
 * Normalize an incoming ISO-8601 string or Unix epoch seconds/ms into
 * canonical millisecond-precision UTC ISO (`YYYY-MM-DDTHH:MM:SS.sssZ`),
 * falling back to `fallbackIso` when absent or unparseable.
 */
export function normalizeEventTimestamp(value: unknown, fallbackIso: string): string {
  if (typeof value === "number" && Number.isFinite(value) && value > 0) {
    // GitHub sends `repository.pushed_at` in Unix seconds; values >= 1e12 are ms.
    const ms = value >= 1e12 ? value : value * 1000;
    return new Date(ms).toISOString();
  }
  if (typeof value === "string" && value.trim()) {
    const parsed = Date.parse(value);
    if (Number.isFinite(parsed)) {
      return new Date(parsed).toISOString();
    }
  }
  const fallbackMs = Date.parse(fallbackIso);
  return Number.isFinite(fallbackMs) ? new Date(fallbackMs).toISOString() : fallbackIso;
}

/**
 * Classify and normalize a git ref from GitHub webhook payloads:
 * - `push` sends full ref names (`refs/heads/feat`, `refs/tags/v1`).
 * - `create` / `delete` send short names plus `ref_type` (`branch` | `tag`).
 */
export function normalizeRef(
  ref: string | null | undefined,
  refType?: string | null,
): { refName: string; kind: RefKind } | null {
  if (typeof ref !== "string") return null;
  const trimmed = ref.trim();
  if (!trimmed) return null;

  let refName = trimmed;
  if (!trimmed.startsWith("refs/")) {
    if (refType === "branch") refName = `refs/heads/${trimmed}`;
    else if (refType === "tag") refName = `refs/tags/${trimmed}`;
    else return { refName: trimmed, kind: "other" };
  }

  let kind: RefKind = "other";
  if (refName.startsWith("refs/heads/")) kind = "head";
  else if (refName.startsWith("refs/tags/")) kind = "tag";
  else if (refName.startsWith("refs/pull/")) kind = "pull";
  return { refName, kind };
}

export async function sha256Hex(input: string): Promise<string> {
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(input));
  return [...new Uint8Array(digest)].map((b) => b.toString(16).padStart(2, "0")).join("");
}

export type DeliveryStatus = "processing" | "processed" | "ignored" | "failed";

export interface DeliveryRecord {
  deliveryId: string;
  event: string;
  repo: string | null;
  action: string | null;
  receivedAt: string;
  status: DeliveryStatus;
  payloadHash: string;
}

export const DELIVERY_PROCESSING_LEASE_MS = 5 * 60 * 1000;

export function insertDeliveryProcessingStmt(rec: Omit<DeliveryRecord, "status">): Stmt {
  return {
    sql: `INSERT INTO github_webhook_deliveries
            (delivery_id, event, repo, action, received_at, status, payload_hash)
          VALUES (?, ?, ?, ?, ?, 'processing', ?)
          ON CONFLICT(delivery_id) DO UPDATE SET
            status = 'processing',
            received_at = excluded.received_at,
            payload_hash = excluded.payload_hash
          WHERE github_webhook_deliveries.status = 'failed'
             OR (
               github_webhook_deliveries.status = 'processing'
               AND (
                 strftime('%Y-%m-%dT%H:%M:%fZ', excluded.received_at) >= strftime('%Y-%m-%dT%H:%M:%fZ', github_webhook_deliveries.received_at, '+5 minutes')
                 OR (
                   strftime('%Y-%m-%dT%H:%M:%fZ', github_webhook_deliveries.received_at) IS NULL
                   AND strftime('%Y-%m-%dT%H:%M:%fZ', excluded.received_at) IS NOT NULL
                 )
               )
             )`,
    args: [
      tArg(rec.deliveryId),
      tArg(rec.event),
      tArg(rec.repo),
      tArg(rec.action),
      tArg(rec.receivedAt),
      tArg(rec.payloadHash),
    ],
  };
}

export function updateDeliveryStatusStmt(deliveryId: string, status: DeliveryStatus): Stmt {
  return {
    sql: `UPDATE github_webhook_deliveries SET status = ? WHERE delivery_id = ?`,
    args: [tArg(status), tArg(deliveryId)],
  };
}

export interface ClaimDeliveryResult {
  duplicate: boolean;
  priorStatus: DeliveryStatus | null;
}

function isExpiredProcessingLease(existingReceivedAt: string | null, incomingReceivedAt: string): boolean {
  if (!existingReceivedAt) return false;
  const existingMs = Date.parse(existingReceivedAt);
  const incomingMs = Date.parse(incomingReceivedAt);
  if (!Number.isFinite(incomingMs)) return false;
  if (!Number.isFinite(existingMs)) return true;
  return incomingMs - existingMs >= DELIVERY_PROCESSING_LEASE_MS;
}

/**
 * Check whether `deliveryId` has already been seen and claim it for
 * processing if new, previously `'failed'`, or stuck in `'processing'`
 * longer than `DELIVERY_PROCESSING_LEASE_MS` (5 minutes).
 *
 * Concurrency invariant: Turso/Hrana v2 execute results always include
 * numeric `affected_row_count` (0 when the conditional UPSERT loses a race).
 * If a mock or non-Hrana backend omits `affected_row_count`, the call falls
 * through without issuing an extra round-trip (single-writer tests rely on this).
 */
export async function claimDelivery(
  env: SinkEnv,
  rec: Omit<DeliveryRecord, "status">,
): Promise<ClaimDeliveryResult> {
  const q = new Turso(env.TURSO_QUEUE_URL, env.TURSO_QUEUE_TOKEN);
  await q.execute(EVENT_INGEST_DDL[0]);
  const existingRes = await q.execute(
    "SELECT status, received_at FROM github_webhook_deliveries WHERE delivery_id = ?",
    [tArg(rec.deliveryId)],
  );
  const row = existingRes.response?.result?.rows?.[0];
  const cellVal = (idx: number): string | null => {
    const cell = row?.[idx];
    return !cell || cell.type === "null" ? null : "value" in cell ? String(cell.value) : null;
  };
  const existing = row ? cellVal(0) : null;
  const existingReceivedAt = row ? cellVal(1) : null;
  if (existing !== null && existing !== "failed") {
    if (existing !== "processing" || !isExpiredProcessingLease(existingReceivedAt, rec.receivedAt)) {
      return { duplicate: true, priorStatus: existing as DeliveryStatus };
    }
  }
  const stmt = insertDeliveryProcessingStmt(rec);
  const res = await q.execute(stmt.sql, stmt.args);
  const affected = (res.response?.result as { affected_row_count?: number } | undefined)?.affected_row_count;
  if (typeof affected === "number" && affected === 0) {
    return { duplicate: true, priorStatus: "processing" };
  }
  return { duplicate: false, priorStatus: existing as DeliveryStatus | null };
}

export async function markDeliveryStatus(env: SinkEnv, deliveryId: string, status: DeliveryStatus): Promise<void> {
  const q = new Turso(env.TURSO_QUEUE_URL, env.TURSO_QUEUE_TOKEN);
  const stmt = updateDeliveryStatusStmt(deliveryId, status);
  await q.execute(stmt.sql, stmt.args);
}

export interface MirrorRefEntry {
  repo: string;
  refName: string;
  oid: string | null;
  kind: RefKind;
  deleted: boolean;
  lastEventAt: string;
  lastDeliveryId: string | null;
  staleAfterSeconds?: number;
  sourceProvenance: string;
  updatedAt?: string;
}

/**
 * Upsert a ref row (or tombstone on delete) guarded by event timestamp
 * so an older out-of-order delivery never overwrites a newer oid or
 * flips a newer deletion/recreation state. On delete tombstones, when
 * the incoming event omits `oid`, the stored `oid` is preserved.
 */
export function refUpsertStmt(entry: MirrorRefEntry): Stmt {
  const staleAfter = entry.staleAfterSeconds ?? DEFAULT_REF_STALE_AFTER_SECONDS;
  const updatedAt = entry.updatedAt ?? queueNow();
  return {
    sql: `INSERT INTO github_mirror_refs
            (repo, ref_name, oid, kind, deleted, last_event_at, last_delivery_id,
             stale_after_seconds, source_provenance, updated_at)
          VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
          ON CONFLICT(repo, ref_name) DO UPDATE SET
            oid = CASE
              WHEN excluded.deleted = 1 THEN COALESCE(excluded.oid, github_mirror_refs.oid)
              WHEN excluded.oid IS NOT NULL THEN excluded.oid
              ELSE github_mirror_refs.oid
            END,
            kind = excluded.kind,
            deleted = excluded.deleted,
            last_event_at = excluded.last_event_at,
            last_delivery_id = excluded.last_delivery_id,
            stale_after_seconds = excluded.stale_after_seconds,
            source_provenance = excluded.source_provenance,
            updated_at = excluded.updated_at
          WHERE strftime('%Y-%m-%dT%H:%M:%fZ', excluded.last_event_at) >= strftime('%Y-%m-%dT%H:%M:%fZ', github_mirror_refs.last_event_at)
             OR (
               strftime('%Y-%m-%dT%H:%M:%fZ', github_mirror_refs.last_event_at) IS NULL
               AND strftime('%Y-%m-%dT%H:%M:%fZ', excluded.last_event_at) IS NOT NULL
             )`,
    args: [
      tArg(entry.repo),
      tArg(entry.refName),
      tArg(entry.oid),
      tArg(entry.kind),
      iArg(entry.deleted ? 1 : 0),
      tArg(entry.lastEventAt),
      tArg(entry.lastDeliveryId),
      iArg(staleAfter),
      tArg(entry.sourceProvenance),
      tArg(updatedAt),
    ],
  };
}

/** Pure helper returning true if an incoming ref event should apply over stored state. */
export function refEventAccepts(incomingEventAt: string, storedEventAt: string | null): boolean {
  if (storedEventAt === null) return true;
  const inMs = Date.parse(incomingEventAt);
  const stMs = Date.parse(storedEventAt);
  if (Number.isFinite(inMs) && Number.isFinite(stMs)) return inMs >= stMs;
  return incomingEventAt >= storedEventAt;
}

export async function writeRefAndSyncBatch(env: SinkEnv, stmts: Stmt[]): Promise<void> {
  if (stmts.length === 0) return;
  const q = new Turso(env.TURSO_QUEUE_URL, env.TURSO_QUEUE_TOKEN);
  await q.batch(stmts);
}
