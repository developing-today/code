// Tier 4 / Scenario 2 — Fresh Disposable Cloud Seat Enrollment Lifecycle (#32235 F31)
// Zero personal PAT: owner mints bootstrap -> seat exchanges -> reads developing-today/code
// -> enqueues synthetic dry-run queue task + readback -> dispatches allowlisted exact-head test
// + status/logs -> disposable PR merge + held/changed-head refusal -> revokes -> verifies rejected.
// Oracle: PROJECT.md F31, IC-1, IC-2, IC-3.

import "../harness/loader.mjs";
import assert from "node:assert/strict";
import { join } from "node:path";
import { describe, it } from "node:test";
import {
  FakeKVNamespace,
  FakeR2Bucket,
  SqliteD1Database,
  generateRsaFixture,
  installFetchRouter,
  makeAccessJwt,
  makeFleetHostedTenancy,
} from "../harness/fakes.mjs";
import { GitHubSimulator } from "../harness/github_sim.mjs";
import { importWorker, resolveM3Root, resolveM4Root, resolveM5Root } from "../harness/paths.mjs";

const M3_ROOT = resolveM3Root();
const M4_ROOT = resolveM4Root();
const M5_ROOT = resolveM5Root();

const TEAM_DOMAIN = "test-team-t4-s2.cloudflareaccess.com";
const ACCESS_AUD = "e2e-t4-s2-aud";
const RESOURCE = "https://mcpx.security.cab/mcp";
const SVC_TOKEN = "e2e-t4-s2-svc-token-0123456789abcdef";
const BINDING_ID = "22223333444455556666777788889999";
const REPO = "developing-today/code";

describe("Tier 4 / S2: Disposable cloud seat enrollment lifecycle", {
  skip: M3_ROOT && M4_ROOT && M5_ROOT ? false : `Missing worktree(s): M3=${Boolean(M3_ROOT)} M4=${Boolean(M4_ROOT)} M5=${Boolean(M5_ROOT)}`,
}, () => {
  it("completes full zero-PAT seat lifecycle from bootstrap enroll to revoke", async () => {
    const m3 = await importWorker(join(M3_ROOT, "infra/github-backup/rehost/worker/src/index.js"));
    const m4 = await importWorker(join(M4_ROOT, "pkgs/mcpx/worker/src/index.ts"));
    const m5 = await importWorker(join(M5_ROOT, "pkgs/fleet/hosted-worker/src/worker.ts"));

    const accessRsa = generateRsaFixture("s2-access");
    const ghRsa = generateRsaFixture("s2-gh");
    const kv = new FakeKVNamespace();
    const r2 = new FakeR2Bucket();
    const d1 = new SqliteD1Database();
    const gh = new GitHubSimulator();
    const exactSha = "a".repeat(40);
    gh.seedRepo(REPO, {
      branches: [{ name: "main", sha: exactSha, protected: true }],
      pulls: [
        { number: 301, title: "Disposable merge PR", head_sha: exactSha, labels: [] },
        { number: 302, title: "Held PR", head_sha: "b".repeat(40), labels: ["held"] },
        { number: 303, title: "Changed head PR", head_sha: "c".repeat(40), labels: [] },
      ],
    });
    await r2.put(
      `${REPO}/refs.json`,
      JSON.stringify({
        version: 1,
        repo: REPO,
        head_ref: "refs/heads/main",
        head: exactSha,
        pack: "packs/s2.pack",
        pack_bytes: 128,
        pack_sha256: "d".repeat(64),
        generated_at: new Date().toISOString().replace(/\.\d{3}Z$/, "Z"),
        source_provenance: "github-hosted-sync",
        stale_after_seconds: 3600,
        refs: [{ name: "refs/heads/main", oid: exactSha }],
      }),
    );

    const router = installFetchRouter([
      (_req, url) => {
        if (url.hostname === TEAM_DOMAIN && url.pathname === "/cdn-cgi/access/certs") {
          return new Response(JSON.stringify(accessRsa.jwksJson), { headers: { "content-type": "application/json" } });
        }
        return undefined;
      },
      gh.handle,
      (req, url) => {
        if (url.hostname === "git.security.cab") return m3.default.fetch(req, { REHOST: r2 });
        return undefined;
      },
      async () => new Response(JSON.stringify({ jsonrpc: "2.0", id: 1, result: {} }), { headers: { "content-type": "application/json" } }),
    ]);

    const envM4 = {
      OAUTH_KV: kv,
      ACCESS_AUD,
      ACCESS_TEAM_DOMAIN: TEAM_DOMAIN,
      BRIDGE_BASE: "https://bridge.internal",
      ACCESS_CLIENT_ID: "cid",
      ACCESS_CLIENT_SECRET: "csec",
      MACHINE_BEARER: "mb",
    };
    const envM5 = {
      QUEUE_D1: d1,
      TENANCY_FIXTURE_JSON: makeFleetHostedTenancy([{ token: SVC_TOKEN, bindingId: BINDING_ID, label: "mcpx-gateway", routes: ["mcp-tools"] }]),
      GITHUB_APP_ID: "123456",
      GITHUB_APP_PRIVATE_KEY_PKCS8: ghRsa.pkcs8B64url,
      GITHUB_APP_INSTALLATION_IDS: "555001",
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

    try {
      // 1. Owner mints bootstrap; seat exchanges (no personal PAT!)
      const accessJwt = makeAccessJwt(accessRsa, { aud: ACCESS_AUD, teamDomain: TEAM_DOMAIN });
      const minted = await (
        await m4.default.fetch(
          new Request("https://mcpx.security.cab/oauth/bootstrap/mint", {
            method: "POST",
            headers: { "content-type": "application/json", "cf-access-jwt-assertion": accessJwt },
            body: JSON.stringify({
              seat: "disposable-cloud-01",
              repos: [REPO],
              capabilities: ["fleet.*"],
              scope: "fleet:read fleet:queue fleet:test fleet:pr:write fleet:pr:merge",
              resource: RESOURCE,
            }),
          }),
          envM4,
        )
      ).json();
      const seatTok = await (
        await m4.default.fetch(
          new Request("https://mcpx.security.cab/oauth/bootstrap/exchange", {
            method: "POST",
            headers: { "content-type": "application/json" },
            body: JSON.stringify({ bootstrap_token: minted.bootstrap_token, resource: RESOURCE }),
          }),
          envM4,
        )
      ).json();
      const caller = {
        agent_id: seatTok.agent_id,
        seat: "disposable-cloud-01",
        scopes: seatTok.scope.split(" "),
        repos: [REPO],
        capabilities: ["fleet.*"],
      };
      const call = async (tool, args, extra = {}) => {
        const res = await m5.default.fetch(
          new Request("https://fleet-hosted.developing-today.workers.dev/v1/mcp/tools/call", {
            method: "POST",
            headers: { authorization: `Bearer ${SVC_TOKEN}`, "content-type": "application/json" },
            body: JSON.stringify({ tool, args, caller, ...extra }),
          }),
          envM5,
        );
        return { status: res.status, body: await res.json() };
      };

      // 2. Read repo
      const br = await call("fleet.repo.branches.list", { repo: REPO });
      assert.equal(br.status, 200);
      assert.equal(br.body.data.branches[0].name, "main");

      // 3. Enqueue synthetic dry-run queue task + readback
      const q = await call(
        "fleet.queue.enqueue",
        {
          repo: REPO,
          queue: "code",
          packet: {
            priority: 60,
            title: "Synthetic disposable-seat dry-run",
            dedupe_key: `repo-health:v1:fix:${REPO}:issue:999992`,
            payload: {
              schema: "repo-task/v1",
              kind: "small_fix",
              repo: REPO,
              issue: { number: 999992 },
              problem: "Synthetic disposable-seat dry-run queue task.",
              priority_reason: "E2E seat lifecycle verification",
              evidence: ["tier4/02_disposable_seat_enrollment.test.mjs"],
              acceptance: ["task enqueues and reads back cleanly"],
              tests: ["tests/e2e/epic-32234-32235/tier4/02_disposable_seat_enrollment.test.mjs"],
              context_refs: ["tests/e2e/epic-32234-32235/README.md"],
              scope: { include: ["tests/e2e/epic-32234-32235/**"], exclude: ["production code"] },
              risk: { level: "low", flags: [] },
              timebox_minutes: 20,
              dedupe: { checked_at: "2026-12-26T04:00:00Z", basis: "synthetic e2e issue 999992" },
            },
          },
        },
        { idempotency_key: "s2-q-1" },
      );
      assert.equal(q.status, 200);
      assert.equal(q.body.ok, true, JSON.stringify(q.body.data));
      const rb = await call("fleet.queue.readback", { queue: "code" });
      assert.equal(rb.status, 200);
      assert.equal(rb.body.ok, true);

      // 4. Dispatch allowlisted exact-head test + status + logs
      const td = await call(
        "fleet.test.dispatch",
        { repo: REPO, workflow_id: "fleet-hosted-worker-tests.yml", ref: exactSha },
        { idempotency_key: "s2-disp-1" },
      );
      assert.equal(td.status, 200);
      const runId = [...gh.repos.get(REPO).runs.keys()][0];
      const stRes = await call("fleet.test.status", { repo: REPO, run_id: runId });
      assert.equal(stRes.body.data.headSha ?? stRes.body.data.head_sha, exactSha);
      const lgRes = await call("fleet.test.logs", { repo: REPO, run_id: runId });
      assert.ok((lgRes.body.data.jobsCount ?? lgRes.body.data.jobs_count ?? 0) >= 1);

      // 5. Merge disposable PR + refuse held + refuse changed-head
      assert.equal(
        (await call("fleet.pr.merge", { repo: REPO, number: 301, expected_head_sha: exactSha }, { idempotency_key: "s2-m-301" })).body.data.merged,
        true,
      );
      assert.ok(
        [403, 409].includes((await call("fleet.pr.merge", { repo: REPO, number: 302, expected_head_sha: "b".repeat(40) }, { idempotency_key: "s2-m-302" })).status),
      );
      assert.equal(
        (await call("fleet.pr.merge", { repo: REPO, number: 303, expected_head_sha: "0".repeat(40) }, { idempotency_key: "s2-m-303" })).status,
        409,
      );

      // 6. Revoke seat and confirm immediate rejection
      await m4.default.fetch(
        new Request("https://mcpx.security.cab/revoke", {
          method: "POST",
          headers: { "content-type": "application/x-www-form-urlencoded" },
          body: new URLSearchParams({ token: seatTok.access_token }).toString(),
        }),
        envM4,
      );
      const after = await m4.default.fetch(
        new Request("https://mcpx.security.cab/mcp?ns=fleet", {
          method: "POST",
          headers: { authorization: `Bearer ${seatTok.access_token}`, "content-type": "application/json" },
          body: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/list" }),
        }),
        envM4,
      );
      assert.equal(after.status, 401);
    } finally {
      router.restore();
      d1.close();
    }
  });
});
