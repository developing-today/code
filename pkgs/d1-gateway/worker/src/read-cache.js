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
    name: "agg-usage-snapshots-all",
    ttlSeconds: 30,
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
}
