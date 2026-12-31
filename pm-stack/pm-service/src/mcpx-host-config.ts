// Host configuration storage for PM-managed MCPX clients ("Allow as host").
// Uses a lazy-initialized sibling table `pm_mcpx_client_host_config` so existing
// `pm_mcpx_client` rows remain 100% backwards compatible.

import type { BrowserOAuthD1Database, BrowserOAuthD1Statement } from "./browser-oauth-storage.ts";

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

export function normalizeHostConfig(raw: unknown): McpxClientHostConfig | null {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return null;
  const obj = raw as Record<string, unknown>;
  const allowAsHost = obj.allowAsHost === true || obj.allow_as_host === true;
  const disallowExtra = obj.disallowExtraCapabilities === true || obj.disallow_extra_capabilities === true;
  const expectedCapabilities = sanitizeList(obj.expectedCapabilities ?? obj.expected_capabilities, 32);
  const autoPools = sanitizeList(obj.autoPools ?? obj.auto_pools, 16);
  if (expectedCapabilities === null || autoPools === null) return null;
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
      const stmt = this.db.prepare(HOST_CONFIG_DDL) as BrowserOAuthD1Statement;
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
  const policyJson = JSON.stringify({
    name: link.label.slice(0, 120) || "shortlink-client",
    scopes: link.scopes.length ? link.scopes : ["mcpx"],
    aliases: [],
  });
  const ttlSeconds = Math.max(3600, Math.min(link.expiresAt - now, 365 * 86400));
  const insert = db
    .prepare(
      `INSERT INTO pm_mcpx_client
        (client_id, owner_account, owner_binding, policy_json, secret_digest, revision, created_at, changed_at, expires_at)
       VALUES (?, ?, ?, ?, ?, 1, ?, ?, ?)`,
    )
    .bind(clientId, link.ownerAccount, link.ownerBinding, policyJson, digest, now, now, now + ttlSeconds) as BrowserOAuthD1Statement;
  await insert.all();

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
