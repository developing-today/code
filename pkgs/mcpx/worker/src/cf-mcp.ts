// Cloudflare API v4 adapter for the private MCP front door (M3).
//
// - Wraps https://api.cloudflare.com/client/v4 with CF_API_TOKEN & CF_ACCOUNT_ID.
// - Separates `cf:read` and `cf:write` scopes.
// - `cf.d1.query` allows read-only SELECT/PRAGMA/EXPLAIN/WITH under `cf:read`,
//   and requires `cf:write` for any mutating or multi-statement SQL.
// - Fails closed with `503 cf_unconfigured` when CF_API_TOKEN or CF_ACCOUNT_ID
//   is missing. Uses `redirect: "manual"`, bounded timeouts, bounded responses,
//   and token scrubbing.

export const CF_SCOPES = {
  READ: "cf:read",
  WRITE: "cf:write",
} as const;

export type CfScope = (typeof CF_SCOPES)[keyof typeof CF_SCOPES];

export interface CfEnv {
  CF_API_TOKEN?: string;
  CF_ACCOUNT_ID?: string;
  CF_API_BASE?: string;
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

const DEFAULT_CF_API_BASE = "https://api.cloudflare.com/client/v4";
const FETCH_TIMEOUT_MS = 8000;
const MAX_RESPONSE_BYTES = 1024 * 1024;
const SAFE_ID_RE = /^[A-Za-z0-9._-]+$/u;
const SAFE_DNS_TYPE_RE = /^(A|AAAA|CNAME|TXT|MX|NS|SRV|CAA|PTR)$/u;
const SAFE_BUCKET_NAME_RE = /^[a-z0-9][a-z0-9-]{1,61}[a-z0-9]$/u;

export const CF_TOOL_REQUIRED_SCOPES: Readonly<Record<string, CfScope>> = {
  "cf.account.get": CF_SCOPES.READ,
  "cf.zones.list": CF_SCOPES.READ,
  "cf.dns.list": CF_SCOPES.READ,
  "cf.workers.list": CF_SCOPES.READ,
  "cf.workers.versions.list": CF_SCOPES.READ,
  "cf.workers.deployments.list": CF_SCOPES.READ,
  "cf.kv.namespaces.list": CF_SCOPES.READ,
  "cf.kv.keys.list": CF_SCOPES.READ,
  "cf.d1.databases.list": CF_SCOPES.READ,
  "cf.r2.buckets.list": CF_SCOPES.READ,
  "cf.queues.list": CF_SCOPES.READ,
  "cf.routes.list": CF_SCOPES.READ,
  "cf.dns.upsert": CF_SCOPES.WRITE,
  "cf.kv.put": CF_SCOPES.WRITE,
  "cf.kv.delete": CF_SCOPES.WRITE,
  // Read-only SQL is allowed with cf:read; mutations strictly require cf:write.
  "cf.d1.query": CF_SCOPES.READ,
  "cf.r2.bucket.create": CF_SCOPES.WRITE,
};

export const CF_TOOL_DEFINITIONS: ReadonlyArray<AdapterToolDefinition> = [
  {
    name: "cf.account.get",
    description: "Get metadata for the configured Cloudflare account.",
    inputSchema: { type: "object", properties: {}, additionalProperties: false },
    readOnly: true,
  },
  {
    name: "cf.zones.list",
    description: "List Cloudflare DNS zones.",
    inputSchema: {
      type: "object",
      properties: {
        name: { type: "string", maxLength: 253 },
        page: { type: "integer", minimum: 1, maximum: 1000 },
        per_page: { type: "integer", minimum: 1, maximum: 50 },
      },
      additionalProperties: false,
    },
    readOnly: true,
  },
  {
    name: "cf.dns.list",
    description: "List DNS records in a Cloudflare zone.",
    inputSchema: {
      type: "object",
      properties: {
        zone_id: { type: "string", minLength: 1, maxLength: 64 },
        name: { type: "string", maxLength: 253 },
        type: { type: "string", enum: ["A", "AAAA", "CNAME", "TXT", "MX", "NS", "SRV", "CAA", "PTR"] },
        per_page: { type: "integer", minimum: 1, maximum: 100 },
      },
      required: ["zone_id"],
      additionalProperties: false,
    },
    readOnly: true,
  },
  {
    name: "cf.workers.list",
    description: "List Cloudflare Workers scripts in the account.",
    inputSchema: { type: "object", properties: {}, additionalProperties: false },
    readOnly: true,
  },
  {
    name: "cf.workers.versions.list",
    description: "List versions for a Cloudflare Worker script.",
    inputSchema: {
      type: "object",
      properties: {
        script_name: { type: "string", minLength: 1, maxLength: 128 },
        per_page: { type: "integer", minimum: 1, maximum: 100 },
      },
      required: ["script_name"],
      additionalProperties: false,
    },
    readOnly: true,
  },
  {
    name: "cf.workers.deployments.list",
    description: "List deployments for a Cloudflare Worker script.",
    inputSchema: {
      type: "object",
      properties: {
        script_name: { type: "string", minLength: 1, maxLength: 128 },
      },
      required: ["script_name"],
      additionalProperties: false,
    },
    readOnly: true,
  },
  {
    name: "cf.kv.namespaces.list",
    description: "List Cloudflare Workers KV namespaces in the account.",
    inputSchema: {
      type: "object",
      properties: {
        page: { type: "integer", minimum: 1, maximum: 1000 },
        per_page: { type: "integer", minimum: 1, maximum: 100 },
      },
      additionalProperties: false,
    },
    readOnly: true,
  },
  {
    name: "cf.kv.keys.list",
    description: "List keys in a Cloudflare Workers KV namespace.",
    inputSchema: {
      type: "object",
      properties: {
        namespace_id: { type: "string", minLength: 1, maxLength: 64 },
        prefix: { type: "string", maxLength: 256 },
        limit: { type: "integer", minimum: 1, maximum: 1000 },
        cursor: { type: "string", maxLength: 512 },
      },
      required: ["namespace_id"],
      additionalProperties: false,
    },
    readOnly: true,
  },
  {
    name: "cf.d1.databases.list",
    description: "List Cloudflare D1 databases in the account.",
    inputSchema: {
      type: "object",
      properties: {
        name: { type: "string", maxLength: 128 },
        page: { type: "integer", minimum: 1, maximum: 1000 },
        per_page: { type: "integer", minimum: 1, maximum: 100 },
      },
      additionalProperties: false,
    },
    readOnly: true,
  },
  {
    name: "cf.r2.buckets.list",
    description: "List Cloudflare R2 buckets in the account.",
    inputSchema: {
      type: "object",
      properties: {
        name_contains: { type: "string", maxLength: 128 },
        per_page: { type: "integer", minimum: 1, maximum: 1000 },
      },
      additionalProperties: false,
    },
    readOnly: true,
  },
  {
    name: "cf.queues.list",
    description: "List Cloudflare Queues in the account.",
    inputSchema: { type: "object", properties: {}, additionalProperties: false },
    readOnly: true,
  },
  {
    name: "cf.routes.list",
    description: "List Cloudflare Workers routes for a zone.",
    inputSchema: {
      type: "object",
      properties: {
        zone_id: { type: "string", minLength: 1, maxLength: 64 },
      },
      required: ["zone_id"],
      additionalProperties: false,
    },
    readOnly: true,
  },
  {
    name: "cf.dns.upsert",
    description: "Create or update a DNS record in a Cloudflare zone.",
    inputSchema: {
      type: "object",
      properties: {
        zone_id: { type: "string", minLength: 1, maxLength: 64 },
        record_id: { type: "string", minLength: 1, maxLength: 64 },
        type: { type: "string", enum: ["A", "AAAA", "CNAME", "TXT", "MX", "NS", "SRV", "CAA", "PTR"] },
        name: { type: "string", minLength: 1, maxLength: 253 },
        content: { type: "string", minLength: 1, maxLength: 4096 },
        ttl: { type: "integer", minimum: 1, maximum: 86400 },
        proxied: { type: "boolean" },
        priority: { type: "integer", minimum: 0, maximum: 65535 },
      },
      required: ["zone_id", "type", "name", "content"],
      additionalProperties: false,
    },
    readOnly: false,
  },
  {
    name: "cf.kv.put",
    description: "Write a key-value entry in a Cloudflare Workers KV namespace.",
    inputSchema: {
      type: "object",
      properties: {
        namespace_id: { type: "string", minLength: 1, maxLength: 64 },
        key: { type: "string", minLength: 1, maxLength: 512 },
        value: { type: "string", maxLength: 131072 },
        expiration_ttl: { type: "integer", minimum: 60 },
      },
      required: ["namespace_id", "key", "value"],
      additionalProperties: false,
    },
    readOnly: false,
  },
  {
    name: "cf.kv.delete",
    description: "Delete a key from a Cloudflare Workers KV namespace.",
    inputSchema: {
      type: "object",
      properties: {
        namespace_id: { type: "string", minLength: 1, maxLength: 64 },
        key: { type: "string", minLength: 1, maxLength: 512 },
      },
      required: ["namespace_id", "key"],
      additionalProperties: false,
    },
    readOnly: false,
  },
  {
    name: "cf.d1.query",
    description:
      "Execute SQL against a Cloudflare D1 database. Read-only queries (SELECT/PRAGMA/EXPLAIN/WITH) require cf:read; mutations require cf:write.",
    inputSchema: {
      type: "object",
      properties: {
        database_id: { type: "string", minLength: 1, maxLength: 64 },
        sql: { type: "string", minLength: 1, maxLength: 32768 },
        params: { type: "array", items: {} },
      },
      required: ["database_id", "sql"],
      additionalProperties: false,
    },
    readOnly: false,
  },
  {
    name: "cf.r2.bucket.create",
    description: "Create a Cloudflare R2 bucket in the account.",
    inputSchema: {
      type: "object",
      properties: {
        name: { type: "string", minLength: 3, maxLength: 63 },
        location_hint: { type: "string", maxLength: 32 },
        jurisdiction: { type: "string", enum: ["default", "eu", "fedramp"] },
      },
      required: ["name"],
      additionalProperties: false,
    },
    readOnly: false,
  },
];

type FetchFn = (url: string, init: RequestInit) => Promise<Response>;

function isRecord(x: unknown): x is Record<string, unknown> {
  return typeof x === "object" && x !== null && !Array.isArray(x);
}

function scrub(text: string, token: string): string {
  if (!token || token.length < 6) return text;
  return text.split(token).join("[REDACTED]");
}

function resolveCfConfig(env: unknown): { base: string; token: string; accountId: string } | null {
  if (!isRecord(env)) return null;
  const token = typeof env.CF_API_TOKEN === "string" ? env.CF_API_TOKEN.trim() : "";
  const accountId = typeof env.CF_ACCOUNT_ID === "string" ? env.CF_ACCOUNT_ID.trim() : "";
  if (!token || !accountId || !SAFE_ID_RE.test(accountId)) return null;
  const rawBase =
    typeof env.CF_API_BASE === "string" && env.CF_API_BASE.trim() ? env.CF_API_BASE.trim() : DEFAULT_CF_API_BASE;
  try {
    const parsed = new URL(rawBase);
    if (parsed.protocol !== "https:" && parsed.protocol !== "http:") return null;
    const base = parsed.href.endsWith("/") ? parsed.href.slice(0, -1) : parsed.href;
    return { base, token, accountId };
  } catch {
    return null;
  }
}

export function isCfConfigured(env: unknown): boolean {
  return resolveCfConfig(env) !== null;
}

function safeId(value: unknown): string | null {
  if (typeof value !== "string") return null;
  const trimmed = value.trim();
  if (!trimmed || trimmed.length > 128 || !SAFE_ID_RE.test(trimmed)) return null;
  return trimmed;
}

/**
 * Conservative read-only SQL check for D1 queries:
 *   - Rejects multiple statements (semicolons outside trailing whitespace).
 *   - Strips leading SQL comments and checks that the statement begins with
 *     SELECT, PRAGMA, EXPLAIN, or WITH (and contains no mutating keywords).
 */
export function isReadOnlySql(sql: string): boolean {
  let stripped = sql.trim();
  while (stripped.startsWith("--") || stripped.startsWith("/*")) {
    if (stripped.startsWith("--")) {
      const nl = stripped.indexOf("\n");
      if (nl === -1) return false;
      stripped = stripped.slice(nl + 1).trim();
    } else {
      const end = stripped.indexOf("*/");
      if (end === -1) return false;
      stripped = stripped.slice(end + 2).trim();
    }
  }
  const withoutTrailingSemi = stripped.replace(/;+\s*$/u, "").trim();
  if (!withoutTrailingSemi) return false;
  // Remove single-quoted string literals before scanning for semicolons or write verbs.
  const dequoted = withoutTrailingSemi.replace(/'(?:''|[^'])*'/gu, "''");
  if (dequoted.includes(";")) return false;
  if (!/^(SELECT|PRAGMA|EXPLAIN|WITH)\b/iu.test(dequoted)) return false;
  if (/\b(INSERT|UPDATE|DELETE|DROP|ALTER|CREATE|REPLACE|TRUNCATE|ATTACH|DETACH|VACUUM|REINDEX)\b/iu.test(dequoted)) {
    return false;
  }
  return true;
}

async function readBoundedResponse(response: Response): Promise<unknown> {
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
    const contentType = response.headers.get("content-type")?.split(";")[0]?.trim().toLowerCase();
    if (contentType === "application/json") {
      return JSON.parse(text) as unknown;
    }
    return { text };
  } catch (err) {
    void reader.cancel().catch(() => {});
    throw err;
  } finally {
    reader.releaseLock();
  }
}

async function cfRequest(url: string, init: RequestInit, token: string, fetchFn: FetchFn): Promise<AdapterCallResult> {
  const controller = new AbortController();
  const timeout = setTimeout(() => controller.abort(), FETCH_TIMEOUT_MS);
  try {
    const headers = new Headers(init.headers);
    headers.set("authorization", `Bearer ${token}`);
    if (!headers.has("accept")) headers.set("accept", "application/json");
    const response = await fetchFn(url, {
      ...init,
      headers,
      redirect: "manual",
      signal: controller.signal,
    });
    if (response.status >= 300 && response.status < 400) {
      return {
        ok: false,
        status: 502,
        error: "cf_unavailable",
        message: "Cloudflare API returned an unexpected redirect.",
      };
    }
    const payload = await readBoundedResponse(response);
    if (!response.ok) {
      return {
        ok: false,
        status: response.status >= 400 && response.status < 500 ? response.status : 502,
        error: response.status === 401 || response.status === 403 ? "cf_auth_failed" : "cf_api_error",
        message: scrub(`Cloudflare API returned HTTP ${response.status}.`, token),
      };
    }
    return { ok: true, data: payload };
  } catch (err) {
    const msg = err instanceof Error ? err.message : "request failed";
    return {
      ok: false,
      status: 502,
      error: "cf_unavailable",
      message: scrub(`Cloudflare API request failed: ${msg}`, token),
    };
  } finally {
    clearTimeout(timeout);
  }
}

function appendPagination(params: URLSearchParams, args: Record<string, unknown>, maxPerPage: number): string | null {
  if (args.page !== undefined) {
    if (typeof args.page !== "number" || !Number.isInteger(args.page) || args.page < 1 || args.page > 1000) {
      return "page must be an integer between 1 and 1000.";
    }
    params.set("page", String(args.page));
  }
  if (args.per_page !== undefined) {
    if (
      typeof args.per_page !== "number" ||
      !Number.isInteger(args.per_page) ||
      args.per_page < 1 ||
      args.per_page > maxPerPage
    ) {
      return `per_page must be an integer between 1 and ${maxPerPage}.`;
    }
    params.set("per_page", String(args.per_page));
  }
  return null;
}

export async function handleCfToolCall(
  toolName: string,
  args: Record<string, unknown>,
  env: unknown,
  context: AdapterCallContext,
  fetchFn: FetchFn = (url, init) => fetch(url, init),
): Promise<AdapterCallResult> {
  const requiredScope = CF_TOOL_REQUIRED_SCOPES[toolName];
  if (!requiredScope) {
    return { ok: false, status: 404, error: "unknown_tool", message: `Unknown Cloudflare tool: ${toolName}` };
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

  const config = resolveCfConfig(env);
  if (!config) {
    return {
      ok: false,
      status: 503,
      error: "cf_unconfigured",
      message: "Cloudflare adapter requires CF_API_TOKEN and CF_ACCOUNT_ID.",
    };
  }

  const acct = `/accounts/${encodeURIComponent(config.accountId)}`;

  switch (toolName) {
    case "cf.account.get":
      return cfRequest(`${config.base}${acct}`, { method: "GET" }, config.token, fetchFn);

    case "cf.zones.list": {
      const params = new URLSearchParams();
      if (typeof args.name === "string" && args.name.trim()) params.set("name", args.name.trim());
      const err = appendPagination(params, args, 50);
      if (err) return { ok: false, status: 400, error: "invalid_args", message: err };
      const qs = params.toString();
      return cfRequest(`${config.base}/zones${qs ? `?${qs}` : ""}`, { method: "GET" }, config.token, fetchFn);
    }

    case "cf.dns.list": {
      const zoneId = safeId(args.zone_id);
      if (!zoneId) return { ok: false, status: 400, error: "invalid_args", message: "Valid zone_id is required." };
      const params = new URLSearchParams();
      if (typeof args.name === "string" && args.name.trim()) params.set("name", args.name.trim());
      if (args.type !== undefined) {
        if (typeof args.type !== "string" || !SAFE_DNS_TYPE_RE.test(args.type)) {
          return { ok: false, status: 400, error: "invalid_args", message: "Invalid DNS record type." };
        }
        params.set("type", args.type);
      }
      const err = appendPagination(params, args, 100);
      if (err) return { ok: false, status: 400, error: "invalid_args", message: err };
      const qs = params.toString();
      return cfRequest(
        `${config.base}/zones/${encodeURIComponent(zoneId)}/dns_records${qs ? `?${qs}` : ""}`,
        { method: "GET" },
        config.token,
        fetchFn,
      );
    }

    case "cf.workers.list":
      return cfRequest(`${config.base}${acct}/workers/scripts`, { method: "GET" }, config.token, fetchFn);

    case "cf.workers.versions.list": {
      const script = safeId(args.script_name);
      if (!script) return { ok: false, status: 400, error: "invalid_args", message: "Valid script_name is required." };
      const params = new URLSearchParams();
      const err = appendPagination(params, args, 100);
      if (err) return { ok: false, status: 400, error: "invalid_args", message: err };
      const qs = params.toString();
      return cfRequest(
        `${config.base}${acct}/workers/scripts/${encodeURIComponent(script)}/versions${qs ? `?${qs}` : ""}`,
        { method: "GET" },
        config.token,
        fetchFn,
      );
    }

    case "cf.workers.deployments.list": {
      const script = safeId(args.script_name);
      if (!script) return { ok: false, status: 400, error: "invalid_args", message: "Valid script_name is required." };
      return cfRequest(
        `${config.base}${acct}/workers/scripts/${encodeURIComponent(script)}/deployments`,
        { method: "GET" },
        config.token,
        fetchFn,
      );
    }

    case "cf.kv.namespaces.list": {
      const params = new URLSearchParams();
      const err = appendPagination(params, args, 100);
      if (err) return { ok: false, status: 400, error: "invalid_args", message: err };
      const qs = params.toString();
      return cfRequest(
        `${config.base}${acct}/storage/kv/namespaces${qs ? `?${qs}` : ""}`,
        { method: "GET" },
        config.token,
        fetchFn,
      );
    }

    case "cf.kv.keys.list": {
      const nsId = safeId(args.namespace_id);
      if (!nsId) return { ok: false, status: 400, error: "invalid_args", message: "Valid namespace_id is required." };
      const params = new URLSearchParams();
      if (typeof args.prefix === "string" && args.prefix) params.set("prefix", args.prefix);
      if (typeof args.cursor === "string" && args.cursor) params.set("cursor", args.cursor);
      if (args.limit !== undefined) {
        if (typeof args.limit !== "number" || !Number.isInteger(args.limit) || args.limit < 1 || args.limit > 1000) {
          return {
            ok: false,
            status: 400,
            error: "invalid_args",
            message: "limit must be an integer between 1 and 1000.",
          };
        }
        params.set("limit", String(args.limit));
      }
      const qs = params.toString();
      return cfRequest(
        `${config.base}${acct}/storage/kv/namespaces/${encodeURIComponent(nsId)}/keys${qs ? `?${qs}` : ""}`,
        { method: "GET" },
        config.token,
        fetchFn,
      );
    }

    case "cf.d1.databases.list": {
      const params = new URLSearchParams();
      if (typeof args.name === "string" && args.name.trim()) params.set("name", args.name.trim());
      const err = appendPagination(params, args, 100);
      if (err) return { ok: false, status: 400, error: "invalid_args", message: err };
      const qs = params.toString();
      return cfRequest(
        `${config.base}${acct}/d1/database${qs ? `?${qs}` : ""}`,
        { method: "GET" },
        config.token,
        fetchFn,
      );
    }

    case "cf.r2.buckets.list": {
      const params = new URLSearchParams();
      if (typeof args.name_contains === "string" && args.name_contains.trim()) {
        params.set("name_contains", args.name_contains.trim());
      }
      const err = appendPagination(params, args, 1000);
      if (err) return { ok: false, status: 400, error: "invalid_args", message: err };
      const qs = params.toString();
      return cfRequest(
        `${config.base}${acct}/r2/buckets${qs ? `?${qs}` : ""}`,
        { method: "GET" },
        config.token,
        fetchFn,
      );
    }

    case "cf.queues.list":
      return cfRequest(`${config.base}${acct}/queues`, { method: "GET" }, config.token, fetchFn);

    case "cf.routes.list": {
      const zoneId = safeId(args.zone_id);
      if (!zoneId) return { ok: false, status: 400, error: "invalid_args", message: "Valid zone_id is required." };
      return cfRequest(
        `${config.base}/zones/${encodeURIComponent(zoneId)}/workers/routes`,
        { method: "GET" },
        config.token,
        fetchFn,
      );
    }

    case "cf.dns.upsert": {
      const zoneId = safeId(args.zone_id);
      const recordId = args.record_id === undefined ? undefined : safeId(args.record_id);
      if (!zoneId || (args.record_id !== undefined && !recordId)) {
        return {
          ok: false,
          status: 400,
          error: "invalid_args",
          message: "Valid zone_id (and optional record_id) required.",
        };
      }
      if (typeof args.type !== "string" || !SAFE_DNS_TYPE_RE.test(args.type)) {
        return { ok: false, status: 400, error: "invalid_args", message: "Invalid DNS record type." };
      }
      if (
        typeof args.name !== "string" ||
        !args.name.trim() ||
        typeof args.content !== "string" ||
        !args.content.trim()
      ) {
        return { ok: false, status: 400, error: "invalid_args", message: "name and content are required strings." };
      }
      const body: Record<string, unknown> = {
        type: args.type,
        name: args.name.trim(),
        content: args.content.trim(),
      };
      if (args.ttl !== undefined) {
        if (typeof args.ttl !== "number" || !Number.isInteger(args.ttl) || args.ttl < 1 || args.ttl > 86400) {
          return {
            ok: false,
            status: 400,
            error: "invalid_args",
            message: "ttl must be an integer between 1 and 86400.",
          };
        }
        body.ttl = args.ttl;
      }
      if (args.proxied !== undefined) {
        if (typeof args.proxied !== "boolean") {
          return { ok: false, status: 400, error: "invalid_args", message: "proxied must be a boolean." };
        }
        body.proxied = args.proxied;
      }
      if (args.priority !== undefined) {
        if (
          typeof args.priority !== "number" ||
          !Number.isInteger(args.priority) ||
          args.priority < 0 ||
          args.priority > 65535
        ) {
          return { ok: false, status: 400, error: "invalid_args", message: "priority must be 0..65535." };
        }
        body.priority = args.priority;
      }
      const path = recordId
        ? `/zones/${encodeURIComponent(zoneId)}/dns_records/${encodeURIComponent(recordId)}`
        : `/zones/${encodeURIComponent(zoneId)}/dns_records`;
      return cfRequest(
        `${config.base}${path}`,
        {
          method: recordId ? "PUT" : "POST",
          headers: { "content-type": "application/json" },
          body: JSON.stringify(body),
        },
        config.token,
        fetchFn,
      );
    }

    case "cf.kv.put": {
      const nsId = safeId(args.namespace_id);
      if (
        !nsId ||
        typeof args.key !== "string" ||
        !args.key ||
        args.key.length > 512 ||
        typeof args.value !== "string"
      ) {
        return {
          ok: false,
          status: 400,
          error: "invalid_args",
          message: "Valid namespace_id, key, and string value required.",
        };
      }
      const params = new URLSearchParams();
      if (args.expiration_ttl !== undefined) {
        if (
          typeof args.expiration_ttl !== "number" ||
          !Number.isInteger(args.expiration_ttl) ||
          args.expiration_ttl < 60
        ) {
          return { ok: false, status: 400, error: "invalid_args", message: "expiration_ttl must be an integer >= 60." };
        }
        params.set("expiration_ttl", String(args.expiration_ttl));
      }
      const qs = params.toString();
      return cfRequest(
        `${config.base}${acct}/storage/kv/namespaces/${encodeURIComponent(nsId)}/values/${encodeURIComponent(args.key)}${qs ? `?${qs}` : ""}`,
        {
          method: "PUT",
          headers: { "content-type": "text/plain; charset=utf-8" },
          body: args.value,
        },
        config.token,
        fetchFn,
      );
    }

    case "cf.kv.delete": {
      const nsId = safeId(args.namespace_id);
      if (!nsId || typeof args.key !== "string" || !args.key || args.key.length > 512) {
        return { ok: false, status: 400, error: "invalid_args", message: "Valid namespace_id and key required." };
      }
      return cfRequest(
        `${config.base}${acct}/storage/kv/namespaces/${encodeURIComponent(nsId)}/values/${encodeURIComponent(args.key)}`,
        { method: "DELETE" },
        config.token,
        fetchFn,
      );
    }

    case "cf.d1.query": {
      const dbId = safeId(args.database_id);
      if (!dbId || typeof args.sql !== "string" || !args.sql.trim() || args.sql.length > 32768) {
        return { ok: false, status: 400, error: "invalid_args", message: "Valid database_id and sql string required." };
      }
      if (!isReadOnlySql(args.sql) && !context.grantedScopes.has(CF_SCOPES.WRITE)) {
        return {
          ok: false,
          status: 403,
          error: "forbidden_capability",
          message: "Mutating or multi-statement D1 SQL requires cf:write scope.",
        };
      }
      const body: Record<string, unknown> = { sql: args.sql };
      if (args.params !== undefined) {
        if (!Array.isArray(args.params)) {
          return { ok: false, status: 400, error: "invalid_args", message: "params must be an array." };
        }
        body.params = args.params;
      }
      return cfRequest(
        `${config.base}${acct}/d1/database/${encodeURIComponent(dbId)}/query`,
        {
          method: "POST",
          headers: { "content-type": "application/json" },
          body: JSON.stringify(body),
        },
        config.token,
        fetchFn,
      );
    }

    case "cf.r2.bucket.create": {
      if (typeof args.name !== "string" || !SAFE_BUCKET_NAME_RE.test(args.name)) {
        return {
          ok: false,
          status: 400,
          error: "invalid_args",
          message: "Bucket name must be 3-63 lowercase alphanumeric characters or hyphens.",
        };
      }
      const body: Record<string, unknown> = { name: args.name };
      if (typeof args.location_hint === "string" && args.location_hint.trim()) {
        body.locationHint = args.location_hint.trim();
      }
      const headers: Record<string, string> = { "content-type": "application/json" };
      if (args.jurisdiction !== undefined) {
        if (args.jurisdiction !== "default" && args.jurisdiction !== "eu" && args.jurisdiction !== "fedramp") {
          return { ok: false, status: 400, error: "invalid_args", message: "Invalid R2 jurisdiction." };
        }
        headers["cf-r2-jurisdiction"] = args.jurisdiction;
      }
      return cfRequest(
        `${config.base}${acct}/r2/buckets`,
        { method: "POST", headers, body: JSON.stringify(body) },
        config.token,
        fetchFn,
      );
    }

    default:
      return { ok: false, status: 404, error: "unknown_tool", message: `Unknown Cloudflare tool: ${toolName}` };
  }
}
