// Test double for the d1-gateway Gateway entrypoint: records every
// pipeline call and answers from a scripted responder keyed by the
// SQL of the execute steps. Hand-rolled, in the house style of
// pm-stack/decision-events-worker's test fakes.
import {
  JOB_COLUMNS,
  decodeValue,
  encodeValue,
  type GatewayBinding,
  type HranaExecuteResult,
  type HranaPipelineResult,
  type HranaValue,
} from "../src/jobs.ts";

export interface RecordedCall {
  db: string;
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  body: any;
}

export class FakeGateway implements GatewayBinding {
  calls: RecordedCall[] = [];

  constructor(private readonly responder: (sqls: string[]) => HranaExecuteResult[]) {}

  async pipeline(db: string, body: unknown): Promise<HranaPipelineResult> {
    this.calls.push({ db, body });
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    const reqs = (body as any).requests as Array<any>;
    const sqls = reqs.filter((r) => r.type === "execute").map((r) => r.stmt.sql as string);
    const results = this.responder(sqls);
    return {
      baton: null,
      base_url: null,
      results: [
        ...results.map((result) => ({ type: "ok" as const, response: { type: "execute" as const, result } })),
        { type: "ok" as const, response: { type: "close" as const } },
      ],
    };
  }

  /** The SQL of every execute step across all recorded calls. */
  allSql(): string[] {
    return this.calls.flatMap((c) =>
      // eslint-disable-next-line @typescript-eslint/no-explicit-any
      (c.body.requests as Array<any>).filter((r) => r.type === "execute").map((r) => r.stmt.sql as string),
    );
  }

  /** The args of the execute steps of one recorded call. */
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  argsOf(callIndex: number): any[][] {
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    return (
      (this.calls[callIndex].body.requests as Array<any>)
        .filter((r) => r.type === "execute")
        // eslint-disable-next-line @typescript-eslint/no-explicit-any
        .map((r) => r.stmt.args as any[])
    );
  }
}

export function executeResult(cols: string[], rows: Array<Array<string | number | null>>): HranaExecuteResult {
  return {
    cols: cols.map((name) => ({ name, decltype: null })),
    rows: rows.map((r) => r.map(encodeValue)),
    affected_row_count: 0,
    last_insert_rowid: null,
  };
}

/**
 * Stateful in-memory model of the store, for the wake-decision
 * slice (#16850). It interprets the exact statements the store
 * issues and applies their real semantics — the claim UPDATE's
 * predicate is evaluated against the stored row, the singleton seed
 * is insert-or-ignore, the cycle insert enforces its primary key —
 * so tests exercise the handover rule itself, not a script.
 * Oracle: SQLite's own semantics for those statements, reduced to
 * the shapes this Worker issues.
 */
export class StatefulGateway implements GatewayBinding {
  /** Job rows as value arrays aligned to JOB_COLUMNS. */
  jobs: Array<Array<string | number | null>> = [];
  driver: {
    driver: string | null;
    lease_until: string | null;
    claimed_at: string | null;
    heartbeat_at: string | null;
  } | null = null;
  cycles: Array<Record<string, string | number | null>> = [];
  meta = new Map<string, string>();
  calls: RecordedCall[] = [];

  async pipeline(db: string, body: unknown): Promise<HranaPipelineResult> {
    this.calls.push({ db, body });
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    const reqs = (body as any).requests as Array<any>;
    const results: HranaPipelineResult["results"] = [];
    for (const r of reqs) {
      if (r.type === "close") {
        results.push({ type: "ok" as const, response: { type: "close" as const } });
        continue;
      }
      const args = (r.stmt.args as HranaValue[]).map((a) => decodeValue(a));
      const out = this.execute(r.stmt.sql as string, args);
      if ("error" in out) {
        results.push({ type: "error" as const, error: { message: out.error } });
      } else {
        results.push({ type: "ok" as const, response: { type: "execute" as const, result: out.result } });
      }
    }
    return { baton: null, base_url: null, results };
  }

  /** The SQL of every execute step across all recorded calls. */
  allSql(): string[] {
    return this.calls.flatMap((c) =>
      // eslint-disable-next-line @typescript-eslint/no-explicit-any
      (c.body.requests as Array<any>).filter((r) => r.type === "execute").map((r) => r.stmt.sql as string),
    );
  }

  private result(
    cols: string[],
    rows: Array<Array<string | number | null>>,
    affected = 0,
  ): { result: HranaExecuteResult } {
    return {
      result: {
        cols: cols.map((name) => ({ name, decltype: null })),
        rows: rows.map((r) => r.map(encodeValue)),
        affected_row_count: affected,
        last_insert_rowid: null,
      },
    };
  }

  private execute(
    sql: string,
    args: Array<string | number | null>,
  ): { result: HranaExecuteResult } | { error: string } {
    const empty = this.result([], []);
    if (sql === "SELECT 1 AS one") return this.result(["one"], [[1]]);
    if (sql.startsWith("CREATE TABLE")) return empty;

    if (sql.includes("FROM jobs")) {
      let rows = [...this.jobs];
      if (sql.includes("WHERE status = ?")) rows = rows.filter((j) => j[6] === args[0]);
      if (sql.includes("WHERE id = ?")) rows = rows.filter((j) => j[0] === args[0]);
      rows.sort((a, b) => String(b[1] ?? "").localeCompare(String(a[1] ?? "")));
      const limit = Number(args[args.length - 1]);
      return this.result([...JOB_COLUMNS], rows.slice(0, limit));
    }

    if (sql.includes("INSERT INTO dispatch_hosted_meta")) {
      // heartbeat() bakes its key into the SQL literal; setMeta binds it.
      if (sql.includes("VALUES ('heartbeat'")) this.meta.set("heartbeat", String(args[0]));
      else this.meta.set(String(args[0]), String(args[1]));
      return this.result([], [], 1);
    }

    if (sql.includes("INSERT OR IGNORE INTO dispatch_driver")) {
      if (!this.driver) this.driver = { driver: null, lease_until: null, claimed_at: null, heartbeat_at: null };
      return empty;
    }

    if (sql.includes("UPDATE dispatch_driver SET driver = ?")) {
      // The claim: args are [driver, leaseUntil, now, driver, now, now, driver].
      const row = this.driver;
      if (!row) return this.result([], [], 0);
      const [driver, leaseUntil, now, , claimedAt, predNow] = args as Array<string | null>;
      const free = row.lease_until === null || row.lease_until <= String(predNow) || row.driver === driver;
      if (!free) return this.result([], [], 0);
      row.claimed_at = row.driver === driver ? row.claimed_at : claimedAt;
      row.driver = driver;
      row.lease_until = leaseUntil;
      row.heartbeat_at = now;
      return this.result([], [], 1);
    }

    if (sql.includes("UPDATE dispatch_driver SET driver = NULL")) {
      const row = this.driver;
      if (!row || row.driver !== args[1]) return this.result([], [], 0);
      row.driver = null;
      row.lease_until = null;
      row.claimed_at = null;
      row.heartbeat_at = args[0] as string;
      return this.result([], [], 1);
    }

    if (sql.includes("FROM dispatch_driver")) {
      const cols = ["id", "driver", "lease_until", "claimed_at", "heartbeat_at"];
      if (!this.driver) return this.result(cols, []);
      return this.result(cols, [
        [1, this.driver.driver, this.driver.lease_until, this.driver.claimed_at, this.driver.heartbeat_at],
      ]);
    }

    if (sql.includes("INSERT INTO dispatch_wake_cycles")) {
      const [cycle_id, driver, started_at, finished_at, evaluated, dispatch_due, stale, decisions, notes] = args;
      if (this.cycles.some((c) => c.cycle_id === cycle_id)) {
        return { error: "UNIQUE constraint failed: dispatch_wake_cycles.cycle_id" };
      }
      this.cycles.push({ cycle_id, driver, started_at, finished_at, evaluated, dispatch_due, stale, decisions, notes });
      return this.result([], [], 1);
    }

    if (sql.includes("FROM dispatch_wake_cycles")) {
      const cols = [
        "cycle_id",
        "driver",
        "started_at",
        "finished_at",
        "evaluated",
        "dispatch_due",
        "stale",
        "decisions",
        "notes",
      ];
      const rows = [...this.cycles]
        .sort((a, b) => String(b.started_at).localeCompare(String(a.started_at)))
        .slice(0, Number(args[0]))
        .map((c) => cols.map((k) => c[k] ?? null));
      return this.result(cols, rows);
    }

    return { error: `StatefulGateway: unmodelled SQL: ${sql.slice(0, 80)}` };
  }
}

export const JOB_ROW: Array<string | number | null> = [
  "dt-abc123",
  "2026-11-29T10:00:00.000Z",
  "nightly-build",
  "developing-today/fleet",
  "main",
  "cargo test",
  "dispatched",
  "46300000000",
  "https://github.com/developing-today/fleet/actions/runs/46300000000",
  0,
  "ok",
  "2026-11-29T10:05:00.000Z",
  null,
  "cargo test",
];
