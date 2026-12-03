// Oracles: the native SQLite schema, the hosted enqueue engine, and rows
// persisted by the actual Hrana SQL (not a mock's idea of deduplication).
import { Database } from "bun:sqlite";
import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { executeQueueVerb, nativeQueueEnv } from "../../../pkgs/fleet/hosted-worker/src/queue.ts";
import {
  type DepObs,
  FixtureQueueStore,
  type QueueDepProbe,
  type TaskRow,
} from "../../../pkgs/fleet/hosted-worker/src/queue-store.ts";
import { directClasses } from "../edge/src/direct.ts";
import { readConfig } from "../src/config.ts";
import type { EdgeConfig } from "../src/edge-proto.ts";
import type { Fetch } from "../src/ops.ts";
import { type Blocker, DEFAULT_OPTIONS, type FilingOptions, waiting } from "../src/filing.ts";
import { fileWaiting, promptPacket } from "../src/work.ts";
import { asThePlatformFetch } from "./support.ts";

const at = "2026-11-24T12:00:00.000Z";
const now = Date.parse(at);
const cfg = readConfig({ HOME: "/h", PM_CONSOLE_OWNER_EMAILS: "owner@example.com" });
const edge = {
  ...cfg,
  owners: ["owner@example.com"],
  queue: "repo-health-code-pilot",
  repo: "developing-today/code",
} as unknown as EdgeConfig;
const packet = () => promptPacket(edge.repo, edge.queue, 456, "Please do the work", at);
type Cell = { type: string; value?: string };
type Statement = { sql: string; args?: Cell[] };
type Condition = { type: string; step?: number; cond?: Condition; conds?: Condition[] };
const cell = (value: unknown): Cell =>
  value === null ? { type: "null" } : { type: typeof value === "number" ? "integer" : "text", value: String(value) };

function harness(hooks: { beforeBatch?: () => Promise<void>; failSql?: (sql: string) => boolean } = {}) {
  const db = new Database(":memory:");
  const source = readFileSync(
    new URL("../../../pkgs/fleet/crates/fleet-queue/src/turso_queue/core.rs", import.meta.url),
    "utf8",
  );
  const schema = source.slice(source.indexOf("pub(crate) const SCHEMA:"));
  for (const match of schema.matchAll(/"((?:\\.|[^"\\])*)"/gs)) {
    const sql = match[1].replace(/\\\n\s*/g, "");
    if (sql.startsWith("CREATE TABLE") || sql.startsWith("CREATE INDEX") || sql.startsWith("CREATE UNIQUE INDEX")) {
      db.exec(sql);
    }
    if (match.index! > schema.indexOf("\n];")) break;
  }
  const calls: { url: string; headers: Headers; sql: string[] }[] = [];
  const fetchImpl = asThePlatformFetch(async (url: string, init: { body?: string; headers: HeadersInit }) => {
    const body = JSON.parse(init.body ?? "{}") as {
      requests: { type: string; stmt?: Statement; batch?: { steps: { stmt: Statement; condition?: Condition }[] } }[];
    };
    calls.push({
      url,
      headers: new Headers(init.headers),
      sql: body.requests.flatMap((r) => (r.stmt ? [r.stmt.sql] : [])),
    });
    const execute = ({ sql, args = [] }: Statement) => {
      try {
        if (hooks.failSql?.(sql)) throw new Error("injected SQL failure");
        const query = db.query(sql);
        const bound = args.map((arg) =>
          arg.type === "null" ? null : arg.type === "integer" ? Number(arg.value) : (arg.value ?? ""),
        );
        const rows = query.all(...bound) as Record<string, unknown>[];
        const columns = query.columnNames;
        const changes = (db.query("SELECT changes() AS n").get() as { n: number }).n;
        return {
          type: "ok",
          response: {
            type: "execute",
            result: {
              cols: columns.map((name) => ({ name })),
              rows: rows.map((row) => columns.map((name) => cell(row[name]))),
              affected_row_count: changes,
              last_insert_rowid: String((db.query("SELECT last_insert_rowid() AS n").get() as { n: number }).n),
            },
          },
        };
      } catch (error) {
        return { type: "error", error: { message: String(error) } };
      }
    };
    if (body.requests.some((request) => request.batch)) await hooks.beforeBatch?.();
    const results = body.requests.map((request) => {
      if (request.stmt) return execute(request.stmt);
      if (request.batch) {
        const step_results: unknown[] = [];
        const step_errors: unknown[] = [];
        const condition = (c?: Condition): boolean => {
          if (!c) return true;
          if (c.type === "ok") return step_results[c.step!] != null;
          if (c.type === "not") return !condition(c.cond);
          if (c.type === "and") return c.conds!.every(condition);
          throw new Error(`unsupported Hrana condition: ${c.type}`);
        };
        for (const step of request.batch.steps) {
          const result = condition(step.condition) ? execute(step.stmt) : null;
          step_results.push(result?.type === "ok" ? result.response?.result : null);
          step_errors.push(result?.type === "error" ? result.error : null);
        }
        return { type: "ok", response: { type: "batch", result: { step_results, step_errors } } };
      }
      return { type: "ok", response: { type: "close" } };
    });
    return { ok: true, status: 200, json: async () => ({ results }) };
  }) as unknown as Fetch;
  const direct = directClasses(edge, {
    queueToken: "queue-test",
    queueDb: "https://queue.example",
    fetchImpl,
    now: () => now,
  });
  const otherQueue = directClasses(
    { ...edge, queue: "other-pilot" },
    {
      queueToken: "queue-test",
      queueDb: "https://queue.example",
      fetchImpl,
      now: () => now,
    },
  );
  return { db, calls, direct, otherQueue };
}

describe("the edge queue door", () => {
  test("native filing-recheck threshold leaves hour-old stamps to a machine", async () => {
    const { db, direct, calls } = harness();
    try {
      const old = promptPacket(
        edge.repo,
        edge.queue,
        456,
        "Please do the work",
        new Date(now - 3600_001).toISOString(),
      );
      expect((await direct.queueEnqueue(old)).code).not.toBe(0);
      expect(db.query("SELECT COUNT(*) AS n FROM tasks").get()).toEqual({ n: 0 });
      expect(calls).toHaveLength(0);
      const boundary = promptPacket(
        edge.repo,
        edge.queue,
        456,
        "Please do the work",
        new Date(now - 3600_000).toISOString(),
      );
      expect((await direct.queueEnqueue(boundary)).code).toBe(0);
      expect(db.query("SELECT COUNT(*) AS n FROM tasks").get()).toEqual({ n: 1 });
    } finally {
      db.close();
    }
  });

  test("matches the shared engine row and deduplicates a second filing in real SQLite", async () => {
    const { db, direct, calls } = harness();
    try {
      expect((await direct.queueEnqueue(packet())).code).toBe(0);
      expect((await direct.queueEnqueue(packet())).code).toBe(0);
      expect(db.query("SELECT COUNT(*) AS n FROM tasks").get()).toEqual({ n: 1 });
      expect(db.query("SELECT COUNT(*) AS n FROM events").get()).toEqual({ n: 1 });
      const oracle = new FixtureQueueStore();
      await executeQueueVerb(
        oracle,
        "enqueue",
        { queue: edge.queue, packet: packet() },
        nativeQueueEnv(() => now / 1000),
      );
      const expected = (await oracle.allTasks())[0];
      const expectedRow: Record<string, unknown> = { ...expected };
      const row = db.query("SELECT * FROM tasks").get() as Record<string, unknown>;
      for (const key of ["payload", "metadata", "progress", "result", "ready_condition", "blocked_deps"]) {
        if (typeof row[key] === "string") row[key] = JSON.parse(row[key] as string);
      }
      if (typeof row.manual_only === "number") row.manual_only = row.manual_only === 1;
      // The shared engine adds native-only lifecycle columns that the hosted
      // Durable Object row does not model. Compare the projection it owns.
      expect(row.resume_session_id).toBeNull();
      for (const key of [
        "resume_session_id",
        "labels",
        "labels_synced_at",
        "resolution",
        "resolution_category",
        "resolution_substatus",
        "resolution_reason",
        "resolution_ref",
        "resolved_by",
        "resolved_at",
      ]) {
        delete row[key];
        delete expectedRow[key];
      }
      expect(row).toEqual(expectedRow);
      expect(db.query("SELECT blocked_deps, ready_condition FROM tasks").get()).toEqual({
        blocked_deps: null,
        ready_condition: null,
      });
      for (const call of calls) {
        expect(call.url).toBe("https://queue.example/v2/pipeline");
        expect(call.headers.get("authorization")).toBe("Bearer queue-test");
      }
    } finally {
      db.close();
    }
  });

  test("a transport rejection returns a failure that the caller can hold for a machine", async () => {
    const direct = directClasses(edge, {
      queueToken: "queue-test",
      queueDb: "https://queue.example",
      fetchImpl: async () => {
        throw new Error("network down");
      },
      now: () => now,
    });
    expect((await direct.queueEnqueue(packet())).code).not.toBe(0);
  });

  test("live identity under a different queue absorbs the filing", async () => {
    const { db, direct } = harness();
    try {
      expect((await direct.queueEnqueue(packet())).code).toBe(0);
      db.exec("UPDATE tasks SET queue = 'other-pilot'");
      expect((await direct.queueEnqueue(packet())).code).toBe(0);
      expect(db.query("SELECT COUNT(*) AS n FROM tasks").get()).toEqual({ n: 1 });
    } finally {
      db.close();
    }
  });

  test("failed predecessors revive with atomic, correctly remapped linkage", async () => {
    const { db, direct } = harness();
    try {
      expect((await direct.queueEnqueue(packet())).code).toBe(0);
      db.exec("UPDATE tasks SET status = 'failed', completed_at = '2026-11-24T11:59:00Z'");
      expect((await direct.queueEnqueue(packet())).code).toBe(0);
      expect(db.query("SELECT COUNT(*) AS n FROM tasks").get()).toEqual({ n: 2 });
      const events = db.query("SELECT task_id, kind, detail FROM events ORDER BY id").all() as {
        task_id: number;
        kind: string;
        detail: string;
      }[];
      expect(events.map(({ task_id, kind }) => ({ task_id, kind }))).toEqual([
        { task_id: 1, kind: "enqueued" },
        { task_id: 2, kind: "task_revived" },
        { task_id: 1, kind: "revived_by" },
        { task_id: 2, kind: "enqueued" },
      ]);
      expect(JSON.parse(events[2].detail).successor_task_id).toBe(2);
      const progress = db.query("SELECT progress FROM tasks WHERE id = 2").get() as { progress: string };
      expect(JSON.parse(progress.progress).revived_from.task_id).toBe(1);
    } finally {
      db.close();
    }
  });

  test("event failure rolls back the new task and all linkage events", async () => {
    const { db, direct } = harness({
      failSql: (sql) => sql.startsWith("INSERT INTO events") && sql.includes("json_set"),
    });
    try {
      expect((await direct.queueEnqueue(packet())).code).toBe(0);
      db.exec("UPDATE tasks SET status = 'failed'");
      expect((await direct.queueEnqueue(packet())).code).not.toBe(0);
      expect(db.query("SELECT COUNT(*) AS n FROM tasks").get()).toEqual({ n: 1 });
      expect(db.query("SELECT COUNT(*) AS n FROM events").get()).toEqual({ n: 1 });
    } finally {
      db.close();
    }
  });

  // The native broker never serves completed work again (#13091), with
  // one exception of its own (#16349): a triage re-filing over completed
  // triage is a reassessment, and files a fresh task linked to the one
  // before. The shared verb links any finished predecessor that way, so
  // triage is the one kind this side can re-file over finished work by
  // itself; an owner's reply on a prompt whose work is done is that
  // case. The oracle for the row and its events is the shared verb, run
  // on the same starting state.
  test("triage over completed triage is re-filed here, linked to the one before, as the shared verb files it", async () => {
    const { db, direct } = harness();
    try {
      expect((await direct.queueEnqueue(packet())).code).toBe(0);
      db.exec("UPDATE tasks SET status = 'done', completed_at = '2026-11-24T11:59:00Z'");
      const again = await direct.queueEnqueue(packet());
      expect(again.code).toBe(0);
      expect(JSON.parse(again.stdout)).toMatchObject({ queued: true, revived_from: { task_id: 1, status: "done" } });

      const oracle = new FixtureQueueStore();
      const env = nativeQueueEnv(() => now / 1000);
      await executeQueueVerb(oracle, "enqueue", { queue: edge.queue, packet: packet() }, env);
      await oracle.updateTask(1, { status: "done", completed_at: "2026-11-24T11:59:00Z" });
      const refiled = await executeQueueVerb(oracle, "enqueue", { queue: edge.queue, packet: packet() }, env);
      expect(refiled).toMatchObject({ ok: true, revived_from: { task_id: 1, status: "done" } });

      const rows = db.query("SELECT id, status, priority, dedupe_key, progress FROM tasks ORDER BY id").all() as {
        progress: string;
      }[];
      expect(rows.map((row) => ({ ...row, progress: JSON.parse(row.progress) }))).toEqual(
        (await oracle.allTasks()).map(({ id, status, priority, dedupe_key, progress }) => ({
          id,
          status,
          priority,
          dedupe_key,
          progress,
        })),
      );
      const events = db.query("SELECT worker_id, task_id, kind, detail, created_at FROM events ORDER BY id").all() as {
        detail: string;
      }[];
      expect(events.map((event) => ({ ...event, detail: JSON.parse(event.detail) }))).toEqual(
        (await oracle.allEvents()).map(({ worker_id, task_id, kind, detail, created_at }) => ({
          worker_id,
          task_id,
          kind,
          detail,
          created_at,
        })),
      );
    } finally {
      db.close();
    }
  });

  test("completed work of any other kind is left for native handling rather than recreated", async () => {
    const { db, direct } = harness();
    try {
      const fix = () => {
        const p = packet() as unknown as { dedupe_key: string; payload: { kind: string } };
        p.dedupe_key = `repo-health:v1:fix:${edge.repo}:issue:456`;
        p.payload.kind = "small_fix";
        return p;
      };
      expect((await direct.queueEnqueue(fix())).code).toBe(0);
      db.exec("UPDATE tasks SET status = 'done'");
      const again = await direct.queueEnqueue(fix());
      expect(again.code).not.toBe(0);
      expect(again.stderr).toContain("requires native");
      expect(db.query("SELECT COUNT(*) AS n FROM tasks").get()).toEqual({ n: 1 });
    } finally {
      db.close();
    }
  });

  test("a concurrent same-identity writer wins safely even in a different queue", async () => {
    let raced = false;
    const { db, direct, otherQueue } = harness({
      beforeBatch: async () => {
        if (raced) return;
        raced = true;
        expect((await otherQueue.queueEnqueue(packet())).code).toBe(0);
      },
    });
    try {
      expect((await direct.queueEnqueue(packet())).code).toBe(0);
      expect(db.query("SELECT COUNT(*) AS n FROM tasks").get()).toEqual({ n: 1 });
      expect(db.query("SELECT queue FROM tasks").get()).toEqual({ queue: "other-pilot" });
    } finally {
      db.close();
    }
  });
});

// A task filed already waiting for what the owner named (src/filing.ts).
// The queue has no verb for that at filing: its `block` is for the lane
// that holds a task. So the row filed here is the enqueue verb's row
// left as `block` leaves one, and the oracles are the queue's own: the
// shared verb's block on the same task (the row and its event), and the
// shared verb's dependency recheck run on the row this side wrote (it
// stays blocked while a dependency is open, and is freed when they
// clear).
describe("a task filed waiting for what the owner named", () => {
  const blockers: Blocker[] = [
    { kind: "issue", repo: edge.repo, number: 12 },
    { kind: "pr", repo: "developing-today/nix", number: 45 },
    { kind: "task", task_id: 6789 },
  ];
  const options: FilingOptions = { ...DEFAULT_OPTIONS, urgency: "today", importance: "high", blockers };
  const chosen = () => promptPacket(edge.repo, edge.queue, 456, "Please do the work", at, "task", options);
  const JSON_COLUMNS = ["payload", "metadata", "progress", "result", "ready_condition", "blocked_deps"];
  const read = (db: Database, id = 1) => {
    const row = db.query("SELECT * FROM tasks WHERE id = ?").get(id) as Record<string, unknown>;
    for (const key of JSON_COLUMNS) if (typeof row[key] === "string") row[key] = JSON.parse(row[key] as string);
    row.manual_only = row.manual_only === 1;
    return row;
  };
  const events = (db: Database) =>
    (
      db.query("SELECT worker_id, task_id, kind, detail FROM events ORDER BY id").all() as {
        worker_id: string;
        task_id: number;
        kind: string;
        detail: string;
      }[]
    ).map((event) => ({ ...event, detail: JSON.parse(event.detail) }));
  /** Who recorded a dependency, and why, are this side's to say. */
  const sameDeps = (deps: unknown) =>
    (deps as Record<string, unknown>[]).map(({ recorded_by: _by, reason: _why, ...rest }) => rest);

  /** The shared verb's own block of the same task on the same things. */
  async function blockedByTheVerb() {
    const oracle = new FixtureQueueStore();
    const env = nativeQueueEnv(() => now / 1000);
    await executeQueueVerb(oracle, "enqueue", { queue: edge.queue, packet: chosen() }, env);
    const claimed = await executeQueueVerb(oracle, "claim", { worker: "worker-a", queue: edge.queue }, env);
    expect(claimed.ok).toBe(true);
    const blocked = await executeQueueVerb(
      oracle,
      "block",
      {
        task_id: 1,
        worker: "worker-a",
        blocker: "waits for #12, pull request developing-today/nix#45, task 6789",
        reason_class: "dependency",
        deps: blockers.map((b) => ({ ...b })),
        dep_max_ttl_seconds: 604800,
      },
      env,
    );
    expect(blocked.ok).toBe(true);
    return { row: (await oracle.getTask(1)) as TaskRow, events: await oracle.allEvents() };
  }

  test("is filed in one write as the queue's own block leaves a task", async () => {
    const { db, direct, calls } = harness();
    try {
      const wait = waiting(blockers, edge.repo, new Date(now));
      const filed = await direct.queueEnqueue(chosen(), wait);
      expect([filed.code, filed.waiting]).toEqual([0, true]);
      // One read of what is there and one transaction: never queued in between.
      expect(calls.filter((call) => call.sql.length === 0)).toHaveLength(1);
      const row = read(db);
      const theirs = await blockedByTheVerb();
      expect([row.status, row.priority, row.worker_id, row.lease_until]).toEqual(["blocked", 30, null, null]);
      expect({
        status: row.status,
        priority: row.priority,
        payload: row.payload,
        dedupe_key: row.dedupe_key,
        dep_next_recheck_at: row.dep_next_recheck_at,
        dep_blocked_until: row.dep_blocked_until,
        dep_recheck_seconds: row.dep_recheck_seconds,
        blocked_deps: sameDeps(row.blocked_deps),
      }).toEqual({
        status: theirs.row.status,
        priority: theirs.row.priority,
        payload: theirs.row.payload,
        dedupe_key: theirs.row.dedupe_key,
        dep_next_recheck_at: theirs.row.dep_next_recheck_at,
        dep_blocked_until: theirs.row.dep_blocked_until,
        dep_recheck_seconds: theirs.row.dep_recheck_seconds,
        blocked_deps: sameDeps(theirs.row.blocked_deps),
      });
      // What it says of itself is the verb's, but for who blocked it.
      const said = { ...(theirs.row.progress as Record<string, unknown>), blocked_via: "owner" };
      expect(row.progress).toEqual(said);
      expect(row.result).toEqual({ ...(theirs.row.result as Record<string, unknown>), blocked_via: "owner" });
      // The enqueue's own event, then the block's.
      const written = events(db);
      const blockedEvent = theirs.events.find((event) => event.kind === "blocked");
      expect(written.map((event) => [event.task_id, event.kind])).toEqual([
        [1, "enqueued"],
        [1, "blocked"],
      ]);
      const detail = written[1].detail as Record<string, unknown>;
      const theirDetail = blockedEvent?.detail as Record<string, unknown>;
      expect({ ...detail, deps: sameDeps(detail.deps) }).toEqual({ ...theirDetail, deps: sameDeps(theirDetail.deps) });
      expect(written[1].worker_id).toBe("pm-console");
    } finally {
      db.close();
    }
  });

  test("is held while what it waits for is open and freed by the queue's own recheck when it clears", async () => {
    const { db, direct } = harness();
    try {
      expect((await direct.queueEnqueue(chosen(), waiting(blockers, edge.repo, new Date(now)))).code).toBe(0);
      // The row this side wrote, given to the shared verb as it stands.
      const store = new FixtureQueueStore();
      const { id: _id, ...asWritten } = read(db) as unknown as TaskRow;
      await store.insertTask(asWritten);
      let open = true;
      const seen: string[] = [];
      const observe = (what: string): DepObs => {
        seen.push(what);
        return open ? { tag: "open", evidence: "still open" } : { tag: "cleared", evidence: "closed" };
      };
      const depProbe: QueueDepProbe = {
        probeIssue: (repo, number) => observe(`issue ${repo}#${number}`),
        probePr: (repo, number) => observe(`pr ${repo}#${number}`),
        probeCi: () => ({ tag: "failed", evidence: "not asked" }),
      };
      const env = { nowEpoch: () => now / 1000 + 60, depProbe, bindingId: null };
      const early = await executeQueueVerb(store, "dep-recheck", { task_id: 1 }, env);
      expect((early.row as { outcome: string }).outcome).toBe("still_blocked");
      expect(seen).toEqual([`issue ${edge.repo}#12`, "pr developing-today/nix#45"]);
      expect((await store.getTask(1))?.status).toBe("blocked");
      // The issue closes and the pull request merges; the task it named
      // (6789, not in this store) is gone, which the recheck counts as
      // nothing left to wait for.
      open = false;
      const late = await executeQueueVerb(store, "dep-recheck", { task_id: 1 }, env);
      expect((late.row as { outcome: string }).outcome).toBe("unblocked");
      const freed = (await store.getTask(1)) as TaskRow;
      expect([freed.status, freed.blocked_deps, freed.dep_next_recheck_at]).toEqual(["queued", null, null]);
      // Freed, it is claimed at the place he chose.
      const claimed = await executeQueueVerb(store, "claim", { worker: "worker-a", queue: edge.queue }, env);
      expect((claimed.row as { id: number; priority: number }).priority).toBe(30);
    } finally {
      db.close();
    }
  });

  test("a task that was already there is the answer as it stands, and is not made to wait", async () => {
    const { db, direct } = harness();
    try {
      expect((await direct.queueEnqueue(chosen())).code).toBe(0);
      const again = await direct.queueEnqueue(chosen(), waiting(blockers, edge.repo, new Date(now)));
      expect([again.code, again.waiting]).toEqual([0, false]);
      expect(db.query("SELECT id, status, blocked_deps FROM tasks").all()).toEqual([
        { id: 1, status: "queued", blocked_deps: null },
      ]);
      expect(events(db).map((event) => event.kind)).toEqual(["enqueued"]);
    } finally {
      db.close();
    }
  });

  // On a machine the fleet binary files the task, queued, and one
  // guarded change leaves it waiting (Ops.holdFiled). The oracle is the
  // row the one-write filing above leaves: the two are the same row.
  test("after a filer that cannot file it waiting, one guarded change leaves the same row", async () => {
    const atOnce = harness();
    const after = harness();
    try {
      const wait = waiting(blockers, edge.repo, new Date(now));
      await atOnce.direct.queueEnqueue(chosen(), wait);
      // A filer that takes nothing to wait for, as the fleet binary does.
      const filed = await fileWaiting(
        after.direct.ops,
        (p) => after.direct.queueEnqueue(p),
        chosen(),
        options,
        new Date(now),
      );
      expect([filed.code, filed.waiting]).toEqual([0, true]);
      expect(read(after.db)).toEqual(read(atOnce.db));
      expect(events(after.db)).toEqual(events(atOnce.db));

      // A task someone already has is not taken from them: nothing
      // changes, no event is written, and the answer says it does not wait.
      const taken = harness();
      try {
        await taken.direct.queueEnqueue(chosen());
        taken.db.exec("UPDATE tasks SET status = 'claimed', worker_id = 'worker-a'");
        const before = read(taken.db);
        expect(await taken.direct.ops.holdFiled(chosen().dedupe_key, wait)).toBe(false);
        expect(read(taken.db)).toEqual(before);
        expect(events(taken.db).map((event) => event.kind)).toEqual(["enqueued"]);
      } finally {
        taken.db.close();
      }
      // A filer that files it waiting itself has done it: the store is
      // not written a second time.
      const once = harness();
      try {
        const out = await fileWaiting(
          once.direct.ops,
          (p, w) => once.direct.queueEnqueue(p, w),
          chosen(),
          options,
          new Date(now),
        );
        expect([out.code, out.waiting]).toEqual([0, true]);
        expect(once.calls.flatMap((call) => call.sql).filter((sql) => sql.startsWith("UPDATE tasks"))).toEqual([]);
        expect(read(once.db)).toEqual(read(atOnce.db));
      } finally {
        once.db.close();
      }
      // With nothing named, the filer is asked for nothing more.
      const plain = harness();
      try {
        const out = await fileWaiting(
          plain.direct.ops,
          (p, w) => plain.direct.queueEnqueue(p, w),
          packet(),
          DEFAULT_OPTIONS,
          new Date(now),
        );
        expect([out.code, out.waiting]).toEqual([0, undefined]);
        expect(read(plain.db).status).toBe("queued");
      } finally {
        plain.db.close();
      }
    } finally {
      atOnce.db.close();
      after.db.close();
    }
  });
});
