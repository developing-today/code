import type { TrialAttemptFactProjection } from "./trial-attempt-facts.ts";
import type { TrialRegistration } from "./trial-registry.ts";

/**
 * D4-S3 (#19792): pre-registered trial evaluator.
 *
 * Evaluates quality, cost-per-success, latency, sample sufficiency,
 * stopping, and terminal disposition from the S2 arm-attributed attempt
 * facts (trial-attempt-facts.ts) against the immutable S1 pre-registration
 * (trial-registry.ts). This module is descriptive only: it assigns no
 * traffic, alters no routing, promotes no configuration, and never
 * authorizes a replacement. It fails closed — incomplete evidence yields
 * an unresolved or technical-only result, never a quality claim.
 *
 * Quality meaning and labels are owned by D6. Until D6 labels cover a
 * population, the result is `technical-only`: no quality equivalence, no
 * dominance, and no replacement claim may be derived from it.
 */

/** D4 default non-inferiority margin cap (5 points). */
export const DEFAULT_QUALITY_MARGIN_CAP = 0.05;
/** Cap for critical/sensitive classes (at most 2 points). */
export const SENSITIVE_QUALITY_MARGIN_CAP = 0.02;

/**
 * D3 sample floors for latency percentiles: a percentile is only as real
 * as the tail mass behind it. Below the floor the percentile stays
 * unresolved instead of being reported from a handful of samples.
 */
export const LATENCY_SAMPLE_FLOORS = { p90: 100, p999: 1000 } as const;

/** Two-sided 95% normal quantile for Wilson / Newcombe intervals. */
const Z_95 = 1.959963984540054;

export type TrialQualityMode = "labelled" | "technical-only";

export type TrialQualityVerdict = "non_inferior" | "inferior" | "inconclusive" | "not_evaluable";

export type TrialDisposition =
  | "stop_treatment_retain_control"
  | "technical_only"
  | "insufficient_evidence"
  | "retain_control"
  | "complete";

export interface TrialQualityEvidence {
  /** D6-labelled roots per arm id. Missing/short coverage closes the quality path. */
  labelledRootsByArm: Record<string, number>;
  /** Labelled quality successes per arm id (D6 owns what success means). */
  qualitySuccessesByArm: Record<string, number>;
}

export interface TrialEvaluationInput {
  /** D6 quality labels; absent entirely means technical-only. */
  quality?: TrialQualityEvidence;
  /** Observed safety stop signals, matched against registration.safety.stopCriteria. */
  stopSignals?: string[];
}

export interface ArmQualityResult {
  armId: string;
  role: "control" | "treatment";
  labelledRoots: number;
  qualitySuccesses: number;
  /** Wilson 95% interval for the labelled quality rate; null when unlabelled. */
  rate: number | null;
  wilsonLower: number | null;
  wilsonUpper: number | null;
}

export interface TreatmentQualityComparison {
  treatmentArmId: string;
  controlArmId: string;
  /** Newcombe 95% interval for (treatment rate − control rate). */
  difference: number | null;
  differenceLower: number | null;
  differenceUpper: number | null;
  margin: number;
  verdict: TrialQualityVerdict;
}

export interface ArmCostResult {
  armId: string;
  successes: number;
  unknownCostAttempts: number;
  /** Cost per success per basis; null when the arm has no successes. */
  costPerSuccessByBasisUsd: { recorded_paid: number | null; derived_aa: number | null };
}

export interface ArmLatencyResult {
  armId: string;
  samples: number;
  p90Ms: number | null;
  p999Ms: number | null;
  p90Resolved: boolean;
  p999Resolved: boolean;
}

export interface ArmSufficiencyResult {
  armId: string;
  assignedRoots: number;
  requiredRootsPerArm: number;
  outcomeCoverage: number;
  requiredOutcomeCoverage: number;
  sufficient: boolean;
}

export interface TrialEvaluation {
  trialId: string;
  revision: number;
  /** The control mapping is preserved verbatim from the registration. */
  controlArmId: string;
  treatmentArmIds: string[];
  qualityMode: TrialQualityMode;
  quality: ArmQualityResult[];
  comparisons: TreatmentQualityComparison[];
  cost: ArmCostResult[];
  /** Arm ids whose cost-win claim is blocked by unknown cost. */
  costWinBlockedArmIds: string[];
  costWinTreatmentArmIds: string[];
  latency: ArmLatencyResult[];
  sufficiency: ArmSufficiencyResult[];
  stopped: boolean;
  stopReasons: string[];
  disposition: TrialDisposition;
  claims: {
    qualityEquivalence: boolean;
    qualityDominance: boolean;
    costWin: boolean;
    /** This evaluator never authorizes a replacement, by design. */
    replacementAuthorized: false;
  };
}

export class TrialAnalysisError extends Error {
  constructor(
    readonly code: string,
    message: string,
  ) {
    super(message);
    this.name = "TrialAnalysisError";
  }
}

function wilson(successes: number, n: number): { rate: number; lower: number; upper: number } {
  const rate = successes / n;
  const z2 = Z_95 * Z_95;
  const denominator = 1 + z2 / n;
  const centre = (rate + z2 / (2 * n)) / denominator;
  const half = (Z_95 * Math.sqrt((rate * (1 - rate)) / n + z2 / (4 * n * n))) / denominator;
  return { rate, lower: Math.max(0, centre - half), upper: Math.min(1, centre + half) };
}

function percentile(sorted: number[], q: number): number {
  // Nearest-rank: the smallest sample at or above the q quantile.
  const rank = Math.max(1, Math.ceil(q * sorted.length));
  return sorted[rank - 1]!;
}

function isSensitive(registration: TrialRegistration): boolean {
  const text =
    `${registration.population.permissionClass} ${registration.population.taskClasses.join(" ")}`.toLowerCase();
  return text.includes("critical") || text.includes("sensitive");
}

/**
 * Evaluate one trial revision. Throws TrialAnalysisError when the inputs
 * contradict the pre-registration (wrong trial/revision, a margin above
 * the D4 cap, or label counts that exceed the arm denominators) — a
 * contradiction is a caller bug, not evidence, so it fails closed.
 */
export function evaluateTrial(
  registration: TrialRegistration,
  projection: TrialAttemptFactProjection,
  input: TrialEvaluationInput = {},
): TrialEvaluation {
  if (projection.trialId !== registration.trialId || projection.revision !== registration.revision) {
    throw new TrialAnalysisError(
      "projection_trial_mismatch",
      `projection is for trial ${projection.trialId} revision ${projection.revision}, not ${registration.trialId} revision ${registration.revision}`,
    );
  }
  const control = registration.arms.find((arm) => arm.role === "control");
  if (!control) throw new TrialAnalysisError("control_missing", "registration has no control arm");
  const treatments = registration.arms.filter((arm) => arm.role === "treatment");

  const margin = registration.hypothesis.qualityMargin;
  const marginCap = isSensitive(registration) ? SENSITIVE_QUALITY_MARGIN_CAP : DEFAULT_QUALITY_MARGIN_CAP;
  if (margin > marginCap) {
    throw new TrialAnalysisError(
      "margin_above_cap",
      `pre-registered quality margin ${margin} exceeds the D4 cap ${marginCap} for this population`,
    );
  }

  const summaryByArm = new Map(projection.byArm.map((summary) => [summary.armId, summary]));
  for (const arm of registration.arms) {
    if (!summaryByArm.has(arm.id)) {
      throw new TrialAnalysisError("projection_arm_missing", `projection carries no facts summary for arm ${arm.id}`);
    }
  }

  // --- Sample sufficiency -------------------------------------------------
  const sufficiency: ArmSufficiencyResult[] = registration.arms.map((arm) => {
    const summary = summaryByArm.get(arm.id)!;
    const outcomeCoverage = summary.assignedRoots === 0 ? 0 : summary.attemptedRoots / summary.assignedRoots;
    return {
      armId: arm.id,
      assignedRoots: summary.assignedRoots,
      requiredRootsPerArm: registration.analysis.sampleSizePerArm,
      outcomeCoverage,
      requiredOutcomeCoverage: registration.analysis.minOutcomeCoverage,
      sufficient:
        summary.assignedRoots >= registration.analysis.sampleSizePerArm &&
        outcomeCoverage >= registration.analysis.minOutcomeCoverage,
    };
  });
  const allSufficient = sufficiency.every((entry) => entry.sufficient);

  // --- Quality (D6 labels gate every quality claim) -----------------------
  const qualityInput = input.quality;
  const quality: ArmQualityResult[] = registration.arms.map((arm) => {
    const summary = summaryByArm.get(arm.id)!;
    const labelled = qualityInput?.labelledRootsByArm[arm.id] ?? 0;
    const successes = qualityInput?.qualitySuccessesByArm[arm.id] ?? 0;
    if (labelled < 0 || successes < 0 || successes > labelled || labelled > summary.assignedRoots) {
      throw new TrialAnalysisError(
        "quality_evidence_conflict",
        `D6 label counts for arm ${arm.id} contradict the arm denominator (${successes}/${labelled} over ${summary.assignedRoots} assigned roots)`,
      );
    }
    if (!qualityInput || labelled === 0) {
      return {
        armId: arm.id,
        role: arm.role,
        labelledRoots: labelled,
        qualitySuccesses: successes,
        rate: null,
        wilsonLower: null,
        wilsonUpper: null,
      };
    }
    const interval = wilson(successes, labelled);
    return {
      armId: arm.id,
      role: arm.role,
      labelledRoots: labelled,
      qualitySuccesses: successes,
      rate: interval.rate,
      wilsonLower: interval.lower,
      wilsonUpper: interval.upper,
    };
  });
  // Label coverage must reach the pre-registered outcome-coverage floor on
  // every arm before any quality claim is evaluable.
  const labelsCover = registration.arms.every((arm) => {
    const summary = summaryByArm.get(arm.id)!;
    const labelled = qualityInput?.labelledRootsByArm[arm.id] ?? 0;
    return summary.assignedRoots > 0 && labelled / summary.assignedRoots >= registration.analysis.minOutcomeCoverage;
  });
  const qualityMode: TrialQualityMode = qualityInput && labelsCover ? "labelled" : "technical-only";

  const qualityByArm = new Map(quality.map((entry) => [entry.armId, entry]));
  const comparisons: TreatmentQualityComparison[] = treatments.map((treatment) => {
    const base: TreatmentQualityComparison = {
      treatmentArmId: treatment.id,
      controlArmId: control.id,
      difference: null,
      differenceLower: null,
      differenceUpper: null,
      margin,
      verdict: "not_evaluable",
    };
    if (qualityMode !== "labelled" || !allSufficient) return base;
    const t = qualityByArm.get(treatment.id)!;
    const c = qualityByArm.get(control.id)!;
    if (
      t.rate === null ||
      c.rate === null ||
      t.wilsonLower === null ||
      t.wilsonUpper === null ||
      c.wilsonLower === null ||
      c.wilsonUpper === null
    )
      return base;
    // Newcombe (method 10) interval for the difference of two proportions.
    const difference = t.rate - c.rate;
    const lower = difference - Math.sqrt((t.rate - t.wilsonLower) ** 2 + (c.wilsonUpper - c.rate) ** 2);
    const upper = difference + Math.sqrt((t.wilsonUpper - t.rate) ** 2 + (c.rate - c.wilsonLower) ** 2);
    const verdict: TrialQualityVerdict =
      lower >= -margin ? "non_inferior" : upper < -margin ? "inferior" : "inconclusive";
    return { ...base, difference, differenceLower: lower, differenceUpper: upper, verdict };
  });

  // --- Cost per success -----------------------------------------------------
  const cost: ArmCostResult[] = registration.arms.map((arm) => {
    const summary = summaryByArm.get(arm.id)!;
    const perSuccess = (basis: "recorded_paid" | "derived_aa") =>
      summary.successes === 0 ? null : summary.costByBasisUsd[basis] / summary.successes;
    return {
      armId: arm.id,
      successes: summary.successes,
      unknownCostAttempts: summary.unknownCostAttempts,
      costPerSuccessByBasisUsd: { recorded_paid: perSuccess("recorded_paid"), derived_aa: perSuccess("derived_aa") },
    };
  });
  const costByArm = new Map(cost.map((entry) => [entry.armId, entry]));
  const costWinBlockedArmIds = cost.filter((entry) => entry.unknownCostAttempts > 0).map((entry) => entry.armId);
  const requiredRelativeImprovement =
    registration.hypothesis.minCostPerSuccessChange >= 0 && registration.hypothesis.minCostPerSuccessChange < 1
      ? registration.hypothesis.minCostPerSuccessChange
      : 0;
  const costWinTreatmentArmIds = treatments
    .filter((treatment) => {
      if (costWinBlockedArmIds.includes(treatment.id) || costWinBlockedArmIds.includes(control.id)) return false;
      const t = costByArm.get(treatment.id)!;
      const c = costByArm.get(control.id)!;
      return (["recorded_paid", "derived_aa"] as const).some((basis) => {
        const tv = t.costPerSuccessByBasisUsd[basis];
        const cv = c.costPerSuccessByBasisUsd[basis];
        return tv !== null && cv !== null && cv > 0 && tv <= cv * (1 - requiredRelativeImprovement) && tv < cv;
      });
    })
    .map((treatment) => treatment.id);

  // --- Latency ---------------------------------------------------------------
  const latency: ArmLatencyResult[] = registration.arms.map((arm) => {
    const samples = projection.facts
      .filter((fact) => fact.armId === arm.id && fact.usage.latencyMs !== undefined)
      .map((fact) => fact.usage.latencyMs!)
      .sort((a, b) => a - b);
    const p90Resolved = samples.length >= LATENCY_SAMPLE_FLOORS.p90;
    const p999Resolved = samples.length >= LATENCY_SAMPLE_FLOORS.p999;
    return {
      armId: arm.id,
      samples: samples.length,
      p90Ms: p90Resolved ? percentile(samples, 0.9) : null,
      p999Ms: p999Resolved ? percentile(samples, 0.999) : null,
      p90Resolved,
      p999Resolved,
    };
  });

  // --- Stopping ----------------------------------------------------------------
  const stopReasons: string[] = [];
  const observedSpendUsd = projection.byArm.reduce(
    (total, summary) => total + summary.costByBasisUsd.recorded_paid + summary.costByBasisUsd.derived_aa,
    0,
  );
  if (observedSpendUsd > registration.safety.maxSpendUsd) {
    stopReasons.push(
      `observed spend ${observedSpendUsd.toFixed(4)} USD exceeds the pre-registered maxSpendUsd ${registration.safety.maxSpendUsd}`,
    );
  }
  for (const treatment of treatments) {
    const summary = summaryByArm.get(treatment.id)!;
    if (summary.assignedRoots > registration.safety.maxTreatmentAssignments) {
      stopReasons.push(
        `treatment arm ${treatment.id} has ${summary.assignedRoots} assigned roots, above maxTreatmentAssignments ${registration.safety.maxTreatmentAssignments}`,
      );
    }
  }
  for (const signal of input.stopSignals ?? []) {
    if (registration.safety.stopCriteria.includes(signal)) {
      stopReasons.push(`pre-registered stop criterion observed: ${signal}`);
    }
  }
  const stopped = stopReasons.length > 0;

  // --- Disposition ---------------------------------------------------------------
  const anyInferior = comparisons.some((comparison) => comparison.verdict === "inferior");
  const allNonInferior =
    comparisons.length > 0 && comparisons.every((comparison) => comparison.verdict === "non_inferior");
  let disposition: TrialDisposition;
  if (stopped) disposition = "stop_treatment_retain_control";
  else if (qualityMode === "technical-only") disposition = "technical_only";
  else if (!allSufficient) disposition = "insufficient_evidence";
  else if (anyInferior) disposition = "retain_control";
  else disposition = "complete";

  return {
    trialId: registration.trialId,
    revision: registration.revision,
    controlArmId: control.id,
    treatmentArmIds: treatments.map((treatment) => treatment.id),
    qualityMode,
    quality,
    comparisons,
    cost,
    costWinBlockedArmIds,
    costWinTreatmentArmIds,
    latency,
    sufficiency,
    stopped,
    stopReasons,
    disposition,
    claims: {
      qualityEquivalence: qualityMode === "labelled" && allSufficient && allNonInferior,
      qualityDominance: false,
      costWin: costWinTreatmentArmIds.length > 0,
      replacementAuthorized: false,
    },
  };
}
