// Store for fleet-conductor-hosted (#16851): the fleet-conductor D1
// database through a direct D1 binding. Unlike pm-dispatch-hosted
// (#16886), which reads the PM plane's store through the d1-gateway,
// this Worker is the fleet plane's own control plane, so it binds its
// own database directly.
//
// The tables are the coordinator's, provisioned in slice 1
// (2026-11-29, recorded on #16851):
//   conductor_driver  — the single-row (id = 1) single-driver lease.
//   conductor_cycles  — one row per completed cycle, naming its driver.
//   conductor_cursors — sweep cursors, keyed.
// This Worker's one additive table stays conductor_hosted_meta
// (migrations/0001_hosted_meta.sql): the observed-holder heartbeat.
//
// The driver slice (2026-12-01) writes the coordinator's tables under
// the recorded single-driver handover rule:
//   - claim is ONE conditional write: it takes the row only when the
//     lease is absent/lapsed or the claimant already holds it, and
//     sets lease_until = now + 2x the claimant's cadence. There is
//     no pre-emption: a live lease held by another driver never moves.
//   - the holder heartbeats by re-claiming (the same conditional
//     write); a lease that stops being heartbeated expires on its own.
//   - release is the holder's own conditional write, clearing the row.
//   - a cycle row is recorded only for the driver the lease names.

export interface D1RunResult {
  meta?: { changes?: number };
}

export interface D1PreparedStatement {
  bind(...values: unknown[]): D1PreparedStatement;
  first<T>(): Promise<T | null>;
  all<T>(): Promise<{ results: T[] }>;
  run(): Promise<D1RunResult>;
}

export interface D1Binding {
  prepare(query: string): D1PreparedStatement;
}

/** The conductor_driver row, returned as stored (extra columns pass through). */
export interface DriverRow {
  id: number;
  driver: string | null;
  lease_until: string | null;
  claimed_at?: string | null;
  heartbeat_at?: string | null;
  [key: string]: unknown;
}

/** One conductor_cycles row: a completed cycle and its driver. */
export interface CycleRow {
  cycle_id: string;
  driver: string;
  started_at: string;
  finished_at: string | null;
  swept: number | null;
  dispatched: number | null;
  nudged: number | null;
  notes: string | null;
  [key: string]: unknown;
}

export interface ConductorStore {
  /** True when the D1 binding answers a trivial probe. */
  ping(): Promise<boolean>;
  /** The single-driver lease row, or null when no row exists yet. */
  getDriver(): Promise<DriverRow | null>;
  /** Record one cron heartbeat in conductor_hosted_meta. */
  heartbeat(at: string, cron: string, driver: string | null): Promise<void>;
  /**
   * Claim (or, for the current holder, heartbeat) the driver lease
   * under the handover rule. Returns the row as stored after the
   * claim when the claimant holds it, or null when another driver
   * holds a live lease (or the write lost a race).
   */
  claimLease(driver: string, nowIso: string, leaseUntilIso: string): Promise<DriverRow | null>;
  /** Release the lease; only the named holder's release takes effect. */
  releaseLease(driver: string, nowIso: string): Promise<boolean>;
  /** Insert one completed cycle row. Throws on a duplicate cycle_id. */
  insertCycle(row: CycleRow): Promise<void>;
  /** Recent cycle rows, newest first. */
  listCycles(limit: number): Promise<CycleRow[]>;
  /** One sweep cursor value, or null when unset. */
  getCursor(key: string): Promise<string | null>;
  /** Set one sweep cursor. */
  setCursor(key: string, value: string, atIso: string): Promise<void>;
}

export class D1ConductorStore implements ConductorStore {
  constructor(private readonly db: D1Binding) {}

  async ping(): Promise<boolean> {
    try {
      const row = await this.db.prepare("SELECT 1 AS one").first<{ one: number }>();
      return row?.one === 1;
    } catch {
      return false;
    }
  }

  async getDriver(): Promise<DriverRow | null> {
    return this.db
      .prepare("SELECT * FROM conductor_driver WHERE id = 1")
      .first<DriverRow>();
  }

  async heartbeat(at: string, cron: string, driver: string | null): Promise<void> {
    const value = JSON.stringify({ at, cron, driver });
    await this.db
      .prepare(
        "INSERT INTO conductor_hosted_meta (key, value, updated_at) VALUES (?1, ?2, ?3) " +
          "ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
      )
      .bind("last_cron", value, at)
      .run();
  }

  async claimLease(driver: string, nowIso: string, leaseUntilIso: string): Promise<DriverRow | null> {
    // The handover rule as one conditional write: take or renew the
    // row only when no live lease stands in the way. claimed_at is
    // preserved across the holder's own renewals and stamped fresh
    // on a takeover.
    const res = await this.db
      .prepare(
        "UPDATE conductor_driver SET driver = ?1, lease_until = ?3, heartbeat_at = ?2, " +
          "claimed_at = CASE WHEN driver = ?1 THEN claimed_at ELSE ?2 END " +
          "WHERE id = 1 AND (lease_until IS NULL OR lease_until <= ?2 OR driver = ?1)",
      )
      .bind(driver, nowIso, leaseUntilIso)
      .run();
    if ((res.meta?.changes ?? 0) === 1) {
      const row = await this.getDriver();
      return row && row.driver === driver ? row : null;
    }
    // No row updated: either another driver holds a live lease, or
    // the singleton row does not exist yet (slice 1 seeded it, but a
    // rebuilt store may not have it). Seed-and-claim only in the
    // absent case; a present row held by someone else is a stand-down.
    const existing = await this.getDriver();
    if (existing) return null;
    try {
      await this.db
        .prepare(
          "INSERT INTO conductor_driver (id, driver, lease_until, claimed_at, heartbeat_at) VALUES (1, ?1, ?3, ?2, ?2)",
        )
        .bind(driver, nowIso, leaseUntilIso)
        .run();
    } catch {
      return null; // lost a race to seed the row
    }
    const row = await this.getDriver();
    return row && row.driver === driver ? row : null;
  }

  async releaseLease(driver: string, nowIso: string): Promise<boolean> {
    const res = await this.db
      .prepare(
        "UPDATE conductor_driver SET driver = NULL, lease_until = NULL, claimed_at = NULL, heartbeat_at = ?2 " +
          "WHERE id = 1 AND driver = ?1",
      )
      .bind(driver, nowIso)
      .run();
    return (res.meta?.changes ?? 0) === 1;
  }

  async insertCycle(row: CycleRow): Promise<void> {
    await this.db
      .prepare(
        "INSERT INTO conductor_cycles (cycle_id, driver, started_at, finished_at, swept, dispatched, nudged, notes) " +
          "VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
      )
      .bind(row.cycle_id, row.driver, row.started_at, row.finished_at, row.swept, row.dispatched, row.nudged, row.notes)
      .run();
  }

  async listCycles(limit: number): Promise<CycleRow[]> {
    const out = await this.db
      .prepare("SELECT * FROM conductor_cycles ORDER BY started_at DESC LIMIT ?1")
      .bind(limit)
      .all<CycleRow>();
    return out.results;
  }

  async getCursor(key: string): Promise<string | null> {
    const row = await this.db
      .prepare("SELECT value FROM conductor_cursors WHERE key = ?1")
      .bind(key)
      .first<{ value: string | null }>();
    return row?.value ?? null;
  }

  async setCursor(key: string, value: string, atIso: string): Promise<void> {
    await this.db
      .prepare(
        "INSERT INTO conductor_cursors (key, value, updated_at) VALUES (?1, ?2, ?3) " +
          "ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
      )
      .bind(key, value, atIso)
      .run();
  }
}

/**
 * Who holds the driver lease at `nowIso`, per the recorded handover
 * rule: the row's driver while its lease is current; nobody when the
 * row is absent, the driver is empty, or the lease has lapsed.
 * Oracle: a lapsed or absent lease never names a holder.
 */
export function leaseHolder(row: DriverRow | null, nowIso: string): string | null {
  if (!row || !row.driver || !row.lease_until) return null;
  return row.lease_until > nowIso ? row.driver : null;
}

/** lease_until for a claim at `nowIso` by a driver on a `cadenceMinutes` cycle: now + 2x cadence. */
export function leaseUntilIso(nowIso: string, cadenceMinutes: number): string {
  return new Date(Date.parse(nowIso) + 2 * cadenceMinutes * 60_000).toISOString();
}
