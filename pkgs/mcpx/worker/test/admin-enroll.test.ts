import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import worker, { type Env } from "../src/index";
import { base64urlEncode, sha256Hex, type AgentRecord, type EnrollmentAuditRecord } from "../src/oauth";
import { adminEnrollEndpoint } from "../src/admin-enroll";
import { MemoryKV } from "./memory-kv";

const TEAM_DOMAIN = "team.example.com";
const AUD = "authorize-app-aud";
const OWNER = "drewrypope@gmail.com";
const MACHINE_BEARER = "machine-bearer-admin-test";
const DOOR_TOKEN = "secrets-door-test-token";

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
  jwks = { keys: [{ ...publicJwk, kid: "adm-key-1", alg: "RS256", use: "sig" }] };
});

beforeEach(() => {
  kv = new MemoryKV();
  env = {
    BRIDGE_BASE: "https://mcpx-link.security.cab",
    ACCESS_CLIENT_ID: "bridge-id.access",
    ACCESS_CLIENT_SECRET: "bridge-secret",
    MACHINE_BEARER,
    FLEET_SECRETS_DOOR_TOKEN: DOOR_TOKEN,
    FLEET_HOSTED_BASE: "https://fleet-hosted.developing-today.workers.dev",
    ACCESS_AUD: AUD,
    ACCESS_TEAM_DOMAIN: TEAM_DOMAIN,
    OAUTH_KV: kv as unknown as KVNamespace,
  };
});

afterEach(() => {
  vi.unstubAllGlobals();
});

async function accessJwt(): Promise<string> {
  const header = { alg: "RS256", typ: "JWT", kid: "adm-key-1" };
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

describe("POST /admin/enroll (#35123)", () => {
  it("mints via MACHINE_BEARER, delivers via Secrets Door, omits raw tokens, audits, and works on /mcp + /revoke (oracle: #35123)", async () => {
    const captured: { url: string; auth: string; payload?: Record<string, unknown> } = { url: "", auth: "" };

    const fetchStub = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input instanceof URL ? input.href : input);
      if (url.endsWith("/v1/secrets/sync")) {
        captured.url = url;
        captured.auth = new Headers(init?.headers).get("authorization") ?? "";
        captured.payload = JSON.parse(String(init?.body)) as Record<string, unknown>;
        return new Response(JSON.stringify({ ok: true }), { status: 200 });
      }
      if (url.startsWith("https://mcpx-link.security.cab/")) {
        return new Response("event: message\ndata: {}\n\n", {
          status: 200,
          headers: { "content-type": "text/event-stream", "mcp-session-id": "s-adm-1" },
        });
      }
      throw new Error(`unexpected fetch: ${url}`);
    });
    vi.stubGlobal("fetch", fetchStub);

    const res = await worker.fetch(
      new Request("https://mcpx.security.cab/admin/enroll", {
        method: "POST",
        headers: {
          authorization: `Bearer ${MACHINE_BEARER}`,
          "content-type": "application/json",
        },
        body: JSON.stringify({
          seat: "pilot-32334-disposable-seat",
          scope: "mcpx fleet:read fleet:queue fleet:test",
          repos: ["developing-today/code"],
          capabilities: ["fleet.issues.read", "fleet.queue.enqueue"],
          ttl_seconds: 3600,
        }),
      }),
      env,
    );

    expect(res.status).toBe(201);
    expect(res.headers.get("cache-control")).toBe("no-store");
    const body = (await res.json()) as Record<string, unknown>;
    expect(body.ok).toBe(true);
    expect(body.method).toBe("admin-programmatic");
    expect(body.authorized_by).toBe("admin:machine_bearer");
    expect(body.access_token).toBeUndefined();
    expect(body.refresh_token).toBeUndefined();
    expect(String(body.secret_name)).toContain("mcpx.enrollment.pilot-32334-disposable-seat.");

    expect(captured.url).toBe("https://fleet-hosted.developing-today.workers.dev/v1/secrets/sync");
    expect(captured.auth).toBe(`Bearer ${DOOR_TOKEN}`);
    const payload = captured.payload!;
    expect(Object.keys(payload)).toEqual(["entries"]);
    expect(Array.isArray(payload.entries)).toBe(true);
    const entries = payload.entries as Array<Record<string, unknown>>;
    expect(entries).toHaveLength(1);
    expect(Object.keys(entries[0]).sort()).toEqual(["name", "value"]);
    expect(entries[0].name).toBe(body.secret_name);
    expect(typeof entries[0].value).toBe("string");
    const grant = JSON.parse(String(entries[0].value)) as Record<string, unknown>;
    expect(typeof grant.access_token).toBe("string");
    expect(typeof grant.refresh_token).toBe("string");

    const agentId = body.agent_id as string;
    const agent = (await kv.get(`agent:${agentId}`, "json")) as AgentRecord | null;
    expect(agent?.enrollment_method).toBe("admin-programmatic");

    const audit = (await kv.get(`enroll_audit:${agentId}`, "json")) as EnrollmentAuditRecord | null;
    expect(audit?.method).toBe("admin-programmatic");
    expect(audit?.authorized_by).toBe("admin:machine_bearer");
    expect(audit?.secret_name).toBe(body.secret_name);

    // Delivered token works on /mcp and is revocable via RFC 7009 /revoke.
    const accessToken = grant.access_token as string;
    const mcpOk = await worker.fetch(
      new Request("https://mcpx.security.cab/mcp", {
        method: "GET",
        headers: { authorization: `Bearer ${accessToken}` },
      }),
      env,
    );
    expect(mcpOk.status).toBe(200);

    const revRes = await worker.fetch(
      new Request("https://mcpx.security.cab/revoke", {
        method: "POST",
        headers: { "content-type": "application/x-www-form-urlencoded" },
        body: new URLSearchParams({ token: accessToken }).toString(),
      }),
      env,
    );
    expect(revRes.status).toBe(200);

    const mcpDenied = await worker.fetch(
      new Request("https://mcpx.security.cab/mcp", {
        method: "GET",
        headers: { authorization: `Bearer ${accessToken}` },
      }),
      env,
    );
    expect(mcpDenied.status).toBe(401);
  });

  it("accepts owner Access JWT auth and records access:<email> (oracle: #35123)", async () => {
    const jwt = await accessJwt();
    const fetchMock = vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input);
      if (url.startsWith(`https://${TEAM_DOMAIN}/`)) {
        return new Response(JSON.stringify(jwks), { headers: { "content-type": "application/json" } });
      }
      if (url.endsWith("/v1/secrets/sync")) {
        return new Response(JSON.stringify({ ok: true }), { status: 200 });
      }
      throw new Error(`unexpected fetch: ${url}`);
    });
    vi.stubGlobal("fetch", fetchMock);

    const res = await adminEnrollEndpoint(
      new Request("https://mcpx.security.cab/admin/enroll", {
        method: "POST",
        headers: { "Cf-Access-Jwt-Assertion": jwt, "content-type": "application/json" },
        body: JSON.stringify({
          seat: "owner-api-seat",
          scope: "fleet:read",
          repos: ["developing-today/code"],
          ttl_seconds: 900,
        }),
      }),
      env,
      fetchMock as typeof fetch,
    );
    expect(res.status).toBe(201);
    const body = (await res.json()) as Record<string, unknown>;
    expect(body.authorized_by).toBe(`access:${OWNER}`);
    expect(body.access_token).toBeUndefined();
  });

  it("fails closed on bad auth, missing TTL, wildcard repo, ungranted scope, and Secrets Door 502/503 (oracle: fail-closed #35123)", async () => {
    // Wrong bearer -> 401
    const badAuth = await adminEnrollEndpoint(
      new Request("https://mcpx.security.cab/admin/enroll", {
        method: "POST",
        headers: { authorization: "Bearer wrong", "content-type": "application/json" },
        body: JSON.stringify({ seat: "s", scope: "fleet:read", repos: ["developing-today/code"], ttl_seconds: 600 }),
      }),
      env,
    );
    expect(badAuth.status).toBe(401);

    // Wildcard repo -> 400
    const wildRepo = await adminEnrollEndpoint(
      new Request("https://mcpx.security.cab/admin/enroll", {
        method: "POST",
        headers: { authorization: `Bearer ${MACHINE_BEARER}`, "content-type": "application/json" },
        body: JSON.stringify({ seat: "s", scope: "fleet:read", repos: ["developing-today/*"], ttl_seconds: 600 }),
      }),
      env,
    );
    expect(wildRepo.status).toBe(400);

    // Missing TTL -> 400
    const noTtl = await adminEnrollEndpoint(
      new Request("https://mcpx.security.cab/admin/enroll", {
        method: "POST",
        headers: { authorization: `Bearer ${MACHINE_BEARER}`, "content-type": "application/json" },
        body: JSON.stringify({ seat: "s", scope: "fleet:read", repos: ["developing-today/code"] }),
      }),
      env,
    );
    expect(noTtl.status).toBe(400);

    // Unsupported scope -> 400
    const badScope = await adminEnrollEndpoint(
      new Request("https://mcpx.security.cab/admin/enroll", {
        method: "POST",
        headers: { authorization: `Bearer ${MACHINE_BEARER}`, "content-type": "application/json" },
        body: JSON.stringify({
          seat: "s",
          scope: "admin:all",
          repos: ["developing-today/code"],
          ttl_seconds: 600,
        }),
      }),
      env,
    );
    expect(badScope.status).toBe(400);

    // Delivery name starting with non-alphanumeric -> 400 (matches secrets-door SECRET_NAME_RE)
    const badDeliveryName = await adminEnrollEndpoint(
      new Request("https://mcpx.security.cab/admin/enroll", {
        method: "POST",
        headers: { authorization: `Bearer ${MACHINE_BEARER}`, "content-type": "application/json" },
        body: JSON.stringify({
          seat: "s",
          scope: "fleet:read",
          repos: ["developing-today/code"],
          ttl_seconds: 600,
          delivery_name: "-invalid.secret",
        }),
      }),
      env,
    );
    expect(badDeliveryName.status).toBe(400);

    // Missing Secrets Door token -> 503
    const noDoorEnv: Env = { ...env, FLEET_SECRETS_DOOR_TOKEN: "", FLEET_HOSTED_SERVICE_TOKEN: "" };
    const noDoor = await adminEnrollEndpoint(
      new Request("https://mcpx.security.cab/admin/enroll", {
        method: "POST",
        headers: { authorization: `Bearer ${MACHINE_BEARER}`, "content-type": "application/json" },
        body: JSON.stringify({ seat: "s", scope: "fleet:read", repos: ["developing-today/code"], ttl_seconds: 600 }),
      }),
      noDoorEnv,
    );
    expect(noDoor.status).toBe(503);

    // Secrets Door 502 burns minted token family and fails closed.
    const doorFail = vi.fn(async () => new Response("bad gateway", { status: 502 }));
    const failRes = await adminEnrollEndpoint(
      new Request("https://mcpx.security.cab/admin/enroll", {
        method: "POST",
        headers: { authorization: `Bearer ${MACHINE_BEARER}`, "content-type": "application/json" },
        body: JSON.stringify({
          seat: "burn-seat",
          agent_id: "agt_burn1234",
          scope: "fleet:read",
          repos: ["developing-today/code"],
          ttl_seconds: 600,
        }),
      }),
      env,
      doorFail as typeof fetch,
    );
    expect(failRes.status).toBe(502);
    const burned = (await kv.get("agent:agt_burn1234", "json")) as AgentRecord | null;
    expect(burned?.status).toBe("revoked");
    expect(await kv.get(`enroll_audit:agt_burn1234`)).toBeNull();
    // Unused import check
    expect(typeof sha256Hex).toBe("function");
  });
});
