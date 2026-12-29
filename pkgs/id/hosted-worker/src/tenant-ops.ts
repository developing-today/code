// TenantOpsDO — the provisioning state machine for one tenant
// (component E2 of #9083, issue #12797).
//
// Design record: doc/2026-11-17T16-55-00Z_design_hosted-tenancy-architecture
// section 3 (the DO inventory: one TenantOpsDO per tenant, keyed by
// binding_id, created lazily; "the provisioning state machine (§4):
// serialised transitions, idempotent external effects,
// retry/compensation") and section 4 (the provisioning lifecycle this
// module implements, step for step). The registry row it drives is
// the E1 baseline (tenancy/migrations/0001_tenancy_baseline.sql,
// #12796): `tenant_db`, one row per tenant, tenant_id = binding_id.
//
//   requested ──► db_creating ──► db_ready ──► active
//       │              │               │          │
//       │              └──► failed ◄───┘          ├──► suspended ──► active
//       └──► failed (validation)                  ├──► export_only ──► deleting
//                                                 └──► deleting ──► deleted
//
// (failed is also reachable from db_creating on a permanent provider
// failure; the diagram's failed edges are drawn from requested and
// db_ready's predecessor states — §4 step 4: creation is "retried
// with the same request id until the row is db_ready or failed".)
//
// The rules that make it defensible, and where they live below:
//
//   - The row is the record; the object is the lock. Every route runs
//     inside a per-object serialisation gate, so two concurrent
//     sign-ups for one binding cannot interleave a transition, and
//     the provider seam below is only ever called from inside the
//     gate.
//   - Creation is intent-first. The deterministic request id
//     (provisioningRequestId) is a pure function of the tenant id,
//     and the intent (request id, jurisdiction, tenant_id) is
//     persisted on the row (state db_creating) BEFORE the provider
//     call, so a retry after a crash adopts the existing database
//     instead of creating a second one.
//   - Only the actors §4 names may perform each step. The actor
//     arrives on internal headers set by the tenancy Worker after
//     authentication — the same trust posture as the front door's
//     routing context (never trusted from a client) — and every
//     transition checks the role (and, for owner, that the actor IS
//     this object's binding) before it touches the row.
//   - Deletion is two-phase (§4 step 10): credential revocation
//     first (at deleting), then — after the cooling-off window —
//     the drop, then the tombstone. A half-deleted tenant whose
//     token still works is the failure this ordering prevents; a
//     tenant stuck in deleting has no working credentials, which is
//     the safe half-state.
//   - Suspension must not look like loss: the state route answers
//     in every state, including suspended and export_only.
//
// Seams, stated plainly:
//   - The tenancy SQL handle is the object's SQLite storage with
//     the tenancy migrations applied (the scaffold's local model of
//     the central tenancy DB). The E6 store adapter (#12799's line)
//     is where a Turso-over-HTTP handle plugs in; the machine does
//     not care which side of the seam it is on.
//   - The platform's database API (Turso's management API for the
//     older backends; the Cloudflare D1 API for backend d1, the
//     #15538 target) is the TenantDatabaseProvider interface. A d1
//     row records its D1 database id in `database_id` (migration
//     0003) and no endpoint or credential at all: the Worker binding
//     is the credential boundary. The platform credential that a production provider
//     would hold never leaves the Worker and is referenced by name
//     only; with no provider configured, provisioning and database
//     drops fail closed rather than pretending.
//   - Credential issuance (§4 step 6) is E4's service
//     (credentials.ts), served here under the owner actor: the
//     session this object mints from its authenticated context is
//     the caller's own binding, and the token signer is the
//     TENANT_TOKEN_ISSUER seam — the only seam that handles the
//     opaque token value, failing closed when no signer is bound.
//     Deletion (§4 step 10) also revokes credential metadata
//     directly, because revocation is deletion's first phase.
//   - Identity links (H2, identity-link.ts) are served here under
//     the same owner actor and this object's gate: that module's
//     ceremony relies on the tenancy object's serialisation for
//     interleaving between operations, which is this gate.

import {
  FailClosed,
  parseBindingId,
  parseJurisdiction,
  tenantWorkerStub,
  userStub,
  type Jurisdiction,
  type ObjectNamespaceLike,
  type TenantWorkerNamespaceLike,
} from "./routing.ts";
import { TenancyRegistry, type EventLogResidency, type TenancyDatabase } from "./tenancy-registry.ts";
import { REGISTRY_STAMP_PATH, registryStamp } from "./registry-stamp.ts";
import { issueCredential, revokeCredential, type TenantTokenIssuer } from "./credentials.ts";
import { linkDoor, listIdentityLinks, unlinkDoor, type DoorProof } from "./identity-link.ts";
import { cloudflareD1ProviderFromEnv } from "./d1-provider.ts";
import { tenantWorkerUploaderFromEnv, type TenantWorkerUploadEnv } from "./tenant-worker-upload.ts";
import { HDR_TENANT_DATABASE_ID, tenantWorkerScriptName } from "./tenant-worker-binding.ts";
import { HDR_MIGRATION } from "./migration-fence.ts";
import { HDR_BINDING, HDR_CSE, HDR_JURISDICTION, HDR_ROUTED } from "./user-do.ts";
import { transferTenantWorkerState } from "./tenant-worker-transfer.ts";

export const TENANT_STATES = [
  "requested",
  "db_creating",
  "db_ready",
  "active",
  "suspended",
  "export_only",
  "deleting",
  "deleted",
  "failed",
] as const;
export type TenantState = (typeof TENANT_STATES)[number];

export const PARTICIPANT_KINDS = ["user_hosted", "user_native", "self_hosted_node", "public"] as const;
export type ParticipantKind = (typeof PARTICIPANT_KINDS)[number];

/** Internal headers, set by the tenancy Worker after it has
 * authenticated the caller — the ops analogue of user-do.ts's
 * routing context. Never trusted from a client. */
export const HDR_ACTOR_ROLE = "x-tenancy-actor-role";
export const HDR_ACTOR_ID = "x-tenancy-actor-id";
export const HDR_TRIGGER = "x-tenancy-trigger";

/** §4's actors. owner = the bound binding (the account holder);
 * operator = the operator role; platform = TenantOpsDO itself,
 * holding the platform management credential; trigger = an
 * automated trigger §4 names (abuse / ceiling). */
export type ActorRole = "owner" | "operator" | "platform" | "trigger";
export interface OpsActor {
  role: ActorRole;
  /** owner: the binding_id. operator: the operator's id.
   * platform: "tenant-ops". trigger: the trigger name. */
  id: string;
}

export interface TenantDatabaseHandle {
  dbId: string;
  /** The Turso endpoint. A D1 database has none: the Worker binding
   * is how a tenant path reaches it (#15538), so a D1 provider
   * leaves this unset and the row records no URL. */
  dbUrl?: string;
}

/** The backends a tenant row may name. `d1` is the target, and the
 * request route's default, under the owner ruling of 2026-11-26
 * (#15538: one D1 database per tenant); the rest stay accepted for
 * rows and callers that name them. */
export const TENANT_BACKENDS = ["turso", "redb", "k8s_tiered", "d1"] as const;
export type TenantBackend = (typeof TENANT_BACKENDS)[number];

/** A provider failure. `retryable` distinguishes a transient
 * provider fault (retry with the same request id) from a permanent
 * refusal (the tenant fails, with compensation). Errors that are
 * not ProviderErrors are treated as retryable: an unknown fault
 * must not fail a tenant permanently on a guess. */
export class ProviderError extends Error {
  readonly retryable: boolean;
  constructor(message: string, retryable: boolean) {
    super(message);
    this.name = "ProviderError";
    this.retryable = retryable;
  }
}

/** The platform's database provider (the Turso management API, or
 * the Cloudflare D1 API for backend d1). Every operation is idempotent, because the state
 * machine retries: createDatabase under a request id that already
 * has a database returns THAT database; dropDatabase of a missing
 * database is a no-op success. */
export interface TenantDatabaseProvider {
  createDatabase(intent: {
    requestId: string;
    tenantId: string;
    jurisdiction: Jurisdiction;
    /** Which kind of database to create. The provider for a d1
     * tenant creates a D1 database through the platform's account
     * API; that credential never leaves the provider. */
    backend: TenantBackend;
  }): Promise<TenantDatabaseHandle>;
  /** The database created under an intent, if one exists. This is
   * the adoption lookup: after a crash or a lost response, the
   * machine finds the database its intent already made. */
  findDatabase(requestId: string): Promise<TenantDatabaseHandle | null>;
  dropDatabase(dbId: string): Promise<void>;
}

/** The deterministic provisioning request id for a tenant. Pure in
 * the tenant id, so the intent needs no storage of its own: any
 * retry, in any process, recomputes the same id and the provider
 * call under it adopts rather than duplicates (§4: "retried with
 * the same request id"). */
export function provisioningRequestId(tenantId: string): string {
  return `tenant-db:${tenantId}`;
}

/** Bounded in-call create attempts. A retryable failure that
 * outlasts them leaves the row db_creating — never failed on a
 * transient fault — and the next provision call continues with the
 * same request id. */
export const MAX_CREATE_ATTEMPTS = 3;

/** Default cooling-off window before a deletion completes (§4
 * step 10 names the window, not its length; the deployment may
 * override it with TENANT_DELETION_COOLING_OFF_MS). */
export const DEFAULT_COOLING_OFF_MS = 24 * 60 * 60 * 1000;

interface SqlStorage {
  exec(query: string, ...params: unknown[]): { toArray(): Record<string, unknown>[] };
}
interface DOState {
  id: { name?: string; jurisdiction?: string };
  storage: { sql: SqlStorage };
  blockConcurrencyWhile<T>(fn: () => Promise<T>): Promise<T>;
}
interface Env extends TenantWorkerUploadEnv {
  TENANT_DB_PROVIDER?: TenantDatabaseProvider;
  /** The Cloudflare account the D1 provider creates tenant databases
   * in (a plain var). With the token below it builds the D1 provider
   * when no TENANT_DB_PROVIDER is injected (d1-provider.ts). */
  D1_PROVISIONING_ACCOUNT_ID?: string;
  /** The account-level API token, a Worker secret referenced by name
   * only. Held by the tenancy plane alone (#15538). */
  D1_PROVISIONING_API_TOKEN?: string;
  TENANT_DELETION_COOLING_OFF_MS?: string;
  TENANCY_DB?: TenancyDatabase;
  /** The currently authoritative shared UserDO namespace and the
   * per-tenant WFP namespace used by the platform transfer coordinator. */
  USERS?: ObjectNamespaceLike;
  TENANT_WORKERS?: TenantWorkerNamespaceLike;
  /** The E4 token signer (§7: the only seam that handles the
   * opaque token value). Unset keeps credential issuance failing
   * closed; revocation does not need it. */
  TENANT_TOKEN_ISSUER?: TenantTokenIssuer;
  /** Dedicated HMAC-SHA256 key used to verify server-minted,
   * single-use OIDC callback proofs for /v1/tenant/identity-links*.
   * Unset keeps identity-link mutations failing closed (503). */
  IDENTITY_LINK_PROOF_KEY?: string;
}

export interface SignedDoorProof extends DoorProof {
  nonce: string;
  expiresAt: string;
  mac: string;
}

const DOOR_PROOF_VERSION = "id.door-proof.v1";
const DOOR_PROOF_DEFAULT_TTL_MS = 5 * 60 * 1000;
const DOOR_PROOF_MAX_TTL_MS = 15 * 60 * 1000;
const DOOR_PROOF_NONCE_RE = /^[A-Za-z0-9_-]{16,128}$/;
const DOOR_PROOF_MAC_RE = /^[0-9a-f]{64}$/;
const DOOR_PROOF_KEY_CACHE_MAX = 8;
const REVOKE_CONCURRENCY = 8;
const TEXT_ENCODER = new TextEncoder();
const TEXT_DECODER = new TextDecoder();
const doorProofKeyCache = new Map<string, Promise<CryptoKey>>();

function getDoorProofKey(secret: string): Promise<CryptoKey> {
  const cached = doorProofKeyCache.get(secret);
  if (cached) return cached;
  if (doorProofKeyCache.size >= DOOR_PROOF_KEY_CACHE_MAX) {
    const oldest = doorProofKeyCache.keys().next().value;
    if (oldest !== undefined) doorProofKeyCache.delete(oldest);
  }
  const pending = crypto.subtle
    .importKey("raw", TEXT_ENCODER.encode(secret) as BufferSource, { name: "HMAC", hash: "SHA-256" }, false, ["sign"])
    .catch((err) => {
      doorProofKeyCache.delete(secret);
      throw err;
    });
  doorProofKeyCache.set(secret, pending);
  return pending;
}

async function doorProofMacHex(
  secret: string,
  bindingId: string,
  door: string,
  providerSub: string,
  nonce: string,
  expiresAt: string,
): Promise<string> {
  const key = await getDoorProofKey(secret);
  const message = `${DOOR_PROOF_VERSION}|${bindingId}|${door}|${providerSub}|${nonce}|${expiresAt}`;
  const sig = await crypto.subtle.sign("HMAC", key, TEXT_ENCODER.encode(message) as BufferSource);
  return Array.from(new Uint8Array(sig), (b) => b.toString(16).padStart(2, "0")).join("");
}

function timingSafeEqualHex(a: string, b: string): boolean {
  if (a.length !== b.length) return false;
  let diff = 0;
  for (let i = 0; i < a.length; i++) diff |= a.charCodeAt(i) ^ b.charCodeAt(i);
  return diff === 0;
}

export async function mintDoorProof(
  key: string,
  input: {
    bindingId: string;
    door: string;
    providerSub: string;
    nonce?: string;
    expiresAt?: string;
  },
): Promise<SignedDoorProof> {
  const nonce =
    input.nonce ??
    Array.from(crypto.getRandomValues(new Uint8Array(16)), (b) => b.toString(16).padStart(2, "0")).join("");
  const expiresAt = input.expiresAt ?? new Date(Date.now() + DOOR_PROOF_DEFAULT_TTL_MS).toISOString();
  const mac = await doorProofMacHex(key, input.bindingId, input.door, input.providerSub, nonce, expiresAt);
  return { door: input.door, providerSub: input.providerSub, nonce, expiresAt, mac };
}

async function transferControlCall(
  stub: { fetch(req: Request): Promise<Response> },
  path: string,
  tenantId: string,
  jurisdiction: Jurisdiction,
  clientSideEncryption: boolean | undefined,
  databaseId: string | null,
  body?: Record<string, unknown>,
): Promise<Record<string, unknown>> {
  const headers = new Headers({
    [HDR_BINDING]: tenantId,
    [HDR_JURISDICTION]: jurisdiction,
    [HDR_ROUTED]: "restricted",
    [HDR_MIGRATION]: "1",
  });
  // Unknown source CSE is not false: omit the optional identity assertion
  // until the bound source state or migration snapshot supplies it.
  if (clientSideEncryption !== undefined) headers.set(HDR_CSE, clientSideEncryption ? "1" : "0");
  if (databaseId !== null) headers.set(HDR_TENANT_DATABASE_ID, databaseId);
  const response = await stub.fetch(
    new Request(`https://tenant-worker.internal${path}`, {
      method: body === undefined ? "GET" : "POST",
      headers,
      ...(body === undefined ? {} : { body: JSON.stringify(body) }),
    }),
  );
  const value = (await response.json().catch(() => null)) as unknown;
  if (!response.ok || typeof value !== "object" || value === null || Array.isArray(value)) {
    const code =
      typeof value === "object" && value !== null && "error" in value && typeof value.error === "string"
        ? value.error
        : response.status;
    throw new FailClosed(503, "tenant_worker_transfer_failed", `${path} failed: ${String(code)}`);
  }
  return value as Record<string, unknown>;
}

async function transferSourceState(
  stub: { fetch(req: Request): Promise<Response> },
  tenantId: string,
  jurisdiction: Jurisdiction,
): Promise<Record<string, unknown>> {
  const headers = new Headers({
    [HDR_BINDING]: tenantId,
    [HDR_JURISDICTION]: jurisdiction,
    [HDR_ROUTED]: "restricted",
  });
  const response = await stub.fetch(new Request("https://tenant-worker.internal/v1/state", { headers }));
  const value = (await response.json().catch(() => null)) as unknown;
  if (!response.ok || typeof value !== "object" || value === null || Array.isArray(value)) {
    throw new FailClosed(503, "tenant_worker_transfer_failed", "source UserDO state is unavailable");
  }
  return value as Record<string, unknown>;
}

interface TenantRow {
  tenant_id: string;
  participant_kind: string;
  turso_db_id: string | null;
  turso_db_url: string | null;
  /** The D1 database id (migration 0003). Set only on d1 rows. */
  database_id: string | null;
  /** Where the event log lives (migration 0004): do | d1. */
  event_log: EventLogResidency;
  /** When the flip to d1 was recorded (migration 0004). */
  event_log_rehomed_at: string | null;
  jurisdiction: string;
  backend: string;
  state: TenantState;
  schema_version: number;
  created_at: string;
  deleted_at: string | null;
}

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json" },
  });
}

/** The columns a created database is recorded in. A d1 row records
 * the D1 database id in `database_id` and nothing else: there is no
 * endpoint and no per-tenant credential to keep (#15538). Every
 * other backend keeps the Turso columns it always used. */
function databaseColumns(row: TenantRow, handle: TenantDatabaseHandle): Record<string, unknown> {
  if (row.backend === "d1") return { database_id: handle.dbId };
  return { turso_db_id: handle.dbId, turso_db_url: handle.dbUrl ?? null };
}

/** The database a row names, whichever column holds it. Deletion
 * drops exactly this. */
function storedDatabaseId(row: TenantRow): string | null {
  return row.backend === "d1" ? (row.database_id ?? null) : row.turso_db_id;
}

function rowView(row: TenantRow): Record<string, unknown> {
  return {
    tenant_id: row.tenant_id,
    state: row.state,
    participant_kind: row.participant_kind,
    jurisdiction: row.jurisdiction,
    backend: row.backend,
    turso_db_id: row.turso_db_id,
    turso_db_url: row.turso_db_url,
    database_id: row.database_id ?? null,
    event_log: row.event_log,
    event_log_rehomed_at: row.event_log_rehomed_at ?? null,
    schema_version: row.schema_version,
    created_at: row.created_at,
    deleted_at: row.deleted_at,
  };
}

/** The verified rehome's report, as d1-rehome.ts returns it: counts
 * of events replayed in the snapshot and the delta, and of authors
 * compared. A flip without one is refused: the report is the record
 * that the replay ran and its comparison passed. */
function rehomeReport(raw: unknown): { snapshot: number; delta: number; authors: number } {
  const fields = ["snapshot", "delta", "authors"] as const;
  if (typeof raw !== "object" || raw === null || Array.isArray(raw)) {
    throw new FailClosed(400, "rehome_report_missing", "event-log flip: a verified rehome report is required");
  }
  const record = raw as Record<string, unknown>;
  const out = { snapshot: 0, delta: 0, authors: 0 };
  for (const field of fields) {
    const value = record[field];
    if (typeof value !== "number" || !Number.isSafeInteger(value) || value < 0) {
      throw new FailClosed(
        400,
        "rehome_report_missing",
        `event-log flip: the rehome report's ${field} must be a non-negative integer`,
      );
    }
    out[field] = value;
  }
  return out;
}

export class TenantOpsDO {
  private state: DOState;
  private env: Env;
  private ready: Promise<void>;
  private gate: Promise<void> = Promise.resolve();
  /** The tenant this object serves: its name is the binding_id
   * (§3: keyed by binding_id). Null when the name is not a minted
   * binding id — every route then fails closed. */
  private tenantId: string | null;
  private schemaPresent = false;

  constructor(state: DOState, env: Env) {
    this.state = state;
    this.env = env;
    try {
      this.tenantId = parseBindingId(state.id.name ?? null);
    } catch {
      this.tenantId = null;
    }
    // The object's own journal. The tenancy tables are NOT created
    // here: they belong to the tenancy migrations, applied to this
    // storage by the migration runner (in tests, by the harness),
    // and a missing tenancy schema fails closed below rather than
    // being silently improvised.
    this.ready = state.blockConcurrencyWhile(async () => {
      const sql = this.state.storage.sql;
      sql.exec("CREATE TABLE IF NOT EXISTS ops_meta (name TEXT PRIMARY KEY, value TEXT NOT NULL)");
      sql.exec(
        "CREATE TABLE IF NOT EXISTS ops_journal (seq INTEGER PRIMARY KEY AUTOINCREMENT, at TEXT NOT NULL, event TEXT NOT NULL, from_state TEXT, to_state TEXT, actor_role TEXT NOT NULL, actor_id TEXT NOT NULL, detail TEXT)",
      );
      sql.exec(
        "CREATE TABLE IF NOT EXISTS consumed_door_proofs (nonce TEXT PRIMARY KEY, expires_at_ms INTEGER NOT NULL)",
      );
      sql.exec("CREATE INDEX IF NOT EXISTS consumed_door_proofs_expires ON consumed_door_proofs (expires_at_ms)");
      const found = sql.exec("SELECT name FROM sqlite_master WHERE type = 'table' AND name = 'tenant_db'").toArray();
      this.schemaPresent = found.length > 0;
    });
  }

  // -- plumbing ----------------------------------------------------

  private sql(): SqlStorage {
    return this.state.storage.sql;
  }

  /** The serialisation gate (§3/§4: "the object is the lock").
   * Every route runs inside it, so transitions for one tenant can
   * never interleave — including across the provider call, which is
   * exactly where a second sign-up would otherwise slip in. */
  private async serialized<T>(fn: () => Promise<T>): Promise<T> {
    let release!: () => void;
    const next = new Promise<void>((resolve) => {
      release = resolve;
    });
    const prev = this.gate;
    this.gate = next;
    await prev;
    try {
      return await fn();
    } finally {
      release();
    }
  }

  private meta(name: string): string | null {
    const rows = this.sql().exec("SELECT value FROM ops_meta WHERE name = ?", name).toArray();
    return rows.length > 0 ? String(rows[0].value) : null;
  }

  private setMeta(name: string, value: string): void {
    this.sql().exec(
      "INSERT INTO ops_meta (name, value) VALUES (?, ?) ON CONFLICT(name) DO UPDATE SET value = excluded.value",
      name,
      value,
    );
  }

  private journal(
    at: string,
    event: string,
    from: TenantState | null,
    to: TenantState | null,
    actor: OpsActor,
    detail?: Record<string, unknown>,
  ): void {
    this.sql().exec(
      "INSERT INTO ops_journal (at, event, from_state, to_state, actor_role, actor_id, detail) VALUES (?, ?, ?, ?, ?, ?, ?)",
      at,
      event,
      from,
      to,
      actor.role,
      actor.id,
      detail === undefined ? null : JSON.stringify(detail),
    );
  }

  private row(): TenantRow | null {
    const rows = this.sql().exec("SELECT * FROM tenant_db WHERE tenant_id = ?", this.tenantId).toArray();
    return rows.length > 0 ? (rows[0] as unknown as TenantRow) : null;
  }

  /** Publish the row's lifecycle state to the central registry the
   * front door reads (#15538). Ordering keeps the door on the safe
   * side: a transition that restricts the tenant (suspend,
   * export-only, deleting, deleted) publishes BEFORE it records
   * here, so a failed publish changes nothing; one that lifts a
   * restriction (activate, resume) records here first, and its
   * idempotent retry publishes again. Either way a lagging central
   * row can only refuse traffic the tenant may have, never admit
   * traffic it may not. */
  private async publishGate(
    row: TenantRow,
    state: TenantState = row.state,
    deletedAt: string | null = row.deleted_at,
  ): Promise<void> {
    await new TenancyRegistry(this.env.TENANCY_DB).publishTenantGate({
      tenantId: row.tenant_id,
      participantKind: row.participant_kind,
      jurisdiction: row.jurisdiction,
      backend: row.backend,
      databaseId: row.backend === "d1" ? row.database_id : null,
      state,
      schemaVersion: row.schema_version,
      createdAt: row.created_at,
      deletedAt,
    });
  }

  private setState(row: TenantRow, to: TenantState, extra: Record<string, unknown> = {}): TenantRow {
    const sets = ["state = ?"];
    const params: unknown[] = [to];
    for (const [column, value] of Object.entries(extra)) {
      sets.push(`${column} = ?`);
      params.push(value);
    }
    params.push(row.tenant_id);
    this.sql().exec(`UPDATE tenant_db SET ${sets.join(", ")} WHERE tenant_id = ?`, ...params);
    return { ...row, ...extra, state: to };
  }

  private actor(req: Request): OpsActor {
    const role = req.headers.get(HDR_ACTOR_ROLE);
    const id = req.headers.get(HDR_ACTOR_ID);
    if (role === null || id === null || id === "") {
      throw new FailClosed(401, "missing_actor", "no authenticated actor on this request; failing closed");
    }
    if (role === "owner" || role === "operator" || role === "platform") {
      return { role, id };
    }
    if (role === "trigger") {
      const trigger = req.headers.get(HDR_TRIGGER);
      if (trigger !== "abuse" && trigger !== "ceiling") {
        throw new FailClosed(401, "invalid_actor", "a trigger actor must name a trigger §4 names (abuse | ceiling)");
      }
      return { role, id: trigger };
    }
    throw new FailClosed(401, "invalid_actor", `unknown actor role ${JSON.stringify(role)}; failing closed`);
  }

  /** The §4 role check. `owner` must be THIS tenant's binding —
   * an owner of some other binding is not an actor here at all. */
  private requireActor(actor: OpsActor, allowed: ActorRole[], step: string): void {
    if (!allowed.includes(actor.role)) {
      throw new FailClosed(
        403,
        "actor_not_permitted",
        `${step}: §4 does not name the ${actor.role} actor for this step; failing closed`,
      );
    }
    if (actor.role === "owner" && actor.id !== this.tenantId) {
      throw new FailClosed(
        403,
        "actor_not_permitted",
        `${step}: the owner actor is not this tenant's binding; failing closed`,
      );
    }
  }

  private requireRow(step: string): TenantRow {
    const row = this.row();
    if (row === null) {
      throw new FailClosed(404, "tenant_not_requested", `${step}: no tenant row exists for this binding`);
    }
    return row;
  }

  private requireState(row: TenantRow, states: TenantState[], step: string): void {
    if (!states.includes(row.state)) {
      throw new FailClosed(
        409,
        "invalid_transition",
        `${step}: tenant is ${row.state}; §4 allows this step only from ${states.join(" | ")}`,
      );
    }
  }

  private provider(step: string): TenantDatabaseProvider {
    const provider = this.env.TENANT_DB_PROVIDER ?? cloudflareD1ProviderFromEnv(this.env);
    if (!provider) {
      throw new FailClosed(
        503,
        "provider_unavailable",
        `${step}: no database provider is configured; the platform credential never leaves the Worker and none is bound here — failing closed`,
      );
    }
    return provider;
  }

  private coolingOffMs(): number {
    const raw = this.env.TENANT_DELETION_COOLING_OFF_MS;
    if (raw === undefined || raw === "") return DEFAULT_COOLING_OFF_MS;
    const trimmed = raw.trim();
    const n = /^\d+$/.test(trimmed) ? Number(trimmed) : Number.NaN;
    if (!Number.isSafeInteger(n) || n < 0) {
      throw new FailClosed(
        500,
        "cooling_off_misconfigured",
        "TENANT_DELETION_COOLING_OFF_MS is not a non-negative integer; deletion fails closed",
      );
    }
    return n;
  }

  private async body(req: Request): Promise<Record<string, unknown>> {
    const maxBytes = 16 * 1024;
    const declared = req.headers.get("content-length");
    if (declared !== null) {
      if (!/^\d+$/.test(declared.trim())) {
        throw new FailClosed(400, "invalid_body", "content-length must be a non-negative integer");
      }
      if (Number(declared.trim()) > maxBytes) {
        throw new FailClosed(413, "body_too_large", "request body exceeds 16 KiB limit");
      }
    }
    let text: string;
    if (req.body && typeof req.body.getReader === "function") {
      const reader = req.body.getReader();
      const chunks: Uint8Array[] = [];
      let total = 0;
      for (;;) {
        const { done, value } = await reader.read();
        if (done) break;
        total += value.byteLength;
        if (total > maxBytes) {
          await reader.cancel().catch(() => {});
          throw new FailClosed(413, "body_too_large", "request body exceeds 16 KiB limit");
        }
        chunks.push(value);
      }
      const merged = new Uint8Array(total);
      let off = 0;
      for (const ch of chunks) {
        merged.set(ch, off);
        off += ch.byteLength;
      }
      text = TEXT_DECODER.decode(merged);
    } else {
      text = await req.text();
      if (TEXT_ENCODER.encode(text).byteLength > maxBytes) {
        throw new FailClosed(413, "body_too_large", "request body exceeds 16 KiB limit");
      }
    }
    if (text === "") return {};
    try {
      const parsed: unknown = JSON.parse(text);
      if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) {
        throw new FailClosed(400, "invalid_body", "request body must be a JSON object");
      }
      return parsed as Record<string, unknown>;
    } catch (e) {
      if (e instanceof FailClosed) throw e;
      throw new FailClosed(400, "invalid_body", "request body is not valid JSON");
    }
  }

  /** Caller-supplied internal clock (the tenancy Worker's), so
   * time-bearing steps are deterministic under test; ignored for
   * external front-door requests so owners cannot bypass cooling-off. */
  private at(body: Record<string, unknown>, req?: Request): string {
    if (req?.headers.get("x-hosted-front-door") === "1") {
      return new Date().toISOString();
    }
    const raw = body.at;
    if (raw === undefined) return new Date().toISOString();
    if (typeof raw !== "string" || Number.isNaN(Date.parse(raw))) {
      throw new FailClosed(400, "invalid_body", "at must be an ISO-8601 timestamp string");
    }
    return raw;
  }

  // -- §4 steps ------------------------------------------------------

  /** The jurisdiction a tenant request records (#5523, design
   * #2283 §2: never from the caller). The front door reaches this
   * object only through the jurisdiction-restricted stub, so the
   * object's own runtime jurisdiction IS the routed one and wins:
   * a body that names another is refused, and a body that names
   * none takes the routed value. Only where the runtime reports no
   * jurisdiction (local workerd, the test harness) does the body's
   * value stand, still through the closed vocabulary. */
  private requestJurisdiction(body: { jurisdiction?: unknown }): Jurisdiction {
    const claimed = typeof body.jurisdiction === "string" ? body.jurisdiction : null;
    const runtime = this.state.id.jurisdiction;
    if (runtime === undefined || runtime === "") return parseJurisdiction(claimed);
    const routed = parseJurisdiction(runtime);
    if (claimed !== null && claimed !== routed) {
      throw new FailClosed(
        403,
        "jurisdiction_mismatch",
        "the requested jurisdiction differs from the jurisdiction this tenant is routed to; failing closed",
      );
    }
    return routed;
  }

  /** Steps 1–3 (signup + binding ceremony are upstream; this is
   * the tenant request they enable): record the row `requested`
   * with its intent, then validate. A tenant whose account is not
   * active, or whose binding is missing or not active, fails validation ON the row (§4's
   * requested ──► failed edge) — and no database is ever created
   * before a binding exists. Idempotent: a repeat request returns
   * the existing row, whatever state it has reached. */
  private async request(req: Request): Promise<Response> {
    const actor = this.actor(req);
    this.requireActor(actor, ["owner"], "tenant request");
    const body = await this.body(req);
    const at = this.at(body, req);
    const existing = this.row();
    if (existing !== null) return json(rowView(existing));

    const fromFrontDoor = req.headers.get("x-hosted-front-door") === "1";
    const jurisdiction = this.requestJurisdiction(body);
    const participantKind = body.participantKind ?? "user_hosted";
    if (!(PARTICIPANT_KINDS as readonly unknown[]).includes(participantKind)) {
      throw new FailClosed(400, "invalid_body", `participantKind must be one of ${PARTICIPANT_KINDS.join(" | ")}`);
    }
    if (fromFrontDoor && participantKind !== "user_hosted") {
      throw new FailClosed(403, "participant_kind_not_permitted", "owners may only request user_hosted tenants");
    }
    // d1 is the default: the owner ruling of 2026-11-26 (#15538)
    // supersedes Turso targets, tenant data included. The older
    // backends stay accepted when a caller names them internally.
    const backend = body.backend ?? "d1";
    if (!(TENANT_BACKENDS as readonly unknown[]).includes(backend)) {
      throw new FailClosed(400, "invalid_body", `backend must be one of ${TENANT_BACKENDS.join(" | ")}`);
    }
    if (fromFrontDoor && backend !== "d1") {
      throw new FailClosed(403, "backend_not_permitted", "owners may only request d1 tenants");
    }
    // Intent first: the row, carrying the deterministic request
    // id's inputs (tenant, jurisdiction), exists before any
    // provider call can happen.
    this.sql().exec(
      "INSERT INTO tenant_db (tenant_id, participant_kind, turso_db_id, turso_db_url, jurisdiction, backend, state, schema_version, created_at, deleted_at) VALUES (?, ?, NULL, NULL, ?, ?, 'requested', 0, ?, NULL)",
      this.tenantId,
      participantKind,
      jurisdiction,
      backend,
      at,
    );
    let row = this.requireRow("tenant request");
    this.journal(at, "requested", null, "requested", actor, {
      request_id: provisioningRequestId(row.tenant_id),
      jurisdiction,
    });
    const reason = await new TenancyRegistry(this.env.TENANCY_DB).provisioningBlockReason(this.tenantId);
    if (reason !== null) {
      row = this.setState(row, "failed");
      this.journal(at, "failed", "requested", "failed", actor, { reason });
    }
    return json(rowView(row));
  }

  /** Step 4: database creation. TenantOpsDO only, holding the
   * platform credential (via the provider seam). Intent-first and
   * idempotent: adopt before creating, retry retryable failures
   * with the same request id, and on a permanent failure check
   * once more for a database the intent already made before
   * failing the tenant — adoption is the compensation that leaves
   * no orphan and no duplicate. */
  private async provision(req: Request): Promise<Response> {
    const actor = this.actor(req);
    this.requireActor(actor, ["platform"], "database creation");
    const at = this.at(await this.body(req));
    let row = this.requireRow("database creation");
    if (
      row.state === "db_ready" ||
      row.state === "active" ||
      row.state === "suspended" ||
      row.state === "export_only"
    ) {
      return json(rowView(row)); // already provisioned: idempotent no-op
    }
    this.requireState(row, ["requested", "db_creating"], "database creation");
    const provider = this.provider("database creation");
    if (row.state === "requested") {
      row = this.setState(row, "db_creating");
      this.journal(at, "db_creating", "requested", "db_creating", actor, {
        request_id: provisioningRequestId(row.tenant_id),
      });
    }
    const requestId = provisioningRequestId(row.tenant_id);
    const intent = {
      requestId,
      tenantId: row.tenant_id,
      jurisdiction: row.jurisdiction as Jurisdiction,
      backend: row.backend as TenantBackend,
    };

    const adopted = await provider.findDatabase(requestId);
    if (adopted !== null) {
      row = this.setState(row, "db_ready", databaseColumns(row, adopted));
      this.journal(at, "db_ready", "db_creating", "db_ready", actor, { adopted: true });
      return json(rowView(row));
    }
    for (let attempt = 1; attempt <= MAX_CREATE_ATTEMPTS; attempt++) {
      try {
        const handle = await provider.createDatabase(intent);
        row = this.setState(row, "db_ready", databaseColumns(row, handle));
        this.journal(at, "db_ready", "db_creating", "db_ready", actor, { attempt });
        return json(rowView(row));
      } catch (e) {
        const retryable = !(e instanceof ProviderError) || e.retryable;
        // The create may have landed despite the error (a lost
        // response is the normal shape of this): look before
        // deciding anything.
        const landed = await provider.findDatabase(requestId);
        if (landed !== null) {
          row = this.setState(row, "db_ready", databaseColumns(row, landed));
          this.journal(at, "db_ready", "db_creating", "db_ready", actor, { adopted: true, attempt });
          return json(rowView(row));
        }
        if (!retryable) {
          row = this.setState(row, "failed");
          this.journal(at, "failed", "db_creating", "failed", actor, {
            reason: "provider_refused",
            attempt,
          });
          return json(rowView(row));
        }
        this.journal(at, "create_attempt_failed", "db_creating", "db_creating", actor, {
          attempt,
          retryable: true,
        });
      }
    }
    // Retryable failures outlasted the in-call attempts: stay
    // db_creating. The next provision call resumes with the same
    // request id — the tenant is never failed on a transient fault.
    return json({ ...rowView(row), provisioning: "in_progress" }, 202);
  }

  /** #20353: upload a row-bound tenant script on the platform control path.
   * The owner entrypoint never mints this role. An upload receipt records only
   * code/binding delivery: retained-state transfer must still precede routing.
   * The per-object gate holds across the API call, serializing retries. */
  private async uploadWorker(req: Request): Promise<Response> {
    const actor = this.actor(req);
    this.requireActor(actor, ["platform"], "tenant Worker upload");
    const at = this.at(await this.body(req));
    const row = this.requireRow("tenant Worker upload");
    this.requireState(row, ["db_ready", "active", "suspended", "export_only"], "tenant Worker upload");
    if (row.backend !== "d1" || row.database_id === null) {
      throw new FailClosed(
        409,
        "tenant_worker_database_missing",
        "tenant Worker upload requires this tenant's provisioned D1 database",
      );
    }
    const jurisdiction = parseJurisdiction(row.jurisdiction);
    const scriptName = tenantWorkerScriptName(row.database_id);
    const uploader = tenantWorkerUploaderFromEnv(this.env);
    if (!uploader) {
      throw new FailClosed(503, "tenant_worker_upload_unavailable", "no platform tenant Worker uploader is configured");
    }
    const registry = new TenancyRegistry(this.env.TENANCY_DB);
    const existingActivation = (await registry.binding(row.tenant_id))?.tenantWorkerActivation ?? null;
    let candidateModuleDigest: string;
    try {
      candidateModuleDigest = await uploader.moduleDigest();
    } catch {
      throw new FailClosed(
        503,
        "tenant_worker_upload_unavailable",
        "the tenant Worker module digest could not be verified before upload",
      );
    }
    if (!/^[0-9a-f]{64}$/.test(candidateModuleDigest)) {
      throw new FailClosed(503, "tenant_worker_upload_unavailable", "the tenant Worker module digest is malformed");
    }
    if (
      existingActivation !== null &&
      (existingActivation.databaseId !== row.database_id.toLowerCase() || existingActivation.scriptName !== scriptName)
    ) {
      throw new FailClosed(
        409,
        "tenant_worker_activation_mismatch",
        "the existing activation does not match this tenant's deterministic script",
      );
    }
    // A WFP namespace has one deterministic script name and the front door
    // routes by D1 id. Replacing its code while the old proof is active would
    // make the old route point at unverified code if transfer later fails.
    // Keep the current route authoritative until versioned scripts can be
    // switched atomically with a new central proof.
    if (existingActivation !== null && existingActivation.moduleDigest !== candidateModuleDigest) {
      throw new FailClosed(
        409,
        "tenant_worker_module_update_requires_versioned_script",
        "an active tenant Worker cannot change modules until a versioned script route is available",
      );
    }
    const receipt = await uploader.upload({
      tenantId: row.tenant_id,
      databaseId: row.database_id,
      jurisdiction,
    });
    if (
      !receipt ||
      receipt.tenantId !== row.tenant_id ||
      receipt.databaseId !== row.database_id.toLowerCase() ||
      receipt.jurisdiction !== row.jurisdiction ||
      receipt.scriptName !== scriptName ||
      typeof receipt.moduleDigest !== "string" ||
      !/^[0-9a-f]{64}$/.test(receipt.moduleDigest) ||
      receipt.moduleDigest !== candidateModuleDigest
    ) {
      throw new FailClosed(
        503,
        "tenant_worker_upload_mismatch",
        "the upload receipt does not match this tenant's database and script",
      );
    }
    this.setMeta("tenant_worker_uploaded", JSON.stringify(receipt));
    this.journal(at, "tenant_worker_uploaded", row.state, row.state, actor, { ...receipt });
    if (!this.env.USERS) {
      throw new FailClosed(503, "tenant_worker_transfer_failed", "the previous UserDO namespace is unavailable");
    }
    const source = userStub(this.env.USERS, row.tenant_id, jurisdiction);
    const target = tenantWorkerStub(this.env.TENANT_WORKERS, row.database_id);
    let clientSideEncryption: boolean | undefined;
    const activation = await transferTenantWorkerState(
      {
        tenantId: row.tenant_id,
        databaseId: row.database_id,
        jurisdiction,
        moduleDigest: receipt.moduleDigest,
        activatedAt: at,
      },
      {
        sourceState: async () => {
          const state = await transferSourceState(source, row.tenant_id, jurisdiction);
          if (typeof state.client_side_encryption === "boolean") clientSideEncryption = state.client_side_encryption;
          return state;
        },
        sourceFence: () =>
          transferControlCall(source, "/v1/migration/fence", row.tenant_id, jurisdiction, clientSideEncryption, null),
        sourceControl: async (path, body) => {
          const result = await transferControlCall(
            source,
            path,
            row.tenant_id,
            jurisdiction,
            clientSideEncryption,
            null,
            body,
          );
          if (
            path === "/v1/migration/snapshot" &&
            result.binding_id === row.tenant_id &&
            result.migration_id === body.migration_id &&
            typeof result.client_side_encryption === "boolean"
          ) {
            clientSideEncryption = result.client_side_encryption;
          }
          return result;
        },
        targetControl: (path, body) => {
          if (clientSideEncryption === undefined) {
            throw new FailClosed(503, "tenant_worker_transfer_failed", "source CSE identity is unproven");
          }
          return transferControlCall(
            target,
            path,
            row.tenant_id,
            jurisdiction,
            clientSideEncryption,
            row.database_id,
            body,
          );
        },
        publish: (proof) => registry.publishTenantWorkerActivation(row.tenant_id, proof),
      },
    );
    this.journal(at, "tenant_worker_activated", row.state, row.state, actor, { ...activation });
    return json({ uploaded: receipt, activated: true, activation });
  }

  /** Step 5's signal: the TenantDO has bootstrapped the tenant
   * schema (its own idempotent bootstrap, in user-do.ts). The ops
   * object only records the observation — activation (§4 step 7)
   * is refused until it exists. */
  private async bootstrapObserved(req: Request): Promise<Response> {
    const actor = this.actor(req);
    this.requireActor(actor, ["platform"], "schema bootstrap observation");
    const body = await this.body(req);
    const at = this.at(body);
    const row = this.requireRow("schema bootstrap observation");
    this.requireState(row, ["db_ready", "active"], "schema bootstrap observation");
    this.setMeta("schema_bootstrap_observed", "1");
    if (body.schemaVersion !== undefined) {
      if (!Number.isInteger(body.schemaVersion) || (body.schemaVersion as number) < 0) {
        throw new FailClosed(400, "invalid_body", "schemaVersion must be a non-negative integer");
      }
      this.setState(row, row.state, { schema_version: body.schemaVersion });
    }
    this.journal(at, "schema_bootstrap_observed", row.state, row.state, actor);
    return json(rowView(this.requireRow("schema bootstrap observation")));
  }

  /** Step 7: activation, once schema bootstrap has been observed. */
  private async activate(req: Request): Promise<Response> {
    const actor = this.actor(req);
    this.requireActor(actor, ["platform"], "activation");
    const at = this.at(await this.body(req));
    let row = this.requireRow("activation");
    if (row.state === "active") {
      await this.publishGate(row);
      return json(rowView(row));
    }
    this.requireState(row, ["db_ready"], "activation");
    if (this.meta("schema_bootstrap_observed") !== "1") {
      throw new FailClosed(
        409,
        "bootstrap_not_observed",
        "activation: §4 step 7 requires schema bootstrap to have been observed first",
      );
    }
    row = this.setState(row, "active");
    this.journal(at, "active", "db_ready", "active", actor);
    await this.publishGate(row);
    return json(rowView(row));
  }

  /** Step 8: suspension — operator role, or an abuse/ceiling
   * trigger. Reversible (resume below); data is untouched and
   * existing tokens expire on their own TTL (E4's surface). */
  private async suspend(req: Request): Promise<Response> {
    const actor = this.actor(req);
    this.requireActor(actor, ["operator", "trigger"], "suspension");
    const at = this.at(await this.body(req));
    let row = this.requireRow("suspension");
    if (row.state === "suspended") {
      await this.publishGate(row);
      return json(rowView(row));
    }
    this.requireState(row, ["active"], "suspension");
    await this.publishGate(row, "suspended");
    row = this.setState(row, "suspended");
    this.journal(at, "suspended", "active", "suspended", actor);
    return json(rowView(row));
  }

  /** Suspension reversed: suspended ──► active (operator only —
   * the role that may suspend is the role that may lift it). */
  private async resume(req: Request): Promise<Response> {
    const actor = this.actor(req);
    this.requireActor(actor, ["operator"], "resume");
    const at = this.at(await this.body(req));
    let row = this.requireRow("resume");
    if (row.state === "active") {
      await this.publishGate(row);
      return json(rowView(row));
    }
    this.requireState(row, ["suspended"], "resume");
    row = this.setState(row, "active");
    this.journal(at, "active", "suspended", "active", actor);
    await this.publishGate(row);
    return json(rowView(row));
  }

  /** Step 9: export-only — a user request (owner), an operator
   * forcing it, or the ceiling trigger. Reads and export stay;
   * writes refuse (the rule #3811 states, enforced on the data
   * plane). Abuse may suspend, but §4 does not name it here. */
  private async exportOnly(req: Request): Promise<Response> {
    const actor = this.actor(req);
    this.requireActor(actor, ["owner", "operator", "trigger"], "export-only");
    if (actor.role === "trigger" && actor.id !== "ceiling") {
      throw new FailClosed(
        403,
        "actor_not_permitted",
        "export-only: §4 names the ceiling trigger here, not abuse; failing closed",
      );
    }
    const at = this.at(await this.body(req), req);
    let row = this.requireRow("export-only");
    if (row.state === "export_only") {
      await this.publishGate(row);
      return json(rowView(row));
    }
    if (actor.role === "owner" && row.state === "suspended") {
      throw new FailClosed(
        403,
        "actor_not_permitted",
        "export-only: owners cannot self-transition a suspended tenant to export_only",
      );
    }
    this.requireState(row, ["active", "suspended"], "export-only");
    const from = row.state;
    await this.publishGate(row, "export_only");
    row = this.setState(row, "export_only");
    this.journal(at, "export_only", from, "export_only", actor);
    return json(rowView(row));
  }

  /** Step 10: deletion, two-phase. Initiation (the account
   * holder, from export_only) revokes every credential FIRST and
   * opens the cooling-off window. Completion — the same route,
   * once the window has elapsed — drops the database and writes
   * the tombstone; the tenancy rows are retained. A failed drop
   * leaves the tenant in deleting with its credentials already
   * revoked: the safe half-state. */
  private async delete(req: Request): Promise<Response> {
    const actor = this.actor(req);
    const body = await this.body(req);
    const at = this.at(body, req);
    let row = this.requireRow("deletion");
    if (row.state === "deleted") {
      await this.publishGate(row);
      return json(rowView(row));
    }
    if (row.state !== "deleting") {
      this.requireActor(actor, ["owner"], "deletion");
      this.requireState(row, ["export_only"], "deletion");
      // The door refuses the tenant before anything here moves.
      await this.publishGate(row, "deleting");
      // Phase 1: revoke every live credential through revokeCredential() so
      // any configured upstream TokenIssuer also revokes its jti.
      const liveCreds = this.sql()
        .exec("SELECT credential_id FROM credential WHERE tenant_id = ? AND revoked_at IS NULL", row.tenant_id)
        .toArray();
      const revokeAt = new Date(at);
      const tenancySql = this.tenancySql();
      for (let i = 0; i < liveCreds.length; i += REVOKE_CONCURRENCY) {
        const batch = liveCreds.slice(i, i + REVOKE_CONCURRENCY);
        await Promise.all(
          batch.map((cred) =>
            revokeCredential(tenancySql, String(cred.credential_id), this.env.TENANT_TOKEN_ISSUER, revokeAt),
          ),
        );
      }
      this.setMeta("deletion_requested_at", at);
      row = this.setState(row, "deleting");
      this.journal(at, "deleting", "export_only", "deleting", actor, { phase: "revoked" });
      return json(rowView(row));
    }
    // Completion: the holder who opened the window, or the
    // platform driving its own sweep — nobody else.
    this.requireActor(actor, ["owner", "platform"], "deletion completion");
    const requestedAt = this.meta("deletion_requested_at");
    const windowMs = this.coolingOffMs();
    // A missing or unreadable start time cannot prove the window
    // elapsed, so it refuses: NaN would otherwise compare false and
    // let the drop through at once.
    const elapsedMs = requestedAt === null ? Number.NaN : Date.parse(at) - Date.parse(requestedAt);
    if (!Number.isFinite(elapsedMs)) {
      throw new FailClosed(
        409,
        "cooling_off_unproven",
        "deletion: the recorded deletion request time is missing or unreadable, so the cooling-off window (§4 step 10) cannot be shown to have elapsed; the tenant stays in deleting with its credentials revoked",
      );
    }
    if (elapsedMs < windowMs) {
      throw new FailClosed(
        409,
        "cooling_off",
        "deletion: the cooling-off window (§4 step 10) has not elapsed; the tenant stays in deleting with its credentials revoked",
      );
    }
    // Phase 2: the drop. Only the platform credential may drop a
    // database, and it acts through the provider seam.
    const dbId = storedDatabaseId(row);
    if (dbId !== null) {
      const provider = this.provider("deletion");
      await provider.dropDatabase(dbId);
    }
    await this.publishGate(row, "deleted", at);
    row = this.setState(row, "deleted", { deleted_at: at });
    this.journal(at, "deleted", "deleting", "deleted", actor, { phase: "dropped" });
    return json(rowView(row));
  }

  /** #15538: flip the tenant's event log from its Durable Object to
   * its D1 database, after a verified rehome. The rehome itself runs
   * where the log lives (d1-rehome.ts: replay, then compare canonical
   * shapes and sync sets, refusing on any difference); this route
   * records its outcome. Only the platform actor runs a rehome, so
   * only it may flip, and only for a d1 tenant whose log is still
   * DO-resident and which is active or suspended.
   *
   * The body carries the rehome's report ({snapshot, delta, authors},
   * counts of what was replayed), journaled with the flip. Ordering
   * keeps one residency authoritative: the central row is published
   * first, so a failed publish changes nothing and the rehome's
   * result can simply be recorded again; the local row follows, and
   * a repeat after the flip republishes the same fact. The DO's
   * event tables are not touched here: they drain only after one
   * retention interval from `event_log_rehomed_at`. */
  private async flipEventLog(req: Request): Promise<Response> {
    const actor = this.actor(req);
    this.requireActor(actor, ["platform"], "event-log flip");
    const body = await this.body(req);
    const at = this.at(body);
    let row = this.requireRow("event-log flip");
    const registry = new TenancyRegistry(this.env.TENANCY_DB);
    if (row.event_log === "d1") {
      await registry.publishEventLogResidency(row.tenant_id, {
        eventLog: "d1",
        rehomedAt: row.event_log_rehomed_at ?? null,
      });
      return json(rowView(row));
    }
    if (row.backend !== "d1") {
      throw new FailClosed(
        409,
        "not_a_d1_tenant",
        `event-log flip: tenant backend is ${row.backend}; only a d1 tenant's log can move to D1`,
      );
    }
    this.requireState(row, ["active", "suspended"], "event-log flip");
    const report = rehomeReport(body.report);
    await registry.publishEventLogResidency(row.tenant_id, { eventLog: "d1", rehomedAt: at });
    row = this.setState(row, row.state, { event_log: "d1", event_log_rehomed_at: at });
    this.journal(at, "event_log_d1", row.state, row.state, actor, { rehome: report });
    return json(rowView(row));
  }

  /** The row, readable in every state — a suspended or
   * export-only tenant's state must never look like loss (§4). */
  /** The tenant's central registry stamp, for its own tenant Worker
   * script's UserDO, which has no TENANCY_DB (#30203). Answered only
   * for the database id the row names: a stamp is a digest of the
   * row, and it is null for any other database. */
  private async registryStampRead(req: Request): Promise<Response> {
    // Only a tenant script's UserDO asks; a client through the front
    // door is answered as for any unknown tenancy path.
    if (req.headers.get("x-hosted-front-door") === "1") {
      return json({ error: "not_found" }, 404);
    }
    if (!this.env.TENANCY_DB) {
      throw new FailClosed(503, "tenancy_db_unavailable", "the central registry is not bound");
    }
    const asked = (req.headers.get(HDR_TENANT_DATABASE_ID) ?? "").toLowerCase();
    const row = await new TenancyRegistry(this.env.TENANCY_DB).binding(this.tenantId as string);
    const named = (row?.tenantDatabaseId ?? "").toLowerCase();
    const stamp = row !== null && asked !== "" && named === asked ? await registryStamp(row) : null;
    return json({ stamp });
  }

  private async getState(req: Request): Promise<Response> {
    const actor = this.actor(req);
    this.requireActor(actor, ["owner", "operator", "platform"], "state read");
    return json(rowView(this.requireRow("state read")));
  }

  // -- served tenancy services (E4 credentials, H2 identity links) --

  /** The tenancy SQL seam the E4/H2 modules speak, over this
   * object's storage — the same handle the state machine uses. */
  private tenancySql() {
    const sql = this.sql();
    return {
      exec(query: string, ...params: (string | null)[]) {
        return sql.exec(query, ...params);
      },
    };
  }

  /** The account this object's binding belongs to, from the
   * binding row the tenancy tables carry. The E4/H2 ceremonies
   * take the session's account as an input; here it is resolved
   * from the one authoritative row, never from the request. A
   * missing row means this object's store does not carry the
   * tenancy record the front door's registry already vouched
   * for — fail closed rather than invent a session. */
  private accountId(step: string): string {
    const rows = this.sql().exec("SELECT account_id FROM binding WHERE binding_id = ?", this.tenantId).toArray();
    if (rows.length === 0 || typeof rows[0].account_id !== "string") {
      throw new FailClosed(
        503,
        "binding_row_missing",
        `${step}: no binding row for this tenant in the tenancy store; failing closed`,
      );
    }
    return rows[0].account_id as string;
  }

  private issuer(step: string): TenantTokenIssuer {
    const issuer = this.env.TENANT_TOKEN_ISSUER;
    if (!issuer) {
      throw new FailClosed(
        503,
        "token_issuer_unavailable",
        `${step}: no tenant token issuer is configured; the signer never leaves the Worker and none is bound here — failing closed`,
      );
    }
    return issuer;
  }

  /** §4 step 6 (E4): mint a scoped, short-TTL credential for the
   * caller's own active tenant. The session is minted here from
   * the authenticated owner actor — live, and for this object's
   * binding only — so the module's state checks (§7) are the
   * only gates left, and their refusals map to statuses without
   * ever minting. */
  private async issueCredentialRoute(req: Request): Promise<Response> {
    const actor = this.actor(req);
    this.requireActor(actor, ["owner"], "credential issuance");
    const body = await this.body(req);
    const scope = typeof body.scope === "string" ? body.scope : "";
    const issuer = this.issuer("credential issuance");
    const result = await issueCredential(
      this.tenancySql(),
      { accountId: this.accountId("credential issuance"), bindingId: this.tenantId!, live: true },
      scope,
      { issuer },
    );
    if (!result.ok) {
      const status =
        result.reason === "invalid_scope"
          ? 400
          : result.reason === "not_owner"
            ? 403
            : result.reason === "session_not_live"
              ? 401
              : 409;
      throw new FailClosed(status, result.reason, `credential issuance refused: ${result.reason}`);
    }
    return json({
      credential_id: result.credentialId,
      token: result.token,
      audience: result.audience,
      scope: result.scope,
      expires_at: result.expiresAt,
    });
  }

  /** E4 revocation: one of the caller's OWN credentials, by its
   * metadata handle. A credential id that names another tenant's
   * row answers exactly like an unknown id — this route neither
   * revokes nor confirms across tenants. */
  private async revokeCredentialRoute(req: Request): Promise<Response> {
    const actor = this.actor(req);
    this.requireActor(actor, ["owner"], "credential revocation");
    const body = await this.body(req);
    const at = this.at(body, req);
    const credentialId = body.credentialId;
    if (typeof credentialId !== "string" || credentialId === "") {
      throw new FailClosed(400, "invalid_body", "credentialId must be a non-empty string");
    }
    const rows = this.sql().exec("SELECT tenant_id FROM credential WHERE credential_id = ?", credentialId).toArray();
    if (rows.length === 0 || rows[0].tenant_id !== this.tenantId) {
      throw new FailClosed(404, "credential_not_found", "no credential with that id exists for this tenant");
    }
    await revokeCredential(this.tenancySql(), credentialId, this.env.TENANT_TOKEN_ISSUER, new Date(at));
    return json({ credential_id: credentialId, revoked: true });
  }

  /** H2: the session both identity-link routes act on — the
   * authenticated owner's own account and binding, resolved
   * from the tenancy rows (see accountId). */
  private linkSession(step: string): { accountId: string; bindingId: string } {
    return { accountId: this.accountId(step), bindingId: this.tenantId! };
  }

  private async listIdentityLinksRoute(req: Request): Promise<Response> {
    const actor = this.actor(req);
    this.requireActor(actor, ["owner"], "identity link list");
    const session = this.linkSession("identity link list");
    return json({ links: listIdentityLinks(this.tenancySql(), session.accountId) });
  }

  private async proof(body: Record<string, unknown>, field: string): Promise<DoorProof> {
    const raw = body[field];
    if (typeof raw !== "object" || raw === null || Array.isArray(raw)) {
      throw new FailClosed(400, "invalid_body", `${field} must be an object naming a door and its subject`);
    }
    const { door, providerSub, nonce, expiresAt, mac } = raw as Record<string, unknown>;
    if (typeof door !== "string" || door === "" || typeof providerSub !== "string" || providerSub === "") {
      throw new FailClosed(400, "invalid_body", `${field}.door and ${field}.providerSub must be non-empty strings`);
    }
    const secret = this.env.IDENTITY_LINK_PROOF_KEY;
    if (typeof secret !== "string" || secret.length === 0) {
      throw new FailClosed(
        503,
        "door_proof_unavailable",
        "IDENTITY_LINK_PROOF_KEY is not configured; identity-link mutations fail closed",
      );
    }
    if (
      typeof nonce !== "string" ||
      !DOOR_PROOF_NONCE_RE.test(nonce) ||
      typeof expiresAt !== "string" ||
      typeof mac !== "string" ||
      !DOOR_PROOF_MAC_RE.test(mac)
    ) {
      throw new FailClosed(403, "door_proof_invalid", `${field} is missing a valid signed callback proof`);
    }
    const nowMs = Date.now();
    const expiresMs = Date.parse(expiresAt);
    if (!Number.isFinite(expiresMs) || nowMs >= expiresMs || expiresMs - nowMs > DOOR_PROOF_MAX_TTL_MS) {
      throw new FailClosed(403, "door_proof_invalid", `${field} proof is expired or outside the allowed lifetime`);
    }
    const expected = await doorProofMacHex(secret, this.tenantId!, door, providerSub, nonce, expiresAt);
    if (!timingSafeEqualHex(mac, expected)) {
      throw new FailClosed(403, "door_proof_invalid", `${field} proof signature did not verify for this binding`);
    }
    this.sql().exec("DELETE FROM consumed_door_proofs WHERE expires_at_ms <= ?", nowMs);
    const seen = this.sql().exec("SELECT nonce FROM consumed_door_proofs WHERE nonce = ?", nonce).toArray();
    if (seen.length > 0) {
      throw new FailClosed(403, "door_proof_replayed", `${field} proof nonce has already been consumed`);
    }
    this.sql().exec("INSERT INTO consumed_door_proofs (nonce, expires_at_ms) VALUES (?, ?)", nonce, expiresMs);
    return { door, providerSub };
  }

  /** H2 link: a completed upstream login on a new door (the
   * proof, supplied by the caller's SSO flow) is linked to the
   * session's own account — the module's ceremony refuses every
   * other shape, and its refusals map to statuses here. */
  private async linkDoorRoute(req: Request): Promise<Response> {
    const actor = this.actor(req);
    this.requireActor(actor, ["owner"], "identity link");
    const body = await this.body(req);
    const proof = await this.proof(body, "proof");
    const result = linkDoor(this.tenancySql(), this.linkSession("identity link"), proof);
    if (!result.ok) {
      const status =
        result.reason === "bad_door"
          ? 400
          : result.reason === "account_not_found"
            ? 404
            : result.reason === "actor_not_account_binding"
              ? 403
              : 409;
      throw new FailClosed(status, result.reason, `identity link refused: ${result.reason}`);
    }
    return json({ link: result.link });
  }

  /** H2 unlink, with the last-door guard: the account's single
   * active door can only be swapped, never dropped, and a
   * supplied replacement is linked first or nothing changes
   * (the module's ceremony, served as-is). */
  private async unlinkDoorRoute(req: Request): Promise<Response> {
    const actor = this.actor(req);
    this.requireActor(actor, ["owner"], "identity unlink");
    const body = await this.body(req);
    if (typeof body.door !== "string" || body.door === "") {
      throw new FailClosed(400, "invalid_body", "door must be a non-empty string");
    }
    const replacement = body.replacement === undefined ? undefined : await this.proof(body, "replacement");
    const result = unlinkDoor(this.tenancySql(), this.linkSession("identity unlink"), body.door, {}, replacement);
    if (!result.ok) {
      const status =
        result.reason === "bad_door"
          ? 400
          : result.reason === "account_not_found" || result.reason === "link_not_active"
            ? 404
            : result.reason === "actor_not_account_binding"
              ? 403
              : 409;
      throw new FailClosed(status, result.reason, `identity unlink refused: ${result.reason}`);
    }
    return json({ unlinked: result.unlinked, replacement: result.replacement });
  }

  async fetch(req: Request): Promise<Response> {
    await this.ready;
    return this.serialized(async () => {
      try {
        if (this.tenantId === null) {
          throw new FailClosed(401, "invalid_binding", "this object's name is not a minted binding id; failing closed");
        }
        if (!this.schemaPresent) {
          throw new FailClosed(
            503,
            "tenancy_schema_missing",
            "the tenancy migrations have not been applied to this object's storage; failing closed",
          );
        }
        const path = new URL(req.url).pathname;
        const route = `${req.method} ${path}`;
        switch (route) {
          case "POST /v1/tenant/request":
            return await this.request(req);
          case "POST /v1/tenant/provision":
            return await this.provision(req);
          case "POST /v1/tenant/worker/upload":
            return await this.uploadWorker(req);
          case "POST /v1/tenant/bootstrap-observed":
            return await this.bootstrapObserved(req);
          case "POST /v1/tenant/activate":
            return await this.activate(req);
          case "POST /v1/tenant/suspend":
            return await this.suspend(req);
          case "POST /v1/tenant/resume":
            return await this.resume(req);
          case "POST /v1/tenant/export-only":
            return await this.exportOnly(req);
          case "POST /v1/tenant/delete":
            return await this.delete(req);
          case "POST /v1/tenant/event-log/flip":
            return await this.flipEventLog(req);
          case "GET /v1/tenant/state":
            return await this.getState(req);
          case `GET ${REGISTRY_STAMP_PATH}`:
            return await this.registryStampRead(req);
          case "POST /v1/tenant/credentials":
            return await this.issueCredentialRoute(req);
          case "POST /v1/tenant/credentials/revoke":
            return await this.revokeCredentialRoute(req);
          case "GET /v1/tenant/identity-links":
            return await this.listIdentityLinksRoute(req);
          case "POST /v1/tenant/identity-links":
            return await this.linkDoorRoute(req);
          case "POST /v1/tenant/identity-links/unlink":
            return await this.unlinkDoorRoute(req);
          default:
            return json({ error: "not_found" }, 404);
        }
      } catch (e) {
        if (e instanceof FailClosed) return json({ error: e.code, message: e.message }, e.status);
        throw e;
      }
    });
  }
}
