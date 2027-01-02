// Atlas scheduler tests (#37326/#37340, #37495). Oracle: the
// shedding record itself — GitHub schedule events never fire for
// these loops, so the Cloudflare-cron trigger must dispatch exactly
// when a loop is due, never duplicate an active/fresh loop, prove
// itself on the first tick per loop, and leave a watchdog read-back
// record naming the run it fired. For #37495 the oracle is also the
// retry envelope: a completed failure/cancelled run is due after the
// short backoff (bypassing the fresh and recorded-dispatch guards)
// only within a bounded consecutive-failure streak, and neuron-capped
// loops retry only when the failed run never started its batch step.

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
const NEURON_LOOP: AtlasLoop = {
  name: "atlas-tagging",
  workflowId: "atlas-tagging.yml",
  intervalMinutes: 360,
  neuronCapPerRun: 375,
};

class FakeKv implements FeedKvNamespaceLike {
  readonly map = new Map<string, string>();
  async get(key: string): Promise<string | null> {
    return this.map.get(key) ?? null;
  }
  async put(key: string, value: string): Promise<void> {
    this.map.set(key, value);
  }
}

function run(
  id: number,
  status: string,
  createdAt: string,
  opts: { event?: string; conclusion?: string | null; updatedAt?: string | null } = {},
) {
  const conclusion = opts.conclusion !== undefined ? opts.conclusion : status === "completed" ? "success" : null;
  return {
    id,
    status,
    conclusion,
    created_at: createdAt,
    updated_at: opts.updatedAt === undefined ? createdAt : opts.updatedAt,
    event: opts.event ?? "workflow_dispatch",
  };
}

function job(id: number, steps: Array<{ name: string; startedAt: string | null }>) {
  return {
    id,
    status: "completed",
    conclusion: "failure",
    steps: steps.map((s) => ({ name: s.name, status: s.startedAt ? "failure" : "skipped", started_at: s.startedAt })),
  };
}

function fakeGitHub(
  runs: Array<Record<string, unknown>>,
  opts: {
    dispatchError?: Error;
    pending?: boolean;
    jobs?: Record<number, Array<Record<string, unknown>>>;
    jobsError?: Error;
    noJobsSurface?: boolean;
  } = {},
): AtlasSchedulerGitHub & { dispatched: string[] } {
  const dispatched: string[] = [];
  return {
    dispatched,
    ...(opts.noJobsSurface
      ? {}
      : {
          async listWorkflowRunJobs(_repo: string, runId: number) {
            if (opts.jobsError) throw opts.jobsError;
            return {
              items: opts.jobs?.[runId] ?? [],
              page: 1,
              perPage: 30,
              hasNext: false,
              meta: { source: "github_live", rateLimit: null, identity: undefined } as never,
            };
          },
        }),
    async listWorkflowRuns() {
      return {
        items: runs,
        page: 1,
        perPage: 10,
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
  const loops: AtlasLoop[] = [LOOP, { name: "atlas-tagging", workflowId: "atlas-tagging.yml", intervalMinutes: 360 }];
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

test("failed run is due after the retry backoff despite a recent recorded dispatch", async () => {
  const kv = new FakeKv();
  await kv.put(
    "atlas-scheduler:v1:atlas-dedup",
    JSON.stringify({ checkedAt: "2027-01-02T16:15:00.000Z", lastDispatchAt: "2027-01-02T16:15:00.000Z" }),
  );
  const github = fakeGitHub([
    run(10, "completed", "2027-01-02T15:30:00.000Z", {
      conclusion: "failure",
      updatedAt: "2027-01-02T15:40:00.000Z",
    }),
  ]);
  const report = await runAtlasScheduler(github, kv, NOW, "developing-today/code", [LOOP]);
  assert.equal(report.loops[0].outcome, "dispatched");
  assert.equal(report.dispatched, 1);
  assert.deepEqual(github.dispatched, ["atlas-dedup.yml"]);
  const state = JSON.parse(kv.map.get("atlas-scheduler:v1:atlas-dedup")!);
  assert.equal(state.latestRunConclusion, null, "dispatch must describe the new run");
  assert.equal(state.consecutiveFailures, 0);
  assert.match(state.failureRetryReason, /backoff/);
});

test("failed run inside the retry backoff is skipped-failure-backoff", async () => {
  const kv = new FakeKv();
  const github = fakeGitHub([
    run(11, "completed", "2027-01-02T16:00:00.000Z", {
      conclusion: "failure",
      updatedAt: "2027-01-02T16:10:00.000Z",
    }),
  ]);
  const report = await runAtlasScheduler(github, kv, NOW, "developing-today/code", [LOOP]);
  assert.equal(report.loops[0].outcome, "skipped-failure-backoff");
  assert.equal(github.dispatched.length, 0);
  const state = JSON.parse(kv.map.get("atlas-scheduler:v1:atlas-dedup")!);
  assert.equal(state.latestRunConclusion, "failure");
  assert.equal(state.consecutiveFailures, 1);
  assert.equal(state.latestRunUpdatedAt, "2027-01-02T16:10:00.000Z");
});

test("cancelled run retries after backoff like a failure", async () => {
  const kv = new FakeKv();
  const github = fakeGitHub([
    run(12, "completed", "2027-01-02T15:30:00.000Z", {
      conclusion: "cancelled",
      updatedAt: "2027-01-02T15:40:00.000Z",
    }),
  ]);
  const report = await runAtlasScheduler(github, kv, NOW, "developing-today/code", [LOOP]);
  assert.equal(report.loops[0].outcome, "dispatched");
  assert.equal(github.dispatched.length, 1);
});

test("exhausted retry bound stands down until the interval, then normal due applies", async () => {
  const kv = new FakeKv();
  await kv.put(
    "atlas-scheduler:v1:atlas-dedup",
    JSON.stringify({ checkedAt: "2027-01-02T16:15:00.000Z", lastDispatchAt: "2027-01-02T15:40:00.000Z" }),
  );
  const github = fakeGitHub([
    run(20, "completed", "2027-01-02T15:40:00.000Z", { conclusion: "failure", updatedAt: "2027-01-02T15:50:00.000Z" }),
    run(21, "completed", "2027-01-02T15:35:00.000Z", { conclusion: "failure", updatedAt: "2027-01-02T15:45:00.000Z" }),
    run(22, "completed", "2027-01-02T15:30:00.000Z", { conclusion: "failure", updatedAt: "2027-01-02T15:40:00.000Z" }),
  ]);
  const report = await runAtlasScheduler(github, kv, NOW, "developing-today/code", [LOOP]);
  assert.equal(report.loops[0].outcome, "skipped-failure-retry-exhausted");
  assert.equal(github.dispatched.length, 0);
  assert.equal(report.loops[0].consecutiveFailures, 3);

  // Normal interval due-ness is unchanged: a 7h-old failure streak
  // dispatches even at the bound.
  const kv2 = new FakeKv();
  const old = fakeGitHub([
    run(23, "completed", "2027-01-02T09:00:00.000Z", { conclusion: "failure", updatedAt: "2027-01-02T09:05:00.000Z" }),
    run(24, "completed", "2027-01-02T08:55:00.000Z", { conclusion: "failure", updatedAt: "2027-01-02T09:00:00.000Z" }),
    run(25, "completed", "2027-01-02T08:50:00.000Z", { conclusion: "failure", updatedAt: "2027-01-02T08:55:00.000Z" }),
  ]);
  const report2 = await runAtlasScheduler(old, kv2, NOW, "developing-today/code", [LOOP]);
  assert.equal(report2.loops[0].outcome, "dispatched");
  assert.equal(old.dispatched.length, 1);
});

test("neuron loop retries a failure that never started its batch step", async () => {
  const kv = new FakeKv();
  await kv.put(
    "atlas-scheduler:v1:atlas-tagging",
    JSON.stringify({ checkedAt: "2027-01-02T16:15:00.000Z", lastDispatchAt: "2027-01-02T16:15:00.000Z" }),
  );
  const github = fakeGitHub(
    [
      run(30, "completed", "2027-01-02T15:30:00.000Z", {
        conclusion: "failure",
        updatedAt: "2027-01-02T15:40:00.000Z",
      }),
    ],
    {
      jobs: {
        30: [
          job(300, [
            { name: "Fetch tokens through the secrets door OIDC grant", startedAt: "2027-01-02T15:31:00.000Z" },
            { name: "Run tagging batch (retrieve pending, submit, retrieve)", startedAt: null },
          ]),
        ],
      },
    },
  );
  const report = await runAtlasScheduler(github, kv, NOW, "developing-today/code", [NEURON_LOOP]);
  assert.equal(report.loops[0].outcome, "dispatched");
  assert.deepEqual(github.dispatched, ["atlas-tagging.yml"]);
});

test("neuron loop does not retry once its batch step has started", async () => {
  const kv = new FakeKv();
  await kv.put(
    "atlas-scheduler:v1:atlas-tagging",
    JSON.stringify({ checkedAt: "2027-01-02T15:00:00.000Z", lastDispatchAt: "2027-01-02T09:00:00.000Z" }),
  );
  const github = fakeGitHub(
    [
      run(31, "completed", "2027-01-02T16:00:00.000Z", {
        conclusion: "failure",
        updatedAt: "2027-01-02T16:05:00.000Z",
      }),
    ],
    {
      jobs: {
        31: [
          job(301, [
            { name: "Fetch tokens through the secrets door OIDC grant", startedAt: "2027-01-02T16:00:30.000Z" },
            { name: "Run tagging batch (retrieve pending, submit, retrieve)", startedAt: "2027-01-02T16:01:00.000Z" },
          ]),
        ],
      },
    },
  );
  const report = await runAtlasScheduler(github, kv, NOW, "developing-today/code", [NEURON_LOOP]);
  assert.equal(report.loops[0].outcome, "skipped-neuron-cap");
  assert.equal(github.dispatched.length, 0);
  assert.match(report.loops[0].failureRetryReason!, /batch step already started/);
});

test("neuron loop fails closed when the jobs surface is unavailable", async () => {
  const kv = new FakeKv();
  await kv.put(
    "atlas-scheduler:v1:atlas-tagging",
    JSON.stringify({ checkedAt: "2027-01-02T15:00:00.000Z", lastDispatchAt: "2027-01-02T09:00:00.000Z" }),
  );
  const github = fakeGitHub(
    [
      run(32, "completed", "2027-01-02T16:00:00.000Z", {
        conclusion: "failure",
        updatedAt: "2027-01-02T16:05:00.000Z",
      }),
    ],
    { noJobsSurface: true },
  );
  const report = await runAtlasScheduler(github, kv, NOW, "developing-today/code", [NEURON_LOOP]);
  assert.equal(report.loops[0].outcome, "skipped-neuron-cap");
  assert.notEqual(report.loops[0].outcome, "error");
  assert.equal(github.dispatched.length, 0);
  assert.match(report.loops[0].failureRetryReason!, /jobs surface unavailable/);

  const errored = fakeGitHub(
    [
      run(33, "completed", "2027-01-02T16:00:00.000Z", {
        conclusion: "failure",
        updatedAt: "2027-01-02T16:05:00.000Z",
      }),
    ],
    { jobsError: new Error("jobs 502") },
  );
  const report2 = await runAtlasScheduler(errored, kv, NOW, "developing-today/code", [NEURON_LOOP]);
  assert.equal(report2.loops[0].outcome, "skipped-neuron-cap");
  assert.match(report2.loops[0].failureRetryReason!, /jobs fetch failed/);
  assert.equal(errored.dispatched.length, 0);
});

test("neuron loop fails closed when jobs carry no step data", async () => {
  const kv = new FakeKv();
  await kv.put(
    "atlas-scheduler:v1:atlas-tagging",
    JSON.stringify({ checkedAt: "2027-01-02T15:00:00.000Z", lastDispatchAt: "2027-01-02T09:00:00.000Z" }),
  );
  const github = fakeGitHub(
    [
      run(34, "completed", "2027-01-02T16:05:00.000Z", {
        conclusion: "failure",
        updatedAt: "2027-01-02T16:10:00.000Z",
      }),
    ],
    { jobs: { 34: [{ id: 340, status: "completed", conclusion: "failure" }] } },
  );
  const report = await runAtlasScheduler(github, kv, NOW, "developing-today/code", [NEURON_LOOP]);
  assert.equal(report.loops[0].outcome, "skipped-neuron-cap");
  assert.match(report.loops[0].failureRetryReason!, /no step data/);
});

test("bootstrap proof never bypasses the failure-retry bound", async () => {
  const kv = new FakeKv();
  const github = fakeGitHub([
    run(50, "completed", "2027-01-02T15:50:00.000Z", { conclusion: "failure", updatedAt: "2027-01-02T15:55:00.000Z" }),
    run(51, "completed", "2027-01-02T15:45:00.000Z", { conclusion: "failure", updatedAt: "2027-01-02T15:50:00.000Z" }),
    run(52, "completed", "2027-01-02T15:40:00.000Z", { conclusion: "failure", updatedAt: "2027-01-02T15:45:00.000Z" }),
  ]);
  const report = await runAtlasScheduler(github, kv, NOW, "developing-today/code", [LOOP]);
  assert.equal(report.loops[0].bootstrap, true);
  // Age >=20m (the adoption-proof threshold) but < 360m interval.
  assert.equal(report.loops[0].outcome, "skipped-failure-retry-exhausted");
  assert.equal(github.dispatched.length, 0);
});

test("bootstrap proof never bypasses the neuron-cap guard", async () => {
  const kv = new FakeKv();
  const github = fakeGitHub(
    [
      run(53, "completed", "2027-01-02T15:50:00.000Z", {
        conclusion: "failure",
        updatedAt: "2027-01-02T15:55:00.000Z",
      }),
    ],
    {
      jobs: {
        53: [
          job(530, [
            { name: "Fetch tokens through the secrets door OIDC grant", startedAt: "2027-01-02T15:51:00.000Z" },
            { name: "Run tagging batch (retrieve pending, submit, retrieve)", startedAt: "2027-01-02T15:52:00.000Z" },
          ]),
        ],
      },
    },
  );
  const report = await runAtlasScheduler(github, kv, NOW, "developing-today/code", [NEURON_LOOP]);
  assert.equal(report.loops[0].bootstrap, true);
  // Age >=20m but < 360m interval; the batch step proves neurons may be spent.
  assert.equal(report.loops[0].outcome, "skipped-neuron-cap");
  assert.equal(github.dispatched.length, 0);
});

test("watchdog state records conclusion, failure streak and aggregate outlook", async () => {
  const kv = new FakeKv();
  const github = fakeGitHub([
    run(40, "completed", "2027-01-02T16:05:00.000Z", {
      conclusion: "failure",
      updatedAt: "2027-01-02T16:10:00.000Z",
    }),
    run(41, "completed", "2027-01-02T16:00:00.000Z", {
      conclusion: "cancelled",
      updatedAt: "2027-01-02T16:05:00.000Z",
    }),
    run(42, "completed", "2027-01-02T15:55:00.000Z", { conclusion: "success" }),
  ]);
  const report = await runAtlasScheduler(github, kv, NOW, "developing-today/code", [LOOP]);
  assert.equal(report.loops[0].outcome, "skipped-failure-backoff");
  assert.equal(report.loops[0].latestRunConclusion, "failure");
  assert.equal(report.loops[0].latestRunUpdatedAt, "2027-01-02T16:10:00.000Z");
  assert.equal(report.loops[0].consecutiveFailures, 2);
  assert.equal(report.consecutiveFailures, 2);
  assert.equal(report.latestRunConclusion, "failure");
  assert.match(report.failureRetryReason!, /atlas-dedup: failed-run retry backoff/);
  const stored = JSON.parse(kv.map.get(ATLAS_SCHEDULER_STATUS_KEY)!);
  assert.equal(stored.loops[0].consecutiveFailures, 2);
  assert.equal(stored.latestRunConclusion, "failure");
});

test("loop table covers every atlas loop at its registry cadence", () => {
  assert.deepEqual(
    ATLAS_LOOPS.map((l) => [l.name, l.intervalMinutes, l.neuronCapPerRun ?? null]),
    [
      ["atlas-ingestion", 30, null],
      ["atlas-enrichment", 60, 41],
      ["atlas-embeddings", 60, null],
      ["atlas-summaries", 360, 625],
      ["atlas-tagging", 360, 375],
      ["atlas-entity-linking", 360, null],
      ["atlas-dedup", 360, null],
    ],
  );
});
