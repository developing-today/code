/** Oracle: central active-tenancy routing, real migrated SQLite atomic commits,
 * and the invariant that no token, registry or write is touched before routing succeeds. */
import { expect, test } from "bun:test";
import worker, { type PmServiceEnv } from "../src/worker.ts";
import { createAsyncReadApiHandler } from "../src/read-api/async-api.ts";
import { IngestDO, MemoryIngestStorage } from "../src/collector/ingest-do.ts";
import { d1AsyncDb } from "../src/tenant-store/d1.ts";
import type { D1DatabaseLike, D1AtomicDatabaseLike, D1PreparedStatementLike } from "../src/tenant-store/d1.ts";
import type { AsyncSqlValue } from "../src/tenant-store/libsql-http.ts";
import { tenantStoreMigrations } from "../src/tenant-store/load.ts";
import { applyMigrations } from "../src/tenant-store/migrate.ts";
import { openTenantDb } from "../src/tenant-store/sqlite.ts";

const NOW = "2026-12-11T12:00:00.000Z";
const event = { cron: "fixture", scheduledTime: Date.parse(NOW) };
function central(jurisdiction: string | null): D1DatabaseLike {
  return {
    prepare(query) {
      expect(query).toContain("binding.status = 'active'");
      return {
        bind(...params) {
          expect(params).toEqual(["authoritative-binding"]);
          return this;
        },
        async all<T>() {
          return { success: true, results: (jurisdiction ? [{ jurisdiction }] : []) as T[] };
        },
      };
    },
  };
}
function configuration(calls: string[]) {
  return {
    bindingId: "authoritative-binding",
    async tokens() {
      calls.push("token");
      return "fixture-token";
    },
    async fetchFn() {
      calls.push("fetch");
      return Response.json({
        data: {
          node: {
            title: "Fixture",
            number: 1,
            url: "https://github.com/orgs/example/projects/1",
            fields: { nodes: [] },
            views: { nodes: [] },
            items: { totalCount: 0, pageInfo: { hasNextPage: false, endCursor: null }, nodes: [] },
          },
        },
      });
    },
    ingestDoFor: () => new IngestDO(new MemoryIngestStorage()),
    boardDoFor: () => ({
      async snapshotLanded() {
        calls.push("notified");
      },
    }),
    now: () => NOW,
  };
}

function sqliteD1(sql: ReturnType<typeof openTenantDb>["sql"]): D1AtomicDatabaseLike {
  const entries = new Map<D1PreparedStatementLike, { query: string; params: readonly AsyncSqlValue[] }>();
  return {
    prepare(query) {
      const entry = { query, params: [] as readonly AsyncSqlValue[] };
      const statement: D1PreparedStatementLike = {
        bind(...params) {
          entry.params = params;
          return statement;
        },
        async all<T>() {
          return { success: true, results: sql.all<T>(entry.query, entry.params) };
        },
      };
      entries.set(statement, entry);
      return statement;
    },
    async batch(statements) {
      sql.transaction(() => {
        for (const statement of statements) {
          const entry = entries.get(statement);
          if (!entry) throw new Error("batch received an unknown prepared statement");
          sql.run(entry.query, entry.params);
        }
      });
      return statements.map(() => ({ success: true }));
    },
  };
}

const run = (env: unknown) => worker.scheduled(event, env as PmServiceEnv);

for (const jurisdiction of ["us", "eu", "fedramp"]) {
  test(`explicit hosted configuration selects only central ${jurisdiction} registry`, async () => {
    const calls: string[] = [];
    const selected: D1AtomicDatabaseLike = {
      prepare() {
        calls.push("registry");
        return {
          bind() {
            return this;
          },
          async all<T>() {
            return { success: true, results: [] as T[] };
          },
        };
      },
      async batch() {
        throw new Error("empty registry must not write");
      },
    };
    const poison: D1AtomicDatabaseLike = {
      prepare() {
        throw new Error("wrong jurisdiction");
      },
      async batch() {
        throw new Error("wrong jurisdiction");
      },
    };
    const report = await run({
      TENANCY_DB: central(jurisdiction),
      HOSTED_COLLECTOR_CONFIG: configuration(calls),
      PM_TENANT_US_D1: jurisdiction === "us" ? selected : poison,
      PM_TENANT_EU_D1: jurisdiction === "eu" ? selected : poison,
      PM_TENANT_FEDRAMP_D1: jurisdiction === "fedramp" ? selected : poison,
    });
    expect(report.landedBoardIds).toEqual([]);
    expect(calls).toEqual(["registry"]);
  });
}

test("invalid hosted configurations fail before external collector activity", async () => {
  const calls: string[] = [];
  const poison = {
    prepare() {
      calls.push("registry");
      throw new Error("must not read");
    },
  };
  const config = configuration(calls);
  for (const env of [
    { HOSTED_COLLECTOR_CONFIG: { ...config, bindingId: " " } },
    { HOSTED_COLLECTOR_CONFIG: config },
    { TENANCY_DB: central(null), HOSTED_COLLECTOR_CONFIG: config },
    { TENANCY_DB: central("unknown"), HOSTED_COLLECTOR_CONFIG: config },
    ...["tokens", "fetchFn", "ingestDoFor", "boardDoFor"].map((name) => ({
      HOSTED_COLLECTOR_CONFIG: { ...config, [name]: undefined },
    })),
    { TENANCY_DB: central("us"), HOSTED_COLLECTOR_CONFIG: config },
    { TENANCY_DB: central("us"), HOSTED_COLLECTOR_CONFIG: config, PM_TENANT_US_D1: poison },
    { HOSTED_COLLECTOR: {}, HOSTED_COLLECTOR_CONFIG: config },
  ])
    await expect(run(env)).rejects.toThrow();
  expect(calls).toEqual([]);
});

test("scheduled D1 composition lands the selected registry atomically before notifying", async () => {
  const handle = openTenantDb();
  const calls: string[] = [];
  try {
    applyMigrations(handle.sql, await tenantStoreMigrations(), () => NOW);
    handle.sql.run(
      `INSERT INTO pm_boards (board_id, org, number, node_id, url, role, sibling_order, title, recorded_at)
      VALUES ('fixture', 'example', 1, 'PVT_fixture', 'https://github.com/orgs/example/projects/1', 'project', 0, 'Fixture', ?)`,
      [NOW],
    );
    const ingest = new IngestDO(new MemoryIngestStorage());
    let entered!: () => void;
    let release!: () => void;
    const pendingBatch = new Promise<void>((resolve) => {
      entered = resolve;
    });
    const commitGate = new Promise<void>((resolve) => {
      release = resolve;
    });
    const statements = new Map<D1PreparedStatementLike, { query: string; params: readonly AsyncSqlValue[] }>();
    const binding: D1AtomicDatabaseLike = {
      prepare(query) {
        const entry = { query, params: [] as readonly AsyncSqlValue[] };
        const statement: D1PreparedStatementLike = {
          bind(...params) {
            entry.params = params;
            return statement;
          },
          async all<T>() {
            return { success: true, results: handle.sql.all<T>(query, entry.params) };
          },
        };
        statements.set(statement, entry);
        return statement;
      },
      async batch(prepared) {
        expect(calls).toEqual(["token", "fetch"]);
        entered();
        await commitGate;
        const results = handle.sql.transaction(() =>
          prepared.map((statement) => {
            const entry = statements.get(statement)!;
            handle.sql.run(entry.query, entry.params);
            return { success: true };
          }),
        );
        calls.push("committed");
        return results;
      },
    };
    const running = run({
      TENANCY_DB: central("eu"),
      PM_TENANT_EU_D1: binding,
      HOSTED_COLLECTOR_CONFIG: { ...configuration(calls), ingestDoFor: () => ingest },
    });
    await pendingBatch;
    expect((await ingest.state()).lastSnapshotId).toBeNull();
    expect(calls).toEqual(["token", "fetch"]);
    expect(handle.sql.all("SELECT * FROM pm_snapshots")).toEqual([]);
    release();
    const report = await running;
    expect((await ingest.state()).lastSnapshotId).toBe(`snap-fixture-${NOW}`);
    expect(report.landedBoardIds).toEqual(["fixture"]);
    expect(report.failedBoardIds).toEqual([]);
    expect(handle.sql.all("SELECT board_id FROM pm_snapshots")).toEqual([{ board_id: "fixture" }]);
    expect(calls).toEqual(["token", "fetch", "committed", "notified"]);
  } finally {
    handle.db.close();
  }
});

test("scheduled hosted composition captures configured events in the active jurisdiction D1", async () => {
  const calls: string[] = [];
  const statementRows: Array<{ query: string; params: readonly AsyncSqlValue[] }> = [];
  const selected: D1AtomicDatabaseLike = {
    prepare(query) {
      const entry = { query, params: [] as readonly AsyncSqlValue[] };
      const statement: D1PreparedStatementLike = {
        bind(...params) {
          entry.params = params;
          return statement;
        },
        async all<T>() {
          return { success: true, results: [] as T[] };
        },
      };
      statementRows.push(entry);
      return statement;
    },
    async batch(statements) {
      calls.push("atomic-batch");
      expect(statements).toHaveLength(1);
      expect(statementRows.at(-1)?.query).toContain("INSERT INTO pm_events_snapshots");
      expect(statementRows.at(-1)?.params[2]).toBe("aggregator-events");
      return [{ success: true }];
    },
  };
  const poison: D1AtomicDatabaseLike = {
    prepare() {
      throw new Error("wrong jurisdiction store");
    },
    async batch() {
      throw new Error("wrong jurisdiction store");
    },
  };
  const config = {
    ...configuration(calls),
    async fetchFn(url: string) {
      calls.push(`events-fetch:${url}`);
      return Response.json({ events: [{ id: "e1" }], pagination: { snapshotAt: NOW } });
    },
  };

  const report = await run({
    TENANCY_DB: central("eu"),
    HOSTED_COLLECTOR_CONFIG: config,
    PM_TENANT_US_D1: poison,
    PM_TENANT_EU_D1: selected,
    PM_TENANT_FEDRAMP_D1: poison,
    PM_AGGREGATOR_EVENTS_URL: "https://aggregator.test/api/events.json",
  });

  expect(report.landedBoardIds).toEqual([]);
  expect(calls).toEqual(["events-fetch:https://aggregator.test/api/events.json", "atomic-batch"]);
});

/** Oracle: after the real scheduled composer writes the active-jurisdiction D1, the async GET reader returns that exact source page and freshness; before it writes, the same GET stays explicitly unloaded. */
test("scheduled capture serves its selected-tenant snapshot with freshness while absence stays explicit", async () => {
  const selectedHandle = openTenantDb(":memory:");
  const otherHandle = openTenantDb(":memory:");
  try {
    const migrations = await tenantStoreMigrations();
    applyMigrations(selectedHandle.sql, migrations, () => NOW);
    applyMigrations(otherHandle.sql, migrations, () => NOW);
    const selected = sqliteD1(selectedHandle.sql);
    const other = sqliteD1(otherHandle.sql);
    const calls: string[] = [];
    const page = {
      events: [{ id: "event-1", source: "github", hash: "fixture-hash" }],
      health: { integrity: "ok" },
      pagination: { total: 1, snapshotAt: NOW, nextCursor: null },
      activity: { gaps: [], coverage: [{ source: "github", status: "complete" }] },
    };
    const config = {
      ...configuration(calls),
      async fetchFn(url: string) {
        calls.push(`events-fetch:${url}`);
        return Response.json(page);
      },
    };
    const read = createAsyncReadApiHandler({ db: d1AsyncDb(selected), now: () => NOW });
    const request = () => new Request("https://pm.test/api/events.json");

    const absent = await read(request());
    expect(absent.status).toBe(503);
    expect(await absent.json()).toEqual({
      error: "events projection is not loaded",
      freshness: { latestSnapshotAt: null },
    });

    const report = await run({
      TENANCY_DB: central("eu"),
      HOSTED_COLLECTOR_CONFIG: config,
      PM_TENANT_US_D1: other,
      PM_TENANT_EU_D1: selected,
      PM_TENANT_FEDRAMP_D1: other,
      PM_AGGREGATOR_EVENTS_URL: "https://aggregator.test/api/events.json",
    });
    expect(report.landedBoardIds).toEqual([]);
    expect(calls).toEqual(["events-fetch:https://aggregator.test/api/events.json"]);

    const selectedRows = selectedHandle.sql.all<{
      snapshot_id: string;
      generated_at: string;
      source: string;
      events_json: string;
    }>("SELECT snapshot_id, generated_at, source, events_json FROM pm_events_snapshots");
    expect(selectedRows).toHaveLength(1);
    expect(otherHandle.sql.all("SELECT snapshot_id FROM pm_events_snapshots")).toEqual([]);

    const served = await read(request());
    expect(served.status).toBe(200);
    expect(await served.json()).toEqual({
      generatedAt: NOW,
      source: "aggregator-events",
      freshness: { latestSnapshotAt: NOW, snapshotId: selectedRows[0]!.snapshot_id },
      page,
    });
    expect(JSON.parse(selectedRows[0]!.events_json)).toEqual(page);
  } finally {
    selectedHandle.db.close();
    otherHandle.db.close();
  }
});

test("configured events capture refuses a collector without the selected tenant D1 store", async () => {
  const calls: string[] = [];
  await expect(
    run({
      HOSTED_COLLECTOR: {},
      PM_AGGREGATOR_EVENTS_URL: "https://aggregator.test/api/events.json",
    }),
  ).rejects.toThrow("hosted events capture requires the jurisdiction-selected D1 composition");
  expect(calls).toEqual([]);
});
