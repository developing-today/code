// In-memory fake of the D1 binding subset src/store.ts uses, for
// bun tests: it answers exactly the three statement shapes the store
// issues (probe, driver-row read, heartbeat upsert) and records the
// meta writes so tests can assert on them.
import type { D1Binding, D1PreparedStatement, DriverRow } from "../src/store.ts";

export class FakeD1 implements D1Binding {
  driverRow: DriverRow | null;
  meta = new Map<string, { value: string; updated_at: string }>();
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
        throw new Error(`fake D1: unexpected first() query: ${query}`);
      },
      async run(): Promise<unknown> {
        if (query.includes("INSERT INTO conductor_hosted_meta")) {
          const [key, value, updated_at] = params as [string, string, string];
          self.meta.set(key, { value, updated_at });
          return { success: true };
        }
        throw new Error(`fake D1: unexpected run() query: ${query}`);
      },
    };
    return stmt;
  }
}
