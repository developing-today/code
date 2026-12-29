/** Oracle: CF-5d events reader preserves a copied source page, not a fabricated
 * history. Source health/coverage survive unchanged; projection freshness is
 * separate. Sync/async adapters must agree, and unsupported queries fail closed. */
import { expect, test } from "bun:test";
import { createReadApiHandler } from "../src/read-api/api.ts";
import { createAsyncReadApiHandler } from "../src/read-api/async-api.ts";
import type { AsyncSqlDb, AsyncSqlValue } from "../src/tenant-store/libsql-http.ts";
import { tenantStoreMigrations } from "../src/tenant-store/load.ts";
import { applyMigrations } from "../src/tenant-store/migrate.ts";
import { openTenantDb } from "../src/tenant-store/sqlite.ts";
import { landEventsSnapshot, landEventsSnapshotAsync } from "../src/collector/events-snapshot.ts";
import type { AsyncAtomicSqlDb } from "../src/tenant-store/atomic.ts";

test("events snapshot writer: copies the source page atomically and normalizes timestamps", async () => {
  const { db, sql } = openTenantDb(":memory:");
  try {
    applyMigrations(sql, await tenantStoreMigrations(), () => "2026-12-11T00:00:00.000Z");
    const page = {
      events: [{ id: "ev-1", source: "github", hash: "abc", correctionOf: null }],
      health: { integrity: "ok", pendingRetries: 2 },
      pagination: { total: 1, snapshotAt: "2026-12-11T00:30:00Z", nextCursor: null },
      activity: {
        checkpoints: [{ source: "github", cursor: "opaque" }],
        gaps: [],
        coverage: [{ source: "github", status: "unknown" }],
      },
    };
    const input = {
      snapshotId: "events-2026-12-11T00:31:00.000Z",
      generatedAt: "2026-12-11T00:30:00-05:00",
      source: "aggregator-events",
      page,
      recordedAt: "2026-12-11T05:31:00Z",
    };
    const atomicDb: AsyncAtomicSqlDb = {
      all: async <T>(query: string, params: readonly AsyncSqlValue[] = []): Promise<T[]> => sql.all<T>(query, params),
      batch: async (statements) =>
        sql.transaction(() => {
          for (const statement of statements) sql.run(statement.sql, statement.params);
        }),
    };

    landEventsSnapshot(sql, input);
    await landEventsSnapshotAsync(atomicDb, { ...input, snapshotId: `${input.snapshotId}-async` });
    const rows = sql.all<{ generated_at: string; source: string; events_json: string; recorded_at: string }>(
      "SELECT generated_at, source, events_json, recorded_at FROM pm_events_snapshots ORDER BY snapshot_id",
    );
    expect(rows).toEqual([
      {
        generated_at: "2026-12-11T05:30:00.000Z",
        source: "aggregator-events",
        events_json: JSON.stringify(page),
        recorded_at: "2026-12-11T05:31:00.000Z",
      },
      {
        generated_at: "2026-12-11T05:30:00.000Z",
        source: "aggregator-events",
        events_json: JSON.stringify(page),
        recorded_at: "2026-12-11T05:31:00.000Z",
      },
    ]);
    expect(JSON.parse(rows[0]!.events_json)).toEqual(page);
  } finally {
    db.close();
  }
});

test("events snapshot writer rejects invalid pages and timestamps before writing", async () => {
  const { db, sql } = openTenantDb(":memory:");
  try {
    applyMigrations(sql, await tenantStoreMigrations());
    const atomicDb: AsyncAtomicSqlDb = {
      all: async <T>(query: string, params: readonly AsyncSqlValue[] = []): Promise<T[]> => sql.all<T>(query, params),
      batch: async (statements) =>
        sql.transaction(() => {
          for (const statement of statements) sql.run(statement.sql, statement.params);
        }),
    };
    const valid = {
      snapshotId: "bad",
      generatedAt: "2026-12-11T00:00:00Z",
      source: "aggregator-events",
      page: { events: [] },
      recordedAt: "2026-12-11T00:00:01Z",
    };
    expect(() => landEventsSnapshot(sql, { ...valid, page: { events: {} } })).toThrow();
    await expect(landEventsSnapshotAsync(atomicDb, { ...valid, generatedAt: "not-a-date" })).rejects.toThrow();
    expect(sql.all("SELECT snapshot_id FROM pm_events_snapshots")).toEqual([]);
  } finally {
    db.close();
  }
});

test("events projection: absence, deterministic latest page, parity and query honesty", async () => {
  const { db, sql } = openTenantDb(":memory:");
  try {
    applyMigrations(sql, await tenantStoreMigrations(), () => "2026-12-11T00:00:00.000Z");
    const now = () => "2026-12-11T01:00:00.000Z";
    const asyncDb: AsyncSqlDb = {
      all: async <T>(query: string, params: readonly AsyncSqlValue[] = []): Promise<T[]> => sql.all<T>(query, params),
    };
    const handlers = [createReadApiHandler({ db: sql, now }), createAsyncReadApiHandler({ db: asyncDb, now })];
    const request = (suffix = "", method = "GET") =>
      new Request(`https://pm.test/api/events.json${suffix}`, { method });
    for (const handler of handlers) {
      const absent = await handler(request());
      expect(absent.status).toBe(503);
      expect(await absent.json()).toEqual({
        error: "events projection is not loaded",
        freshness: { latestSnapshotAt: null },
      });
      expect((await handler(request("?limit=10"))).status).toBe(400);
      expect((await handler(request("", "POST"))).status).toBe(404);
    }
    const page = {
      events: [{ id: "ev-1", source: "github", previousHash: "abc", correctionOf: null }],
      health: { integrity: "unknown" },
      pagination: { total: 50, snapshotAt: "source-time", nextCursor: "opaque" },
      activity: { gaps: [{ source: "github", reason: "not-polled" }], freshness: null },
    };
    // Deliberately reverse insertion order: source time, receipt time, then ID
    // determine the latest snapshot, never physical row order.
    for (const [id, generated, recorded, payload] of [
      ["z", "2026-12-11T00:30:00.000Z", "2026-12-11T00:31:00.000Z", page],
      ["a", "2026-12-11T00:30:00.000Z", "2026-12-11T00:31:00.000Z", { events: [] }],
      ["zz", "2026-12-11T00:30:00.000Z", "2026-12-11T00:30:01.000Z", { events: [] }],
      ["older", "2026-12-10T00:00:00.000Z", "2026-12-11T00:59:00.000Z", { events: [] }],
    ] as const) {
      sql.run("INSERT INTO pm_events_snapshots VALUES (?, ?, ?, ?, ?)", [
        id,
        generated,
        "aggregator-events",
        JSON.stringify(payload),
        recorded,
      ]);
    }
    for (const handler of handlers) {
      const response = await handler(request());
      expect(response.status).toBe(200);
      expect(await response.json()).toEqual({
        generatedAt: now(),
        source: "aggregator-events",
        freshness: { latestSnapshotAt: "2026-12-11T00:30:00.000Z", snapshotId: "z" },
        page,
      });
      // The captured source cursor is provenance only, not a hosted cursor.
      expect((await handler(request("?cursor=opaque"))).status).toBe(400);
    }
    for (const invalid of ["{", "null", "[]", "{}", '{"events":{}}']) {
      sql.run("UPDATE pm_events_snapshots SET events_json = ? WHERE snapshot_id = 'z'", [invalid]);
      for (const handler of handlers) await expect(handler(request())).rejects.toThrow();
    }
  } finally {
    db.close();
  }
});
