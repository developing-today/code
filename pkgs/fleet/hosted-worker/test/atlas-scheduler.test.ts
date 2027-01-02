// Atlas scheduler tests (#37326/#37340). Oracle: the shedding
// record itself — GitHub schedule events never fire for these
// loops, so the Cloudflare-cron trigger must dispatch exactly when
// a loop is due, never duplicate an active/fresh loop, prove
// itself on the first tick per loop, and leave a watchdog
// read-back record naming the run it fired.

import assert from "node:assert/strict";
import { test } from "node:test";
import {
  ATLAS_LOOPS,
  ATLAS_SCHEDULER_STATUS_KEY,
  runAtlasScheduler,
  type AtlasLoop,
  type AtlasSchedulerGitHub,
} from "../src/atlas-scheduler.ts";
import type { FeedKvNamespaceLike } from "../src/feed-door.ts";

const NOW = new Date("2027-01-02T16:20:00.000Z");
const LOOP: AtlasLoop = { name: "atlas-dedup", workflowId: "atlas-dedup.yml", intervalMinutes: 360 };

class FakeKv implements FeedKvNamespaceLike {
  readonly map = new Map<string, string>();
  async get(key: string): Promise<string | null> {
    return this.map.get(key) ?? null;
  }
  async put(key: string, value: string): Promise<void> {
    this.map.set(key, value);
  }
}

function run(id: number, status: string, createdAt: string, event = "workflow_dispatch") {
  return { id, status, conclusion: status === "completed" ? "success" : null, created_at: createdAt, event };
}

function fakeGitHub(
  runs: Array<Record<string, unknown>>,
  opts: { dispatchError?: Error; pending?: boolean } = {},
): AtlasSchedulerGitHub & { dispatched: string[] } {
  const dispatched: string[] = [];
  return {
    dispatched,
    async listWorkflowRuns() {
      return {
        items: runs,
        page: 1,
        perPage: 5,
        hasNext: false,
        meta: { source: "github_live", rateLimit: null, identity: undefined } as never,
      };
    },
    async dispatchWorkflow(repo, input) {
      if (opts.dispatchError) throw opts.dispatchError;
      dispatched.push(input.workflowId);
      return {
        dispatched: true,
        repo,
        workflowId: input.workflowId,
        ref: input.ref,
        runId: opts.pending ? null : 4242,
        runUrl: opts.pending ? null : `https://github.com/${repo}/actions/runs/4242`,
        matchStatus: opts.pending ? "pending" : "matched",
      };
    },
  };
}

test("due loop is dispatched and the read-back state names the fired run", async () => {
  const kv = new FakeKv();
  // Prior state exists (not bootstrap); latest run is 7h old.
  await kv.put(
    "atlas-scheduler:v1:atlas-dedup",
    JSON.stringify({ checkedAt: "2027-01-02T15:20:00.000Z", lastDispatchAt: "2027-01-02T09:00:00.000Z" }),
  );
  const github = fakeGitHub([run(1, "completed", "2027-01-02T09:20:00.000Z")]);
  const report = await runAtlasScheduler(github, kv, NOW, "developing-today/code", [LOOP]);
  assert.equal(report.dispatched, 1);
  assert.deepEqual(github.dispatched, ["atlas-dedup.yml"]);
  const state = JSON.parse(kv.map.get("atlas-scheduler:v1:atlas-dedup")!);
  assert.equal(state.outcome, "dispatched");
  assert.equal(state.lastDispatchRunId, 4242);
  assert.equal(state.lastDispatchAt, NOW.toISOString());
  const aggregate = JSON.parse(kv.map.get(ATLAS_SCHEDULER_STATUS_KEY)!);
  assert.equal(aggregate.loops[0].loop, "atlas-dedup");
});

test("active or fresh loops are never duplicated", async () => {
  const kv = new FakeKv();
  await kv.put(
    "atlas-scheduler:v1:atlas-dedup",
    JSON.stringify({ checkedAt: "2027-01-02T15:20:00.000Z", lastDispatchAt: "2027-01-02T09:00:00.000Z" }),
  );
  const active = fakeGitHub([run(2, "queued", "2027-01-02T08:00:00.000Z")]);
  let report = await runAtlasScheduler(active, kv, NOW, "developing-today/code", [LOOP]);
  assert.equal(report.loops[0].outcome, "skipped-active");
  assert.equal(active.dispatched.length, 0);

  const fresh = fakeGitHub([run(3, "completed", "2027-01-02T15:00:00.000Z")]);
  report = await runAtlasScheduler(fresh, kv, NOW, "developing-today/code", [LOOP]);
  assert.equal(report.loops[0].outcome, "skipped-fresh");
  assert.equal(fresh.dispatched.length, 0);
});

test("adoption proof dispatch fires until this trigger has fired the loop; a just-created run suppresses it", async () => {
  const kv = new FakeKv();
  const stale = fakeGitHub([run(4, "completed", "2027-01-02T12:54:52.000Z")]);
  let report = await runAtlasScheduler(stale, kv, NOW, "developing-today/code", [LOOP]);
  assert.equal(report.loops[0].bootstrap, true);
  assert.equal(report.loops[0].outcome, "dispatched");

  const kv2 = new FakeKv();
  const recent = fakeGitHub([run(5, "completed", "2027-01-02T16:12:00.000Z")]);
  report = await runAtlasScheduler(recent, kv2, NOW, "developing-today/code", [LOOP]);
  assert.equal(report.loops[0].outcome, "skipped-fresh");
  assert.equal(recent.dispatched.length, 0);
  // Suppression does not consume the proof: once that run is
  // >=20 min old and complete, the next tick fires it even though
  // the 6h cadence has not elapsed (manual lanes resetting the
  // cadence clock cannot starve the proof).
  const later = new Date(NOW.getTime() + 15 * 60_000);
  report = await runAtlasScheduler(recent, kv2, later, "developing-today/code", [LOOP]);
  assert.equal(report.loops[0].bootstrap, true);
  assert.equal(report.loops[0].outcome, "dispatched");
});

test("recorded recent dispatch stands the tick down even if the run list is stale", async () => {
  const kv = new FakeKv();
  await kv.put(
    "atlas-scheduler:v1:atlas-dedup",
    JSON.stringify({ checkedAt: "2027-01-02T16:15:00.000Z", lastDispatchAt: "2027-01-02T16:15:00.000Z" }),
  );
  const github = fakeGitHub([run(6, "completed", "2027-01-02T09:00:00.000Z")]);
  const report = await runAtlasScheduler(github, kv, NOW, "developing-today/code", [LOOP]);
  assert.equal(report.loops[0].outcome, "skipped-recent-dispatch");
  assert.equal(github.dispatched.length, 0);
});

test("one loop's dispatch failure is recorded and does not block the others", async () => {
  const kv = new FakeKv();
  const loops: AtlasLoop[] = [
    LOOP,
    { name: "atlas-tagging", workflowId: "atlas-tagging.yml", intervalMinutes: 360 },
  ];
  const github: AtlasSchedulerGitHub = {
    async listWorkflowRuns() {
      return {
        items: [run(7, "completed", "2027-01-02T08:00:00.000Z")],
        page: 1,
        perPage: 5,
        hasNext: false,
        meta: { source: "github_live", rateLimit: null, identity: undefined } as never,
      };
    },
    async dispatchWorkflow(repo, input) {
      if (input.workflowId === "atlas-dedup.yml") throw new Error("dispatch refused (HTTP 403)");
      return {
        dispatched: true,
        repo,
        workflowId: input.workflowId,
        ref: input.ref,
        runId: 99,
        runUrl: `https://github.com/${repo}/actions/runs/99`,
        matchStatus: "matched",
      };
    },
  };
  const report = await runAtlasScheduler(github, kv, NOW, "developing-today/code", loops);
  assert.equal(report.errors, 1);
  assert.equal(report.dispatched, 1);
  assert.match(report.loops[0].error!, /403/);
  assert.equal(report.loops[1].outcome, "dispatched");
});

test("loop table covers every atlas loop at its registry cadence", () => {
  assert.deepEqual(
    ATLAS_LOOPS.map((l) => [l.name, l.intervalMinutes]),
    [
      ["atlas-ingestion", 30],
      ["atlas-enrichment", 60],
      ["atlas-embeddings", 60],
      ["atlas-summaries", 360],
      ["atlas-tagging", 360],
      ["atlas-entity-linking", 360],
      ["atlas-dedup", 360],
    ],
  );
});
