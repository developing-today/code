/**
 * Surface C worker wiring, slice H4 (#14262, child of #9086).
 *
 * Oracle: CEN-C15's current-state record on #14262 — the backend
 * is merged, but H3's session core was not wired as surface C's
 * injected `resolveOwnerSession` and `worker.ts` did not mount the
 * handler. The suite fails if the worker does not mount surface C
 * ahead of the browser-session gate, if minting resolves anything
 * but the live H3 browser session, if the routes answer anything
 * but a structured 503 while no composition is supplied, or if the
 * full loop (issue → exchange → act → revoke → next request
 * denies) breaks end to end through `handlePmServiceFetch`. The H3
 * sliding 12h idle-cookie invariant also requires Surface C responses
 * to preserve the refresh returned by owner-session authentication.
 */
import { beforeAll, describe, expect, test } from "bun:test";
import { handlePmServiceFetch, type PmServiceEnv, type SurfaceCComposition } from "../src/worker.ts";
import type { BrowserOAuthDeps, PendingLogin, PendingLoginStore } from "../src/oauth-pkce.ts";
import { createBrowserSession, type BrowserSession, type BrowserSessionStore } from "../src/session.ts";
import { InMemoryAgentCredentialStore } from "../src/agent-credential-store.ts";
import type { AccessTokenClaims } from "../src/agent-credentials.ts";
import type { AgentAudit } from "../src/agent-front-door.ts";
import type { JsonWebKeySet, ResolvedPrincipal } from "../src/front-door.ts";

class Pending implements PendingLoginStore {
  value: PendingLogin | null = null;
  async put(value: PendingLogin) {
    this.value = value;
  }
  async get(state: string) {
    return this.value?.state === state ? this.value : null;
  }
  async delete(state: string) {
    if (this.value?.state === state) this.value = null;
  }
}
class Sessions implements BrowserSessionStore {
  values = new Map<string, BrowserSession>();
  async get(id: string) {
    return this.values.get(id) ?? null;
  }
  async put(value: BrowserSession) {
    this.values.set(value.id, value);
  }
  async touch(id: string, lastSeenAt: number) {
    const value = this.values.get(id);
    if (value) this.values.set(id, { ...value, lastSeenAt });
  }
  async delete(id: string) {
    this.values.delete(id);
  }
}

const NOW_SEC = 1_800_000_000;
const NOW_MS = NOW_SEC * 1000;
const ISSUER = "https://provider.example";
const AUDIENCE = "fleet-service";
const ACCOUNT = "account-1";
const BINDING = "binding-1";
const BASE = "https://pm.example.test";

const PRINCIPAL: ResolvedPrincipal = {
  accountId: ACCOUNT,
  bindingId: BINDING,
  roles: ["owner"],
  providerSub: "github|123",
  tokenId: "owner-session-1",
};

let privateKey: CryptoKey;
let jwks: JsonWebKeySet;
beforeAll(async () => {
  const pair = await crypto.subtle.generateKey(
    { name: "RSASSA-PKCS1-v1_5", modulusLength: 2048, publicExponent: new Uint8Array([1, 0, 1]), hash: "SHA-256" },
    true,
    ["sign", "verify"],
  );
  privateKey = pair.privateKey;
  jwks = { keys: [{ ...(await crypto.subtle.exportKey("jwk", pair.publicKey)), kid: "surface-c-fixture" }] };
});

async function signClaims(claims: AccessTokenClaims): Promise<string> {
  const encode = (value: unknown) => Buffer.from(JSON.stringify(value)).toString("base64url");
  const head = encode({ alg: "RS256", kid: "surface-c-fixture" });
  const body = encode({
    iss: ISSUER,
    aud: claims.audience,
    sub: `agent:${claims.jti}`,
    jti: claims.jti,
    binding_id: claims.bindingId,
    scope: claims.tenantId,
    roles: claims.roles,
    iat: claims.issuedAt,
    exp: claims.expiresAt,
  });
  const signature = await crypto.subtle.sign(
    "RSASSA-PKCS1-v1_5",
    privateKey,
    new TextEncoder().encode(`${head}.${body}`),
  );
  return `${head}.${body}.${Buffer.from(signature).toString("base64url")}`;
}

function browserOAuth(sessions: Sessions): BrowserOAuthDeps {
  return {
    provider: {
      authorizationEndpoint: "https://id.example.test/authorize",
      clientId: "pm-service",
      redirectUri: "https://pm.example.test/oauth/callback",
      exchangeCode: async () => {
        throw new Error("unexpected token exchange");
      },
    },
    pending: new Pending(),
    sessions,
    resolveLivePrincipal: async () => PRINCIPAL,
    frontDoor: {
      issuer: ISSUER,
      audience: "pm-service",
      jwks: { keys: [] },
      resolveAccountId: async () => ACCOUNT,
      loadRoles: async () => ["owner"],
    },
    now: () => NOW_MS,
  };
}

function surfaceC(audits: AgentAudit[]): SurfaceCComposition {
  return {
    store: new InMemoryAgentCredentialStore(),
    frontDoor: {
      issuer: ISSUER,
      audience: AUDIENCE,
      jwks,
      now: () => NOW_SEC,
      resolveAccountId: async () => ACCOUNT,
      loadRoles: async () => ["owner", "agent"],
      audit: async (actor) => {
        audits.push(actor);
      },
    },
    mintAccessToken: signClaims,
    auditLifecycle: async () => {},
    now: () => NOW_SEC,
    generateJti: () => "worker-credential-1",
    generateSecret: () => "worker-fixture-secret",
  };
}

describe("PM worker surface C wiring (H4 #14262)", () => {
  test("unconfigured composition answers a structured 503, never a stub mint", async () => {
    const env: PmServiceEnv = { BROWSER_OAUTH: browserOAuth(new Sessions()) };
    const issued = await handlePmServiceFetch(
      new Request(`${BASE}/api/agent-credentials`, { method: "POST", body: "{}" }),
      env,
    );
    expect(issued.status).toBe(503);
    const whoami = await handlePmServiceFetch(new Request(`${BASE}/api/agent/whoami`), env);
    expect(whoami.status).toBe(503);
    const token = await handlePmServiceFetch(new Request(`${BASE}/oauth/token`, { method: "POST", body: "{}" }), env);
    expect(token.status).toBe(503);
  });

  test("minting denies without the H3 browser session cookie", async () => {
    const env: PmServiceEnv = {
      BROWSER_OAUTH: browserOAuth(new Sessions()),
      SURFACE_C: surfaceC([]),
    };
    const denied = await handlePmServiceFetch(
      new Request(`${BASE}/api/agent-credentials`, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ tenantId: BINDING, audience: AUDIENCE }),
      }),
      env,
    );
    expect(denied.status).toBe(401);
  });

  test("issue → exchange → act → revoke → next request denies, through the worker", async () => {
    const sessions = new Sessions();
    const audits: AgentAudit[] = [];
    const env: PmServiceEnv = {
      BROWSER_OAUTH: browserOAuth(sessions),
      SURFACE_C: surfaceC(audits),
    };
    const setCookie = await createBrowserSession(PRINCIPAL, { store: sessions, now: () => NOW_MS });
    const cookie = (setCookie.split(";")[0] ?? "") as string;
    expect(cookie.startsWith("__Host-pm_session=")).toBe(true);

    const issued = await handlePmServiceFetch(
      new Request(`${BASE}/api/agent-credentials`, {
        method: "POST",
        headers: { cookie, "content-type": "application/json" },
        body: JSON.stringify({ tenantId: BINDING, audience: AUDIENCE, ttlSec: 3600 }),
      }),
      env,
    );
    expect(issued.status).toBe(201);
    expect(issued.headers.get("set-cookie")).toContain(cookie);
    expect(issued.headers.get("set-cookie")).toMatch(/Max-Age=43200/i);
    expect(issued.headers.get("set-cookie")).toContain("Max-Age=43200");
    const issuedBody = (await issued.json()) as { credential: { jti: string }; secret: string };
    expect(issuedBody.credential.jti).toBe("worker-credential-1");
    expect(issuedBody.secret).toBe("worker-fixture-secret");

    const exchanged = await handlePmServiceFetch(
      new Request(`${BASE}/oauth/token`, {
        method: "POST",
        headers: { "content-type": "application/x-www-form-urlencoded" },
        body: new URLSearchParams({
          grant_type: "client_credentials",
          client_id: issuedBody.credential.jti,
          client_secret: issuedBody.secret,
          audience: AUDIENCE,
        }).toString(),
      }),
      env,
    );
    expect(exchanged.status).toBe(200);
    const exchangedBody = (await exchanged.json()) as { access_token: string };
    expect(exchangedBody.access_token).toBeTruthy();

    const whoami = await handlePmServiceFetch(
      new Request(`${BASE}/api/agent/whoami`, {
        headers: { authorization: `Bearer ${exchangedBody.access_token}`, "x-tenant-id": BINDING },
      }),
      env,
    );
    expect(whoami.status).toBe(200);
    expect(await whoami.json()).toEqual({ role: "agent", tenantId: BINDING });
    expect(audits).toEqual([{ jti: "worker-credential-1", accountId: ACCOUNT, bindingId: BINDING, tenantId: BINDING }]);

    const revoked = await handlePmServiceFetch(
      new Request(`${BASE}/api/agent-credentials/worker-credential-1`, { method: "DELETE", headers: { cookie } }),
      env,
    );
    expect(revoked.status).toBe(200);

    const deniedExchange = await handlePmServiceFetch(
      new Request(`${BASE}/oauth/token`, {
        method: "POST",
        headers: { "content-type": "application/x-www-form-urlencoded" },
        body: new URLSearchParams({
          grant_type: "client_credentials",
          client_id: "worker-credential-1",
          client_secret: "worker-fixture-secret",
          audience: AUDIENCE,
        }).toString(),
      }),
      env,
    );
    expect(deniedExchange.status).toBe(401);
    const deniedWhoami = await handlePmServiceFetch(
      new Request(`${BASE}/api/agent/whoami`, {
        headers: { authorization: `Bearer ${exchangedBody.access_token}`, "x-tenant-id": BINDING },
      }),
      env,
    );
    expect(deniedWhoami.status).toBe(401);
  });
});
