// fleet-conductor-hosted (#16851): the fleet conductor's control
// plane on Cloudflare, scaffold slice — proving the hosted shape
// without moving any conducting decisions.
//
//   GET /health — unauthenticated: the Worker's version (the VERSION
//     var the versions release workflow stamps per deploy, #15793;
//     else the CF version-metadata id) and the fleet-conductor D1
//     store's reachability, probed live through the direct binding.
//   GET /version — unauthenticated: { ok, service, version }.
//   GET /driver — authenticated (route "driver:read"): the
//     conductor_driver single-driver lease row as stored, plus the
//     computed current holder per the handover rule recorded on
//     #16851 (a lapsed or absent lease names nobody).
//   Cron Trigger (*/15 * * * *, scaffold cadence) — writes ONE
//     heartbeat row into this Worker's own conductor_hosted_meta
//     table, naming the current lease holder as observed. No cycle
//     decisions, no dispatches, no nudges, no lease claims: the
//     laptop conductor remains the only conductor in this slice, and
//     launch arms stay in their session homes (the exempt unit).
//
// Caller auth is the fleet-hosted tenancy style (src/auth.ts):
// service tokens keyed by SHA-256, scoped to named routes, FAILING
// CLOSED when unconfigured — with no caller table installed, every
// authenticated route answers 503 and nobody reads a row.
import { authorizeCaller, callerTableState } from "./auth.ts";
import { D1ConductorStore, leaseHolder, type ConductorStore, type D1Binding } from "./store.ts";

export const SERVICE = "fleet-conductor-hosted";
export const DRIVER_READ_ROUTE = "driver:read";

export interface Env {
  DB?: D1Binding;
  CALLER_TOKEN_SHA256?: unknown;
  VERSION?: string;
  CF_VERSION_METADATA?: { id: string };
}

export function workerVersion(env: Env): string {
  return env.VERSION ?? env.CF_VERSION_METADATA?.id ?? "unknown";
}

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json" },
  });
}

function store(env: Env): ConductorStore | null {
  return env.DB ? new D1ConductorStore(env.DB) : null;
}

export async function handleHealth(env: Env): Promise<Response> {
  const s = store(env);
  const reachable = s ? await s.ping() : false;
  const body = {
    ok: reachable,
    service: SERVICE,
    version: workerVersion(env),
    store: { database: "fleet-conductor", reachable },
  };
  return json(body, reachable ? 200 : 503);
}

export async function handleDriver(env: Env): Promise<Response> {
  const s = store(env);
  if (!s) return json({ error: "store binding DB is not configured" }, 503);
  const row = await s.getDriver();
  const now = new Date().toISOString();
  return json({ driver: row, holder: leaseHolder(row, now), at: now });
}

/** The whole fetch surface, factored out of the default export for tests. */
export async function handleFetch(request: Request, env: Env): Promise<Response> {
  const url = new URL(request.url);
  const path = url.pathname.replace(/\/+$/, "") || "/";

  if (path === "/health" || path === "/") {
    if (request.method !== "GET") return json({ error: "method not allowed" }, 405);
    return handleHealth(env);
  }
  if (path === "/version") {
    if (request.method !== "GET") return json({ error: "method not allowed" }, 405);
    return json({ ok: true, service: SERVICE, version: workerVersion(env) });
  }

  if (path === "/driver") {
    if (request.method !== "GET") return json({ error: "method not allowed" }, 405);
    const auth = await authorizeCaller(callerTableState(env.CALLER_TOKEN_SHA256), request.headers, DRIVER_READ_ROUTE);
    if (!auth.ok) {
      // Fail closed, and say which side of the gate failed: an
      // unconfigured deployment is a 503 (the coordinator has not
      // provisioned callers yet), a bad credential is a 401.
      if (auth.reason === "unconfigured" || auth.reason === "malformed-config") {
        return json(
          {
            error: `caller auth ${auth.reason === "malformed-config" ? "misconfigured" : "not configured"}; failing closed`,
          },
          503,
        );
      }
      return json({ error: "unauthorized" }, 401);
    }
    try {
      return await handleDriver(env);
    } catch (e) {
      return json({ error: `store read failed: ${String((e as Error)?.message ?? e).slice(0, 200)}` }, 502);
    }
  }

  return json({ error: "not found" }, 404);
}

/** Cron Trigger handler: heartbeat only — see the header comment. */
export async function handleScheduled(event: { cron: string }, env: Env): Promise<void> {
  const s = store(env);
  if (!s) throw new Error("store binding DB is not configured");
  const at = new Date().toISOString();
  const row = await s.getDriver();
  const holder = leaseHolder(row, at);
  await s.heartbeat(at, event.cron, holder);
  console.log(JSON.stringify({ service: SERVICE, heartbeat: at, cron: event.cron, holder }));
}

export default {
  fetch(request: Request, env: Env): Promise<Response> {
    return handleFetch(request, env);
  },
  scheduled(event: { cron: string }, env: Env): Promise<void> {
    return handleScheduled(event, env);
  },
};
