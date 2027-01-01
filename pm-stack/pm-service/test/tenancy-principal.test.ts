import { expect, test } from "bun:test";
import { Database } from "bun:sqlite";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { ROLES, type Role } from "../src/front-door.ts";
import { createD1LivePrincipalResolver, type IdentityDoor } from "../src/tenancy-principal.ts";
import type { D1DatabaseLike } from "../src/tenant-store/d1.ts";

interface IdentityLinkFixture {
  door: IdentityDoor;
  providerSub: string;
  accountId: string;
  unlinkedAt: string | null;
}

interface BindingFixture {
  bindingId: string;
  accountId: string;
  status: "active" | "superseded";
}

interface RoleGrantFixture {
  bindingId: string;
  role: string;
  scope: string;
  revokedAt: string | null;
}

const links: IdentityLinkFixture[] = [
  { door: "devtoday", providerSub: "subject-a", accountId: "account-a", unlinkedAt: null },
  { door: "devtoday", providerSub: "subject-unlinked", accountId: "account-a", unlinkedAt: "2026-01-01T00:00:00Z" },
  { door: "github", providerSub: "subject-a", accountId: "account-b", unlinkedAt: null },
  { door: "devtoday", providerSub: "subject-no-roles", accountId: "account-c", unlinkedAt: null },
];

const bindings: BindingFixture[] = [
  { bindingId: "binding-a", accountId: "account-a", status: "active" },
  { bindingId: "binding-b", accountId: "account-b", status: "active" },
  { bindingId: "binding-old", accountId: "account-a", status: "superseded" },
  { bindingId: "binding-c", accountId: "account-c", status: "active" },
];

const grants: RoleGrantFixture[] = [
  { bindingId: "binding-a", role: "agent", scope: "binding-a", revokedAt: null },
  { bindingId: "binding-a", role: "owner", scope: "*", revokedAt: null },
  { bindingId: "binding-a", role: "orchestrator", scope: "binding-b", revokedAt: null },
  { bindingId: "binding-a", role: "read-only", scope: "*", revokedAt: "2026-01-01T00:00:00Z" },
  { bindingId: "binding-a", role: "unknown-role", scope: "*", revokedAt: null },
  { bindingId: "binding-b", role: "read-only", scope: "*", revokedAt: null },
  { bindingId: "binding-old", role: "owner", scope: "*", revokedAt: null },
];

function d1ReferenceOracle(db: Database): D1DatabaseLike {
  return {
    prepare(sql) {
      return {
        bind(...values) {
          return {
            async all<T>() {
              try {
                return { success: true, results: db.query(sql).all(...values) as T[] };
              } catch {
                return { success: false, results: [] };
              }
            },
          };
        },
      };
    },
  } as unknown as D1DatabaseLike;
}

function loadReferenceTenancySchema(db: Database): void {
  db.exec("PRAGMA foreign_keys = ON");
  const migrations = join(import.meta.dir, "../../../pkgs/id/hosted-worker/tenancy/migrations");
  for (const file of readdirSync(migrations)
    .filter((name) => name.endsWith(".sql"))
    .sort()) {
    db.exec(readFileSync(join(migrations, file), "utf8"));
  }
  for (const accountId of ["account-a", "account-b", "account-c"]) {
    db.prepare(
      "INSERT INTO account (account_id, sub, email_contact, created_at, state, tier) VALUES (?, ?, NULL, ?, 'active', 'free')",
    ).run(accountId, `account-sub-${accountId}`, "2026-01-01T00:00:00Z");
  }
  for (const binding of bindings) {
    db.prepare("INSERT INTO binding (binding_id, account_id, iroh_id, status, bound_at) VALUES (?, ?, ?, ?, ?)").run(
      binding.bindingId,
      binding.accountId,
      "a".repeat(64),
      binding.status,
      "2026-01-01T00:00:00Z",
    );
  }
  for (const [index, link] of links.entries()) {
    db.prepare(
      "INSERT INTO identity_link (link_id, account_id, door, provider_sub, linked_at, linked_by, unlinked_at) VALUES (?, ?, ?, ?, ?, ?, ?)",
    ).run(
      `link-${index}`,
      link.accountId,
      link.door,
      link.providerSub,
      "2026-01-01T00:00:00Z",
      "binding-a",
      link.unlinkedAt,
    );
  }
  for (const grant of grants) {
    db.prepare(
      "INSERT INTO role_grant (binding_id, role, scope, granted_at, granted_by, revoked_at) VALUES (?, ?, ?, ?, ?, ?)",
    ).run(grant.bindingId, grant.role, grant.scope, "2026-01-01T00:00:00Z", "binding-a", grant.revokedAt);
  }
}

/** Independent row model for the D1 join and current-scope filter. */
function referencePrincipal(door: IdentityDoor, providerSub: string, bindingId: string) {
  const link = links.find((row) => row.door === door && row.providerSub === providerSub && row.unlinkedAt === null);
  if (!link) return { accountId: null, roles: [] as Role[] };
  const binding = bindings.find(
    (row) => row.bindingId === bindingId && row.accountId === link.accountId && row.status === "active",
  );
  if (!binding) return { accountId: link.accountId, roles: [] as Role[] };
  const roles = [
    ...new Set(
      grants
        .filter(
          (row) =>
            row.bindingId === bindingId &&
            row.revokedAt === null &&
            (row.scope === bindingId || row.scope === "*") &&
            ROLES.has(row.role),
        )
        .map((row) => row.role as Role),
    ),
  ].sort();
  return { accountId: link.accountId, roles };
}

test("D1 live-principal resolver matches the central-tenancy reference oracle", async () => {
  const db = new Database(":memory:");
  try {
    loadReferenceTenancySchema(db);
    const resolver = createD1LivePrincipalResolver(d1ReferenceOracle(db), "devtoday");
    const cases = [
      { providerSub: "subject-a", bindingId: "binding-a" },
      { providerSub: "subject-unlinked", bindingId: "binding-a" },
      { providerSub: "missing", bindingId: "binding-a" },
      { providerSub: "subject-no-roles", bindingId: "binding-c" },
      { providerSub: "subject-a", bindingId: "binding-b" },
      { providerSub: "subject-a", bindingId: "binding-old" },
    ];

    for (const { providerSub, bindingId } of cases) {
      const expected = referencePrincipal("devtoday", providerSub, bindingId);
      const accountId = await resolver.resolveAccountId(providerSub);
      const roles = accountId === null ? [] : await resolver.loadRoles(accountId, bindingId);
      expect({ accountId, roles }, `${providerSub}/${bindingId}`).toEqual(expected);
    }

    const wrongDoor = await resolver.resolveAccountId("subject-a");
    const githubResolver = createD1LivePrincipalResolver(d1ReferenceOracle(db), "github");
    expect(wrongDoor).toBe("account-a");
    await expect(githubResolver.resolveAccountId("subject-a")).resolves.toBe("account-b");
  } finally {
    db.close();
  }
});

test("oracle: normalizeRoleGrantScope expands legacy binding IDs and '*' to tenant:* while D1 accepts both forms", async () => {
  const { normalizeRoleGrantScope } = await import("../src/tenancy-principal.ts");
  expect(normalizeRoleGrantScope("*")).toBe("tenant:*");
  expect(normalizeRoleGrantScope("tenant:*")).toBe("tenant:*");
  expect(normalizeRoleGrantScope("binding-a")).toBe("tenant:binding-a");
  expect(normalizeRoleGrantScope("tenant:binding-a")).toBe("tenant:binding-a");
  expect(normalizeRoleGrantScope("tenant:../escape")).toBeNull();
  expect(normalizeRoleGrantScope("")).toBeNull();

  const db = new Database(":memory:");
  try {
    loadReferenceTenancySchema(db);
    // Add canonical tenant:<binding_id> and tenant:* grants for binding-c (which had none).
    db.prepare(
      "INSERT INTO role_grant (binding_id, role, scope, granted_at, granted_by, revoked_at) VALUES (?, ?, ?, ?, ?, ?)",
    ).run("binding-c", "agent", "tenant:binding-c", "2026-01-01T00:00:00Z", "binding-a", null);
    db.prepare(
      "INSERT INTO role_grant (binding_id, role, scope, granted_at, granted_by, revoked_at) VALUES (?, ?, ?, ?, ?, ?)",
    ).run("binding-c", "owner", "tenant:*", "2026-01-01T00:00:00Z", "binding-a", null);
    db.prepare(
      "INSERT INTO role_grant (binding_id, role, scope, granted_at, granted_by, revoked_at) VALUES (?, ?, ?, ?, ?, ?)",
    ).run("binding-c", "orchestrator", "tenant:binding-other", "2026-01-01T00:00:00Z", "binding-a", null);

    const resolver = createD1LivePrincipalResolver(d1ReferenceOracle(db), "devtoday");
    expect(await resolver.loadRoles("account-c", "binding-c")).toEqual(["agent", "owner"]);
  } finally {
    db.close();
  }
});
