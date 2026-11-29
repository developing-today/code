// pm-dispatch-hosted (#16886, slice 1 of #16850): the hosted
// pm-dispatch control plane on Cloudflare, proving the shape without
// moving any scheduling decisions.
//
//   GET /health — unauthenticated: the Worker's version (the VERSION
//     var the versions release workflow stamps per deploy, #15793;
//     else the CF version-metadata id) and the D1 store's
//     reachability, probed live through the d1-gateway.
//   GET /version — unauthenticated: { ok, service, version } (the
//     d1-gateway /version shape).
//   GET /jobs?limit=<n>&status=<s> — authenticated (route
//     "jobs:read"): newest-first list over the `jobs` table of the
//     D1 fleet-dispatch-jobs store, read through the d1-gateway
//     pattern #14840 wired. limit defaults to 50, capped at 200.
//   GET /jobs/<id> — authenticated: one job row, or 404.
//   Cron Trigger (the dispatch wake cadence, */15 * * * *) — writes
//     ONE heartbeat row into this Worker's own `dispatch_hosted_meta`
//     table. No scheduling, no launches, no writes to `jobs`: the
//     laptop programme (pm-stack/dispatch) remains the only
//     scheduler in this slice.
//
// Caller auth is the fleet-hosted tenancy style (src/auth.ts):
// service tokens keyed by SHA-256, scoped to named routes, and
// FAILING CLOSED when unconfigured — with no caller table installed,
// every authenticated route answers 503 and nobody reads a row.
import { authorizeCaller, callerTableState } from "./auth.ts";
import { GatewayJobsStore, type GatewayBinding, type JobsStore } from "./jobs.ts";

export const SERVICE = "pm-dispatch-hosted";
export const JOBS_READ_ROUTE = "jobs:read";
export const DEFAULT_LIMIT = 50;
export const MAX_LIMIT = 200;

export interface Env {
  D1GW?: GatewayBinding;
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

function store(env: Env): JobsStore | null {
  return env.D1GW ? new GatewayJobsStore(env.D1GW) : null;
}

export async function handleHealth(env: Env): Promise<Response> {
  const s = store(env);
  const reachable = s ? await s.ping() : false;
  const body = {
    ok: reachable,
    service: SERVICE,
    version: workerVersion(env),
    store: { database: "fleet-dispatch-jobs", reachable },
  };
  return json(body, reachable ? 200 : 503);
}

export async function handleJobsList(env: Env, url: URL): Promise<Response> {
  const s = store(env);
  if (!s) return json({ error: "store binding D1GW is not configured" }, 503);
  const rawLimit = url.searchParams.get("limit");
  let limit = DEFAULT_LIMIT;
  if (rawLimit !== null) {
    const n = Number(rawLimit);
    if (!Number.isInteger(n) || n < 1) return json({ error: "limit must be a positive integer" }, 400);
    limit = Math.min(n, MAX_LIMIT);
  }
  const status = url.searchParams.get("status") ?? undefined;
  const jobs = await s.listJobs({ limit, status });
  return json({ jobs, count: jobs.length });
}

export async function handleJobGet(env: Env, id: string): Promise<Response> {
  const s = store(env);
  if (!s) return json({ error: "store binding D1GW is not configured" }, 503);
  const job = await s.getJob(id);
  if (!job) return json({ error: "job not found" }, 404);
  return json({ job });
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

  const jobMatch = /^\/jobs(?:\/([^/]+))?$/.exec(path);
  if (jobMatch) {
    if (request.method !== "GET") return json({ error: "method not allowed" }, 405);
    const auth = await authorizeCaller(callerTableState(env.CALLER_TOKEN_SHA256), request.headers, JOBS_READ_ROUTE);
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
      return jobMatch[1] ? await handleJobGet(env, decodeURIComponent(jobMatch[1])) : await handleJobsList(env, url);
    } catch (e) {
      return json({ error: `store read failed: ${String((e as Error)?.message ?? e).slice(0, 200)}` }, 502);
    }
  }

  return json({ error: "not found" }, 404);
}

/** Cron Trigger handler: heartbeat only — see the header comment. */
export async function handleScheduled(event: { cron: string }, env: Env): Promise<void> {
  const s = store(env);
  if (!s) throw new Error("store binding D1GW is not configured");
  const at = new Date().toISOString();
  await s.heartbeat(at, event.cron);
  console.log(JSON.stringify({ service: SERVICE, heartbeat: at, cron: event.cron }));
}

export default {
  fetch(request: Request, env: Env): Promise<Response> {
    return handleFetch(request, env);
  },
  scheduled(event: { cron: string }, env: Env): Promise<void> {
    return handleScheduled(event, env);
  },
};
