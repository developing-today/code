// Minimal read-only id.nav adapter for the private MCP front door (#32388).
// Mirrors the fail-closed security discipline of launchpad-mcp.ts:
//   - Requires verified owner grant (id_owner_grant) + exact id:nav:read scope
//     + exact id.nav capability (never wildcards like id.*).
//   - Fails closed with id_nav_unconfigured (503) when ID_NAV_BASE or
//     ID_NAV_SERVICE_TOKEN is unset or invalid — never falls back to a local
//     user-home store or the laptop bridge.
//   - Uses redirect: "manual" and explicitly rejects any 3xx redirect so
//     workerd at compatibility_date 2025-09-15 never throws TypeError on
//     redirect: "error".
//   - Enforces strict argument schema validation, request timeout, and bounded
//     UTF-8 JSON response size.

import { getOrCreateClientIdentity, IdKeyVaultError, type IdKeyVaultEnv } from "./id-key-vault";

export const ID_NAV_TOOL = "id.nav";
export const ID_NAV_SCOPE = "id:nav:read";
export const ID_WHOAMI_TOOL = "id.whoami";
export const ID_NAV_OPS = ["neighbors", "backlinks", "threads-for-object", "history-for-object", "path"] as const;

export const ID_SCOPES = {
  NAV_READ: ID_NAV_SCOPE,
  READ: "id:read",
  WRITE: "id:write",
} as const;

export type IdScope = (typeof ID_SCOPES)[keyof typeof ID_SCOPES];

export type IdNavOp = (typeof ID_NAV_OPS)[number];

export interface IdAdapterEnv extends IdNavEnv, IdKeyVaultEnv {}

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

export const ID_TOOL_REQUIRED_SCOPES: Readonly<Record<string, IdScope>> = {
  [ID_NAV_TOOL]: ID_SCOPES.NAV_READ,
  [ID_WHOAMI_TOOL]: ID_SCOPES.READ,
};

export const ID_WHOAMI_SCHEMA = {
  name: ID_WHOAMI_TOOL,
  description:
    "Return the caller's auto-provisioned Ed25519 ID identity (u-<64hex> public_id, public_hex, key_version, created_at). Never exposes private keys or session cookies.",
  inputSchema: {
    type: "object",
    properties: {},
    additionalProperties: false,
  },
};

export const ID_NAV_SCHEMA = {
  name: ID_NAV_TOOL,
  description:
    "Read-only ID graph navigation (neighbors, backlinks, threads, history, bounded path) via the configured off-AMD id.nav executor.",
  inputSchema: {
    type: "object",
    properties: {
      op: { type: "string", enum: [...ID_NAV_OPS] },
      id: { type: "string", minLength: 1, maxLength: 128 },
      target: { type: "string", minLength: 1, maxLength: 128 },
      limit: { type: "integer", minimum: 1, maximum: 50 },
      max_depth: { type: "integer", minimum: 1, maximum: 6 },
    },
    required: ["op", "id"],
    additionalProperties: false,
  },
};

const MAX_NAV_BYTES = 256 * 1024;
const MAX_ID_LENGTH = 128;
const MAX_LIMIT = 50;
const MAX_DEPTH = 6;
const FETCH_TIMEOUT_MS = 5000;
const ALLOWED_ARG_KEYS = new Set(["op", "id", "target", "limit", "max_depth"]);
const OP_SET = new Set<string>(ID_NAV_OPS);

export interface IdNavEnv {
  ID_NAV_BASE?: string;
  ID_NAV_SERVICE_TOKEN?: string;
}

export interface IdNavPrivateGrant {
  ownerVerified: boolean;
  scopes: readonly string[];
  capabilities: readonly string[];
}

export type IdNavResult =
  | { ok: true; data: unknown }
  | { ok: false; error: "forbidden_capability" | "invalid_args" | "id_nav_unconfigured" | "id_nav_unavailable" };

type FetchNav = (url: string, init: RequestInit) => Promise<Response>;

function record(x: unknown): x is Record<string, unknown> {
  return typeof x === "object" && x !== null && !Array.isArray(x);
}

function resolveIdNavTarget(env: IdNavEnv): { endpoint: string; serviceToken: string } | null {
  const rawBase = typeof env.ID_NAV_BASE === "string" ? env.ID_NAV_BASE.trim() : "";
  const serviceToken = typeof env.ID_NAV_SERVICE_TOKEN === "string" ? env.ID_NAV_SERVICE_TOKEN.trim() : "";
  if (!rawBase || !serviceToken) return null;
  try {
    const parsed = new URL(rawBase);
    if (parsed.protocol !== "https:" && parsed.protocol !== "http:") return null;
    const base = parsed.href.endsWith("/") ? parsed.href.slice(0, -1) : parsed.href;
    return { endpoint: `${base}/v1/nav`, serviceToken };
  } catch {
    return null;
  }
}

export function isIdNavConfigured(env: IdNavEnv): boolean {
  return resolveIdNavTarget(env) !== null;
}

async function boundedJson(response: Response): Promise<unknown> {
  if (
    (response.status >= 300 && response.status < 400) ||
    !response.ok ||
    response.redirected ||
    response.headers.get("content-type")?.split(";")[0]?.trim().toLowerCase() !== "application/json" ||
    !response.body
  ) {
    throw new Error("unavailable");
  }
  const length = response.headers.get("content-length");
  if (length !== null && (!/^[0-9]+$/u.test(length) || Number(length) > MAX_NAV_BYTES)) {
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
      if (size > MAX_NAV_BYTES) throw new Error("response too large");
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

export async function callIdNav(
  caller: IdNavPrivateGrant | undefined,
  args: unknown,
  env: IdNavEnv,
  fetchNav: FetchNav = (url, init) => fetch(url, init),
): Promise<IdNavResult> {
  if (
    caller?.ownerVerified !== true ||
    !caller.scopes.includes(ID_NAV_SCOPE) ||
    !caller.capabilities.includes(ID_NAV_TOOL)
  ) {
    return { ok: false, error: "forbidden_capability" };
  }
  if (!record(args) || Object.keys(args).some((key) => !ALLOWED_ARG_KEYS.has(key))) {
    return { ok: false, error: "invalid_args" };
  }
  const op = args.op;
  const id = args.id;
  if (typeof op !== "string" || !OP_SET.has(op) || typeof id !== "string" || !id.trim() || id.length > MAX_ID_LENGTH) {
    return { ok: false, error: "invalid_args" };
  }
  const payload: Record<string, unknown> = { op, id: id.trim() };
  if (op === "path") {
    if (typeof args.target !== "string" || !args.target.trim() || args.target.length > MAX_ID_LENGTH) {
      return { ok: false, error: "invalid_args" };
    }
    payload.target = args.target.trim();
  } else if (args.target !== undefined) {
    return { ok: false, error: "invalid_args" };
  }
  if (args.limit !== undefined) {
    if (typeof args.limit !== "number" || !Number.isInteger(args.limit) || args.limit < 1 || args.limit > MAX_LIMIT) {
      return { ok: false, error: "invalid_args" };
    }
    payload.limit = args.limit;
  }
  if (args.max_depth !== undefined) {
    if (
      typeof args.max_depth !== "number" ||
      !Number.isInteger(args.max_depth) ||
      args.max_depth < 1 ||
      args.max_depth > MAX_DEPTH
    ) {
      return { ok: false, error: "invalid_args" };
    }
    payload.max_depth = args.max_depth;
  }

  const upstreamTarget = resolveIdNavTarget(env);
  if (!upstreamTarget) {
    return { ok: false, error: "id_nav_unconfigured" };
  }

  const controller = new AbortController();
  const timeout = setTimeout(() => controller.abort(), FETCH_TIMEOUT_MS);
  try {
    const upstream = await fetchNav(upstreamTarget.endpoint, {
      method: "POST",
      // workerd at compatibility_date 2025-09-15 throws TypeError on redirect: "error".
      redirect: "manual",
      headers: {
        accept: "application/json",
        "content-type": "application/json",
        authorization: `Bearer ${upstreamTarget.serviceToken}`,
      },
      body: JSON.stringify(payload),
      signal: controller.signal,
    });
    if (upstream.status >= 300 && upstream.status < 400) {
      return { ok: false, error: "id_nav_unavailable" };
    }
    const data = await boundedJson(upstream);
    return { ok: true, data };
  } catch {
    return { ok: false, error: "id_nav_unavailable" };
  } finally {
    clearTimeout(timeout);
  }
}

export const ID_TOOL_DEFINITIONS: ReadonlyArray<AdapterToolDefinition> = [
  {
    name: ID_NAV_TOOL,
    description: ID_NAV_SCHEMA.description,
    inputSchema: ID_NAV_SCHEMA.inputSchema,
    readOnly: true,
  },
  {
    name: ID_WHOAMI_TOOL,
    description: ID_WHOAMI_SCHEMA.description,
    inputSchema: ID_WHOAMI_SCHEMA.inputSchema,
    readOnly: true,
  },
];

export async function handleIdToolCall(
  toolName: string,
  args: Record<string, unknown>,
  env: unknown,
  context: AdapterCallContext,
  fetchNav: FetchNav = (url, init) => fetch(url, init),
): Promise<AdapterCallResult> {
  const requiredScope = ID_TOOL_REQUIRED_SCOPES[toolName];
  if (!requiredScope) {
    return { ok: false, status: 404, error: "unknown_tool", message: `Unknown ID tool: ${toolName}` };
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

  const adapterEnv = (record(env) ? env : {}) as IdAdapterEnv;

  if (toolName === ID_NAV_TOOL) {
    const result = await callIdNav(
      {
        ownerVerified: context.ownerVerified,
        scopes: [...context.grantedScopes],
        capabilities: [ID_NAV_TOOL],
      },
      args,
      adapterEnv,
      fetchNav,
    );
    if (result.ok) return { ok: true, data: result.data };
    const status =
      result.error === "invalid_args"
        ? 400
        : result.error === "forbidden_capability"
          ? 403
          : result.error === "id_nav_unconfigured"
            ? 503
            : 502;
    return {
      ok: false,
      status,
      error: result.error,
      message: `id.nav failed: ${result.error}`,
    };
  }

  if (toolName === ID_WHOAMI_TOOL) {
    if (Object.keys(args).length > 0) {
      return { ok: false, status: 400, error: "invalid_args", message: "id.whoami takes no arguments." };
    }
    if (!adapterEnv.OAUTH_KV || !adapterEnv.ID_KEY_VAULT_KEK) {
      return {
        ok: false,
        status: 503,
        error: "id_unconfigured",
        message: "id.whoami requires OAUTH_KV and ID_KEY_VAULT_KEK.",
      };
    }
    try {
      const identity = await getOrCreateClientIdentity(context.clientId, adapterEnv);
      return { ok: true, data: identity };
    } catch (err) {
      if (err instanceof IdKeyVaultError) {
        return { ok: false, status: err.status, error: err.code, message: err.message };
      }
      return { ok: false, status: 502, error: "id_unavailable", message: "Failed to resolve caller identity." };
    }
  }

  return { ok: false, status: 404, error: "unknown_tool", message: `Unknown ID tool: ${toolName}` };
}
