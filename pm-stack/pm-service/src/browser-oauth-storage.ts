/** Durable D1 stores for the Worker Code+PKCE pending state, browser
 * session pointers, and the session audit trail. No provider token is
 * stored; the session row holds only identity metadata and roles are
 * re-resolved from central tenancy on each request.
 */
import type { BrowserOAuthDeps, PendingLogin, PendingLoginStore } from "./oauth-pkce.ts";
import { ROLES, type ResolvedPrincipal, type Role } from "./front-door.ts";
import type { BrowserSession, BrowserSessionStore, SessionAudit } from "./session.ts";
import type { D1PreparedStatementLike } from "./tenant-store/d1.ts";
import type { AsyncSqlValue } from "./tenant-store/libsql-http.ts";

export interface BrowserOAuthD1Statement extends D1PreparedStatementLike {
  run(): Promise<{ success: boolean }>;
}

export interface BrowserOAuthD1Database {
  prepare(sql: string): BrowserOAuthD1Statement;
}

function bound(statement: BrowserOAuthD1Statement, values: readonly AsyncSqlValue[]): BrowserOAuthD1Statement {
  return values.length === 0 ? statement : (statement.bind(...values) as BrowserOAuthD1Statement);
}

async function read<T>(
  database: BrowserOAuthD1Database,
  sql: string,
  values: readonly AsyncSqlValue[] = [],
): Promise<T[]> {
  const result = await bound(database.prepare(sql), values).all<T>();
  if (result.success !== true || !Array.isArray(result.results)) {
    throw new Error("pm-service browser-auth D1 read failed");
  }
  return result.results;
}

async function write(
  database: BrowserOAuthD1Database,
  sql: string,
  values: readonly AsyncSqlValue[] = [],
): Promise<void> {
  const result = await bound(database.prepare(sql), values).run();
  if (result.success !== true) throw new Error("pm-service browser-auth D1 write failed");
}

interface PendingLoginRow {
  state: string;
  nonce: string;
  verifier: string;
  created_at: number;
}

interface BrowserSessionRow {
  session_id: string;
  principal_json: string;
  created_at: number;
  last_seen_at: number;
}

function parsePrincipal(value: string): ResolvedPrincipal | null {
  try {
    const raw: unknown = JSON.parse(value);
    if (typeof raw !== "object" || raw === null || Array.isArray(raw)) return null;
    const record = raw as Record<string, unknown>;
    if (
      typeof record.accountId !== "string" ||
      record.accountId.length === 0 ||
      typeof record.bindingId !== "string" ||
      record.bindingId.length === 0 ||
      typeof record.providerSub !== "string" ||
      record.providerSub.length === 0 ||
      typeof record.tokenId !== "string" ||
      record.tokenId.length === 0 ||
      !Array.isArray(record.roles) ||
      !record.roles.every((role): role is Role => typeof role === "string" && ROLES.has(role))
    ) {
      return null;
    }
    return {
      accountId: record.accountId,
      bindingId: record.bindingId,
      providerSub: record.providerSub,
      tokenId: record.tokenId,
      ...(typeof record.issuer === "string" ? { issuer: record.issuer } : {}),
      roles: [...new Set(record.roles)].sort() as Role[],
    };
  } catch {
    return null;
  }
}

export class D1PendingLoginStore implements PendingLoginStore {
  constructor(private readonly database: BrowserOAuthD1Database) {}

  async put(login: PendingLogin): Promise<void> {
    await write(
      this.database,
      `INSERT INTO pm_oauth_pending_login (state, nonce, verifier, created_at)
       VALUES (?, ?, ?, ?)
       ON CONFLICT(state) DO UPDATE SET nonce = excluded.nonce,
         verifier = excluded.verifier, created_at = excluded.created_at`,
      [login.state, login.nonce, login.verifier, login.createdAt],
    );
    await write(this.database, "DELETE FROM pm_oauth_pending_login WHERE created_at < ?", [
      login.createdAt - 10 * 60 * 1000,
    ]);
  }

  get(state: string): Promise<PendingLogin | null> {
    return this.lookup(state, false);
  }

  consume(state: string): Promise<PendingLogin | null> {
    return this.lookup(state, true);
  }

  private async lookup(state: string, consume: boolean): Promise<PendingLogin | null> {
    const row = (
      await read<PendingLoginRow>(
        this.database,
        consume
          ? "DELETE FROM pm_oauth_pending_login WHERE state = ? RETURNING state, nonce, verifier, created_at"
          : "SELECT state, nonce, verifier, created_at FROM pm_oauth_pending_login WHERE state = ? LIMIT 1",
        [state],
      )
    )[0];
    if (
      !row ||
      typeof row.state !== "string" ||
      typeof row.nonce !== "string" ||
      typeof row.verifier !== "string" ||
      !Number.isFinite(row.created_at)
    ) {
      return null;
    }
    return { state: row.state, nonce: row.nonce, verifier: row.verifier, createdAt: row.created_at };
  }

  delete(state: string): Promise<void> {
    return write(this.database, "DELETE FROM pm_oauth_pending_login WHERE state = ?", [state]);
  }
}

export class D1BrowserSessionStore implements BrowserSessionStore {
  constructor(private readonly database: BrowserOAuthD1Database) {}

  async get(id: string): Promise<BrowserSession | null> {
    const row = (
      await read<BrowserSessionRow>(
        this.database,
        "SELECT session_id, principal_json, created_at, last_seen_at FROM pm_browser_session WHERE session_id = ? LIMIT 1",
        [id],
      )
    )[0];
    if (!row || typeof row.session_id !== "string" || typeof row.principal_json !== "string") return null;
    const principal = parsePrincipal(row.principal_json);
    if (!principal || !Number.isFinite(row.created_at) || !Number.isFinite(row.last_seen_at)) return null;
    return { id: row.session_id, principal, createdAt: row.created_at, lastSeenAt: row.last_seen_at };
  }

  put(session: BrowserSession): Promise<void> {
    return write(
      this.database,
      `INSERT INTO pm_browser_session (session_id, principal_json, created_at, last_seen_at)
       VALUES (?, ?, ?, ?)
       ON CONFLICT(session_id) DO UPDATE SET principal_json = excluded.principal_json,
         created_at = excluded.created_at, last_seen_at = excluded.last_seen_at`,
      [session.id, JSON.stringify(session.principal), session.createdAt, session.lastSeenAt],
    );
  }

  touch(id: string, lastSeenAt: number): Promise<void> {
    return write(this.database, "UPDATE pm_browser_session SET last_seen_at = ? WHERE session_id = ?", [
      lastSeenAt,
      id,
    ]);
  }

  delete(id: string): Promise<void> {
    return write(this.database, "DELETE FROM pm_browser_session WHERE session_id = ?", [id]);
  }
}

export function createD1SessionAudit(database: BrowserOAuthD1Database): NonNullable<BrowserOAuthDeps["audit"]> {
  const audit: SessionAudit = async (event) => {
    await write(
      database,
      `INSERT INTO pm_browser_session_audit (event_id, event, session_id, account_id, binding_id, at)
       VALUES (?, ?, ?, ?, ?, ?)`,
      [crypto.randomUUID(), event.event, event.sessionId, event.accountId, event.bindingId, event.at],
    );
  };
  return audit;
}
