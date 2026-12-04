import { describe, expect, test } from "bun:test";
import type { TrialAssignment } from "../src/trial-assignment.ts";
import { projectTrialAttemptFacts, type D3AttemptFact } from "../src/trial-attempt-facts.ts";
import type { TrialRegistration } from "../src/trial-registry.ts";

const registration: TrialRegistration = {
  trialId: "trial-1",
  revision: 2,
  amendmentReason: "variant split",
  owner: "pm-stack",
  createdAt: "2026-12-04T19:00:00.000Z",
  preregistrationRef: "https://github.com/developing-today/code/issues/19789",
  population: {
    pool: "workhorse",
    tier: "medium",
    taskClasses: ["coding"],
    permissionClass: "internal-code",
    contextBuckets: ["small"],
    timeWindows: ["off_peak"],
    cacheStates: ["cold"],
  },
  arms: [
    {
      id: "control",
      role: "control",
      pool: "workhorse",
      tier: "medium",
      provider: "openai",
      door: "openai-main",
      model: "gpt-5.1",
      nativeVariant: "medium",
      d1RungId: "rung-openai",
      limits: { maxRootAssignments: 10, maxSpendPerAssignmentUsd: 1, maxRequestsPerMinute: 20 },
    },
    {
      id: "candidate",
      role: "treatment",
      pool: "workhorse",
      tier: "medium",
      provider: "deepseek",
      door: "deepseek-direct",
      model: "deepseek-v4.1",
      nativeVariant: "deepseek-max",
      d1RungId: "rung-deepseek",
      limits: { maxRootAssignments: 10, maxSpendPerAssignmentUsd: 1, maxRequestsPerMinute: 20 },
    },
  ],
  hypothesis: {
    primaryQualityMetric: "task-success",
    qualityMargin: 0.05,
    minCostPerSuccessChange: 0.1,
    secondaryMetrics: ["latency"],
    expectedDirection: "lower",
  },
  safety: {
    maxTreatmentAssignments: 5,
    maxSpendUsd: 20,
    maxRequestsPerMinute: 40,
    healthMaxAgeSeconds: 300,
    stopCriteria: ["wall"],
    revertCriteria: ["quality regression"],
  },
  assignment: {
    unit: "root_task",
    strataKeys: ["taskClass"],
    method: "permuted_block",
    seed: "seed-1",
    blockSize: 2,
  },
  analysis: {
    baselineEstimate: 0.9,
    sampleSizePerArm: 10,
    sampleSizeAssumptions: ["fixture"],
    plannedLooks: [10],
    windowStart: "2026-12-04T00:00:00.000Z",
    windowEnd: "2026-12-18T00:00:00.000Z",
    reviewDate: "2026-12-19",
    minOutcomeCoverage: 0.9,
    unresolvedDataHandling: "inconclusive",
  },
  provenance: { d1ConfigHash: "d1-hash", d3SchemaVersion: "d3-v2", changeMarkerIds: [] },
};

const stratum = { taskClass: "coding", contextBucket: "small", timeWindow: "off_peak" as const, cacheState: "cold" as const };
const assignment = (sessionId: string, assignmentId: string, armId: string, rootTaskId: string, decisionSource: "permuted_block" | "root_inheritance" = "permuted_block"): TrialAssignment => ({
  assignmentId,
  trialId: "trial-1",
  revision: 2,
  rootTaskId,
  sessionId,
  armId,
  stratum,
  assignedAt: "2026-12-04T19:01:00.000Z",
  decisionSource,
  position: { stratumAssignment: 1, block: 1, slot: 1 },
  safeSetEvidence: { checkedAt: "2026-12-04T19:01:00.000Z", d1ConfigHash: "d1-hash", byArm: {}, trialSpendUsd: 0, trialRequestsLastMinute: 0 },
});

const attempt = (overrides: Partial<D3AttemptFact> = {}): D3AttemptFact => ({
  attemptId: 1,
  sessionId: "root-1",
  timeStartedMs: 1_796_424_000_000,
  pool: "workhorse",
  tier: "medium",
  provider: "deepseek",
  door: "deepseek-direct",
  modelId: "deepseek-v4.1",
  variantKey: "deepseek-v4.1-classic",
  nativeVariant: "deepseek-max",
  outcome: "success",
  quotaWall: false,
  errorTag: null,
  errorCode: null,
  errorStatus: null,
  retryable: false,
  failedOverTo: null,
  continuationOf: null,
  continuationIndex: null,
  tokens: { input: 100, output: 25, reasoning: 10, cacheRead: 20, cacheWrite: 0, estimated: false },
  cost: { recordedUsd: 0.02, listUsd: 0.03, paidUsd: 0.02, basis: "recorded", priceVersion: "aa-2026-12-01" },
  quota: { beforePct: 20, afterPct: 21, deltaPct: 1, source: "snapshot-window-join" },
  changeMarkerIds: ["variant-change-7"],
  ...overrides,
});

describe("D4 trial attempt fact projection", () => {
  test("oracle: every root assignment stays in the denominator; walls, retries, fallback legs, costs, variants, quota and markers remain distinct", () => {
    const projected = projectTrialAttemptFacts({
      registrations: [registration],
      assignments: [
        assignment("root-1", "assignment-1", "candidate", "task-1"),
        assignment("child-1", "assignment-1", "candidate", "task-1", "root_inheritance"),
        assignment("root-2", "assignment-2", "control", "task-2"),
        assignment("root-3", "assignment-3", "candidate", "task-3"),
        assignment("root-4", "assignment-4", "candidate", "task-4"),
      ],
      attempts: [
        attempt({ attemptId: 1, sessionId: "root-1", outcome: null, quotaWall: true, errorTag: "quota_wall", retryable: true, cost: { recordedUsd: null, listUsd: null, paidUsd: null, basis: "unknown", priceVersion: null } }),
        attempt({ attemptId: 2, sessionId: "root-1", outcome: "failure", errorTag: "provider_error", retryable: true }),
        attempt({ attemptId: 3, sessionId: "child-1", outcome: "success", continuationOf: 2, continuationIndex: 1, failedOverTo: "openai-main", variantKey: "deepseek-v4.1-classic", nativeVariant: "deepseek-max" }),
        attempt({ attemptId: 4, sessionId: "root-2", provider: "openai", door: "openai-main", modelId: "gpt-5.1", variantKey: "gpt-5.1", nativeVariant: "medium", cost: { recordedUsd: 0, listUsd: 0.01, paidUsd: 0, basis: "subscription-zero", priceVersion: "aa-2026-12-01" } }),
        attempt({ attemptId: 5, sessionId: "root-4", cost: { recordedUsd: null, listUsd: 0.04, paidUsd: null, basis: "derived-aa", priceVersion: "aa-2026-12-01" } }),
        attempt({ attemptId: 6, sessionId: null, outcome: "timeout", errorTag: "transport_timeout" }),
      ],
    });

    expect(projected.totals).toEqual({
      assignedRoots: 4,
      attributedAttempts: 5,
      unattributedAttempts: 1,
      wallSkips: 1,
      conditionalResponseAttempts: 4,
      successfulResponses: 3,
    });
    expect(projected.assignments).toHaveLength(4); // task-3 remains in the assigned denominator with no captured attempt.
    const first = projected.assignments.find((entry) => entry.assignment.assignmentId === "assignment-1")!;
    expect(first.assignment).toMatchObject({ trialId: "trial-1", revision: 2, armId: "candidate", stratum });
    expect(first.arm).toMatchObject({ pool: "workhorse", tier: "medium", provider: "deepseek", door: "deepseek-direct", model: "deepseek-v4.1", nativeVariant: "deepseek-max" });
    expect(first.wallSkips).toBe(1);
    expect(first.conditionalResponseAttempts).toBe(2);
    expect(first.successfulResponses).toBe(1);
    expect(first.attempts[0]!.attempt.outcome).toBeNull(); // a wall skip is not a failed model response.
    expect(first.attempts[0]!.attempt.cost).toEqual({ recordedUsd: null, listUsd: null, paidUsd: null, basis: "unknown", priceVersion: null });
    expect(first.attempts[1]!.attempt).toMatchObject({ outcome: "failure", errorTag: "provider_error", retryable: true });
    expect(first.attempts[2]!.attempt).toMatchObject({ continuationOf: 2, continuationIndex: 1, failedOverTo: "openai-main", nativeVariant: "deepseek-max", changeMarkerIds: ["variant-change-7"] });
    expect(first.attempts[2]!.attempt.quota).toEqual({ beforePct: 20, afterPct: 21, deltaPct: 1, source: "snapshot-window-join" });
    expect(projected.assignments.find((entry) => entry.assignment.assignmentId === "assignment-3")!.attempts).toEqual([]);
    expect(projected.assignments.find((entry) => entry.assignment.assignmentId === "assignment-2")!.attempts[0]!.attempt.cost.basis).toBe("subscription-zero");
    expect(projected.assignments.find((entry) => entry.assignment.assignmentId === "assignment-4")!.attempts[0]!.attempt.cost).toEqual({ recordedUsd: null, listUsd: 0.04, paidUsd: null, basis: "derived-aa", priceVersion: "aa-2026-12-01" });
    expect(projected.unattributedAttempts.map((entry) => entry.attemptId)).toEqual([6]);
  });

  test("oracle: generated assignment partitions reconcile without dropping a fact", () => {
    const generatedAssignments = Array.from({ length: 12 }, (_, index) => assignment(`session-${index}`, `assignment-${index}`, index % 2 ? "control" : "candidate", `task-${index}`));
    const generatedAttempts = Array.from({ length: 12 }, (_, index) => attempt({ attemptId: index + 10, sessionId: `session-${index}`, outcome: index % 4 === 0 ? null : index % 3 === 0 ? "timeout" : "success", quotaWall: index % 4 === 0, cost: index % 5 === 0 ? { recordedUsd: null, listUsd: null, paidUsd: null, basis: "unknown", priceVersion: null } : attempt().cost }));
    const projected = projectTrialAttemptFacts({ registrations: [registration], assignments: generatedAssignments, attempts: generatedAttempts });
    expect(projected.totals.assignedRoots).toBe(generatedAssignments.length);
    expect(projected.totals.attributedAttempts + projected.totals.unattributedAttempts).toBe(generatedAttempts.length);
    expect(projected.assignments.flatMap((entry) => entry.attempts).map((entry) => entry.attempt.attemptId).sort((a, b) => a - b)).toEqual(generatedAttempts.map((entry) => entry.attemptId).sort((a, b) => a - b));
  });
});
