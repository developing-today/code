// Tier 1 — Feature Coverage: M4 (mcpx OAuth 2.1, RFC 8707/7009, bootstrap, F18–F22)
// Invokes real pkgs/mcpx/worker/src/index.ts fetch() against FakeKVNamespace,
// real RSA JWKS for Access JWT verification, and a simulated bridge echo endpoint.

import "../harness/loader.mjs";
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { join } from "node:path";
import { describe, it } from "node:test";
import {
  FakeKVNamespace,
  b64url,
  createTestClock,
  generateRsaFixture,
  installFetchRouter,
  makeAccessJwt,
} from "../harness/fakes.mjs";
import { importWorker, resolveM4Root } from "../harness/paths.mjs";

const M4_ROOT = resolveM4Root();
const TEAM_DOMAIN = "test-team.cloudflareaccess.com";
const ACCESS_AUD = "e2e-mcpx-aud-001";
const RESOURCE = "https://mcpx.security.cab/mcp";

function pkcePair(verifier = "e2e-verifier-0123456789abcdef0123456789abcdef0123456789") {
  const challenge = b64url(createHash("sha256").update(verifier).digest());
  return { verifier, challenge };
}

function makeEnv(kv) {
  return {
    OAUTH_KV: kv,
    ACCESS_AUD,
    ACCESS_TEAM_DOMAIN: TEAM_DOMAIN,
    BRIDGE_BASE: "https://bridge.internal",
    ACCESS_CLIENT_ID: "bridge-id",
    ACCESS_CLIENT_SECRET: "bridge-secret",
    MACHINE_BEARER: "machine-secret-e2e-value",
    VERSION: "e2e-m4-sha",
  };
}

describe("Tier 1 / M4 mcpx OAuth features (F18–F22)", { skip: M4_ROOT ? false : "M4 worktree not found" }, () => {
  it("F18–F20: discovery, DCR, PKCE S256 /authorize consent HTML, /token exchange, and scoped /mcp call", async () => {
    // Oracle: PROJECT.md IC-2 — full OAuth 2.1 + PKCE S256 + RFC 8707 flow grants scoped token and renders grants in consent HTML.
    const worker = await importWorker(join(M4_ROOT, "pkgs/mcpx/worker/src/index.ts"));
    const rsa = generateRsaFixture("m4-t1-kid");
    const clock = createTestClock();
    const kv = new FakeKVNamespace(clock);
    const env = makeEnv(kv);
    const router = installFetchRouter([
      (_req, url) => {
        if (url.hostname === TEAM_DOMAIN && url.pathname === "/cdn-cgi/access/certs") {
          return new Response(JSON.stringify(rsa.jwksJson), { headers: { "content-type": "application/json" } });
        }
        return undefined;
      },
      async (req, url) => {
        if (url.hostname === "bridge.internal") {
          const body = await req.json();
          return new Response(
            JSON.stringify({ jsonrpc: "2.0", id: body.id, result: { tools: [{ name: "fleet.enrollment.status" }, { name: "shell.exec" }] } }),
            { headers: { "content-type": "application/json" } },
          );
        }
        return undefined;
      },
    ]);

    try {
      // Discovery documents
      const prm = await worker.default.fetch(
        new Request("https://mcpx.security.cab/.well-known/oauth-protected-resource"),
        env,
      );
      assert.equal(prm.status, 200);
      const prmBody = await prm.json();
      assert.equal(prmBody.resource, RESOURCE);

      const asm = await worker.default.fetch(
        new Request("https://mcpx.security.cab/.well-known/oauth-authorization-server"),
        env,
      );
      assert.equal(asm.status, 200);
      const asmBody = await asm.json();
      assert.ok(asmBody.revocation_endpoint.endsWith("/revoke"));
      assert.ok(asmBody.scopes_supported.includes("fleet:read"));

      // DCR
      const dcr = await worker.default.fetch(
        new Request("https://mcpx.security.cab/register", {
          method: "POST",
          headers: { "content-type": "application/json" },
          body: JSON.stringify({
            client_name: "ChatGPT E2E Seat",
            redirect_uris: ["https://chatgpt.example/cb"],
          }),
        }),
        env,
      );
      assert.equal(dcr.status, 201);
      const { client_id } = await dcr.json();
      assert.ok(client_id);

      // GET /authorize renders rich consent HTML with seat, repos, capabilities, scope, resource
      const { verifier, challenge } = pkcePair();
      const accessJwt = makeAccessJwt(rsa, { aud: ACCESS_AUD, teamDomain: TEAM_DOMAIN });
      const authzUrl = new URL("https://mcpx.security.cab/authorize");
      authzUrl.searchParams.set("response_type", "code");
      authzUrl.searchParams.set("client_id", client_id);
      authzUrl.searchParams.set("redirect_uri", "https://chatgpt.example/cb");
      authzUrl.searchParams.set("code_challenge", challenge);
      authzUrl.searchParams.set("code_challenge_method", "S256");
      authzUrl.searchParams.set("resource", RESOURCE);
      authzUrl.searchParams.set("scope", "mcpx fleet:read");
      authzUrl.searchParams.set("seat", "chatgpt-sandbox-01");
      authzUrl.searchParams.set("repos", "developing-today/code");
      authzUrl.searchParams.set("capabilities", "fleet.enrollment.status");
      authzUrl.searchParams.set("state", "xyz123");

      const authGet = await worker.default.fetch(
        new Request(authzUrl, { headers: { "cf-access-jwt-assertion": accessJwt } }),
        env,
      );
      assert.equal(authGet.status, 200);
      const html = await authGet.text();
      assert.ok(html.includes("chatgpt-sandbox-01"));
      assert.ok(html.includes("developing-today/code"));
      assert.ok(html.includes("fleet.enrollment.status"));
      assert.ok(html.includes("fleet:read"));
      assert.ok(html.includes(RESOURCE));
      const nonceMatch = /name="nonce"\s+value="([^"]+)"/.exec(html);
      assert.ok(nonceMatch, "consent form must include hidden nonce");

      // POST /authorize approve
      const form = new URLSearchParams({
        nonce: nonceMatch[1],
        decision: "approve",
      });
      const authPost = await worker.default.fetch(
        new Request("https://mcpx.security.cab/authorize", {
          method: "POST",
          headers: {
            "content-type": "application/x-www-form-urlencoded",
            "cf-access-jwt-assertion": accessJwt,
          },
          body: form.toString(),
          redirect: "manual",
        }),
        env,
      );
      assert.equal(authPost.status, 302);
      const location = new URL(authPost.headers.get("location"));
      const code = location.searchParams.get("code");
      assert.ok(code);
      assert.equal(location.searchParams.get("state"), "xyz123");

      // POST /token exchange
      const tokRes = await worker.default.fetch(
        new Request("https://mcpx.security.cab/token", {
          method: "POST",
          headers: { "content-type": "application/x-www-form-urlencoded" },
          body: new URLSearchParams({
            grant_type: "authorization_code",
            code,
            redirect_uri: "https://chatgpt.example/cb",
            client_id,
            code_verifier: verifier,
            resource: RESOURCE,
          }).toString(),
        }),
        env,
      );
      assert.equal(tokRes.status, 200);
      const tok = await tokRes.json();
      assert.ok(tok.access_token);
      assert.ok(tok.refresh_token);
      assert.equal(tok.resource, RESOURCE);
      assert.equal(tok.scope, "mcpx fleet:read");
      assert.ok(tok.agent_id?.startsWith("agt_"));

      // Tokens are stored hashed at rest, never raw plaintext
      assert.equal(kv.hasRawKeyContaining(tok.access_token), false);
      assert.equal(kv.hasRawKeyContaining(tok.refresh_token), false);

      // Narrow capability `fleet.enrollment.status` must NOT authorize full `?ns=fleet` namespace widening.
      const nsWiden = await worker.default.fetch(
        new Request("https://mcpx.security.cab/mcp?ns=fleet", {
          method: "POST",
          headers: {
            authorization: `Bearer ${tok.access_token}`,
            "content-type": "application/json",
          },
          body: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/list" }),
        }),
        env,
      );
      assert.equal(nsWiden.status, 403);

      // Discovery-only `/mcp` without `?ns=` widening succeeds (200).
      const mcpRes = await worker.default.fetch(
        new Request("https://mcpx.security.cab/mcp", {
          method: "POST",
          headers: {
            authorization: `Bearer ${tok.access_token}`,
            "content-type": "application/json",
          },
          body: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/list" }),
        }),
        env,
      );
      assert.equal(mcpRes.status, 200);
    } finally {
      router.restore();
    }
  });

  it("F21 & F22: bootstrap mint + exchange, POST /revoke, and POST /logout", async () => {
    // Oracle: PROJECT.md IC-2 — single-use bootstrap issues scoped token; revoke & logout immediately invalidate it.
    const worker = await importWorker(join(M4_ROOT, "pkgs/mcpx/worker/src/index.ts"));
    const testTeam = "test-team-t1-boot.cloudflareaccess.com";
    const rsa = generateRsaFixture("m4-t1-boot-kid");
    const kv = new FakeKVNamespace();
    const env = { ...makeEnv(kv), ACCESS_TEAM_DOMAIN: testTeam };
    const router = installFetchRouter([
      (_req, url) => {
        if (url.hostname === testTeam && url.pathname === "/cdn-cgi/access/certs") {
          return new Response(JSON.stringify(rsa.jwksJson), { headers: { "content-type": "application/json" } });
        }
        return undefined;
      },
      async () => new Response(JSON.stringify({ jsonrpc: "2.0", id: 1, result: {} }), { headers: { "content-type": "application/json" } }),
    ]);

    try {
      const accessJwt = makeAccessJwt(rsa, { aud: ACCESS_AUD, teamDomain: testTeam });
      const mint = await worker.default.fetch(
        new Request("https://mcpx.security.cab/oauth/bootstrap/mint", {
          method: "POST",
          headers: { "content-type": "application/json", "cf-access-jwt-assertion": accessJwt },
          body: JSON.stringify({
            seat: "clean-seat-01",
            repos: ["developing-today/code"],
            capabilities: ["fleet.*"],
            scope: "fleet:read fleet:queue",
            resource: RESOURCE,
            ttl_seconds: 120,
          }),
        }),
        env,
      );
      assert.equal(mint.status, 201);
      const minted = await mint.json();
      assert.ok(minted.bootstrap_token);
      assert.equal(kv.hasRawKeyContaining(minted.bootstrap_token), false);

      const exch = await worker.default.fetch(
        new Request("https://mcpx.security.cab/oauth/bootstrap/exchange", {
          method: "POST",
          headers: { "content-type": "application/json" },
          body: JSON.stringify({ bootstrap_token: minted.bootstrap_token, resource: RESOURCE }),
        }),
        env,
      );
      assert.equal(exch.status, 200);
      const tok = await exch.json();
      assert.ok(tok.access_token);
      assert.equal(tok.agent_id, minted.agent_id);

      // Revoke immediately blocks token
      const rev = await worker.default.fetch(
        new Request("https://mcpx.security.cab/revoke", {
          method: "POST",
          headers: { "content-type": "application/x-www-form-urlencoded" },
          body: new URLSearchParams({ token: tok.access_token }).toString(),
        }),
        env,
      );
      assert.equal(rev.status, 200);

      const afterRev = await worker.default.fetch(
        new Request("https://mcpx.security.cab/mcp?ns=fleet", {
          method: "POST",
          headers: { authorization: `Bearer ${tok.access_token}`, "content-type": "application/json" },
          body: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/list" }),
        }),
        env,
      );
      assert.equal(afterRev.status, 401);

      // Test POST /logout revokes a second bootstrap session
      const mint2 = await worker.default.fetch(
        new Request("https://mcpx.security.cab/oauth/bootstrap/mint", {
          method: "POST",
          headers: { "content-type": "application/json", "cf-access-jwt-assertion": accessJwt },
          body: JSON.stringify({
            seat: "clean-seat-02",
            repos: ["developing-today/code"],
            capabilities: ["fleet.enrollment.status"],
            scope: "fleet:read",
            resource: RESOURCE,
          }),
        }),
        env,
      );
      const minted2 = await mint2.json();
      const tok2 = await (
        await worker.default.fetch(
          new Request("https://mcpx.security.cab/oauth/bootstrap/exchange", {
            method: "POST",
            headers: { "content-type": "application/json" },
            body: JSON.stringify({ bootstrap_token: minted2.bootstrap_token }),
          }),
          env,
        )
      ).json();
      const logout = await worker.default.fetch(
        new Request("https://mcpx.security.cab/logout", {
          method: "POST",
          headers: { authorization: `Bearer ${tok2.access_token}` },
        }),
        env,
      );
      assert.equal(logout.status, 200);
      const afterLogout = await worker.default.fetch(
        new Request("https://mcpx.security.cab/mcp?ns=fleet", {
          method: "POST",
          headers: { authorization: `Bearer ${tok2.access_token}`, "content-type": "application/json" },
          body: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/list" }),
        }),
        env,
      );
      assert.equal(afterLogout.status, 401);
    } finally {
      router.restore();
    }
  });
});
