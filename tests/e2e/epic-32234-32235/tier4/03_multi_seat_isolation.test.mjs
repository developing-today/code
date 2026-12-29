// Tier 4 / Scenario 3 — Multi-Tenant / Multi-Seat Isolation (#32235)
// Two enrolled seats with disjoint repo & capability grants cannot read or mutate each other's repos.
// Oracle: PROJECT.md IC-2 & IC-3 strict per-seat isolation.

import "../harness/loader.mjs";
import assert from "node:assert/strict";
import { join } from "node:path";
import { describe, it } from "node:test";
import {
  SqliteD1Database,
  generateRsaFixture,
  installFetchRouter,
  makeFleetHostedTenancy,
} from "../harness/fakes.mjs";
import { GitHubSimulator } from "../harness/github_sim.mjs";
import { importWorker, resolveM5Root } from "../harness/paths.mjs";

const M5_ROOT = resolveM5Root();
const SVC_TOKEN = "e2e-t4-s3-svc-token-0123456789abcdef";
const BINDING_ID = "3333444455556666777788889999aaaa";
const REPO_A = "developing-today/code";
const REPO_B = "developing-today/fleet";

describe("Tier 4 / S3: Multi-seat disjoint repo & capability isolation", {
  skip: M5_ROOT ? false : "M5 worktree not found",
}, () => {
  it("prevents Seat A and Seat B from reading or mutating each other's repos or escalating capabilities", async () => {
    const m5 = await importWorker(join(M5_ROOT, "pkgs/fleet/hosted-worker/src/worker.ts"));
    const d1 = new SqliteD1Database();
    const ghRsa = generateRsaFixture("s3-gh");
    const gh = new GitHubSimulator();
    gh.seedRepo(REPO_A, { branches: [{ name: "main", sha: "a".repeat(40) }], pulls: [{ number: 1, head_sha: "a".repeat(40) }] });
    gh.seedRepo(REPO_B, { branches: [{ name: "main", sha: "b".repeat(40) }], pulls: [{ number: 2, head_sha: "b".repeat(40) }] });

    const router = installFetchRouter([gh.handle]);
    const env = {
      QUEUE_D1: d1,
      TENANCY_FIXTURE_JSON: makeFleetHostedTenancy([{ token: SVC_TOKEN, bindingId: BINDING_ID, label: "mcpx-gateway", routes: ["mcp-tools"] }]),
      GITHUB_APP_ID: "123456",
      GITHUB_APP_PRIVATE_KEY_PKCS8: ghRsa.pkcs8B64url,
      GITHUB_APP_INSTALLATION_IDS: "555001",
      MCP_ALLOWED_REPOS: `${REPO_A},${REPO_B}`,
      MCP_SERVICE_POLICIES_JSON: JSON.stringify({
        "mcpx-gateway": {
          scopes: ["fleet:read", "fleet:pr:write"],
          repos: [REPO_A, REPO_B],
          capabilities: ["fleet.*"],
        },
      }),
    };

    const seatA = {
      agent_id: "agt_seat_a",
      seat: "seat-alpha",
      scopes: ["fleet:read"],
      repos: [REPO_A],
      capabilities: ["fleet.repo.branches.list"],
    };
    const seatB = {
      agent_id: "agt_seat_b",
      seat: "seat-beta",
      scopes: ["fleet:read", "fleet:pr:write"],
      repos: [REPO_B],
      capabilities: ["fleet.repo.pulls.list", "fleet.pr.comment"],
    };

    const call = async (caller, tool, args, extra = {}) => {
      const res = await m5.default.fetch(
        new Request("https://fleet-hosted.developing-today.workers.dev/v1/mcp/tools/call", {
          method: "POST",
          headers: { authorization: `Bearer ${SVC_TOKEN}`, "content-type": "application/json" },
          body: JSON.stringify({ tool, args, caller, ...extra }),
        }),
        env,
      );
      return { status: res.status, body: await res.json() };
    };

    try {
      // Seat A allowed on Repo A branches, denied on Repo B & PR comments
      assert.equal((await call(seatA, "fleet.repo.branches.list", { repo: REPO_A })).status, 200);
      assert.equal((await call(seatA, "fleet.repo.branches.list", { repo: REPO_B })).status, 403);
      assert.equal((await call(seatA, "fleet.repo.pulls.list", { repo: REPO_A })).status, 403);
      assert.equal((await call(seatA, "fleet.pr.comment", { repo: REPO_A, number: 1, body: "nope" }, { idempotency_key: "s3-a-c" })).status, 403);

      // Seat B allowed on Repo B pulls/comment, denied on Repo A & branches
      assert.equal((await call(seatB, "fleet.repo.pulls.list", { repo: REPO_B })).status, 200);
      assert.equal((await call(seatB, "fleet.pr.comment", { repo: REPO_B, number: 2, body: "allowed" }, { idempotency_key: "s3-b-c" })).status, 200);
      assert.equal((await call(seatB, "fleet.repo.pulls.list", { repo: REPO_A })).status, 403);
      assert.equal((await call(seatB, "fleet.pr.comment", { repo: REPO_A, number: 1, body: "nope" }, { idempotency_key: "s3-b-cross" })).status, 403);
      assert.equal((await call(seatB, "fleet.repo.branches.list", { repo: REPO_B })).status, 403);
    } finally {
      router.restore();
      d1.close();
    }
  });
});
