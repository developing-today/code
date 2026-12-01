// Store for fleet-conductor-hosted (#16851): the fleet-conductor D1
// database through a direct D1 binding. Unlike pm-dispatch-hosted
// (#16886), which reads the PM plane's store through the d1-gateway,
// this Worker is the fleet plane's own control plane, so it binds its
// own database directly.
//
// Read surface: `conductor_driver`, the single-row (id = 1)
// single-driver lease table provisioned by the #16851 coordinator
// pass (2026-11-29, recorded on the issue). The row's `driver` and
// `lease_until` columns are the handover rule's state: exactly one
// driver (hosted or laptop) may hold the lease, and a driver whose
// lease has lapsed is not the driver.
//
// Write surface: exactly one table, this Worker's own additive
// `conductor_hosted_meta` (migrations/0001_hosted_meta.sql) — the
// cron heartbeat lands there and nowhere else in this slice. The
// scaffold never writes conductor_driver: claiming the lease is the
// cutover slice's act, not the scaffold's.

export interface D1PreparedStatement {
  bind(...values: unknown[]): D1PreparedStatement;
  first<T>(): Promise<T | null>;
  run(): Promise<unknown>;
}

export interface D1Binding {
  prepare(query: string): D1PreparedStatement;
}

/** The conductor_driver row, returned as stored (extra columns pass through). */
export interface DriverRow {
  id: number;
  driver: string | null;
  lease_until: string | null;
  [key: string]: unknown;
}

export interface ConductorStore {
  /** True when the D1 binding answers a trivial probe. */
  ping(): Promise<boolean>;
  /** The single-driver lease row, or null when no row exists yet. */
  getDriver(): Promise<DriverRow | null>;
  /** Record one cron heartbeat in conductor_hosted_meta. */
  heartbeat(at: string, cron: string, driver: string | null): Promise<void>;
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
