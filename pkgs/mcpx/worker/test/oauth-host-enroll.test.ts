import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import worker, { McpxBootstrapEntrypoint, type Env } from "../src/index";
import {
  CONSENT_SECURITY_HEADERS,
  consentHeadersFor,
  MAX_ACCESS_TOKEN_TTL_S,
  base64urlEncode,
  sha256Hex,
  validateHostEnrollmentMetadata,
  validateHostStringList,
  type AgentRecord,
  type TokenRecord,
} from "../src/oauth";
import {
  DEVICE_GRANT_TYPE,
  approveDeviceCodeRecord,
  normalizeUserCode,
  type DeviceRecord,
} from "../src/device-auth";
import { LAUNCHPAD_CATALOG_SCOPE } from "../src/launchpad-mcp";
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
  jwks = { keys: [{ ...publicJwk, kid: "host-enroll-k1", alg: "RS256", use: "sig" }] };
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
});

async function accessJwt(): Promise<string> {
  const header = { alg: "RS256", typ: "JWT", kid: "host-enroll-k1" };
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

function stubJwksFetch() {
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: unknown) => {
      const url = String(input instanceof URL ? input.href : input);
      if (url.startsWith(`https://${TEAM_DOMAIN}/`)) {
        return new Response(JSON.stringify(jwks), { headers: { "content-type": "application/json" } });
      }
      throw new Error(`unexpected fetch: ${url}`);
    }),
  );
}

async function pkcePair(): Promise<{ verifier: string; challenge: string }> {
  const verifier = "v".repeat(48);
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(verifier));
  return { verifier, challenge: base64urlEncode(new Uint8Array(digest)) };
}

function extractNonce(html: string): string {
  const match = /name="nonce"\s+value="([^"]+)"/.exec(html);
  if (!match) throw new Error("missing CSRF nonce in HTML");
  return match[1];
}

describe("P2-1: OAuth 2.1 host enrollment metadata propagation & consent screen escaping", () => {
  it("parses, HTML-escapes, persists across code/token/refresh, and returns all 6 host fields [oracle: DeviceRecord host schema + RFC 6749/7636]", async () => {
    stubJwksFetch();
    const jwt = await accessJwt();
    const { verifier, challenge } = await pkcePair();

    // Register public PKCE client
    const regRes = await worker.fetch(
      new Request("https://mcpx.security.cab/register", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          client_name: "fleet-host-cli",
          redirect_uris: ["http://127.0.0.1:43123/cb"],
        }),
      }),
      env,
    );
    expect(regRes.status).toBe(201);
    const { client_id: clientId } = (await regRes.json()) as { client_id: string };

    // GET /authorize with host enrollment metadata including HTML-sensitive chars in hostname
    const authUrl = new URL("https://mcpx.security.cab/authorize");
    authUrl.searchParams.set("client_id", clientId);
    authUrl.searchParams.set("redirect_uri", "http://127.0.0.1:43123/cb");
    authUrl.searchParams.set("response_type", "code");
    authUrl.searchParams.set("code_challenge", challenge);
    authUrl.searchParams.set("code_challenge_method", "S256");
    authUrl.searchParams.set("scope", "hosts:write hosts:exec");
    authUrl.searchParams.set("capabilities", "host.*");
    authUrl.searchParams.set("enrollment_kind", "host");
    authUrl.searchParams.set("hostname", "amd-box-<script>alert(1)</script>");
    authUrl.searchParams.set("expected_capabilities", "shell,docker");
    authUrl.searchParams.set("disallow_extra_capabilities", "true");
    authUrl.searchParams.set("auto_pools", "linux-gpu,ci-runners");

    const getRes = await worker.fetch(
      new Request(authUrl.href, { headers: { "Cf-Access-Jwt-Assertion": jwt } }),
      env,
    );
    expect(getRes.status).toBe(200);
    expect(getRes.headers.get("content-security-policy")).toBe(
      consentHeadersFor("http://127.0.0.1:43123/cb")["content-security-policy"],
    );
    expect(getRes.headers.get("x-content-type-options")).toBe("nosniff");
    expect(getRes.headers.get("cache-control")).toBe("no-store");

    const html = await getRes.text();
    expect(html).toContain("Enrollment kind");
    expect(html).toContain("amd-box-&lt;script&gt;alert(1)&lt;/script&gt;");
    expect(html).not.toContain("<script>alert(1)</script>");
    expect(html).toContain("shell, docker");
    expect(html).toContain("linux-gpu, ci-runners");
    const nonce = extractNonce(html);

    // POST /authorize approve
    const postRes = await worker.fetch(
      new Request("https://mcpx.security.cab/authorize", {
        method: "POST",
        headers: {
          "Cf-Access-Jwt-Assertion": jwt,
          "content-type": "application/x-www-form-urlencoded",
        },
        body: new URLSearchParams({ nonce, decision: "approve" }).toString(),
      }),
      env,
    );
    expect(postRes.status).toBe(302);
    const code = new URL(postRes.headers.get("location")!).searchParams.get("code")!;
    expect(code).toBeTruthy();

    // Exchange authorization_code -> token JSON & KV records include all 6 host fields
    const tokRes = await worker.fetch(
      new Request("https://mcpx.security.cab/token", {
        method: "POST",
        headers: { "content-type": "application/x-www-form-urlencoded" },
        body: new URLSearchParams({
          grant_type: "authorization_code",
          code,
          client_id: clientId,
          redirect_uri: "http://127.0.0.1:43123/cb",
          code_verifier: verifier,
        }).toString(),
      }),
      env,
    );
    expect(tokRes.status).toBe(200);
    const tokJson = (await tokRes.json()) as Record<string, unknown>;
    expect(tokJson.enrollment_kind).toBe("host");
    expect(tokJson.hostname).toBe("amd-box-<script>alert(1)</script>");
    expect(tokJson.allow_as_host).toBe(true);
    expect(tokJson.expected_capabilities).toEqual(["shell", "docker"]);
    expect(tokJson.disallow_extra_capabilities).toBe(true);
    expect(tokJson.auto_pools).toEqual(["linux-gpu", "ci-runners"]);

    const agentRec = (await kv.get(`agent:${tokJson.agent_id as string}`, "json")) as AgentRecord;
    expect(agentRec.enrollment_kind).toBe("host");
    expect(agentRec.auto_pools).toEqual(["linux-gpu", "ci-runners"]);

    const atRec = (await kv.get(`at:${await sha256Hex(tokJson.access_token as string)}`, "json")) as TokenRecord;
    expect(atRec.allow_as_host).toBe(true);
    expect(atRec.expected_capabilities).toEqual(["shell", "docker"]);

    // Refresh token preserves all 6 host enrollment metadata fields
    const refRes = await worker.fetch(
      new Request("https://mcpx.security.cab/token", {
        method: "POST",
        headers: { "content-type": "application/x-www-form-urlencoded" },
        body: new URLSearchParams({
          grant_type: "refresh_token",
          refresh_token: tokJson.refresh_token as string,
          client_id: clientId,
        }).toString(),
      }),
      env,
    );
    expect(refRes.status).toBe(200);
    const refJson = (await refRes.json()) as Record<string, unknown>;
    expect(refJson.enrollment_kind).toBe("host");
    expect(refJson.hostname).toBe("amd-box-<script>alert(1)</script>");
    expect(refJson.allow_as_host).toBe(true);
    expect(refJson.expected_capabilities).toEqual(["shell", "docker"]);
    expect(refJson.disallow_extra_capabilities).toBe(true);
    expect(refJson.auto_pools).toEqual(["linux-gpu", "ci-runners"]);
  });

  it("rejects invalid host enrollment query params with 400 and preserves non-host backwards compatibility [oracle: oauth.ts validateHostEnrollmentMetadata]", async () => {
    stubJwksFetch();
    const jwt = await accessJwt();
    const { verifier, challenge } = await pkcePair();

    const regRes = await worker.fetch(
      new Request("https://mcpx.security.cab/register", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ redirect_uris: ["http://127.0.0.1:43124/cb"] }),
      }),
      env,
    );
    const { client_id: clientId } = (await regRes.json()) as { client_id: string };

    const makeAuthUrl = (extra: Record<string, string>) => {
      const u = new URL("https://mcpx.security.cab/authorize");
      u.searchParams.set("client_id", clientId);
      u.searchParams.set("redirect_uri", "http://127.0.0.1:43124/cb");
      u.searchParams.set("response_type", "code");
      u.searchParams.set("code_challenge", challenge);
      u.searchParams.set("code_challenge_method", "S256");
      for (const [k, v] of Object.entries(extra)) u.searchParams.set(k, v);
      return u.href;
    };

    const badParamCases: Array<Record<string, string>> = [
      { enrollment_kind: "superuser" },
      { enrollment_kind: "host", allow_as_host: "false" },
      { disallow_extra_capabilities: "maybe" },
      { hostname: "bad\x00host" },
      { auto_pools: Array.from({ length: 17 }, (_, i) => `p${i}`).join(",") },
    ];
    for (const badParams of badParamCases) {
      const badRes = await worker.fetch(
        new Request(makeAuthUrl(badParams), { headers: { "Cf-Access-Jwt-Assertion": jwt } }),
        env,
      );
      expect(badRes.status, JSON.stringify(badParams)).toBe(400);
    }

    // Non-host flow omits host enrollment keys completely
    const getRes = await worker.fetch(
      new Request(makeAuthUrl({}), { headers: { "Cf-Access-Jwt-Assertion": jwt } }),
      env,
    );
    expect(getRes.status).toBe(200);
    const nonce = extractNonce(await getRes.text());
    const postRes = await worker.fetch(
      new Request("https://mcpx.security.cab/authorize", {
        method: "POST",
        headers: { "Cf-Access-Jwt-Assertion": jwt, "content-type": "application/x-www-form-urlencoded" },
        body: new URLSearchParams({ nonce, decision: "approve" }).toString(),
      }),
      env,
    );
    const code = new URL(postRes.headers.get("location")!).searchParams.get("code")!;
    const tokJson = (await (
      await worker.fetch(
        new Request("https://mcpx.security.cab/token", {
          method: "POST",
          headers: { "content-type": "application/x-www-form-urlencoded" },
          body: new URLSearchParams({
            grant_type: "authorization_code",
            code,
            client_id: clientId,
            redirect_uri: "http://127.0.0.1:43124/cb",
            code_verifier: verifier,
          }).toString(),
        }),
        env,
      )
    ).json()) as Record<string, unknown>;
    expect("enrollment_kind" in tokJson).toBe(false);
    expect("hostname" in tokJson).toBe(false);
    expect("allow_as_host" in tokJson).toBe(false);
    expect("expected_capabilities" in tokJson).toBe(false);
    expect("disallow_extra_capabilities" in tokJson).toBe(false);
    expect("auto_pools" in tokJson).toBe(false);
  });
});

describe("M5-A RPC & /authorize/device approval overrides (all 5 fields)", () => {
  it("McpxBootstrapEntrypoint.approveDeviceCode validates, persists, and returns all 5 owner overrides on deviceTokenExchange [oracle: M5-A RPC contract + RFC 8628]", async () => {
    const startRes = await worker.fetch(
      new Request("https://mcpx.security.cab/oauth/device_authorization", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          seat: "gpu-worker-01",
          scope: "hosts:read",
          capabilities: ["host.*"],
          enrollment_kind: "host",
          hostname: "gpu-01.lan",
          expected_capabilities: ["shell"],
          disallow_extra_capabilities: false,
          auto_pools: ["default"],
          ttl_seconds: 1800,
        }),
      }),
      env,
    );
    expect(startRes.status).toBe(200);
    const start = (await startRes.json()) as { device_code: string; user_code: string; verification_uri: string };
    expect(start.verification_uri).toBe("https://pm.security.cab/settings/enroll");

    const entrypoint = new McpxBootstrapEntrypoint({} as ExecutionContext, env);

    // Invalid overrides fail closed 400 and leave DeviceRecord pending
    expect(
      await entrypoint.approveDeviceCode({
        user_code: start.user_code,
        approved_by: "pm:owner",
        scope: "bogus:invalid:scope",
      }),
    ).toEqual({ ok: false, status: 400, error: "invalid_scope" });

    expect(
      await entrypoint.approveDeviceCode({
        user_code: start.user_code,
        approved_by: "pm:owner",
        scope: LAUNCHPAD_CATALOG_SCOPE, // mismatched with capabilities: ["host.*"]
      }),
    ).toEqual({ ok: false, status: 400, error: "invalid_scope" });

    expect(
      await entrypoint.approveDeviceCode({
        user_code: start.user_code,
        approved_by: "pm:owner",
        ttl_seconds: 0,
      }),
    ).toEqual({ ok: false, status: 400, error: "invalid_request" });

    expect(
      await entrypoint.approveDeviceCode({
        user_code: start.user_code,
        approved_by: "pm:owner",
        expected_capabilities: "not-an-array",
      }),
    ).toEqual({ ok: false, status: 400, error: "invalid_request" });

    expect(
      await entrypoint.approveDeviceCode({
        user_code: start.user_code,
        approved_by: "pm:owner",
        disallow_extra_capabilities: "true",
      }),
    ).toEqual({ ok: false, status: 400, error: "invalid_request" });

    expect(
      await entrypoint.approveDeviceCode({
        user_code: start.user_code,
        approved_by: "pm:owner",
        auto_pools: [123],
      }),
    ).toEqual({ ok: false, status: 400, error: "invalid_request" });

    // Valid approval with all 5 owner overrides
    const approved = await entrypoint.approveDeviceCode({
      user_code: start.user_code,
      approved_by: "pm:owner-01",
      scope: "hosts:read hosts:write hosts:exec",
      ttl_seconds: 7200,
      expected_capabilities: ["shell", "desktop_commander", "git"],
      disallow_extra_capabilities: true,
      auto_pools: ["gpu-pool", "trusted-hosts"],
    });
    expect(approved.ok).toBe(true);

    // DeviceRecord updated in KV
    const devHash = await kv.get(`dev_user:${normalizeUserCode(start.user_code)}`);
    const devRec = (await kv.get(`dev_code:${devHash!}`, "json")) as DeviceRecord;
    expect(devRec.status).toBe("approved");
    expect(devRec.scope).toBe("hosts:read hosts:write hosts:exec");
    expect(devRec.token_ttl_s).toBe(7200);
    expect(devRec.expected_capabilities).toEqual(["shell", "desktop_commander", "git"]);
    expect(devRec.disallow_extra_capabilities).toBe(true);
    expect(devRec.auto_pools).toEqual(["gpu-pool", "trusted-hosts"]);

    // Token pickup via deviceTokenExchange returns all host metadata + overrides
    const exchangeRes = await worker.fetch(
      new Request("https://mcpx.security.cab/token", {
        method: "POST",
        headers: { "content-type": "application/x-www-form-urlencoded" },
        body: new URLSearchParams({
          grant_type: DEVICE_GRANT_TYPE,
          device_code: start.device_code,
        }).toString(),
      }),
      env,
    );
    expect(exchangeRes.status).toBe(200);
    const payload = (await exchangeRes.json()) as Record<string, unknown>;
    expect(payload.scope).toBe("hosts:read hosts:write hosts:exec");
    expect(payload.expires_in).toBe(7200);
    expect(payload.enrollment_kind).toBe("host");
    expect(payload.hostname).toBe("gpu-01.lan");
    expect(payload.allow_as_host).toBe(true);
    expect(payload.expected_capabilities).toEqual(["shell", "desktop_commander", "git"]);
    expect(payload.disallow_extra_capabilities).toBe(true);
    expect(payload.auto_pools).toEqual(["gpu-pool", "trusted-hosts"]);
  });

  it("renders host enrollment metadata on GET /authorize/device and applies validated POST overrides [oracle: device-auth.ts + CONSENT_SECURITY_HEADERS]", async () => {
    stubJwksFetch();
    const jwt = await accessJwt();

    const startRes = await worker.fetch(
      new Request("https://mcpx.security.cab/oauth/device_authorization", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          seat: "laptop-host",
          scope: "hosts:read",
          capabilities: ["host.*"],
          enrollment_kind: "host",
          hostname: "mac-<b>pro</b>",
          expected_capabilities: ["shell"],
          auto_pools: ["laptops"],
        }),
      }),
      env,
    );
    const start = (await startRes.json()) as { device_code: string; user_code: string };

    const getRes = await worker.fetch(
      new Request(`https://mcpx.security.cab/authorize/device?user_code=${encodeURIComponent(start.user_code)}`, {
        headers: { "Cf-Access-Jwt-Assertion": jwt },
      }),
      env,
    );
    expect(getRes.status).toBe(200);
    expect(getRes.headers.get("content-security-policy")).toBe(CONSENT_SECURITY_HEADERS["content-security-policy"]);
    const html = await getRes.text();
    expect(html).toContain("mac-&lt;b&gt;pro&lt;/b&gt;");
    expect(html).not.toContain("mac-<b>pro</b>");
    expect(html).toContain('name="expected_capabilities"');
    expect(html).toContain('name="auto_pools"');
    const nonce = extractNonce(html);

    // Invalid override on POST /authorize/device returns 400 and keeps DeviceRecord pending
    const badPostRes = await worker.fetch(
      new Request("https://mcpx.security.cab/authorize/device", {
        method: "POST",
        headers: {
          "Cf-Access-Jwt-Assertion": jwt,
          "content-type": "application/x-www-form-urlencoded",
        },
        body: new URLSearchParams({
          nonce,
          decision: "approve",
          scope: "not:a:real:scope",
        }).toString(),
      }),
      env,
    );
    expect(badPostRes.status).toBe(400);

    // Reload /authorize/device for fresh nonce since single-use nonce was consumed
    const getRes2 = await worker.fetch(
      new Request(`https://mcpx.security.cab/authorize/device?user_code=${encodeURIComponent(start.user_code)}`, {
        headers: { "Cf-Access-Jwt-Assertion": jwt },
      }),
      env,
    );
    expect(getRes2.status).toBe(200);
    const nonce2 = extractNonce(await getRes2.text());

    const postRes = await worker.fetch(
      new Request("https://mcpx.security.cab/authorize/device", {
        method: "POST",
        headers: {
          "Cf-Access-Jwt-Assertion": jwt,
          "content-type": "application/x-www-form-urlencoded",
        },
        body: new URLSearchParams({
          nonce: nonce2,
          decision: "approve",
          scope: "hosts:read hosts:exec",
          ttl_seconds: "5400",
          expected_capabilities: "shell, docker",
          disallow_extra_capabilities: "true",
          auto_pools: "laptops, mac-arm64",
        }).toString(),
      }),
      env,
    );
    expect(postRes.status).toBe(200);

    const exchangeRes = await worker.fetch(
      new Request("https://mcpx.security.cab/token", {
        method: "POST",
        headers: { "content-type": "application/x-www-form-urlencoded" },
        body: new URLSearchParams({
          grant_type: DEVICE_GRANT_TYPE,
          device_code: start.device_code,
        }).toString(),
      }),
      env,
    );
    expect(exchangeRes.status).toBe(200);
    const payload = (await exchangeRes.json()) as Record<string, unknown>;
    expect(payload.scope).toBe("hosts:read hosts:exec");
    expect(payload.expires_in).toBe(5400);
    expect(payload.hostname).toBe("mac-<b>pro</b>");
    expect(payload.expected_capabilities).toEqual(["shell", "docker"]);
    expect(payload.disallow_extra_capabilities).toBe(true);
    expect(payload.auto_pools).toEqual(["laptops", "mac-arm64"]);
  });

  it("W-2: rejects trailing and delimiting CRLF in host enrollment metadata before trimming/splitting [oracle: oauth.ts validateHostEnrollmentMetadata + validateHostStringList]", async () => {
    stubJwksFetch();
    const jwt = await accessJwt();
    const { challenge } = await pkcePair();

    // Direct validator checks
    expect(validateHostEnrollmentMetadata({ hostname: "host\r\n" }).ok).toBe(false);
    expect(validateHostEnrollmentMetadata({ hostname: "\nhost" }).ok).toBe(false);
    expect(validateHostEnrollmentMetadata({ allow_as_host: "true\r\n" }).ok).toBe(false);
    expect(validateHostStringList("gpu\r\ndocker", "expected_capabilities", 32).ok).toBe(false);
    expect(validateHostStringList("gpu\ndocker", "expected_capabilities", 32).ok).toBe(false);
    expect(validateHostStringList(["gpu\r\n"], "expected_capabilities", 32).ok).toBe(false);
    expect(validateHostStringList(["pool-a\r\n"], "auto_pools", 16).ok).toBe(false);
    // Space and comma separation still works without control chars
    expect(validateHostStringList("gpu, docker", "expected_capabilities", 32)).toEqual({
      ok: true,
      value: ["gpu", "docker"],
      provided: true,
    });

    // End-to-end GET /authorize rejects CRLF query params with 400
    const regRes = await worker.fetch(
      new Request("https://mcpx.security.cab/register", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ redirect_uris: ["http://127.0.0.1:43125/cb"] }),
      }),
      env,
    );
    const { client_id: clientId } = (await regRes.json()) as { client_id: string };
    for (const bad of [
      { hostname: "host\r\n" },
      { expected_capabilities: "gpu\r\ndocker" },
      { auto_pools: "pool1\r\npool2" },
    ]) {
      const u = new URL("https://mcpx.security.cab/authorize");
      u.searchParams.set("client_id", clientId);
      u.searchParams.set("redirect_uri", "http://127.0.0.1:43125/cb");
      u.searchParams.set("response_type", "code");
      u.searchParams.set("code_challenge", challenge);
      u.searchParams.set("code_challenge_method", "S256");
      for (const [k, v] of Object.entries(bad)) u.searchParams.set(k, v);
      const res = await worker.fetch(new Request(u.href, { headers: { "Cf-Access-Jwt-Assertion": jwt } }), env);
      expect(res.status, JSON.stringify(bad)).toBe(400);
    }
  });

  it("M5-A defense-in-depth: approveDeviceCodeRecord, McpxBootstrapEntrypoint.approveDeviceCode, and POST /authorize/device reject float/out-of-bounds TTL and wildcard scopes [oracle: device-auth.ts + oauth.ts MIN..MAX_ACCESS_TOKEN_TTL_S]", async () => {
    stubJwksFetch();
    const jwt = await accessJwt();

    const startRes = await worker.fetch(
      new Request("https://mcpx.security.cab/oauth/device_authorization", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          seat: "strict-check-host",
          scope: "hosts:read",
          capabilities: ["host.*"],
        }),
      }),
      env,
    );
    expect(startRes.status).toBe(200);
    const start = (await startRes.json()) as { device_code: string; user_code: string };
    const entrypoint = new McpxBootstrapEntrypoint({} as ExecutionContext, env);

    // Reject float, 0, negative, NaN, Infinity, > MAX_ACCESS_TOKEN_TTL_S, and non-number TTL on both RPC & direct helper
    const badTtls: unknown[] = [60.5, 0, -1, Number.NaN, Number.POSITIVE_INFINITY, MAX_ACCESS_TOKEN_TTL_S + 1, "3600"];
    for (const badTtl of badTtls) {
      const rpcRes = await entrypoint.approveDeviceCode({
        user_code: start.user_code,
        approved_by: "pm:owner",
        ttl_seconds: badTtl,
      });
      expect(rpcRes, `rpc ttl=${String(badTtl)}`).toEqual({ ok: false, status: 400, error: "invalid_request" });

      const directRes = await approveDeviceCodeRecord(
        {
          user_code: start.user_code,
          approved_by: "pm:owner",
          ttl_seconds: badTtl as number,
        },
        env,
      );
      expect(directRes, `direct ttl=${String(badTtl)}`).toEqual({ ok: false, status: 400, error: "invalid_request" });
    }

    // Reject wildcard scopes ("*", "tenant:*", "fleet:*", "mcpx *") and CRLF scope on both RPC & direct helper
    const badScopes = ["*", "tenant:*", "fleet:*", "mcpx *", "hosts:read\r\n", ""];
    for (const badScope of badScopes) {
      const rpcRes = await entrypoint.approveDeviceCode({
        user_code: start.user_code,
        approved_by: "pm:owner",
        scope: badScope,
      });
      expect(rpcRes, `rpc scope=${JSON.stringify(badScope)}`).toEqual({
        ok: false,
        status: 400,
        error: "invalid_scope",
      });

      const directRes = await approveDeviceCodeRecord(
        {
          user_code: start.user_code,
          approved_by: "pm:owner",
          scope: badScope,
        },
        env,
      );
      expect(directRes, `direct scope=${JSON.stringify(badScope)}`).toEqual({
        ok: false,
        status: 400,
        error: "invalid_scope",
      });
    }

    // Also verify POST /authorize/device rejects float/over-max TTL and wildcard scopes with 400
    const badFormOverrides: Array<Record<string, string>> = [
      { ttl_seconds: "60.5" },
      { ttl_seconds: String(MAX_ACCESS_TOKEN_TTL_S + 1) },
      { ttl_seconds: "0" },
      { scope: "*" },
      { scope: "tenant:*" },
      { scope: "mcpx *" },
    ];
    for (const formOverrides of badFormOverrides) {
      const getPage = await worker.fetch(
        new Request(`https://mcpx.security.cab/authorize/device?user_code=${encodeURIComponent(start.user_code)}`, {
          headers: { "Cf-Access-Jwt-Assertion": jwt },
        }),
        env,
      );
      expect(getPage.status).toBe(200);
      const nonce = extractNonce(await getPage.text());
      const postRes = await worker.fetch(
        new Request("https://mcpx.security.cab/authorize/device", {
          method: "POST",
          headers: {
            "Cf-Access-Jwt-Assertion": jwt,
            "content-type": "application/x-www-form-urlencoded",
          },
          body: new URLSearchParams({
            nonce,
            decision: "approve",
            ...formOverrides,
          }).toString(),
        }),
        env,
      );
      expect(postRes.status, JSON.stringify(formOverrides)).toBe(400);
    }

    // DeviceRecord must remain pending after all rejected attempts, and valid boundary TTL succeeds
    const validRes = await entrypoint.approveDeviceCode({
      user_code: start.user_code,
      approved_by: "pm:owner",
      ttl_seconds: MAX_ACCESS_TOKEN_TTL_S,
      scope: "hosts:read",
    });
    expect(validRes.ok).toBe(true);
  });
});
