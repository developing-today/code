import { Database } from "bun:sqlite";
import { expect, test } from "bun:test";
import type { BrowserOAuthD1Database } from "../src/browser-oauth-storage.ts";
import type { ResolvedPrincipal } from "../src/front-door.ts";
import type { Catalog } from "../src/mcpx-client-policy.ts";
import { McpxClientRegistry, MCPX_RESOURCE } from "../src/mcpx-client-registry.ts";
import { McpxManagedAuthority } from "../src/mcpx-managed-authority.ts";

const migrations = await Promise.all(
  ["0002_mcpx_clients.sql", "0003_mcpx_access_tokens.sql"].map((path) =>
    Bun.file(new URL("../migrations/" + path, import.meta.url)).text(),
  ),
);
const owner: ResolvedPrincipal = {
  accountId: "owner",
  bindingId: "tenant",
  issuer: "https://accounts.google.com",
  providerSub: "owner-sub",
  tokenId: "cookie-identity",
  roles: ["owner"],
};
const catalog: Catalog = new Map([
  ["fleet.repo.pulls.list", { scopes: ["fleet:read"], params: ["repo", "limit"], required: ["repo"] }],
  ["launchpad.catalog.search", { scopes: ["launchpad:catalog:read"], params: ["query"], required: [] }],
]);
const policy = {
  name: "Check builds",
  scopes: ["fleet:read", "launchpad:catalog:read"],
  aliases: [
    {
      name: "code_pulls",
      tool: "fleet.repo.pulls.list",
      params: {
        repo: { kind: "fixed", value: "developing-today/code" },
        limit: { kind: "default", value: 10 },
      },
    },
    { name: "app_search", tool: "launchpad.catalog.search", params: { query: { kind: "forward" } } },
  ],
};
async function setup(ttl = 900) {
  let clock = 1800000000;
  const db = new Database(":memory:");
  for (const sql of migrations) db.exec(sql);
  const adapter = {
    prepare(sql: string) {
      return {
        bind(...values: (string | number | null)[]) {
          return {
            async all<T>() {
              return { success: true, results: db.query(sql).all(...values) as T[] };
            },
          };
        },
      };
    },
  } as BrowserOAuthD1Database;
  const registry = new McpxClientRegistry(adapter, { ...owner, issuer: owner.issuer! }, catalog, () => clock);
  const issued = (await registry.create(owner, policy, ttl))!;
  const authority = new McpxManagedAuthority(adapter, registry, catalog, () => clock);
  return {
    db,
    registry,
    authority,
    advance: (n: number) => {
      clock += n;
    },
    id: issued.client.clientId,
    secret: issued.secret,
  };
}
test("only exact resource credentials issue bounded, optionally narrower grants; store no raw bearer", async () => {
  const { authority, db, id, secret } = await setup(80);
  expect(await authority.exchange(id, secret, "https://other.invalid/mcp")).toEqual({
    ok: false,
    reason: "invalid_client",
  });
  expect(await authority.exchange(id, "a".repeat(43), MCPX_RESOURCE)).toEqual({ ok: false, reason: "invalid_client" });
  expect(await authority.exchange(id, secret, MCPX_RESOURCE, ["fleet:pr:merge"])).toEqual({
    ok: false,
    reason: "invalid_scope",
  });
  const granted = await authority.exchange(id, secret, MCPX_RESOURCE, ["launchpad:catalog:read"]);
  if (!granted.ok) throw new Error(granted.reason);
  expect(granted).toMatchObject({ expiresIn: 80, tokenType: "Bearer", scopes: ["launchpad:catalog:read"] });
  expect(JSON.stringify(db.query("SELECT * FROM pm_mcpx_access_token").all())).not.toContain(granted.accessToken);
  expect(await authority.discover(granted.accessToken, MCPX_RESOURCE)).toEqual({
    ok: true,
    aliases: ["app_search"],
    tools: [{ alias: "app_search", tool: "launchpad.catalog.search", params: ["query"] }],
  });
  expect(await authority.authorize(granted.accessToken, MCPX_RESOURCE, "code_pulls", {})).toEqual({
    ok: false,
    reason: "not_allowed",
  });
  expect(await authority.discover(granted.accessToken, "https://other.invalid/mcp")).toEqual({
    ok: false,
    reason: "invalid_token",
  });
});
test("alias/preset constraints are checked and only accepted metadata or a redacted denial is logged", async () => {
  const { authority, registry, id, secret } = await setup();
  const granted = await authority.exchange(id, secret, MCPX_RESOURCE);
  if (!granted.ok) throw new Error(granted.reason);
  const b = granted.accessToken;
  const denied = "must-not-record-this";
  expect(await authority.authorize(b, MCPX_RESOURCE, "fleet.repo.pulls.list", {})).toEqual({
    ok: false,
    reason: "not_allowed",
  });
  expect(await authority.authorize(b, MCPX_RESOURCE, denied, { query: "private-input" })).toEqual({
    ok: false,
    reason: "not_allowed",
  });
  expect(await authority.authorize(b, MCPX_RESOURCE, "code_pulls", { repo: "other/project" })).toEqual({
    ok: false,
    reason: "invalid_arguments",
  });
  expect(await authority.authorize(b, MCPX_RESOURCE, "code_pulls", {})).toEqual({
    ok: true,
    clientId: id,
    alias: "code_pulls",
    tool: "fleet.repo.pulls.list",
    args: { repo: "developing-today/code", limit: 10 },
  });
  const audit = (await registry.audit(owner, id))!;
  expect(audit.slice(0, 2)).toMatchObject([
    { alias: "code_pulls", outcome: "allowed" },
    { alias: null, outcome: "denied" },
  ]);
  for (const value of [denied, "private-input", "other/project", secret, b])
    expect(JSON.stringify(audit)).not.toContain(value);
});
test("rotating, revoking, and reaching token TTL refuse even already issued tokens", async () => {
  const { authority, registry, id, secret, advance } = await setup();
  const initial = await authority.exchange(id, secret, MCPX_RESOURCE);
  if (!initial.ok) throw new Error(initial.reason);
  const rotated = (await registry.rotate(owner, id, 1))!;
  expect(await authority.discover(initial.accessToken, MCPX_RESOURCE)).toEqual({ ok: false, reason: "invalid_token" });
  const token = await authority.exchange(id, rotated.secret, MCPX_RESOURCE);
  if (!token.ok) throw new Error(token.reason);
  advance(300);
  expect(await authority.discover(token.accessToken, MCPX_RESOURCE)).toEqual({ ok: false, reason: "invalid_token" });
  expect(await authority.pruneExpired()).toBe(2);
  const final = await authority.exchange(id, rotated.secret, MCPX_RESOURCE);
  if (!final.ok) throw new Error(final.reason);
  await registry.revoke(owner, id, 2);
  expect(await authority.authorize(final.accessToken, MCPX_RESOURCE, "app_search", {})).toEqual({
    ok: false,
    reason: "invalid_token",
  });
});
test("active concurrent grants are capped and audit storage failure denies invoking a provider", async () => {
  const { authority, db, id, secret } = await setup();
  const attempts = await Promise.all(Array.from({ length: 16 }, () => authority.exchange(id, secret, MCPX_RESOURCE)));
  const grants = attempts.filter((x) => x.ok);
  expect(grants).toHaveLength(12);
  db.exec("DROP TABLE pm_mcpx_client_audit");
  const token = grants[0];
  if (!token.ok) throw new Error(token.reason);
  expect(await authority.authorize(token.accessToken, MCPX_RESOURCE, "app_search", {})).toEqual({
    ok: false,
    reason: "unavailable",
  });
});

test("oracle: MAX_AUTHZ_SCOPES (64) allows 33-64 scope clients and rejects 65", async () => {
  const { MAX_AUTHZ_SCOPES } = await import("../../../pkgs/hosted-primitives/src/authz.ts");
  expect(MAX_AUTHZ_SCOPES).toBe(64);
  const manyScopes = Array.from({ length: 40 }, (_, i) => `svc:read:${i}`);
  const exactMaxScopes = Array.from({ length: MAX_AUTHZ_SCOPES }, (_, i) => `svc:read:${i}`);
  const overMaxScopes = Array.from({ length: MAX_AUTHZ_SCOPES + 1 }, (_, i) => `svc:read:${i}`);

  const bigCatalog: Catalog = new Map(
    overMaxScopes.map((scope, i) => [`svc.tool.${i}`, { scopes: [scope], params: [], required: [] }]),
  );
  const makePolicy = (scopes: string[]) => ({
    name: "Big client",
    scopes,
    aliases: scopes.map((scope, i) => ({ name: `alias_${i}`, tool: `svc.tool.${i}`, params: {} })),
  });

  let clock = 1800000000;
  const db = new Database(":memory:");
  for (const sql of migrations) db.exec(sql);
  const adapter = {
    prepare(sql: string) {
      return {
        bind(...values: (string | number | null)[]) {
          return {
            async all<T>() {
              return { success: true, results: db.query(sql).all(...values) as T[] };
            },
          };
        },
      };
    },
  } as BrowserOAuthD1Database;
  const registry = new McpxClientRegistry(adapter, { ...owner, issuer: owner.issuer! }, bigCatalog, () => clock);
  const authority = new McpxManagedAuthority(adapter, registry, bigCatalog, () => clock);

  const client40 = (await registry.create(owner, makePolicy(manyScopes), 900))!;
  const ex40 = await authority.exchange(client40.client.clientId, client40.secret, MCPX_RESOURCE, manyScopes);
  expect(ex40.ok).toBe(true);
  if (ex40.ok) expect(ex40.scopes).toHaveLength(40);

  const client64 = (await registry.create(owner, makePolicy(exactMaxScopes), 900))!;
  const ex64 = await authority.exchange(client64.client.clientId, client64.secret, MCPX_RESOURCE, exactMaxScopes);
  expect(ex64.ok).toBe(true);
  if (ex64.ok) expect(ex64.scopes).toHaveLength(64);

  const ex65 = await authority.exchange(client64.client.clientId, client64.secret, MCPX_RESOURCE, overMaxScopes);
  expect(ex65).toEqual({ ok: false, reason: "invalid_scope" });
  expect(await registry.create(owner, makePolicy(overMaxScopes), 900)).toBeNull();
});
