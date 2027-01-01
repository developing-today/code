import { describe, expect, test } from "bun:test";
import {
  AGENT_CREDENTIALS_UI_PATH,
  createAgentCredentialsUiHandler,
  renderAgentCredentialsPage,
} from "../src/agent-credentials-ui.ts";
import { handlePmServiceFetch, type PmServiceEnv } from "../src/worker.ts";
import type { BrowserOAuthDeps, PendingLogin, PendingLoginStore } from "../src/oauth-pkce.ts";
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
const bytes = (size: number) => new Uint8Array(size).fill(7);

function browserDeps(sessions: Sessions): BrowserOAuthDeps {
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
      issuer: "https://id.example.test",
      audience: "pm-service",
      jwks: { keys: [] },
      resolveAccountId: async () => "account-1",
      loadRoles: async () => ["owner"],
    },
    now: () => NOW,
    randomBytes: bytes,
  };
}

describe("agent credentials issuance UI (#18169, H4 slice of #14262)", () => {
  test("page carries the mint and revoke forms wired to the surface C API", () => {
    const html = renderAgentCredentialsPage();
    // Mint form fields the API body is built from.
    expect(html).toContain('name="tenantId"');
    expect(html).toContain('name="audience"');
    expect(html).toContain('name="ttlDays"');
    // Revoke form field.
    expect(html).toContain('name="jti"');
    // Same-origin calls to the existing surface C routes only.
    expect(html).toContain('fetch("/api/agent-credentials"');
    expect(html).toContain('method: "POST"');
    expect(html).toContain('"/api/agent-credentials/" + encodeURIComponent(jti)');
    expect(html).toContain('method: "DELETE"');
    // The secret-once contract is stated on the page itself.
    expect(html).toContain("exactly once");
    expect(html).toContain("never stored");
    // Mobile viewport and compact back-navigation.
    expect(html).toContain('<meta name="viewport" content="width=device-width,initial-scale=1">');
    expect(html).toContain('href="/console/#more"');
    expect(html).toContain('href="/settings/mcpx-clients"');
    // User-facing copy stays plain: no internal design references.
    expect(html).not.toContain("(H4");
    expect(html).not.toContain("#14262");
    expect(html).not.toContain("orchestrator");
    expect(html).not.toContain("re-issuance");
    // 365d cap with >30d warning banner and confirmation (P2-4).
    expect(html).toContain('max="365"');
    expect(html).toContain('id="ttl-warn"');
    expect(html).toContain('role="alert"');
    expect(html).toContain("days > 30");
    // The page must never persist the secret client-side.
    expect(html).not.toContain("localStorage");
    expect(html).not.toContain("sessionStorage");
  });

  test("handler answers only GET /agent-credentials, no-store", async () => {
    const handler = createAgentCredentialsUiHandler();
    const page = handler(new Request(`https://pm.example.test${AGENT_CREDENTIALS_UI_PATH}`));
    expect(page).not.toBeNull();
    expect(page!.status).toBe(200);
    expect(page!.headers.get("content-type")).toContain("text/html");
    expect(page!.headers.get("cache-control")).toBe("no-store");
    expect(await page!.text()).toContain("Give an agent a login");
    expect(handler(new Request("https://pm.example.test/"))).toBeNull();
    expect(handler(new Request(`https://pm.example.test${AGENT_CREDENTIALS_UI_PATH}`, { method: "POST" }))).toBeNull();
  });

  test("worker fails closed when browser OAuth is not configured", async () => {
    const env: PmServiceEnv = {};
    const response = await handlePmServiceFetch(
      new Request(`https://pm.example.test${AGENT_CREDENTIALS_UI_PATH}`),
      env,
    );
    expect(response.status).toBe(503);
    expect(await response.json()).toEqual({ error: "browser login is not configured" });
  });

  test("worker redirects an unauthenticated page request to /login when browser auth is configured", async () => {
    const env: PmServiceEnv = { BROWSER_OAUTH: browserDeps(new Sessions()) };
    const response = await handlePmServiceFetch(
      new Request(`https://pm.example.test${AGENT_CREDENTIALS_UI_PATH}`),
      env,
    );
    expect(response.status).toBe(302);
    expect(response.headers.get("location")).toBe(`/login?next=${encodeURIComponent(AGENT_CREDENTIALS_UI_PATH)}`);
    expect(response.headers.get("cache-control")).toBe("no-store");
  });

  test("worker serves the page to a live browser session", async () => {
    const sessions = new Sessions();
    await sessions.put({
      id: "sess-1",
      principal: PRINCIPAL,
      createdAt: NOW,
      lastSeenAt: NOW,
    });
    const env: PmServiceEnv = { BROWSER_OAUTH: browserDeps(sessions) };
    const response = await handlePmServiceFetch(
      new Request(`https://pm.example.test${AGENT_CREDENTIALS_UI_PATH}`, {
        headers: { cookie: "__Host-pm_session=sess-1" },
      }),
      env,
    );
    expect(response.status).toBe(200);
    expect(await response.text()).toContain("Revoke a login");
  });

  test("oracle: enforces nonce-bound CSP, nosniff, no-referrer, zero innerHTML/storage, and pagehide secret clearing", async () => {
    const handler = createAgentCredentialsUiHandler();
    const page = handler(new Request(`https://pm.example.test${AGENT_CREDENTIALS_UI_PATH}`))!;
    expect(page.status).toBe(200);
    expect(page.headers.get("cache-control")).toBe("no-store");
    expect(page.headers.get("x-content-type-options")).toBe("nosniff");
    expect(page.headers.get("referrer-policy")).toBe("no-referrer");

    const html = await page.text();
    const script = /<script nonce="([a-f0-9]+)">([\s\S]*?)<\/script>/.exec(html);
    expect(script).not.toBeNull();
    const csp = page.headers.get("content-security-policy") ?? "";
    expect(csp).toContain("default-src 'none'");
    expect(csp).toContain(`script-src 'nonce-${script![1]}'`);
    expect(csp).toContain(`style-src 'nonce-${script![1]}'`);
    expect(csp).toContain("connect-src 'self'");
    expect(csp).toContain("base-uri 'none'");
    expect(csp).toContain("form-action 'none'");
    expect(csp).toContain("frame-ancestors 'none'");

    const js = script![2];
    expect(() => new Function(js)).not.toThrow();
    expect(js).not.toMatch(/innerHTML|outerHTML|insertAdjacentHTML|document\.write/);
    expect(js).not.toMatch(/localStorage|sessionStorage|indexedDB/);
    expect(js).toContain('window.addEventListener("pagehide", hideSecrets)');
    expect(js).toContain("mint-result");
    expect(js).toContain("revoke-result");
    // Failures are loud: pending state + network-error handling (#36257).
    expect(js).toContain("withPending");
    expect(js).toContain("network error");
    expect(js).toContain("Creating the login");
  });
});
