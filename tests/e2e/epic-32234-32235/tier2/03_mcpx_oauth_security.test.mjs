// Tier 2 — Boundary, Corner & Security Cases: M4 (mcpx OAuth)
// Oracle: PROJECT.md IC-2 — RFC 8707 mismatch, XSS escape, ?ns=* refusal, code/RT replay family burn,
// bootstrap query-string refusal, double-spend refusal, expired/revoked token refusal.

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
const ACCESS_AUD = "e2e-mcpx-sec-aud";
const RESOURCE = "https://mcpx.security.cab/mcp";

function pkcePair(verifier = "e2e-sec-verifier-0123456789abcdef0123456789abcdef") {
  return { verifier, challenge: b64url(createHash("sha256").update(verifier).digest()) };
}

function makeEnv(kv) {
  return {
    OAUTH_KV: kv,
    ACCESS_AUD,
    ACCESS_TEAM_DOMAIN: TEAM_DOMAIN,
    BRIDGE_BASE: "https://bridge.internal",
    ACCESS_CLIENT_ID: "bridge-id",
    ACCESS_CLIENT_SECRET: "bridge-secret",
    MACHINE_BEARER: "machine-bearer-sec",
  };
}

describe("Tier 2 / M4 mcpx OAuth security & boundary cases", { skip: M4_ROOT ? false : "M4 worktree not found" }, () => {
  it("rejects mismatched RFC 8707 resource, escapes XSS in consent HTML, and blocks ?ns=* escalation", async () => {
    const worker = await importWorker(join(M4_ROOT, "pkgs/mcpx/worker/src/index.ts"));
    const testTeam = "test-team-t2-sec1.cloudflareaccess.com";
    const rsa = generateRsaFixture("m4-sec-1");
    const clock = createTestClock();
    const kv = new FakeKVNamespace(clock);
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
      // Register client with XSS payload in client_name
      const dcr = await worker.default.fetch(
        new Request("https://mcpx.security.cab/register", {
          method: "POST",
          headers: { "content-type": "application/json" },
          body: JSON.stringify({
            client_name: `<script>alert("xss")</script>`,
            redirect_uris: ["https://client.example/cb"],
          }),
        }),
        env,
      );
      const { client_id } = await dcr.json();

      // Wrong RFC 8707 resource on /authorize rejected
      const { verifier, challenge } = pkcePair();
      const badResUrl = new URL("https://mcpx.security.cab/authorize");
      badResUrl.searchParams.set("response_type", "code");
      badResUrl.searchParams.set("client_id", client_id);
      badResUrl.searchParams.set("redirect_uri", "https://client.example/cb");
      badResUrl.searchParams.set("code_challenge", challenge);
      badResUrl.searchParams.set("code_challenge_method", "S256");
      badResUrl.searchParams.set("resource", "https://evil.example/mcp");
      badResUrl.searchParams.set("scope", "fleet:read");
      const badRes = await worker.default.fetch(
        new Request(badResUrl, { headers: { "cf-access-jwt-assertion": accessJwt } }),
        env,
      );
      assert.equal(badRes.status, 400);

      // Valid resource renders escaped HTML (no raw <script>)
      badResUrl.searchParams.set("resource", RESOURCE);
      badResUrl.searchParams.set("seat", `seat-<img src=x onerror=alert(1)>`);
      badResUrl.searchParams.set("repos", "developing-today/code");
      badResUrl.searchParams.set("capabilities", "fleet.enrollment.status");
      const getOk = await worker.default.fetch(
        new Request(badResUrl, { headers: { "cf-access-jwt-assertion": accessJwt } }),
        env,
      );
      assert.equal(getOk.status, 200);
      const html = await getOk.text();
      assert.ok(!html.includes(`<script>alert("xss")</script>`), "XSS client_name must be HTML-escaped");
      assert.ok(!html.includes(`<img src=x onerror=alert(1)>`), "XSS seat must be HTML-escaped");
      assert.ok(html.includes("&lt;script&gt;"));

      // Approve and exchange code
      const nonce = /name="nonce"\s+value="([^"]+)"/.exec(html)[1];
      const approve = await worker.default.fetch(
        new Request("https://mcpx.security.cab/authorize", {
          method: "POST",
          headers: { "content-type": "application/x-www-form-urlencoded", "cf-access-jwt-assertion": accessJwt },
          body: new URLSearchParams({ nonce, decision: "approve" }).toString(),
          redirect: "manual",
        }),
        env,
      );
      const code = new URL(approve.headers.get("location")).searchParams.get("code");

      // Wrong resource on /token rejected
      const badTok = await worker.default.fetch(
        new Request("https://mcpx.security.cab/token", {
          method: "POST",
          headers: { "content-type": "application/x-www-form-urlencoded" },
          body: new URLSearchParams({
            grant_type: "authorization_code",
            code,
            redirect_uri: "https://client.example/cb",
            client_id,
            code_verifier: verifier,
            resource: "https://wrong.example/mcp",
          }).toString(),
        }),
        env,
      );
      assert.equal(badTok.status, 400);

      // Re-issue a fresh code, exchange properly, test ?ns=* refusal & replay burn
      const get2 = await worker.default.fetch(
        new Request(badResUrl, { headers: { "cf-access-jwt-assertion": accessJwt } }),
        env,
      );
      const nonce2 = /name="nonce"\s+value="([^"]+)"/.exec(await get2.text())[1];
      const approve2 = await worker.default.fetch(
        new Request("https://mcpx.security.cab/authorize", {
          method: "POST",
          headers: { "content-type": "application/x-www-form-urlencoded", "cf-access-jwt-assertion": accessJwt },
          body: new URLSearchParams({ nonce: nonce2, decision: "approve" }).toString(),
          redirect: "manual",
        }),
        env,
      );
      const code2 = new URL(approve2.headers.get("location")).searchParams.get("code");

      const okTok = await (
        await worker.default.fetch(
          new Request("https://mcpx.security.cab/token", {
            method: "POST",
            headers: { "content-type": "application/x-www-form-urlencoded" },
            body: new URLSearchParams({
              grant_type: "authorization_code",
              code: code2,
              redirect_uri: "https://client.example/cb",
              client_id,
              code_verifier: verifier,
              resource: RESOURCE,
            }).toString(),
          }),
          env,
        )
      ).json();
      assert.ok(okTok.access_token);

      // ?ns=* widening MUST be refused 403
      const widen = await worker.default.fetch(
        new Request("https://mcpx.security.cab/mcp?ns=*", {
          method: "POST",
          headers: { authorization: `Bearer ${okTok.access_token}`, "content-type": "application/json" },
          body: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/list" }),
        }),
        env,
      );
      assert.equal(widen.status, 403);

      // Replaying code2 burns the entire family — existing access_token stops working!
      const replay = await worker.default.fetch(
        new Request("https://mcpx.security.cab/token", {
          method: "POST",
          headers: { "content-type": "application/x-www-form-urlencoded" },
          body: new URLSearchParams({
            grant_type: "authorization_code",
            code: code2,
            redirect_uri: "https://client.example/cb",
            client_id,
            code_verifier: verifier,
            resource: RESOURCE,
          }).toString(),
        }),
        env,
      );
      assert.equal(replay.status, 400);
      assert.equal((await replay.json()).error, "invalid_grant");

      const afterBurn = await worker.default.fetch(
        new Request("https://mcpx.security.cab/mcp?ns=fleet", {
          method: "POST",
          headers: { authorization: `Bearer ${okTok.access_token}`, "content-type": "application/json" },
          body: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/list" }),
        }),
        env,
      );
      assert.equal(afterBurn.status, 401);
    } finally {
      router.restore();
    }
  });

  it("rejects bootstrap token in query string, double-spend, rotated RT replay, and expired tokens", async () => {
    const worker = await importWorker(join(M4_ROOT, "pkgs/mcpx/worker/src/index.ts"));
    const testTeam2 = "test-team-t2-sec2.cloudflareaccess.com";
    const rsa = generateRsaFixture("m4-sec-2");
    const clock = createTestClock();
    const kv = new FakeKVNamespace(clock);
    const env = { ...makeEnv(kv), ACCESS_TEAM_DOMAIN: testTeam2 };
    const router = installFetchRouter([
      (_req, url) => {
        if (url.hostname === testTeam2 && url.pathname === "/cdn-cgi/access/certs") {
          return new Response(JSON.stringify(rsa.jwksJson), { headers: { "content-type": "application/json" } });
        }
        return undefined;
      },
      async () => new Response(JSON.stringify({ jsonrpc: "2.0", id: 1, result: {} }), { headers: { "content-type": "application/json" } }),
    ]);

    try {
      // Bootstrap token in URL query string MUST be refused 400
      const qs = await worker.default.fetch(
        new Request("https://mcpx.security.cab/oauth/bootstrap/exchange?bootstrap_token=mcpx_boot_secret", {
          method: "POST",
          headers: { "content-type": "application/json" },
          body: JSON.stringify({}),
        }),
        env,
      );
      assert.equal(qs.status, 400);

      // Mint bootstrap without Access JWT -> 403
      const noJwt = await worker.default.fetch(
        new Request("https://mcpx.security.cab/oauth/bootstrap/mint", {
          method: "POST",
          headers: { "content-type": "application/json" },
          body: JSON.stringify({ seat: "s", repos: ["developing-today/code"], capabilities: ["fleet.*"], scope: "fleet:read" }),
        }),
        env,
      );
      assert.equal(noJwt.status, 403);

      // Mint valid bootstrap
      const accessJwt = makeAccessJwt(rsa, { aud: ACCESS_AUD, teamDomain: testTeam2 });
      const minted = await (
        await worker.default.fetch(
          new Request("https://mcpx.security.cab/oauth/bootstrap/mint", {
            method: "POST",
            headers: { "content-type": "application/json", "cf-access-jwt-assertion": accessJwt },
            body: JSON.stringify({
              seat: "boot-sec",
              repos: ["developing-today/code"],
              capabilities: ["fleet.*"],
              scope: "fleet:read",
              resource: RESOURCE,
              ttl_seconds: 120,
              token_ttl_seconds: 60,
            }),
          }),
          env,
        )
      ).json();

      // First exchange succeeds
      const ex1 = await worker.default.fetch(
        new Request("https://mcpx.security.cab/oauth/bootstrap/exchange", {
          method: "POST",
          headers: { "content-type": "application/json" },
          body: JSON.stringify({ bootstrap_token: minted.bootstrap_token }),
        }),
        env,
      );
      assert.equal(ex1.status, 200);
      const tok1 = await ex1.json();

      // Double-spend fails 400 invalid_grant
      const ex2 = await worker.default.fetch(
        new Request("https://mcpx.security.cab/oauth/bootstrap/exchange", {
          method: "POST",
          headers: { "content-type": "application/json" },
          body: JSON.stringify({ bootstrap_token: minted.bootstrap_token }),
        }),
        env,
      );
      assert.equal(ex2.status, 400);
      assert.equal((await ex2.json()).error, "invalid_grant");

      // Rotate refresh token once
      const rot1 = await worker.default.fetch(
        new Request("https://mcpx.security.cab/token", {
          method: "POST",
          headers: { "content-type": "application/x-www-form-urlencoded" },
          body: new URLSearchParams({
            grant_type: "refresh_token",
            client_id: "bootstrap-cli",
            refresh_token: tok1.refresh_token,
            resource: RESOURCE,
          }).toString(),
        }),
        env,
      );
      assert.equal(rot1.status, 200);
      const tok2 = await rot1.json();

      // Replay OLD refresh token -> burns family -> tok2 access token revoked!
      const rtReplay = await worker.default.fetch(
        new Request("https://mcpx.security.cab/token", {
          method: "POST",
          headers: { "content-type": "application/x-www-form-urlencoded" },
          body: new URLSearchParams({
            grant_type: "refresh_token",
            client_id: "bootstrap-cli",
            refresh_token: tok1.refresh_token,
            resource: RESOURCE,
          }).toString(),
        }),
        env,
      );
      assert.equal(rtReplay.status, 400);
      assert.equal((await rtReplay.json()).error, "invalid_grant");

      const afterRtBurn = await worker.default.fetch(
        new Request("https://mcpx.security.cab/mcp?ns=fleet", {
          method: "POST",
          headers: { authorization: `Bearer ${tok2.access_token}`, "content-type": "application/json" },
          body: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/list" }),
        }),
        env,
      );
      assert.equal(afterRtBurn.status, 401);

      // Expired access token rejected
      const mintedExp = await (
        await worker.default.fetch(
          new Request("https://mcpx.security.cab/oauth/bootstrap/mint", {
            method: "POST",
            headers: { "content-type": "application/json", "cf-access-jwt-assertion": accessJwt },
            body: JSON.stringify({
              seat: "boot-exp",
              repos: ["developing-today/code"],
              capabilities: ["fleet.*"],
              scope: "fleet:read",
              resource: RESOURCE,
              token_ttl_seconds: 60,
            }),
          }),
          env,
        )
      ).json();
      const tokExp = await (
        await worker.default.fetch(
          new Request("https://mcpx.security.cab/oauth/bootstrap/exchange", {
            method: "POST",
            headers: { "content-type": "application/json" },
            body: JSON.stringify({ bootstrap_token: mintedExp.bootstrap_token }),
          }),
          env,
        )
      ).json();
      clock.advanceSec(61);
      const afterExp = await worker.default.fetch(
        new Request("https://mcpx.security.cab/mcp?ns=fleet", {
          method: "POST",
          headers: { authorization: `Bearer ${tokExp.access_token}`, "content-type": "application/json" },
          body: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/list" }),
        }),
        env,
      );
      assert.equal(afterExp.status, 401);
    } finally {
      router.restore();
    }
  });
});
