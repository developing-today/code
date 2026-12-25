// Read-only query bundle tests (#18255, slice of #18230). Oracles:
// the native turso_queue verbs' response shapes — /meta (read ops),
// /staleness, /needs-user, /signal-count, /lane-share-rows — served
// by the hosted door over the same store, with meta's write ops
// refused by name (no write path is added at the door).

import assert from "node:assert/strict";
import { test } from "node:test";
import { executeQueueVerb, QUEUE_VERBS, type QueueEnv } from "../src/queue.ts";
import { FixtureQueueStore, NO_DEP_PROBE, type TaskRow } from "../src/queue-store.ts";
import { iso, type JsonObject } from "../src/queue-validate.ts";

const T0 = 1767225600; // 2026-01-01T00:00:00Z

function env(): QueueEnv {
  return { nowEpoch: () => T0, depProbe: NO_DEP_PROBE, bindingId: "binding-a" };
}

type TaskSeed = Partial<Omit<TaskRow, "id">> & { queue?: string };

async function seedTask(store: FixtureQueueStore, seed: TaskSeed = {}): Promise<TaskRow> {
  return await store.insertTask({
    queue: "repo-health",
    manual_only: false,
    title: "seeded task",
    body: null,
    payload: {},
    metadata: {},
    dedupe_key: null,
    priority: 40,
    status: "queued",
    not_before: null,
    worker_id: null,
    claimed_at: null,
    lease_until: null,
    lane_id: null,
    platform: null,
    attempts: 0,
    max_attempts: 1000,
    claim_provider: null,
    claim_model: null,
    claim_variant: null,
    claim_session_id: null,
    resume_session_id: null,
    progress: {},
    result: {},
    last_error: null,
    park_kind: null,
    wait_kind: null,
    ready_condition: null,
    required_budget_minutes: null,
    last_checked_at: null,
    check_outcome: null,
    created_at: iso(T0),
    updated_at: iso(T0),
    completed_at: null,
    blocked_deps: null,
    dep_next_recheck_at: null,
    dep_blocked_until: null,
    dep_recheck_seconds: null,
    resolution: null,
    resolution_category: null,
    resolution_substatus: null,
    resolution_reason: null,
    resolution_ref: null,
    resolved_by: null,
    resolved_at: null,
    ...seed,
  });
}

async function verb(store: FixtureQueueStore, name: string, req: JsonObject): Promise<JsonObject> {
  return await executeQueueVerb(store, name, req, env());
}

test("the bundle verbs are served by name", () => {
  for (const v of ["meta", "staleness", "needs-user", "signal-count", "lane-share-rows"]) {
    assert.ok((QUEUE_VERBS as readonly string[]).includes(v), v);
  }
});

test("meta keys returns the native registry; meta get reads task metadata", async () => {
  const store = new FixtureQueueStore();
  const task = await seedTask(store, { metadata: { programme: "p1", question: { ledger_id: "l1", state: "open" } } });

  const keys = await verb(store, "meta", { op: "keys" });
  assert.equal(keys["ok"], true);
  const rows = keys["row"] as Array<{ name: string }>;
  assert.equal(rows.length, 10);
  assert.ok(rows.some((r) => r.name === "question"));

  const all = await verb(store, "meta", { op: "get", task_id: task.id });
  assert.deepEqual(all["row"], { programme: "p1", question: { ledger_id: "l1", state: "open" } });

  const one = await verb(store, "meta", { op: "get", task_id: task.id, key: "programme" });
  assert.equal(one["row"], "p1");

  const missing = await verb(store, "meta", { op: "get", task_id: 9999 });
  assert.equal(missing["ok"], false);
  assert.equal(missing["exit"], 2);
});

test("meta writes are refused at the door and change nothing", async () => {
  const store = new FixtureQueueStore();
  const task = await seedTask(store, { metadata: { programme: "p1" } });

  const set = await verb(store, "meta", { op: "set", task_id: task.id, patch: { programme: "p2" } });
  assert.equal(set["ok"], false);
  assert.equal(set["exit"], 2);
  assert.match(String(set["error"]), /write/);

  const unset = await verb(store, "meta", { op: "unset", task_id: task.id, key: "programme" });
  assert.equal(unset["ok"], false);

  const after = await verb(store, "meta", { op: "get", task_id: task.id });
  assert.deepEqual(after["row"], { programme: "p1" });
});

test("signal-count counts queued rows in the named queue only", async () => {
  const store = new FixtureQueueStore();
  await seedTask(store, { created_at: iso(T0 - 7200) });
  await seedTask(store, { created_at: iso(T0 - 3600) });
  await seedTask(store, { status: "claimed", created_at: iso(T0 - 9000) });
  await seedTask(store, { queue: "other", created_at: iso(T0 - 8000) });

  const resp = await verb(store, "signal-count", { queue: "repo-health" });
  assert.equal(resp["ok"], true);
  assert.equal(resp["queued_count"], 2);
  assert.equal(resp["oldest_queued_at"], iso(T0 - 7200));
});

test("staleness returns old actionable rows and claims near their lease cap", async () => {
  const store = new FixtureQueueStore();
  const stale = await seedTask(store, { updated_at: iso(T0 - 200000) });
  await store.appendEvent("w-old", stale.id, "parked", {}, iso(T0 - 200000));
  await seedTask(store, { updated_at: iso(T0 - 3600) }); // fresh: not stale
  const claimed = await seedTask(store, {
    status: "claimed",
    worker_id: "w1",
    claimed_at: iso(T0 - 600),
    lease_until: iso(T0 + 600), // inside the 900s cap
    updated_at: iso(T0 - 600),
  });

  const resp = await verb(store, "staleness", {});
  assert.equal(resp["ok"], true);
  assert.equal(resp["older_than_seconds"], 86400);
  assert.equal(resp["lease_cap_seconds"], 900);
  const rows = resp["rows"] as Array<{ id: number; last_kind: string | null; last_actor: string | null }>;
  assert.deepEqual(
    rows.map((r) => r.id),
    [stale.id],
  );
  assert.equal(rows[0]?.last_kind, "parked");
  assert.equal(rows[0]?.last_actor, "w-old");
  const claims = resp["claims_near_lease_cap"] as Array<{ id: number }>;
  assert.deepEqual(
    claims.map((r) => r.id),
    [claimed.id],
  );
});

test("needs-user lifts the question out of blocked/parked metadata", async () => {
  const store = new FixtureQueueStore();
  const blocked = await seedTask(store, {
    status: "blocked",
    metadata: { question: { ledger_id: "l1", state: "open" } },
    blocked_deps: [11, 22],
    updated_at: iso(T0 - 5000),
  });
  await seedTask(store, { status: "parked", metadata: {}, updated_at: iso(T0 - 4000) }); // no question
  await seedTask(store, { status: "queued", metadata: { question: { ledger_id: "l2", state: "open" } } }); // not blocked/parked

  const resp = await verb(store, "needs-user", {});
  const rows = resp["rows"] as Array<{ id: number; question: unknown; blocked_by_count_cache: number }>;
  assert.deepEqual(
    rows.map((r) => r.id),
    [blocked.id],
  );
  assert.deepEqual(rows[0]?.question, { ledger_id: "l1", state: "open" });
  assert.equal(rows[0]?.blocked_by_count_cache, 2);

  const filtered = await verb(store, "needs-user", { state: "answered" });
  assert.deepEqual((filtered["rows"] as unknown[]).length, 0);
});

test("lane-share-rows joins the ledger and names exclusions like the native verb", async () => {
  const store = new FixtureQueueStore();
  const done = await seedTask(store, { status: "done", completed_at: iso(T0), updated_at: iso(T0) });
  await store.insertLedger({
    queue: "repo-health",
    task_id: done.id,
    assigned_lane: null,
    executed_lane: "opencode",
    executed_lane_id: null,
    exclusion_reason: null,
    opencode_reason: null,
    platform_limit: null,
    platform_limit_reason: null,
    assigned_by: null,
    session_id: null,
    fallback_reason: null,
    assigned_at: null,
    executed_at: null,
    updated_at: iso(T0),
  });
  const unrecorded = await seedTask(store, { status: "done", completed_at: iso(T0), updated_at: iso(T0) });
  const cancelled = await seedTask(store, { status: "cancelled", completed_at: iso(T0), updated_at: iso(T0) });
  await seedTask(store, { status: "done", completed_at: iso(T0 - 10 * 86400), updated_at: iso(T0 - 10 * 86400) }); // out of range

  const resp = await verb(store, "lane-share-rows", { from: "2025-12-31", through: "2026-01-02" });
  assert.equal(resp["ok"], true);
  const rows = resp["rows"] as Array<{
    task_id: number;
    executed_lane: string | null;
    exclusion_reason: string | null;
  }>;
  assert.deepEqual(
    rows.map((r) => r.task_id),
    [done.id, unrecorded.id, cancelled.id],
  );
  assert.equal(rows[0]?.executed_lane, "opencode");
  assert.equal(rows[0]?.exclusion_reason, null);
  assert.equal(rows[1]?.exclusion_reason, "unrecorded");
  assert.equal(rows[2]?.exclusion_reason, "terminal-cancelled");

  const bad = await verb(store, "lane-share-rows", { from: "2026-02-30", through: "2026-03-01" });
  assert.equal(bad["ok"], false);
  assert.equal(bad["exit"], 2);
});
