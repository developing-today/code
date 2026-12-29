// The daily metering rollup (#23109, the meter_rollup half of #3811).
//
// The central account row has carried a `meter_rollup` column since
// the tenancy baseline ("latest daily rollup, content-free"), and
// nothing wrote it. Each cron tick, `meterTick` walks a page of active
// bindings in binding_id order, asks each one's UserDO for its
// content-free usage through the internal `/v1/meter/rollup` route
// (through the tenant Worker script when the registry says that script
// is authoritative), and writes the JSON to the binding's account row.
// One pass a UTC day: the cursor and the day live in TENANCY_DB's
// `meta` table under `meter_rollup_driver`.
//
// Content-free means counts and byte totals only: no key names, blob
// hashes, event ids or bodies. The rollup is what an operator (or a
// later billing step, #2046) reads without opening a tenant.

import { TenancyRegistry, type TenancyDatabase } from "./tenancy-registry.ts";
import { HDR_TENANT_DATABASE_ID } from "./tenant-worker-binding.ts";
import { HDR_BINDING, HDR_JURISDICTION, HDR_ROUTED } from "./user-do.ts";
import { type Jurisdiction, type TenantWorkerNamespaceLike, parseJurisdiction, tenantWorkerStub } from "./routing.ts";
import { WFP_READINESS_NAME, dailyRequestDelta, parsePreviousRollup, wfpReadiness } from "./wfp-readiness.ts";

/** Set only by the worker's own rollup calls; the front door strips it. */
export const HDR_METER_ROLLUP = "x-meter-rollup";
export const METER_ROLLUP_PATH = "/v1/meter/rollup";
export const METER_DRIVER_NAME = "meter_rollup_driver";
export const DEFAULT_METER_BINDINGS_PER_PAGE = 50;
export const DEFAULT_METER_BINDINGS_PER_TICK = 200;
export const DEFAULT_METER_CONCURRENCY = 8;

export type UserStubFor = (bindingId: string, jurisdiction: Jurisdiction) => { fetch(req: Request): Promise<Response> };

/** The content-free rollup one binding reports. */
export interface MeterRollup {
  v: 1;
  day: string;
  binding_id: string;
  requests: number;
  storage_bytes: number;
  kv_count: number;
  kv_bytes: number;
  blob_count: number;
  blob_bytes: number;
  bridge_bytes: number;
  log_head: number;
  budget_step: string;
}

export interface MeterDriverEnv {
  TENANCY_DB?: TenancyDatabase;
  TENANT_WORKERS?: TenantWorkerNamespaceLike;
}

/** Read-only operator view of today's metering rollup driver progress. */
export interface MeterDriverStatus extends DriverState {
  processed: number;
  failureRate: number;
}

/** Fleet-wide content-free aggregate across a collection of daily rollups. */
export interface MeterRollupFleetSummary {
  bindingCount: number;
  totalRequests: number;
  totalStorageBytes: number;
  totalKvCount: number;
  totalKvBytes: number;
  totalBlobCount: number;
  totalBlobBytes: number;
  totalBridgeBytes: number;
  maxStorageBytes: number;
  maxRequests: number;
  budgetStepCounts: Record<string, number>;
  days: string[];
}

export interface DriverState {
  v: 1;
  day: string;
  after: string;
  done: boolean;
  written: number;
  failures: number;
  /** Today's tally for the Workers for Platforms readiness record
   * (#30203): bindings whose requests rose since their last rollup,
   * bindings with no earlier rollup, and their requests a day. */
  active: number;
  first_seen: number;
  daily_requests: number;
  /** Where this day's pass began (#31790). A pass that did not finish
   * by the end of its day hands its cursor to the next day, which
   * starts there, runs to the end of the bindings, wraps to the start
   * and stops where it began; so a binding late in the order is still
   * reached when one day's ticks cannot cover every binding. */
  start: string;
  /** True once the pass has wrapped past the last binding. */
  wrapped: boolean;
}

type DriverState = MeterDriverState;

export interface MeterDriverSummary {
  day: string;
  processed: number;
  written: number;
  failures: number;
  failureRate: number;
  done: boolean;
  cursor: string;
}

export interface MeterRollupAggregate {
  bindings: number;
  requests: number;
  storage_bytes: number;
  kv_count: number;
  kv_bytes: number;
  blob_count: number;
  blob_bytes: number;
  bridge_bytes: number;
  max_log_head: number;
  budget_steps: Record<string, number>;
}

/** Alias exported for operators and cron callers typing `meterTick` results. */
export type MeterDriverState = DriverState;

/** Aggregated content-free metering totals across a set of binding rollups. */
export interface MeterRollupSummary {
  bindings: number;
  requests: number;
  storage_bytes: number;
  kv_count: number;
  kv_bytes: number;
  blob_count: number;
  blob_bytes: number;
  bridge_bytes: number;
  max_log_head: number;
  budget_steps: Record<string, number>;
}

/** Alias exported for operators and cron callers typing `meterTick` results. */
export type MeterDriverState = DriverState;

/** Aggregated content-free metering totals across a set of binding rollups. */
export interface MeterRollupSummary {
  bindings: number;
  requests: number;
  storage_bytes: number;
  kv_count: number;
  kv_bytes: number;
  blob_count: number;
  blob_bytes: number;
  bridge_bytes: number;
  max_log_head: number;
  budget_steps: Record<string, number>;
}

interface ListStatement {
  bind(...values: Array<string | number | null>): ListStatement;
  all<T extends Record<string, unknown>>(): Promise<{ results?: T[] }>;
  run?(): Promise<unknown>;
}

const fresh = (day: string, start = ""): DriverState => ({
  v: 1,
  day,
  after: start,
  done: false,
  written: 0,
  failures: 0,
  active: 0,
  first_seen: 0,
  daily_requests: 0,
  start,
  wrapped: false,
});

const tallyField = (value: unknown): number | null =>
  value === undefined ? 0 : typeof value === "number" && Number.isFinite(value) && value >= 0 ? value : null;

async function readState(db: TenancyDatabase, day: string): Promise<DriverState> {
  const row = await db
    .prepare("SELECT value FROM meta WHERE name = ?")
    .bind(METER_DRIVER_NAME)
    .first<{ value: string }>();
  if (row === null) return fresh(day);
  try {
    const s = JSON.parse(String(row.value)) as DriverState;
    // An earlier day's pass that stopped part way: today's starts at
    // its cursor, so the bindings it never reached come first.
    if (
      s.v === 1 &&
      typeof s.day === "string" &&
      s.day < day &&
      s.done === false &&
      typeof s.after === "string" &&
      s.after !== ""
    ) {
      return fresh(day, s.after);
    }
    if (
      s.v === 1 &&
      s.day === day &&
      typeof s.after === "string" &&
      typeof s.done === "boolean" &&
      typeof s.written === "number" &&
      Number.isSafeInteger(s.written) &&
      s.written >= 0 &&
      typeof s.failures === "number" &&
      Number.isSafeInteger(s.failures) &&
      s.failures >= 0
    ) {
      // A state saved before the readiness tally carries none: count
      // from zero for the rest of the day's pass.
      const active = tallyField(s.active);
      const firstSeen = tallyField(s.first_seen);
      const daily = tallyField(s.daily_requests);
      // A state saved before the carried cursor began at the start.
      const start = s.start === undefined ? "" : typeof s.start === "string" ? s.start : null;
      const wrapped = s.wrapped === undefined ? false : typeof s.wrapped === "boolean" ? s.wrapped : null;
      if (active !== null && firstSeen !== null && daily !== null && start !== null && wrapped !== null) {
        return { ...s, active, first_seen: firstSeen, daily_requests: daily, start, wrapped };
      }
    }
  } catch {
    // a malformed state restarts today's pass
  }
  return fresh(day);
}

async function writeMeta(db: TenancyDatabase, name: string, value: unknown): Promise<void> {
  const stmt = db
    .prepare("INSERT INTO meta (name, value) VALUES (?, ?) ON CONFLICT(name) DO UPDATE SET value = excluded.value")
    .bind(name, JSON.stringify(value)) as unknown as ListStatement;
  if (typeof stmt.run !== "function") throw new Error("tenancy registry cannot write");
  await stmt.run();
}

async function writeState(db: TenancyDatabase, state: DriverState): Promise<void> {
  await writeMeta(db, METER_DRIVER_NAME, state);
}

function requirePositiveInt(name: string, value: number): number {
  if (!Number.isSafeInteger(value) || value < 1) {
    throw new RangeError(`${name} must be a positive safe integer (got ${String(value)})`);
  }
  return value;
}

/** Read one binding's rollup from its UserDO. Throws on any failure. */
export async function readBindingRollup(
  env: MeterDriverEnv,
  userStubFor: UserStubFor,
  bindingId: string,
  day: string,
  registry: TenancyRegistry = new TenancyRegistry(env.TENANCY_DB),
): Promise<MeterRollup> {
  const binding = await registry.binding(bindingId);
  if (binding === null || binding.tenantJurisdiction === null || binding.tenantJurisdiction === undefined) {
    throw new Error("binding has no central tenant jurisdiction");
  }
  const jurisdiction = parseJurisdiction(binding.tenantJurisdiction);
  const databaseId = binding.tenantDatabaseId ?? null;
  const activation = binding.tenantWorkerActivation ?? null;
  const useTenantWorker =
    databaseId !== null && activation !== null && activation.databaseId === databaseId.toLowerCase();
  const stub = useTenantWorker
    ? tenantWorkerStub(env.TENANT_WORKERS, databaseId as string)
    : userStubFor(bindingId, jurisdiction);
  const headers = new Headers({ [HDR_METER_ROLLUP]: "1" });
  headers.set(HDR_BINDING, bindingId);
  headers.set(HDR_JURISDICTION, jurisdiction);
  headers.set(HDR_ROUTED, "restricted");
  if (useTenantWorker) headers.set(HDR_TENANT_DATABASE_ID, databaseId as string);
  const res = await stub.fetch(new Request(`https://hosted.internal${METER_ROLLUP_PATH}`, { headers }));
  if (!res.ok) throw new Error(`meter rollup answered ${res.status}`);
  const rawBody: unknown = await res.json();
  if (rawBody === null || typeof rawBody !== "object" || Array.isArray(rawBody)) {
    throw new Error("meter rollup answered malformed body");
  }
  const body = rawBody as Omit<MeterRollup, "v" | "day" | "binding_id">;
  const n = (v: unknown) => (typeof v === "number" && Number.isFinite(v) && v >= 0 ? v : 0);
  return {
    v: 1,
    day,
    binding_id: bindingId,
    requests: n(body.requests),
    storage_bytes: n(body.storage_bytes),
    kv_count: n(body.kv_count),
    kv_bytes: n(body.kv_bytes),
    blob_count: n(body.blob_count),
    blob_bytes: n(body.blob_bytes),
    bridge_bytes: n(body.bridge_bytes),
    log_head: n(body.log_head),
    budget_step: typeof body.budget_step === "string" ? body.budget_step : "normal",
  };
}

/** One cron tick: roll up today's remaining active bindings, a page
 * at a time, up to `maxBindings` (each costs one registry read, one
 * object call and one row write). Never throws for one binding;
 * returns the saved state, or null when no tenancy registry is bound.
 * At the default, each tick covers 200 bindings and the worker's two
 * crons give 28 ticks a day, so a pass covers about 5,600 bindings a
 * day. Past that, a pass carries into the next day (#31790), so each
 * binding is still rolled up in turn, less often than daily. */
export async function meterTick(
  env: MeterDriverEnv,
  userStubFor: UserStubFor,
  opts: { now?: Date; bindings?: number; maxBindings?: number; concurrency?: number } = {},
): Promise<DriverState | null> {
  const db = env.TENANCY_DB;
  if (db === undefined) return null;
  const day = (opts.now ?? new Date()).toISOString().slice(0, 10);
  const page = requirePositiveInt("bindings", opts.bindings ?? DEFAULT_METER_BINDINGS_PER_PAGE);
  let budget = requirePositiveInt("maxBindings", opts.maxBindings ?? DEFAULT_METER_BINDINGS_PER_TICK);
  const concurrency = requirePositiveInt("concurrency", opts.concurrency ?? DEFAULT_METER_CONCURRENCY);
  const registry = new TenancyRegistry(db);
  const state = await readState(db, day);
  const wasDone = state.done;
  while (!state.done && budget > 0) {
    const limit = Math.min(page, budget);
    const rows =
      (
        await (
          db.prepare(
            // The account's last rollup comes with the page, so the
            // readiness tally compares without a read per binding.
            `SELECT b.binding_id AS binding_id, b.account_id AS account_id, a.meter_rollup AS previous
               FROM binding b LEFT JOIN account a ON a.account_id = b.account_id
              WHERE b.binding_id > ? AND (? = '' OR b.binding_id <= ?)
                AND b.status = 'active' ORDER BY b.binding_id LIMIT ?`,
          ) as unknown as ListStatement
        )
          // After wrapping, the pass stops at the binding it began after.
          .bind(state.after, state.wrapped ? state.start : "", state.wrapped ? state.start : "", limit)
          .all<{ binding_id: string; account_id?: string | null; previous?: string | null }>()
      ).results ?? [];
    const outcomes = new Array<{ bindingId: string; ok: boolean; daily?: number | null }>(rows.length);
    let cursor = 0;
    const workerCount = Math.min(concurrency, rows.length);
    await Promise.all(
      Array.from({ length: workerCount }, async () => {
        while (true) {
          const index = cursor++;
          if (index >= rows.length) break;
          const row = rows[index];
          const bindingId = String(row.binding_id);
          const accountId = row.account_id !== undefined && row.account_id !== null ? String(row.account_id) : null;
          try {
            const rollup = await readBindingRollup(env, userStubFor, bindingId, day, registry);
            const stmt =
              accountId !== null
                ? (
                    db.prepare("UPDATE account SET meter_rollup = ? WHERE account_id = ?") as unknown as ListStatement
                  ).bind(JSON.stringify(rollup), accountId)
                : (
                    db.prepare(
                      "UPDATE account SET meter_rollup = ? WHERE account_id = (SELECT account_id FROM binding WHERE binding_id = ?)",
                    ) as unknown as ListStatement
                  ).bind(JSON.stringify(rollup), bindingId);
            if (typeof stmt.run !== "function") throw new Error("tenancy registry cannot write");
            await stmt.run();
            const daily = dailyRequestDelta(parsePreviousRollup(row.previous), day, rollup.requests);
            outcomes[index] = { bindingId, ok: true, daily };
          } catch {
            // A binding that cannot report keeps yesterday's rollup; the
            // failure count tells an operator how many were missed today.
            outcomes[index] = { bindingId, ok: false };
          }
        }
      }),
    );
    for (const outcome of outcomes) {
      if (outcome.ok) {
        state.written++;
        if (outcome.daily === null || outcome.daily === undefined) state.first_seen++;
        else if (outcome.daily > 0) {
          state.active++;
          state.daily_requests += outcome.daily;
        }
      } else state.failures++;
      state.after = outcome.bindingId;
    }
    budget -= rows.length;
    if (rows.length < limit) {
      if (!state.wrapped && state.start !== "") {
        // The end of the bindings: go round to the first ones, which a
        // pass begun part way has not reached today.
        state.wrapped = true;
        state.after = "";
      } else {
        state.done = true;
      }
    }
  }
  await writeState(db, state);
  // The day's pass is complete: record what Workers for Platforms
  // would cost at this traffic (#30203). A failure here leaves the
  // rollups written; tomorrow's pass writes the record again.
  if (state.done && !wasDone) {
    try {
      await writeMeta(
        db,
        WFP_READINESS_NAME,
        wfpReadiness(day, {
          tenants: state.written,
          active: state.active,
          firstSeen: state.first_seen,
          dailyRequests: state.daily_requests,
        }),
      );
    } catch (e) {
      console.error("wfp readiness write failed", e instanceof Error ? e.message : String(e));
    }
  }
  return state;
}

/** Read-only operator view of today's metering rollup driver progress without
 * mutating state. Returns null when no tenancy registry is bound. */
export async function readMeterDriverState(
  env: MeterDriverEnv,
  now: Date = new Date(),
): Promise<MeterDriverStatus | null> {
  const db = env.TENANCY_DB;
  if (db === undefined) return null;
  const day = now.toISOString().slice(0, 10);
  const state = await readState(db, day);
  const processed = state.written + state.failures;
  return {
    ...state,
    processed,
    failureRate: processed === 0 ? 0 : state.failures / processed,
  };
}

/** Pure, zero-I/O fleet rollup aggregator over content-free MeterRollup records. */
export function summarizeMeterRollups(rollups: readonly MeterRollup[]): MeterRollupFleetSummary {
  let totalRequests = 0;
  let totalStorageBytes = 0;
  let totalKvCount = 0;
  let totalKvBytes = 0;
  let totalBlobCount = 0;
  let totalBlobBytes = 0;
  let totalBridgeBytes = 0;
  let maxStorageBytes = 0;
  let maxRequests = 0;
  const budgetStepCounts: Record<string, number> = {};
  const daySet = new Set<string>();

  for (const r of rollups) {
    totalRequests += r.requests;
    totalStorageBytes += r.storage_bytes;
    totalKvCount += r.kv_count;
    totalKvBytes += r.kv_bytes;
    totalBlobCount += r.blob_count;
    totalBlobBytes += r.blob_bytes;
    totalBridgeBytes += r.bridge_bytes;
    if (r.storage_bytes > maxStorageBytes) maxStorageBytes = r.storage_bytes;
    if (r.requests > maxRequests) maxRequests = r.requests;
    const step = r.budget_step || "normal";
    budgetStepCounts[step] = (budgetStepCounts[step] ?? 0) + 1;
    if (r.day) daySet.add(r.day);
  }

  return {
    bindingCount: rollups.length,
    totalRequests,
    totalStorageBytes,
    totalKvCount,
    totalKvBytes,
    totalBlobCount,
    totalBlobBytes,
    totalBridgeBytes,
    maxStorageBytes,
    maxRequests,
    budgetStepCounts,
    days: Array.from(daySet).sort(),
  };
}
