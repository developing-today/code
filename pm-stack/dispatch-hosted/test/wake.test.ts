// Wake-decision slice tests (#16850). Oracles: the design recorded
// on the issue — every queued row is dispatch-due exactly once; a
// dispatched/running row is stale iff provably older than the
// bound; nothing else is ever decided; the single-driver handover
// rule (a live lease held by another driver is never pre-empted)
// holds end to end through the Worker surface against the stateful
// store model.
import { describe, expect, test } from "bun:test";
import { sha256Hex } from "../src/auth.ts";
import { handleFetch, handleScheduled, type Env } from "../src/index.ts";
import type { Job } from "../src/jobs.ts";
import { STALE_AFTER_MS, evaluateWake, leaseHolder, leaseUntilIso, type DriverRow } from "../src/wake.ts";
import { StatefulGateway } from "./fake-gateway.ts";

const NOW = "2026-12-01T21:00:00.000Z";
const OLD = "2026-12-01T10:00:00.000Z"; // 11h before NOW: past the 2h bound
const FRESH = "2026-12-01T20:30:00.000Z"; // 30m before NOW: inside the bound

function job(partial: Partial<Job>): Job {
  return {
    id: "dt-x",
    created_at: FRESH,
    name: "job",
    target_repo: "developing-today/fleet",
    target_ref: "main",
    script: "true",
    status: "queued",
    run_id: null,
    run_url: null,
    exit_code: null,
    output_tail: null,
    updated_at: FRESH,
    submodule: null,
    commands: "true",
    ...partial,
  };
}

describe("evaluateWake", () => {
  test("every queued row is dispatch-due, exactly once each", () => {
    const out = evaluateWake([job({ id: "a" }), job({ id: "b" }), job({ id: "c", status: "succeeded" })], NOW);
    expect(out.evaluated).toBe(3);
    expect(out.dispatch_due).toBe(2);
    expect(out.stale).toBe(0);
    expect(out.decisions).toEqual([
      { job_id: "a", status: "queued", decision: "dispatch-due" },
      { job_id: "b", status: "queued", decision: "dispatch-due" },
    ]);
  });

  test("dispatched/running rows are stale only past the bound", () => {
    const out = evaluateWake(
      [
        job({ id: "old-run", status: "running", updated_at: OLD }),
        job({ id: "fresh-run", status: "running", updated_at: FRESH }),
        job({ id: "old-disp", status: "dispatched", updated_at: OLD }),
        job({ id: "edge", status: "running", updated_at: new Date(Date.parse(NOW) - STALE_AFTER_MS).toISOString() }),
      ],
      NOW,
    );
    expect(out.stale).toBe(2);
    expect(out.decisions.map((d) => d.job_id)).toEqual(["old-run", "old-disp"]);
  });

  test("age falls back to created_at, and an unprovable age is never stale", () => {
    const out = evaluateWake(
      [
        job({ id: "created-old", status: "running", updated_at: null, created_at: OLD }),
        job({ id: "no-stamps", status: "running", updated_at: null, created_at: null }),
        job({ id: "bad-stamp", status: "running", updated_at: "not-a-date", created_at: null }),
      ],
      NOW,
    );
    expect(out.decisions).toEqual([{ job_id: "created-old", status: "running", decision: "stale" }]);
  });

  test("terminal and unrecognized statuses are never decided", () => {
    const out = evaluateWake(
      ["succeeded", "failed", "cancelled", "complete", "", null].map((status, i) =>
        job({ id: `j${i}`, status: status as Job["status"], updated_at: OLD }),
      ),
      NOW,
    );
    expect(out.decisions).toEqual([]);
    expect(out.dispatch_due).toBe(0);
    expect(out.stale).toBe(0);
  });

  test("property sweep: decisions are exactly the queued rows plus the provably-old in-flight rows", () => {
    // Deterministic generator (fixed seed via LCG) over mixed rows;
    // the oracle is the classification restated independently here.
    let seed = 42;
    const rnd = () => {
      seed = (seed * 1103515245 + 12345) % 2147483648;
      return seed / 2147483648;
    };
    const statuses = ["queued", "dispatched", "running", "succeeded", "failed", "weird"];
    for (let trial = 0; trial < 200; trial++) {
      const rows: Job[] = [];
      const n = Math.floor(rnd() * 12);
      for (let i = 0; i < n; i++) {
        const status = statuses[Math.floor(rnd() * statuses.length)];
        const ageMs = Math.floor(rnd() * 6 * 60 * 60 * 1000);
        const stamp = new Date(Date.parse(NOW) - ageMs).toISOString();
        rows.push(job({ id: `t${trial}-${i}`, status, updated_at: stamp, created_at: stamp }));
      }
      const out = evaluateWake(rows, NOW);
      const expected = rows
        .filter(
          (r) =>
            r.status === "queued" ||
            ((r.status === "dispatched" || r.status === "running") &&
              Date.parse(NOW) - Date.parse(r.updated_at!) > STALE_AFTER_MS),
        )
        .map((r) => r.id);
      expect(out.decisions.map((d) => d.job_id)).toEqual(expected);
      expect(out.dispatch_due + out.stale).toBe(out.decisions.length);
    }
  });
});

describe("leaseHolder / leaseUntilIso", () => {
  const row = (partial: Partial<DriverRow>): DriverRow => ({
    id: 1,
    driver: "hosted",
    lease_until: "2026-12-01T21:30:00.000Z",
    ...partial,
  });

  test("a live lease names its driver; a lapsed, empty, or absent lease names nobody", () => {
    expect(leaseHolder(row({}), NOW)).toBe("hosted");
    expect(leaseHolder(row({ lease_until: "2026-12-01T20:59:59.000Z" }), NOW)).toBe(null);
    expect(leaseHolder(row({ driver: null }), NOW)).toBe(null);
    expect(leaseHolder(row({ lease_until: null }), NOW)).toBe(null);
    expect(leaseHolder(null, NOW)).toBe(null);
  });

  test("lease until is now + 2x cadence", () => {
    expect(leaseUntilIso(NOW, 15)).toBe("2026-12-01T21:30:00.000Z");
  });
});

// ---- Worker surface against the stateful store model ----

const TOKEN = "driver-token-for-tests";

async function driverEnv(gw: StatefulGateway): Promise<Env> {
  const sha = await sha256Hex(TOKEN);
  return {
    D1GW: gw,
    VERSION: "v-test",
    CALLER_TOKEN_SHA256: JSON.stringify({
      [sha]: { label: "test-driver", routes: ["jobs:read", "driver:read", "driver:write"], active: true },
    }),
  };
}

function req(path: string, opts: { token?: string; method?: string; body?: unknown } = {}): Request {
  return new Request(`https://pm-dispatch-hosted.developing-today.workers.dev${path}`, {
    method: opts.method ?? "GET",
    headers: {
      ...(opts.token ? { Authorization: `Bearer ${opts.token}` } : {}),
      ...(opts.body !== undefined ? { "content-type": "application/json" } : {}),
    },
    body: opts.body !== undefined ? JSON.stringify(opts.body) : undefined,
  });
}

function jobRow(id: string, status: string, created: string, updated: string): Array<string | number | null> {
  return [
    id,
    created,
    "job",
    "developing-today/fleet",
    "main",
    "true",
    status,
    null,
    null,
    null,
    null,
    updated,
    null,
    "true",
  ];
}

describe("scheduled wake cycle", () => {
  test("a held tick evaluates the store and records exactly one cycle; job rows are only ever read", async () => {
    const gw = new StatefulGateway();
    gw.jobs = [
      jobRow("dt-q1", "queued", FRESH, FRESH),
      jobRow("dt-old", "running", OLD, OLD),
      jobRow("dt-done", "succeeded", OLD, OLD),
    ];
    const env = await driverEnv(gw);
    await handleScheduled({ cron: "*/15 * * * *" }, env);
    expect(gw.cycles.length).toBe(1);
    const cycle = gw.cycles[0];
    expect(cycle.driver).toBe("hosted");
    expect(cycle.evaluated).toBe(2);
    expect(cycle.dispatch_due).toBe(1);
    expect(cycle.stale).toBe(1);
    expect(JSON.parse(cycle.decisions as string)).toEqual([
      { job_id: "dt-q1", status: "queued", decision: "dispatch-due" },
      { job_id: "dt-old", status: "running", decision: "stale" },
    ]);
    expect(gw.meta.get("heartbeat")).toBe("*/15 * * * *");
    const writes = gw.allSql().filter((s) => /^(INSERT|UPDATE|DELETE)/.test(s));
    expect(writes.every((s) => !s.includes("INTO jobs") && !s.includes("UPDATE jobs"))).toBe(true);
  });

  test("a tick under another driver's live lease stands down: no cycle, holder observed", async () => {
    const gw = new StatefulGateway();
    gw.driver = { driver: "laptop", lease_until: "2999-01-01T00:00:00.000Z", claimed_at: OLD, heartbeat_at: OLD };
    const env = await driverEnv(gw);
    await handleScheduled({ cron: "*/15 * * * *" }, env);
    expect(gw.cycles.length).toBe(0);
    const state = JSON.parse(gw.meta.get("wake_state")!);
    expect(state.stood_down).toBe(true);
    expect(state.holder).toBe("laptop");
  });
});

describe("driver door", () => {
  test("claim is refused while another driver holds a live lease, and succeeds after release", async () => {
    const gw = new StatefulGateway();
    const env = await driverEnv(gw);

    const first = await handleFetch(
      req("/driver/claim", { token: TOKEN, method: "POST", body: { driver: "hosted" } }),
      env,
    );
    expect(first.status).toBe(200);
    expect(((await first.json()) as { claimed: boolean }).claimed).toBe(true);

    const second = await handleFetch(
      req("/driver/claim", { token: TOKEN, method: "POST", body: { driver: "laptop" } }),
      env,
    );
    expect(second.status).toBe(409);
    expect(((await second.json()) as { holder: string }).holder).toBe("hosted");

    const release = await handleFetch(
      req("/driver/release", { token: TOKEN, method: "POST", body: { driver: "hosted" } }),
      env,
    );
    expect(release.status).toBe(200);

    const third = await handleFetch(
      req("/driver/claim", { token: TOKEN, method: "POST", body: { driver: "laptop" } }),
      env,
    );
    expect(third.status).toBe(200);
    expect(((await third.json()) as { holder: string }).holder).toBe("laptop");
  });

  test("POST /cycles is accepted only from the lease holder, and /wake-cycles reads it back", async () => {
    const gw = new StatefulGateway();
    const env = await driverEnv(gw);

    const early = await handleFetch(
      req("/cycles", {
        token: TOKEN,
        method: "POST",
        body: { driver: "laptop", cycle_id: "lap-1", started_at: NOW, evaluated: 0, dispatch_due: 0, stale: 0 },
      }),
      env,
    );
    expect(early.status).toBe(409);

    await handleFetch(req("/driver/claim", { token: TOKEN, method: "POST", body: { driver: "laptop" } }), env);
    const ok = await handleFetch(
      req("/cycles", {
        token: TOKEN,
        method: "POST",
        body: {
          driver: "laptop",
          cycle_id: "lap-1",
          started_at: NOW,
          finished_at: NOW,
          evaluated: 3,
          dispatch_due: 1,
          stale: 0,
          decisions: [{ job_id: "dt-q1", status: "queued", decision: "dispatch-due" }],
          notes: "fallback driver cycle",
        },
      }),
      env,
    );
    expect(ok.status).toBe(201);

    const list = await handleFetch(req("/wake-cycles", { token: TOKEN }), env);
    expect(list.status).toBe(200);
    const body = (await list.json()) as { cycles: Array<{ cycle_id: string; driver: string }> };
    expect(body.cycles).toEqual([expect.objectContaining({ cycle_id: "lap-1", driver: "laptop" })]);

    const dup = await handleFetch(
      req("/cycles", {
        token: TOKEN,
        method: "POST",
        body: { driver: "laptop", cycle_id: "lap-1", started_at: NOW, evaluated: 0, dispatch_due: 0, stale: 0 },
      }),
      env,
    );
    expect(dup.status).toBe(409);
  });

  test("the driver door fails closed like every other door", async () => {
    const gw = new StatefulGateway();
    const unconfigured: Env = { D1GW: gw, VERSION: "v-test" };
    expect((await handleFetch(req("/driver", { token: TOKEN }), unconfigured)).status).toBe(503);
    const env = await driverEnv(gw);
    expect((await handleFetch(req("/driver"), env)).status).toBe(401);
    expect((await handleFetch(req("/driver", { token: "wrong" }), env)).status).toBe(401);

    const readOnlySha = await sha256Hex("read-only-token");
    const readOnly: Env = {
      D1GW: gw,
      VERSION: "v-test",
      CALLER_TOKEN_SHA256: JSON.stringify({
        [readOnlySha]: { label: "ro", routes: ["jobs:read"], active: true },
      }),
    };
    expect((await handleFetch(req("/driver", { token: "read-only-token" }), readOnly)).status).toBe(401);
    expect(
      (
        await handleFetch(
          req("/driver/claim", { token: "read-only-token", method: "POST", body: { driver: "x" } }),
          readOnly,
        )
      ).status,
    ).toBe(401);
  });

  test("GET /driver reports the holder computed from the stored lease", async () => {
    const gw = new StatefulGateway();
    gw.driver = { driver: "laptop", lease_until: "2999-01-01T00:00:00.000Z", claimed_at: OLD, heartbeat_at: OLD };
    const env = await driverEnv(gw);
    const res = await handleFetch(req("/driver", { token: TOKEN }), env);
    expect(res.status).toBe(200);
    const body = (await res.json()) as { holder: string | null };
    expect(body.holder).toBe("laptop");
  });
});
