#!/usr/bin/env bun
/**
 * cloudflare-quota-export — Cloudflare live collector, delivered as the
 * quota-gatherer's file-export adapter for developing-today/code#1048
 * (epic #1047; cadence per #1151: the gatherer's 15-minute tick, NOT a
 * standalone hourly job).
 *
 * Runs ON Drew's laptop under Bun (Node's fetch/https egress times out
 * on this laptop — observed 2026-10-29; Bun and curl connect fine).
 * The day-to-day API token is fetched by the wrapper
 * (cloudflare-quota-export.sh) from Bitwarden Secrets Manager by NAME
 * (`cloudflare.api-token-day-to-day`) into this process's environment
 * only — the value never lands in a file, log, or payload.
 *
 * Every run writes the export document atomically to
 *   <out-dir>/latest.json     (default ~/atlas/cloudflare-export/)
 * and appends the same document to <out-dir>/history.jsonl.
 *
 * Success document (the file-export format the #1151 gatherer uses;
 * source label fixed as "file-export/cloudflare"):
 *   { service: "cloudflare", source: "file-export/cloudflare",
 *     status: "ok", measuredAt: <ISO>, cycleStart: <ISO>,
 *     accountId: "...", billing: {...},
 *     metrics: [ { id, used, unit, source } ] }
 * Metric ids match the aggregator's saas-extract cloudflare card, so
 * the aggregator can prefer these live values over tracker prose.
 * When a UTC day's Workers AI neurons exceed the alert threshold
 * (#2287), the document also carries an `alerts` array (present only
 * when firing) which the aggregator surfaces on the card's sourceNote.
 *
 * Billing: the subscriptions/billing endpoints return 403 with the
 * day-to-day token (probed live 2026-10-29, #1048) — the issue's own
 * sanctioned fallback settles billing as invoice-only, recorded in the
 * document's `billing` block with the probe evidence. Creating a new
 * token is Drew's account action and out of scope here.
 *
 * Failure documents carry status + attemptedAt + detail and NO
 * metrics/values — a failed tick can never be mistaken for a reading:
 *   no-token       CLOUDFLARE_API_TOKEN not in the environment. Exit 2.
 *   token-scope    the API answered 401/403 — the token lacks the
 *                  analytics scopes; `missingScopes` names them. Exit 3.
 *   unparseable    an endpoint answered an unrecognised shape. Exit 6.
 *   fetch-failed   network/other error. Exit 7.
 */
import fs from "node:fs";
import { appendFile, mkdir, rename, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

export const SOURCE = "file-export/cloudflare";
/**
 * Per-request deadline for Cloudflare API calls. The systemd unit
 * (cloudflare-quota-export.service) kills the exporter at
 * TimeoutStartSec=120, and Bun's default fetch idle timeout is five
 * minutes - without an explicit bound, a stalled request is killed
 * together with the process before main() can write its failure
 * document, leaving a stale latest.json inside the aggregator's
 * freshness window. 30s leaves room for the run's sequential calls
 * plus the failure write.
 */
export const API_REQUEST_TIMEOUT_MS = 30_000;
export const API_BASE = "https://api.cloudflare.com/client/v4";
/**
 * Workers AI neurons/day alert (#2287). The per-day-average
 * workers-ai-neurons metric dilutes a single-day burn across the whole
 * cycle (the Oct 24–25 2026 burn: 4.11M neurons, ~$45, invisible for
 * days), so the exporter also runs a grouped per-day/per-model
 * aiInference query and fires an alert for any UTC day whose total
 * exceeds the threshold. The limit sizes for cycle-days × models
 * (31 days × every model id in the catalogue, with headroom); a result
 * at the limit is flagged as a lower bound, never silently truncated —
 * the r2-storage discipline.
 */
export const AI_NEURONS_DAY_GROUP_LIMIT = 10000;
/** Default alert threshold: 5× the 10k free daily neurons allowance. */
export const AI_NEURONS_DAY_ALERT_THRESHOLD_DEFAULT = 50000;

/** Threshold from the environment: CLOUDFLARE_AI_NEURONS_DAY_ALERT_THRESHOLD,
 * retunable without a code change. Unset, empty, non-numeric, negative, or
 * zero values fall back to the default — a typo must never silently disable
 * (or zero) the alert, so the accepted range is strictly positive. A hex or
 * fractional spelling that denotes a positive number (`0x10`, `0.5`) is
 * accepted as that number, not silently reinterpreted. */
export function aiNeuronsDayAlertThreshold(env = process.env) {
  const raw = env?.CLOUDFLARE_AI_NEURONS_DAY_ALERT_THRESHOLD;
  if (raw == null || String(raw).trim() === "") return AI_NEURONS_DAY_ALERT_THRESHOLD_DEFAULT;
  const n = Number(raw);
  return Number.isFinite(n) && n > 0 ? n : AI_NEURONS_DAY_ALERT_THRESHOLD_DEFAULT;
}
/** The analytics scopes the day-to-day token needs for this collector. */
export const ANALYTICS_SCOPES = [
  "Account Analytics Read (GraphQL analytics: workersInvocationsAdaptive, kvOperationsAdaptiveGroups, d1AnalyticsAdaptiveGroups, queueMessageOperationsAdaptiveGroups, r2OperationsAdaptiveGroups, r2StorageAdaptiveGroups, aiInferenceAdaptiveGroups)",
  "Workers Scripts Read / KV Storage Read / D1 Read / Queues Read / R2 Read (REST inventory + bucket enumeration)",
];

export class ExportError extends Error {
  constructor(status, exitCode, detail, extra = {}) {
    super(detail);
    this.status = status;
    this.exitCode = exitCode;
    this.extra = extra;
  }
}

const round2 = (n) => Math.round(n * 100) / 100;

/** Start of the current cycle: calendar month, UTC. The paid monthly
 * reset is the subscription date, which is unknown (quota-view Part
 * (b)); calendar-month UTC is the documented approximation and the
 * document carries cycleStart so consumers can see the basis. */
export function cycleStartUtc(now = new Date()) {
  return new Date(Date.UTC(now.getUTCFullYear(), now.getUTCMonth(), 1));
}

const PLAIN_DECIMAL = /^[0-9]+(?:\.[0-9]+)?$/;
const DECIMAL_COUNT = /^[0-9]+$/;

const num = (v, field, { integerString = false } = {}) => {
  const validString = typeof v === "string" &&
    (integerString ? DECIMAL_COUNT.test(v) : PLAIN_DECIMAL.test(v));
  const n = typeof v === "number" ? v : validString ? Number(v) : NaN;
  if (!Number.isFinite(n) || n < 0) {
    throw new ExportError("unparseable", 6, `graphql: field ${field} not a finite non-negative number`);
  }
  return n;
};

/** R2 operation classification per Cloudflare's published pricing
 * classes. Deletes and aborts are free (neither class). An action type
 * in neither list is reported via `unclassified` — never guessed. */
export const R2_CLASS_A = new Set([
  "ListBuckets", "ListObjects", "ListMultipartUploads", "ListParts",
  "CreateBucket", "PutBucket", "PutObject", "CopyObject",
  "CreateMultipartUpload", "CompleteMultipartUpload", "UploadPart",
  "UploadPartCopy", "PutBucketEncryption", "PutBucketCors",
  "LifecycleStorageTierTransition",
  "PutBucketLifecycleConfiguration", "PutBucketLock",
]);
export const R2_CLASS_B = new Set([
  "HeadBucket", "HeadObject", "GetObject", "GetBucketLocation",
  "UsageSummary", "GetBucketEncryption", "GetBucketCors",
  "GetBucketLifecycleConfiguration", "GetBucketVersioning",
  "GetBucketLock",
]);
export const R2_FREE = new Set([
  "DeleteObject", "DeleteBucket", "AbortMultipartUpload",
  "DeleteBucketEncryption", "DeleteBucketCors",
  "DeleteBucketLifecycleConfiguration",
]);

/** Response statuses Cloudflare does not bill for R2 (pricing FAQ:
 * HTTP 401 and authentication/permission-related HTTP 403 are excluded
 * from billing). R2 403s are authorization failures, so both codes are
 * dropped here; every other failure (404, 409, 5xx, ...) stays counted,
 * because those remain billable. Groups without a responseStatusCode
 * dimension (older payloads) are counted as before. */
export const R2_NONBILLABLE_STATUSES = new Set([401, 403]);

export function classifyR2(groups) {
  // Fail closed: a missing/null groups field is shape drift, not "zero
  // operations". Only a present, empty array means no R2 requests.
  if (!Array.isArray(groups)) {
    throw new ExportError("unparseable", 6, "graphql: r2OperationsAdaptiveGroups missing");
  }
  let classA = 0;
  let classB = 0;
  let nonbillable = 0;
  const unclassified = [];
  for (const g of groups) {
    const action = g?.dimensions?.actionType;
    const requests = num(g?.sum?.requests, `r2.${String(action)}.requests`, { integerString: true });
    const status = g?.dimensions?.responseStatusCode;
    if (status != null && R2_NONBILLABLE_STATUSES.has(Number(status))) {
      nonbillable += requests;
      continue;
    }
    if (R2_CLASS_A.has(action)) classA += requests;
    else if (R2_CLASS_B.has(action)) classB += requests;
    else if (R2_FREE.has(action)) continue;
    else unclassified.push(action);
  }
  // Saturation (#6880): a result at the query limit may exclude
  // further operation groups, so both class totals are lower bounds;
  // the r2-storage discipline, applied to the operations dataset.
  const saturated = groups.length >= R2_OPERATIONS_GROUP_LIMIT;
  return { classA, classB, unclassified, nonbillable, saturated };
}

/** Fold KV action types onto the card's two metrics: reads, and
 * writes/deletes/lists combined (the card's own grouping). */
export function foldKv(groups) {
  // Same fail-closed rule as firstSum/classifyR2: a missing KV groups
  // field must not be published as a successful zero reading.
  if (!Array.isArray(groups)) {
    throw new ExportError("unparseable", 6, "graphql: kvOperationsAdaptiveGroups missing");
  }
  let reads = 0;
  let writes = 0;
  for (const g of groups) {
    const requests = num(g?.sum?.requests, `kv.${String(g?.dimensions?.actionType)}.requests`, { integerString: true });
    if (g?.dimensions?.actionType === "read") reads += requests;
    else writes += requests; // write, delete, list — and any future write-side action
  }
  return { reads, writes };
}

const firstSum = (groups, field, label, { integerString = true } = {}) => {
  if (!Array.isArray(groups)) {
    throw new ExportError("unparseable", 6, `graphql: ${label} groups missing`);
  }
  let total = 0;
  for (const g of groups) total += num(g?.sum?.[field], `${label}.${field}`, { integerString });
  return total;
};

const AI_DAY_DATE = /^[0-9]{4}-[0-9]{2}-[0-9]{2}$/;

/** Fold the grouped per-day/per-model aiInference rows into threshold
 * alerts (#2287). Dimension field names verified against the live
 * GraphQL schema at implementation time (2026-11-01): `date` and
 * `modelId` are the aiInferenceAdaptiveGroups dimensions (`modelName`
 * and `model` are unknown fields). Fail-closed like the rest of the
 * parser: a missing groups field or a drifted dimension is shape
 * drift, not zero usage. Returns the alerts (only days whose total
 * strictly exceeds the threshold) plus whether the grouped result hit
 * the query limit — in which case day totals are lower bounds and the
 * alerts say so. */
export function aiNeuronsDayAlerts(groups, threshold) {
  if (!Array.isArray(groups)) {
    throw new ExportError("unparseable", 6, "graphql: aiInferenceAdaptiveGroupsByDay groups missing");
  }
  const byDay = new Map();
  for (const g of groups) {
    const date = g?.dimensions?.date;
    const model = g?.dimensions?.modelId;
    if (typeof date !== "string" || !AI_DAY_DATE.test(date)) {
      throw new ExportError("unparseable", 6, `graphql: ai dimensions.date not a YYYY-MM-DD date: ${String(date)}`);
    }
    if (typeof model !== "string" || model === "") {
      throw new ExportError("unparseable", 6, "graphql: ai dimensions.modelId missing");
    }
    const neurons = num(g?.sum?.totalNeurons, `ai.${date}.${model}.totalNeurons`, { integerString: false });
    let day = byDay.get(date);
    if (!day) {
      day = { total: 0, models: new Map() };
      byDay.set(date, day);
    }
    day.total += neurons;
    day.models.set(model, (day.models.get(model) ?? 0) + neurons);
  }
  const saturated = groups.length >= AI_NEURONS_DAY_GROUP_LIMIT;
  const alerts = [];
  for (const date of [...byDay.keys()].sort()) {
    const day = byDay.get(date);
    if (day.total <= threshold) continue;
    const topModels = [...day.models.entries()]
      .map(([model, neurons]) => ({ model, neurons: Math.round(neurons) }))
      .sort((a, b) => b.neurons - a.neurons)
      .slice(0, 3);
    alerts.push({
      kind: "workers-ai-neurons-day",
      date,
      totalNeurons: Math.round(day.total),
      threshold,
      topModels,
      ...(saturated ? { lowerBound: true } : {}),
    });
  }
  return { alerts, saturated };
}

/** Parse one combined GraphQL analytics payload into export metrics.
 * Fail-closed: any recognised-shape violation throws; GraphQL-level
 * errors are handled by the caller (they arrive out-of-band). */
export function parseGraphqlUsage(
  account,
  { now = new Date(), cycleStart, aiThreshold = AI_NEURONS_DAY_ALERT_THRESHOLD_DEFAULT } = {},
) {
  const src = "cloudflare-graphql-analytics";
  const metrics = [];
  const push = (id, used, unit, extra = {}) =>
    metrics.push({ id, used, unit, source: src, ...extra });

  // Saturation discipline (#6880): every grouped dataset in
  // GRAPHQL_QUERY carries an explicit limit; a result AT the limit
  // may be truncated, so the affected metrics are flagged
  // lowerBound — the r2-storage pattern below, applied to all of
  // them. (The *Saturated locals are computed only after the
  // fail-closed readers have validated the groups are arrays.)
  const workers = account?.workersInvocationsAdaptive;
  const workersRequests = firstSum(workers, "requests", "workers");
  const workersCpuMs = Math.round(firstSum(workers, "cpuTimeUs", "workers") / 1000);
  const workersSaturated = workers.length >= WORKERS_GROUP_LIMIT;
  push("workers-requests", workersRequests, "count", {
    ...(workersSaturated ? { lowerBound: true } : {}),
  });
  push("workers-cpu-ms", workersCpuMs, "ms", {
    ...(workersSaturated ? { lowerBound: true } : {}),
  });

  const kvGroups = account?.kvOperationsAdaptiveGroups;
  const kv = foldKv(kvGroups);
  const kvSaturated = kvGroups.length >= KV_GROUP_LIMIT;
  push("kv-reads", kv.reads, "count", {
    ...(kvSaturated ? { lowerBound: true } : {}),
  });
  push("kv-writes", kv.writes, "count", {
    ...(kvSaturated ? { lowerBound: true } : {}),
  });

  const d1Groups = account?.d1AnalyticsAdaptiveGroups;
  const d1Saturated = Array.isArray(d1Groups) && d1Groups.length >= D1_GROUP_LIMIT;
  push("d1-rows-read", firstSum(d1Groups, "rowsRead", "d1"), "rows", {
    ...(d1Saturated ? { lowerBound: true } : {}),
  });
  push("d1-rows-written", firstSum(d1Groups, "rowsWritten", "d1"), "rows", {
    ...(d1Saturated ? { lowerBound: true } : {}),
  });

  const queueGroups = account?.queueMessageOperationsAdaptiveGroups;
  const queuesSaturated = Array.isArray(queueGroups) && queueGroups.length >= QUEUES_GROUP_LIMIT;
  push("queues-ops", firstSum(queueGroups, "billableOperations", "queues"), "ops", {
    ...(queuesSaturated ? { lowerBound: true } : {}),
  });

  const r2 = classifyR2(account?.r2OperationsAdaptiveGroups);
  push("r2-class-a", r2.classA, "ops", {
    ...(r2.saturated ? { lowerBound: true } : {}),
  });
  push("r2-class-b", r2.classB, "ops", {
    ...(r2.saturated ? { lowerBound: true } : {}),
  });

  const storageGroups = account?.r2StorageAdaptiveGroups;
  if (!Array.isArray(storageGroups)) {
    throw new ExportError("unparseable", 6, "graphql: r2StorageAdaptiveGroups missing");
  }
  // An empty array is legitimate: the storage dataset holds one
  // observation per bucket, so an account with no bucket observations
  // reports zero storage - it must not fail the whole export and
  // discard the other services' readings.
  // payloadSize is per bucket: each group is one bucket's peak over the
  // window, so the account total is the SUM of the per-bucket peaks —
  // an account-wide max would report the largest single bucket only.
  let payloadBytes = 0;
  for (const g of storageGroups) {
    payloadBytes += num(g?.max?.payloadSize, "r2storage.payloadSize");
  }
  const saturated = storageGroups.length >= R2_STORAGE_GROUP_LIMIT;
  push("r2-storage", round2(payloadBytes / 1e9), "gb", {
    // Explicit marker (not just prose) so consumers can qualify derived
    // percentages as "at least N%" instead of understating them.
    ...(saturated ? { lowerBound: true } : {}),
    detail:
      (storageGroups.length === 0
        ? "no R2 bucket storage observations in the cycle window (r2StorageAdaptiveGroups empty); reporting zero "
        : "") +
      `sum of per-bucket max payloadSize ${payloadBytes} bytes across ${storageGroups.length} bucket group(s) in the cycle window (r2StorageAdaptiveGroups)` +
      (saturated
        ? ` — group count hit the ${R2_STORAGE_GROUP_LIMIT} query limit, so buckets beyond it are excluded and this total is a LOWER BOUND`
        : ""),
  });

  // Neurons are a fractional measurement (fixture total 4114515.31), not a request count: plain-decimal strings stay valid here.
  const aiGroups = account?.aiInferenceAdaptiveGroups;
  const neuronsTotal = firstSum(aiGroups, "totalNeurons", "ai", { integerString: false });
  const aiSaturated = aiGroups.length >= AI_NEURONS_GROUP_LIMIT;
  const daysElapsed = Math.max(1, (now - cycleStart) / 86_400_000);
  push("workers-ai-neurons", Math.round(neuronsTotal / daysElapsed), "neurons", {
    ...(aiSaturated ? { lowerBound: true } : {}),
    detail:
      `per-day average over the cycle to date; cycle total ${Math.round(neuronsTotal)} neurons` +
      (aiSaturated
        ? ` — group count hit the ${AI_NEURONS_GROUP_LIMIT} query limit, so the cycle total (and this average) is a LOWER BOUND`
        : ""),
  });

  // The average above stays for card compatibility; the per-day alert
  // (#2287) is computed from the grouped query so a one-day burn is
  // not diluted by the cycle length.
  const aiNeurons = aiNeuronsDayAlerts(account?.aiInferenceAdaptiveGroupsByDay, aiThreshold);

  return { metrics, r2Unclassified: r2.unclassified, aiNeurons };
}

/** Classify the billing probe pair (billing/profile + subscriptions).
 * Both 403 (the known day-to-day-token result) settles invoice-only —
 * the issue's sanctioned fallback. A 200 means billing became readable
 * and the document says so instead of assuming. */
export function classifyBilling(probes) {
  const list = probes.map((p) => ({ endpoint: p.endpoint, status: p.status }));
  if (list.every((p) => p.status === 403)) {
    return {
      status: "invoice-only",
      probes: list,
      detail:
        "subscriptions/billing endpoints returned 403 with the day-to-day token (probed 2026-10-29 for #1048); billed state is the monthly invoice only — the metrics in this document are not-yet-billed current-cycle consumption",
    };
  }
  if (list.every((p) => p.status === 200)) {
    return { status: "readable", probes: list, detail: "billing endpoints answered 200" };
  }
  return {
    status: "unknown",
    probes: list,
    detail: "billing probes disagreed or errored; treating billed state as unknown, not invoice-only",
  };
}

export function successDocument({ measuredAt, cycleStart, accountId, billing, parsed, r2Buckets, r2BucketsDetail }) {
  return {
    service: "cloudflare",
    source: SOURCE,
    status: "ok",
    measuredAt,
    cycleStart: cycleStart.toISOString(),
    accountId,
    billing,
    r2Buckets,
    // Present ONLY when enumeration failed: the list is explicitly
    // unknown, never a silent [] or a truncated page (#2574).
    ...(r2BucketsDetail ? { r2BucketsDetail } : {}),
    ...(parsed.r2Unclassified?.length ? { r2UnclassifiedActions: parsed.r2Unclassified } : {}),
    // #2287: the alerts array is present ONLY when a day is firing, so
    // consumers can key on its presence; saturation of the grouped
    // query is flagged on the document even when no day crossed.
    ...(parsed.aiNeurons?.alerts?.length ? { alerts: parsed.aiNeurons.alerts } : {}),
    ...(parsed.aiNeurons?.saturated ? { aiNeuronsByDaySaturated: true } : {}),
    metrics: parsed.metrics,
  };
}

export function failureDocument({ attemptedAt, status, detail, extra = {} }) {
  return {
    service: "cloudflare",
    source: SOURCE,
    status,
    measuredAt: null,
    attemptedAt,
    detail,
    ...extra,
  };
}

// ---------- live API (only used by the main run) ----------

async function apiJson(path, token, init = {}) {
  let res;
  try {
    res = await fetch(`${API_BASE}${path}`, {
      ...init,
      signal: AbortSignal.timeout(API_REQUEST_TIMEOUT_MS),
      headers: { Authorization: `Bearer ${token}`, "Content-Type": "application/json" },
    });
  } catch (e) {
    throw new ExportError("fetch-failed", 7, `${path}: ${e.message}`);
  }
  let body = null;
  try {
    body = await res.json();
  } catch {
    /* status-only handling below */
  }
  return { status: res.status, body };
}

function scopeError(what, status) {
  return new ExportError(
    "token-scope",
    3,
    `${what}: HTTP ${status} — the day-to-day token lacks a scope this collector needs`,
    { missingScopes: ANALYTICS_SCOPES },
  );
}

// One group per bucket: the group limit must cover every bucket on the
// account or the storage total silently drops the rest. 10000 is the
// GraphQL Analytics API's maximum limit; parseGraphqlUsage flags the
// total as a lower bound if a result ever saturates it.
export const R2_STORAGE_GROUP_LIMIT = 10000;

// The remaining GRAPHQL_QUERY group limits (#6880). Each dataset's
// parser flags its metrics lowerBound when a result reaches its
// limit — the same discipline as r2-storage above — so no at-limit
// sum is ever published as an exact reading. Keep these in step with
// the `limit:` arguments in GRAPHQL_QUERY below.
export const WORKERS_GROUP_LIMIT = 100;
export const KV_GROUP_LIMIT = 100;
export const D1_GROUP_LIMIT = 100;
export const QUEUES_GROUP_LIMIT = 100;
export const R2_OPERATIONS_GROUP_LIMIT = 1000;
export const AI_NEURONS_GROUP_LIMIT = 100;

const GRAPHQL_QUERY = `query($a: string!, $s: Time!, $e: Time!) {
  viewer {
    accounts(filter: { accountTag: $a }) {
      workersInvocationsAdaptive(limit: 100, filter: { datetime_geq: $s, datetime_leq: $e }) { sum { requests cpuTimeUs } }
      kvOperationsAdaptiveGroups(limit: 100, filter: { datetime_geq: $s, datetime_leq: $e }) { dimensions { actionType } sum { requests } }
      d1AnalyticsAdaptiveGroups(limit: 100, filter: { datetime_geq: $s, datetime_leq: $e }) { sum { rowsRead rowsWritten } }
      queueMessageOperationsAdaptiveGroups(limit: 100, filter: { datetime_geq: $s, datetime_leq: $e }) { sum { billableOperations } }
      r2OperationsAdaptiveGroups(limit: 1000, filter: { datetime_geq: $s, datetime_leq: $e }) { dimensions { actionType responseStatusCode } sum { requests } }
      r2StorageAdaptiveGroups(limit: 10000, filter: { datetime_geq: $s, datetime_leq: $e }) { dimensions { bucketName } max { payloadSize } }
      aiInferenceAdaptiveGroups(limit: 100, filter: { datetime_geq: $s, datetime_leq: $e }) { sum { totalNeurons } }
      aiInferenceAdaptiveGroupsByDay: aiInferenceAdaptiveGroups(limit: 10000, filter: { datetime_geq: $s, datetime_leq: $e }) { dimensions { date modelId } sum { totalNeurons } }
    }
  }
}`;

export async function run({ token, accountId, now = new Date() } = {}) {
  if (!token) {
    throw new ExportError(
      "no-token",
      2,
      "CLOUDFLARE_API_TOKEN is not set — run via cloudflare-quota-export.sh, which fetches the Bitwarden secret named cloudflare.api-token-day-to-day into the environment",
    );
  }
  let acct = accountId ?? process.env.CLOUDFLARE_ACCOUNT_ID ?? null;
  if (!acct) {
    // Ask for two so a multi-account token is visible: picking result[0]
    // silently would export an arbitrary account's usage.
    const accounts = await apiJson("/accounts?per_page=2", token);
    if (accounts.status === 401 || accounts.status === 403) throw scopeError("GET /accounts", accounts.status);
    const visible = accounts.body?.result;
    if (!Array.isArray(visible)) {
      throw new ExportError("unparseable", 6, "GET /accounts: result is not a list");
    }
    if (visible.length !== 1) {
      throw new ExportError(
        "unparseable",
        6,
        `GET /accounts: token sees ${visible.length} account(s); set CLOUDFLARE_ACCOUNT_ID to choose one`,
      );
    }
    acct = visible[0]?.id;
    if (!acct) throw new ExportError("unparseable", 6, "GET /accounts: no account in result");
  }

  // Billing probe first: its result is documentation, never a blocker
  // for the usage metrics (invoice-only is a settled state, #1048).
  const probePaths = [`/accounts/${acct}/billing/profile`, `/accounts/${acct}/subscriptions`];
  const probes = [];
  for (const p of probePaths) {
    // Billing is informational and nonblocking (#1048): a transport
    // failure on an optional probe records billing as unknown
    // (status 0) and usage collection continues — it must not abort
    // run() and replace all usage metrics with a failure document.
    try {
      const r = await apiJson(p, token);
      probes.push({ endpoint: p.replace(acct, "{account}"), status: r.status });
    } catch {
      probes.push({ endpoint: p.replace(acct, "{account}"), status: 0 });
    }
  }
  const billing = classifyBilling(probes);

  // R2 bucket enumeration directly (names only) — the storage figure
  // itself comes from the analytics dataset, not the tracker prose.
  // Enumeration is informational beside the independent GraphQL total:
  // when it is unavailable or cannot be proven complete it is encoded
  // as explicitly unknown (null + r2BucketsDetail), never published as
  // an empty or partial list (#2574).
  const { buckets: r2Buckets, detail: r2BucketsDetail } = await listR2Buckets(acct, token);

  const start = cycleStartUtc(now);
  const gql = await apiJson("/graphql", token, {
    method: "POST",
    body: JSON.stringify({
      query: GRAPHQL_QUERY,
      variables: { a: acct, s: start.toISOString(), e: now.toISOString() },
    }),
  });
  if (gql.status === 401 || gql.status === 403) throw scopeError("POST /graphql", gql.status);
  if (gql.status !== 200) throw new ExportError("fetch-failed", 7, `POST /graphql: HTTP ${gql.status}`);
  // GraphQL errors: an array of {message: string} is the documented shape,
  // and a single object with a string message is the same shape unwrapped -
  // normalise it to the array so it classifies identically (#2608). Any
  // other drift (errors as a string, null/non-object entries, a missing or
  // non-string message) is a shape this parser does not know: fail closed
  // as unparseable instead of throwing a bare TypeError that main() would
  // misclassify as fetch-failed, or silently ignoring the error.
  const rawErrors = gql.body?.errors ?? [];
  const gqlErrors = Array.isArray(rawErrors) ? rawErrors : [rawErrors];
  for (const e of gqlErrors) {
    if (!e || typeof e !== "object" || typeof e.message !== "string") {
      throw new ExportError(
        "unparseable",
        6,
        "POST /graphql: malformed errors shape (expected an array of {message: string})",
      );
    }
  }
  if (gqlErrors.length) {
    const msg = gqlErrors.map((e) => e.message.split("\n")[0]).join(" ; ");
    if (/auth|permission|scope/i.test(msg)) throw scopeError("POST /graphql", 403);
    throw new ExportError("unparseable", 6, `POST /graphql: ${msg}`);
  }
  const account = gql.body?.data?.viewer?.accounts?.[0];
  if (!account) throw new ExportError("unparseable", 6, "POST /graphql: no account node in data");
  const parsed = parseGraphqlUsage(account, { now, cycleStart: start, aiThreshold: aiNeuronsDayAlertThreshold() });
  return successDocument({
    measuredAt: now.toISOString(),
    cycleStart: start,
    accountId: acct,
    billing,
    parsed,
    r2Buckets,
    r2BucketsDetail,
  });
}

// R2 bucket enumeration with honest pagination (#2574). Returns
// { buckets, detail }: buckets is the complete name list, or null when
// enumeration is unavailable or cannot be proven complete — with detail
// saying which page failed and why. 401/403 still throw scopeError (the
// token-scope contract); every other failure degrades to unknown while
// the GraphQL metrics continue, because the list is informational
// beside the independent storage total.
const R2_BUCKETS_PER_PAGE = 100;

// #26322: pagination must not trust the server-supplied total_pages
// without bound — a huge, lying, or ever-increasing total_pages would
// otherwise keep this recurring export fetching (and hammering the
// Cloudflare API) indefinitely. 100 pages at 100 buckets per page is
// 10,000 buckets, far beyond any plausible account; needing more pages
// than that degrades enumeration to unknown instead of looping.
export const R2_BUCKETS_MAX_PAGES = 100;

export async function listR2Buckets(acct, token) {
  const names = [];
  let page = 1;
  for (;;) {
    if (page > R2_BUCKETS_MAX_PAGES) {
      return {
        buckets: null,
        detail: `GET r2/buckets: pagination exceeded ${R2_BUCKETS_MAX_PAGES} pages without reaching the reported total_pages — enumeration unknown, GraphQL storage total unaffected`,
      };
    }
    const res = await apiJson(`/accounts/${acct}/r2/buckets?per_page=${R2_BUCKETS_PER_PAGE}&page=${page}`, token);
    if (res.status === 401 || res.status === 403) throw scopeError("GET r2/buckets", res.status);
    if (res.status !== 200) {
      return {
        buckets: null,
        detail: `GET r2/buckets page ${page}: HTTP ${res.status} — enumeration unavailable, GraphQL storage total unaffected`,
      };
    }
    const list = res.body?.result?.buckets;
    if (!Array.isArray(list)) {
      return {
        buckets: null,
        detail: `GET r2/buckets page ${page}: result.buckets missing or malformed — enumeration unknown`,
      };
    }
    for (let i = 0; i < list.length; i += 1) {
      const b = list[i];
      // #26322: a nameless entry must degrade enumeration to unknown,
      // like a malformed result.buckets — silently dropping it would
      // publish a partial list as complete, the #2574 failure mode.
      if (typeof b?.name !== "string" || !b.name) {
        return {
          buckets: null,
          detail: `GET r2/buckets page ${page}: bucket entry ${i} has a missing, empty, or non-string name — enumeration unknown`,
        };
      }
      names.push(b.name);
    }
    const totalPages = res.body?.result_info?.total_pages;
    if (Number.isInteger(totalPages) && totalPages >= 1) {
      if (page >= totalPages) return { buckets: names, detail: null };
      page += 1;
      continue;
    }
    // No usable pagination metadata: a short page proves nothing more
    // follows, but a full page may hide further buckets — report unknown
    // rather than a possibly truncated list.
    if (list.length < R2_BUCKETS_PER_PAGE) return { buckets: names, detail: null };
    return {
      buckets: null,
      detail: `GET r2/buckets page ${page}: full page with no result_info.total_pages — list may be truncated, enumeration unknown`,
    };
  }
}

async function writeOutputs(outDir, doc) {
  await mkdir(outDir, { recursive: true });
  const latest = join(outDir, "latest.json");
  const tmp = join(outDir, `.latest.json.tmp-${process.pid}`);
  await writeFile(tmp, `${JSON.stringify(doc, null, 2)}\n`, "utf8");
  await rename(tmp, latest);
  await appendFile(join(outDir, "history.jsonl"), `${JSON.stringify(doc)}\n`, "utf8");
}

/** Strict single-pass argv parsing (#3469). Every value-taking flag must be
 * followed by a value token that is not itself a flag: a flag token (or
 * nothing) where a value belongs is a usage error naming the flag, raised
 * before any directory is created or any API call is made. The parse is
 * single-pass — each value token is consumed once — so a flag token can
 * never double as both a value and a flag. Unknown flags and bare
 * positionals are usage errors too: silently ignoring them is what used
 * to redirect output into a directory named after a flag. Throws
 * ExportError("usage", 2); main() turns it into stderr + exit 2. */
const VALUE_FLAGS = new Set(["--out-dir", "--account-id"]);

function usageError(message) {
  throw new ExportError("usage", 2, message);
}

/** HOME for the default --out-dir, per the #5762 home-resolution contract
 * (#8220): an unset or empty HOME is a usage error (nothing is written),
 * never os.homedir's silent passwd fallback; a set HOME is unchanged. */
function requireHome() {
  const home = process.env.HOME;
  if (home === undefined || home.trim() === "") {
    usageError(
      `HOME is ${home === undefined ? "unset" : "empty"}, so the default --out-dir cannot be derived; ` +
        "set HOME or pass --out-dir (home-resolution contract #5762: no passwd fallback)",
    );
  }
  return home;
}

export function parseArgs(argv) {
  const values = {};
  for (let i = 0; i < argv.length; i++) {
    const token = argv[i];
    if (!VALUE_FLAGS.has(token)) {
      if (token.startsWith("--")) usageError(`unknown flag ${JSON.stringify(token)}`);
      else usageError(`unexpected argument ${JSON.stringify(token)} (this exporter takes only --flag value pairs)`);
    }
    const value = argv[i + 1];
    if (typeof value !== "string" || value === "" || value.startsWith("--")) {
      usageError(
        `${token} requires a value that is not another flag (got ${value === undefined ? "nothing" : JSON.stringify(value)})`,
      );
    }
    if (Object.hasOwn(values, token)) {
      usageError(`${token} was passed more than once; pass it once with the value to use`);
    }
    values[token] = value;
    i++; // consume the value: no token is read twice
  }
  return {
    outDir: values["--out-dir"] ?? join(requireHome(), "atlas", "cloudflare-export"),
    accountId: values["--account-id"],
  };
}

async function main() {
  let options;
  try {
    options = parseArgs(process.argv.slice(2));
  } catch (error) {
    if (error instanceof ExportError && error.status === "usage") {
      console.error(`cloudflare-quota-export: ${error.message}; refusing to run, no output written`);
      process.exit(2);
    }
    throw error;
  }
  const outDir = options.outDir;
  try {
    const doc = await run({
      token: process.env.CLOUDFLARE_API_TOKEN,
      accountId: options.accountId,
    });
    await writeOutputs(outDir, doc);
    console.log(JSON.stringify({ status: doc.status, measuredAt: doc.measuredAt, metrics: doc.metrics.length, outDir }));
  } catch (e) {
    const err =
      e instanceof ExportError ? e : new ExportError("fetch-failed", 7, `unexpected: ${e.message ?? String(e)}`);
    const doc = failureDocument({
      attemptedAt: new Date().toISOString(),
      status: err.status,
      detail: err.message,
      extra: err.extra,
    });
    try {
      await writeOutputs(outDir, doc);
    } catch (writeErr) {
      console.error(`cloudflare-quota-export: could not write outputs: ${writeErr.message}`);
    }
    console.error(`cloudflare-quota-export: ${err.status}: ${err.message}`);
    process.exit(err.exitCode);
  }
}

const isMain = (() => {
  try {
    if (!process.argv[1]) return false;
    return fs.realpathSync(process.argv[1]) === fs.realpathSync(fileURLToPath(import.meta.url));
  } catch {
    return false;
  }
})();
if (isMain) {
  await main();
}
