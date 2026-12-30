// Bounded door hot paths (#14987 CF-2b): enqueue dedupe, lease
// expiry, and health must not load the full task/event tables —
// a production-shaped D1 (378 MB / ~23k rows) exceeds the 50 MB
// D1 response cap on SELECT * . Oracles: the bounded readers
// return the same rows the full scans would (identity collision,
// expired lease, health aggregates), and verbHealth answers from
// aggregates alone. Parity runs over Fixture, LibSQL, and D1
// (FakeD1Database double) stores.

import assert from "node:assert/strict";
import { test } from "node:test";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { executeQueueVerb, LIVE_STATUSES, type QueueEnv } from "../src/queue.ts";
import { FixtureQueueStore, NO_DEP_PROBE, type QueueStore } from "../src/queue-store.ts";
import { LibSQLQueueStore, type SyncSqlDb } from "../src/libsql-queue-store.ts";
import { openD1QueueStore } from "../src/d1-queue-store.ts";
import { FakeD1Database } from "./d1-double.ts";
import { iso, type JsonObject } from "../src/queue-validate.ts";
import { BINDING_A } from "./helpers.ts";

const T0 = 1767225600; // 2026-01-01T00:00:00Z
let clock = T0;

function hostedEnv(): QueueEnv {
  return { nowEpoch: () => clock, depProbe: NO_DEP_PROBE, bindingId: BINDING_A };
}

function fixPacket(issue = 4242, payloadExtra: JsonObject = {}, packetExtra: JsonObject = {}): JsonObject {
  return {
    title: `fix issue ${issue}`,
    priority: 30,
    dedupe_key: `repo-health:v1:fix:developing-today/code:issue:${issue}`,
    payload: {
      schema: "repo-task/v1",
      kind: "small_fix",
      repo: "developing-today/code",
      issue: { number: issue },
      problem: "the thing is broken",
      priority_reason: "it blocks the queue",
      evidence: ["https://example.test/evidence"],
      acceptance: ["the thing works"],
      tests: ["npm test"],
      context_refs: [],
      scope: { include: ["pkgs/fleet"], exclude: ["docs"] },
      risk: { level: "low", flags: [] },
      timebox_minutes: 45,
      dedupe: { checked_at: "2026-01-01T00:00:00Z", basis: "test fixture" },
      ...payloadExtra,
    },
    ...packetExtra,
  };
}

function triagePacket(issue = 777): JsonObject {
  const p = fixPacket(issue);
  p["dedupe_key"] = `repo-health:v1:triage:developing-today/code:issue:${issue}`;
  (p["payload"] as JsonObject)["kind"] = "triage";
  (p["payload"] as JsonObject)["timebox_minutes"] = 20;
  return p;
}

function openLibSQL(): { store: QueueStore; db: DatabaseSync; dir: string } {
  const dir = mkdtempSync(join(tmpdir(), "fleet-hotpath-libsql-"));
  const db = new DatabaseSync(join(dir, "fleet-queue.db"));
  const sql: SyncSqlDb = {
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
  return { store: new LibSQLQueueStore(sql, { nowIso: () => iso(clock) }), db, dir };
}

function openD1(): { store: QueueStore; db: DatabaseSync; dir: string } {
  const dir = mkdtempSync(join(tmpdir(), "fleet-hotpath-d1-"));
  const db = new DatabaseSync(join(dir, "fleet-queue.db"));
  const store = openD1QueueStore(new FakeD1Database(db) as never, { nowIso: () => iso(clock) });
  return { store, db, dir };
}

async function scenario(store: QueueStore, label: string): Promise<void> {
  clock = T0;
  const env = hostedEnv();

  // Two live rows of different kinds.
  const enq1 = await executeQueueVerb(store, "enqueue", { queue: "repo-health", packet: fixPacket(101) }, env);
  assert.equal(enq1["ok"], true, `${label}: first enqueue ok`);
  const id1 = (enq1["row"] as JsonObject)["id"] as number;
  const enq2 = await executeQueueVerb(store, "enqueue", { queue: "repo-health", packet: triagePacket(202) }, env);
  assert.equal(enq2["ok"], true, `${label}: triage enqueue ok`);

  // Bounded identity scan: same issue, different dedupe_key, no
  // override — must collide with the live small_fix row (the path
  // that used to scan allTasks and blow the D1 cap).
  const dup = fixPacket(
    101,
    {},
    { dedupe_key: "repo-health:v1:fix:developing-today/code:issue:101:dispatch:abcdef12" },
  );
  const enqDup = await executeQueueVerb(store, "enqueue", { queue: "repo-health", packet: dup }, env);
  assert.equal(enqDup["ok"], true, `${label}: duplicate enqueue ok`);
  assert.equal((enqDup["row"] as JsonObject)["id"] as number, id1, `${label}: duplicate collides`);
  assert.ok((enqDup as JsonObject)["work_identity_collision"], `${label}: collision reported`);

  // liveIdentityCandidates: kind-filtered, live-status only.
  const smallFix = await store.liveIdentityCandidates("small_fix", [...LIVE_STATUSES]);
  assert.ok(
    smallFix.some((t) => t.id === id1),
    `${label}: small_fix candidate present`,
  );
  assert.ok(
    smallFix.every((t) => (t.payload as JsonObject)["kind"] === "small_fix"),
    `${label}: kind filter`,
  );
  const triage = await store.liveIdentityCandidates("triage", [...LIVE_STATUSES]);
  assert.equal(triage.length, 1, `${label}: one triage candidate`);
  const none = await store.liveIdentityCandidates("prompt", [...LIVE_STATUSES]);
  assert.equal(none.length, 0, `${label}: no prompt candidates`);
  const terminalOnly = await store.liveIdentityCandidates("small_fix", ["done", "cancelled", "failed"]);
  assert.equal(terminalOnly.length, 0, `${label}: no live rows in terminal statuses`);

  // Lease expiry: claim, lapse the lease, bounded scan finds it.
  const claimed = await executeQueueVerb(store, "claim", { worker: "worker-a", queue: "repo-health" }, env);
  assert.equal(claimed["ok"], true, `${label}: claim ok`);
  const claimedId = (claimed["row"] as JsonObject)["id"] as number;
  const fresh = await store.claimedExpired(iso(clock));
  assert.equal(fresh.length, 0, `${label}: nothing expired yet`);
  clock += 7200; // +2h past the default lease
  const expired = await store.claimedExpired(iso(clock));
  assert.ok(
    expired.some((t) => t.id === claimedId),
    `${label}: expired lease found bounded`,
  );

  // Health aggregates: bounded snapshot matches the verb response.
  await store.appendEvent("worker-a", claimedId, "completed", {}, iso(clock));
  const health = await executeQueueVerb(store, "health", { queue: "repo-health" }, env);
  assert.equal(health["ok"], true, `${label}: health ok`);
  const rows = health["rows"] as Array<Record<string, unknown>>;
  assert.equal(rows.length, 1, `${label}: one queue row`);
  assert.equal(rows[0]["queue"], "repo-health");
  assert.ok((rows[0]["total"] as number) >= 2, `${label}: total counts tasks`);
  assert.equal(rows[0]["terminal_events_7d"], 1, `${label}: terminal 7d counts the completion`);
  assert.equal(rows[0]["terminal_events_24h"], 1, `${label}: terminal 24h counts the completion`);

  const snap = await store.healthSnapshot("repo-health", iso(clock - 24 * 3600), iso(clock - 7 * 86400));
  const queued = snap.statusCounts.find((r) => r.status === "queued");
  assert.ok(queued && queued.count >= 1, `${label}: snapshot has queued count`);
  assert.equal(
    snap.terminal7.reduce((n, r) => n + r.count, 0),
    1,
    `${label}: snapshot terminal7`,
  );
  assert.equal(
    snap.terminal24.reduce((n, r) => n + r.count, 0),
    1,
    `${label}: snapshot terminal24`,
  );
}

// Bounded list/events reads (#17168): the list, events-count and
// events-list verbs and the dep-recheck due scan must answer from
// bounded store queries with exactly the rows the old full-table
// scans produced — the D1 door failed every list with the 50 MB
// response-cap error while these loaded allTasks()/allEvents().
async function listScenario(store: QueueStore, label: string): Promise<void> {
  clock = T0;
  const env = hostedEnv();

  const enq = async (queue: string, packet: JsonObject): Promise<number> => {
    const r = await executeQueueVerb(store, "enqueue", { queue, packet }, env);
    assert.equal(r["ok"], true, `${label}: enqueue ok`);
    return (r["row"] as JsonObject)["id"] as number;
  };
  const idA = await enq("pilot-a", fixPacket(301, {}, { priority: 40 }));
  const idB = await enq("pilot-a", fixPacket(302, {}, { priority: 10 }));
  const idC = await enq("pilot-b", fixPacket(303, {}, { priority: 20 }));
  void idC;

  // Verb parity: queue filter + limit slice + total + truncated,
  // in the list sort (priority ASC).
  const page1 = await executeQueueVerb(store, "list", { queue: "pilot-a", limit: 1 }, env);
  assert.equal(page1["ok"], true, `${label}: list ok`);
  assert.equal(page1["total"], 2, `${label}: list total counts the filtered set`);
  assert.equal(page1["truncated"], true, `${label}: list truncated`);
  const page1Rows = page1["rows"] as Array<Record<string, unknown>>;
  assert.equal(page1Rows.length, 1, `${label}: list page size`);
  assert.equal(page1Rows[0]["id"], idB, `${label}: lowest priority first`);
  const page2 = await executeQueueVerb(store, "list", { queue: "pilot-a", limit: 1, offset: 1 }, env);
  assert.equal((page2["rows"] as Array<Record<string, unknown>>)[0]["id"], idA, `${label}: offset page`);
  assert.equal(page2["truncated"], false, `${label}: last page not truncated`);

  // Store parity against the in-memory oracle over allTasks().
  const all = await store.allTasks();
  const oracle = all
    .filter((t) => t.queue === "pilot-a")
    .sort(
      (a, b) =>
        (a.priority === null ? 1 : 0) - (b.priority === null ? 1 : 0) ||
        (a.priority ?? 0) - (b.priority ?? 0) ||
        (a.created_at < b.created_at ? -1 : a.created_at > b.created_at ? 1 : 0) ||
        a.id - b.id,
    );
  const bounded = await store.listTasksPage({ queue: "pilot-a", order: "list", limit: 500, offset: 0 });
  assert.deepEqual(
    bounded.rows.map((t) => t.id),
    oracle.map((t) => t.id),
    `${label}: bounded page matches the full-scan order`,
  );
  assert.equal(bounded.total, oracle.length, `${label}: bounded total matches`);

  // Events: count and list verbs bounded, same answers as the
  // allEvents() filter.
  await store.appendEvent("w", idA, "claimed", {}, iso(clock));
  await store.appendEvent("w", idA, "completed", {}, iso(clock + 10));
  await store.appendEvent("w", idB, "claimed", {}, iso(clock + 20));
  const allEvents = await store.allEvents();
  const count = await executeQueueVerb(store, "events-count", { kind: "claimed" }, env);
  assert.equal(
    (count["row"] as JsonObject)["count"],
    allEvents.filter((e) => e.kind === "claimed").length,
    `${label}: events-count matches`,
  );
  assert.equal(await store.countEvents({ kind: "claimed" }), 2, `${label}: countEvents store`);
  assert.equal(
    await store.countEvents({ since: iso(clock + 15) }),
    allEvents.filter((e) => e.created_at > iso(clock + 15)).length,
    `${label}: countEvents since is exclusive`,
  );
  const evList = await executeQueueVerb(store, "timeline", { task_id: idA, limit: 1 }, env);
  const evRows = (evList["row"] as JsonObject)["rows"] as Array<Record<string, unknown>>;
  assert.equal(evRows.length, 1, `${label}: events-list limit applied in store`);
  // The enqueue verb itself emits idA's first event ("enqueued",
  // queue.ts verbEnqueue), ahead of the appended claimed/completed —
  // id ASC with limit 1 must surface it on every store.
  assert.equal(evRows[0]["kind"], "enqueued", `${label}: events-list id ASC`);

  // Dep-recheck due scan: blocked + deps + recheck due, bounded.
  await store.updateTask(idA, {
    status: "blocked",
    blocked_deps: { "developing-today/code#1": "open" },
    dep_next_recheck_at: null,
  });
  const due = await store.listTasksPage({ depDueBefore: iso(clock), order: "dep_recheck", limit: 200, offset: 0 });
  assert.deepEqual(
    due.rows.map((t) => t.id),
    [idA],
    `${label}: dep due page finds exactly the due blocked row`,
  );
}

// Negative dep-recheck limit (#22827): the door must refuse it with
// the typed input error before any store scan — a negative LIMIT
// means "no limit" in D1/SQLite, defeating the bounded-scan
// guarantee. Runs over every store backend.
async function negativeDepRecheckLimit(store: QueueStore, label: string): Promise<void> {
  clock = T0;
  const env = hostedEnv();
  const refused = await executeQueueVerb(store, "dep-recheck", { limit: -1 }, env);
  assert.equal(refused["exit"], 2, `${label}: negative dep-recheck limit refused`);
  assert.ok(String(refused["error"]).includes("limit"), `${label}: refusal names the limit`);
  const byDefault = await executeQueueVerb(store, "dep-recheck", {}, env);
  assert.equal(byDefault["ok"], true, `${label}: default limit still scans`);
}

test("dep-recheck rejects a negative limit over the fixture store (#22827)", async () => {
  await negativeDepRecheckLimit(new FixtureQueueStore(), "fixture");
});

test("dep-recheck rejects a negative limit over the LibSQL store (#22827)", async () => {
  const opened = openLibSQL();
  try {
    await negativeDepRecheckLimit(opened.store, "libsql");
  } finally {
    opened.db.close();
    rmSync(opened.dir, { recursive: true, force: true });
  }
});

test("dep-recheck rejects a negative limit over the D1 store (#22827)", async () => {
  const opened = openD1();
  try {
    await negativeDepRecheckLimit(opened.store, "d1");
  } finally {
    opened.db.close();
    rmSync(opened.dir, { recursive: true, force: true });
  }
});

test("bounded list/events reads match over the fixture store", async () => {
  await listScenario(new FixtureQueueStore(), "fixture");
});

test("bounded list/events reads match over the LibSQL store", async () => {
  const opened = openLibSQL();
  try {
    await listScenario(opened.store, "libsql");
  } finally {
    opened.db.close();
    rmSync(opened.dir, { recursive: true, force: true });
  }
});

test("bounded list/events reads match over the D1 store", async () => {
  const opened = openD1();
  try {
    await listScenario(opened.store, "d1");
  } finally {
    opened.db.close();
    rmSync(opened.dir, { recursive: true, force: true });
  }
});

test("bounded hot paths match over the fixture store", async () => {
  await scenario(new FixtureQueueStore(), "fixture");
});

test("bounded hot paths match over the LibSQL store", async () => {
  const opened = openLibSQL();
  try {
    await scenario(opened.store, "libsql");
  } finally {
    opened.db.close();
    rmSync(opened.dir, { recursive: true, force: true });
  }
});

test("bounded hot paths match over the D1 store", async () => {
  const opened = openD1();
  try {
    await scenario(opened.store, "d1");
  } finally {
    opened.db.close();
    rmSync(opened.dir, { recursive: true, force: true });
  }
});

test("claim never loads allTasks (#20770 D1 50 MB cap)", async () => {
  // Oracle: with allTasks rigged to throw (the D1 full-table load),
  // claim and the no-claim counts still answer from paged
  // queue+status reads, and a terminal row is never picked.
  clock = T0;
  const env = hostedEnv();
  const opened = openD1();
  const store = opened.store;
  const enq = await executeQueueVerb(store, "enqueue", { queue: "repo-health", packet: fixPacket(303) }, env);
  assert.equal(enq["ok"], true);
  const id = (enq["row"] as JsonObject)["id"] as number;
  const done = await executeQueueVerb(store, "enqueue", { queue: "repo-health", packet: fixPacket(404) }, env);
  await store.updateTask((done["row"] as JsonObject)["id"] as number, { status: "done" });
  (store as any).allTasks = async () => {
    throw new Error("allTasks full load (#20770)");
  };
  const claimed = await executeQueueVerb(store, "claim", { worker: "worker-b", queue: "repo-health" }, env);
  assert.equal(claimed["ok"], true, "claim ok without allTasks");
  assert.equal((claimed["row"] as JsonObject)["id"], id);
  const empty = await executeQueueVerb(store, "claim", { worker: "worker-c", queue: "repo-health" }, env);
  assert.equal(empty["ok"], true, "no-claim answer without allTasks");
  opened.db.close();
  rmSync(opened.dir, { recursive: true, force: true });
});

async function recheckScenario(store: QueueStore): Promise<void> {
  clock = T0;
  const env = hostedEnv();
  const make = async (issue: number) => {
    const result = await executeQueueVerb(
      store,
      "enqueue",
      {
        queue: "repo-health",
        packet: fixPacket(issue, {}, { priority: 15 }),
      },
      env,
    );
    assert.equal(result["ok"], true);
    return (result["row"] as JsonObject)["id"] as number;
  };
  const first = await make(501);
  const second = await make(502);
  const timer = await make(503);
  await make(504); // unrelated queued work
  const reason = "quarantined by claim path: packet.priority: 15 is not on the design scale";
  for (const id of [first, second]) {
    await store.updateTask(id, { status: "blocked", last_error: reason, updated_at: iso(clock) });
    await store.appendEvent(null, id, "blocked", { via: "claim_payload_quarantine" }, iso(clock));
  }
  await store.updateTask(timer, {
    status: "blocked",
    ready_condition: { kind: "time", until: iso(clock - 60) },
  });
  if (!(store instanceof FixtureQueueStore)) {
    store.allTasks = async () => {
      throw new Error("rechecks must not materialize the queue");
    };
  }
  const run = async (name: string, args: JsonObject) => {
    const result = await executeQueueVerb(store, name, args, env);
    assert.equal(result["ok"], true, JSON.stringify(result));
    return result["row"] as JsonObject;
  };
  assert.equal((await run("quarantine-recheck", { limit: -1 }))["released"], 0);
  assert.equal((await run("quarantine-recheck", { limit: 1 }))["released"], 1);
  assert.equal((await store.getTask(first))!.status, "queued");
  assert.equal((await store.getTask(second))!.status, "blocked");

  // A lease, then a newer event, arrive after the recheck reads the task.
  const update = store.conditionalUpdateTask.bind(store);
  store.conditionalUpdateTask = async (...args) => {
    if (args[2].status === "queued") {
      await store.upsertLease(
        {
          task_id: second,
          worker_id: "new-worker",
          lease_until: iso(clock + 60),
          heartbeat_at: iso(clock),
        },
        { keepWorker: false },
      );
    }
    return update(...args);
  };
  assert.equal((await run("quarantine-recheck", { task_id: second }))["outcome"], "release_raced");
  await store.deleteLease(second);
  store.conditionalUpdateTask = async (...args) => {
    if (args[2].status === "queued") {
      await store.appendEvent(null, second, "blocked", { via: "lane" }, iso(clock));
    }
    return update(...args);
  };
  assert.equal((await run("quarantine-recheck", { task_id: second }))["outcome"], "release_raced");
  assert.equal((await store.getTask(second))!.status, "blocked");

  // The timestamp is unchanged, but the condition is now external.
  store.conditionalUpdateTask = async (...args) => {
    await store.updateTask(timer, { ready_condition: { kind: "external" } });
    return update(...args);
  };
  assert.equal((await run("time-recheck", { limit: 1 }))["raced"], 1);
  assert.equal((await store.getTask(timer))!.status, "blocked");
}

test("rechecks bound candidate reads and honor concurrent holds on all doors", async () => {
  await recheckScenario(new FixtureQueueStore());
  for (const open of [openLibSQL, openD1]) {
    const t = open();
    try {
      await recheckScenario(t.store);
    } finally {
      t.db.close();
      rmSync(t.dir, { recursive: true, force: true });
    }
  }
});

test("session lookup chooses the latest task, breaks ties by id and ignores later unrelated binds", async () => {
  for (const open of [openLibSQL, openD1]) {
    const t = open();
    try {
      const { store } = t;
      const ids: number[] = [];
      for (const issue of [1001, 1002, 1003]) {
        const enq = await executeQueueVerb(
          store,
          "enqueue",
          { queue: "repo-health", packet: fixPacket(issue) },
          hostedEnv(),
        );
        const id = (enq["row"] as JsonObject)["id"] as number;
        ids.push(id);
        await store.updateTask(id, { progress: { session_id: "s" }, claimed_at: iso(issue === 1003 ? T0 - 1 : T0) });
      }
      const chosen = ids[1]!;
      for (const [offset, session] of ["s", "s", "other"].entries()) {
        await store.appendEvent(null, chosen, "session_bound", { session_id: session }, iso(T0 + offset));
      }
      store.allTasks = async () => {
        throw new Error("unexpected full scan");
      };
      store.eventsForTask = async () => {
        throw new Error("unexpected history read");
      };
      assert.deepEqual(await store.latestSessionTask("s"), {
        id: chosen,
        claimedAt: iso(T0),
        notBefore: null,
        startedAt: iso(T0 + 1),
      });
      assert.equal(await store.latestSessionTask("missing"), null);
    } finally {
      t.db.close();
      rmSync(t.dir, { recursive: true, force: true });
    }
  }
});
