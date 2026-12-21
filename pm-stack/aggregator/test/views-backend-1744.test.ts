// #1744 Move 1 step 2: the saved-view backend switch routes every
// runtime read and mutation to the selected store. The fake remote is
// the oracle: its rows are canonical in Turso mode, and failures must
// not be reported as successful in-memory mutations.
import { describe, expect, test } from "bun:test";
import { Database } from "bun:sqlite";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { ViewsStore, type SavedView, type ViewsRuntimeRemote } from "../src/views.ts";
import { createTursoViewsRemote } from "../src/remote-stores.ts";
import type { SqlBatchCondition, SqlClient } from "../src/sql-client.ts";
import { createTursoStoreClient, decodeStoreRow, storeStatement } from "../src/turso-stores.ts";

class FakeViewsRemote implements ViewsRuntimeRemote {
  rows: SavedView[];
  calls: string[] = [];
  failNext: string | null = null;

  constructor(rows: SavedView[] = []) {
    this.rows = structuredClone(rows);
  }

  private trip(operation: string): void {
    this.calls.push(operation);
    if (this.failNext === operation) {
      this.failNext = null;
      throw new Error(`fake ${operation} failure`);
    }
  }

  async loadAll(): Promise<SavedView[]> {
    this.trip("loadAll");
    return structuredClone(this.rows);
  }

  async insertView(view: SavedView): Promise<void> {
    this.trip("insertView");
    if (
      this.rows.some(
        (row) => row.owner === view.owner && row.name.trim().toLowerCase() === view.name.trim().toLowerCase(),
      )
    ) {
      throw new Error("duplicate owner/name");
    }
    this.rows.push(structuredClone(view));
  }

  async renameView(id: string, owner: string, name: string, updatedAt: string): Promise<SavedView | null> {
    this.trip("renameView");
    const row = this.rows.find((candidate) => candidate.id === id && candidate.owner === owner);
    if (!row) return null;
    if (
      this.rows.some(
        (candidate) =>
          candidate.owner === owner && candidate.id !== id && candidate.name.toLowerCase() === name.toLowerCase(),
      )
    ) {
      throw new Error("duplicate owner/name");
    }
    row.name = name;
    row.updatedAt = updatedAt;
    return structuredClone(row);
  }

  async removeView(id: string, owner: string): Promise<boolean> {
    this.trip("removeView");
    const before = this.rows.length;
    this.rows = this.rows.filter((row) => !(row.id === id && row.owner === owner));
    return this.rows.length !== before;
  }

  async setDefaultView(
    id: string | null,
    owner: string,
    updatedAt: string,
  ): Promise<{ changed: boolean; view: SavedView | null }> {
    this.trip("setDefaultView");
    const target = id === null ? null : (this.rows.find((row) => row.id === id && row.owner === owner) ?? null);
    if (id !== null && !target) return { changed: false, view: null };
    for (const row of this.rows) {
      if (row.owner !== owner) continue;
      const next = row === target;
      if (row.isDefault !== next) row.updatedAt = updatedAt;
      row.isDefault = next;
    }
    return { changed: true, view: target ? structuredClone(target) : null };
  }
}

const filters = { repo: "developing-today/code" };
const saved = (overrides: Partial<SavedView> = {}): SavedView => ({
  id: "view-a",
  name: "Alpha",
  owner: "agent:one",
  filters,
  isDefault: false,
  createdAt: "2026-12-05T00:00:00.000Z",
  updatedAt: "2026-12-05T00:00:00.000Z",
  ...overrides,
});

function fixture() {
  const dir = mkdtempSync(join(tmpdir(), "agg-views-backend-1744-"));
  const file = join(dir, "views.json");
  return { dir, file, cleanup: () => rmSync(dir, { recursive: true, force: true }) };
}

function localSqlClient(db: Database): SqlClient {
  return {
    ref: "local-agg-views-oracle",
    async query<T>(input: string): Promise<T[]> {
      const { sql, args } = storeStatement(input);
      return db
        .query(sql)
        .all(...args.map((arg) => arg.value))
        .map((row) => decodeStoreRow(row as Record<string, unknown>)) as T[];
    },
    async batch(steps: readonly { sql: string; condition?: SqlBatchCondition }[]): Promise<void> {
      const run = db.transaction(() => {
        const stepOk: boolean[] = [];
        let failed = false;
        const conditionOk = (condition: SqlBatchCondition): boolean => {
          if (condition.type === "ok") return stepOk[condition.step] === true;
          return !conditionOk(condition.cond);
        };
        for (const step of steps) {
          if (step.condition && !conditionOk(step.condition)) {
            stepOk.push(false);
            continue;
          }
          const command = step.sql.trim().toLowerCase();
          try {
            if (command !== "begin" && command !== "commit" && command !== "rollback") {
              const { sql, args } = storeStatement(step.sql);
              db.query(sql).all(...args.map((arg) => arg.value));
            }
            stepOk.push(true);
          } catch {
            failed = true;
            stepOk.push(false);
          }
        }
        if (failed) throw new Error("local SQL batch failed");
      });
      run();
    },
  };
}

function createViewsDb() {
  const db = new Database(":memory:");
  db.exec(`create table agg_views (
    id text primary key,
    name text not null,
    owner text not null,
    filters text not null,
    is_default integer not null default 0,
    created_at text not null,
    updated_at text not null
  );
  create unique index agg_views_owner_name_idx on agg_views(owner, lower(name));
  create unique index agg_views_owner_default_idx on agg_views(owner) where is_default;`);
  return db;
}

describe("saved views backend switch (#1744 slice 2)", () => {
  test("file mode keeps its existing JSON round-trip and never calls a remote", async () => {
    const f = fixture();
    try {
      const store = new ViewsStore(f.file);
      const view = await store.save({ owner: "agent:one", name: "Alpha", filters });
      expect(await store.get(view.id)).toEqual(view);
      expect(existsSync(f.file)).toBe(true);
    } finally {
      f.cleanup();
    }
  });

  test("Turso adapter preserves per-owner constraints and atomically changes the default", async () => {
    using db = createViewsDb();
    const remote = createTursoViewsRemote(async () => localSqlClient(db));
    const first = saved({ id: "first", isDefault: true });
    const second = saved({ id: "second", name: "Beta", isDefault: false });
    await remote.insertViews([first, second]);

    expect(await remote.setDefaultView("second", first.owner, "2026-12-05T01:00:00.000Z")).toMatchObject({
      changed: true,
      view: { id: "second", isDefault: true },
    });
    expect(await remote.setDefaultView("second", first.owner, "2026-12-05T01:00:00.000Z")).toMatchObject({
      changed: true,
      view: { id: "second", isDefault: true },
    });
    expect((await remote.loadAll()).map(({ id, isDefault }) => [id, isDefault])).toEqual([
      ["first", false],
      ["second", true],
    ]);
    await expect(remote.renameView("first", first.owner, "beta", "2026-12-05T02:00:00.000Z")).rejects.toThrow();
    expect(await remote.setDefaultView(null, first.owner, "2026-12-05T03:00:00.000Z")).toEqual({
      changed: true,
      view: null,
    });
    expect((await remote.loadAll()).every(({ isDefault }) => !isDefault)).toBe(true);
    expect(await remote.renameView("second", "someone-else", "Gamma", "2026-12-05T02:00:00.000Z")).toBeNull();
    await expect(remote.insertView(saved({ id: "third", name: "beta" }))).rejects.toThrow();
    expect(await remote.removeView("second", "someone-else")).toBe(false);
    expect(await remote.removeView("second", first.owner)).toBe(true);
    expect(await remote.removeView("second", first.owner)).toBe(false);
  });

  test("a failed transactional default change preserves the prior default row", async () => {
    using db = createViewsDb();
    const remote = createTursoViewsRemote(async () => localSqlClient(db));
    const first = saved({ id: "first", isDefault: true });
    const second = saved({ id: "second", name: "Beta", isDefault: false });
    await remote.insertViews([first, second]);
    db.exec(`create trigger reject_target_default before update on agg_views
      when new.id = 'second' and new.is_default = 1
      begin select raise(abort, 'fixture rejection'); end;`);

    await expect(remote.setDefaultView("second", first.owner, "2026-12-05T01:00:00.000Z")).rejects.toThrow(
      "local SQL batch failed",
    );
    expect((await remote.loadAll()).map(({ id, isDefault }) => [id, isDefault])).toEqual([
      ["first", true],
      ["second", false],
    ]);
  });

  test("Turso mode loads remote rows and routes CRUD/default mutations only through the remote", async () => {
    const f = fixture();
    const initial = saved();
    const remote = new FakeViewsRemote([initial, saved({ id: "view-b", name: "Beta" })]);
    try {
      const store = new ViewsStore(f.file, remote);
      expect(await store.all()).toEqual(remote.rows);
      expect(await store.defaultFor(initial.owner)).toBeNull();

      const second = await store.save({ owner: initial.owner, name: "Gamma", filters: { state: "open" } });
      expect(await store.rename(second.id, initial.owner, "Renamed")).toMatchObject({ name: "Renamed" });
      expect(await store.setDefault(second.id, initial.owner)).toMatchObject({ id: second.id, isDefault: true });
      expect(await store.setDefault(null, initial.owner)).toBeNull();
      expect(await store.remove(second.id, initial.owner)).toBe(true);

      expect(remote.calls).toEqual([
        "loadAll",
        "insertView",
        "renameView",
        "setDefaultView",
        "setDefaultView",
        "removeView",
      ]);
      expect(await store.all()).toEqual(remote.rows);
      expect(existsSync(f.file)).toBe(false);
    } finally {
      f.cleanup();
    }
  });

  test("remote failures never become successful in-memory mutations or file fallbacks", async () => {
    const f = fixture();
    const existing = saved();
    const remote = new FakeViewsRemote([existing]);
    try {
      const store = new ViewsStore(f.file, remote);
      expect(await store.all()).toEqual([existing]);

      remote.failNext = "insertView";
      await expect(store.save({ owner: existing.owner, name: "Gamma", filters: { state: "open" } })).rejects.toThrow(
        "fake insertView failure",
      );
      expect(await store.all()).toEqual([existing]);

      remote.failNext = "renameView";
      await expect(store.rename(existing.id, existing.owner, "Changed")).rejects.toThrow("fake renameView failure");
      expect(await store.get(existing.id)).toEqual(existing);

      remote.failNext = "setDefaultView";
      await expect(store.setDefault(existing.id, existing.owner)).rejects.toThrow("fake setDefaultView failure");
      expect(await store.get(existing.id)).toEqual(existing);

      remote.failNext = "removeView";
      await expect(store.remove(existing.id, existing.owner)).rejects.toThrow("fake removeView failure");
      expect(await store.get(existing.id)).toEqual(existing);
      expect(existsSync(f.file)).toBe(false);
    } finally {
      f.cleanup();
    }
  });

  test("the Turso batch client accepts successful guarded transactions and rejects step errors", async () => {
    let requestBody: Record<string, unknown> | null = null;
    const fetchSuccess = (async (_input: Parameters<typeof fetch>[0], init: Parameters<typeof fetch>[1]) => {
      requestBody = JSON.parse(String(init?.body)) as Record<string, unknown>;
      return Response.json({
        results: [
          {
            type: "ok",
            response: {
              type: "batch",
              result: { step_results: [{}, {}, {}], step_errors: [null, null, null] },
            },
          },
          { type: "ok", response: { type: "close" } },
        ],
      });
    }) as typeof fetch;
    const client = createTursoStoreClient("libsql://example.turso.io", "test-token", fetchSuccess);
    await client.batch!([
      { sql: "begin" },
      { sql: "update public.agg_views set is_default = false", condition: { type: "ok", step: 0 } },
      { sql: "commit", condition: { type: "ok", step: 1 } },
    ]);
    expect(requestBody).toMatchObject({
      requests: [
        {
          type: "batch",
          batch: {
            steps: [
              { stmt: { sql: "begin", want_rows: true } },
              {
                condition: { type: "ok", step: 0 },
                stmt: { sql: "update agg_views set is_default = false", want_rows: true },
              },
              { condition: { type: "ok", step: 1 }, stmt: { sql: "commit", want_rows: true } },
            ],
          },
        },
        { type: "close" },
      ],
    });

    const fetchFailure = (async (_input: Parameters<typeof fetch>[0], _init: Parameters<typeof fetch>[1]) =>
      Response.json({
        results: [
          {
            type: "ok",
            response: {
              type: "batch",
              result: { step_results: [{}, null], step_errors: [null, { message: "secret SQL must not surface" }] },
            },
          },
          { type: "ok", response: { type: "close" } },
        ],
      })) as typeof fetch;
    const failing = createTursoStoreClient("libsql://example.turso.io", "test-token", fetchFailure);
    await expect(failing.batch!([{ sql: "begin" }, { sql: "bad" }])).rejects.toThrow("Turso store batch failed");
  });
});
