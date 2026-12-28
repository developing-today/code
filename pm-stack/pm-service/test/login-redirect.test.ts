import { describe, expect, test } from "bun:test";
import {
  completeBrowserLogin,
  safeReturnPath,
  startBrowserLogin,
  type BrowserOAuthDeps,
  type PendingLogin,
  type PendingLoginStore,
} from "../src/oauth-pkce.ts";
import { handlePmServiceFetch } from "../src/worker.ts";
import type { BrowserSession, BrowserSessionStore } from "../src/session.ts";
import type { ResolvedPrincipal } from "../src/front-door.ts";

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

const NOW = 1_800_000_000_000;
const PRINCIPAL: ResolvedPrincipal = {
  accountId: "account-1",
  bindingId: "binding-1",
  roles: ["owner"],
  providerSub: "user-1",
  tokenId: "token-id-secret",
};

function makeDeps(overrides: Partial<BrowserOAuthDeps> = {}): BrowserOAuthDeps {
  return {
    provider: {
      authorizationEndpoint: "https://id.example.test/authorize",
      clientId: "pm-service",
      redirectUri: "https://pm.security.cab/oauth/callback",
      exchangeCode: async () => {
        throw new Error("unexpected token exchange");
      },
    },
    pending: new Pending(),
    sessions: new Sessions(),
    resolveLivePrincipal: async () => PRINCIPAL,
    frontDoor: {
      issuer: "https://id.example.test",
      audience: "pm-service",
      jwks: { keys: [] },
      resolveAccountId: async () => "account-1",
      loadRoles: async () => ["owner"],
    },
    now: () => NOW,
    randomBytes: (size) => new Uint8Array(size).fill(7),
    ...overrides,
  };
}

function getSetCookies(res: Response): string[] {
  const headers = res.headers as Headers & { getSetCookie?: () => string[] };
  if (typeof headers.getSetCookie === "function") return headers.getSetCookie();
  const raw = res.headers.get("set-cookie");
  return raw ? [raw] : [];
}

async function signedIdToken(nonce: string) {
  const pair = await crypto.subtle.generateKey(
    { name: "RSASSA-PKCS1-v1_5", modulusLength: 2048, publicExponent: new Uint8Array([1, 0, 1]), hash: "SHA-256" },
    true,
    ["sign", "verify"],
  );
  const publicJwk = {
    ...(await crypto.subtle.exportKey("jwk", pair.publicKey)),
    kid: "test-key",
    alg: "RS256",
    use: "sig",
  };
  const enc = (obj: unknown) => btoa(JSON.stringify(obj)).replaceAll("+", "-").replaceAll("/", "_").replace(/=+$/, "");
  const payload = {
    iss: "https://id.example.test",
    aud: "pm-service",
    sub: "user-1",
    jti: "provider-token-secret",
    binding_id: "binding-1",
    roles: ["owner"],
    nonce,
    iat: Math.floor(NOW / 1000),
    exp: Math.floor(NOW / 1000) + 300,
  };
  const signingInput = `${enc({ alg: "RS256", typ: "JWT", kid: "test-key" })}.${enc(payload)}`;
  const sig = new Uint8Array(
    await crypto.subtle.sign("RSASSA-PKCS1-v1_5", pair.privateKey, new TextEncoder().encode(signingInput)),
  );
  const sigB64 = btoa(String.fromCharCode(...sig))
    .replaceAll("+", "-")
    .replaceAll("/", "_")
    .replace(/=+$/, "");
  return { idToken: `${signingInput}.${sigB64}`, jwks: { keys: [publicJwk] } };
}

describe("PM login redirect & safe return path", () => {
  test("safeReturnPath strictly allowlists only exact HTML admin pages", () => {
    expect(safeReturnPath("/settings/mcpx-clients")).toBe("/settings/mcpx-clients");
    expect(safeReturnPath("/agent-credentials")).toBe("/agent-credentials");
    expect(safeReturnPath("/")).toBeNull();
    expect(safeReturnPath("/api/mcpx/clients")).toBeNull();
    expect(safeReturnPath("https://evil.example/settings/mcpx-clients")).toBeNull();
    expect(safeReturnPath("//evil.example/settings/mcpx-clients")).toBeNull();
    expect(safeReturnPath("/settings/mcpx-clients?next=evil")).toBeNull();
    expect(safeReturnPath(null)).toBeNull();
  });

  test("unauthenticated GET/HEAD on admin HTML pages redirects to /login?next=... while API routes stay 401 JSON", async () => {
    const browserOAuth = makeDeps();
    for (const path of ["/settings/mcpx-clients", "/agent-credentials"]) {
      for (const method of ["GET", "HEAD"]) {
        const res = await handlePmServiceFetch(new Request(`https://pm.security.cab${path}`, { method }), {
          BROWSER_OAUTH: browserOAuth,
        });
        expect(res.status).toBe(302);
        expect(res.headers.get("location")).toBe(`/login?next=${encodeURIComponent(path)}`);
        expect(res.headers.get("cache-control")).toBe("no-store");
      }
    }

    const apiRes = await handlePmServiceFetch(new Request("https://pm.security.cab/api/mcpx/clients"), {
      BROWSER_OAUTH: browserOAuth,
    });
    expect(apiRes.status).toBe(401);
    expect(await apiRes.json()).toEqual({ error: "unauthenticated" });

    const credApiRes = await handlePmServiceFetch(new Request("https://pm.security.cab/api/agent-credentials"), {
      BROWSER_OAUTH: browserOAuth,
    });
    expect(credApiRes.status).toBe(503);
    expect(await credApiRes.json()).toEqual({ error: "surface C is not configured" });
  });

  test("startBrowserLogin sets __Host-pm_oauth_next for allowlisted paths and clears it otherwise", async () => {
    const resAllowed = await startBrowserLogin(makeDeps(), "/settings/mcpx-clients");
    expect(resAllowed.status).toBe(302);
    const allowedCookies = getSetCookies(resAllowed);
    expect(allowedCookies.some((c) => c.startsWith("__Host-pm_oauth_next=/settings/mcpx-clients;"))).toBe(true);

    const resEvil = await startBrowserLogin(makeDeps(), "https://evil.example/");
    const evilCookies = getSetCookies(resEvil);
    expect(evilCookies.some((c) => c.startsWith("__Host-pm_oauth_next=; Path=/; Max-Age=0;"))).toBe(true);
  });

  test("completeBrowserLogin redirects to allowlisted __Host-pm_oauth_next and clears it, ignoring invalid cookies", async () => {
    const pending = new Pending();
    const base = makeDeps({ pending });
    const startRes = await startBrowserLogin(base, "/agent-credentials");
    const state = new URL(startRes.headers.get("location")!).searchParams.get("state")!;
    const { idToken, jwks } = await signedIdToken(pending.value!.nonce);

    const completeDeps = makeDeps({
      pending,
      provider: { ...base.provider, exchangeCode: async () => ({ idToken }) },
      frontDoor: { ...base.frontDoor, jwks },
    });

    const okRes = await completeBrowserLogin(
      new Request(`https://pm.security.cab/oauth/callback?code=abc&state=${state}`, {
        headers: { cookie: `__Host-pm_oauth_state=${state}; __Host-pm_oauth_next=/agent-credentials` },
      }),
      completeDeps,
    );
    expect(okRes.status).toBe(303);
    expect(okRes.headers.get("location")).toBe("/agent-credentials");
    expect(getSetCookies(okRes).some((c) => c.startsWith("__Host-pm_oauth_next=; Path=/; Max-Age=0;"))).toBe(true);

    // Forged return path falls back safely to "/".
    const pending2 = new Pending();
    const base2 = makeDeps({ pending: pending2 });
    const startRes2 = await startBrowserLogin(base2, "/settings/mcpx-clients");
    const state2 = new URL(startRes2.headers.get("location")!).searchParams.get("state")!;
    const tok2 = await signedIdToken(pending2.value!.nonce);
    const badNextRes = await completeBrowserLogin(
      new Request(`https://pm.security.cab/oauth/callback?code=abc&state=${state2}`, {
        headers: { cookie: `__Host-pm_oauth_state=${state2}; __Host-pm_oauth_next=https://evil.example` },
      }),
      makeDeps({
        pending: pending2,
        provider: { ...base2.provider, exchangeCode: async () => ({ idToken: tok2.idToken }) },
        frontDoor: { ...base2.frontDoor, jwks: tok2.jwks },
      }),
    );
    expect(badNextRes.status).toBe(303);
    expect(badNextRes.headers.get("location")).toBe("/");
  });
});
