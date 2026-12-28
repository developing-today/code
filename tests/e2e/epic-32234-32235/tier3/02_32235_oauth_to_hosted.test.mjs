// Tier 3 — Cross-Feature Pairwise Workflow: #32235 Chain
// mcpx bootstrap mint -> exchange -> ?ns=* rejected 403 -> fleet-hosted enrollment.status
// reads real #32234 freshness -> fleet.pr.merge enforces SHA + idempotency + audit
// -> POST /revoke immediately blocks subsequent calls.
// Oracle: PROJECT.md IC-1, IC-2, IC-3.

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

const TEAM_DOMAIN = "test-team-t3-oauth.cloudflareaccess.com";
const ACCESS_AUD = "e2e-t3-aud";
const RESOURCE = "https://mcpx.security.cab/mcp";
const SVC_TOKEN = "e2e-t3-mcpx-to-hosted-token-0123456789";
const BINDING_ID = "11112222333344445555666677778888";
const REPO = "developing-today/code";

describe("Tier 3 / #32235 oauth -> scoped token -> fleet-hosted -> revoke", {
  skip: M3_ROOT && M4_ROOT && M5_ROOT ? false : `Missing worktree(s): M3=${Boolean(M3_ROOT)} M4=${Boolean(M4_ROOT)} M5=${Boolean(M5_ROOT)}`,
}, () => {
  it("completes bootstrap -> scoped call -> SHA/idempotency/audit merge -> instant revoke", async () => {
    const m3 = await importWorker(join(M3_ROOT, "infra/github-backup/rehost/worker/src/index.js"));
    const m4 = await importWorker(join(M4_ROOT, "pkgs/mcpx/worker/src/index.ts"));
    const m5 = await importWorker(join(M5_ROOT, "pkgs/fleet/hosted-worker/src/worker.ts"));

    const accessRsa = generateRsaFixture("t3-access");
    const ghRsa = generateRsaFixture("t3-gh");
    const kv = new FakeKVNamespace();
    const r2 = new FakeR2Bucket();
    const d1 = new SqliteD1Database();
    const gh = new GitHubSimulator();
    gh.seedRepo(REPO, {
      pulls: [{ number: 77, title: "T3 Merge PR", head_sha: "7".repeat(40), base_ref: "main" }],
    });

    await r2.put(
      `${REPO}/refs.json`,
      JSON.stringify({
        version: 1,
        repo: REPO,
        head_ref: "refs/heads/main",
        head: "1".repeat(40),
        pack: "packs/t3.pack",
        pack_bytes: 256,
        pack_sha256: "a".repeat(64),
        generated_at: new Date().toISOString().replace(/\.\d{3}Z$/, "Z"),
        generation_id: "gen-t3-001",
        source_provenance: "github-hosted-sync",
        stale_after_seconds: 3600,
        refs: [{ name: "refs/heads/main", oid: "1".repeat(40) }],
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
          scopes: ["fleet:read", "fleet:pr:merge"],
          repos: [REPO],
          capabilities: ["fleet.*"],
        },
      }),
    };

    try {
      const accessJwt = makeAccessJwt(accessRsa, { aud: ACCESS_AUD, teamDomain: TEAM_DOMAIN });
      const minted = await (
        await m4.default.fetch(
          new Request("https://mcpx.security.cab/oauth/bootstrap/mint", {
            method: "POST",
            headers: { "content-type": "application/json", "cf-access-jwt-assertion": accessJwt },
            body: JSON.stringify({
              seat: "t3-seat",
              repos: [REPO],
              capabilities: ["fleet.enrollment.status", "fleet.pr.merge"],
              scope: "fleet:read fleet:pr:merge",
              resource: RESOURCE,
            }),
          }),
          envM4,
        )
      ).json();

      const tok = await (
        await m4.default.fetch(
          new Request("https://mcpx.security.cab/oauth/bootstrap/exchange", {
            method: "POST",
            headers: { "content-type": "application/json" },
            body: JSON.stringify({ bootstrap_token: minted.bootstrap_token, resource: RESOURCE }),
          }),
          envM4,
        )
      ).json();

      // ?ns=* escalation rejected at mcpx door
      const widen = await m4.default.fetch(
        new Request("https://mcpx.security.cab/mcp?ns=*", {
          method: "POST",
          headers: { authorization: `Bearer ${tok.access_token}`, "content-type": "application/json" },
          body: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/list" }),
        }),
        envM4,
      );
      assert.equal(widen.status, 403);

      // Forward authenticated claims to fleet-hosted for enrollment.status + pr.merge
      const caller = {
        agent_id: tok.agent_id,
        seat: "t3-seat",
        scopes: tok.scope.split(" "),
        repos: [REPO],
        capabilities: ["fleet.enrollment.status", "fleet.pr.merge"],
      };

      const st = await (
        await m5.default.fetch(
          new Request("https://fleet-hosted.developing-today.workers.dev/v1/mcp/tools/call", {
            method: "POST",
            headers: { authorization: `Bearer ${SVC_TOKEN}`, "content-type": "application/json" },
            body: JSON.stringify({ tool: "fleet.enrollment.status", args: { repo: REPO }, caller }),
          }),
          envM5,
        )
      ).json();
      assert.equal(st.ok, true);
      assert.equal(st.data.replica_freshness.stale, false);
      assert.equal(st.data.replica_freshness.status.generation_id, "gen-t3-001");

      const mrg = await m5.default.fetch(
        new Request("https://fleet-hosted.developing-today.workers.dev/v1/mcp/tools/call", {
          method: "POST",
          headers: { authorization: `Bearer ${SVC_TOKEN}`, "content-type": "application/json" },
          body: JSON.stringify({
            tool: "fleet.pr.merge",
            args: { repo: REPO, number: 77, expected_head_sha: "7".repeat(40) },
            idempotency_key: "t3-merge-77",
            caller,
          }),
        }),
        envM5,
      );
      assert.equal(mrg.status, 200);
      assert.equal((await mrg.json()).data.merged, true);

      // Audit table recorded attributable merge row
      const audit = await d1.prepare("SELECT tool, agent_id, seat, repo, idempotency_key FROM fleet_mcp_audit WHERE idempotency_key = ?").bind("t3-merge-77").first();
      assert.ok(audit);
      assert.equal(audit.agent_id, tok.agent_id);
      assert.equal(audit.tool, "fleet.pr.merge");

      // Revoke immediately blocks subsequent mcpx requests
      const rev = await m4.default.fetch(
        new Request("https://mcpx.security.cab/revoke", {
          method: "POST",
          headers: { "content-type": "application/x-www-form-urlencoded" },
          body: new URLSearchParams({ token: tok.access_token }).toString(),
        }),
        envM4,
      );
      assert.equal(rev.status, 200);
      const denied = await m4.default.fetch(
        new Request("https://mcpx.security.cab/mcp?ns=fleet", {
          method: "POST",
          headers: { authorization: `Bearer ${tok.access_token}`, "content-type": "application/json" },
          body: JSON.stringify({ jsonrpc: "2.0", id: 2, method: "tools/list" }),
        }),
        envM4,
      );
      assert.equal(denied.status, 401);
    } finally {
      router.restore();
      d1.close();
    }
  });
});
