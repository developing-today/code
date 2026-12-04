import { afterEach, describe, expect, test } from "bun:test"
import { existsSync, mkdtempSync, readFileSync, rmSync, readdirSync } from "node:fs"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { assignAndDispatch, TrialEligibilityError } from "../src/trial-assignment.ts"
import { registerTrial, readTrialRevision, TrialRegistrationError, type D1ArmCatalog, type TrialRegistration } from "../src/trial-registry.ts"

const dirs: string[] = []
afterEach(() => {
  for (const dir of dirs.splice(0)) rmSync(dir, { recursive: true, force: true })
})

const makeDir = () => {
  const dir = mkdtempSync(join(tmpdir(), "d4-trial-"))
  dirs.push(dir)
  return dir
}

const catalog: D1ArmCatalog = {
  configHash: "d1-config-sha256-001",
  entries: [
    { pool: "workhorse", tier: "medium", provider: "openai", door: "openai-main", model: "gpt-5.1", nativeVariant: "medium", d1RungId: "d1-workhorse-openai-medium" },
    { pool: "workhorse", tier: "medium", provider: "deepseek", door: "deepseek-direct", model: "deepseek-v4.1", nativeVariant: "medium", d1RungId: "d1-workhorse-deepseek-medium" },
  ],
}

const registration = (overrides: Partial<TrialRegistration> = {}): TrialRegistration => ({
  trialId: "workhorse-medium-2026-12",
  revision: 1,
  owner: "pm-stack",
  createdAt: "2026-12-04T19:00:00.000Z",
  preregistrationRef: "https://github.com/developing-today/code/issues/19789",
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
    { id: "control", role: "control", pool: "workhorse", tier: "medium", provider: "openai", door: "openai-main", model: "gpt-5.1", nativeVariant: "medium", d1RungId: "d1-workhorse-openai-medium", limits: { maxRootAssignments: 20, maxSpendPerAssignmentUsd: 0.5, maxRequestsPerMinute: 10 } },
    { id: "candidate", role: "treatment", pool: "workhorse", tier: "medium", provider: "deepseek", door: "deepseek-direct", model: "deepseek-v4.1", nativeVariant: "medium", d1RungId: "d1-workhorse-deepseek-medium", limits: { maxRootAssignments: 20, maxSpendPerAssignmentUsd: 0.5, maxRequestsPerMinute: 10 } },
  ],
  hypothesis: {
    primaryQualityMetric: "task_success",
    qualityMargin: 0.05,
    minCostPerSuccessChange: 0.1,
    secondaryMetrics: ["latency_p90", "wall_rate"],
    expectedDirection: "lower",
  },
  safety: {
    maxTreatmentAssignments: 12,
    maxSpendUsd: 10,
    maxRequestsPerMinute: 20,
    stopCriteria: ["authorization mismatch", "quota wall"],
    revertCriteria: ["quality boundary crossed"],
  },
  assignment: {
    unit: "root_task",
    strataKeys: ["taskClass", "contextBucket", "timeWindow", "cacheState"],
    method: "permuted_block",
    seed: "fixed-seed-for-reproducibility",
    blockSize: 4,
  },
  analysis: {
    baselineEstimate: 0.9,
    sampleSizePerArm: 431,
    sampleSizeAssumptions: ["two-sided alpha 0.05", "80% power"],
    plannedLooks: [431],
    windowStart: "2026-12-04T00:00:00.000Z",
    windowEnd: "2026-12-18T00:00:00.000Z",
    reviewDate: "2026-12-19",
    minOutcomeCoverage: 0.9,
    unresolvedDataHandling: "inconclusive",
  },
  provenance: {
    d1ConfigHash: "d1-config-sha256-001",
    d3SchemaVersion: "d3-v2",
    changeMarkerIds: [],
  },
  ...overrides,
})

const eligibility = (overrides: Partial<Parameters<typeof assignAndDispatch>[0]["eligibility"]> = {}) => ({
  checkedAt: "2026-12-04T19:01:00.000Z",
  byArm: {
    control: { permissionClass: "internal-code", authorized: true, providerHealth: "healthy" as const, quotaWallPercent: 10, spentUsd: 0, requestsLastMinute: 0 },
    candidate: { permissionClass: "internal-code", authorized: true, providerHealth: "healthy" as const, quotaWallPercent: 20, spentUsd: 0, requestsLastMinute: 0 },
  },
  trialSpendUsd: 0,
  trialRequestsLastMinute: 0,
  ...overrides,
})

const request = (sessionId: string, rootTaskId = sessionId, stratum = {
  taskClass: "coding",
  contextBucket: "small",
  timeWindow: "off_peak" as const,
  cacheState: "cold" as const,
}) => ({ sessionId, rootTaskId, stratum })

describe("D4 trial registration and safe assignment", () => {
  test("persists a complete pre-registration revision immutably and refuses a D1 variant remap", () => {
    const dir = makeDir()
    const registered = registerTrial(dir, registration(), catalog)
    expect(readTrialRevision(dir, registered.trialId, 1)).toEqual(registered)

    const revisionFiles = readdirSync(join(dir, "registrations", registered.trialId))
    expect(revisionFiles).toEqual(["revision-0001.json"])
    const before = readFileSync(join(dir, "registrations", registered.trialId, revisionFiles[0]!), "utf8")
    expect(() => registerTrial(dir, registration(), catalog)).toThrow(TrialRegistrationError)
    expect(readFileSync(join(dir, "registrations", registered.trialId, revisionFiles[0]!), "utf8")).toBe(before)

    const remapped = registration({
      trialId: "workhorse-remap-2026-12",
      arms: registration().arms.map((arm) => arm.id === "candidate" ? { ...arm, nativeVariant: "high" } : arm),
    })
    expect(() => registerTrial(dir, remapped, catalog)).toThrow("exact D1 mapping")
  })

  test("refuses policy, health, wall, rate, and spend violations without appending an assignment", async () => {
    const failures = [
      eligibility({ byArm: { ...eligibility().byArm, candidate: { ...eligibility().byArm.candidate, permissionClass: "public" } } }),
      eligibility({ byArm: { ...eligibility().byArm, candidate: { ...eligibility().byArm.candidate, providerHealth: "unknown" } } }),
      eligibility({ byArm: { ...eligibility().byArm, candidate: { ...eligibility().byArm.candidate, quotaWallPercent: 100 } } }),
      eligibility({ trialRequestsLastMinute: 20 }),
      eligibility({ trialSpendUsd: 9.75 }),
    ]
    for (const evidence of failures) {
      const dir = makeDir()
      registerTrial(dir, registration(), catalog)
      await expect(assignAndDispatch({ registryDir: dir, registration: registration(), request: request("root"), eligibility: evidence, catalog, dispatch: () => "dispatched" })).rejects.toBeInstanceOf(TrialEligibilityError)
      expect(existsSync(join(dir, "assignments"))).toBe(false)
    }
  })

  test("fixed-seed permuted blocks are balanced and reproducible independently per registered stratum", async () => {
    const makeRun = async () => {
      const dir = makeDir()
      registerTrial(dir, registration(), catalog)
      const assigned: string[] = []
      for (let i = 0; i < 8; i++) {
        const assignment = await assignAndDispatch({ registryDir: dir, registration: registration(), request: request(`root-${i}`, `task-${i}`), eligibility: eligibility(), catalog, dispatch: () => "ok" })
        assigned.push(assignment.assignment.armId)
      }
      return assigned
    }
    const first = await makeRun()
    const second = await makeRun()
    expect(first).toEqual(second)
    expect(first.slice(0, 4).filter((arm) => arm === "control")).toHaveLength(2)
    expect(first.slice(4).filter((arm) => arm === "control")).toHaveLength(2)
  })

  test("child sessions inherit the root arm and dispatch sees its durable event first", async () => {
    const dir = makeDir()
    const saved = registerTrial(dir, registration(), catalog)
    const root = await assignAndDispatch({ registryDir: dir, registration: saved, request: request("root-session", "root-task"), eligibility: eligibility(), catalog, dispatch: () => "root-dispatched" })
    let durableEventsAtDispatch = 0
    const child = await assignAndDispatch({
      registryDir: dir,
      registration: saved,
      request: { ...request("child-session", "root-task"), parentSessionId: "root-session" },
      eligibility: eligibility(),
      catalog,
      dispatch: () => {
        const events = readFileSync(join(dir, "assignments", `${saved.trialId}-r0001.jsonl`), "utf8").trim().split("\n")
        durableEventsAtDispatch = events.length
        return "child-dispatched"
      },
    })
    expect(root.assignment.armId).toBe(child.assignment.armId)
    expect(child.assignment.decisionSource).toBe("root_inheritance")
    expect(durableEventsAtDispatch).toBe(2)
  })
})
