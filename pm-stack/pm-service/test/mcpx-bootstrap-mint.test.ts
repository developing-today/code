import { expect, test } from "bun:test";
import type { ResolvedPrincipal } from "../src/front-door.ts";
import {
  handleMcpxBootstrapMint,
  MCPX_BOOTSTRAP_MINT_PATH,
  type BootstrapMintInput,
  type BootstrapMintResult,
  type McpxBootstrapBinding,
} from "../src/mcpx-bootstrap-mint.ts";
import { handlePmServiceFetch, type PmServiceEnv } from "../src/worker.ts";

const origin = "https://pm.security.cab";
const headers = {
  origin,
  "x-pm-mcpx-admin": "1",
  "content-type": "application/json",
};
const owner: ResolvedPrincipal = {
  accountId: "owner-account",
  bindingId: "owner-binding",
  roles: ["owner"],
  providerSub: "google-owner",
  issuer: "https://accounts.google.com",
  tokenId: "test-session",
};

const mintedBody = {
  bootstrap_token: "mcpx_boot_" + "a".repeat(32),
  expires_at: 1_800_000_300,
  expires_in: 300,
  agent_id: "agent-123",
  seat: "dev-agent",
  repos: ["developing-today/code"],
  installations: [],
  capabilities: ["read"],
  scope: "fleet:read",
  resource: "https://mcpx.security.cab/mcp",
};

function workerEnv(
  overrides: { principal?: Partial<ResolvedPrincipal>; mcpx?: McpxBootstrapBinding; management?: string } = {},
): PmServiceEnv {
  const now = 1_800_000_000_000;
  const p = { ...owner, ...overrides.principal };
  return {
    PM_OAUTH_ISSUER: "https://accounts.google.com",
    PM_MCPX_MANAGEMENT: overrides.management === undefined ? "enabled" : overrides.management,
    PM_MCPX_OWNER_ACCOUNT: owner.accountId,
    PM_MCPX_OWNER_BINDING: owner.bindingId,
    PM_MCPX_OWNER_SUB: owner.providerSub,
    PM_AUTH_DB: {
      prepare() {
        throw new Error("Bootstrap mint must not query PM_AUTH_DB");
      },
    },
    MCPX: overrides.mcpx,
    BROWSER_OAUTH: {
      now: () => now,
      resolveLivePrincipal: async () => p,
      sessions: {
        async get(id: string) {
          return id === "valid" ? { id, principal: p, createdAt: now, lastSeenAt: now } : null;
        },
        async touch() {},
      },
    } as PmServiceEnv["BROWSER_OAUTH"],
  };
}

function makeBinding(result?: BootstrapMintResult) {
  const calls: BootstrapMintInput[] = [];
  const binding: McpxBootstrapBinding = {
    async mintBootstrapCode(input) {
      calls.push(input);
      return result ?? { ok: true, status: 201, body: mintedBody };
    },
  };
  return { calls, binding };
}

test("POST /api/mcpx/bootstrap/mint enforces session, configuration, role, origin, header, media type, and method guards", async () => {
  const { calls, binding } = makeBinding();
  const env = workerEnv({ mcpx: binding });
  const body = JSON.stringify({ seat: "dev-agent" });

  // 401 without session or with invalid session
  expect(
    (await handlePmServiceFetch(new Request(origin + MCPX_BOOTSTRAP_MINT_PATH, { method: "POST", headers, body }), env))
      .status,
  ).toBe(401);
  expect(
    (
      await handlePmServiceFetch(
        new Request(origin + MCPX_BOOTSTRAP_MINT_PATH, {
          method: "POST",
          headers: { ...headers, cookie: "__Host-pm_session=invalid" },
          body,
        }),
        env,
      )
    ).status,
  ).toBe(401);

  // 404 when PM_MCPX_MANAGEMENT is unconfigured
  expect(
    (
      await handlePmServiceFetch(
        new Request(origin + MCPX_BOOTSTRAP_MINT_PATH, {
          method: "POST",
          headers: { ...headers, cookie: "__Host-pm_session=valid" },
          body,
        }),
        workerEnv({ mcpx: binding, management: "" }),
      )
    ).status,
  ).toBe(404);

  // Direct handler guards
  const canManage = {
    canManage: (p: ResolvedPrincipal) => p.accountId === owner.accountId && p.roles.includes("owner"),
  };
  expect(
    (
      await handleMcpxBootstrapMint(
        new Request(origin + MCPX_BOOTSTRAP_MINT_PATH, { method: "POST", headers, body }),
        { ...owner, roles: ["orchestrator"] },
        canManage,
        origin,
        binding,
      )
    ).status,
  ).toBe(403);
  expect(
    (
      await handleMcpxBootstrapMint(
        new Request("https://other.invalid" + MCPX_BOOTSTRAP_MINT_PATH, { method: "POST", headers, body }),
        owner,
        canManage,
        origin,
        binding,
      )
    ).status,
  ).toBe(403);
  expect(
    (
      await handleMcpxBootstrapMint(
        new Request(origin + MCPX_BOOTSTRAP_MINT_PATH, { method: "GET", headers }),
        owner,
        canManage,
        origin,
        binding,
      )
    ).status,
  ).toBe(405);
  expect(
    (
      await handleMcpxBootstrapMint(
        new Request(origin + MCPX_BOOTSTRAP_MINT_PATH, { method: "OPTIONS", headers }),
        owner,
        canManage,
        origin,
        binding,
      )
    ).status,
  ).toBe(405);
  expect(
    (
      await handleMcpxBootstrapMint(
        new Request(origin + MCPX_BOOTSTRAP_MINT_PATH + "?extra=1", { method: "POST", headers, body }),
        owner,
        canManage,
        origin,
        binding,
      )
    ).status,
  ).toBe(403);
  expect(
    (
      await handleMcpxBootstrapMint(
        new Request(origin + MCPX_BOOTSTRAP_MINT_PATH, {
          method: "POST",
          headers: { ...headers, origin: "https://other.invalid" },
          body,
        }),
        owner,
        canManage,
        origin,
        binding,
      )
    ).status,
  ).toBe(403);
  expect(
    (
      await handleMcpxBootstrapMint(
        new Request(origin + MCPX_BOOTSTRAP_MINT_PATH, {
          method: "POST",
          headers: { ...headers, "x-pm-mcpx-admin": "" },
          body,
        }),
        owner,
        canManage,
        origin,
        binding,
      )
    ).status,
  ).toBe(403);
  expect(
    (
      await handleMcpxBootstrapMint(
        new Request(origin + MCPX_BOOTSTRAP_MINT_PATH, {
          method: "POST",
          headers: { ...headers, "content-type": "text/plain" },
          body,
        }),
        owner,
        canManage,
        origin,
        binding,
      )
    ).status,
  ).toBe(403);

  expect(calls).toEqual([]);
});

test("POST /api/mcpx/bootstrap/mint rejects invalid bodies and unknown keys", async () => {
  const { calls, binding } = makeBinding();
  const canManage = { canManage: () => true };
  const post = (body: string) =>
    handleMcpxBootstrapMint(
      new Request(origin + MCPX_BOOTSTRAP_MINT_PATH, { method: "POST", headers, body }),
      owner,
      canManage,
      origin,
      binding,
    );

  expect((await post("not-json")).status).toBe(400);
  expect((await post("{}")).status).toBe(400);
  expect((await post('{"seat":"   "}')).status).toBe(400);
  expect((await post('{"seat":"dev","unknown":true}')).status).toBe(400);
  expect((await post('{"seat":"dev","repos":"not-array"}')).status).toBe(400);
  expect((await post('{"seat":"dev","ttl_seconds":0}')).status).toBe(400);
  expect((await post('{"seat":"dev","ttl_seconds":1.5}')).status).toBe(400);
  expect((await post('{"seat":"' + "a".repeat(45 * 1024) + '"}')).status).toBe(400);
  expect(calls).toEqual([]);
});

test("POST /api/mcpx/bootstrap/mint returns 503 when MCPX binding is missing or throws", async () => {
  const canManage = { canManage: () => true };
  const req = () =>
    new Request(origin + MCPX_BOOTSTRAP_MINT_PATH, {
      method: "POST",
      headers,
      body: JSON.stringify({ seat: "dev-agent" }),
    });

  const missing = await handleMcpxBootstrapMint(req(), owner, canManage, origin, undefined);
  expect(missing.status).toBe(503);
  expect(missing.headers.get("cache-control")).toBe("no-store");
  expect(await missing.json()).toEqual({ error: "bootstrap_mint_unavailable" });

  const throwing = await handleMcpxBootstrapMint(req(), owner, canManage, origin, {
    async mintBootstrapCode() {
      throw new Error("rpc failure");
    },
  });
  expect(throwing.status).toBe(503);
  expect(await throwing.json()).toEqual({ error: "bootstrap_mint_unavailable" });
});

test("POST /api/mcpx/bootstrap/mint forwards exact payload and returns 201 no-store or upstream error", async () => {
  const { calls, binding } = makeBinding();
  const env = workerEnv({ mcpx: binding });
  const payload = {
    seat: "  dev-agent  ",
    scope: "fleet:read",
    repos: ["developing-today/code"],
    installations: ["inst-1"],
    capabilities: ["read"],
    client_id: "client-1",
    ttl_seconds: 300,
    token_ttl_seconds: 3600,
  };
  const res = await handlePmServiceFetch(
    new Request(origin + MCPX_BOOTSTRAP_MINT_PATH, {
      method: "POST",
      headers: { ...headers, cookie: "__Host-pm_session=valid" },
      body: JSON.stringify(payload),
    }),
    env,
  );
  expect(res.status).toBe(201);
  expect(res.headers.get("cache-control")).toBe("no-store");
  expect(res.headers.get("x-content-type-options")).toBe("nosniff");
  expect(await res.json()).toEqual(mintedBody);
  expect(calls).toEqual([{ ...payload, seat: "dev-agent" }]);

  const errBinding = makeBinding({
    ok: false,
    status: 400,
    error: "invalid_request",
    error_description: "ttl_seconds exceeds max",
  }).binding;
  const errRes = await handleMcpxBootstrapMint(
    new Request(origin + MCPX_BOOTSTRAP_MINT_PATH, {
      method: "POST",
      headers,
      body: JSON.stringify({ seat: "dev-agent", ttl_seconds: 9999 }),
    }),
    owner,
    { canManage: () => true },
    origin,
    errBinding,
  );
  expect(errRes.status).toBe(400);
  expect(errRes.headers.get("cache-control")).toBe("no-store");
  expect(await errRes.json()).toEqual({
    error: "invalid_request",
    error_description: "ttl_seconds exceeds max",
  });
});

test("oracle: POST /api/mcpx/bootstrap/mint validates scope tokens against canonical authz scopes and rejects tenant:*", async () => {
  const { calls, binding } = makeBinding();
  const canManage = { canManage: () => true };
  const post = (scope: string) =>
    handleMcpxBootstrapMint(
      new Request(origin + MCPX_BOOTSTRAP_MINT_PATH, {
        method: "POST",
        headers,
        body: JSON.stringify({ seat: "dev-agent", scope }),
      }),
      owner,
      canManage,
      origin,
      binding,
    );

  // Valid canonical scopes and concrete tenant:<id> scopes succeed.
  expect((await post("fleet:read git:replica:read")).status).toBe(201);
  expect((await post("fleet:read tenant:00000000000000000000000000014969")).status).toBe(201);
  expect(calls.map((c) => c.scope)).toEqual([
    "fleet:read git:replica:read",
    "fleet:read tenant:00000000000000000000000000014969",
  ]);

  // Wildcard tenant:*, bare *, fleet:*, unknown scopes, malformed tenant syntax, and empty scope fail closed (400).
  const invalidScopes = [
    "",
    "   ",
    "*",
    "fleet:*",
    "tenant:*",
    "fleet:read tenant:*",
    "tenant:",
    "tenant:../escape",
    "tenant:bad:id",
    "unknown:scope",
  ];
  for (const bad of invalidScopes) {
    const res = await post(bad);
    expect(res.status, `expected 400 for scope ${JSON.stringify(bad)}`).toBe(400);
    expect(await res.json()).toEqual({ error: "invalid_body" });
  }
  expect(calls).toHaveLength(2);
});
