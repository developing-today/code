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
    async replacePolicy() {
      calls.push("replace");
      return { ...view, revision: 2 };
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
  expect((await put({ id_graph_id: "u-" + "a".repeat(64) }, headers, { ...owner, roles: ["orchestrator"] })).status).toBe(403);
  expect((await put({ id_graph_id: "u-" + "a".repeat(64) }, { ...headers, "x-pm-mcpx-admin": "" })).status).toBe(403);
  expect((await put({ id_graph_id: "u-" + "a".repeat(64) }, { ...headers, origin: "https://evil.invalid" })).status).toBe(403);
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
