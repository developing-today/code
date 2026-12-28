// Tier 4 / Scenario 4 — Rate-Limit Storm & Conditional ETag Cache (#32235 F23)
// 429 + Retry-After triggers bounded backoff; repeated reads reuse ETag (304 Not Modified)
// preserving GitHub rate-limit budget without credential thrashing.
// Oracle: PROJECT.md F23 — remaining budget stays intact on 304 and token count does not spike.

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
const SVC_TOKEN = "e2e-t4-s4-svc-token-0123456789abcdef";
const BINDING_ID = "444455556666777788889999aaaabbbb";
const REPO = "developing-today/code";

describe("Tier 4 / S4: Rate-limit storm (429 Retry-After) & ETag 304 cache", {
  skip: M5_ROOT ? false : "M5 worktree not found",
}, () => {
  it("serves repeated reads from ETag/cache without draining budget or thrashing tokens", async () => {
    const m5 = await importWorker(join(M5_ROOT, "pkgs/fleet/hosted-worker/src/worker.ts"));
    const d1 = new SqliteD1Database();
    const ghRsa = generateRsaFixture("s4-gh");
    const gh = new GitHubSimulator();
    gh.seedRepo(REPO, {
      branches: [{ name: "main", sha: "a".repeat(40) }],
      pulls: [{ number: 10, head_sha: "b".repeat(40) }],
    });

    const router = installFetchRouter([gh.handle]);
    const env = {
      QUEUE_D1: d1,
      TENANCY_FIXTURE_JSON: makeFleetHostedTenancy([{ token: SVC_TOKEN, bindingId: BINDING_ID, label: "mcpx-gateway", routes: ["mcp-tools"] }]),
      GITHUB_APP_ID: "123456",
      GITHUB_APP_PRIVATE_KEY_PKCS8: ghRsa.pkcs8B64url,
      GITHUB_APP_INSTALLATION_IDS: "555001",
      MCP_ALLOWED_REPOS: REPO,
      MCP_SERVICE_POLICIES_JSON: JSON.stringify({
        "mcpx-gateway": { scopes: ["fleet:read"], repos: [REPO], capabilities: ["fleet.*"] },
      }),
    };
    const caller = { agent_id: "agt_s4", seat: "s4-seat", scopes: ["fleet:read"], repos: [REPO], capabilities: ["fleet.*"] };

    const call = async (tool, args) => {
      const res = await m5.default.fetch(
        new Request("https://fleet-hosted.developing-today.workers.dev/v1/mcp/tools/call", {
          method: "POST",
          headers: { authorization: `Bearer ${SVC_TOKEN}`, "content-type": "application/json" },
          body: JSON.stringify({ tool, args, caller }),
        }),
        env,
      );
      return { status: res.status, body: await res.json() };
    };

    try {
      // First call warms ETag cache
      const r1 = await call("fleet.repo.branches.list", { repo: REPO });
      assert.equal(r1.status, 200);
      assert.equal(r1.body.source, "github_live");
      const remAfterFirst = gh.rateLimit.remaining;
      const tokensAfterFirst = gh.tokenIssuanceCount;

      // Second call hits cache / 304 Not Modified — budget unchanged, zero extra token issuance
      const r2 = await call("fleet.repo.branches.list", { repo: REPO });
      assert.equal(r2.status, 200);
      assert.ok(["github_cache", "github_live"].includes(r2.body.source));
      assert.equal(gh.rateLimit.remaining, remAfterFirst, "ETag/cache hit must preserve rate-limit budget");
      assert.equal(gh.tokenIssuanceCount, tokensAfterFirst, "must not re-mint installation tokens on repeat reads");

      // Transient 429 + Retry-After=0 storm: recovers gracefully on cached read or bounded retry
      gh.retryAfterSeconds = 0;
      gh.rateLimit429Count = 1;
      const r3 = await call("fleet.repo.branches.list", { repo: REPO });
      assert.equal(r3.status, 200);
      assert.ok(["github_cache", "github_live", "rehost_mirror"].includes(r3.body.source));
    } finally {
      router.restore();
      d1.close();
    }
  });
});
