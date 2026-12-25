// The UserDO's storage meter, kept by triggers (the Durable Object
// counterpart of the D1 stored-bytes meter, #29613).
//
// `usage()` used to sum every KV value, blob size and bridge event on
// every write, because the storage ladder runs before each write. The
// triggers below keep one row per plane instead, so the ladder reads
// three rows. The table is not a migrated table: a migration target
// starts at zero and its own triggers count the rows the import
// writes, and a discarded import's deletes count back down.

/** Plane name to (rows, bytes). */
export const USAGE_METER_SCHEMA: readonly string[] = [
  `CREATE TABLE IF NOT EXISTS usage_meter (
     plane TEXT PRIMARY KEY, n INTEGER NOT NULL, bytes INTEGER NOT NULL)`,
  // KV: the ceiling counts a value's UTF-8 bytes (#11349).
  `CREATE TRIGGER IF NOT EXISTS usage_kv_ins AFTER INSERT ON kv BEGIN
     UPDATE usage_meter SET n = n + 1, bytes = bytes + LENGTH(CAST(NEW.value AS BLOB)) WHERE plane = 'kv'; END`,
  `CREATE TRIGGER IF NOT EXISTS usage_kv_upd AFTER UPDATE OF value ON kv BEGIN
     UPDATE usage_meter SET bytes = bytes - LENGTH(CAST(OLD.value AS BLOB)) + LENGTH(CAST(NEW.value AS BLOB))
      WHERE plane = 'kv'; END`,
  `CREATE TRIGGER IF NOT EXISTS usage_kv_del AFTER DELETE ON kv BEGIN
     UPDATE usage_meter SET n = n - 1, bytes = bytes - LENGTH(CAST(OLD.value AS BLOB)) WHERE plane = 'kv'; END`,
  `CREATE TRIGGER IF NOT EXISTS usage_blobs_ins AFTER INSERT ON blobs BEGIN
     UPDATE usage_meter SET n = n + 1, bytes = bytes + NEW.size WHERE plane = 'blobs'; END`,
  `CREATE TRIGGER IF NOT EXISTS usage_blobs_upd AFTER UPDATE OF size ON blobs BEGIN
     UPDATE usage_meter SET bytes = bytes - OLD.size + NEW.size WHERE plane = 'blobs'; END`,
  `CREATE TRIGGER IF NOT EXISTS usage_blobs_del AFTER DELETE ON blobs BEGIN
     UPDATE usage_meter SET n = n - 1, bytes = bytes - OLD.size WHERE plane = 'blobs'; END`,
  // The bridge log: events, waiting events and fork proof headers. A
  // waiting row replaced in place subtracts its old bytes first, since
  // INSERT OR REPLACE fires no delete trigger.
  `CREATE TRIGGER IF NOT EXISTS usage_bridge_events_ins AFTER INSERT ON bridge_events BEGIN
     UPDATE usage_meter SET bytes = bytes + LENGTH(NEW.bytes) WHERE plane = 'bridge'; END`,
  `CREATE TRIGGER IF NOT EXISTS usage_bridge_events_del AFTER DELETE ON bridge_events BEGIN
     UPDATE usage_meter SET bytes = bytes - LENGTH(OLD.bytes) WHERE plane = 'bridge'; END`,
  `CREATE TRIGGER IF NOT EXISTS usage_bridge_proofs_ins AFTER INSERT ON bridge_proof_headers BEGIN
     UPDATE usage_meter SET bytes = bytes + LENGTH(NEW.bytes) WHERE plane = 'bridge'; END`,
  `CREATE TRIGGER IF NOT EXISTS usage_bridge_proofs_del AFTER DELETE ON bridge_proof_headers BEGIN
     UPDATE usage_meter SET bytes = bytes - LENGTH(OLD.bytes) WHERE plane = 'bridge'; END`,
  `CREATE TRIGGER IF NOT EXISTS usage_bridge_waiting_pre BEFORE INSERT ON bridge_waiting BEGIN
     UPDATE usage_meter SET bytes = bytes - COALESCE((SELECT LENGTH(bytes) FROM bridge_waiting WHERE id = NEW.id), 0)
      WHERE plane = 'bridge'; END`,
  `CREATE TRIGGER IF NOT EXISTS usage_bridge_waiting_ins AFTER INSERT ON bridge_waiting BEGIN
     UPDATE usage_meter SET bytes = bytes + LENGTH(NEW.bytes) WHERE plane = 'bridge'; END`,
  `CREATE TRIGGER IF NOT EXISTS usage_bridge_waiting_del AFTER DELETE ON bridge_waiting BEGIN
     UPDATE usage_meter SET bytes = bytes - LENGTH(OLD.bytes) WHERE plane = 'bridge'; END`,
  // Seeded once, from the rows already present, after the triggers.
  `INSERT OR IGNORE INTO usage_meter (plane, n, bytes)
     SELECT 'kv', COUNT(*), COALESCE(SUM(LENGTH(CAST(value AS BLOB))), 0) FROM kv`,
  `INSERT OR IGNORE INTO usage_meter (plane, n, bytes)
     SELECT 'blobs', COUNT(*), COALESCE(SUM(size), 0) FROM blobs`,
  `INSERT OR IGNORE INTO usage_meter (plane, n, bytes)
     SELECT 'bridge', 0,
            (SELECT COALESCE(SUM(LENGTH(bytes)), 0) FROM bridge_events)
          + (SELECT COALESCE(SUM(LENGTH(bytes)), 0) FROM bridge_waiting)
          + (SELECT COALESCE(SUM(LENGTH(bytes)), 0) FROM bridge_proof_headers)`,
];

export interface UsageMeter {
  kvCount: number;
  kvBytes: number;
  blobCount: number;
  blobBytes: number;
  bridgeBytes: number;
}

export interface UsageMeterReconciliation {
  ok: boolean;
  metered: UsageMeter | null;
  actual: UsageMeter;
  driftBytes: number;
}

const isValidCounter = (v: number): boolean => Number.isFinite(v) && v >= 0;

/** Total metered storage bytes across KV, blobs, and bridge planes. */
export function totalUsageBytes(meter: UsageMeter): number {
  return meter.kvBytes + meter.blobBytes + meter.bridgeBytes;
}

/** The meter's three rows, or null if any is missing or corrupt (negative/non-finite). */
export function readUsageMeter(sql: {
  exec(query: string): { toArray(): Record<string, unknown>[] };
}): UsageMeter | null {
  const rows = sql.exec("SELECT plane, n, bytes FROM usage_meter").toArray();
  const by = new Map(rows.map((r) => [String(r.plane), { n: Number(r.n), bytes: Number(r.bytes) }]));
  const kv = by.get("kv");
  const blobs = by.get("blobs");
  const bridge = by.get("bridge");
  if (!kv || !blobs || !bridge) return null;
  if (
    !isValidCounter(kv.n) ||
    !isValidCounter(kv.bytes) ||
    !isValidCounter(blobs.n) ||
    !isValidCounter(blobs.bytes) ||
    !isValidCounter(bridge.n) ||
    !isValidCounter(bridge.bytes)
  ) {
    return null;
  }
  return { kvCount: kv.n, kvBytes: kv.bytes, blobCount: blobs.n, blobBytes: blobs.bytes, bridgeBytes: bridge.bytes };
}

/** Compare the trigger-maintained usage_meter against a full table recount. */
export function reconcileUsageMeter(sql: {
  exec(query: string): { toArray(): Record<string, unknown>[] };
}): UsageMeterReconciliation {
  const one = (query: string) => sql.exec(query).toArray()[0] ?? {};
  const kv = one("SELECT COUNT(*) AS n, COALESCE(SUM(LENGTH(CAST(value AS BLOB))), 0) AS bytes FROM kv");
  const blobs = one("SELECT COUNT(*) AS n, COALESCE(SUM(size), 0) AS bytes FROM blobs");
  const bridge = one(
    `SELECT (SELECT COALESCE(SUM(LENGTH(bytes)), 0) FROM bridge_events)
          + (SELECT COALESCE(SUM(LENGTH(bytes)), 0) FROM bridge_waiting)
          + (SELECT COALESCE(SUM(LENGTH(bytes)), 0) FROM bridge_proof_headers) AS bytes`,
  );
  const actual: UsageMeter = {
    kvCount: Number(kv.n ?? 0),
    kvBytes: Number(kv.bytes ?? 0),
    blobCount: Number(blobs.n ?? 0),
    blobBytes: Number(blobs.bytes ?? 0),
    bridgeBytes: Number(bridge.bytes ?? 0),
  };
  const metered = readUsageMeter(sql);
  if (metered === null) {
    return { ok: false, metered: null, actual, driftBytes: -totalUsageBytes(actual) };
  }
  const ok =
    metered.kvCount === actual.kvCount &&
    metered.kvBytes === actual.kvBytes &&
    metered.blobCount === actual.blobCount &&
    metered.blobBytes === actual.blobBytes &&
    metered.bridgeBytes === actual.bridgeBytes;
  return {
    ok,
    metered,
    actual,
    driftBytes: totalUsageBytes(metered) - totalUsageBytes(actual),
  };
}

function isNonNegativeSafeInt(value: number): boolean {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0;
}

/** Whether every count and byte total in a meter snapshot is a non-negative safe integer. */
export function isValidUsageMeter(meter: UsageMeter): boolean {
  return (
    isNonNegativeSafeInt(meter.kvCount) &&
    isNonNegativeSafeInt(meter.kvBytes) &&
    isNonNegativeSafeInt(meter.blobCount) &&
    isNonNegativeSafeInt(meter.blobBytes) &&
    isNonNegativeSafeInt(meter.bridgeBytes)
  );
}

/** Canonical zero-initialized usage meter snapshot. */
export const EMPTY_USAGE_METER: Readonly<UsageMeter> = Object.freeze({
  kvCount: 0,
  kvBytes: 0,
  blobCount: 0,
  blobBytes: 0,
  bridgeBytes: 0,
});

/** Signed per-plane storage deltas between two usage meter snapshots. */
export interface UsageMeterDelta {
  kvCountDelta: number;
  kvBytesDelta: number;
  blobCountDelta: number;
  blobBytesDelta: number;
  bridgeBytesDelta: number;
  totalBytesDelta: number;
}

/** Storage budget headroom and utilization summary for a single UsageMeter snapshot. */
export interface UsageBudgetReport {
  totalBytes: number;
  limitBytes: number;
  remainingBytes: number;
  overBudgetBytes: number;
  utilizationRatio: number;
  withinBudget: boolean;
}

/** Combined tracked storage bytes across KV, blob, and bridge planes. */
export function totalMeterBytes(meter: UsageMeter): number {
  return meter.kvBytes + meter.blobBytes + meter.bridgeBytes;
}

/** Computes signed per-plane and total deltas from `before` to `after`. */
export function diffUsageMeters(before: UsageMeter, after: UsageMeter): UsageMeterDelta {
  const kvBytesDelta = after.kvBytes - before.kvBytes;
  const blobBytesDelta = after.blobBytes - before.blobBytes;
  const bridgeBytesDelta = after.bridgeBytes - before.bridgeBytes;
  return {
    kvCountDelta: after.kvCount - before.kvCount,
    kvBytesDelta,
    blobCountDelta: after.blobCount - before.blobCount,
    blobBytesDelta,
    bridgeBytesDelta,
    totalBytesDelta: kvBytesDelta + blobBytesDelta + bridgeBytesDelta,
  };
}

/** Evaluates tracked storage against a non-negative byte limit without throwing on overage. */
export function evaluateUsageBudget(meter: UsageMeter, limitBytes: number): UsageBudgetReport {
  if (!Number.isFinite(limitBytes) || limitBytes < 0) {
    throw new RangeError(`invalid limitBytes: ${String(limitBytes)}`);
  }
  const totalBytes = totalMeterBytes(meter);
  const remainingBytes = totalBytes >= limitBytes ? 0 : limitBytes - totalBytes;
  const overBudgetBytes = totalBytes > limitBytes ? totalBytes - limitBytes : 0;
  const utilizationRatio =
    limitBytes === 0 ? (totalBytes === 0 ? 0 : Number.POSITIVE_INFINITY) : totalBytes / limitBytes;
  return {
    totalBytes,
    limitBytes,
    remainingBytes,
    overBudgetBytes,
    utilizationRatio,
    withinBudget: totalBytes <= limitBytes,
  };
}

/** Returns the plane holding the largest share of tracked bytes (tie-break: blobs > kv > bridge). */
export function dominantUsagePlane(meter: UsageMeter): "kv" | "blobs" | "bridge" | "none" {
  const total = totalMeterBytes(meter);
  if (total <= 0) return "none";
  if (meter.blobBytes >= meter.kvBytes && meter.blobBytes >= meter.bridgeBytes) return "blobs";
  if (meter.kvBytes >= meter.bridgeBytes) return "kv";
  return "bridge";
}

/** The meter's three rows, or null if any plane is missing or contains invalid counts/bytes. */
export function readUsageMeter(sql: {
  exec(query: string): { toArray(): Record<string, unknown>[] };
}): UsageMeter | null {
  const rows = sql.exec("SELECT plane, n, bytes FROM usage_meter").toArray();
  const by = new Map(rows.map((r) => [String(r.plane), { n: Number(r.n), bytes: Number(r.bytes) }]));
  const kv = by.get("kv");
  const blobs = by.get("blobs");
  const bridge = by.get("bridge");
  if (!kv || !blobs || !bridge) return null;
  const meter: UsageMeter = {
    kvCount: kv.n,
    kvBytes: kv.bytes,
    blobCount: blobs.n,
    blobBytes: blobs.bytes,
    bridgeBytes: bridge.bytes,
  };
  return isValidUsageMeter(meter) ? meter : null;
}

/** Fractional share of tracked bytes held by each storage plane (`0` when empty). */
export interface UsagePlaneShares {
  kv: number;
  blobs: number;
  bridge: number;
}
/** Combines two UsageMeter snapshots by summing every plane's count and byte totals. */
export function addUsageMeters(a: UsageMeter, b: UsageMeter): UsageMeter {
  return {
    kvCount: a.kvCount + b.kvCount,
    kvBytes: a.kvBytes + b.kvBytes,
    blobCount: a.blobCount + b.blobCount,
    blobBytes: a.blobBytes + b.blobBytes,
    bridgeBytes: a.bridgeBytes + b.bridgeBytes,
  };
}

/**
 * Aggregates multiple validated {@link UsageMeter} snapshots into a single
 * fleet or tenant rollup, throwing `RangeError` on invalid input or safe-integer overflow.
 */
export function aggregateUsageMeters(meters: readonly UsageMeter[]): UsageMeter {
  let kvCount = 0;
  let kvBytes = 0;
  let blobCount = 0;
  let blobBytes = 0;
  let bridgeBytes = 0;
  for (const meter of meters) {
    if (!isValidUsageMeter(meter)) {
      throw new RangeError("aggregateUsageMeters received an invalid UsageMeter snapshot");
    }
    kvCount += meter.kvCount;
    kvBytes += meter.kvBytes;
    blobCount += meter.blobCount;
    blobBytes += meter.blobBytes;
    bridgeBytes += meter.bridgeBytes;
  }
  const combined: UsageMeter = { kvCount, kvBytes, blobCount, blobBytes, bridgeBytes };
  if (!isValidUsageMeter(combined)) {
    throw new RangeError("aggregateUsageMeters exceeded MAX_SAFE_INTEGER");
  }
  return combined;
}

/**
 * Fast O(1) pre-write storage-ladder check: returns true iff adding `addedBytes`
 * keeps tracked storage within `limitBytes`.
 */
export function canFitWrite(meter: UsageMeter, limitBytes: number, addedBytes: number): boolean {
  if (!isValidUsageMeter(meter)) {
    throw new RangeError("canFitWrite received an invalid UsageMeter snapshot");
  }
  if (!Number.isFinite(limitBytes) || limitBytes < 0) {
    throw new RangeError(`invalid limitBytes: ${String(limitBytes)}`);
  }
  if (!isNonNegativeSafeInt(addedBytes)) {
    throw new RangeError(`invalid addedBytes: ${String(addedBytes)}`);
  }
  return totalMeterBytes(meter) + addedBytes <= limitBytes;
}

/** Returns each storage plane's fractional share of tracked bytes (`0` across all planes when empty). */
export function usagePlaneShares(meter: UsageMeter): UsagePlaneShares {
  if (!isValidUsageMeter(meter)) {
    throw new RangeError("usagePlaneShares received an invalid UsageMeter snapshot");
  }
  const total = totalMeterBytes(meter);
  if (total === 0) return { kv: 0, blobs: 0, bridge: 0 };
  return {
    kv: meter.kvBytes / total,
    blobs: meter.blobBytes / total,
    bridge: meter.bridgeBytes / total,
  };
}

/** Normalized byte share in `[0, 1]` for each storage plane (all zero when empty). */
export function planeByteShares(meter: UsageMeter): { kv: number; blobs: number; bridge: number } {
  const total = totalMeterBytes(meter);
  if (total <= 0) return { kv: 0, blobs: 0, bridge: 0 };
  return {
    kv: meter.kvBytes / total,
    blobs: meter.blobBytes / total,
    bridge: meter.bridgeBytes / total,
  };
}
