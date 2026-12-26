// Tier 3 — Cross-Epic Outage & Fallback Chain (#32234 <-> #32235)
// Simulated GitHub outage (503 / 429) -> fleet.enrollment.status and fleet.repo.pulls.list
// degrade gracefully to real #32234 read-only mirror (stale: true, read_only_mode: true)
// while fleet.pr.merge and fleet.pr.comment refuse unconfirmed writes!
// Oracle: PROJECT.md IC-1 & IC-3 degradation contract.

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

const M3_ROOT = resolveM3Root();
const M5_ROOT = resolveM5Root();
const SVC_TOKEN = "e2e-t3-outage-token-0123456789abcdef";
const BINDING_ID = "aaaa1111bbbb2222cccc3333dddd4444";
const REPO = "developing-today/code";

describe("Tier 3 / Cross-epic GitHub outage -> #32234 read-only mirror fallback", {
  skip: M3_ROOT && M5_ROOT ? false : `Missing worktree(s): M3=${Boolean(M3_ROOT)} M5=${Boolean(M5_ROOT)}`,
}, () => {
  it("serves stale read-only mirror reads and refuses writes during GitHub 503 outage", async () => {
    const m3 = await importWorker(join(M3_ROOT, "infra/github-backup/rehost/worker/src/index.js"));
    const m5 = await importWorker(join(M5_ROOT, "pkgs/fleet/hosted-worker/src/worker.ts"));

    const r2 = new FakeR2Bucket();
    const d1 = new SqliteD1Database();
    const ghRsa = generateRsaFixture("t3-outage-gh");
    const gh = new GitHubSimulator();
    gh.seedRepo(REPO, { pulls: [{ number: 21, title: "Live PR", head_sha: "a".repeat(40) }] });
    gh.outageStatus = 503;

    // Seed stale mirror snapshot + pulls.json
    const staleAt = "2026-12-20T00:00:00Z";
    await r2.put(
      `${REPO}/refs.json`,
      JSON.stringify({
        version: 1,
        repo: REPO,
        head_ref: "refs/heads/main",
        head: "1".repeat(40),
        pack: "packs/old.pack",
        pack_bytes: 512,
        pack_sha256: "b".repeat(64),
        generated_at: staleAt,
        generation_id: "gen-stale-001",
        source_provenance: "github-hosted-sync",
        stale_after_seconds: 3600,
        refs: [
          { name: "refs/heads/main", oid: "1".repeat(40) },
          { name: "refs/heads/fallback-branch", oid: "2".repeat(40) },
        ],
      }),
    );
    await r2.put(
      `${REPO}/pulls.json`,
      JSON.stringify({
        generated_at: staleAt,
        repo: REPO,
        source_provenance: "github-hosted-sync",
        pulls: [
          {
            number: 21,
            title: "Mirrored PR during outage",
            state: "open",
            draft: false,
            merged: false,
            merged_at: null,
            head_ref: "refs/heads/fallback-branch",
            head_sha: "2".repeat(40),
            head_repo: REPO,
            is_fork: false,
            base_ref: "refs/heads/main",
            labels: [],
            author: "bot",
            html_url: `https://github.com/${REPO}/pull/21`,
            gh_updated_at: staleAt,
          },
        ],
      }),
    );

    const router = installFetchRouter([
      gh.handle,
      (req, url) => {
        if (url.hostname === "git.security.cab") return m3.default.fetch(req, { REHOST: r2 });
        return undefined;
      },
    ]);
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
          scopes: ["fleet:read", "fleet:pr:write", "fleet:pr:merge"],
          repos: [REPO],
          capabilities: ["fleet.*"],
        },
      }),
    };
    const caller = {
      agent_id: "agt_outage",
      seat: "outage-seat",
      scopes: ["fleet:read", "fleet:pr:write", "fleet:pr:merge"],
      repos: [REPO],
      capabilities: ["fleet.*"],
    };

    const callTool = async (tool, args, extra = {}) => {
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

    try {
      const st = await callTool("fleet.enrollment.status", { repo: REPO });
      assert.equal(st.status, 200);
      assert.equal(st.body.data.replica_freshness.stale, true);
      assert.equal(st.body.data.replica_freshness.status.generation_id, "gen-stale-001");

      const pls = await callTool("fleet.repo.pulls.list", { repo: REPO, state: "open" });
      assert.equal(pls.status, 200);
      assert.equal(pls.body.source, "rehost_mirror");
      assert.equal(pls.body.stale, true);
      assert.equal(pls.body.read_only_mode, true);
      assert.equal(pls.body.data.pulls[0].title, "Mirrored PR during outage");

      const brs = await callTool("fleet.repo.branches.list", { repo: REPO });
      assert.equal(brs.status, 200);
      assert.equal(brs.body.source, "rehost_mirror");
      assert.equal(brs.body.stale, true);
      assert.equal(brs.body.read_only_mode, true);

      // Writes MUST refuse during outage!
      const cmt = await callTool(
        "fleet.pr.comment",
        { repo: REPO, number: 21, body: "should fail" },
        { idempotency_key: "outage-cmt" },
      );
      assert.ok(cmt.status >= 500);
      assert.ok(cmt.body.ok === false || typeof cmt.body.error === "string");

      const mrg = await callTool(
        "fleet.pr.merge",
        { repo: REPO, number: 21, expected_head_sha: "2".repeat(40) },
        { idempotency_key: "outage-mrg" },
      );
      assert.ok(mrg.status >= 500);
      assert.ok(mrg.body.ok === false || typeof mrg.body.error === "string");
    } finally {
      router.restore();
      d1.close();
    }
  });
});
