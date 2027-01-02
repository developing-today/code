// Read coalescing for the known scan-shaped polling queries (#36376).
//
// Measured 2027-01-01/02 via D1 query analytics, a handful of
// read-only statements accounted for most rows read through this
// gateway: full-table aggregates over `tasks` (26.7k rows per poll),
// the aggregator's whole-table `agg_usage_snapshots` read (21.3k
// rows, ~10s cadence across isolates), the github-ci mirror's
// per-webhook pragma_table_info schema probe (290 rows, ~60k calls
// in 35h), and the ainventory sheet json_each expansion. None of
// these need fresher-than-TTL data: they feed dashboards, health
// counts, and schema-ensure checks whose own clients already cache
// or tolerate seconds of staleness.
//
// This module caches ONLY an explicit allowlist of those shapes,
// keyed by (database, normalized SQL, arguments with ISO timestamps
// bucketed to the TTL window so a poller's `now` argument does not
// defeat the cache). Everything else — claim picks, point reads,
// every write — bypasses the cache untouched. Storage is the Cache
// API (shared across isolates in a colo; smart placement keeps this
// Worker near its ENAM databases) with an in-isolate Map fallback,
// plus in-flight coalescing so a burst of identical polls runs one
// D1 query.
//
// Staleness bound is the rule's TTL. A write through the gateway
// does not invalidate: the allowlisted readers are aggregates and
// snapshots, and writes to those tables land far more often than
// the TTLs below, so invalidation would defeat the cache entirely.

const RULES = [
  {
    // github-ci mirror schema-ensure probe, sent on every webhook.
    name: "mirror-schema-probe",
    ttlSeconds: 60,
    match: (sql) => sql.includes("pragma_table_info(") && sql.includes("github_mirror"),
  },
  {
    // Aggregator dashboard/history read: whole table, ordered.
    // TTL 120s (was 30s): the deployed aggregator still sends the
    // whole-table shape (incremental refresh merged in #37273, not
    // yet deployed to the laptop), and at 30s it still executed
    // 730x/3h for 15.5M rows read (2027-01-02 13:39Z). A 2-minute
    // dashboard staleness bound quarters that until the deploy lands.
    name: "agg-usage-snapshots-all",
    ttlSeconds: 120,
    match: (sql) =>
      /^select .* from (public\.)?agg_usage_snapshots order by ts asc;?$/.test(sql),
  },
  {
    // Queue health: per-queue/status counts over all of tasks.
    name: "tasks-queue-status-counts",
    ttlSeconds: 15,
    match: (sql) => sql.includes("from tasks group by queue, status"),
  },
  {
    // Idle-claim aggregate: queued/parked-due counts over all tasks.
    name: "tasks-status-aggregate",
    ttlSeconds: 15,
    match: (sql) =>
      sql.startsWith("select coalesce(sum(case when status") && sql.includes("from tasks"),
  },
  {
    // Capacity aggregate paired with the idle-claim counts.
    name: "tasks-budget-aggregate",
    ttlSeconds: 15,
    match: (sql) =>
      sql.startsWith("select count(*) as n, max(coalesce(required_budget_minutes") &&
      sql.includes("from tasks"),
  },
  {
    // Coordinator claim state/age sample: reads every placement_claims
    // row (6.5k, ~99.7% terminal) to bucket counts client-side, polled
    // ~every 15s (466 calls/2h, 3.0M rows read/2h on 2027-01-02).
    // Statistics only — no claim decision reads it — so 60s staleness
    // is safe and cuts ~3/4 of those rows.
    name: "placement-claim-age-sample",
    ttlSeconds: 60,
    match: (sql) =>
      /^select state, created_at from (public\.)?placement_claims limit \?;?$/.test(sql),
  },
  {
    // AI-inventory sheet numeric-cell validation (json_each expansion,
    // or the json_extract union that replaced it).
    name: "ainventory-sheet-cells",
    ttlSeconds: 60,
    match: (sql) =>
      sql.includes("ainventory_sheet_rows") &&
      (sql.includes("json_each") || sql.includes("as cell from ainventory_sheet_rows")),
  },
  // Measured 2027-01-02 13:39Z (d1QueriesAdaptiveGroups, 1-3h):
  {
    // Confirmed Actions placements list: 415 calls/3h, ~2,941
    // rows/call despite the (state,kind) index (ORDER BY updated_at
    // is not in it). 15s bound.
    name: "placement-claims-confirmed-actions",
    ttlSeconds: 15,
    match: (sql) =>
      sql.includes("from placement_claims where state = 'confirmed'") &&
      sql.includes("kind = 'github-actions'"),
  },
  {
    // events kind counter: 124 calls/3h, ~11,583 rows/call.
    name: "events-kind-count",
    ttlSeconds: 15,
    match: (sql) =>
      /^select count\(\*\) from events where kind = \? and id > \?;?$/.test(sql),
  },
  {
    // Reprioritize-sync outbox poll: 2,712 calls/h, almost all
    // empty; the broker idle backoff (#37271) is merged but the
    // deployed broker predates it. 15s bound delays a pending
    // reprioritize by at most the TTL.
    name: "reprioritize-sync-outbox-poll",
    ttlSeconds: 15,
    match: (sql) =>
      sql.includes("from reprioritize_sync_outbox where state = 'pending'"),
  },
  {
    // Decision-set definitions by id: 1,963 calls/h, ~1 row/call.
    // Definitions change on operator action, not per poll; 30s.
    name: "decision-set-definitions",
    ttlSeconds: 30,
    match: (sql) =>
      sql.includes("from decision_set_definitions where set_id = ?"),
  },
  {
    // Artifact existence by hash (nix-cache): 14,685 calls/h,
    // almost all misses (0 rows read). Negative answers cache too;
    // 15s bounds the upload-then-query staleness window.
    name: "artifacts-by-hash",
    ttlSeconds: 15,
    match: (sql) => /^select \* from artifacts where hash = \?;?$/.test(sql),
  },
];

export function normalizeSql(sql) {
  return sql.replace(/\s+/g, " ").trim().toLowerCase();
}

/** The cache rule for a statement, or null when it must not cache. */
export function cacheRuleFor(sql) {
  if (typeof sql !== "string") return null;
  const normalized = normalizeSql(sql);
  if (!normalized.startsWith("select")) return null;
  return RULES.find((rule) => rule.match(normalized)) ?? null;
}

const ISO_TS = /^\d{4}-\d{2}-\d{2}[t ]\d{2}:\d{2}:\d{2}(\.\d+)?(z|[+-]\d{2}:?\d{2})?$/i;

/**
 * Arguments as they enter the cache key. ISO timestamps are bucketed
 * to the TTL window: pollers bind `now`, and an exact key would miss
 * on every poll while the answer only changes at TTL granularity.
 */
export function bucketArgs(args, ttlSeconds) {
  return (args ?? []).map((arg) => {
    if (typeof arg === "string" && ISO_TS.test(arg)) {
      const ms = Date.parse(arg);
      if (Number.isFinite(ms)) return `ts:${Math.floor(ms / (ttlSeconds * 1000))}`;
    }
    if (arg instanceof Uint8Array) return `blob:${[...arg].join(",")}`;
    return arg;
  });
}

async function sha256Hex(text) {
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text));
  return [...new Uint8Array(digest)].map((b) => b.toString(16).padStart(2, "0")).join("");
}

export async function cacheKey(dbName, sql, args, rule) {
  const material = JSON.stringify([
    dbName,
    rule.name,
    normalizeSql(sql),
    bucketArgs(args, rule.ttlSeconds),
  ]);
  return `https://d1-gateway.cache/${await sha256Hex(material)}`;
}

// In-isolate fallback + in-flight coalescing. The Cache API is the
// shared store in production; the Map keeps tests and non-Worker
// runtimes correct (just less shared).
const memory = new Map();
const inFlight = new Map();
const MEMORY_MAX = 256;

function memoryGet(key) {
  const hit = memory.get(key);
  if (!hit) return null;
  if (hit.expires <= Date.now()) {
    memory.delete(key);
    return null;
  }
  return hit.value;
}

function memoryPut(key, value, ttlSeconds) {
  if (memory.size >= MEMORY_MAX) memory.delete(memory.keys().next().value);
  memory.set(key, { value, expires: Date.now() + ttlSeconds * 1000 });
}

async function storeGet(key) {
  const fromMemory = memoryGet(key);
  if (fromMemory !== null) return fromMemory;
  try {
    const cache = globalThis.caches?.default;
    if (!cache) return null;
    const res = await cache.match(key);
    if (!res) return null;
    const value = await res.json();
    return value;
  } catch {
    return null; // cache is an optimization; never fail a read for it
  }
}

async function storePut(key, value, ttlSeconds) {
  memoryPut(key, value, ttlSeconds);
  try {
    const cache = globalThis.caches?.default;
    if (!cache) return;
    await cache.put(
      key,
      new Response(JSON.stringify(value), {
        headers: {
          "content-type": "application/json",
          "cache-control": `public, max-age=${ttlSeconds}`,
        },
      }),
    );
  } catch {
    // See storeGet: a failed cache write must not fail the read.
  }
}

/**
 * Run `produce` for an allowlisted statement, serving a fresh-enough
 * cached result when one exists. Non-allowlisted statements (rule
 * null) always run. Errors are never cached.
 */
export async function cachedRead(dbName, sql, args, produce) {
  const rule = cacheRuleFor(sql);
  if (!rule || !dbName) return produce();
  const key = await cacheKey(dbName, sql, args, rule);
  const hit = await storeGet(key);
  if (hit !== null) return structuredClone(hit);
  const pending = inFlight.get(key);
  if (pending) return structuredClone(await pending);
  const run = (async () => {
    const value = await produce();
    await storePut(key, value, rule.ttlSeconds);
    return value;
  })();
  inFlight.set(key, run);
  try {
    return structuredClone(await run);
  } finally {
    inFlight.delete(key);
  }
}

/** Test seam: drop in-isolate state between cases. */
export function resetReadCacheForTests() {
  memory.clear();
  inFlight.clear();
  ddlSeen.clear();
}

// Schema-ensure DDL memo (#37270): github-ci sends ~20
// CREATE TABLE/INDEX IF NOT EXISTS statements on every webhook
// (~2.5k executions/h each, 2027-01-02 13:39Z), and other clients
// do the same per poll. The statement is idempotent and the schema
// it ensures changes only on deploy, so once this isolate has run
// a given DDL against a given database, re-running it within the
// TTL is pure D1/CPU cost. The bound is the risk: a table dropped
// out-of-band is not recreated by this isolate for up to the TTL
// (other isolates/colos still run it). Only IF NOT EXISTS forms
// are memoized; plain CREATE always runs (and errors as before).
const DDL_TTL_MS = 10 * 60 * 1000;
const ddlSeen = new Map();

export function isMemoizableDdl(sql) {
  if (typeof sql !== "string") return false;
  return /^create (table|index|unique index) if not exists\b/.test(
    normalizeSql(sql),
  );
}

/**
 * True when this DDL may be skipped (already run in this isolate
 * within the TTL); records the statement otherwise. Callers must
 * only skip after a prior successful run — record via markDdlRun
 * after execution, so a failed DDL is never memoized.
 */
export function ddlAlreadyRun(dbName, sql) {
  if (!dbName || !isMemoizableDdl(sql)) return false;
  const key = `${dbName}\n${normalizeSql(sql)}`;
  const expires = ddlSeen.get(key);
  if (expires !== undefined && expires > Date.now()) return true;
  if (expires !== undefined) ddlSeen.delete(key);
  return false;
}

export function markDdlRun(dbName, sql) {
  if (!dbName || !isMemoizableDdl(sql)) return;
  if (ddlSeen.size >= 1024) ddlSeen.delete(ddlSeen.keys().next().value);
  ddlSeen.set(`${dbName}\n${normalizeSql(sql)}`, Date.now() + DDL_TTL_MS);
}
