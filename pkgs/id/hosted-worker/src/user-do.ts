// Per-user Durable Object for the hosted data plane (#5199).
//
// The object is named by binding_id (see routing.ts). Its SQLite schema
// is versioned and bootstrapped idempotently before serving; the first
// routed request binds the object immutably to (binding_id,
// jurisdiction) and every later request must match that identity.
//
// Guard (design SS "every identity-touching entry point runs a common
// guard"): before any read or write, fetch() verifies
//   1. the internal routing context is present (binding id +
//      jurisdiction, set by the routing module or, in tests, the
//      test harness — never trusted from a client, the front door
//      strips and re-sets these headers),
//   2. the runtime-reported object jurisdiction, when the platform
//      reports one (state.id.jurisdiction), equals the routed
//      jurisdiction — a mismatch fails closed; when the platform
//      reports none (local workerd reports none and does not implement
//      restrictions at all) the persisted identity in (3) is the
//      fail-closed anchor, and production residency still requires the
//      real-account canary gated on #2285,
//   3. once bootstrapped, the persisted (binding_id, jurisdiction)
//      equals the routed identity — a mismatch fails closed.
// Any guard failure returns before side effects.

import {
  FailClosed,
  blobHolderStub,
  blobsBindingFor,
  parseBindingId,
  parseJurisdiction,
  type BlobsEnv,
  type Jurisdiction,
  type ObjectNamespaceLike,
  tenantOpsStub,
  type R2BucketLike,
} from "./routing.ts";
import { BLOB_HOLDER_PATH, HDR_BLOB_HOLDER } from "./blob-holder-do.ts";
import { HDR_METER_ROLLUP, METER_ROLLUP_PATH } from "./meter-rollup.ts";
import {
  HDR_REGISTRY_CACHED,
  HDR_REGISTRY_DROP,
  HDR_REGISTRY_STAMP,
  HDR_REGISTRY_VERIFIED,
  REGISTRY_STAMP_PATH,
  registryStamp,
  REGISTRY_DROP_PATH,
  REGISTRY_WRITE_VERIFY_MAX_AGE_MS,
  RegistryStampCheck,
} from "./registry-stamp.ts";
import { TenancyRegistry, type TenancyDatabase } from "./tenancy-registry.ts";
import { USAGE_METER_SCHEMA, readUsageMeter } from "./usage-meter.ts";
import {
  issueNonce,
  mintVerifiedBridgeBatch,
  verifyProof,
  type AuthContext,
  type VerifiedBridgePeer,
} from "./bridge-auth.ts";
import {
  admitHostedBridgeBatch,
  B02_SNAPSHOT_MAX_BYTES,
  BridgeRevocationRegistry,
  parseB02SnapshotWire,
  type BridgeOutboxHook,
  type BridgePrepareHook,
} from "./bridge-admission.ts";
import { BRIDGE_SCHEMA, BridgeStore, DEFAULT_WAITING_LIMITS, type WaitingLimits } from "./bridge-store.ts";
import { BlobRefRehomeError, D1BlobRefStore, rehomeBlobRefs, type BlobRef } from "./d1-blob-refs.ts";
import { D1BridgeStore, type D1Binding } from "./d1-bridge-store.ts";
import { RehomeError, adoptLogOffsets, rehomeEventLog, verifyRehomed } from "./d1-rehome.ts";
import { d1ConsumerSql, durableConsumerSql } from "./log-consumers.ts";
import { handleLogRoute } from "./log-routes.ts";
import {
  BridgeSessionServer,
  parseSessionSnapshot,
  TAG,
  type BridgeSessionSnapshot,
  decodeBatch,
  encodeBatch,
  encodedEventBytes,
  DEFAULT_BRIDGE_LIMITS,
  type FrameTransport,
  type SyncEventStore,
} from "./bridge-session.ts";
import type { IngestOutcome, PullWindow } from "./bridge-store.ts";
import { custodyReport } from "./custody.ts";
import { HDR_TENANT_DATABASE_ID } from "./tenant-worker-binding.ts";
import { SYNC_COORD_SCHEMA, SyncCoord, SyncCoordConflict, type SyncWatermark } from "./sync-coord.ts";
import {
  ExportProductionError,
  type ExportStatePayload,
  exportSetsToWire,
  HOSTED_STATE_FORMAT_V1,
  produceTwoSourceExport,
  produceExportSets,
  parseExportCursor,
  citedContentHashes,
  EXPORT_PAGE_BYTES,
  EXPORT_PAGE_DEFAULT,
  EXPORT_PAGE_MAX,
  type BlobContentIndex,
} from "./export.ts";
import {
  FENCE_RETRY_AFTER_SECONDS,
  HDR_MIGRATION,
  parseFenceRequest,
  planFreeze,
  planSeal,
  planUnfreeze,
  readEpochFloor,
  readFence,
  type SourceFence,
} from "./migration-fence.ts";
import {
  MAX_SNAPSHOT_BYTES,
  clearMigrationContinuity,
  clearMigratedTables,
  migrationContinuityEmpty,
  migratedTablesEmpty,
  parseSnapshot,
  readMigrationContinuity,
  readMigratedTables,
  readStagedTarget,
  snapshotDigest,
  writeMigrationContinuity,
  writeMigratedTables,
  type MigrationSnapshot,
  type StagedTarget,
} from "./migration-snapshot.ts";
import {
  BACKEND_CAPABILITIES,
  CONTRACT_VERSION,
  DEFAULT_LADDER_THRESHOLDS,
  HDR_PLACEMENT_GENERATION,
  HDR_READ_AT_WATERMARK,
  HDR_STORAGE_WATERMARK,
  REFUSAL_HTTP_STATUS,
  RETENTION_FLOOR_DAYS,
  admitTwoPlane,
  checkPlacementGeneration,
  checkReadAtWatermark,
  createManifest,
  hardLimitRefusal,
  isLadderStep,
  ladderStep,
  parseWatermark,
  twoPlaneStep,
  unavailable,
  validateManifest,
  type BackendId,
  type BackendManifest,
  type DeclaredLimits,
  type LadderStep,
  type OpClass,
  type Plane,
  type StorageRefusal,
  type StoreHead,
  type TwoPlaneUsage,
} from "./storage-contract.ts";

export const SCHEMA_VERSION = 3;

export const HDR_BINDING = "x-hosted-binding-id";
export const HDR_JURISDICTION = "x-hosted-jurisdiction";
export const HDR_ROUTED = "x-hosted-routed";
/** The bound ID key (the binding record's current Iroh root key,
 * hex), resolved by the authenticated internal caller from the
 * #3808 registry. Consumed only by the bridge routes (#3818): the
 * bridge authenticates callers by proof against this key, and a
 * request whose routing context names no valid key fails closed. */
export const HDR_IROH = "x-hosted-iroh-id";
/** The binding's client-side-encryption choice (spec
 * 2026-10-30T22-45-00Z §7, tracker #2852), resolved by the
 * authenticated internal caller from the binding record
 * (`BindingRecord::client_side_encryption` in hosted_binding.rs)
 * and consumed exactly like HDR_IROH: the front door strips any
 * client-supplied copy and re-sets this internal header. Values
 * are "1" (on) and "0" (off). The guard binds the choice into the
 * object's persisted identity at its first routed request; per
 * §7 it can change afterwards only by export/import to a new
 * binding, so a later request naming a different choice fails
 * closed as an identity mismatch. An object bound before this
 * context existed has no persisted choice and reads as off —
 * the keying all its stored blobs already use. */
export const HDR_CSE = "x-hosted-client-side-encryption";

/** Bridge leg nonce chaining (#29731): the request asks for the
 * next leg's nonce, the answer carries it and its expiry. */
const HDR_WANT_NONCE = "x-id-want-nonce";
const HDR_NEXT_NONCE = "x-id-next-nonce";
const HDR_NEXT_NONCE_EXPIRES = "x-id-next-nonce-expires-at";

/** Meta key prefix for a holder release that failed on delete and is
 * retried by the next holder sync (#29536). */
const HOLDER_RELEASE_PENDING = "holder_release_pending:";
/** Most plaintext hashes one holder sync call admits. */
export const HOLDER_SYNC_PAGE = 500;

/** The R2 object key for a blob (spec §5.1 + §7). Plaintext
 * blobs are keyed by bare content hash, so identical bytes
 * dedupe across users. Client-encrypted blobs are scoped to the
 * owning binding, so they dedupe only per user: the service
 * never stores one user's ciphertext as another user's object,
 * and identical ciphertext uploaded by two users is two objects. */
export function blobObjectKey(bindingId: string, hash: string, clientSideEncryption: boolean): string {
  return clientSideEncryption ? `cse/${bindingId}/${hash}` : hash;
}

/** The outcome of reading one stored blob back against what its
 * reference row says it is. */
export type StoredBlobCheck = { ok: true; bytes: Uint8Array } | { ok: false; problem: "missing" | "corrupt" };

/** Read one stored blob and check it against its content address
 * (the sha256 of the stored bytes, as the upload route computes it)
 * and its recorded size (#5523; design #2283 runbook steps 3-4: an
 * existing key is not proof of the right bytes). */
export async function checkStoredBlob(
  bucket: R2BucketLike,
  key: string,
  hash: string,
  size: number,
): Promise<StoredBlobCheck> {
  const object = await bucket.get(key);
  if (!object) return { ok: false, problem: "missing" };
  const bytes = new Uint8Array(await new Response(object.body).arrayBuffer());
  if (bytes.byteLength !== size) return { ok: false, problem: "corrupt" };
  const digest = await crypto.subtle.digest("SHA-256", bytes);
  const actual = [...new Uint8Array(digest)].map((b) => b.toString(16).padStart(2, "0")).join("");
  return actual === hash ? { ok: true, bytes } : { ok: false, problem: "corrupt" };
}

interface SqlStorage {
  exec(query: string, ...params: unknown[]): { toArray(): Record<string, unknown>[] };
}
/** Longest a counted request waits before `meta.requests` is
 * written. Only an object lost within this long of a request can
 * drop it from the count. */
const REQUEST_FLUSH_MS = 1_000;

interface DOState {
  id: { name?: string; jurisdiction?: string };
  storage: { sql: SqlStorage };
  blockConcurrencyWhile<T>(fn: () => Promise<T>): Promise<T>;
  /** The WebSocket hibernation API (#15484): the runtime holds the
   * socket and may evict the object between messages, waking it
   * through webSocketMessage / webSocketClose. */
  acceptWebSocket?(ws: WsSocketLike): void;
  /** Every socket this object accepted, so a migration freeze can
   * close live bridge sessions (#3404). */
  getWebSockets?(): WsSocketLike[];
}
interface Env extends BlobsEnv {
  /** The central tenancy registry (#29625). The object reads its own
   * binding's row from it to verify a registry stamp the front door
   * forwarded; tenant Worker scripts have no such binding. */
  TENANCY_DB?: TenancyDatabase;
  /** WFP tenant script's immutable D1 identity. Such scripts serve
   * only after migration activation records a verified state digest
   * for this exact database id. */
  TENANT_DB_ID?: string;
  /** In a tenant Worker script, the hosted worker's TenantOpsDO, bound
   * across scripts, which reads this tenant's registry stamp (#30203). */
  TENANT_OPS?: ObjectNamespaceLike;
  /** Slice B (#9955): per-user storage ceiling in bytes, as a
   * string var. Absent/empty = no ceiling. A malformed value
   * fails writes closed (see ceilingBytes). */
  USER_CEILING_BYTES?: string;
  /** #15485 (#2046 §6): most requests one binding may make in a
   * window, as a string var. Absent/empty = no request cap. A
   * malformed value fails every request closed (see requestCap). */
  USER_REQUEST_CEILING?: string;
  /** Length of the request-cap window in seconds; absent/empty =
   * 86400 (one day). Only read when USER_REQUEST_CEILING is set. */
  USER_REQUEST_WINDOW_SECONDS?: string;
  /** Bridge (#3818): waiting-pool bounds for the signed-object
   * bridge, as string vars. Absent = the native defaults
   * (bridge-store.ts). A malformed value fails bridge writes
   * closed (see bridgeLimits). */
  BRIDGE_WAITING_PER_AUTHOR?: string;
  BRIDGE_WAITING_TOTAL?: string;
  BRIDGE_WAITING_MAX_AGE_MS?: string;
  /** Ordered per-tenant Bridge admission hooks supplied by the
   * trusted Worker composition. Registration order is ignored; the
   * lifecycle adapter sorts by priority and stable hook ID. */
  BRIDGE_PREPARE_HOOKS?: readonly BridgePrepareHook[];
  BRIDGE_OUTBOX_HOOKS?: readonly BridgeOutboxHook[];
  /** #15538: the tenant's own D1 database, once provisioning has
   * bound one. When present, blob uploads and deletes write the
   * authoritative reference record there before the local `blobs`
   * serving index. Absent = the serving index is the only record,
   * as before. */
  TENANT_DB?: D1Binding;
  /** #29536: the jurisdiction-restricted BlobHolderDO namespace. When
   * bound, a plaintext upload admits this binding as a holder of the
   * hash before the bytes are written or reused, and a plaintext delete
   * releases it last. Absent = no holder ledger, as before. */
  BLOB_HOLDERS?: ObjectNamespaceLike;
  /** #15538: the D1 plane's byte ceiling; unset = the per-database
   * cap. A malformed value fails writes closed. */
  TENANT_D1_CEILING_BYTES?: string;
}

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json" },
  });
}

/** Default request-cap window: one day. */
export const DEFAULT_REQUEST_WINDOW_SECONDS = 86_400;

/** Retry hint when the tenant's D1 database cannot be reached. */
export const TENANT_DB_RETRY_AFTER_SECONDS = 5;

/** The tenant's D1 record could not be read or written (#15538). The
 * request changed nothing in the serving index and may be retried. */
function tenantDbUnavailable(): RetryableRefusal {
  return new RetryableRefusal(
    503,
    "tenant_db_unavailable",
    "the tenant database could not be reached; nothing was changed, retry shortly",
    TENANT_DB_RETRY_AFTER_SECONDS,
  );
}

/** A refusal the caller may retry after `retryAfterSeconds`; the
 * response carries it as `Retry-After` (#15485). */
class RetryableRefusal extends FailClosed {
  readonly retryAfterSeconds: number;
  constructor(status: number, code: string, message: string, retryAfterSeconds: number) {
    super(status, code, message);
    this.retryAfterSeconds = retryAfterSeconds;
  }
}

/** A #5863 §5.1 typed refusal at the HTTP boundary (#15483). The
 * status comes from the refusal kind (storage-contract.ts); `code`
 * keeps the route's established error code — `ceiling_exceeded` for
 * the hard ceiling, as PR #10132 answered it — and the response body
 * adds the typed `refusal` beside `error` and `message`. */
export class ContractRefusal extends FailClosed {
  readonly refusal: StorageRefusal;
  constructor(code: string, message: string, refusal: StorageRefusal) {
    super(REFUSAL_HTTP_STATUS[refusal.kind], code, message);
    this.refusal = refusal;
  }
}

/** The backend this object's store is (#5867 manifest, #5863 §4). */
export const STORE_BACKEND: BackendId = "do_sqlite";

/** Cloudflare's per-database D1 limit (10 GB, not raisable): the
 * default ceiling of a tenant's D1 plane (#15538). Counted in decimal
 * gigabytes, the smaller reading. */
export const D1_DATABASE_CAP_BYTES = 10_000_000_000;

/** A storage refusal as the error a route answers with: 413
 * ceiling_exceeded at a hard limit, 413 budget_refused when the
 * ladder sheds the class, storage_refused otherwise. */
function admissionRefusal(refusal: StorageRefusal): ContractRefusal {
  if (refusal.kind !== "limit") return new ContractRefusal("storage_refused", "storage refused the write", refusal);
  const plane = refusal.backend === "d1" ? "tenant D1 storage" : "storage";
  if (refusal.threshold === 1) {
    return new ContractRefusal(
      "ceiling_exceeded",
      `${plane} ceiling exceeded: ${refusal.used + refusal.requested} bytes would exceed the ${refusal.ceiling}-byte ceiling; reads and export remain available`,
      refusal,
    );
  }
  return new ContractRefusal(
    "budget_refused",
    `${plane} budget is ${refusal.step} (${refusal.used} of ${refusal.ceiling} bytes): ${refusal.op} writes are refused; journal appends, deletes, reads and export remain available`,
    refusal,
  );
}

/** Hard per-request body bound for every mutating route (#11337),
 * matching the platform's default request size. It only bounds
 * memory; the storage ceiling stays the authority on what fits. */
export const MAX_BODY_BYTES = 100 * 1024 * 1024;

/** The most body bytes any mutating route will read for this
 * deployment: the storage ceiling when one is configured (no single
 * write can exceed the whole ceiling), capped at MAX_BODY_BYTES.
 * Shared by the front door and the DO so the two cannot drift. A
 * malformed ceiling falls back to MAX_BODY_BYTES here; the DO's own
 * ceiling check still fails those writes closed. */
export function requestBodyLimit(rawCeiling: string | undefined): number {
  if (rawCeiling === undefined || rawCeiling === "") return MAX_BODY_BYTES;
  const n = Number(rawCeiling);
  if (!Number.isInteger(n) || n < 0) return MAX_BODY_BYTES;
  return Math.min(n, MAX_BODY_BYTES);
}

export function bodyTooLarge(limit: number): FailClosed {
  return new FailClosed(413, "body_too_large", `request body is larger than the ${limit}-byte limit`);
}

/** Reads a request body, giving up as soon as it exceeds `limit`
 * bytes so an oversized body is never buffered whole. */
async function readBytesUpTo(req: Request, limit: number): Promise<Uint8Array<ArrayBuffer> | null> {
  if (!req.body) return new Uint8Array(0);
  const reader = req.body.getReader();
  const chunks: Uint8Array[] = [];
  let total = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    total += value.byteLength;
    if (total > limit) {
      await reader.cancel();
      return null;
    }
    chunks.push(value);
  }
  const bytes = new Uint8Array(total);
  let offset = 0;
  for (const chunk of chunks) {
    bytes.set(chunk, offset);
    offset += chunk.byteLength;
  }
  return bytes;
}

async function readTextUpTo(req: Request, limit: number): Promise<string | null> {
  const bytes = await readBytesUpTo(req, limit);
  return bytes === null ? null : new TextDecoder().decode(bytes);
}

/** GET routes the per-binding request cap never refuses or counts
 * (#15485, #15591): the usage read and the export paths. */
const CAP_EXEMPT_PATHS: ReadonlySet<string> = new Set([
  "/v1/usage",
  "/v1/export",
  "/v1/bridge/challenge",
  "/v1/bridge/export",
  "/v1/bridge/export/objects",
]);

/** Largest pull body (#29872): the caller's per-author positions,
 * about 90 bytes an author, so a store of some ten thousand authors
 * still fits. */
const PULL_BODY_MAX = 1024 * 1024;
/** Longest `from` or `until` a pull names (#31335): an author key. */
const PULL_WINDOW_BOUND_MAX = 256;
/** Largest heads list a pull answer carries in its header (#29872). */
export const PULL_HEADS_HEADER_MAX = 64 * 1024;

/** The paged export's blob read (#29830): cap-exempt like the rest of
 * export, matched by prefix. */
const EXPORT_BLOB_PREFIX = "/v1/bridge/export/blob/";

/** TenantOpsDO could not be asked for the stamp (#30203). */
class StampReadUnavailable extends Error {}

export class UserDO {
  private state: DOState;
  private ready: Promise<void>;
  /** Bridge sessions live in this instance, by socket. Empty after
   * an eviction: a socket missing here is rebuilt from its row. */
  private liveSessions = new Map<WsSocketLike, HibernatingTransport>();
  /** Each live session's heads version when it last wrote its sync
   * watermark (#30258). In memory: a woken object writes once more. */
  private settledHeads = new Map<string, string>();

  private env: Env;
  /** The registry stamp this object last verified (#29625). */
  private registryStamps = new RegistryStampCheck();
  /** Requests whose registry stamp this object verified, so their
   * answers can say so (#30203). */
  private verifiedRequests = new WeakSet<Request>();

  /** How this object reads its binding's central registry stamp: from
   * TENANCY_DB in the hosted worker, or from TenantOpsDO in a tenant
   * Worker script, which has no TENANCY_DB (#30203). Null when it can
   * do neither, and then a stamp goes unverified, as before. */
  private registryStampReader(bindingId: string, jurisdiction: string): (() => Promise<string | null>) | null {
    if (this.env.TENANCY_DB) {
      const registry = new TenancyRegistry(this.env.TENANCY_DB);
      return async () => {
        const row = await registry.binding(bindingId);
        return row === null ? null : await registryStamp(row);
      };
    }
    const ops = this.env.TENANT_OPS;
    const databaseId = this.env.TENANT_DB_ID;
    if (!ops || !databaseId) return null;
    return async () => {
      let res: Response;
      try {
        res = await tenantOpsStub(ops, bindingId, parseJurisdiction(jurisdiction)).fetch(
          new Request(`https://tenant-ops${REGISTRY_STAMP_PATH}`, {
            headers: { [HDR_TENANT_DATABASE_ID]: databaseId.toLowerCase() },
          }),
        );
      } catch {
        throw new StampReadUnavailable();
      }
      if (!res.ok) throw new StampReadUnavailable();
      const body = (await res.json()) as { stamp?: unknown };
      return typeof body.stamp === "string" ? body.stamp : null;
    };
  }
  /** Requests counted since the last write of `meta.requests`. A
   * write holds the response until it is replicated, so the counter is
   * written at most once per REQUEST_FLUSH_MS rather than on every
   * request, and always before anything reads or exports it. */
  private pendingRequests = 0;
  private requestFlush: ReturnType<typeof setTimeout> | null = null;
  /** The request cap's current window, held in memory once read
   * (#29625 follow-up). Admitting a request changes only this; the
   * window rows are written with the request counter, at most once
   * per REQUEST_FLUSH_MS, so a capped request pays no write on its own
   * response path. An eviction can lose at most that much counting. */
  private capWindow: { start: number; count: number; dirty: boolean } | null = null;
  /** Serializes mutating storage writes across async boundaries so concurrent
   * PUTs cannot race past USER_CEILING_BYTES. */
  private writeGate: Promise<void> = Promise.resolve();
  /** The per-tenant D1 reference record, schema ensured once per
   * instance; null when no TENANT_DB is bound. */
  private tenantRefs: Promise<D1BlobRefStore> | null = null;

  private async serializedWrite<T>(fn: () => Promise<T>): Promise<T> {
    let release!: () => void;
    const next = new Promise<void>((resolve) => {
      release = resolve;
    });
    const prev = this.writeGate;
    this.writeGate = next;
    await prev;
    try {
      return await fn();
    } finally {
      release();
    }
  }

  constructor(state: DOState, env: Env) {
    this.state = state;
    this.env = env;
    // Versioned, idempotent schema bootstrap before serving.
    this.ready = state.blockConcurrencyWhile(async () => {
      const sql = this.state.storage.sql;
      sql.exec("CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL)");
      sql.exec("CREATE TABLE IF NOT EXISTS kv (key TEXT PRIMARY KEY, value TEXT NOT NULL)");
      // Slice A (#9954): blob references. Blob BYTES live only in
      // R2, content-addressed by sha256; this table is the sole
      // access path — a hash with no row here is invisible to this
      // user, even if the bytes exist in the bucket for someone
      // else.
      sql.exec(
        "CREATE TABLE IF NOT EXISTS blobs (hash TEXT PRIMARY KEY, size INTEGER NOT NULL, owner TEXT NOT NULL, created_at TEXT NOT NULL)",
      );
      // #29830: each blob's BLAKE3, learned the first time an export
      // reads it, so later exports read only the blobs objects cite.
      // A fact about immutable bytes; not migrated, relearned after.
      sql.exec("CREATE TABLE IF NOT EXISTS blob_content (hash TEXT PRIMARY KEY, blake3 TEXT NOT NULL)");
      // #29950: a paged export page looks up only the blobs its objects
      // cite, by BLAKE3, and the blobs whose BLAKE3 is not known yet,
      // whose number triggers keep so a page need not look for them
      // once there are none.
      sql.exec("CREATE INDEX IF NOT EXISTS blob_content_by_blake3 ON blob_content(blake3)");
      sql.exec(
        "CREATE TABLE IF NOT EXISTS blob_content_unknown (k INTEGER PRIMARY KEY CHECK (k = 1), n INTEGER NOT NULL)",
      );
      sql.exec(`CREATE TRIGGER IF NOT EXISTS blob_unknown_blobs_ins AFTER INSERT ON blobs BEGIN
        UPDATE blob_content_unknown SET n = n + NOT EXISTS (SELECT 1 FROM blob_content c WHERE c.hash = NEW.hash) WHERE k = 1; END`);
      sql.exec(`CREATE TRIGGER IF NOT EXISTS blob_unknown_blobs_del AFTER DELETE ON blobs BEGIN
        UPDATE blob_content_unknown SET n = n - NOT EXISTS (SELECT 1 FROM blob_content c WHERE c.hash = OLD.hash) WHERE k = 1; END`);
      sql.exec(`CREATE TRIGGER IF NOT EXISTS blob_unknown_content_ins AFTER INSERT ON blob_content BEGIN
        UPDATE blob_content_unknown SET n = n - EXISTS (SELECT 1 FROM blobs b WHERE b.hash = NEW.hash) WHERE k = 1; END`);
      sql.exec(`CREATE TRIGGER IF NOT EXISTS blob_unknown_content_del AFTER DELETE ON blob_content BEGIN
        UPDATE blob_content_unknown SET n = n + EXISTS (SELECT 1 FROM blobs b WHERE b.hash = OLD.hash) WHERE k = 1; END`);
      sql.exec(`INSERT INTO blob_content_unknown (k, n)
        SELECT 1, (SELECT COUNT(*) FROM blobs b WHERE NOT EXISTS (SELECT 1 FROM blob_content c WHERE c.hash = b.hash))
         WHERE NOT EXISTS (SELECT 1 FROM blob_content_unknown)`);
      // The signed-object bridge (#3818): the chain-store mirror
      // (events, chains, fork proofs, waiting pool) in this same
      // per-user database. IF NOT EXISTS throughout, so an object
      // created before the bridge gains the tables on its next
      // bootstrap with its data untouched.
      for (const statement of BRIDGE_SCHEMA) sql.exec(statement);
      // E3: per-tenant/peer ownership and resume watermarks live in
      // this tenant database. SyncCoord stores coordination metadata
      // only; BridgeStore remains the event-content authority.
      for (const statement of SYNC_COORD_SCHEMA) sql.exec(statement);
      // The trigger-kept storage meter, after every table it counts.
      for (const statement of USAGE_METER_SCHEMA) sql.exec(statement);
      // #15484: the state of each open bridge WebSocket session, so
      // a session survives the object being evicted while its
      // socket hibernates. One row per socket, removed on close.
      sql.exec(
        "CREATE TABLE IF NOT EXISTS bridge_ws_sessions (sid TEXT PRIMARY KEY, state TEXT NOT NULL, updated_ms INTEGER NOT NULL)",
      );
      sql.exec(
        "INSERT INTO meta (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        "schema_version",
        String(SCHEMA_VERSION),
      );
    });
  }

  /** The configured storage ceiling in bytes; null = no ceiling.
   * A malformed value is a configuration error: writes fail
   * closed rather than silently running unceilinged. */
  private ceilingBytes(): number | null {
    const raw = this.env.USER_CEILING_BYTES;
    if (raw === undefined || raw === "") return null;
    const n = Number(raw);
    if (!Number.isInteger(n) || n < 0) {
      throw new FailClosed(
        500,
        "ceiling_misconfigured",
        "USER_CEILING_BYTES is not a non-negative integer; writes fail closed",
      );
    }
    return n;
  }

  /** The configured request cap; null = none. A malformed value
   * is a configuration error and fails every request closed, so a
   * typo never silently removes the cap. */
  private requestCap(): { ceiling: number; windowMs: number } | null {
    const raw = this.env.USER_REQUEST_CEILING;
    if (raw === undefined || raw === "") return null;
    const ceiling = Number(raw);
    const rawWindow = this.env.USER_REQUEST_WINDOW_SECONDS;
    const windowSeconds =
      rawWindow === undefined || rawWindow === "" ? DEFAULT_REQUEST_WINDOW_SECONDS : Number(rawWindow);
    if (!Number.isInteger(ceiling) || ceiling < 0 || !Number.isInteger(windowSeconds) || windowSeconds <= 0) {
      throw new FailClosed(
        500,
        "request_cap_misconfigured",
        "USER_REQUEST_CEILING must be a non-negative integer and USER_REQUEST_WINDOW_SECONDS a positive integer; requests fail closed",
      );
    }
    return { ceiling, windowMs: windowSeconds * 1000 };
  }

  /** The current request window: its start and how many requests
   * it has admitted. A window that has run out (or a clock that
   * moved backwards past its start) reads as a fresh, empty one. */
  private requestWindow(windowMs: number, now: number): { start: number; count: number } {
    if (this.capWindow === null) {
      const rawStart = this.meta("request_window_start_ms");
      const count = Number(this.meta("request_window_count") ?? "0");
      this.capWindow = {
        start: rawStart === null ? Number.NaN : Number(rawStart),
        count: Number.isFinite(count) ? count : 0,
        dirty: false,
      };
    }
    const { start, count } = this.capWindow;
    if (!Number.isFinite(start) || now < start || now - start >= windowMs) {
      return { start: now, count: 0 };
    }
    return { start, count };
  }

  /** Admit one request against the cap, or refuse it with a
   * retryable 429 until the window resets. A refused request does
   * not use up the window. Fenced sources still enforce the cap but
   * leave the snapshot's window unchanged. */
  private admitRequest(cap: { ceiling: number; windowMs: number }, persist = true) {
    const now = Date.now();
    const current = this.requestWindow(cap.windowMs, now);
    if (current.count >= cap.ceiling) {
      const retryAfterSeconds = Math.max(1, Math.ceil((current.start + cap.windowMs - now) / 1000));
      throw new RetryableRefusal(
        429,
        "request_cap_exceeded",
        `request cap reached: ${cap.ceiling} requests per ${cap.windowMs / 1000} s; retry after ${retryAfterSeconds} s`,
        retryAfterSeconds,
      );
    }
    if (persist) {
      this.capWindow = { start: current.start, count: current.count + 1, dirty: true };
      this.scheduleRequestFlush();
    }
  }

  /** Count one tenant request; the write follows within
   * REQUEST_FLUSH_MS, off the request's own response path. */
  private countRequest() {
    this.pendingRequests++;
    this.scheduleRequestFlush();
  }

  private scheduleRequestFlush() {
    if (this.requestFlush !== null) return;
    this.requestFlush = setTimeout(() => {
      this.requestFlush = null;
      this.flushRequests();
    }, REQUEST_FLUSH_MS);
    (this.requestFlush as { unref?: () => void }).unref?.();
  }

  /** Write the pending request count. A source that has since been
   * fenced keeps its snapshot as exported: the few requests counted
   * just before the freeze are dropped rather than written into it. */
  private flushRequests() {
    const window = this.capWindow?.dirty ? this.capWindow : null;
    if (this.pendingRequests === 0 && window === null) return;
    const n = this.pendingRequests;
    this.pendingRequests = 0;
    if (window !== null) window.dirty = false;
    if (this.sourceFence() !== null) return;
    if (window !== null) {
      this.setMeta("request_window_start_ms", String(window.start));
      this.setMeta("request_window_count", String(window.count));
    }
    if (n === 0) return;
    this.state.storage.sql.exec(
      "INSERT INTO meta (key, value) VALUES ('requests', ?) ON CONFLICT(key) DO UPDATE SET value = CAST(value AS INTEGER) + CAST(excluded.value AS INTEGER)",
      String(n),
    );
  }

  private setMeta(key: string, value: string) {
    this.state.storage.sql.exec(
      "INSERT INTO meta (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
      key,
      value,
    );
  }

  /** Usage accounting, derived from the tables on every read so
   * the numbers can never drift from the data they describe.
   * blob_bytes counts bytes referenced by THIS user (a deduped
   * blob referenced by two users counts toward both — the
   * reference is what each user's storage pays for). */
  private usage() {
    this.flushRequests();
    const meter = readUsageMeter(this.state.storage.sql);
    if (meter !== null) {
      return {
        requests: Number(this.meta("requests") ?? "0"),
        kv_count: meter.kvCount,
        kv_bytes: meter.kvBytes,
        blob_count: meter.blobCount,
        blob_bytes: meter.blobBytes,
        bridge_bytes: meter.bridgeBytes,
        storage_bytes: meter.kvBytes + meter.blobBytes + meter.bridgeBytes,
      };
    }
    return this.recountUsage();
  }

  /** Usage summed from every row: what the trigger-kept meter must
   * always equal, and the fallback when the meter is missing. */
  private recountUsage() {
    this.flushRequests();
    const sql = this.state.storage.sql;
    // LENGTH on TEXT counts characters; casting to BLOB counts the
    // UTF-8 bytes the ceiling is defined in (#11349).
    const kv = sql
      .exec("SELECT COUNT(*) AS n, COALESCE(SUM(LENGTH(CAST(value AS BLOB))), 0) AS bytes FROM kv")
      .toArray()[0];
    const blobs = sql.exec("SELECT COUNT(*) AS n, COALESCE(SUM(size), 0) AS bytes FROM blobs").toArray()[0];
    const kvBytes = Number(kv.bytes);
    const blobBytes = Number(blobs.bytes);
    // Bridge event bytes are this user's storage like any other:
    // they count toward the same ceiling.
    const bridgeBytes = this.bridgeStore().storedBytes();
    return {
      requests: Number(this.meta("requests") ?? "0"),
      kv_count: Number(kv.n),
      kv_bytes: kvBytes,
      blob_count: Number(blobs.n),
      blob_bytes: blobBytes,
      bridge_bytes: bridgeBytes,
      storage_bytes: kvBytes + blobBytes + bridgeBytes,
    };
  }

  /** The #5868 ladder step last persisted for this store. */
  private persistedStep(): LadderStep {
    const raw = this.meta("budget_step");
    return isLadderStep(raw) ? raw : "normal";
  }

  private persistStep(step: LadderStep) {
    // Read-only budget inspection must not rewrite snapshot continuity
    // after a source freeze (including after the source is sealed).
    if (this.sourceFence() === null && this.meta("budget_step") !== step) this.setMeta("budget_step", step);
  }

  /** The current ladder step over stored bytes, with hysteresis
   * against the persisted step; persists the result. */
  private budget(): { step: LadderStep; used: number; ceiling: number | null } {
    const ceiling = this.ceilingBytes();
    const used = this.usage().storage_bytes;
    const step = ladderStep(used, ceiling, this.persistedStep());
    this.persistStep(step);
    return { step, used, ceiling };
  }

  /** Usage for both metered planes; D1 is unconfigured until the
   * event log is switched there after a verified rehome. */
  private async planeUsage(): Promise<TwoPlaneUsage> {
    const log = this.eventLog();
    const store = this.meta("binding_id") ?? "";
    let d1Used = 0;
    let d1Ceiling: number | null = null;
    if (log.residency === "d1") {
      try {
        d1Used = await log.store.storedBytes();
      } catch {
        throw tenantDbUnavailable();
      }
      d1Ceiling = this.d1CeilingBytes();
    }
    const d1Previous = this.meta("d1_budget_step");
    return {
      do: {
        used: this.usage().storage_bytes,
        ceiling: this.ceilingBytes(),
        previous: this.persistedStep(),
        store,
        backend: STORE_BACKEND,
      },
      d1: {
        used: d1Used,
        ceiling: d1Ceiling,
        previous: isLadderStep(d1Previous) ? d1Previous : "normal",
        store,
        backend: "d1",
      },
    };
  }

  private persistPlaneSteps(steps: Record<Plane, LadderStep>) {
    this.persistStep(steps.do);
    if (this.eventLogResidency() === "d1" && this.sourceFence() === null && this.meta("d1_budget_step") !== steps.d1) {
      this.setMeta("d1_budget_step", steps.d1);
    }
  }

  /** The tenant's current state is the worse of the DO and D1 planes. */
  private async tenantBudget() {
    const planes = await this.planeUsage();
    const decision = twoPlaneStep(planes);
    this.persistPlaneSteps(decision.planes);
    return {
      step: decision.step,
      planes: {
        do: { used: planes.do.used, ceiling: planes.do.ceiling, step: decision.planes.do },
        d1: { used: planes.d1.used, ceiling: planes.d1.ceiling, step: decision.planes.d1 },
      },
    };
  }

  /** Admit a write against the tenant-wide ladder. Only the target
   * plane can hit its hard ceiling, while either plane can shed work
   * at its threshold. Reclaim and journal append stay available until
   * their target reaches its hard ceiling; reads and export bypass it. */
  private async admitTenantWrite(op: OpClass, deltaBytes: number, target: Plane) {
    this.assertNotFenced();
    const planes = await this.planeUsage();
    const previous = twoPlaneStep(planes);
    const decision = admitTwoPlane({
      op: deltaBytes > 0 ? op : "reclaim",
      delta: deltaBytes,
      target,
      planes,
    });
    this.persistPlaneSteps(previous.planes);
    if (!decision.ok) throw admissionRefusal(decision.refusal);
  }

  private async admitWrite(op: OpClass, deltaBytes: number) {
    return this.admitTenantWrite(op, deltaBytes, "do");
  }

  /** The D1 plane's ceiling (#15538): TENANT_D1_CEILING_BYTES, or
   * Cloudflare's fixed per-database cap. A malformed value fails
   * closed, like the storage ceiling. */
  private d1CeilingBytes(): number {
    const raw = this.env.TENANT_D1_CEILING_BYTES;
    if (raw === undefined || raw === "") return D1_DATABASE_CAP_BYTES;
    const n = Number(raw);
    if (!Number.isInteger(n) || n < 0) {
      throw new FailClosed(
        500,
        "ceiling_misconfigured",
        "TENANT_D1_CEILING_BYTES is not a non-negative integer; writes fail closed",
      );
    }
    return n;
  }

  /** Admit a signed journal append to the event log of record. While
   * the log lives here this is `admitWrite`. Once it lives in the
   * tenant's D1 (#15538) the append lands on the D1 plane, so its
   * hard limit is D1's, and the ladder steps of both planes are
   * metered and persisted (`admitTwoPlane`, #19239). */
  private async admitEventLogWrite(deltaBytes: number): Promise<void> {
    const log = this.eventLog();
    return this.admitTenantWrite("journal_append", deltaBytes, log.residency);
  }

  /** A hard-ceiling refusal raised before a write's size is known: a
   * bounded body read ran past `headroom` bytes. */
  private headroomRefusal(headroom: number, requested: number): ContractRefusal {
    const ceiling = this.ceilingBytes() ?? headroom;
    const used = this.usage().storage_bytes;
    return new ContractRefusal(
      "ceiling_exceeded",
      `storage ceiling exceeded: value is larger than the ${headroom} bytes of headroom; reads and export remain available`,
      hardLimitRefusal({
        op: "write",
        used,
        ceiling,
        requested,
        step: ladderStep(used, ceiling, this.persistedStep()),
        store: this.meta("binding_id") ?? "",
        backend: STORE_BACKEND,
      }),
    );
  }

  /** #5863 §2.4 head. The object is the unit's single writer (#5867
   * §4: one write authority), so its commit counter cannot fork and
   * the watermark it serves at is its head. */
  private head(): StoreHead {
    const raw = Number(this.meta("store_seq") ?? "0");
    const seq = Number.isSafeInteger(raw) && raw >= 0 ? raw : 0;
    return { seq, timestamp: this.meta("store_seq_at"), watermark: seq };
  }

  /** Advance the head after a committed mutation; returns the new
   * watermark (what a read-your-writes read asks for). */
  private commit(): number {
    const next = this.head().seq + 1;
    this.setMeta("store_seq", String(next));
    this.setMeta("store_seq_at", new Date().toISOString());
    return next;
  }

  /** #5863 §4.1 limits this store declares. */
  private declaredLimits(): DeclaredLimits {
    return {
      max_stored_bytes: this.ceilingBytes(),
      max_entry_bytes: requestBodyLimit(this.env.USER_CEILING_BYTES),
      max_appends_per_second: null,
      // The object never trims its journal, so the #5869 §2.2 floor
      // is honoured.
      retention_floor_days: RETENTION_FLOOR_DAYS,
    };
  }

  /** The #5867 backend manifest for this unit, recorded in meta the
   * first time the object serves (an object bound before #15483
   * records generation 1 from cutover 0: it has lived here since its
   * first entry). A record that is malformed, names another unit, or
   * places the unit on another backend fails closed (§2.4). */
  private manifest(bindingId: string): BackendManifest {
    const raw = this.meta("backend_manifest");
    if (raw === null) {
      const created = createManifest({ unit: bindingId, backend: STORE_BACKEND, recordedAt: new Date().toISOString() });
      this.setMeta("backend_manifest", JSON.stringify(created));
      return created;
    }
    let parsed: unknown = null;
    try {
      parsed = JSON.parse(raw);
    } catch {
      parsed = null;
    }
    const checked = validateManifest(parsed, bindingId);
    if (!checked.ok) {
      throw new ContractRefusal(
        "placement_unknown",
        "the store's backend manifest is invalid; failing closed",
        checked.refusal,
      );
    }
    if (checked.value.backend !== STORE_BACKEND) {
      throw new ContractRefusal(
        "placement_unknown",
        `the backend manifest places this unit on ${checked.value.backend}; this store does not serve it`,
        unavailable("placement_unknown", "unit is placed on another backend", { generation: checked.value.generation }),
      );
    }
    return checked.value;
  }

  /** The persisted migration fence (#3404); null when none stands. */
  private sourceFence(): SourceFence | null {
    return readFence(this.meta("migration_fence"));
  }

  /** Refuse a mutation while a migration fence stands. The refusal is
   * retryable: after the switch the route reaches the target, and
   * after an abort the source reopens. */
  private assertNotFenced(): void {
    const fence = this.sourceFence();
    if (fence === null) return;
    throw new RetryableRefusal(
      503,
      fence.state === "sealed" ? "source_sealed" : "source_frozen",
      fence.state === "sealed"
        ? "this store moved in a migration; retry so the route reaches its new home"
        : "this store is frozen for a migration; reads and export remain available",
      FENCE_RETRY_AFTER_SECONDS,
    );
  }

  /** The tenant's D1 blob-reference record (#15538), or null when no
   * tenant database is bound. A failure to reach it, now or when the
   * schema is first ensured, refuses the request (503, retryable)
   * before any serving-index change. */
  private async tenantBlobRefs(): Promise<D1BlobRefStore | null> {
    const db = this.env.TENANT_DB;
    if (!db) return null;
    if (this.tenantRefs === null) {
      const store = new D1BlobRefStore(db);
      this.tenantRefs = store.ensureSchema().then(() => store);
      // A failed bootstrap is retried on the next request.
      this.tenantRefs.catch(() => {
        this.tenantRefs = null;
      });
    }
    try {
      return await this.tenantRefs;
    } catch {
      throw tenantDbUnavailable();
    }
  }

  /** The commit point of a mutation: check the fence, then count the
   * mutation. Call it with no await between it and the write, so a
   * freeze cannot land between the check and the commit. */
  /** Holder sync (#29536 slices 3 and 4): admit this binding for a
   * page of the plaintext hashes it references, then retry every
   * release that failed on delete. Idempotent, so the backfill driver
   * and reconcile can call it as often as they like. Only the internal
   * caller reaches it: the front door strips HDR_BLOB_HOLDER. */
  private async syncBlobHolders(
    req: Request,
    url: URL,
    bindingId: string,
    jurisdiction: Jurisdiction,
    clientSideEncryption: boolean,
  ): Promise<Record<string, unknown>> {
    if (req.headers.get(HDR_BLOB_HOLDER) !== "1") {
      throw new FailClosed(404, "not_found", "no such route");
    }
    if (this.env.BLOB_HOLDERS === undefined) {
      throw new FailClosed(503, "blob_holder_unavailable", "no blob holder namespace is bound");
    }
    if (clientSideEncryption) return { admitted: 0, released: 0, next: null, client_side_encryption: true };
    const after = url.searchParams.get("after") ?? "";
    if (after !== "" && !/^[0-9a-f]{64}$/.test(after)) {
      throw new FailClosed(400, "invalid_cursor", "after must be a 64-character lowercase hex hash");
    }
    const rawLimit = url.searchParams.get("limit");
    const limit = rawLimit === null ? HOLDER_SYNC_PAGE : Number(rawLimit);
    if (!Number.isSafeInteger(limit) || limit < 1 || limit > HOLDER_SYNC_PAGE) {
      throw new FailClosed(400, "invalid_limit", `limit must be an integer from 1 to ${HOLDER_SYNC_PAGE}`);
    }
    const hashes = this.state.storage.sql
      .exec("SELECT hash FROM blobs WHERE hash > ? ORDER BY hash LIMIT ?", after, limit)
      .toArray()
      .map((r) => String(r.hash));
    for (const hash of hashes) await this.blobHolderCall(jurisdiction, hash, bindingId, "admit");
    let released = 0;
    const pending = this.state.storage.sql
      .exec("SELECT key FROM meta WHERE key LIKE ? ORDER BY key", `${HOLDER_RELEASE_PENDING}%`)
      .toArray()
      .map((r) => String(r.key));
    for (const key of pending) {
      const hash = key.slice(HOLDER_RELEASE_PENDING.length);
      // A hash referenced again since the failed delete keeps its holder row.
      const held = this.state.storage.sql.exec("SELECT hash FROM blobs WHERE hash = ?", hash).toArray().length > 0;
      if (!held) await this.blobHolderCall(jurisdiction, hash, bindingId, "release");
      this.state.storage.sql.exec("DELETE FROM meta WHERE key = ?", key);
      released += held ? 0 : 1;
    }
    return {
      admitted: hashes.length,
      released,
      next: hashes.length === limit ? hashes[hashes.length - 1] : null,
      client_side_encryption: false,
    };
  }

  /** One call to the hash's BlobHolderDO shard (#29536). Null when
   * no holder namespace is bound. Any failure is a FailClosed 503, so
   * an upload never references bytes without a holder row. */
  private async blobHolderCall(
    jurisdiction: Jurisdiction,
    hash: string,
    bindingId: string,
    route: "admit" | "release",
  ): Promise<{ action?: string } | null> {
    const ns = this.env.BLOB_HOLDERS;
    if (ns === undefined) return null;
    const unavailable = () =>
      new FailClosed(
        503,
        "blob_holder_unavailable",
        `the blob holder ledger could not ${route} this blob; retry later`,
      );
    let res: Response;
    try {
      res = await blobHolderStub(ns, jurisdiction, hash.slice(0, 2)).fetch(
        new Request(`https://hosted.internal${BLOB_HOLDER_PATH}${route}`, {
          method: "POST",
          headers: { "content-type": "application/json", [HDR_BLOB_HOLDER]: "1" },
          body: JSON.stringify({ hash, binding: bindingId }),
        }),
      );
    } catch {
      throw unavailable();
    }
    if (!res.ok) throw unavailable();
    return (await res.json()) as { action?: string };
  }

  private commitPoint(): void {
    this.assertNotFenced();
    this.state.storage.sql.exec(
      "INSERT INTO meta (key, value) VALUES ('mutation_seq', '1') ON CONFLICT(key) DO UPDATE SET value = CAST(value AS INTEGER) + 1",
    );
  }

  private mutationSeq(): number {
    return Number(this.meta("mutation_seq") ?? "0");
  }

  /** The staged-target record (#3404 slice 3); null when this object
   * is not a staged migration target. */
  private stagedTarget(): StagedTarget | null {
    return readStagedTarget(this.meta("migration_target"));
  }

  /** Refuse every client route while this object is a staged target. */
  private assertServing(): void {
    if (this.stagedTarget() !== null) {
      throw new RetryableRefusal(
        503,
        "target_not_serving",
        "this store is being moved here and serves once the move completes",
        FENCE_RETRY_AFTER_SECONDS,
      );
    }
    const databaseId = this.env.TENANT_DB_ID;
    if (databaseId === undefined) return;
    let activated: unknown = null;
    try {
      activated = JSON.parse(this.meta("migration_activated") ?? "null");
    } catch {
      // Treat unreadable readiness state like absent proof.
    }
    const record = activated as {
      tenant_database_id?: unknown;
      digest?: unknown;
      migration_id?: unknown;
      routing_epoch?: unknown;
    } | null;
    if (
      record === null ||
      record.tenant_database_id !== databaseId ||
      typeof record.migration_id !== "string" ||
      !/^[A-Za-z0-9._:-]{1,128}$/.test(record.migration_id) ||
      typeof record.routing_epoch !== "number" ||
      !Number.isSafeInteger(record.routing_epoch) ||
      record.routing_epoch < 1 ||
      typeof record.digest !== "string" ||
      !/^[0-9a-f]{64}$/.test(record.digest)
    ) {
      throw new RetryableRefusal(
        503,
        "tenant_worker_not_activated",
        "this tenant Worker has no verified state-transfer activation for its bound D1 database",
        FENCE_RETRY_AFTER_SECONDS,
      );
    }
  }

  /** Import a source snapshot into this fresh object and stage it
   * (#3404 slice 3). The digest is checked against the body and again
   * against what was written; any failure leaves the object empty. */
  private async importSnapshot(
    req: Request,
    identity: { bindingId: string; clientSideEncryption: boolean },
  ): Promise<Response> {
    const text = await readTextUpTo(req, MAX_SNAPSHOT_BYTES);
    if (text === null) throw bodyTooLarge(MAX_SNAPSHOT_BYTES);
    let body: unknown;
    try {
      body = JSON.parse(text);
    } catch {
      throw new FailClosed(400, "invalid_body", "a snapshot is JSON");
    }
    const snap = parseSnapshot(body);
    if (snap.binding_id !== identity.bindingId || snap.client_side_encryption !== identity.clientSideEncryption) {
      throw new FailClosed(
        409,
        "identity_mismatch",
        "the snapshot belongs to a different binding or encryption choice",
      );
    }
    if (snap.schema_version !== SCHEMA_VERSION) {
      throw new FailClosed(409, "schema_mismatch", "the snapshot was taken at another schema version");
    }
    const claimed = await snapshotDigest(
      snap.binding_id,
      snap.client_side_encryption,
      snap.schema_version,
      snap.tables,
      snap.continuity,
    );
    if (claimed !== snap.digest) {
      throw new FailClosed(422, "snapshot_digest_mismatch", "the snapshot does not match its digest");
    }
    // From here to the staged record nothing awaits, so no other
    // request sees a half-imported object.
    const sql = this.state.storage.sql;
    const staged = this.stagedTarget();
    if (staged !== null) {
      if (staged.migration_id === snap.migration_id && staged.digest === snap.digest) {
        return json({ staged, idempotent: true });
      }
      throw new FailClosed(409, "target_staged_other", "this object is staged for a different migration");
    }
    if (this.sourceFence() !== null) {
      throw new FailClosed(409, "target_is_fenced_source", "a fenced source cannot be a migration target");
    }
    if (!migratedTablesEmpty(sql) || !migrationContinuityEmpty(sql)) {
      throw new FailClosed(
        409,
        "target_not_empty",
        "a migration target must start without user data or continuity state",
      );
    }
    const record: StagedTarget = {
      v: 1,
      migration_id: snap.migration_id,
      routing_epoch: snap.routing_epoch,
      digest: snap.digest,
      watermark: snap.watermark,
    };
    try {
      writeMigratedTables(sql, snap.tables);
      writeMigrationContinuity(sql, snap.continuity ?? {});
    } catch (error) {
      clearMigratedTables(sql);
      clearMigrationContinuity(sql);
      throw new FailClosed(422, "snapshot_unwritable", `the snapshot could not be written: ${String(error)}`);
    }
    this.setMeta("migration_target", JSON.stringify(record));
    const written = await snapshotDigest(
      identity.bindingId,
      identity.clientSideEncryption,
      SCHEMA_VERSION,
      readMigratedTables(sql),
      readMigrationContinuity(sql),
    );
    if (written !== snap.digest) {
      clearMigratedTables(sql);
      clearMigrationContinuity(sql);
      sql.exec("DELETE FROM meta WHERE key = 'migration_target'");
      throw new FailClosed(500, "snapshot_verify_failed", "the imported data does not match the snapshot digest");
    }
    return json({ staged: record, idempotent: false });
  }

  /** #15538: copy this object's event log and blob references into
   * the tenant's bound D1 database and verify both. The event log is
   * replayed (every event signature-checked again, snapshot then
   * delta) and compared; the blob references are copied and compared.
   * Nothing here writes to this object or flips anything: the report
   * this returns is what the platform hands TenantOpsDO's flip, and
   * the DO keeps its tables until the drain. Run again after a success,
   * it confirms the earlier copy instead of refusing the non-empty
   * target. */
  private async rehomeToTenantD1(): Promise<{
    events: { snapshot: number; delta: number; authors: number; already_rehomed: boolean };
    blobs: { recorded: number; present: number };
  }> {
    const db = this.env.TENANT_DB;
    if (!db) {
      throw new FailClosed(
        503,
        "tenant_db_unbound",
        "no tenant D1 database is bound to this object; nothing was rehomed",
      );
    }
    const source = this.bridgeStore();
    const target = new D1BridgeStore(db, this.bridgeLimits());
    try {
      await target.ensureSchema();
      let events: { snapshot: number; delta: number; authors: number; already_rehomed: boolean };
      try {
        const rehomed = await rehomeEventLog(source, target, Date.now());
        events = { snapshot: rehomed.snapshot, delta: rehomed.delta, authors: rehomed.authors, already_rehomed: false };
      } catch (e) {
        if (!(e instanceof RehomeError) || e.code !== "rehome_target_not_empty") throw e;
        const authors = await verifyRehomed(source, target);
        // An earlier run may have stopped between verify and adoption.
        await adoptLogOffsets(source, target);
        events = { snapshot: 0, delta: 0, authors, already_rehomed: true };
      }
      const record = await this.tenantBlobRefs();
      if (record === null) throw tenantDbUnavailable();
      const index: BlobRef[] = this.state.storage.sql
        .exec("SELECT hash, size, owner, created_at FROM blobs ORDER BY hash")
        .toArray()
        .map((r) => ({
          hash: String(r.hash),
          size: Number(r.size),
          owner: String(r.owner),
          created_at: String(r.created_at),
        }));
      const blobs = await rehomeBlobRefs(index, record);
      return { events, blobs };
    } catch (e) {
      if (e instanceof RehomeError || e instanceof BlobRefRehomeError) throw new FailClosed(409, e.code, e.message);
      if (e instanceof FailClosed) throw e;
      throw tenantDbUnavailable();
    }
  }

  /** #15538: start serving this object's event log from the tenant's
   * D1 database. The D1 copy is verified against this object's log
   * while no other request can run, and the switch is recorded in the
   * same block, so no event lands in the old log after the check: one
   * write path, never both. Run after rehome-d1; a log that moved on
   * since then refuses with 409 and the rehome runs again. The tables
   * here stay until the drain. */
  private async serveEventLogFromD1(): Promise<{ residency: "d1"; authors: number; already_serving: boolean }> {
    if (this.eventLogResidency() === "d1") {
      return { residency: "d1", authors: (await this.eventLog().store.heads()).length, already_serving: true };
    }
    const db = this.env.TENANT_DB;
    if (!db) {
      throw new FailClosed(
        503,
        "tenant_db_unbound",
        "no tenant D1 database is bound to this object; the event log stays here",
      );
    }
    const source = this.bridgeStore();
    const target = new D1BridgeStore(db, this.bridgeLimits());
    return await this.state.blockConcurrencyWhile(async () => {
      let authors: number;
      try {
        await target.ensureSchema();
        authors = await verifyRehomed(source, target);
      } catch (e) {
        if (e instanceof RehomeError) throw new FailClosed(409, e.code, e.message);
        if (e instanceof FailClosed) throw e;
        throw tenantDbUnavailable();
      }
      this.setMeta("event_log_residency", "d1");
      return { residency: "d1" as const, authors, already_serving: false };
    });
  }

  /** The migration control routes (#3404 slices 1 and 3). Only the
   * migration principal reaches them; the front door strips its header. */
  private async migrationControl(
    req: Request,
    url: URL,
    identity: { bindingId: string; jurisdiction: string; clientSideEncryption: boolean },
  ): Promise<Response> {
    // Every migration step reads or freezes the state it exports, so
    // the request counter and cap window are written first (#29625
    // follow-up), and the window is read again afterwards in case the
    // step replaced it.
    this.flushRequests();
    this.capWindow = null;
    try {
      return await this.migrationStep(req, url, identity);
    } finally {
      this.capWindow = null;
    }
  }

  private async migrationStep(
    req: Request,
    url: URL,
    identity: { bindingId: string; jurisdiction: string; clientSideEncryption: boolean },
  ): Promise<Response> {
    if (req.headers.get(HDR_MIGRATION) !== "1") {
      throw new FailClosed(
        403,
        "migration_principal_required",
        "migration control is for the migration principal only",
      );
    }
    if (url.pathname === "/v1/migration/target" && req.method === "GET") {
      return json({ staged: this.stagedTarget(), activated: this.meta("migration_activated") });
    }
    if (url.pathname === "/v1/migration/import" && req.method === "POST") {
      return await this.importSnapshot(req, identity);
    }
    if (url.pathname === "/v1/migration/rehome-d1" && req.method === "POST") {
      if (this.eventLogResidency() === "d1") {
        throw new FailClosed(
          409,
          "event_log_serving_d1",
          "this event log is already served from the tenant D1 database; there is nothing to rehome",
        );
      }
      return json(await this.rehomeToTenantD1());
    }
    if (url.pathname === "/v1/migration/event-log/serve-d1" && req.method === "POST") {
      return json(await this.serveEventLogFromD1());
    }
    const status = () => {
      const fence = this.sourceFence();
      return {
        fence,
        epoch_floor: readEpochFloor(this.meta("fence_epoch_floor")),
        mutation_seq: this.mutationSeq(),
      };
    };
    if (url.pathname === "/v1/migration/fence" && req.method === "GET") return json(status());
    if (req.method !== "POST") throw new FailClosed(405, "method_not_allowed", "migration control takes POST");
    const text = await readTextUpTo(req, 4 * 1024);
    if (text === null) throw bodyTooLarge(4 * 1024);
    let body: unknown;
    try {
      body = JSON.parse(text);
    } catch {
      throw new FailClosed(400, "invalid_body", "migration control bodies are JSON");
    }
    const request = parseFenceRequest(body);
    const current = this.sourceFence();
    const floor = readEpochFloor(this.meta("fence_epoch_floor"));
    const setMeta = (key: string, value: string) =>
      this.state.storage.sql.exec(
        "INSERT INTO meta (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        key,
        value,
      );
    if (url.pathname === "/v1/migration/freeze") {
      // The DO runs this route to completion with no await before the
      // writes below, so no mutation interleaves: the watermark is the
      // last committed mutation, and none can commit after it.
      const { fence, changed } = planFreeze(current, floor, request, this.mutationSeq(), Date.now());
      if (changed) {
        setMeta("migration_fence", JSON.stringify(fence));
        setMeta("fence_epoch_floor", String(Math.max(floor, fence.routing_epoch)));
        this.closeBridgeSockets("source_frozen", "this store is frozen for a migration; reconnect later");
      }
      return json({ acknowledged: true, ...status() });
    }
    if (url.pathname === "/v1/migration/unfreeze") {
      const nextFloor = planUnfreeze(current, request);
      this.state.storage.sql.exec("DELETE FROM meta WHERE key = 'migration_fence'");
      setMeta("fence_epoch_floor", String(Math.max(floor, nextFloor)));
      return json(status());
    }
    if (url.pathname === "/v1/migration/snapshot") {
      // Export waits for the freeze acknowledgement: only a fence for
      // this migration, at this epoch, makes the snapshot final.
      if (
        current === null ||
        current.migration_id !== request.migrationId ||
        current.routing_epoch !== request.routingEpoch
      ) {
        throw new FailClosed(
          409,
          "freeze_not_acknowledged",
          "the source is not frozen for this migration at this epoch",
        );
      }
      if (this.mutationSeq() !== current.watermark) {
        throw new FailClosed(500, "fence_breached", "a mutation committed after the freeze; failing closed");
      }
      const tables = readMigratedTables(this.state.storage.sql);
      const continuity = readMigrationContinuity(this.state.storage.sql);
      const snapshot: MigrationSnapshot = {
        v: 1,
        migration_id: request.migrationId,
        routing_epoch: request.routingEpoch,
        binding_id: identity.bindingId,
        client_side_encryption: identity.clientSideEncryption,
        schema_version: SCHEMA_VERSION,
        watermark: current.watermark,
        tables,
        ...(Object.keys(continuity).length === 0 ? {} : { continuity }),
        digest: await snapshotDigest(
          identity.bindingId,
          identity.clientSideEncryption,
          SCHEMA_VERSION,
          tables,
          continuity,
        ),
      };
      return json(snapshot);
    }
    if (url.pathname === "/v1/migration/activate") {
      const staged = this.stagedTarget();
      if (staged === null) {
        const done = this.meta("migration_activated");
        if (done !== null && (JSON.parse(done) as { migration_id?: string }).migration_id === request.migrationId) {
          const activated = JSON.parse(done) as { tenant_database_id?: string };
          if (this.env.TENANT_DB_ID !== undefined && activated.tenant_database_id !== this.env.TENANT_DB_ID) {
            throw new FailClosed(
              409,
              "tenant_database_proof_mismatch",
              "activation proof does not name this tenant Worker's bound D1 database",
            );
          }
          return json({ activated, idempotent: true });
        }
        throw new FailClosed(409, "not_staged", "this object is not a staged migration target");
      }
      if (staged.migration_id !== request.migrationId) {
        throw new FailClosed(409, "target_staged_other", "this object is staged for a different migration");
      }
      if (request.routingEpoch <= staged.routing_epoch) {
        throw new FailClosed(409, "stale_epoch", "activation needs the switch epoch, newer than the import");
      }
      const tenantDatabaseId = (body as { tenant_database_id?: unknown } | null)?.tenant_database_id;
      if (
        this.env.TENANT_DB_ID !== undefined &&
        (typeof tenantDatabaseId !== "string" || tenantDatabaseId !== this.env.TENANT_DB_ID)
      ) {
        throw new FailClosed(
          409,
          "tenant_database_proof_mismatch",
          "activation proof does not name this tenant Worker's bound D1 database",
        );
      }
      // Blob bytes are copied by the coordinator; the target serves
      // only once every reference it holds can be read here.
      const bucket = blobsBindingFor(this.env, identity.jurisdiction as Jurisdiction);
      // Each reference is read back and checked against its hash
      // and size, not just its key (#5523): a key that exists with
      // the wrong bytes must not activate.
      const refs = this.state.storage.sql
        .exec("SELECT hash, size FROM blobs ORDER BY hash")
        .toArray()
        .map((r) => ({ hash: String(r.hash), size: Number(r.size) }));
      let missing = 0;
      let corrupt = 0;
      for (const ref of refs) {
        const key = blobObjectKey(identity.bindingId, ref.hash, identity.clientSideEncryption);
        const check = await checkStoredBlob(bucket, key, ref.hash, ref.size);
        if (!check.ok && check.problem === "missing") missing++;
        if (!check.ok && check.problem === "corrupt") corrupt++;
      }
      if (missing > 0) {
        throw new FailClosed(
          409,
          "target_blobs_missing",
          `${missing} referenced blobs are not in this jurisdiction's bucket yet`,
        );
      }
      if (corrupt > 0) {
        throw new FailClosed(
          409,
          "target_blobs_unverified",
          `${corrupt} referenced blobs in this jurisdiction's bucket do not match their hash or size`,
        );
      }
      const now = await snapshotDigest(
        identity.bindingId,
        identity.clientSideEncryption,
        SCHEMA_VERSION,
        readMigratedTables(this.state.storage.sql),
        readMigrationContinuity(this.state.storage.sql),
      );
      if (now !== staged.digest) {
        throw new FailClosed(500, "staged_target_changed", "the staged data changed before activation; failing closed");
      }
      const activated = {
        migration_id: staged.migration_id,
        routing_epoch: request.routingEpoch,
        digest: staged.digest,
        ...(this.env.TENANT_DB_ID === undefined ? {} : { tenant_database_id: this.env.TENANT_DB_ID }),
      };
      setMeta("migration_activated", JSON.stringify(activated));
      this.state.storage.sql.exec("DELETE FROM meta WHERE key = 'migration_target'");
      return json({ activated, idempotent: false });
    }
    if (url.pathname === "/v1/migration/discard") {
      const staged = this.stagedTarget();
      // A newer migration may also clear an import a stale coordinator
      // left behind for an older epoch.
      if (
        staged === null ||
        (staged.migration_id !== request.migrationId && staged.routing_epoch >= request.routingEpoch)
      ) {
        throw new FailClosed(409, "not_staged", "this object is not staged for this migration");
      }
      clearMigratedTables(this.state.storage.sql);
      clearMigrationContinuity(this.state.storage.sql);
      this.state.storage.sql.exec("DELETE FROM meta WHERE key = 'migration_target'");
      return json({ discarded: staged.migration_id });
    }
    if (url.pathname === "/v1/migration/seal") {
      const { fence, changed } = planSeal(current, request);
      if (changed) {
        setMeta("migration_fence", JSON.stringify(fence));
        setMeta("fence_epoch_floor", String(Math.max(floor, fence.routing_epoch)));
      }
      return json(status());
    }
    throw new FailClosed(404, "not_found", "no such migration control route");
  }

  /** End every live bridge session with a named error frame. */
  private closeBridgeSockets(code: string, message: string): void {
    for (const ws of this.state.getWebSockets?.() ?? []) {
      try {
        ws.send(sessionErrorFrame(code, message));
      } catch {
        // The socket may already be gone; closing below is enough.
      }
      this.endBridgeSocket(ws);
      closeQuietly(ws, 1013, code);
    }
  }

  /** The largest value (bytes) a KV PUT over `priorBytes` of existing
   * data can carry and still fit under the ceiling; null = no ceiling. */
  private kvHeadroom(priorBytes: number): number | null {
    const ceiling = this.ceilingBytes();
    if (ceiling === null) return null;
    return ceiling - this.usage().storage_bytes + priorBytes;
  }

  /** The bridge store over this object's database, with the
   * configured waiting-pool bounds. */
  private bridgeStore(): BridgeStore {
    return new BridgeStore(this.state.storage.sql, this.bridgeLimits());
  }

  /** Where this object's event log of record lives (#15538): "do"
   * until the migration principal switches it to the tenant's D1
   * after a verified rehome. One write path at a time, never both. */
  private eventLogResidency(): "do" | "d1" {
    return this.meta("event_log_residency") === "d1" ? "d1" : "do";
  }

  /** The event log of record: this object's own store, or the
   * tenant's D1 store once the log was switched there. Session nonces
   * and resume tokens stay in this object either way. A D1-resident
   * log with no binding fails closed rather than serving the stale
   * copy this object still holds until the drain. */
  private eventLog(): { residency: "do"; store: BridgeStore } | { residency: "d1"; store: D1BridgeStore } {
    if (this.eventLogResidency() === "do") return { residency: "do", store: this.bridgeStore() };
    const db = this.env.TENANT_DB;
    if (!db) {
      throw new FailClosed(
        503,
        "tenant_db_unbound",
        "this event log lives in the tenant D1 database, which is not bound to this object",
      );
    }
    return { residency: "d1", store: new D1BridgeStore(db, this.bridgeLimits()) };
  }

  private syncCoord(bindingId: string): SyncCoord {
    return new SyncCoord(this.state.storage.sql, bindingId);
  }

  /** Bridge waiting-pool bounds from the environment; a malformed
   * value fails closed, like the storage ceiling. */
  private bridgeLimits(): WaitingLimits {
    const parse = (raw: string | undefined, fallback: number, name: string): number => {
      if (raw === undefined || raw === "") return fallback;
      const n = Number(raw);
      if (!Number.isInteger(n) || n < 0) {
        throw new FailClosed(
          500,
          "bridge_limits_misconfigured",
          `${name} is not a non-negative integer; bridge writes fail closed`,
        );
      }
      return n;
    };
    return {
      perAuthor: parse(
        this.env.BRIDGE_WAITING_PER_AUTHOR,
        DEFAULT_WAITING_LIMITS.perAuthor,
        "BRIDGE_WAITING_PER_AUTHOR",
      ),
      total: parse(this.env.BRIDGE_WAITING_TOTAL, DEFAULT_WAITING_LIMITS.total, "BRIDGE_WAITING_TOTAL"),
      maxAgeMs: parse(this.env.BRIDGE_WAITING_MAX_AGE_MS, DEFAULT_WAITING_LIMITS.maxAgeMs, "BRIDGE_WAITING_MAX_AGE_MS"),
    };
  }

  /** The bound ID key from the routing context. Bridge routes fail
   * closed without one: there is no key to authenticate against. */
  private requireIroh(req: Request): string {
    const raw = req.headers.get(HDR_IROH);
    if (raw === null || !/^[0-9a-f]{64}$/.test(raw)) {
      throw new FailClosed(
        503,
        "id_key_unavailable",
        "the binding record names no ID key for this user; bridge routes fail closed",
      );
    }
    return raw;
  }

  /** Verifies an HTTPS bridge leg's ID-key proof (bridge-auth.ts):
   * the nonce and signature travel as headers, the body is the
   * exact request body. Returns the store to act on. */
  private async bridgeProof(
    req: Request,
    bindingId: string,
    irohHex: string,
    context: AuthContext,
    body: Uint8Array,
  ): Promise<VerifiedBridgePeer> {
    const nonce = req.headers.get("x-id-nonce");
    const signature = req.headers.get("x-id-proof");
    if (!nonce || !signature) {
      throw new FailClosed(401, "bridge_proof_required", "bridge calls carry an x-id-nonce and x-id-proof header");
    }
    const store = this.bridgeStore();
    const peer = await verifyProof(store, {
      bindingId,
      irohHex,
      context,
      body,
      nonce,
      signatureHex: signature,
      nowMs: Date.now(),
    });
    if (!peer) {
      throw new FailClosed(403, "bridge_proof_invalid", "the ID-key proof did not verify");
    }
    if (context !== "b02-snapshot" && store.metaGet("bridge:b02:revocations:v1") !== null) {
      new BridgeRevocationRegistry(store).check(irohHex, [], Date.now(), bindingId);
    }
    return peer;
  }

  /** A client that will sign another bridge leg asks, with
   * `x-id-want-nonce: 1`, for that leg's nonce in this leg's answer,
   * so it needs no challenge round trip in between (#29731). The
   * nonce is minted only after this leg's proof verified and the leg
   * answered 200, and it replaces the live nonce exactly as a
   * challenge would, so it is no weaker than one. */
  private withNextNonce(req: Request, res: Response): Response {
    if (req.headers.get(HDR_WANT_NONCE) !== "1" || res.status !== 200) return res;
    const { nonce, expiresAt } = issueNonce(this.bridgeStore(), Date.now());
    res.headers.set(HDR_NEXT_NONCE, nonce);
    res.headers.set(HDR_NEXT_NONCE_EXPIRES, new Date(expiresAt).toISOString());
    return res;
  }

  /** The blobs' known BLAKE3 for export (#29830). A frozen or sealed
   * migration source learns nothing new, so its export stays a read. */
  /** The blobs a paged export page needs (#29950): those whose known
   * BLAKE3 one of its objects cites, and those whose BLAKE3 is not
   * known yet, since any of them might be cited. Not every blob, and
   * not the content index of every blob, on every page. */
  private exportPageBlobs(page: readonly { id: string; bytes: Uint8Array }[]): { hash: string }[] {
    const sql = this.state.storage.sql;
    const cited = [...new Set(page.flatMap((event) => citedContentHashes(event.bytes, event.id)))];
    const hashes = new Set<string>();
    for (let i = 0; i < cited.length; i += 90) {
      const chunk = cited.slice(i, i + 90);
      const rows = sql
        .exec(
          `SELECT c.hash AS hash FROM blob_content c JOIN blobs b ON b.hash = c.hash
            WHERE c.blake3 IN (${chunk.map(() => "?").join(", ")})`,
          ...chunk,
        )
        .toArray();
      for (const row of rows) hashes.add(String(row.hash));
    }
    const unknown = sql.exec("SELECT n FROM blob_content_unknown WHERE k = 1").toArray();
    if (unknown.length === 0 || Number(unknown[0].n) > 0) {
      for (const row of sql
        .exec(
          "SELECT b.hash AS hash FROM blobs b WHERE NOT EXISTS (SELECT 1 FROM blob_content c WHERE c.hash = b.hash)",
        )
        .toArray()) {
        hashes.add(String(row.hash));
      }
    }
    return [...hashes].sort().map((hash) => ({ hash }));
  }

  private blobContentIndex(): BlobContentIndex {
    const sql = this.state.storage.sql;
    return {
      known: (hashes) => {
        const out = new Map<string, string>();
        for (let i = 0; i < hashes.length; i += 90) {
          const chunk = hashes.slice(i, i + 90);
          const rows = sql
            .exec(`SELECT hash, blake3 FROM blob_content WHERE hash IN (${chunk.map(() => "?").join(", ")})`, ...chunk)
            .toArray();
          for (const r of rows) out.set(String(r.hash), String(r.blake3));
        }
        return out;
      },
      record: (hash, blake3Hex) => {
        if (this.sourceFence() !== null) return;
        sql.exec("INSERT OR IGNORE INTO blob_content (hash, blake3) VALUES (?, ?)", hash, blake3Hex);
      },
    };
  }

  private meta(key: string): string | null {
    const rows = this.state.storage.sql.exec("SELECT value FROM meta WHERE key = ?", key).toArray();
    return rows.length === 0 ? null : String(rows[0].value);
  }

  private guard(req: Request): { bindingId: string; jurisdiction: string; clientSideEncryption: boolean } {
    if (req.headers.get(HDR_ROUTED) !== "restricted") {
      throw new FailClosed(403, "unrouted_request", "request did not arrive via the jurisdiction routing module");
    }
    const bindingId = parseBindingId(req.headers.get(HDR_BINDING));
    const jurisdiction = parseJurisdiction(req.headers.get(HDR_JURISDICTION));
    const runtimeJurisdiction = this.state.id.jurisdiction;
    if (typeof runtimeJurisdiction === "string" && runtimeJurisdiction !== jurisdiction) {
      throw new FailClosed(
        409,
        "jurisdiction_mismatch",
        "object jurisdiction does not match routed jurisdiction; failing closed",
      );
    }
    const cseHeader = req.headers.get(HDR_CSE);
    if (cseHeader !== null && cseHeader !== "1" && cseHeader !== "0") {
      throw new FailClosed(
        400,
        "invalid_cse_context",
        'client-side-encryption routing context must be "1" or "0"; failing closed',
      );
    }
    const boundBinding = this.meta("binding_id");
    const boundJurisdiction = this.meta("jurisdiction");
    if (boundBinding === null) {
      // First routed request: bind identity immutably. Concurrent first
      // requests are serialized by the DO input gate, and all meta
      // rows are written together before any data route runs. An
      // absent CSE context binds as off: every caller that predates
      // the §7 threading stores bare-hash blobs, and silently
      // re-scoping an object would orphan the bytes it already holds.
      this.state.storage.sql.exec(
        "INSERT INTO meta (key, value) VALUES (?, ?), (?, ?), (?, ?)",
        "binding_id",
        bindingId,
        "jurisdiction",
        jurisdiction,
        "client_side_encryption",
        cseHeader === "1" ? "1" : "0",
      );
      return { bindingId, jurisdiction, clientSideEncryption: cseHeader === "1" };
    }
    if (boundBinding !== bindingId || boundJurisdiction !== jurisdiction) {
      throw new FailClosed(
        409,
        "identity_mismatch",
        "object is bound to a different binding/jurisdiction; failing closed",
      );
    }
    const boundCse = this.meta("client_side_encryption") === "1";
    if (cseHeader !== null && (cseHeader === "1") !== boundCse) {
      // §7: the choice is part of the binding. It changes only by
      // export/import to a new binding (a new object), never by a
      // routing context that disagrees with the persisted identity.
      throw new FailClosed(
        409,
        "identity_mismatch",
        "object is bound to a different client-side-encryption choice; failing closed",
      );
    }
    return { bindingId, jurisdiction, clientSideEncryption: boundCse };
  }

  /** Start (or, with a snapshot, continue) the bridge session on a
   * hibernating socket. Its state is written after every message. */
  private openBridgeSession(
    socket: WsSocketLike,
    attachment: BridgeSocketAttachment,
    resume?: BridgeSessionSnapshot,
  ): HibernatingTransport {
    const transport = new HibernatingTransport(socket, () => this.forgetBridgeSession(socket, attachment.sid));
    this.liveSessions.set(socket, transport);
    const log = this.eventLog();
    const events: SyncEventStore = log.store;
    const session = new BridgeSessionServer({
      store: this.bridgeStore(),
      events: log.residency === "d1" ? log.store : undefined,
      bindingId: attachment.bindingId,
      irohHex: attachment.irohHex,
      transport,
      resume,
      prepareHooks: this.env.BRIDGE_PREPARE_HOOKS,
      outboxHooks: this.env.BRIDGE_OUTBOX_HOOKS,
      onSettled: (snapshot) => {
        if (snapshot.authed) {
          const coord = this.syncCoord(attachment.bindingId);
          if (snapshot.closed) {
            coord.end(attachment.irohHex, attachment.sid);
          } else {
            const owned = coord.ownerOf(attachment.irohHex) === attachment.sid;
            // The watermark holds every author's head, so it is
            // rewritten only when the heads changed since this session
            // last wrote it; otherwise the session is only kept alive
            // (#30258). A woken object has no record and writes once.
            const version = log.residency === "do" ? log.store.headsVersion() : null;
            if (owned && version !== null && this.settledHeads.get(attachment.sid) === version) {
              coord.touch(attachment.irohHex, attachment.sid);
            } else {
              const record = (heads: SyncWatermark[]) => {
                if (owned) {
                  coord.advance(attachment.irohHex, attachment.sid, heads);
                } else {
                  coord.own(attachment.irohHex, attachment.sid, heads);
                }
                if (version !== null) this.settledHeads.set(attachment.sid, version);
              };
              // A D1-resident log answers asynchronously; the watermark
              // is recorded when the heads arrive. A failed read leaves
              // the previous watermark, which only resumes from earlier.
              const heads = events.heads();
              if (heads instanceof Promise) heads.then(record, () => {});
              else record(heads);
            }
          }
        }
        this.saveBridgeSession(attachment.sid, snapshot);
      },
      guardBatch: async (newBytes) => {
        try {
          await this.admitEventLogWrite(newBytes);
        } catch (e) {
          if (e instanceof FailClosed && (e.code === "source_frozen" || e.code === "source_sealed")) {
            return { code: e.code, message: e.message };
          }
          return false;
        }
        return true;
      },
      beforeBatchCommit: () => this.commitPoint(),
      afterBatchCommit: (outcomes) => {
        if (
          outcomes.some(
            (outcome) => outcome.kind === "accepted" || outcome.kind === "waiting" || outcome.kind === "fork",
          )
        ) {
          this.commit();
        }
      },
    });
    if (!resume) {
      // Sweep rows a crash left behind, then record the new session.
      this.state.storage.sql.exec(
        "DELETE FROM bridge_ws_sessions WHERE updated_ms < ?",
        Date.now() - BRIDGE_SESSION_ROW_TTL_MS,
      );
      this.saveBridgeSession(attachment.sid, session.snapshot());
    }
    return transport;
  }

  private saveBridgeSession(sid: string, snapshot: BridgeSessionSnapshot): void {
    if (snapshot.closed) {
      this.state.storage.sql.exec("DELETE FROM bridge_ws_sessions WHERE sid = ?", sid);
      return;
    }
    this.state.storage.sql.exec(
      "INSERT INTO bridge_ws_sessions (sid, state, updated_ms) VALUES (?, ?, ?) ON CONFLICT(sid) DO UPDATE SET state = excluded.state, updated_ms = excluded.updated_ms",
      sid,
      JSON.stringify(snapshot),
      Date.now(),
    );
  }

  private forgetBridgeSession(socket: WsSocketLike, sid: string | null): void {
    this.liveSessions.delete(socket);
    if (sid !== null) this.settledHeads.delete(sid);
    if (sid !== null) {
      const stateRows = this.state.storage.sql
        .exec("SELECT state FROM bridge_ws_sessions WHERE sid = ?", sid)
        .toArray();
      if (stateRows.length > 0) {
        try {
          const parsed = JSON.parse(String(stateRows[0].state)) as { peerReceiptId?: unknown };
          if (typeof parsed.peerReceiptId === "string" && parsed.peerReceiptId.length > 0) {
            this.state.storage.sql.exec(
              "DELETE FROM bridge_meta WHERE key = ?",
              `bridge:verified-peer:${parsed.peerReceiptId}`,
            );
          }
        } catch {
          /* Ignore unreadable snapshot during cleanup. */
        }
      }
      const rows = this.state.storage.sql
        .exec("SELECT tenant_id, peer_id FROM sync_coord WHERE session_id = ? AND state = 'active'", sid)
        .toArray();
      for (const row of rows) this.syncCoord(String(row.tenant_id)).end(String(row.peer_id), sid);
      this.state.storage.sql.exec("DELETE FROM bridge_ws_sessions WHERE sid = ?", sid);
    }
  }

  /** The live session for a socket, rebuilt from its row after an
   * eviction. A socket whose session cannot be rebuilt is told so
   * and closed: the client reconnects and resumes with its token. */
  private bridgeSessionFor(socket: WsSocketLike): HibernatingTransport | null {
    const live = this.liveSessions.get(socket);
    if (live) return live;
    const attachment = readAttachment(socket);
    let snapshot: BridgeSessionSnapshot | null = null;
    if (attachment) {
      const rows = this.state.storage.sql
        .exec("SELECT state FROM bridge_ws_sessions WHERE sid = ?", attachment.sid)
        .toArray();
      if (rows.length > 0) {
        try {
          snapshot = parseSessionSnapshot(JSON.parse(rows[0].state as string));
        } catch {
          snapshot = null;
        }
      }
    }
    if (!attachment || !snapshot || snapshot.closed) {
      try {
        socket.send(
          sessionErrorFrame("session_lost", "the session's state is gone; reconnect and resume with your token"),
        );
      } catch {
        // The socket may already be gone; closing below is enough.
      }
      this.forgetBridgeSession(socket, attachment?.sid ?? null);
      closeQuietly(socket, 1011, "session_lost");
      return null;
    }
    if (this.bridgeStore().metaGet("bridge:b02:revocations:v1") !== null) {
      try {
        new BridgeRevocationRegistry(this.bridgeStore()).check(
          attachment.irohHex,
          [],
          Date.now(),
          attachment.bindingId,
        );
      } catch {
        this.forgetBridgeSession(socket, attachment.sid);
        closeQuietly(socket, 1008, "bridge_peer_revoked");
        return null;
      }
    }
    return this.openBridgeSession(socket, attachment, snapshot);
  }

  /** Hibernation handler: a frame arrived on a bridge socket. */
  async webSocketMessage(ws: WsSocketLike, message: ArrayBuffer | string): Promise<void> {
    await this.ready;
    // Binary frames only: the bridge has no text frames.
    if (typeof message === "string") return;
    if (message.byteLength > DEFAULT_BRIDGE_LIMITS.maxBatchBytes + 1) {
      this.endBridgeSocket(ws);
      closeQuietly(ws, 1009, "frame_too_large");
      return;
    }
    const cap = this.requestCap();
    if (cap !== null) {
      try {
        this.admitRequest(cap, this.sourceFence() === null);
      } catch (e) {
        if (e instanceof RetryableRefusal) {
          try {
            ws.send(sessionErrorFrame(e.code, e.message));
          } catch {
            // Socket may already be closing.
          }
          this.endBridgeSocket(ws);
          closeQuietly(ws, 1008, e.code);
          return;
        }
        throw e;
      }
    }
    const transport = this.bridgeSessionFor(ws);
    if (!transport) return;
    await transport.deliver(new Uint8Array(message));
  }

  /** Hibernation handler: the peer closed the socket. */
  async webSocketClose(ws: WsSocketLike, code: number, reason: string): Promise<void> {
    await this.ready;
    this.endBridgeSocket(ws);
    closeQuietly(ws, code === 1005 || code === 1006 ? 1000 : code, reason);
  }

  /** Hibernation handler: the socket failed. */
  async webSocketError(ws: WsSocketLike): Promise<void> {
    await this.ready;
    this.endBridgeSocket(ws);
  }

  private endBridgeSocket(ws: WsSocketLike): void {
    const live = this.liveSessions.get(ws);
    if (live) live.peerClosed();
    this.forgetBridgeSession(ws, readAttachment(ws)?.sid ?? null);
  }

  async fetch(req: Request): Promise<Response> {
    const res = await this.handle(req);
    if (req.method === "GET") {
      try {
        if (new URL(req.url).pathname.startsWith("/v1/blobs/")) {
          res.headers.set("cache-control", "private, no-store");
          res.headers.set("x-content-type-options", "nosniff");
          res.headers.set("referrer-policy", "no-referrer");
        }
      } catch {
        // Ignore malformed URLs.
      }
    }
    if (this.verifiedRequests.has(req) && res.status !== 101) {
      try {
        res.headers.set(HDR_REGISTRY_VERIFIED, "1");
      } catch {
        // An immutable answer goes without it: the door just reads fresh.
      }
    }
    // #5863 §2.3: every successful answer names the watermark it was
    // served at (a write: the one it committed at).
    if (res.status < 400 && res.status !== 101 && this.meta("binding_id") !== null) {
      res.headers.set(HDR_STORAGE_WATERMARK, String(this.head().watermark));
    }
    return res;
  }

  private async handle(req: Request): Promise<Response> {
    await this.ready;
    try {
      // #29625: a writer changed this binding's registry row; read it
      // again on the next stamped request. Needs no routing context,
      // because dropping a stamp can only cause one more central read.
      if (req.headers.get(HDR_REGISTRY_DROP) === "1" && new URL(req.url).pathname === REGISTRY_DROP_PATH) {
        if (req.method !== "POST") throw new FailClosed(405, "method_not_allowed", "registry drop requires POST");
        this.registryStamps.drop();
        return new Response(null, { status: 204 });
      }
      const { bindingId, jurisdiction, clientSideEncryption } = this.guard(req);
      const url = new URL(req.url);
      const isMigration = url.pathname.startsWith("/v1/migration/");
      // Coordinator traffic and requests rejected by a staged or
      // unactivated target are not tenant requests. Frozen/sealed
      // sources also keep continuity immutable: reads and rejected
      // writes must not invalidate the snapshot's activation digest.
      const sourceFenced = this.sourceFence() !== null;
      const targetStaged = this.stagedTarget() !== null;
      const targetActivated = this.env.TENANT_DB_ID === undefined || this.meta("migration_activated") !== null;
      // The worker's own operator calls (holder sync #29536, the meter
      // rollup #23109) are not tenant requests: they neither count nor
      // meet the request cap. Only the worker sets their headers; the
      // front door strips both from client requests.
      const internalCall = req.headers.get(HDR_BLOB_HOLDER) === "1" || req.headers.get(HDR_METER_ROLLUP) === "1";
      // #29625: a request routed on a registry row the object has not
      // verified is checked against the central row before anything
      // else runs; a stale one is refused for the front door to retry.
      const registryStamp = req.headers.get(HDR_REGISTRY_STAMP);
      const readStamp = this.registryStampReader(bindingId, jurisdiction);
      if (registryStamp !== null && !isMigration && !internalCall && readStamp !== null) {
        // #30040: a write the front door routed on a cached row read
        // nothing central on its way in, so it is trusted for a
        // shorter time: a suspension reaches writes within it.
        const cachedWrite =
          req.headers.get(HDR_REGISTRY_CACHED) === "1" && req.method !== "GET" && req.method !== "HEAD";
        const verified = await this.registryStamps
          .checkStamp(registryStamp, readStamp, cachedWrite ? REGISTRY_WRITE_VERIFY_MAX_AGE_MS : undefined)
          .then(
            () => true,
            (e: unknown) => {
              // A tenant script that could not reach TenantOpsDO has
              // not verified the stamp, and says nothing; a stale
              // stamp is refused as it is for the hosted UserDO.
              if (e instanceof StampReadUnavailable) return false;
              throw e;
            },
          );
        if (verified) this.verifiedRequests.add(req);
      }
      if (!isMigration && !internalCall && !sourceFenced && !targetStaged && targetActivated) {
        this.countRequest();
      }
      const isUsage = url.pathname === "/v1/usage" && req.method === "GET";
      // Migration control is never capped: a capped tenant must still
      // be able to move (#3404).
      if (isMigration) {
        return await this.migrationControl(req, url, { bindingId, jurisdiction, clientSideEncryption });
      }
      // A staged migration target serves nothing until it is
      // activated after the directory switch (#3404).
      this.assertServing();
      const isStorage = url.pathname === "/v1/storage" && req.method === "GET";
      const requestCap = this.requestCap();
      // Cap-exempt reads (#15485, #15591). Usage lets a capped
      // caller see where it stands and when the window resets.
      // Plain export and bridge export are how a capped user gets
      // their data out (#3811). The bridge challenge mints the
      // single-use, 5-minute nonce that bridge export's proof needs,
      // so refusing it would leave bridge export unreachable to a
      // caller holding no live nonce. Exempt reads do not count
      // toward the window either; the export proof checks are
      // unchanged.
      const capExempt =
        req.method === "GET" && (CAP_EXEMPT_PATHS.has(url.pathname) || url.pathname.startsWith(EXPORT_BLOB_PREFIX));
      if (requestCap !== null && !capExempt && !internalCall) this.admitRequest(requestCap, !sourceFenced);
      // #15483: the placement fact, then the request's own contract
      // preconditions. A caller that presents a placement generation
      // must present the current one (#5867 §2.3); one that names a
      // watermark is served only by a store that has reached it
      // (#5863 §2.3, read-at-≥N), otherwise refused carrying the
      // store's current watermark.
      const manifest = this.manifest(bindingId);
      const rawGeneration = req.headers.get(HDR_PLACEMENT_GENERATION);
      if (rawGeneration !== null) {
        const generation = parseWatermark(rawGeneration);
        if (!generation.ok || generation.value === null) {
          throw new FailClosed(
            400,
            "invalid_placement_generation",
            "placement generation must be a non-negative integer",
          );
        }
        const stale = checkPlacementGeneration(manifest, generation.value);
        if (stale !== null) throw new ContractRefusal("placement_stale", "placement generation is not current", stale);
      }
      const readAt = parseWatermark(req.headers.get(HDR_READ_AT_WATERMARK));
      if (!readAt.ok)
        throw new FailClosed(400, "invalid_watermark", "requested watermark must be a non-negative integer");
      const served = checkReadAtWatermark(readAt.value, this.head());
      if (!served.ok) {
        throw new ContractRefusal(
          "watermark_unavailable",
          "the store has not reached the requested watermark",
          served.refusal,
        );
      }
      if (isStorage) {
        const budget = this.budget();
        return json({
          contract_version: CONTRACT_VERSION,
          head: this.head(),
          manifest,
          capabilities: BACKEND_CAPABILITIES[manifest.backend],
          limits: this.declaredLimits(),
          meters: { rows_read: null, rows_written: null, stored_bytes: budget.used },
          budget: {
            dimension: "stored_bytes",
            step: budget.step,
            used: budget.used,
            ceiling: budget.ceiling,
            thresholds: DEFAULT_LADDER_THRESHOLDS,
          },
        });
      }
      if (url.pathname === METER_ROLLUP_PATH && req.method === "GET") {
        if (req.headers.get(HDR_METER_ROLLUP) !== "1") throw new FailClosed(404, "not_found", "no such route");
        // Content-free (#23109): counts and byte totals only.
        const usage = this.usage();
        const log = this.eventLog();
        return json({
          ...usage,
          log_head: log.residency === "do" ? log.store.logHead() : await log.store.logHead(),
          budget_step: (await this.tenantBudget()).step,
        });
      }
      if (isUsage) {
        const usage = this.usage();
        const ceiling = this.ceilingBytes();
        const budget = await this.tenantBudget();
        const now = Date.now();
        const current = requestCap === null ? null : this.requestWindow(requestCap.windowMs, now);
        return json({
          binding_id: bindingId,
          jurisdiction,
          client_side_encryption: clientSideEncryption,
          ...usage,
          ceiling_bytes: ceiling,
          at_cap: ceiling !== null && usage.storage_bytes >= ceiling,
          request_ceiling: requestCap === null ? null : requestCap.ceiling,
          request_window_seconds: requestCap === null ? null : requestCap.windowMs / 1000,
          window_requests: current === null ? null : current.count,
          window_resets_at_ms:
            requestCap === null || current === null || current.count === 0 ? null : current.start + requestCap.windowMs,
          at_request_cap: requestCap !== null && current !== null && current.count >= requestCap.ceiling,
          budget_step: budget.step,
          budget_planes: budget.planes,
          watermark: this.head().watermark,
        });
      }
      if (url.pathname === "/v1/export" && req.method === "GET") {
        // Export stays available at cap by design (#3811): it is
        // a read, and it is how a capped user gets their data out.
        const kvRows = this.state.storage.sql.exec("SELECT key, value FROM kv ORDER BY key").toArray();
        const blobRows = this.state.storage.sql
          .exec("SELECT hash, size, created_at FROM blobs ORDER BY hash")
          .toArray();
        return json({
          binding_id: bindingId,
          jurisdiction,
          client_side_encryption: clientSideEncryption,
          contract_version: CONTRACT_VERSION,
          watermark: this.head().watermark,
          usage: this.usage(),
          kv: Object.fromEntries(kvRows.map((r) => [String(r.key), String(r.value)])),
          blobs: blobRows.map((r) => ({
            hash: String(r.hash),
            size: Number(r.size),
            created_at: String(r.created_at),
          })),
        });
      }
      if (url.pathname === "/v1/state" && req.method === "GET") {
        return json({
          binding_id: bindingId,
          jurisdiction,
          client_side_encryption: clientSideEncryption,
          schema_version: Number(this.meta("schema_version")),
          object_name: this.state.id.name ?? null,
        });
      }
      if (url.pathname === "/v1/custody" && req.method === "GET") {
        // The custody surface (#19097, custody.ts): the book's four
        // custody words, derived from this object's own evidence.
        // This route runs only after the identity bind above, whose
        // transaction committed this object's rows through the DO's
        // commit boundary — that is the `saved` evidence. The bridge
        // waiting pool holds events whose delivery is still pending;
        // applied bridge chains are signed objects this hosted peer
        // accepted, so the accepting peer is this object, named by
        // its binding. No retention-commitment source exists on this
        // plane yet, so retainedUntil stays null here: the vocabulary
        // and the derivation already carry `retained-until` for when
        // a commitment source lands.
        const { store } = this.eventLog();
        const custody = custodyReport(
          {
            committed: true,
            pendingDelivery: (await store.waitingCount()) > 0,
            acceptedBy: (await store.hasAppliedChain()) ? bindingId : null,
            retainedUntil: null,
          },
          new Date().toISOString(),
        );
        return json({ binding_id: bindingId, jurisdiction, custody });
      }
      // ----- the signed-object bridge (#3818) -----
      // Every bridge route additionally requires the bound ID key
      // in the routing context and, for the HTTPS legs, a fresh
      // ID-key proof per call (bridge-auth.ts). The WebSocket leg
      // proves itself in-band (CHALLENGE/AUTH) instead.
      if (url.pathname === "/v1/bridge/challenge" && req.method === "GET") {
        this.requireIroh(req);
        const { nonce, expiresAt } = issueNonce(this.bridgeStore(), Date.now());
        return json({ nonce, expires_at: new Date(expiresAt).toISOString() });
      }
      // B02 revocation policy (#19800): the tenant's bound root ID
      // key is the only publisher. It signs the exact snapshot body
      // under the distinct `b02-snapshot` proof context; the snapshot
      // names this binding, a monotonic sequence and a validity
      // window, and replaces the tenant's projection in one write.
      if (url.pathname === "/v1/bridge/b02-snapshot" && req.method === "POST") {
        return this.withNextNonce(
          req,
          await this.serializedWrite(async () => {
            const irohHex = this.requireIroh(req);
            const body = await readBytesUpTo(req, B02_SNAPSHOT_MAX_BYTES);
            if (body === null) throw bodyTooLarge(B02_SNAPSHOT_MAX_BYTES);
            await this.bridgeProof(req, bindingId, irohHex, "b02-snapshot", body);
            const snapshot = parseB02SnapshotWire(body);
            await this.admitWrite("journal_append", body.byteLength);
            this.commitPoint();
            const result = new BridgeRevocationRegistry(this.bridgeStore()).install(snapshot, bindingId, Date.now());
            return json({
              installed: result.installed,
              sequence: result.sequence,
              records: snapshot.records.length,
              expires_at_ms: snapshot.expiresAtMs,
            });
          }),
        );
      }
      if (url.pathname === "/v1/bridge/heads" && req.method === "GET") {
        const irohHex = this.requireIroh(req);
        await this.bridgeProof(req, bindingId, irohHex, "heads", new Uint8Array(0));
        return this.withNextNonce(req, json({ heads: await this.eventLog().store.heads() }));
      }
      if (url.pathname === "/v1/bridge/push" && req.method === "POST") {
        return this.withNextNonce(
          req,
          await this.serializedWrite(async () => {
            const irohHex = this.requireIroh(req);
            const body = await readBytesUpTo(req, DEFAULT_BRIDGE_LIMITS.maxBatchBytes);
            if (body === null) {
              throw new FailClosed(
                413,
                "batch_too_large",
                `push body is larger than the ${DEFAULT_BRIDGE_LIMITS.maxBatchBytes}-byte batch bound`,
              );
            }
            const peer = await this.bridgeProof(req, bindingId, irohHex, "push", body);
            const store: SyncEventStore = this.eventLog().store;
            const rawEvents = decodeBatch(body, DEFAULT_BRIDGE_LIMITS);
            const batchHeadsOnly = req.headers.get("x-bridge-heads-for") === "batch";
            const batchAuthors = new Set<string>();
            const receipt = mintVerifiedBridgeBatch(peer, body);
            const admission = await admitHostedBridgeBatch({
              journal: this.bridgeStore(),
              eventStore: store,
              receipt,
              bindingId,
              topic: "push",
              wireBatch: body,
              rawEvents,
              nowMs: Date.now(),
              currentTimeMs: () => Date.now(),
              prepareHooks: this.env.BRIDGE_PREPARE_HOOKS,
              outboxHooks: this.env.BRIDGE_OUTBOX_HOOKS,
              preflight: async (events) => {
                for (const event of events) batchAuthors.add(event.authorHex);
                // The storage ceiling is checked after strict whole-batch
                // decode, still before prepare hooks or any retained write.
                let newBytes = 0;
                const held = store.heldIds ? await store.heldIds(events.map((event) => event.id)) : null;
                for (const event of events) {
                  const isHeld = held ? held.has(event.id) : (await store.heldEvent(event.id)) !== null;
                  if (!isHeld) newBytes += event.bytes.length;
                }
                await this.admitEventLogWrite(newBytes);
              },
              beforeCommit: () => this.commitPoint(),
              afterCommit: (committed) => {
                if (
                  committed.some(
                    (outcome) => outcome.kind === "accepted" || outcome.kind === "waiting" || outcome.kind === "fork",
                  )
                ) {
                  this.commit();
                }
              },
            });
            const outcomes = admission.outcomes;
            // Fork proofs remain stored as evidence and are returned as
            // durable conflict reports; this path never selects a branch.
            return json({
              outcomes: outcomes.map(serializeOutcome),
              // A caller that already holds the heads asks for its
              // batch's authors only (#29956), and is spared every
              // author's chain on every batch.
              heads: batchHeadsOnly ? await store.heads([...batchAuthors]) : await store.heads(),
              // And their conflicts alone (#30230); a push without the
              // header still gets every fork's report.
              conflicts: batchHeadsOnly
                ? await store.conflictReports([...batchAuthors])
                : await store.conflictReports(),
            });
          }),
        );
      }
      if (url.pathname === "/v1/bridge/pull" && req.method === "POST") {
        const irohHex = this.requireIroh(req);
        const rawBytes = await readBytesUpTo(req, PULL_BODY_MAX);
        if (rawBytes === null) throw bodyTooLarge(PULL_BODY_MAX);
        await this.bridgeProof(req, bindingId, irohHex, "pull", rawBytes);
        const store: SyncEventStore = this.eventLog().store;
        let positions = new Map<string, number>();
        const window: PullWindow = {};
        let maxEvents = DEFAULT_BRIDGE_LIMITS.maxBatchEvents;
        try {
          const text = new TextDecoder("utf-8", { fatal: true }).decode(rawBytes);
          const parsed: unknown = JSON.parse(text);
          if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) {
            throw new Error("pull body must be object");
          }
          const body = parsed as { positions?: unknown; max_events?: unknown; from?: unknown; until?: unknown };
          // #31335: a window of authors, so a caller with many sends
          // only that window's positions on each page.
          for (const key of ["from", "until"] as const) {
            const bound = body[key];
            if (bound === undefined || bound === null) continue;
            if (typeof bound !== "string" || bound.length > PULL_WINDOW_BOUND_MAX) {
              throw new Error(`${key} must be an author string`);
            }
            window[key] = bound;
          }
          if (window.from !== undefined && window.until !== undefined && window.from >= window.until) {
            throw new Error("from must sort before until");
          }
          if (body.positions !== undefined) {
            if (!Array.isArray(body.positions)) throw new Error("positions must be array");
            for (const p of body.positions) {
              if (
                typeof p !== "object" ||
                p === null ||
                typeof (p as { author?: unknown }).author !== "string" ||
                typeof (p as { next_seq?: unknown }).next_seq !== "number" ||
                !Number.isSafeInteger((p as { next_seq: number }).next_seq) ||
                (p as { next_seq: number }).next_seq < 0
              ) {
                throw new Error("invalid position");
              }
              positions.set((p as { author: string }).author, (p as { next_seq: number }).next_seq);
            }
          }
          if (body.max_events !== undefined) {
            if (
              typeof body.max_events !== "number" ||
              !Number.isFinite(body.max_events) ||
              !Number.isSafeInteger(body.max_events)
            ) {
              throw new Error("max_events must be finite integer");
            }
            maxEvents = Math.max(1, Math.min(512, body.max_events));
          }
        } catch {
          throw new FailClosed(400, "invalid_pull", "pull body must be valid JSON positions");
        }
        // The sync set beyond the caller's per-author frontiers, in
        // key order, bounded in count and bytes. Positions are the
        // resumption mechanism: a caller that lost state pulls from
        // zero and replays into its empty store. Both stores read only
        // the authors past their frontier, not the whole sync set.
        const log = this.eventLog();
        const page =
          log.residency === "do"
            ? log.store.eventsFrom(positions, maxEvents, window)
            : await log.store.eventsFrom(positions, maxEvents, window);
        const batch: Uint8Array[] = [];
        let batchBytes = 4; // the encoded count prefix encodeBatch writes
        let more = page.more;
        for (const held of page.events) {
          if (batchBytes + encodedEventBytes(held.bytes) > DEFAULT_BRIDGE_LIMITS.maxBatchBytes) {
            if (batch.length === 0) {
              // The first event alone cannot fit any batch under
              // the bound: refuse by name rather than answer with
              // an empty batch the caller would retry forever
              // (#14644).
              throw new FailClosed(
                413,
                "event_too_large",
                `event of ${held.bytes.length} bytes cannot fit the ${DEFAULT_BRIDGE_LIMITS.maxBatchBytes}-byte batch bound`,
              );
            }
            more = true;
            break;
          }
          batch.push(held.bytes);
          batchBytes += encodedEventBytes(held.bytes);
        }
        // The heads travel in a header while they are small. A store with
        // many authors would pass what a response header may carry, so
        // past PULL_HEADS_HEADER_MAX they are left out and marked, and
        // the caller reads them from the heads leg (#29872).
        // A caller that reads heads only from the last page says so
        // (#29894), and a page with more then skips reading every
        // author's chain.
        const headsAtEnd = req.headers.get("x-bridge-heads-at-end") === "1";
        const headers: Record<string, string> = {
          "content-type": "application/octet-stream",
          "x-bridge-more": more ? "1" : "0",
        };
        // #31335: where the next page starts. Every author before the
        // last one sent is complete, so the next page starts at that
        // author, with its advanced position; a page that sent nothing
        // ends at its window, and the next starts there.
        const lastSent = batch.length > 0 ? page.events[batch.length - 1]!.author : null;
        const nextFrom = lastSent ?? (more ? (window.until ?? null) : null);
        if (more && nextFrom !== null) headers["x-bridge-next-from"] = nextFrom;
        const heads = headsAtEnd && more ? null : JSON.stringify(await store.heads());
        if (heads !== null && heads.length <= PULL_HEADS_HEADER_MAX) headers["x-bridge-heads"] = heads;
        else headers["x-bridge-heads-omitted"] = "1";
        return this.withNextNonce(req, new Response(encodeBatch(batch), { status: 200, headers }));
      }
      // A paged export (#29830 slice 2): the same objects as the export
      // below, a bounded page at a time in (author, seq) order, each
      // listing its cited blobs by hash, and the blobs read apart, one
      // streamed body each. Nothing holds the whole store. The caller
      // keeps the event watermark of its first page and starts again
      // if a later page names another; build_export sorts the objects
      // and computes the digest over the assembled set.
      if (url.pathname === "/v1/bridge/export/objects" && req.method === "GET") {
        const irohHex = this.requireIroh(req);
        await this.bridgeProof(req, bindingId, irohHex, "export", new Uint8Array(0));
        let cursor: { author: string; seq: number } | null;
        try {
          cursor = parseExportCursor(url.searchParams.get("after"));
        } catch (e) {
          throw new FailClosed(400, "invalid_cursor", e instanceof Error ? e.message : String(e));
        }
        const rawLimit = url.searchParams.get("limit");
        const limit = rawLimit === null ? EXPORT_PAGE_DEFAULT : Number(rawLimit);
        if (!Number.isSafeInteger(limit) || limit < 1 || limit > EXPORT_PAGE_MAX) {
          throw new FailClosed(400, "invalid_limit", `limit must be an integer from 1 to ${EXPORT_PAGE_MAX}`);
        }
        const log = this.eventLog();
        const bucket = blobsBindingFor(this.env, jurisdiction as Jurisdiction);
        const read = await log.store.appliedEventsAfter(cursor, limit + 1);
        const page: typeof read = [];
        let bytes = 0;
        for (const event of read.slice(0, limit)) {
          if (page.length > 0 && bytes + event.bytes.length > EXPORT_PAGE_BYTES) break;
          page.push(event);
          bytes += event.bytes.length;
        }
        const more = page.length < read.length;
        const watermark = await log.store.appliedCount();
        try {
          const blobRows = this.exportPageBlobs(page);
          const sets = await produceExportSets(
            page,
            blobRows,
            async (hash) => {
              const obj = await bucket.get(blobObjectKey(bindingId, hash, clientSideEncryption));
              if (!obj) return null;
              return new Uint8Array(await new Response(obj.body).arrayBuffer());
            },
            { contentIndex: this.blobContentIndex(), withBlobBytes: false },
          );
          const last = page[page.length - 1];
          return this.withNextNonce(
            req,
            json({
              objects: exportSetsToWire(sets).objects,
              next: more && last ? `${last.author}:${last.seq}` : null,
              watermarks: { events: { residency: log.residency, watermark } },
            }),
          );
        } catch (e) {
          if (e instanceof ExportProductionError) {
            throw new FailClosed(502, "export_production_failed", e.message);
          }
          throw e;
        }
      }
      if (url.pathname.startsWith(EXPORT_BLOB_PREFIX) && req.method === "GET") {
        const irohHex = this.requireIroh(req);
        await this.bridgeProof(req, bindingId, irohHex, "export", new Uint8Array(0));
        const hash = url.pathname.slice(EXPORT_BLOB_PREFIX.length);
        if (!/^[0-9a-f]{64}$/.test(hash)) {
          throw new FailClosed(400, "invalid_hash", "a blob is named by its SHA-256 hex");
        }
        const held = this.state.storage.sql.exec("SELECT size FROM blobs WHERE hash = ?", hash).toArray();
        if (held.length === 0) throw new FailClosed(404, "blob_not_found", "this store does not reference that blob");
        const bucket = blobsBindingFor(this.env, jurisdiction as Jurisdiction);
        const obj = await bucket.get(blobObjectKey(bindingId, hash, clientSideEncryption));
        if (!obj) {
          throw new FailClosed(
            502,
            "export_production_failed",
            `blob ${hash} is referenced by this store but R2 cannot produce it`,
          );
        }
        return this.withNextNonce(
          req,
          new Response(obj.body, {
            status: 200,
            headers: { "content-type": "application/octet-stream", "content-length": String(held[0].size) },
          }),
        );
      }
      if (url.pathname === "/v1/bridge/export" && req.method === "GET") {
        // §6 export production (slice 4b, #13157): the applied
        // objects and the blobs they cite, as the sets build_export
        // assembles. A pure read — like every read it stays
        // available from a read-only, at-cap store (§5.4) — and a
        // blob the store references but R2 cannot produce fails
        // the export loudly (502 naming the hash), never silently
        // incomplete.
        const irohHex = this.requireIroh(req);
        await this.bridgeProof(req, bindingId, irohHex, "export", new Uint8Array(0));
        const log = this.eventLog();
        const bucket = blobsBindingFor(this.env, jurisdiction as Jurisdiction);
        const blobRows = this.state.storage.sql
          .exec("SELECT hash FROM blobs ORDER BY hash")
          .toArray()
          .map((r) => ({ hash: String(r.hash) }));
        try {
          // Two-source (#15538): the events come from wherever the
          // log lives — this DO until a rehome flips it to D1 — and
          // the bundle stamps the event watermark beside the DO's
          // state watermark, so an import knows both halves replayed.
          //
          // The state half (#15538 state-payload design §7): every kv
          // row and the DO head, read together in this synchronous
          // turn before anything is awaited, so no write can land
          // between them — the rows are exactly the ones the head
          // counts. No meta row travels: those are this object's own
          // operational state. SQLite's default BINARY collation
          // orders keys by bytes, the order the verifier checks.
          const stateKv = this.state.storage.sql
            .exec("SELECT key, value FROM kv ORDER BY key")
            .toArray()
            .map((r) => ({ key: String(r.key), value: String(r.value) }));
          const state: ExportStatePayload = {
            format: HOSTED_STATE_FORMAT_V1,
            watermark: this.head().watermark,
            kv: stateKv,
          };
          const { watermarks, ...sets } = await produceTwoSourceExport(
            { residency: log.residency, appliedEvents: () => log.store.appliedEvents() },
            state.watermark,
            blobRows,
            async (hash) => {
              const obj = await bucket.get(blobObjectKey(bindingId, hash, clientSideEncryption));
              if (!obj) return null;
              return new Uint8Array(await new Response(obj.body).arrayBuffer());
            },
            { contentIndex: this.blobContentIndex() },
          );
          return json({ ...exportSetsToWire(sets), watermarks, state });
        } catch (e) {
          if (e instanceof ExportProductionError) {
            throw new FailClosed(502, "export_production_failed", e.message);
          }
          throw e;
        }
      }
      if (url.pathname === "/v1/bridge/ws" && req.method === "GET") {
        const irohHex = this.requireIroh(req);
        if ((req.headers.get("upgrade") ?? "").toLowerCase() !== "websocket") {
          throw new FailClosed(400, "websocket_required", "the bridge session leg requires a WebSocket upgrade");
        }
        // A frozen store takes no new bridge sessions (#3404); the
        // HTTPS read legs stay open.
        this.assertNotFenced();
        if (!this.state.acceptWebSocket) {
          throw new FailClosed(
            500,
            "websocket_hibernation_unavailable",
            "the runtime offers no hibernating WebSockets",
          );
        }
        const pair = new WebSocketPair();
        const client = pair[0];
        const server = pair[1];
        // Hibernating, never server.accept(): an idle bridge socket
        // must not keep the object resident (#15484, #3811).
        this.state.acceptWebSocket(server);
        const attachment: BridgeSocketAttachment = { v: 1, sid: crypto.randomUUID(), bindingId, irohHex };
        server.serializeAttachment(attachment);
        this.openBridgeSession(server, attachment);
        return new Response(null, { status: 101, webSocket: client } as unknown as ResponseInit);
      }
      if (url.pathname === "/v1/log" || url.pathname.startsWith("/v1/log/")) {
        // #22870: the tenant's own commit order and consumer groups.
        const run = async () => {
          const log = this.eventLog();
          if (log.residency === "do") {
            const store = log.store;
            return await handleLogRoute(
              req,
              url,
              {
                logOffsetsReady: () => store.logOffsetsReady(),
                logHead: () => store.logHead(),
                logOffsetsAfter: (after, limit) => store.logOffsetsAfter(after, limit),
                eventAt: async (author, seq) => store.storedAt(author, seq),
              },
              durableConsumerSql(this.state.storage.sql as never),
            );
          }
          const store = log.store;
          await store.ensureSchemaOnce();
          return await handleLogRoute(
            req,
            url,
            {
              logOffsetsReady: () => store.logOffsetsReady(),
              logHead: () => store.logHead(),
              logOffsetsAfter: (after, limit) => store.logOffsetsAfter(after, limit),
              eventAt: async (author, seq) => {
                const event = await store.storedEvent(author, seq);
                return event === null ? null : { id: event.id, bytes: event.bytes };
              },
              eventsInOffsetRange: (from, to) => store.eventsInOffsetRange(from, to),
            },
            d1ConsumerSql(this.env.TENANT_DB as never),
          );
        };
        const res = req.method === "GET" ? await run() : await this.serializedWrite(run);
        if (res !== null) return res;
      }
      if (url.pathname === "/v1/blob-holders/sync" && req.method === "POST") {
        return await this.serializedWrite(async () =>
          json(await this.syncBlobHolders(req, url, bindingId, jurisdiction as Jurisdiction, clientSideEncryption)),
        );
      }
      const blobHashMatch = url.pathname.match(/^\/v1\/blobs\/([0-9a-f]{64})$/);
      if (url.pathname === "/v1/blobs" && req.method === "PUT") {
        return await this.serializedWrite(async () => {
          // Bounded read (#11337): a blob larger than the whole
          // ceiling can never fit, so the ceiling bounds the read too.
          const limit = requestBodyLimit(this.env.USER_CEILING_BYTES);
          const tooLarge = (requested: number) =>
            this.ceilingBytes() === null ? bodyTooLarge(limit) : this.headroomRefusal(limit, requested);
          const declared = req.headers.get("content-length");
          if (declared !== null && Number(declared) > limit) throw tooLarge(Number(declared));
          const bytes = await readBytesUpTo(req, limit);
          if (bytes === null) throw tooLarge(limit + 1);
          const digest = await crypto.subtle.digest("SHA-256", bytes);
          const hash = [...new Uint8Array(digest)].map((b) => b.toString(16).padStart(2, "0")).join("");
          const bucket = blobsBindingFor(this.env, jurisdiction as Jurisdiction);
          // Content-addressed dedup, scoped by the §7 choice
          // (blobObjectKey): plaintext bytes are stored once,
          // whoever uploads them; client-encrypted bytes are stored
          // once per binding. Either way the reference row below is
          // what grants THIS user access. The reported `deduped` flag
          // stays tenant-local so callers cannot probe another user's
          // plaintext blob hash.
          const priorRef = this.state.storage.sql.exec("SELECT hash FROM blobs WHERE hash = ?", hash).toArray();
          await this.admitWrite("write", priorRef.length === 0 ? bytes.byteLength : 0);
          const key = blobObjectKey(bindingId, hash, clientSideEncryption);
          // #29536: register this binding as a holder of shared
          // plaintext bytes before they are reused, so the holder
          // ledger never collects bytes a reference still needs. A
          // `restage` answer means the bytes were fenced for delete:
          // put them again instead of trusting a head that may race
          // the delete.
          let restage = false;
          if (!clientSideEncryption && priorRef.length === 0) {
            const admitted = await this.blobHolderCall(jurisdiction as Jurisdiction, hash, bindingId, "admit");
            restage = admitted?.action === "restage";
          }
          const existing = restage ? null : await bucket.head(key);
          if (!existing) await bucket.put(key, bytes);
          const createdAt = new Date().toISOString();
          // #15538: the tenant's D1 record is authoritative, so it is
          // written first. If it fails, no serving row is added and the
          // bytes stay invisible to this user, as below. If the serving
          // row then fails (a freeze), the record holds a reference the
          // index lacks, which reconcileServingIndex adds back.
          const refs = await this.tenantBlobRefs();
          if (refs !== null) {
            this.assertNotFenced();
            try {
              await refs.record({ hash, size: bytes.byteLength, owner: bindingId, created_at: createdAt });
            } catch {
              throw tenantDbUnavailable();
            }
          }
          // Re-checked after the R2 awaits: a freeze may have landed
          // while they ran. Bytes put above with no reference row stay
          // invisible to this user and are left to the safe GC.
          this.commitPoint();
          this.state.storage.sql.exec(
            "INSERT INTO blobs (hash, size, owner, created_at) VALUES (?, ?, ?, ?) ON CONFLICT(hash) DO NOTHING",
            hash,
            bytes.byteLength,
            bindingId,
            createdAt,
          );
          if (priorRef.length === 0) this.commit();
          return json({
            hash,
            size: bytes.byteLength,
            stored: true,
            deduped: priorRef.length > 0,
            client_side_encryption: clientSideEncryption,
          });
        });
      }
      if (blobHashMatch && req.method === "GET") {
        const hash = blobHashMatch[1];
        const rows = this.state.storage.sql.exec("SELECT size FROM blobs WHERE hash = ?", hash).toArray();
        if (rows.length === 0) return json({ error: "not_found" }, 404);
        const bucket = blobsBindingFor(this.env, jurisdiction as Jurisdiction);
        const obj = await bucket.get(blobObjectKey(bindingId, hash, clientSideEncryption));
        if (!obj) return json({ error: "not_found" }, 404);
        return new Response(obj.body, {
          status: 200,
          headers: {
            "content-type": "application/octet-stream",
            "cache-control": "private, no-store",
            "x-content-type-options": "nosniff",
            "referrer-policy": "no-referrer",
            "x-blob-hash": hash,
            "x-blob-size": String(rows[0].size),
          },
        });
      }
      if (blobHashMatch && req.method === "DELETE") {
        return await this.serializedWrite(async () => {
          const hash = blobHashMatch[1];
          const rows = this.state.storage.sql.exec("SELECT hash FROM blobs WHERE hash = ?", hash).toArray();
          if (rows.length === 0) return json({ error: "not_found" }, 404);
          // #15538: remove from the authoritative D1 record first. If
          // that fails the serving row stays and the delete is refused;
          // if the serving delete then fails, reconcile drops the row.
          const refs = await this.tenantBlobRefs();
          if (refs !== null) {
            this.assertNotFenced();
            try {
              await refs.remove(hash);
            } catch {
              throw tenantDbUnavailable();
            }
          }
          this.commitPoint();
          this.state.storage.sql.exec("DELETE FROM blobs WHERE hash = ?", hash);
          this.commit();
          // The reference is gone, so this user can no longer reach
          // the bytes. Plaintext bytes live under the bare hash and are
          // deduped across users, whose references this DO cannot see,
          // so their R2 object is NOT deleted here: deleting shared
          // bytes would break other users' reads, and reclaiming them
          // is the cross-tenant GC work (#9935 family).
          //
          // Client-encrypted bytes are different (#22238): their key is
          // `cse/<binding>/<hash>`, deduped only within this binding,
          // so this object's `blobs` table is their only possible
          // referencer. Uploads and deletes for this binding run
          // through the same serialized gate, so no upload can race the
          // delete below, and the reference rows are already gone, so
          // no later read can find a reference without bytes. A failed
          // R2 delete leaves an unreachable orphan, never a broken
          // reference; the route reports it as `reclaimed: false`.
          if (!clientSideEncryption) {
            // #29536: release this binding's holder row last. A failed
            // release leaves an extra holder, which only delays GC.
            try {
              await this.blobHolderCall(jurisdiction as Jurisdiction, hash, bindingId, "release");
            } catch {
              // The reference is already gone; the bytes wait for the
              // next holder sync, which retries this release.
              this.setMeta(`${HOLDER_RELEASE_PENDING}${hash}`, "1");
            }
            return json({ hash, deleted: true, reclaimed: false });
          }
          let reclaimed = true;
          try {
            await blobsBindingFor(this.env, jurisdiction as Jurisdiction).delete(
              blobObjectKey(bindingId, hash, clientSideEncryption),
            );
          } catch {
            reclaimed = false;
          }
          return json({ hash, deleted: true, reclaimed });
        });
      }
      const kvMatch = url.pathname.match(/^\/v1\/kv\/([A-Za-z0-9._-]{1,128})$/);
      if (kvMatch && req.method === "PUT") {
        return await this.serializedWrite(async () => {
          const prior = this.state.storage.sql
            .exec("SELECT LENGTH(CAST(value AS BLOB)) AS n FROM kv WHERE key = ?", kvMatch[1])
            .toArray();
          const priorBytes = prior.length === 0 ? 0 : Number(prior[0].n);
          if (prior.length === 0) {
            // The trigger-kept meter's count (#29945), not a count of
            // every key on every new one.
            const meter = readUsageMeter(this.state.storage.sql);
            const keyCount =
              meter?.kvCount ??
              Number(this.state.storage.sql.exec("SELECT COUNT(*) AS n FROM kv").toArray()[0]?.n ?? 0);
            if (keyCount >= 65536) {
              throw new FailClosed(409, "kv_key_limit", "maximum KV key count (65536) reached");
            }
          }
          const headroom = this.kvHeadroom(priorBytes);
          let value: string | null;
          if (headroom === null) {
            const limit = requestBodyLimit(this.env.USER_CEILING_BYTES);
            const declared = req.headers.get("content-length");
            if (declared !== null && Number(declared) > limit) throw bodyTooLarge(limit);
            value = await readTextUpTo(req, limit);
            if (value === null) throw bodyTooLarge(limit);
          } else {
            const declared = req.headers.get("content-length");
            if (declared !== null && Number(declared) > headroom)
              throw this.headroomRefusal(headroom, Number(declared));
            value = await readTextUpTo(req, headroom);
            if (value === null) throw this.headroomRefusal(headroom, headroom + 1);
          }
          await this.admitWrite("write", new TextEncoder().encode(value).byteLength - priorBytes);
          this.commitPoint();
          this.state.storage.sql.exec(
            "INSERT INTO kv (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            kvMatch[1],
            value,
          );
          this.commit();
          return json({ key: kvMatch[1], stored: true });
        });
      }
      if (kvMatch && req.method === "GET") {
        const rows = this.state.storage.sql.exec("SELECT value FROM kv WHERE key = ?", kvMatch[1]).toArray();
        if (rows.length === 0) return json({ error: "not_found" }, 404);
        return json({ key: kvMatch[1], value: String(rows[0].value) });
      }
      if (kvMatch && req.method === "DELETE") {
        return await this.serializedWrite(async () => {
          // Deletes only shrink usage, so they stay available at
          // cap — they are how a capped user recovers headroom.
          const rows = this.state.storage.sql.exec("SELECT key FROM kv WHERE key = ?", kvMatch[1]).toArray();
          if (rows.length === 0) return json({ error: "not_found" }, 404);
          this.commitPoint();
          this.state.storage.sql.exec("DELETE FROM kv WHERE key = ?", kvMatch[1]);
          this.commit();
          return json({ key: kvMatch[1], deleted: true });
        });
      }
      return json({ error: "not_found" }, 404);
    } catch (e) {
      if (e instanceof RetryableRefusal) {
        const response = json(
          { error: e.code, message: e.message, retry_after_seconds: e.retryAfterSeconds },
          e.status,
        );
        response.headers.set("retry-after", String(e.retryAfterSeconds));
        return response;
      }
      if (e instanceof ContractRefusal) {
        return json({ error: e.code, message: e.message, refusal: e.refusal }, e.status);
      }
      if (e instanceof SyncCoordConflict) {
        return json({ error: "sync_session_owned", message: e.message }, 409);
      }
      if (e instanceof FailClosed) return json({ error: e.code, message: e.message }, e.status);
      throw e;
    }
  }
}

/** An ingest outcome as the push leg reports it: the same record
 * the native store returns, JSON-shaped. */
function serializeOutcome(outcome: IngestOutcome): Record<string, unknown> {
  switch (outcome.kind) {
    case "accepted":
      return { kind: "accepted", id: outcome.id, released: outcome.released };
    case "duplicate":
      return { kind: "duplicate", id: outcome.id };
    case "fork":
      return { kind: "fork", author: outcome.author, seq: outcome.seq };
    case "waiting":
      return { kind: "waiting", id: outcome.id };
    case "refused":
      return { kind: "refused", reason: outcome.reason, message: outcome.message };
  }
}

/** The minimal shape of a workerd WebSocket the session transport
 * needs (the package carries no workers-types dependency). */
declare const WebSocketPair: new () => [WsSocketLike, WsSocketLike];

export interface WsSocketLike {
  send(data: Uint8Array): void;
  close(code?: number, reason?: string): void;
  serializeAttachment(value: unknown): void;
  deserializeAttachment(): unknown;
}

/** What a bridge socket carries through hibernation (#15484). The
 * session state itself is too large for an attachment, so it lives
 * in bridge_ws_sessions under `sid`. */
interface BridgeSocketAttachment {
  v: 1;
  sid: string;
  bindingId: string;
  irohHex: string;
}

/** Rows older than this belong to sockets that are long gone. */
const BRIDGE_SESSION_ROW_TTL_MS = 24 * 60 * 60 * 1000;

function readAttachment(socket: WsSocketLike): BridgeSocketAttachment | null {
  let value: unknown;
  try {
    value = socket.deserializeAttachment();
  } catch {
    return null;
  }
  const a = value as Partial<BridgeSocketAttachment> | null;
  if (
    !a ||
    typeof a !== "object" ||
    a.v !== 1 ||
    typeof a.sid !== "string" ||
    typeof a.bindingId !== "string" ||
    typeof a.irohHex !== "string"
  ) {
    return null;
  }
  return a as BridgeSocketAttachment;
}

function sessionErrorFrame(code: string, message: string): Uint8Array {
  const body = new TextEncoder().encode(JSON.stringify({ code, message }));
  const out = new Uint8Array(1 + body.length);
  out[0] = TAG.error;
  out.set(body, 1);
  return out;
}

function closeQuietly(socket: WsSocketLike, code: number, reason: string): void {
  try {
    socket.close(code, reason);
  } catch {
    // Already closed.
  }
}

/** Adapts a hibernating server WebSocket to the bridge session's
 * message transport. The runtime delivers frames to the object's
 * webSocketMessage handler, which hands them here. */
class HibernatingTransport implements FrameTransport {
  private messageCb: ((data: Uint8Array) => void | Promise<void>) | null = null;
  private closeCb: (() => void) | null = null;
  private ended = false;

  constructor(
    private socket: WsSocketLike,
    private onEnd: () => void,
  ) {}

  send(data: Uint8Array): void {
    this.socket.send(data);
  }

  onMessage(cb: (data: Uint8Array) => void | Promise<void>): void {
    this.messageCb = cb;
  }

  onClose(cb: () => void): void {
    this.closeCb = cb;
  }

  /** The session ends it (a named error): close the socket. */
  close(): void {
    this.end();
    closeQuietly(this.socket, 1011, "session_ended");
  }

  /** Hand a frame to the session; settles once it is handled. */
  async deliver(data: Uint8Array): Promise<void> {
    if (this.ended || !this.messageCb) return;
    await this.messageCb(data);
  }

  /** The peer closed or the socket failed. */
  peerClosed(): void {
    this.end();
  }

  private end(): void {
    if (this.ended) return;
    this.ended = true;
    this.closeCb?.();
    this.onEnd();
  }
}
