import { createHash } from "node:crypto";
import { closeSync, existsSync, fsyncSync, mkdirSync, openSync, readFileSync, writeSync } from "node:fs";
import { dirname, join } from "node:path";
import {
  assertD1ArmCatalog,
  readTrialRevision,
  type D1ArmCatalog,
  type TrialArm,
  type TrialRegistration,
} from "./trial-registry.ts";

export interface TrialStratum {
  taskClass: string;
  contextBucket: string;
  timeWindow: "peak" | "off_peak";
  cacheState: "warm" | "cold" | "mixed";
}

export interface ArmEligibility {
  permissionClass: string;
  authorized: boolean;
  providerHealth: "healthy" | "degraded" | "unhealthy" | "unknown";
  providerHealthCheckedAt: string;
  authPreflight: "passed" | "failed" | "unknown";
  quotaWallPercent: number;
  spentUsd: number;
  requestsLastMinute: number;
}

export interface TrialEligibility {
  checkedAt: string;
  byArm: Record<string, ArmEligibility>;
  trialSpendUsd: number;
  trialRequestsLastMinute: number;
}

export interface TrialAssignmentRequest {
  sessionId: string;
  rootTaskId: string;
  parentSessionId?: string;
  stratum: TrialStratum;
}

export interface SafeSetEvidence {
  checkedAt: string;
  d1ConfigHash: string;
  byArm: Record<string, ArmEligibility>;
  trialSpendUsd: number;
  trialRequestsLastMinute: number;
}

export interface AssignmentPosition {
  stratumAssignment: number;
  block: number;
  slot: number;
}

export interface TrialAssignment {
  assignmentId: string;
  trialId: string;
  revision: number;
  rootTaskId: string;
  sessionId: string;
  armId: string;
  stratum: TrialStratum;
  assignedAt: string;
  decisionSource: "permuted_block" | "root_inheritance";
  position: AssignmentPosition;
  safeSetEvidence: SafeSetEvidence;
}

interface AssignmentEvent extends TrialAssignment {
  event: "root-assigned" | "child-inherited";
}

export class TrialEligibilityError extends Error {
  constructor(
    readonly code: string,
    message: string,
  ) {
    super(message);
    this.name = "TrialEligibilityError";
  }
}

const ID_PATTERN = /^[a-zA-Z0-9][a-zA-Z0-9._-]{0,95}$/;

const requireNonEmpty = (value: string, name: string) => {
  if (typeof value !== "string" || value.trim() === "")
    throw new TrialEligibilityError("invalid_request", `${name} must be non-empty`);
};

const finiteNonNegative = (value: number, name: string) => {
  if (!Number.isFinite(value) || value < 0)
    throw new TrialEligibilityError("invalid_exposure", `${name} must be finite and non-negative`);
};

const assignmentFile = (registryDir: string, registration: TrialRegistration) => {
  if (!ID_PATTERN.test(registration.trialId))
    throw new TrialEligibilityError("invalid_trial_id", "trialId must be a safe stable identifier");
  return join(
    registryDir,
    "assignments",
    `${registration.trialId}-r${String(registration.revision).padStart(4, "0")}.jsonl`,
  );
};

function readEvents(file: string): AssignmentEvent[] {
  if (!existsSync(file)) return [];
  const content = readFileSync(file, "utf8");
  const events: AssignmentEvent[] = [];
  for (const [index, line] of content.split("\n").entries()) {
    if (!line) continue;
    try {
      const event = JSON.parse(line) as AssignmentEvent;
      if (
        !event.assignmentId ||
        !event.trialId ||
        !event.sessionId ||
        !event.rootTaskId ||
        !event.armId ||
        !["root-assigned", "child-inherited"].includes(event.event)
      ) {
        throw new Error("missing required assignment fields");
      }
      events.push(event);
    } catch {
      throw new TrialEligibilityError(
        "assignment_log_corrupt",
        `assignment log contains an unreadable event at line ${index + 1}`,
      );
    }
  }
  return events;
}

function stratumKey(registration: TrialRegistration, stratum: TrialStratum): string {
  return JSON.stringify([
    registration.population.pool,
    registration.population.tier,
    ...registration.assignment.strataKeys.map((key) => stratum[key]),
  ]);
}

function validateStratum(registration: TrialRegistration, stratum: TrialStratum): void {
  if (
    !registration.population.taskClasses.includes(stratum.taskClass) ||
    !registration.population.contextBuckets.includes(stratum.contextBucket) ||
    !registration.population.timeWindows.includes(stratum.timeWindow) ||
    !registration.population.cacheStates.includes(stratum.cacheState)
  ) {
    throw new TrialEligibilityError("population_mismatch", "root task is outside the pre-registered trial population");
  }
}

function verifyD1Snapshot(registration: TrialRegistration, catalog: D1ArmCatalog): void {
  try {
    assertD1ArmCatalog(registration, catalog);
  } catch (cause) {
    throw new TrialEligibilityError(
      "d1_identity_mismatch",
      cause instanceof Error ? cause.message : "current D1 identity is not exact",
    );
  }
}

function validateArmEligibility(registration: TrialRegistration, arm: TrialArm, eligibility: TrialEligibility): void {
  const current = eligibility.byArm[arm.id];
  if (!current)
    throw new TrialEligibilityError("eligibility_unknown", `arm ${arm.id} has no current eligibility evidence`);
  if (current.permissionClass !== registration.population.permissionClass || !current.authorized) {
    throw new TrialEligibilityError(
      "policy_mismatch",
      `arm ${arm.id} is not authorized for the registered permission class`,
    );
  }
  if (current.providerHealth !== "healthy") {
    throw new TrialEligibilityError(
      "provider_unhealthy",
      `arm ${arm.id} provider health is ${current.providerHealth}, not healthy`,
    );
  }
  const healthCheckedAt = Date.parse(current.providerHealthCheckedAt);
  const eligibilityCheckedAt = Date.parse(eligibility.checkedAt);
  if (
    !Number.isFinite(healthCheckedAt) ||
    healthCheckedAt > eligibilityCheckedAt ||
    eligibilityCheckedAt - healthCheckedAt > registration.safety.healthMaxAgeSeconds * 1_000 ||
    current.authPreflight !== "passed"
  ) {
    throw new TrialEligibilityError(
      "health_preflight_missing",
      `arm ${arm.id} needs a current passing provider health and auth preflight`,
    );
  }
  if (!Number.isFinite(current.quotaWallPercent) || current.quotaWallPercent < 0 || current.quotaWallPercent > 100) {
    throw new TrialEligibilityError("eligibility_unknown", `arm ${arm.id} quota wall evidence is invalid`);
  }
  if (current.quotaWallPercent >= 100)
    throw new TrialEligibilityError("quota_wall", `arm ${arm.id} is 100% quota-walled`);
  finiteNonNegative(current.spentUsd, `arm ${arm.id} spentUsd`);
  finiteNonNegative(current.requestsLastMinute, `arm ${arm.id} requestsLastMinute`);
  if (current.requestsLastMinute + 1 > arm.limits.maxRequestsPerMinute) {
    throw new TrialEligibilityError("arm_rate_cap", `arm ${arm.id} would exceed its pre-registered request-rate cap`);
  }
  if (current.spentUsd + arm.limits.maxSpendPerAssignmentUsd > registration.safety.maxSpendUsd) {
    throw new TrialEligibilityError("arm_spend_cap", `arm ${arm.id} would exceed the trial spend cap`);
  }
}

function validateEligibility(registration: TrialRegistration, arms: TrialArm[], eligibility: TrialEligibility): void {
  if (!Number.isFinite(Date.parse(eligibility.checkedAt)))
    throw new TrialEligibilityError("eligibility_unknown", "eligibility snapshot needs a valid checkedAt timestamp");
  finiteNonNegative(eligibility.trialSpendUsd, "trialSpendUsd");
  finiteNonNegative(eligibility.trialRequestsLastMinute, "trialRequestsLastMinute");
  if (eligibility.trialRequestsLastMinute + 1 > registration.safety.maxRequestsPerMinute) {
    throw new TrialEligibilityError(
      "trial_rate_cap",
      "assignment would exceed the pre-registered trial request-rate cap",
    );
  }
  for (const arm of arms) {
    validateArmEligibility(registration, arm, eligibility);
    if (eligibility.trialSpendUsd + arm.limits.maxSpendPerAssignmentUsd > registration.safety.maxSpendUsd) {
      throw new TrialEligibilityError(
        "trial_spend_cap",
        `arm ${arm.id} would exceed the pre-registered trial spend cap`,
      );
    }
  }
}

function seededRandom(seed: string): () => number {
  const digest = createHash("sha256").update(seed).digest();
  let state = digest.readUInt32LE(0) || 0x6d2b79f5;
  return () => {
    state ^= state << 13;
    state ^= state >>> 17;
    state ^= state << 5;
    return (state >>> 0) / 0x1_0000_0000;
  };
}

function permutedBlock(registration: TrialRegistration, key: string, blockNumber: number): string[] {
  const repetitions = registration.assignment.blockSize / registration.arms.length;
  const slots = registration.arms.flatMap((arm) => Array.from({ length: repetitions }, () => arm.id));
  const random = seededRandom(`${registration.assignment.seed}\u0000${key}\u0000${blockNumber}`);
  for (let i = slots.length - 1; i > 0; i--) {
    const j = Math.floor(random() * (i + 1));
    [slots[i], slots[j]] = [slots[j], slots[i]];
  }
  return slots;
}

function appendEvent(file: string, event: AssignmentEvent): void {
  mkdirSync(dirname(file), { recursive: true, mode: 0o700 });
  const fd = openSync(file, "a", 0o600);
  try {
    const line = Buffer.from(`${JSON.stringify(event)}\n`, "utf8");
    writeSync(fd, line, 0, line.length, null);
    fsyncSync(fd);
  } finally {
    closeSync(fd);
  }
}

function countRootEvents(events: AssignmentEvent[], predicate: (event: AssignmentEvent) => boolean): number {
  return events.filter((event) => event.event === "root-assigned" && predicate(event)).length;
}

function assignmentId(registration: TrialRegistration, rootTaskId: string): string {
  return createHash("sha256")
    .update(`${registration.trialId}\u0000${registration.revision}\u0000${rootTaskId}`)
    .digest("hex");
}

function safeSetEvidence(eligibility: TrialEligibility, catalog: D1ArmCatalog, arms: TrialArm[]): SafeSetEvidence {
  const byArm = Object.fromEntries(arms.map((arm) => [arm.id, { ...eligibility.byArm[arm.id]! }])) as Record<
    string,
    ArmEligibility
  >;
  return {
    checkedAt: eligibility.checkedAt,
    d1ConfigHash: catalog.configHash,
    byArm,
    trialSpendUsd: eligibility.trialSpendUsd,
    trialRequestsLastMinute: eligibility.trialRequestsLastMinute,
  };
}

function sameStratum(registration: TrialRegistration, left: TrialStratum, right: TrialStratum): boolean {
  return stratumKey(registration, left) === stratumKey(registration, right);
}

function appendAssignment(input: {
  registryDir: string;
  registration: TrialRegistration;
  request: TrialAssignmentRequest;
  eligibility: TrialEligibility;
  catalog: D1ArmCatalog;
}): TrialAssignment {
  const persisted = readTrialRevision(input.registryDir, input.registration.trialId, input.registration.revision);
  const registration = persisted;
  const { request, eligibility, catalog } = input;
  requireNonEmpty(request.sessionId, "sessionId");
  requireNonEmpty(request.rootTaskId, "rootTaskId");
  verifyD1Snapshot(registration, catalog);
  validateStratum(registration, request.stratum);

  const file = assignmentFile(input.registryDir, registration);
  const events = readEvents(file);
  if (events.some((event) => event.trialId !== registration.trialId || event.revision !== registration.revision)) {
    throw new TrialEligibilityError("assignment_log_corrupt", "assignment log contains a different trial revision");
  }
  const sessionEvent = events.find((event) => event.sessionId === request.sessionId);
  if (sessionEvent) {
    if (sessionEvent.rootTaskId !== request.rootTaskId)
      throw new TrialEligibilityError("session_reassigned", "session is already attributed to a different root task");
    if (!sameStratum(registration, sessionEvent.stratum, request.stratum)) {
      throw new TrialEligibilityError(
        "root_stratum_mismatch",
        "session cannot be retried in another registered stratum",
      );
    }
    const arm = registration.arms.find((candidate) => candidate.id === sessionEvent.armId);
    if (!arm) throw new TrialEligibilityError("assignment_log_corrupt", "assignment refers to an unregistered arm");
    validateEligibility(registration, [arm], eligibility);
    return sessionEvent;
  }

  const rootEvent = events.find((event) => event.event === "root-assigned" && event.rootTaskId === request.rootTaskId);
  if (request.parentSessionId) {
    if (!rootEvent)
      throw new TrialEligibilityError(
        "root_assignment_missing",
        "child session cannot dispatch before its root assignment exists",
      );
    const parent = events.find((event) => event.sessionId === request.parentSessionId);
    if (!parent || parent.rootTaskId !== request.rootTaskId || parent.armId !== rootEvent.armId) {
      throw new TrialEligibilityError(
        "root_assignment_mismatch",
        "child parent does not belong to this assigned root task",
      );
    }
    if (!sameStratum(registration, rootEvent.stratum, request.stratum)) {
      throw new TrialEligibilityError("root_stratum_mismatch", "child sessions inherit the root task stratum");
    }
    const arm = registration.arms.find((candidate) => candidate.id === rootEvent.armId);
    if (!arm)
      throw new TrialEligibilityError("assignment_log_corrupt", "root assignment refers to an unregistered arm");
    validateEligibility(registration, [arm], eligibility);
    const inherited: AssignmentEvent = {
      ...rootEvent,
      event: "child-inherited",
      sessionId: request.sessionId,
      assignedAt: eligibility.checkedAt,
      decisionSource: "root_inheritance",
      safeSetEvidence: safeSetEvidence(eligibility, catalog, [arm]),
    };
    appendEvent(file, inherited);
    return inherited;
  }

  if (rootEvent) {
    if (rootEvent.sessionId !== request.sessionId) {
      throw new TrialEligibilityError(
        "root_task_reassigned",
        "root task already has an assignment; descendants must inherit it",
      );
    }
    const existingArm = registration.arms.find((arm) => arm.id === rootEvent.armId);
    if (!existingArm)
      throw new TrialEligibilityError("assignment_log_corrupt", "root assignment refers to an unregistered arm");
    if (!sameStratum(registration, rootEvent.stratum, request.stratum)) {
      throw new TrialEligibilityError("root_stratum_mismatch", "root task cannot be reassigned to another stratum");
    }
    validateEligibility(registration, [existingArm], eligibility);
    return rootEvent;
  }

  // Eligibility is checked for every registered arm before randomization. A
  // missing health or authorization signal never turns into a guessed-safe arm.
  validateEligibility(registration, registration.arms, eligibility);
  const key = stratumKey(registration, request.stratum);
  const stratumCount = countRootEvents(events, (event) => sameStratum(registration, event.stratum, request.stratum));
  const blockNumber = Math.floor(stratumCount / registration.assignment.blockSize);
  const slot = stratumCount % registration.assignment.blockSize;
  const armId = permutedBlock(registration, key, blockNumber)[slot];
  const arm = registration.arms.find((candidate) => candidate.id === armId);
  if (!arm) throw new TrialEligibilityError("assignment_model_error", "permuted block selected an unknown arm");

  const armCount = countRootEvents(events, (event) => event.armId === arm.id);
  if (armCount + 1 > arm.limits.maxRootAssignments) {
    throw new TrialEligibilityError("arm_exposure_cap", `arm ${arm.id} reached its pre-registered root-assignment cap`);
  }
  if (arm.role === "treatment") {
    const treatmentCount = countRootEvents(events, (event) =>
      registration.arms.some((candidate) => candidate.id === event.armId && candidate.role === "treatment"),
    );
    if (treatmentCount + 1 > registration.safety.maxTreatmentAssignments) {
      throw new TrialEligibilityError(
        "treatment_exposure_cap",
        "assignment would exceed the pre-registered treatment exposure cap",
      );
    }
  }

  const assigned: AssignmentEvent = {
    event: "root-assigned",
    assignmentId: assignmentId(registration, request.rootTaskId),
    trialId: registration.trialId,
    revision: registration.revision,
    rootTaskId: request.rootTaskId,
    sessionId: request.sessionId,
    armId: arm.id,
    stratum: request.stratum,
    assignedAt: eligibility.checkedAt,
    decisionSource: "permuted_block",
    position: { stratumAssignment: stratumCount + 1, block: blockNumber + 1, slot: slot + 1 },
    safeSetEvidence: safeSetEvidence(eligibility, catalog, registration.arms),
  };
  appendEvent(file, assigned);
  return assigned;
}

/** Persist a root assignment before invoking the caller's provider-dispatch boundary. */
export async function assignAndDispatch<T>(input: {
  registryDir: string;
  registration: TrialRegistration;
  request: TrialAssignmentRequest;
  eligibility: TrialEligibility;
  catalog: D1ArmCatalog;
  dispatch: (assignment: TrialAssignment) => T | Promise<T>;
}): Promise<{ assignment: TrialAssignment; result: T }> {
  const assignment = appendAssignment(input);
  const result = await input.dispatch(assignment);
  return { assignment, result };
}
