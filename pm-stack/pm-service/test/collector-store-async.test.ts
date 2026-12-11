/**
 * CF-5c (#14969) snapshot-write oracle: the synchronous landSnapshot
 * on real migrated SQLite. The D1 fake executes prepared statements in
 * one real SQLite transaction, not independent autocommit writes.
 * Invariants: board isolation, append-only headers, metadata preservation,
 * and all-or-nothing landing even when the last statement fails.
 */
import { expect, test } from "bun:test";
import { landSnapshot, landSnapshotAsync, type LandedSnapshot } from "../src/collector/store.ts";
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
    id: `PVTI_${number}`, ref: `${REPO}#${number}`, repo: REPO, number,
    title: `item ${number}`, url, issueUrl: url, projectUrl: "https://github.com/orgs/example/projects/1",
    contentKind: "issue", state: "open", status: "Todo", area: null, horizon: null, kind: null,
    databaseId: number * 10, author: "fixture", labels: ["fixture"],
    parentRef: `${REPO}#90`, epicRef: `${REPO}#80`, blockedBy: [`${REPO}#70`], blocks: [],
    historicalParentRefs: [`${REPO}#60`], spawnRollup: { total: 1, done: 0, inProgress: 1, blocking: [] },
    edgeDiagnostics: [{ relation: "parent", state: "unavailable", target: `${REPO}#90` }],
    milestone: { title: "next", dueOn: null, closedAt: null }, subIssuesSummary: { total: 1, completed: 0 },
    updatedAt: NOW,
  };
}
function snapshot(boardId: string, id: string, items: ProjectPoolItem[], bodies?: ReadonlyMap<string, string>): LandedSnapshot {
  return {
    snapshotId: id, boardId, generatedAt: NOW, now: NOW, items, bodies,
    counts: { reportedTotal: items.length + 1, emittedEntries: items.length },
    audit: { title: "fixture", number: 1, url: "https://github.com/orgs/example/projects/1", generatedAt: NOW,
      totalItems: items.length, fields: [], views: [], counts: { status: {}, area: {}, repo: {} } },
  };
}
function metadata(lane: string): string {
  const block = {
    pm_meta: 1, direct_parent: { repo: REPO, number: 90, kind: "epic" }, links: [],
    lineage: { design: null, roadmap_item: null, priority: null },
    provenance: { queue_id: null, session_id: "fixture", lane, host: null, worktree: null,
      picked_up_at: null, work_started_at: null, created_at: null, model: null, lane_start_issues: [] },
  };
  return `<!-- pm-metadata:start -->\n\`\`\`json\n${JSON.stringify(block)}\n\`\`\`\n<!-- pm-metadata:end -->`;
}
async function database() {
  const handle = openTenantDb();
  applyMigrations(handle.sql, await tenantStoreMigrations(), () => NOW);
  for (const [index, boardId] of ["a", "b"].entries()) {
    handle.sql.run(`INSERT INTO pm_boards (board_id, org, number, node_id, url, role, sibling_order, title, recorded_at)
      VALUES (?, 'example', ?, ?, ?, 'project', ?, ?, ?)`,
      [boardId, index + 1, `PVT_${boardId}`, `https://github.com/orgs/example/projects/${index + 1}`, index, boardId, NOW]);
  }
  handle.sql.run(`INSERT INTO pm_writer_leases (board_id, writer, epoch, heartbeat_at, updated_at)
    VALUES ('a', 'hosted', 7, ?, ?)`, [NOW, NOW]);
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
        bind(...params) { entry.params = params; return statement; },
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
      return sql.transaction(() => entries.map((entry) => {
        sql.run(entry.sql, entry.params);
        return { success: true };
      }));
    },
  };
  return { binding, batches, reads, gate: (fn: () => Promise<void>) => { beforeCommit = fn; } };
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
      snapshot("a", "a1", [item(1), item(2)], new Map([[item(1).ref, metadata("first")], [item(2).ref, metadata("old")]])),
      snapshot("a", "a2", [item(1), { ...item(2), state: "closed" as const, closedAt: NOW }],
        new Map([[item(1).ref, metadata("updated")], [item(2).ref, metadata("bad").replace('"pm_meta":1', '"pm_meta":99')]])),
      snapshot("a", "a3", [item(1)], new Map([[item(1).ref, "<!-- pm-metadata:start -->\nnot json\n<!-- pm-metadata:end -->"]])),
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
      { board_id: "a", epoch: 7 }, { board_id: "a", epoch: 7 }, { board_id: "a", epoch: 7 },
      { board_id: "a", epoch: 7 }, { board_id: "b", epoch: 0 },
    ]);
    expect(async.sql.all("SELECT board_id FROM pm_items")).toEqual([{ board_id: "b" }]);
    expect(async.sql.all("SELECT provenance_lane FROM pm_item_metadata ORDER BY ref")).toEqual([
      { provenance_lane: "updated" }, { provenance_lane: "old" },
    ]);
  } finally { sync.db.close(); async.db.close(); }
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
    const next = snapshot("a", "failed", [item(2), item(3)],
      new Map([[item(2).ref, metadata("new")], [item(3).ref, metadata("last")]]));
    await expect(landSnapshotAsync(d1AtomicDb(d1.binding), next)).rejects.toThrow("late metadata failure");
    expect(d1.batches).toHaveLength(1);
    expect(d1.batches[0]).toHaveLength(6);
    expect(state(handle.sql)).toEqual(before);
  } finally { handle.db.close(); }
});

test("landing remains pending until batch commits and propagates asynchronous rejection", async () => {
  const handle = await database();
  try {
    const d1 = transactionalD1(handle.sql);
    let release!: () => void;
    let entered!: () => void;
    const started = new Promise<void>((resolve) => { entered = resolve; });
    const gate = new Promise<void>((resolve) => { release = resolve; });
    d1.gate(async () => { entered(); await gate; });
    let settled = false;
    const landing = landSnapshotAsync(d1AtomicDb(d1.binding), snapshot("a", "pending", [item(1)]))
      .then(() => { settled = true; });
    await started;
    expect(settled).toBe(false);
    expect(state(handle.sql).snapshots).toEqual([]);
    release();
    await landing;
    expect(settled).toBe(true);
    expect(state(handle.sql).snapshots).toHaveLength(1);
    const before = state(handle.sql);
    d1.gate(async () => { throw new Error("batch rejected"); });
    await expect(landSnapshotAsync(d1AtomicDb(d1.binding), snapshot("a", "rejected", []))).rejects.toThrow("batch rejected");
    expect(state(handle.sql)).toEqual(before);
  } finally { handle.db.close(); }
});

test("D1 atomic adapter rejects failed/malformed batch results and read failures before writes", async () => {
  const handle = await database();
  try {
    const fake = transactionalD1(handle.sql);
    for (const result of [[], [{ success: false }], [{ success: true }, { success: false }]]) {
      const binding: D1AtomicDatabaseLike = { ...fake.binding, async batch() { return result; } };
      await expect(landSnapshotAsync(d1AtomicDb(binding), snapshot("a", "bad", []))).rejects.toThrow("D1 atomic batch failed or returned a malformed result");
    }
    const readFailure: D1AtomicDatabaseLike = {
      ...fake.binding,
      prepare() { throw new Error("epoch unavailable"); },
    };
    await expect(landSnapshotAsync(d1AtomicDb(readFailure), snapshot("a", "read-failed", []))).rejects.toThrow("epoch unavailable");
    expect(fake.batches).toHaveLength(0);
    expect(state(handle.sql).snapshots).toEqual([]);
  } finally { handle.db.close(); }
});
