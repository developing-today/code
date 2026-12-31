import { describe, expect, test } from "bun:test";
import type { GhItem, ProjectPoolItem } from "../src/model.ts";
import type { QueueSnapshot, QueueTask } from "../src/queue.ts";

// #20424 — MOB-02 runtime integration at the #9921 project-page
// boundary (design note doc/2026-12-06T06-10-33Z_design_mob-02-runtime-
// integration-boundary §3–§5). Oracle: the five failing-first tests
// named by the design note, exercised against the wiring in server.ts
// (buildProjectWorkViews / projectQueuePanelData). Before the wiring
// existed no production caller produced a WorkView at this boundary.
//
// server.ts is the aggregator entrypoint: importing it boots the
// fixture-backed app (the suite's contract environment, #5557 — the
// pm-aggregator-tests workflow sets the same vars job-level). Pin a
// high port so the import never collides with a live aggregator or a
// sibling boot test, and default the fixture env so this file also
// runs standalone.
const savedEnv = {
  PM_AGG_SOURCE: process.env.PM_AGG_SOURCE,
  PM_AGG_DEV: process.env.PM_AGG_DEV,
  PM_AGG_PORT: process.env.PM_AGG_PORT,
  PM_AGG_FRESHNESS_PORT: process.env.PM_AGG_FRESHNESS_PORT,
};
process.env.PM_AGG_SOURCE ??= "fixtures";
process.env.PM_AGG_DEV ??= "1";
process.env.PM_AGG_PORT ??= "49777";
process.env.PM_AGG_FRESHNESS_PORT ??= "49778";
let buildProjectWorkViews: typeof import("../src/server.ts").buildProjectWorkViews;
let projectQueuePanelData: typeof import("../src/server.ts").projectQueuePanelData;
try {
  ({ buildProjectWorkViews, projectQueuePanelData } = await import("../src/server.ts"));
} finally {
  for (const [key, value] of Object.entries(savedEnv)) {
    if (value === undefined) delete process.env[key];
    else process.env[key] = value;
  }
}

const FETCHED = Date.parse("2026-12-06T04:00:00.000Z");
const GEN = "2026-12-06T04:00:00.000Z";
const REPO = "developing-today/code";

const task = (overrides: Partial<QueueTask> = {}): QueueTask => ({
  id: 7,
  queue: "work",
  title: "example task",
  priority: 1,
  status: "queued",
  dedupeKey: `repo-health:v1:issue:${REPO}:issue:20424`,
  repo: REPO,
  issue: 20424,
  join: "dedupe",
  worker: null,
  lane: null,
  attempts: 0,
  maxAttempts: 3,
  createdAt: GEN,
  leaseUntil: null,
  progressStage: null,
  progressNext: null,
  progressAt: null,
  ...overrides,
});

const snapshot = (overrides: Partial<QueueSnapshot> = {}): QueueSnapshot => ({
  fetchedAt: FETCHED,
  available: true,
  stale: false,
  errors: [],
  queues: [],
  tasks: [task()],
  ...overrides,
});

const item = (overrides: Partial<GhItem> = {}): GhItem => ({
  ref: `${REPO}#20424`,
  kind: "issue",
  url: `https://github.com/${REPO}/issues/20424`,
  title: "example issue",
  state: "open",
  labels: ["status/ready"],
  author: "drew",
  updatedAt: GEN,
  ...overrides,
});

const items = (it: GhItem = item()): Map<string, GhItem> => new Map([[it.ref, it]]);

const poolItem = (overrides: Partial<ProjectPoolItem> = {}): ProjectPoolItem => ({
  id: "PVTI_1",
  url: "https://github.com/orgs/developing-today/projects/4/views/1?pane=issue&itemId=1",
  projectUrl: "https://github.com/orgs/developing-today/projects/4",
  ref: `${REPO}#20424`,
  repo: REPO,
  number: 20424,
  issueUrl: `https://github.com/${REPO}/issues/20424`,
  title: "example issue",
  state: "open",
  contentKind: "issue",
  status: "Todo",
  area: null,
  horizon: null,
  kind: "Task",
  updatedAt: GEN,
  ...overrides,
});

describe("MOB-02 lifecycle projection at the #9921 project-page boundary (#20424)", () => {
  test("unavailable_snapshot_emits_no_work_views", () => {
    const snap = snapshot({ available: false });
    expect(buildProjectWorkViews(snap, items(), [poolItem()], GEN)).toEqual([]);
    const panel = projectQueuePanelData(snap, items(), [poolItem()], GEN);
    expect(panel).toBe(snap);
    expect(panel && "workViews" in panel ? panel.workViews : undefined).toBeUndefined();
    // A missing snapshot behaves the same: no field, panel unchanged.
    expect(projectQueuePanelData(null, items(), [poolItem()], GEN)).toBeNull();
  });

  test("unjoined_task_emits_no_work_view", () => {
    const snap = snapshot({
      tasks: [
        task({ id: 8, join: "none", repo: null, issue: null, dedupeKey: null }),
        task({ id: 9, join: "payload-mismatch" }),
      ],
    });
    expect(buildProjectWorkViews(snap, items(), [poolItem()], GEN)).toEqual([]);
    expect(projectQueuePanelData(snap, items(), [poolItem()], GEN)).toBe(snap);
  });

  test("cached_snapshot_preserves_fetched_at_as_broker_observed_at", () => {
    const snap = snapshot({
      tasks: [task({ status: "claimed", worker: "worker-a", lane: "any-o", leaseUntil: "2026-12-06T04:30:00.000Z" })],
    });
    const first = buildProjectWorkViews(snap, items(), [poolItem()], GEN);
    expect(first).toHaveLength(1);
    expect(first[0]!.facts.claim).toMatchObject({ observed_at: new Date(FETCHED).toISOString() });
    // Reprojection six minutes later keeps the original observation
    // time; the broker facet is stale and cannot project In Progress.
    const delayed = buildProjectWorkViews(snap, items(), [poolItem()], "2026-12-06T04:06:00.000Z");
    expect(delayed).toHaveLength(1);
    expect(delayed[0]!.facts.claim).toMatchObject({ observed_at: new Date(FETCHED).toISOString() });
    expect(delayed[0]!.facts.claim.freshness).toBe("stale");
    expect(delayed[0]!.projection.column).not.toBe("In Progress");
  });

  test("claimed_task_without_session_readback_is_binding_unknown", () => {
    const snap = snapshot({
      tasks: [task({ status: "claimed", worker: "worker-a", lane: "any-o", leaseUntil: "2026-12-06T04:30:00.000Z" })],
    });
    const views = buildProjectWorkViews(snap, items(), [poolItem()], GEN);
    expect(views).toHaveLength(1);
    const view = views[0]!;
    expect(view.schema_version).toBe("pm_work_view/v1");
    // The claim fact is present with its worker/lane…
    expect(view.facts.claim).toMatchObject({ worker: "worker-a", lane: "any-o" });
    // …but no session readback exists at this boundary, so no bound
    // session is shown and the binding stays unknown.
    expect(view.facts.session.state).not.toBe("verified");
    expect(view.facts.session).not.toMatchObject({ value: expect.any(String) });
    expect(view.projection.conflicts.map((c) => c.code)).toContain("claimed_binding_unknown");
  });

  test("closed_issue_without_completion_receipt_never_projects_done", () => {
    const snap = snapshot({ tasks: [task({ status: "done" })] });
    const views = buildProjectWorkViews(
      snap,
      items(item({ state: "closed" })),
      [poolItem({ status: "Done", state: "closed" })],
      GEN,
    );
    expect(views).toHaveLength(1);
    expect(views[0]!.facts.github_state).toMatchObject({ value: "closed" });
    expect(views[0]!.projection.column).not.toBe("Done");
  });
});
