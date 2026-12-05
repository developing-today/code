import { randomUUID } from "node:crypto";
import { closeSync, fsyncSync, linkSync, mkdirSync, openSync, readFileSync, unlinkSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";

export type CanonicalTier = "low" | "medium" | "high";

export interface TrialArm {
  id: string;
  role: "control" | "treatment";
  pool: string;
  tier: CanonicalTier;
  provider: string;
  door: string;
  model: string;
  nativeVariant: string;
  d1RungId: string;
  limits: {
    maxRootAssignments: number;
    maxSpendPerAssignmentUsd: number;
    maxRequestsPerMinute: number;
  };
}

export interface D1ArmCatalogEntry {
  pool: string;
  tier: CanonicalTier;
  provider: string;
  door: string;
  model: string;
  nativeVariant: string;
  d1RungId: string;
}

export interface D1ArmCatalog {
  configHash: string;
  entries: D1ArmCatalogEntry[];
}

export interface TrialRegistration {
  trialId: string;
  revision: number;
  amendmentReason?: string;
  owner: string;
  createdAt: string;
  preregistrationRef: string;
  population: {
    pool: string;
    tier: CanonicalTier;
    taskClasses: string[];
    permissionClass: string;
    contextBuckets: string[];
    timeWindows: Array<"peak" | "off_peak">;
    cacheStates: Array<"warm" | "cold" | "mixed">;
  };
  arms: TrialArm[];
  hypothesis: {
    primaryQualityMetric: string;
    qualityMargin: number;
    minCostPerSuccessChange: number;
    secondaryMetrics: string[];
    expectedDirection: "lower" | "higher";
  };
  safety: {
    maxTreatmentAssignments: number;
    maxSpendUsd: number;
    maxRequestsPerMinute: number;
    healthMaxAgeSeconds: number;
    stopCriteria: string[];
    revertCriteria: string[];
  };
  assignment: {
    unit: "root_task";
    strataKeys: Array<"taskClass" | "contextBucket" | "timeWindow" | "cacheState">;
    method: "permuted_block";
    seed: string;
    blockSize: number;
  };
  analysis: {
    baselineEstimate: number;
    sampleSizePerArm: number;
    sampleSizeAssumptions: string[];
    plannedLooks: number[];
    windowStart: string;
    windowEnd: string;
    reviewDate: string;
    minOutcomeCoverage: number;
    unresolvedDataHandling: string;
  };
  provenance: {
    d1ConfigHash: string;
    d3SchemaVersion: string;
    aaBatchVersion?: string;
    aaTestDate?: string;
    changeMarkerIds: string[];
  };
}

export class TrialRegistrationError extends Error {
  constructor(message: string) {
    super(message);
    this.name = "TrialRegistrationError";
  }
}

const ID_PATTERN = /^[a-zA-Z0-9][a-zA-Z0-9._-]{0,95}$/;
const STRATUM_KEYS = ["taskClass", "contextBucket", "timeWindow", "cacheState"] as const;

const requireText = (value: string, name: string) => {
  if (typeof value !== "string" || value.trim() === "") throw new TrialRegistrationError(`${name} must be non-empty`);
};

const requireFinite = (value: number, name: string, min = 0, max = Number.POSITIVE_INFINITY) => {
  if (!Number.isFinite(value) || value < min || value > max) {
    throw new TrialRegistrationError(`${name} must be between ${min} and ${max}`);
  }
};

const requirePositiveInteger = (value: number, name: string) => {
  if (!Number.isSafeInteger(value) || value <= 0)
    throw new TrialRegistrationError(`${name} must be a positive integer`);
};

const sameIdentity = (arm: TrialArm, entry: D1ArmCatalogEntry) =>
  arm.pool === entry.pool &&
  arm.tier === entry.tier &&
  arm.provider === entry.provider &&
  arm.door === entry.door &&
  arm.model === entry.model &&
  arm.nativeVariant === entry.nativeVariant &&
  arm.d1RungId === entry.d1RungId;

/** Validate the immutable D1 identity against the caller's current catalog snapshot. */
export function assertD1ArmCatalog(registration: TrialRegistration, catalog: D1ArmCatalog): void {
  if (!catalog.configHash || registration.provenance.d1ConfigHash !== catalog.configHash) {
    throw new TrialRegistrationError("trial D1 config hash does not match the current exact D1 catalog");
  }
  for (const arm of registration.arms) {
    if (!catalog.entries.some((entry) => sameIdentity(arm, entry))) {
      throw new TrialRegistrationError(
        `arm ${arm.id} does not match an exact D1 mapping (provider/door/model/native variant)`,
      );
    }
  }
}

function validateRegistration(registration: TrialRegistration, catalog: D1ArmCatalog): void {
  if (!ID_PATTERN.test(registration.trialId))
    throw new TrialRegistrationError("trialId must be a safe stable identifier");
  requirePositiveInteger(registration.revision, "revision");
  if (registration.revision > 1) requireText(registration.amendmentReason ?? "", "amendmentReason");
  requireText(registration.owner, "owner");
  requireText(registration.preregistrationRef, "preregistrationRef");
  if (!Number.isFinite(Date.parse(registration.createdAt)))
    throw new TrialRegistrationError("createdAt must be a timestamp");

  const population = registration.population;
  requireText(population.pool, "population.pool");
  requireText(population.permissionClass, "population.permissionClass");
  if (
    !population.taskClasses.length ||
    !population.contextBuckets.length ||
    !population.timeWindows.length ||
    !population.cacheStates.length
  ) {
    throw new TrialRegistrationError("population must enumerate task, context, time-window, and cache strata");
  }

  const { arms } = registration;
  if (
    arms.length < 2 ||
    arms.filter((arm) => arm.role === "control").length !== 1 ||
    !arms.some((arm) => arm.role === "treatment")
  ) {
    throw new TrialRegistrationError("trial requires exactly one control arm and at least one treatment arm");
  }
  if (new Set(arms.map((arm) => arm.id)).size !== arms.length)
    throw new TrialRegistrationError("arm ids must be unique");
  for (const arm of arms) {
    requireText(arm.id, "arm.id");
    for (const key of ["pool", "provider", "door", "model", "nativeVariant", "d1RungId"] as const)
      requireText(arm[key], `arm.${key}`);
    if (arm.pool !== population.pool || arm.tier !== population.tier) {
      throw new TrialRegistrationError(`arm ${arm.id} must use the registered pool and canonical tier`);
    }
    requirePositiveInteger(arm.limits.maxRootAssignments, `arm ${arm.id} maxRootAssignments`);
    requirePositiveInteger(arm.limits.maxRequestsPerMinute, `arm ${arm.id} maxRequestsPerMinute`);
    requireFinite(arm.limits.maxSpendPerAssignmentUsd, `arm ${arm.id} maxSpendPerAssignmentUsd`);
  }

  requireText(registration.hypothesis.primaryQualityMetric, "hypothesis.primaryQualityMetric");
  requireFinite(registration.hypothesis.qualityMargin, "hypothesis.qualityMargin", 0, 1);
  requireFinite(registration.hypothesis.minCostPerSuccessChange, "hypothesis.minCostPerSuccessChange");
  if (!registration.safety.stopCriteria.length || !registration.safety.revertCriteria.length) {
    throw new TrialRegistrationError("safety must define stop and revert criteria");
  }
  requirePositiveInteger(registration.safety.maxTreatmentAssignments, "safety.maxTreatmentAssignments");
  requireFinite(registration.safety.maxSpendUsd, "safety.maxSpendUsd");
  requirePositiveInteger(registration.safety.maxRequestsPerMinute, "safety.maxRequestsPerMinute");
  requirePositiveInteger(registration.safety.healthMaxAgeSeconds, "safety.healthMaxAgeSeconds");

  const { assignment } = registration;
  requireText(assignment.seed, "assignment.seed");
  if (assignment.unit !== "root_task" || assignment.method !== "permuted_block") {
    throw new TrialRegistrationError("assignment must use root_task units and permuted_block allocation");
  }
  if (
    !assignment.strataKeys.length ||
    new Set(assignment.strataKeys).size !== assignment.strataKeys.length ||
    assignment.strataKeys.some((key) => !STRATUM_KEYS.includes(key))
  ) {
    throw new TrialRegistrationError("assignment strataKeys must be a non-empty unique subset of registered strata");
  }
  requirePositiveInteger(assignment.blockSize, "assignment.blockSize");
  if (assignment.blockSize % arms.length !== 0)
    throw new TrialRegistrationError("assignment.blockSize must give every arm an equal slot count");

  requireFinite(registration.analysis.baselineEstimate, "analysis.baselineEstimate", 0, 1);
  requirePositiveInteger(registration.analysis.sampleSizePerArm, "analysis.sampleSizePerArm");
  requireFinite(registration.analysis.minOutcomeCoverage, "analysis.minOutcomeCoverage", 0, 1);
  if (!registration.analysis.sampleSizeAssumptions.length || !registration.analysis.plannedLooks.length) {
    throw new TrialRegistrationError("analysis must pre-register assumptions and planned looks");
  }
  for (const date of [
    registration.analysis.windowStart,
    registration.analysis.windowEnd,
    registration.analysis.reviewDate,
  ]) {
    if (!Number.isFinite(Date.parse(date)))
      throw new TrialRegistrationError("analysis window and review date must be valid dates");
  }
  requireText(registration.analysis.unresolvedDataHandling, "analysis.unresolvedDataHandling");
  requireText(registration.provenance.d3SchemaVersion, "provenance.d3SchemaVersion");
  if (!Array.isArray(registration.provenance.changeMarkerIds))
    throw new TrialRegistrationError("provenance.changeMarkerIds must be a list");
  assertD1ArmCatalog(registration, catalog);
}

function revisionPath(registryDir: string, trialId: string, revision: number): string {
  if (!ID_PATTERN.test(trialId)) throw new TrialRegistrationError("trialId must be a safe stable identifier");
  requirePositiveInteger(revision, "revision");
  return join(registryDir, "registrations", trialId, `revision-${String(revision).padStart(4, "0")}.json`);
}

/** Persist one pre-registration revision; an existing revision is never replaced. */
export function registerTrial(
  registryDir: string,
  registration: TrialRegistration,
  catalog: D1ArmCatalog,
): TrialRegistration {
  validateRegistration(registration, catalog);
  if (registration.revision > 1) {
    const previous = readTrialRevision(registryDir, registration.trialId, registration.revision - 1);
    if (previous.trialId !== registration.trialId || previous.revision !== registration.revision - 1) {
      throw new TrialRegistrationError("amendments must follow the immediately preceding immutable revision");
    }
  }
  const destination = revisionPath(registryDir, registration.trialId, registration.revision);
  mkdirSync(dirname(destination), { recursive: true, mode: 0o700 });
  const temporary = `${destination}.${process.pid}.${randomUUID()}.tmp`;
  const content = `${JSON.stringify(registration, null, 2)}\n`;
  const fd = openSync(temporary, "wx", 0o600);
  try {
    writeFileSync(fd, content, "utf8");
    fsyncSync(fd);
  } finally {
    closeSync(fd);
  }
  try {
    linkSync(temporary, destination);
  } catch (cause) {
    if ((cause as NodeJS.ErrnoException).code === "EEXIST") {
      throw new TrialRegistrationError(
        `trial ${registration.trialId} revision ${registration.revision} is immutable and already registered`,
      );
    }
    throw cause;
  } finally {
    unlinkSync(temporary);
  }
  return JSON.parse(content) as TrialRegistration;
}

/** Read one immutable pre-registration revision. */
export function readTrialRevision(registryDir: string, trialId: string, revision: number): TrialRegistration {
  const file = revisionPath(registryDir, trialId, revision);
  try {
    return JSON.parse(readFileSync(file, "utf8")) as TrialRegistration;
  } catch (cause) {
    if ((cause as NodeJS.ErrnoException).code === "ENOENT")
      throw new TrialRegistrationError(`trial ${trialId} revision ${revision} is not registered`);
    if (cause instanceof SyntaxError)
      throw new TrialRegistrationError(`trial ${trialId} revision ${revision} is corrupt`);
    throw cause;
  }
}
