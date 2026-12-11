/**
 * CF-5c (#14969) snapshot-write oracle: the synchronous landSnapshot
 * on real migrated SQLite. The D1 fake executes prepared statements in
 * one real SQLite transaction, not independent autocommit writes.
 * Invariants: board isolation, append-only headers, metadata preservation,
 * and all-or-nothing landing even when the last statement fails.
 */
import { expect, test } from "bun:test";
import {
  asyncCollectorStore,
  landSnapshot,
  landSnapshotAsync,
  loadRegistry,
  loadRegistryAsync,
  recordIngestFinding,
  recordIngestFindingAsync,
  type LandedSnapshot,
} from "../src/collector/store.ts";
import { runHostedCollector, type CollectorDeps } from "../src/collector/collector.ts";
import { IngestDO, MemoryIngestStorage, type IngestState } from "../src/collector/ingest-do.ts";
import type { ProjectPoolItem } from "../src/collector/pool.ts";
import { d1AtomicDb, type D1AtomicDatabaseLike, type D1PreparedStatementLike } from "../src/tenant-store/d1.ts";
import type { AsyncSqlValue } from "../src/tenant-store/libsql-http.ts";
import { tenantStoreMigrations } from "../src/tenant-store/load.ts";
import { applyMigrations, type SqlDb } from "../src/tenant-store/migrate.ts";
import { openTenantDb } from "../src/tenant-store/sqlite.ts";

const NOW = "2026-12-11T06:00:00.000Z";
const REPO = "example/project";
function item(number: number): ProjectPoolItem {
  const url = `https://github.com/${REPO}/issues/${number}`;
  return {
    id: `PVTI_${number}`,
    ref: `${REPO}#${number}`,
    repo: REPO,
    number,
    title: `item ${number}`,
    url,
    issueUrl: url,
    projectUrl: "https://github.com/orgs/example/projects/1",
    contentKind: "issue",
    state: "open",
    status: "Todo",
    area: null,
    horizon: null,
    kind: null,
    databaseId: number * 10,
    author: "fixture",
    labels: ["fixture"],
    parentRef: `${REPO}#90`,
    epicRef: `${REPO}#80`,
    blockedBy: [`${REPO}#70`],
    blocks: [],
    historicalParentRefs: [`${REPO}#60`],
    spawnRollup: { total: 1, done: 0, inProgress: 1, blocking: [] },
    edgeDiagnostics: [{ relation: "parent", state: "unavailable", target: `${REPO}#90` }],
    milestone: { title: "next", dueOn: null, closedAt: null },
    subIssuesSummary: { total: 1, completed: 0 },
    updatedAt: NOW,
  };
}
function snapshot(
  boardId: string,
  id: string,
  items: ProjectPoolItem[],
  bodies?: ReadonlyMap<string, string>,
): LandedSnapshot {
  return {
    snapshotId: id,
    boardId,
    generatedAt: NOW,
    now: NOW,
    items,
    bodies,
    counts: { reportedTotal: items.length + 1, emittedEntries: items.length },
    audit: {
      title: "fixture",
      number: 1,
      url: "https://github.com/orgs/example/projects/1",
      generatedAt: NOW,
      totalItems: items.length,
      fields: [],
      views: [],
      counts: { status: {}, area: {}, repo: {} },
    },
  };
}
function metadata(lane: string): string {
  const block = {
    pm_meta: 1,
    direct_parent: { repo: REPO, number: 90, kind: "epic" },
    links: [],
    lineage: { design: null, roadmap_item: null, priority: null },
    provenance: {
      queue_id: null,
      session_id: "fixture",
      lane,
      host: null,
      worktree: null,
      picked_up_at: null,
      work_started_at: null,
      created_at: null,
      model: null,
      lane_start_issues: [],
    },
  };
  return `<!-- pm-metadata:start -->\n\`\`\`json\n${JSON.stringify(block)}\n\`\`\`\n<!-- pm-metadata:end -->`;
}
async function database() {
  const handle = openTenantDb();
  applyMigrations(handle.sql, await tenantStoreMigrations(), () => NOW);
  for (const [index, boardId] of ["a", "b"].entries()) {
    handle.sql.run(
      `INSERT INTO pm_boards (board_id, org, number, node_id, url, role, sibling_order, title, recorded_at)
      VALUES (?, 'example', ?, ?, ?, 'project', ?, ?, ?)`,
      [
        boardId,
        index + 1,
        `PVT_${boardId}`,
        `https://github.com/orgs/example/projects/${index + 1}`,
        index,
        boardId,
        NOW,
      ],
    );
  }
  handle.sql.run(
    `INSERT INTO pm_writer_leases (board_id, writer, epoch, heartbeat_at, updated_at)
    VALUES ('a', 'hosted', 7, ?, ?)`,
    [NOW, NOW],
  );
  return handle;
}

/** The fake deliberately cannot execute writes through all(). */
function transactionalD1(sql: SqlDb) {
  const statements = new Map<D1PreparedStatementLike, { sql: string; params: readonly AsyncSqlValue[] }>();
  const batches: string[][] = [];
  const reads: string[] = [];
  let beforeCommit: (() => Promise<void>) | undefined;
  const binding: D1AtomicDatabaseLike = {
    prepare(query) {
      const entry = { sql: query, params: [] as readonly AsyncSqlValue[] };
      const statement: D1PreparedStatementLike = {
        bind(...params) {
          entry.params = params;
          return statement;
        },
        async all<T>() {
          if (!query.startsWith("SELECT")) throw new Error("writes must use batch");
          reads.push(query);
          return { success: true, results: sql.all<T>(query, entry.params) };
        },
      };
      statements.set(statement, entry);
      return statement;
    },
    async batch(prepared) {
      const entries = prepared.map((statement) => {
        const entry = statements.get(statement);
        if (!entry) throw new Error("unknown prepared statement");
        return entry;
      });
      batches.push(entries.map((entry) => entry.sql));
      await beforeCommit?.();
      return sql.transaction(() =>
        entries.map((entry) => {
          sql.run(entry.sql, entry.params);
          return { success: true };
        }),
      );
    },
  };
  return {
    binding,
    batches,
    reads,
    gate: (fn: () => Promise<void>) => {
      beforeCommit = fn;
    },
  };
}
function state(sql: SqlDb) {
  return {
    snapshots: sql.all("SELECT * FROM pm_snapshots ORDER BY snapshot_id"),
    items: sql.all("SELECT * FROM pm_items ORDER BY board_id, item_id"),
    metadata: sql.all("SELECT * FROM pm_item_metadata ORDER BY ref"),
  };
}

test("async landing matches the sync SQLite oracle across replacement, empty pools and invalid metadata", async () => {
  const sync = await database();
  const async = await database();
  try {
    const d1 = transactionalD1(async.sql);
    const adapter = d1AtomicDb(d1.binding);
    const steps = [
      snapshot("b", "b1", [item(9)]), // no lease => epoch zero
      snapshot(
        "a",
        "a1",
        [item(1), item(2)],
        new Map([
          [item(1).ref, metadata("first")],
          [item(2).ref, metadata("old")],
        ]),
      ),
      snapshot(
        "a",
        "a2",
        [item(1), { ...item(2), state: "closed" as const, closedAt: NOW }],
        new Map([
          [item(1).ref, metadata("updated")],
          [item(2).ref, metadata("bad").replace('"pm_meta":1', '"pm_meta":99')],
        ]),
      ),
      snapshot(
        "a",
        "a3",
        [item(1)],
        new Map([[item(1).ref, "<!-- pm-metadata:start -->\nnot json\n<!-- pm-metadata:end -->"]]),
      ),
      snapshot("a", "a4", []),
    ];
    for (const step of steps) {
      landSnapshot(sync.sql, step);
      await landSnapshotAsync(adapter, step);
      expect(state(async.sql)).toEqual(state(sync.sql));
    }
    expect(d1.batches).toHaveLength(steps.length);
    expect(d1.reads).toEqual(steps.map(() => "SELECT epoch FROM pm_writer_leases WHERE board_id = ?"));
    expect(d1.batches[1]).toHaveLength(6); // header, delete, 2 items, 2 metadata copies
    expect(async.sql.all("SELECT board_id, epoch FROM pm_snapshots ORDER BY snapshot_id")).toEqual([
      { board_id: "a", epoch: 7 },
      { board_id: "a", epoch: 7 },
      { board_id: "a", epoch: 7 },
      { board_id: "a", epoch: 7 },
      { board_id: "b", epoch: 0 },
    ]);
    expect(async.sql.all("SELECT board_id FROM pm_items")).toEqual([{ board_id: "b" }]);
    expect(async.sql.all("SELECT provenance_lane FROM pm_item_metadata ORDER BY ref")).toEqual([
      { provenance_lane: "updated" },
      { provenance_lane: "old" },
    ]);
  } finally {
    sync.db.close();
    async.db.close();
  }
});

test("late metadata failure rolls back header, deletion, item inserts and earlier metadata copies", async () => {
  const handle = await database();
  try {
    landSnapshot(handle.sql, snapshot("a", "old", [item(1)], new Map([[item(1).ref, metadata("old")]])));
    landSnapshot(handle.sql, snapshot("b", "other", [item(9)]));
    const before = state(handle.sql);
    handle.sql.exec(`CREATE TRIGGER reject_last_metadata BEFORE INSERT ON pm_item_metadata
      WHEN NEW.ref = '${REPO}#3' BEGIN SELECT RAISE(ABORT, 'late metadata failure'); END`);
    const d1 = transactionalD1(handle.sql);
    const next = snapshot(
      "a",
      "failed",
      [item(2), item(3)],
      new Map([
        [item(2).ref, metadata("new")],
        [item(3).ref, metadata("last")],
      ]),
    );
    await expect(landSnapshotAsync(d1AtomicDb(d1.binding), next)).rejects.toThrow("late metadata failure");
    expect(d1.batches).toHaveLength(1);
    expect(d1.batches[0]).toHaveLength(6);
    expect(state(handle.sql)).toEqual(before);
  } finally {
    handle.db.close();
  }
});

test("landing remains pending until batch commits and propagates asynchronous rejection", async () => {
  const handle = await database();
  try {
    const d1 = transactionalD1(handle.sql);
    let release!: () => void;
    let entered!: () => void;
    const started = new Promise<void>((resolve) => {
      entered = resolve;
    });
    const gate = new Promise<void>((resolve) => {
      release = resolve;
    });
    d1.gate(async () => {
      entered();
      await gate;
    });
    let settled = false;
    const landing = landSnapshotAsync(d1AtomicDb(d1.binding), snapshot("a", "pending", [item(1)])).then(() => {
      settled = true;
    });
    await started;
    expect(settled).toBe(false);
    expect(state(handle.sql).snapshots).toEqual([]);
    release();
    await landing;
    expect(settled).toBe(true);
    expect(state(handle.sql).snapshots).toHaveLength(1);
    const before = state(handle.sql);
    d1.gate(async () => {
      throw new Error("batch rejected");
    });
    await expect(landSnapshotAsync(d1AtomicDb(d1.binding), snapshot("a", "rejected", []))).rejects.toThrow(
      "batch rejected",
    );
    expect(state(handle.sql)).toEqual(before);
  } finally {
    handle.db.close();
  }
});

test("D1 atomic adapter rejects failed/malformed batch results and read failures before writes", async () => {
  const handle = await database();
  try {
    const fake = transactionalD1(handle.sql);
    for (const result of [[], [{ success: false }], [{ success: true }, { success: false }]]) {
      const binding: D1AtomicDatabaseLike = {
        ...fake.binding,
        async batch() {
          return result;
        },
      };
      await expect(landSnapshotAsync(d1AtomicDb(binding), snapshot("a", "bad", []))).rejects.toThrow(
        "D1 atomic batch failed or returned a malformed result",
      );
    }
    const readFailure: D1AtomicDatabaseLike = {
      ...fake.binding,
      prepare() {
        throw new Error("epoch unavailable");
      },
    };
    await expect(landSnapshotAsync(d1AtomicDb(readFailure), snapshot("a", "read-failed", []))).rejects.toThrow(
      "epoch unavailable",
    );
    expect(fake.batches).toHaveLength(0);
    expect(state(handle.sql).snapshots).toEqual([]);
  } finally {
    handle.db.close();
  }
});

function deferred() {
  let resolve!: () => void;
  const promise = new Promise<void>((done) => {
    resolve = done;
  });
  return { promise, resolve };
}

/** GraphQL wire fixtures, parsed through the real fetch/pool pipeline. */
function collectorHarness(sql: SqlDb) {
  const d1 = transactionalD1(sql);
  const store = asyncCollectorStore(d1AtomicDb(d1.binding));
  const dos = new Map<string, IngestDO>();
  const storages = new Map<string, MemoryIngestStorage>();
  const notifications: string[] = [];
  const requests: { boardId: string; etag: string | null }[] = [];
  let now = NOW;
  const pages = new Map<string, ProjectPoolItem[]>([
    ["a", [{ ...item(1), parentRef: `${REPO}#2`, epicRef: undefined, spawnRollup: undefined }]],
    ["b", [{ ...item(2), parentRef: undefined, epicRef: undefined, kind: "Epic", spawnRollup: undefined }]],
  ]);
  const deps: CollectorDeps = {
    store,
    tokens: async () => "fixture-token",
    async fetchFn(_input, init) {
      const boardId = JSON.parse(String(init?.body)).variables.id.replace("PVT_", "");
      const headers = init?.headers as Record<string, string>;
      requests.push({ boardId, etag: headers["If-None-Match"] ?? null });
      const items = pages.get(boardId)!;
      return new Response(
        JSON.stringify({
          data: {
            node: {
              title: boardId,
              number: boardId === "a" ? 1 : 2,
              url: `https://github.com/orgs/example/projects/${boardId === "a" ? 1 : 2}`,
              fields: { nodes: [] },
              views: { nodes: [] },
              items: {
                totalCount: items.length,
                pageInfo: { hasNextPage: false, endCursor: null },
                nodes: items.map((value) => ({
                  id: value.id,
                  type: "ISSUE",
                  fieldValues: { nodes: [{ name: value.kind, field: { name: "Kind" } }] },
                  content: {
                    number: value.number,
                    title: value.title,
                    body: "",
                    state: "OPEN",
                    url: value.url,
                    repository: { nameWithOwner: value.repo },
                    updatedAt: NOW,
                    closedAt: null,
                    parent: value.parentRef
                      ? { number: Number(value.parentRef.split("#")[1]), repository: { nameWithOwner: REPO } }
                      : null,
                    labels: { nodes: [] },
                    blockedBy: { nodes: [] },
                    blocking: { nodes: [] },
                  },
                })),
              },
            },
          },
        }),
        { headers: { etag: `"${boardId}-${now}"` } },
      );
    },
    ingestDoFor(id) {
      let entry = dos.get(id);
      if (!entry) {
        const storage = new MemoryIngestStorage();
        storages.set(id, storage);
        entry = new IngestDO(storage);
        dos.set(id, entry);
      }
      return entry;
    },
    boardDoFor: (id) => ({
      async snapshotLanded() {
        notifications.push(id);
      },
    }),
    now: () => now,
  };
  return {
    deps,
    d1,
    store,
    dos,
    storages,
    notifications,
    requests,
    pages,
    setNow: (value: string) => {
      now = value;
    },
  };
}

const NEXT = "2026-12-11T07:00:00.000Z";

test("oracle: pending async batch prevents cursor publication, notification and run completion", async () => {
  const handle = await database();
  const release = deferred();
  const landings: Promise<void>[] = [];
  let running: Promise<unknown> | undefined;
  try {
    const h = collectorHarness(handle.sql);
    const land = h.store.landSnapshot;
    h.store.landSnapshot = (snapshot) => {
      const pending = Promise.resolve(land(snapshot));
      landings.push(pending);
      return pending;
    };
    const entered = deferred();
    h.d1.gate(async () => {
      entered.resolve();
      await release.promise;
    });
    let settled = false;
    running = runHostedCollector(h.deps).then((report) => {
      settled = true;
      return report;
    });
    await entered.promise;
    // Flush the collector's other async steps without releasing the batch.
    await new Promise((done) => setTimeout(done, 0));
    expect(settled).toBe(false);
    expect((await h.deps.ingestDoFor("a").state()).lastSnapshotId).toBeNull();
    expect(h.notifications).toEqual([]);
    expect(state(handle.sql).snapshots).toEqual([]);
    release.resolve();
    const report = await running;
    expect(report).toMatchObject({ landedBoardIds: ["a", "b"], failedBoardIds: [] });
    expect(h.notifications).toEqual(["a", "b"]);
  } finally {
    release.resolve();
    await running;
    await Promise.all(landings);
    handle.db.close();
  }
});

test("oracle: rejected async landing preserves old rows and ETag, isolates boards and retries", async () => {
  const handle = await database();
  try {
    const h = collectorHarness(handle.sql);
    await runHostedCollector(h.deps);
    const oldRows = handle.sql.all("SELECT * FROM pm_items WHERE board_id = 'a'");
    const oldCursor = await h.deps.ingestDoFor("a").state();
    h.notifications.length = 0;
    h.setNow(NEXT);
    handle.sql.exec(`CREATE TRIGGER reject_a BEFORE INSERT ON pm_snapshots
      WHEN NEW.board_id = 'a' BEGIN SELECT RAISE(ABORT, 'async landing rejected'); END`);
    const report = await runHostedCollector(h.deps);
    expect(report.failedBoardIds).toEqual(["a"]);
    expect(report.landedBoardIds).toEqual(["b"]);
    expect(handle.sql.all("SELECT * FROM pm_items WHERE board_id = 'a'")).toEqual(oldRows);
    const cursor = await h.deps.ingestDoFor("a").state();
    expect(cursor.etag).toBe(oldCursor.etag);
    expect(cursor.lastSnapshotId).toBe(oldCursor.lastSnapshotId);
    expect(h.notifications).toEqual(["b"]);
    expect(handle.sql.all("SELECT board_id, kind, epoch FROM pm_reconcile_findings")).toEqual([
      { board_id: "a", kind: "ingest-failure", epoch: 7 },
    ]);
    handle.sql.exec("DROP TRIGGER reject_a");
    h.setNow("2026-12-11T08:00:00.000Z");
    h.requests.length = 0;
    expect((await runHostedCollector(h.deps)).landedBoardIds).toEqual(["a", "b"]);
    expect(h.requests[0]).toEqual({ boardId: "a", etag: oldCursor.etag });
  } finally {
    handle.db.close();
  }
});

test("oracle: async commit followed by cursor rejection remains landed with cursorError and notification", async () => {
  const handle = await database();
  try {
    const h = collectorHarness(handle.sql);
    class RejectCursor extends MemoryIngestStorage {
      override async put<T>(key: string, value: T): Promise<void> {
        if ((value as IngestState).lastSnapshotId !== null) {
          expect(handle.sql.all("SELECT snapshot_id FROM pm_snapshots WHERE board_id = 'a'")).toHaveLength(1);
          throw new Error("async cursor unavailable");
        }
        await super.put(key, value);
      }
    }
    h.dos.set("a", new IngestDO(new RejectCursor()));
    const report = await runHostedCollector(h.deps);
    expect(report.boards[0]).toMatchObject({ outcome: "landed", cursorError: "async cursor unavailable" });
    expect(report.landedBoardIds).toEqual(["a", "b"]);
    expect(h.notifications).toEqual(["a", "b"]);
    expect((await h.deps.ingestDoFor("a").state()).etag).toBeNull();
  } finally {
    handle.db.close();
  }
});

test("oracle: async diagnostics are awaited and rejection cannot abort unrelated boards", async () => {
  const handle = await database();
  const release = deferred();
  let running: Promise<unknown> | undefined;
  try {
    const h = collectorHarness(handle.sql);
    const entered = deferred();
    const finding = h.store.recordIngestFinding;
    h.store.recordIngestFinding = async (input) => {
      entered.resolve();
      await release.promise;
      await finding(input); // real D1 diagnostic write fails asynchronously
    };
    handle.sql.exec(`CREATE TRIGGER reject_diagnostic BEFORE INSERT ON pm_reconcile_findings
      BEGIN SELECT RAISE(ABORT, 'diagnostic rejected'); END`);
    h.deps.tokens = async () => {
      throw new Error("token unavailable");
    };
    let settled = false;
    running = runHostedCollector(h.deps).then((report) => {
      settled = true;
      return report;
    });
    await entered.promise;
    await new Promise((done) => setTimeout(done, 0));
    expect(settled).toBe(false);
    release.resolve();
    expect(await running).toMatchObject({ failedBoardIds: ["a", "b"], landedBoardIds: [] });
    // Deferral and landing failure use the same fail-soft async diagnostic path.
    h.setNow(NEXT);
    h.deps.tokens = async () => "fixture-token";
    const a = h.deps.ingestDoFor("a");
    await a.runSerialized(async (value) => ({
      result: null,
      next: {
        ...value,
        rate: { limit: 1, remaining: 0, resetAt: 1893456000 },
      },
    }));
    handle.sql.exec(`CREATE TRIGGER reject_landing BEFORE INSERT ON pm_snapshots
      WHEN NEW.board_id = 'b' BEGIN SELECT RAISE(ABORT, 'landing rejected'); END`);
    const report = await runHostedCollector(h.deps);
    expect(report.boards.map((board) => board.outcome)).toEqual(["deferred", "failed"]);
    expect(h.notifications).toEqual([]);
  } finally {
    release.resolve();
    await running;
    handle.db.close();
  }
});

test("oracle: async registry waits before fetching and shares sync mapping, validation and diagnostic SQL", async () => {
  const handle = await database();
  try {
    const h = collectorHarness(handle.sql);
    const entered = deferred();
    const release = deferred();
    const load = h.store.loadRegistry;
    h.store.loadRegistry = async () => {
      entered.resolve();
      await release.promise;
      return load();
    };
    const running = runHostedCollector(h.deps);
    await entered.promise;
    expect(h.requests).toEqual([]);
    release.resolve();
    await running;
    const db = d1AtomicDb(h.d1.binding);
    expect(await loadRegistryAsync(db)).toEqual(loadRegistry(handle.sql));
    for (const boardId of ["a", "b"]) {
      const input = {
        findingId: `sync-${boardId}`,
        boardId,
        kind: "ingest-deferred" as const,
        severity: "warning" as const,
        summary: "fixture",
        detail: { resetAt: 1 },
        now: NOW,
      };
      recordIngestFinding(handle.sql, input);
      await recordIngestFindingAsync(db, { ...input, findingId: `async-${boardId}` });
      const rows = handle.sql.all<Record<string, unknown>>(
        "SELECT * FROM pm_reconcile_findings WHERE board_id = ? ORDER BY finding_id",
        [boardId],
      );
      expect(rows.map(({ finding_id, ...row }) => row)[0]).toEqual(rows.map(({ finding_id, ...row }) => row)[1]);
    }
    // Nonempty passes the SQL CHECK but fails the BoardDef PVT_ validator.
    handle.sql.run("UPDATE pm_boards SET node_id = 'invalid-node' WHERE board_id = 'a'");
    expect(() => loadRegistry(handle.sql)).toThrow("invalid board registry row a");
    await expect(loadRegistryAsync(db)).rejects.toThrow("invalid board registry row a");
    h.store.loadRegistry = load;
    h.requests.length = 0;
    await expect(runHostedCollector(h.deps)).rejects.toThrow("invalid board registry row a");
    expect(h.requests).toEqual([]);
  } finally {
    handle.db.close();
  }
});

for (const mode of ["sync", "async"] as const) {
  test(`oracle: ${mode} collector matches merged ancestry model and discards superseded candidates`, async () => {
    const handle = await database();
    try {
      const h = collectorHarness(handle.sql);
      const deps: CollectorDeps = mode === "sync" ? { ...h.deps, store: undefined, db: handle.sql } : h.deps;
      const report = await runHostedCollector(deps);
      expect(report.landedBoardIds).toEqual(["a", "b"]);
      expect(handle.sql.all("SELECT number, epic_ref FROM pm_items ORDER BY number")).toEqual([
        { number: 1, epic_ref: `${REPO}#2` },
        { number: 2, epic_ref: null },
      ]);
      // Pause the older run after its a fetch. A newer revision owns a by
      // the time b finishes, so only the newer a candidate may commit.
      h.setNow(NEXT);
      const entered = deferred();
      const release = deferred();
      const newerA = deferred();
      const mint = deps.tokens;
      let first = true;
      deps.tokens = async (org) => {
        // Both boards have the same org; use request count to pause b only.
        if (first && h.requests.length === 3) {
          first = false;
          entered.resolve();
          await release.promise;
        }
        return mint(org);
      };
      const fetch = deps.fetchFn;
      deps.fetchFn = async (input, init) => {
        const response = await fetch(input, init);
        if (h.requests.length === 4) newerA.resolve();
        return response;
      };
      const older = runHostedCollector(deps);
      await entered.promise;
      const latest = "2026-12-11T08:00:00.000Z";
      h.setNow(latest);
      const newer = runHostedCollector(deps);
      await newerA.promise;
      release.resolve();
      const [oldReport] = await Promise.all([older, newer]);
      expect(oldReport.boards[0]).toMatchObject({ boardId: "a", outcome: "deferred" });
      expect(handle.sql.all("SELECT snapshot_id FROM pm_snapshots WHERE board_id = 'a' ORDER BY generated_at")).toEqual(
        [{ snapshot_id: `snap-a-${NOW}` }, { snapshot_id: `snap-a-${latest}` }],
      );
      expect((await deps.ingestDoFor("a").state()).lastSnapshotAt).toBe(latest);
    } finally {
      handle.db.close();
    }
  });
}
