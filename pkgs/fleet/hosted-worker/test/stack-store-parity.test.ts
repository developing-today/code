// Merge-intent stack persistence parity (#18276 slice 1): the four
// hosted QueueStore adapters (fixture, embedded LibSQL, D1 through
// its production binding client, Hrana through its transport seam)
// must persist merge-intent stack rows with the native stack store's
// semantics — the broker's merge_intents table and the four SQL
// statements the stack verbs issue
// (pkgs/fleet/crates/fleet-queue/src/turso_queue/stacks_outbox.rs):
//
//   record     INSERT, refused by UNIQUE(stack_id, position) with a
//              message naming stack_id (the record verb's retry
//              predicate) and by UNIQUE(repo, branch) with one that
//              does not (the duplicate-branch refusal, never retried)
//   list       SELECT ... WHERE stack_id = ? ORDER BY position ASC
//   transition UPDATE state/pr_number/conflict_detail/updated_at,
//              conditioned on the validated state (the CAS: a lost
//              race affects zero rows)
//   restack    UPDATE base_branch/head_sha/base_head_sha/updated_at,
//              conditioned on the validated base_branch AND state
//
// Oracle: the native contract. Every adapter runs the same scenario
// and must produce the same transcript; the SQL-backed adapters also
// open over a database the native DDL created and read back rows the
// native INSERT wrote, unchanged. Routes and client routing are the
// next slice; this suite is store-only.

import assert from "node:assert/strict";
import { test } from "node:test";
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { DatabaseSync } from "node:sqlite";
import { FixtureQueueStore, type QueueStore, type StackRow } from "../src/queue-store.ts";
import { LIBSQL_QUEUE_SCHEMA, LibSQLQueueStore, type SyncSqlDb } from "../src/libsql-queue-store.ts";
import { openD1QueueStore } from "../src/d1-queue-store.ts";
import {
  HranaQueueStore,
  type HranaClient,
  type HranaResult,
  type HranaStatement,
} from "../src/libsql-hrana-queue-store.ts";
import { FakeD1Database } from "./d1-double.ts";

// The native MERGE_INTENT_DDL (merge_intent.rs), verbatim.
const NATIVE_MERGE_INTENT_DDL = `CREATE TABLE IF NOT EXISTS merge_intents (
  id INTEGER PRIMARY KEY,
  stack_id TEXT NOT NULL,
  position INTEGER NOT NULL,
  repo TEXT NOT NULL,
  branch TEXT NOT NULL,
  base_branch TEXT NOT NULL,
  head_sha TEXT,
  base_head_sha TEXT,
  issue_number INTEGER,
  pr_number INTEGER,
  owner_lane TEXT NOT NULL,
  owner_worker TEXT NOT NULL,
  owner_session TEXT,
  state TEXT NOT NULL DEFAULT 'intended',
  conflict_detail TEXT,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  UNIQUE (stack_id, position),
  UNIQUE (repo, branch)
)`;

// The native record verb's INSERT (stacks_outbox.rs), verbatim
// column list: conflict_detail is left to its NULL default.
const NATIVE_INSERT =
  "INSERT INTO merge_intents (stack_id, position, repo, branch, base_branch, " +
  "head_sha, base_head_sha, issue_number, pr_number, owner_lane, owner_worker, owner_session, " +
  "state, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)";

const T0 = "2026-12-02T00:00:00Z";
const T1 = "2026-12-02T00:05:00Z";
const T2 = "2026-12-02T00:10:00Z";

function intent(stackId: string, position: number, extra: Partial<StackRow> = {}): Omit<StackRow, "id"> {
  return {
    stack_id: stackId,
    position,
    repo: "developing-today/code",
    branch: `${stackId}/p${position}`,
    base_branch: position === 0 ? "main" : `${stackId}/p${position - 1}`,
    head_sha: `head${position}`,
    base_head_sha: null,
    issue_number: 18276,
    pr_number: null,
    owner_lane: "lane5",
    owner_worker: "worker-a",
    owner_session: null,
    state: "intended",
    conflict_detail: null,
    created_at: T0,
    updated_at: T0,
    ...extra,
  };
}

// ---------------------------------------------------------------------------
// The four adapters over real SQLite files (never a mocked SQL layer)
// ---------------------------------------------------------------------------

function syncSql(db: DatabaseSync): SyncSqlDb {
  return {
    exec(query: string, ...params: (string | number | bigint | boolean | null | ArrayBuffer | Uint8Array)[]) {
      const stmt = db.prepare(query);
      if (/^\s*(select|pragma|values|with)\b/i.test(query)) {
        const rows = stmt.all(...(params as never[])) as Record<string, unknown>[];
        return { toArray: () => rows };
      }
      stmt.run(...(params as never[]));
      return { toArray: () => [] as Record<string, unknown>[] };
    },
  };
}

class SqliteHranaClient implements HranaClient {
  constructor(private readonly db: DatabaseSync) {}

  async execute(stmt: HranaStatement): Promise<HranaResult> {
    const prepared = this.db.prepare(stmt.sql);
    const args = stmt.args.map((a) => (typeof a === "boolean" ? (a ? 1 : 0) : a)) as never[];
    if (/^\s*(select|pragma|values|with)\b/i.test(stmt.sql)) {
      const rows = prepared.all(...args) as Record<string, unknown>[];
      return { rows, affectedRowCount: 0, lastInsertRowId: null };
    }
    const info = prepared.run(...args) as { changes: number | bigint; lastInsertRowid: number | bigint };
    return { rows: [], affectedRowCount: Number(info.changes), lastInsertRowId: Number(info.lastInsertRowid) };
  }
}

type Backend = "libsql" | "d1" | "hrana";
const BACKENDS: Backend[] = ["libsql", "d1", "hrana"];

function openOver(backend: Backend, db: DatabaseSync): QueueStore {
  switch (backend) {
    case "libsql":
      return new LibSQLQueueStore(syncSql(db));
    case "d1":
      return openD1QueueStore(new FakeD1Database(db));
    case "hrana":
      return new HranaQueueStore(new SqliteHranaClient(db));
  }
}

async function withSqlite<T>(fn: (db: DatabaseSync) => Promise<T>): Promise<T> {
  const dir = mkdtempSync(join(tmpdir(), "fleet-stack-store-"));
  const db = new DatabaseSync(join(dir, "fleet-queue.db"));
  try {
    return await fn(db);
  } finally {
    db.close();
    rmSync(dir, { recursive: true, force: true });
  }
}

async function forEveryStore(fn: (store: QueueStore, label: string) => Promise<unknown>): Promise<unknown[]> {
  const out: unknown[] = [await fn(new FixtureQueueStore(), "fixture")];
  for (const backend of BACKENDS) {
    out.push(await withSqlite((db) => fn(openOver(backend, db), backend)));
  }
  return out;
}

async function thrown(p: Promise<unknown>): Promise<string> {
  try {
    await p;
  } catch (e) {
    return e instanceof Error ? e.message : String(e);
  }
  return "<no error>";
}

function assertParity(transcripts: unknown[]): void {
  const [fixture, ...rest] = transcripts;
  for (const [i, t] of rest.entries()) {
    assert.deepEqual(t, fixture, `${BACKENDS[i]} diverges from the fixture`);
  }
}

// ---------------------------------------------------------------------------
// record / list
// ---------------------------------------------------------------------------

test("stack record + list: rows round-trip in merge order, scoped to one stack (#18276)", async () => {
  assertParity(
    await forEveryStore(async (store, label) => {
      // Inserted out of order: list answers position ASC.
      const p1 = await store.insertStackIntent(intent("s-a", 1, { pr_number: 77, owner_session: "sess" }));
      const p0 = await store.insertStackIntent(intent("s-a", 0));
      await store.insertStackIntent(intent("s-b", 0, { repo: "developing-today-forks/opencode" }));
      assert.equal(typeof p0.id, "number", `${label}: id assigned`);
      assert.notEqual(p0.id, p1.id, `${label}: distinct ids`);
      const rows = await store.stackIntents("s-a");
      assert.deepEqual(
        rows.map((r) => r.position),
        [0, 1],
        `${label}: position ASC`,
      );
      assert.deepEqual(rows[1], p1, `${label}: insert returns the stored row`);
      assert.deepEqual(await store.stackIntents("missing"), [], `${label}: empty stack lists empty`);
      // Ids are store-assigned; the transcript compares everything else.
      return rows.map(({ id: _id, ...rest }) => rest);
    }),
  );
});

test("stack record: duplicates are refused with the native UNIQUE messages (#18276)", async () => {
  assertParity(
    await forEveryStore(async (store, label) => {
      await store.insertStackIntent(intent("s-dup", 0));
      // Same (stack_id, position), different branch: the record
      // verb's retry predicate keys on "UNIQUE constraint failed"
      // AND "stack_id" — the message must carry both.
      const posMsg = await thrown(store.insertStackIntent(intent("s-dup", 0, { branch: "other" })));
      assert.match(posMsg, /UNIQUE constraint failed/, `${label}: position duplicate refused`);
      assert.match(posMsg, /stack_id/, `${label}: position duplicate names stack_id (retried natively)`);
      // Same (repo, branch) in another slot: refused, and NOT
      // retryable — the message must not name stack_id.
      const branchMsg = await thrown(store.insertStackIntent(intent("s-dup", 1, { branch: "s-dup/p0" })));
      assert.match(branchMsg, /UNIQUE constraint failed/, `${label}: branch duplicate refused`);
      assert.doesNotMatch(branchMsg, /stack_id/, `${label}: branch duplicate is not retryable`);
      assert.match(branchMsg, /repo/, `${label}: branch duplicate names repo`);
      // A refused insert writes nothing.
      return (await store.stackIntents("s-dup")).map(({ id: _id, ...rest }) => rest);
    }),
  );
});

// ---------------------------------------------------------------------------
// transition / restack (the CAS predicates)
// ---------------------------------------------------------------------------

test("stack transition: conditioned on the validated state; a lost race changes nothing (#18276)", async () => {
  assertParity(
    await forEveryStore(async (store, label) => {
      await store.insertStackIntent(intent("s-t", 0));
      await store.insertStackIntent(intent("s-t", 1));
      const moved = await store.transitionStackIntent("s-t", 0, "intended", {
        state: "replaying",
        pr_number: null,
        conflict_detail: null,
        updated_at: T1,
      });
      assert.equal(moved, true, `${label}: matching state applies`);
      const landed = await store.transitionStackIntent("s-t", 0, "replaying", {
        state: "landed",
        pr_number: 18500,
        conflict_detail: null,
        updated_at: T2,
      });
      assert.equal(landed, true, `${label}: second move applies`);
      // A concurrent transition validated against the old state.
      const stale = await store.transitionStackIntent("s-t", 0, "replaying", {
        state: "abandoned",
        pr_number: null,
        conflict_detail: "lost race",
        updated_at: T2,
      });
      assert.equal(stale, false, `${label}: stale expected state is refused`);
      const conflicted = await store.transitionStackIntent("s-t", 1, "intended", {
        state: "conflicted",
        pr_number: null,
        conflict_detail: "rebase conflict in a.rs",
        updated_at: T1,
      });
      assert.equal(conflicted, true, `${label}: conflict detail recorded`);
      const missing = await store.transitionStackIntent("s-t", 9, "intended", {
        state: "replaying",
        pr_number: null,
        conflict_detail: null,
        updated_at: T1,
      });
      assert.equal(missing, false, `${label}: no such position`);
      return (await store.stackIntents("s-t")).map(({ id: _id, ...rest }) => rest);
    }),
  );
});

test("stack restack: conditioned on the validated base AND state (#18276)", async () => {
  assertParity(
    await forEveryStore(async (store, label) => {
      await store.insertStackIntent(intent("s-r", 0));
      await store.insertStackIntent(intent("s-r", 1));
      const ok = await store.restackStackIntent("s-r", 1, "s-r/p0", "intended", {
        base_branch: "main",
        head_sha: "head1b",
        base_head_sha: "mainsha",
        updated_at: T1,
      });
      assert.equal(ok, true, `${label}: matching base + state applies`);
      const staleBase = await store.restackStackIntent("s-r", 1, "s-r/p0", "intended", {
        base_branch: "elsewhere",
        head_sha: null,
        base_head_sha: null,
        updated_at: T2,
      });
      assert.equal(staleBase, false, `${label}: stale base is refused`);
      // A concurrent transition sealed position 0; a restack
      // validated against its old state must not rewrite it.
      await store.transitionStackIntent("s-r", 0, "intended", {
        state: "abandoned",
        pr_number: null,
        conflict_detail: null,
        updated_at: T1,
      });
      const staleState = await store.restackStackIntent("s-r", 0, "main", "intended", {
        base_branch: "main",
        head_sha: "rewritten",
        base_head_sha: "x",
        updated_at: T2,
      });
      assert.equal(staleState, false, `${label}: terminal record stays sealed`);
      return (await store.stackIntents("s-r")).map(({ id: _id, ...rest }) => rest);
    }),
  );
});

// ---------------------------------------------------------------------------
// Native interop: one table, one shape
// ---------------------------------------------------------------------------

test("stack store opens over a native-DDL database and reads native INSERT rows unchanged (#18276)", async () => {
  for (const backend of BACKENDS) {
    await withSqlite(async (db) => {
      db.exec(NATIVE_MERGE_INTENT_DDL);
      db.prepare(NATIVE_INSERT).run(
        "s-native",
        0,
        "developing-today/code",
        "feat/native",
        "main",
        "abc123",
        null,
        18276,
        null,
        "lane-n",
        "worker-n",
        null,
        "intended",
        T0,
        T0,
      );
      const store = openOver(backend, db);
      const rows = await store.stackIntents("s-native");
      assert.equal(rows.length, 1, `${backend}: native row visible`);
      assert.deepEqual(
        { ...rows[0], id: 0 },
        {
          ...intent("s-native", 0, {
            branch: "feat/native",
            head_sha: "abc123",
            owner_lane: "lane-n",
            owner_worker: "worker-n",
          }),
          id: 0,
        },
        `${backend}: native row reads back with native shapes`,
      );
      // And a door-written row is a row the native SELECT reads.
      await store.insertStackIntent(intent("s-native", 1, { branch: "feat/door", pr_number: 5 }));
      const native = db
        .prepare(
          "SELECT position, branch, pr_number, conflict_detail, state FROM merge_intents WHERE stack_id = ? ORDER BY position ASC",
        )
        .all("s-native") as Record<string, unknown>[];
      assert.deepEqual(
        native.map((r) => ({ ...r })),
        [
          { position: 0, branch: "feat/native", pr_number: null, conflict_detail: null, state: "intended" },
          { position: 1, branch: "feat/door", pr_number: 5, conflict_detail: null, state: "intended" },
        ],
        `${backend}: door rows are native rows`,
      );
    });
  }
});

test("door merge_intents DDL is the native MERGE_INTENT_DDL (#18276)", () => {
  const norm = (s: string) => s.replace(/\s+/g, " ").replace(/\( /g, "(").replace(/ \)/g, ")").trim();
  const door = LIBSQL_QUEUE_SCHEMA.find((s) => s.includes("CREATE TABLE IF NOT EXISTS merge_intents"));
  assert.ok(door, "the door schema creates merge_intents");
  assert.equal(norm(door), norm(NATIVE_MERGE_INTENT_DDL));
  // When the crate source is in the checkout, pin the embedded copy
  // above to the DDL of record too.
  const here = dirname(fileURLToPath(import.meta.url));
  const rs = join(here, "../../crates/fleet-queue/src/merge_intent.rs");
  if (existsSync(rs)) {
    const m = /MERGE_INTENT_DDL: &str = "\\\n([\s\S]*?)";/.exec(readFileSync(rs, "utf8"));
    assert.ok(m, "merge_intent.rs still declares MERGE_INTENT_DDL");
    assert.equal(norm(m[1] ?? ""), norm(NATIVE_MERGE_INTENT_DDL));
  }
});
