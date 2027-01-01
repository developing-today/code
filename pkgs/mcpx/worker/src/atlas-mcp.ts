// Atlas Search MCP proxy & admin adapter for the private MCP front door (M3).
//
// - `atlas.search` (`atlas:read`) proxies directly to the atlas-search Worker's
//   native stateless Streamable HTTP MCP endpoint (`POST /mcp`, tool `search`).
// - `atlas.cache.*` and `atlas.retained.*` (`atlas:admin`) wrap the gated
//   operator REST endpoints on the same Worker.
// - Fails closed with `503 atlas_unconfigured` when ATLAS_SEARCH_BASE or
//   ATLAS_SEARCH_TOKEN (or ATLAS_AGENT_TOKEN) is unset/invalid.
// - Uses `redirect: "manual"`, bounded 8s timeouts, bounded JSON response sizes,
//   and scrubs bearer tokens from any surfaced error text.

export const ATLAS_SCOPES = {
  READ: "atlas:read",
  ADMIN: "atlas:admin",
} as const;

export type AtlasScope = (typeof ATLAS_SCOPES)[keyof typeof ATLAS_SCOPES];

export interface AtlasEnv {
  ATLAS_SEARCH_BASE?: string;
  ATLAS_SEARCH_TOKEN?: string;
  ATLAS_AGENT_TOKEN?: string;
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

export const ATLAS_TOOL_REQUIRED_SCOPES: Readonly<Record<string, AtlasScope>> = {
  "atlas.search": ATLAS_SCOPES.READ,
  "atlas.cache.inspect": ATLAS_SCOPES.ADMIN,
  "atlas.cache.purge": ATLAS_SCOPES.ADMIN,
  "atlas.retained.audit": ATLAS_SCOPES.ADMIN,
  "atlas.retained.compare": ATLAS_SCOPES.ADMIN,
  "atlas.retained.report": ATLAS_SCOPES.ADMIN,
  "atlas.retained.promote": ATLAS_SCOPES.ADMIN,
};

export const ATLAS_TOOL_DEFINITIONS: ReadonlyArray<AdapterToolDefinition> = [
  {
    name: "atlas.search",
    description: "Search the unified Atlas index via the atlas-search Worker's native MCP POST /mcp endpoint.",
    inputSchema: {
      type: "object",
      properties: {
        query: { type: "string", minLength: 1, maxLength: 512 },
        k: { type: "integer", minimum: 1, maximum: 50 },
        no_cache: { type: "boolean" },
        realtime: { type: "boolean" },
      },
      required: ["query"],
      additionalProperties: false,
    },
    readOnly: true,
  },
  {
    name: "atlas.cache.inspect",
    description: "Inspect cached Atlas query metadata (age, size, hit state) for a query.",
    inputSchema: {
      type: "object",
      properties: {
        query: { type: "string", minLength: 1, maxLength: 512 },
        k: { type: "integer", minimum: 1, maximum: 50 },
      },
      required: ["query"],
      additionalProperties: false,
    },
    readOnly: true,
  },
  {
    name: "atlas.cache.purge",
    description: "Purge a single cached Atlas query entry.",
    inputSchema: {
      type: "object",
      properties: {
        query: { type: "string", minLength: 1, maxLength: 512 },
        k: { type: "integer", minimum: 1, maximum: 50 },
      },
      required: ["query"],
      additionalProperties: false,
    },
    readOnly: false,
  },
  {
    name: "atlas.retained.audit",
    description: "Pin a retained Atlas object version for audit.",
    inputSchema: {
      type: "object",
      properties: {
        object: { type: "string", minLength: 1, maxLength: 256 },
        version: { type: "string", minLength: 1, maxLength: 128 },
      },
      required: ["object", "version"],
      additionalProperties: false,
    },
    readOnly: false,
  },
  {
    name: "atlas.retained.compare",
    description: "Compare two retained Atlas object versions.",
    inputSchema: {
      type: "object",
      properties: {
        object: { type: "string", minLength: 1, maxLength: 256 },
        from: { type: "string", minLength: 1, maxLength: 128 },
        to: { type: "string", minLength: 1, maxLength: 128 },
      },
      required: ["object", "from", "to"],
      additionalProperties: false,
    },
    readOnly: true,
  },
  {
    name: "atlas.retained.report",
    description: "Trigger an on-demand Atlas retention dry-run report.",
    inputSchema: {
      type: "object",
      properties: {},
      additionalProperties: false,
    },
    readOnly: false,
  },
  {
    name: "atlas.retained.promote",
    description: "Move a retained Atlas object class into live-cold storage, the tier for kept-but-rarely-read data.",
    inputSchema: {
      type: "object",
      properties: {
        class: { type: "string", minLength: 1, maxLength: 128 },
      },
      required: ["class"],
      additionalProperties: false,
    },
    readOnly: false,
  },
];

const FETCH_TIMEOUT_MS = 8000;
const MAX_RESPONSE_BYTES = 512 * 1024;
const MAX_QUERY_LEN = 512;
const MAX_K = 50;

type FetchFn = (url: string, init: RequestInit) => Promise<Response>;

function isRecord(x: unknown): x is Record<string, unknown> {
  return typeof x === "object" && x !== null && !Array.isArray(x);
}

function scrub(text: string, token: string): string {
  if (!token || token.length < 6) return text;
  return text.split(token).join("[REDACTED]");
}

function resolveAtlasConfig(env: unknown): { base: string; token: string } | null {
  if (!isRecord(env)) return null;
  const rawBase = typeof env.ATLAS_SEARCH_BASE === "string" ? env.ATLAS_SEARCH_BASE.trim() : "";
  const rawToken =
    (typeof env.ATLAS_SEARCH_TOKEN === "string" && env.ATLAS_SEARCH_TOKEN.trim()) ||
    (typeof env.ATLAS_AGENT_TOKEN === "string" && env.ATLAS_AGENT_TOKEN.trim()) ||
    "";
  if (!rawBase || !rawToken) return null;
  try {
    const parsed = new URL(rawBase);
    if (parsed.protocol !== "https:" && parsed.protocol !== "http:") return null;
    const base = parsed.href.endsWith("/") ? parsed.href.slice(0, -1) : parsed.href;
    return { base, token: rawToken };
  } catch {
    return null;
  }
}

export function isAtlasConfigured(env: unknown): boolean {
  return resolveAtlasConfig(env) !== null;
}

function hasOnlyKeys(args: Record<string, unknown>, allowed: ReadonlySet<string>): boolean {
  return Object.keys(args).every((k) => allowed.has(k));
}

function validateNonEmptyString(value: unknown, maxLen: number): string | null {
  if (typeof value !== "string") return null;
  const trimmed = value.trim();
  if (!trimmed || trimmed.length > maxLen) return null;
  return trimmed;
}

function validateK(value: unknown): number | null {
  if (typeof value !== "number" || !Number.isInteger(value) || value < 1 || value > MAX_K) return null;
  return value;
}

async function readBoundedJson(response: Response): Promise<unknown> {
  if (!response.body) {
    throw new Error("empty body");
  }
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
    return JSON.parse(text) as unknown;
  } catch (err) {
    void reader.cancel().catch(() => {});
    throw err;
  } finally {
    reader.releaseLock();
  }
}

async function requestAtlas(
  url: string,
  init: RequestInit,
  token: string,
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
        error: "atlas_unavailable",
        message: "Atlas upstream returned an unexpected redirect.",
      };
    }
    const contentType = response.headers.get("content-type")?.split(";")[0]?.trim().toLowerCase();
    if (!response.ok) {
      return {
        ok: false,
        status: response.status >= 400 && response.status < 500 ? response.status : 502,
        error: response.status === 401 || response.status === 403 ? "atlas_auth_failed" : "atlas_unavailable",
        message: scrub(`Atlas upstream returned HTTP ${response.status}.`, token),
      };
    }
    if (contentType !== "application/json") {
      return {
        ok: false,
        status: 502,
        error: "atlas_unavailable",
        message: "Atlas upstream returned a non-JSON response.",
      };
    }
    const data = await readBoundedJson(response);
    return { ok: true, data };
  } catch (err) {
    const msg = err instanceof Error ? err.message : "request failed";
    return {
      ok: false,
      status: 502,
      error: "atlas_unavailable",
      message: scrub(`Atlas request failed: ${msg}`, token),
    };
  } finally {
    clearTimeout(timeout);
  }
}

export async function handleAtlasToolCall(
  toolName: string,
  args: Record<string, unknown>,
  env: unknown,
  context: AdapterCallContext,
  fetchFn: FetchFn = (url, init) => fetch(url, init),
): Promise<AdapterCallResult> {
  const requiredScope = ATLAS_TOOL_REQUIRED_SCOPES[toolName];
  if (!requiredScope) {
    return { ok: false, status: 404, error: "unknown_tool", message: `Unknown Atlas tool: ${toolName}` };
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

  const config = resolveAtlasConfig(env);
  if (!config) {
    return {
      ok: false,
      status: 503,
      error: "atlas_unconfigured",
      message: "Atlas adapter requires ATLAS_SEARCH_BASE and ATLAS_SEARCH_TOKEN.",
    };
  }

  const authHeaders: Record<string, string> = {
    accept: "application/json",
    authorization: `Bearer ${config.token}`,
    ...(context.clientId ? { "x-mcpx-client-id": context.clientId } : {}),
  };

  if (toolName === "atlas.search") {
    if (!hasOnlyKeys(args, new Set(["query", "k", "no_cache", "realtime"]))) {
      return { ok: false, status: 400, error: "invalid_args", message: "Unexpected argument for atlas.search." };
    }
    const query = validateNonEmptyString(args.query, MAX_QUERY_LEN);
    if (!query) {
      return { ok: false, status: 400, error: "invalid_args", message: "query must be a non-empty string." };
    }
    const mcpArgs: Record<string, unknown> = { query };
    if (args.k !== undefined) {
      const k = validateK(args.k);
      if (k === null) {
        return { ok: false, status: 400, error: "invalid_args", message: "k must be an integer between 1 and 50." };
      }
      mcpArgs.k = k;
    }
    if (args.no_cache !== undefined) {
      if (typeof args.no_cache !== "boolean") {
        return { ok: false, status: 400, error: "invalid_args", message: "no_cache must be a boolean." };
      }
      mcpArgs.no_cache = args.no_cache;
    }
    if (args.realtime !== undefined) {
      if (typeof args.realtime !== "boolean") {
        return { ok: false, status: 400, error: "invalid_args", message: "realtime must be a boolean." };
      }
      mcpArgs.realtime = args.realtime;
    }

    const res = await requestAtlas(
      `${config.base}/mcp`,
      {
        method: "POST",
        headers: { ...authHeaders, "content-type": "application/json" },
        body: JSON.stringify({
          jsonrpc: "2.0",
          id: 1,
          method: "tools/call",
          params: { name: "search", arguments: mcpArgs },
        }),
      },
      config.token,
      fetchFn,
    );
    if (!res.ok) return res;
    if (!isRecord(res.data)) {
      return { ok: false, status: 502, error: "atlas_unavailable", message: "Malformed MCP response from Atlas." };
    }
    if (res.data.error !== undefined) {
      return {
        ok: false,
        status: 502,
        error: "atlas_mcp_error",
        message: scrub("Atlas MCP returned a JSON-RPC error.", config.token),
      };
    }
    const rpcResult = res.data.result;
    if (!isRecord(rpcResult)) {
      return { ok: false, status: 502, error: "atlas_unavailable", message: "Missing result in Atlas MCP response." };
    }
    if (rpcResult.isError === true) {
      return {
        ok: false,
        status: 502,
        error: "atlas_mcp_error",
        message: scrub("Atlas search tool reported an error.", config.token),
      };
    }
    if (rpcResult.structuredContent !== undefined) {
      return { ok: true, data: rpcResult.structuredContent };
    }
    return { ok: true, data: rpcResult };
  }

  if (toolName === "atlas.cache.inspect") {
    if (!hasOnlyKeys(args, new Set(["query", "k"]))) {
      return { ok: false, status: 400, error: "invalid_args", message: "Unexpected argument for atlas.cache.inspect." };
    }
    const query = validateNonEmptyString(args.query, MAX_QUERY_LEN);
    if (!query) {
      return { ok: false, status: 400, error: "invalid_args", message: "query must be a non-empty string." };
    }
    const params = new URLSearchParams({ query });
    if (args.k !== undefined) {
      const k = validateK(args.k);
      if (k === null) {
        return { ok: false, status: 400, error: "invalid_args", message: "k must be an integer between 1 and 50." };
      }
      params.set("k", String(k));
    }
    return requestAtlas(
      `${config.base}/v1/cache/inspect?${params.toString()}`,
      { method: "GET", headers: authHeaders },
      config.token,
      fetchFn,
    );
  }

  if (toolName === "atlas.cache.purge") {
    if (!hasOnlyKeys(args, new Set(["query", "k"]))) {
      return { ok: false, status: 400, error: "invalid_args", message: "Unexpected argument for atlas.cache.purge." };
    }
    const query = validateNonEmptyString(args.query, MAX_QUERY_LEN);
    if (!query) {
      return { ok: false, status: 400, error: "invalid_args", message: "query must be a non-empty string." };
    }
    const body: Record<string, unknown> = { query };
    if (args.k !== undefined) {
      const k = validateK(args.k);
      if (k === null) {
        return { ok: false, status: 400, error: "invalid_args", message: "k must be an integer between 1 and 50." };
      }
      body.k = k;
    }
    return requestAtlas(
      `${config.base}/v1/cache/purge`,
      { method: "POST", headers: { ...authHeaders, "content-type": "application/json" }, body: JSON.stringify(body) },
      config.token,
      fetchFn,
    );
  }

  if (toolName === "atlas.retained.audit") {
    if (!hasOnlyKeys(args, new Set(["object", "version"]))) {
      return {
        ok: false,
        status: 400,
        error: "invalid_args",
        message: "Unexpected argument for atlas.retained.audit.",
      };
    }
    const object = validateNonEmptyString(args.object, 256);
    const version = validateNonEmptyString(args.version, 128);
    if (!object || !version) {
      return { ok: false, status: 400, error: "invalid_args", message: "object and version are required strings." };
    }
    return requestAtlas(
      `${config.base}/v1/admin/retained/audit`,
      {
        method: "POST",
        headers: { ...authHeaders, "content-type": "application/json" },
        body: JSON.stringify({ object, version }),
      },
      config.token,
      fetchFn,
    );
  }

  if (toolName === "atlas.retained.compare") {
    if (!hasOnlyKeys(args, new Set(["object", "from", "to"]))) {
      return {
        ok: false,
        status: 400,
        error: "invalid_args",
        message: "Unexpected argument for atlas.retained.compare.",
      };
    }
    const object = validateNonEmptyString(args.object, 256);
    const from = validateNonEmptyString(args.from, 128);
    const to = validateNonEmptyString(args.to, 128);
    if (!object || !from || !to) {
      return { ok: false, status: 400, error: "invalid_args", message: "object, from, and to are required strings." };
    }
    const params = new URLSearchParams({ object, from, to });
    return requestAtlas(
      `${config.base}/v1/admin/retained/compare?${params.toString()}`,
      { method: "GET", headers: authHeaders },
      config.token,
      fetchFn,
    );
  }

  if (toolName === "atlas.retained.report") {
    if (Object.keys(args).length > 0) {
      return { ok: false, status: 400, error: "invalid_args", message: "atlas.retained.report takes no arguments." };
    }
    return requestAtlas(
      `${config.base}/v1/admin/retained/report`,
      { method: "POST", headers: { ...authHeaders, "content-type": "application/json" }, body: "{}" },
      config.token,
      fetchFn,
    );
  }

  if (toolName === "atlas.retained.promote") {
    if (!hasOnlyKeys(args, new Set(["class"]))) {
      return {
        ok: false,
        status: 400,
        error: "invalid_args",
        message: "Unexpected argument for atlas.retained.promote.",
      };
    }
    const objectClass = validateNonEmptyString(args.class, 128);
    if (!objectClass) {
      return { ok: false, status: 400, error: "invalid_args", message: "class must be a non-empty string." };
    }
    return requestAtlas(
      `${config.base}/v1/admin/retained/promote`,
      {
        method: "POST",
        headers: { ...authHeaders, "content-type": "application/json" },
        body: JSON.stringify({ class: objectClass }),
      },
      config.token,
      fetchFn,
    );
  }

  return { ok: false, status: 404, error: "unknown_tool", message: `Unknown Atlas tool: ${toolName}` };
}
