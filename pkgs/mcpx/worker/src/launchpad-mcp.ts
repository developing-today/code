// Launchpad catalog provider & full authenticated Launchpad API adapter (M3).
//
// Backwards compatibility:
//   - Preserves LAUNCHPAD_CATALOG_TOOL, LAUNCHPAD_CATALOG_SCOPE,
//     LAUNCHPAD_CATALOG_SCHEMA, and searchLaunchpadCatalog() verbatim for
//     existing callers and tests (#32388).
//
// Full API (M3):
//   - Exports LAUNCHPAD_SCOPES, LAUNCHPAD_TOOL_REQUIRED_SCOPES,
//     LAUNCHPAD_TOOL_DEFINITIONS, and handleLaunchpadToolCall().
//   - Uses id-key-vault.ts to auto-provision each client's real Ed25519
//     identity (`u-<64hex>`) and authenticate via `/try/store/auth` without
//     ever exposing private keys or session cookies to callers.

import {
  DEFAULT_LAUNCHPAD_ORIGIN,
  getLaunchpadSessionCookie,
  getOrCreateClientIdentity,
  IdKeyVaultError,
  resolveLaunchpadOrigin,
  scrubVaultSecrets,
  type IdKeyVaultEnv,
} from "./id-key-vault";

export const LAUNCHPAD_CATALOG_TOOL = "launchpad.catalog.search";
export const LAUNCHPAD_CATALOG_SCOPE = "launchpad:catalog:read";
export const LAUNCHPAD_CATALOG_SCHEMA = {
  name: LAUNCHPAD_CATALOG_TOOL,
  description: "Search the public Launchpad player catalog through this private connection.",
  inputSchema: {
    type: "object",
    properties: {
      query: { type: "string", maxLength: 96 },
      limit: { type: "integer", minimum: 1, maximum: 12 },
    },
    additionalProperties: false,
  },
};

export const LAUNCHPAD_SCOPES = {
  CATALOG_READ: LAUNCHPAD_CATALOG_SCOPE,
  READ: "launchpad:read",
  WRITE: "launchpad:write",
} as const;

export type LaunchpadScope = (typeof LAUNCHPAD_SCOPES)[keyof typeof LAUNCHPAD_SCOPES];

export interface LaunchpadEnv extends IdKeyVaultEnv {
  LAUNCHPAD_ORIGIN?: string;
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

const CATALOG_URL = `${DEFAULT_LAUNCHPAD_ORIGIN}/try/player/catalog.json`;
const MAX_CATALOG_BYTES = 768 * 1024;
const MAX_API_BYTES = 512 * 1024;
const MAX_CATALOG_ENTRIES = 1024;
const MAX_QUERY = 96;
const MAX_RESULTS = 12;
const FETCH_TIMEOUT_MS = 8000;
const CATALOG_TIMEOUT_MS = 5000;
const SLUG = /^[a-z0-9]+(?:-[a-z0-9]+)*$/u;

export const LAUNCHPAD_TOOL_REQUIRED_SCOPES: Readonly<Record<string, LaunchpadScope>> = {
  "launchpad.catalog.search": LAUNCHPAD_SCOPES.CATALOG_READ,
  "launchpad.auth.status": LAUNCHPAD_SCOPES.READ,
  "launchpad.profile.get": LAUNCHPAD_SCOPES.READ,
  "launchpad.graph.get": LAUNCHPAD_SCOPES.READ,
  "launchpad.graph.post": LAUNCHPAD_SCOPES.WRITE,
  "launchpad.store.api.get": LAUNCHPAD_SCOPES.READ,
  "launchpad.store.api.post": LAUNCHPAD_SCOPES.WRITE,
  "launchpad.semantic.search": LAUNCHPAD_SCOPES.READ,
  "launchpad.atlas.search": LAUNCHPAD_SCOPES.READ,
  "launchpad.community.circles": LAUNCHPAD_SCOPES.READ,
  "launchpad.haven.api": LAUNCHPAD_SCOPES.READ,
  "launchpad.realms.api": LAUNCHPAD_SCOPES.READ,
  "launchpad.league.api": LAUNCHPAD_SCOPES.READ,
  "launchpad.garden.api": LAUNCHPAD_SCOPES.READ,
};

const apiMethodSchema = {
  type: "object",
  properties: {
    method: { type: "string", enum: ["GET", "POST"] },
    query: { type: "object", additionalProperties: { type: "string" } },
    body: { type: "object" },
  },
  additionalProperties: false,
};

export const LAUNCHPAD_TOOL_DEFINITIONS: ReadonlyArray<AdapterToolDefinition> = [
  {
    name: LAUNCHPAD_CATALOG_TOOL,
    description: LAUNCHPAD_CATALOG_SCHEMA.description,
    inputSchema: LAUNCHPAD_CATALOG_SCHEMA.inputSchema,
    readOnly: true,
  },
  {
    name: "launchpad.auth.status",
    description:
      "Return the caller's auto-provisioned Ed25519 Launchpad identity (u-<64hex> public metadata only; never private keys or cookies).",
    inputSchema: { type: "object", properties: {}, additionalProperties: false },
    readOnly: true,
  },
  {
    name: "launchpad.profile.get",
    description: "Fetch the authenticated caller's Launchpad player profile (/try/player/profile).",
    inputSchema: { type: "object", properties: {}, additionalProperties: false },
    readOnly: true,
  },
  {
    name: "launchpad.graph.get",
    description: "Read from the Launchpad graph API (/try/graph/api).",
    inputSchema: {
      type: "object",
      properties: {
        reference: { type: "string", maxLength: 256 },
        range: { type: "string", maxLength: 64 },
        epoch: { type: "string", maxLength: 64 },
        query: { type: "object", additionalProperties: { type: "string" } },
      },
      additionalProperties: false,
    },
    readOnly: true,
  },
  {
    name: "launchpad.graph.post",
    description: "Write to the Launchpad graph API (/try/graph/api) using the caller's Ed25519 session.",
    inputSchema: {
      type: "object",
      properties: {
        body: { type: "object" },
      },
      required: ["body"],
      additionalProperties: false,
    },
    readOnly: false,
  },
  {
    name: "launchpad.store.api.get",
    description: "Read from the Launchpad store API (/try/store/api).",
    inputSchema: {
      type: "object",
      properties: {
        query: { type: "object", additionalProperties: { type: "string" } },
      },
      additionalProperties: false,
    },
    readOnly: true,
  },
  {
    name: "launchpad.store.api.post",
    description: "Send an authenticated POST command to the Launchpad store API (/try/store/api).",
    inputSchema: {
      type: "object",
      properties: {
        body: { type: "object" },
      },
      required: ["body"],
      additionalProperties: false,
    },
    readOnly: false,
  },
  {
    name: "launchpad.semantic.search",
    description: "Search Launchpad via /try/store/api/semantic.",
    inputSchema: {
      type: "object",
      properties: {
        query: { type: "string", minLength: 1, maxLength: 512 },
        limit: { type: "integer", minimum: 1, maximum: 50 },
      },
      required: ["query"],
      additionalProperties: false,
    },
    readOnly: true,
  },
  {
    name: "launchpad.atlas.search",
    description: "Search Launchpad Atlas integration via /try/store/api/atlas.",
    inputSchema: {
      type: "object",
      properties: {
        query: { type: "string", minLength: 1, maxLength: 512 },
        limit: { type: "integer", minimum: 1, maximum: 50 },
      },
      required: ["query"],
      additionalProperties: false,
    },
    readOnly: true,
  },
  {
    name: "launchpad.community.circles",
    description: "Read Launchpad community circles (/try/community/circles).",
    inputSchema: {
      type: "object",
      properties: {
        query: { type: "object", additionalProperties: { type: "string" } },
      },
      additionalProperties: false,
    },
    readOnly: true,
  },
  {
    name: "launchpad.haven.api",
    description:
      "Call Launchpad Haven API (/try/haven/api). GET requires launchpad:read; POST requires launchpad:write.",
    inputSchema: apiMethodSchema,
    readOnly: false,
  },
  {
    name: "launchpad.realms.api",
    description:
      "Call Launchpad Realms API (/try/realms/api). GET requires launchpad:read; POST requires launchpad:write.",
    inputSchema: apiMethodSchema,
    readOnly: false,
  },
  {
    name: "launchpad.league.api",
    description:
      "Call Launchpad League API (/try/league/api). GET requires launchpad:read; POST requires launchpad:write.",
    inputSchema: apiMethodSchema,
    readOnly: false,
  },
  {
    name: "launchpad.garden.api",
    description:
      "Call Launchpad Garden API (/try/garden/api). GET requires launchpad:read; POST requires launchpad:write.",
    inputSchema: apiMethodSchema,
    readOnly: false,
  },
];

export interface LaunchpadPrivateGrant {
  ownerVerified: boolean;
  scopes: readonly string[];
  capabilities: readonly string[];
}

export interface LaunchpadCatalogEntry {
  id: string;
  title: string;
  description: string;
  primary_genre?: string;
  launch_path: string;
}

export type LaunchpadCatalogResult =
  | { ok: true; results: LaunchpadCatalogEntry[] }
  | { ok: false; error: "forbidden_capability" | "invalid_args" | "catalog_unavailable" };

type FetchCatalog = (url: string, init: RequestInit) => Promise<Response>;

function record(x: unknown): x is Record<string, unknown> {
  return typeof x === "object" && x !== null && !Array.isArray(x);
}

function clean(x: unknown, max: number): string {
  if (typeof x !== "string") return "";
  return x
    .replace(/[\u0000-\u001f\u007f\u202a-\u202e\u2066-\u2069]/gu, " ")
    .replace(/\s+/gu, " ")
    .trim()
    .slice(0, max)
    .trimEnd();
}

function project(row: unknown): LaunchpadCatalogEntry | undefined {
  if (
    !record(row) ||
    row.service !== false ||
    row.hidden === true ||
    row.private === true ||
    (row.visibility !== undefined && row.visibility !== "public")
  )
    return undefined;
  const id = row.id;
  if (typeof id !== "string" || id.length > 80 || !SLUG.test(id)) return undefined;
  const title = clean(row.title, 100);
  if (!title) return undefined;
  const description = clean(row.description, 320);
  const primaryGenre = clean(row.primaryGenre, 48);
  return {
    id,
    title,
    description,
    ...(primaryGenre ? { primary_genre: primaryGenre } : {}),
    // The upstream launch field is deliberately never copied or followed.
    launch_path: "/try/player/?app=" + id,
  };
}

async function boundedJson(response: Response, maxBytes: number): Promise<unknown> {
  if (
    (response.status >= 300 && response.status < 400) ||
    !response.ok ||
    response.redirected ||
    response.headers.get("content-type")?.split(";")[0]?.trim().toLowerCase() !== "application/json" ||
    !response.body
  )
    throw new Error("unavailable");
  const length = response.headers.get("content-length");
  if (length !== null && (!/^[0-9]+$/u.test(length) || Number(length) > maxBytes)) {
    await response.body.cancel();
    throw new Error("response too large");
  }
  const reader = response.body.getReader();
  const decoder = new TextDecoder("utf-8", { fatal: true });
  let size = 0;
  let json = "";
  try {
    for (;;) {
      const chunk = await reader.read();
      if (chunk.done) break;
      size += chunk.value.byteLength;
      if (size > maxBytes) throw new Error("response too large");
      json += decoder.decode(chunk.value, { stream: true });
    }
    json += decoder.decode();
    return JSON.parse(json) as unknown;
  } catch (err) {
    void reader.cancel().catch(() => {});
    throw err;
  } finally {
    reader.releaseLock();
  }
}

export async function searchLaunchpadCatalog(
  caller: LaunchpadPrivateGrant | undefined,
  args: unknown,
  fetchCatalog: FetchCatalog = (url, init) => fetch(url, init),
): Promise<LaunchpadCatalogResult> {
  if (
    caller?.ownerVerified !== true ||
    !caller.scopes.includes(LAUNCHPAD_CATALOG_SCOPE) ||
    !caller.capabilities.includes(LAUNCHPAD_CATALOG_TOOL)
  ) {
    return { ok: false, error: "forbidden_capability" };
  }
  if (!record(args) || Object.keys(args).some((key) => key !== "query" && key !== "limit")) {
    return { ok: false, error: "invalid_args" };
  }
  const query = args.query === undefined ? "" : args.query;
  const limit = args.limit === undefined ? 8 : args.limit;
  if (
    typeof query !== "string" ||
    query.length > MAX_QUERY ||
    typeof limit !== "number" ||
    !Number.isInteger(limit) ||
    limit < 1 ||
    limit > MAX_RESULTS
  ) {
    return { ok: false, error: "invalid_args" };
  }
  const needle = query.trim().normalize("NFKC").toLowerCase();
  const controller = new AbortController();
  const timeout = setTimeout(() => controller.abort(), CATALOG_TIMEOUT_MS);
  try {
    const upstream = await fetchCatalog(CATALOG_URL, {
      method: "GET",
      // workerd at compatibility_date 2025-09-15 throws TypeError on redirect: "error";
      // use "manual" and explicitly fail closed on any 3xx redirect response.
      redirect: "manual",
      headers: { accept: "application/json" },
      signal: controller.signal,
    });
    if (upstream.status >= 300 && upstream.status < 400) {
      return { ok: false, error: "catalog_unavailable" };
    }
    const catalog = await boundedJson(upstream, MAX_CATALOG_BYTES);
    if (!Array.isArray(catalog) || catalog.length > MAX_CATALOG_ENTRIES) {
      return { ok: false, error: "catalog_unavailable" };
    }
    const results: LaunchpadCatalogEntry[] = [];
    const seen = new Set<string>();
    for (const row of catalog) {
      const entry = project(row);
      if (!entry || seen.has(entry.id)) continue;
      seen.add(entry.id);
      const searchable = [entry.id, entry.title, entry.description, entry.primary_genre ?? ""]
        .join(" ")
        .normalize("NFKC")
        .toLowerCase();
      if (needle && !searchable.includes(needle)) continue;
      results.push(entry);
      if (results.length === limit) break;
    }
    return { ok: true, results };
  } catch {
    return { ok: false, error: "catalog_unavailable" };
  } finally {
    clearTimeout(timeout);
  }
}

function appendQueryParams(url: URL, query: unknown): string | null {
  if (query === undefined) return null;
  if (!record(query)) return "query must be an object of string key/value pairs.";
  for (const [k, v] of Object.entries(query)) {
    if (typeof v !== "string") return `query.${k} must be a string.`;
    url.searchParams.set(k, v);
  }
  return null;
}

async function launchpadRequest(
  url: string,
  init: RequestInit,
  cookie: string | undefined,
  kekToScrub: string | undefined,
  fetchFn: FetchCatalog,
): Promise<AdapterCallResult> {
  const controller = new AbortController();
  const timeout = setTimeout(() => controller.abort(), FETCH_TIMEOUT_MS);
  try {
    const headers = new Headers(init.headers);
    headers.set("accept", "application/json");
    if (cookie) headers.set("cookie", cookie);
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
        error: "launchpad_unavailable",
        message: "Launchpad returned an unexpected redirect.",
      };
    }
    if (!response.ok) {
      return {
        ok: false,
        status: response.status >= 400 && response.status < 500 ? response.status : 502,
        error: response.status === 401 || response.status === 403 ? "launchpad_auth_failed" : "launchpad_unavailable",
        message: scrubVaultSecrets(`Launchpad returned HTTP ${response.status}.`, [cookie, kekToScrub]),
      };
    }
    const data = await boundedJson(response, MAX_API_BYTES);
    return { ok: true, data };
  } catch (err) {
    const msg = err instanceof Error ? err.message : "request failed";
    return {
      ok: false,
      status: 502,
      error: "launchpad_unavailable",
      message: scrubVaultSecrets(`Launchpad request failed: ${msg}`, [cookie, kekToScrub]),
    };
  } finally {
    clearTimeout(timeout);
  }
}

const SURFACE_PATHS: Readonly<Record<string, string>> = {
  "launchpad.haven.api": "/try/haven/api",
  "launchpad.realms.api": "/try/realms/api",
  "launchpad.league.api": "/try/league/api",
  "launchpad.garden.api": "/try/garden/api",
};

export async function handleLaunchpadToolCall(
  toolName: string,
  args: Record<string, unknown>,
  env: unknown,
  context: AdapterCallContext,
  fetchFn: FetchCatalog = (url, init) => fetch(url, init),
): Promise<AdapterCallResult> {
  const requiredScope = LAUNCHPAD_TOOL_REQUIRED_SCOPES[toolName];
  if (!requiredScope) {
    return { ok: false, status: 404, error: "unknown_tool", message: `Unknown Launchpad tool: ${toolName}` };
  }
  if (!context?.ownerVerified || !context.grantedScopes.has(requiredScope)) {
    return {
      ok: false,
      status: 403,
      error: "forbidden_capability",
      message: `Tool ${toolName} requires verified owner and scope ${requiredScope}.`,
    };
  }
  if (!record(args)) {
    return { ok: false, status: 400, error: "invalid_args", message: "Arguments must be a JSON object." };
  }

  if (toolName === LAUNCHPAD_CATALOG_TOOL) {
    const result = await searchLaunchpadCatalog(
      {
        ownerVerified: context.ownerVerified,
        scopes: [...context.grantedScopes],
        capabilities: [LAUNCHPAD_CATALOG_TOOL],
      },
      args,
      fetchFn,
    );
    if (result.ok) return { ok: true, data: result.results };
    return {
      ok: false,
      status: result.error === "invalid_args" ? 400 : result.error === "forbidden_capability" ? 403 : 502,
      error: result.error,
      message: `Launchpad catalog search failed: ${result.error}`,
    };
  }

  const vaultEnv = (record(env) ? env : {}) as LaunchpadEnv;
  if (!vaultEnv.OAUTH_KV || !vaultEnv.ID_KEY_VAULT_KEK) {
    return {
      ok: false,
      status: 503,
      error: "launchpad_unconfigured",
      message: "Authenticated Launchpad tools require OAUTH_KV and ID_KEY_VAULT_KEK.",
    };
  }

  let origin: string;
  try {
    origin = resolveLaunchpadOrigin(vaultEnv);
  } catch (err) {
    if (err instanceof IdKeyVaultError) {
      return { ok: false, status: err.status, error: err.code, message: err.message };
    }
    return { ok: false, status: 503, error: "launchpad_unconfigured", message: "Invalid LAUNCHPAD_ORIGIN." };
  }

  if (toolName === "launchpad.auth.status") {
    try {
      const identity = await getOrCreateClientIdentity(context.clientId, vaultEnv, origin);
      return { ok: true, data: identity };
    } catch (err) {
      if (err instanceof IdKeyVaultError) {
        return { ok: false, status: err.status, error: err.code, message: err.message };
      }
      return {
        ok: false,
        status: 502,
        error: "launchpad_auth_failed",
        message: "Failed to provision client identity.",
      };
    }
  }

  // Obtain (or auto-provision + authenticate) the caller's Ed25519 session cookie server-side.
  let session: { cookie: string; public_id: string; origin: string };
  try {
    session = await getLaunchpadSessionCookie(context.clientId, vaultEnv, fetchFn);
  } catch (err) {
    if (err instanceof IdKeyVaultError) {
      return { ok: false, status: err.status, error: err.code, message: err.message };
    }
    return { ok: false, status: 502, error: "launchpad_auth_failed", message: "Launchpad authentication failed." };
  }

  if (toolName === "launchpad.profile.get") {
    return launchpadRequest(
      `${session.origin}/try/player/profile`,
      { method: "GET" },
      session.cookie,
      vaultEnv.ID_KEY_VAULT_KEK,
      fetchFn,
    );
  }

  if (toolName === "launchpad.graph.get") {
    const url = new URL(`${session.origin}/try/graph/api`);
    const qErr = appendQueryParams(url, args.query);
    if (qErr) return { ok: false, status: 400, error: "invalid_args", message: qErr };
    if (typeof args.reference === "string" && args.reference) url.searchParams.set("reference", args.reference);
    const headers: Record<string, string> = { "x-id-viewer": session.public_id };
    if (typeof args.range === "string" && args.range) headers.range = args.range;
    if (typeof args.epoch === "string" && args.epoch) headers["x-graph-epoch"] = args.epoch;
    return launchpadRequest(url.href, { method: "GET", headers }, session.cookie, vaultEnv.ID_KEY_VAULT_KEK, fetchFn);
  }

  if (toolName === "launchpad.graph.post") {
    if (!record(args.body)) {
      return { ok: false, status: 400, error: "invalid_args", message: "body must be a JSON object." };
    }
    return launchpadRequest(
      `${session.origin}/try/graph/api`,
      {
        method: "POST",
        headers: { "content-type": "application/json", "x-id-viewer": session.public_id },
        body: JSON.stringify(args.body),
      },
      session.cookie,
      vaultEnv.ID_KEY_VAULT_KEK,
      fetchFn,
    );
  }

  if (toolName === "launchpad.store.api.get") {
    const url = new URL(`${session.origin}/try/store/api`);
    const qErr = appendQueryParams(url, args.query);
    if (qErr) return { ok: false, status: 400, error: "invalid_args", message: qErr };
    return launchpadRequest(url.href, { method: "GET" }, session.cookie, vaultEnv.ID_KEY_VAULT_KEK, fetchFn);
  }

  if (toolName === "launchpad.store.api.post") {
    if (!record(args.body)) {
      return { ok: false, status: 400, error: "invalid_args", message: "body must be a JSON object." };
    }
    return launchpadRequest(
      `${session.origin}/try/store/api`,
      {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify(args.body),
      },
      session.cookie,
      vaultEnv.ID_KEY_VAULT_KEK,
      fetchFn,
    );
  }

  if (toolName === "launchpad.semantic.search" || toolName === "launchpad.atlas.search") {
    if (typeof args.query !== "string" || !args.query.trim() || args.query.length > 512) {
      return { ok: false, status: 400, error: "invalid_args", message: "query must be a non-empty string." };
    }
    const path = toolName === "launchpad.semantic.search" ? "/try/store/api/semantic" : "/try/store/api/atlas";
    const url = new URL(`${session.origin}${path}`);
    url.searchParams.set("q", args.query.trim());
    url.searchParams.set("actor", session.public_id);
    if (args.limit !== undefined) {
      if (typeof args.limit !== "number" || !Number.isInteger(args.limit) || args.limit < 1 || args.limit > 50) {
        return { ok: false, status: 400, error: "invalid_args", message: "limit must be an integer between 1 and 50." };
      }
      url.searchParams.set("limit", String(args.limit));
    }
    return launchpadRequest(url.href, { method: "GET" }, session.cookie, vaultEnv.ID_KEY_VAULT_KEK, fetchFn);
  }

  if (toolName === "launchpad.community.circles") {
    const url = new URL(`${session.origin}/try/community/circles`);
    const qErr = appendQueryParams(url, args.query);
    if (qErr) return { ok: false, status: 400, error: "invalid_args", message: qErr };
    return launchpadRequest(url.href, { method: "GET" }, session.cookie, vaultEnv.ID_KEY_VAULT_KEK, fetchFn);
  }

  const surfacePath = SURFACE_PATHS[toolName];
  if (surfacePath) {
    const method = args.method === undefined ? "GET" : args.method;
    if (method !== "GET" && method !== "POST") {
      return { ok: false, status: 400, error: "invalid_args", message: "method must be GET or POST." };
    }
    if (method === "POST" && !context.grantedScopes.has(LAUNCHPAD_SCOPES.WRITE)) {
      return {
        ok: false,
        status: 403,
        error: "forbidden_capability",
        message: `POST on ${toolName} requires scope ${LAUNCHPAD_SCOPES.WRITE}.`,
      };
    }
    const url = new URL(`${session.origin}${surfacePath}`);
    const qErr = appendQueryParams(url, args.query);
    if (qErr) return { ok: false, status: 400, error: "invalid_args", message: qErr };
    if (method === "POST") {
      return launchpadRequest(
        url.href,
        {
          method: "POST",
          headers: { "content-type": "application/json", "x-id-viewer": session.public_id },
          body: JSON.stringify(isRecordOrEmpty(args.body)),
        },
        session.cookie,
        vaultEnv.ID_KEY_VAULT_KEK,
        fetchFn,
      );
    }
    return launchpadRequest(
      url.href,
      { method: "GET", headers: { "x-id-viewer": session.public_id } },
      session.cookie,
      vaultEnv.ID_KEY_VAULT_KEK,
      fetchFn,
    );
  }

  return { ok: false, status: 404, error: "unknown_tool", message: `Unknown Launchpad tool: ${toolName}` };
}

function isRecordOrEmpty(x: unknown): Record<string, unknown> {
  return record(x) ? x : {};
}
