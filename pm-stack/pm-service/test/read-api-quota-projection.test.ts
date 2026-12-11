/**
 * CF-5d (#14970) quota projection read surface.
 *
 * Oracle: #14970's quota wave requires a hosted read backed by a tenant
 * projection with freshness visible. Before a projection is loaded, the
 * endpoint must say that explicitly instead of fabricating zero usage.
 */
import { expect, test } from "bun:test";
import { createReadApiHandler } from "../src/read-api/api.ts";
import { tenantStoreMigrations } from "../src/tenant-store/load.ts";
import { applyMigrations } from "../src/tenant-store/migrate.ts";
import { openTenantDb } from "../src/tenant-store/sqlite.ts";

test("quota read reports an unloaded projection without inventing empty usage", async () => {
  const { db, sql } = openTenantDb(":memory:");
  try {
    applyMigrations(sql, await tenantStoreMigrations(), () => "2026-12-10T12:00:00.000Z");
    const handler = createReadApiHandler({ db: sql });
    const response = await handler(new Request("https://pm-service.test/api/quota.json"));

    expect(response.status).toBe(503);
    expect(await response.json()).toEqual({
      error: "quota projection is not loaded",
      freshness: { latestSnapshotAt: null },
    });
  } finally {
    db.close();
  }
});
