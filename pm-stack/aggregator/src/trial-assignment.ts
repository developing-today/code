import type { D1ArmCatalog, TrialRegistration } from "./trial-registry.ts"

export interface TrialStratum {
  taskClass: string
  contextBucket: string
  timeWindow: "peak" | "off_peak"
  cacheState: "warm" | "cold" | "mixed"
}

export interface ArmEligibility {
  permissionClass: string
  authorized: boolean
  providerHealth: "healthy" | "degraded" | "unhealthy" | "unknown"
  quotaWallPercent: number
  spentUsd: number
  requestsLastMinute: number
}

export interface TrialEligibility {
  checkedAt: string
  byArm: Record<string, ArmEligibility>
  trialSpendUsd: number
  trialRequestsLastMinute: number
}

export interface TrialAssignmentRequest {
  sessionId: string
  rootTaskId: string
  parentSessionId?: string
  stratum: TrialStratum
}

export interface TrialAssignment {
  trialId: string
  revision: number
  rootTaskId: string
  sessionId: string
  armId: string
  stratum: TrialStratum
  assignedAt: string
  decisionSource: "permuted_block" | "root_inheritance"
}

export class TrialEligibilityError extends Error {
  constructor(readonly code: string, message: string) {
    super(message)
    this.name = "TrialEligibilityError"
  }
}

export async function assignAndDispatch<T>(input: {
  registryDir: string
  registration: TrialRegistration
  request: TrialAssignmentRequest
  eligibility: TrialEligibility
  catalog: D1ArmCatalog
  dispatch: (assignment: TrialAssignment) => T | Promise<T>
}): Promise<{ assignment: TrialAssignment; result: T }> {
  void input
  throw new TrialEligibilityError("not_implemented", "trial assignment is not implemented")
}
