import { digestSecret } from "./agent-credentials.ts";
import type { BrowserOAuthD1Database, BrowserOAuthD1Statement } from "./browser-oauth-storage.ts";
import type { ResolvedPrincipal } from "./front-door.ts";
import { compileMcpxPolicy, type Catalog, type Policy } from "./mcpx-client-policy.ts";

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
export interface McpxClientView {
  clientId: string;
  revision: number;
  createdAt: number;
  changedAt: number;
  expiresAt: number;
  revokedAt: number | null;
  policy: unknown;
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
function view(row: StoredClient): McpxClientView {
  return {
    clientId: row.client_id,
    revision: row.revision,
    createdAt: row.created_at,
    changedAt: row.changed_at,
    expiresAt: row.expires_at,
    revokedAt: row.revoked_at,
    policy: JSON.parse(row.policy_json),
  };
}
function validRevision(revision: number): boolean {
  return Number.isSafeInteger(revision) && revision > 0 && revision < Number.MAX_SAFE_INTEGER;
}
/** This class is not an HTTP handler. Only call management methods with an already verified live browser principal. */
export class McpxClientRegistry {
  constructor(
    private readonly db: BrowserOAuthD1Database,
    private readonly owner: McpxOwner,
    private readonly catalog: Catalog,
    private readonly now = () => Math.floor(Date.now() / 1000),
  ) {}
  canManage(principal: ResolvedPrincipal): boolean {
    const o = this.owner;
    return (
      !!(o.issuer && o.providerSub && o.accountId && o.bindingId) &&
      principal.roles.includes("owner") &&
      o.issuer === principal.issuer &&
      o.providerSub === principal.providerSub &&
      o.accountId === principal.accountId &&
      o.bindingId === principal.bindingId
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
  private policy(raw: unknown): string | null {
    if (!compileMcpxPolicy(raw, this.catalog)) return null;
    const text = JSON.stringify(raw);
    return new TextEncoder().encode(text).length <= 32768 ? text : null;
  }
  async create(principal: ResolvedPrincipal, rawPolicy: unknown, ttlSeconds = 86400) {
    if (!this.canManage(principal) || !Number.isSafeInteger(ttlSeconds) || ttlSeconds < 1 || ttlSeconds > MAX_TTL)
      return null;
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
    return { client: view(row), secret: once };
  }
  async list(principal: ResolvedPrincipal, after = ""): Promise<McpxClientView[] | null> {
    if (!this.canManage(principal) || (after !== "" && !CLIENT_ID.test(after))) return null;
    return (
      await this.all<StoredClient>(
        `
      SELECT * FROM pm_mcpx_client WHERE owner_account=? AND owner_binding=? AND client_id>?
      ORDER BY client_id LIMIT 100`,
        this.owner.accountId,
        this.owner.bindingId,
        after,
      )
    ).map(view);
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
  async replacePolicy(principal: ResolvedPrincipal, clientId: string, revision: number, rawPolicy: unknown) {
    if (!this.canManage(principal)) return null;
    const policy = this.policy(rawPolicy);
    return policy ? this.update(principal, clientId, revision, "policy_json", policy) : null;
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
