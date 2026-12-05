import { expect, test } from "bun:test";
import { Database } from "bun:sqlite";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import {
  createD1TenantJurisdictionResolver,
  routeTenantStore,
  type TenantJurisdiction,
} from "../src/tenant-routing.ts";
import type { D1DatabaseLike, D1PreparedStatementLike } from "../src/tenant-store/d1.ts";
import type { AsyncSqlDb } from "../src/tenant-store/libsql-http.ts";

function d1ReferenceOracle(db: Database): D1DatabaseLike {
  return {
    prepare(sql: string) {
      return {
        bind(...values: (string | number | null)[]) {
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
      } as unknown as D1PreparedStatementLike;
    },
  };
}

function centralTenancy(jurisdiction: TenantJurisdiction = "eu"): Database {
  const db = new Database(":memory:");
  db.exec("PRAGMA foreign_keys = ON");
  const migrations = join(import.meta.dir, "../../../pkgs/id/hosted-worker/tenancy/migrations");
  for (const file of readdirSync(migrations)
    .filter((name) => name.endsWith(".sql"))
    .sort()) {
    db.exec(readFileSync(join(migrations, file), "utf8"));
  }
  db.prepare("INSERT INTO account (account_id, sub, created_at, state, tier) VALUES (?, ?, ?, 'active', 'free')").run(
    "account-1",
    "provider-1",
    "2026-01-01T00:00:00Z",
  );
  db.prepare(
    "INSERT INTO binding (binding_id, account_id, iroh_id, status, bound_at) VALUES (?, ?, ?, 'active', ?)",
  ).run("binding-1", "account-1", "a".repeat(64), "2026-01-01T00:00:00Z");
  db.prepare(
    `INSERT INTO tenant_db (
      tenant_id, participant_kind, turso_db_id, turso_db_url, jurisdiction,
      backend, state, schema_version, created_at, database_id
    ) VALUES (?, 'user_hosted', NULL, NULL, ?, 'd1', 'active', 3, ?, ?)`,
  ).run("binding-1", jurisdiction, "2026-01-01T00:00:00Z", `d1-${jurisdiction}`);
  return db;
}

function counter(name: string) {
  const reads: string[] = [];
  const store: AsyncSqlDb = {
    async all<T>(sql: string): Promise<T[]> {
      reads.push(sql);
      return [];
    },
  };
  return { name, reads, store };
}

test("a live binding selects only its central tenancy jurisdiction store", async () => {
  const central = centralTenancy("eu");
  try {
    const resolver = createD1TenantJurisdictionResolver(d1ReferenceOracle(central));
    const us = counter("us");
    const eu = counter("eu");
    const fedramp = counter("fedramp");
    const route = await routeTenantStore("binding-1", resolver, {
      us: us.store,
      eu: eu.store,
      fedramp: fedramp.store,
    });
    expect(route).toMatchObject({ ok: true, jurisdiction: "eu", store: eu.store });
    if (!route.ok) throw new Error("expected a resolved tenant store");
    await route.store.all("SELECT 1");
    expect(us.reads).toHaveLength(0);
    expect(eu.reads).toHaveLength(1);
    expect(fedramp.reads).toHaveLength(0);
  } finally {
    central.close();
  }
});

test("unknown bindings and missing jurisdiction stores refuse without a fallback", async () => {
  const central = centralTenancy("eu");
  try {
    const resolver = createD1TenantJurisdictionResolver(d1ReferenceOracle(central));
    const us = counter("us");
    await expect(routeTenantStore("missing-binding", resolver, { us: us.store })).resolves.toEqual({
      ok: false,
      reason: "tenant_unresolved",
    });
    await expect(routeTenantStore("binding-1", resolver, { us: us.store })).resolves.toEqual({
      ok: false,
      reason: "store_unconfigured",
      jurisdiction: "eu",
    });
    expect(us.reads).toHaveLength(0);
  } finally {
    central.close();
  }
});

test("inactive bindings and tenants do not resolve to any jurisdiction", async () => {
  const central = centralTenancy("us");
  try {
    central.prepare("UPDATE tenant_db SET state = 'suspended' WHERE tenant_id = ?").run("binding-1");
    const resolver = createD1TenantJurisdictionResolver(d1ReferenceOracle(central));
    await expect(resolver("binding-1")).resolves.toBeNull();
    central.prepare("UPDATE tenant_db SET state = 'active' WHERE tenant_id = ?").run("binding-1");
    central.prepare("UPDATE binding SET status = 'superseded' WHERE binding_id = ?").run("binding-1");
    await expect(resolver("binding-1")).resolves.toBeNull();
  } finally {
    central.close();
  }
});
