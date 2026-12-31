// Tests for POST /oidc/exchange on mcpx worker (src/oidc-exchange.ts).
// Oracles:
//   - Rejects non-POST (405) and missing OIDC JWT (401).
//   - Exchanges a verified GitHub Actions OIDC JWT via fleet-hosted POST /v1/oidc/verify
//     for a 15-minute opaque access token stored under SHA-256 in OAUTH_KV.
//   - The minted token authenticates standard `authenticateAccessToken` with exact scopes,
//     capabilities, repos, and `enrollment_method: "gha-oidc"`.
//   - Scrubs upstream service token and raw OIDC JWT from error responses.

import { describe, expect, it } from "vitest";
import { handleOidcExchange } from "../src/oidc-exchange";
import { authenticateAccessToken, sha256Hex } from "../src/oauth";

const SERVICE_TOKEN = "fleet-svc-secret-for-oidc-exchange-test";
const OIDC_JWT = "eyJhbGciOiJSUzI1NiJ9.eyJzdWIiOiJyZXBvOmRldmVsb3BpbmctdG9kYXkvY29kZSJ9.sig";

function makeMockKv() {
  const store = new Map<string, string>();
  return {
    store,
    get: async (key: string, type?: string) => {
      const v = store.get(key);
      if (v === undefined) return null;
      return type === "json" ? JSON.parse(v) : v;
    },
    put: async (key: string, value: string) => {
      store.set(key, value);
    },
    delete: async (key: string) => {
      store.delete(key);
    },
  };
}

describe("mcpx OIDC token exchange (oidc-exchange.ts)", () => {
  it("oidc-exchange oracle: rejects non-POST with 405 and missing JWT with 401", async () => {
    const kv = makeMockKv();
    const env: any = { OAUTH_KV: kv, ACCESS_AUD: "aud", ACCESS_TEAM_DOMAIN: "t.cloudflareaccess.com" };
    const getRes = await handleOidcExchange(new Request("https://mcpx.security.cab/oidc/exchange"), env);
    expect(getRes.status).toBe(405);
    const noJwtRes = await handleOidcExchange(
      new Request("https://mcpx.security.cab/oidc/exchange", { method: "POST", body: "{}" }),
      env,
    );
    expect(noJwtRes.status).toBe(401);
  });

  it("oidc-exchange oracle: mints 15-minute scoped TokenRecord usable by authenticateAccessToken", async () => {
    const kv = makeMockKv();
    let seenAuth = "";
    let seenBody: any = null;
    const env: any = {
      OAUTH_KV: kv,
      ACCESS_AUD: "aud",
      ACCESS_TEAM_DOMAIN: "t.cloudflareaccess.com",
      FLEET_HOSTED_BASE: "https://fleet-hosted.internal",
      FLEET_HOSTED_SERVICE_TOKEN: SERVICE_TOKEN,
      FLEET_HOSTED: {
        fetch: async (url: string, init?: RequestInit) => {
          expect(url).toBe("https://fleet-hosted.internal/v1/oidc/verify");
          seenAuth = new Headers(init?.headers).get("authorization") ?? "";
          seenBody = JSON.parse(String(init?.body ?? "{}"));
          return new Response(
            JSON.stringify({
              ok: true,
              issuer: "https://token.actions.githubusercontent.com",
              sub: "repo:developing-today/code:ref:refs/heads/feat/oidc",
              repository: "developing-today/code",
              ref: "refs/heads/feat/oidc",
              workflow_ref: "developing-today/code/.github/workflows/ci.yml@refs/heads/feat/oidc",
              event_name: "push",
              run_id: "998877",
              actor: "octocat",
              oidc_claims: {
                iss: "https://token.actions.githubusercontent.com",
                jti: "jti-123",
                sub: "repo:developing-today/code:ref:refs/heads/feat/oidc",
                aud: "https://mcpx.security.cab",
                repository: "developing-today/code",
                ref: "refs/heads/feat/oidc",
                head_ref: "feat/oidc",
                sha: "deadbeef01234567",
                workflow: "CI",
                workflow_ref: "developing-today/code/.github/workflows/ci.yml@refs/heads/feat/oidc",
                run_id: "998877",
                run_attempt: "2",
                actor: "octocat",
                custom_org_claim: "preserved-value",
              },
              grant_ids: ["devtoday-ci-mcp"],
              scopes: ["fleet:pr:write", "fleet:read"],
              tools: ["fleet.repo.git.push", "fleet.repo.patch.apply"],
              repos: ["developing-today/code"],
            }),
            { status: 200, headers: { "content-type": "application/json" } },
          );
        },
      },
    };

    const res = await handleOidcExchange(
      new Request("https://mcpx.security.cab/oidc/exchange", {
        method: "POST",
        headers: {
          authorization: `Bearer ${OIDC_JWT}`,
          "content-type": "application/json",
        },
        body: JSON.stringify({ tools: ["fleet.repo.git.push"] }),
      }),
      env,
    );
    expect(res.status).toBe(200);
    expect(seenAuth).toBe(`Bearer ${SERVICE_TOKEN}`);
    expect(seenBody.oidc_jwt).toBe(OIDC_JWT);
    expect(seenBody.requested_tools).toEqual(["fleet.repo.git.push"]);

    const body = (await res.json()) as any;
    expect(body.token_type).toBe("Bearer");
    expect(body.expires_in).toBe(900);
    expect(body.scope).toBe("fleet:pr:write fleet:read");
    expect(body.git_url).toBe("https://mcpx.security.cab/git/developing-today/code.git");
    expect(body.access_token).toBeTruthy();
    expect(body.oidc_issuer).toBe("https://token.actions.githubusercontent.com");
    expect(body.repository).toBe("developing-today/code");
    expect(body.ref).toBe("feat/oidc");
    expect(body.workflow).toBe("CI");
    expect(body.actor).toBe("octocat");
    expect(body.run_id).toBe("998877");
    expect(body.sha).toBe("deadbeef01234567");
    expect(body.oidc_claims.custom_org_claim).toBe("preserved-value");
    expect(body.oidc_claims.run_attempt).toBe("2");

    // Stored under SHA-256 hash, never plaintext
    const hash = await sha256Hex(body.access_token);
    expect(kv.store.has(`at:${hash}`)).toBe(true);
    expect(kv.store.has(`at:${body.access_token}`)).toBe(false);

    // Accepted by standard authenticateAccessToken with full oidc_claims preserved verbatim
    const auth = await authenticateAccessToken(
      new Request("https://mcpx.security.cab/mcp", {
        headers: { authorization: `Bearer ${body.access_token}` },
      }),
      env,
    );
    expect(auth.ok).toBe(true);
    if (auth.ok) {
      expect(auth.token.enrollment_method).toBe("gha-oidc");
      expect(auth.token.repos).toEqual(["developing-today/code"]);
      expect(auth.token.capabilities).toEqual(["fleet.repo.git.push", "fleet.repo.patch.apply"]);
      expect(auth.token.oidc_issuer).toBe("https://token.actions.githubusercontent.com");
      expect(auth.token.oidc_claims?.jti).toBe("jti-123");
      expect(auth.token.oidc_claims?.sha).toBe("deadbeef01234567");
      expect(auth.token.oidc_claims?.run_attempt).toBe("2");
      expect(auth.token.oidc_claims?.custom_org_claim).toBe("preserved-value");
    }
  });

  it("oidc-exchange oracle: scrubs service token and OIDC JWT on upstream error", async () => {
    const kv = makeMockKv();
    const env: any = {
      OAUTH_KV: kv,
      ACCESS_AUD: "aud",
      ACCESS_TEAM_DOMAIN: "t.cloudflareaccess.com",
      FLEET_HOSTED_BASE: "https://fleet-hosted.internal",
      FLEET_HOSTED_SERVICE_TOKEN: SERVICE_TOKEN,
      FLEET_HOSTED: {
        fetch: async () =>
          new Response(`denied ${SERVICE_TOKEN} jwt=${OIDC_JWT}`, {
            status: 403,
            headers: { "content-type": "text/plain" },
          }),
      },
    };
    const res = await handleOidcExchange(
      new Request("https://mcpx.security.cab/oidc/exchange", {
        method: "POST",
        headers: { authorization: `Bearer ${OIDC_JWT}` },
      }),
      env,
    );
    expect(res.status).toBe(403);
    const text = await res.text();
    expect(text.includes(SERVICE_TOKEN)).toBe(false);
    expect(text.includes(OIDC_JWT)).toBe(false);
    expect(text.includes("[REDACTED]")).toBe(true);
  });
});
