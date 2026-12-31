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
    scopes: ["fleet:read", "launchpad:catalog:read"],
    capabilities: ["fleet.repo.pulls.list"],
    repos: ["developing-today/code"],
    expiresAt: 1800000300,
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

test("oracle: MAX_AUTHZ_SCOPES (96) allows up to 96 scope clients and rejects 97", async () => {
  const { MAX_AUTHZ_SCOPES } = await import("../../../pkgs/hosted-primitives/src/authz.ts");
  expect(MAX_AUTHZ_SCOPES).toBe(96);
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
  if (ex64.ok) expect(ex64.scopes).toHaveLength(MAX_AUTHZ_SCOPES);

  const ex65 = await authority.exchange(client64.client.clientId, client64.secret, MCPX_RESOURCE, overMaxScopes);
  expect(ex65).toEqual({ ok: false, reason: "invalid_scope" });
  expect(await registry.create(owner, makePolicy(overMaxScopes), 900)).toBeNull();
});

async function setupCustom(customCatalog: Catalog, customPolicy: unknown, ttl = 900) {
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
  const registry = new McpxClientRegistry(adapter, { ...owner, issuer: owner.issuer! }, customCatalog, () => clock);
  const issued = (await registry.create(owner, customPolicy, ttl))!;
  const authority = new McpxManagedAuthority(adapter, registry, customCatalog, () => clock);
  return {
    db,
    registry,
    authority,
    clock: () => clock,
    advance: (n: number) => {
      clock += n;
    },
    id: issued.client.clientId,
    secret: issued.secret,
  };
}

test("oracle: authorize() returns authoritative repos for fixed, one_of, forward, default, and repo-less aliases", async () => {
  const customCatalog: Catalog = new Map([
    ["fleet.repo.pulls.list", { scopes: ["fleet:read"], params: ["repo", "limit"], required: ["repo"] }],
    ["fleet.repo.issues.list", { scopes: ["fleet:read"], params: ["repo"], required: ["repo"] }],
    ["fleet.repo.branches.list", { scopes: ["fleet:read"], params: ["repo"], required: ["repo"] }],
    ["fleet.repo.commits.list", { scopes: ["fleet:read"], params: ["repo"], required: ["repo"] }],
    ["launchpad.catalog.search", { scopes: ["launchpad:catalog:read"], params: ["query"], required: [] }],
  ]);
  const customPolicy = {
    name: "Repo rule coverage",
    scopes: ["fleet:read", "launchpad:catalog:read"],
    aliases: [
      {
        name: "pulls_fixed",
        tool: "fleet.repo.pulls.list",
        params: { repo: { kind: "fixed", value: "developing-today/code" } },
      },
      {
        name: "issues_one_of",
        tool: "fleet.repo.issues.list",
        params: { repo: { kind: "one_of", values: ["developing-today/code", "developing-today/docs", "not-a-repo"] } },
      },
      {
        name: "branches_forward",
        tool: "fleet.repo.branches.list",
        params: { repo: { kind: "forward" } },
      },
      {
        name: "commits_default",
        tool: "fleet.repo.commits.list",
        params: { repo: { kind: "default", value: "developing-today/code" } },
      },
      {
        name: "app_search",
        tool: "launchpad.catalog.search",
        params: { query: { kind: "forward" } },
      },
    ],
  };

  const { authority, id, secret } = await setupCustom(customCatalog, customPolicy, 120);
  const ex = await authority.exchange(id, secret, MCPX_RESOURCE);
  if (!ex.ok) throw new Error(ex.reason);

  // fixed rule
  const fixedRes = await authority.authorize(ex.accessToken, MCPX_RESOURCE, "pulls_fixed", {});
  expect(fixedRes).toEqual({
    ok: true,
    clientId: id,
    alias: "pulls_fixed",
    tool: "fleet.repo.pulls.list",
    args: { repo: "developing-today/code" },
    scopes: ["fleet:read", "launchpad:catalog:read"],
    capabilities: ["fleet.repo.pulls.list"],
    repos: ["developing-today/code"],
    expiresAt: 1800000120,
  });

  // one_of rule returns valid owner/repo allowlist entries (filters invalid entries)
  const oneOfRes = await authority.authorize(ex.accessToken, MCPX_RESOURCE, "issues_one_of", {
    repo: "developing-today/docs",
  });
  expect(oneOfRes).toMatchObject({
    ok: true,
    capabilities: ["fleet.repo.issues.list"],
    repos: ["developing-today/code", "developing-today/docs"],
    expiresAt: 1800000120,
  });

  // forward rule returns routed repo when valid owner/repo
  const forwardValid = await authority.authorize(ex.accessToken, MCPX_RESOURCE, "branches_forward", {
    repo: "developing-today/app",
  });
  expect(forwardValid).toMatchObject({
    ok: true,
    capabilities: ["fleet.repo.branches.list"],
    repos: ["developing-today/app"],
    expiresAt: 1800000120,
  });

  // forward rule returns empty repos when routed repo is malformed/wildcard
  const forwardBad = await authority.authorize(ex.accessToken, MCPX_RESOURCE, "branches_forward", {
    repo: "developing-today/*",
  });
  expect(forwardBad).toMatchObject({
    ok: true,
    capabilities: ["fleet.repo.branches.list"],
    repos: [],
  });
  const forwardTraversal = await authority.authorize(ex.accessToken, MCPX_RESOURCE, "branches_forward", {
    repo: "developing-today/..",
  });
  expect(forwardTraversal).toMatchObject({
    ok: true,
    capabilities: ["fleet.repo.branches.list"],
    repos: [],
  });

  // default rule returns default repo when omitted, and supplied repo when valid
  const defaultOmitted = await authority.authorize(ex.accessToken, MCPX_RESOURCE, "commits_default", {});
  expect(defaultOmitted).toMatchObject({
    ok: true,
    capabilities: ["fleet.repo.commits.list"],
    repos: ["developing-today/code"],
  });
  const defaultSupplied = await authority.authorize(ex.accessToken, MCPX_RESOURCE, "commits_default", {
    repo: "developing-today/infra",
  });
  expect(defaultSupplied).toMatchObject({
    ok: true,
    capabilities: ["fleet.repo.commits.list"],
    repos: ["developing-today/infra"],
  });

  // repo-less alias returns empty repos array
  const noRepo = await authority.authorize(ex.accessToken, MCPX_RESOURCE, "app_search", { query: "pm" });
  expect(noRepo).toMatchObject({
    ok: true,
    capabilities: ["launchpad.catalog.search"],
    repos: [],
  });
});

test("oracle: authorize() extracts tenant only when exactly one concrete tenant:<id> scope is present and intersects scopes with policy", async () => {
  const tenantCatalog: Catalog = new Map([
    ["svc.read", { scopes: ["fleet:read", "tenant:alpha"], params: [], required: [] }],
    ["svc.multi", { scopes: ["fleet:read", "tenant:alpha", "tenant:beta"], params: [], required: [] }],
    ["svc.any", { scopes: ["fleet:read"], params: [], required: [] }],
  ]);

  // Single concrete tenant:<id>
  const single = await setupCustom(
    tenantCatalog,
    {
      name: "Single tenant",
      scopes: ["fleet:read", "tenant:alpha"],
      aliases: [{ name: "read_alpha", tool: "svc.read", params: {} }],
    },
    900,
  );
  const singleEx = await single.authority.exchange(single.id, single.secret, MCPX_RESOURCE);
  if (!singleEx.ok) throw new Error(singleEx.reason);
  const singleAuth = await single.authority.authorize(singleEx.accessToken, MCPX_RESOURCE, "read_alpha", {});
  expect(singleAuth).toEqual({
    ok: true,
    clientId: single.id,
    alias: "read_alpha",
    tool: "svc.read",
    args: {},
    scopes: ["fleet:read", "tenant:alpha"],
    capabilities: ["svc.read"],
    repos: [],
    tenant: "alpha",
    expiresAt: 1800000300,
  });

  // Multiple concrete tenant:<id> scopes -> tenant omitted
  const multi = await setupCustom(
    tenantCatalog,
    {
      name: "Multi tenant",
      scopes: ["fleet:read", "tenant:alpha", "tenant:beta"],
      aliases: [{ name: "read_multi", tool: "svc.multi", params: {} }],
    },
    900,
  );
  const multiEx = await multi.authority.exchange(multi.id, multi.secret, MCPX_RESOURCE);
  if (!multiEx.ok) throw new Error(multiEx.reason);
  const multiAuth = await multi.authority.authorize(multiEx.accessToken, MCPX_RESOURCE, "read_multi", {});
  expect(multiAuth.ok).toBe(true);
  if (multiAuth.ok) {
    expect(multiAuth.tenant).toBeUndefined();
    expect("tenant" in multiAuth).toBe(false);
    expect(multiAuth.scopes).toEqual(["fleet:read", "tenant:alpha", "tenant:beta"]);
  }

  // Scope intersection with live policy: a stale token scope not in policy.scopes is excluded
  const narrow = await setupCustom(
    tenantCatalog,
    {
      name: "Scope intersect",
      scopes: ["fleet:read"],
      aliases: [{ name: "read_any", tool: "svc.any", params: {} }],
    },
    900,
  );
  const narrowEx = await narrow.authority.exchange(narrow.id, narrow.secret, MCPX_RESOURCE);
  if (!narrowEx.ok) throw new Error(narrowEx.reason);
  narrow.db
    .query("UPDATE pm_mcpx_access_token SET scopes_json = ? WHERE client_id = ?")
    .run(JSON.stringify(["fleet:read", "tenant:alpha"]), narrow.id);
  const intersectAuth = await narrow.authority.authorize(narrowEx.accessToken, MCPX_RESOURCE, "read_any", {});
  expect(intersectAuth.ok).toBe(true);
  if (intersectAuth.ok) {
    expect(intersectAuth.scopes).toEqual(["fleet:read"]);
    expect("tenant" in intersectAuth).toBe(false);
    expect(intersectAuth.expiresAt).toBe(1800000300);
  }
});
