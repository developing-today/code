// ChatGPT consent return (2027-01-01 bug): approve minted a code but
// the browser never navigated back to ChatGPT, and a second approve
// hit "expired or already used". Root cause: consent page CSP
// form-action 'self' — browsers enforce form-action against the
// redirect chain after form submission, blocking the 302 to
// chatgpt.com. Fix: form-action allows the registered redirect
// origin; re-approve re-issues a fresh code redirect.
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import worker, { type Env } from "../src/index";
import { base64urlEncode, consentHeadersFor, CONSENT_SECURITY_HEADERS } from "../src/oauth";
import { MemoryKV } from "./memory-kv";

const TEAM_DOMAIN = "team.example.com";
const AUD = "authorize-app-aud";
const OWNER = "drewrypope@gmail.com";
const CHATGPT_CLIENT_ID = "https://chatgpt.com/oauth/client.json";
const CHATGPT_REDIRECT = "https://chatgpt.com/connector_platform_oauth_redirect";

// Shape of the live ChatGPT CIMD document (fetched 2027-01-01).
const CHATGPT_CIMD = {
  client_id: CHATGPT_CLIENT_ID,
  client_uri: "https://chatgpt.com/",
  redirect_uris: [CHATGPT_REDIRECT],
  client_name: "ChatGPT",
  token_endpoint_auth_method: "private_key_jwt",
  token_endpoint_auth_methods_supported: ["none", "private_key_jwt"],
  grant_types: ["authorization_code", "refresh_token"],
  response_types: ["code"],
};

function makeTestEnv(): { env: Env; kv: MemoryKV } {
  const kv = new MemoryKV();
  const env: Env = {
    BRIDGE_BASE: "https://mcpx-link.security.cab",
    ACCESS_CLIENT_ID: "bridge-id.access",
    ACCESS_CLIENT_SECRET: "bridge-secret-for-tests",
    MACHINE_BEARER: "machine-bearer-for-tests",
    ACCESS_AUD: AUD,
    ACCESS_TEAM_DOMAIN: TEAM_DOMAIN,
    OAUTH_KV: kv as unknown as KVNamespace,
  };
  return { env, kv };
}

let privateKey: CryptoKey;
let jwks: { keys: Record<string, unknown>[] };

beforeAll(async () => {
  const pair = (await crypto.subtle.generateKey(
    { name: "RSASSA-PKCS1-v1_5", modulusLength: 2048, publicExponent: new Uint8Array([1, 0, 1]), hash: "SHA-256" },
    true,
    ["sign", "verify"],
  )) as CryptoKeyPair;
  privateKey = pair.privateKey;
  const publicJwk = (await crypto.subtle.exportKey("jwk", pair.publicKey)) as unknown as Record<string, unknown>;
  jwks = { keys: [{ ...publicJwk, kid: "test-key-chatgpt", alg: "RS256", use: "sig" }] };
});

async function accessJwt(): Promise<string> {
  const header = { alg: "RS256", typ: "JWT", kid: "test-key-chatgpt" };
  const payload = {
    email: OWNER,
    aud: AUD,
    iss: `https://${TEAM_DOMAIN}`,
    exp: Math.floor(Date.now() / 1000) + 600,
  };
  const encode = (obj: unknown) => base64urlEncode(new TextEncoder().encode(JSON.stringify(obj)));
  const signingInput = `${encode(header)}.${encode(payload)}`;
  const signature = await crypto.subtle.sign("RSASSA-PKCS1-v1_5", privateKey, new TextEncoder().encode(signingInput));
  return `${signingInput}.${base64urlEncode(new Uint8Array(signature))}`;
}

function stubFetch() {
  const fetchStub = vi.fn(async (input: unknown) => {
    const url = String(input instanceof URL ? input.href : input);
    if (url.startsWith(`https://${TEAM_DOMAIN}/`)) {
      return new Response(JSON.stringify(jwks), { headers: { "content-type": "application/json" } });
    }
    if (url === CHATGPT_CLIENT_ID) {
      return new Response(JSON.stringify(CHATGPT_CIMD), {
        headers: { "content-type": "application/json" },
      });
    }
    throw new Error(`unexpected fetch: ${url}`);
  });
  vi.stubGlobal("fetch", fetchStub);
}

afterEach(() => {
  vi.unstubAllGlobals();
});

async function pkcePair(): Promise<{ verifier: string; challenge: string }> {
  const verifier = base64urlEncode(crypto.getRandomValues(new Uint8Array(32)));
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(verifier));
  return { verifier, challenge: base64urlEncode(new Uint8Array(digest)) };
}

async function chatgptConsentPage(env: Env) {
  const { verifier, challenge } = await pkcePair();
  const jwt = await accessJwt();
  const url = new URL("https://mcp.developing.today/authorize");
  url.searchParams.set("response_type", "code");
  url.searchParams.set("client_id", CHATGPT_CLIENT_ID);
  url.searchParams.set("redirect_uri", CHATGPT_REDIRECT);
  url.searchParams.set("code_challenge", challenge);
  url.searchParams.set("code_challenge_method", "S256");
  url.searchParams.set("state", "chatgpt-state-1");
  url.searchParams.set("resource", "https://mcp.developing.today/mcp");
  const page = await worker.fetch(new Request(url.toString(), { headers: { "cf-access-jwt-assertion": jwt } }), env);
  expect(page.status).toBe(200);
  const html = await page.text();
  const nonce = /name="nonce" value="([^"]+)"/.exec(html)?.[1];
  expect(nonce).toBeTruthy();
  return { page, html, nonce: nonce!, verifier, jwt };
}

function approve(env: Env, jwt: string, nonce: string) {
  return worker.fetch(
    new Request("https://mcp.developing.today/authorize", {
      method: "POST",
      headers: { "cf-access-jwt-assertion": jwt, "content-type": "application/x-www-form-urlencoded" },
      body: new URLSearchParams({ nonce, decision: "approve" }).toString(),
    }),
    env,
  );
}

describe("ChatGPT consent return", () => {
  it("keeps the self-only policy outside the registration contract", () => {
    for (const uri of [
      "",
      "not a URL",
      "file:///return",
      "custom:/return",
      "http://example.org/cb",
      "ftp://example.org/cb",
    ]) {
      const headers = consentHeadersFor(uri);
      expect(headers).toEqual(CONSENT_SECURITY_HEADERS);
      expect(headers["content-security-policy"]).toMatch(/form-action 'self'$/);
    }
  });

  it("includes just the registered origin for browser and desktop returns", () => {
    for (const origin of [
      "https://example.org:8443",
      "http://127.0.0.1:8080",
      "http://[::1]:8000",
      "http://localhost:5000",
    ]) {
      const headers = consentHeadersFor(origin + "/callback?value=1");
      expect(headers["content-security-policy"]).toBe(
        CONSENT_SECURITY_HEADERS["content-security-policy"] + " " + origin,
      );
    }
  });

  it("consent CSP form-action allows the ChatGPT redirect origin", async () => {
    const { env } = makeTestEnv();
    stubFetch();
    const { page } = await chatgptConsentPage(env);
    const csp = page.headers.get("content-security-policy") ?? "";
    expect(csp).toContain("form-action 'self' https://chatgpt.com");
  });

  it("approve redirects to ChatGPT with code, state and iss; code exchanges", async () => {
    const { env } = makeTestEnv();
    stubFetch();
    const { nonce, verifier, jwt } = await chatgptConsentPage(env);
    const decision = await approve(env, jwt, nonce);
    expect(decision.status).toBe(302);
    const location = new URL(decision.headers.get("location")!);
    expect(location.origin + location.pathname).toBe(CHATGPT_REDIRECT);
    expect(location.searchParams.get("state")).toBe("chatgpt-state-1");
    expect(location.searchParams.get("iss")).toBe("https://mcp.developing.today");
    const code = location.searchParams.get("code");
    expect(code).toBeTruthy();

    const tokenRes = await worker.fetch(
      new Request("https://mcp.developing.today/token", {
        method: "POST",
        headers: { "content-type": "application/x-www-form-urlencoded" },
        body: new URLSearchParams({
          grant_type: "authorization_code",
          code: code!,
          client_id: CHATGPT_CLIENT_ID,
          redirect_uri: CHATGPT_REDIRECT,
          code_verifier: verifier,
          resource: "https://mcp.developing.today/mcp",
        }).toString(),
      }),
      env,
    );
    expect(tokenRes.status).toBe(200);
  });

  it("second approve re-issues a fresh code instead of expired error", async () => {
    const { env } = makeTestEnv();
    stubFetch();
    const { nonce, verifier, jwt } = await chatgptConsentPage(env);
    const first = await approve(env, jwt, nonce);
    expect(first.status).toBe(302);
    const firstCode = new URL(first.headers.get("location")!).searchParams.get("code");

    const second = await approve(env, jwt, nonce);
    expect(second.status).toBe(302);
    const location = new URL(second.headers.get("location")!);
    expect(location.origin + location.pathname).toBe(CHATGPT_REDIRECT);
    const secondCode = location.searchParams.get("code");
    expect(secondCode).toBeTruthy();
    expect(secondCode).not.toBe(firstCode);

    const tokenRes = await worker.fetch(
      new Request("https://mcp.developing.today/token", {
        method: "POST",
        headers: { "content-type": "application/x-www-form-urlencoded" },
        body: new URLSearchParams({
          grant_type: "authorization_code",
          code: secondCode!,
          client_id: CHATGPT_CLIENT_ID,
          redirect_uri: CHATGPT_REDIRECT,
          code_verifier: verifier,
          resource: "https://mcp.developing.today/mcp",
        }).toString(),
      }),
      env,
    );
    expect(tokenRes.status).toBe(200);
  });

  it("unknown nonce error tells the owner how to restart", async () => {
    const { env } = makeTestEnv();
    stubFetch();
    const jwt = await accessJwt();
    const res = await approve(env, jwt, "no-such-nonce");
    expect(res.status).toBe(400);
    expect(await res.text()).toContain("start the connection again");
  });
});
