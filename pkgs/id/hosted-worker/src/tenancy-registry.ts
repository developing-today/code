// The authoritative account/binding reader for the hosted ID world.

import { hexToBytes, verifyEd25519 } from "./ed25519.ts";
import { FailClosed, parseBindingId, parseJurisdiction } from "./routing.ts";
import { tenantWorkerScriptName } from "./tenant-worker-binding.ts";

/** The small D1 statement surface used by the central tenancy registry. */
export interface TenancyRegistryStatement {
  bind(...values: Array<string | number | null>): TenancyRegistryStatement;
  first<T extends Record<string, unknown>>(): Promise<T | null>;
  run?(): Promise<unknown>;
}

/** Central tenancy database binding (D1 in the local Worker harness). */
export interface TenancyDatabase {
  prepare(query: string): TenancyRegistryStatement;
}

export interface RegistryBinding {
  bindingId: string;
  bindingStatus: string;
  accountState: string;
  /** The binding's authoritative Ed25519/Iroh key id from TENANCY_DB. */
  irohId?: string;
  /** The central tenant row's active jurisdiction, when one has been
   * published. The front door uses this as its routing authority. */
  tenantJurisdiction?: string | null;
  /** The provisioned per-tenant D1 id, or null for legacy tenants. */
  tenantDatabaseId?: string | null;
  tenantBackend?: string | null;
  /** The tenant's lifecycle state as the central `tenant_db` row
   * records it (#15538), or null when the binding has no tenant
   * row yet. Present on `binding()` reads; the front door refuses
   * data-plane traffic from it. */
  tenantState?: string | null;
  /** Present only after the target UserDO's imported state was
   * verified and activation succeeded. */
  tenantWorkerActivation?: TenantWorkerActivation | null;
}

export interface TenantWorkerActivation {
  databaseId: string;
  scriptName: string;
  moduleDigest: string;
  stateDigest: string;
  migrationId: string;
  activatedAt: string;
}

/** The lifecycle fields TenantOpsDO publishes to the central
 * `tenant_db` row so the front door can refuse a suspended,
 * export-only or deleted tenant before dispatch (#15538). Provider
 * handles stay in the tenant's own record; the door needs none. */
export interface TenantGateProjection {
  tenantId: string;
  participantKind: string;
  jurisdiction: string;
  backend: string;
  databaseId: string | null;
  state: string;
  schemaVersion: number;
  createdAt: string;
  deletedAt: string | null;
}

/** Where a tenant's event log lives (#15538, migration 0004). The
 * central row is where this fact is read from: 'do' until a
 * verified rehome flips it to 'd1'. */
export type EventLogResidency = "do" | "d1";

export interface EventLogResidencyRecord {
  eventLog: EventLogResidency;
  /** When the flip to 'd1' was recorded; null while DO-resident. */
  rehomedAt: string | null;
}

export interface RegistryAccount {
  accountId: string;
  sub: string;
  state: string;
  tier: string;
}

/** Account values from the authenticated login flow. The caller is responsible
 * for supplying a service-minted accountId and the provider subject that was
 * verified by OIDC/OPAQUE; this writer is not a public route. */
export interface AuthenticatedAccountRecord {
  accountId: string;
  sub: string;
  emailContact: string | null;
  createdAt: string;
  tier: string;
}

/** A first binding after the client-held ID-key proof has been verified. */
export interface VerifiedInitialBinding {
  bindingId: string;
  accountId: string;
  irohId: string;
  boundAt: string;
}

export type ProvisioningBlockReason = "binding_missing" | "binding_not_active" | "account_not_active";

/** Domain prefix of the published rebind record (#2258 §4.4). Mirrors
 * `REBIND_RECORD_DOMAIN` in `pkgs/id/src/hosted_binding.rs`. */
export const REBIND_RECORD_DOMAIN = "id-rebind-record/v1";

/** The two ways a rebind takes effect (#2258 §4.1 and §4.2). */
export type RebindVia = "old-key-signature" | "delayed-rebind";

/** A rebind record as the binding service publishes it (#2258 §4.4,
 * `RebindRecord` in `hosted_binding.rs`): the service signs every
 * field but the two signatures, and the new key countersigns the
 * transfer claim itself. */
export interface SignedRebindRecord {
  rebindId: string;
  bindingId: string;
  /** The previous root public key, 64 lowercase hex characters. */
  oldIrohId: string;
  /** The new root public key, 64 lowercase hex characters. */
  newIrohId: string;
  effectiveAt: string;
  via: RebindVia;
  /** Hex Ed25519 signature by the binding service over
   * {@link rebindRecordCanonicalBytes}. */
  serviceSignature: string;
  /** Hex Ed25519 signature by the new key over
   * {@link rebindRecordCountersignBytes}. */
  newKeyCountersignature: string;
}

/** A binding row after a rebind, with the root key it now carries. */
export interface RebindResult extends RegistryBinding {
  irohId: string;
}

const encoder = new TextEncoder();

/** Length-prefixed canonical bytes: the domain, then each field, each
 * preceded by its UTF-8 byte length as a big-endian u32. The same
 * layout as `canonical_fields` in `hosted_binding.rs`. */
function canonicalFields(domain: string, fields: readonly string[]): Uint8Array {
  const parts = [domain, ...fields].map((field) => encoder.encode(field));
  const out = new Uint8Array(parts.reduce((total, part) => total + 4 + part.length, 0));
  const view = new DataView(out.buffer);
  let offset = 0;
  for (const part of parts) {
    view.setUint32(offset, part.length, false);
    out.set(part, offset + 4);
    offset += 4 + part.length;
  }
  return out;
}

/** The bytes the binding service signs: every record field except the
 * two signatures. */
export function rebindRecordCanonicalBytes(record: SignedRebindRecord): Uint8Array {
  return canonicalFields(REBIND_RECORD_DOMAIN, [
    record.rebindId,
    record.bindingId,
    record.oldIrohId,
    record.newIrohId,
    record.effectiveAt,
    record.via,
  ]);
}

/** The bytes the new key countersigns: this binding, from this old key,
 * to this new key, by this path. */
export function rebindRecordCountersignBytes(record: SignedRebindRecord): Uint8Array {
  return canonicalFields(REBIND_RECORD_DOMAIN, [record.bindingId, record.oldIrohId, record.newIrohId, record.via]);
}

const IROH_ID_RE = /^[0-9a-f]{64}$/;
const SIGNATURE_RE = /^[0-9a-f]{128}$/;

/** True only when the service signature and the new key's
 * countersignature both verify. Malformed hex is false. */
export async function verifyRebindRecord(servicePublicKey: Uint8Array, record: SignedRebindRecord): Promise<boolean> {
  if (
    !(servicePublicKey instanceof Uint8Array) ||
    servicePublicKey.byteLength !== 32 ||
    typeof record !== "object" ||
    record === null ||
    typeof record.serviceSignature !== "string" ||
    typeof record.newKeyCountersignature !== "string" ||
    typeof record.newIrohId !== "string" ||
    !SIGNATURE_RE.test(record.serviceSignature) ||
    !SIGNATURE_RE.test(record.newKeyCountersignature) ||
    !IROH_ID_RE.test(record.newIrohId)
  ) {
    return false;
  }
  const serviceOk = await verifyEd25519(
    servicePublicKey,
    hexToBytes(record.serviceSignature),
    rebindRecordCanonicalBytes(record),
  );
  if (!serviceOk) return false;
  return verifyEd25519(
    hexToBytes(record.newIrohId),
    hexToBytes(record.newKeyCountersignature),
    rebindRecordCountersignBytes(record),
  );
}

function checkRebindRecordShape(record: SignedRebindRecord): string {
  if (
    typeof record !== "object" ||
    record === null ||
    typeof record.rebindId !== "string" ||
    record.rebindId === "" ||
    typeof record.oldIrohId !== "string" ||
    typeof record.newIrohId !== "string" ||
    !IROH_ID_RE.test(record.oldIrohId) ||
    !IROH_ID_RE.test(record.newIrohId) ||
    record.oldIrohId === record.newIrohId ||
    (record.via !== "old-key-signature" && record.via !== "delayed-rebind") ||
    typeof record.effectiveAt !== "string" ||
    !Number.isFinite(Date.parse(record.effectiveAt)) ||
    typeof record.serviceSignature !== "string" ||
    typeof record.newKeyCountersignature !== "string"
  ) {
    throw new FailClosed(400, "invalid_rebind_record", "rebind record is incomplete or malformed");
  }
  try {
    return parseBindingId(typeof record.bindingId === "string" ? record.bindingId : null);
  } catch {
    throw new FailClosed(400, "invalid_rebind_record", "rebind record names no minted binding id");
  }
}

type RegistryRow = Record<string, unknown> & {
  binding_id: string;
  iroh_id?: string | null;
  binding_status: string;
  account_state: string;
  tenant_state?: string | null;
  tenant_jurisdiction?: string | null;
  tenant_database_id?: string | null;
  tenant_backend?: string | null;
  tenant_worker_activation?: string | null;
};

type AccountRow = Record<string, unknown> & {
  account_id: string;
  sub: string;
  state: string;
  tier: string;
};

type BindingDetailsRow = Record<string, unknown> & {
  binding_id: string;
  account_id: string;
  iroh_id: string;
  binding_status: string;
  account_state: string;
};

const LOOKUP_BINDING = `
  SELECT b.binding_id AS binding_id,
         b.iroh_id AS iroh_id,
         b.status AS binding_status,
         a.state AS account_state,
         t.state AS tenant_state,
         t.jurisdiction AS tenant_jurisdiction,
         t.database_id AS tenant_database_id,
         t.backend AS tenant_backend,
         t.tenant_worker_activation AS tenant_worker_activation
    FROM binding b
    JOIN account a ON a.account_id = b.account_id
    LEFT JOIN tenant_db t ON t.tenant_id = b.binding_id
   WHERE b.binding_id = ?
`;

// The central row is keyed by tenant id (= binding id). A lifecycle
// publish also refreshes the backend and D1 id used by the data-plane
// dispatcher; a D1 id is an identifier, never a credential.
const UPSERT_TENANT_GATE = `
  INSERT INTO tenant_db (tenant_id, participant_kind, turso_db_id, turso_db_url, jurisdiction, backend, state, schema_version, created_at, deleted_at, database_id)
  VALUES (?, ?, NULL, NULL, ?, ?, ?, ?, ?, ?, ?)
  ON CONFLICT(tenant_id) DO UPDATE SET
    jurisdiction = excluded.jurisdiction,
    backend = excluded.backend,
    state = excluded.state,
    schema_version = excluded.schema_version,
    deleted_at = excluded.deleted_at,
    database_id = excluded.database_id,
    tenant_worker_activation = CASE
      WHEN tenant_db.database_id IS excluded.database_id THEN tenant_db.tenant_worker_activation
      ELSE NULL
    END
`;

const SET_TENANT_WORKER_ACTIVATION = `
  UPDATE tenant_db SET tenant_worker_activation = ?
   WHERE tenant_id = ? AND backend = 'd1' AND database_id = ?
`;

// The flip moves only the residency columns of an existing central
// row: the lifecycle publish (above) is what creates the row, and a
// tenant that was never published has no residency to flip.
const SET_EVENT_LOG_RESIDENCY = `
  UPDATE tenant_db SET event_log = ?, event_log_rehomed_at = ? WHERE tenant_id = ?
`;

const LOOKUP_EVENT_LOG_RESIDENCY = `
  SELECT event_log, event_log_rehomed_at FROM tenant_db WHERE tenant_id = ?
`;

function validateTenantWorkerActivation(value: TenantWorkerActivation): TenantWorkerActivation {
  if (
    typeof value.databaseId !== "string" ||
    typeof value.scriptName !== "string" ||
    typeof value.moduleDigest !== "string" ||
    typeof value.stateDigest !== "string" ||
    typeof value.migrationId !== "string" ||
    typeof value.activatedAt !== "string"
  ) {
    throw new FailClosed(400, "invalid_worker_activation", "activation proof fields have invalid types");
  }
  let expectedScript: string;
  try {
    expectedScript = tenantWorkerScriptName(value.databaseId);
  } catch {
    throw new FailClosed(400, "invalid_worker_activation", "activation needs a valid D1 database id");
  }
  if (
    value.scriptName !== expectedScript ||
    !/^[0-9a-f]{64}$/.test(value.moduleDigest) ||
    !/^[0-9a-f]{64}$/.test(value.stateDigest) ||
    !/^[A-Za-z0-9._:-]{1,128}$/.test(value.migrationId) ||
    !Number.isFinite(Date.parse(value.activatedAt))
  ) {
    throw new FailClosed(400, "invalid_worker_activation", "activation proof is incomplete or mismatched");
  }
  return {
    databaseId: value.databaseId.toLowerCase(),
    scriptName: expectedScript,
    moduleDigest: value.moduleDigest,
    stateDigest: value.stateDigest,
    migrationId: value.migrationId,
    activatedAt: value.activatedAt,
  };
}

function parseTenantWorkerActivation(raw: unknown, databaseId: string | null): TenantWorkerActivation | null {
  if (raw === null || raw === undefined) return null;
  if (typeof raw !== "string" || databaseId === null) {
    throw new FailClosed(503, "invalid_tenancy_registry_record", "Worker activation has no matching D1 tenant record");
  }
  let value: unknown;
  try {
    value = JSON.parse(raw);
  } catch {
    throw new FailClosed(503, "invalid_tenancy_registry_record", "Worker activation proof is not valid JSON");
  }
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    throw new FailClosed(503, "invalid_tenancy_registry_record", "Worker activation proof is malformed");
  }
  let checked: TenantWorkerActivation;
  try {
    checked = validateTenantWorkerActivation(value as TenantWorkerActivation);
  } catch {
    throw new FailClosed(503, "invalid_tenancy_registry_record", "Worker activation proof is invalid");
  }
  if (checked.databaseId !== databaseId.toLowerCase()) {
    throw new FailClosed(503, "invalid_tenancy_registry_record", "Worker activation proof names another D1 database");
  }
  return checked;
}

function sameTenantWorkerActivation(a: TenantWorkerActivation, b: TenantWorkerActivation): boolean {
  return (
    a.databaseId === b.databaseId &&
    a.scriptName === b.scriptName &&
    a.moduleDigest === b.moduleDigest &&
    a.stateDigest === b.stateDigest &&
    a.migrationId === b.migrationId &&
    a.activatedAt === b.activatedAt
  );
}

const INSERT_ACCOUNT = `
  INSERT INTO account (account_id, sub, email_contact, created_at, state, tier)
  VALUES (?, ?, ?, ?, 'active', ?)
  ON CONFLICT(sub) DO NOTHING
`;

const LOOKUP_ACCOUNT = `
  SELECT account_id, sub, state, tier
    FROM account
   WHERE sub = ?
`;

const INSERT_INITIAL_BINDING = `
  INSERT INTO binding (binding_id, account_id, iroh_id, status, bound_at)
  SELECT ?, a.account_id, ?, 'active', ?
    FROM account AS a
   WHERE a.account_id = ?
     AND a.state = 'active'
     AND NOT EXISTS (
       SELECT 1 FROM binding AS b
        WHERE b.account_id = a.account_id AND b.status = 'active'
     )
  ON CONFLICT(binding_id) DO NOTHING
`;

const LOOKUP_BINDING_DETAILS = `
  SELECT b.binding_id AS binding_id,
         b.account_id AS account_id,
         b.iroh_id AS iroh_id,
         b.status AS binding_status,
         a.state AS account_state
    FROM binding AS b
    JOIN account AS a ON a.account_id = b.account_id
   WHERE b.binding_id = ?
`;

const LOOKUP_ACTIVE_BINDING = `
  SELECT binding_id
    FROM binding
   WHERE account_id = ? AND status = 'active'
   LIMIT 1
`;

// The rebind keeps the binding id (the DO and tenant never move, #2258
// §4) and replaces only the root key, in one statement guarded by
// everything the verified record claims: the row still carries the
// old key, is active or rebind_pending, belongs to an active account,
// and the new key is not reserved by any other live binding.
const APPLY_REBIND = `
  UPDATE binding SET iroh_id = ?, status = 'active'
   WHERE binding_id = ?
     AND iroh_id = ?
     AND status IN ('active', 'rebind_pending')
     AND EXISTS (
       SELECT 1 FROM account AS a
        WHERE a.account_id = binding.account_id AND a.state = 'active'
     )
     AND NOT EXISTS (
       SELECT 1 FROM binding AS other
        WHERE other.iroh_id = ?
          AND other.binding_id <> binding.binding_id
          AND other.status IN ('active', 'rebind_pending')
     )
`;

const LOOKUP_LIVE_KEY_OWNER = `
  SELECT binding_id FROM binding
   WHERE iroh_id = ? AND binding_id <> ? AND status IN ('active', 'rebind_pending')
   LIMIT 1
`;

export class TenancyRegistry {
  constructor(private readonly database?: TenancyDatabase) {}

  /** Read the account identified by its verified provider subject. */
  async accountBySubject(sub: string): Promise<RegistryAccount | null> {
    if (!sub || sub.includes("@")) throw new FailClosed(400, "invalid_account_subject", "provider subject is invalid");
    const database = this.requireDatabase();
    let row: AccountRow | null;
    try {
      row = await database.prepare(LOOKUP_ACCOUNT).bind(sub).first<AccountRow>();
    } catch {
      throw new FailClosed(
        503,
        "tenancy_registry_unavailable",
        "central tenancy registry is unavailable; failing closed",
      );
    }
    if (row === null) return null;
    if (
      typeof row.account_id !== "string" ||
      !row.account_id ||
      row.sub !== sub ||
      typeof row.state !== "string" ||
      typeof row.tier !== "string"
    ) {
      throw new FailClosed(
        503,
        "invalid_tenancy_registry_record",
        "central tenancy registry returned an invalid account record; failing closed",
      );
    }
    return { accountId: row.account_id, sub: row.sub, state: row.state, tier: row.tier };
  }

  /** Read binding details by immutable binding id. */
  async bindingDetails(
    bindingId: string | null,
  ): Promise<(RegistryBinding & { accountId: string; irohId: string }) | null> {
    if (bindingId === null) return null;
    const validated = parseBindingId(bindingId);
    const database = this.requireDatabase();
    let row: BindingDetailsRow | null;
    try {
      row = await database.prepare(LOOKUP_BINDING_DETAILS).bind(validated).first<BindingDetailsRow>();
    } catch {
      throw new FailClosed(
        503,
        "tenancy_registry_unavailable",
        "central tenancy registry is unavailable; failing closed",
      );
    }
    if (row === null) return null;
    if (
      row.binding_id !== validated ||
      typeof row.account_id !== "string" ||
      !row.account_id ||
      typeof row.iroh_id !== "string" ||
      !/^[0-9a-f]{64}$/.test(row.iroh_id) ||
      typeof row.binding_status !== "string" ||
      typeof row.account_state !== "string"
    ) {
      throw new FailClosed(
        503,
        "invalid_tenancy_registry_record",
        "central tenancy registry returned an invalid binding record; failing closed",
      );
    }
    return {
      bindingId: row.binding_id,
      bindingStatus: row.binding_status,
      accountState: row.account_state,
      accountId: row.account_id,
      irohId: row.iroh_id,
    };
  }

  /** Create the central account on first verified sign-in, or return the
   * existing row for the same provider subject. Retries never replace the
   * service-minted id, contact field, tier, or state. */
  async createOrGetAccount(input: AuthenticatedAccountRecord): Promise<RegistryAccount> {
    if (
      typeof input.accountId !== "string" ||
      !input.accountId ||
      typeof input.sub !== "string" ||
      !input.sub ||
      input.sub.includes("@") ||
      typeof input.createdAt !== "string" ||
      !Number.isFinite(Date.parse(input.createdAt)) ||
      typeof input.tier !== "string" ||
      !input.tier ||
      (input.emailContact !== null && typeof input.emailContact !== "string")
    ) {
      throw new FailClosed(400, "invalid_account_record", "authenticated account record is incomplete");
    }
    const database = this.requireDatabase();
    const insert = database
      .prepare(INSERT_ACCOUNT)
      .bind(input.accountId, input.sub, input.emailContact, input.createdAt, input.tier);
    if (!insert.run) {
      throw new FailClosed(
        503,
        "tenancy_registry_unavailable",
        "central tenancy registry cannot write accounts; failing closed",
      );
    }
    try {
      await insert.run();
    } catch {
      // A repeated provider subject is resolved by the read below. A failed
      // insert with no matching row remains fail-closed.
    }

    let row: AccountRow | null;
    try {
      row = await database.prepare(LOOKUP_ACCOUNT).bind(input.sub).first<AccountRow>();
    } catch {
      throw new FailClosed(
        503,
        "tenancy_registry_unavailable",
        "central tenancy registry is unavailable; failing closed",
      );
    }
    if (row === null) {
      throw new FailClosed(
        503,
        "invalid_tenancy_registry_record",
        "account write did not produce an authoritative row; failing closed",
      );
    }
    if (
      typeof row.account_id !== "string" ||
      !row.account_id ||
      typeof row.sub !== "string" ||
      row.sub !== input.sub ||
      typeof row.state !== "string" ||
      typeof row.tier !== "string"
    ) {
      throw new FailClosed(
        503,
        "invalid_tenancy_registry_record",
        "central tenancy registry returned an invalid account record; failing closed",
      );
    }
    return { accountId: row.account_id, sub: row.sub, state: row.state, tier: row.tier };
  }

  /** Persist the first active binding only after the login authorizer has
   * verified the client-held ID-key proof. This storage seam is internal and
   * is not exposed by the Worker fetch router. The schema remains the final
   * authority for binding-id uniqueness and the one-active-binding invariant. */
  async createInitialBinding(input: VerifiedInitialBinding): Promise<RegistryBinding> {
    if (
      typeof input.accountId !== "string" ||
      !input.accountId ||
      typeof input.irohId !== "string" ||
      !IROH_ID_RE.test(input.irohId) ||
      typeof input.boundAt !== "string" ||
      !Number.isFinite(Date.parse(input.boundAt))
    ) {
      throw new FailClosed(400, "invalid_binding_record", "verified binding record is incomplete");
    }
    const bindingId = parseBindingId(input.bindingId);
    const database = this.requireDatabase();
    const insert = database
      .prepare(INSERT_INITIAL_BINDING)
      .bind(bindingId, input.irohId, input.boundAt, input.accountId);
    if (!insert.run) {
      throw new FailClosed(
        503,
        "tenancy_registry_unavailable",
        "central tenancy registry cannot write bindings; failing closed",
      );
    }
    try {
      await insert.run();
    } catch {
      throw new FailClosed(
        503,
        "tenancy_registry_unavailable",
        "central tenancy registry rejected a binding write; failing closed",
      );
    }

    let row: BindingDetailsRow | null;
    try {
      row = await database.prepare(LOOKUP_BINDING_DETAILS).bind(bindingId).first<BindingDetailsRow>();
    } catch {
      throw new FailClosed(
        503,
        "tenancy_registry_unavailable",
        "central tenancy registry is unavailable; failing closed",
      );
    }
    if (row === null) {
      let account: (Record<string, unknown> & { state: string }) | null;
      try {
        account = await database
          .prepare("SELECT state FROM account WHERE account_id = ?")
          .bind(input.accountId)
          .first<Record<string, unknown> & { state: string }>();
      } catch {
        throw new FailClosed(
          503,
          "tenancy_registry_unavailable",
          "central tenancy registry is unavailable; failing closed",
        );
      }
      if (account === null || account.state !== "active") {
        throw new FailClosed(403, "registry_account_inactive", "an active central account is required before binding");
      }
      let existing: Record<string, unknown> | null;
      try {
        existing = await database.prepare(LOOKUP_ACTIVE_BINDING).bind(input.accountId).first<Record<string, unknown>>();
      } catch {
        throw new FailClosed(
          503,
          "tenancy_registry_unavailable",
          "central tenancy registry is unavailable; failing closed",
        );
      }
      if (existing !== null) {
        throw new FailClosed(409, "registry_binding_conflict", "account already has an active binding");
      }
      throw new FailClosed(
        503,
        "invalid_tenancy_registry_record",
        "binding write did not produce an authoritative row; failing closed",
      );
    }
    if (
      row.binding_id !== bindingId ||
      row.account_id !== input.accountId ||
      row.iroh_id !== input.irohId ||
      row.binding_status !== "active" ||
      row.account_state !== "active"
    ) {
      throw new FailClosed(
        409,
        "registry_binding_conflict",
        "binding id already names a different or inactive registry row",
      );
    }
    return { bindingId: row.binding_id, bindingStatus: row.binding_status, accountState: row.account_state };
  }

  /** Apply a rebind the binding service has published (#2258 §4.4).
   * Both signatures are checked before the registry is touched, so an
   * unverified record changes nothing. A verified record replaces the
   * root key in place on its binding and leaves the binding active; the
   * binding id never changes. A retry of an applied record returns the
   * same row. Internal storage seam: no Worker route reaches it. */
  async applyRebind(record: SignedRebindRecord, servicePublicKey: Uint8Array): Promise<RebindResult> {
    const bindingId = checkRebindRecordShape(record);
    if (!(await verifyRebindRecord(servicePublicKey, record))) {
      throw new FailClosed(403, "rebind_record_unverified", "rebind record signatures do not verify; nothing changed");
    }
    const database = this.requireDatabase();
    const update = database.prepare(APPLY_REBIND).bind(record.newIrohId, bindingId, record.oldIrohId, record.newIrohId);
    if (!update.run) {
      throw new FailClosed(
        503,
        "tenancy_registry_unavailable",
        "central tenancy registry cannot write bindings; failing closed",
      );
    }
    try {
      await update.run();
    } catch {
      throw new FailClosed(
        503,
        "tenancy_registry_unavailable",
        "central tenancy registry rejected a rebind write; failing closed",
      );
    }

    const unavailable = () =>
      new FailClosed(503, "tenancy_registry_unavailable", "central tenancy registry is unavailable; failing closed");
    let row: BindingDetailsRow | null;
    try {
      row = await database.prepare(LOOKUP_BINDING_DETAILS).bind(bindingId).first<BindingDetailsRow>();
    } catch {
      throw unavailable();
    }
    if (row === null) {
      throw new FailClosed(404, "registry_binding_missing", "no central binding to rebind");
    }
    if (
      typeof row.iroh_id !== "string" ||
      typeof row.binding_status !== "string" ||
      typeof row.account_state !== "string" ||
      row.binding_id !== bindingId
    ) {
      throw new FailClosed(
        503,
        "invalid_tenancy_registry_record",
        "central tenancy registry returned an invalid binding record; failing closed",
      );
    }
    if (row.account_state !== "active") {
      throw new FailClosed(403, "registry_account_inactive", "an active central account is required to rebind");
    }
    if (row.iroh_id === record.newIrohId && row.binding_status === "active") {
      return {
        bindingId: row.binding_id,
        bindingStatus: row.binding_status,
        accountState: row.account_state,
        irohId: row.iroh_id,
      };
    }
    if (row.binding_status === "superseded") {
      throw new FailClosed(409, "registry_binding_superseded", "a superseded binding cannot be rebound");
    }
    if (row.iroh_id !== record.oldIrohId) {
      throw new FailClosed(409, "registry_rebind_stale", "binding no longer carries the record's old key");
    }
    let owner: Record<string, unknown> | null;
    try {
      owner = await database
        .prepare(LOOKUP_LIVE_KEY_OWNER)
        .bind(record.newIrohId, bindingId)
        .first<Record<string, unknown>>();
    } catch {
      throw unavailable();
    }
    if (owner !== null) {
      throw new FailClosed(409, "registry_rebind_key_conflict", "the new key is held by another live binding");
    }
    throw new FailClosed(
      503,
      "invalid_tenancy_registry_record",
      "rebind write did not produce an authoritative row; failing closed",
    );
  }

  /** Read the central binding and its owning account state. Missing rows
   * return null; database and corrupt-row errors fail closed. */
  async binding(bindingId: string | null): Promise<RegistryBinding | null> {
    if (bindingId === null) return null;
    const validatedBindingId = parseBindingId(bindingId);
    if (!this.database) {
      throw new FailClosed(
        503,
        "tenancy_registry_unavailable",
        "central tenancy registry is not configured; failing closed",
      );
    }

    let row: RegistryRow | null;
    try {
      row = await this.database.prepare(LOOKUP_BINDING).bind(validatedBindingId).first<RegistryRow>();
    } catch {
      throw new FailClosed(
        503,
        "tenancy_registry_unavailable",
        "central tenancy registry is unavailable; failing closed",
      );
    }
    if (row === null) return null;
    const tenantState = row.tenant_state ?? null;
    const tenantJurisdiction = row.tenant_jurisdiction ?? null;
    const tenantDatabaseId = row.tenant_database_id ?? null;
    const tenantBackend = row.tenant_backend ?? null;
    if (
      typeof row.binding_id !== "string" ||
      row.binding_id !== validatedBindingId ||
      typeof row.binding_status !== "string" ||
      typeof row.account_state !== "string" ||
      (tenantState !== null && typeof tenantState !== "string") ||
      (tenantJurisdiction !== null && typeof tenantJurisdiction !== "string") ||
      (tenantDatabaseId !== null && typeof tenantDatabaseId !== "string") ||
      (tenantBackend !== null && typeof tenantBackend !== "string") ||
      (tenantDatabaseId !== null && tenantBackend !== "d1")
    ) {
      throw new FailClosed(
        503,
        "invalid_tenancy_registry_record",
        "central tenancy registry returned an invalid binding record; failing closed",
      );
    }
    const tenantWorkerActivation = parseTenantWorkerActivation(row.tenant_worker_activation ?? null, tenantDatabaseId);
    if (tenantJurisdiction !== null) {
      try {
        parseJurisdiction(tenantJurisdiction);
      } catch {
        throw new FailClosed(
          503,
          "invalid_tenancy_registry_record",
          "central tenancy registry returned an invalid tenant jurisdiction; failing closed",
        );
      }
    }
    const irohId = typeof row.iroh_id === "string" && /^[0-9a-f]{64}$/.test(row.iroh_id) ? row.iroh_id : undefined;
    return {
      bindingId: row.binding_id,
      ...(irohId !== undefined ? { irohId } : {}),
      bindingStatus: row.binding_status,
      accountState: row.account_state,
      tenantJurisdiction,
      tenantState,
      tenantDatabaseId,
      tenantBackend,
      tenantWorkerActivation,
    };
  }

  /** Publish the proof only after the per-tenant Worker accepted and
   * verified the frozen source snapshot. A database-id change clears
   * this proof through the lifecycle upsert above. */
  async publishTenantWorkerActivation(tenantId: string, activation: TenantWorkerActivation): Promise<void> {
    const id = parseBindingId(tenantId);
    const checked = validateTenantWorkerActivation(activation);
    const database = this.requireDatabase();
    const update = database.prepare(SET_TENANT_WORKER_ACTIVATION).bind(JSON.stringify(checked), id, checked.databaseId);
    if (!update.run) {
      throw new FailClosed(
        503,
        "tenancy_registry_unavailable",
        "central tenancy registry cannot write Worker activation; failing closed",
      );
    }
    try {
      await update.run();
    } catch {
      throw new FailClosed(
        503,
        "tenancy_registry_unavailable",
        "central tenancy registry rejected Worker activation; retry",
      );
    }
    const stored = await this.binding(id);
    if (!stored?.tenantWorkerActivation || !sameTenantWorkerActivation(stored.tenantWorkerActivation, checked)) {
      throw new FailClosed(
        503,
        "tenancy_registry_unavailable",
        "central tenancy registry did not record Worker activation; failing closed",
      );
    }
  }

  /** Publish a tenant's lifecycle state to the central row the
   * front door reads (#15538). Throws a retryable 503 when the
   * registry cannot take the write; the caller decides what that
   * means for its own transition. */
  async publishTenantGate(gate: TenantGateProjection): Promise<void> {
    const tenantId = parseBindingId(gate.tenantId);
    const database = this.requireDatabase();
    const upsert = database
      .prepare(UPSERT_TENANT_GATE)
      .bind(
        tenantId,
        gate.participantKind,
        gate.jurisdiction,
        gate.backend,
        gate.state,
        gate.schemaVersion,
        gate.createdAt,
        gate.deletedAt,
        gate.databaseId,
      );
    if (!upsert.run) {
      throw new FailClosed(
        503,
        "tenancy_registry_unavailable",
        "central tenancy registry cannot write tenant state; failing closed",
      );
    }
    try {
      await upsert.run();
    } catch {
      throw new FailClosed(
        503,
        "tenancy_registry_unavailable",
        "central tenancy registry rejected a tenant state write; retry",
      );
    }
  }

  /** Publish where a tenant's event log lives to its central row
   * (#15538). The row must already exist: the lifecycle publish
   * creates it, so a missing row fails closed instead of inventing
   * one. Throws a retryable 503 when the registry cannot take the
   * write. */
  async publishEventLogResidency(tenantId: string, record: EventLogResidencyRecord): Promise<void> {
    const id = parseBindingId(tenantId);
    if (record.eventLog !== "do" && record.eventLog !== "d1") {
      throw new FailClosed(400, "invalid_event_log", "event-log residency must be do or d1");
    }
    if (
      record.rehomedAt !== null &&
      (typeof record.rehomedAt !== "string" || !Number.isFinite(Date.parse(record.rehomedAt)))
    ) {
      throw new FailClosed(400, "invalid_event_log", "event-log rehomedAt must be null or a valid timestamp");
    }
    const database = this.requireDatabase();
    const update = database.prepare(SET_EVENT_LOG_RESIDENCY).bind(record.eventLog, record.rehomedAt, id);
    if (!update.run) {
      throw new FailClosed(
        503,
        "tenancy_registry_unavailable",
        "central tenancy registry cannot write event-log residency; failing closed",
      );
    }
    try {
      await update.run();
    } catch {
      throw new FailClosed(
        503,
        "tenancy_registry_unavailable",
        "central tenancy registry rejected an event-log residency write; retry",
      );
    }
    const stored = await this.eventLogResidency(id);
    if (stored === null || stored.eventLog !== record.eventLog || stored.rehomedAt !== record.rehomedAt) {
      throw new FailClosed(
        503,
        "tenancy_registry_unavailable",
        "central tenancy registry did not record the event-log residency; retry",
      );
    }
  }

  /** Read where a tenant's event log lives from its central row, or
   * null when the tenant has no row. A row whose residency is not
   * do | d1 fails closed. */
  async eventLogResidency(tenantId: string): Promise<EventLogResidencyRecord | null> {
    const id = parseBindingId(tenantId);
    const database = this.requireDatabase();
    let row: Record<string, unknown> | null;
    try {
      row = await database.prepare(LOOKUP_EVENT_LOG_RESIDENCY).bind(id).first<Record<string, unknown>>();
    } catch {
      throw new FailClosed(
        503,
        "tenancy_registry_unavailable",
        "central tenancy registry is unavailable; failing closed",
      );
    }
    if (row === null) return null;
    const eventLog = row.event_log;
    const rehomedAt = row.event_log_rehomed_at ?? null;
    if ((eventLog !== "do" && eventLog !== "d1") || (rehomedAt !== null && typeof rehomedAt !== "string")) {
      throw new FailClosed(
        503,
        "invalid_tenancy_registry_record",
        "central tenancy registry returned an invalid event-log residency; failing closed",
      );
    }
    return { eventLog, rehomedAt };
  }

  private requireDatabase(): TenancyDatabase {
    if (!this.database) {
      throw new FailClosed(
        503,
        "tenancy_registry_unavailable",
        "central tenancy registry is not configured; failing closed",
      );
    }
    return this.database;
  }

  /** Why an account/binding pair cannot start tenant provisioning, or null
   * when both authoritative rows are active. */
  async provisioningBlockReason(bindingId: string | null): Promise<ProvisioningBlockReason | null> {
    const row = await this.binding(bindingId);
    if (row === null) return "binding_missing";
    if (row.bindingStatus !== "active") return "binding_not_active";
    if (row.accountState !== "active") return "account_not_active";
    return null;
  }
}

export const DEFAULT_TENANCY_CACHE_TTL_MS = 30_000;
export const DEFAULT_TENANCY_CACHE_MAX_ENTRIES = 1024;

export interface TenancyCacheStats {
  hits: number;
  misses: number;
  evictions: number;
  size: number;
}

interface TenancyCacheEntry {
  value: RegistryBinding;
  expiresAt: number;
}

/**
 * Opt-in bounded LRU+TTL read-through cache for `TenancyRegistry.binding()` on
 * hot front-door paths. Preserves fail-closed semantics: invalid IDs still throw
 * `FailClosed`, and `null` results or database errors are never cached.
 */
export class CachedTenancyRegistry {
  private readonly ttlMs: number;
  private readonly maxEntries: number;
  private readonly now: () => number;
  private readonly entries = new Map<string, TenancyCacheEntry>();
  private hits = 0;
  private misses = 0;
  private evictions = 0;

  constructor(
    private readonly inner: Pick<TenancyRegistry, "binding">,
    opts: { ttlMs?: number; maxEntries?: number; now?: () => number } = {},
  ) {
    const ttlMs = opts.ttlMs ?? DEFAULT_TENANCY_CACHE_TTL_MS;
    const maxEntries = opts.maxEntries ?? DEFAULT_TENANCY_CACHE_MAX_ENTRIES;
    if (!Number.isSafeInteger(ttlMs) || ttlMs < 1) {
      throw new RangeError(`ttlMs must be a positive safe integer (got ${String(ttlMs)})`);
    }
    if (!Number.isSafeInteger(maxEntries) || maxEntries < 1) {
      throw new RangeError(`maxEntries must be a positive safe integer (got ${String(maxEntries)})`);
    }
    this.ttlMs = ttlMs;
    this.maxEntries = maxEntries;
    this.now = opts.now ?? Date.now;
  }

  async binding(bindingId: string | null): Promise<RegistryBinding | null> {
    if (bindingId === null) return null;
    const validated = parseBindingId(bindingId);
    const now = this.now();
    const cached = this.entries.get(validated);
    if (cached !== undefined) {
      if (cached.expiresAt > now) {
        // Refresh LRU recency on hit.
        this.entries.delete(validated);
        this.entries.set(validated, cached);
        this.hits += 1;
        return cached.value;
      }
      this.entries.delete(validated);
    }
    this.misses += 1;
    const resolved = await this.inner.binding(validated);
    if (resolved !== null) {
      this.entries.delete(validated);
      while (this.entries.size >= this.maxEntries) {
        const oldestKey = this.entries.keys().next().value;
        if (oldestKey === undefined) break;
        this.entries.delete(oldestKey);
        this.evictions += 1;
      }
      this.entries.set(validated, { value: resolved, expiresAt: this.now() + this.ttlMs });
    }
    return resolved;
  }

  invalidate(bindingId: string): boolean {
    return this.entries.delete(bindingId);
  }

  pruneExpired(nowMs: number = this.now()): number {
    let pruned = 0;
    for (const [key, entry] of this.entries) {
      if (entry.expiresAt <= nowMs) {
        this.entries.delete(key);
        pruned += 1;
      }
    }
    return pruned;
  }

  clear(): void {
    this.entries.clear();
  }

  size(): number {
    return this.entries.size;
  }

  getStats(): TenancyCacheStats {
    return {
      hits: this.hits,
      misses: this.misses,
      evictions: this.evictions,
      size: this.entries.size,
    };
  }

  resetStats(): void {
    this.hits = 0;
    this.misses = 0;
    this.evictions = 0;
  }
}
