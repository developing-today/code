// In-memory fake of the D1 binding subset src/store.ts uses, for
// bun tests: it answers the statement shapes the store issues
// (probe, driver-row read, heartbeat upsert, the lease claim /
// release conditional writes, cycle insert/list, cursor read/write)
// with the same semantics the real SQL carries — in particular the
// claim's WHERE clause (absent/lapsed lease or the claimant's own
// row) and the release's holder match — and records the writes so
// tests can assert on them.
import type { CycleRow, D1Binding, D1PreparedStatement, DriverRow } from "../src/store.ts";

export class FakeD1 implements D1Binding {
  driverRow: DriverRow | null;
  meta = new Map<string, { value: string; updated_at: string }>();
  cycles: CycleRow[] = [];
  cursors = new Map<string, string>();
  failProbe = false;

  constructor(driverRow: DriverRow | null) {
    this.driverRow = driverRow;
  }

  prepare(query: string): D1PreparedStatement {
    const self = this;
    let params: unknown[] = [];
    const stmt: D1PreparedStatement = {
      bind(...values: unknown[]) {
        params = values;
        return stmt;
      },
      async first<T>(): Promise<T | null> {
        if (query.includes("SELECT 1")) {
          if (self.failProbe) throw new Error("fake probe failure");
          return { one: 1 } as T;
        }
        if (query.includes("FROM conductor_driver")) {
          return self.driverRow as T | null;
        }
        if (query.includes("FROM conductor_cursors")) {
          const [key] = params as [string];
          const value = self.cursors.get(key);
          return (value === undefined ? null : { value }) as T | null;
        }
        throw new Error(`fake D1: unexpected first() query: ${query}`);
      },
      async all<T>(): Promise<{ results: T[] }> {
        if (query.includes("FROM conductor_cycles")) {
          const [limit] = params as [number];
          const sorted = [...self.cycles].sort((a, b) => (a.started_at < b.started_at ? 1 : -1));
          return { results: sorted.slice(0, limit) as T[] };
        }
        throw new Error(`fake D1: unexpected all() query: ${query}`);
      },
      async run(): Promise<{ meta: { changes: number } }> {
        if (query.includes("INSERT INTO conductor_hosted_meta")) {
          const [key, value, updated_at] = params as [string, string, string];
          self.meta.set(key, { value, updated_at });
          return { meta: { changes: 1 } };
        }
        if (query.includes("INSERT INTO conductor_cursors")) {
          const [key, value] = params as [string, string, string];
          self.cursors.set(key, value);
          return { meta: { changes: 1 } };
        }
        if (query.includes("INSERT INTO conductor_cycles")) {
          const [cycle_id, driver, started_at, finished_at, swept, dispatched, nudged, notes] = params as [
            string,
            string,
            string,
            string | null,
            number | null,
            number | null,
            number | null,
            string | null,
          ];
          if (self.cycles.some((c) => c.cycle_id === cycle_id)) {
            throw new Error("UNIQUE constraint failed: conductor_cycles.cycle_id");
          }
          self.cycles.push({ cycle_id, driver, started_at, finished_at, swept, dispatched, nudged, notes });
          return { meta: { changes: 1 } };
        }
        if (query.includes("INSERT INTO conductor_driver")) {
          const [driver, now, leaseUntil] = params as [string, string, string];
          if (self.driverRow) throw new Error("UNIQUE constraint failed: conductor_driver.id");
          self.driverRow = { id: 1, driver, lease_until: leaseUntil, claimed_at: now, heartbeat_at: now };
          return { meta: { changes: 1 } };
        }
        if (query.includes("UPDATE conductor_driver") && query.includes("driver = NULL")) {
          const [driver, now] = params as [string, string];
          if (self.driverRow && self.driverRow.driver === driver) {
            self.driverRow = {
              ...self.driverRow,
              driver: null,
              lease_until: null,
              claimed_at: null,
              heartbeat_at: now,
            };
            return { meta: { changes: 1 } };
          }
          return { meta: { changes: 0 } };
        }
        if (query.includes("UPDATE conductor_driver")) {
          // The claim: applies only when the lease is absent/lapsed
          // or the row is already the claimant's (the SQL WHERE).
          const [driver, now, leaseUntil] = params as [string, string, string];
          const row = self.driverRow;
          if (row && (row.lease_until === null || row.lease_until <= now || row.driver === driver)) {
            self.driverRow = {
              ...row,
              driver,
              lease_until: leaseUntil,
              heartbeat_at: now,
              claimed_at: row.driver === driver ? row.claimed_at : now,
            };
            return { meta: { changes: 1 } };
          }
          return { meta: { changes: 0 } };
        }
        throw new Error(`fake D1: unexpected run() query: ${query}`);
      },
    };
    return stmt;
  }
}
