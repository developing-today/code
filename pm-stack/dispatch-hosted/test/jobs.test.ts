// Jobs-store tests (#16886). Oracle: the Hrana v2 wire contract of
// pkgs/d1-gateway/worker/src/hrana.js — the client must send one
// pipeline of execute steps + close against the "fleet-dispatch-jobs"
// database, with values encoded as Hrana values, and must decode the
// execute results positionally by column name; a gateway error step
// is a thrown failure, never data.
import { describe, expect, test } from "bun:test";
import {
  GatewayJobsStore,
  JOB_COLUMNS,
  pipelineBody,
  runStatements,
  type HranaExecuteResult,
} from "../src/jobs.ts";
import { FakeGateway, JOB_ROW, executeResult } from "./fake-gateway.ts";

function jobsGateway(rows: Array<Array<string | number | null>>) {
  return new FakeGateway(() => [executeResult([...JOB_COLUMNS], rows)]);
}

describe("GatewayJobsStore.listJobs", () => {
  test("lists newest-first with the limit bound as an argument, and decodes the row", async () => {
    const gw = jobsGateway([JOB_ROW]);
    const store = new GatewayJobsStore(gw);
    const jobs = await store.listJobs({ limit: 25 });

    expect(gw.calls.length).toBe(1);
    expect(gw.calls[0].db).toBe("fleet-dispatch-jobs");
    const sql = gw.allSql()[0];
    expect(sql).toContain("FROM jobs");
    expect(sql).toContain("ORDER BY created_at DESC LIMIT ?");
    expect(sql).not.toContain("WHERE");
    expect(gw.argsOf(0)[0]).toEqual([{ type: "integer", value: "25" }]);

    expect(jobs.length).toBe(1);
    expect(jobs[0].id).toBe("dt-abc123");
    expect(jobs[0].status).toBe("dispatched");
    expect(jobs[0].exit_code).toBe(0); // decoded to a number
    expect(jobs[0].submodule).toBeNull();
    expect(jobs[0].run_id).toBe("46300000000"); // text column stays a string
  });

  test("a status filter is bound as an argument, never interpolated", async () => {
    const gw = jobsGateway([]);
    const store = new GatewayJobsStore(gw);
    await store.listJobs({ limit: 10, status: "queued' OR '1'='1" });
    const sql = gw.allSql()[0];
    expect(sql).toContain("WHERE status = ?");
    expect(sql).not.toContain("queued' OR");
    expect(gw.argsOf(0)[0]).toEqual([
      { type: "text", value: "queued' OR '1'='1" },
      { type: "integer", value: "10" },
    ]);
  });
});

describe("GatewayJobsStore.getJob", () => {
  test("returns the row for an id and null for no rows", async () => {
    const store = new GatewayJobsStore(jobsGateway([JOB_ROW]));
    expect((await store.getJob("dt-abc123"))?.name).toBe("nightly-build");
    const empty = new GatewayJobsStore(jobsGateway([]));
    expect(await empty.getJob("dt-missing")).toBeNull();
  });
});

describe("GatewayJobsStore.heartbeat", () => {
  test("writes only its own meta table: create + upsert in one pipeline", async () => {
    const gw = new FakeGateway(() => [
      executeResult([], []),
      executeResult([], []),
    ]);
    const store = new GatewayJobsStore(gw);
    await store.heartbeat("2026-11-29T21:45:00.000Z", "*/15 * * * *");

    expect(gw.calls.length).toBe(1); // one pipeline
    const sqls = gw.allSql();
    expect(sqls.length).toBe(2);
    expect(sqls[0]).toContain("CREATE TABLE IF NOT EXISTS dispatch_hosted_meta");
    expect(sqls[1]).toContain("INSERT INTO dispatch_hosted_meta");
    expect(sqls[1]).toContain("ON CONFLICT(key) DO UPDATE");
    expect(sqls.join(" ")).not.toContain("jobs"); // never touches the jobs table
    expect(gw.argsOf(0)[1]).toEqual([
      { type: "text", value: "*/15 * * * *" },
      { type: "text", value: "2026-11-29T21:45:00.000Z" },
    ]);
  });
});

describe("GatewayJobsStore.ping", () => {
  test("true when the probe returns a row, false when the gateway throws", async () => {
    const ok = new GatewayJobsStore(new FakeGateway(() => [executeResult(["one"], [[1]])]));
    expect(await ok.ping()).toBe(true);
    const down = new GatewayJobsStore(
      new FakeGateway(() => {
        throw new Error("gateway down");
      }),
    );
    expect(await down.ping()).toBe(false);
  });
});

describe("runStatements", () => {
  test("a gateway error step throws instead of decoding as data", async () => {
    const gw: Parameters<typeof runStatements>[0] = {
      async pipeline() {
        return {
          baton: null,
          base_url: null,
          results: [{ type: "error", error: { message: "no such table: jobs" } }],
        };
      },
    };
    await expect(runStatements(gw, [{ sql: "SELECT 1" }])).rejects.toThrow("no such table: jobs");
  });

  test("pipelineBody ends with a close request", () => {
    const body = pipelineBody([{ sql: "SELECT 1" }]) as {
      requests: Array<{ type: string }>;
    };
    expect(body.requests.map((r) => r.type)).toEqual(["execute", "close"]);
  });
});

describe("execute result typing", () => {
  test("an exit_code arriving as a Hrana text value still decodes to a number", async () => {
    const row: HranaExecuteResult = {
      cols: JOB_COLUMNS.map((name) => ({ name, decltype: null })),
      rows: [
        JOB_COLUMNS.map((c) =>
          c === "exit_code" ? { type: "text" as const, value: "7" } : { type: "null" as const },
        ),
      ],
      affected_row_count: 0,
      last_insert_rowid: null,
    };
    const store = new GatewayJobsStore(new FakeGateway(() => [row]));
    const job = await store.getJob("dt-x");
    expect(job?.exit_code).toBe(7);
  });
});
