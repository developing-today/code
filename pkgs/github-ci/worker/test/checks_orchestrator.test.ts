import { env as bindings } from "cloudflare:workers";
// @ts-expect-error The production D1 gateway module is plain JavaScript.
import { pipeline } from "../../../d1-gateway/worker/src/hrana.js";
import { describe, expect, it, beforeAll, beforeEach } from "vitest";
import { configureTursoGateway, type D1Gateway, type TursoArg } from "../src/turso";
import {
  CHECK_ORCHESTRATOR_WORKFLOW_FILE,
  CHECK_RUNS_DDL,
  DEFAULT_BLACKSMITH_FALLBACK_MS,
  getEnrolledCheckRepos,
  orchestrateCheckDispatch,
  reconcileCheckOnWorkflowRun,
  reportManualCheckRun,
  runCheckReconcilerSweep,
  selectRunner,
  type CheckOrchestratorEnv,
  type CheckRunRecord,
} from "../src/checks_orchestrator";

const NOW = new Date("2026-12-28T08:00:00.000Z");

const t = (v: string | null): TursoArg => (v === null ? { type: "null" } : { type: "text", value: v });
const i = (v: number | null): TursoArg => (v === null ? { type: "null" } : { type: "integer", value: String(v) });

class FakeCheckDb {
  rows = new Map<string, CheckRunRecord>();

  async pipeline(_db: string, body: unknown): Promise<{ results: unknown[] }> {
    const requests = (body as { requests: { type: string; stmt?: { sql: string; args?: TursoArg[] } }[] }).requests;
    const results: unknown[] = [];
    for (const req of requests) {
      if (req.type === "close" || !req.stmt) {
        results.push({ type: "success" });
        continue;
      }
      const sql = req.stmt.sql.trim();
      const args = req.stmt.args ?? [];
      const val = (idx: number): string | null => {
        const a = args[idx];
        return !a || a.type === "null" ? null : "value" in a ? String(a.value) : null;
      };
      const num = (idx: number): number | null => {
        const v = val(idx);
        return v === null ? null : Number(v);
      };

      if (sql.startsWith("CREATE TABLE")) {
        results.push({ type: "ok", response: { type: "execute", result: { rows: [] } } });
      } else if (sql.startsWith("INSERT INTO github_app_check_runs")) {
        const rec: CheckRunRecord = {
          dispatch_id: val(0)!,
          repo: val(1)!,
          head_sha: val(2)!,
          head_branch: val(3),
          pr_number: num(4),
          profile: val(5)!,
          trigger_source: val(6)!,
          runner: val(7) === "blacksmith" ? "blacksmith" : "github",
          fallback_used: num(8) ?? 0,
          check_run_id: num(9),
          workflow_run_id: num(10),
          status: val(11)!,
          conclusion: val(12),
          dispatched_at: val(13)!,
          updated_at: val(14)!,
        };
        this.rows.set(rec.dispatch_id, rec);
        results.push({ type: "ok", response: { type: "execute", result: { rows: [] } } });
      } else if (sql.startsWith("SELECT") && sql.includes("WHERE dispatch_id = ?")) {
        const found = this.rows.get(val(0) ?? "");
        results.push({
          type: "ok",
          response: { type: "execute", result: { rows: found ? [toRow(found)] : [] } },
        });
      } else if (sql.startsWith("SELECT") && sql.includes("WHERE workflow_run_id = ?")) {
        const target = num(0);
        const found = [...this.rows.values()].find((r) => r.workflow_run_id === target);
        results.push({
          type: "ok",
          response: { type: "execute", result: { rows: found ? [toRow(found)] : [] } },
        });
      } else if (sql.startsWith("SELECT") && sql.includes("WHERE status IN")) {
        const found = [...this.rows.values()].filter((r) => r.status === "queued" || r.status === "in_progress");
        results.push({
          type: "ok",
          response: { type: "execute", result: { rows: found.map(toRow) } },
        });
      } else {
        results.push({ type: "ok", response: { type: "execute", result: { rows: [] } } });
      }
    }
    return { results };
  }
}

function toRow(r: CheckRunRecord): TursoArg[] {
  return [
    t(r.dispatch_id),
    t(r.repo),
    t(r.head_sha),
    t(r.head_branch),
    i(r.pr_number),
    t(r.profile),
    t(r.trigger_source),
    t(r.runner),
    i(r.fallback_used),
    i(r.check_run_id),
    i(r.workflow_run_id),
    t(r.status),
    t(r.conclusion),
    t(r.dispatched_at),
    t(r.updated_at),
  ];
}

let testKeyB64 = "";
beforeAll(async () => {
  const pair = (await crypto.subtle.generateKey(
    { name: "RSASSA-PKCS1-v1_5", modulusLength: 2048, publicExponent: new Uint8Array([1, 0, 1]), hash: "SHA-256" },
    true,
    ["sign", "verify"],
  )) as CryptoKeyPair;
  const pkcs8 = new Uint8Array((await crypto.subtle.exportKey("pkcs8", pair.privateKey)) as ArrayBuffer);
  let bin = "";
  for (const b of pkcs8) bin += String.fromCharCode(b);
  testKeyB64 = btoa(bin);
});

function makeEnv(db: FakeCheckDb, extra: Partial<CheckOrchestratorEnv> = {}): CheckOrchestratorEnv {
  configureTursoGateway({ pipeline: (d, b) => db.pipeline(d, b) } as D1Gateway);
  return {
    TURSO_QUEUE_URL: "d1gw://fleet-queue",
    TURSO_QUEUE_TOKEN: "tok",
    GITHUB_APP_ID: "5612056",
    GITHUB_APP_PRIVATE_KEY_PKCS8: testKeyB64,
    GITHUB_APP_INSTALLATION_IDS: "101,102,103",
    ...extra,
  };
}

function jsonResp(body: unknown, status = 200): Response {
  return new Response(body === null ? null : JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json" },
  });
}

function baseGitHubMock(
  handler: (url: string, init?: RequestInit) => Response | Promise<Response> | null,
): (url: string, init?: RequestInit) => Promise<Response> {
  const owners: Record<string, string> = {
    "101": "developing-today",
    "102": "developing-today-forks",
    "103": "dezren39",
  };
  return async (url, init) => {
    const custom = await handler(url, init);
    if (custom) return custom;
    const instMatch = /\/app\/installations\/(\d+)$/.exec(url);
    if (instMatch && owners[instMatch[1]]) {
      return jsonResp({ account: { login: owners[instMatch[1]] } });
    }
    if (/\/app\/installations\/\d+\/access_tokens$/.test(url)) {
      return jsonResp({ token: "ghs_test", expires_at: "2099-01-01T00:00:00Z" }, 201);
    }
    return jsonResp({}, 404);
  };
}

describe("selectRunner", () => {
  // Oracle: P0-7 / #37008 Blacksmith-first placement policy (superseding #34917/#34932/#37192) —
  // explicit "blacksmith"/"github" overrides always win; otherwise "auto"/unset selects "blacksmith"
  // for developing-today/* and developing-today-forks/* and "github" for dezren39/* and any other owner.
  it("selects blacksmith for developing-today/* and developing-today-forks/* and github for dezren39/* on auto/unset", () => {
    for (const requested of [undefined, null, "", "auto", "  AUTO  "]) {
      expect(selectRunner("developing-today/code", requested)).toBe("blacksmith");
      expect(selectRunner("developing-today-forks/openchamber", requested)).toBe("blacksmith");
      expect(selectRunner("dezren39/darwin-nix", requested)).toBe("github");
      expect(selectRunner("external-org/repo", requested)).toBe("github");
    }
  });

  it("honors explicit blacksmith and github overrides regardless of owner", () => {
    for (const repo of ["developing-today/code", "developing-today-forks/openchamber", "dezren39/darwin-nix"]) {
      expect(selectRunner(repo, "blacksmith")).toBe("blacksmith");
      expect(selectRunner(repo, " Blacksmith ")).toBe("blacksmith");
      expect(selectRunner(repo, "github")).toBe("github");
      expect(selectRunner(repo, " GITHUB ")).toBe("github");
    }
  });
});

describe("getEnrolledCheckRepos", () => {
  // Oracle: P1-11 3-org check orchestrator rollout — default enrollment spans
  // developing-today/*, developing-today-forks/*, and dezren39/* via FLEET_REPOS,
  // while CHECK_ORCHESTRATOR_REPOS overrides the set when non-empty.
  it("enrolls active repos across all 3 orgs by default", () => {
    const db = new FakeCheckDb();
    const enrolled = getEnrolledCheckRepos(makeEnv(db));
    for (const repo of [
      "developing-today/code",
      "developing-today/hardware-doc",
      "developing-today-forks/openchamber",
      "developing-today-forks/kaneo",
      "dezren39/darwin-nix",
      "dezren39/magic-nix-cache",
    ]) {
      expect(enrolled.has(repo)).toBe(true);
    }
    expect(enrolled.has("unlisted/repo")).toBe(false);
  });

  it("honors explicit CHECK_ORCHESTRATOR_REPOS allowlist override", () => {
    const db = new FakeCheckDb();
    const enrolled = getEnrolledCheckRepos(
      makeEnv(db, { CHECK_ORCHESTRATOR_REPOS: "dezren39/nix, developing-today/code" }),
    );
    expect([...enrolled]).toEqual(["dezren39/nix", "developing-today/code"]);
  });
});

describe("orchestrateCheckDispatch", () => {
  // Oracle: P0-7 / #37008 Blacksmith-first dispatch (superseding #34917/#34932/#37192) —
  // developing-today/* and developing-today-forks/* dispatch with runner="blacksmith" by default,
  // dezren39/* dispatches with runner="github", and explicit requestedRunner overrides are forwarded.
  it.each([
    { repo: "developing-today/code", requestedRunner: undefined, expectedRunner: "blacksmith" as const },
    { repo: "developing-today/code", requestedRunner: "auto", expectedRunner: "blacksmith" as const },
    { repo: "developing-today/code", requestedRunner: "github", expectedRunner: "github" as const },
    { repo: "developing-today-forks/openchamber", requestedRunner: "auto", expectedRunner: "blacksmith" as const },
    { repo: "developing-today-forks/openchamber", requestedRunner: "github", expectedRunner: "github" as const },
    { repo: "dezren39/darwin-nix", requestedRunner: undefined, expectedRunner: "github" as const },
    { repo: "dezren39/darwin-nix", requestedRunner: "blacksmith", expectedRunner: "blacksmith" as const },
  ])(
    "creates a Check Run and dispatches $expectedRunner for $repo (requested=$requestedRunner)",
    async ({ repo, requestedRunner, expectedRunner }) => {
      const db = new FakeCheckDb();
      const env = makeEnv(db);
      let dispatchedBody: { inputs: Record<string, string> } | undefined;
      const fetchFn = baseGitHubMock((url, init) => {
        if (url.endsWith(`/repos/${repo}/check-runs`) && init?.method === "POST") {
          return jsonResp({ id: 777 }, 201);
        }
        if (url.includes(`/actions/workflows/${CHECK_ORCHESTRATOR_WORKFLOW_FILE}/dispatches`)) {
          dispatchedBody = JSON.parse(String(init?.body)) as { inputs: Record<string, string> };
          if (!["auto", "blacksmith", "github"].includes(dispatchedBody.inputs.runner)) {
            return jsonResp({ message: "Invalid runner choice" }, 422);
          }
          return new Response(null, { status: 204 });
        }
        return null;
      });

      const res = await orchestrateCheckDispatch(
        env,
        {
          repo,
          headSha: "abcdef1234567",
          headBranch: "feat/x",
          requestedRunner,
          triggerSource: "webhook:push",
        },
        { now: NOW, fetchFn },
      );
      expect(res.ok).toBe(true);
      expect(res.runner).toBe(expectedRunner);
      expect(res.checkRunId).toBe(777);
      expect(res.dispatched).toBe(true);
      expect(dispatchedBody).toBeDefined();
      expect(dispatchedBody!.inputs.runner).toBe(expectedRunner);
      expect(db.rows.size).toBe(1);
      expect([...db.rows.values()][0].runner).toBe(expectedRunner);
    },
  );

  it("handles 403 checks_write_missing gracefully and still dispatches", async () => {
    const db = new FakeCheckDb();
    const env = makeEnv(db);
    const fetchFn = baseGitHubMock((url, init) => {
      if (url.endsWith("/repos/developing-today/code/check-runs") && init?.method === "POST") {
        return jsonResp({ message: "Resource not accessible by integration" }, 403);
      }
      if (url.includes(`/actions/workflows/${CHECK_ORCHESTRATOR_WORKFLOW_FILE}/dispatches`)) {
        return new Response(null, { status: 204 });
      }
      return null;
    });

    const res = await orchestrateCheckDispatch(
      env,
      { repo: "developing-today/code", headSha: "1234567890", triggerSource: "admin:dispatch" },
      { now: NOW, fetchFn },
    );
    expect(res.ok).toBe(true);
    expect(res.checkRunId).toBeNull();
    expect(res.permissionWarning).toBe("checks_write_missing");
  });
});

describe("reconcileCheckOnWorkflowRun", () => {
  it("marks Check Run success and failure with job details", async () => {
    const db = new FakeCheckDb();
    const env = makeEnv(db);
    const dispatchId = "chk-abcdef1-1000-aa";
    db.rows.set(dispatchId, {
      dispatch_id: dispatchId,
      repo: "developing-today/code",
      head_sha: "abcdef1234567",
      head_branch: "main",
      pr_number: null,
      profile: "auto",
      trigger_source: "webhook:push",
      runner: "blacksmith",
      fallback_used: 0,
      check_run_id: 555,
      workflow_run_id: 9001,
      status: "in_progress",
      conclusion: null,
      dispatched_at: NOW.toISOString(),
      updated_at: NOW.toISOString(),
    });

    let patched: { conclusion: string; output: { summary: string } } | undefined;
    const fetchFn = baseGitHubMock((url, init) => {
      if (url.endsWith("/actions/runs/9001/jobs")) {
        return jsonResp({
          jobs: [
            {
              name: "run auto",
              conclusion: "failure",
              steps: [{ name: "Run check profile", conclusion: "failure" }],
            },
          ],
        });
      }
      if (url.endsWith("/repos/developing-today/code/check-runs/555") && init?.method === "PATCH") {
        patched = JSON.parse(String(init.body)) as { conclusion: string; output: { summary: string } };
        return jsonResp({ id: 555 });
      }
      return null;
    });

    const out = await reconcileCheckOnWorkflowRun(
      env,
      {
        action: "completed",
        workflow_run: {
          id: 9001,
          name: `fleet-check-orchestrator ${dispatchId}`,
          display_title: `fleet-check-orchestrator ${dispatchId}`,
          conclusion: "failure",
          html_url: "https://github.com/developing-today/code/actions/runs/9001",
        },
      },
      { now: NOW, fetchFn },
    );
    expect(out.handled).toBe(true);
    expect(out.action).toBe("completed");
    expect(patched).toBeDefined();
    expect(patched!.conclusion).toBe("failure");
    expect(patched!.output.summary).toContain("Run check profile");
    expect(db.rows.get(dispatchId)?.status).toBe("completed");
  });

  it("falls back once from blacksmith to github on startup_failure", async () => {
    const db = new FakeCheckDb();
    const env = makeEnv(db);
    const dispatchId = "chk-abcdef1-2000-bb";
    db.rows.set(dispatchId, {
      dispatch_id: dispatchId,
      repo: "developing-today/code",
      head_sha: "abcdef1234567",
      head_branch: "main",
      pr_number: null,
      profile: "auto",
      trigger_source: "webhook:push",
      runner: "blacksmith",
      fallback_used: 0,
      check_run_id: 556,
      workflow_run_id: 9002,
      status: "in_progress",
      conclusion: null,
      dispatched_at: NOW.toISOString(),
      updated_at: NOW.toISOString(),
    });

    let fallbackRunner = "";
    const fetchFn = baseGitHubMock((url, init) => {
      if (url.endsWith("/actions/runs/9002/cancel")) return jsonResp({}, 202);
      if (url.includes(`/actions/workflows/${CHECK_ORCHESTRATOR_WORKFLOW_FILE}/dispatches`)) {
        const body = JSON.parse(String(init?.body)) as { inputs: { runner: string } };
        fallbackRunner = body.inputs.runner;
        return new Response(null, { status: 204 });
      }
      if (url.endsWith("/repos/developing-today/code/check-runs/556") && init?.method === "PATCH") {
        return jsonResp({ id: 556 });
      }
      return null;
    });

    const out = await reconcileCheckOnWorkflowRun(
      env,
      {
        action: "completed",
        workflow_run: {
          id: 9002,
          name: `fleet-check-orchestrator ${dispatchId}`,
          conclusion: "startup_failure",
        },
      },
      { now: NOW, fetchFn },
    );
    expect(out.action).toBe("fallback");
    expect(fallbackRunner).toBe("github");
    expect(db.rows.get(dispatchId)?.runner).toBe("github");
    expect(db.rows.get(dispatchId)?.fallback_used).toBe(1);
  });
});

describe("runCheckReconcilerSweep", () => {
  it("cancels stuck queued blacksmith run after threshold and falls back to github once", async () => {
    const db = new FakeCheckDb();
    const env = makeEnv(db);
    const dispatchId = "chk-abcdef1-3000-cc";
    const oldTime = new Date(NOW.getTime() - DEFAULT_BLACKSMITH_FALLBACK_MS - 60_000).toISOString();
    db.rows.set(dispatchId, {
      dispatch_id: dispatchId,
      repo: "developing-today/code",
      head_sha: "abcdef1234567",
      head_branch: "main",
      pr_number: null,
      profile: "auto",
      trigger_source: "webhook:push",
      runner: "blacksmith",
      fallback_used: 0,
      check_run_id: 557,
      workflow_run_id: null,
      status: "queued",
      conclusion: null,
      dispatched_at: oldTime,
      updated_at: oldTime,
    });

    let cancelled = false;
    let redispatchedRunner = "";
    const fetchFn = baseGitHubMock((url, init) => {
      if (url.includes(`/actions/workflows/${CHECK_ORCHESTRATOR_WORKFLOW_FILE}/runs`)) {
        return jsonResp({
          workflow_runs: [{ id: 9003, display_title: `fleet-check-orchestrator ${dispatchId}`, status: "queued" }],
        });
      }
      if (url.endsWith("/actions/runs/9003/cancel")) {
        cancelled = true;
        return jsonResp({}, 202);
      }
      if (url.includes(`/actions/workflows/${CHECK_ORCHESTRATOR_WORKFLOW_FILE}/dispatches`)) {
        const body = JSON.parse(String(init?.body)) as { inputs: { runner: string } };
        redispatchedRunner = body.inputs.runner;
        return new Response(null, { status: 204 });
      }
      if (url.endsWith("/repos/developing-today/code/check-runs/557") && init?.method === "PATCH") {
        return jsonResp({ id: 557 });
      }
      return null;
    });

    const summary = await runCheckReconcilerSweep(env, { now: NOW, fetchFn });
    expect(summary.linked).toBe(1);
    expect(summary.fallbacks).toBe(1);
    expect(cancelled).toBe(true);
    expect(redispatchedRunner).toBe("github");
    expect(db.rows.get(dispatchId)?.fallback_used).toBe(1);
  });

  it("triggers fallback when parent workflow_run is in_progress past threshold but downstream execute job is still queued (oracle: Blacksmith queued-job fallback after resolve)", async () => {
    const db = new FakeCheckDb();
    const env = makeEnv(db);
    const dispatchId = "chk-abcdef1-3001-dd";
    const oldTime = new Date(NOW.getTime() - DEFAULT_BLACKSMITH_FALLBACK_MS - 60_000).toISOString();
    db.rows.set(dispatchId, {
      dispatch_id: dispatchId,
      repo: "developing-today/code",
      head_sha: "abcdef1234567",
      head_branch: "main",
      pr_number: null,
      profile: "auto",
      trigger_source: "webhook:push",
      runner: "blacksmith",
      fallback_used: 0,
      check_run_id: 558,
      workflow_run_id: 9004,
      status: "in_progress",
      conclusion: null,
      dispatched_at: oldTime,
      updated_at: oldTime,
    });

    let cancelled = false;
    let redispatchedRunner = "";
    const fetchFn = baseGitHubMock((url, init) => {
      if (url.includes(`/actions/workflows/${CHECK_ORCHESTRATOR_WORKFLOW_FILE}/runs`)) {
        return jsonResp({
          workflow_runs: [{ id: 9004, display_title: `fleet-check-orchestrator ${dispatchId}`, status: "in_progress" }],
        });
      }
      if (url.includes("/actions/runs/9004/jobs")) {
        return jsonResp({
          jobs: [
            { name: "resolve", status: "completed", conclusion: "success" },
            { name: "execute", status: "queued" },
          ],
        });
      }
      if (url.endsWith("/actions/runs/9004/cancel")) {
        cancelled = true;
        return jsonResp({}, 202);
      }
      if (url.includes(`/actions/workflows/${CHECK_ORCHESTRATOR_WORKFLOW_FILE}/dispatches`)) {
        const body = JSON.parse(String(init?.body)) as { inputs: { runner: string } };
        redispatchedRunner = body.inputs.runner;
        return new Response(null, { status: 204 });
      }
      if (url.endsWith("/repos/developing-today/code/check-runs/558") && init?.method === "PATCH") {
        return jsonResp({ id: 558 });
      }
      return null;
    });

    const summary = await runCheckReconcilerSweep(env, { now: NOW, fetchFn });
    expect(summary.fallbacks).toBe(1);
    expect(cancelled).toBe(true);
    expect(redispatchedRunner).toBe("github");
    expect(db.rows.get(dispatchId)?.runner).toBe("github");
    expect(db.rows.get(dispatchId)?.fallback_used).toBe(1);
  });

  it("does not trigger fallback when parent workflow_run is in_progress past threshold and downstream execute job is already in_progress (oracle: active Blacksmith job must not be cancelled)", async () => {
    const db = new FakeCheckDb();
    const env = makeEnv(db);
    const dispatchId = "chk-abcdef1-3002-ee";
    const oldTime = new Date(NOW.getTime() - DEFAULT_BLACKSMITH_FALLBACK_MS - 60_000).toISOString();
    db.rows.set(dispatchId, {
      dispatch_id: dispatchId,
      repo: "developing-today/code",
      head_sha: "abcdef1234567",
      head_branch: "main",
      pr_number: null,
      profile: "auto",
      trigger_source: "webhook:push",
      runner: "blacksmith",
      fallback_used: 0,
      check_run_id: 559,
      workflow_run_id: 9005,
      status: "in_progress",
      conclusion: null,
      dispatched_at: oldTime,
      updated_at: oldTime,
    });

    let cancelled = false;
    let redispatched = false;
    const fetchFn = baseGitHubMock((url) => {
      if (url.includes(`/actions/workflows/${CHECK_ORCHESTRATOR_WORKFLOW_FILE}/runs`)) {
        return jsonResp({
          workflow_runs: [{ id: 9005, display_title: `fleet-check-orchestrator ${dispatchId}`, status: "in_progress" }],
        });
      }
      if (url.includes("/actions/runs/9005/jobs")) {
        return jsonResp({
          jobs: [
            { name: "resolve", status: "completed", conclusion: "success" },
            { name: "execute", status: "in_progress" },
          ],
        });
      }
      if (url.endsWith("/actions/runs/9005/cancel")) {
        cancelled = true;
        return jsonResp({}, 202);
      }
      if (url.includes(`/actions/workflows/${CHECK_ORCHESTRATOR_WORKFLOW_FILE}/dispatches`)) {
        redispatched = true;
        return new Response(null, { status: 204 });
      }
      return null;
    });

    const summary = await runCheckReconcilerSweep(env, { now: NOW, fetchFn });
    expect(summary.fallbacks).toBe(0);
    expect(summary.waiting).toBe(1);
    expect(cancelled).toBe(false);
    expect(redispatched).toBe(false);
    expect(db.rows.get(dispatchId)?.runner).toBe("blacksmith");
    expect(db.rows.get(dispatchId)?.fallback_used).toBe(0);
  });
});

describe("reportManualCheckRun", () => {
  it("creates a completed Check Run via GitHub App for manual dispatches", async () => {
    const db = new FakeCheckDb();
    const env = makeEnv(db);
    let posted: { conclusion: string } | undefined;
    const fetchFn = baseGitHubMock((url, init) => {
      if (url.endsWith("/repos/dezren39/darwin-nix/check-runs") && init?.method === "POST") {
        posted = JSON.parse(String(init.body)) as { conclusion: string };
        return jsonResp({ id: 888 }, 201);
      }
      return null;
    });

    const res = await reportManualCheckRun(
      env,
      {
        repo: "dezren39/darwin-nix",
        sha: "deadbeef12345",
        profile: "auto",
        status: "completed",
        conclusion: "success",
      },
      { now: NOW, fetchFn },
    );
    expect(res.ok).toBe(true);
    expect(res.checkRunId).toBe(888);
    expect(posted).toBeDefined();
    expect(posted!.conclusion).toBe("success");
  });
});

describe("automatic checks through the D1 queue gateway", () => {
  const db = (bindings as unknown as { CHECK_TEST_DB: D1Database }).CHECK_TEST_DB;
  beforeEach(async () => {
    await db.prepare(CHECK_RUNS_DDL).run();
    await db.prepare("DELETE FROM github_app_check_runs").run();
  });

  function harness(earlyCompletion: "completed" | "queued" | null = null) {
    const env = makeEnv(new FakeCheckDb());
    configureTursoGateway({ pipeline: (_, body) => pipeline(db, body) });
    let checks = 0;
    const runs: string[] = [];
    const patches: string[] = [];
    let response: number | Error = 204;
    const fetchFn: ReturnType<typeof baseGitHubMock> = baseGitHubMock((url, init) => {
      if (url.endsWith("/check-runs") && init?.method === "POST") return jsonResp({ id: ++checks }, 201);
      if (url.includes("/check-runs/") && init?.method === "PATCH") {
        patches.push(JSON.parse(String(init.body)).conclusion);
        return jsonResp({});
      }
      if (url.endsWith("/dispatches")) {
        runs.push(JSON.parse(String(init?.body)).inputs.ref);
        if (earlyCompletion) {
          const title = "fleet-check-orchestrator " + JSON.parse(String(init?.body)).inputs.dispatch_id;
          return reconcileCheckOnWorkflowRun(
            env,
            {
              action: earlyCompletion,
              workflow_run: {
                id: 4545,
                name: title,
                display_title: title,
                status: earlyCompletion,
                conclusion: earlyCompletion === "completed" ? "success" : null,
              },
            },
            { now: NOW, fetchFn },
          ).then((result) => {
            expect(result.action).toBe(earlyCompletion === "completed" ? "completed" : "linked");
            if (response instanceof Error) throw response;
            return new Response(null, { status: response });
          });
        }
        if (response instanceof Error) throw response;
        return new Response(null, { status: response });
      }
      return null;
    });
    const push = {
      repo: "developing-today/code",
      headSha: "a".repeat(40),
      headBranch: "refs/heads/feat/one",
      triggerSource: "webhook:push",
    };
    const pr = {
      ...push,
      headBranch: "feat/one",
      headRepo: push.repo,
      prNumber: 32,
      triggerSource: "webhook:pull_request:synchronize",
    };
    const send = (input: Parameters<typeof orchestrateCheckDispatch>[1], seconds = 0) =>
      orchestrateCheckDispatch(env, input, { fetchFn, now: new Date(+NOW + seconds * 1000) });
    return {
      db,
      send,
      runs,
      patches,
      push,
      pr,
      checks: () => checks,
      respond: (value: number | Error) => {
        response = value;
      },
    };
  }

  it("coalesces simultaneous push and PR callbacks before creating either GitHub object", async () => {
    const h = harness();
    const results = await Promise.all([h.send(h.push), h.send(h.pr), h.send(h.push)]);
    expect(results.filter((r) => r.dispatched)).toHaveLength(1);
    expect(results.every((r) => r.ok)).toBe(true);
    expect(h.checks()).toBe(1);
    expect(h.runs).toEqual(["refs/heads/feat/one"]);
    expect(
      await h.db
        .prepare("SELECT status, check_run_id FROM github_app_check_runs")
        .all()
        .then((r) => r.results),
    ).toEqual([{ status: "queued", check_run_id: 1 }]);
  });

  it("handles PR first, release on completion, same-second rollback and stale dispatches", async () => {
    const h = harness();
    const opened = { ...h.pr, triggerSource: "webhook:pull_request:opened" };
    expect((await h.send(opened)).dispatched).toBe(true);
    expect((await h.send(h.push, 10)).dispatched).toBe(false);
    expect((await h.send({ ...h.push, headSha: "b".repeat(40) }, 11)).dispatched).toBe(true);
    expect((await h.send(h.push, 11)).dispatched).toBe(true);
    expect((await h.send(h.pr, 130)).dispatched).toBe(false);
    expect((await h.send(h.pr, 131)).dispatched).toBe(true);
    await h.db.prepare("UPDATE github_app_check_runs SET status = 'completed'").run();
    expect((await h.send(h.push, 132)).dispatched).toBe(true);
    expect(h.runs).toHaveLength(5);
  });

  it("preserves separate refs, repos, manual checks, commands, forks, tags and PR reopens", async () => {
    const h = harness();
    const inputs = [
      h.push,
      { ...h.push, headBranch: "refs/heads/other" },
      { ...h.push, repo: "dezren39/nix" },
      { ...h.push, profile: "full" },
      { ...h.push, command: "true" },
      { ...h.push, headBranch: "refs/tags/feat/one" },
      { ...h.pr, headRepo: "fork/nix" },
      { ...h.pr, headRepo: undefined },
      { ...h.pr, triggerSource: "webhook:pull_request:reopened" },
      { ...h.pr, triggerSource: "admin:dispatch" },
    ];
    for (const input of inputs) expect((await h.send(input)).dispatched).toBe(true);
    expect(h.checks()).toBe(inputs.length);
    expect(h.runs).toHaveLength(inputs.length);
  });

  it("links a completion that arrives before the dispatch HTTP response", async () => {
    const h = harness("completed");
    expect((await h.send(h.push)).dispatched).toBe(true);
    expect(h.patches).toEqual(["success"]);
    expect(
      await db.prepare("SELECT status, conclusion, check_run_id, workflow_run_id FROM github_app_check_runs").first(),
    ).toEqual({ status: "completed", conclusion: "success", check_run_id: 1, workflow_run_id: 4545 });
  });

  it.each(["completed", "queued"] as const)(
    "preserves a %s callback when dispatch acknowledgement is lost",
    async (status) => {
      const h = harness(status);
      h.respond(new Error("lost acknowledgement"));
      await expect(h.send(h.push)).rejects.toThrow("lost acknowledgement");
      expect(h.patches).toEqual(status === "completed" ? ["success"] : []);
      expect(
        await db.prepare("SELECT status, conclusion, check_run_id, workflow_run_id FROM github_app_check_runs").first(),
      ).toEqual({
        status,
        conclusion: status === "completed" ? "success" : null,
        check_run_id: 1,
        workflow_run_id: 4545,
      });
    },
  );

  it("fails refused and interrupted checks and immediately admits retry", async () => {
    const h = harness();
    h.respond(422);
    expect((await h.send(h.push)).error).toBe("workflow_dispatch_http_422");
    h.respond(new Error("dispatch disconnected"));
    await expect(h.send(h.pr)).rejects.toThrow("dispatch disconnected");
    h.respond(204);
    expect((await h.send(h.push)).dispatched).toBe(true);
    expect(h.patches).toEqual(["failure", "failure"]);
    expect(h.checks()).toBe(3);
  });
});
