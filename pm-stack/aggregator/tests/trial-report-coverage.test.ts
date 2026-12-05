import { describe, expect, test } from "bun:test";
import type { TrialEvaluation } from "../src/trial-analysis.ts";
import { buildTrialCoverage, type TrialCoverageCell, type TrialEvidence } from "../src/trial-coverage.ts";
import type { TrialRegistration } from "../src/trial-registry.ts";
import {
  buildTrialReport,
  buildTrialReportFromCoverage,
  coverageSummaryFromCoverageReport,
} from "../src/trial-report.ts";

/**
 * Oracle (#19940): the report's coverage totals reconcile to S4's
 * coverage denominator when the real TrialCoverageReport is adapted,
 * and the adapted path produces the identical report to a hand-copied
 * summary with the same totals.
 */

const registration: TrialRegistration = {
  trialId: "workhorse-medium-2026-12",
  revision: 3,
  owner: "pm-stack",
  createdAt: "2026-12-04T19:00:00.000Z",
  preregistrationRef: "https://github.com/developing-today/code/issues/19940",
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
    seed: "d4-s5-wire-fixture",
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
    changeMarkerIds: ["cm-1"],
  },
};

const evaluation: TrialEvaluation = {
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
};

const attempts = { assignedAttempts: 200, excludedAttempts: 5, walledAttempts: 3 };

const cell = (overrides: Partial<TrialCoverageCell> = {}): TrialCoverageCell => ({
  pool: "workhorse",
  canonicalTier: "medium",
  provider: "opencode-go",
  door: "go-primary",
  model: "deepseek-v4.1-flash",
  nativeVariant: "deepseek-v4.1-flash",
  eligible: true,
  wallRate: null,
  changeMarkerIds: [],
  retired: false,
  suspectedDominated: false,
  variantChanged: false,
  ...overrides,
});

const evidence = (overrides: Partial<TrialEvidence> = {}): TrialEvidence => ({
  ...cell(),
  status: "measured",
  attempts: 10,
  outcomeLabels: 10,
  knownCostObservations: 10,
  unknownCostObservations: 0,
  lastEvidenceAt: "2026-12-01T00:00:00Z",
  ...overrides,
});

describe("trial-report coverage wiring (oracle: totals reconcile to the S4 denominator)", () => {
  const catalog = [cell({ model: "tested" }), cell({ model: "untested" }), cell({ model: "walled", wallRate: 1 })];
  const coverageReport = buildTrialCoverage(catalog, [evidence({ model: "tested" })]);

  test("adapter carries S4's denominator, tested count, and row total", () => {
    const summary = coverageSummaryFromCoverageReport(coverageReport);
    expect(summary.eligibleCells).toBe(coverageReport.eligibleDenominator);
    expect(summary.testedEligibleCells).toBe(coverageReport.testedEligibleCells);
    expect(summary.totalCells).toBe(coverageReport.cells.length);
    // Fixture ground truth: the 100%-walled cell is excluded from the denominator.
    expect(summary).toEqual({ eligibleCells: 2, testedEligibleCells: 1, totalCells: 3 });
  });

  test("report built from the coverage report reconciles to the same totals", () => {
    const report = buildTrialReportFromCoverage(registration, evaluation, attempts, coverageReport);
    expect(report.coverage.eligibleCells).toBe(2);
    expect(report.coverage.testedEligibleCells).toBe(1);
    expect(report.coverage.totalCells).toBe(3);
    expect(report.coverage.testedFraction).toBeCloseTo(0.5);
  });

  test("adapted path and hand-copied summary produce identical reports", () => {
    const viaAdapter = buildTrialReportFromCoverage(registration, evaluation, attempts, coverageReport);
    const viaSummary = buildTrialReport(registration, evaluation, {
      coverage: coverageSummaryFromCoverageReport(coverageReport),
      attempts,
    });
    expect(viaAdapter).toEqual(viaSummary);
  });
});
