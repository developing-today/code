import { describe, expect, test } from "bun:test";
import type { TrialEvaluation } from "../src/trial-analysis.ts";
import type { TrialRegistration } from "../src/trial-registry.ts";
import { buildTrialReport, TrialReportError, type TrialReportInput } from "../src/trial-report.ts";
import { renderTrialReportMarkdown } from "../src/trial-report-view.ts";

/**
 * Oracle (#19793): report totals reconcile to assigned attempts,
 * exclusions/walls, cost bases, outcome coverage, and the coverage-cell
 * denominator. Inconclusive/stopped results cannot emit adopt
 * recommendations. A passed result names the exact D1 overlay, trial
 * revision, evidence versions, reviewer action, and rollback mapping.
 */

const registration: TrialRegistration = {
  trialId: "workhorse-medium-2026-12",
  revision: 3,
  owner: "pm-stack",
  createdAt: "2026-12-04T19:00:00.000Z",
  preregistrationRef: "https://github.com/developing-today/code/issues/19793",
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
    seed: "d4-s5-fixture",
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
    d1ConfigHash: "d1-overlay-abc123",
    d3SchemaVersion: "d3-v2",
    aaBatchVersion: "aa-2026-12-01",
    changeMarkerIds: ["cm-1", "cm-2"],
  },
};

function evaluation(overrides: Partial<TrialEvaluation> = {}): TrialEvaluation {
  return {
    trialId: registration.trialId,
    revision: registration.revision,
    controlArmId: "control",
    treatmentArmIds: ["candidate"],
    qualityMode: "labelled",
    quality: [],
    comparisons: [],
    cost: [
      {
        armId: "control",
        successes: 90,
        unknownCostAttempts: 0,
        costPerSuccessByBasisUsd: { recorded_paid: 1.2, derived_aa: 1.1 },
      },
      {
        armId: "candidate",
        successes: 92,
        unknownCostAttempts: 0,
        costPerSuccessByBasisUsd: { recorded_paid: 0.4, derived_aa: 0.35 },
      },
    ],
    costWinBlockedArmIds: [],
    costWinTreatmentArmIds: ["candidate"],
    latency: [],
    sufficiency: [
      {
        armId: "control",
        assignedRoots: 100,
        requiredRootsPerArm: 100,
        outcomeCoverage: 0.98,
        requiredOutcomeCoverage: 0.9,
        sufficient: true,
      },
      {
        armId: "candidate",
        assignedRoots: 100,
        requiredRootsPerArm: 100,
        outcomeCoverage: 0.97,
        requiredOutcomeCoverage: 0.9,
        sufficient: true,
      },
    ],
    stopped: false,
    stopReasons: [],
    disposition: "complete",
    claims: { qualityEquivalence: true, qualityDominance: false, costWin: true, replacementAuthorized: false },
    ...overrides,
  };
}

const input: TrialReportInput = {
  coverage: { eligibleCells: 40, testedEligibleCells: 30, totalCells: 55 },
  attempts: { assignedAttempts: 200, excludedAttempts: 5, walledAttempts: 3 },
};

describe("trial-report reconciliation (oracle: totals reconcile to the assigned cohort)", () => {
  test("totals reconcile to assigned attempts, exclusions, walls, and cost bases", () => {
    const report = buildTrialReport(registration, evaluation(), input);
    expect(report.totals.assignedAttempts).toBe(200);
    expect(report.totals.excludedAttempts).toBe(5);
    expect(report.totals.walledAttempts).toBe(3);
    expect(report.totals.completedAttempts).toBe(192);
    expect(report.totals.costBases).toEqual(["recorded_paid", "derived_aa"]);
    expect(report.arms.map((a) => a.assignedRoots)).toEqual([100, 100]);
  });

  test("assigned attempts that disagree with the oracle throw instead of publishing", () => {
    expect(() =>
      buildTrialReport(registration, evaluation(), {
        ...input,
        attempts: { ...input.attempts, assignedAttempts: 199 },
      }),
    ).toThrow(TrialReportError);
  });

  test("exclusions plus walls beyond the cohort throw", () => {
    expect(() =>
      buildTrialReport(registration, evaluation(), {
        ...input,
        attempts: { assignedAttempts: 200, excludedAttempts: 150, walledAttempts: 60 },
      }),
    ).toThrow(TrialReportError);
  });

  test("coverage denominator is carried through and the tested fraction reconciles", () => {
    const report = buildTrialReport(registration, evaluation(), input);
    expect(report.coverage.eligibleCells).toBe(40);
    expect(report.coverage.testedEligibleCells).toBe(30);
    expect(report.coverage.totalCells).toBe(55);
    expect(report.coverage.testedFraction).toBeCloseTo(0.75);
  });

  test("tested cells beyond the eligible denominator throw", () => {
    expect(() =>
      buildTrialReport(registration, evaluation(), {
        ...input,
        coverage: { eligibleCells: 10, testedEligibleCells: 11, totalCells: 20 },
      }),
    ).toThrow(TrialReportError);
  });

  test("an evaluation for another trial or revision throws", () => {
    expect(() => buildTrialReport(registration, evaluation({ revision: 2 }), input)).toThrow(TrialReportError);
  });
});

describe("trial-report recommendations (oracle: inconclusive/stopped never adopt)", () => {
  test("a passed trial names overlay, revision, evidence versions, reviewer action, and rollback", () => {
    const report = buildTrialReport(registration, evaluation(), input);
    expect(report.recommendation).toBe("adopt");
    expect(report.d1Overlay).toBe("d1-overlay-abc123");
    expect(report.revision).toBe(3);
    expect(report.evidenceVersions).toEqual({
      d3SchemaVersion: "d3-v2",
      aaBatchVersion: "aa-2026-12-01",
      changeMarkerIds: ["cm-1", "cm-2"],
    });
    expect(report.reviewerAction).toContain("candidate");
    expect(report.reviewerAction).toContain("d1-overlay-abc123");
    expect(report.rollback.controlArmId).toBe("control");
    expect(report.rollback.treatmentArmIds).toEqual(["candidate"]);
    expect(report.rollback.revertCriteria).toEqual(["quality-regression"]);
  });

  test("an inconclusive trial cannot emit adopt", () => {
    const report = buildTrialReport(
      registration,
      evaluation({
        disposition: "insufficient_evidence",
        claims: { qualityEquivalence: false, qualityDominance: false, costWin: false, replacementAuthorized: false },
      }),
      input,
    );
    expect(report.recommendation).toBe("inconclusive");
    expect(report.reviewerAction).toBe("none");
  });

  test("a stopped trial cannot emit adopt even with equivalence claims", () => {
    const report = buildTrialReport(
      registration,
      evaluation({ stopped: true, stopReasons: ["safety-boundary"], disposition: "stop_treatment_retain_control" }),
      input,
    );
    expect(report.recommendation).toBe("stopped");
    expect(report.reviewerAction).toBe("none");
  });

  test("a technical-only trial cannot emit adopt", () => {
    const report = buildTrialReport(
      registration,
      evaluation({
        qualityMode: "technical-only",
        disposition: "technical_only",
        claims: { qualityEquivalence: false, qualityDominance: false, costWin: true, replacementAuthorized: false },
      }),
      input,
    );
    expect(report.recommendation).toBe("inconclusive");
  });

  test("an insufficient arm cannot emit adopt", () => {
    const report = buildTrialReport(
      registration,
      evaluation({
        sufficiency: [
          {
            armId: "control",
            assignedRoots: 100,
            requiredRootsPerArm: 100,
            outcomeCoverage: 0.98,
            requiredOutcomeCoverage: 0.9,
            sufficient: true,
          },
          {
            armId: "candidate",
            assignedRoots: 100,
            requiredRootsPerArm: 100,
            outcomeCoverage: 0.5,
            requiredOutcomeCoverage: 0.9,
            sufficient: false,
          },
        ],
      }),
      input,
    );
    expect(report.recommendation).toBe("retain_control");
    expect(report.reviewerAction).toBe("none");
  });
});

describe("trial-report view (oracle: the report is human-readable and stable)", () => {
  test("markdown names the totals, coverage, recommendation, and rollback mapping", () => {
    const md = renderTrialReportMarkdown(buildTrialReport(registration, evaluation(), input));
    expect(md).toContain("workhorse-medium-2026-12");
    expect(md).toContain("Assigned attempts: 200");
    expect(md).toContain("30 tested of 40 eligible");
    expect(md).toContain("Recommendation: adopt");
    expect(md).toContain("Control mapping retained: arm control");
  });

  test("rendering is deterministic and does not mutate the report", () => {
    const report = buildTrialReport(registration, evaluation(), input);
    const first = renderTrialReportMarkdown(report);
    expect(renderTrialReportMarkdown(report)).toBe(first);
  });
});
