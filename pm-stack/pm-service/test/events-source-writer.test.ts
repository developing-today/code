/** Oracle: one authoritative aggregator events page is captured and stored as
 * that source page, byte-equivalent inside the stored JSON, with source time
 * as projection freshness and receipt order as the tie-break. No page is
 * invented or re-paginated; failed captures write nothing. */
import { expect, test } from "bun:test";
import { createReadApiHandler } from "../src/read-api/api.ts";
import { captureAuthoritativeEventsPage } from "../src/collector/events-source.ts";
import type { CollectorFetch } from "../src/collector/fetch.ts";
import type { AsyncAtomicSqlDb } from "../src/tenant-store/atomic.ts";
import type { AsyncSqlValue } from "../src/tenant-store/libsql-http.ts";
import { tenantStoreMigrations } from "../src/tenant-store/load.ts";
import { applyMigrations } from "../src/tenant-store/migrate.ts";
import { openTenantDb } from "../src/tenant-store/sqlite.ts";

function atomicDbFor(sql: ReturnType<typeof openTenantDb>["sql"]): AsyncAtomicSqlDb {
  return {
    all: async <T>(query: string, params: readonly AsyncSqlValue[] = []): Promise<T[]> => sql.all<T>(query, params),
    batch: async (statements) =>
      sql.transaction(() => {
        for (const statement of statements) sql.run(statement.sql, statement.params);
      }),
  };
}

function responsePage(page: unknown): Response {
  return new Response(JSON.stringify(page), { status: 200, headers: { "content-type": "application/json" } });
}

test("captures the authoritative events page verbatim with source and receipt times", async () => {
  const { db, sql } = openTenantDb(":memory:");
  try {
    applyMigrations(sql, await tenantStoreMigrations(), () => "2026-12-11T00:00:00.000Z");
    const page = {
      events: [
        { id: "ev-2", source: "github", hash: "def", correctionOf: null },
        { id: "ev-1", source: "github", hash: "abc", correctionOf: "ev-0" },
      ],
      health: { integrity: "ok", pendingRetries: 0 },
      pagination: { total: 90, snapshotAt: "2026-12-11T05:30:00-05:00", nextCursor: "opaque-source-cursor" },
      activity: {
        checkpoints: [{ source: "github", cursor: "opaque" }],
        gaps: [{ source: "github", reason: "not-polled" }],
        coverage: [{ source: "github", status: "unknown" }],
        freshness: {
          status: "unknown",
          reason: "ingestion checkpoints record deliveries, not successful source polls",
        },
      },
    };
    const requested: string[] = [];
    const fetchFn: CollectorFetch = async (input) => {
      requested.push(String(input));
      return responsePage(page);
    };
    const result = await captureAuthoritativeEventsPage({
      db: atomicDbFor(sql),
      fetchFn,
      source: { url: "https://aggregator.test/api/events.json", name: "aggregator-events" },
      now: () => "2026-12-11T05:31:00Z",
    });

    expect(requested).toEqual(["https://aggregator.test/api/events.json"]);
    expect(result).toMatchObject({
      source: "aggregator-events",
      generatedAt: "2026-12-11T10:30:00.000Z",
      recordedAt: "2026-12-11T05:31:00.000Z",
    });
    expect(result.snapshotId).toMatch(/^events-2026-12-11T05:31:00\.000Z-[0-9a-f-]+$/);
    const rows = sql.all<{
      snapshot_id: string;
      generated_at: string;
      source: string;
      events_json: string;
      recorded_at: string;
    }>("SELECT snapshot_id, generated_at, source, events_json, recorded_at FROM pm_events_snapshots");
    expect(rows).toHaveLength(1);
    expect(rows[0]).toMatchObject({
      generated_at: "2026-12-11T10:30:00.000Z",
      source: "aggregator-events",
      events_json: JSON.stringify(page),
      recorded_at: "2026-12-11T05:31:00.000Z",
    });
    expect(rows[0]!.snapshot_id).toBe(result.snapshotId);
    expect(JSON.parse(rows[0]!.events_json)).toEqual(page);
    const served = await createReadApiHandler({ db: sql, now: () => "2026-12-11T06:00:00.000Z" })(
      new Request("https://pm.test/api/events.json"),
    );
    expect(served.status).toBe(200);
    const body = await served.json();
    expect(body.generatedAt).toBe("2026-12-11T06:00:00.000Z");
    expect(body.source).toBe("aggregator-events");
    expect(body.page).toEqual(page);
    expect(body.freshness.latestSnapshotAt).toBe("2026-12-11T10:30:00.000Z");
    expect(body.freshness.snapshotId).toBe(result.snapshotId);
  } finally {
    db.close();
  }
});

test("later receipt wins ties on the same source snapshot time", async () => {
  const { db, sql } = openTenantDb(":memory:");
  try {
    applyMigrations(sql, await tenantStoreMigrations(), () => "2026-12-11T00:00:00.000Z");
    const first = { events: [], pagination: { total: 0, snapshotAt: "2026-12-11T00:30:00Z", nextCursor: null } };
    const second = {
      events: [{ id: "ev-later" }],
      pagination: { total: 1, snapshotAt: "2026-12-11T00:30:00Z", nextCursor: null },
    };
    let clock = "2026-12-11T00:31:00Z";
    const fetchFn: CollectorFetch = async () => responsePage(clock === "2026-12-11T00:31:00Z" ? first : second);
    const capture = () =>
      captureAuthoritativeEventsPage({
        db: atomicDbFor(sql),
        fetchFn,
        source: { url: "https://aggregator.test/api/events.json", name: "aggregator-events" },
        now: () => clock,
      });
    await capture();
    clock = "2026-12-11T00:32:00Z";
    const captured = await capture();
    const served = await createReadApiHandler({ db: sql, now: () => "2026-12-11T01:00:00.000Z" })(
      new Request("https://pm.test/api/events.json"),
    );
    expect(await served.json()).toMatchObject({
      freshness: { latestSnapshotAt: "2026-12-11T00:30:00.000Z", snapshotId: captured.snapshotId },
      page: second,
    });
  } finally {
    db.close();
  }
});

test("a failed or malformed source capture writes nothing", async () => {
  const { db, sql } = openTenantDb(":memory:");
  try {
    applyMigrations(sql, await tenantStoreMigrations());
    const db2 = atomicDbFor(sql);
    const source = { url: "https://aggregator.test/api/events.json", name: "aggregator-events" };
    const now = () => "2026-12-11T00:31:00Z";
    for (const response of [
      new Response("upstream down", { status: 502 }),
      responsePage({ events: {} }),
      responsePage({ events: [], pagination: { total: 0, snapshotAt: "not-a-date" } }),
      responsePage({ events: [], pagination: { total: 0 } }),
      responsePage(null),
      new Response("{", { status: 200, headers: { "content-type": "application/json" } }),
    ]) {
      await expect(
        captureAuthoritativeEventsPage({ db: db2, fetchFn: async () => response, source, now }),
      ).rejects.toThrow();
    }
    expect(sql.all("SELECT snapshot_id FROM pm_events_snapshots")).toEqual([]);
  } finally {
    db.close();
  }
});
