/**
 * Internal RPC surface exposing the PM Read API over Cloudflare Service Binding
 * (`McpxPrivateAuthority.readPmApi`) so MCP (`pm.*`) and HTTP (`/api/*.json`)
 * share one implementation and return byte-for-byte identical JSON payloads.
 *
 * Security invariants:
 * - Zero `cloudflare:workers` imports so `bun test` runs cleanly.
 * - Resolves tenant store fail-closed via `routeTenantStore` +
 *   `createD1TenantJurisdictionResolver`.
 * - Never widens tenant access across jurisdictions or bindings.
 */
import { createAsyncReadApiHandler } from "./read-api/async-api.ts";
import { d1AsyncDb, type D1DatabaseLike } from "./tenant-store/d1.ts";
import { createD1TenantJurisdictionResolver, routeTenantStore, type TenantStoreRoute } from "./tenant-routing.ts";

export interface PmReadApiRpcEnv {
  TENANCY_DB?: D1DatabaseLike;
  PM_TENANT_US_D1?: D1DatabaseLike;
  PM_TENANT_EU_D1?: D1DatabaseLike;
  PM_TENANT_FEDRAMP_D1?: D1DatabaseLike;
  PM_BROWSER_BINDING_ID?: string;
  PM_BROWSER_DATABASE_ID?: string;
  PM_BROWSER_JURISDICTION?: string;
}

export interface PmReadApiRouteSpec {
  pathTemplate: string;
  requiredParams: readonly string[];
  queryParams: readonly string[];
}

export const PM_READ_API_ROUTES: Readonly<Record<string, PmReadApiRouteSpec>> = {
  "pm.projects.list": { pathTemplate: "/api/projects.json", requiredParams: [], queryParams: [] },
  "pm.item.get": { pathTemplate: "/api/items/:ref.json", requiredParams: ["ref"], queryParams: [] },
  "pm.search": {
    pathTemplate: "/api/search.json",
    requiredParams: [],
    queryParams: ["q", "limit", "board", "state", "kind", "label", "assignee", "repo"],
  },
  "pm.sessions.list": {
    pathTemplate: "/api/sessions.json",
    requiredParams: [],
    queryParams: ["q", "limit", "offset", "cursor", "state", "agent"],
  },
  "pm.discuss.get": {
    pathTemplate: "/api/discuss/:ref.json",
    requiredParams: ["ref"],
    queryParams: ["limit", "offset", "cursor"],
  },
  "pm.conflicts.list": {
    pathTemplate: "/api/conflicts.json",
    requiredParams: [],
    queryParams: ["limit", "offset", "cursor", "state"],
  },
  "pm.roadmap.get": { pathTemplate: "/api/roadmap.json", requiredParams: [], queryParams: [] },
  "pm.releases.list": { pathTemplate: "/api/releases.json", requiredParams: [], queryParams: [] },
  "pm.events.list": {
    pathTemplate: "/api/events.json",
    requiredParams: [],
    queryParams: ["limit", "offset", "cursor", "since", "type"],
  },
  "pm.quota.get": { pathTemplate: "/api/quota.json", requiredParams: [], queryParams: [] },
  "pm.program.get": { pathTemplate: "/api/program.json", requiredParams: [], queryParams: [] },
  "pm.overview.get": { pathTemplate: "/api/overview.json", requiredParams: [], queryParams: [] },
  "pm.queue.get": { pathTemplate: "/api/queue.json", requiredParams: [], queryParams: [] },
};

export type PmReadApiRpcResult =
  | { ok: true; status: number; data: unknown }
  | { ok: false; status: number; error: string; message: string };

const BINDING_ID_RE = /^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$/;

export function buildPmReadApiUrl(
  tool: string,
  args: Record<string, unknown>,
): { ok: true; url: URL } | { ok: false; error: string; message: string } {
  const spec = PM_READ_API_ROUTES[tool];
  if (!spec) {
    return { ok: false, error: "unknown_tool", message: `unknown PM read API tool: ${tool}` };
  }
  let path = spec.pathTemplate;
  for (const param of spec.requiredParams) {
    const raw = args[param];
    if (typeof raw !== "string" || !raw.trim()) {
      return { ok: false, error: "invalid_args", message: `args.${param} is required for ${tool}` };
    }
    path = path.replace(`:${param}`, encodeURIComponent(raw.trim()));
  }
  const url = new URL(`https://pm-service.internal${path}`);
  for (const qk of spec.queryParams) {
    const val = args[qk];
    if (val === undefined || val === null) continue;
    if (typeof val === "string" || typeof val === "number" || typeof val === "boolean") {
      url.searchParams.set(qk, String(val));
    }
  }
  return { ok: true, url };
}

export async function executePmReadApiRpc(
  env: PmReadApiRpcEnv,
  input: { tool: string; args?: Record<string, unknown>; tenantBindingId?: string; now?: () => string },
): Promise<PmReadApiRpcResult> {
  const built = buildPmReadApiUrl(input.tool, input.args ?? {});
  if (!built.ok) {
    return {
      ok: false,
      status: built.error === "unknown_tool" ? 404 : 400,
      error: built.error,
      message: built.message,
    };
  }

  const bindingId = (input.tenantBindingId ?? env.PM_BROWSER_BINDING_ID ?? "").trim();
  if (!bindingId || !BINDING_ID_RE.test(bindingId)) {
    return {
      ok: false,
      status: 403,
      error: "tenant_unresolved",
      message: "PM tenant binding id is missing or invalid",
    };
  }
  if (!env.TENANCY_DB) {
    return { ok: false, status: 503, error: "unavailable", message: "pm-service tenant routing is not configured" };
  }

  const pinBinding = env.PM_BROWSER_BINDING_ID?.trim();
  const pinDb = env.PM_BROWSER_DATABASE_ID?.trim();
  const pinJur = env.PM_BROWSER_JURISDICTION?.trim();
  const tenantPin =
    pinBinding && pinDb && (pinJur === "us" || pinJur === "eu" || pinJur === "fedramp")
      ? { bindingId: pinBinding, databaseId: pinDb, jurisdiction: pinJur as "us" | "eu" | "fedramp" }
      : undefined;

  let tenantRoute: TenantStoreRoute;
  try {
    tenantRoute = await routeTenantStore(bindingId, createD1TenantJurisdictionResolver(env.TENANCY_DB, tenantPin), {
      us: env.PM_TENANT_US_D1 ? d1AsyncDb(env.PM_TENANT_US_D1) : undefined,
      eu: env.PM_TENANT_EU_D1 ? d1AsyncDb(env.PM_TENANT_EU_D1) : undefined,
      fedramp: env.PM_TENANT_FEDRAMP_D1 ? d1AsyncDb(env.PM_TENANT_FEDRAMP_D1) : undefined,
    });
  } catch {
    return { ok: false, status: 503, error: "unavailable", message: "pm-service tenant routing is unavailable" };
  }

  if (!tenantRoute.ok) {
    const status = tenantRoute.reason === "tenant_unresolved" ? 403 : 503;
    return { ok: false, status, error: tenantRoute.reason, message: "pm-service tenant store is unavailable" };
  }

  const handler = createAsyncReadApiHandler({ db: tenantRoute.store, ...(input.now ? { now: input.now } : {}) });
  const resp = await handler(new Request(built.url.toString(), { method: "GET" }));
  const text = await resp.text();
  let parsed: unknown = null;
  try {
    parsed = JSON.parse(text);
  } catch {
    return { ok: false, status: 502, error: "malformed_response", message: "PM read API returned non-JSON body" };
  }
  if (!resp.ok) {
    const errMsg =
      parsed &&
      typeof parsed === "object" &&
      "error" in parsed &&
      typeof (parsed as { error?: unknown }).error === "string"
        ? (parsed as { error: string }).error
        : `PM read API returned HTTP ${resp.status}`;
    return { ok: false, status: resp.status, error: "pm_api_error", message: errMsg };
  }
  return { ok: true, status: resp.status, data: parsed };
}
