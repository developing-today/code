import { beforeEach, describe, expect, test } from "bun:test";
import { authenticateCloudflareAccess, clearCloudflareAccessJwksCache } from "../src/cloudflare-access.ts";
import { handlePmServiceFetch, type PmServiceEnv, type SurfaceCComposition } from "../src/worker.ts";
import type { BrowserOAuthDeps, PendingLogin, PendingLoginStore } from "../src/oauth-pkce.ts";
import type { BrowserSession, BrowserSessionStore } from "../src/session.ts";
import type { BrowserOAuthD1Database } from "../src/browser-oauth-storage.ts";
import type { D1DatabaseLike, D1PreparedStatementLike } from "../src/tenant-store/d1.ts";
import { InMemoryAgentCredentialStore } from "../src/agent-credential-store.ts";
import { derivePrincipalScopes } from "../src/front-door.ts";

const NOW_MS = 1_800_000_000_000;
const NOW_SEC = Math.floor(NOW_MS / 1000);
const TEAM_DOMAIN = "snowy-sun-58a9.cloudflareaccess.com";
const ACCESS_ISS = `https://${TEAM_DOMAIN}`;
const ACCESS_AUD = "pm-security-cab-aud-test";
const OWNER_EMAIL = "owner@example.com";
const OWNER_ACCOUNT = "acc-owner";
const OWNER_BINDING = "bind-owner";
const OWNER_SUB = "google-sub-owner";
const GOOGLE_ISSUER = "https://accounts.google.com";
const ORIGIN = "https://pm.security.cab";

function b64urlBytes(bytes: Uint8Array): string {
  let binary = "";
  for (const byte of bytes) binary += String.fromCharCode(byte);
  return btoa(binary).replaceAll("+", "-").replaceAll("/", "_").replace(/=+$/, "");
}

function b64urlJson(value: unknown): string {
  return b64urlBytes(new TextEncoder().encode(JSON.stringify(value)));
}

async function generateRsaKey(kid: string) {
  const pair = await crypto.subtle.generateKey(
    { name: "RSASSA-PKCS1-v1_5", modulusLength: 2048, publicExponent: new Uint8Array([1, 0, 1]), hash: "SHA-256" },
    true,
    ["sign", "verify"],
  );
  const publicJwk = {
    ...(await crypto.subtle.exportKey("jwk", pair.publicKey)),
    kid,
    kty: "RSA",
    alg: "RS256",
    use: "sig",
  };
  return { pair, publicJwk };
}

async function signJwt(
  privateKey: CryptoKey,
  header: Record<string, unknown>,
  claims: Record<string, unknown>,
): Promise<string> {
  const signingInput = `${b64urlJson(header)}.${b64urlJson(claims)}`;
  const sig = new Uint8Array(
    await crypto.subtle.sign("RSASSA-PKCS1-v1_5", privateKey, new TextEncoder().encode(signingInput)),
  );
  return `${signingInput}.${b64urlBytes(sig)}`;
}

function validClaims(overrides: Record<string, unknown> = {}): Record<string, unknown> {
  return {
    iss: ACCESS_ISS,
    aud: [ACCESS_AUD],
    sub: "cf-sub-1",
    jti: "cf-jti-1",
    email: OWNER_EMAIL,
    email_verified: true,
    iat: NOW_SEC - 10,
    nbf: NOW_SEC - 10,
    exp: NOW_SEC + 300,
    ...overrides,
  };
}

class FakeTenancyDb implements D1DatabaseLike {
  accountId: string | null = OWNER_ACCOUNT;
  roles: string[] = ["owner"];

  prepare(sql: string): D1PreparedStatementLike {
    const db = this;
    let bound: unknown[] = [];
    const stmt: D1PreparedStatementLike = {
      bind: (...params: unknown[]) => {
        bound = params;
        return stmt;
      },
      all: async <T>() => {
        if (sql.includes("FROM identity_link")) {
          const [door, sub] = bound;
          if (door === "google" && sub === OWNER_SUB && db.accountId) {
            return { success: true, results: [{ account_id: db.accountId }] as T[] };
          }
          return { success: true, results: [] as T[] };
        }
        if (sql.includes("FROM role_grant")) {
          const [bindingId, _scope, _canonicalScope, accountId] = bound;
          if (bindingId === OWNER_BINDING && accountId === OWNER_ACCOUNT) {
            return { success: true, results: db.roles.map((role) => ({ role })) as T[] };
          }
          return { success: true, results: [] as T[] };
        }
        if (sql.includes("FROM binding")) {
          const [bindingId] = bound;
          if (bindingId === OWNER_BINDING && db.accountId) {
            return { success: true, results: [{ account_id: db.accountId }] as T[] };
          }
          return { success: true, results: [] as T[] };
        }
        return { success: true, results: [] as T[] };
      },
    };
    return stmt;
  }
}

class FakeAuthDb implements BrowserOAuthD1Database {
  prepare(_sql: string) {
    let params: unknown[] = [];
    const stmt = {
      bind: (...values: unknown[]) => {
        params = values;
        return stmt;
      },
      first: async <T>() => null as T | null,
      all: async <T>() => ({ success: true, results: [] as T[] }),
      run: async () => {
        void params;
        return { success: true, meta: { changes: 1 } };
      },
    };
    return stmt;
  }
  async batch() {
    return [];
  }
}

class EmptyPending implements PendingLoginStore {
  async put(_v: PendingLogin) {}
  async get(_s: string) {
    return null;
  }
  async delete(_s: string) {}
}

class EmptySessions implements BrowserSessionStore {
  async get(_id: string): Promise<BrowserSession | null> {
    return null;
  }
  async put(_v: BrowserSession) {}
  async touch(_id: string, _ts: number) {}
  async delete(_id: string) {}
}

function makeBrowserOAuth(): BrowserOAuthDeps {
  return {
    tenantPin: { bindingId: OWNER_BINDING, databaseId: "db-1", jurisdiction: "us" },
    provider: {
      authorizationEndpoint: "https://accounts.google.com/o/oauth2/v2/auth",
      clientId: "pm-service",
      redirectUri: `${ORIGIN}/oauth/callback`,
      exchangeCode: async () => {
        throw new Error("unexpected token exchange");
      },
    },
    pending: new EmptyPending(),
    sessions: new EmptySessions(),
    resolveLivePrincipal: async () => null,
    frontDoor: {
      issuer: GOOGLE_ISSUER,
      audience: "pm-service",
      jwks: { keys: [] },
      resolveAccountId: async () => OWNER_ACCOUNT,
      loadRoles: async () => ["owner"],
    },
    now: () => NOW_MS,
  };
}

function makeSurfaceC(): SurfaceCComposition {
  return {
    store: new InMemoryAgentCredentialStore(),
    frontDoor: {
      issuer: "https://pm.security.cab",
      audience: "pm-agent",
      jwks: { keys: [] },
      resolveAccountId: async () => OWNER_ACCOUNT,
      loadRoles: async () => ["owner"],
    },
    mintAccessToken: async () => "agent-access-token",
    auditLifecycle: async () => {},
    now: () => NOW_SEC,
    generateJti: () => "jti-created-1",
    generateSecret: () => "secret-created-1",
  };
}

function baseEnv(tenancyDb: FakeTenancyDb, overrides: Partial<PmServiceEnv> = {}): PmServiceEnv {
  return {
    ACCESS_TEAM_DOMAIN: TEAM_DOMAIN,
    ACCESS_AUD: ACCESS_AUD,
    ACCESS_OWNER_EMAILS: ` ${OWNER_EMAIL.toUpperCase()} , other-owner@example.com `,
    PM_MCPX_MANAGEMENT: "enabled",
    PM_MCPX_OWNER_ACCOUNT: OWNER_ACCOUNT,
    PM_MCPX_OWNER_BINDING: OWNER_BINDING,
    PM_MCPX_OWNER_SUB: OWNER_SUB,
    PM_OAUTH_ISSUER: GOOGLE_ISSUER,
    TENANCY_DB: tenancyDb,
    PM_AUTH_DB: new FakeAuthDb(),
    BROWSER_OAUTH: makeBrowserOAuth(),
    SURFACE_C: makeSurfaceC(),
    ...overrides,
  };
}

function jwksFetch(keysRef: { keys: Record<string, unknown>[] }) {
  let calls = 0;
  const fetchImpl = (async (input: string | URL | Request) => {
    calls += 1;
    expect(String(input)).toBe(`https://${TEAM_DOMAIN}/cdn-cgi/access/certs`);
    return new Response(JSON.stringify({ keys: keysRef.keys }), {
      status: 200,
      headers: { "content-type": "application/json" },
    });
  }) as typeof fetch;
  return { fetchImpl, getCalls: () => calls };
}

beforeEach(() => {
  clearCloudflareAccessJwksCache();
});

describe("authenticateCloudflareAccess", () => {
  test("accepts valid RS256 Access JWT via header and CF_Authorization cookie and resolves live owner principal", async () => {
    const key1 = await generateRsaKey("kid-1");
    const { fetchImpl, getCalls } = jwksFetch({ keys: [key1.publicJwk] });
    const jwt = await signJwt(key1.pair.privateKey, { alg: "RS256", kid: "kid-1", typ: "JWT" }, validClaims());
    const tenancy = new FakeTenancyDb();
    const env = baseEnv(tenancy);

    const viaHeader = await authenticateCloudflareAccess(
      new Request(`${ORIGIN}/api/mcpx/clients`, {
        headers: { "cf-access-jwt-assertion": jwt },
      }),
      env,
      { fetchImpl, nowMs: () => NOW_MS, tenantPin: env.BROWSER_OAUTH!.tenantPin },
    );
    expect(viaHeader).toEqual({
      accountId: OWNER_ACCOUNT,
      bindingId: OWNER_BINDING,
      roles: ["owner"],
      scopes: derivePrincipalScopes(["owner"], OWNER_BINDING),
      providerSub: "cf-sub-1",
      linkedGoogleSub: OWNER_SUB,
      tokenId: "cf-jti-1",
      issuer: ACCESS_ISS,
      authMethod: "cf-access",
    });
    expect(viaHeader?.issuer).not.toBe(GOOGLE_ISSUER);
    expect(viaHeader?.authMethod).toBe("cf-access");

    const viaCookie = await authenticateCloudflareAccess(
      new Request(`${ORIGIN}/settings/mcpx-clients`, {
        headers: { cookie: `other=1; CF_Authorization=${jwt}` },
      }),
      env,
      { fetchImpl, nowMs: () => NOW_MS, tenantPin: env.BROWSER_OAUTH!.tenantPin },
    );
    expect(viaCookie?.accountId).toBe(OWNER_ACCOUNT);
    expect(viaCookie?.issuer).toBe(ACCESS_ISS);
    expect(viaCookie?.authMethod).toBe("cf-access");
    expect(viaCookie?.linkedGoogleSub).toBe(OWNER_SUB);
    expect(getCalls()).toBe(1); // cached across requests
  });

  test("handles JWKS key rotation and enforces 30s cooldown on repeated unknown kids", async () => {
    const key1 = await generateRsaKey("kid-1");
    const key2 = await generateRsaKey("kid-2");
    const jwksState = { keys: [key1.publicJwk] };
    const { fetchImpl, getCalls } = jwksFetch(jwksState);
    const tenancy = new FakeTenancyDb();
    const env = baseEnv(tenancy);
    let now = NOW_MS;
    const opts = { fetchImpl, nowMs: () => now, tenantPin: env.BROWSER_OAUTH!.tenantPin };

    const jwt1 = await signJwt(key1.pair.privateKey, { alg: "RS256", kid: "kid-1" }, validClaims());
    expect(
      await authenticateCloudflareAccess(
        new Request(`${ORIGIN}/api/mcpx/clients`, { headers: { "cf-access-jwt-assertion": jwt1 } }),
        env,
        opts,
      ),
    ).not.toBeNull();
    expect(getCalls()).toBe(1);

    // Rotate JWKS to kid-2 inside cache TTL -> triggers 1 forced refresh
    jwksState.keys = [key2.publicJwk];
    const jwt2 = await signJwt(key2.pair.privateKey, { alg: "RS256", kid: "kid-2" }, validClaims());
    expect(
      await authenticateCloudflareAccess(
        new Request(`${ORIGIN}/api/mcpx/clients`, { headers: { "cf-access-jwt-assertion": jwt2 } }),
        env,
        opts,
      ),
    ).not.toBeNull();
    expect(getCalls()).toBe(2);

    // Repeated unknown kids within the 30s cooldown do NOT hit the network again
    for (const kid of ["kid-missing-1", "kid-missing-2", "kid-missing-3"]) {
      const jwtUnknown = await signJwt(key2.pair.privateKey, { alg: "RS256", kid }, validClaims());
      expect(
        await authenticateCloudflareAccess(
          new Request(`${ORIGIN}/api/mcpx/clients`, { headers: { "cf-access-jwt-assertion": jwtUnknown } }),
          env,
          opts,
        ),
      ).toBeNull();
    }
    expect(getCalls()).toBe(2);

    // Advance just under 30s: still rate-limited
    now = NOW_MS + 29_999;
    const jwtStillCooling = await signJwt(key2.pair.privateKey, { alg: "RS256", kid: "kid-missing-4" }, validClaims());
    expect(
      await authenticateCloudflareAccess(
        new Request(`${ORIGIN}/api/mcpx/clients`, { headers: { "cf-access-jwt-assertion": jwtStillCooling } }),
        env,
        opts,
      ),
    ).toBeNull();
    expect(getCalls()).toBe(2);

    // Advance to >= 30s: one forced refresh IS allowed
    now = NOW_MS + 30_000;
    const jwtAfterCooldown = await signJwt(key2.pair.privateKey, { alg: "RS256", kid: "kid-missing-5" }, validClaims());
    expect(
      await authenticateCloudflareAccess(
        new Request(`${ORIGIN}/api/mcpx/clients`, { headers: { "cf-access-jwt-assertion": jwtAfterCooldown } }),
        env,
        opts,
      ),
    ).toBeNull();
    expect(getCalls()).toBe(3);
  });

  test("rejects JWKs with incompatible use or alg metadata", async () => {
    const tenancy = new FakeTenancyDb();
    const env = baseEnv(tenancy);
    const badJwks: Array<{ label: string; override: Record<string, unknown> }> = [
      { label: "use=enc", override: { use: "enc" } },
      { label: "alg=RS384", override: { alg: "RS384" } },
      { label: "alg=ES256", override: { alg: "ES256" } },
      { label: "alg=HS256", override: { alg: "HS256" } },
    ];

    for (const { label, override } of badJwks) {
      clearCloudflareAccessJwksCache();
      const key = await generateRsaKey(`kid-${label}`);
      const { fetchImpl } = jwksFetch({ keys: [{ ...key.publicJwk, ...override }] });
      const jwt = await signJwt(key.pair.privateKey, { alg: "RS256", kid: `kid-${label}` }, validClaims());
      const result = await authenticateCloudflareAccess(
        new Request(`${ORIGIN}/api/mcpx/clients`, { headers: { "cf-access-jwt-assertion": jwt } }),
        env,
        { fetchImpl, nowMs: () => NOW_MS, tenantPin: env.BROWSER_OAUTH!.tenantPin },
      );
      expect(result, label).toBeNull();
    }
  });

  test("strictly validates email_verified and skips empty CF_Authorization cookie", async () => {
    const key1 = await generateRsaKey("kid-1");
    const { fetchImpl } = jwksFetch({ keys: [key1.publicJwk] });
    const tenancy = new FakeTenancyDb();
    const env = baseEnv(tenancy);
    const opts = { fetchImpl, nowMs: () => NOW_MS, tenantPin: env.BROWSER_OAUTH!.tenantPin };

    // Non-true present email_verified values are rejected
    for (const badValue of [false, "false", 0, null]) {
      const jwt = await signJwt(
        key1.pair.privateKey,
        { alg: "RS256", kid: "kid-1" },
        validClaims({ email_verified: badValue }),
      );
      expect(
        await authenticateCloudflareAccess(
          new Request(`${ORIGIN}/api/mcpx/clients`, { headers: { "cf-access-jwt-assertion": jwt } }),
          env,
          opts,
        ),
        String(badValue),
      ).toBeNull();
    }

    // email_verified: true and undefined (omitted) are accepted
    const claimsWithoutVerified = validClaims();
    delete claimsWithoutVerified.email_verified;
    for (const claims of [validClaims({ email_verified: true }), claimsWithoutVerified]) {
      const jwt = await signJwt(key1.pair.privateKey, { alg: "RS256", kid: "kid-1" }, claims);
      expect(
        await authenticateCloudflareAccess(
          new Request(`${ORIGIN}/api/mcpx/clients`, { headers: { "cf-access-jwt-assertion": jwt } }),
          env,
          opts,
        ),
      ).not.toBeNull();
    }

    // Empty first CF_Authorization= cookie does not shadow a subsequent valid one
    const validJwt = await signJwt(key1.pair.privateKey, { alg: "RS256", kid: "kid-1" }, validClaims());
    expect(
      await authenticateCloudflareAccess(
        new Request(`${ORIGIN}/settings/mcpx-clients`, {
          headers: { cookie: `CF_Authorization=; other=1; CF_Authorization=${validJwt}` },
        }),
        env,
        opts,
      ),
    ).not.toBeNull();
  });

  test("rejects bad signature, wrong alg, wrong iss/aud, expired/future nbf, unverified/non-owner email, missing config, and revoked D1 role", async () => {
    const key1 = await generateRsaKey("kid-1");
    const wrongKey = await generateRsaKey("kid-1");
    const { fetchImpl } = jwksFetch({ keys: [key1.publicJwk] });
    const tenancy = new FakeTenancyDb();
    const env = baseEnv(tenancy);
    const opts = { fetchImpl, nowMs: () => NOW_MS, tenantPin: env.BROWSER_OAUTH!.tenantPin };

    const checkRejected = async (req: Request, customEnv: PmServiceEnv = env) => {
      expect(await authenticateCloudflareAccess(req, customEnv, opts)).toBeNull();
    };

    const reqWithJwt = (jwt: string) =>
      new Request(`${ORIGIN}/api/mcpx/clients`, { headers: { "cf-access-jwt-assertion": jwt } });

    // Ambient header alone without JWT
    await checkRejected(
      new Request(`${ORIGIN}/api/mcpx/clients`, {
        headers: { "cf-access-authenticated-user-email": OWNER_EMAIL },
      }),
    );

    // Invalid signature
    await checkRejected(
      reqWithJwt(await signJwt(wrongKey.pair.privateKey, { alg: "RS256", kid: "kid-1" }, validClaims())),
    );

    // Wrong algorithms: none, HS256
    const algNone = `${b64urlJson({ alg: "none", kid: "kid-1" })}.${b64urlJson(validClaims())}.`;
    await checkRejected(reqWithJwt(algNone));
    const algHs256 = `${b64urlJson({ alg: "HS256", kid: "kid-1" })}.${b64urlJson(validClaims())}.c2ln`;
    await checkRejected(reqWithJwt(algHs256));

    // Wrong iss & aud
    await checkRejected(
      reqWithJwt(
        await signJwt(
          key1.pair.privateKey,
          { alg: "RS256", kid: "kid-1" },
          validClaims({ iss: "https://evil.cloudflareaccess.com" }),
        ),
      ),
    );
    await checkRejected(
      reqWithJwt(
        await signJwt(key1.pair.privateKey, { alg: "RS256", kid: "kid-1" }, validClaims({ aud: "other-aud" })),
      ),
    );

    // Expired exp & future nbf
    await checkRejected(
      reqWithJwt(
        await signJwt(key1.pair.privateKey, { alg: "RS256", kid: "kid-1" }, validClaims({ exp: NOW_SEC - 120 })),
      ),
    );
    await checkRejected(
      reqWithJwt(
        await signJwt(key1.pair.privateKey, { alg: "RS256", kid: "kid-1" }, validClaims({ nbf: NOW_SEC + 120 })),
      ),
    );

    // email_verified: false & non-owner email
    await checkRejected(
      reqWithJwt(
        await signJwt(key1.pair.privateKey, { alg: "RS256", kid: "kid-1" }, validClaims({ email_verified: false })),
      ),
    );
    await checkRejected(
      reqWithJwt(
        await signJwt(
          key1.pair.privateKey,
          { alg: "RS256", kid: "kid-1" },
          validClaims({ email: "stranger@example.com" }),
        ),
      ),
    );

    // Missing required Access config vars
    const validJwt = await signJwt(key1.pair.privateKey, { alg: "RS256", kid: "kid-1" }, validClaims());
    await checkRejected(reqWithJwt(validJwt), baseEnv(tenancy, { ACCESS_TEAM_DOMAIN: undefined }));
    await checkRejected(
      reqWithJwt(validJwt),
      baseEnv(tenancy, { ACCESS_TEAM_DOMAIN: "https://snowy-sun-58a9.cloudflareaccess.com" }),
    );
    await checkRejected(reqWithJwt(validJwt), baseEnv(tenancy, { ACCESS_AUD: "" }));
    await checkRejected(reqWithJwt(validJwt), baseEnv(tenancy, { ACCESS_OWNER_EMAILS: "" }));

    // Revoked D1 role grant / wrong account mapping
    tenancy.roles = [];
    await checkRejected(reqWithJwt(validJwt));
    tenancy.roles = ["owner"];
    tenancy.accountId = "different-account";
    await checkRejected(reqWithJwt(validJwt));
  });
});

describe("pm-service worker Access JWT integration", () => {
  test("serves /settings/mcpx-clients, /agent-credentials, /api/mcpx/*, and /api/agent-credentials* with valid Access JWT and no __Host-pm_session", async () => {
    const key1 = await generateRsaKey("kid-1");
    const { fetchImpl } = jwksFetch({ keys: [key1.publicJwk] });
    const jwt = await signJwt(key1.pair.privateKey, { alg: "RS256", kid: "kid-1" }, validClaims());
    const tenancy = new FakeTenancyDb();
    let mcpxMintCalled = false;
    const env = baseEnv(tenancy, {
      MCPX: {
        mintBootstrapCode: async () => {
          mcpxMintCalled = true;
          return {
            ok: true,
            status: 201,
            body: {
              bootstrap_token: "boot-code-1",
              expires_at: NOW_SEC + 300,
              expires_in: 300,
              agent_id: "agent-1",
              seat: "phone",
              repos: [],
              installations: [],
              capabilities: [],
              scope: "read",
              resource: "https://mcpx.security.cab",
            },
          };
        },
      },
    });
    const oauthOpts = { fetchImpl, now: () => NOW_MS };

    // HTML pages render 200 without redirect or Set-Cookie
    for (const path of ["/settings/mcpx-clients", "/agent-credentials"]) {
      const res = await handlePmServiceFetch(
        new Request(`${ORIGIN}${path}`, { headers: { "cf-access-jwt-assertion": jwt } }),
        env,
        oauthOpts,
      );
      expect(res.status).toBe(200);
      expect(res.headers.get("set-cookie")).toBeNull();
    }

    // /api/mcpx/clients via CF_Authorization cookie
    const clientsRes = await handlePmServiceFetch(
      new Request(`${ORIGIN}/api/mcpx/clients`, { headers: { cookie: `CF_Authorization=${jwt}` } }),
      env,
      oauthOpts,
    );
    expect(clientsRes.status).toBe(200);
    expect(clientsRes.headers.get("set-cookie")).toBeNull();

    // /api/mcpx/bootstrap/mint enforces Origin + x-pm-mcpx-admin: 1 even with Access JWT
    const badCsrfRes = await handlePmServiceFetch(
      new Request(`${ORIGIN}/api/mcpx/bootstrap/mint`, {
        method: "POST",
        headers: { "cf-access-jwt-assertion": jwt, "content-type": "application/json" },
        body: JSON.stringify({ seat: "phone" }),
      }),
      env,
      oauthOpts,
    );
    expect(badCsrfRes.status).toBe(403);
    expect(mcpxMintCalled).toBe(false);

    const goodMintRes = await handlePmServiceFetch(
      new Request(`${ORIGIN}/api/mcpx/bootstrap/mint`, {
        method: "POST",
        headers: {
          "cf-access-jwt-assertion": jwt,
          origin: ORIGIN,
          "x-pm-mcpx-admin": "1",
          "content-type": "application/json",
        },
        body: JSON.stringify({ seat: "phone" }),
      }),
      env,
      oauthOpts,
    );
    expect(goodMintRes.status).toBe(201);
    expect(mcpxMintCalled).toBe(true);

    // Surface C /api/agent-credentials POST + DELETE via Access JWT
    const createCredRes = await handlePmServiceFetch(
      new Request(`${ORIGIN}/api/agent-credentials`, {
        method: "POST",
        headers: {
          "cf-access-jwt-assertion": jwt,
          "content-type": "application/json",
        },
        body: JSON.stringify({ tenantId: OWNER_BINDING, audience: "pm-agent" }),
      }),
      env,
      oauthOpts,
    );
    expect(createCredRes.status).toBe(201);
    const created = (await createCredRes.json()) as { credential: { jti: string } };
    expect(created.credential.jti).toBe("jti-created-1");

    const delCredRes = await handlePmServiceFetch(
      new Request(`${ORIGIN}/api/agent-credentials/${created.credential.jti}`, {
        method: "DELETE",
        headers: { "cf-access-jwt-assertion": jwt },
      }),
      env,
      oauthOpts,
    );
    expect(delCredRes.status).toBe(200);
  });

  test("falls back to PR #34335 302 /login?next=... on HTML pages and 401 JSON on API routes when Access JWT is rejected", async () => {
    const key1 = await generateRsaKey("kid-1");
    const { fetchImpl } = jwksFetch({ keys: [key1.publicJwk] });
    const badJwt = await signJwt(
      key1.pair.privateKey,
      { alg: "RS256", kid: "kid-1" },
      validClaims({ email: "not-owner@example.com" }),
    );
    const tenancy = new FakeTenancyDb();
    const env = baseEnv(tenancy);
    const oauthOpts = { fetchImpl, now: () => NOW_MS };

    for (const path of ["/settings/mcpx-clients", "/agent-credentials"]) {
      const res = await handlePmServiceFetch(
        new Request(`${ORIGIN}${path}`, { headers: { "cf-access-jwt-assertion": badJwt } }),
        env,
        oauthOpts,
      );
      expect(res.status).toBe(302);
      expect(res.headers.get("location")).toBe(`/login?next=${encodeURIComponent(path)}`);
    }

    const mcpxApiRes = await handlePmServiceFetch(
      new Request(`${ORIGIN}/api/mcpx/clients`, { headers: { "cf-access-jwt-assertion": badJwt } }),
      env,
      oauthOpts,
    );
    expect(mcpxApiRes.status).toBe(401);
    expect(await mcpxApiRes.json()).toEqual({ error: "unauthenticated" });

    const credApiRes = await handlePmServiceFetch(
      new Request(`${ORIGIN}/api/agent-credentials`, {
        method: "POST",
        headers: { "cf-access-jwt-assertion": badJwt, "content-type": "application/json" },
        body: JSON.stringify({ tenantId: OWNER_BINDING, role: "agent", scopes: ["read"] }),
      }),
      env,
      oauthOpts,
    );
    expect(credApiRes.status).toBe(401);
  });

  test("resolves active owner binding from TENANCY_DB when PM_MCPX_OWNER_* and Google link are unset", async () => {
    const key = await generateRsaKey("kid-fallback");
    const { fetchImpl } = jwksFetch({ keys: [key.publicJwk] });
    const jwt = await signJwt(key.pair.privateKey, { alg: "RS256", kid: "kid-fallback", typ: "JWT" }, validClaims());
    const tenancy = new FakeTenancyDb();
    const env = baseEnv(tenancy, {
      PM_MCPX_MANAGEMENT: undefined,
      PM_MCPX_OWNER_ACCOUNT: undefined,
      PM_MCPX_OWNER_BINDING: undefined,
      PM_MCPX_OWNER_SUB: undefined,
    });
    const oauthOpts = { fetchImpl, now: () => NOW_MS };

    // Live /agent-credentials serves 200 directly via verified Access JWT (no redirect to Google OAuth).
    const credPage = await handlePmServiceFetch(
      new Request(`${ORIGIN}/agent-credentials`, { headers: { "cf-access-jwt-assertion": jwt } }),
      env,
      oauthOpts,
    );
    expect(credPage.status).toBe(200);

    // Non-owner role is still denied (falls back to redirect).
    tenancy.roles = ["read-only"];
    const denied = await handlePmServiceFetch(
      new Request(`${ORIGIN}/agent-credentials`, { headers: { "cf-access-jwt-assertion": jwt } }),
      env,
      oauthOpts,
    );
    expect(denied.status).toBe(302);
    expect(denied.headers.get("location")).toBe("/login?next=%2Fagent-credentials");
  });

  test("serves /settings/mcpx-clients and /api/mcpx/clients to Access-verified owner without PM_MCPX_OWNER_* vars", async () => {
    const key = await generateRsaKey("kid-mcpx-access");
    const { fetchImpl } = jwksFetch({ keys: [key.publicJwk] });
    const jwt = await signJwt(key.pair.privateKey, { alg: "RS256", kid: "kid-mcpx-access", typ: "JWT" }, validClaims());
    const tenancy = new FakeTenancyDb();
    const env = baseEnv(tenancy, {
      PM_MCPX_MANAGEMENT: "enabled",
      PM_BROWSER_BINDING_ID: OWNER_BINDING,
      PM_MCPX_OWNER_ACCOUNT: undefined,
      PM_MCPX_OWNER_BINDING: undefined,
      PM_MCPX_OWNER_SUB: undefined,
    });
    const oauthOpts = { fetchImpl, now: () => NOW_MS };

    const pageRes = await handlePmServiceFetch(
      new Request(`${ORIGIN}/settings/mcpx-clients`, { headers: { "cf-access-jwt-assertion": jwt } }),
      env,
      oauthOpts,
    );
    expect(pageRes.status).toBe(200);
    expect(await pageRes.text()).toContain("Every kind of MCPX client in one place");

    const listRes = await handlePmServiceFetch(
      new Request(`${ORIGIN}/api/mcpx/clients`, { headers: { "cf-access-jwt-assertion": jwt } }),
      env,
      oauthOpts,
    );
    expect(listRes.status).toBe(200);

    // Wrong pinned binding fails closed with 404.
    const wrongBinding = await handlePmServiceFetch(
      new Request(`${ORIGIN}/settings/mcpx-clients`, { headers: { "cf-access-jwt-assertion": jwt } }),
      { ...env, PM_BROWSER_BINDING_ID: "other-binding" },
      oauthOpts,
    );
    expect(wrongBinding.status).toBe(404);
  });
});
