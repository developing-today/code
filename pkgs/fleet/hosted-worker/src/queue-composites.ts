// Bounded Fleet Queue read/inspection composites + shared actions-exec QueueEnv
// builder (shared between POST /v1/queue/*, POST /v1/actions-exec/*, and
// fleet.queue.* / fleet.actions.exec.* MCP tools).
//
// Invariant: NEVER call store.allTasks() — every composite uses bounded queries
// (getTask, eventsForTask, listNotes, listLinks, getLedger, listTasksPage,
// healthSnapshot) to stay well within D1's 50 MB response cap (#14987).

import { AE_DEFAULT_JWKS_URI, buildExtensionAlertBody } from "./actions-exec.ts";
import type { AuthDeps } from "./auth.ts";
import { FailClosed } from "./errors.ts";
import { fetchJwksDefault } from "./jwt.ts";
import type { QueueEnv } from "./queue.ts";
import { NO_DEP_PROBE, type QueueStore } from "./queue-store.ts";
import { iso, type JsonObject } from "./queue-validate.ts";

const TERMINAL_STATUSES = new Set(["completed", "failed", "cancelled", "done", "merged", "closed"]);

export function buildQueueEnv(deps: AuthDeps, bindingId: string): QueueEnv {
  const nowEpoch = () => Math.floor((deps.now?.() ?? Date.now()) / 1000);
  const env: QueueEnv = {
    nowEpoch,
    depProbe: deps.queueDepProbe ?? NO_DEP_PROBE,
    bindingId,
  };
  if (deps.actionsExecStore) {
    env.actionsExec = {
      store: deps.actionsExecStore,
      env: {
        nowEpoch,
        jwksUri: deps.actionsExecJwksUri ?? AE_DEFAULT_JWKS_URI,
        jwksFetcher: fetchJwksDefault,
        applyKey: deps.actionsExecApplyKey ?? null,
      },
    };
  }
  return env;
}

export async function raiseActionsExecExtensionAlert(deps: AuthDeps, resp: JsonObject): Promise<void> {
  if (!deps.actionsExecAlerts) return;
  const body = buildExtensionAlertBody(resp);
  if (!body) return;
  try {
    await fetch(deps.actionsExecAlerts.url, {
      method: "POST",
      headers: {
        "content-type": "application/json",
        authorization: `Bearer ${deps.actionsExecAlerts.token}`,
      },
      body: JSON.stringify(body),
    });
  } catch {
    // Fire-and-forget telemetry for the human approval loop; never fail the verb.
  }
}

function parseTaskId(req: Record<string, unknown>, verb: string): number {
  const raw = req["task_id"] ?? req["id"];
  if (typeof raw !== "number" || !Number.isInteger(raw) || raw < 1) {
    throw new FailClosed(400, "invalid_args", `${verb}: task_id must be a positive integer`);
  }
  return raw;
}

function parseBoundedLimit(raw: unknown, defaultVal = 200, maxVal = 500): number {
  if (raw === undefined || raw === null) return defaultVal;
  if (typeof raw !== "number" || !Number.isInteger(raw) || raw < 1) {
    throw new FailClosed(400, "invalid_args", `limit must be a positive integer (1..${maxVal})`);
  }
  return Math.min(raw, maxVal);
}

export async function runQueueHistory(
  store: QueueStore,
  req: Record<string, unknown>,
): Promise<Record<string, unknown>> {
  const taskId = parseTaskId(req, "history");
  const task = await store.getTask(taskId);
  if (!task) {
    return { ok: false, exit: 5, error: `history: task ${taskId} does not exist` };
  }
  const [events, ledger, notes, links] = await Promise.all([
    store.eventsForTask(taskId),
    store.getLedger(taskId),
    store.listNotes(taskId, true),
    store.listLinks(taskId, true),
  ]);
  const limit = parseBoundedLimit(req["limit"], 500, 1000);
  return {
    ok: true,
    task_id: task.id,
    task: {
      id: task.id,
      queue: task.queue,
      title: task.title,
      status: task.status,
      priority: task.priority,
      worker_id: task.worker_id,
      lane_id: task.lane_id,
      platform: task.platform,
      attempts: task.attempts,
      max_attempts: task.max_attempts,
      claim_provider: task.claim_provider,
      claim_model: task.claim_model,
      claim_variant: task.claim_variant,
      created_at: task.created_at,
      updated_at: task.updated_at,
      completed_at: task.completed_at,
      resolution: task.resolution,
      resolved_at: task.resolved_at,
    },
    ledger,
    events: events.slice(-limit),
    event_count: events.length,
    notes,
    links,
  };
}

export async function runQueueVerifyDisposition(
  store: QueueStore,
  req: Record<string, unknown>,
): Promise<Record<string, unknown>> {
  const taskId = parseTaskId(req, "verify-disposition");
  const task = await store.getTask(taskId);
  if (!task) {
    return { ok: false, exit: 5, error: `verify-disposition: task ${taskId} does not exist` };
  }
  const terminal = TERMINAL_STATUSES.has(task.status);
  const hasResolution = typeof task.resolution === "string" && task.resolution.trim().length > 0;
  const hasResolvedAt = typeof task.resolved_at === "string" && task.resolved_at.trim().length > 0;
  const issues: string[] = [];
  if (!terminal) issues.push(`task status '${task.status}' is not terminal`);
  if (terminal && !hasResolution) issues.push("terminal task is missing resolution");
  if (terminal && !hasResolvedAt) issues.push("terminal task is missing resolved_at");
  const verified = terminal && hasResolution && hasResolvedAt;
  return {
    ok: true,
    task_id: task.id,
    status: task.status,
    terminal,
    verified,
    issues,
    disposition: {
      resolution: task.resolution,
      resolution_category: task.resolution_category,
      resolution_substatus: task.resolution_substatus,
      resolution_reason: task.resolution_reason,
      resolution_ref: task.resolution_ref,
      resolved_by: task.resolved_by,
      resolved_at: task.resolved_at,
      completed_at: task.completed_at,
    },
  };
}

export async function runQueueModels(
  store: QueueStore,
  deps: AuthDeps,
  req: Record<string, unknown>,
): Promise<Record<string, unknown>> {
  const queue = typeof req["queue"] === "string" && req["queue"].trim() ? req["queue"].trim() : undefined;
  const limit = parseBoundedLimit(req["limit"], 200, 500);
  const page = await store.listTasksPage({
    ...(queue ? { queue } : {}),
    order: "list",
    limit,
    offset: 0,
  });

  const buckets = new Map<
    string,
    {
      provider: string | null;
      model: string | null;
      variant: string | null;
      count: number;
      by_status: Record<string, number>;
    }
  >();

  for (const row of page.rows) {
    if (!row.claim_provider && !row.claim_model && !row.claim_variant) continue;
    const key = `${row.claim_provider ?? ""}|${row.claim_model ?? ""}|${row.claim_variant ?? ""}`;
    let bucket = buckets.get(key);
    if (!bucket) {
      bucket = {
        provider: row.claim_provider,
        model: row.claim_model,
        variant: row.claim_variant,
        count: 0,
        by_status: {},
      };
      buckets.set(key, bucket);
    }
    bucket.count += 1;
    bucket.by_status[row.status] = (bucket.by_status[row.status] ?? 0) + 1;
  }

  let ainventorySources: unknown[] | null = null;
  if (deps.ainventorySources) {
    try {
      ainventorySources = await deps.ainventorySources.listDriveWorkbooks();
    } catch {
      ainventorySources = null;
    }
  }

  const models = [...buckets.values()].sort(
    (a, b) => b.count - a.count || (a.model ?? "").localeCompare(b.model ?? ""),
  );

  return {
    ok: true,
    queue: queue ?? null,
    sampled_tasks: page.rows.length,
    total_tasks: page.total,
    models,
    ...(ainventorySources !== null ? { ainventory_sources: ainventorySources } : {}),
  };
}

export async function runQueueSurfaces(
  store: QueueStore,
  nowEpoch: () => number,
): Promise<Record<string, unknown>> {
  const now = nowEpoch();
  const since24Iso = iso(now - 86_400);
  const since7Iso = iso(now - 7 * 86_400);
  const snap = await store.healthSnapshot(null, since24Iso, since7Iso);

  const byQueue = new Map<
    string,
    {
      queue: string;
      total: number;
      statuses: Record<string, number>;
      at_cap_queued: number;
      oldest_queued_at: string | null;
      dep_blocked: number;
      parked_with_not_before: number;
      terminal_24h: number;
      terminal_7d: number;
    }
  >();

  const ensure = (queue: string) => {
    let entry = byQueue.get(queue);
    if (!entry) {
      entry = {
        queue,
        total: 0,
        statuses: {},
        at_cap_queued: 0,
        oldest_queued_at: null,
        dep_blocked: 0,
        parked_with_not_before: 0,
        terminal_24h: 0,
        terminal_7d: 0,
      };
      byQueue.set(queue, entry);
    }
    return entry;
  };

  for (const r of snap.statusCounts) {
    const e = ensure(r.queue);
    e.statuses[r.status] = (e.statuses[r.status] ?? 0) + r.count;
    e.total += r.count;
  }
  for (const r of snap.atCapQueued) ensure(r.queue).at_cap_queued = r.count;
  for (const r of snap.oldestQueuedAt) ensure(r.queue).oldest_queued_at = r.oldest;
  for (const r of snap.depBlocked) ensure(r.queue).dep_blocked = r.count;
  for (const r of snap.parkedNotBefore) ensure(r.queue).parked_with_not_before += 1;
  for (const r of snap.terminal24) ensure(r.queue).terminal_24h = r.count;
  for (const r of snap.terminal7) ensure(r.queue).terminal_7d = r.count;

  const surfaces = [...byQueue.values()].sort((a, b) => a.queue.localeCompare(b.queue));
  return {
    ok: true,
    count: surfaces.length,
    surfaces,
  };
}

export async function runQueuePlacementLoad(
  store: QueueStore,
  deps: AuthDeps,
  req: Record<string, unknown>,
): Promise<Record<string, unknown>> {
  const queue = typeof req["queue"] === "string" && req["queue"].trim() ? req["queue"].trim() : undefined;
  const limit = parseBoundedLimit(req["limit"], 200, 500);
  const [claimed, queued] = await Promise.all([
    store.listTasksPage({ status: "claimed", ...(queue ? { queue } : {}), order: "list", limit, offset: 0 }),
    store.listTasksPage({ status: "queued", ...(queue ? { queue } : {}), order: "list", limit, offset: 0 }),
  ]);

  const byLane: Record<string, number> = {};
  const byPlatform: Record<string, { claimed: number; queued: number }> = {};
  const byWorker: Record<string, number> = {};
  const byQueue: Record<string, { claimed: number; queued: number }> = {};

  const ensurePlat = (p: string) => (byPlatform[p] ??= { claimed: 0, queued: 0 });
  const ensureQ = (q: string) => (byQueue[q] ??= { claimed: 0, queued: 0 });

  for (const row of claimed.rows) {
    const lane = row.lane_id ?? "unassigned";
    byLane[lane] = (byLane[lane] ?? 0) + 1;
    const plat = row.platform ?? "unspecified";
    ensurePlat(plat).claimed += 1;
    const worker = row.worker_id ?? "unassigned";
    byWorker[worker] = (byWorker[worker] ?? 0) + 1;
    ensureQ(row.queue).claimed += 1;
  }

  for (const row of queued.rows) {
    const plat = row.platform ?? "unspecified";
    ensurePlat(plat).queued += 1;
    ensureQ(row.queue).queued += 1;
  }

  let hostsSummary: { hosts_total: number; hosts_online: number; pools_total: number; pools_enabled: number } | null =
    null;
  if (deps.hostsStore) {
    const [hosts, pools] = await Promise.all([deps.hostsStore.listHosts(), deps.hostsStore.listPools()]);
    hostsSummary = {
      hosts_total: hosts.length,
      hosts_online: hosts.filter((h) => h.enabled && h.status === "online").length,
      pools_total: pools.length,
      pools_enabled: pools.filter((p) => p.enabled).length,
    };
  }

  return {
    ok: true,
    queue: queue ?? null,
    claimed_sampled: claimed.rows.length,
    claimed_total: claimed.total,
    queued_sampled: queued.rows.length,
    queued_total: queued.total,
    by_lane: byLane,
    by_platform: byPlatform,
    by_worker: byWorker,
    by_queue: byQueue,
    ...(hostsSummary !== null ? { hosts_summary: hostsSummary } : {}),
  };
}
