import { digestSecret } from "./agent-credentials.ts";
import { authorizePmRoute } from "./authz-gate.ts";
import type { BrowserOAuthD1Database, BrowserOAuthD1Statement } from "./browser-oauth-storage.ts";
import type { ResolvedPrincipal } from "./front-door.ts";
import { compileMcpxPolicy, type Catalog, type Policy } from "./mcpx-client-policy.ts";
import { McpxClientHostConfigStore, normalizeHostConfig, type McpxClientHostConfig } from "./mcpx-host-config.ts";

export const WARN_TTL_SECONDS = 30 * 86400;
export const MAX_TTL_SECONDS = 365 * 86400;
const MAX_TTL = MAX_TTL_SECONDS;
const CLIENT_ID = /^mcpx_[0-9a-f]{32}$/;
const SECRET = /^[a-zA-Z0-9_-]{43}$/;
const BOUNDED_ALIAS = /^[A-Za-z0-9][A-Za-z0-9_.:-]{0,95}$/;
const OUTCOMES = new Set(["allowed", "denied", "failed"]);
export const MCPX_RESOURCE = "https://mcpx.security.cab/mcp";

export interface McpxOwner {
  accountId: string;
  bindingId: string;
  providerSub: string;
  issuer: string;
}
interface StoredClient {
  client_id: string;
  owner_account: string;
  owner_binding: string;
  policy_json: string;
  secret_digest: string;
  revision: number;
  created_at: number;
  changed_at: number;
  expires_at: number;
  revoked_at: number | null;
}
export interface McpxClientIdentity {
  id_graph_id: string | null;
  id_public_key: string | null;
  id_key_ref: string | null;
  identity_created_at: string | null;
}
interface StoredIdentity extends McpxClientIdentity {
  client_id: string;
  updated_at: string;
}
export interface McpxClientView {
  clientId: string;
  revision: number;
  createdAt: number;
  changedAt: number;
  expiresAt: number;
  revokedAt: number | null;
  policy: unknown;
  identity?: McpxClientIdentity;
  hostConfig?: McpxClientHostConfig;
}
/** Only transport-authenticated token handling may pass this grant to the live check. */
export interface ManagedGrant {
  clientId: string;
  revision: number;
  resource: typeof MCPX_RESOURCE;
}
export type UsageOutcome = "allowed" | "denied" | "failed";
export interface ClientAuditRow {
  seq: number;
  revision: number;
  kind: "created" | "rotated" | "policy_changed" | "revoked" | "usage";
  at: number;
  alias: string | null;
  outcome: UsageOutcome | null;
}

function secret(): string {
  const bytes = crypto.getRandomValues(new Uint8Array(32));
  return btoa(String.fromCharCode(...bytes))
    .replace(/\+/g, "-")
    .replace(/\//g, "_")
    .replace(/=+$/, "");
}
function sameDigest(left: string, right: string): boolean {
  if (left.length !== 64 || right.length !== 64) return false;
  let difference = 0;
  for (let i = 0; i < 64; i++) difference |= left.charCodeAt(i) ^ right.charCodeAt(i);
  return difference === 0;
}
const GRAPH_ID = /^[A-Za-z0-9][A-Za-z0-9_.:-]{0,127}$/;
const PUBLIC_KEY = /^[A-Za-z0-9+/=_-]{1,256}$/;
const KEY_REF = /^[A-Za-z0-9][A-Za-z0-9_.:/-]{0,127}$/;
const MAX_POLICY_BYTES = 128 * 1024;
function isMissingIdentityTable(error: unknown): boolean {
  const message = error instanceof Error ? error.message : String(error);
  return /no such table:\s*pm_mcpx_client_identity/i.test(message);
}
function identityView(row: StoredIdentity): McpxClientIdentity {
  return {
    id_graph_id: row.id_graph_id,
    id_public_key: row.id_public_key,
    id_key_ref: row.id_key_ref,
    identity_created_at: row.identity_created_at,
  };
}
function validIdentityField(value: unknown, pattern: RegExp): value is string | null {
  return value === null || (typeof value === "string" && pattern.test(value));
}
function validIdentityTimestamp(value: unknown): value is string | null {
  return value === null || (typeof value === "string" && value.length > 0 && value.length <= 64 && !/[\x00-\x1f\x7f]/.test(value));
}
export function normalizeMcpxIdentity(input: McpxClientIdentity | null): McpxClientIdentity | null | undefined {
  if (input === null) return null;
  if (
    !validIdentityField(input.id_graph_id, GRAPH_ID) ||
    !validIdentityField(input.id_public_key, PUBLIC_KEY) ||
    !validIdentityField(input.id_key_ref, KEY_REF) ||
    !validIdentityTimestamp(input.identity_created_at)
  ) {
    return undefined;
  }
  if (
    input.id_graph_id === null &&
    input.id_public_key === null &&
    input.id_key_ref === null &&
    input.identity_created_at === null
  ) {
    return null;
  }
  return {
    id_graph_id: input.id_graph_id,
    id_public_key: input.id_public_key,
    id_key_ref: input.id_key_ref,
    identity_created_at: input.identity_created_at,
  };
}
function view(
  row: StoredClient,
  identity?: McpxClientIdentity,
  hostConfig?: McpxClientHostConfig,
): McpxClientView {
  const base: McpxClientView = {
    clientId: row.client_id,
    revision: row.revision,
    createdAt: row.created_at,
    changedAt: row.changed_at,
    expiresAt: row.expires_at,
    revokedAt: row.revoked_at,
    policy: JSON.parse(row.policy_json),
  };
  if (identity) base.identity = identity;
  if (hostConfig) base.hostConfig = hostConfig;
  return base;
}
function validRevision(revision: number): boolean {
  return Number.isSafeInteger(revision) && revision > 0 && revision < Number.MAX_SAFE_INTEGER;
}
/** This class is not an HTTP handler. Only call management methods with an already verified live browser principal. */
export class McpxClientRegistry {
  private readonly hostConfigs: McpxClientHostConfigStore;
  constructor(
    private readonly db: BrowserOAuthD1Database,
    private readonly owner: McpxOwner,
    private readonly catalog: Catalog,
    private readonly now = () => Math.floor(Date.now() / 1000),
  ) {
    this.hostConfigs = new McpxClientHostConfigStore(this.db, this.now);
  }
  canManage(principal: ResolvedPrincipal): boolean {
    const o = this.owner;
    if (!(o.issuer && o.providerSub && o.accountId && o.bindingId)) return false;
    if (!principal.roles.includes("owner")) return false;
    if (!authorizePmRoute(principal, "pm:mcpx:admin", principal.bindingId).allowed) return false;
    if (o.accountId !== principal.accountId || o.bindingId !== principal.bindingId) return false;
    if (o.issuer === principal.issuer && o.providerSub === principal.providerSub) return true;
    // Cloudflare Access is a distinct auth method and issuer from Google Sign-In.
    // Honor an explicit verified linkedGoogleSub only when the owner pin is Google.
    return (
      principal.authMethod === "cf-access" &&
      o.issuer === "https://accounts.google.com" &&
      typeof principal.linkedGoogleSub === "string" &&
      principal.linkedGoogleSub === o.providerSub
    );
  }
  private async all<T>(sql: string, ...values: (string | number | null)[]): Promise<T[]> {
    const query = this.db.prepare(sql).bind(...values) as BrowserOAuthD1Statement;
    const result = await query.all<T>();
    if (result.success !== true || !Array.isArray(result.results)) throw new Error("MCPX client database unavailable");
    return result.results;
  }
  private read(clientId: string): Promise<StoredClient[]> {
    return this.all<StoredClient>(
      "SELECT * FROM pm_mcpx_client WHERE client_id=? AND owner_account=? AND owner_binding=?",
      clientId,
      this.owner.accountId,
      this.owner.bindingId,
    );
  }
  private async readIdentityMap(clientIds: readonly string[]): Promise<Map<string, McpxClientIdentity>> {
    const map = new Map<string, McpxClientIdentity>();
    if (!clientIds.length) return map;
    try {
      const placeholders = clientIds.map(() => "?").join(",");
      const rows = await this.all<StoredIdentity>(
        `SELECT client_id, id_graph_id, id_public_key, id_key_ref, identity_created_at, updated_at FROM pm_mcpx_client_identity WHERE client_id IN (${placeholders})`,
        ...clientIds,
      );
      for (const row of rows) map.set(row.client_id, identityView(row));
    } catch (error) {
      if (!isMissingIdentityTable(error)) throw error;
    }
    return map;
  }
  private policy(raw: unknown): string | null {
    if (!compileMcpxPolicy(raw, this.catalog)) return null;
    const text = JSON.stringify(raw);
    return new TextEncoder().encode(text).length <= MAX_POLICY_BYTES ? text : null;
  }
  async create(principal: ResolvedPrincipal, rawPolicy: unknown, ttlSeconds = 86400, rawHostConfig?: unknown) {
    if (!this.canManage(principal) || !Number.isSafeInteger(ttlSeconds) || ttlSeconds < 1 || ttlSeconds > MAX_TTL)
      return null;
    const hostConfig = rawHostConfig === undefined ? undefined : normalizeHostConfig(rawHostConfig);
    if (rawHostConfig !== undefined && !hostConfig) return null;
    const policy = this.policy(rawPolicy);
    if (!policy) return null;
    const timestamp = this.now();
    const clientId = "mcpx_" + crypto.randomUUID().replace(/-/g, "");
    const once = secret();
    const [row] = await this.all<StoredClient>(
      `
      INSERT INTO pm_mcpx_client
        (client_id,owner_account,owner_binding,policy_json,secret_digest,revision,created_at,changed_at,expires_at)
      VALUES (?,?,?,?,?,1,?,?,?) RETURNING *`,
      clientId,
      this.owner.accountId,
      this.owner.bindingId,
      policy,
      await digestSecret(once),
      timestamp,
      timestamp,
      timestamp + ttlSeconds,
    );
    if (!row) throw new Error("MCPX client not created");
    if (hostConfig) {
      await this.hostConfigs.set(row.client_id, hostConfig);
    }
    return { client: view(row, undefined, hostConfig ?? undefined), secret: once };
  }
  async get(principal: ResolvedPrincipal, clientId: string): Promise<McpxClientView | null> {
    if (!this.canManage(principal) || !CLIENT_ID.test(clientId)) return null;
    const [row] = await this.read(clientId);
    if (!row) return null;
    const [identities, hostConfig] = await Promise.all([
      this.readIdentityMap([row.client_id]),
      this.hostConfigs.get(row.client_id),
    ]);
    return view(row, identities.get(row.client_id), hostConfig ?? undefined);
  }
  async list(principal: ResolvedPrincipal, after = ""): Promise<McpxClientView[] | null> {
    if (!this.canManage(principal) || (after !== "" && !CLIENT_ID.test(after))) return null;
    const rows = await this.all<StoredClient>(
      `
      SELECT * FROM pm_mcpx_client WHERE owner_account=? AND owner_binding=? AND client_id>?
      ORDER BY client_id LIMIT 100`,
      this.owner.accountId,
      this.owner.bindingId,
      after,
    );
    const ids = rows.map((r) => r.client_id);
    const [identities, hostConfigs] = await Promise.all([
      this.readIdentityMap(ids),
      this.hostConfigs.getMany(ids),
    ]);
    return rows.map((row) => view(row, identities.get(row.client_id), hostConfigs.get(row.client_id)));
  }
  /** Bind or clear public ID Launchpad metadata only. Never stores raw private keys. */
  async setIdentity(
    principal: ResolvedPrincipal,
    clientId: string,
    input: McpxClientIdentity | null,
  ): Promise<McpxClientView | null> {
    if (!this.canManage(principal) || !CLIENT_ID.test(clientId)) return null;
    const normalized = normalizeMcpxIdentity(input);
    if (normalized === undefined) return null;
    const [row] = await this.read(clientId);
    if (!row) return null;
    const existingHostConfig = (await this.hostConfigs.get(clientId)) ?? undefined;
    if (normalized === null) {
      await this.all(
        "DELETE FROM pm_mcpx_client_identity WHERE client_id=?",
        clientId,
      );
      return view(row, undefined, existingHostConfig);
    }
    const updatedAt = new Date(this.now() * 1000).toISOString();
    await this.all(
      `INSERT INTO pm_mcpx_client_identity
        (client_id, id_graph_id, id_public_key, id_key_ref, identity_created_at, updated_at)
       VALUES (?, ?, ?, ?, ?, ?)
       ON CONFLICT(client_id) DO UPDATE SET
         id_graph_id=excluded.id_graph_id,
         id_public_key=excluded.id_public_key,
         id_key_ref=excluded.id_key_ref,
         identity_created_at=excluded.identity_created_at,
         updated_at=excluded.updated_at`,
      clientId,
      normalized.id_graph_id,
      normalized.id_public_key,
      normalized.id_key_ref,
      normalized.identity_created_at,
      updatedAt,
    );
    return view(row, normalized, existingHostConfig);
  }
  /** Bind or update host enrollment configuration (`allowAsHost`, capabilities, pools). */
  async setHostConfig(
    principal: ResolvedPrincipal,
    clientId: string,
    rawHostConfig: unknown,
  ): Promise<McpxClientView | null> {
    if (!this.canManage(principal) || !CLIENT_ID.test(clientId)) return null;
    const normalized = normalizeHostConfig(rawHostConfig);
    if (!normalized) return null;
    const [row] = await this.read(clientId);
    if (!row) return null;
    await this.hostConfigs.set(clientId, normalized);
    const identities = await this.readIdentityMap([row.client_id]);
    return view(row, identities.get(row.client_id), normalized);
  }
  private async update(
    principal: ResolvedPrincipal,
    clientId: string,
    revision: number,
    change: "policy_json" | "secret_digest" | "revoked_at",
    value: string | number,
  ): Promise<McpxClientView | null> {
    if (!this.canManage(principal) || !CLIENT_ID.test(clientId) || !validRevision(revision)) return null;
    const now = this.now();
    const [row] = await this.all<StoredClient>(
      `
      UPDATE pm_mcpx_client SET ${change}=?, changed_at=?, revision=revision+1
      WHERE client_id=? AND owner_account=? AND owner_binding=? AND revision=? AND revoked_at IS NULL
        AND (expires_at>? OR ?='revoked_at')
      RETURNING *`,
      value,
      now,
      clientId,
      this.owner.accountId,
      this.owner.bindingId,
      revision,
      now,
      change,
    );
    return row ? view(row) : null;
  }
  async rotate(principal: ResolvedPrincipal, clientId: string, revision: number) {
    if (!this.canManage(principal)) return null;
    const once = secret();
    const client = await this.update(principal, clientId, revision, "secret_digest", await digestSecret(once));
    return client ? { client, secret: once } : null;
  }
  /** Extend expires_at without rotating the secret or bumping revision so existing connections keep working. */
  async renew(
    principal: ResolvedPrincipal,
    clientId: string,
    revision: number,
    ttlSeconds: number,
  ): Promise<{ client: McpxClientView } | null> {
    if (
      !this.canManage(principal) ||
      !CLIENT_ID.test(clientId) ||
      !validRevision(revision) ||
      !Number.isSafeInteger(ttlSeconds) ||
      ttlSeconds <= 0 ||
      ttlSeconds > MAX_TTL
    )
      return null;
    const now = this.now();
    const [row] = await this.all<StoredClient>(
      `
      UPDATE pm_mcpx_client SET expires_at=?, changed_at=?
      WHERE client_id=? AND owner_account=? AND owner_binding=? AND revision=? AND revoked_at IS NULL
      RETURNING *`,
      now + ttlSeconds,
      now,
      clientId,
      this.owner.accountId,
      this.owner.bindingId,
      revision,
    );
    return row ? { client: view(row) } : null;
  }
  async replacePolicy(
    principal: ResolvedPrincipal,
    clientId: string,
    revision: number,
    rawPolicy: unknown,
    rawHostConfig?: unknown,
  ) {
    if (!this.canManage(principal)) return null;
    const hostConfig = rawHostConfig === undefined ? undefined : normalizeHostConfig(rawHostConfig);
    if (rawHostConfig !== undefined && !hostConfig) return null;
    const policy = this.policy(rawPolicy);
    if (!policy) return null;
    const updated = await this.update(principal, clientId, revision, "policy_json", policy);
    if (!updated) return null;
    if (hostConfig) {
      await this.hostConfigs.set(clientId, hostConfig);
      return { ...updated, hostConfig };
    }
    const existingHostConfig = await this.hostConfigs.get(clientId);
    return existingHostConfig ? { ...updated, hostConfig: existingHostConfig } : updated;
  }
  async revoke(principal: ResolvedPrincipal, clientId: string, revision: number) {
    return this.update(principal, clientId, revision, "revoked_at", this.now());
  }
  private live(row: StoredClient | undefined): row is StoredClient {
    return !!row && row.revoked_at === null && row.expires_at > this.now();
  }
  /** Credential verification alone does not mint a token or authorize a tool. */
  async authenticate(clientId: string, presented: string, resource: string): Promise<ManagedGrant | null> {
    if (!CLIENT_ID.test(clientId) || !SECRET.test(presented) || resource !== MCPX_RESOURCE) return null;
    const [row] = await this.read(clientId);
    if (!this.live(row) || !sameDigest(await digestSecret(presented), row.secret_digest)) return null;
    return { clientId, revision: row.revision, resource: MCPX_RESOURCE };
  }
  /** Call against the authoritative store before discovery and dispatch, not just at token exchange. */
  async livePolicy(grant: ManagedGrant): Promise<Policy | null> {
    if (!CLIENT_ID.test(grant.clientId) || !validRevision(grant.revision) || grant.resource !== MCPX_RESOURCE)
      return null;
    const [row] = await this.read(grant.clientId);
    if (!this.live(row) || row.revision !== grant.revision) return null;
    return compileMcpxPolicy(JSON.parse(row.policy_json), this.catalog);
  }
  /** Supply only a canonical policy alias or null, never caller-supplied parameter data. */
  async recordUsage(grant: ManagedGrant, alias: string | null, outcome: UsageOutcome): Promise<boolean> {
    if (
      !CLIENT_ID.test(grant.clientId) ||
      !validRevision(grant.revision) ||
      grant.resource !== MCPX_RESOURCE ||
      !OUTCOMES.has(outcome) ||
      (alias !== null && !BOUNDED_ALIAS.test(alias))
    )
      return false;
    const policy = await this.livePolicy(grant);
    if (!policy || (alias !== null && !policy.aliases.has(alias)) || (outcome === "allowed" && alias === null))
      return false;
    const [row] = await this.all<{ seq: number }>(
      `
      INSERT INTO pm_mcpx_client_audit(client_id, revision, kind, at, alias, outcome)
      SELECT client_id, revision, 'usage', ?, ?, ? FROM pm_mcpx_client
      WHERE client_id=? AND revision=? AND owner_account=? AND owner_binding=?
        AND revoked_at IS NULL AND expires_at>?
      RETURNING seq`,
      this.now(),
      alias,
      outcome,
      grant.clientId,
      grant.revision,
      this.owner.accountId,
      this.owner.bindingId,
      this.now(),
    );
    return !!row;
  }
  async audit(principal: ResolvedPrincipal, clientId: string, before = Number.MAX_SAFE_INTEGER) {
    if (!this.canManage(principal) || !CLIENT_ID.test(clientId) || !Number.isSafeInteger(before) || before <= 0)
      return null;
    return this.all<ClientAuditRow>(
      `
      SELECT a.seq,a.revision,a.kind,a.at,a.alias,a.outcome
      FROM pm_mcpx_client_audit a JOIN pm_mcpx_client c ON c.client_id=a.client_id
      WHERE c.client_id=? AND c.owner_account=? AND c.owner_binding=? AND a.seq<?
      ORDER BY a.seq DESC LIMIT 100`,
      clientId,
      this.owner.accountId,
      this.owner.bindingId,
      before,
    );
  }
}
