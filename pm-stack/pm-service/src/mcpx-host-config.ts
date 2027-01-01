// Host configuration storage for PM-managed MCPX clients ("Allow as host").
// Uses a lazy-initialized sibling table `pm_mcpx_client_host_config` so existing
// `pm_mcpx_client` rows remain 100% backwards compatible.

import type { BrowserOAuthD1Database, BrowserOAuthD1Statement } from "./browser-oauth-storage.ts";
import { MCPX_ADMIN_CATALOG } from "./mcpx-client-configuration.ts";
import { compileMcpxPolicy, MCPX_POLICY_LIMITS } from "./mcpx-client-policy.ts";

export interface McpxClientHostConfig {
  allowAsHost: boolean;
  expectedCapabilities: string[];
  disallowExtraCapabilities: boolean;
  autoPools: string[];
}

interface StoredHostConfig {
  client_id: string;
  allow_as_host: number;
  expected_capabilities_json: string;
  disallow_extra_capabilities: number;
  auto_pools_json: string;
  updated_at: number;
}

const HOST_CONFIG_DDL = `CREATE TABLE IF NOT EXISTS pm_mcpx_client_host_config (
  client_id TEXT PRIMARY KEY,
  allow_as_host INTEGER NOT NULL DEFAULT 0,
  expected_capabilities_json TEXT NOT NULL DEFAULT '[]',
  disallow_extra_capabilities INTEGER NOT NULL DEFAULT 0,
  auto_pools_json TEXT NOT NULL DEFAULT '[]',
  updated_at INTEGER NOT NULL
)`;

const SAFE_TOKEN_RE = /^[A-Za-z0-9][A-Za-z0-9_.:-]{0,63}$/;

function sanitizeList(raw: unknown, max: number): string[] | null {
  if (raw === undefined) return [];
  if (!Array.isArray(raw) || raw.length > max) return null;
  const out = new Set<string>();
  for (const item of raw) {
    if (typeof item !== "string") return null;
    const trimmed = item.trim();
    if (!trimmed) continue;
    if (!SAFE_TOKEN_RE.test(trimmed)) return null;
    out.add(trimmed);
  }
  return [...out];
}

function parseOptionalBoolean(obj: Record<string, unknown>, camel: string, snake: string): boolean | null {
  const camelVal = obj[camel];
  const snakeVal = obj[snake];
  if (camelVal !== undefined && typeof camelVal !== "boolean") return null;
  if (snakeVal !== undefined && typeof snakeVal !== "boolean") return null;
  if (camelVal !== undefined && snakeVal !== undefined && camelVal !== snakeVal) return null;
  return (camelVal ?? snakeVal ?? false) as boolean;
}

export function normalizeHostConfig(raw: unknown): McpxClientHostConfig | null {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return null;
  const obj = raw as Record<string, unknown>;
  const allowAsHost = parseOptionalBoolean(obj, "allowAsHost", "allow_as_host");
  const disallowExtra = parseOptionalBoolean(obj, "disallowExtraCapabilities", "disallow_extra_capabilities");
  if (allowAsHost === null || disallowExtra === null) return null;
  const rawExpected = obj.expectedCapabilities !== undefined ? obj.expectedCapabilities : obj.expected_capabilities;
  const rawAutoPools = obj.autoPools !== undefined ? obj.autoPools : obj.auto_pools;
  const expectedCapabilities = sanitizeList(rawExpected, 32);
  const autoPools = sanitizeList(rawAutoPools, 16);
  if (expectedCapabilities === null || autoPools === null) return null;
  if (
    obj.expectedCapabilities !== undefined &&
    obj.expected_capabilities !== undefined &&
    sanitizeList(obj.expected_capabilities, 32) === null
  ) {
    return null;
  }
  if (obj.autoPools !== undefined && obj.auto_pools !== undefined && sanitizeList(obj.auto_pools, 16) === null) {
    return null;
  }
  return {
    allowAsHost,
    expectedCapabilities,
    disallowExtraCapabilities: disallowExtra,
    autoPools,
  };
}

function isMissingTable(error: unknown): boolean {
  const msg = error instanceof Error ? error.message : String(error);
  return /no such table:\s*pm_mcpx_client_host_config/i.test(msg);
}

function rowToView(row: StoredHostConfig): McpxClientHostConfig {
  return {
    allowAsHost: row.allow_as_host === 1,
    expectedCapabilities: JSON.parse(row.expected_capabilities_json) as string[],
    disallowExtraCapabilities: row.disallow_extra_capabilities === 1,
    autoPools: JSON.parse(row.auto_pools_json) as string[],
  };
}

export class McpxClientHostConfigStore {
  private readyPromise: Promise<void> | null = null;

  constructor(
    private readonly db: BrowserOAuthD1Database,
    private readonly now = () => Math.floor(Date.now() / 1000),
  ) {}

  private ready(): Promise<void> {
    this.readyPromise ??= (async () => {
      const prepared = this.db.prepare(HOST_CONFIG_DDL);
      const stmt = (typeof prepared.bind === "function" ? prepared.bind() : prepared) as BrowserOAuthD1Statement;
      await stmt.all();
    })();
    return this.readyPromise;
  }

  async get(clientId: string): Promise<McpxClientHostConfig | null> {
    try {
      const stmt = this.db
        .prepare("SELECT * FROM pm_mcpx_client_host_config WHERE client_id=? LIMIT 1")
        .bind(clientId) as BrowserOAuthD1Statement;
      const res = await stmt.all<StoredHostConfig>();
      const row = res.results?.[0];
      return row ? rowToView(row) : null;
    } catch (err) {
      if (isMissingTable(err)) return null;
      throw err;
    }
  }

  async getMany(clientIds: readonly string[]): Promise<Map<string, McpxClientHostConfig>> {
    const map = new Map<string, McpxClientHostConfig>();
    if (!clientIds.length) return map;
    try {
      const placeholders = clientIds.map(() => "?").join(",");
      const stmt = this.db
        .prepare(`SELECT * FROM pm_mcpx_client_host_config WHERE client_id IN (${placeholders})`)
        .bind(...clientIds) as BrowserOAuthD1Statement;
      const res = await stmt.all<StoredHostConfig>();
      for (const row of res.results ?? []) {
        map.set(row.client_id, rowToView(row));
      }
    } catch (err) {
      if (!isMissingTable(err)) throw err;
    }
    return map;
  }

  async set(clientId: string, config: McpxClientHostConfig): Promise<McpxClientHostConfig> {
    await this.ready();
    const stmt = this.db
      .prepare(
        `INSERT INTO pm_mcpx_client_host_config
          (client_id, allow_as_host, expected_capabilities_json, disallow_extra_capabilities, auto_pools_json, updated_at)
         VALUES (?, ?, ?, ?, ?, ?)
         ON CONFLICT(client_id) DO UPDATE SET
           allow_as_host=excluded.allow_as_host,
           expected_capabilities_json=excluded.expected_capabilities_json,
           disallow_extra_capabilities=excluded.disallow_extra_capabilities,
           auto_pools_json=excluded.auto_pools_json,
           updated_at=excluded.updated_at`,
      )
      .bind(
        clientId,
        config.allowAsHost ? 1 : 0,
        JSON.stringify(config.expectedCapabilities),
        config.disallowExtraCapabilities ? 1 : 0,
        JSON.stringify(config.autoPools),
        this.now(),
      ) as BrowserOAuthD1Statement;
    await stmt.all();
    return config;
  }
}

function mintClientSecret(): string {
  const bytes = crypto.getRandomValues(new Uint8Array(32));
  return btoa(String.fromCharCode(...bytes))
    .replace(/\+/g, "-")
    .replace(/\//g, "_")
    .replace(/=+$/, "");
}

async function sha256Hex(value: string): Promise<string> {
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(value));
  return [...new Uint8Array(digest)].map((b) => b.toString(16).padStart(2, "0")).join("");
}

/**
 * Mint a real managed client (with optional hostConfig) when an enrollment
 * shortlink is redeemed. Stores only the SHA-256 secret digest in D1.
 */
export async function mintManagedClientFromShortlink(
  db: BrowserOAuthD1Database,
  link: {
    ownerAccount: string;
    ownerBinding: string;
    kind: "host" | "client";
    label: string;
    scopes: string[];
    expectedCapabilities: string[];
    disallowExtraCapabilities: boolean;
    autoPools: string[];
    expiresAt: number;
  },
  now = Math.floor(Date.now() / 1000),
): Promise<{ clientId: string; clientSecret: string; hostConfig?: McpxClientHostConfig }> {
  const clientId = "mcpx_" + crypto.randomUUID().replace(/-/g, "");
  const clientSecret = mintClientSecret();
  const digest = await sha256Hex(clientSecret);

  const requestedScopes = new Set(
    (link.scopes ?? [])
      .filter((s): s is string => typeof s === "string")
      .map((s) => s.trim())
      .filter(Boolean),
  );
  const aliases: Array<{ name: string; tool: string; params: Record<string, { kind: "forward" }> }> = [];
  const usedScopes = new Set<string>();
  for (const [tool, entry] of MCPX_ADMIN_CATALOG.entries()) {
    if (entry.scopes.length > 0 && entry.scopes.every((s) => requestedScopes.has(s))) {
      if (aliases.length >= MCPX_POLICY_LIMITS.maxAliases) break;
      const params: Record<string, { kind: "forward" }> = {};
      for (const p of entry.params) {
        params[p] = { kind: "forward" };
      }
      aliases.push({ name: tool, tool, params });
      for (const s of entry.scopes) usedScopes.add(s);
    }
  }
  if (aliases.length === 0) {
    const bridgeEntry = MCPX_ADMIN_CATALOG.get("mcpx.bridge");
    const bridgeParams: Record<string, { kind: "forward" }> = {};
    for (const p of bridgeEntry?.params ?? ["ns"]) {
      bridgeParams[p] = { kind: "forward" };
    }
    aliases.push({ name: "mcpx.bridge", tool: "mcpx.bridge", params: bridgeParams });
    usedScopes.add("mcpx");
  }

  const sanitizedName =
    (link.label ?? "")
      .replace(/[\x00-\x1f\x7f]/g, "")
      .trim()
      .slice(0, 120) || "shortlink-client";
  const policyObj = {
    name: sanitizedName,
    scopes: [...usedScopes],
    aliases,
  };
  if (compileMcpxPolicy(policyObj, MCPX_ADMIN_CATALOG) === null) {
    throw new Error("Shortlink managed client policy failed compilation");
  }
  const policyJson = JSON.stringify(policyObj);

  const ttlSeconds = Math.max(3600, Math.min(link.expiresAt - now, 365 * 86400));
  const insert = db
    .prepare(
      `INSERT INTO pm_mcpx_client
        (client_id, owner_account, owner_binding, policy_json, secret_digest, revision, created_at, changed_at, expires_at)
       VALUES (?, ?, ?, ?, ?, 1, ?, ?, ?)`,
    )
    .bind(
      clientId,
      link.ownerAccount,
      link.ownerBinding,
      policyJson,
      digest,
      now,
      now,
      now + ttlSeconds,
    ) as BrowserOAuthD1Statement;
  const insertRes = await insert.all();
  if (insertRes.success !== true) {
    throw new Error("Shortlink managed client insert failed");
  }

  // Ensure exactly one 'created' audit row exists both when D1 trigger
  // `pm_mcpx_client_create_audit` is present and in triggerless schemas,
  // failing closed if `pm_mcpx_client_audit` is unavailable.
  try {
    const auditInsert = db
      .prepare(
        `INSERT INTO pm_mcpx_client_audit (client_id, revision, kind, at)
         SELECT ?, 1, 'created', ?
         WHERE NOT EXISTS (
           SELECT 1 FROM pm_mcpx_client_audit WHERE client_id = ? AND revision = 1 AND kind = 'created'
         )`,
      )
      .bind(clientId, now, clientId) as BrowserOAuthD1Statement;
    const auditRes = await auditInsert.all();
    if (auditRes.success !== true) {
      throw new Error("Shortlink managed client audit write failed");
    }
  } catch (err) {
    try {
      const cleanup = db
        .prepare("DELETE FROM pm_mcpx_client WHERE client_id = ?")
        .bind(clientId) as BrowserOAuthD1Statement;
      await cleanup.all();
    } catch {
      // Best-effort rollback on triggerless schemas.
    }
    throw err;
  }

  if (link.kind === "host") {
    const hostStore = new McpxClientHostConfigStore(db, () => now);
    const hostConfig = await hostStore.set(clientId, {
      allowAsHost: true,
      expectedCapabilities: link.expectedCapabilities,
      disallowExtraCapabilities: link.disallowExtraCapabilities,
      autoPools: link.autoPools,
    });
    return { clientId, clientSecret, hostConfig };
  }
  return { clientId, clientSecret };
}
