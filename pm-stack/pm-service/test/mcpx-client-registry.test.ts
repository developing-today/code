import { Database } from "bun:sqlite";
import { expect, test } from "bun:test";
import { MCPX_RESOURCE, McpxClientRegistry } from "../src/mcpx-client-registry.ts";
import type { ResolvedPrincipal } from "../src/front-door.ts";
import type { BrowserOAuthD1Database } from "../src/browser-oauth-storage.ts";
import type { Catalog } from "../src/mcpx-client-policy.ts";

const migration = await Bun.file(new URL("../migrations/0002_mcpx_clients.sql", import.meta.url)).text();
const identityMigration = await Bun.file(
  new URL("../migrations/0004_mcpx_client_identity.sql", import.meta.url),
).text();
const owner = {
  accountId: "owner-account",
  bindingId: "owner-binding",
  issuer: "https://example.invalid",
  providerSub: "trusted-subject",
};
const principal: ResolvedPrincipal = { ...owner, roles: ["owner"], tokenId: "not-a-recorded-session-id" };
const catalog: Catalog = new Map([
  ["fleet.status", { scopes: ["fleet:read"], params: ["handle"], required: ["handle"] }],
]);
const policy = {
  name: "Build observer",
  scopes: ["fleet:read"],
  aliases: [{ name: "observe_build", tool: "fleet.status", params: { handle: { kind: "forward" } } }],
};
function setup() {
  const db = new Database(":memory:");
  db.exec(migration);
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
  let now = 1800000000;
  return {
    db,
    adapter,
    registry: new McpxClientRegistry(adapter, owner, catalog, () => now),
    advance: (n: number) => {
      now += n;
    },
  };
}

test("the exact verified owner can issue and see metadata; others and wrong resource cannot", async () => {
  const { db, registry } = setup();
  for (const other of [
    { ...principal, providerSub: "different" },
    { ...principal, issuer: "https://other.invalid" },
    { ...principal, bindingId: "different" },
    { ...principal, accountId: "different" },
    { ...principal, roles: ["orchestrator"] as const },
  ]) {
    expect(await registry.create(other as ResolvedPrincipal, policy)).toBeNull();
    expect(await registry.list(other as ResolvedPrincipal)).toBeNull();
  }
  expect(await registry.create(principal, { ...policy, scopes: ["fleet:*"] })).toBeNull();
  expect(await registry.create(principal, policy, 365 * 86400 + 1)).toBeNull();
  expect((await registry.create(principal, policy, 90 * 86400))!.client.expiresAt).toBe(1800000000 + 90 * 86400);
  const issued = (await registry.create(principal, policy))!;
  const id = issued.client.clientId;
  expect(issued.secret.length).toBe(43);
  expect(JSON.stringify(db.query("SELECT * FROM pm_mcpx_client").all())).not.toContain(issued.secret);
  expect(JSON.stringify(await registry.list(principal))).not.toMatch(/secret|digest/);
  expect(await registry.authenticate(id, issued.secret, "https://other.invalid/mcp")).toBeNull();
  expect(await registry.authenticate(id, "a".repeat(43), MCPX_RESOURCE)).toBeNull();
  expect(await registry.authenticate(id, issued.secret, MCPX_RESOURCE)).toMatchObject({
    revision: 1,
    resource: MCPX_RESOURCE,
  });
  expect((await registry.audit(principal, id))?.map((row) => row.kind)).toEqual(["created"]);
});

test("rotation and policy changes invalidate outstanding grants and reject stale revision writes", async () => {
  const { registry } = setup();
  const issued = (await registry.create(principal, policy))!;
  const id = issued.client.clientId;
  const first = (await registry.authenticate(id, issued.secret, MCPX_RESOURCE))!;
  const [winner, loser] = await Promise.all([registry.rotate(principal, id, 1), registry.rotate(principal, id, 1)]);
  expect([winner, loser].filter(Boolean)).toHaveLength(1);
  const rotated = (winner ?? loser)!;
  expect(await registry.authenticate(id, issued.secret, MCPX_RESOURCE)).toBeNull();
  expect(await registry.livePolicy(first)).toBeNull();
  const second = (await registry.authenticate(id, rotated.secret, MCPX_RESOURCE))!;
  expect(await registry.replacePolicy(principal, id, 1, policy)).toBeNull();
  expect(await registry.replacePolicy(principal, id, 2, { ...policy, name: "Changed" })).toMatchObject({ revision: 3 });
  expect(await registry.livePolicy(second)).toBeNull();
  const third = (await registry.authenticate(id, rotated.secret, MCPX_RESOURCE))!;
  expect((await registry.livePolicy(third))?.name).toBe("Changed");
  expect(await registry.revoke(principal, id, 3)).toMatchObject({ revision: 4 });
  expect(await registry.livePolicy(third)).toBeNull();
  expect(await registry.authenticate(id, rotated.secret, MCPX_RESOURCE)).toBeNull();
  expect(await registry.rotate(principal, id, 4)).toBeNull();
  expect((await registry.audit(principal, id))?.map((row) => row.kind)).toEqual([
    "revoked",
    "policy_changed",
    "rotated",
    "created",
  ]);
});

test("only metadata is retained for usage; expiry and cross-owner review fail closed", async () => {
  const { registry, advance } = setup();
  const issued = (await registry.create(principal, policy, 10))!;
  const id = issued.client.clientId;
  const grant = (await registry.authenticate(id, issued.secret, MCPX_RESOURCE))!;
  expect(await registry.recordUsage(grant, "a_value_from_the_request", "failed")).toBe(false);
  expect(await registry.recordUsage(grant, null, "allowed")).toBe(false);
  expect(await registry.recordUsage(grant, "observe_build", "allowed")).toBe(true);
  expect(await registry.recordUsage(grant, null, "denied")).toBe(true);
  const audit = (await registry.audit(principal, id))!;
  expect(audit[0]).toMatchObject({ kind: "usage", alias: null, outcome: "denied", revision: 1 });
  expect(audit[1]).toMatchObject({ kind: "usage", alias: "observe_build", outcome: "allowed", revision: 1 });
  expect(await registry.audit(principal, id, audit[1].seq)).toMatchObject([{ kind: "created" }]);
  expect(JSON.stringify(audit)).not.toContain(issued.secret);
  expect(JSON.stringify(audit)).not.toContain(principal.tokenId);
  expect(await registry.audit({ ...principal, accountId: "another" }, id)).toBeNull();
  advance(10);
  expect(await registry.livePolicy(grant)).toBeNull();
  expect(await registry.recordUsage(grant, "observe_build", "allowed")).toBe(false);
  expect(await registry.revoke(principal, id, 1)).toMatchObject({ revision: 2 });
});

test("audit failure rolls back issuance instead of returning an untracked credential", async () => {
  const { db, registry } = setup();
  db.exec("DROP TABLE pm_mcpx_client_audit");
  await expect(registry.create(principal, policy)).rejects.toThrow();
  expect(await registry.list(principal)).toEqual([]);
});

test("renew extends expires_at without rotating secret or bumping revision, and rejects stale/revoked clients (oracle: zero-downtime renewal)", async () => {
  const { registry, advance } = setup();
  const issued = (await registry.create(principal, policy, 7 * 86400))!;
  const id = issued.client.clientId;
  advance(8 * 86400);
  expect(await registry.authenticate(id, issued.secret, MCPX_RESOURCE)).toBeNull();
  expect(await registry.renew(principal, id, 2, 30 * 86400)).toBeNull();
  expect(await registry.renew(principal, id, 1, 366 * 86400)).toBeNull();
  const renewed = await registry.renew(principal, id, 1, 90 * 86400);
  expect(renewed).not.toBeNull();
  expect(renewed!.client.revision).toBe(1);
  expect(renewed!.client.expiresAt).toBe(1800000000 + (8 + 90) * 86400);
  expect(await registry.authenticate(id, issued.secret, MCPX_RESOURCE)).toMatchObject({
    clientId: id,
    revision: 1,
    resource: MCPX_RESOURCE,
  });
  await registry.revoke(principal, id, 1);
  expect(await registry.renew(principal, id, 2, 30 * 86400)).toBeNull();
});

test("setIdentity binds and clears public ID Launchpad metadata only, and reads tolerate missing table (oracle: pm_mcpx_client_identity)", async () => {
  const { db, registry } = setup();
  const issued = (await registry.create(principal, policy))!;
  const id = issued.client.clientId;
  // Before 0004 migration is applied, list/get gracefully omit identity metadata.
  expect((await registry.get(principal, id))?.identity).toBeUndefined();
  expect((await registry.list(principal))?.[0]?.identity).toBeUndefined();

  db.exec(identityMigration);
  const metadata = {
    id_graph_id: "u-" + "c".repeat(64),
    id_public_key: "c".repeat(64),
    id_key_ref: "id_key:" + id,
    identity_created_at: "2026-12-31T08:00:00Z",
  };
  expect(await registry.setIdentity({ ...principal, roles: ["orchestrator"] }, id, metadata)).toBeNull();
  expect(await registry.setIdentity({ ...principal, accountId: "other-account" }, id, metadata)).toBeNull();
  expect(await registry.setIdentity(principal, id, { ...metadata, id_graph_id: "bad id with spaces" })).toBeNull();

  const updated = await registry.setIdentity(principal, id, metadata);
  expect(updated?.identity).toEqual(metadata);
  expect((await registry.get(principal, id))?.identity).toEqual(metadata);
  expect((await registry.list(principal))?.[0]?.identity).toEqual(metadata);

  const cleared = await registry.setIdentity(principal, id, null);
  expect(cleared?.identity).toBeUndefined();
  expect((await registry.get(principal, id))?.identity).toBeUndefined();
});

test("P1-4 hostConfig persists across create/get/list/replacePolicy/setHostConfig, rejects invalid config before DB write, and supports host authentication (oracle: McpxClientHostConfigStore & authenticateHostClient)", async () => {
  const { adapter, registry } = setup();
  const { McpxClientHostConfigStore } = await import("../src/mcpx-host-config.ts");

  // Invalid hostConfig must be rejected BEFORE inserting any row into pm_mcpx_client!
  expect(await registry.create(principal, policy, 86400, { expectedCapabilities: ["../escape"] })).toBeNull();
  expect(await registry.list(principal)).toEqual([]);

  const initialHostConfig = {
    allowAsHost: true,
    expectedCapabilities: ["shell", "opencode", "shell"],
    disallowExtraCapabilities: true,
    autoPools: ["builders"],
  };
  const created = (await registry.create(principal, policy, 86400, initialHostConfig))!;
  expect(created.client.hostConfig).toEqual({
    allowAsHost: true,
    expectedCapabilities: ["shell", "opencode"],
    disallowExtraCapabilities: true,
    autoPools: ["builders"],
  });
  expect((await registry.get(principal, created.client.clientId))?.hostConfig).toEqual(created.client.hostConfig);
  expect((await registry.list(principal))?.[0]?.hostConfig).toEqual(created.client.hostConfig);

  // Mirrors McpxPrivateAuthority.authenticateHostClient(): authenticate() + hostConfigStore.get()
  const grant = await registry.authenticate(created.client.clientId, created.secret, MCPX_RESOURCE);
  expect(grant).not.toBeNull();
  const hostStore = new McpxClientHostConfigStore(adapter);
  const loadedHostConfig = await hostStore.get(grant!.clientId);
  expect(loadedHostConfig?.allowAsHost).toBe(true);
  expect(loadedHostConfig?.autoPools).toEqual(["builders"]);

  // replacePolicy with invalid hostConfig fails closed before bumping revision
  expect(
    await registry.replacePolicy(principal, created.client.clientId, 1, policy, { autoPools: ["bad pool"] }),
  ).toBeNull();
  expect((await registry.get(principal, created.client.clientId))?.revision).toBe(1);

  // replacePolicy with valid hostConfig updates both policy and hostConfig
  const patched = (await registry.replacePolicy(
    principal,
    created.client.clientId,
    1,
    { ...policy, name: "Updated Host" },
    {
      allowAsHost: true,
      expectedCapabilities: ["shell", "builds"],
      disallowExtraCapabilities: false,
      autoPools: ["ci"],
    },
  ))!;
  expect(patched.revision).toBe(2);
  expect(patched.hostConfig).toEqual({
    allowAsHost: true,
    expectedCapabilities: ["shell", "builds"],
    disallowExtraCapabilities: false,
    autoPools: ["ci"],
  });

  // setHostConfig updates hostConfig directly and rejects non-owners / invalid input
  expect(
    await registry.setHostConfig({ ...principal, roles: ["orchestrator"] }, created.client.clientId, initialHostConfig),
  ).toBeNull();
  expect(
    await registry.setHostConfig(principal, created.client.clientId, { expectedCapabilities: ["bad/cap"] }),
  ).toBeNull();
  const disabledHost = (await registry.setHostConfig(principal, created.client.clientId, {
    allowAsHost: false,
    expectedCapabilities: [],
    disallowExtraCapabilities: false,
    autoPools: [],
  }))!;
  expect(disabledHost.hostConfig).toEqual({
    allowAsHost: false,
    expectedCapabilities: [],
    disallowExtraCapabilities: false,
    autoPools: [],
  });
  expect((await hostStore.get(created.client.clientId))?.allowAsHost).toBe(false);
});

test("oracle: direct normalizeHostConfig and McpxClientRegistry create/replacePolicy/setHostConfig reject non-boolean flags fail-closed with zero DB mutations", async () => {
  const { registry } = setup();
  const { normalizeHostConfig } = await import("../src/mcpx-host-config.ts");

  expect(normalizeHostConfig({ allowAsHost: "yes" })).toBeNull();
  expect(normalizeHostConfig({ allow_as_host: 1 })).toBeNull();
  expect(normalizeHostConfig({ allowAsHost: null })).toBeNull();
  expect(normalizeHostConfig({ disallowExtraCapabilities: 1 })).toBeNull();
  expect(normalizeHostConfig({ disallow_extra_capabilities: "true" })).toBeNull();
  expect(normalizeHostConfig({ disallowExtraCapabilities: null })).toBeNull();

  // Direct registry.create fails closed before inserting any client row
  expect(await registry.create(principal, policy, 86400, { allowAsHost: "yes" })).toBeNull();
  expect(await registry.create(principal, policy, 86400, { disallowExtraCapabilities: 1 })).toBeNull();
  expect(await registry.list(principal)).toEqual([]);

  // Create valid client, then confirm direct setHostConfig & replacePolicy reject non-boolean flags without mutating state
  const created = (await registry.create(principal, policy, 86400, {
    allowAsHost: true,
    expectedCapabilities: ["shell"],
    disallowExtraCapabilities: false,
    autoPools: ["builders"],
  }))!;
  expect(await registry.setHostConfig(principal, created.client.clientId, { disallowExtraCapabilities: 1 })).toBeNull();
  expect(await registry.setHostConfig(principal, created.client.clientId, { allowAsHost: "yes" })).toBeNull();
  expect(
    await registry.replacePolicy(principal, created.client.clientId, 1, policy, { allow_as_host: null }),
  ).toBeNull();

  const unchanged = await registry.get(principal, created.client.clientId);
  expect(unchanged?.revision).toBe(1);
  expect(unchanged?.hostConfig).toEqual({
    allowAsHost: true,
    expectedCapabilities: ["shell"],
    disallowExtraCapabilities: false,
    autoPools: ["builders"],
  });
});

test("migrations 0002/0003 are idempotent so deploy can apply them every time (#36257)", async () => {
  const tokens = await Bun.file(new URL("../migrations/0003_mcpx_access_tokens.sql", import.meta.url)).text();
  const db = new Database(":memory:");
  db.exec(migration);
  db.exec(tokens);
  // Second application (every deploy) must not throw.
  db.exec(migration);
  db.exec(tokens);
  const names = db
    .query("SELECT name FROM sqlite_master WHERE name LIKE 'pm_mcpx%' ORDER BY name")
    .all()
    .map((r) => (r as { name: string }).name);
  expect(names).toContain("pm_mcpx_client");
  expect(names).toContain("pm_mcpx_client_audit");
  expect(names).toContain("pm_mcpx_access_token");
});
