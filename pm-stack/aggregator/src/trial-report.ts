import type { TrialEvaluation } from "./trial-analysis.ts";
import type { TrialCoverageReport } from "./trial-coverage.ts";
import type { TrialRegistration } from "./trial-registry.ts";

/**
 * D4-S5 (#19793): reviewable trial and coverage report.
 *
 * Builds the human-reviewable report for one trial revision from the
 * validated D4-S3 analysis oracle (trial-analysis.ts) and the D4-S4
 * coverage denominator. The coverage totals arrive as a structural
 * input (the same totals S4's TrialCoverageReport carries) so this
 * module neither computes coverage nor depends on the coverage
 * builder. Reports recommend; they never write route configuration,
 * never promote a provider/model, and never authorize a replacement —
 * adoption is a reviewer action named by a passed report, and the
 * rollback mapping always retains the prior control mapping.
 *
 * Fail-closed: any total that does not reconcile to the assigned
 * cohort throws TrialReportError instead of publishing a report whose
 * numbers disagree with the oracle.
 */

/**
 * Coverage denominator, structurally matching the totals of S4's
 * TrialCoverageReport (eligibleDenominator / testedEligibleCells /
 * cells.length). Consumed as data; never recomputed here.
 */
export interface TrialCoverageSummary {
  /** Eligible coverage cells (the denominator for outcome coverage). */
  eligibleCells: number;
  /** Eligible cells with at least one trial outcome recorded. */
  testedEligibleCells: number;
  /** All coverage cells, eligible or not. */
  totalCells: number;
}

/** Attempt accounting for the assigned cohort, from the attempt facts. */
export interface TrialAttemptTotals {
  /** Attempts assigned across all arms; must equal the oracle's per-arm assigned roots. */
  assignedAttempts: number;
  /** Assigned attempts excluded before execution (ineligible, duplicate, superseded). */
  excludedAttempts: number;
  /** Assigned attempts that hit a wall (quota, provider, or policy) and never completed. */
  walledAttempts: number;
}

export interface TrialReportInput {
  /** D4-S4 coverage totals for the trial's pool/tier window. */
  coverage: TrialCoverageSummary;
  /** Attempt accounting for the assigned cohort. */
  attempts: TrialAttemptTotals;
}

/**
 * Adapter (#19940): derive the coverage summary from S4's real
 * TrialCoverageReport, so callers no longer hand-copy its totals.
 * The denominator is S4's eligibleDenominator; tested is its
 * testedEligibleCells; total is its row count.
 */
export function coverageSummaryFromCoverageReport(report: TrialCoverageReport): TrialCoverageSummary {
  return {
    eligibleCells: report.eligibleDenominator,
    testedEligibleCells: report.testedEligibleCells,
    totalCells: report.cells.length,
  };
}

/** Build a trial report directly from an S4 coverage report. */
export function buildTrialReportFromCoverage(
  registration: TrialRegistration,
  evaluation: TrialEvaluation,
  attempts: TrialAttemptTotals,
  coverageReport: TrialCoverageReport,
): TrialReport {
  return buildTrialReport(registration, evaluation, {
    coverage: coverageSummaryFromCoverageReport(coverageReport),
    attempts,
  });
}

export type TrialRecommendation = "adopt" | "retain_control" | "inconclusive" | "stopped";

export interface TrialReportArm {
  armId: string;
  role: "control" | "treatment";
  assignedRoots: number;
  outcomeCoverage: number;
  sufficient: boolean;
  costPerSuccessByBasisUsd: { recorded_paid: number | null; derived_aa: number | null };
}

export interface TrialReport {
  trialId: string;
  revision: number;
  /** Exact D1 overlay the trial ran against (registration provenance). */
  d1Overlay: string;
  evidenceVersions: {
    d3SchemaVersion: string;
    aaBatchVersion: string | null;
    changeMarkerIds: string[];
  };
  totals: {
    assignedAttempts: number;
    excludedAttempts: number;
    walledAttempts: number;
    completedAttempts: number;
    /** Cost bases present in the oracle, in oracle order. */
    costBases: Array<"recorded_paid" | "derived_aa">;
  };
  arms: TrialReportArm[];
  /** Outcome coverage against the coverage-cell denominator. */
  coverage: {
    eligibleCells: number;
    testedEligibleCells: number;
    totalCells: number;
    /** testedEligibleCells / eligibleCells; null when no cell is eligible. */
    testedFraction: number | null;
  };
  disposition: TrialEvaluation["disposition"];
  stopped: boolean;
  stopReasons: string[];
  recommendation: TrialRecommendation;
  /** The human action a reviewer may take; "none" unless the trial passed. */
  reviewerAction: string;
  rollback: {
    /** The control mapping retained on rollback, verbatim from the registration. */
    controlArmId: string;
    treatmentArmIds: string[];
    revertCriteria: string[];
  };
}

export class TrialReportError extends Error {
  constructor(
    readonly code: string,
    message: string,
  ) {
    super(message);
    this.name = "TrialReportError";
  }
}

function requireCount(value: number, field: string): void {
  if (!Number.isSafeInteger(value) || value < 0) {
    throw new TrialReportError("invalid_count", `${field} must be a non-negative safe integer, got ${value}`);
  }
}

/**
 * A trial passes only when the S3 oracle completed it with labelled
 * quality equivalence, every arm sufficient, and no stop. Anything
 * else — inconclusive, technical-only, insufficient evidence, or
 * stopped — can never carry an adopt recommendation (B7.7/B8.x).
 */
function isPassed(registration: TrialRegistration, evaluation: TrialEvaluation): boolean {
  return (
    evaluation.disposition === "complete" &&
    !evaluation.stopped &&
    evaluation.qualityMode === "labelled" &&
    evaluation.claims.qualityEquivalence &&
    evaluation.sufficiency.every((arm) => arm.sufficient) &&
    registration.arms.every((arm) => evaluation.treatmentArmIds.length > 0 || arm.role === "control")
  );
}

function recommendationFor(evaluation: TrialEvaluation, passed: boolean): TrialRecommendation {
  if (evaluation.stopped) return "stopped";
  if (passed) return "adopt";
  if (evaluation.disposition === "insufficient_evidence" || evaluation.disposition === "technical_only") {
    return "inconclusive";
  }
  return "retain_control";
}

/**
 * Build the reviewable report for one trial revision.
 *
 * Throws TrialReportError when the evaluation does not belong to the
 * registration, or when any supplied total contradicts the oracle —
 * a contradiction is a caller bug, not evidence, so it fails closed.
 */
export function buildTrialReport(
  registration: TrialRegistration,
  evaluation: TrialEvaluation,
  input: TrialReportInput,
): TrialReport {
  if (evaluation.trialId !== registration.trialId || evaluation.revision !== registration.revision) {
    throw new TrialReportError(
      "evaluation_trial_mismatch",
      `evaluation is for trial ${evaluation.trialId} revision ${evaluation.revision}, not ${registration.trialId} revision ${registration.revision}`,
    );
  }

  const { coverage, attempts } = input;
  requireCount(coverage.eligibleCells, "coverage.eligibleCells");
  requireCount(coverage.testedEligibleCells, "coverage.testedEligibleCells");
  requireCount(coverage.totalCells, "coverage.totalCells");
  requireCount(attempts.assignedAttempts, "attempts.assignedAttempts");
  requireCount(attempts.excludedAttempts, "attempts.excludedAttempts");
  requireCount(attempts.walledAttempts, "attempts.walledAttempts");
  if (coverage.testedEligibleCells > coverage.eligibleCells) {
    throw new TrialReportError(
      "coverage_denominator_mismatch",
      `tested eligible cells ${coverage.testedEligibleCells} exceed the eligible denominator ${coverage.eligibleCells}`,
    );
  }
  if (coverage.eligibleCells > coverage.totalCells) {
    throw new TrialReportError(
      "coverage_denominator_mismatch",
      `eligible cells ${coverage.eligibleCells} exceed total cells ${coverage.totalCells}`,
    );
  }

  // Reconciliation oracle: the cohort totals must agree with the
  // per-arm assigned roots the S3 evaluator already validated.
  const assignedFromOracle = evaluation.sufficiency.reduce((sum, arm) => sum + arm.assignedRoots, 0);
  if (attempts.assignedAttempts !== assignedFromOracle) {
    throw new TrialReportError(
      "assigned_attempts_mismatch",
      `assigned attempts ${attempts.assignedAttempts} do not reconcile to the oracle's per-arm assigned roots ${assignedFromOracle}`,
    );
  }
  if (attempts.excludedAttempts + attempts.walledAttempts > attempts.assignedAttempts) {
    throw new TrialReportError(
      "attempt_accounting_mismatch",
      `exclusions ${attempts.excludedAttempts} + walls ${attempts.walledAttempts} exceed assigned attempts ${attempts.assignedAttempts}`,
    );
  }

  const roleByArm = new Map(registration.arms.map((arm) => [arm.id, arm.role]));
  const costByArm = new Map(evaluation.cost.map((arm) => [arm.armId, arm.costPerSuccessByBasisUsd]));
  const arms: TrialReportArm[] = evaluation.sufficiency.map((arm) => ({
    armId: arm.armId,
    role: roleByArm.get(arm.armId) ?? "treatment",
    assignedRoots: arm.assignedRoots,
    outcomeCoverage: arm.outcomeCoverage,
    sufficient: arm.sufficient,
    costPerSuccessByBasisUsd: costByArm.get(arm.armId) ?? { recorded_paid: null, derived_aa: null },
  }));

  const costBases: Array<"recorded_paid" | "derived_aa"> = [];
  if (evaluation.cost.some((arm) => arm.costPerSuccessByBasisUsd.recorded_paid !== null))
    costBases.push("recorded_paid");
  if (evaluation.cost.some((arm) => arm.costPerSuccessByBasisUsd.derived_aa !== null)) costBases.push("derived_aa");

  const passed = isPassed(registration, evaluation);
  const recommendation = recommendationFor(evaluation, passed);
  const reviewerAction = passed
    ? `Reviewer may adopt treatment arm(s) ${evaluation.treatmentArmIds.join(", ")} for trial ${evaluation.trialId} revision ${evaluation.revision} against D1 overlay ${registration.provenance.d1ConfigHash}; on any revert criterion, restore the control mapping (arm ${evaluation.controlArmId}) and retain this report and the trial evidence.`
    : "none";

  return {
    trialId: evaluation.trialId,
    revision: evaluation.revision,
    d1Overlay: registration.provenance.d1ConfigHash,
    evidenceVersions: {
      d3SchemaVersion: registration.provenance.d3SchemaVersion,
      aaBatchVersion: registration.provenance.aaBatchVersion ?? null,
      changeMarkerIds: [...registration.provenance.changeMarkerIds],
    },
    totals: {
      assignedAttempts: attempts.assignedAttempts,
      excludedAttempts: attempts.excludedAttempts,
      walledAttempts: attempts.walledAttempts,
      completedAttempts: attempts.assignedAttempts - attempts.excludedAttempts - attempts.walledAttempts,
      costBases,
    },
    arms,
    coverage: {
      eligibleCells: coverage.eligibleCells,
      testedEligibleCells: coverage.testedEligibleCells,
      totalCells: coverage.totalCells,
      testedFraction: coverage.eligibleCells === 0 ? null : coverage.testedEligibleCells / coverage.eligibleCells,
    },
    disposition: evaluation.disposition,
    stopped: evaluation.stopped,
    stopReasons: [...evaluation.stopReasons],
    recommendation,
    reviewerAction,
    rollback: {
      controlArmId: evaluation.controlArmId,
      treatmentArmIds: [...evaluation.treatmentArmIds],
      revertCriteria: [...registration.safety.revertCriteria],
    },
  };
}
