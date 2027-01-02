import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import worker, { type Env } from "../src/index";
import {
  base64urlEncode,
  resolveClientRecord,
  sha256Hex,
  type AgentRecord,
  type EnrollmentAuditRecord,
} from "../src/oauth";
import { DEVICE_GRANT_TYPE, DEVICE_PICKUP_TTL_S, DEVICE_POLL_INTERVAL_S, type DeviceRecord } from "../src/device-auth";
import { MemoryKV } from "./memory-kv";

const TEAM_DOMAIN = "team.example.com";
const AUD = "authorize-app-aud";
const OWNER = "drewrypope@gmail.com";

let kv: MemoryKV;
let env: Env;
let privateKey: CryptoKey;
let jwks: { keys: Record<string, unknown>[] };

beforeAll(async () => {
  const pair = (await crypto.subtle.generateKey(
    {
      name: "RSASSA-PKCS1-v1_5",
      modulusLength: 2048,
      publicExponent: new Uint8Array([1, 0, 1]),
      hash: "SHA-256",
    },
    true,
    ["sign", "verify"],
  )) as CryptoKeyPair;
  privateKey = pair.privateKey;
  const publicJwk = (await crypto.subtle.exportKey("jwk", pair.publicKey)) as unknown as Record<string, unknown>;
  jwks = { keys: [{ ...publicJwk, kid: "dev-key-1", alg: "RS256", use: "sig" }] };
});

beforeEach(() => {
  kv = new MemoryKV();
  env = {
    BRIDGE_BASE: "https://mcpx-link.security.cab",
    ACCESS_CLIENT_ID: "bridge-id.access",
    ACCESS_CLIENT_SECRET: "bridge-secret",
    MACHINE_BEARER: "machine-bearer-for-tests",
    ACCESS_AUD: AUD,
    ACCESS_TEAM_DOMAIN: TEAM_DOMAIN,
    OAUTH_KV: kv as unknown as KVNamespace,
  };
});

afterEach(() => {
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

async function accessJwt(claims: Record<string, unknown> = {}): Promise<string> {
  const header = { alg: "RS256", typ: "JWT", kid: "dev-key-1" };
  const payload = {
    email: OWNER,
    aud: AUD,
    iss: `https://${TEAM_DOMAIN}`,
    exp: Math.floor(Date.now() / 1000) + 600,
    ...claims,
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
      return new Response(JSON.stringify(jwks), {
        headers: { "content-type": "application/json" },
      });
    }
    if (url.startsWith("https://mcpx-link.security.cab/")) {
      return new Response("event: message\ndata: {}\n\n", {
        status: 200,
        headers: { "content-type": "text/event-stream", "mcp-session-id": "s-dev-1" },
      });
    }
    throw new Error(`unexpected fetch: ${url}`);
  });
  vi.stubGlobal("fetch", fetchStub);
  return fetchStub;
}

function extractNonce(html: string): string {
  const match = /name="nonce"\s+value="([^"]+)"/.exec(html);
  if (!match) throw new Error("missing CSRF nonce in approval HTML");
  return match[1];
}

async function pollDevice(deviceCode: string): Promise<Response> {
  return worker.fetch(
    new Request("https://mcpx.security.cab/token", {
      method: "POST",
      headers: { "content-type": "application/x-www-form-urlencoded" },
      body: new URLSearchParams({
        grant_type: DEVICE_GRANT_TYPE,
        device_code: deviceCode,
      }).toString(),
    }),
    env,
  );
}

describe("RFC 8414 / 9728 metadata", () => {
  it("advertises device_authorization_endpoint, device_code grant, and CIMD support (oracle: RFC 8414 + RFC 8628)", async () => {
    for (const path of ["/.well-known/oauth-authorization-server", "/.well-known/openid-configuration"]) {
      const res = await worker.fetch(new Request(`https://mcpx.security.cab${path}`), env);
      expect(res.status).toBe(200);
      const body = (await res.json()) as Record<string, unknown>;
      expect(body.device_authorization_endpoint).toBe("https://mcpx.security.cab/oauth/device_authorization");
      expect(body.grant_types_supported).toContain(DEVICE_GRANT_TYPE);
      expect(body.client_id_metadata_document_supported).toBe(true);
      expect(body.authorization_response_iss_parameter_supported).toBe(true);
    }

    const prm = await worker.fetch(new Request("https://mcpx.security.cab/.well-known/oauth-protected-resource"), env);
    expect(prm.status).toBe(200);
    const prmBody = (await prm.json()) as Record<string, unknown>;
    expect(prmBody.resource).toBe("https://mcpx.security.cab/mcp");
  });
});

describe("RFC 8628 hosted-approval enrollment", () => {
  it("completes device auth -> Access approval -> single-use pickup -> /mcp -> /revoke (oracle: RFC 8628 + RFC 7009)", async () => {
    stubFetch();
    const jwt = await accessJwt();

    const startRes = await worker.fetch(
      new Request("https://mcpx.security.cab/oauth/device_authorization", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          seat: "pilot-hosted-seat",
          scope: "mcpx fleet:read",
          repos: ["developing-today/code"],
          capabilities: ["fleet.issues.read"],
          ttl_seconds: 1800,
        }),
      }),
      env,
    );
    expect(startRes.status).toBe(200);
    expect(startRes.headers.get("cache-control")).toBe("no-store");
    const start = (await startRes.json()) as Record<string, unknown>;
    const deviceCode = start.device_code as string;
    const userCode = start.user_code as string;
    expect(deviceCode).toBeTruthy();
    expect(userCode).toMatch(/^[A-Z2-9]{4}-[A-Z2-9]{4}$/);
    expect(start.verification_uri).toBe("https://mcpx.security.cab/authorize/device");

    // Plaintext device_code must never be stored in KV.
    expect(await kv.get(`dev_code:${deviceCode}`)).toBeNull();
    const devHash = await sha256Hex(deviceCode);
    const storedDev = (await kv.get(`dev_code:${devHash}`, "json")) as DeviceRecord | null;
    expect(storedDev?.status).toBe("pending");

    // Unauthenticated approval page returns 403.
    const unauthGet = await worker.fetch(
      new Request(`https://mcpx.security.cab/authorize/device?user_code=${encodeURIComponent(userCode)}`),
      env,
    );
    expect(unauthGet.status).toBe(403);

    // Owner views approval page with strict CSP.
    const pageRes = await worker.fetch(
      new Request(`https://mcpx.security.cab/authorize/device?user_code=${encodeURIComponent(userCode)}`, {
        headers: { "Cf-Access-Jwt-Assertion": jwt },
      }),
      env,
    );
    expect(pageRes.status).toBe(200);
    expect(pageRes.headers.get("cache-control")).toBe("no-store");
    expect(pageRes.headers.get("content-security-policy")).toContain("default-src 'none'");
    const html = await pageRes.text();
    expect(html).toContain("pilot-hosted-seat");
    expect(html).toContain("developing-today/code");
    expect(html).toContain("fleet.issues.read");
    const nonce = extractNonce(html);

    // Owner approves.
    const approveRes = await worker.fetch(
      new Request("https://mcpx.security.cab/authorize/device", {
        method: "POST",
        headers: {
          "Cf-Access-Jwt-Assertion": jwt,
          "content-type": "application/x-www-form-urlencoded",
        },
        body: new URLSearchParams({ nonce, decision: "approve" }).toString(),
      }),
      env,
    );
    expect(approveRes.status).toBe(200);

    // Seat picks up grant once.
    const pickupRes = await pollDevice(deviceCode);
    expect(pickupRes.status).toBe(200);
    expect(pickupRes.headers.get("cache-control")).toBe("no-store");
    const grant = (await pickupRes.json()) as Record<string, unknown>;
    expect(typeof grant.access_token).toBe("string");
    expect(typeof grant.refresh_token).toBe("string");
    expect(grant.scope).toBe("mcpx fleet:read");
    expect(grant.repos).toEqual(["developing-today/code"]);

    const agentId = grant.agent_id as string;
    const agent = (await kv.get(`agent:${agentId}`, "json")) as AgentRecord | null;
    expect(agent?.enrollment_method).toBe("hosted-approval");

    const audit = (await kv.get(`enroll_audit:${agentId}`, "json")) as EnrollmentAuditRecord | null;
    expect(audit?.method).toBe("hosted-approval");
    expect(audit?.authorized_by).toBe(`access:${OWNER}`);

    // Replayed pickup is rejected.
    const replayRes = await pollDevice(deviceCode);
    expect(replayRes.status).toBe(400);
    expect(((await replayRes.json()) as Record<string, unknown>).error).toBe("invalid_grant");

    // Token works on /mcp.
    const mcpRes = await worker.fetch(
      new Request("https://mcpx.security.cab/mcp", {
        method: "GET",
        headers: { authorization: `Bearer ${grant.access_token as string}` },
      }),
      env,
    );
    expect(mcpRes.status).toBe(200);

    // RFC 7009 revoke burns the family and subsequent /mcp returns 401.
    const revokeRes = await worker.fetch(
      new Request("https://mcpx.security.cab/revoke", {
        method: "POST",
        headers: { "content-type": "application/x-www-form-urlencoded" },
        body: new URLSearchParams({ token: grant.access_token as string }).toString(),
      }),
      env,
    );
    expect(revokeRes.status).toBe(200);

    const postRevoke = await worker.fetch(
      new Request("https://mcpx.security.cab/mcp", {
        method: "GET",
        headers: { authorization: `Bearer ${grant.access_token as string}` },
      }),
      env,
    );
    expect(postRevoke.status).toBe(401);
  });

  it("handles authorization_pending, slow_down, denied, unknown code, and expired pickup (oracle: RFC 8628 §3.5)", async () => {
    stubFetch();
    const jwt = await accessJwt();

    // Unknown device_code -> expired_token
    const unknownRes = await pollDevice("nonexistent-device-code");
    expect(unknownRes.status).toBe(400);
    expect(((await unknownRes.json()) as Record<string, unknown>).error).toBe("expired_token");

    // Start flow
    const startRes = await worker.fetch(
      new Request("https://mcpx.security.cab/oauth/device_authorization", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ seat: "deny-seat", scope: "fleet:read", repos: ["developing-today/code"] }),
      }),
      env,
    );
    const start = (await startRes.json()) as { device_code: string; user_code: string };

    // First poll -> authorization_pending
    const pendingRes = await pollDevice(start.device_code);
    expect(pendingRes.status).toBe(400);
    expect(((await pendingRes.json()) as Record<string, unknown>).error).toBe("authorization_pending");

    // Immediate second poll -> slow_down
    const slowRes = await pollDevice(start.device_code);
    expect(slowRes.status).toBe(400);
    expect(((await slowRes.json()) as Record<string, unknown>).error).toBe("slow_down");

    // Owner denies
    const pageRes = await worker.fetch(
      new Request(`https://mcpx.security.cab/authorize/device?user_code=${encodeURIComponent(start.user_code)}`, {
        headers: { "Cf-Access-Jwt-Assertion": jwt },
      }),
      env,
    );
    const nonce = extractNonce(await pageRes.text());
    await worker.fetch(
      new Request("https://mcpx.security.cab/authorize/device", {
        method: "POST",
        headers: { "Cf-Access-Jwt-Assertion": jwt, "content-type": "application/x-www-form-urlencoded" },
        body: new URLSearchParams({ nonce, decision: "deny" }).toString(),
      }),
      env,
    );

    const deniedRes = await pollDevice(start.device_code);
    expect(deniedRes.status).toBe(400);
    expect(((await deniedRes.json()) as Record<string, unknown>).error).toBe("access_denied");

    // Expired pickup test
    vi.useFakeTimers();
    const baseTime = new Date("2026-12-29T08:00:00Z");
    vi.setSystemTime(baseTime);
    const start2 = (await (
      await worker.fetch(
        new Request("https://mcpx.security.cab/oauth/device_authorization", {
          method: "POST",
          headers: { "content-type": "application/json" },
          body: JSON.stringify({ seat: "expire-seat", scope: "fleet:read", repos: ["developing-today/code"] }),
        }),
        env,
      )
    ).json()) as { device_code: string; user_code: string };

    const jwt2 = await accessJwt({ exp: Math.floor(baseTime.getTime() / 1000) + 600 });
    const page2 = await worker.fetch(
      new Request(`https://mcpx.security.cab/authorize/device?user_code=${encodeURIComponent(start2.user_code)}`, {
        headers: { "Cf-Access-Jwt-Assertion": jwt2 },
      }),
      env,
    );
    const nonce2 = extractNonce(await page2.text());
    await worker.fetch(
      new Request("https://mcpx.security.cab/authorize/device", {
        method: "POST",
        headers: { "Cf-Access-Jwt-Assertion": jwt2, "content-type": "application/x-www-form-urlencoded" },
        body: new URLSearchParams({ nonce: nonce2, decision: "approve" }).toString(),
      }),
      env,
    );

    vi.advanceTimersByTime((DEVICE_PICKUP_TTL_S + DEVICE_POLL_INTERVAL_S) * 1000);
    const expiredPickup = await pollDevice(start2.device_code);
    expect(expiredPickup.status).toBe(400);
    expect(((await expiredPickup.json()) as Record<string, unknown>).error).toBe("expired_token");
  });

  it("rejects wildcard repos and wildcard capabilities (oracle: grant ceiling)", async () => {
    const wildRepo = await worker.fetch(
      new Request("https://mcpx.security.cab/oauth/device_authorization", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ seat: "bad", repos: ["developing-today/*"] }),
      }),
      env,
    );
    expect(wildRepo.status).toBe(400);

    const wildCap = await worker.fetch(
      new Request("https://mcpx.security.cab/oauth/device_authorization", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ seat: "bad", capabilities: ["*"] }),
      }),
      env,
    );
    expect(wildCap.status).toBe(400);
  });
});

describe("Client ID Metadata Documents (CIMD)", () => {
  it("resolves valid HTTPS CIMD and rejects SSRF, 3xx redirects, and client_id mismatch (oracle: MCP CIMD security rules)", async () => {
    const clientUrl = "https://agent.example.org/oauth/client.json";
    const fetchMock = vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input);
      if (url === clientUrl) {
        return new Response(
          JSON.stringify({
            client_id: clientUrl,
            client_name: "External CIMD Agent",
            redirect_uris: ["https://agent.example.org/cb"],
            token_endpoint_auth_method: "none",
          }),
          { status: 200, headers: { "content-type": "application/json" } },
        );
      }
      if (url === "https://redir.example.org/client.json") {
        return new Response(null, { status: 302, headers: { location: clientUrl } });
      }
      if (url === "https://mismatch.example.org/client.json") {
        return new Response(
          JSON.stringify({
            client_id: "https://evil.example.org/other.json",
            redirect_uris: ["https://mismatch.example.org/cb"],
          }),
          { status: 200, headers: { "content-type": "application/json" } },
        );
      }
      return new Response("not found", { status: 404 });
    });

    const valid = await resolveClientRecord(env, clientUrl, fetchMock as typeof fetch);
    expect(valid?.client_name).toBe("External CIMD Agent");
    expect(valid?.redirect_uris).toEqual(["https://agent.example.org/cb"]);
    expect(fetchMock).toHaveBeenCalledTimes(1);

    // Second lookup hits KV cache.
    const cached = await resolveClientRecord(env, clientUrl, fetchMock as typeof fetch);
    expect(cached?.client_name).toBe("External CIMD Agent");
    expect(fetchMock).toHaveBeenCalledTimes(1);

    // SSRF loopback/private hosts rejected without fetch.
    expect(await resolveClientRecord(env, "https://localhost/client.json", fetchMock as typeof fetch)).toBeNull();
    expect(await resolveClientRecord(env, "https://127.0.0.1/client.json", fetchMock as typeof fetch)).toBeNull();
    expect(await resolveClientRecord(env, "https://169.254.169.254/latest", fetchMock as typeof fetch)).toBeNull();
    expect(await resolveClientRecord(env, "https://10.0.0.1/client.json", fetchMock as typeof fetch)).toBeNull();

    // 3xx redirect rejected.
    expect(
      await resolveClientRecord(env, "https://redir.example.org/client.json", fetchMock as typeof fetch),
    ).toBeNull();

    // Mismatched client_id rejected.
    expect(
      await resolveClientRecord(env, "https://mismatch.example.org/client.json", fetchMock as typeof fetch),
    ).toBeNull();
  });

  it("accepts ChatGPT-shaped CIMD (private_key_jwt preferred, none supported) as a public client (oracle: CIMD + RFC 7591 metadata)", async () => {
    const chatgptUrl = "https://chatgpt.com/oauth/client.json";
    const pkjwtOnlyUrl = "https://pkjwt-only.example.org/client.json";
    const fetchMock = vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input);
      if (url === chatgptUrl) {
        return new Response(
          JSON.stringify({
            client_id: chatgptUrl,
            client_name: "ChatGPT",
            redirect_uris: ["https://chatgpt.com/connector/oauth/callback"],
            token_endpoint_auth_method: "private_key_jwt",
            token_endpoint_auth_methods_supported: ["none", "private_key_jwt"],
          }),
          { status: 200, headers: { "content-type": "application/json" } },
        );
      }
      if (url === pkjwtOnlyUrl) {
        return new Response(
          JSON.stringify({
            client_id: pkjwtOnlyUrl,
            redirect_uris: ["https://pkjwt-only.example.org/cb"],
            token_endpoint_auth_method: "private_key_jwt",
            token_endpoint_auth_methods_supported: ["private_key_jwt"],
          }),
          { status: 200, headers: { "content-type": "application/json" } },
        );
      }
      return new Response("not found", { status: 404 });
    });

    const chatgpt = await resolveClientRecord(env, chatgptUrl, fetchMock as typeof fetch);
    expect(chatgpt?.client_name).toBe("ChatGPT");
    // Treated as a public client; PKCE stays mandatory at /authorize.
    expect(chatgpt?.token_endpoint_auth_method).toBe("none");

    // A document that cannot do "none" at all is still rejected.
    expect(await resolveClientRecord(env, pkjwtOnlyUrl, fetchMock as typeof fetch)).toBeNull();
  });
});
