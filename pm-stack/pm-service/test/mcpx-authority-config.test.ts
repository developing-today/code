import { Database } from "bun:sqlite";
import { expect, test } from "bun:test";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import type { BrowserOAuthD1Database } from "../src/browser-oauth-storage.ts";
import type { ResolvedPrincipal } from "../src/front-door.ts";
import {
  configuredMcpxAuthorityRegistry,
  configuredMcpxRegistryForPrincipal,
  MCPX_ADMIN_CATALOG,
  type McpxPmConfiguration,
} from "../src/mcpx-client-configuration.ts";
import { MCPX_RESOURCE } from "../src/mcpx-client-registry.ts";
import { McpxClientHostConfigStore } from "../src/mcpx-host-config.ts";
import { McpxManagedAuthority } from "../src/mcpx-managed-authority.ts";
import type { D1DatabaseLike } from "../src/tenant-store/d1.ts";

const PINNED_BINDING = "00000000000000000000000000014969";
const OWNER_ACCOUNT = "acct-live-owner";
const ACCESS_TEAM = "snowy-sun-58a9.cloudflareaccess.com";

function d1Adapter(db: Database): BrowserOAuthD1Database & D1DatabaseLike {
  return {
    prepare(sql: string) {
      const execute = (values: (string | number | null)[]) => ({
        async all<T>() {
          return { success: true, results: db.query(sql).all(...values) as T[] };
        },
        async run() {
          db.query(sql).run(...values);
          return { success: true };
        },
      });
      return {
        bind(...values: (string | number | null)[]) {
          return execute(values);
        },
        async all<T>() {
          return execute([]).all<T>();
        },
        async run() {
          return execute([]).run();
        },
      };
    },
  } as unknown as BrowserOAuthD1Database & D1DatabaseLike;
}

function createTenancyDb(opts?: {
  bindingStatus?: "active" | "superseded";
  accountState?: "active" | "suspended";
  role?: string;
  roleRevoked?: boolean;
}): Database {
  const db = new Database(":memory:");
  db.exec("PRAGMA foreign_keys = ON");
  const tenancyMigrations = join(import.meta.dir, "../../../pkgs/id/hosted-worker/tenancy/migrations");
  for (const file of readdirSync(tenancyMigrations)
    .filter((name) => name.endsWith(".sql"))
    .sort()) {
    db.exec(readFileSync(join(tenancyMigrations, file), "utf8"));
  }
  db.prepare(
    "INSERT INTO account (account_id, sub, email_contact, created_at, state, tier) VALUES (?, ?, NULL, ?, ?, 'free')",
  ).run(OWNER_ACCOUNT, "sub-owner", "2026-01-01T00:00:00Z", opts?.accountState ?? "active");
  db.prepare("INSERT INTO binding (binding_id, account_id, iroh_id, status, bound_at) VALUES (?, ?, ?, ?, ?)").run(
    PINNED_BINDING,
    OWNER_ACCOUNT,
    "a".repeat(64),
    opts?.bindingStatus ?? "active",
    "2026-01-01T00:00:00Z",
  );
  if (opts?.role !== "none") {
    db.prepare(
      "INSERT INTO role_grant (binding_id, role, scope, granted_at, granted_by, revoked_at) VALUES (?, ?, ?, ?, ?, ?)",
    ).run(
      PINNED_BINDING,
      opts?.role ?? "owner",
      "*",
      "2026-01-01T00:00:00Z",
      PINNED_BINDING,
      opts?.roleRevoked ? "2026-02-01T00:00:00Z" : null,
    );
  }
  return db;
}

function createAuthDb(): Database {
  const db = new Database(":memory:");
  const migration0005 = readFileSync(join(import.meta.dir, "../migrations/0005_mcpx_ensure_tables.sql"), "utf8");
  db.exec(migration0005);
  return db;
}

const cfAccessOwner: ResolvedPrincipal = {
  accountId: OWNER_ACCOUNT,
  bindingId: PINNED_BINDING,
  roles: ["owner"],
  providerSub: "cf-owner-sub",
  issuer: `https://${ACCESS_TEAM}`,
  tokenId: "cf-jwt-jti",
  authMethod: "cf-access",
};

const googleOwner: ResolvedPrincipal = {
  accountId: OWNER_ACCOUNT,
  bindingId: PINNED_BINDING,
  roles: ["owner"],
  providerSub: "google-owner-sub",
  issuer: "https://accounts.google.com",
  tokenId: "google-session",
};

test("oracle: configuredMcpxAuthorityRegistry honors explicit PM_MCPX_OWNER_* pin and fails closed on partial pin or disabled authority", async () => {
  // Oracle: explicit Google-owner pin preserves strict ownership; partial pin or disabled authority fails closed.
  const authDb = d1Adapter(createAuthDb());
  const explicitEnv: McpxPmConfiguration = {
    PM_AUTH_DB: authDb,
    PM_MCPX_MANAGEMENT: "enabled",
    PM_MCPX_AUTHORITY: "enabled",
    PM_OAUTH_ISSUER: "https://accounts.google.com",
    PM_MCPX_OWNER_ACCOUNT: OWNER_ACCOUNT,
    PM_MCPX_OWNER_BINDING: PINNED_BINDING,
    PM_MCPX_OWNER_SUB: "google-owner-sub",
  };

  const explicitReg = await configuredMcpxAuthorityRegistry(explicitEnv);
  expect(explicitReg).not.toBeNull();
  expect(explicitReg!.canManage(googleOwner)).toBe(true);

  // Disabled authority fails closed even with explicit owner vars
  expect(await configuredMcpxAuthorityRegistry({ ...explicitEnv, PM_MCPX_AUTHORITY: "disabled" })).toBeNull();
  expect(await configuredMcpxAuthorityRegistry({ ...explicitEnv, PM_MCPX_AUTHORITY: undefined })).toBeNull();

  // Partial PM_MCPX_OWNER_* fails closed even if TENANCY_DB + PM_BROWSER_BINDING_ID are valid
  const tenancyDb = d1Adapter(createTenancyDb());
  for (const partial of [
    { PM_MCPX_OWNER_ACCOUNT: OWNER_ACCOUNT },
    { PM_MCPX_OWNER_BINDING: PINNED_BINDING },
    { PM_MCPX_OWNER_SUB: "google-owner-sub" },
    { PM_MCPX_OWNER_ACCOUNT: OWNER_ACCOUNT, PM_MCPX_OWNER_BINDING: PINNED_BINDING },
  ]) {
    const reg = await configuredMcpxAuthorityRegistry({
      PM_AUTH_DB: authDb,
      TENANCY_DB: tenancyDb,
      PM_MCPX_MANAGEMENT: "enabled",
      PM_MCPX_AUTHORITY: "enabled",
      PM_BROWSER_BINDING_ID: PINNED_BINDING,
      PM_OAUTH_ISSUER: "https://accounts.google.com",
      ...partial,
    });
    expect(reg, `partial owner vars ${JSON.stringify(partial)} must fail closed`).toBeNull();
  }
});

test("oracle: live production config (PM_MCPX_OWNER_* unset) resolves authority-only registry via TENANCY_DB so exchange/discover/authorize and host checkin succeed while canManage() is always false", async () => {
  // Oracle: pm-service wrangler.toml binds PM_AUTH_DB + TENANCY_DB + PM_BROWSER_BINDING_ID + PM_MCPX_AUTHORITY="enabled"
  // without PM_MCPX_OWNER_* vars; McpxPrivateAuthority must authenticate clients minted via Cloudflare Access without 503.
  const authSqlite = createAuthDb();
  const authDb = d1Adapter(authSqlite);
  const tenancyDb = d1Adapter(createTenancyDb());

  const liveEnv: McpxPmConfiguration = {
    PM_AUTH_DB: authDb,
    TENANCY_DB: tenancyDb,
    PM_BROWSER_BINDING_ID: PINNED_BINDING,
    ACCESS_TEAM_DOMAIN: ACCESS_TEAM,
    PM_OAUTH_ISSUER: "https://accounts.google.com",
    PM_MCPX_MANAGEMENT: "enabled",
    PM_MCPX_AUTHORITY: "enabled",
  };

  // 1. Authority registry resolves cleanly and CANNOT be abused for browser management
  const authRegistry = await configuredMcpxAuthorityRegistry(liveEnv);
  expect(authRegistry).not.toBeNull();
  expect(authRegistry!.canManage(cfAccessOwner)).toBe(false);
  expect(authRegistry!.canManage(googleOwner)).toBe(false);

  const authority = new McpxManagedAuthority(authDb, authRegistry!, MCPX_ADMIN_CATALOG);

  // 2. Invalid credentials return "invalid_client" (NOT "unavailable" / 503!)
  const badEx = await authority.exchange("mcpx_" + "0".repeat(32), "A".repeat(43), MCPX_RESOURCE);
  expect(badEx).toEqual({ ok: false, reason: "invalid_client" });

  // 3. Mint a host-enabled client via Cloudflare Access browser registry (configuredMcpxRegistryForPrincipal)
  const browserRegistry = configuredMcpxRegistryForPrincipal(liveEnv, cfAccessOwner);
  expect(browserRegistry).not.toBeNull();
  const created = await browserRegistry!.create(
    cfAccessOwner,
    {
      name: "Live CF Access Host Client",
      scopes: ["launchpad:catalog:read"],
      aliases: [
        {
          name: "catalog_search",
          tool: "launchpad.catalog.search",
          params: { query: { kind: "forward" } },
        },
      ],
    },
    3600,
    {
      allowAsHost: true,
      expectedCapabilities: ["shell", "opencode"],
      disallowExtraCapabilities: false,
      autoPools: ["builders"],
    },
  );
  expect(created).not.toBeNull();

  // 4. Full authority lifecycle: exchange() -> discover() -> authorize()
  const ex = await authority.exchange(created!.client.clientId, created!.secret, MCPX_RESOURCE);
  expect(ex.ok).toBe(true);
  if (!ex.ok) throw new Error(ex.reason);

  const disc = await authority.discover(ex.accessToken, MCPX_RESOURCE);
  expect(disc).toEqual({
    ok: true,
    aliases: ["catalog_search"],
    tools: [{ alias: "catalog_search", tool: "launchpad.catalog.search", params: ["query"] }],
  });

  const authz = await authority.authorize(ex.accessToken, MCPX_RESOURCE, "catalog_search", { query: "pm" });
  expect(authz.ok).toBe(true);
  if (!authz.ok) throw new Error(authz.reason);
  expect(authz.clientId).toBe(created!.client.clientId);
  expect(authz.tool).toBe("launchpad.catalog.search");

  // 5. Host client checkin flow: authenticate() + McpxClientHostConfigStore.get()
  const grant = await authRegistry!.authenticate(created!.client.clientId, created!.secret, MCPX_RESOURCE);
  expect(grant).not.toBeNull();
  const hostConfig = await new McpxClientHostConfigStore(authDb).get(grant!.clientId);
  expect(hostConfig).toEqual({
    allowAsHost: true,
    expectedCapabilities: ["shell", "opencode"],
    disallowExtraCapabilities: false,
    autoPools: ["builders"],
  });

  // 6. Plain non-host client authenticates but has no allowAsHost config (host_not_allowed -> 403)
  const plain = await browserRegistry!.create(
    cfAccessOwner,
    {
      name: "Plain MCP Client",
      scopes: ["launchpad:catalog:read"],
      aliases: [
        {
          name: "catalog_search",
          tool: "launchpad.catalog.search",
          params: { query: { kind: "forward" } },
        },
      ],
    },
    3600,
  );
  expect(plain).not.toBeNull();
  const plainGrant = await authRegistry!.authenticate(plain!.client.clientId, plain!.secret, MCPX_RESOURCE);
  expect(plainGrant).not.toBeNull();
  const plainHostCfg = await new McpxClientHostConfigStore(authDb).get(plainGrant!.clientId);
  expect(plainHostCfg).toBeNull();
});

test("oracle: configuredMcpxAuthorityRegistry fails closed on missing bindings, inactive binding/account, non-owner role, empty binding id, or DB error", async () => {
  // Oracle: fail-closed security invariant — any missing/inactive/non-owner tenancy state returns null.
  const authDb = d1Adapter(createAuthDb());
  const validTenancy = d1Adapter(createTenancyDb());
  const base: McpxPmConfiguration = {
    PM_AUTH_DB: authDb,
    TENANCY_DB: validTenancy,
    PM_BROWSER_BINDING_ID: PINNED_BINDING,
    PM_MCPX_AUTHORITY: "enabled",
  };

  expect(await configuredMcpxAuthorityRegistry({ ...base, TENANCY_DB: undefined })).toBeNull();
  expect(await configuredMcpxAuthorityRegistry({ ...base, PM_AUTH_DB: undefined })).toBeNull();
  expect(await configuredMcpxAuthorityRegistry({ ...base, PM_BROWSER_BINDING_ID: "" })).toBeNull();
  expect(await configuredMcpxAuthorityRegistry({ ...base, PM_BROWSER_BINDING_ID: "   " })).toBeNull();
  expect(await configuredMcpxAuthorityRegistry({ ...base, PM_BROWSER_BINDING_ID: "unknown-binding" })).toBeNull();
  expect(await configuredMcpxAuthorityRegistry({ ...base, PM_MCPX_AUTHORITY: "disabled" })).toBeNull();
  expect(await configuredMcpxAuthorityRegistry({ ...base, PM_MCPX_AUTHORITY: undefined })).toBeNull();

  // Inactive binding
  expect(
    await configuredMcpxAuthorityRegistry({
      ...base,
      TENANCY_DB: d1Adapter(createTenancyDb({ bindingStatus: "superseded" })),
    }),
  ).toBeNull();

  // Inactive account
  expect(
    await configuredMcpxAuthorityRegistry({
      ...base,
      TENANCY_DB: d1Adapter(createTenancyDb({ accountState: "suspended" })),
    }),
  ).toBeNull();

  // Non-owner role (orchestrator / agent / none) and revoked owner role
  for (const opts of [
    { role: "orchestrator" },
    { role: "agent" },
    { role: "read-only" },
    { role: "none" },
    { role: "owner", roleRevoked: true },
  ]) {
    expect(
      await configuredMcpxAuthorityRegistry({
        ...base,
        TENANCY_DB: d1Adapter(createTenancyDb(opts)),
      }),
      `tenancy opts ${JSON.stringify(opts)} must fail closed`,
    ).toBeNull();
  }

  // Throwing TENANCY_DB fails closed without throwing
  const throwingTenancy: D1DatabaseLike = {
    prepare() {
      throw new Error("D1 unavailable");
    },
  };
  expect(await configuredMcpxAuthorityRegistry({ ...base, TENANCY_DB: throwingTenancy })).toBeNull();
});

test("oracle: migration 0005_mcpx_ensure_tables.sql is 100% idempotent on fresh DBs and DBs with 0002..0004 applied", () => {
  // Oracle: 0005 must create all 6 tables, 4 indexes, and 2 triggers cleanly twice on a fresh DB
  // and cleanly after 0002 + 0003 + 0004 without SQL errors.
  const migrationsDir = join(import.meta.dir, "../migrations");
  const sql0002 = readFileSync(join(migrationsDir, "0002_mcpx_clients.sql"), "utf8");
  const sql0003 = readFileSync(join(migrationsDir, "0003_mcpx_access_tokens.sql"), "utf8");
  const sql0004 = readFileSync(join(migrationsDir, "0004_mcpx_client_identity.sql"), "utf8");
  const sql0005 = readFileSync(join(migrationsDir, "0005_mcpx_ensure_tables.sql"), "utf8");

  const expectedTables = [
    "pm_mcpx_client",
    "pm_mcpx_client_audit",
    "pm_mcpx_access_token",
    "pm_mcpx_client_identity",
    "pm_mcpx_client_host_config",
    "pm_enroll_links",
  ];
  const expectedIndexes = [
    "pm_mcpx_client_owner_idx",
    "pm_mcpx_client_audit_idx",
    "pm_mcpx_access_token_client_idx",
    "pm_mcpx_access_token_expiry_idx",
  ];
  const expectedTriggers = ["pm_mcpx_client_create_audit", "pm_mcpx_client_update_audit"];

  const inspectObjects = (db: Database, type: "table" | "index" | "trigger") =>
    (db.query("SELECT name FROM sqlite_master WHERE type = ?").all(type) as Array<{ name: string }>).map((r) => r.name);

  // Case 1: Fresh DB, run 0005 twice
  const freshDb = new Database(":memory:");
  expect(() => freshDb.exec(sql0005)).not.toThrow();
  expect(() => freshDb.exec(sql0005)).not.toThrow();
  for (const t of expectedTables) expect(inspectObjects(freshDb, "table")).toContain(t);
  for (const i of expectedIndexes) expect(inspectObjects(freshDb, "index")).toContain(i);
  for (const tr of expectedTriggers) expect(inspectObjects(freshDb, "trigger")).toContain(tr);

  // Case 2: Existing DB with 0002 + 0003 + 0004 already applied, then run 0005 twice
  const existingDb = new Database(":memory:");
  existingDb.exec(sql0002);
  existingDb.exec(sql0003);
  existingDb.exec(sql0004);
  expect(() => existingDb.exec(sql0005)).not.toThrow();
  expect(() => existingDb.exec(sql0005)).not.toThrow();
  for (const t of expectedTables) expect(inspectObjects(existingDb, "table")).toContain(t);
  for (const i of expectedIndexes) expect(inspectObjects(existingDb, "index")).toContain(i);
  for (const tr of expectedTriggers) expect(inspectObjects(existingDb, "trigger")).toContain(tr);
});
