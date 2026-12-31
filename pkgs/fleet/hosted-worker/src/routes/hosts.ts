// HTTP routes for multi-host registry, capabilities, 4 remote transports,
// host pools, sticky sessions/history, high-frequency telemetry (external DB),
// Desktop Commander dispatch, and agent tool execution.

import {
  assertCallerTenancy,
  authenticate,
  authorizeRoute,
  type AuthDeps,
  type CallerContext,
} from "../auth.ts";
import { readJsonBody } from "../body.ts";
import type { AuthenticateHostClientResult, McpxClientHostConfig } from "../config.ts";
import { FailClosed } from "../errors.ts";
import {
  applyHostTransportSet,
  applyPoolMemberDrain,
  applyPoolUpdate,
  dispatchTypedCommander,
  type TypedCommanderOp,
} from "../fleet-parity.ts";
import {
  dispatchHostAction,
  hostsStoreFrom,
  runCapabilitySelfTest,
  telemetryStoreFrom,
} from "../host-dispatch.ts";
import type { WatchSpec } from "../host-sessions.ts";
import {
  DEFAULT_MAX_SESSION_AGE_SEC,
  HOST_PURPOSES,
  collidesWithHost,
  registerOrCheckinHost,
  sanitizeSlug,
  selectHostFromPool,
  type HostCheckinInput,
  type HostPool,
  type HostPurpose,
  type HostRecord,
  type HostTransport,
  type HostTransportKind,
} from "../hosts.ts";
import type { HostTelemetrySnapshot } from "../host-telemetry-store.ts";
import type { RouteDef } from "../router.ts";

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json" },
  });
}

function caller(ctx: CallerContext | null): CallerContext {
  if (!ctx) throw new FailClosed(401, "missing_token", "hosts routes require an authenticated caller");
  return ctx;
}

export type HostAgentAuthResult =
  | { mode: "door"; ctx: CallerContext }
  | { mode: "host_client"; clientId: string; hostConfig: McpxClientHostConfig };

interface BodyHostClientCreds {
  clientId?: unknown;
  clientSecret?: unknown;
  hasClientSecret: boolean;
}

function parseStrictBasicCredentials(authHeader: string): { clientId: string; clientSecret: string } {
  const m = /^Basic\s+(\S+)$/i.exec(authHeader.trim());
  if (!m) {
    throw new FailClosed(401, "invalid_client", "malformed Basic Authorization header");
  }
  const b64 = m[1]!;
  if (b64.length === 0 || b64.length % 4 !== 0 || !/^[A-Za-z0-9+/]+={0,2}$/.test(b64)) {
    throw new FailClosed(401, "invalid_client", "invalid base64 in Basic Authorization header");
  }
  let decoded: string;
  try {
    const bin = atob(b64);
    const bytes = new Uint8Array(bin.length);
    for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
    decoded = new TextDecoder("utf-8", { fatal: true }).decode(bytes);
  } catch {
    throw new FailClosed(401, "invalid_client", "invalid base64 in Basic Authorization header");
  }
  const colon = decoded.indexOf(":");
  if (colon <= 0) {
    throw new FailClosed(401, "invalid_client", "Basic credentials must be formatted as client_id:client_secret");
  }
  const clientId = decoded.slice(0, colon).trim();
  const clientSecret = decoded.slice(colon + 1);
  if (
    !clientId ||
    !clientSecret ||
    !clientSecret.trim() ||
    /[\x00-\x1f\x7f]/.test(clientId) ||
    /[\x00-\x1f\x7f]/.test(clientSecret)
  ) {
    throw new FailClosed(401, "invalid_client", "Basic credentials must contain non-empty valid client_id and client_secret");
  }
  return { clientId, clientSecret };
}

const SECRET_TRANSPORT_KEY_RE = /(?:^|_)secret(?:_|$)/i;
const UNSAFE_PROTO_KEYS = new Set(["__proto__", "constructor", "prototype"]);

export function sanitizeHostClientTransports(raw: unknown): HostTransport[] | undefined {
  if (raw === undefined) return undefined;
  if (!Array.isArray(raw)) {
    throw new FailClosed(400, "invalid_body", "transports must be an array");
  }
  const sanitized: HostTransport[] = [];
  for (const item of raw) {
    if (!item || typeof item !== "object" || Array.isArray(item)) continue;
    const cleaned: Record<string, unknown> = {};
    for (const [key, value] of Object.entries(item as Record<string, unknown>)) {
      if (
        UNSAFE_PROTO_KEYS.has(key) ||
        key === "bearer_secret" ||
        key === "access_client_id_secret" ||
        key === "access_client_secret_secret" ||
        key === "auth_secret" ||
        key === "ssh_key_secret" ||
        SECRET_TRANSPORT_KEY_RE.test(key)
      ) {
        continue;
      }
      Object.defineProperty(cleaned, key, {
        value,
        writable: true,
        enumerable: true,
        configurable: true,
      });
    }
    sanitized.push(cleaned as unknown as HostTransport);
  }
  return sanitized;
}

export function stripClientSecretDeep(value: unknown, depth = 0): unknown {
  if (depth > 16 || value === null || typeof value !== "object") return value;
  if (Array.isArray(value)) {
    return value.map((item) => stripClientSecretDeep(item, depth + 1));
  }
  const out: Record<string, unknown> = {};
  for (const [k, v] of Object.entries(value as Record<string, unknown>)) {
    if (UNSAFE_PROTO_KEYS.has(k) || k.toLowerCase() === "client_secret") continue;
    Object.defineProperty(out, k, {
      value: stripClientSecretDeep(v, depth + 1),
      writable: true,
      enumerable: true,
      configurable: true,
    });
  }
  return out;
}

/**
 * Dual authentication for host-agent endpoints ONLY:
 *   1. Host client credentials via exactly ONE carrier:
 *      a) X-Fleet-Client-Id + X-Fleet-Client-Secret headers
 *      b) Authorization: Basic <base64(client_id:client_secret)>
 *      c) (POST /v1/hosts/:id/checkin only) JSON body { client_id, client_secret }
 *   2. Standard hosts-door Bearer authentication (when no host client creds are supplied).
 * Fails closed on any mixed/ambiguous auth channels, unsupported Authorization schemes,
 * partial, malformed, unconfigured, disallowed, or missing credentials.
 */
async function authenticateHostAgentOrDoor(
  req: Request,
  deps: AuthDeps,
  bodyCreds?: BodyHostClientCreds,
): Promise<HostAgentAuthResult> {
  // Inspect ALL credential channels before authenticating so mixed or unsupported schemes
  // fail closed in BOTH directions (immune to parser differentials).
  const rawAuthHeader = req.headers.get("authorization");
  const trimmedAuth = rawAuthHeader?.trim() ?? "";
  let authScheme: "none" | "bearer" | "basic" | "other" = "none";
  if (trimmedAuth.length > 0) {
    if (/^Bearer(?:\s|$)/i.test(trimmedAuth)) {
      authScheme = "bearer";
    } else if (/^Basic(?:\s|$)/i.test(trimmedAuth)) {
      authScheme = "basic";
    } else {
      authScheme = "other";
    }
  }

  const hasHeaderId = req.headers.has("x-fleet-client-id");
  const hasHeaderSecret = req.headers.has("x-fleet-client-secret");
  const headerId = req.headers.get("x-fleet-client-id")?.trim() ?? "";
  const headerSecret = req.headers.get("x-fleet-client-secret")?.trim() ?? "";
  const hasFleetHeaders = hasHeaderId || hasHeaderSecret || headerId.length > 0 || headerSecret.length > 0;

  const hasBodySecret = bodyCreds?.hasClientSecret === true;

  if (authScheme === "other") {
    throw new FailClosed(401, "invalid_client", "unsupported Authorization scheme");
  }
  if (authScheme === "bearer" && (hasFleetHeaders || hasBodySecret)) {
    throw new FailClosed(401, "ambiguous_auth", "cannot combine Bearer door token with host client credentials");
  }
  const hostChannelCount =
    (hasFleetHeaders ? 1 : 0) + (authScheme === "basic" ? 1 : 0) + (hasBodySecret ? 1 : 0);
  if (hostChannelCount > 1) {
    throw new FailClosed(401, "ambiguous_auth", "cannot combine multiple host client credential channels in one request");
  }

  let hostCreds: { clientId: string; clientSecret: string } | null = null;

  // 1a. X-Fleet-Client-Id & X-Fleet-Client-Secret headers
  if (hasFleetHeaders) {
    if (
      !headerId ||
      !headerSecret ||
      /[\x00-\x1f\x7f]/.test(headerId) ||
      /[\x00-\x1f\x7f]/.test(headerSecret)
    ) {
      throw new FailClosed(401, "invalid_client", "both X-Fleet-Client-Id and X-Fleet-Client-Secret must be non-empty");
    }
    hostCreds = { clientId: headerId, clientSecret: headerSecret };
  }

  // 1b. Authorization: Basic <base64(client_id:client_secret)>
  if (authScheme === "basic") {
    hostCreds = parseStrictBasicCredentials(trimmedAuth);
  }

  // 1c. Checkin body { client_id, client_secret } (when client_secret is present)
  if (hasBodySecret) {
    const bodyId = typeof bodyCreds?.clientId === "string" ? bodyCreds.clientId.trim() : "";
    const bodySecret = typeof bodyCreds?.clientSecret === "string" ? bodyCreds.clientSecret.trim() : "";
    if (
      !bodyId ||
      !bodySecret ||
      /[\x00-\x1f\x7f]/.test(bodyId) ||
      /[\x00-\x1f\x7f]/.test(bodySecret)
    ) {
      throw new FailClosed(
        401,
        "invalid_client",
        "body client_secret requires a valid non-empty client_id and client_secret",
      );
    }
    hostCreds = { clientId: bodyId, clientSecret: bodySecret };
  }

  if (hostCreds) {
    if (!deps.pmManagedAuthority) {
      throw new FailClosed(
        503,
        "pm_authority_unconfigured",
        "PM_MANAGED_AUTHORITY binding is not configured on this deployment; failing closed",
      );
    }
    let res: AuthenticateHostClientResult;
    try {
      res = await deps.pmManagedAuthority.authenticateHostClient(hostCreds.clientId, hostCreds.clientSecret);
    } catch {
      throw new FailClosed(503, "pm_authority_unavailable", "PM managed authority RPC failed");
    }
    if (!res.ok) {
      if (res.reason === "unavailable") {
        throw new FailClosed(503, "pm_authority_unavailable", "PM managed authority is currently unavailable");
      }
      if (res.reason === "host_not_allowed") {
        throw new FailClosed(403, "host_not_allowed", "client is not allowed to authenticate as a host");
      }
      throw new FailClosed(401, "invalid_client", "host client credentials are invalid");
    }
    if (res.host_config?.allowAsHost !== true) {
      throw new FailClosed(403, "host_not_allowed", "client host_config does not allow host authentication");
    }
    return {
      mode: "host_client",
      clientId: res.client_id,
      hostConfig: {
        allowAsHost: true,
        expectedCapabilities: Array.isArray(res.host_config.expectedCapabilities)
          ? res.host_config.expectedCapabilities.filter((x): x is string => typeof x === "string" && x.trim().length > 0)
          : [],
        disallowExtraCapabilities: res.host_config.disallowExtraCapabilities === true,
        autoPools: Array.isArray(res.host_config.autoPools)
          ? res.host_config.autoPools.filter((x): x is string => typeof x === "string" && x.trim().length > 0)
          : [],
      },
    };
  }

  // 2. Standard Bearer door authentication
  if (authScheme === "bearer") {
    const ctx = await authenticate(req, deps);
    assertCallerTenancy(req, ctx);
    authorizeRoute(ctx, "hosts");
    return { mode: "door", ctx };
  }

  throw new FailClosed(401, "missing_token", "host-agent endpoint requires host client credentials or a Bearer token");
}

function pathSeg(pathname: string, index: number): string {
  const raw = pathname.split("/")[index] ?? "";
  try {
    return decodeURIComponent(raw);
  } catch {
    throw new FailClosed(400, "invalid_path", "malformed URL path encoding");
  }
}

function parseWatch(body: Record<string, unknown>): WatchSpec | undefined {
  if (body.watch && typeof body.watch === "object" && !Array.isArray(body.watch)) {
    const w = body.watch as Record<string, unknown>;
    return {
      pid: typeof w.pid === "number" ? w.pid : undefined,
      pname: typeof w.pname === "string" ? w.pname : undefined,
      mode: w.mode === "pid" || w.mode === "pname" || w.mode === "both" ? w.mode : undefined,
    };
  }
  const pid = typeof body.watched_pid === "number" ? body.watched_pid : undefined;
  const pname = typeof body.watched_pname === "string" ? body.watched_pname : undefined;
  if (pid !== undefined || pname !== undefined) return { pid, pname };
  return undefined;
}

const HOST_ID_RE = /^\/v1\/hosts\/([^/]+)$/;
const HOST_TRANSPORTS_RE = /^\/v1\/hosts\/([^/]+)\/transports$/;
const HOST_ACTION_RE = /^\/v1\/hosts\/([^/]+)\/(checkin|desired-config|selftest|configure|telemetry)$/;
const HOST_SESSION_ACTION_RE = /^\/v1\/hosts\/sessions\/([^/]+)\/(history|close)$/;
const POOL_ID_RE = /^\/v1\/pools\/([^/]+)$/;
const POOL_MEMBERS_RE = /^\/v1\/pools\/([^/]+)\/members$/;
const POOL_MEMBER_ID_RE = /^\/v1\/pools\/([^/]+)\/members\/([^/]+)$/;
const POOL_MEMBER_DRAIN_RE = /^\/v1\/pools\/([^/]+)\/members\/([^/]+)\/drain$/;
const POOL_PREVIEW_RE = /^\/v1\/pools\/([^/]+)\/select-preview$/;
const AGENT_SESSION_RE = /^\/v1\/agents\/sessions\/([^/]+)$/;
const AGENT_SESSION_ACTION_RE = /^\/v1\/agents\/sessions\/([^/]+)\/(messages|prompt|interrupt)$/;

function typedCommanderRoute(path: string, op: TypedCommanderOp): RouteDef {
  return {
    method: "POST",
    path,
    door: "hosts",
    handler: async (req, ctx, deps) => {
      caller(ctx);
      const parsed: unknown = await readJsonBody(req);
      if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
        throw new FailClosed(400, "invalid_body", "request body must be a JSON object");
      }
      const res = await dispatchTypedCommander(deps, op, parsed as Record<string, unknown>);
      return json(res.body, res.status);
    },
  };
}

export const routes: RouteDef[] = [
  // ── Hosts CRUD ──────────────────────────────────────────────────────────
  {
    method: "GET",
    path: "/v1/hosts",
    door: "hosts",
    handler: async (_req, ctx, deps) => {
      caller(ctx);
      const hosts = await hostsStoreFrom(deps).listHosts();
      const telemetryStore = telemetryStoreFrom(deps);
      return json({ ok: true, telemetry_backend: telemetryStore.backend, hosts });
    },
  },
  {
    method: "POST",
    path: "/v1/hosts",
    door: "hosts",
    handler: async (req, ctx, deps) => {
      caller(ctx);
      const raw = (await readJsonBody(req)) as Record<string, unknown>;
      const { client_secret: _strippedSecret, ...body } = raw && typeof raw === "object" && !Array.isArray(raw) ? raw : {};
      if (!body?.hostname || typeof body.hostname !== "string") {
        throw new FailClosed(400, "invalid_body", "hostname is required");
      }
      const res = await registerOrCheckinHost(hostsStoreFrom(deps), body as unknown as HostCheckinInput);
      return json({ ok: true, ...res }, res.created ? 201 : 200);
    },
  },
  {
    method: "GET",
    path: "/v1/hosts/sessions",
    door: "hosts",
    handler: async (req, ctx, deps) => {
      caller(ctx);
      const limit = Number(new URL(req.url).searchParams.get("limit") ?? "50") || 50;
      const sessions = await hostsStoreFrom(deps).listSessions(limit);
      return json({ ok: true, sessions });
    },
  },
  {
    method: "POST",
    path: "/v1/hosts/exec",
    door: "hosts",
    handler: async (req, ctx, deps) => {
      caller(ctx);
      const body = (await readJsonBody(req)) as Record<string, unknown>;
      const res = await dispatchHostAction(deps, {
        host: typeof body.host === "string" ? body.host : undefined,
        pool: typeof body.pool === "string" ? body.pool : undefined,
        session_id: typeof body.session_id === "string" ? body.session_id : undefined,
        capability: typeof body.capability === "string" ? body.capability : "shell",
        purpose: "shell",
        action: "exec",
        tool_name: "host.exec",
        transport_kind: typeof body.transport_kind === "string" ? (body.transport_kind as HostTransportKind) : undefined,
        payload: {
          endpoint_path: "/v1/exec",
          command: body.command,
          cwd: body.cwd,
          timeout_sec: body.timeout_sec,
        },
        watch: parseWatch(body),
        max_session_age_sec: typeof body.max_session_age_sec === "number" ? body.max_session_age_sec : undefined,
        allow_new_host: body.allow_new_host === true,
        allow_new: body.allow_new === true,
        allow_stale_session: body.allow_stale_session === true,
        allow_invalidated_watch: body.allow_invalidated_watch === true,
      });
      return json(res.body, res.status);
    },
  },
  {
    method: "POST",
    path: "/v1/hosts/commander",
    door: "hosts",
    handler: async (req, ctx, deps) => {
      caller(ctx);
      const body = (await readJsonBody(req)) as Record<string, unknown>;
      const res = await dispatchHostAction(deps, {
        host: typeof body.host === "string" ? body.host : undefined,
        pool: typeof body.pool === "string" ? body.pool : undefined,
        session_id: typeof body.session_id === "string" ? body.session_id : undefined,
        capability: "desktop_commander",
        purpose: "desktop_commander",
        tool_name: typeof body.tool === "string" ? `host.commander.${body.tool}` : "host.commander.call",
        transport_kind: "desktop_commander",
        payload: {
          tool: typeof body.tool === "string" ? body.tool : "start_process",
          arguments: body.arguments ?? body,
        },
        watch: parseWatch(body),
        max_session_age_sec: typeof body.max_session_age_sec === "number" ? body.max_session_age_sec : undefined,
        allow_new_host: body.allow_new_host === true,
        allow_new: body.allow_new === true,
        allow_stale_session: body.allow_stale_session === true,
        allow_invalidated_watch: body.allow_invalidated_watch === true,
      });
      return json(res.body, res.status);
    },
  },
  typedCommanderRoute("/v1/hosts/commander/exec", "exec"),
  typedCommanderRoute("/v1/hosts/commander/read-file", "read_file"),
  typedCommanderRoute("/v1/hosts/commander/write-file", "write_file"),
  typedCommanderRoute("/v1/hosts/commander/list-dir", "list_dir"),
  typedCommanderRoute("/v1/hosts/commander/process-list", "process_list"),
  typedCommanderRoute("/v1/hosts/commander/process-kill", "process_kill"),
  {
    method: "GET",
    path: "/v1/hosts/sessions/:session_id/history",
    match: (p) => HOST_SESSION_ACTION_RE.test(p) && p.endsWith("/history"),
    door: "hosts",
    handler: async (req, ctx, deps) => {
      caller(ctx);
      const sid = pathSeg(new URL(req.url).pathname, 4);
      const store = hostsStoreFrom(deps);
      const session = await store.getSession(sid);
      if (!session) throw new FailClosed(404, "session_not_found", `session '${sid}' not found`);
      const limit = Number(new URL(req.url).searchParams.get("limit") ?? "100") || 100;
      const events = await store.listSessionEvents(sid, limit);
      return json({ ok: true, session, events });
    },
  },
  {
    method: "POST",
    path: "/v1/hosts/sessions/:session_id/close",
    match: (p) => HOST_SESSION_ACTION_RE.test(p) && p.endsWith("/close"),
    door: "hosts",
    handler: async (req, ctx, deps) => {
      caller(ctx);
      const sid = pathSeg(new URL(req.url).pathname, 4);
      const store = hostsStoreFrom(deps);
      const session = await store.getSession(sid);
      if (!session) throw new FailClosed(404, "session_not_found", `session '${sid}' not found`);
      session.status = "closed";
      session.last_used_at = new Date().toISOString();
      await store.upsertSession(session);
      return json({ ok: true, session });
    },
  },
  {
    method: "GET",
    path: "/v1/hosts/:id",
    match: (p) => HOST_ID_RE.test(p) && p !== "/v1/hosts/sessions",
    door: "hosts",
    handler: async (req, ctx, deps) => {
      caller(ctx);
      const id = pathSeg(new URL(req.url).pathname, 3);
      const host = await hostsStoreFrom(deps).findHostByName(id);
      if (!host) throw new FailClosed(404, "host_not_found", `host '${id}' not found`);
      const telemetryStore = telemetryStoreFrom(deps);
      const telemetry = await telemetryStore.latest(host.host_id);
      return json({ ok: true, host, telemetry, telemetry_backend: telemetryStore.backend });
    },
  },
  {
    method: "PATCH",
    path: "/v1/hosts/:id",
    match: (p) => HOST_ID_RE.test(p) && p !== "/v1/hosts/sessions",
    door: "hosts",
    handler: async (req, ctx, deps) => {
      caller(ctx);
      const id = pathSeg(new URL(req.url).pathname, 3);
      const store = hostsStoreFrom(deps);
      const host = await store.findHostByName(id);
      if (!host) throw new FailClosed(404, "host_not_found", `host '${id}' not found`);
      const patch = (await readJsonBody(req)) as Record<string, unknown>;
      if (typeof patch.display_name === "string") host.display_name = patch.display_name.trim();
      if (typeof patch.enabled === "boolean") host.enabled = patch.enabled;
      if (
        patch.status === "online" ||
        patch.status === "offline" ||
        patch.status === "degraded" ||
        patch.status === "draining"
      ) {
        host.status = patch.status;
      }
      if (typeof patch.disallow_extra_capabilities === "boolean") {
        host.disallow_extra_capabilities = patch.disallow_extra_capabilities;
      }
      if (Array.isArray(patch.expected_capabilities)) {
        host.expected_capabilities = patch.expected_capabilities.filter((x): x is string => typeof x === "string");
      }
      if (Array.isArray(patch.tags)) {
        host.tags = patch.tags.filter((x): x is string => typeof x === "string");
      }
      if (patch.purposes && typeof patch.purposes === "object" && !Array.isArray(patch.purposes)) {
        for (const [k, v] of Object.entries(patch.purposes as Record<string, unknown>)) {
          if ((HOST_PURPOSES as readonly string[]).includes(k) && typeof v === "boolean") {
            host.purposes[k as HostPurpose] = v;
          }
        }
      }
      if (patch.capabilities && typeof patch.capabilities === "object" && !Array.isArray(patch.capabilities)) {
        for (const [k, v] of Object.entries(patch.capabilities as Record<string, unknown>)) {
          if (!v || typeof v !== "object" || Array.isArray(v)) continue;
          const prev = host.capabilities[k] ?? { enabled: true, poolable: true, expected: false, present: true };
          const obj = v as Record<string, unknown>;
          host.capabilities[k] = {
            ...prev,
            ...(typeof obj.enabled === "boolean" ? { enabled: obj.enabled } : {}),
            ...(typeof obj.poolable === "boolean" ? { poolable: obj.poolable } : {}),
            ...(typeof obj.expected === "boolean" ? { expected: obj.expected } : {}),
            ...(typeof obj.present === "boolean" ? { present: obj.present } : {}),
            ...(obj.config && typeof obj.config === "object" && !Array.isArray(obj.config)
              ? { config: obj.config as Record<string, unknown> }
              : {}),
          };
        }
      }
      if (Array.isArray(patch.transports)) {
        host.transports = patch.transports as HostRecord["transports"];
      }
      host.updated_at = new Date().toISOString();
      await store.upsertHost(host);
      return json({ ok: true, host });
    },
  },
  {
    method: "DELETE",
    path: "/v1/hosts/:id",
    match: (p) => HOST_ID_RE.test(p) && p !== "/v1/hosts/sessions",
    door: "hosts",
    handler: async (req, ctx, deps) => {
      caller(ctx);
      const id = pathSeg(new URL(req.url).pathname, 3);
      const deleted = await hostsStoreFrom(deps).deleteHost(id);
      if (!deleted) throw new FailClosed(404, "host_not_found", `host '${id}' not found`);
      return json({ ok: true, deleted: id });
    },
  },
  {
    method: "PUT",
    path: "/v1/hosts/:id/transports",
    match: (p) => HOST_TRANSPORTS_RE.test(p),
    door: "hosts",
    handler: async (req, ctx, deps) => {
      caller(ctx);
      const id = pathSeg(new URL(req.url).pathname, 3);
      const parsed: unknown = await readJsonBody(req);
      if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
        throw new FailClosed(400, "invalid_body", "request body must be a JSON object");
      }
      const host = await applyHostTransportSet(hostsStoreFrom(deps), id, parsed as Record<string, unknown>);
      return json({ ok: true, host });
    },
  },
  {
    method: "POST",
    path: "/v1/hosts/:id/checkin",
    match: (p) => HOST_ACTION_RE.test(p) && p.endsWith("/checkin"),
    door: "hosts",
    public: true,
    handler: async (req, _ctx, deps) => {
      let parsedBody: unknown;
      let bodyParseError: FailClosed | null = null;
      try {
        parsedBody = await readJsonBody(req);
      } catch (err) {
        if (err instanceof FailClosed && err.status === 413) {
          throw err;
        }
        bodyParseError = err instanceof FailClosed ? err : new FailClosed(400, "invalid_body", "request body is not valid JSON");
      }

      const rawObj =
        parsedBody && typeof parsedBody === "object" && !Array.isArray(parsedBody)
          ? (parsedBody as Record<string, unknown>)
          : null;
      const bodyCreds: BodyHostClientCreds | undefined = rawObj
        ? {
            clientId: rawObj.client_id,
            clientSecret: rawObj.client_secret,
            hasClientSecret:
              Object.prototype.hasOwnProperty.call(rawObj, "client_secret") &&
              rawObj.client_secret !== undefined,
          }
        : undefined;

      // Authenticate before decoding path or surfacing body parse errors so unauthenticated
      // malformed paths and empty requests fail closed with 401.
      const auth = await authenticateHostAgentOrDoor(req, deps, bodyCreds);
      const id = pathSeg(new URL(req.url).pathname, 3);
      if (bodyParseError) throw bodyParseError;
      if (!rawObj) throw new FailClosed(400, "invalid_body", "checkin body must be a JSON object");

      // NEVER store, log, or echo client_secret anywhere.
      const { client_secret: _strippedSecret, ...cleanRecord } = rawObj;
      const cleanBody = cleanRecord as Partial<HostCheckinInput>;

      if (
        cleanBody.host_id !== undefined &&
        cleanBody.host_id !== null &&
        typeof cleanBody.host_id !== "string"
      ) {
        throw new FailClosed(400, "invalid_body", "host_id must be a string");
      }
      const bodyHostId = typeof cleanBody.host_id === "string" ? cleanBody.host_id.trim() : "";
      if (id !== "auto" && bodyHostId && bodyHostId !== id) {
        throw new FailClosed(
          400,
          "invalid_body",
          `body host_id '${bodyHostId}' does not match URL path host id '${id}'`,
        );
      }

      const store = hostsStoreFrom(deps);

      if (auth.mode === "host_client") {
        const explicitTarget = id !== "auto" ? id : bodyHostId || undefined;
        const hostname =
          typeof cleanBody.hostname === "string" && cleanBody.hostname.trim()
            ? cleanBody.hostname.trim()
            : id !== "auto"
              ? id
              : "";
        if (!hostname) {
          throw new FailClosed(400, "invalid_body", "hostname is required for auto checkin");
        }
        const rawInstanceId =
          typeof cleanBody.instance_id === "string" ? cleanBody.instance_id.trim() : "";

        const cleanHostname = sanitizeSlug(hostname, "host");
        const hostnameLower = hostname.toLowerCase();
        const hostnameSlug = sanitizeSlug(hostname, "");
        const allHosts = await store.listHosts();

        let existingByExplicit: HostRecord | undefined;
        if (explicitTarget) {
          const targetSlug = sanitizeSlug(explicitTarget, cleanHostname);
          const targetLower = explicitTarget.toLowerCase();
          existingByExplicit = allHosts.find(
            (h) => h.client_id === auth.clientId && h.host_id === targetSlug,
          );
          const conflictingTarget = allHosts.find(
            (h) =>
              h.client_id !== auth.clientId &&
              (h.host_id === explicitTarget ||
                h.host_id === targetSlug ||
                h.host_id.toLowerCase() === targetLower ||
                (!existingByExplicit &&
                  (h.hostname.trim().toLowerCase() === targetLower ||
                    (targetSlug !== "" && collidesWithHost(h, targetSlug))))),
          );
          if (conflictingTarget) {
            throw new FailClosed(
              403,
              "host_client_mismatch",
              `host '${explicitTarget}' is owned by a different client`,
            );
          }
        }

        const existingByInstance =
          !explicitTarget && rawInstanceId
            ? allHosts.find((h) => h.instance_id === rawInstanceId && h.client_id === auth.clientId)
            : undefined;
        const existingByAutoId =
          !explicitTarget && !rawInstanceId
            ? allHosts.find(
                (h) => h.host_id === cleanHostname && h.client_id === auth.clientId && !h.instance_id,
              )
            : undefined;
        const existingOwned = existingByExplicit ?? existingByInstance ?? existingByAutoId;

        const foreignHostnameCollision = allHosts.find(
          (h) =>
            h.client_id !== auth.clientId &&
            (h.host_id.toLowerCase() === hostnameLower ||
              h.hostname.trim().toLowerCase() === hostnameLower ||
              (hostnameSlug !== "" && collidesWithHost(h, hostnameSlug))),
        );
        if (foreignHostnameCollision) {
          const isRenamingExisting =
            existingOwned !== undefined &&
            existingOwned.hostname.trim().toLowerCase() !== hostnameLower;
          const isNewExplicitWithCollidingHostname =
            explicitTarget !== undefined && existingOwned === undefined;
          if (isRenamingExisting || isNewExplicitWithCollidingHostname) {
            throw new FailClosed(
              403,
              "host_client_mismatch",
              "hostname collides with a host owned by another client or administrator",
            );
          }
        }

        // NEVER allow host_client callers to bind SECRETS_KV secret references in transports.
        const sanitizedTransports = sanitizeHostClientTransports(cleanBody.transports);

        const bodyExpected = Array.isArray(cleanBody.expected_capabilities)
          ? cleanBody.expected_capabilities.filter((x): x is string => typeof x === "string" && x.trim().length > 0)
          : [];
        const authoritativeDisallowExtra =
          auth.hostConfig.disallowExtraCapabilities || Boolean(cleanBody.disallow_extra_capabilities);
        const authoritativeExpected = auth.hostConfig.disallowExtraCapabilities
          ? [...auth.hostConfig.expectedCapabilities]
          : [...new Set([...auth.hostConfig.expectedCapabilities, ...bodyExpected])];

        const res = await registerOrCheckinHost(store, {
          ...cleanBody,
          transports: sanitizedTransports,
          host_id: explicitTarget,
          hostname,
          client_id: auth.clientId,
          expected_capabilities: authoritativeExpected,
          disallow_extra_capabilities: authoritativeDisallowExtra,
          auto_pools: [...auth.hostConfig.autoPools],
        });
        return json({ ok: true, ...res }, res.created ? 201 : 200);
      }

      const doorHostname =
        typeof cleanBody.hostname === "string" && cleanBody.hostname.trim()
          ? cleanBody.hostname.trim()
          : id !== "auto"
            ? id
            : "";
      if (!doorHostname) {
        throw new FailClosed(400, "invalid_body", "hostname is required for auto checkin");
      }

      const res = await registerOrCheckinHost(store, {
        ...cleanBody,
        host_id: id !== "auto" ? id : bodyHostId || undefined,
        hostname: doorHostname,
      });
      return json({ ok: true, ...res }, res.created ? 201 : 200);
    },
  },
  {
    method: "GET",
    path: "/v1/hosts/:id/desired-config",
    match: (p) => HOST_ACTION_RE.test(p) && p.endsWith("/desired-config"),
    door: "hosts",
    public: true,
    handler: async (req, _ctx, deps) => {
      const auth = await authenticateHostAgentOrDoor(req, deps);
      const id = pathSeg(new URL(req.url).pathname, 3);
      const host = await hostsStoreFrom(deps).findHostByName(id);
      if (!host) throw new FailClosed(404, "host_not_found", `host '${id}' not found`);
      if (auth.mode === "host_client" && host.client_id !== auth.clientId) {
        throw new FailClosed(403, "host_client_mismatch", `host '${host.host_id}' is not owned by this client`);
      }
      return json({
        ok: true,
        host_id: host.host_id,
        enabled: host.enabled,
        purposes: host.purposes,
        capabilities: host.capabilities,
        expected_capabilities: host.expected_capabilities,
        disallow_extra_capabilities: host.disallow_extra_capabilities,
        transports: host.transports,
        updated_at: host.updated_at,
      });
    },
  },
  {
    method: "POST",
    path: "/v1/hosts/:id/selftest",
    match: (p) => HOST_ACTION_RE.test(p) && p.endsWith("/selftest"),
    door: "hosts",
    handler: async (req, ctx, deps) => {
      caller(ctx);
      const id = pathSeg(new URL(req.url).pathname, 3);
      const body = (await readJsonBody(req).catch(() => ({}))) as { capability?: unknown };
      const cap = typeof body?.capability === "string" && body.capability.trim() ? body.capability.trim() : undefined;
      const result = await runCapabilitySelfTest(deps, id, cap);
      if (!result) throw new FailClosed(404, "host_not_found", `host '${id}' not found`);
      return json({ ok: true, host_id: result.host.host_id, results: result.results });
    },
  },
  {
    method: "POST",
    path: "/v1/hosts/:id/configure",
    match: (p) => HOST_ACTION_RE.test(p) && p.endsWith("/configure"),
    door: "hosts",
    handler: async (req, ctx, deps) => {
      caller(ctx);
      const id = pathSeg(new URL(req.url).pathname, 3);
      const body = (await readJsonBody(req)) as Record<string, unknown>;
      const res = await dispatchHostAction(deps, {
        host: id,
        action: "configure",
        tool_name: "host.configure",
        transport_kind: typeof body.transport_kind === "string" ? (body.transport_kind as HostTransportKind) : undefined,
        payload: {
          endpoint_path: "/v1/configure",
          config_patch: body.config_patch ?? {},
          repair: body.repair === true,
        },
      });
      return json(res.body, res.status);
    },
  },
  {
    method: "POST",
    path: "/v1/hosts/:id/telemetry",
    match: (p) => HOST_ACTION_RE.test(p) && p.endsWith("/telemetry"),
    door: "hosts",
    public: true,
    handler: async (req, _ctx, deps) => {
      const auth = await authenticateHostAgentOrDoor(req, deps);
      const id = pathSeg(new URL(req.url).pathname, 3);
      const store = hostsStoreFrom(deps);
      const existing = await store.findHostByName(id);
      if (auth.mode === "host_client") {
        if (!existing) throw new FailClosed(404, "host_not_found", `host '${id}' not found`);
        if (existing.client_id !== auth.clientId) {
          throw new FailClosed(403, "host_client_mismatch", `host '${existing.host_id}' is not owned by this client`);
        }
      }
      const rawBody = await readJsonBody(req);
      if (!rawBody || typeof rawBody !== "object" || Array.isArray(rawBody)) {
        throw new FailClosed(400, "invalid_body", "telemetry body must be a JSON object");
      }
      // Strip any top-level or nested client_secret before persisting telemetry.
      const body = stripClientSecretDeep(rawBody) as Partial<HostTelemetrySnapshot>;
      const canonicalHostId = existing?.host_id ?? id;
      const telemetryStore = telemetryStoreFrom(deps);
      const snapshot: HostTelemetrySnapshot = {
        ...body,
        host_id: canonicalHostId,
        hostname: typeof body.hostname === "string" ? body.hostname : existing?.hostname ?? canonicalHostId,
        captured_at: typeof body.captured_at === "string" ? body.captured_at : new Date().toISOString(),
      };
      await telemetryStore.ingest(snapshot);
      // Update low-write host online/last_seen only when recovering from offline/degraded
      // (NEVER un-drain draining hosts back to online).
      if (existing && (existing.status === "offline" || existing.status === "degraded")) {
        existing.status = "online";
        existing.last_seen_at = snapshot.captured_at;
        existing.updated_at = snapshot.captured_at;
        await store.upsertHost(existing);
      }
      return json({
        ok: true,
        host_id: canonicalHostId,
        telemetry_backend: telemetryStore.backend,
        captured_at: snapshot.captured_at,
      });
    },
  },
  {
    method: "GET",
    path: "/v1/hosts/:id/telemetry",
    match: (p) => HOST_ACTION_RE.test(p) && p.endsWith("/telemetry"),
    door: "hosts",
    handler: async (req, ctx, deps) => {
      caller(ctx);
      const url = new URL(req.url);
      const id = pathSeg(url.pathname, 3);
      const limit = Number(url.searchParams.get("limit") ?? "0") || 0;
      const telemetryStore = telemetryStoreFrom(deps);
      if (limit > 0) {
        const samples = await telemetryStore.history(id, limit);
        return json({ ok: true, host_id: id, telemetry_backend: telemetryStore.backend, samples });
      }
      const telemetry = await telemetryStore.latest(id);
      return json({ ok: true, host_id: id, telemetry_backend: telemetryStore.backend, telemetry });
    },
  },

  // ── Pools CRUD & selection ──────────────────────────────────────────────
  {
    method: "GET",
    path: "/v1/pools",
    door: "hosts",
    handler: async (_req, ctx, deps) => {
      caller(ctx);
      const pools = await hostsStoreFrom(deps).listPools();
      return json({ ok: true, pools });
    },
  },
  {
    method: "POST",
    path: "/v1/pools",
    door: "hosts",
    handler: async (req, ctx, deps) => {
      caller(ctx);
      const body = (await readJsonBody(req)) as Record<string, unknown>;
      const rawName = typeof body.name === "string" ? body.name.trim() : "";
      const rawId = typeof body.pool_id === "string" ? body.pool_id.trim() : rawName;
      if (!rawId) throw new FailClosed(400, "invalid_body", "pool_id or name is required");
      const nowIso = new Date().toISOString();
      const pool: HostPool = {
        pool_id: sanitizeSlug(rawId, "pool"),
        name: rawName || rawId,
        description: typeof body.description === "string" ? body.description : "",
        enabled: body.enabled !== false,
        required_capabilities: Array.isArray(body.required_capabilities)
          ? body.required_capabilities.filter((x): x is string => typeof x === "string")
          : [],
        wanted_capabilities: Array.isArray(body.wanted_capabilities)
          ? body.wanted_capabilities.filter((x): x is string => typeof x === "string")
          : [],
        excluded_capabilities: Array.isArray(body.excluded_capabilities)
          ? body.excluded_capabilities.filter((x): x is string => typeof x === "string")
          : [],
        selection_strategy: "least_busy_rr",
        auto_enroll: body.auto_enroll === true,
        max_session_age_sec:
          typeof body.max_session_age_sec === "number" && body.max_session_age_sec > 0
            ? body.max_session_age_sec
            : DEFAULT_MAX_SESSION_AGE_SEC,
        members: [],
        created_at: nowIso,
        updated_at: nowIso,
      };
      await hostsStoreFrom(deps).upsertPool(pool);
      return json({ ok: true, pool }, 201);
    },
  },
  {
    method: "GET",
    path: "/v1/pools/:id",
    match: (p) => POOL_ID_RE.test(p),
    door: "hosts",
    handler: async (req, ctx, deps) => {
      caller(ctx);
      const id = pathSeg(new URL(req.url).pathname, 3);
      const pool = await hostsStoreFrom(deps).getPool(id);
      if (!pool) throw new FailClosed(404, "pool_not_found", `pool '${id}' not found`);
      return json({ ok: true, pool });
    },
  },
  {
    method: "PATCH",
    path: "/v1/pools/:id",
    match: (p) => POOL_ID_RE.test(p),
    door: "hosts",
    handler: async (req, ctx, deps) => {
      caller(ctx);
      const id = pathSeg(new URL(req.url).pathname, 3);
      const patch = (await readJsonBody(req)) as Record<string, unknown>;
      const pool = await applyPoolUpdate(hostsStoreFrom(deps), id, patch);
      return json({ ok: true, pool });
    },
  },
  {
    method: "DELETE",
    path: "/v1/pools/:id",
    match: (p) => POOL_ID_RE.test(p),
    door: "hosts",
    handler: async (req, ctx, deps) => {
      caller(ctx);
      const id = pathSeg(new URL(req.url).pathname, 3);
      const deleted = await hostsStoreFrom(deps).deletePool(id);
      if (!deleted) throw new FailClosed(404, "pool_not_found", `pool '${id}' not found`);
      return json({ ok: true, deleted: id });
    },
  },
  {
    method: "POST",
    path: "/v1/pools/:id/members",
    match: (p) => POOL_MEMBERS_RE.test(p),
    door: "hosts",
    handler: async (req, ctx, deps) => {
      caller(ctx);
      const poolId = pathSeg(new URL(req.url).pathname, 3);
      const store = hostsStoreFrom(deps);
      const pool = await store.getPool(poolId);
      if (!pool) throw new FailClosed(404, "pool_not_found", `pool '${poolId}' not found`);
      const body = (await readJsonBody(req)) as Record<string, unknown>;
      const hostId = typeof body.host_id === "string" ? body.host_id.trim() : "";
      if (!hostId) throw new FailClosed(400, "invalid_body", "host_id is required");
      const existing = pool.members.find((m) => m.host_id === hostId);
      if (existing) {
        if (typeof body.drained === "boolean") existing.drained = body.drained;
        if (typeof body.weight === "number" && body.weight > 0) existing.weight = body.weight;
      } else {
        pool.members.push({
          host_id: hostId,
          drained: body.drained === true,
          weight: typeof body.weight === "number" && body.weight > 0 ? body.weight : 1,
          auto_enrolled: false,
          added_at: new Date().toISOString(),
        });
      }
      pool.updated_at = new Date().toISOString();
      await store.upsertPool(pool);
      return json({ ok: true, pool });
    },
  },
  {
    method: "DELETE",
    path: "/v1/pools/:id/members/:host_id",
    match: (p) => POOL_MEMBER_ID_RE.test(p),
    door: "hosts",
    handler: async (req, ctx, deps) => {
      caller(ctx);
      const url = new URL(req.url);
      const poolId = pathSeg(url.pathname, 3);
      const hostId = pathSeg(url.pathname, 5);
      const store = hostsStoreFrom(deps);
      const pool = await store.getPool(poolId);
      if (!pool) throw new FailClosed(404, "pool_not_found", `pool '${poolId}' not found`);
      pool.members = pool.members.filter((m) => m.host_id !== hostId);
      pool.updated_at = new Date().toISOString();
      await store.upsertPool(pool);
      return json({ ok: true, pool });
    },
  },
  {
    method: "POST",
    path: "/v1/pools/:id/members/:host_id/drain",
    match: (p) => POOL_MEMBER_DRAIN_RE.test(p),
    door: "hosts",
    handler: async (req, ctx, deps) => {
      caller(ctx);
      const url = new URL(req.url);
      const poolId = pathSeg(url.pathname, 3);
      const hostId = pathSeg(url.pathname, 5);
      let drained = true;
      try {
        const raw: unknown = await readJsonBody(req);
        if (raw && typeof raw === "object" && !Array.isArray(raw) && typeof (raw as Record<string, unknown>).drained === "boolean") {
          drained = (raw as Record<string, unknown>).drained as boolean;
        }
      } catch {
        // Empty body defaults to drained = true
      }
      const pool = await applyPoolMemberDrain(hostsStoreFrom(deps), poolId, hostId, drained);
      return json({ ok: true, pool });
    },
  },
  {
    method: "GET",
    path: "/v1/pools/:id/select-preview",
    match: (p) => POOL_PREVIEW_RE.test(p),
    door: "hosts",
    handler: async (req, ctx, deps) => {
      caller(ctx);
      const url = new URL(req.url);
      const poolId = pathSeg(url.pathname, 3);
      const capability = url.searchParams.get("capability") ?? undefined;
      const sel = await selectHostFromPool(hostsStoreFrom(deps), telemetryStoreFrom(deps), poolId, {
        capability,
        advanceCursor: false,
      });
      if (!sel.ok) return json(sel, sel.status);
      return json({
        ok: true,
        selected_host_id: sel.host.host_id,
        score: sel.score,
        rr_cursor: sel.rr_cursor,
        strategy: sel.strategy,
        candidates: sel.candidates,
      });
    },
  },

  // ── Agents-as-Tools routes (host OR pool + model + session_id) ──────────
  {
    method: "POST",
    path: "/v1/agents/run",
    door: "hosts",
    handler: async (req, ctx, deps) => {
      caller(ctx);
      const body = (await readJsonBody(req)) as Record<string, unknown>;
      const res = await dispatchHostAction(deps, {
        host: typeof body.host === "string" ? body.host : undefined,
        pool: typeof body.pool === "string" ? body.pool : undefined,
        session_id: typeof body.session_id === "string" ? body.session_id : undefined,
        capability: "opencode",
        purpose: "opencode",
        tool_name: "agent.run",
        payload: {
          endpoint_path: "/v1/agent/run",
          prompt: body.prompt,
          model: body.model,
          directory: body.directory,
          title: body.title,
        },
        watch: parseWatch(body),
        max_session_age_sec: typeof body.max_session_age_sec === "number" ? body.max_session_age_sec : undefined,
        allow_new_host: body.allow_new_host === true,
        allow_new: body.allow_new === true,
        allow_stale_session: body.allow_stale_session === true,
        allow_invalidated_watch: body.allow_invalidated_watch === true,
      });
      return json(res.body, res.status);
    },
  },
  {
    method: "GET",
    path: "/v1/agents/models",
    door: "hosts",
    handler: async (req, ctx, deps) => {
      caller(ctx);
      const url = new URL(req.url);
      const res = await dispatchHostAction(deps, {
        host: url.searchParams.get("host") ?? undefined,
        pool: url.searchParams.get("pool") ?? undefined,
        session_id: url.searchParams.get("session_id") ?? undefined,
        capability: "opencode",
        purpose: "opencode",
        tool_name: "agent.models",
        payload: { endpoint_path: "/v1/agent/models" },
      });
      return json(res.body, res.status);
    },
  },
  {
    method: "GET",
    path: "/v1/agents/sessions",
    door: "hosts",
    handler: async (req, ctx, deps) => {
      caller(ctx);
      const url = new URL(req.url);
      const res = await dispatchHostAction(deps, {
        host: url.searchParams.get("host") ?? undefined,
        pool: url.searchParams.get("pool") ?? undefined,
        session_id: url.searchParams.get("session_id") ?? undefined,
        capability: "opencode",
        purpose: "opencode",
        tool_name: "agent.session.list",
        payload: { endpoint_path: "/v1/agent/sessions" },
      });
      return json(res.body, res.status);
    },
  },
  {
    method: "GET",
    path: "/v1/agents/sessions/:id",
    match: (p) => AGENT_SESSION_RE.test(p),
    door: "hosts",
    handler: async (req, ctx, deps) => {
      caller(ctx);
      const url = new URL(req.url);
      const agentSessionId = pathSeg(url.pathname, 4);
      const res = await dispatchHostAction(deps, {
        host: url.searchParams.get("host") ?? undefined,
        pool: url.searchParams.get("pool") ?? undefined,
        session_id: url.searchParams.get("session_id") ?? undefined,
        capability: "opencode",
        purpose: "opencode",
        tool_name: "agent.session.get",
        payload: { endpoint_path: `/v1/agent/sessions/${encodeURIComponent(agentSessionId)}` },
      });
      return json(res.body, res.status);
    },
  },
  {
    method: "GET",
    path: "/v1/agents/sessions/:id/messages",
    match: (p) => AGENT_SESSION_ACTION_RE.test(p) && p.endsWith("/messages"),
    door: "hosts",
    handler: async (req, ctx, deps) => {
      caller(ctx);
      const url = new URL(req.url);
      const agentSessionId = pathSeg(url.pathname, 4);
      const res = await dispatchHostAction(deps, {
        host: url.searchParams.get("host") ?? undefined,
        pool: url.searchParams.get("pool") ?? undefined,
        session_id: url.searchParams.get("session_id") ?? undefined,
        capability: "opencode",
        purpose: "opencode",
        tool_name: "agent.session.messages",
        payload: { endpoint_path: `/v1/agent/sessions/${encodeURIComponent(agentSessionId)}/messages` },
      });
      return json(res.body, res.status);
    },
  },
  {
    method: "POST",
    path: "/v1/agents/sessions/:id/prompt",
    match: (p) => AGENT_SESSION_ACTION_RE.test(p) && p.endsWith("/prompt"),
    door: "hosts",
    handler: async (req, ctx, deps) => {
      caller(ctx);
      const agentSessionId = pathSeg(new URL(req.url).pathname, 4);
      const body = (await readJsonBody(req)) as Record<string, unknown>;
      const res = await dispatchHostAction(deps, {
        host: typeof body.host === "string" ? body.host : undefined,
        pool: typeof body.pool === "string" ? body.pool : undefined,
        session_id: typeof body.session_id === "string" ? body.session_id : undefined,
        capability: "opencode",
        purpose: "opencode",
        tool_name: "agent.session.prompt",
        payload: {
          endpoint_path: `/v1/agent/sessions/${encodeURIComponent(agentSessionId)}/prompt`,
          text: body.text ?? body.prompt,
          model: body.model,
        },
        watch: parseWatch(body),
        allow_new_host: body.allow_new_host === true,
        allow_new: body.allow_new === true,
        allow_stale_session: body.allow_stale_session === true,
        allow_invalidated_watch: body.allow_invalidated_watch === true,
      });
      return json(res.body, res.status);
    },
  },
  {
    method: "POST",
    path: "/v1/agents/sessions/:id/interrupt",
    match: (p) => AGENT_SESSION_ACTION_RE.test(p) && p.endsWith("/interrupt"),
    door: "hosts",
    handler: async (req, ctx, deps) => {
      caller(ctx);
      const agentSessionId = pathSeg(new URL(req.url).pathname, 4);
      const body = (await readJsonBody(req).catch(() => ({}))) as Record<string, unknown>;
      const res = await dispatchHostAction(deps, {
        host: typeof body.host === "string" ? body.host : undefined,
        pool: typeof body.pool === "string" ? body.pool : undefined,
        session_id: typeof body.session_id === "string" ? body.session_id : undefined,
        capability: "opencode",
        purpose: "opencode",
        tool_name: "agent.session.interrupt",
        payload: {
          endpoint_path: `/v1/agent/sessions/${encodeURIComponent(agentSessionId)}/interrupt`,
          force: body.force === true,
        },
      });
      return json(res.body, res.status);
    },
  },
];
