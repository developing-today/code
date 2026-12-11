// pm-dispatch-hosted (#16850): the hosted pm-dispatch control plane
// on Cloudflare. Slice 1 (#16886) proved the shape — health, a
// read-only jobs API, a heartbeat-only cron. The wake-decision slice
// makes the hosted plane the scheduling authority over the shared
// D1 fleet-dispatch-jobs store, under the single-driver handover
// rule the fleet ratified for the conductor (#16851; design for this
// slice recorded on #16850 by lane 2137-C, 2026-12-01):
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
//   GET /driver — authenticated (route "driver:read"): the
//     dispatch_driver single-driver lease row as stored, plus the
//     current holder computed by the handover rule (a lapsed or
//     absent lease names nobody).
//   POST /driver/claim — authenticated (route "driver:write"): one
//     conditional claim under the rule — takes or renews the lease
//     only when it is absent/lapsed or already the claimant's; a
//     live lease held by another driver is never pre-empted (409).
//   POST /driver/release — authenticated (route "driver:write"):
//     the holder's own release, clearing the row.
//   POST /cycles — authenticated (route "driver:write"): record one
//     completed wake cycle; accepted only for the driver the lease
//     currently names, so the cycle record and the lease agree.
//   GET /wake-cycles — authenticated (route "driver:read"): recent
//     dispatch_wake_cycles rows, newest first.
//   Cron Trigger (the dispatch wake cadence, */15 * * * *) — the
//     wake cycle: claim the lease as "hosted" (lease = now + 2x
//     cadence); on a held tick, evaluate the store's non-terminal
//     jobs (src/wake.ts) and record one dispatch_wake_cycles row;
//     on a tick where another driver holds a live lease, stand
//     down — no cycle row — and write only the observed-holder
//     wake-state heartbeat.
//
// What the hosted plane still never does: launch. It records and
// tracks jobs for both execution arms; it relocates neither —
// OpenCode-server sessions are the exempt unit (Drew, 2026-11-29)
// and Actions exec is already hosted. The laptop programme becomes
// one fallback claimant among others: it claims the same lease
// through this door and resumes from the same D1 state.
//
// Caller auth is the fleet-hosted tenancy style (src/auth.ts):
// service tokens keyed by SHA-256, scoped to named routes, and
// FAILING CLOSED when unconfigured — with no caller table installed,
// every authenticated route answers 503 and nobody reads a row.
import { authorizeCaller, callerTableState } from "./auth.ts";
import { GatewayJobsStore, type GatewayBinding, type JobsStore } from "./jobs.ts";
import {
  ACTIVE_STATUSES,
  MAX_EVALUATED_PER_STATUS,
  evaluateWake,
  leaseHolder,
  leaseUntilIso,
  type WakeCycleRow,
} from "./wake.ts";

export const SERVICE = "pm-dispatch-hosted";
export const JOBS_READ_ROUTE = "jobs:read";
export const DRIVER_READ_ROUTE = "driver:read";
export const DRIVER_WRITE_ROUTE = "driver:write";
/** The hosted driver's name in dispatch_driver / dispatch_wake_cycles. */
export const HOSTED_DRIVER = "hosted";
/** The wake cadence in minutes; the cron expression in wrangler.toml matches it. */
export const CADENCE_MINUTES = 15;
export const DEFAULT_LIMIT = 50;
export const MAX_LIMIT = 200;

const HOSTED_CYCLE_NOTES =
  "hosted wake cycle: lease held, non-terminal jobs evaluated on Cloudflare. Decisions are recorded, " +
  "never launched from here — execution arms stay with their session homes (exempt unit / Actions exec).";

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

/**
 * The fail-closed caller gate shared by every authenticated route.
 * Returns null when the caller is authorized for `route`, else the
 * error response: 503 when the deployment is unconfigured or
 * misconfigured (the coordinator has not provisioned callers), 401
 * for a bad or under-scoped credential.
 */
async function gate(env: Env, request: Request, route: string): Promise<Response | null> {
  const auth = await authorizeCaller(callerTableState(env.CALLER_TOKEN_SHA256), request.headers, route);
  if (auth.ok) return null;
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

export async function handleDriver(env: Env): Promise<Response> {
  const s = store(env);
  if (!s) return json({ error: "store binding D1GW is not configured" }, 503);
  const row = await s.getDriver();
  const now = new Date().toISOString();
  return json({ driver: row, holder: leaseHolder(row, now), at: now });
}

export async function handleWakeCycles(env: Env, url: URL): Promise<Response> {
  const s = store(env);
  if (!s) return json({ error: "store binding D1GW is not configured" }, 503);
  const raw = Number(url.searchParams.get("limit") ?? "20");
  const limit = Number.isFinite(raw) ? Math.min(100, Math.max(1, Math.trunc(raw))) : 20;
  const cycles = await s.listWakeCycles(limit);
  return json({ cycles, at: new Date().toISOString() });
}

const DRIVER_NAME = /^[a-z0-9][a-z0-9-]{0,63}$/;

async function readJsonBody(request: Request): Promise<Record<string, unknown> | null> {
  try {
    const value = (await request.json()) as unknown;
    if (value === null || typeof value !== "object" || Array.isArray(value)) return null;
    return value as Record<string, unknown>;
  } catch {
    return null;
  }
}

function bodyDriver(body: Record<string, unknown>): string | null {
  return typeof body.driver === "string" && DRIVER_NAME.test(body.driver) ? body.driver : null;
}

function bodyCadence(body: Record<string, unknown>): number {
  const raw = body.cadence_minutes;
  return typeof raw === "number" && Number.isFinite(raw) && raw >= 1 && raw <= 24 * 60
    ? Math.trunc(raw)
    : CADENCE_MINUTES;
}

export async function handleClaim(env: Env, request: Request): Promise<Response> {
  const s = store(env);
  if (!s) return json({ error: "store binding D1GW is not configured" }, 503);
  const body = await readJsonBody(request);
  if (!body) return json({ error: "a JSON object body is required" }, 400);
  const driver = bodyDriver(body);
  if (!driver) return json({ error: "body.driver must be a driver name ([a-z0-9-], 1-64 chars)" }, 400);
  const now = new Date().toISOString();
  const row = await s.claimLease(driver, now, leaseUntilIso(now, bodyCadence(body)));
  if (!row) {
    const current = await s.getDriver();
    return json({ claimed: false, holder: leaseHolder(current, now), driver: current, at: now }, 409);
  }
  return json({ claimed: true, driver: row, holder: driver, at: now });
}

export async function handleRelease(env: Env, request: Request): Promise<Response> {
  const s = store(env);
  if (!s) return json({ error: "store binding D1GW is not configured" }, 503);
  const body = await readJsonBody(request);
  if (!body) return json({ error: "a JSON object body is required" }, 400);
  const driver = bodyDriver(body);
  if (!driver) return json({ error: "body.driver must be a driver name ([a-z0-9-], 1-64 chars)" }, 400);
  const now = new Date().toISOString();
  const released = await s.releaseLease(driver, now);
  if (!released) {
    const current = await s.getDriver();
    return json({ released: false, holder: leaseHolder(current, now), driver: current, at: now }, 409);
  }
  return json({ released: true, driver: await s.getDriver(), at: now });
}

function bodyCount(body: Record<string, unknown>, key: string): number | null | undefined {
  const v = body[key];
  if (v === undefined || v === null) return null;
  if (typeof v === "number" && Number.isInteger(v) && v >= 0) return v;
  return undefined; // present but invalid
}

function bodyDecisions(body: Record<string, unknown>): string | null | undefined {
  const v = body.decisions;
  if (v === undefined || v === null) return null;
  if (!Array.isArray(v) || v.length > 500) return undefined;
  for (const d of v) {
    if (d === null || typeof d !== "object" || Array.isArray(d)) return undefined;
    const r = d as Record<string, unknown>;
    if (typeof r.job_id !== "string" || typeof r.status !== "string") return undefined;
    if (r.decision !== "dispatch-due" && r.decision !== "stale") return undefined;
  }
  return JSON.stringify(v);
}

export async function handleRecordCycle(env: Env, request: Request): Promise<Response> {
  const s = store(env);
  if (!s) return json({ error: "store binding D1GW is not configured" }, 503);
  const body = await readJsonBody(request);
  if (!body) return json({ error: "a JSON object body is required" }, 400);
  const driver = bodyDriver(body);
  if (!driver) return json({ error: "body.driver must be a driver name ([a-z0-9-], 1-64 chars)" }, 400);
  const cycleId =
    typeof body.cycle_id === "string" && body.cycle_id.length > 0 && body.cycle_id.length <= 128 ? body.cycle_id : null;
  if (!cycleId) return json({ error: "body.cycle_id must be a non-empty string (<=128 chars)" }, 400);
  const startedAt =
    typeof body.started_at === "string" && !Number.isNaN(Date.parse(body.started_at)) ? body.started_at : null;
  if (!startedAt) return json({ error: "body.started_at must be an ISO timestamp" }, 400);
  const finishedAt =
    body.finished_at === undefined || body.finished_at === null
      ? null
      : typeof body.finished_at === "string" && !Number.isNaN(Date.parse(body.finished_at))
        ? body.finished_at
        : undefined;
  if (finishedAt === undefined) return json({ error: "body.finished_at must be an ISO timestamp or null" }, 400);
  const evaluated = bodyCount(body, "evaluated");
  const dispatchDue = bodyCount(body, "dispatch_due");
  const stale = bodyCount(body, "stale");
  if (evaluated === undefined || dispatchDue === undefined || stale === undefined) {
    return json({ error: "evaluated/dispatch_due/stale must be non-negative integers or null" }, 400);
  }
  const decisions = bodyDecisions(body);
  if (decisions === undefined) {
    return json({ error: "body.decisions must be an array of {job_id, status, decision} (<=500) or null" }, 400);
  }
  const notes =
    body.notes === undefined || body.notes === null
      ? null
      : typeof body.notes === "string"
        ? body.notes.slice(0, 2000)
        : undefined;
  if (notes === undefined) return json({ error: "body.notes must be a string or null" }, 400);

  // The cycle record and the lease must agree: only the driver the
  // lease currently names may record a cycle under its name.
  const now = new Date().toISOString();
  const row = await s.getDriver();
  const holder = leaseHolder(row, now);
  if (holder !== driver) {
    return json({ recorded: false, error: "driver does not hold the lease", holder, at: now }, 409);
  }
  const cycle: WakeCycleRow = {
    cycle_id: cycleId,
    driver,
    started_at: startedAt,
    finished_at: finishedAt,
    evaluated,
    dispatch_due: dispatchDue,
    stale,
    decisions,
    notes,
  };
  try {
    await s.insertWakeCycle(cycle);
  } catch (e) {
    return json(
      { recorded: false, error: `cycle insert failed: ${String((e as Error)?.message ?? e).slice(0, 200)}` },
      409,
    );
  }
  return json({ recorded: true, cycle_id: cycleId, driver, at: now }, 201);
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
    const denied = await gate(env, request, JOBS_READ_ROUTE);
    if (denied) return denied;
    try {
      return jobMatch[1] ? await handleJobGet(env, decodeURIComponent(jobMatch[1])) : await handleJobsList(env, url);
    } catch (e) {
      return json({ error: `store read failed: ${String((e as Error)?.message ?? e).slice(0, 200)}` }, 502);
    }
  }

  if (
    path === "/driver" ||
    path === "/driver/claim" ||
    path === "/driver/release" ||
    path === "/cycles" ||
    path === "/wake-cycles"
  ) {
    const isClaim = path === "/driver/claim";
    const isRelease = path === "/driver/release";
    const isCycles = path === "/cycles";
    const isWakeCycles = path === "/wake-cycles";
    let route: string;
    if (isClaim || isRelease) {
      if (request.method !== "POST") return json({ error: "method not allowed" }, 405);
      route = DRIVER_WRITE_ROUTE;
    } else if (isCycles) {
      if (request.method !== "POST") return json({ error: "method not allowed" }, 405);
      route = DRIVER_WRITE_ROUTE;
    } else if (isWakeCycles) {
      if (request.method !== "GET") return json({ error: "method not allowed" }, 405);
      route = DRIVER_READ_ROUTE;
    } else {
      if (request.method !== "GET") return json({ error: "method not allowed" }, 405);
      route = DRIVER_READ_ROUTE;
    }
    const denied = await gate(env, request, route);
    if (denied) return denied;
    try {
      if (isClaim) return await handleClaim(env, request);
      if (isRelease) return await handleRelease(env, request);
      if (isCycles) return await handleRecordCycle(env, request);
      if (isWakeCycles) return await handleWakeCycles(env, url);
      return await handleDriver(env);
    } catch (e) {
      return json({ error: `store operation failed: ${String((e as Error)?.message ?? e).slice(0, 200)}` }, 502);
    }
  }

  return json({ error: "not found" }, 404);
}

/**
 * Cron Trigger handler: the wake cycle. Claims the lease as
 * "hosted" under the handover rule; on a held tick, evaluates the
 * store's non-terminal jobs and records one wake-cycle row. On a
 * tick where another driver holds a live lease, stands down — no
 * cycle row — and writes only the observed-holder wake state,
 * exactly the heartbeat discipline slice 1 established.
 */
export async function handleScheduled(event: { cron: string }, env: Env): Promise<void> {
  const s = store(env);
  if (!s) throw new Error("store binding D1GW is not configured");
  const startedAt = new Date().toISOString();
  const claim = await s.claimLease(HOSTED_DRIVER, startedAt, leaseUntilIso(startedAt, CADENCE_MINUTES));
  if (!claim) {
    const row = await s.getDriver();
    const holder = leaseHolder(row, startedAt);
    await s.setMeta(
      "wake_state",
      JSON.stringify({ at: startedAt, cron: event.cron, holder, cycle_id: null, stood_down: true }),
      startedAt,
    );
    await s.heartbeat(startedAt, event.cron);
    console.log(JSON.stringify({ service: SERVICE, cycle: "stood-down", at: startedAt, cron: event.cron, holder }));
    return;
  }
  const byStatus = await Promise.all(
    ACTIVE_STATUSES.map((status) => s.listJobs({ limit: MAX_EVALUATED_PER_STATUS, status })),
  );
  const evaluation = evaluateWake(byStatus.flat(), startedAt);
  evaluation.capped = byStatus.some((rows) => rows.length >= MAX_EVALUATED_PER_STATUS);
  const cycleId = `wake-${startedAt.replace(/[^0-9]/g, "").slice(0, 14)}`;
  const finishedAt = new Date().toISOString();
  await s.insertWakeCycle({
    cycle_id: cycleId,
    driver: HOSTED_DRIVER,
    started_at: startedAt,
    finished_at: finishedAt,
    evaluated: evaluation.evaluated,
    dispatch_due: evaluation.dispatch_due,
    stale: evaluation.stale,
    decisions: JSON.stringify(evaluation.decisions),
    notes: evaluation.capped
      ? `${HOSTED_CYCLE_NOTES} (per-status read capped at ${MAX_EVALUATED_PER_STATUS})`
      : HOSTED_CYCLE_NOTES,
  });
  await s.setMeta(
    "wake_state",
    JSON.stringify({ at: finishedAt, cron: event.cron, holder: HOSTED_DRIVER, cycle_id: cycleId, stood_down: false }),
    finishedAt,
  );
  await s.heartbeat(finishedAt, event.cron);
  console.log(
    JSON.stringify({
      service: SERVICE,
      cycle: cycleId,
      at: startedAt,
      cron: event.cron,
      holder: HOSTED_DRIVER,
      evaluated: evaluation.evaluated,
      dispatch_due: evaluation.dispatch_due,
      stale: evaluation.stale,
    }),
  );
}

export default {
  fetch(request: Request, env: Env): Promise<Response> {
    return handleFetch(request, env);
  },
  scheduled(event: { cron: string }, env: Env): Promise<void> {
    return handleScheduled(event, env);
  },
};
