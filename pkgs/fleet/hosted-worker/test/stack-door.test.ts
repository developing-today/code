// Merge-intent stack family tests (#18276): the door's
// stack-record / stack-list / stack-transition / stack-restack
// verbs over the merge_intents rows the QueueStore now models.
// Oracle: the native broker's verbs — verb_stack_record (append
// validation, lane-registry check, cross-repo refusal, position /
// base planning with base-tip linkage, {row:{intent, stack}}),
// verb_stack_list ({row: stack state with replay_prefix,
// next_position, next_base_branch}), verb_stack_transition
// (IntentState::can_transition, PR recording, conflict-detail
// lifetime, state CAS), verb_stack_restack (plan_restack rules,
// base+state CAS) — from turso_queue/stacks_outbox.rs +
// merge_intent.rs. The same expectations run against the fixture
// store and the libSQL store (real node:sqlite file), so the
// store implementations cannot drift apart.

import assert from "node:assert/strict";
import { test } from "node:test";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { executeQueueVerb, nativeQueueEnv } from "../src/queue.ts";
import { FixtureQueueStore, type QueueStore } from "../src/queue-store.ts";
import { LibSQLQueueStore, type SyncSqlDb } from "../src/libsql-queue-store.ts";
import type { JsonObject } from "../src/queue-validate.ts";

const T0 = 1767225600; // 2026-01-01T00:00:00Z
const REPO = "developing-today/code";

async function seedLanes(store: QueueStore): Promise<void> {
  await store.insertLane({ lane_id: "lane-a", worker_id: "worker-a", queue: "code", enabled: 1 });
  await store.insertLane({ lane_id: "lane-off", worker_id: "worker-a", queue: "code", enabled: 0 });
}

function recordReq(partial: Record<string, unknown>): Record<string, unknown> {
  return {
    stack_id: "stack-1",
    repo: REPO,
    branch: "feat/one",
    owner_lane: "lane-a",
    owner_worker: "worker-a",
    ...partial,
  };
}

async function checkFamily(store: QueueStore, label: string): Promise<void> {
  const env = nativeQueueEnv(() => T0);
  await seedLanes(store);
  const verb = (v: string, req: Record<string, unknown>) => executeQueueVerb(store, v, req, env);

  // Empty stack: list answers the empty state, not an error.
  const empty = await verb("stack-list", { stack_id: "stack-1" });
  assert.equal(empty["ok"], true, `${label}: empty list ok`);
  assert.deepEqual(
    empty["row"],
    { stack_id: "stack-1", intents: [], replay_prefix: [], next_position: 0, next_base_branch: "main" },
    `${label}: empty stack state`,
  );

  // Append validation refusals (native validate_append order).
  const noBranch = await verb("stack-record", recordReq({ branch: "" }));
  assert.equal(noBranch["ok"], false, `${label}: empty branch refused`);
  assert.match(String(noBranch["error"]), /non-empty branch/, `${label}: branch refusal text`);
  const unknownLane = await verb("stack-record", recordReq({ owner_lane: "lane-x" }));
  assert.match(String(unknownLane["error"]), /unknown owner lane_id lane-x/, `${label}: unknown lane`);
  const wrongWorker = await verb("stack-record", recordReq({ owner_worker: "worker-b" }));
  assert.match(
    String(wrongWorker["error"]),
    /lane lane-a belongs to worker worker-a, not worker-b/,
    `${label}: worker mismatch`,
  );
  const disabled = await verb("stack-record", recordReq({ owner_lane: "lane-off" }));
  assert.match(String(disabled["error"]), /lane lane-off is disabled/, `${label}: disabled lane`);

  // First append: position 0, base inferred as main.
  const first = await verb("stack-record", recordReq({ head_sha: "aaa111" }));
  assert.equal(first["ok"], true, `${label}: first record ok`);
  const firstRow = first["row"] as JsonObject;
  const firstIntent = firstRow["intent"] as JsonObject;
  assert.equal(firstIntent["position"], 0, `${label}: first position`);
  assert.equal(firstIntent["base_branch"], "main", `${label}: first base is main`);
  assert.equal(firstIntent["base_head_sha"], null, `${label}: main base has no linkage`);
  assert.equal(firstIntent["state"], "intended", `${label}: first state intended`);
  const firstStack = firstRow["stack"] as JsonObject;
  assert.equal(firstStack["next_position"], 1, `${label}: next position 1`);
  assert.equal(firstStack["next_base_branch"], "feat/one", `${label}: next base is the tip`);

  // Second append: stacks on the tip, linkage records its head.
  const second = await verb(
    "stack-record",
    recordReq({ branch: "feat/two", head_sha: "bbb222", issue_number: 18276 }),
  );
  assert.equal(second["ok"], true, `${label}: second record ok`);
  const secondIntent = (second["row"] as JsonObject)["intent"] as JsonObject;
  assert.equal(secondIntent["position"], 1, `${label}: second position`);
  assert.equal(secondIntent["base_branch"], "feat/one", `${label}: second base is the tip branch`);
  assert.equal(secondIntent["base_head_sha"], "aaa111", `${label}: base-tip linkage recorded`);

  // Cross-repo append refused; duplicate branch refused.
  const crossRepo = await verb("stack-record", recordReq({ repo: "other/repo", branch: "feat/x" }));
  assert.match(String(crossRepo["error"]), /already records repo/, `${label}: cross-repo refused`);
  const dupBranch = await verb("stack-record", recordReq({}));
  assert.equal(dupBranch["ok"], false, `${label}: duplicate branch refused`);

  // List: both intents, replay walk covers the intended prefix.
  const listed = await verb("stack-list", { stack_id: "stack-1" });
  const listRow = listed["row"] as JsonObject;
  assert.deepEqual(
    (listRow["replay_prefix"] as JsonObject[]).map((w) => w["position"]),
    [0, 1],
    `${label}: replay prefix walks both`,
  );
  assert.equal(listRow["next_position"], 2, `${label}: next position 2`);

  // Transitions: illegal moves refused in the core's words.
  const skip = await verb("stack-transition", { stack_id: "stack-1", position: 1, to_state: "landed" });
  assert.match(String(skip["error"]), /illegal move intended -> landed/, `${label}: intended->landed refused`);
  const bogus = await verb("stack-transition", { stack_id: "stack-1", position: 0, to_state: "bogus" });
  assert.match(String(bogus["error"]), /unknown to_state Some\("bogus"\)/, `${label}: unknown state refused`);
  const missing = await verb("stack-transition", { stack_id: "stack-1", position: 9, to_state: "replaying" });
  assert.match(String(missing["error"]), /no intent at stack stack-1 position 9/, `${label}: missing position`);

  const replaying = await verb("stack-transition", { stack_id: "stack-1", position: 0, to_state: "replaying" });
  assert.equal(replaying["ok"], true, `${label}: intended->replaying ok`);
  const conflicted = await verb("stack-transition", {
    stack_id: "stack-1",
    position: 0,
    to_state: "conflicted",
    conflict_detail: "conflict in pkgs/fleet",
  });
  assert.equal(conflicted["ok"], true, `${label}: replaying->conflicted ok`);
  assert.equal(
    ((conflicted["row"] as JsonObject)["intent"] as JsonObject)["conflict_detail"],
    "conflict in pkgs/fleet",
    `${label}: conflict detail recorded`,
  );
  // While position 0 is conflicted the replay walk stops before it.
  const blocked = await verb("stack-list", { stack_id: "stack-1" });
  assert.deepEqual(
    ((blocked["row"] as JsonObject)["replay_prefix"] as JsonObject[]).length,
    0,
    `${label}: conflicted head blocks the walk`,
  );
  const resumed = await verb("stack-transition", { stack_id: "stack-1", position: 0, to_state: "replaying" });
  assert.equal(
    ((resumed["row"] as JsonObject)["intent"] as JsonObject)["conflict_detail"],
    null,
    `${label}: leaving conflicted clears the detail`,
  );
  const landed = await verb("stack-transition", {
    stack_id: "stack-1",
    position: 0,
    to_state: "landed",
    pr_number: 18300,
  });
  assert.equal(landed["ok"], true, `${label}: replaying->landed ok`);
  assert.equal(
    ((landed["row"] as JsonObject)["intent"] as JsonObject)["pr_number"],
    18300,
    `${label}: landing records the PR`,
  );
  const sealed = await verb("stack-transition", { stack_id: "stack-1", position: 0, to_state: "replaying" });
  assert.match(String(sealed["error"]), /illegal move landed -> replaying/, `${label}: landed is terminal`);

  // Restack: position 1 re-bases onto main; its linkage clears.
  const restacked = await verb("stack-restack", {
    stack_id: "stack-1",
    position: 1,
    new_base_branch: "main",
    head_sha: "ccc333",
  });
  assert.equal(restacked["ok"], true, `${label}: restack ok`);
  const restackedIntent = (restacked["row"] as JsonObject)["intent"] as JsonObject;
  assert.equal(restackedIntent["base_branch"], "main", `${label}: restacked onto main`);
  assert.equal(restackedIntent["head_sha"], "ccc333", `${label}: restacked head recorded`);
  assert.equal(restackedIntent["base_head_sha"], null, `${label}: main linkage cleared`);
  const restackSealed = await verb("stack-restack", {
    stack_id: "stack-1",
    position: 0,
    new_base_branch: "main",
  });
  assert.match(String(restackSealed["error"]), /is landed \(terminal\)/, `${label}: landed restack sealed`);
  const restackSelf = await verb("stack-restack", {
    stack_id: "stack-1",
    position: 1,
    new_base_branch: "feat/two",
  });
  assert.match(String(restackSelf["error"]), /cannot be based on its own branch/, `${label}: self-base refused`);
}

test("stack family over the fixture store (#18276)", async () => {
  await checkFamily(new FixtureQueueStore(), "fixture");
});

test("stack family over the libSQL store (#18276)", async () => {
  const dir = mkdtempSync(join(tmpdir(), "fleet-stack-door-"));
  const db = new DatabaseSync(join(dir, "fleet-queue.db"));
  try {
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
    await checkFamily(new LibSQLQueueStore(sql), "libsql");
  } finally {
    db.close();
    rmSync(dir, { recursive: true, force: true });
  }
});

test("stack-record requires stack_id on list and record inputs (#18276)", async () => {
  const env = nativeQueueEnv(() => T0);
  const store = new FixtureQueueStore();
  const listed = await executeQueueVerb(store, "stack-list", {}, env);
  assert.equal(listed["ok"], false);
  assert.equal(listed["error"], "stack_id is required");
  const transitioned = await executeQueueVerb(store, "stack-transition", { stack_id: "s" }, env);
  assert.equal(transitioned["error"], "position is required");
});
