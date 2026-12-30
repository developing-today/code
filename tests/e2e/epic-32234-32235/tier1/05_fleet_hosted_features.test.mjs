// Tier 1 — Feature Coverage: M5 (fleet-hosted typed fleet.* MCP tools, F23–F27)
// Invokes real pkgs/fleet/hosted-worker/src/worker.ts fetch() against
// SqliteD1Database, GitHubSimulator, and real fleet-git-rehost Worker (or stub).

import assert from "node:assert/strict";
import { join } from "node:path";
import { describe, it } from "node:test";
import {
  FakeR2Bucket,
  SqliteD1Database,
  generateRsaFixture,
  installFetchRouter,
  makeFleetHostedTenancy,
} from "../harness/fakes.mjs";
import { GitHubSimulator } from "../harness/github_sim.mjs";
import { importWorker, resolveM3Root, resolveM5Root } from "../harness/paths.mjs";

const M5_ROOT = resolveM5Root();
const M3_ROOT = resolveM3Root();
const SERVICE_TOKEN = "e2e-fleet-hosted-svc-token-0123456789abcdef";
const BINDING_ID = "0123456789abcdef0123456789abcdef";
const REPO = "developing-today/code";

function fullCaller(overrides = {}) {
  return {
    agent_id: "agt_t1_001",
    seat: "e2e-seat-01",
    scopes: ["fleet:read", "fleet:queue", "fleet:test", "fleet:pr:write", "fleet:pr:merge"],
    repos: [REPO],
    capabilities: ["fleet.*"],
    ...overrides,
  };
}

describe("Tier 1 / M5 fleet-hosted features (F23–F27)", { skip: M5_ROOT ? false : "M5 worktree not found" }, () => {
  it("F23–F27: tools list, enrollment status, repo reads, queue enqueue/readback, test dispatch/status/logs, PR create/update/comment/merge", async () => {
    // Oracle: PROJECT.md IC-3 response envelope, readback consistency, expected-SHA merge succeeds.
    const worker = await importWorker(join(M5_ROOT, "pkgs/fleet/hosted-worker/src/worker.ts"));
    const rehostWorker = M3_ROOT
      ? await importWorker(join(M3_ROOT, "infra/github-backup/rehost/worker/src/index.js"))
      : null;

    const d1 = new SqliteD1Database();
    const r2 = new FakeR2Bucket();
    const rsa = generateRsaFixture("gh-app-1");
    const gh = new GitHubSimulator();
    gh.seedRepo(REPO, {
      branches: [
        { name: "main", sha: "1".repeat(40), protected: true },
        { name: "feat/e2e", sha: "2".repeat(40) },
      ],
      pulls: [
        {
          number: 50,
          title: "Ready PR",
          head_ref: "feat/e2e",
          head_sha: "2".repeat(40),
          base_ref: "main",
          files: [{ filename: "src/a.ts", status: "modified", additions: 12, deletions: 3, changes: 15 }],
        },
      ],
      issues: [{ number: 123, title: "Sample issue", state: "open" }],
    });

    const nowIso = new Date().toISOString().replace(/\.\d{3}Z$/, "Z");
    await r2.put(
      `${REPO}/refs.json`,
      JSON.stringify({
        version: 1,
        repo: REPO,
        head_ref: "refs/heads/main",
        head: "1".repeat(40),
        pack: "packs/abc.pack",
        pack_bytes: 128,
        pack_sha256: "a".repeat(64),
        generated_at: nowIso,
        generation_id: "gen-m5-t1",
        source_provenance: "github-hosted-sync",
        stale_after_seconds: 3600,
        refs: [{ name: "refs/heads/main", oid: "1".repeat(40) }],
      }),
    );

    const router = installFetchRouter([
      gh.handle,
      (req, url) => {
        if (url.hostname === "git.security.cab" && rehostWorker) {
          return rehostWorker.default.fetch(req, { REHOST: r2 });
        }
        return undefined;
      },
    ]);

    const env = {
      QUEUE_D1: d1,
      TENANCY_FIXTURE_JSON: makeFleetHostedTenancy([{ token: SERVICE_TOKEN, bindingId: BINDING_ID, label: "mcpx-gateway", routes: ["mcp-tools"] }]),
      GITHUB_APP_ID: "123456",
      GITHUB_APP_PRIVATE_KEY_PKCS8: rsa.pkcs8B64url,
      GITHUB_APP_INSTALLATION_IDS: "777001",
      REHOST_BASE_URL: "https://git.security.cab",
      MCP_ALLOWED_REPOS: REPO,
      MCP_SERVICE_POLICIES_JSON: JSON.stringify({
        "mcpx-gateway": {
          scopes: ["fleet:read", "fleet:queue", "fleet:test", "fleet:pr:write", "fleet:pr:merge"],
          repos: [REPO],
          capabilities: ["fleet.*"],
        },
      }),
    };

    const callTool = async (tool, args, extra = {}) => {
      const res = await worker.default.fetch(
        new Request("https://fleet-hosted.developing-today.workers.dev/v1/mcp/tools/call", {
          method: "POST",
          headers: { authorization: `Bearer ${SERVICE_TOKEN}`, "content-type": "application/json" },
          body: JSON.stringify({ tool, args, caller: fullCaller(), ...extra }),
        }),
        env,
      );
      return { status: res.status, body: await res.json() };
    };

    try {
      // GET /v1/mcp/tools
      const toolsRes = await worker.default.fetch(
        new Request("https://fleet-hosted.developing-today.workers.dev/v1/mcp/tools?scopes=fleet:read", {
          headers: { authorization: `Bearer ${SERVICE_TOKEN}` },
        }),
        env,
      );
      assert.equal(toolsRes.status, 200);
      const toolsBody = await toolsRes.json();
      assert.equal(toolsBody.ok, true);
      assert.ok(toolsBody.tools.some((t) => t.name === "fleet.enrollment.status"));
      assert.ok(!toolsBody.tools.some((t) => t.name === "fleet.pr.merge"), "scope=fleet:read hides merge tool");

      // fleet.enrollment.status reads #32234 replica freshness
      const st = await callTool("fleet.enrollment.status", { repo: REPO });
      assert.equal(st.status, 200);
      assert.equal(st.body.ok, true);
      if (rehostWorker) {
        assert.equal(st.body.data.replica_freshness.stale, false);
        assert.equal(st.body.data.replica_freshness.status.generation_id, "gen-m5-t1");
      }

      // Reads (branches, pulls list/get/diff, issues)
      const br = await callTool("fleet.repo.branches.list", { repo: REPO });
      assert.equal(br.status, 200);
      assert.equal(br.body.source, "github_live");
      assert.equal(br.body.data.branches.length, 2);

      const pls = await callTool("fleet.repo.pulls.list", { repo: REPO, state: "open" });
      assert.equal(pls.status, 200);
      assert.equal(pls.body.data.pulls.length, 1);

      const pget = await callTool("fleet.repo.pulls.get", { repo: REPO, number: 50 });
      assert.equal(pget.status, 200);
      assert.equal(pget.body.data.head_sha ?? pget.body.data.headSha, "2".repeat(40));

      const pdiff = await callTool("fleet.repo.pulls.diff", { repo: REPO, number: 50 });
      assert.equal(pdiff.status, 200);
      assert.equal(pdiff.body.data.files_count ?? pdiff.body.data.filesCount ?? pdiff.body.data.fileCount, 1);

      const iss = await callTool("fleet.repo.issues.list", { repo: REPO });
      assert.equal(iss.status, 200);
      assert.equal(iss.body.data.issues[0].number, 123);

      // Queue enqueue + readback (synthetic dry-run packet)
      const enq = await callTool(
        "fleet.queue.enqueue",
        {
          repo: REPO,
          queue: "code",
          packet: {
            priority: 50,
            title: "E2E smoke task",
            dedupe_key: `repo-health:v1:fix:${REPO}:issue:999991`,
            payload: {
              schema: "repo-task/v1",
              kind: "small_fix",
              repo: REPO,
              issue: { number: 999991 },
              problem: "Synthetic E2E smoke test packet for queue enqueue/readback verification.",
              priority_reason: "E2E smoke verification",
              evidence: ["e2e test harness"],
              acceptance: ["task enqueues and reads back from QUEUE_D1"],
              tests: ["tests/e2e/epic-32234-32235/tier1/05_fleet_hosted_features.test.mjs"],
              context_refs: ["tests/e2e/epic-32234-32235/README.md"],
              scope: { include: ["tests/e2e/epic-32234-32235/**"], exclude: ["production code"] },
              risk: { level: "low", flags: [] },
              timebox_minutes: 20,
              dedupe: { checked_at: "2026-12-26T04:00:00Z", basis: "synthetic e2e issue 999991" },
            },
          },
        },
        { idempotency_key: "idem-q-1" },
      );
      assert.equal(enq.status, 200);
      assert.equal(enq.body.ok, true, JSON.stringify(enq.body.data));
      const taskId = enq.body.data.task_id ?? enq.body.data.id ?? enq.body.data.task?.task_id;
      const rb = await callTool("fleet.queue.readback", taskId ? { task_id: taskId } : { queue: "code" });
      assert.equal(rb.status, 200);
      assert.equal(rb.body.ok, true);

      // Allowlisted workflow dispatch + status + logs
      const disp = await callTool(
        "fleet.test.dispatch",
        { repo: REPO, workflow_id: "fleet-hosted-worker-tests.yml", ref: "main" },
        { idempotency_key: "idem-disp-1" },
      );
      assert.equal(disp.status, 200);
      assert.equal(disp.body.data.dispatched, true);

      const runId = [...gh.repos.get(REPO).runs.keys()][0];
      const tstat = await callTool("fleet.test.status", { repo: REPO, run_id: runId });
      assert.equal(tstat.status, 200);
      assert.equal(tstat.body.data.conclusion, "success");

      const tlogs = await callTool("fleet.test.logs", { repo: REPO, run_id: runId });
      assert.equal(tlogs.status, 200);
      assert.ok((tlogs.body.data.jobs_count ?? tlogs.body.data.jobsCount ?? 0) >= 1);

      // PR create, update, comment, merge with expected_head_sha
      const cr = await callTool(
        "fleet.pr.create",
        { repo: REPO, title: "E2E PR", head: "feat/new", base: "main", draft: true },
        { idempotency_key: "idem-pr-create-1" },
      );
      assert.equal(cr.status, 200);
      const newNum = cr.body.data.number;

      const upd = await callTool(
        "fleet.pr.update",
        { repo: REPO, number: newNum, title: "E2E PR Updated" },
        { idempotency_key: "idem-pr-update-1" },
      );
      assert.equal(upd.status, 200);
      assert.equal(upd.body.data.title, "E2E PR Updated");

      const cmt = await callTool(
        "fleet.pr.comment",
        { repo: REPO, number: newNum, body: "E2E automated comment" },
        { idempotency_key: "idem-pr-comment-1" },
      );
      assert.equal(cmt.status, 200);
      assert.equal(cmt.body.ok, true);

      const mrg = await callTool(
        "fleet.pr.merge",
        { repo: REPO, number: 50, expected_head_sha: "2".repeat(40), merge_method: "merge" },
        { idempotency_key: "idem-pr-merge-1" },
      );
      assert.equal(mrg.status, 200);
      assert.equal(mrg.body.data.merged, true);
    } finally {
      router.restore();
      d1.close();
    }
  });
});
