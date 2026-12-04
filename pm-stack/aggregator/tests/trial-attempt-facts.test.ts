import { describe, expect, test } from "bun:test";
import type { TrialAssignment } from "../src/trial-assignment.ts";
import {
  projectTrialAttemptFacts,
  totalCostUsd,
  TrialAttemptFactError,
  type TrialAttemptObservation,
} from "../src/trial-attempt-facts.ts";
import type { TrialRegistration } from "../src/trial-registry.ts";

const registration: TrialRegistration = {
  trialId: "workhorse-medium-2026-12",
  revision: 1,
  owner: "pm-stack",
  createdAt: "2026-12-04T19:00:00.000Z",
  preregistrationRef: "https://github.com/developing-today/code/issues/19791",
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
      d1RungId: "d1-workhorse-openai-medium",
      limits: { maxRootAssignments: 20, maxSpendPerAssignmentUsd: 0.5, maxRequestsPerMinute: 10 },
    },
    {
      id: "candidate",
      role: "treatment",
      pool: "workhorse",
      tier: "medium",
      provider: "deepseek",
      door: "deepseek-direct",
      model: "deepseek-v4.1",
      nativeVariant: "medium",
      d1RungId: "d1-workhorse-deepseek-medium",
      limits: { maxRootAssignments: 20, maxSpendPerAssignmentUsd: 0.5, maxRequestsPerMinute: 10 },
    },
  ],
  hypothesis: {
    primaryQualityMetric: "task-success",
    qualityMargin: 0.05,
    minCostPerSuccessChange: 0,
    secondaryMetrics: [],
    expectedDirection: "lower",
  },
  safety: {
    maxTreatmentAssignments: 20,
    maxSpendUsd: 10,
    maxRequestsPerMinute: 10,
    healthMaxAgeSeconds: 300,
    stopCriteria: ["safety-boundary"],
    revertCriteria: ["quality-regression"],
  },
  assignment: {
    unit: "root_task",
    strataKeys: ["taskClass"],
    method: "permuted_block",
    seed: "d4-s2-fixture",
    blockSize: 2,
  },
  analysis: {
    baselineEstimate: 0.8,
    sampleSizePerArm: 20,
    sampleSizeAssumptions: ["fixture"],
    plannedLooks: [1],
    windowStart: "2026-12-04T00:00:00.000Z",
    windowEnd: "2026-12-18T00:00:00.000Z",
    reviewDate: "2026-12-19T00:00:00.000Z",
    minOutcomeCoverage: 0.9,
    unresolvedDataHandling: "retain-in-denominator",
  },
  provenance: {
    d1ConfigHash: "d1-config-sha256-001",
    d3SchemaVersion: "d3-v1",
    changeMarkerIds: [],
  },
};

const assignment = (overrides: Partial<TrialAssignment> = {}): TrialAssignment => ({
  assignmentId: "asg-control-1",
  trialId: registration.trialId,
  revision: 1,
  rootTaskId: "root-1",
  sessionId: "ses-1",
  armId: "control",
  stratum: { taskClass: "coding", contextBucket: "small", timeWindow: "off_peak", cacheState: "cold" },
  assignedAt: "2026-12-04T19:05:00.000Z",
  decisionSource: "permuted_block",
  position: { stratumAssignment: 1, block: 1, slot: 1 },
  safeSetEvidence: {
    checkedAt: "2026-12-04T19:05:00.000Z",
    d1ConfigHash: "d1-config-sha256-001",
    byArm: {},
    trialSpendUsd: 0,
    trialRequestsLastMinute: 0,
  },
  ...overrides,
});

const attempt = (overrides: Partial<TrialAttemptObservation> = {}): TrialAttemptObservation => ({
  attemptId: "att-1",
  assignmentId: "asg-control-1",
  sessionId: "ses-1",
  kind: "initial",
  startedAt: "2026-12-04T19:06:00.000Z",
  outcome: "success",
  usage: { requests: 1, inputTokens: 100, outputTokens: 50 },
  cost: { basis: "recorded_paid", amountUsd: 0.2 },
  ...overrides,
});

describe("projectTrialAttemptFacts", () => {
  test("retains exact trial, revision, arm, and model/variant identity per fact", () => {
    const projection = projectTrialAttemptFacts(
      registration,
      [
        assignment(),
        assignment({
          assignmentId: "asg-candidate-1",
          rootTaskId: "root-2",
          sessionId: "ses-2",
          armId: "candidate",
        }),
      ],
      [
        attempt(),
        attempt({
          attemptId: "att-2",
          assignmentId: "asg-candidate-1",
          sessionId: "ses-2",
          startedAt: "2026-12-04T19:07:00.000Z",
          cost: { basis: "derived_aa", amountUsd: 0.1 },
        }),
      ],
    );
    expect(projection.trialId).toBe("workhorse-medium-2026-12");
    expect(projection.revision).toBe(1);
    const [first, second] = projection.facts;
    expect(first).toMatchObject({
      trialId: "workhorse-medium-2026-12",
      revision: 1,
      rootTaskId: "root-1",
      armId: "control",
      armRole: "control",
      provider: "openai",
      door: "openai-main",
      model: "gpt-5.1",
      nativeVariant: "medium",
      d1RungId: "d1-workhorse-openai-medium",
    });
    expect(second).toMatchObject({
      rootTaskId: "root-2",
      armId: "candidate",
      provider: "deepseek",
      model: "deepseek-v4.1",
      d1RungId: "d1-workhorse-deepseek-medium",
    });
  });

  test("a wall skip is not a model failure but stays in the denominator", () => {
    const projection = projectTrialAttemptFacts(
      registration,
      [assignment()],
      [attempt({ outcome: "wall_skip", cost: { basis: "unknown" } })],
    );
    const fact = projection.facts[0]!;
    expect(fact.isModelFailure).toBe(false);
    const control = projection.byArm.find((arm) => arm.armId === "control")!;
    expect(control.wallSkips).toBe(1);
    expect(control.modelFailures).toBe(0);
    expect(control.assignedRoots).toBe(1);
    expect(control.attemptedRoots).toBe(1);
    expect(control.attempts).toBe(1);
  });

  test("retries stay linked to the original arm and attempt", () => {
    const projection = projectTrialAttemptFacts(
      registration,
      [assignment()],
      [
        attempt({ outcome: "model_failure" }),
        attempt({
          attemptId: "att-2",
          kind: "retry",
          retryOfAttemptId: "att-1",
          startedAt: "2026-12-04T19:08:00.000Z",
          outcome: "success",
        }),
        attempt({
          attemptId: "att-3",
          kind: "retry",
          retryOfAttemptId: "att-2",
          startedAt: "2026-12-04T19:09:00.000Z",
          outcome: "success",
        }),
      ],
    );
    expect(projection.facts[1]!.originalAttemptId).toBe("att-1");
    expect(projection.facts[2]!.originalAttemptId).toBe("att-1");
    expect(projection.facts.every((fact) => fact.armId === "control")).toBe(true);
    const control = projection.byArm.find((arm) => arm.armId === "control")!;
    expect(control.retries).toBe(2);
    expect(control.modelFailures).toBe(1);
    expect(control.successes).toBe(2);
  });

  test("a retry naming an attempt from another assignment fails closed", () => {
    expect(() =>
      projectTrialAttemptFacts(
        registration,
        [
          assignment(),
          assignment({ assignmentId: "asg-candidate-1", rootTaskId: "root-2", sessionId: "ses-2", armId: "candidate" }),
        ],
        [
          attempt(),
          attempt({
            attemptId: "att-2",
            assignmentId: "asg-candidate-1",
            sessionId: "ses-2",
            kind: "retry",
            retryOfAttemptId: "att-1",
          }),
        ],
      ),
    ).toThrow(TrialAttemptFactError);
  });

  test("unknown cost stays unknown and is counted, never totalled", () => {
    const projection = projectTrialAttemptFacts(
      registration,
      [assignment()],
      [attempt({ cost: { basis: "unknown" } })],
    );
    const control = projection.byArm.find((arm) => arm.armId === "control")!;
    expect(control.unknownCostAttempts).toBe(1);
    expect(control.costByBasisUsd).toEqual({ recorded_paid: 0, derived_aa: 0 });
    expect(() => totalCostUsd(control, "unknown")).toThrow(TrialAttemptFactError);
    expect(() =>
      projectTrialAttemptFacts(registration, [assignment()], [attempt({ cost: { basis: "unknown", amountUsd: 0.1 } })]),
    ).toThrow(TrialAttemptFactError);
  });

  test("derived-AA and recorded paid cost are totalled separately and never combined", () => {
    const projection = projectTrialAttemptFacts(
      registration,
      [assignment()],
      [
        attempt(),
        attempt({
          attemptId: "att-2",
          kind: "retry",
          retryOfAttemptId: "att-1",
          startedAt: "2026-12-04T19:08:00.000Z",
          cost: { basis: "derived_aa", amountUsd: 0.3 },
        }),
      ],
    );
    const control = projection.byArm.find((arm) => arm.armId === "control")!;
    expect(control.costByBasisUsd).toEqual({ recorded_paid: 0.2, derived_aa: 0.3 });
    expect(totalCostUsd(control, "recorded_paid")).toBeCloseTo(0.2);
    expect(totalCostUsd(control, "derived_aa")).toBeCloseTo(0.3);
    expect(() => totalCostUsd(control, "combined")).toThrow(/never combined/);
    expect(control).not.toHaveProperty("totalCostUsd");
  });

  test("no assigned root disappears from its arm denominator, attempted or not", () => {
    const projection = projectTrialAttemptFacts(
      registration,
      [
        assignment(),
        assignment({ assignmentId: "asg-control-2", rootTaskId: "root-3", sessionId: "ses-3" }),
      ],
      [attempt()],
    );
    expect(projection.assignedRoots).toBe(2);
    expect(projection.attempts).toBe(1);
    const control = projection.byArm.find((arm) => arm.armId === "control")!;
    expect(control.assignedRoots).toBe(2);
    expect(control.attemptedRoots).toBe(1);
    expect(control.unattemptedAssignmentIds).toEqual(["asg-control-2"]);
  });

  test("an attempt for an unknown assignment fails closed", () => {
    expect(() =>
      projectTrialAttemptFacts(registration, [assignment()], [attempt({ assignmentId: "asg-nope" })]),
    ).toThrow(TrialAttemptFactError);
  });

  test("projection order is deterministic regardless of input order", () => {
    const assignments = [assignment()];
    const forward = projectTrialAttemptFacts(registration, assignments, [
      attempt(),
      attempt({
        attemptId: "att-2",
        kind: "retry",
        retryOfAttemptId: "att-1",
        startedAt: "2026-12-04T19:08:00.000Z",
      }),
    ]);
    const reversed = projectTrialAttemptFacts(registration, assignments, [
      attempt({
        attemptId: "att-2",
        kind: "retry",
        retryOfAttemptId: "att-1",
        startedAt: "2026-12-04T19:08:00.000Z",
      }),
      attempt(),
    ]);
    expect(reversed.facts.map((fact) => fact.attemptId)).toEqual(forward.facts.map((fact) => fact.attemptId));
  });
});
