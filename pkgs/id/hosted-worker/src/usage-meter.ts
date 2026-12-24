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

/** Combined tracked storage bytes across KV, blob, and bridge planes. */
export function totalMeterBytes(meter: UsageMeter): number {
  return meter.kvBytes + meter.blobBytes + meter.bridgeBytes;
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
