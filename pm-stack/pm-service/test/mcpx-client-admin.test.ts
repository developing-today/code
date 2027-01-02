import { expect, test } from "bun:test";
import type { ResolvedPrincipal } from "../src/front-door.ts";
import { handleMcpxClientAdmin, isMcpxClientAdminPath } from "../src/mcpx-client-admin.ts";
const origin = "https://pm.security.cab";
const path = "/api/mcpx/clients";
const id = "mcpx_" + "a".repeat(32);
const owner: ResolvedPrincipal = {
  accountId: "owner",
  bindingId: "team",
  roles: ["owner"],
  providerSub: "sub",
  tokenId: "test-session",
  issuer: "https://accounts.google.com",
};
const headers = { origin, "x-pm-mcpx-admin": "1", "content-type": "application/json" };
const view = {
  clientId: id,
  revision: 1,
  createdAt: 1,
  changedAt: 1,
  expiresAt: 50,
  revokedAt: null,
  policy: { name: "Demo" },
};
function harness() {
  const calls: string[] = [];
  const registry = {
    canManage: (p: ResolvedPrincipal) => p.accountId === owner.accountId && p.roles.includes("owner"),
    async create() {
      calls.push("create");
      return { client: view, secret: "test-one-time-value" };
    },
    async list() {
      calls.push("list");
      return [view];
    },
    async audit() {
      calls.push("audit");
      return [];
    },
    async rotate() {
      calls.push("rotate");
      return { client: { ...view, revision: 2 }, secret: "test-rotated-value" };
    },
    async revoke() {
      calls.push("revoke");
      return { ...view, revision: 3, revokedAt: 42 };
    },
    async get(p: ResolvedPrincipal, clientId: string) {
      calls.push("get");
      return p.accountId === owner.accountId && clientId === id ? view : null;
    },
    async setIdentity(p: ResolvedPrincipal, clientId: string, identity: unknown) {
      calls.push("setIdentity");
      if (p.accountId !== owner.accountId || clientId !== id) return null;
      return identity === null ? view : { ...view, identity };
    },
    async setHostConfig(p: ResolvedPrincipal, clientId: string, hostConfig: unknown) {
      calls.push("setHostConfig");
      if (p.accountId !== owner.accountId || clientId !== id) return null;
      return { ...view, hostConfig };
    },
    async replacePolicy(_p: ResolvedPrincipal, _id: string, _rev: number, _pol: unknown, hostConfig?: unknown) {
      calls.push("replace");
      return hostConfig ? { ...view, revision: 2, hostConfig } : { ...view, revision: 2 };
    },
  };
  return {
    calls,
    run: (request: Request, principal = owner) => handleMcpxClientAdmin(request, principal, registry, origin),
  };
}

test("only the same-origin owner reaches private client administration", async () => {
  const { calls, run } = harness();
  const body = JSON.stringify({ policy: {} });
  const req = (url: string, h: Record<string, string>) => new Request(url, { method: "POST", headers: h, body });
  expect((await run(req(origin + path, headers), { ...owner, roles: ["orchestrator"] })).status).toBe(403);
  expect((await run(req("https://other.invalid" + path, headers))).status).toBe(403);
  expect((await run(req(origin + path, { ...headers, origin: "https://other.invalid" }))).status).toBe(403);
  expect((await run(req(origin + path, { ...headers, "x-pm-mcpx-admin": "" }))).status).toBe(403);
  expect((await run(req(origin + path, { ...headers, "content-type": "text/plain" }))).status).toBe(403);
  expect((await run(new Request(origin + path, { method: "OPTIONS", headers }))).status).toBe(405);
  expect(calls).toEqual([]);
});

test("only create and rotate return one-time values; reviews are no-store", async () => {
  const { calls, run } = harness();
  const mutation = (suffix: string, method: string, data: unknown) =>
    run(new Request(origin + path + suffix, { method, headers, body: JSON.stringify(data) }));
  const created = await mutation("", "POST", { policy: { name: "Demo" } });
  expect(created.status).toBe(201);
  expect(created.headers.get("cache-control")).toBe("no-store");
  expect(await created.json()).toMatchObject({ secret: "test-one-time-value" });
  const list = await run(new Request(origin + path));
  expect(list.headers.get("access-control-allow-origin")).toBeNull();
  expect(await list.text()).not.toContain("test-one-time-value");
  const single = await run(new Request(origin + path + "/" + id));
  expect(single.status).toBe(200);
  expect(await single.json()).toEqual({ client: view });
  expect((await mutation("/" + id, "PATCH", { revision: 1, policy: {} })).status).toBe(200);
  const rotated = await mutation("/" + id + "/rotate", "POST", { revision: 2 });
  expect(rotated.headers.get("cache-control")).toBe("no-store");
  expect(await rotated.json()).toMatchObject({ secret: "test-rotated-value" });
  expect((await mutation("/" + id, "DELETE", { revision: 3 })).status).toBe(200);
  const audit = await run(new Request(origin + path + "/" + id + "/audit?before=100"));
  expect(await audit.json()).toEqual({ rows: [], next: null });
  expect(calls).toEqual(["create", "list", "get", "replace", "rotate", "revoke", "audit"]);
});

test("PUT /api/mcpx/clients/:id/identity enforces owner, CSRF headers, and rejects private key fields", async () => {
  const { calls, run } = harness();
  const url = origin + path + "/" + id + "/identity";
  const put = (body: unknown, h = headers, p = owner) =>
    run(new Request(url, { method: "PUT", headers: h, body: JSON.stringify(body) }), p);
  expect(
    (await put({ id_graph_id: "u-" + "a".repeat(64) }, headers, { ...owner, roles: ["orchestrator"] })).status,
  ).toBe(403);
  expect((await put({ id_graph_id: "u-" + "a".repeat(64) }, { ...headers, "x-pm-mcpx-admin": "" })).status).toBe(403);
  expect(
    (await put({ id_graph_id: "u-" + "a".repeat(64) }, { ...headers, origin: "https://evil.invalid" })).status,
  ).toBe(403);
  for (const forbidden of [
    { id_graph_id: "u-" + "a".repeat(64), private_key: "nope" },
    { id_graph_id: "u-" + "a".repeat(64), privateKey: "nope" },
    { id_graph_id: "u-" + "a".repeat(64), seed: "nope" },
    { id_graph_id: "u-" + "a".repeat(64), wrapped_seed_b64: "nope" },
    { id_graph_id: "u-" + "a".repeat(64), d: "nope" },
    { id_graph_id: "u-" + "a".repeat(64), secret: "nope" },
  ]) {
    expect((await put(forbidden)).status).toBe(400);
  }
  expect(calls).toEqual([]);
  const metadata = {
    id_graph_id: "u-" + "b".repeat(64),
    id_public_key: "b".repeat(64),
    id_key_ref: "id_key:" + id,
    identity_created_at: "2026-12-31T08:00:00Z",
  };
  const bound = await put(metadata);
  expect(bound.status).toBe(200);
  expect(await bound.json()).toEqual({ client: { ...view, identity: metadata } });
  const cleared = await put({ clear: true });
  expect(cleared.status).toBe(200);
  expect(await cleared.json()).toEqual({ client: view });
  expect(calls).toEqual(["setIdentity", "setIdentity"]);
});

test("oversized bodies, query pollution and stale management values do not mutate", async () => {
  const { calls, run } = harness();
  const post = (suffix: string, body: string) =>
    run(new Request(origin + path + suffix, { method: "POST", headers, body }));
  expect((await post("", '{"policy":"' + "a".repeat(150 * 1024) + '"}')).status).toBe(400);
  expect((await post("", '{"policy":{},"scope":"all"}')).status).toBe(400);
  expect((await post("/" + id + "/rotate", '{"revision":0}')).status).toBe(400);
  expect((await run(new Request(origin + path + "?after=1&after=2"))).status).toBe(400);
  expect(isMcpxClientAdminPath("/api/agent-credentials")).toBe(false);
  expect(calls).toEqual([]);
});

test("oracle: P1-4 POST/PATCH accept optional validated hostConfig and PUT /api/mcpx/clients/:id/host-config updates hostConfig (400/404/503 fail-closed)", async () => {
  const { calls, run } = harness();
  const validHostConfig = {
    allowAsHost: true,
    expectedCapabilities: ["shell", "opencode"],
    disallowExtraCapabilities: true,
    autoPools: ["builders"],
  };

  // POST with invalid hostConfig -> 400 invalid_host_config before calling registry.create
  const badCreate = await run(
    new Request(origin + path, {
      method: "POST",
      headers,
      body: JSON.stringify({ policy: { name: "Demo" }, hostConfig: { expectedCapabilities: ["../bad"] } }),
    }),
  );
  expect(badCreate.status).toBe(400);
  expect(await badCreate.json()).toEqual({ error: "invalid_host_config" });

  // POST with valid hostConfig -> 201
  const okCreate = await run(
    new Request(origin + path, {
      method: "POST",
      headers,
      body: JSON.stringify({ policy: { name: "Demo" }, hostConfig: validHostConfig }),
    }),
  );
  expect(okCreate.status).toBe(201);

  // PATCH with invalid hostConfig -> 400 invalid_host_config
  const badPatch = await run(
    new Request(`${origin}${path}/${id}`, {
      method: "PATCH",
      headers,
      body: JSON.stringify({ revision: 1, policy: { name: "Demo" }, hostConfig: { unknownField: 1 } }),
    }),
  );
  expect(badPatch.status).toBe(400);
  expect(await badPatch.json()).toEqual({ error: "invalid_host_config" });

  // PATCH with valid hostConfig -> 200
  const okPatch = await run(
    new Request(`${origin}${path}/${id}`, {
      method: "PATCH",
      headers,
      body: JSON.stringify({ revision: 1, policy: { name: "Demo" }, hostConfig: validHostConfig }),
    }),
  );
  expect(okPatch.status).toBe(200);
  expect(await okPatch.json()).toMatchObject({ revision: 2, hostConfig: validHostConfig });

  // PUT /api/mcpx/clients/:id/host-config -> 200, 400 invalid, 404 unknown
  const putUrl = `${origin}${path}/${id}/host-config`;
  const badPut = await run(
    new Request(putUrl, {
      method: "PUT",
      headers,
      body: JSON.stringify({ allowAsHost: "yes" }),
    }),
  );
  expect(badPut.status).toBe(400);
  expect(await badPut.json()).toEqual({ error: "invalid_host_config" });

  const okPut = await run(
    new Request(putUrl, {
      method: "PUT",
      headers,
      body: JSON.stringify(validHostConfig),
    }),
  );
  expect(okPut.status).toBe(200);
  expect(await okPut.json()).toEqual({ client: { ...view, hostConfig: validHostConfig } });

  const unknownId = "mcpx_" + "b".repeat(32);
  const notFoundPut = await run(
    new Request(`${origin}${path}/${unknownId}/host-config`, {
      method: "PUT",
      headers,
      body: JSON.stringify(validHostConfig),
    }),
  );
  expect(notFoundPut.status).toBe(404);
  expect(await notFoundPut.json()).toEqual({ error: "not_found" });

  // 503 when registry does not implement setHostConfig
  const minimalRegistry = {
    canManage: () => true,
    create: async () => null,
    list: async () => [],
    audit: async () => [],
    rotate: async () => null,
    renew: async () => null,
    revoke: async () => null,
    replacePolicy: async () => null,
  };
  const unsupportedPut = await handleMcpxClientAdmin(
    new Request(putUrl, { method: "PUT", headers, body: JSON.stringify(validHostConfig) }),
    owner,
    minimalRegistry,
    origin,
  );
  expect(unsupportedPut.status).toBe(503);
  expect(calls).toEqual(["create", "replace", "setHostConfig", "setHostConfig"]);
});
