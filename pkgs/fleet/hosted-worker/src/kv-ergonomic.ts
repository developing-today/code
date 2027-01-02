// Ergonomic fleet-kv operations (get, set, list, delete, namespaces, grants)
// shared between HTTP (/v1/kv/{get,set,list,delete,namespaces,grants}) and
// MCP (fleet.kv.{get,set,list,delete,namespaces,grants}).
//
// Security invariant: EVERY operation executes exclusively through catalogued
// statements in src/kv-catalog.json via ensureKvMigrated + authorizeKvStatements
// + checkKvScopes + runKvTransaction, preserving all tenancy, private-scope,
// writer-identity, and blob-threshold boundaries.

import { sha256Hex, type AuthDeps, type CallerContext } from "./auth.ts";
import { FailClosed } from "./errors.ts";
import { KV_REGISTRY } from "./kv-blobs.ts";
import {
  KV_CATALOG,
  authorizeKvStatements,
  checkKvScopes,
  ensureKvMigrated,
  privateScopePrefix,
  runKvTransaction,
  type KvPrimary,
  type KvStatement,
  type KvValue,
} from "./kv-door.ts";

const CATALOG_BY_NAME = new Map(KV_CATALOG.statements.map((s) => [s.name, s]));

function catalogStmt(name: string): { sql: string; args: number } {
  const entry = CATALOG_BY_NAME.get(name);
  if (!entry) {
    throw new FailClosed(500, "kv_catalog_missing", `fleet-kv catalogue is missing statement ${name}`);
  }
  return { sql: entry.sql, args: entry.args };
}

function kvPrimaryFrom(deps: AuthDeps): KvPrimary {
  if (!deps.kvPrimary) {
    throw new FailClosed(503, "kv_primary_not_configured", "this deployment has no fleet-kv primary configured");
  }
  return deps.kvPrimary;
}

const hrText = (value: string): KvValue => ({ type: "text", value });
const hrInt = (value: number): KvValue => ({ type: "integer", value: String(Math.trunc(value)) });
const hrBlob = (base64: string): KvValue => ({ type: "blob", base64 });

function bytesToBase64(bytes: Uint8Array): string {
  let bin = "";
  for (let i = 0; i < bytes.length; i++) {
    bin += String.fromCharCode(bytes[i]!);
  }
  return btoa(bin);
}

function base64ToBytes(b64: string): Uint8Array {
  const clean = b64.replace(/\s+/g, "");
  if (clean === "") return new Uint8Array(0);
  let bin: string;
  try {
    bin = atob(clean);
  } catch {
    throw new FailClosed(400, "invalid_args", "value_base64 is not valid base64");
  }
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) {
    out[i] = bin.charCodeAt(i);
  }
  return out;
}

function utf8ToBase64(value: string): string {
  return bytesToBase64(new TextEncoder().encode(value));
}

function decodeCellText(cell: unknown): string | null {
  if (typeof cell !== "object" || cell === null) return null;
  const rec = cell as Record<string, unknown>;
  return rec.type === "text" && typeof rec.value === "string" ? rec.value : null;
}

function decodeCellInt(cell: unknown): number | null {
  if (typeof cell !== "object" || cell === null) return null;
  const rec = cell as Record<string, unknown>;
  if (rec.type === "integer" && typeof rec.value === "string" && /^-?\d+$/.test(rec.value)) {
    return Number(rec.value);
  }
  return null;
}

function decodeCellBlobBase64(cell: unknown): string {
  if (typeof cell !== "object" || cell === null) return "";
  const rec = cell as Record<string, unknown>;
  if (rec.type === "blob" && typeof rec.base64 === "string") return rec.base64;
  if (rec.type === "text" && typeof rec.value === "string") return utf8ToBase64(rec.value);
  return "";
}

function decodeBase64ToUtf8(b64: string): string | null {
  try {
    return new TextDecoder("utf-8", { fatal: true }).decode(base64ToBytes(b64));
  } catch {
    return null;
  }
}

function randHex(byteLen: number): string {
  const bytes = new Uint8Array(byteLen);
  crypto.getRandomValues(bytes);
  return Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
}

function requireSafeIdentifier(raw: unknown, field: string): string {
  if (typeof raw !== "string" || raw.trim() === "" || raw.length > 256 || /[\x00-\x1f\x7f]/.test(raw)) {
    throw new FailClosed(400, "invalid_args", `${field} must be a non-empty string`);
  }
  return raw.trim();
}

function resolveRegistry(raw: unknown): string {
  if (raw === undefined || raw === null || raw === "") return KV_REGISTRY;
  return requireSafeIdentifier(raw, "registry");
}

/** Resolve the scope_id for (registry, namespace). When caller supplies an explicit
 * scope_id it is passed through to authorizeKvStatements + checkKvScopes (which
 * reject unauthorized private scopes or mismatched shared scopes). When omitted,
 * consults kv_namespaces on the primary via KV_CATALOG.door_namespace_scope. */
async function resolveKvScope(
  primary: KvPrimary,
  ctx: CallerContext,
  registry: string,
  namespace: string,
  explicitScopeId?: unknown,
): Promise<string> {
  if (explicitScopeId !== undefined && explicitScopeId !== null && explicitScopeId !== "") {
    return requireSafeIdentifier(explicitScopeId, "scope_id");
  }
  const [rows] = await runKvTransaction(primary, [
    {
      sql: KV_CATALOG.door_namespace_scope,
      args: [hrText(registry), hrText(namespace)],
    },
  ]);
  const row = rows?.[0];
  if (!row) {
    throw new FailClosed(403, "kv_scope_refused", `namespace ${namespace} is not defined in registry ${registry}`);
  }
  const kind = decodeCellText(row[0]);
  const shared = decodeCellText(row[1]);
  if (kind === "shared" && shared) return shared;
  if (kind === "private") return `${privateScopePrefix(ctx.bindingId)}default`;
  throw new FailClosed(403, "kv_scope_refused", `namespace ${namespace} has an unusable scope configuration`);
}

async function executeCheckedStatements(
  primary: KvPrimary,
  ctx: CallerContext,
  statements: KvStatement[],
): Promise<unknown[][][]> {
  const addresses = authorizeKvStatements(statements, ctx);
  await checkKvScopes(primary, addresses);
  return runKvTransaction(primary, statements);
}

export interface KvGetInput {
  namespace: string;
  key: string;
  scope_id?: string;
  registry?: string;
}

export async function kvGet(
  deps: AuthDeps,
  ctx: CallerContext,
  raw: Record<string, unknown>,
): Promise<Record<string, unknown>> {
  const primary = kvPrimaryFrom(deps);
  const registry = resolveRegistry(raw.registry);
  const namespace = requireSafeIdentifier(raw.namespace, "namespace");
  const key = requireSafeIdentifier(raw.key, "key");
  await ensureKvMigrated(primary);
  const scope = await resolveKvScope(primary, ctx, registry, namespace, raw.scope_id ?? raw.scope);
  const headStmt = catalogStmt("head.read");
  const [rows] = await executeCheckedStatements(primary, ctx, [
    { sql: headStmt.sql, args: [hrText(scope), hrText(registry), hrText(namespace), hrText(key)] },
  ]);
  const row = rows?.[0];
  if (!row) {
    return {
      ok: true,
      found: false,
      scope_id: scope,
      registry,
      namespace,
      key,
      version: 0,
      state: null,
      value: null,
      value_base64: null,
      writer: null,
      written_at_ms: null,
    };
  }
  const version = decodeCellInt(row[0]) ?? 0;
  const state = decodeCellText(row[1]) ?? "live";
  const valueBase64 = decodeCellBlobBase64(row[2]);
  const valueText = state === "tombstone" ? null : decodeBase64ToUtf8(valueBase64);
  const writer = decodeCellText(row[3]);
  const writtenAtMs = decodeCellInt(row[4]);
  return {
    ok: true,
    found: state === "live",
    scope_id: scope,
    registry,
    namespace,
    key,
    version,
    state,
    value: valueText,
    value_base64: state === "tombstone" ? null : valueBase64,
    writer,
    written_at_ms: writtenAtMs,
  };
}

export async function kvList(
  deps: AuthDeps,
  ctx: CallerContext,
  raw: Record<string, unknown>,
): Promise<Record<string, unknown>> {
  const primary = kvPrimaryFrom(deps);
  const registry = resolveRegistry(raw.registry);
  const namespace = requireSafeIdentifier(raw.namespace, "namespace");
  const prefix = typeof raw.prefix === "string" ? raw.prefix : "";
  const includeTombstones = raw.include_tombstones === true;
  let limit = 200;
  if (raw.limit !== undefined) {
    if (typeof raw.limit !== "number" || !Number.isInteger(raw.limit) || raw.limit < 1 || raw.limit > 1000) {
      throw new FailClosed(400, "invalid_args", "limit must be an integer between 1 and 1000");
    }
    limit = raw.limit;
  }
  await ensureKvMigrated(primary);
  const scope = await resolveKvScope(primary, ctx, registry, namespace, raw.scope_id ?? raw.scope);
  const listStmt = catalogStmt("listing.read");
  const [rows] = await executeCheckedStatements(primary, ctx, [
    { sql: listStmt.sql, args: [hrText(scope), hrText(registry), hrText(namespace)] },
  ]);
  const entries: Array<{ key: string; version: number; state: string }> = [];
  for (const row of rows ?? []) {
    const key = decodeCellText(row[0]);
    if (key === null) continue;
    const version = decodeCellInt(row[1]) ?? 0;
    const state = decodeCellText(row[2]) ?? "live";
    if (!includeTombstones && state !== "live") continue;
    if (prefix && !key.startsWith(prefix)) continue;
    entries.push({ key, version, state });
    if (entries.length >= limit) break;
  }
  return {
    ok: true,
    scope_id: scope,
    registry,
    namespace,
    prefix,
    count: entries.length,
    entries,
  };
}

async function runCasMutation(
  deps: AuthDeps,
  ctx: CallerContext,
  opts: {
    registry: string;
    namespace: string;
    key: string;
    scopeInput?: unknown;
    state: "live" | "tombstone";
    valueBase64: string;
    expectedVersion?: unknown;
  },
): Promise<Record<string, unknown>> {
  const primary = kvPrimaryFrom(deps);
  await ensureKvMigrated(primary);
  const scope = await resolveKvScope(primary, ctx, opts.registry, opts.namespace, opts.scopeInput);

  let expectedVersion: number;
  if (opts.expectedVersion !== undefined) {
    if (
      typeof opts.expectedVersion !== "number" ||
      !Number.isInteger(opts.expectedVersion) ||
      opts.expectedVersion < 0
    ) {
      throw new FailClosed(400, "invalid_args", "expected_version must be an integer >= 0");
    }
    expectedVersion = opts.expectedVersion;
  } else {
    const headStmt = catalogStmt("head.read");
    const [headRows] = await executeCheckedStatements(primary, ctx, [
      { sql: headStmt.sql, args: [hrText(scope), hrText(opts.registry), hrText(opts.namespace), hrText(opts.key)] },
    ]);
    expectedVersion = headRows?.[0] ? (decodeCellInt(headRows[0][0]) ?? 0) : 0;
  }

  const nowMs = deps.now?.() ?? Date.now();
  const writer = ctx.bindingId;
  const hostIncarnation = "fleet-hosted";
  const outboxId = `hosted-${nowMs}-${randHex(8)}`;
  const fingerprint = await sha256Hex(
    JSON.stringify([scope, opts.registry, opts.namespace, opts.key, expectedVersion, opts.state, opts.valueBase64]),
  );

  const allArgs: KvValue[] = [
    hrText(scope),
    hrText(opts.registry),
    hrText(opts.namespace),
    hrText(opts.key),
    hrInt(expectedVersion),
    hrText(opts.state),
    hrBlob(opts.valueBase64),
    hrText(writer),
    hrText(hostIncarnation),
    hrText(outboxId),
    hrText(fingerprint),
    hrText("1"),
    hrInt(nowMs),
  ];

  const casNames = [
    "cas.receipt_insert",
    "cas.conflict_insert",
    "cas.version_insert",
    "cas.head_upsert",
    "cas.receipt_read",
  ] as const;
  const statements: KvStatement[] = casNames.map((name) => {
    const entry = catalogStmt(name);
    return { sql: entry.sql, args: allArgs.slice(0, entry.args) };
  });

  const stepResults = await executeCheckedStatements(primary, ctx, statements);
  const receiptRows = stepResults[4] ?? [];
  const receipt = receiptRows[0];
  if (!receipt) {
    throw new FailClosed(
      413,
      "kv_value_too_large",
      "value was not accepted by CAS receipt (value likely exceeds namespace blob_threshold)",
    );
  }
  const outcome = decodeCellText(receipt[2]);
  const actualVersion = decodeCellInt(receipt[4]) ?? expectedVersion;
  const conflictId = decodeCellInt(receipt[5]);

  if (outcome === "conflict") {
    throw new FailClosed(
      409,
      "kv_version_conflict",
      `version conflict on ${opts.namespace}/${opts.key}: expected ${expectedVersion}, actual ${actualVersion}${conflictId !== null ? ` (conflict_id=${conflictId})` : ""}`,
    );
  }

  return {
    ok: true,
    committed: true,
    scope_id: scope,
    registry: opts.registry,
    namespace: opts.namespace,
    key: opts.key,
    expected_version: expectedVersion,
    version: actualVersion,
    state: opts.state,
    writer,
    written_at_ms: nowMs,
  };
}

export async function kvSet(
  deps: AuthDeps,
  ctx: CallerContext,
  raw: Record<string, unknown>,
): Promise<Record<string, unknown>> {
  const registry = resolveRegistry(raw.registry);
  const namespace = requireSafeIdentifier(raw.namespace, "namespace");
  const key = requireSafeIdentifier(raw.key, "key");
  let valueBase64: string;
  if (typeof raw.value_base64 === "string") {
    // Validate strict base64
    base64ToBytes(raw.value_base64);
    valueBase64 = raw.value_base64.replace(/\s+/g, "");
  } else if (typeof raw.value === "string") {
    valueBase64 = utf8ToBase64(raw.value);
  } else if (raw.value !== undefined) {
    valueBase64 = utf8ToBase64(JSON.stringify(raw.value));
  } else {
    throw new FailClosed(400, "invalid_args", "value or value_base64 is required");
  }
  return runCasMutation(deps, ctx, {
    registry,
    namespace,
    key,
    scopeInput: raw.scope_id ?? raw.scope,
    state: "live",
    valueBase64,
    expectedVersion: raw.expected_version,
  });
}

export async function kvDelete(
  deps: AuthDeps,
  ctx: CallerContext,
  raw: Record<string, unknown>,
): Promise<Record<string, unknown>> {
  const registry = resolveRegistry(raw.registry);
  const namespace = requireSafeIdentifier(raw.namespace, "namespace");
  const key = requireSafeIdentifier(raw.key, "key");
  return runCasMutation(deps, ctx, {
    registry,
    namespace,
    key,
    scopeInput: raw.scope_id ?? raw.scope,
    state: "tombstone",
    valueBase64: "",
    expectedVersion: raw.expected_version,
  });
}

export async function kvNamespaces(
  deps: AuthDeps,
  ctx: CallerContext,
  raw: Record<string, unknown> = {},
): Promise<Record<string, unknown>> {
  const primary = kvPrimaryFrom(deps);
  const registry = resolveRegistry(raw.registry);
  await ensureKvMigrated(primary);
  const stmt = catalogStmt("namespaces.read");
  const [rows] = await executeCheckedStatements(primary, ctx, [{ sql: stmt.sql, args: [hrText(registry)] }]);
  const namespaces = (rows ?? []).map((row) => ({
    registry_id: decodeCellText(row[0]),
    namespace: decodeCellText(row[1]),
    scope_kind: decodeCellText(row[2]),
    shared_scope_id: decodeCellText(row[3]),
    core_binding: decodeCellText(row[4]),
    global_flag: decodeCellInt(row[5]) === 1,
    blob_threshold: decodeCellInt(row[6]),
    policy_epoch: decodeCellInt(row[7]),
  }));
  return { ok: true, registry, count: namespaces.length, namespaces };
}

export async function kvGrants(
  deps: AuthDeps,
  ctx: CallerContext,
  raw: Record<string, unknown>,
): Promise<Record<string, unknown>> {
  const primary = kvPrimaryFrom(deps);
  const groupId = requireSafeIdentifier(raw.group_id, "group_id");
  await ensureKvMigrated(primary);
  const stmt = catalogStmt("grants.read");
  const [rows] = await executeCheckedStatements(primary, ctx, [{ sql: stmt.sql, args: [hrText(groupId)] }]);
  const grants = (rows ?? []).map((row) => ({
    group_id: decodeCellText(row[0]),
    database_name: decodeCellText(row[1]),
    registry_id: decodeCellText(row[2]),
    namespace: decodeCellText(row[3]),
    allowed_ops: decodeCellText(row[4]),
    policy_epoch: decodeCellInt(row[5]),
  }));
  return { ok: true, group_id: groupId, count: grants.length, grants };
}
