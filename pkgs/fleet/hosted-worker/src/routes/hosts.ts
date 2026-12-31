// HTTP routes for multi-host registry, capabilities, 4 remote transports,
// host pools, sticky sessions/history, high-frequency telemetry (external DB),
// Desktop Commander dispatch, and agent tool execution.

import type { AuthDeps, CallerContext } from "../auth.ts";
import { readJsonBody } from "../body.ts";
import { FailClosed } from "../errors.ts";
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
  registerOrCheckinHost,
  sanitizeSlug,
  selectHostFromPool,
  type HostCheckinInput,
  type HostPool,
  type HostPurpose,
  type HostRecord,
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

function pathSeg(pathname: string, index: number): string {
  return decodeURIComponent(pathname.split("/")[index] ?? "");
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
const HOST_ACTION_RE = /^\/v1\/hosts\/([^/]+)\/(checkin|desired-config|selftest|configure|telemetry)$/;
const HOST_SESSION_ACTION_RE = /^\/v1\/hosts\/sessions\/([^/]+)\/(history|close)$/;
const POOL_ID_RE = /^\/v1\/pools\/([^/]+)$/;
const POOL_MEMBERS_RE = /^\/v1\/pools\/([^/]+)\/members$/;
const POOL_MEMBER_ID_RE = /^\/v1\/pools\/([^/]+)\/members\/([^/]+)$/;
const POOL_PREVIEW_RE = /^\/v1\/pools\/([^/]+)\/select-preview$/;
const AGENT_SESSION_RE = /^\/v1\/agents\/sessions\/([^/]+)$/;
const AGENT_SESSION_ACTION_RE = /^\/v1\/agents\/sessions\/([^/]+)\/(messages|prompt|interrupt)$/;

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
      const body = (await readJsonBody(req)) as Partial<HostCheckinInput>;
      if (!body?.hostname || typeof body.hostname !== "string") {
        throw new FailClosed(400, "invalid_body", "hostname is required");
      }
      const res = await registerOrCheckinHost(hostsStoreFrom(deps), body as HostCheckinInput);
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
    method: "POST",
    path: "/v1/hosts/:id/checkin",
    match: (p) => HOST_ACTION_RE.test(p) && p.endsWith("/checkin"),
    door: "hosts",
    handler: async (req, ctx, deps) => {
      caller(ctx);
      const id = pathSeg(new URL(req.url).pathname, 3);
      const body = (await readJsonBody(req)) as Partial<HostCheckinInput>;
      const res = await registerOrCheckinHost(hostsStoreFrom(deps), {
        ...body,
        host_id: body.host_id ?? (id === "auto" ? undefined : id),
        hostname: body.hostname ?? id,
      });
      return json({ ok: true, ...res }, res.created ? 201 : 200);
    },
  },
  {
    method: "GET",
    path: "/v1/hosts/:id/desired-config",
    match: (p) => HOST_ACTION_RE.test(p) && p.endsWith("/desired-config"),
    door: "hosts",
    handler: async (req, ctx, deps) => {
      caller(ctx);
      const id = pathSeg(new URL(req.url).pathname, 3);
      const host = await hostsStoreFrom(deps).findHostByName(id);
      if (!host) throw new FailClosed(404, "host_not_found", `host '${id}' not found`);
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
    handler: async (req, ctx, deps) => {
      caller(ctx);
      const id = pathSeg(new URL(req.url).pathname, 3);
      const body = (await readJsonBody(req)) as Partial<HostTelemetrySnapshot>;
      const telemetryStore = telemetryStoreFrom(deps);
      const snapshot: HostTelemetrySnapshot = {
        ...body,
        host_id: id,
        hostname: typeof body.hostname === "string" ? body.hostname : id,
        captured_at: typeof body.captured_at === "string" ? body.captured_at : new Date().toISOString(),
      };
      await telemetryStore.ingest(snapshot);
      // Update low-write host online/last_seen only when status changed or first seen.
      const store = hostsStoreFrom(deps);
      const existing = await store.getHost(id);
      if (existing && existing.status !== "online") {
        existing.status = "online";
        existing.last_seen_at = snapshot.captured_at;
        existing.updated_at = snapshot.captured_at;
        await store.upsertHost(existing);
      }
      return json({ ok: true, host_id: id, telemetry_backend: telemetryStore.backend, captured_at: snapshot.captured_at });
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
      const store = hostsStoreFrom(deps);
      const pool = await store.getPool(id);
      if (!pool) throw new FailClosed(404, "pool_not_found", `pool '${id}' not found`);
      const patch = (await readJsonBody(req)) as Record<string, unknown>;
      if (typeof patch.name === "string") pool.name = patch.name.trim();
      if (typeof patch.description === "string") pool.description = patch.description;
      if (typeof patch.enabled === "boolean") pool.enabled = patch.enabled;
      if (typeof patch.auto_enroll === "boolean") pool.auto_enroll = patch.auto_enroll;
      if (typeof patch.max_session_age_sec === "number" && patch.max_session_age_sec > 0) {
        pool.max_session_age_sec = patch.max_session_age_sec;
      }
      if (Array.isArray(patch.required_capabilities)) {
        pool.required_capabilities = patch.required_capabilities.filter((x): x is string => typeof x === "string");
      }
      if (Array.isArray(patch.wanted_capabilities)) {
        pool.wanted_capabilities = patch.wanted_capabilities.filter((x): x is string => typeof x === "string");
      }
      if (Array.isArray(patch.excluded_capabilities)) {
        pool.excluded_capabilities = patch.excluded_capabilities.filter((x): x is string => typeof x === "string");
      }
      pool.updated_at = new Date().toISOString();
      await store.upsertPool(pool);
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
