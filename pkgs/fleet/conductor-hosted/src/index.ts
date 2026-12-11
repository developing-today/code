// fleet-conductor-hosted (#16851): the fleet conductor's control
// plane on Cloudflare. The scaffold slice proved the hosted shape;
// the hosted Cron tick records control-plane state under the
// single-driver handover rule recorded on #16851 (slice 1):
//
//   GET /health — unauthenticated: the Worker's version (the VERSION
//     var the versions release workflow stamps per deploy, #15793;
//     else the CF version-metadata id) and the fleet-conductor D1
//     store's reachability, probed live through the direct binding.
//   GET /version — unauthenticated: { ok, service, version }.
//   GET /driver — authenticated (route "driver:read"): the
//     conductor_driver single-driver lease row as stored, plus the
//     current holder computed by the handover rule (a lapsed or
//     absent lease names nobody).
//   GET /cycles — authenticated (route "cycles:read"): recent
//     conductor_cycles rows, newest first.
//   POST /driver/claim — authenticated (route "driver:write"): one
//     conditional claim under the rule — takes or renews the lease
//     only when it is absent/lapsed or already the claimant's; a
//     live lease held by another driver is never pre-empted (409).
//   POST /driver/release — authenticated (route "driver:write"):
//     the holder's own release, clearing the row.
//   POST /cycles — authenticated (route "cycles:write"): record one
//     completed cycle; accepted only for the driver the lease
//     currently names, so the cycle record and the lease agree.
//   Cron Trigger (*/15 * * * *) — the hosted control-plane tick: claim
//     the lease as "hosted" (lease = now + 2x cadence), record one
//     conductor_cycles row for the tick, heartbeat, then explicitly
//     release the lease after all writes succeed. The lease protects
//     the tick's critical section; it is not held between ticks, when
//     a session-facing agent driver may claim it. When another driver
//     holds a live lease the tick stands down: it records no cycle and
//     writes only the observed-holder heartbeat into this Worker's own
//     conductor_hosted_meta table.
//
// What a hosted cycle is, honestly: the control-plane cycle — lease
// arbitration, the cycle record, and the cursors — runs here, on
// Cloudflare, with no laptop involved. The session-facing sweep and
// dispatch judgment (session verdicts, nudges, launches) remains
// agent work riding on its session homes: OpenCode-server sessions
// are the exempt unit (Drew, 2026-11-29) and Actions exec is already
// hosted. An agent driver on any seat claims through this door and
// records its cycles here; its swept/dispatched/nudged counts land
// in the same conductor_cycles rows the cron writes. The laptop
// conductor programme becomes one fallback claimant among others
// when its scheduler is restored (#15123 family): it claims the
// same lease through this door and resumes from the same D1 state.
//
// Caller auth is the fleet-hosted tenancy style (src/auth.ts):
// service tokens keyed by SHA-256, scoped to named routes, FAILING
// CLOSED when unconfigured — with no caller table installed, every
// authenticated route answers 503 and nobody reads or writes a row.
import { authorizeCaller, callerTableState } from "./auth.ts";
import {
  D1ConductorStore,
  leaseHolder,
  leaseUntilIso,
  type ConductorStore,
  type CycleRow,
  type D1Binding,
} from "./store.ts";

export const SERVICE = "fleet-conductor-hosted";
export const DRIVER_READ_ROUTE = "driver:read";
export const DRIVER_WRITE_ROUTE = "driver:write";
export const CYCLES_READ_ROUTE = "cycles:read";
export const CYCLES_WRITE_ROUTE = "cycles:write";
/** The hosted driver's name in conductor_driver / conductor_cycles. */
export const HOSTED_DRIVER = "hosted";
/** The hosted cycle cadence in minutes; the cron expression in wrangler.toml matches it. */
export const CADENCE_MINUTES = 15;

const HOSTED_CYCLE_NOTES =
  "hosted control-plane cycle: lease held, cycle recorded on Cloudflare. Session sweep/dispatch " +
  "judgment remains agent work on its session homes (exempt unit); counts are recorded by the " +
  "agent driver that performs them, through POST /cycles.";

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

export async function handleCycles(env: Env, url: URL): Promise<Response> {
  const s = store(env);
  if (!s) return json({ error: "store binding DB is not configured" }, 503);
  const raw = Number(url.searchParams.get("limit") ?? "20");
  const limit = Number.isFinite(raw) ? Math.min(100, Math.max(1, Math.trunc(raw))) : 20;
  const cycles = await s.listCycles(limit);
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
  if (!s) return json({ error: "store binding DB is not configured" }, 503);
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
  if (!s) return json({ error: "store binding DB is not configured" }, 503);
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

export async function handleRecordCycle(env: Env, request: Request): Promise<Response> {
  const s = store(env);
  if (!s) return json({ error: "store binding DB is not configured" }, 503);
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
  const swept = bodyCount(body, "swept");
  const dispatched = bodyCount(body, "dispatched");
  const nudged = bodyCount(body, "nudged");
  if (swept === undefined || dispatched === undefined || nudged === undefined) {
    return json({ error: "swept/dispatched/nudged must be non-negative integers or null" }, 400);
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
  const cycle: CycleRow = {
    cycle_id: cycleId,
    driver,
    started_at: startedAt,
    finished_at: finishedAt,
    swept,
    dispatched,
    nudged,
    notes,
  };
  try {
    await s.insertCycle(cycle);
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

  if (path === "/driver" || path === "/driver/claim" || path === "/driver/release" || path === "/cycles") {
    const isClaim = path === "/driver/claim";
    const isRelease = path === "/driver/release";
    const isCycles = path === "/cycles";
    let route: string;
    if (isClaim || isRelease) {
      if (request.method !== "POST") return json({ error: "method not allowed" }, 405);
      route = DRIVER_WRITE_ROUTE;
    } else if (isCycles) {
      if (request.method === "GET") route = CYCLES_READ_ROUTE;
      else if (request.method === "POST") route = CYCLES_WRITE_ROUTE;
      else return json({ error: "method not allowed" }, 405);
    } else {
      if (request.method !== "GET") return json({ error: "method not allowed" }, 405);
      route = DRIVER_READ_ROUTE;
    }
    const denied = await gate(env, request, route);
    if (denied) return denied;
    try {
      if (isClaim) return await handleClaim(env, request);
      if (isRelease) return await handleRelease(env, request);
      if (isCycles)
        return request.method === "POST" ? await handleRecordCycle(env, request) : await handleCycles(env, url);
      return await handleDriver(env);
    } catch (e) {
      return json({ error: `store operation failed: ${String((e as Error)?.message ?? e).slice(0, 200)}` }, 502);
    }
  }

  return json({ error: "not found" }, 404);
}

/**
 * Cron Trigger handler: the hosted control-plane tick. Claims the
 * lease as "hosted" under the handover rule; on a held tick, records
 * one conductor_cycles row and the last_hosted_cycle cursor, writes
 * its heartbeat, then releases the lease. The lock covers this tick's
 * critical section, not the gap between ticks, so a session-facing
 * agent driver can claim it when needed. When another driver holds a
 * live lease, stands down — no cycle row, no claim — and writes only
 * the observed-holder heartbeat, exactly as the scaffold did.
 */
export async function handleScheduled(event: { cron: string }, env: Env): Promise<void> {
  const s = store(env);
  if (!s) throw new Error("store binding DB is not configured");
  const startedAt = new Date().toISOString();
  const claim = await s.claimLease(HOSTED_DRIVER, startedAt, leaseUntilIso(startedAt, CADENCE_MINUTES));
  if (!claim) {
    const row = await s.getDriver();
    const holder = leaseHolder(row, startedAt);
    await s.heartbeat(startedAt, event.cron, holder);
    console.log(JSON.stringify({ service: SERVICE, cycle: "stood-down", at: startedAt, cron: event.cron, holder }));
    return;
  }
  const cycleId = `hosted-${startedAt.replace(/[^0-9]/g, "").slice(0, 14)}`;
  const finishedAt = new Date().toISOString();
  await s.insertCycle({
    cycle_id: cycleId,
    driver: HOSTED_DRIVER,
    started_at: startedAt,
    finished_at: finishedAt,
    swept: null,
    dispatched: null,
    nudged: null,
    notes: HOSTED_CYCLE_NOTES,
  });
  await s.setCursor("last_hosted_cycle", cycleId, finishedAt);
  await s.heartbeat(finishedAt, event.cron, HOSTED_DRIVER);
  if (!(await s.releaseLease(HOSTED_DRIVER, finishedAt))) {
    throw new Error("hosted cycle completed but its lease could not be released");
  }
  console.log(
    JSON.stringify({ service: SERVICE, cycle: cycleId, at: startedAt, cron: event.cron, released: true }),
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
