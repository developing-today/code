// Tier 2 — Boundary, Corner & Security Cases: M5 (fleet-hosted typed MCP tools)
// Oracle: PROJECT.md IC-3 — protected-label merge refusal, SHA mismatch 409,
// forbidden tools 403, missing/conflicting idempotency_key (400/409),
// non-allowlisted workflow dispatch 403, hard 401/403 never rotates creds,
// mutating tools refused in read-only mirror mode.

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
const SERVICE_TOKEN = "e2e-m5-sec-svc-token-0123456789abcdef";
const BINDING_ID = "fedcba9876543210fedcba9876543210";
const REPO = "developing-today/code";

function setupCaller(overrides = {}) {
  return {
    agent_id: "agt_sec_1",
    seat: "sec-seat",
    scopes: ["fleet:read", "fleet:queue", "fleet:test", "fleet:pr:write", "fleet:pr:merge"],
    repos: [REPO],
    capabilities: ["fleet.*"],
    ...overrides,
  };
}

describe("Tier 2 / M5 fleet-hosted security & boundary cases", { skip: M5_ROOT ? false : "M5 worktree not found" }, () => {
  it("refuses protected-label merges, changed-head SHA mismatch (409), forbidden tools (403), and idempotency conflicts (400/409)", async () => {
    const worker = await importWorker(join(M5_ROOT, "pkgs/fleet/hosted-worker/src/worker.ts"));
    const d1 = new SqliteD1Database();
    const rsa = generateRsaFixture("gh-sec-1");
    const gh = new GitHubSimulator();
    gh.seedRepo(REPO, {
      pulls: [
        { number: 1, title: "Held PR", head_sha: "1".repeat(40), labels: ["held"] },
        { number: 2, title: "Owner PR", head_sha: "2".repeat(40), labels: ["user/owned"] },
        { number: 3, title: "No edit PR", head_sha: "3".repeat(40), labels: ["do-not-auto-edit"] },
        { number: 4, title: "No merge PR", head_sha: "4".repeat(40), labels: ["do-not-merge"] },
        { number: 5, title: "Moved head PR", head_sha: "5".repeat(40), labels: [] },
      ],
    });
    const router = installFetchRouter([gh.handle]);
    const env = {
      QUEUE_D1: d1,
      TENANCY_FIXTURE_JSON: makeFleetHostedTenancy([{ token: SERVICE_TOKEN, bindingId: BINDING_ID, label: "mcpx-gateway", routes: ["mcp-tools"] }]),
      GITHUB_APP_ID: "123456",
      GITHUB_APP_PRIVATE_KEY_PKCS8: rsa.pkcs8B64url,
      GITHUB_APP_INSTALLATION_IDS: "888001,888002",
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
          body: JSON.stringify({ tool, args, caller: setupCaller(), ...extra }),
        }),
        env,
      );
      return { status: res.status, body: await res.json() };
    };

    try {
      // Unauthenticated call -> 401
      const unauth = await worker.default.fetch(
        new Request("https://fleet-hosted.developing-today.workers.dev/v1/mcp/tools"),
        env,
      );
      assert.equal(unauth.status, 401);

      // All four protected labels refused
      for (const [num, sha] of [
        [1, "1".repeat(40)],
        [2, "2".repeat(40)],
        [3, "3".repeat(40)],
        [4, "4".repeat(40)],
      ]) {
        const res = await callTool(
          "fleet.pr.merge",
          { repo: REPO, number: num, expected_head_sha: sha },
          { idempotency_key: `idem-prot-${num}` },
        );
        assert.ok([403, 409].includes(res.status), `Protected PR #${num} must be refused, got ${res.status}`);
        assert.ok(res.body.ok === false || typeof res.body.error === "string", `Expected error body for PR #${num}`);
      }

      // Changed head SHA mismatch -> 409
      const mismatch = await callTool(
        "fleet.pr.merge",
        { repo: REPO, number: 5, expected_head_sha: "f".repeat(40) },
        { idempotency_key: "idem-sha-mismatch" },
      );
      assert.equal(mismatch.status, 409);

      // Forbidden tools always 403
      for (const badTool of ["shell", "shell.exec", "secrets.export", "labels.write"]) {
        const res = await callTool(badTool, { repo: REPO }, { idempotency_key: `idem-bad-${badTool}` });
        assert.equal(res.status, 403, `Forbidden tool ${badTool} must return 403`);
      }

      // Cross-repo escalation refused 403
      const crossRepo = await callTool("fleet.repo.branches.list", { repo: "other-org/secret-repo" });
      assert.equal(crossRepo.status, 403);

      // Non-allowlisted workflow dispatch refused 403
      const badWf = await callTool(
        "fleet.test.dispatch",
        { repo: REPO, workflow_id: "deploy-prod-evil.yml", ref: "main" },
        { idempotency_key: "idem-bad-wf" },
      );
      assert.equal(badWf.status, 403);

      // Missing idempotency_key on mutating tool -> 400
      const noIdem = await callTool("fleet.pr.comment", { repo: REPO, number: 5, body: "hi" });
      assert.equal(noIdem.status, 400);

      // Matching idempotency replay succeeds idempotently; conflicting payload -> 409
      const c1 = await callTool(
        "fleet.pr.comment",
        { repo: REPO, number: 5, body: "first body" },
        { idempotency_key: "idem-conflict-1" },
      );
      assert.equal(c1.status, 200);
      const cReplay = await callTool(
        "fleet.pr.comment",
        { repo: REPO, number: 5, body: "first body" },
        { idempotency_key: "idem-conflict-1" },
      );
      assert.equal(cReplay.status, 200);
      const cConflict = await callTool(
        "fleet.pr.comment",
        { repo: REPO, number: 5, body: "DIFFERENT body" },
        { idempotency_key: "idem-conflict-1" },
      );
      assert.equal(cConflict.status, 409);

      // Hard 401/403 must NOT rotate credentials across installations
      const tokensBefore = gh.tokenIssuanceCount;
      gh.hardErrorByPath.set("/pulls/5", { status: 403, message: "Resource not accessible by integration" });
      const hardErr = await callTool("fleet.repo.pulls.get", { repo: REPO, number: 5 });
      assert.ok([403, 502].includes(hardErr.status));
      assert.equal(gh.tokenIssuanceCount, tokensBefore, "hard 403 must NOT trigger credential rotation");
      gh.hardErrorByPath.clear();
    } finally {
      router.restore();
      d1.close();
    }
  });

  it("refuses mutating tools during GitHub outage (read-only mirror mode)", async () => {
    const worker = await importWorker(join(M5_ROOT, "pkgs/fleet/hosted-worker/src/worker.ts"));
    const rehostWorker = M3_ROOT
      ? await importWorker(join(M3_ROOT, "infra/github-backup/rehost/worker/src/index.js"))
      : null;
    const d1 = new SqliteD1Database();
    const r2 = new FakeR2Bucket();
    const rsa = generateRsaFixture("gh-ro-1");
    const gh = new GitHubSimulator();
    gh.seedRepo(REPO, { pulls: [{ number: 12, title: "Open PR", head_sha: "a".repeat(40) }] });
    gh.outageStatus = 503;

    await r2.put(
      `${REPO}/refs.json`,
      JSON.stringify({
        version: 1,
        repo: REPO,
        head_ref: "refs/heads/main",
        head: "a".repeat(40),
        pack: "packs/x.pack",
        pack_bytes: 64,
        pack_sha256: "b".repeat(64),
        generated_at: "2026-01-01T00:00:00Z", // stale
        source_provenance: "github-hosted-sync",
        stale_after_seconds: 3600,
        refs: [{ name: "refs/heads/main", oid: "a".repeat(40) }],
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
      GITHUB_APP_INSTALLATION_IDS: "888001",
      REHOST_BASE_URL: "https://git.security.cab",
      MCP_ALLOWED_REPOS: REPO,
      MCP_SERVICE_POLICIES_JSON: JSON.stringify({
        "mcpx-gateway": {
          scopes: ["fleet:read", "fleet:pr:write", "fleet:pr:merge"],
          repos: [REPO],
          capabilities: ["fleet.*"],
        },
      }),
    };

    try {
      const mrg = await worker.default.fetch(
        new Request("https://fleet-hosted.developing-today.workers.dev/v1/mcp/tools/call", {
          method: "POST",
          headers: { authorization: `Bearer ${SERVICE_TOKEN}`, "content-type": "application/json" },
          body: JSON.stringify({
            tool: "fleet.pr.merge",
            args: { repo: REPO, number: 12, expected_head_sha: "a".repeat(40) },
            idempotency_key: "idem-outage-merge",
            caller: setupCaller(),
          }),
        }),
        env,
      );
      assert.ok(mrg.status >= 500, `Merge during outage must fail closed, got ${mrg.status}`);
      const mrgBody = await mrg.json();
      assert.ok(mrgBody.ok === false || typeof mrgBody.error === "string");
    } finally {
      router.restore();
      d1.close();
    }
  });
});
