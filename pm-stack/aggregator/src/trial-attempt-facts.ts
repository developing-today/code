import type { TrialAssignment } from "./trial-assignment.ts";
import type { TrialArm, TrialRegistration } from "./trial-registry.ts";

/**
 * D4-S2 (#19791): arm-attributed trial attempt facts.
 *
 * Projects raw attempt observations onto the immutable S1 trial/revision/
 * root-arm identity (trial-registry.ts + trial-assignment.ts). This module
 * records and projects facts only: it calculates no dominance, promotes no
 * route, and never mutates its inputs or any route configuration.
 */

export type TrialAttemptKind = "initial" | "retry" | "fallback";

export type TrialAttemptOutcome = "success" | "model_failure" | "wall_skip" | "infra_failure";

/**
 * Cost basis is part of a fact's identity. A recorded paid cost and a
 * derived-AA estimate are different measurements; they are totalled
 * separately and are never combined into one number.
 */
export type TrialCostBasis = "recorded_paid" | "derived_aa" | "unknown";

export interface TrialAttemptCost {
  basis: TrialCostBasis;
  /** Required for recorded_paid / derived_aa; must be absent for unknown. */
  amountUsd?: number;
}

export interface TrialAttemptUsage {
  requests: number;
  inputTokens: number;
  outputTokens: number;
  latencyMs?: number;
}

export interface TrialAttemptObservation {
  attemptId: string;
  assignmentId: string;
  sessionId: string;
  kind: TrialAttemptKind;
  /** Required for retry/fallback: the attempt this one follows from. */
  retryOfAttemptId?: string;
  startedAt: string;
  finishedAt?: string;
  outcome: TrialAttemptOutcome;
  usage: TrialAttemptUsage;
  cost: TrialAttemptCost;
}

export interface TrialAttemptFact {
  attemptId: string;
  trialId: string;
  revision: number;
  rootTaskId: string;
  assignmentId: string;
  sessionId: string;
  armId: string;
  armRole: TrialArm["role"];
  provider: string;
  door: string;
  model: string;
  nativeVariant: string;
  d1RungId: string;
  kind: TrialAttemptKind;
  /** The first attempt of this assignment's chain; retries resolve to it. */
  originalAttemptId: string;
  retryOfAttemptId?: string;
  startedAt: string;
  finishedAt?: string;
  outcome: TrialAttemptOutcome;
  /** A wall skip is a provider wall, never a model failure. */
  isModelFailure: boolean;
  usage: TrialAttemptUsage;
  cost: TrialAttemptCost;
}

export interface TrialArmFactSummary {
  armId: string;
  /** Assigned denominator: distinct root assignments attributed to this arm. */
  assignedRoots: number;
  attemptedRoots: number;
  unattemptedAssignmentIds: string[];
  attempts: number;
  successes: number;
  modelFailures: number;
  wallSkips: number;
  infraFailures: number;
  retries: number;
  fallbacks: number;
  requests: number;
  inputTokens: number;
  outputTokens: number;
  /** Totals stay separated by basis; there is deliberately no combined total. */
  costByBasisUsd: { recorded_paid: number; derived_aa: number };
  unknownCostAttempts: number;
}

export interface TrialAttemptFactProjection {
  trialId: string;
  revision: number;
  facts: TrialAttemptFact[];
  byArm: TrialArmFactSummary[];
  /** Every assigned root across arms — the denominator no attempt may leave. */
  assignedRoots: number;
  attempts: number;
}

export class TrialAttemptFactError extends Error {
  constructor(
    readonly code: string,
    message: string,
  ) {
    super(message);
    this.name = "TrialAttemptFactError";
  }
}

const requireText = (value: string, name: string) => {
  if (typeof value !== "string" || value.trim() === "")
    throw new TrialAttemptFactError("invalid_attempt", `${name} must be non-empty`);
};

const requireNonNegative = (value: number, name: string) => {
  if (!Number.isFinite(value) || value < 0)
    throw new TrialAttemptFactError("invalid_attempt", `${name} must be finite and non-negative`);
};

function validateCost(attempt: TrialAttemptObservation): void {
  if (attempt.cost.basis === "unknown") {
    if (attempt.cost.amountUsd !== undefined) {
      throw new TrialAttemptFactError(
        "cost_basis_conflict",
        `attempt ${attempt.attemptId} declares unknown cost but carries an amount`,
      );
    }
    return;
  }
  if (attempt.cost.amountUsd === undefined) {
    throw new TrialAttemptFactError(
      "cost_basis_conflict",
      `attempt ${attempt.attemptId} declares ${attempt.cost.basis} cost without an amount`,
    );
  }
  requireNonNegative(attempt.cost.amountUsd, `attempt ${attempt.attemptId} cost.amountUsd`);
}

function validateUsage(attempt: TrialAttemptObservation): void {
  requireNonNegative(attempt.usage.requests, `attempt ${attempt.attemptId} usage.requests`);
  requireNonNegative(attempt.usage.inputTokens, `attempt ${attempt.attemptId} usage.inputTokens`);
  requireNonNegative(attempt.usage.outputTokens, `attempt ${attempt.attemptId} usage.outputTokens`);
  if (attempt.usage.latencyMs !== undefined)
    requireNonNegative(attempt.usage.latencyMs, `attempt ${attempt.attemptId} usage.latencyMs`);
}

/**
 * Project observations into attributed facts plus the per-arm denominator
 * summary. Assignments are the S1 root assignments (child-inherited rows
 * share the root assignmentId and are de-duplicated). Every assignment the
 * caller passes stays in its arm's denominator, attempted or not.
 */
export function projectTrialAttemptFacts(
  registration: TrialRegistration,
  assignments: TrialAssignment[],
  observations: TrialAttemptObservation[],
): TrialAttemptFactProjection {
  const armsById = new Map(registration.arms.map((arm) => [arm.id, arm]));
  const assignmentById = new Map<string, TrialAssignment>();
  for (const assignment of assignments) {
    if (assignment.trialId !== registration.trialId || assignment.revision !== registration.revision) {
      throw new TrialAttemptFactError(
        "assignment_trial_mismatch",
        `assignment ${assignment.assignmentId} does not belong to trial ${registration.trialId} revision ${registration.revision}`,
      );
    }
    if (!armsById.has(assignment.armId)) {
      throw new TrialAttemptFactError(
        "assignment_arm_unknown",
        `assignment ${assignment.assignmentId} refers to unregistered arm ${assignment.armId}`,
      );
    }
    const existing = assignmentById.get(assignment.assignmentId);
    if (existing && (existing.rootTaskId !== assignment.rootTaskId || existing.armId !== assignment.armId)) {
      throw new TrialAttemptFactError(
        "assignment_conflict",
        `assignment ${assignment.assignmentId} is recorded with conflicting root task or arm`,
      );
    }
    if (!existing) assignmentById.set(assignment.assignmentId, assignment);
  }

  const observationById = new Map<string, TrialAttemptObservation>();
  for (const observation of observations) {
    requireText(observation.attemptId, "attemptId");
    if (observationById.has(observation.attemptId)) {
      throw new TrialAttemptFactError("duplicate_attempt", `attempt ${observation.attemptId} is recorded twice`);
    }
    observationById.set(observation.attemptId, observation);
  }

  const facts: TrialAttemptFact[] = [];
  for (const observation of observations) {
    const assignment = assignmentById.get(observation.assignmentId);
    if (!assignment) {
      throw new TrialAttemptFactError(
        "unknown_assignment",
        `attempt ${observation.attemptId} refers to unassigned id ${observation.assignmentId}`,
      );
    }
    // Attempts may run in child sessions that inherited the root assignment
    // (S1 root_inheritance), so a session id is recorded as given and is not
    // required to equal the root assignment's session.
    requireText(observation.sessionId, "sessionId");
    if (!Number.isFinite(Date.parse(observation.startedAt))) {
      throw new TrialAttemptFactError(
        "invalid_attempt",
        `attempt ${observation.attemptId} startedAt must be a timestamp`,
      );
    }
    validateUsage(observation);
    validateCost(observation);

    let originalAttemptId = observation.attemptId;
    if (observation.kind === "initial") {
      if (observation.retryOfAttemptId !== undefined) {
        throw new TrialAttemptFactError(
          "retry_link_broken",
          `initial attempt ${observation.attemptId} must not carry retryOfAttemptId`,
        );
      }
    } else {
      if (!observation.retryOfAttemptId) {
        throw new TrialAttemptFactError(
          "retry_link_broken",
          `${observation.kind} attempt ${observation.attemptId} must name retryOfAttemptId`,
        );
      }
      const parent = observationById.get(observation.retryOfAttemptId);
      if (!parent) {
        throw new TrialAttemptFactError(
          "retry_link_broken",
          `attempt ${observation.attemptId} retries unknown attempt ${observation.retryOfAttemptId}`,
        );
      }
      if (parent.assignmentId !== observation.assignmentId) {
        throw new TrialAttemptFactError(
          "retry_link_broken",
          `attempt ${observation.attemptId} retries an attempt from a different assignment; retries stay on the original arm`,
        );
      }
      // Resolve the chain root iteratively so a retry of a retry still
      // attributes to the original attempt (and therefore the original arm).
      const seen = new Set<string>([observation.attemptId]);
      let cursor = parent;
      while (cursor.kind !== "initial") {
        if (!cursor.retryOfAttemptId || seen.has(cursor.attemptId)) {
          throw new TrialAttemptFactError(
            "retry_link_broken",
            `attempt ${observation.attemptId} retry chain does not terminate at an initial attempt`,
          );
        }
        seen.add(cursor.attemptId);
        const next = observationById.get(cursor.retryOfAttemptId);
        if (!next) {
          throw new TrialAttemptFactError(
            "retry_link_broken",
            `attempt ${observation.attemptId} retry chain references an unknown attempt`,
          );
        }
        cursor = next;
      }
      originalAttemptId = cursor.attemptId;
    }

    const arm = armsById.get(assignment.armId)!;
    facts.push({
      attemptId: observation.attemptId,
      trialId: registration.trialId,
      revision: registration.revision,
      rootTaskId: assignment.rootTaskId,
      assignmentId: assignment.assignmentId,
      sessionId: observation.sessionId,
      armId: arm.id,
      armRole: arm.role,
      provider: arm.provider,
      door: arm.door,
      model: arm.model,
      nativeVariant: arm.nativeVariant,
      d1RungId: arm.d1RungId,
      kind: observation.kind,
      originalAttemptId,
      ...(observation.retryOfAttemptId ? { retryOfAttemptId: observation.retryOfAttemptId } : {}),
      startedAt: observation.startedAt,
      ...(observation.finishedAt ? { finishedAt: observation.finishedAt } : {}),
      outcome: observation.outcome,
      isModelFailure: observation.outcome === "model_failure",
      usage: { ...observation.usage },
      cost: { ...observation.cost },
    });
  }

  facts.sort(
    (left, right) => left.startedAt.localeCompare(right.startedAt) || left.attemptId.localeCompare(right.attemptId),
  );

  const byArm: TrialArmFactSummary[] = registration.arms.map((arm) => {
    const armAssignments = [...assignmentById.values()].filter((assignment) => assignment.armId === arm.id);
    const armFacts = facts.filter((fact) => fact.armId === arm.id);
    const attempted = new Set(armFacts.map((fact) => fact.assignmentId));
    const summary: TrialArmFactSummary = {
      armId: arm.id,
      assignedRoots: armAssignments.length,
      attemptedRoots: attempted.size,
      unattemptedAssignmentIds: armAssignments
        .map((assignment) => assignment.assignmentId)
        .filter((assignmentId) => !attempted.has(assignmentId))
        .sort(),
      attempts: armFacts.length,
      successes: 0,
      modelFailures: 0,
      wallSkips: 0,
      infraFailures: 0,
      retries: 0,
      fallbacks: 0,
      requests: 0,
      inputTokens: 0,
      outputTokens: 0,
      costByBasisUsd: { recorded_paid: 0, derived_aa: 0 },
      unknownCostAttempts: 0,
    };
    for (const fact of armFacts) {
      if (fact.outcome === "success") summary.successes += 1;
      if (fact.outcome === "model_failure") summary.modelFailures += 1;
      if (fact.outcome === "wall_skip") summary.wallSkips += 1;
      if (fact.outcome === "infra_failure") summary.infraFailures += 1;
      if (fact.kind === "retry") summary.retries += 1;
      if (fact.kind === "fallback") summary.fallbacks += 1;
      summary.requests += fact.usage.requests;
      summary.inputTokens += fact.usage.inputTokens;
      summary.outputTokens += fact.usage.outputTokens;
      if (fact.cost.basis === "unknown") summary.unknownCostAttempts += 1;
      else summary.costByBasisUsd[fact.cost.basis] += fact.cost.amountUsd!;
    }
    return summary;
  });

  return {
    trialId: registration.trialId,
    revision: registration.revision,
    facts,
    byArm,
    assignedRoots: assignmentById.size,
    attempts: facts.length,
  };
}

/**
 * Total cost for exactly one basis. Asking for a combined total across
 * bases is a category error — derived-AA estimates and recorded paid cost
 * are never combined as if measured alike — so it fails closed.
 */
export function totalCostUsd(summary: TrialArmFactSummary, basis: TrialCostBasis | "combined"): number {
  if (basis === "combined") {
    throw new TrialAttemptFactError(
      "cost_basis_mixed",
      "recorded paid cost and derived-AA estimates are never combined; total each basis separately",
    );
  }
  if (basis === "unknown") {
    throw new TrialAttemptFactError(
      "cost_basis_conflict",
      "unknown cost has no total; count unknownCostAttempts instead",
    );
  }
  return summary.costByBasisUsd[basis];
}
