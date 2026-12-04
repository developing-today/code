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
  outcome: "success" | "failure" | "timeout" | "interrupted";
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

export function projectTrialAttemptFacts(input: {
  assignments: TrialAssignment[];
  registrations: TrialRegistration[];
  attempts: D3AttemptFact[];
}): TrialAttemptFacts {
  return {
    assignments: [],
    unattributedAttempts: [],
    totals: {
      assignedRoots: 0,
      attributedAttempts: 0,
      unattributedAttempts: 0,
      wallSkips: 0,
      conditionalResponseAttempts: 0,
      successfulResponses: 0,
    },
  };
}
