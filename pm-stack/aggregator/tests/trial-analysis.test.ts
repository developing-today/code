import { describe, expect, test } from "bun:test";
import type { TrialAssignment } from "../src/trial-assignment.ts";
import { projectTrialAttemptFacts, type TrialAttemptObservation } from "../src/trial-attempt-facts.ts";
import { evaluateTrial, LATENCY_SAMPLE_FLOORS, TrialAnalysisError } from "../src/trial-analysis.ts";
import type { TrialRegistration } from "../src/trial-registry.ts";

const registration: TrialRegistration = {
  trialId: "workhorse-medium-2026-12",
  revision: 1,
  owner: "pm-stack",
  createdAt: "2026-12-04T19:00:00.000Z",
  preregistrationRef: "https://github.com/developing-today/code/issues/19792",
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
      limits: { maxRootAssignments: 500, maxSpendPerAssignmentUsd: 5, maxRequestsPerMinute: 100 },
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
      limits: { maxRootAssignments: 500, maxSpendPerAssignmentUsd: 5, maxRequestsPerMinute: 100 },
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
    maxTreatmentAssignments: 5000,
    maxSpendUsd: 10000,
    maxRequestsPerMinute: 100,
    healthMaxAgeSeconds: 300,
    stopCriteria: ["safety-boundary"],
    revertCriteria: ["quality-regression"],
  },
  assignment: {
    unit: "root_task",
    strataKeys: ["taskClass"],
    method: "permuted_block",
    seed: "d4-s3-fixture",
    blockSize: 2,
  },
  analysis: {
    baselineEstimate: 0.8,
    sampleSizePerArm: 100,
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

const assignment = (armId: string, index: number): TrialAssignment => ({
  assignmentId: `asg-${armId}-${index}`,
  trialId: registration.trialId,
  revision: 1,
  rootTaskId: `root-${armId}-${index}`,
  sessionId: `ses-${armId}-${index}`,
  armId,
  stratum: { taskClass: "coding", contextBucket: "small", timeWindow: "off_peak", cacheState: "cold" },
  assignedAt: "2026-12-04T19:05:00.000Z",
  decisionSource: "permuted_block",
  position: { stratumAssignment: index, block: 1, slot: 1 },
  safeSetEvidence: {
    checkedAt: "2026-12-04T19:05:00.000Z",
    d1ConfigHash: "d1-config-sha256-001",
    byArm: {},
    trialSpendUsd: 0,
    trialRequestsLastMinute: 0,
  },
});

/** Build a projection with `roots` assigned roots per arm, each attempted once. */
function buildProjection(
  rootsPerArm: number,
  opts: {
    successRate?: (armId: string) => number;
    costPerAttempt?: (armId: string) => TrialAttemptObservation["cost"];
    latencyMs?: (armId: string, index: number) => number | undefined;
  } = {},
) {
  const assignments: TrialAssignment[] = [];
  const observations: TrialAttemptObservation[] = [];
  for (const armId of ["control", "candidate"]) {
    const rate = opts.successRate?.(armId) ?? 0.8;
    for (let i = 1; i <= rootsPerArm; i++) {
      assignments.push(assignment(armId, i));
      const latency = opts.latencyMs?.(armId, i);
      observations.push({
        attemptId: `att-${armId}-${i}`,
        assignmentId: `asg-${armId}-${i}`,
        sessionId: `ses-${armId}-${i}`,
        kind: "initial",
        startedAt: "2026-12-04T19:06:00.000Z",
        outcome: i <= Math.round(rate * rootsPerArm) ? "success" : "model_failure",
        usage: {
          requests: 1,
          inputTokens: 100,
          outputTokens: 50,
          ...(latency !== undefined ? { latencyMs: latency } : {}),
        },
        cost: opts.costPerAttempt?.(armId) ?? { basis: "recorded_paid", amountUsd: 0.2 },
      });
    }
  }
  return projectTrialAttemptFacts(registration, assignments, observations);
}

const fullLabels = (rootsPerArm: number, controlSuccesses: number, candidateSuccesses: number) => ({
  quality: {
    labelledRootsByArm: { control: rootsPerArm, candidate: rootsPerArm },
    qualitySuccessesByArm: { control: controlSuccesses, candidate: candidateSuccesses },
  },
});

describe("evaluateTrial", () => {
  test("known binomial fixture: equal quality at the pre-registered margin is non-inferior", () => {
    const projection = buildProjection(1000);
    const result = evaluateTrial(registration, projection, fullLabels(1000, 800, 800));
    expect(result.controlArmId).toBe("control");
    expect(result.treatmentArmIds).toEqual(["candidate"]);
    expect(result.qualityMode).toBe("labelled");
    expect(result.comparisons[0]!.verdict).toBe("non_inferior");
    expect(result.comparisons[0]!.differenceLower).toBeGreaterThanOrEqual(-0.05);
    expect(result.claims.qualityEquivalence).toBe(true);
    expect(result.claims.replacementAuthorized).toBe(false);
    expect(result.disposition).toBe("complete");
  });

  test("known binomial fixture: quality far below the margin is inferior and retains control", () => {
    const projection = buildProjection(200);
    const result = evaluateTrial(registration, projection, fullLabels(200, 180, 100));
    expect(result.comparisons[0]!.verdict).toBe("inferior");
    expect(result.claims.qualityEquivalence).toBe(false);
    expect(result.disposition).toBe("retain_control");
  });

  test("missing D6 labels force technical-only: no quality claim is evaluable", () => {
    const projection = buildProjection(200);
    const result = evaluateTrial(registration, projection, {});
    expect(result.qualityMode).toBe("technical-only");
    expect(result.comparisons[0]!.verdict).toBe("not_evaluable");
    expect(result.claims.qualityEquivalence).toBe(false);
    expect(result.claims.qualityDominance).toBe(false);
    expect(result.disposition).toBe("technical_only");
    // Technical facts are still reported.
    expect(result.cost[0]!.costPerSuccessByBasisUsd.recorded_paid).not.toBeNull();
  });

  test("partial D6 label coverage below the pre-registered floor stays technical-only", () => {
    const projection = buildProjection(200);
    const result = evaluateTrial(registration, projection, {
      quality: {
        labelledRootsByArm: { control: 200, candidate: 100 },
        qualitySuccessesByArm: { control: 160, candidate: 80 },
      },
    });
    expect(result.qualityMode).toBe("technical-only");
    expect(result.comparisons[0]!.verdict).toBe("not_evaluable");
  });

  test("an underpowered cohort cannot claim quality equivalence", () => {
    const projection = buildProjection(20);
    const result = evaluateTrial(registration, projection, fullLabels(20, 16, 16));
    expect(result.sufficiency.every((entry) => !entry.sufficient)).toBe(true);
    expect(result.comparisons[0]!.verdict).toBe("not_evaluable");
    expect(result.claims.qualityEquivalence).toBe(false);
    expect(result.disposition).toBe("insufficient_evidence");
  });

  test("p90/p99.9 below the D3 sample floors stay unresolved", () => {
    const few = evaluateTrial(registration, buildProjection(50, { latencyMs: () => 120 }), {});
    const controlFew = few.latency.find((entry) => entry.armId === "control")!;
    expect(controlFew.samples).toBe(50);
    expect(controlFew.p90Resolved).toBe(false);
    expect(controlFew.p90Ms).toBeNull();
    expect(controlFew.p999Resolved).toBe(false);

    const many = evaluateTrial(
      registration,
      buildProjection(LATENCY_SAMPLE_FLOORS.p999, { latencyMs: (_arm, i) => i }),
      {},
    );
    const controlMany = many.latency.find((entry) => entry.armId === "control")!;
    expect(controlMany.p90Resolved).toBe(true);
    expect(controlMany.p90Ms).toBe(900);
    expect(controlMany.p999Resolved).toBe(true);
    expect(controlMany.p999Ms).toBe(999);
  });

  test("unknown cost blocks a cost-win claim", () => {
    const projection = buildProjection(200, {
      costPerAttempt: (armId) =>
        armId === "candidate" ? { basis: "unknown" } : { basis: "recorded_paid", amountUsd: 0.2 },
    });
    const result = evaluateTrial(registration, projection, fullLabels(200, 160, 160));
    expect(result.costWinBlockedArmIds).toContain("candidate");
    expect(result.costWinTreatmentArmIds).toEqual([]);
    expect(result.claims.costWin).toBe(false);
  });

  test("a cheaper treatment with known cost records a cost win, never a replacement authorization", () => {
    const projection = buildProjection(200, {
      costPerAttempt: (armId) =>
        armId === "candidate" ? { basis: "recorded_paid", amountUsd: 0.1 } : { basis: "recorded_paid", amountUsd: 0.2 },
    });
    const result = evaluateTrial(registration, projection, fullLabels(200, 160, 160));
    expect(result.costWinTreatmentArmIds).toEqual(["candidate"]);
    expect(result.claims.costWin).toBe(true);
    expect(result.claims.replacementAuthorized).toBe(false);
  });

  test("a pre-registered safety boundary stops treatment and retains control", () => {
    const projection = buildProjection(200);
    const result = evaluateTrial(registration, projection, {
      ...fullLabels(200, 160, 160),
      stopSignals: ["safety-boundary"],
    });
    expect(result.stopped).toBe(true);
    expect(result.stopReasons.join(" ")).toContain("safety-boundary");
    expect(result.disposition).toBe("stop_treatment_retain_control");
    expect(result.controlArmId).toBe("control");
  });

  test("spend above the pre-registered ceiling stops the trial", () => {
    const tight = { ...registration, safety: { ...registration.safety, maxSpendUsd: 10 } };
    const projection = buildProjection(200);
    const result = evaluateTrial(tight, projection, {});
    expect(result.stopped).toBe(true);
    expect(result.disposition).toBe("stop_treatment_retain_control");
  });

  test("a margin above the D4 cap fails closed, and the sensitive cap is tighter", () => {
    const wide = { ...registration, hypothesis: { ...registration.hypothesis, qualityMargin: 0.2 } };
    expect(() => evaluateTrial(wide, buildProjection(10), {})).toThrow(TrialAnalysisError);
    const sensitive: TrialRegistration = {
      ...registration,
      population: { ...registration.population, permissionClass: "critical-infrastructure" },
      hypothesis: { ...registration.hypothesis, qualityMargin: 0.05 },
    };
    expect(() => evaluateTrial(sensitive, buildProjection(10), {})).toThrow(/cap/);
  });

  test("label counts contradicting the arm denominator fail closed", () => {
    const projection = buildProjection(10);
    expect(() =>
      evaluateTrial(registration, projection, {
        quality: {
          labelledRootsByArm: { control: 11, candidate: 10 },
          qualitySuccessesByArm: { control: 8, candidate: 8 },
        },
      }),
    ).toThrow(TrialAnalysisError);
  });

  test("a projection for another trial revision fails closed", () => {
    const projection = buildProjection(10);
    expect(() => evaluateTrial({ ...registration, revision: 2 }, projection, {})).toThrow(TrialAnalysisError);
  });
});
