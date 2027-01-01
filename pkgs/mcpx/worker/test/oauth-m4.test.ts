// Oracle: Milestone M4 (#32235, IC-2) contract — RFC 8707 resource binding,
// rich TokenRecord + XSS-safe consent HTML, server-side capability enforcement
// (no caller-trusted ?ns=* widening), RFC 7009 revocation + replay family burn,
// noninteractive CLI bootstrap mint/exchange, and PBT invariants over scope &
// capability intersection.
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import worker, { type Env } from "../src/index";
import {
  authorizeFilterSelector,
  capabilityCovers,
  intersectCapabilities,
  intersectScopes,
  parseScopeSet,
} from "../src/filter";
import {
  BOOTSTRAP_MAX_TTL_S,
  MAX_ACCESS_TOKEN_TTL_S,
  RESOURCE,
  SCOPES_SUPPORTED,
  authenticateAccessToken,
  base64urlEncode,
  sha256Hex,
  type AgentRecord,
  type TokenRecord,
} from "../src/oauth";
import { MemoryKV } from "./memory-kv";
import { LAUNCHPAD_CATALOG_SCOPE, LAUNCHPAD_CATALOG_TOOL } from "../src/launchpad-mcp";
import { ID_NAV_SCOPE, ID_NAV_TOOL } from "../src/id-mcp";

const TEAM_DOMAIN = "team.example.com";
const AUD = "authorize-app-aud";
const OWNER = "drewrypope@gmail.com";
const REDIRECT_URI = "https://client.example.com/callback";

function makeTestEnv(): { env: Env; kv: MemoryKV } {
  const kv = new MemoryKV();
  const env: Env = {
    BRIDGE_BASE: "https://mcpx-link.security.cab",
    ACCESS_CLIENT_ID: "bridge-id.access",
    ACCESS_CLIENT_SECRET: "bridge-secret",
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
  jwks = { keys: [{ ...publicJwk, kid: "test-key-m4", alg: "RS256", use: "sig" }] };
});

async function accessJwt(claims: Record<string, unknown> = {}): Promise<string> {
  const header = { alg: "RS256", typ: "JWT", kid: "test-key-m4" };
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
  const bridgeCalls: Array<{ url: string; body: string }> = [];
  const catalogCalls: RequestInit[] = [];
  const fetchStub = vi.fn(async (input: unknown, init?: RequestInit) => {
    const url = String(input instanceof URL ? input.href : input);
    if (url.startsWith(`https://${TEAM_DOMAIN}/`)) {
      return new Response(JSON.stringify(jwks), {
        headers: { "content-type": "application/json" },
      });
    }
    if (url === "https://id-launchpad.developing-today.workers.dev/try/player/catalog.json") {
      catalogCalls.push(init ?? {});
      return Response.json([{ id: "test-game", title: "Test Game", service: false, launch: "https://ignored.test/" }]);
    }
    if (url.startsWith("https://fleet-hosted.developing-today.workers.dev/v1/mcp/tools")) {
      return Response.json({
        ok: true,
        tools: [
          {
            name: "fleet.enrollment.status",
            scope: "fleet:read",
            description: "Fleet status fixture",
            inputSchema: { type: "object" },
          },
        ],
      });
    }
    if (url.startsWith("https://mcpx-link.security.cab/")) {
      bridgeCalls.push({ url, body: String(init?.body ?? "") });
      return new Response(
        `event: message\ndata: ${JSON.stringify({ jsonrpc: "2.0", id: 1, result: { tools: [{ name: "mcpx_namespaces" }, { name: "mcpx_call" }, { name: "mcpx_exec" }] } })}\n\n`,
        { status: 200, headers: { "content-type": "text/event-stream", "mcp-session-id": "s-m4" } },
      );
    }
    throw new Error(`unexpected fetch: ${url}`);
  });
  vi.stubGlobal("fetch", fetchStub);
  return { fetchStub, bridgeCalls, catalogCalls };
}

afterEach(() => {
  vi.unstubAllGlobals();
});

async function registerClient(env: Env, clientName = "M4 Test Client"): Promise<string> {
  const res = await worker.fetch(
    new Request("https://mcpx.security.cab/register", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({
        client_name: clientName,
        redirect_uris: [REDIRECT_URI],
        grant_types: ["authorization_code", "refresh_token"],
        response_types: ["code"],
        token_endpoint_auth_method: "none",
      }),
    }),
    env,
  );
  expect(res.status).toBe(201);
  return ((await res.json()) as { client_id: string }).client_id;
}

async function pkcePair(): Promise<{ verifier: string; challenge: string }> {
  const verifier = base64urlEncode(crypto.getRandomValues(new Uint8Array(32)));
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(verifier));
  return { verifier, challenge: base64urlEncode(new Uint8Array(digest)) };
}

function buildAuthorizeUrl(clientId: string, challenge: string, extraParams: Record<string, string> = {}): string {
  const url = new URL("https://mcpx.security.cab/authorize");
  url.searchParams.set("response_type", "code");
  url.searchParams.set("client_id", clientId);
  url.searchParams.set("redirect_uri", REDIRECT_URI);
  url.searchParams.set("code_challenge", challenge);
  url.searchParams.set("code_challenge_method", "S256");
  url.searchParams.set("state", "st-m4");
  for (const [k, v] of Object.entries(extraParams)) url.searchParams.set(k, v);
  return url.toString();
}

async function authorizeAndExchange(
  env: Env,
  extraParams: Record<string, string> = {},
  tokenExtra: Record<string, string> = {},
  clientName = "M4 Test Client",
  decisionExtra: Record<string, string> = {},
) {
  const clientId = await registerClient(env, clientName);
  const { verifier, challenge } = await pkcePair();
  const jwt = await accessJwt();

  const page = await worker.fetch(
    new Request(buildAuthorizeUrl(clientId, challenge, extraParams), {
      headers: { "cf-access-jwt-assertion": jwt },
    }),
    env,
  );
  expect(page.status).toBe(200);
  const html = await page.text();
  const nonce = /name="nonce" value="([^"]+)"/.exec(html)?.[1];
  expect(nonce).toBeTruthy();

  const decision = await worker.fetch(
    new Request("https://mcpx.security.cab/authorize", {
      method: "POST",
      headers: {
        "cf-access-jwt-assertion": jwt,
        "content-type": "application/x-www-form-urlencoded",
      },
      body: new URLSearchParams({ nonce: nonce!, decision: "approve", ...decisionExtra }).toString(),
    }),
    env,
  );
  expect(decision.status).toBe(302);
  const code = new URL(decision.headers.get("location")!).searchParams.get("code")!;

  const tokenRes = await worker.fetch(
    new Request("https://mcpx.security.cab/token", {
      method: "POST",
      headers: { "content-type": "application/x-www-form-urlencoded" },
      body: new URLSearchParams({
        grant_type: "authorization_code",
        code,
        client_id: clientId,
        redirect_uri: REDIRECT_URI,
        code_verifier: verifier,
        ...tokenExtra,
      }).toString(),
    }),
    env,
  );
  return { clientId, verifier, code, html, page, tokenRes };
}

function mcpPost(path: string, bearer: string, body: unknown = { jsonrpc: "2.0", id: 1, method: "tools/list" }) {
  return new Request(`https://mcpx.security.cab${path}`, {
    method: "POST",
    headers: {
      authorization: `Bearer ${bearer}`,
      "content-type": "application/json",
    },
    body: JSON.stringify(body),
  });
}

// ---------------------------------------------------------------------------
// F18: RFC 8707 resource / audience binding
describe("F18: RFC 8707 resource/audience binding", () => {
  it("oracle(IC-2 discovery): advertises scopes_supported, revocation_endpoint, and resource", async () => {
    const { env } = makeTestEnv();
    stubFetch();
    const pr = (await (
      await worker.fetch(new Request("https://mcpx.security.cab/.well-known/oauth-protected-resource"), env)
    ).json()) as Record<string, unknown>;
    expect(pr.resource).toBe(RESOURCE);
    expect(pr.scopes_supported).toEqual([...SCOPES_SUPPORTED]);

    const asMeta = (await (
      await worker.fetch(new Request("https://mcpx.security.cab/.well-known/oauth-authorization-server"), env)
    ).json()) as Record<string, unknown>;
    expect(asMeta.revocation_endpoint).toBe("https://mcpx.security.cab/revoke");
    expect(asMeta.resource).toBe(RESOURCE);
    expect(asMeta.scopes_supported).toEqual([...SCOPES_SUPPORTED]);
  });

  it("oracle(RFC 8707): rejects unknown/malformed resource on /authorize with 400 invalid_target", async () => {
    const { env } = makeTestEnv();
    stubFetch();
    const clientId = await registerClient(env);
    const { challenge } = await pkcePair();
    const jwt = await accessJwt();

    for (const badResource of [
      "https://evil.example.com/mcp",
      "https://mcpx.security.cab/other",
      "http://mcpx.security.cab/mcp",
      "https://mcpx.security.cab/mcp?foo=bar",
      "https://mcpx.security.cab/mcp#frag",
    ]) {
      const res = await worker.fetch(
        new Request(buildAuthorizeUrl(clientId, challenge, { resource: badResource }), {
          headers: { "cf-access-jwt-assertion": jwt },
        }),
        env,
      );
      expect(res.status).toBe(400);
      expect(await res.text()).toContain("invalid_target");
    }
  });

  it("oracle(RFC 8707): rejects unknown resource on /token (authorization_code and refresh_token)", async () => {
    const { env } = makeTestEnv();
    stubFetch();
    const { tokenRes } = await authorizeAndExchange(
      env,
      { resource: RESOURCE },
      { resource: "https://other.example/mcp" },
    );
    expect(tokenRes.status).toBe(400);
    expect(((await tokenRes.json()) as { error: string }).error).toBe("invalid_target");

    const good = await authorizeAndExchange(env, { resource: RESOURCE }, { resource: RESOURCE });
    expect(good.tokenRes.status).toBe(200);
    const tokens = (await good.tokenRes.json()) as { refresh_token: string };

    const badRefresh = await worker.fetch(
      new Request("https://mcpx.security.cab/token", {
        method: "POST",
        headers: { "content-type": "application/x-www-form-urlencoded" },
        body: new URLSearchParams({
          grant_type: "refresh_token",
          refresh_token: tokens.refresh_token,
          client_id: good.clientId,
          resource: "https://other.example/mcp",
        }).toString(),
      }),
      env,
    );
    expect(badRefresh.status).toBe(400);
    expect(((await badRefresh.json()) as { error: string }).error).toBe("invalid_target");
  });

  it("oracle(RFC 8707): fails closed with 403 invalid_target if stored access token has wrong audience", async () => {
    const { env, kv } = makeTestEnv();
    stubFetch();
    const raw = "wrong-aud-token-value";
    const record: TokenRecord = {
      client_id: "c1",
      agent_id: "agt_wrongaud",
      seat: "test-seat",
      resource: "https://other.example/mcp",
      scope: "mcpx",
      repos: [],
      installations: [],
      capabilities: [],
      family_id: "fam_wrongaud",
      issued_at: Math.floor(Date.now() / 1000),
      expires_at: Math.floor(Date.now() / 1000) + 3600,
    };
    await kv.put(`at:${await sha256Hex(raw)}`, JSON.stringify(record));
    const res = await worker.fetch(mcpPost("/mcp", raw), env);
    expect(res.status).toBe(403);
    expect(((await res.json()) as { error: string }).error).toBe("invalid_target");
  });
});

// ---------------------------------------------------------------------------
// F19: Rich TokenRecord, agent identity & consent HTML
describe("F19: rich TokenRecord, agent identity & consent HTML", () => {
  it("oracle(IC-2 consent): displays seat, agent_id/new identity, repos, installations, caps, resource, scope, TTL + security headers", async () => {
    const { env, kv } = makeTestEnv();
    stubFetch();
    const { html, page, tokenRes } = await authorizeAndExchange(env, {
      seat: "chatgpt-sandbox-01",
      scope: "mcpx fleet:read fleet:queue",
      repos: "developing-today/code,developing-today/fleet",
      installations: "5612056,5454422",
      capabilities: "ns:codedb,fleet.repo.*",
      ttl_seconds: "1800",
    });

    expect(page.headers.get("content-security-policy")).toContain("default-src 'none'");
    expect(page.headers.get("x-content-type-options")).toBe("nosniff");
    expect(page.headers.get("cache-control")).toBe("no-store");
    expect(html).toContain("chatgpt-sandbox-01");
    expect(html).toContain("new agent identity");
    expect(html).toContain("developing-today/code, developing-today/fleet");
    expect(html).toContain("5612056, 5454422");
    expect(html).toContain("ns:codedb, fleet.repo.*");
    expect(html).toContain("mcpx fleet:read fleet:queue");
    expect(html).toContain(RESOURCE);
    expect(html).toContain("1800 seconds (30 minutes)");

    expect(tokenRes.status).toBe(200);
    const issued = (await tokenRes.json()) as Record<string, unknown>;
    expect(issued.expires_in).toBe(1800);
    expect(issued.resource).toBe(RESOURCE);
    expect(issued.seat).toBe("chatgpt-sandbox-01");
    expect(String(issued.agent_id)).toMatch(/^agt_[0-9a-f]{24}$/);

    const storedAt = (await kv.get(`at:${await sha256Hex(String(issued.access_token))}`, "json")) as TokenRecord;
    expect(storedAt.seat).toBe("chatgpt-sandbox-01");
    expect(storedAt.repos).toEqual(["developing-today/code", "developing-today/fleet"]);
    expect(storedAt.installations).toEqual(["5612056", "5454422"]);
    expect(storedAt.capabilities).toEqual(["ns:codedb", "fleet.repo.*"]);
    expect(storedAt.family_id).toMatch(/^fam_/);

    const agent = (await kv.get(`agent:${String(issued.agent_id)}`, "json")) as AgentRecord;
    expect(agent.status).toBe("active");
    expect(agent.family_id).toBe(storedAt.family_id);
  });

  it("oracle(XSS escaping): escapes <script> and <img> payloads in seat and client_name", async () => {
    const { env } = makeTestEnv();
    stubFetch();
    const xssSeat = `<script>alert("xss")</script>`;
    const xssClient = `<img src=x onerror='alert(2)'>`;
    const { html } = await authorizeAndExchange(env, { seat: xssSeat }, {}, xssClient);
    expect(html).not.toContain("<script>");
    expect(html).not.toContain("<img ");
    expect(html).toContain("&lt;script&gt;alert(&quot;xss&quot;)&lt;/script&gt;");
    expect(html).toContain("&lt;img src=x onerror=&#39;alert(2)&#39;&gt;");
  });

  it("oracle(input bounds): rejects wildcard repos/caps, unsupported scopes, invalid ttl, and caps excessive ttl", async () => {
    const { env } = makeTestEnv();
    stubFetch();
    const clientId = await registerClient(env);
    const { challenge } = await pkcePair();
    const jwt = await accessJwt();

    const badCases: Array<Record<string, string>> = [
      { repos: "developing-today/*" },
      { repos: "*/*" },
      { repos: "../escape" },
      { capabilities: "*" },
      { capabilities: "ns:*" },
      { scope: "mcpx admin" },
      { scope: "fleet:*" },
      { ttl_seconds: "0" },
      { ttl_seconds: "-10" },
      { ttl_seconds: "not-a-number" },
      { agent_id: "bad-id" },
    ];
    for (const bad of badCases) {
      const res = await worker.fetch(
        new Request(buildAuthorizeUrl(clientId, challenge, bad), {
          headers: { "cf-access-jwt-assertion": jwt },
        }),
        env,
      );
      expect(res.status).toBe(400);
    }

    const capped = await authorizeAndExchange(env, { ttl_seconds: "999999" });
    expect(capped.tokenRes.status).toBe(200);
    const body = (await capped.tokenRes.json()) as { expires_in: number };
    expect(body.expires_in).toBe(MAX_ACCESS_TOKEN_TTL_S);
  });
});

// ---------------------------------------------------------------------------
// F20: Server-side capability enforcement (no caller-trusted ?ns=* widening)
describe("F20: server-side capability enforcement", () => {
  it("oracle(least privilege): legacy scope=mcpx token allows conservative /mcp, refuses ?ns=* and ?ns=codedb with 403", async () => {
    const { env } = makeTestEnv();
    const { bridgeCalls } = stubFetch();
    const { tokenRes } = await authorizeAndExchange(env, { scope: "mcpx" });
    const { access_token } = (await tokenRes.json()) as { access_token: string };

    const okRes = await worker.fetch(mcpPost("/mcp", access_token), env);
    expect(okRes.status).toBe(200);
    expect(bridgeCalls).toHaveLength(1);

    const starRes = await worker.fetch(mcpPost("/mcp?ns=*", access_token), env);
    expect(starRes.status).toBe(403);
    expect(((await starRes.json()) as { error: string }).error).toBe("insufficient_scope");
    expect(bridgeCalls).toHaveLength(1); // never hit upstream bridge

    const nsRes = await worker.fetch(mcpPost("/mcp?ns=codedb", access_token), env);
    expect(nsRes.status).toBe(403);
    expect(bridgeCalls).toHaveLength(1);
  });

  it("oracle(namespace containment): scoped token passes allowed subset and refuses escalation with 403", async () => {
    const { env } = makeTestEnv();
    const { bridgeCalls } = stubFetch();
    const { tokenRes } = await authorizeAndExchange(env, {
      scope: "mcpx",
      capabilities: "ns:codedb,ns:docs",
    });
    const { access_token } = (await tokenRes.json()) as { access_token: string };

    const allowed = await worker.fetch(mcpPost("/mcp?ns=codedb", access_token), env);
    expect(allowed.status).toBe(200);
    expect(bridgeCalls).toHaveLength(1);

    const escalate = await worker.fetch(mcpPost("/mcp?ns=codedb,secret", access_token), env);
    expect(escalate.status).toBe(403);
    expect(((await escalate.json()) as { error: string }).error).toBe("insufficient_scope");
    expect(bridgeCalls).toHaveLength(1);

    const star = await worker.fetch(mcpPost("/mcp?ns=*", access_token), env);
    expect(star.status).toBe(403);
    expect(bridgeCalls).toHaveLength(1);
  });

  it("oracle(scope separation): fleet:read-only token cannot proxy to laptop bridge /mcp", async () => {
    const { env } = makeTestEnv();
    const { bridgeCalls } = stubFetch();
    const { tokenRes } = await authorizeAndExchange(env, {
      scope: "fleet:read",
      repos: "developing-today/code",
      capabilities: "fleet.repo.pulls.list",
    });
    const { access_token } = (await tokenRes.json()) as { access_token: string };
    // M6 (#32235, F28): fleet-only tools/list routes to fleet-hosted (503 when unconfigured),
    // never falling through to the laptop bridge.
    const listRes = await worker.fetch(mcpPost("/mcp", access_token), env);
    expect(listRes.status).toBe(503);
    const listBody = (await listRes.json()) as { error?: { data?: { error?: string } } };
    expect(listBody.error?.data?.error).toBe("fleet_hosted_unconfigured");

    // Explicit bridge selector or non-fleet tool call stays refused with 403.
    const nsRes = await worker.fetch(mcpPost("/mcp?ns=codedb", access_token), env);
    expect(nsRes.status).toBe(403);
    const toolRes = await worker.fetch(
      mcpPost("/mcp", access_token, {
        jsonrpc: "2.0",
        id: 2,
        method: "tools/call",
        params: { name: "mcpx_namespaces", arguments: {} },
      }),
      env,
    );
    expect(toolRes.status).toBe(403);
    expect(bridgeCalls).toHaveLength(0);
  });

  it("oracle(MACHINE_BEARER restriction): yields legacy bridge record with no fleet scopes/repos; empty env fails closed", async () => {
    const { env } = makeTestEnv();
    const ok = await authenticateAccessToken(
      new Request(RESOURCE, { headers: { authorization: `Bearer ${env.MACHINE_BEARER}` } }),
      env,
    );
    expect(ok.ok).toBe(true);
    if (ok.ok) {
      expect(ok.source).toBe("machine_bearer");
      expect(ok.token.scope).toBe("mcpx");
      expect(ok.token.repos).toEqual([]);
      expect(ok.token.installations).toEqual([]);
    }

    const emptyEnv = { ...env, MACHINE_BEARER: "" };
    const denied = await authenticateAccessToken(
      new Request(RESOURCE, { headers: { authorization: "Bearer " } }),
      emptyEnv,
    );
    expect(denied.ok).toBe(false);
    if (!denied.ok) expect(denied.status).toBe(401);
  });

  it("oracle(regression): rejects duplicate/conflicting ?ns= query params (including ?ns=foo&ns=*) with 403", async () => {
    const { env } = makeTestEnv();
    const { bridgeCalls } = stubFetch();
    const { tokenRes } = await authorizeAndExchange(env, {
      scope: "mcpx",
      capabilities: "ns:foo,mcpx:bridge:*",
    });
    const { access_token } = (await tokenRes.json()) as { access_token: string };

    for (const path of [
      "/mcp?ns=foo&ns=*",
      "/mcp?ns=*&ns=foo",
      "/mcp?ns=foo&ns=foo",
      "/mcp?ns=foo&ns=bar",
      "/mcp?ns=foo&NS=*",
      "/mcp?NS=foo&ns=*",
    ]) {
      const res = await worker.fetch(mcpPost(path, access_token), env);
      expect(res.status, path).toBe(403);
      expect(((await res.json()) as { error: string }).error).toBe("insufficient_scope");
    }
    expect(bridgeCalls).toHaveLength(0);

    // Authorized ?NS=* strips uppercase NS before forwarding upstream.
    const authStar = await worker.fetch(mcpPost("/mcp?NS=*", access_token), env);
    expect(authStar.status).toBe(200);
    expect(bridgeCalls).toHaveLength(1);
    expect(new URL(bridgeCalls[0].url).search).toBe("");

    // Unauthorized ?NS=* is rejected with 403 and never forwarded upstream.
    const scoped = await authorizeAndExchange(env, {
      scope: "mcpx",
      capabilities: "ns:foo",
    });
    const { access_token: scopedToken } = (await scoped.tokenRes.json()) as { access_token: string };
    const unauthStar = await worker.fetch(mcpPost("/mcp?NS=*", scopedToken), env);
    expect(unauthStar.status).toBe(403);
    expect(((await unauthStar.json()) as { error: string }).error).toBe("insufficient_scope");
    expect(bridgeCalls).toHaveLength(1);
  });

  it("oracle(RFC 6750): accepts case-insensitive Bearer authorization scheme in authenticateAccessToken", async () => {
    const { env } = makeTestEnv();
    const { bridgeCalls } = stubFetch();
    const { tokenRes } = await authorizeAndExchange(env, {
      scope: "mcpx",
      capabilities: "ns:codedb",
    });
    const { access_token } = (await tokenRes.json()) as { access_token: string };

    for (const scheme of ["bearer", "BEARER", "BeArEr"]) {
      const req = new Request("https://mcpx.security.cab/mcp?ns=codedb", {
        method: "POST",
        headers: {
          authorization: `${scheme} ${access_token}`,
          "content-type": "application/json",
        },
        body: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/list" }),
      });
      const res = await worker.fetch(req, env);
      expect(res.status, scheme).toBe(200);
    }
    expect(bridgeCalls).toHaveLength(3);

    const malformed = await authenticateAccessToken(
      new Request(RESOURCE, { headers: { authorization: "Basic abc123" } }),
      env,
    );
    expect(malformed.ok).toBe(false);
    if (!malformed.ok) expect(malformed.status).toBe(401);

    const blankBearer = await authenticateAccessToken(
      new Request(RESOURCE, { headers: { authorization: "bearer    " } }),
      env,
    );
    expect(blankBearer.ok).toBe(false);
    if (!blankBearer.ok) expect(blankBearer.status).toBe(401);
  });

  it("oracle(fail-closed): rejects expired tokens and revoked agents with 401", async () => {
    const { env, kv } = makeTestEnv();
    stubFetch();
    const expired = "expired-at-token";
    await kv.put(
      `at:${await sha256Hex(expired)}`,
      JSON.stringify({
        client_id: "c1",
        agent_id: "agt_expired1",
        seat: "s",
        resource: RESOURCE,
        scope: "mcpx",
        repos: [],
        installations: [],
        capabilities: [],
        family_id: "fam_expired1",
        issued_at: 1,
        expires_at: 100,
      } satisfies TokenRecord),
    );
    const expRes = await worker.fetch(mcpPost("/mcp", expired), env);
    expect(expRes.status).toBe(401);

    const { tokenRes } = await authorizeAndExchange(env, { scope: "mcpx" });
    const issued = (await tokenRes.json()) as { access_token: string; agent_id: string };
    const agent = (await kv.get(`agent:${issued.agent_id}`, "json")) as AgentRecord;
    agent.status = "revoked";
    await kv.put(`agent:${issued.agent_id}`, JSON.stringify(agent));
    const revRes = await worker.fetch(mcpPost("/mcp", issued.access_token), env);
    expect(revRes.status).toBe(401);
  });
});

// ---------------------------------------------------------------------------
// F21: RFC 7009 POST /revoke, POST /logout & replay family burn
describe("F21: revocation, logout & replay family burn", () => {
  it("oracle(RFC 7009): revoking access token invalidates AT, RT, and agent; unknown token returns 200", async () => {
    const { env, kv } = makeTestEnv();
    stubFetch();
    const { clientId, tokenRes } = await authorizeAndExchange(env, { scope: "mcpx" });
    const { access_token, refresh_token, agent_id } = (await tokenRes.json()) as {
      access_token: string;
      refresh_token: string;
      agent_id: string;
    };

    const revRes = await worker.fetch(
      new Request("https://mcpx.security.cab/revoke", {
        method: "POST",
        headers: { "content-type": "application/x-www-form-urlencoded" },
        body: new URLSearchParams({ token: access_token, token_type_hint: "access_token" }).toString(),
      }),
      env,
    );
    expect(revRes.status).toBe(200);

    expect((await worker.fetch(mcpPost("/mcp", access_token), env)).status).toBe(401);
    const rtRes = await worker.fetch(
      new Request("https://mcpx.security.cab/token", {
        method: "POST",
        headers: { "content-type": "application/x-www-form-urlencoded" },
        body: new URLSearchParams({
          grant_type: "refresh_token",
          refresh_token,
          client_id: clientId,
        }).toString(),
      }),
      env,
    );
    expect(rtRes.status).toBe(400);
    expect(((await rtRes.json()) as { error: string }).error).toBe("invalid_grant");

    const agent = (await kv.get(`agent:${agent_id}`, "json")) as AgentRecord;
    expect(agent.status).toBe("revoked");

    // Unknown token still returns 200 (never leaks token validity).
    const unknown = await worker.fetch(
      new Request("https://mcpx.security.cab/revoke", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ token: "never-existed-token" }),
      }),
      env,
    );
    expect(unknown.status).toBe(200);

    // Token in query string is refused.
    const qs = await worker.fetch(
      new Request("https://mcpx.security.cab/revoke?token=secret", { method: "POST" }),
      env,
    );
    expect(qs.status).toBe(400);
  });

  it("oracle(RFC 7009): revoking rotated refresh token burns the active family too", async () => {
    const { env } = makeTestEnv();
    stubFetch();
    const { clientId, tokenRes } = await authorizeAndExchange(env, { scope: "mcpx" });
    const first = (await tokenRes.json()) as { access_token: string; refresh_token: string };

    const rotatedRes = await worker.fetch(
      new Request("https://mcpx.security.cab/token", {
        method: "POST",
        headers: { "content-type": "application/x-www-form-urlencoded" },
        body: new URLSearchParams({
          grant_type: "refresh_token",
          refresh_token: first.refresh_token,
          client_id: clientId,
        }).toString(),
      }),
      env,
    );
    expect(rotatedRes.status).toBe(200);
    const second = (await rotatedRes.json()) as { access_token: string; refresh_token: string };

    const revOld = await worker.fetch(
      new Request("https://mcpx.security.cab/revoke", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ token: first.refresh_token, token_type_hint: "refresh_token" }),
      }),
      env,
    );
    expect(revOld.status).toBe(200);
    expect((await worker.fetch(mcpPost("/mcp", second.access_token), env)).status).toBe(401);
  });

  it("oracle(OAuth 2.1 replay): replaying used auth code or rotated refresh token burns entire family", async () => {
    const { env } = makeTestEnv();
    stubFetch();
    // 1. Auth code replay burns family.
    const flow1 = await authorizeAndExchange(env, { scope: "mcpx" });
    const t1 = (await flow1.tokenRes.json()) as { access_token: string; refresh_token: string };
    expect((await worker.fetch(mcpPost("/mcp", t1.access_token), env)).status).toBe(200);

    const codeReplay = await worker.fetch(
      new Request("https://mcpx.security.cab/token", {
        method: "POST",
        headers: { "content-type": "application/x-www-form-urlencoded" },
        body: new URLSearchParams({
          grant_type: "authorization_code",
          code: flow1.code,
          client_id: flow1.clientId,
          redirect_uri: REDIRECT_URI,
          code_verifier: flow1.verifier,
        }).toString(),
      }),
      env,
    );
    expect(codeReplay.status).toBe(400);
    expect(((await codeReplay.json()) as { error: string }).error).toBe("invalid_grant");
    expect((await worker.fetch(mcpPost("/mcp", t1.access_token), env)).status).toBe(401);

    // 2. Rotated refresh token replay burns family.
    const flow2 = await authorizeAndExchange(env, { scope: "mcpx" });
    const t2 = (await flow2.tokenRes.json()) as { access_token: string; refresh_token: string };
    const rot = await worker.fetch(
      new Request("https://mcpx.security.cab/token", {
        method: "POST",
        headers: { "content-type": "application/x-www-form-urlencoded" },
        body: new URLSearchParams({
          grant_type: "refresh_token",
          refresh_token: t2.refresh_token,
          client_id: flow2.clientId,
        }).toString(),
      }),
      env,
    );
    const t2New = (await rot.json()) as { access_token: string; refresh_token: string };
    expect((await worker.fetch(mcpPost("/mcp", t2New.access_token), env)).status).toBe(200);

    const rtReplay = await worker.fetch(
      new Request("https://mcpx.security.cab/token", {
        method: "POST",
        headers: { "content-type": "application/x-www-form-urlencoded" },
        body: new URLSearchParams({
          grant_type: "refresh_token",
          refresh_token: t2.refresh_token,
          client_id: flow2.clientId,
        }).toString(),
      }),
      env,
    );
    expect(rtReplay.status).toBe(400);
    expect(((await rtReplay.json()) as { error: string }).error).toBe("invalid_grant");
    expect((await worker.fetch(mcpPost("/mcp", t2New.access_token), env)).status).toBe(401);
  });

  it("oracle(logout): supports Bearer self-logout and owner Access JWT agent logout; denies unauth", async () => {
    const { env } = makeTestEnv();
    stubFetch();
    const unauth = await worker.fetch(new Request("https://mcpx.security.cab/logout", { method: "POST" }), env);
    expect(unauth.status).toBe(401);

    const flow1 = await authorizeAndExchange(env, { scope: "mcpx" });
    const t1 = (await flow1.tokenRes.json()) as { access_token: string };
    const selfLogout = await worker.fetch(
      new Request("https://mcpx.security.cab/logout", {
        method: "POST",
        headers: { authorization: `Bearer ${t1.access_token}` },
      }),
      env,
    );
    expect(selfLogout.status).toBe(200);
    expect((await worker.fetch(mcpPost("/mcp", t1.access_token), env)).status).toBe(401);

    const flow2 = await authorizeAndExchange(env, { scope: "mcpx" });
    const t2 = (await flow2.tokenRes.json()) as { access_token: string; agent_id: string };
    const ownerLogout = await worker.fetch(
      new Request("https://mcpx.security.cab/logout", {
        method: "POST",
        headers: {
          "cf-access-jwt-assertion": await accessJwt(),
          "content-type": "application/json",
        },
        body: JSON.stringify({ agent_id: t2.agent_id }),
      }),
      env,
    );
    expect(ownerLogout.status).toBe(200);
    expect((await worker.fetch(mcpPost("/mcp", t2.access_token), env)).status).toBe(401);
  });
});

// ---------------------------------------------------------------------------
describe("private Launchpad catalog enrollment and routing", () => {
  const call = {
    jsonrpc: "2.0",
    id: 1,
    method: "tools/call",
    params: { name: LAUNCHPAD_CATALOG_TOOL, arguments: { query: "game" } },
  };

  it("discovers the catalog only for an explicitly approved owner token; catalog-only initialization needs no bridge", async () => {
    const { env } = makeTestEnv();
    const { catalogCalls, bridgeCalls } = stubFetch();
    const { tokenRes } = await authorizeAndExchange(env, {
      scope: LAUNCHPAD_CATALOG_SCOPE,
      capabilities: LAUNCHPAD_CATALOG_TOOL,
    });
    expect(tokenRes.status).toBe(200);
    const { access_token } = (await tokenRes.json()) as { access_token: string };
    const standalone = { ...env, ACCESS_CLIENT_ID: "", ACCESS_CLIENT_SECRET: "" };
    expect(
      (
        await worker.fetch(
          mcpPost("/mcp", access_token, {
            jsonrpc: "2.0",
            id: 1,
            method: "initialize",
          }),
          standalone,
        )
      ).status,
    ).toBe(200);
    const list = await worker.fetch(mcpPost("/mcp", access_token), standalone);
    expect(list.status).toBe(200);
    expect(await list.json()).toMatchObject({ result: { tools: [{ name: LAUNCHPAD_CATALOG_TOOL }] } });
    const result = await worker.fetch(mcpPost("/mcp", access_token, call), standalone);
    expect(result.status).toBe(200);
    expect(await result.json()).toMatchObject({
      result: {
        structuredContent: {
          results: [{ id: "test-game", title: "Test Game", launch_path: "/try/player/?app=test-game" }],
        },
      },
    });
    expect(bridgeCalls).toHaveLength(0);
    expect(catalogCalls).toHaveLength(1);
    expect(new Headers(catalogCalls[0]?.headers).has("authorization")).toBe(false);
    expect(new Headers(catalogCalls[0]?.headers).has("cookie")).toBe(false);
  });

  it("offers a partial approval request as a consent choice and does not upgrade legacy or unmarked tokens", async () => {
    const { env, kv } = makeTestEnv();
    const { catalogCalls, bridgeCalls } = stubFetch();
    const clientId = await registerClient(env);
    const pkce = await pkcePair();
    const jwt = await accessJwt();
    // Standard OAuth clients request scopes only (no capabilities param):
    // the consent page must offer the exact pair as a choice, not 400.
    for (const extra of [
      { scope: LAUNCHPAD_CATALOG_SCOPE, capabilities: "" },
      { scope: "mcpx", capabilities: LAUNCHPAD_CATALOG_TOOL },
      { scope: LAUNCHPAD_CATALOG_SCOPE, capabilities: "launchpad.*" },
    ]) {
      const page = await worker.fetch(
        new Request(buildAuthorizeUrl(clientId, pkce.challenge, extra), {
          headers: { "cf-access-jwt-assertion": jwt },
        }),
        env,
      );
      expect(page.status).toBe(200);
      // Consent v2: the pair is an ordinary tickable tool row.
      expect(await page.text()).toContain('name="consent_tool" value="' + LAUNCHPAD_CATALOG_TOOL + '"');
    }
    // Approving with the choice ticked completes the pair and mints the
    // owner grant; this is the Claude-connect path.
    const { tokenRes } = await authorizeAndExchange(env, { scope: "mcpx " + LAUNCHPAD_CATALOG_SCOPE });
    // authorizeAndExchange posts no choice field: a partial pair fails
    // closed (stripped), so no owner grant is minted.
    expect(tokenRes.status).toBe(200);
    const stripped = (await tokenRes.json()) as { access_token: string; scope: string };
    expect(stripped.scope).not.toContain(LAUNCHPAD_CATALOG_SCOPE);
    const strippedAuth = await authenticateAccessToken(mcpPost("/mcp", stripped.access_token), env);
    expect(strippedAuth.ok && strippedAuth.token.launchpad_owner_grant).toBeUndefined();
    // Ticking the choice completes the pair: owner grant minted.
    const ticked = await authorizeAndExchange(
      env,
      { scope: "mcpx " + LAUNCHPAD_CATALOG_SCOPE },
      {},
      "M4 Test Client",
      { include_launchpad_catalog: "yes" },
    );
    expect(ticked.tokenRes.status).toBe(200);
    const tickedBody = (await ticked.tokenRes.json()) as { access_token: string; scope: string };
    expect(tickedBody.scope).toContain(LAUNCHPAD_CATALOG_SCOPE);
    const tickedAuth = await authenticateAccessToken(mcpPost("/mcp", tickedBody.access_token), env);
    expect(tickedAuth.ok && tickedAuth.token.launchpad_owner_grant).toBe(true);
    expect(tickedAuth.ok && tickedAuth.token.capabilities).toContain(LAUNCHPAD_CATALOG_TOOL);
    const noOwnerToken = "fixture-unmarked-launchpad-access";
    const now = Math.floor(Date.now() / 1000);
    await kv.put(
      "at:" + (await sha256Hex(noOwnerToken)),
      JSON.stringify({
        client_id: clientId,
        agent_id: "agt_unmarked",
        seat: "unmarked",
        resource: RESOURCE,
        scope: LAUNCHPAD_CATALOG_SCOPE,
        repos: [],
        installations: [],
        capabilities: [LAUNCHPAD_CATALOG_TOOL],
        family_id: "fam_unmarked",
        issued_at: now,
        expires_at: now + 60,
      } satisfies TokenRecord),
    );
    for (const key of [noOwnerToken, env.MACHINE_BEARER!]) {
      expect((await worker.fetch(mcpPost("/mcp", key, call), env)).status).toBe(403);
    }
    expect((await worker.fetch(mcpPost("/mcp", "not-a-token", call), env)).status).toBe(401);
    expect(catalogCalls).toHaveLength(0);
    expect(bridgeCalls).toHaveLength(0);
  });

  it("consent v2: ticked tools are exactly the grant (scope derived, unticked dropped)", async () => {
    const { env } = makeTestEnv();
    stubFetch();
    const { tokenRes, html } = await authorizeAndExchange(
      env,
      { scope: "mcpx cf:read cf:write" },
      {},
      "M4 Test Client",
      { consent_v: "2", consent_tool: "cf.zones.list" },
    );
    expect(html).toContain("Consent level");
    expect(html).toContain('name="consent_tool" value="cf.zones.list"');
    expect(tokenRes.status).toBe(200);
    const body = (await tokenRes.json()) as { access_token: string; scope: string };
    expect(body.scope).toBe("cf:read");
    const auth = await authenticateAccessToken(mcpPost("/mcp", body.access_token), env);
    expect(auth.ok && auth.token.capabilities).toEqual(["cf.zones.list"]);
  });

  it("consent v2: choosing Full then Approve applies Full (atlas checked) without Apply-level", async () => {
    const { env } = makeTestEnv();
    stubFetch();
    // Page renders at Standard (applied level standard, atlas admin
    // tools unchecked); the owner picks Full and presses Approve
    // directly. The grant must be the Full selection, not the
    // Standard ticks the form happened to carry.
    const { tokenRes, html } = await authorizeAndExchange(
      env,
      { scope: "mcpx atlas:read atlas:admin" },
      {},
      "M4 Test Client",
      {
        consent_v: "2",
        consent_applied_level: "standard",
        consent_level: "full",
        consent_tool: "atlas.search",
      },
    );
    expect(html).toContain('name="consent_applied_level" value="standard"');
    expect(tokenRes.status).toBe(200);
    const body = (await tokenRes.json()) as { access_token: string; scope: string };
    expect(body.scope).toContain("atlas:read");
    expect(body.scope).toContain("atlas:admin");
    const auth = await authenticateAccessToken(mcpPost("/mcp", body.access_token), env);
    expect(auth.ok).toBe(true);
    if (auth.ok) {
      expect(auth.token.capabilities).toContain("atlas.search");
      expect(auth.token.capabilities).toContain("atlas.cache.purge");
      expect(auth.token.capabilities).toContain("atlas.retained.promote");
    }
  });

  it("preserves mixed bridge and Fleet discovery and permanently drops the owner grant on refresh downscope", async () => {
    const { env } = makeTestEnv();
    env.FLEET_HOSTED_BASE = "https://fleet-hosted.developing-today.workers.dev";
    env.FLEET_HOSTED_SERVICE_TOKEN = "fixture-fleet-upstream-token";
    const { catalogCalls, bridgeCalls } = stubFetch();
    const { clientId, tokenRes } = await authorizeAndExchange(env, {
      scope: "mcpx fleet:read " + LAUNCHPAD_CATALOG_SCOPE,
      capabilities: "mcpx:discovery,fleet.enrollment.status," + LAUNCHPAD_CATALOG_TOOL,
      repos: "developing-today/code",
    });
    expect(tokenRes.status).toBe(200);
    const tokens = (await tokenRes.json()) as { access_token: string; refresh_token: string };
    const list = await worker.fetch(mcpPost("/mcp", tokens.access_token), env);
    expect(list.status).toBe(200);
    const body = (await list.json()) as { result: { tools: { name: string }[] } };
    expect(body.result.tools.map((it) => it.name)).toContain("mcpx_namespaces");
    expect(body.result.tools.map((it) => it.name)).toContain("fleet.enrollment.status");
    expect(body.result.tools.map((it) => it.name)).toContain(LAUNCHPAD_CATALOG_TOOL);
    expect(bridgeCalls).toHaveLength(1);
    const refresh = (token: string, scope: string) =>
      worker.fetch(
        new Request("https://mcpx.security.cab/token", {
          method: "POST",
          headers: { "content-type": "application/x-www-form-urlencoded" },
          body: new URLSearchParams({ grant_type: "refresh_token", refresh_token: token, client_id: clientId, scope }),
        }),
        env,
      );
    const narrowed = await refresh(tokens.refresh_token, "mcpx");
    expect(narrowed.status).toBe(200);
    const after = (await narrowed.json()) as { access_token: string; refresh_token: string };
    const auth = await authenticateAccessToken(mcpPost("/mcp", after.access_token), env);
    expect(auth.ok && auth.token.launchpad_owner_grant).toBeUndefined();
    expect((await worker.fetch(mcpPost("/mcp", after.access_token, call), env)).status).toBe(403);
    expect((await refresh(after.refresh_token, LAUNCHPAD_CATALOG_SCOPE)).status).toBe(400);
    expect(catalogCalls).toHaveLength(0);
  });

  it("requires Access-authorized bootstrap mint and binds the private exchange to its client", async () => {
    const { env } = makeTestEnv();
    const { catalogCalls } = stubFetch();
    const mint = (jwt: string, extra: Record<string, unknown> = {}) =>
      worker.fetch(
        new Request("https://mcpx.security.cab/oauth/bootstrap/mint", {
          method: "POST",
          headers: { "content-type": "application/json", "cf-access-jwt-assertion": jwt },
          body: JSON.stringify({
            seat: "launchpad-fixture",
            client_id: "fixture-cli",
            scope: LAUNCHPAD_CATALOG_SCOPE,
            capabilities: [LAUNCHPAD_CATALOG_TOOL],
            ...extra,
          }),
        }),
        env,
      );
    const exchange = (bootstrap_token: string, client_id: string) =>
      worker.fetch(
        new Request("https://mcpx.security.cab/oauth/bootstrap/exchange", {
          method: "POST",
          headers: { "content-type": "application/json" },
          body: JSON.stringify({ bootstrap_token, client_id }),
        }),
        env,
      );
    expect((await mint(await accessJwt({ email: "nonowner@example.test" }))).status).toBe(403);
    const jwt = await accessJwt();
    expect((await mint(jwt, { capabilities: [] })).status).toBe(400);
    const wrongClientMint = await mint(jwt);
    expect(wrongClientMint.status).toBe(201);
    const wrongClient = (await wrongClientMint.json()) as { bootstrap_token: string };
    expect((await exchange(wrongClient.bootstrap_token, "different-cli")).status).toBe(400);
    const validMint = await mint(jwt);
    expect(validMint.status).toBe(201);
    const valid = (await validMint.json()) as { bootstrap_token: string };
    const tokens = await exchange(valid.bootstrap_token, "fixture-cli");
    expect(tokens.status).toBe(200);
    const tokenBody = (await tokens.json()) as { access_token: string };
    expect((await worker.fetch(mcpPost("/mcp", tokenBody.access_token, call), env)).status).toBe(200);
    expect(catalogCalls).toHaveLength(1);
  });
});

// ---------------------------------------------------------------------------
// #32882: id.nav owner grant minting — the id counterpart of the Launchpad
// catalog grant above. Oracle: the id-mcp.ts grant contract — a token may
// carry id_owner_grant only when the owner explicitly approved the exact
// pair (scope id:nav:read + capability id.nav) through the Access-verified
// /authorize flow (explicit consent checkbox for partial pairs) or an
// owner bootstrap mint; partial pairs never mint without that choice,
// and a refresh that drops the pair drops the grant.
describe("private id.nav owner grant enrollment (#32882)", () => {
  it("oracle(id grant): mints id_owner_grant for the explicitly approved exact pair", async () => {
    const { env } = makeTestEnv();
    stubFetch();
    const { tokenRes } = await authorizeAndExchange(env, {
      scope: ID_NAV_SCOPE,
      capabilities: ID_NAV_TOOL,
    });
    expect(tokenRes.status).toBe(200);
    const { access_token } = (await tokenRes.json()) as { access_token: string };
    const auth = await authenticateAccessToken(mcpPost("/mcp", access_token), env);
    expect(auth.ok && auth.token.id_owner_grant).toBe(true);
    expect(auth.ok && auth.token.launchpad_owner_grant).toBeUndefined();
  });

  it("oracle(id grant): partial id.nav requests become a consent choice, stripped without a tick", async () => {
    const { env } = makeTestEnv();
    stubFetch();
    const clientId = await registerClient(env);
    const pkce = await pkcePair();
    const jwt = await accessJwt();
    for (const extra of [
      { scope: ID_NAV_SCOPE, capabilities: "" },
      { scope: "mcpx", capabilities: ID_NAV_TOOL },
      { scope: ID_NAV_SCOPE, capabilities: "id.*" },
    ]) {
      const page = await worker.fetch(
        new Request(buildAuthorizeUrl(clientId, pkce.challenge, extra), {
          headers: { "cf-access-jwt-assertion": jwt },
        }),
        env,
      );
      expect(page.status).toBe(200);
      expect(await page.text()).toContain('name="consent_tool" value="id.nav"');
    }
    const { tokenRes } = await authorizeAndExchange(env, { scope: "mcpx " + ID_NAV_SCOPE });
    expect(tokenRes.status).toBe(200);
    const stripped = (await tokenRes.json()) as { access_token: string; scope: string };
    expect(stripped.scope).not.toContain(ID_NAV_SCOPE);
    const auth = await authenticateAccessToken(mcpPost("/mcp", stripped.access_token), env);
    expect(auth.ok && auth.token.id_owner_grant).toBeUndefined();
  });

  it("oracle(id grant): drops the grant when a refresh downscopes away from the pair", async () => {
    const { env } = makeTestEnv();
    stubFetch();
    const { clientId, tokenRes } = await authorizeAndExchange(env, {
      scope: "mcpx " + ID_NAV_SCOPE,
      capabilities: "mcpx:discovery," + ID_NAV_TOOL,
    });
    expect(tokenRes.status).toBe(200);
    const tokens = (await tokenRes.json()) as { access_token: string; refresh_token: string };
    const narrowed = await worker.fetch(
      new Request("https://mcpx.security.cab/token", {
        method: "POST",
        headers: { "content-type": "application/x-www-form-urlencoded" },
        body: new URLSearchParams({
          grant_type: "refresh_token",
          refresh_token: tokens.refresh_token,
          client_id: clientId,
          scope: "mcpx",
        }),
      }),
      env,
    );
    expect(narrowed.status).toBe(200);
    const after = (await narrowed.json()) as { access_token: string };
    const auth = await authenticateAccessToken(mcpPost("/mcp", after.access_token), env);
    expect(auth.ok && auth.token.id_owner_grant).toBeUndefined();
  });

  it("oracle(id grant): bootstrap mint issues the grant and binds the exchange to its client", async () => {
    const { env } = makeTestEnv();
    stubFetch();
    const mint = (jwt: string, extra: Record<string, unknown> = {}) =>
      worker.fetch(
        new Request("https://mcpx.security.cab/oauth/bootstrap/mint", {
          method: "POST",
          headers: { "content-type": "application/json", "cf-access-jwt-assertion": jwt },
          body: JSON.stringify({
            seat: "idnav-fixture",
            client_id: "fixture-cli",
            scope: ID_NAV_SCOPE,
            capabilities: [ID_NAV_TOOL],
            ...extra,
          }),
        }),
        env,
      );
    const exchange = (bootstrap_token: string, client_id: string) =>
      worker.fetch(
        new Request("https://mcpx.security.cab/oauth/bootstrap/exchange", {
          method: "POST",
          headers: { "content-type": "application/json" },
          body: JSON.stringify({ bootstrap_token, client_id }),
        }),
        env,
      );
    const jwt = await accessJwt();
    expect((await mint(jwt, { capabilities: [] })).status).toBe(400);
    const wrongClientMint = await mint(jwt);
    expect(wrongClientMint.status).toBe(201);
    const wrongClient = (await wrongClientMint.json()) as { bootstrap_token: string };
    expect((await exchange(wrongClient.bootstrap_token, "different-cli")).status).toBe(400);
    const validMint = await mint(jwt);
    expect(validMint.status).toBe(201);
    const valid = (await validMint.json()) as { bootstrap_token: string };
    const tokens = await exchange(valid.bootstrap_token, "fixture-cli");
    expect(tokens.status).toBe(200);
    const { access_token } = (await tokens.json()) as { access_token: string };
    const auth = await authenticateAccessToken(mcpPost("/mcp", access_token), env);
    expect(auth.ok && auth.token.id_owner_grant).toBe(true);
  });
});

// F22: Noninteractive CLI bootstrap mint & exchange
describe("F22: noninteractive CLI bootstrap mint & exchange", () => {
  it("oracle(authz): mint requires owner Access JWT; wrong email is rejected 403", async () => {
    const { env } = makeTestEnv();
    stubFetch();
    const noJwt = await worker.fetch(
      new Request("https://mcpx.security.cab/oauth/bootstrap/mint", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ seat: "cli-01" }),
      }),
      env,
    );
    expect(noJwt.status).toBe(403);

    const wrongEmail = await worker.fetch(
      new Request("https://mcpx.security.cab/oauth/bootstrap/mint", {
        method: "POST",
        headers: {
          "cf-access-jwt-assertion": await accessJwt({ email: "intruder@example.com" }),
          "content-type": "application/json",
        },
        body: JSON.stringify({ seat: "cli-01" }),
      }),
      env,
    );
    expect(wrongEmail.status).toBe(403);
  });

  it("oracle(hash-at-rest + atomic single-use): mints hashed bootstrap, refuses query param, exchanges once, blocks replay", async () => {
    const { env, kv } = makeTestEnv();
    const { bridgeCalls } = stubFetch();
    const mintRes = await worker.fetch(
      new Request("https://mcpx.security.cab/oauth/bootstrap/mint", {
        method: "POST",
        headers: {
          "cf-access-jwt-assertion": await accessJwt(),
          "content-type": "application/json",
        },
        body: JSON.stringify({
          seat: "clean-seat-cli",
          repos: ["developing-today/code"],
          installations: ["5612056"],
          capabilities: ["ns:codedb", "fleet.repo.pulls.list"],
          scope: "mcpx fleet:read",
          resource: RESOURCE,
          ttl_seconds: 99999, // capped to BOOTSTRAP_MAX_TTL_S
        }),
      }),
      env,
    );
    expect(mintRes.status).toBe(201);
    const minted = (await mintRes.json()) as {
      bootstrap_token: string;
      expires_in: number;
      agent_id: string;
    };
    expect(minted.bootstrap_token).toMatch(/^mcpx_boot_/);
    expect(minted.expires_in).toBe(BOOTSTRAP_MAX_TTL_S);

    // Hash-at-rest: raw bootstrap token must never appear in any KV key or value.
    const bootHash = await sha256Hex(minted.bootstrap_token);
    expect(kv.keys()).toContain(`boot:${bootHash}`);
    for (const k of kv.keys()) {
      expect(k).not.toContain(minted.bootstrap_token);
      const val = await kv.get(k);
      expect(String(val)).not.toContain(minted.bootstrap_token);
    }

    // Refuse token in URL query string without consuming it.
    const queryReject = await worker.fetch(
      new Request(`https://mcpx.security.cab/oauth/bootstrap/exchange?bootstrap_token=${minted.bootstrap_token}`, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ bootstrap_token: minted.bootstrap_token }),
      }),
      env,
    );
    expect(queryReject.status).toBe(400);
    expect(kv.keys()).toContain(`boot:${bootHash}`);

    // Exchange with JSON body succeeds.
    const exchangeRes = await worker.fetch(
      new Request("https://mcpx.security.cab/oauth/bootstrap/exchange", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ bootstrap_token: minted.bootstrap_token, resource: RESOURCE }),
      }),
      env,
    );
    expect(exchangeRes.status).toBe(200);
    const tokens = (await exchangeRes.json()) as {
      access_token: string;
      refresh_token: string;
      agent_id: string;
      seat: string;
      resource: string;
    };
    expect(tokens.agent_id).toBe(minted.agent_id);
    expect(tokens.seat).toBe("clean-seat-cli");
    expect(tokens.resource).toBe(RESOURCE);

    // Scoped token works for allowed namespace and refuses ?ns=*.
    expect((await worker.fetch(mcpPost("/mcp?ns=codedb", tokens.access_token), env)).status).toBe(200);
    expect(bridgeCalls).toHaveLength(1);
    expect((await worker.fetch(mcpPost("/mcp?ns=*", tokens.access_token), env)).status).toBe(403);
    expect(bridgeCalls).toHaveLength(1);

    // Replay is rejected and does not leak raw token.
    const replay = await worker.fetch(
      new Request("https://mcpx.security.cab/oauth/bootstrap/exchange", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ bootstrap_token: minted.bootstrap_token }),
      }),
      env,
    );
    expect(replay.status).toBe(400);
    const replayBody = await replay.text();
    expect(replayBody).toContain("invalid_grant");
    expect(replayBody).not.toContain(minted.bootstrap_token);
  });

  it("oracle(revocation before exchange): revoked agent refuses bootstrap exchange", async () => {
    const { env } = makeTestEnv();
    stubFetch();
    const mintRes = await worker.fetch(
      new Request("https://mcpx.security.cab/oauth/bootstrap/mint", {
        method: "POST",
        headers: {
          "cf-access-jwt-assertion": await accessJwt(),
          "content-type": "application/json",
        },
        body: JSON.stringify({ seat: "revoked-cli", scope: "mcpx" }),
      }),
      env,
    );
    const minted = (await mintRes.json()) as { bootstrap_token: string; agent_id: string };
    await worker.fetch(
      new Request("https://mcpx.security.cab/logout", {
        method: "POST",
        headers: {
          "cf-access-jwt-assertion": await accessJwt(),
          "content-type": "application/json",
        },
        body: JSON.stringify({ agent_id: minted.agent_id }),
      }),
      env,
    );
    const ex = await worker.fetch(
      new Request("https://mcpx.security.cab/oauth/bootstrap/exchange", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ bootstrap_token: minted.bootstrap_token }),
      }),
      env,
    );
    expect(ex.status).toBe(400);
    expect(((await ex.json()) as { error: string }).error).toBe("invalid_grant");
  });
});

// ---------------------------------------------------------------------------
// PBT: randomized property-based tests over scope/capability intersection
describe("PBT: scope & capability intersection invariants", () => {
  // Deterministic Mulberry32 PRNG so failures are reproducible.
  function mulberry32(seed: number): () => number {
    let s = seed >>> 0;
    return () => {
      s = (s + 0x6d2b79f5) >>> 0;
      let t = Math.imul(s ^ (s >>> 15), 1 | s);
      t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
      return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
    };
  }

  function sampleSubset<T>(rng: () => number, items: readonly T[]): T[] {
    const out: T[] = [];
    for (const item of items) {
      if (rng() < 0.45) out.push(item);
    }
    return out;
  }

  const CAP_UNIVERSE = [
    "mcpx:discovery",
    "mcpx:bridge:*",
    "ns:codedb",
    "ns:fff",
    "ns:docs",
    "ns:git",
    "fleet.*",
    "fleet.repo.*",
    "fleet.repo.pulls.list",
    "fleet.repo.branches.list",
    "fleet.pr.merge",
    "fleet.queue.enqueue",
    "*",
    "ns:*",
  ] as const;

  const NS_UNIVERSE = ["codedb", "fff", "docs", "git", "secrets", "shell"] as const;

  it("oracle(invariant): intersectScopes and intersectCapabilities never widen (500 random trials)", () => {
    const rng = mulberry32(32235);
    for (let i = 0; i < 500; i++) {
      const grantedScopes = sampleSubset(rng, SCOPES_SUPPORTED).join(" ");
      const requestedScopes = sampleSubset(rng, SCOPES_SUPPORTED).join(" ");
      const interS = intersectScopes(grantedScopes, requestedScopes);
      const gSet = parseScopeSet(grantedScopes);
      const rSet = parseScopeSet(requestedScopes);
      expect(new Set(interS).size).toBe(interS.length);
      for (const s of interS) {
        expect(gSet.has(s)).toBe(true);
        expect(rSet.has(s)).toBe(true);
      }

      const grantedCaps = sampleSubset(rng, CAP_UNIVERSE);
      const requestedCaps = sampleSubset(rng, CAP_UNIVERSE);
      const interC = intersectCapabilities(grantedCaps, requestedCaps);
      expect(new Set(interC).size).toBe(interC.length);
      for (const c of interC) {
        expect(grantedCaps.some((g) => capabilityCovers(g, c))).toBe(true);
        expect(requestedCaps.some((r) => capabilityCovers(r, c))).toBe(true);
      }

      // Bare "*" and "ns:*" never cover arbitrary namespaces or fleet tools.
      expect(capabilityCovers("*", "ns:codedb")).toBe(false);
      expect(capabilityCovers("ns:*", "ns:codedb")).toBe(false);
      expect(capabilityCovers("*", "fleet.pr.merge")).toBe(false);
    }
  });

  it("oracle(invariant): authorizeFilterSelector matches exact capability authorization model (500 random trials)", () => {
    const rng = mulberry32(13657);
    for (let i = 0; i < 500; i++) {
      const scopes: string[] = sampleSubset(rng, SCOPES_SUPPORTED);
      const caps: string[] = sampleSubset(rng, CAP_UNIVERSE);
      const hasMcpx = scopes.includes("mcpx");
      const hasBridgeFull = caps.includes("mcpx:bridge:*");

      // ?ns=* must NEVER succeed unless hasMcpx && hasBridgeFull.
      const starRes = authorizeFilterSelector(new URL("https://mcpx.security.cab/mcp?ns=*"), {
        scope: scopes.join(" "),
        capabilities: caps,
      });
      expect(starRes.ok).toBe(hasMcpx && hasBridgeFull);
      if (!starRes.ok) expect(starRes.status).toBe(403);

      // Selected subset ?ns=... succeeds iff hasMcpx && every requested ns is authorized.
      const reqNs = sampleSubset(rng, NS_UNIVERSE);
      const url = new URL(`https://mcpx.security.cab/mcp?ns=${reqNs.join(",")}`);
      const res = authorizeFilterSelector(url, { scope: scopes.join(" "), capabilities: caps });
      const expected = hasMcpx && reqNs.every((ns) => hasBridgeFull || caps.includes(`ns:${ns}`));
      expect(res.ok).toBe(expected);
      if (!res.ok) expect(res.status).toBe(403);
    }
  });
});
