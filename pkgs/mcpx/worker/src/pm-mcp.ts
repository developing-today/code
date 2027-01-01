// Native MCPX adapter for PM Read API (`pm.*`) over the private
// `PM_MANAGED_AUTHORITY` Cloudflare Service Binding (`readPmApi`).
// Returns byte-for-byte identical JSON payloads to `pm.security.cab/api/*.json`.

import { extractTenants, isValidTenantId } from "../../../hosted-primitives/src/authz";
import type { PmManagedAuthorityBinding } from "./managed-mcp";
import {
  scrubJsonSecrets,
  type AdapterCallContext,
  type AdapterCallResult,
  type AdapterToolDefinition,
  type UpstreamEnvSecrets,
} from "./upstream-registry";

export const PM_SCOPES = ["pm:read"] as const;
export type PmScope = (typeof PM_SCOPES)[number];

export interface PmAdapterEnv extends UpstreamEnvSecrets {
  PM_MANAGED_AUTHORITY?: PmManagedAuthorityBinding;
}

export const PM_TOOL_REQUIRED_SCOPES: Readonly<Record<string, PmScope>> = {
  "pm.projects.list": "pm:read",
  "pm.item.get": "pm:read",
  "pm.search": "pm:read",
  "pm.sessions.list": "pm:read",
  "pm.discuss.get": "pm:read",
  "pm.conflicts.list": "pm:read",
  "pm.roadmap.get": "pm:read",
  "pm.releases.list": "pm:read",
  "pm.events.list": "pm:read",
  "pm.quota.get": "pm:read",
  "pm.program.get": "pm:read",
  "pm.overview.get": "pm:read",
  "pm.queue.get": "pm:read",
};

const TENANT_PROP = {
  type: "string",
  description: "Optional PM tenant binding id (must match an authorized tenant:<id> scope).",
};
const REF_PROP = {
  type: "string",
  description: "Exact pool item ref (e.g. code#1234).",
};

export const PM_TOOL_DEFINITIONS: ReadonlyArray<AdapterToolDefinition> = [
  {
    name: "pm.projects.list",
    description: "List PM boards, summaries, and pool items (identical to GET /api/projects.json).",
    inputSchema: { type: "object", properties: { tenant: TENANT_PROP }, additionalProperties: false },
    readOnly: true,
  },
  {
    name: "pm.item.get",
    description: "Fetch a single PM item with full genealogy (identical to GET /api/items/:ref.json).",
    inputSchema: {
      type: "object",
      properties: { ref: REF_PROP, tenant: TENANT_PROP },
      required: ["ref"],
      additionalProperties: false,
    },
    readOnly: true,
  },
  {
    name: "pm.search",
    description: "Search PM items via the indexed projection (identical to GET /api/search.json).",
    inputSchema: {
      type: "object",
      properties: {
        q: { type: "string" },
        limit: { type: "integer", minimum: 1, maximum: 200 },
        board: { type: "string" },
        state: { type: "string" },
        kind: { type: "string" },
        label: { type: "string" },
        assignee: { type: "string" },
        repo: { type: "string" },
        tenant: TENANT_PROP,
      },
      additionalProperties: false,
    },
    readOnly: true,
  },
  {
    name: "pm.sessions.list",
    description: "List PM session projections (identical to GET /api/sessions.json).",
    inputSchema: {
      type: "object",
      properties: {
        q: { type: "string" },
        limit: { type: "integer", minimum: 1, maximum: 200 },
        offset: { type: "integer", minimum: 0 },
        cursor: { type: "string" },
        state: { type: "string" },
        agent: { type: "string" },
        tenant: TENANT_PROP,
      },
      additionalProperties: false,
    },
    readOnly: true,
  },
  {
    name: "pm.discuss.get",
    description: "Fetch discussion projection for a PM item ref (identical to GET /api/discuss/:ref.json).",
    inputSchema: {
      type: "object",
      properties: {
        ref: REF_PROP,
        limit: { type: "integer", minimum: 1, maximum: 200 },
        offset: { type: "integer", minimum: 0 },
        cursor: { type: "string" },
        tenant: TENANT_PROP,
      },
      required: ["ref"],
      additionalProperties: false,
    },
    readOnly: true,
  },
  {
    name: "pm.conflicts.list",
    description: "List PM conflict projections (identical to GET /api/conflicts.json).",
    inputSchema: {
      type: "object",
      properties: {
        limit: { type: "integer", minimum: 1, maximum: 200 },
        offset: { type: "integer", minimum: 0 },
        cursor: { type: "string" },
        state: { type: "string" },
        tenant: TENANT_PROP,
      },
      additionalProperties: false,
    },
    readOnly: true,
  },
  {
    name: "pm.roadmap.get",
    description: "Fetch PM roadmap snapshot (identical to GET /api/roadmap.json).",
    inputSchema: { type: "object", properties: { tenant: TENANT_PROP }, additionalProperties: false },
    readOnly: true,
  },
  {
    name: "pm.releases.list",
    description: "Fetch PM release snapshots (identical to GET /api/releases.json).",
    inputSchema: { type: "object", properties: { tenant: TENANT_PROP }, additionalProperties: false },
    readOnly: true,
  },
  {
    name: "pm.events.list",
    description: "List PM event snapshots (identical to GET /api/events.json).",
    inputSchema: {
      type: "object",
      properties: {
        limit: { type: "integer", minimum: 1, maximum: 200 },
        offset: { type: "integer", minimum: 0 },
        cursor: { type: "string" },
        since: { type: "string" },
        type: { type: "string" },
        tenant: TENANT_PROP,
      },
      additionalProperties: false,
    },
    readOnly: true,
  },
  {
    name: "pm.quota.get",
    description: "Fetch latest PM quota snapshot (identical to GET /api/quota.json).",
    inputSchema: { type: "object", properties: { tenant: TENANT_PROP }, additionalProperties: false },
    readOnly: true,
  },
  {
    name: "pm.program.get",
    description: "Fetch PM program summary (identical to GET /api/program.json).",
    inputSchema: { type: "object", properties: { tenant: TENANT_PROP }, additionalProperties: false },
    readOnly: true,
  },
  {
    name: "pm.overview.get",
    description: "Fetch PM overview summary (identical to GET /api/overview.json).",
    inputSchema: { type: "object", properties: { tenant: TENANT_PROP }, additionalProperties: false },
    readOnly: true,
  },
  {
    name: "pm.queue.get",
    description: "Fetch PM queue summary (identical to GET /api/queue.json).",
    inputSchema: { type: "object", properties: { tenant: TENANT_PROP }, additionalProperties: false },
    readOnly: true,
  },
];

export function isPmToolName(name: unknown): name is string {
  return typeof name === "string" && name.trim().toLowerCase().startsWith("pm.");
}

export async function handlePmToolCall(
  toolName: string,
  args: Record<string, unknown>,
  env: unknown,
  context: AdapterCallContext,
): Promise<AdapterCallResult> {
  const pmEnv = (env ?? {}) as PmAdapterEnv;
  const requiredScope = PM_TOOL_REQUIRED_SCOPES[toolName];
  if (!requiredScope) {
    return { ok: false, status: 404, error: "unknown_tool", message: `unknown PM tool: ${toolName}` };
  }
  if (!context.grantedScopes.has(requiredScope) && !context.grantedScopes.has("*")) {
    return {
      ok: false,
      status: 403,
      error: "insufficient_scope",
      message: `tool ${toolName} requires ${requiredScope}`,
    };
  }
  if (!pmEnv.PM_MANAGED_AUTHORITY || typeof pmEnv.PM_MANAGED_AUTHORITY.readPmApi !== "function") {
    return {
      ok: false,
      status: 503,
      error: "pm_unavailable",
      message: "PM_MANAGED_AUTHORITY.readPmApi binding is not configured",
    };
  }

  const { tenants, hasWildcardTenant } = extractTenants(context.grantedScopes);
  let resolvedTenant: string | undefined;
  const rawTenant = args["tenant"];
  if (rawTenant !== undefined && rawTenant !== null) {
    const trimmed = typeof rawTenant === "string" ? rawTenant.trim() : "";
    if (!trimmed || !isValidTenantId(trimmed)) {
      return { ok: false, status: 400, error: "invalid_args", message: "args.tenant must be a valid tenant id" };
    }
    if (!hasWildcardTenant && tenants.length > 0 && !tenants.includes(trimmed)) {
      return {
        ok: false,
        status: 403,
        error: "tenant_mismatch",
        message: "tenant is not authorized by granted scopes",
      };
    }
    resolvedTenant = trimmed;
  } else if (!hasWildcardTenant && tenants.length === 1) {
    resolvedTenant = tenants[0];
  } else if (!hasWildcardTenant && tenants.length > 1) {
    return {
      ok: false,
      status: 400,
      error: "tenant_required",
      message: "Multiple tenant scopes granted; specify args.tenant explicitly",
    };
  }

  const forwardArgs: Record<string, unknown> = { ...args };
  delete forwardArgs["tenant"];

  const result = await pmEnv.PM_MANAGED_AUTHORITY.readPmApi(toolName, forwardArgs, resolvedTenant);
  if (!result.ok) {
    return {
      ok: false,
      status: result.status ?? 503,
      error: result.error ?? "pm_api_error",
      message: String(scrubJsonSecrets(result.message ?? result.reason ?? "PM read API failed", pmEnv)),
    };
  }
  return { ok: true, data: scrubJsonSecrets(result.data, pmEnv) };
}
