export type CanonicalTier = "low" | "medium" | "high"

export interface TrialArm {
  id: string
  role: "control" | "treatment"
  pool: string
  tier: CanonicalTier
  provider: string
  door: string
  model: string
  nativeVariant: string
  d1RungId: string
  limits: {
    maxRootAssignments: number
    maxSpendPerAssignmentUsd: number
    maxRequestsPerMinute: number
  }
}

export interface D1ArmCatalogEntry {
  pool: string
  tier: CanonicalTier
  provider: string
  door: string
  model: string
  nativeVariant: string
  d1RungId: string
}

export interface D1ArmCatalog {
  configHash: string
  entries: D1ArmCatalogEntry[]
}

export interface TrialRegistration {
  trialId: string
  revision: number
  owner: string
  createdAt: string
  preregistrationRef: string
  population: {
    pool: string
    tier: CanonicalTier
    taskClasses: string[]
    permissionClass: string
    contextBuckets: string[]
    timeWindows: Array<"peak" | "off_peak">
    cacheStates: Array<"warm" | "cold" | "mixed">
  }
  arms: TrialArm[]
  hypothesis: {
    primaryQualityMetric: string
    qualityMargin: number
    minCostPerSuccessChange: number
    secondaryMetrics: string[]
    expectedDirection: "lower" | "higher"
  }
  safety: {
    maxTreatmentAssignments: number
    maxSpendUsd: number
    maxRequestsPerMinute: number
    stopCriteria: string[]
    revertCriteria: string[]
  }
  assignment: {
    unit: "root_task"
    strataKeys: Array<"taskClass" | "contextBucket" | "timeWindow" | "cacheState">
    method: "permuted_block"
    seed: string
    blockSize: number
  }
  analysis: {
    baselineEstimate: number
    sampleSizePerArm: number
    sampleSizeAssumptions: string[]
    plannedLooks: number[]
    windowStart: string
    windowEnd: string
    reviewDate: string
    minOutcomeCoverage: number
    unresolvedDataHandling: string
  }
  provenance: {
    d1ConfigHash: string
    d3SchemaVersion: string
    aaBatchVersion?: string
    aaTestDate?: string
    changeMarkerIds: string[]
  }
}

export class TrialRegistrationError extends Error {
  constructor(message: string) {
    super(message)
    this.name = "TrialRegistrationError"
  }
}

export function registerTrial(
  registryDir: string,
  registration: TrialRegistration,
  catalog: D1ArmCatalog,
): TrialRegistration {
  void registryDir
  void registration
  void catalog
  throw new TrialRegistrationError("trial registration is not implemented")
}

export function readTrialRevision(registryDir: string, trialId: string, revision: number): TrialRegistration {
  void registryDir
  void trialId
  void revision
  throw new TrialRegistrationError("trial registration is not implemented")
}
