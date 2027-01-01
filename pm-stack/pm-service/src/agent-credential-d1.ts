/**
 * D1 composition for agent-credential management in the deployed
 * pm-service Worker (operator console, Drew 2026-12-31).
 *
 * The credential metadata table lives in the central tenancy D1
 * (TENANCY_DB) beside `account`/`binding`/`role_grant`, exactly
 * where `agent-credential-store.ts` designed it. This module is
 * the async D1 adapter plus the lifecycle audit table and the
 * tenant-owner resolver operator management needs. Secrets are
 * never stored: rows carry the SHA-256 digest only, and listing
 * strips even that (see `listAgentCredentials`).
 *
 * Management (list / mint / revoke / audit) needs no token
 * signer, so the console works before the surface C exchange is
 * configured; the exchange itself stays honestly unavailable
 * until a signer composition is supplied (worker.ts).
 */
import {
  AGENT_CREDENTIAL_DDL,
  type AgentCredentialStore,
  type StoredAgentCredential,
} from "./agent-credential-store.ts";
import type { AgentCredentialAuditEvent, OperatorManagement } from "./agent-credentials.ts";
import type { BrowserOAuthD1Database } from "./browser-oauth-storage.ts";

export const AGENT_CREDENTIAL_AUDIT_DDL = `CREATE TABLE IF NOT EXISTS agent_credential_audit (
  seq INTEGER PRIMARY KEY AUTOINCREMENT,
  kind TEXT NOT NULL CHECK (kind IN ('issued','revoked')),
  jti TEXT NOT NULL,
  actor_token_id TEXT NOT NULL,
  account_id TEXT NOT NULL,
  binding_id TEXT NOT NULL,
  tenant_id TEXT NOT NULL,
  at INTEGER NOT NULL
)`;

interface Row {
  jti: string;
  account_id: string;
  binding_id: string;
  tenant_id: string;
  audience: string;
  role: string;
  issued_at: number;
  expires_at: number;
  revoked_at: number | null;
  secret_digest: string;
}

const toRecord = (row: Row): StoredAgentCredential => ({
  jti: row.jti,
  accountId: row.account_id,
  bindingId: row.binding_id,
  tenantId: row.tenant_id,
  audience: row.audience,
  role: "agent",
  issuedAt: row.issued_at,
  expiresAt: row.expires_at,
  revokedAt: row.revoked_at,
  secretDigest: row.secret_digest,
});

interface Statement {
  bind(...values: (string | number | null)[]): Statement;
  all<T>(): Promise<{ success: boolean; results?: T[] }>;
  run(): Promise<{ success: boolean }>;
}
const stmt = (db: BrowserOAuthD1Database, sql: string, values: readonly (string | number | null)[]): Statement => {
  const prepared = db.prepare(sql) as unknown as Statement;
  return values.length === 0 ? prepared : prepared.bind(...values);
};

async function all<T>(
  db: BrowserOAuthD1Database,
  sql: string,
  values: readonly (string | number | null)[] = [],
): Promise<T[]> {
  const result = await stmt(db, sql, values).all<T>();
  if (result.success !== true || !Array.isArray(result.results))
    throw new Error("agent credential database unavailable");
  return result.results;
}

async function run(
  db: BrowserOAuthD1Database,
  sql: string,
  values: readonly (string | number | null)[] = [],
): Promise<void> {
  const result = await stmt(db, sql, values).run();
  if (result.success !== true) throw new Error("agent credential database unavailable");
}

export class D1AgentCredentialStore implements AgentCredentialStore {
  private ready: Promise<void> | null = null;
  constructor(private readonly db: BrowserOAuthD1Database) {}
  private ensure(): Promise<void> {
    this.ready ??= (async () => {
      await run(this.db, AGENT_CREDENTIAL_DDL);
      await run(this.db, AGENT_CREDENTIAL_AUDIT_DDL);
    })();
    return this.ready;
  }
  async put(record: StoredAgentCredential): Promise<void> {
    await this.ensure();
    await run(
      this.db,
      `INSERT INTO agent_credential
         (jti, account_id, binding_id, tenant_id, audience, role, issued_at, expires_at, revoked_at, secret_digest)
       VALUES (?, ?, ?, ?, ?, 'agent', ?, ?, ?, ?)`,
      [
        record.jti,
        record.accountId,
        record.bindingId,
        record.tenantId,
        record.audience,
        record.issuedAt,
        record.expiresAt,
        record.revokedAt,
        record.secretDigest,
      ],
    );
  }
  async getByJti(jti: string): Promise<StoredAgentCredential | null> {
    await this.ensure();
    const rows = await all<Row>(this.db, "SELECT * FROM agent_credential WHERE jti = ?", [jti]);
    return rows[0] === undefined ? null : toRecord(rows[0]);
  }
  async list(): Promise<StoredAgentCredential[]> {
    await this.ensure();
    const rows = await all<Row>(
      this.db,
      "SELECT * FROM agent_credential ORDER BY issued_at DESC, jti DESC LIMIT 500",
    );
    return rows.map(toRecord);
  }
  async revoke(jti: string, revokedAt: number): Promise<boolean> {
    await this.ensure();
    const existing = await this.getByJti(jti);
    if (existing === null || existing.revokedAt !== null) return false;
    await run(this.db, "UPDATE agent_credential SET revoked_at = ? WHERE jti = ? AND revoked_at IS NULL", [
      revokedAt,
      jti,
    ]);
    return true;
  }
  async auditLifecycle(event: AgentCredentialAuditEvent): Promise<void> {
    await this.ensure();
    await run(
      this.db,
      `INSERT INTO agent_credential_audit (kind, jti, actor_token_id, account_id, binding_id, tenant_id, at)
       VALUES (?, ?, ?, ?, ?, ?, ?)`,
      [event.kind, event.jti, event.actorTokenId, event.accountId, event.bindingId, event.tenantId, event.at],
    );
  }
  async listAudit(limit = 100): Promise<AgentCredentialAuditEvent[]> {
    await this.ensure();
    const rows = await all<{
      kind: "issued" | "revoked";
      jti: string;
      actor_token_id: string;
      account_id: string;
      binding_id: string;
      tenant_id: string;
      at: number;
    }>(this.db, "SELECT kind, jti, actor_token_id, account_id, binding_id, tenant_id, at FROM agent_credential_audit ORDER BY seq DESC LIMIT ?", [
      Math.min(Math.max(limit, 1), 500),
    ]);
    return rows.map((row) => ({
      kind: row.kind,
      jti: row.jti,
      actorTokenId: row.actor_token_id,
      accountId: row.account_id,
      bindingId: row.binding_id,
      tenantId: row.tenant_id,
      at: row.at,
    }));
  }
  /** Operator management: an active binding owned by an active account. */
  operatorManagement(): OperatorManagement {
    return {
      resolveTenant: async (tenantId) => {
        const rows = await all<{ account_id: string; binding_id: string }>(
          this.db,
          `SELECT binding.account_id AS account_id, binding.binding_id AS binding_id
           FROM binding JOIN account ON account.account_id = binding.account_id
           WHERE binding.binding_id = ? AND binding.status = 'active' AND account.state = 'active'
           LIMIT 1`,
          [tenantId],
        );
        const row = rows[0];
        return row === undefined ? null : { accountId: row.account_id, bindingId: row.binding_id };
      },
    };
  }
}
