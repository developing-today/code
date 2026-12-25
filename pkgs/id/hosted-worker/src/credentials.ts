/** E4: short-lived, per-database credentials (hosted-tenancy design §7).
 * The caller resolves a live session before calling this service; the
 * signer is the only seam that handles the opaque token value. */

export type CredentialScope = "read" | "readwrite";

export interface CredentialSql {
  exec(query: string, ...params: (string | null)[]): { toArray(): Record<string, unknown>[] };
}

export interface CredentialSession {
  accountId: string;
  bindingId: string;
  /** Set only by the authenticated session resolver. */
  live: true;
}

export interface TenantTokenIssuer {
  issue(input: { audience: string; scope: CredentialScope; ttlSeconds: number; jti: string }): Promise<string>;
  revoke?(jti: string): Promise<void>;
}

export interface CredentialDeps {
  now?: () => Date;
  newId?: () => string;
  ttlSeconds?: number;
  issuer: TenantTokenIssuer;
}

export type CredentialResult =
  | { ok: true; token: string; credentialId: string; audience: string; scope: CredentialScope; expiresAt: string }
  | {
      ok: false;
      reason:
        | "session_not_live"
        | "account_not_active"
        | "binding_not_active"
        | "tenant_not_active"
        | "binding_is_credential"
        | "not_owner"
        | "invalid_scope";
    };

const MAX_TTL_SECONDS = 15 * 60;

function one(sql: CredentialSql, query: string, ...params: (string | null)[]) {
  return sql.exec(query, ...params).toArray()[0] ?? null;
}

/** Issue only to the session's own active tenant. Refusal order follows §7. */
export async function issueCredential(
  sql: CredentialSql,
  session: CredentialSession,
  scope: string,
  deps: CredentialDeps,
): Promise<CredentialResult> {
  if (!session || session.live !== true) return { ok: false, reason: "session_not_live" };
  // Single LEFT JOIN reads account, binding, and tenant_db in one SQL
  // round-trip while preserving the exact §7 refusal order below.
  const prereq = one(
    sql,
    "SELECT a.state AS account_state, b.account_id AS binding_account_id, b.status AS binding_status, " +
      "t.state AS tenant_state, t.backend AS tenant_backend, t.turso_db_id AS tenant_turso_db_id " +
      "FROM account a " +
      "LEFT JOIN binding b ON b.binding_id = ? " +
      "LEFT JOIN tenant_db t ON t.tenant_id = ? " +
      "WHERE a.account_id = ? LIMIT 1",
    session.bindingId,
    session.bindingId,
    session.accountId,
  );
  if (prereq?.account_state !== "active") return { ok: false, reason: "account_not_active" };
  if (prereq.binding_status !== "active") return { ok: false, reason: "binding_not_active" };
  if (prereq.binding_account_id !== session.accountId) return { ok: false, reason: "not_owner" };
  if (prereq.tenant_state !== "active") return { ok: false, reason: "tenant_not_active" };
  // A D1 tenant has no per-tenant credential to mint: the Worker
  // binding is the credential boundary (#15538, amending §7). Refuse
  // before the signer is ever called, so no bearer token exists.
  if (prereq.tenant_backend === "d1") return { ok: false, reason: "binding_is_credential" };
  if (typeof prereq.tenant_turso_db_id !== "string" || !prereq.tenant_turso_db_id) {
    return { ok: false, reason: "tenant_not_active" };
  }
  if (scope !== "read" && scope !== "readwrite") return { ok: false, reason: "invalid_scope" };

  const rawTtl = deps.ttlSeconds;
  const ttlSeconds =
    typeof rawTtl === "number" && Number.isFinite(rawTtl)
      ? Math.max(1, Math.min(Math.floor(rawTtl), MAX_TTL_SECONDS))
      : MAX_TTL_SECONDS;
  const issuedAt = (deps.now ?? (() => new Date()))();
  const expiresAt = new Date(issuedAt.getTime() + ttlSeconds * 1000).toISOString();
  const credentialId = (deps.newId ?? (() => crypto.randomUUID()))();
  const jti = (deps.newId ?? (() => crypto.randomUUID()))();
  const audience = prereq.tenant_turso_db_id;
  const token = await deps.issuer.issue({ audience, scope, ttlSeconds, jti });
  try {
    sql.exec(
      "INSERT INTO credential (credential_id, tenant_id, audience, scope, issued_at, expires_at, revoked_at, issuer, jti) VALUES (?, ?, ?, ?, ?, ?, NULL, 'tenancy-worker', ?)",
      credentialId,
      session.bindingId,
      audience,
      scope,
      issuedAt.toISOString(),
      expiresAt,
      jti,
    );
  } catch (error) {
    // Do not leave a usable token behind when metadata could not be recorded,
    // and never mask the original SQL failure if rollback revocation throws.
    try {
      await deps.issuer.revoke?.(jti);
    } catch {
      // Preserve original persistence error.
    }
    throw error;
  }
  return { ok: true, token, credentialId, audience, scope, expiresAt };
}

/** Revoke one credential by its metadata handle; token values are never stored. */
export async function revokeCredential(
  sql: CredentialSql,
  credentialId: string,
  issuer?: Pick<TenantTokenIssuer, "revoke">,
  now = new Date(),
): Promise<boolean> {
  if (!credentialId) return false;
  const row = one(sql, "SELECT jti, revoked_at FROM credential WHERE credential_id = ? LIMIT 1", credentialId);
  if (!row) return false;
  if (row.revoked_at !== null) return true;
  await issuer?.revoke?.(row.jti as string);
  sql.exec(
    "UPDATE credential SET revoked_at = ? WHERE credential_id = ? AND revoked_at IS NULL",
    now.toISOString(),
    credentialId,
  );
  return true;
}
