// The holder ledger's backfill and sweep driver (#29536, slice 4; see
// the Decision of 2026-12-23T21-10-00Z in
// doc/2026-12-23T19-55-00Z_design_hosted_plaintext_blob_gc).
//
// The worker's scheduled handler calls `holderTick` once per cron
// tick. A tick does bounded work, so it fits the invocation's
// subrequest budget, and keeps its progress in TENANCY_DB's `meta`
// table under `blob_holder_backfill`:
//
//   1. sync: walk every central binding in binding_id order and call
//      its UserDO's internal holder sync (through the tenant Worker
//      script when the registry says that script is authoritative),
//      page by page. A binding that cannot be resolved or synced is a
//      failure. A full pass with no failures moves on; any failure
//      restarts the pass, so the ledger stays dry.
//   2. record: send the pass's epoch to every shard of every bound
//      jurisdiction (`recordBackfill`), a page of shards per tick.
//   3. done.
//
// Every tick also sweeps a rotating page of shards. The ledger refuses
// to delete unless promoted, and the driver promotes a shard only when
// BLOB_HOLDER_GC is "live" (the ledger itself still requires the
// recorded backfill and two dry sweeps since). The last sweep totals
// are kept under `blob_holder_report` for operators.

import { BLOB_HOLDER_PATH, HDR_BLOB_HOLDER } from "./blob-holder-do.ts";
import { TenancyRegistry, type TenancyDatabase } from "./tenancy-registry.ts";
import { HDR_TENANT_DATABASE_ID } from "./tenant-worker-binding.ts";
import { HDR_BINDING, HDR_JURISDICTION, HDR_ROUTED } from "./user-do.ts";
import {
  type BlobsEnv,
  type Jurisdiction,
  type ObjectNamespaceLike,
  SUPPORTED_JURISDICTIONS,
  type TenantWorkerNamespaceLike,
  blobHolderStub,
  parseJurisdiction,
  tenantWorkerStub,
} from "./routing.ts";

/** The UserDO stub for a binding in its central jurisdiction. The
 *  worker passes routing.userStub over its own namespace binding, so
 *  this module never touches the raw namespace (routing-boundary). */
export type UserStubFor = (bindingId: string, jurisdiction: Jurisdiction) => { fetch(req: Request): Promise<Response> };

/** D1's list read, which TenancyDatabase leaves out. */
interface ListStatement {
  bind(...values: Array<string | number | null>): ListStatement;
  all<T extends Record<string, unknown>>(): Promise<{ results?: T[] }>;
  first<T extends Record<string, unknown>>(): Promise<T | null>;
  run?(): Promise<unknown>;
}

export interface HolderDriverEnv extends BlobsEnv {
  TENANT_WORKERS?: TenantWorkerNamespaceLike;
  BLOB_HOLDERS?: ObjectNamespaceLike;
  TENANCY_DB?: TenancyDatabase;
  /** "live" lets the driver promote shards; anything else keeps them dry. */
  BLOB_HOLDER_GC?: string;
}

export interface HolderDriverLimits {
  /** Bindings read from the registry per tick. */
  bindings: number;
  /** UserDO sync calls per tick. */
  syncCalls: number;
  /** Shard calls (record, promote, sweep) per tick. */
  shardCalls: number;
}

export const DEFAULT_HOLDER_LIMITS: HolderDriverLimits = { bindings: 25, syncCalls: 50, shardCalls: 64 };
export const DEFAULT_HOLDER_CONCURRENCY = 8;

export interface HolderDriverState {
  v: 1;
  phase: "sync" | "record" | "done";
  /** Last binding fully synced in this pass. */
  after: string;
  failures: number;
  passes: number;
  epoch: string | null;
  /** Next shard index (jurisdiction-major) to record or sweep. */
  recordIndex: number;
  sweepIndex: number;
}

export interface HolderSweepReport {
  at: string;
  shards: number;
  marked: number;
  due: number;
  deleted: number;
  live: number;
  errors: number;
}

const STATE_NAME = "blob_holder_backfill";
const REPORT_NAME = "blob_holder_report";
const SHARDS_PER_JURISDICTION = 256;

function requirePositiveInt(name: string, value: number): number {
  if (!Number.isSafeInteger(value) || value < 1) {
    throw new RangeError(`${name} must be a positive safe integer (got ${String(value)})`);
  }
  return value;
}

function freshState(): HolderDriverState {
  return { v: 1, phase: "sync", after: "", failures: 0, passes: 0, epoch: null, recordIndex: 0, sweepIndex: 0 };
}

async function readMeta(db: TenancyDatabase, name: string): Promise<string | null> {
  const row = await db.prepare("SELECT value FROM meta WHERE name = ?").bind(name).first<{ value: string }>();
  return row === null ? null : String(row.value);
}

async function writeMeta(db: TenancyDatabase, name: string, value: string): Promise<void> {
  const stmt = db
    .prepare("INSERT INTO meta (name, value) VALUES (?, ?) ON CONFLICT(name) DO UPDATE SET value = excluded.value")
    .bind(name, value);
  if (typeof stmt.run !== "function") throw new Error("tenancy registry cannot write");
  await stmt.run();
}

function parseState(raw: string | null): HolderDriverState {
  if (raw === null) return freshState();
  try {
    const s = JSON.parse(raw) as HolderDriverState;
    if (s.v === 1 && ["sync", "record", "done"].includes(s.phase)) return s;
  } catch {
    // fall through
  }
  return freshState();
}

/** Jurisdictions whose blob bucket is bound in this worker. */
function boundJurisdictions(env: HolderDriverEnv): Jurisdiction[] {
  return SUPPORTED_JURISDICTIONS.filter((j) =>
    j === "us" ? env.BLOBS_US !== undefined : j === "eu" ? env.BLOBS_EU !== undefined : env.BLOBS_FEDRAMP !== undefined,
  );
}

function shardAt(jurisdictions: Jurisdiction[], index: number): { jurisdiction: Jurisdiction; shard: string } {
  const j = jurisdictions[Math.floor(index / SHARDS_PER_JURISDICTION)];
  const shard = (index % SHARDS_PER_JURISDICTION).toString(16).padStart(2, "0");
  return { jurisdiction: j, shard };
}

async function shardCall(
  env: HolderDriverEnv,
  jurisdiction: Jurisdiction,
  shard: string,
  route: string,
  body: unknown,
): Promise<Response> {
  return blobHolderStub(env.BLOB_HOLDERS as ObjectNamespaceLike, jurisdiction, shard).fetch(
    new Request(`https://hosted.internal${BLOB_HOLDER_PATH}${route}`, {
      method: "POST",
      headers: { "content-type": "application/json", [HDR_BLOB_HOLDER]: "1" },
      body: JSON.stringify(body),
    }),
  );
}

/** Sync one binding, page by page, within `budget` calls. Returns the
 *  calls spent and whether the binding finished; throws on failure. */
async function syncBinding(
  env: HolderDriverEnv,
  userStubFor: UserStubFor,
  bindingId: string,
  budget: number,
  registry: TenancyRegistry = new TenancyRegistry(env.TENANCY_DB),
): Promise<{ spent: number; done: boolean }> {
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
  let after = "";
  let spent = 0;
  while (spent < budget) {
    const headers = new Headers({ [HDR_BLOB_HOLDER]: "1" });
    headers.set(HDR_BINDING, bindingId);
    headers.set(HDR_JURISDICTION, jurisdiction);
    headers.set(HDR_ROUTED, "restricted");
    if (useTenantWorker) headers.set(HDR_TENANT_DATABASE_ID, databaseId as string);
    const query = after === "" ? "" : `?after=${after}`;
    const res = await stub.fetch(
      new Request(`https://hosted.internal/v1/blob-holders/sync${query}`, { method: "POST", headers }),
    );
    spent++;
    if (!res.ok) throw new Error(`holder sync answered ${res.status}`);
    const page = (await res.json()) as { next?: string | null };
    if (page.next === null || page.next === undefined) return { spent, done: true };
    after = page.next;
  }
  return { spent, done: false };
}

/** One cron tick of backfill and sweeps. Never throws for a single
 *  binding or shard; returns the state it saved. */
export async function holderTick(
  env: HolderDriverEnv,
  userStubFor: UserStubFor,
  opts: { now?: string; limits?: Partial<HolderDriverLimits>; concurrency?: number } = {},
): Promise<{ state: HolderDriverState; report: HolderSweepReport } | null> {
  if (env.BLOB_HOLDERS === undefined || env.TENANCY_DB === undefined) return null;
  const db = env.TENANCY_DB;
  const limits = { ...DEFAULT_HOLDER_LIMITS, ...opts.limits };
  const concurrency = requirePositiveInt("concurrency", opts.concurrency ?? DEFAULT_HOLDER_CONCURRENCY);
  const registry = new TenancyRegistry(db);
  const now = opts.now ?? new Date().toISOString();
  const jurisdictions = boundJurisdictions(env);
  const totalShards = jurisdictions.length * SHARDS_PER_JURISDICTION;
  const state = parseState(await readMeta(db, STATE_NAME));
  let shardBudget = limits.shardCalls;

  if (state.phase === "sync") {
    const rows =
      (
        await (
          db.prepare(
            "SELECT binding_id FROM binding WHERE binding_id > ? ORDER BY binding_id LIMIT ?",
          ) as unknown as ListStatement
        )
          .bind(state.after, limits.bindings)
          .all<{ binding_id: string }>()
      ).results ?? [];
    let syncBudget = limits.syncCalls;
    let finishedPage = true;
    for (const row of rows) {
      const bindingId = String(row.binding_id);
      if (syncBudget <= 0) {
        finishedPage = false;
        break;
      }
      try {
        const { spent, done } = await syncBinding(env, userStubFor, bindingId, syncBudget, registry);
        syncBudget -= spent;
        if (!done) {
          // Resume this binding next tick; sync is idempotent.
          finishedPage = false;
          break;
        }
      } catch {
        state.failures++;
        syncBudget--;
      }
      state.after = bindingId;
    }
    if (finishedPage && rows.length < limits.bindings) {
      if (state.failures === 0) {
        state.phase = "record";
        state.epoch = `pass-${state.passes + 1}-${now}`;
        state.recordIndex = 0;
      } else {
        state.passes++;
        state.failures = 0;
        state.after = "";
      }
    }
  }

  if (state.phase === "record" && state.epoch !== null) {
    const epoch = state.epoch;
    while (shardBudget > 0 && state.recordIndex < totalShards) {
      const waveSize = Math.min(concurrency, shardBudget, totalShards - state.recordIndex);
      const wave: Array<{ jurisdiction: Jurisdiction; shard: string }> = [];
      for (let i = 0; i < waveSize; i++) {
        wave.push(shardAt(jurisdictions, state.recordIndex + i));
      }
      shardBudget -= wave.length;
      const outcomes = await Promise.all(
        wave.map(async ({ jurisdiction, shard }) => {
          try {
            const res = await shardCall(env, jurisdiction, shard, "backfill", { epoch });
            return res.ok;
          } catch {
            return false;
          }
        }),
      );
      let halted = false;
      for (const ok of outcomes) {
        if (!ok) {
          halted = true;
          break;
        }
        state.recordIndex++;
      }
      if (halted) break;
    }
    if (state.recordIndex >= totalShards) state.phase = "done";
  }

  const report: HolderSweepReport = { at: now, shards: 0, marked: 0, due: 0, deleted: 0, live: 0, errors: 0 };
  const live = env.BLOB_HOLDER_GC === "live";
  const promoteEnabled = live && state.phase === "done";
  const callsPerShard = promoteEnabled ? 2 : 1;
  while (shardBudget > 0 && totalShards > 0 && report.shards < totalShards) {
    if (promoteEnabled && shardBudget === 1) {
      const { jurisdiction, shard } = shardAt(jurisdictions, state.sweepIndex % totalShards);
      state.sweepIndex = (state.sweepIndex + 1) % totalShards;
      report.shards++;
      shardBudget--;
      try {
        // 409 until the ledger's own gate is met; that is expected.
        await shardCall(env, jurisdiction, shard, "promote", {});
      } catch {
        report.errors++;
      }
      break;
    }
    const waveSize = Math.min(concurrency, Math.floor(shardBudget / callsPerShard), totalShards - report.shards);
    if (waveSize <= 0) break;
    const wave: Array<{ jurisdiction: Jurisdiction; shard: string }> = [];
    for (let i = 0; i < waveSize; i++) {
      wave.push(shardAt(jurisdictions, state.sweepIndex % totalShards));
      state.sweepIndex = (state.sweepIndex + 1) % totalShards;
      report.shards++;
    }
    shardBudget -= wave.length * callsPerShard;
    const outcomes = await Promise.all(
      wave.map(async ({ jurisdiction, shard }) => {
        try {
          if (promoteEnabled) {
            // 409 until the ledger's own gate is met; that is expected.
            await shardCall(env, jurisdiction, shard, "promote", {});
          }
          const res = await shardCall(env, jurisdiction, shard, "sweep", {});
          if (!res.ok) return { ok: false as const };
          const s = (await res.json()) as { mode: string; marked: number; due: number; deleted: string[] };
          return { ok: true as const, s };
        } catch {
          return { ok: false as const };
        }
      }),
    );
    for (const outcome of outcomes) {
      if (!outcome.ok) {
        report.errors++;
        continue;
      }
      report.marked += outcome.s.marked;
      report.due += outcome.s.due;
      report.deleted += outcome.s.deleted.length;
      if (outcome.s.mode === "live") report.live++;
    }
  }

  await writeMeta(db, STATE_NAME, JSON.stringify(state));
  await writeMeta(db, REPORT_NAME, JSON.stringify(report));
  return { state, report };
}
