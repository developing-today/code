// Turso Platform API, Hrana SQL HTTP, and d1-gateway adapter for MCPX (M3).
//
// - Platform REST: https://api.turso.tech/v1/organizations/{org}/...
//   (TURSO_PLATFORM_API_TOKEN, TURSO_ORG defaulting to "dezren39").
// - SQL execution: auto-routes `fleet-queue` and `fleet-platform` through
//   `${D1_GATEWAY_BASE}/db/{db}` (default d1-gateway.developing-today.workers.dev)
//   and routes other databases to Hrana `https://{db}-{org}.{region}.turso.io/v2/pipeline`.
// - `turso.sql.query` enforces a strict read-only SQL guard (`turso:read`).
// - `turso.token.mint` NEVER returns a raw JWT token; it requires a target
//   secret name and writes the minted token directly to Fleet Secrets Door
//   (failing closed if unconfigured or missing target_secret_name).

import { isReadOnlySql } from "./cf-mcp";

export const TURSO_SCOPES = {
  READ: "turso:read",
  WRITE: "turso:write",
} as const;

export type TursoScope = (typeof TURSO_SCOPES)[keyof typeof TURSO_SCOPES];

export interface TursoEnv {
  TURSO_PLATFORM_API_TOKEN?: string;
  TURSO_ORG?: string;
  TURSO_API_BASE?: string;
  TURSO_REGION?: string;
  D1_GATEWAY_BASE?: string;
  TURSO_FLEET_QUEUE_TOKEN?: string;
  TURSO_ATLAS_RO_TOKEN?: string;
  TURSO_SQL_TOKEN?: string;
  FLEET_HOSTED_BASE?: string;
  FLEET_SECRETS_DOOR_TOKEN?: string;
}

export interface AdapterCallContext {
  clientId: string;
  ownerVerified: boolean;
  grantedScopes: ReadonlySet<string>;
}

export type AdapterCallResult =
  | { ok: true; data: unknown }
  | { ok: false; status: number; error: string; message: string };

export interface AdapterToolDefinition {
  name: string;
  description: string;
  inputSchema: Record<string, unknown>;
  readOnly: boolean;
}

const DEFAULT_TURSO_API_BASE = "https://api.turso.tech";
const DEFAULT_TURSO_ORG = "dezren39";
const DEFAULT_TURSO_REGION = "aws-us-east-1";
const DEFAULT_D1_GATEWAY_BASE = "https://d1-gateway.developing-today.workers.dev";
const D1_GATEWAY_DBS = new Set(["fleet-queue", "fleet-platform"]);

const FETCH_TIMEOUT_MS = 8000;
const MAX_RESPONSE_BYTES = 1024 * 1024;
const SAFE_DB_NAME_RE = /^[a-z0-9][a-z0-9-]{0,62}$/u;
const SAFE_SECRET_NAME_RE = /^[a-zA-Z0-9][a-zA-Z0-9._-]{1,127}$/u;
const SAFE_EXPIRATION_RE = /^(?:never|\d+[smhdw])$/u;

export const TURSO_TOOL_REQUIRED_SCOPES: Readonly<Record<string, TursoScope>> = {
  "turso.databases.list": TURSO_SCOPES.READ,
  "turso.database.get": TURSO_SCOPES.READ,
  "turso.sql.query": TURSO_SCOPES.READ,
  "turso.database.create": TURSO_SCOPES.WRITE,
  "turso.sql.exec": TURSO_SCOPES.WRITE,
  "turso.token.mint": TURSO_SCOPES.WRITE,
};

export const TURSO_TOOL_DEFINITIONS: ReadonlyArray<AdapterToolDefinition> = [
  {
    name: "turso.databases.list",
    description: "List Turso databases in the configured organization.",
    inputSchema: { type: "object", properties: {}, additionalProperties: false },
    readOnly: true,
  },
  {
    name: "turso.database.get",
    description: "Get metadata for a Turso database.",
    inputSchema: {
      type: "object",
      properties: {
        database: { type: "string", minLength: 1, maxLength: 63 },
      },
      required: ["database"],
      additionalProperties: false,
    },
    readOnly: true,
  },
  {
    name: "turso.sql.query",
    description:
      "Execute a read-only SQL query (SELECT/PRAGMA/EXPLAIN/WITH) against a Turso database (auto-routes fleet-queue and fleet-platform via d1-gateway).",
    inputSchema: {
      type: "object",
      properties: {
        database: { type: "string", minLength: 1, maxLength: 63 },
        sql: { type: "string", minLength: 1, maxLength: 32768 },
        args: { type: "array", items: {} },
      },
      required: ["database", "sql"],
      additionalProperties: false,
    },
    readOnly: true,
  },
  {
    name: "turso.database.create",
    description: "Create a new Turso database in the configured organization.",
    inputSchema: {
      type: "object",
      properties: {
        name: { type: "string", minLength: 1, maxLength: 63 },
        group: { type: "string", minLength: 1, maxLength: 63 },
      },
      required: ["name"],
      additionalProperties: false,
    },
    readOnly: false,
  },
  {
    name: "turso.sql.exec",
    description:
      "Execute a read/write SQL statement against a Turso database (auto-routes fleet-queue and fleet-platform via d1-gateway).",
    inputSchema: {
      type: "object",
      properties: {
        database: { type: "string", minLength: 1, maxLength: 63 },
        sql: { type: "string", minLength: 1, maxLength: 32768 },
        args: { type: "array", items: {} },
      },
      required: ["database", "sql"],
      additionalProperties: false,
    },
    readOnly: false,
  },
  {
    name: "turso.token.mint",
    description:
      "Mint a Turso database auth token and store it directly in Fleet Secrets Door under target_secret_name. Never returns the raw JWT token.",
    inputSchema: {
      type: "object",
      properties: {
        database: { type: "string", minLength: 1, maxLength: 63 },
        authorization: { type: "string", enum: ["full-access", "read-only"] },
        expiration: { type: "string", maxLength: 16 },
        target_secret_name: { type: "string", minLength: 2, maxLength: 128 },
      },
      required: ["database", "target_secret_name"],
      additionalProperties: false,
    },
    readOnly: false,
  },
];

type FetchFn = (url: string, init: RequestInit) => Promise<Response>;

function isRecord(x: unknown): x is Record<string, unknown> {
  return typeof x === "object" && x !== null && !Array.isArray(x);
}

function scrub(text: string, secrets: readonly (string | undefined)[]): string {
  let out = text;
  for (const s of secrets) {
    if (s && s.length >= 6) {
      out = out.split(s).join("[REDACTED]");
    }
  }
  return out;
}

function normalizeHttpBase(raw: string): string | null {
  try {
    const parsed = new URL(raw);
    if (parsed.protocol !== "https:" && parsed.protocol !== "http:") return null;
    return parsed.href.endsWith("/") ? parsed.href.slice(0, -1) : parsed.href;
  } catch {
    return null;
  }
}

function resolvePlatformConfig(env: unknown): { base: string; org: string; token: string } | null {
  if (!isRecord(env)) return null;
  const token = typeof env.TURSO_PLATFORM_API_TOKEN === "string" ? env.TURSO_PLATFORM_API_TOKEN.trim() : "";
  if (!token) return null;
  const rawBase =
    typeof env.TURSO_API_BASE === "string" && env.TURSO_API_BASE.trim()
      ? env.TURSO_API_BASE.trim()
      : DEFAULT_TURSO_API_BASE;
  const base = normalizeHttpBase(rawBase);
  if (!base) return null;
  const org = typeof env.TURSO_ORG === "string" && env.TURSO_ORG.trim() ? env.TURSO_ORG.trim() : DEFAULT_TURSO_ORG;
  if (!SAFE_DB_NAME_RE.test(org)) return null;
  return { base, org, token };
}

function resolveSqlTarget(
  database: string,
  env: unknown,
  readOnly: boolean,
): { url: string; token: string; route: "d1-gateway" | "hrana" } | null {
  if (!isRecord(env)) return null;
  const org = typeof env.TURSO_ORG === "string" && env.TURSO_ORG.trim() ? env.TURSO_ORG.trim() : DEFAULT_TURSO_ORG;
  const region =
    typeof env.TURSO_REGION === "string" && env.TURSO_REGION.trim() ? env.TURSO_REGION.trim() : DEFAULT_TURSO_REGION;
  const fleetToken = typeof env.TURSO_FLEET_QUEUE_TOKEN === "string" ? env.TURSO_FLEET_QUEUE_TOKEN.trim() : "";
  const atlasToken = typeof env.TURSO_ATLAS_RO_TOKEN === "string" ? env.TURSO_ATLAS_RO_TOKEN.trim() : "";
  const genericToken = typeof env.TURSO_SQL_TOKEN === "string" ? env.TURSO_SQL_TOKEN.trim() : "";

  if (D1_GATEWAY_DBS.has(database)) {
    const rawGw =
      typeof env.D1_GATEWAY_BASE === "string" && env.D1_GATEWAY_BASE.trim()
        ? env.D1_GATEWAY_BASE.trim()
        : DEFAULT_D1_GATEWAY_BASE;
    const gwBase = normalizeHttpBase(rawGw);
    const token = fleetToken || genericToken;
    if (!gwBase || !token) return null;
    return { url: `${gwBase}/db/${encodeURIComponent(database)}/v2/pipeline`, token, route: "d1-gateway" };
  }

  let token = genericToken;
  if (database === "atlas" && readOnly && atlasToken) {
    token = atlasToken;
  } else if (!token && readOnly && database.startsWith("atlas") && atlasToken) {
    token = atlasToken;
  }
  if (!token) return null;
  return {
    url: `https://${encodeURIComponent(database)}-${encodeURIComponent(org)}.${encodeURIComponent(region)}.turso.io/v2/pipeline`,
    token,
    route: "hrana",
  };
}

export function isTursoPlatformConfigured(env: unknown): boolean {
  return resolvePlatformConfig(env) !== null;
}

function encodeHranaArg(value: unknown): Record<string, unknown> {
  if (value === null || value === undefined) return { type: "null" };
  if (typeof value === "number" && Number.isInteger(value)) return { type: "integer", value: String(value) };
  if (typeof value === "number" && Number.isFinite(value)) return { type: "float", value };
  if (typeof value === "boolean") return { type: "integer", value: value ? "1" : "0" };
  return { type: "text", value: String(value) };
}

async function readBoundedJson(response: Response): Promise<unknown> {
  if (!response.body) return null;
  const contentLength = response.headers.get("content-length");
  if (contentLength !== null && (!/^[0-9]+$/u.test(contentLength) || Number(contentLength) > MAX_RESPONSE_BYTES)) {
    await response.body.cancel();
    throw new Error("response too large");
  }
  const reader = response.body.getReader();
  const decoder = new TextDecoder("utf-8", { fatal: true });
  let size = 0;
  let text = "";
  try {
    for (;;) {
      const chunk = await reader.read();
      if (chunk.done) break;
      size += chunk.value.byteLength;
      if (size > MAX_RESPONSE_BYTES) throw new Error("response too large");
      text += decoder.decode(chunk.value, { stream: true });
    }
    text += decoder.decode();
    return text ? (JSON.parse(text) as unknown) : null;
  } catch (err) {
    void reader.cancel().catch(() => {});
    throw err;
  } finally {
    reader.releaseLock();
  }
}

async function tursoRequest(
  url: string,
  init: RequestInit,
  secretsToScrub: readonly (string | undefined)[],
  fetchFn: FetchFn,
): Promise<AdapterCallResult> {
  const controller = new AbortController();
  const timeout = setTimeout(() => controller.abort(), FETCH_TIMEOUT_MS);
  try {
    const response = await fetchFn(url, {
      ...init,
      redirect: "manual",
      signal: controller.signal,
    });
    if (response.status >= 300 && response.status < 400) {
      return {
        ok: false,
        status: 502,
        error: "turso_unavailable",
        message: "Turso upstream returned an unexpected redirect.",
      };
    }
    if (!response.ok) {
      return {
        ok: false,
        status: response.status >= 400 && response.status < 500 ? response.status : 502,
        error: response.status === 401 || response.status === 403 ? "turso_auth_failed" : "turso_api_error",
        message: scrub(`Turso upstream returned HTTP ${response.status}.`, secretsToScrub),
      };
    }
    const contentType = response.headers.get("content-type")?.split(";")[0]?.trim().toLowerCase();
    if (contentType && contentType !== "application/json") {
      return {
        ok: false,
        status: 502,
        error: "turso_unavailable",
        message: "Turso upstream returned a non-JSON response.",
      };
    }
    const data = await readBoundedJson(response);
    return { ok: true, data };
  } catch (err) {
    const msg = err instanceof Error ? err.message : "request failed";
    return {
      ok: false,
      status: 502,
      error: "turso_unavailable",
      message: scrub(`Turso request failed: ${msg}`, secretsToScrub),
    };
  } finally {
    clearTimeout(timeout);
  }
}

export async function handleTursoToolCall(
  toolName: string,
  args: Record<string, unknown>,
  env: unknown,
  context: AdapterCallContext,
  fetchFn: FetchFn = (url, init) => fetch(url, init),
): Promise<AdapterCallResult> {
  const requiredScope = TURSO_TOOL_REQUIRED_SCOPES[toolName];
  if (!requiredScope) {
    return { ok: false, status: 404, error: "unknown_tool", message: `Unknown Turso tool: ${toolName}` };
  }
  if (!context?.ownerVerified || !context.grantedScopes.has(requiredScope)) {
    return {
      ok: false,
      status: 403,
      error: "forbidden_capability",
      message: `Tool ${toolName} requires verified owner and scope ${requiredScope}.`,
    };
  }
  if (!isRecord(args)) {
    return { ok: false, status: 400, error: "invalid_args", message: "Arguments must be a JSON object." };
  }

  if (toolName === "turso.databases.list") {
    const cfg = resolvePlatformConfig(env);
    if (!cfg) {
      return {
        ok: false,
        status: 503,
        error: "turso_unconfigured",
        message: "Turso Platform API requires TURSO_PLATFORM_API_TOKEN.",
      };
    }
    return tursoRequest(
      `${cfg.base}/v1/organizations/${encodeURIComponent(cfg.org)}/databases`,
      { method: "GET", headers: { accept: "application/json", authorization: `Bearer ${cfg.token}` } },
      [cfg.token],
      fetchFn,
    );
  }

  if (toolName === "turso.database.get") {
    const db = typeof args.database === "string" ? args.database.trim() : "";
    if (!SAFE_DB_NAME_RE.test(db)) {
      return { ok: false, status: 400, error: "invalid_args", message: "Invalid database name." };
    }
    const cfg = resolvePlatformConfig(env);
    if (!cfg) {
      return {
        ok: false,
        status: 503,
        error: "turso_unconfigured",
        message: "Turso Platform API requires TURSO_PLATFORM_API_TOKEN.",
      };
    }
    return tursoRequest(
      `${cfg.base}/v1/organizations/${encodeURIComponent(cfg.org)}/databases/${encodeURIComponent(db)}`,
      { method: "GET", headers: { accept: "application/json", authorization: `Bearer ${cfg.token}` } },
      [cfg.token],
      fetchFn,
    );
  }

  if (toolName === "turso.database.create") {
    const name = typeof args.name === "string" ? args.name.trim() : "";
    if (!SAFE_DB_NAME_RE.test(name)) {
      return { ok: false, status: 400, error: "invalid_args", message: "Invalid database name." };
    }
    const body: Record<string, unknown> = { name };
    if (args.group !== undefined) {
      if (typeof args.group !== "string" || !SAFE_DB_NAME_RE.test(args.group.trim())) {
        return { ok: false, status: 400, error: "invalid_args", message: "Invalid database group." };
      }
      body.group = args.group.trim();
    }
    const cfg = resolvePlatformConfig(env);
    if (!cfg) {
      return {
        ok: false,
        status: 503,
        error: "turso_unconfigured",
        message: "Turso Platform API requires TURSO_PLATFORM_API_TOKEN.",
      };
    }
    return tursoRequest(
      `${cfg.base}/v1/organizations/${encodeURIComponent(cfg.org)}/databases`,
      {
        method: "POST",
        headers: {
          accept: "application/json",
          "content-type": "application/json",
          authorization: `Bearer ${cfg.token}`,
        },
        body: JSON.stringify(body),
      },
      [cfg.token],
      fetchFn,
    );
  }

  if (toolName === "turso.sql.query" || toolName === "turso.sql.exec") {
    const readOnly = toolName === "turso.sql.query";
    const db = typeof args.database === "string" ? args.database.trim() : "";
    const sql = typeof args.sql === "string" ? args.sql : "";
    if (!SAFE_DB_NAME_RE.test(db) || !sql.trim() || sql.length > 32768) {
      return { ok: false, status: 400, error: "invalid_args", message: "Valid database and sql string required." };
    }
    if (readOnly && !isReadOnlySql(sql)) {
      return {
        ok: false,
        status: 403,
        error: "forbidden_capability",
        message:
          "turso.sql.query permits read-only SELECT/PRAGMA/EXPLAIN/WITH statements only; use turso.sql.exec for mutations.",
      };
    }
    if (args.args !== undefined && !Array.isArray(args.args)) {
      return { ok: false, status: 400, error: "invalid_args", message: "args must be an array." };
    }
    const target = resolveSqlTarget(db, env, readOnly);
    if (!target) {
      return {
        ok: false,
        status: 503,
        error: "turso_unconfigured",
        message: `No Turso SQL token configured for database "${db}".`,
      };
    }
    const stmt: Record<string, unknown> = { sql };
    if (Array.isArray(args.args) && args.args.length > 0) {
      stmt.args = args.args.map(encodeHranaArg);
    }
    const res = await tursoRequest(
      target.url,
      {
        method: "POST",
        headers: {
          accept: "application/json",
          "content-type": "application/json",
          authorization: `Bearer ${target.token}`,
        },
        body: JSON.stringify({
          requests: [{ type: "execute", stmt }, { type: "close" }],
        }),
      },
      [target.token],
      fetchFn,
    );
    if (!res.ok) return res;
    return {
      ok: true,
      data: {
        database: db,
        route: target.route,
        pipeline: res.data,
      },
    };
  }

  if (toolName === "turso.token.mint") {
    const db = typeof args.database === "string" ? args.database.trim() : "";
    const targetSecretName = typeof args.target_secret_name === "string" ? args.target_secret_name.trim() : "";
    const authorization = args.authorization === undefined ? "read-only" : args.authorization;
    const expiration = args.expiration === undefined ? "7d" : args.expiration;
    if (!SAFE_DB_NAME_RE.test(db)) {
      return { ok: false, status: 400, error: "invalid_args", message: "Invalid database name." };
    }
    if (!SAFE_SECRET_NAME_RE.test(targetSecretName)) {
      return {
        ok: false,
        status: 400,
        error: "invalid_args",
        message: "target_secret_name is required (minted Turso JWTs are never returned raw).",
      };
    }
    if (authorization !== "full-access" && authorization !== "read-only") {
      return {
        ok: false,
        status: 400,
        error: "invalid_args",
        message: "authorization must be full-access or read-only.",
      };
    }
    if (typeof expiration !== "string" || !SAFE_EXPIRATION_RE.test(expiration)) {
      return {
        ok: false,
        status: 400,
        error: "invalid_args",
        message: "Invalid expiration format (e.g. 1h, 7d, never).",
      };
    }
    const cfg = resolvePlatformConfig(env);
    const doorBase =
      isRecord(env) && typeof env.FLEET_HOSTED_BASE === "string"
        ? normalizeHttpBase(env.FLEET_HOSTED_BASE.trim())
        : null;
    const doorToken =
      isRecord(env) && typeof env.FLEET_SECRETS_DOOR_TOKEN === "string" ? env.FLEET_SECRETS_DOOR_TOKEN.trim() : "";
    if (!cfg || !doorBase || !doorToken) {
      return {
        ok: false,
        status: 503,
        error: "turso_unconfigured",
        message: "turso.token.mint requires TURSO_PLATFORM_API_TOKEN, FLEET_HOSTED_BASE, and FLEET_SECRETS_DOOR_TOKEN.",
      };
    }

    const params = new URLSearchParams({ authorization, expiration });
    const mintRes = await tursoRequest(
      `${cfg.base}/v1/organizations/${encodeURIComponent(cfg.org)}/databases/${encodeURIComponent(db)}/auth/tokens?${params.toString()}`,
      {
        method: "POST",
        headers: { accept: "application/json", authorization: `Bearer ${cfg.token}` },
      },
      [cfg.token, doorToken],
      fetchFn,
    );
    if (!mintRes.ok) return mintRes;
    const jwt = isRecord(mintRes.data) && typeof mintRes.data.jwt === "string" ? mintRes.data.jwt : "";
    if (!jwt) {
      return {
        ok: false,
        status: 502,
        error: "turso_api_error",
        message: "Turso token mint response did not include a jwt field.",
      };
    }

    const syncRes = await tursoRequest(
      `${doorBase}/v1/secrets/sync`,
      {
        method: "POST",
        headers: {
          accept: "application/json",
          "content-type": "application/json",
          authorization: `Bearer ${doorToken}`,
        },
        body: JSON.stringify({ name: targetSecretName, value: jwt }),
      },
      [cfg.token, doorToken, jwt],
      fetchFn,
    );
    if (!syncRes.ok) {
      return {
        ok: false,
        status: 502,
        error: "secrets_door_failed",
        message: scrub("Minted token could not be stored in Fleet Secrets Door.", [cfg.token, doorToken, jwt]),
      };
    }

    return {
      ok: true,
      data: {
        database: db,
        authorization,
        expiration,
        secret_name: targetSecretName,
        delivered: true,
      },
    };
  }

  return { ok: false, status: 404, error: "unknown_tool", message: `Unknown Turso tool: ${toolName}` };
}
