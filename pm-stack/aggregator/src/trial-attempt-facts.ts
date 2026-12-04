import type { TrialAssignment } from "./trial-assignment.ts";
import type { TrialArm, TrialRegistration } from "./trial-registry.ts";

export interface D3AttemptFact {
  attemptId: number;
  sessionId: string | null;
  timeStartedMs: number;
  pool: string;
  tier: "low" | "medium" | "high" | "unmapped";
  provider: string;
  door: string;
  modelId: string;
  variantKey: string | null;
  nativeVariant: string | null;
  outcome: "success" | "failure" | "timeout" | "interrupted" | null;
  quotaWall: boolean;
  errorTag: string | null;
  errorCode: string | null;
  errorStatus: number | null;
  retryable: boolean | null;
  failedOverTo: string | null;
  continuationOf: number | null;
  continuationIndex: number | null;
  tokens: {
    input: number | null;
    output: number | null;
    reasoning: number | null;
    cacheRead: number | null;
    cacheWrite: number | null;
    estimated: boolean;
  };
  cost: {
    recordedUsd: number | null;
    listUsd: number | null;
    paidUsd: number | null;
    basis: "recorded" | "subscription-zero" | "derived-aa" | "unknown";
    priceVersion: string | null;
  };
  quota: {
    beforePct: number | null;
    afterPct: number | null;
    deltaPct: number | null;
    source: "snapshot-window-join" | "exact" | "unknown";
  };
  changeMarkerIds: string[];
}

export interface AttributedAttempt {
  attempt: D3AttemptFact;
  assignmentId: string;
  trialId: string;
  revision: number;
  armId: string;
  stratum: TrialAssignment["stratum"];
  registeredArm: TrialArm;
}

export interface AssignedTrialAttempts {
  assignment: TrialAssignment;
  arm: TrialArm;
  attempts: AttributedAttempt[];
  wallSkips: number;
  conditionalResponseAttempts: number;
  successfulResponses: number;
}

export interface TrialAttemptFacts {
  assignments: AssignedTrialAttempts[];
  unattributedAttempts: D3AttemptFact[];
  totals: {
    assignedRoots: number;
    attributedAttempts: number;
    unattributedAttempts: number;
    wallSkips: number;
    conditionalResponseAttempts: number;
    successfulResponses: number;
  };
}

const registrationKey = (trialId: string, revision: number) => `${trialId}\u0000${revision}`;

function sameAssignment(left: TrialAssignment, right: TrialAssignment): boolean {
  return (
    left.assignmentId === right.assignmentId &&
    left.trialId === right.trialId &&
    left.revision === right.revision &&
    left.rootTaskId === right.rootTaskId &&
    left.armId === right.armId &&
    left.stratum.taskClass === right.stratum.taskClass &&
    left.stratum.contextBucket === right.stratum.contextBucket &&
    left.stratum.timeWindow === right.stratum.timeWindow &&
    left.stratum.cacheState === right.stratum.cacheState
  );
}

function assertAssignmentShape(
  assignments: TrialAssignment[],
  registrations: TrialRegistration[],
): AssignedTrialAttempts[] {
  const registrationByKey = new Map(registrations.map((registration) => [
    registrationKey(registration.trialId, registration.revision),
    registration,
  ]));
  if (registrationByKey.size !== registrations.length) {
    throw new Error("trial registrations must be unique by trial ID and revision");
  }

  const roots = new Map<string, AssignedTrialAttempts>();
  for (const assignment of assignments) {
    if (assignment.decisionSource !== "permuted_block") continue;
    if (roots.has(assignment.assignmentId)) {
      throw new Error(`duplicate root assignment ${assignment.assignmentId}`);
    }
    const registration = registrationByKey.get(registrationKey(assignment.trialId, assignment.revision));
    if (!registration) {
      throw new Error(`missing registration ${assignment.trialId} revision ${assignment.revision}`);
    }
    const arm = registration.arms.find((candidate) => candidate.id === assignment.armId);
    if (!arm) {
      throw new Error(`assignment ${assignment.assignmentId} refers to unregistered arm ${assignment.armId}`);
    }
    roots.set(assignment.assignmentId, {
      assignment,
      arm,
      attempts: [],
      wallSkips: 0,
      conditionalResponseAttempts: 0,
      successfulResponses: 0,
    });
  }

  const sessionToRoot = new Map<string, AssignedTrialAttempts>();
  for (const assignment of assignments) {
    const root = roots.get(assignment.assignmentId);
    if (!root || !sameAssignment(root.assignment, assignment)) {
      throw new Error(`assignment ${assignment.assignmentId} has no matching root assignment`);
    }
    if (sessionToRoot.has(assignment.sessionId)) {
      throw new Error(`session ${assignment.sessionId} has more than one trial assignment`);
    }
    sessionToRoot.set(assignment.sessionId, root);
  }
  return [...roots.values()];
}

/**
 * Join the append-only D3 attempt export to D4's append-only assignment events.
 * The denominator is unique root assignments, not response attempts: a root
 * with no captured attempt remains in `assignments` with an empty attempt list.
 * Attempts with no known assignment remain visible in `unattributedAttempts`.
 */
export function projectTrialAttemptFacts(input: {
  assignments: TrialAssignment[];
  registrations: TrialRegistration[];
  attempts: D3AttemptFact[];
}): TrialAttemptFacts {
  const assignments = assertAssignmentShape(input.assignments, input.registrations);
  const byAssignmentId = new Map(assignments.map((entry) => [entry.assignment.assignmentId, entry]));
  const sessionToAssignment = new Map<string, AssignedTrialAttempts>();
  for (const assignment of input.assignments) {
    sessionToAssignment.set(assignment.sessionId, byAssignmentId.get(assignment.assignmentId)!);
  }

  const seenAttempts = new Set<number>();
  const unattributedAttempts: D3AttemptFact[] = [];
  for (const attempt of input.attempts) {
    if (seenAttempts.has(attempt.attemptId)) {
      throw new Error(`duplicate D3 attempt ${attempt.attemptId}`);
    }
    seenAttempts.add(attempt.attemptId);
    if (attempt.quotaWall === (attempt.outcome !== null)) {
      throw new Error("quota wall skips need a null response outcome; response attempts need a non-null outcome");
    }
    const assigned = attempt.sessionId === null ? undefined : sessionToAssignment.get(attempt.sessionId);
    if (!assigned) {
      unattributedAttempts.push(attempt);
      continue;
    }
    const joined: AttributedAttempt = {
      attempt,
      assignmentId: assigned.assignment.assignmentId,
      trialId: assigned.assignment.trialId,
      revision: assigned.assignment.revision,
      armId: assigned.assignment.armId,
      stratum: assigned.assignment.stratum,
      registeredArm: assigned.arm,
    };
    assigned.attempts.push(joined);
    if (attempt.quotaWall) {
      assigned.wallSkips += 1;
    } else {
      assigned.conditionalResponseAttempts += 1;
      if (attempt.outcome === "success") assigned.successfulResponses += 1;
    }
  }

  return {
    assignments,
    unattributedAttempts,
    totals: {
      assignedRoots: assignments.length,
      attributedAttempts: input.attempts.length - unattributedAttempts.length,
      unattributedAttempts: unattributedAttempts.length,
      wallSkips: assignments.reduce((sum, entry) => sum + entry.wallSkips, 0),
      conditionalResponseAttempts: assignments.reduce((sum, entry) => sum + entry.conditionalResponseAttempts, 0),
      successfulResponses: assignments.reduce((sum, entry) => sum + entry.successfulResponses, 0),
    },
  };
}
