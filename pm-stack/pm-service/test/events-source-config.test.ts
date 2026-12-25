/** Oracle: the deployed-caller seam resolves a source URL from the environment,
 * sends an optional bearer token only as a request header, and never stores or
 * returns the token. Missing or non-HTTP sources fail before any fetch/write. */
import { expect, test } from "bun:test";
import {
  authoritativeEventsSourceFromEnvironment,
  captureAuthoritativeEventsPage,
  captureConfiguredAuthoritativeEventsPage,
} from "../src/collector/events-source.ts";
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

test("environment seam requires an absolute HTTP(S) source and keeps the token optional", () => {
  expect(authoritativeEventsSourceFromEnvironment({})).toBeUndefined();
  for (const value of ["", "   "]) {
    expect(authoritativeEventsSourceFromEnvironment({ PM_AGGREGATOR_EVENTS_URL: value })).toBeUndefined();
  }
  for (const value of ["/api/events.json", "ftp://aggregator.test/events"]) {
    expect(() => authoritativeEventsSourceFromEnvironment({ PM_AGGREGATOR_EVENTS_URL: value })).toThrow();
  }
  expect(
    authoritativeEventsSourceFromEnvironment({ PM_AGGREGATOR_EVENTS_URL: "https://aggregator.test/api/events.json" }),
  ).toEqual({
    url: "https://aggregator.test/api/events.json",
    name: "aggregator-events",
  });
  expect(
    authoritativeEventsSourceFromEnvironment({
      PM_AGGREGATOR_EVENTS_URL: " http://aggregator.test/api/events.json ",
      PM_AGGREGATOR_EVENTS_TOKEN: " source-token ",
    }),
  ).toEqual({ url: "http://aggregator.test/api/events.json", name: "aggregator-events", token: "source-token" });
});

test("bearer token rides only the request header and never reaches the snapshot", async () => {
  const { db, sql } = openTenantDb(":memory:");
  try {
    applyMigrations(sql, await tenantStoreMigrations(), () => "2026-12-11T00:00:00.000Z");
    const page = {
      events: [{ id: "ev-1" }],
      pagination: { total: 1, snapshotAt: "2026-12-11T00:30:00Z", nextCursor: null },
    };
    let seen: { url: string; headers: Headers } | null = null;
    const fetchFn: CollectorFetch = async (input, init) => {
      seen = { url: String(input), headers: new Headers(init?.headers) };
      return new Response(JSON.stringify(page), { status: 200, headers: { "content-type": "application/json" } });
    };
    const result = await captureAuthoritativeEventsPage({
      db: atomicDbFor(sql),
      fetchFn,
      source: {
        url: "https://aggregator.test/api/events.json",
        name: "aggregator-events",
        token: "secret-source-token",
      },
      now: () => "2026-12-11T00:31:00Z",
    });
    expect(seen).not.toBeNull();
    expect(seen!.url).toBe("https://aggregator.test/api/events.json");
    expect(seen!.headers.get("authorization")).toBe("Bearer secret-source-token");
    expect(JSON.stringify(result)).not.toContain("secret-source-token");
    const rows = sql.all<{ source: string; events_json: string }>(
      "SELECT source, events_json FROM pm_events_snapshots",
    );
    expect(JSON.stringify(rows)).not.toContain("secret-source-token");
    expect(rows).toEqual([{ source: "aggregator-events", events_json: JSON.stringify(page) }]);
  } finally {
    db.close();
  }
});

test("missing token sends no authorization header", async () => {
  const { db, sql } = openTenantDb(":memory:");
  try {
    applyMigrations(sql, await tenantStoreMigrations(), () => "2026-12-11T00:00:00.000Z");
    let headers: Headers | null = null;
    const fetchFn: CollectorFetch = async (_input, init) => {
      headers = new Headers(init?.headers);
      return new Response(
        JSON.stringify({ events: [], pagination: { total: 0, snapshotAt: "2026-12-11T00:30:00Z", nextCursor: null } }),
        { status: 200, headers: { "content-type": "application/json" } },
      );
    };
    await captureAuthoritativeEventsPage({
      db: atomicDbFor(sql),
      fetchFn,
      source: authoritativeEventsSourceFromEnvironment({
        PM_AGGREGATOR_EVENTS_URL: "https://aggregator.test/api/events.json",
      })!,
      now: () => "2026-12-11T00:31:00Z",
    });
    expect(headers!.get("authorization")).toBeNull();
  } finally {
    db.close();
  }
});

test("configured capture caller skips absent source and only captures when configured", async () => {
  const { db, sql } = openTenantDb(":memory:");
  try {
    applyMigrations(sql, await tenantStoreMigrations(), () => "2026-12-11T00:00:00.000Z");
    const page = {
      events: [{ id: "fixture-event", source: "github" }],
      health: { integrity: "ok" },
      pagination: { total: 1, snapshotAt: "2026-12-11T00:30:00Z", nextCursor: null },
      activity: { gaps: [], coverage: [{ source: "github", status: "complete" }] },
    };
    const requested: string[] = [];
    let failCapture = false;
    const fetchFn: CollectorFetch = async (input) => {
      requested.push(String(input));
      if (failCapture) return new Response("upstream unavailable", { status: 502 });
      return new Response(JSON.stringify(page), { status: 200, headers: { "content-type": "application/json" } });
    };
    const input = { db: atomicDbFor(sql), fetchFn, now: () => "2026-12-11T00:31:00Z" };

    expect(await captureConfiguredAuthoritativeEventsPage({ ...input, env: {} })).toBeUndefined();
    expect(requested).toEqual([]);
    expect(sql.all("SELECT snapshot_id FROM pm_events_snapshots")).toEqual([]);

    const captured = await captureConfiguredAuthoritativeEventsPage({
      ...input,
      env: { PM_AGGREGATOR_EVENTS_URL: "https://aggregator.test/api/events.json" },
    });
    expect(captured).toMatchObject({
      source: "aggregator-events",
      generatedAt: "2026-12-11T00:30:00.000Z",
      recordedAt: "2026-12-11T00:31:00.000Z",
    });
    expect(requested).toEqual(["https://aggregator.test/api/events.json"]);
    expect(
      sql.all<{ source: string; events_json: string }>("SELECT source, events_json FROM pm_events_snapshots"),
    ).toEqual([{ source: "aggregator-events", events_json: JSON.stringify(page) }]);

    failCapture = true;
    await expect(
      captureConfiguredAuthoritativeEventsPage({
        ...input,
        env: { PM_AGGREGATOR_EVENTS_URL: "https://aggregator.test/api/events.json" },
      }),
    ).rejects.toThrow("HTTP 502");
    expect(requested).toHaveLength(2);
    expect(sql.all("SELECT snapshot_id FROM pm_events_snapshots")).toHaveLength(1);
  } finally {
    db.close();
  }
});
