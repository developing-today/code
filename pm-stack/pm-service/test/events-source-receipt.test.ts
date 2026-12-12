/** Oracle: receipt time follows completion of source-page reading, and distinct
 * captures remain distinct even when the receipt clock has millisecond ties. */
import { expect, test } from "bun:test";
import { captureAuthoritativeEventsPage } from "../src/collector/events-source.ts";
import { tenantStoreMigrations } from "../src/tenant-store/load.ts";
import { applyMigrations } from "../src/tenant-store/migrate.ts";
import { openTenantDb } from "../src/tenant-store/sqlite.ts";
import type { AsyncAtomicSqlDb } from "../src/tenant-store/atomic.ts";
import type { AsyncSqlValue } from "../src/tenant-store/libsql-http.ts";

function atomicDbFor(sql: ReturnType<typeof openTenantDb>["sql"]): AsyncAtomicSqlDb {
  return {
    all: async <T>(query: string, params: readonly AsyncSqlValue[] = []): Promise<T[]> => sql.all<T>(query, params),
    batch: async (statements) =>
      sql.transaction(() => {
        for (const statement of statements) sql.run(statement.sql, statement.params);
      }),
  };
}
const source = { url: "https://aggregator.test/api/events.json", name: "aggregator-events" };
const page = { events: [], pagination: { snapshotAt: "2026-12-11T00:00:00Z", total: 0, nextCursor: null } };

test("receipt clock is sampled after response body reading completes", async () => {
  const { db, sql } = openTenantDb(":memory:");
  try {
    applyMigrations(sql, await tenantStoreMigrations());
    const order: string[] = [];
    const result = await captureAuthoritativeEventsPage({
      db: atomicDbFor(sql),
      source,
      fetchFn: async () => {
        order.push("fetch");
        const response = new Response();
        response.json = async () => {
          order.push("body-read");
          return page;
        };
        return response;
      },
      now: () => {
        order.push("receipt");
        return "2026-12-11T00:01:00Z";
      },
    });
    expect(order).toEqual(["fetch", "body-read", "receipt"]);
    expect(result.recordedAt).toBe("2026-12-11T00:01:00.000Z");
  } finally {
    db.close();
  }
});

test("same-millisecond captures persist distinct immutable snapshots", async () => {
  const { db, sql } = openTenantDb(":memory:");
  try {
    applyMigrations(sql, await tenantStoreMigrations());
    const input = {
      db: atomicDbFor(sql),
      source,
      fetchFn: async () => new Response(JSON.stringify(page)),
      now: () => "2026-12-11T00:01:00Z",
    };
    const first = await captureAuthoritativeEventsPage(input);
    const second = await captureAuthoritativeEventsPage(input);
    expect(first.snapshotId).not.toBe(second.snapshotId);
    expect(first.recordedAt).toBe(second.recordedAt);
    expect(sql.all("SELECT snapshot_id FROM pm_events_snapshots")).toHaveLength(2);
    expect(
      sql
        .all<{ events_json: string }>("SELECT events_json FROM pm_events_snapshots")
        .map((row) => JSON.parse(row.events_json)),
    ).toEqual([page, page]);
  } finally {
    db.close();
  }
});
