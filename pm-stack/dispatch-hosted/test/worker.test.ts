// Worker-surface tests (#16886). Oracle: the issue's acceptance
// shape — /health answers with version + live D1 reachability; the
// jobs API serves rows only to an authorized caller and fails closed
// (503) when caller auth is unconfigured; the cron handler writes a
// heartbeat and nothing else.
import { describe, expect, test } from "bun:test";
import { sha256Hex } from "../src/auth.ts";
import { JOB_COLUMNS } from "../src/jobs.ts";
import worker, { handleFetch, handleScheduled, type Env } from "../src/index.ts";
import { FakeGateway, JOB_ROW, executeResult } from "./fake-gateway.ts";

const TOKEN = "caller-token-for-tests";

function jobsResponder(rows: Array<Array<string | number | null>>) {
  return (sqls: string[]) =>
    sqls.map((sql) =>
      sql.includes("FROM jobs") ? executeResult([...JOB_COLUMNS], rows) : executeResult(["one"], [[1]]),
    );
}

async function authedEnv(gw: FakeGateway): Promise<Env> {
  const sha = await sha256Hex(TOKEN);
  return {
    D1GW: gw,
    VERSION: "v-test",
    CALLER_TOKEN_SHA256: JSON.stringify({
      [sha]: { label: "test-caller", routes: ["jobs:read"], active: true },
    }),
  };
}

function req(path: string, token?: string, method = "GET"): Request {
  return new Request(`https://pm-dispatch-hosted.developing-today.workers.dev${path}`, {
    method,
    headers: token ? { Authorization: `Bearer ${token}` } : {},
  });
}

describe("GET /health", () => {
  test("200 with version and store reachability when the probe answers", async () => {
    const env = await authedEnv(new FakeGateway(jobsResponder([])));
    const res = await handleFetch(req("/health"), env);
    expect(res.status).toBe(200);
    const body = (await res.json()) as { ok: boolean; service: string; version: string; store: { reachable: boolean } };
    expect(body.ok).toBe(true);
    expect(body.service).toBe("pm-dispatch-hosted");
    expect(body.version).toBe("v-test");
    expect(body.store.reachable).toBe(true);
  });

  test("503 with reachable:false when the store does not answer (or is unbound)", async () => {
    const down = await authedEnv(
      new FakeGateway(() => {
        throw new Error("gateway down");
      }),
    );
    const res = await handleFetch(req("/health"), down);
    expect(res.status).toBe(503);
    const body = (await res.json()) as { ok: boolean; store: { reachable: boolean } };
    expect(body.ok).toBe(false);
    expect(body.store.reachable).toBe(false);

    const unbound = await handleFetch(req("/health"), { VERSION: "v-test" });
    expect(unbound.status).toBe(503);
  });

  test("health answers without any caller token — it is the deploy gate's public marker", async () => {
    const env: Env = { D1GW: new FakeGateway(jobsResponder([])), VERSION: "v-test" };
    expect((await handleFetch(req("/health"), env)).status).toBe(200);
  });
});

describe("GET /version", () => {
  test("reports the stamped version", async () => {
    const res = await handleFetch(req("/version"), { VERSION: "v-test" });
    expect(res.status).toBe(200);
    expect(((await res.json()) as { version: string }).version).toBe("v-test");
  });
});

describe("jobs API auth gate", () => {
  test("503 when caller auth is unconfigured — even with a token presented", async () => {
    const env: Env = { D1GW: new FakeGateway(jobsResponder([JOB_ROW])), VERSION: "v-test" };
    const res = await handleFetch(req("/jobs", TOKEN), env);
    expect(res.status).toBe(503);
  });

  test("401 with no token and with a wrong token", async () => {
    const env = await authedEnv(new FakeGateway(jobsResponder([JOB_ROW])));
    expect((await handleFetch(req("/jobs"), env)).status).toBe(401);
    expect((await handleFetch(req("/jobs", "wrong"), env)).status).toBe(401);
  });
});

describe("GET /jobs", () => {
  test("serves the decoded rows to an authorized caller", async () => {
    const env = await authedEnv(new FakeGateway(jobsResponder([JOB_ROW])));
    const res = await handleFetch(req("/jobs", TOKEN), env);
    expect(res.status).toBe(200);
    const body = (await res.json()) as { count: number; jobs: Array<{ id: string; exit_code: number }> };
    expect(body.count).toBe(1);
    expect(body.jobs[0].id).toBe("dt-abc123");
    expect(body.jobs[0].exit_code).toBe(0);
  });

  test("limit is validated and capped at 200 in the bound argument", async () => {
    const gw = new FakeGateway(jobsResponder([]));
    const env = await authedEnv(gw);
    expect((await handleFetch(req("/jobs?limit=0", TOKEN), env)).status).toBe(400);
    expect((await handleFetch(req("/jobs?limit=abc", TOKEN), env)).status).toBe(400);
    await handleFetch(req("/jobs?limit=9999", TOKEN), env);
    expect(gw.argsOf(0)[0]).toEqual([{ type: "integer", value: "200" }]);
  });

  test("a store failure is a 502, never an empty 200", async () => {
    const env = await authedEnv(new FakeGateway(jobsResponder([])));
    env.D1GW = {
      async pipeline() {
        throw new Error("gateway unreachable");
      },
    };
    const res = await handleFetch(req("/jobs", TOKEN), env);
    expect(res.status).toBe(502);
  });
});

describe("GET /jobs/<id>", () => {
  test("200 with the job, 404 when the store has no such id", async () => {
    const env = await authedEnv(new FakeGateway(jobsResponder([JOB_ROW])));
    const res = await handleFetch(req("/jobs/dt-abc123", TOKEN), env);
    expect(res.status).toBe(200);
    expect(((await res.json()) as { job: { id: string } }).job.id).toBe("dt-abc123");

    const empty = await authedEnv(new FakeGateway(jobsResponder([])));
    expect((await handleFetch(req("/jobs/dt-missing", TOKEN), empty)).status).toBe(404);
  });
});

describe("routing edges", () => {
  test("unknown paths 404 and non-GET on known paths 405", async () => {
    const env = await authedEnv(new FakeGateway(jobsResponder([])));
    expect((await handleFetch(req("/nope"), env)).status).toBe(404);
    expect((await handleFetch(req("/jobs", TOKEN, "POST"), env)).status).toBe(405);
    expect((await handleFetch(req("/health", undefined, "POST"), env)).status).toBe(405);
  });
});

describe("scheduled (Cron Trigger)", () => {
  test("writes exactly one heartbeat pipeline and no jobs-table statement", async () => {
    const gw = new FakeGateway(() => [executeResult([], []), executeResult([], [])]);
    await handleScheduled({ cron: "*/15 * * * *" }, { D1GW: gw });
    expect(gw.calls.length).toBe(1);
    const sqls = gw.allSql();
    expect(sqls.length).toBe(2);
    expect(sqls.every((s) => s.includes("dispatch_hosted_meta"))).toBe(true);
  });

  test("the default export wires fetch and scheduled to the same handlers", async () => {
    const gw = new FakeGateway(jobsResponder([]));
    const env = await authedEnv(gw);
    const res = await worker.fetch(req("/version"), env);
    expect(res.status).toBe(200);
    await worker.scheduled(
      { cron: "*/15 * * * *" },
      { D1GW: new FakeGateway(() => [executeResult([], []), executeResult([], [])]) },
    );
  });
});
