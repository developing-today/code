import { describe, expect, test } from "bun:test";
import { adaptQueueSnapshotForLifecycle } from "../src/work-lifecycle-broker.ts";
import {
  buildLifecycleEvidence,
  LIFECYCLE_STALE_AFTER_MS,
  projectWorkView,
  type WorkProjectionInput,
} from "../src/work-projection.ts";
import { projectLifecycleColumn } from "../src/work-lifecycle-policy.ts";
import type { QueueSnapshot } from "../src/queue.ts";

const observed = Date.parse("2026-12-06T04:00:00.000Z");
const generated = "2026-12-06T04:00:00.000Z";
const base = (generated_at = generated): Omit<WorkProjectionInput, "broker_observed_at" | "queue" | "claim"> => ({
  work: { authority_id: "fleet-authority", work_id: "task-7" },
  generated_at,
  intrinsic_urgency: { value: "high", source: "test-policy", observed_at: generated },
});
const snapshot = (overrides: Partial<QueueSnapshot> = {}): QueueSnapshot => ({
  fetchedAt: observed,
  available: true,
  stale: false,
  errors: [],
  queues: [],
  tasks: [
    {
      id: 7,
      queue: "work",
      title: "example task",
      priority: 1,
      status: "claimed",
      dedupeKey: null,
      repo: null,
      issue: null,
      join: "none",
      worker: "worker-a",
      lane: "any-o",
      attempts: 1,
      maxAttempts: 3,
      createdAt: generated,
      leaseUntil: "2026-12-06T04:30:00.000Z",
      progressStage: null,
      progressNext: null,
      progressAt: null,
    },
  ],
  ...overrides,
});

describe("QueueSnapshot to MOB-02 lifecycle adapter", () => {
  test("cached_reprojection_preserves_exact_broker_observation_and_unknown_binding", () => {
    const cached = snapshot();
    const first = adaptQueueSnapshotForLifecycle(cached, 7, base());
    const delayed = adaptQueueSnapshotForLifecycle(cached, 7, base("2026-12-06T04:06:00.000Z"));

    expect(first.broker_observed_at).toBe(new Date(cached.fetchedAt).toISOString());
    expect(delayed.broker_observed_at).toBe(first.broker_observed_at);
    expect(delayed.generated_at).toBe("2026-12-06T04:06:00.000Z");
    expect(delayed.claim?.session_binding).toBe("unknown");
    const evidence = buildLifecycleEvidence(delayed);
    expect(evidence.broker.state).toBe("present");
    if (evidence.broker.state !== "present") throw new Error("expected present broker evidence");
    expect(evidence.broker.observed_at).toBe(new Date(cached.fetchedAt).toISOString());
    expect(projectWorkView(delayed).projection.column).not.toBe("In Progress");
  });

  test("cached_observation_older_than_five_minutes_is_stale_and_cannot_promote_ready", () => {
    const input = adaptQueueSnapshotForLifecycle(
      snapshot({ tasks: [{ ...snapshot().tasks[0]!, status: "queued" }] }),
      7,
      {
        ...base("2026-12-06T04:06:00.001Z"),
        intrinsic_urgency: { value: "high", source: "test-policy", observed_at: "2026-12-06T04:06:00.001Z" },
        queue: { eligible: true, high_or_above: true, explicitly_prepared: true },
        claim: { state: "unclaimed" },
      },
    );
    const evidence = buildLifecycleEvidence(input);
    expect(evidence.broker.state).toBe("present");
    const verdict = projectLifecycleColumn(evidence, {
      now: input.generated_at,
      stale_after_ms: LIFECYCLE_STALE_AFTER_MS,
    });
    expect(verdict.stale_facets).toContain("broker");
    expect(projectWorkView(input).projection.column).not.toBe("Ready");
  });

  test.each([
    ["unavailable_snapshot", snapshot({ available: false })],
    ["missing_task_row", snapshot({ tasks: [] })],
    ["missing_timestamp", snapshot({ fetchedAt: undefined as unknown as number })],
    ["invalid_timestamp", snapshot({ fetchedAt: Number.NaN })],
    ["unrepresentable_timestamp", snapshot({ fetchedAt: Number.MAX_VALUE })],
  ])("%s_fails_closed_without_generated_time_refresh", (_name, source) => {
    const input = adaptQueueSnapshotForLifecycle(source, 7, base("2099-01-01T00:00:00.000Z"));
    expect(input.broker_observed_at).toBeUndefined();
    expect(input.queue).toBeUndefined();
    expect(input.claim).toBeUndefined();
    expect(input.generated_at).toBe("2099-01-01T00:00:00.000Z");
    expect(buildLifecycleEvidence(input).broker.state).toBe("absent");
  });

  test("claimed_task_without_a_live_broker_lease_is_not_marked_fresh", () => {
    const input = adaptQueueSnapshotForLifecycle(
      snapshot({ tasks: [{ ...snapshot().tasks[0]!, leaseUntil: "2026-12-06T04:00:00.000Z" }] }),
      7,
      base(),
    );
    expect(input.claim?.fresh).toBe(false);
    expect(input.claim?.session_binding).toBe("unknown");
  });
});
