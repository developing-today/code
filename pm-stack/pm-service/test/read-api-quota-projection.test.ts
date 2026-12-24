/**
 * CF-5d (#14970) quota projection read surface.
 *
 * Oracle: #14970's quota wave requires a hosted read backed by a tenant
 * projection with freshness visible. Before a projection is loaded, the
 * endpoint must say that explicitly instead of fabricating zero usage.
 */
import { expect, test } from "bun:test";
import { createReadApiHandler } from "../src/read-api/api.ts";
import { createAsyncReadApiHandler } from "../src/read-api/async-api.ts";
import type { AsyncSqlDb, AsyncSqlValue } from "../src/tenant-store/libsql-http.ts";
import { tenantStoreMigrations } from "../src/tenant-store/load.ts";
import { applyMigrations } from "../src/tenant-store/migrate.ts";
import { openTenantDb } from "../src/tenant-store/sqlite.ts";

test("quota read reports absence honestly and serves the latest fresh tenant snapshot", async () => {
  const { db, sql } = openTenantDb(":memory:");
  try {
    applyMigrations(sql, await tenantStoreMigrations(), () => "2026-12-10T12:00:00.000Z");
    const now = () => "2026-12-10T12:05:00.000Z";
    const syncHandler = createReadApiHandler({ db: sql, now });
    const absent = await syncHandler(new Request("https://pm-service.test/api/quota.json"));

    expect(absent.status).toBe(503);
    expect(await absent.json()).toEqual({
      error: "quota projection is not loaded",
      freshness: { latestSnapshotAt: null },
    });

    const oldView = { pools: [{ id: "old", state: "stale" }] };
    const latestView = {
      pools: [
        {
          id: "openai.main",
          provider: "OpenAI",
          state: "ok",
          windows: [{ name: "weekly", unit: "tokens", used: 20, limit: 100 }],
        },
      ],
      saas: [{ service: "example", used: 3, limit: 12 }],
    };
    sql.run(
      "INSERT INTO pm_quota_snapshots (snapshot_id, generated_at, source, quota_json, recorded_at) VALUES (?, ?, ?, ?, ?)",
      ["old", "2026-12-10T10:00:00.000Z", "aggregator-quota", JSON.stringify(oldView), "2026-12-10T10:00:01.000Z"],
    );
    sql.run(
      "INSERT INTO pm_quota_snapshots (snapshot_id, generated_at, source, quota_json, recorded_at) VALUES (?, ?, ?, ?, ?)",
      [
        "latest",
        "2026-12-10T12:00:00.000Z",
        "aggregator-quota",
        JSON.stringify(latestView),
        "2026-12-10T12:00:02.000Z",
      ],
    );

    const syncResponse = await syncHandler(new Request("https://pm-service.test/api/quota.json"));
    expect(syncResponse.status).toBe(200);
    const expected = {
      generatedAt: now(),
      source: "aggregator-quota",
      freshness: {
        latestSnapshotAt: "2026-12-10T12:00:00.000Z",
        snapshotId: "latest",
      },
      quota: latestView,
    };
    expect(await syncResponse.json()).toEqual(expected);

    const asyncDb: AsyncSqlDb = {
      all: async <T>(query: string, params: readonly AsyncSqlValue[] = []): Promise<T[]> => sql.all<T>(query, params),
    };
    const asyncHandler = createAsyncReadApiHandler({ db: asyncDb, now });
    const asyncResponse = await asyncHandler(new Request("https://pm-service.test/api/quota.json"));
    expect(asyncResponse.status).toBe(syncResponse.status);
    expect(await asyncResponse.text()).toBe(JSON.stringify(expected));
  } finally {
    db.close();
  }
});
