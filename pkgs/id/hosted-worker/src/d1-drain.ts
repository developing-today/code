// #15538: drain a Durable Object tenant's event tables once its log
// has moved to D1.
//
// The issue's rehome line ends: "flip the `tenant_db` registry row,
// drain the DO's event tables after one retention interval." The flip
// (tenant-ops.ts, migration 0004) records `event_log = 'd1'` and the
// time it did so. This module is the drain, and it refuses unless
// three things hold:
//
//   1. The registry says the log is D1-resident. The registry row is
//      where residency is read from, so a DO-resident tenant (or one
//      with no row) is never drained.
//   2. One retention interval has passed since the flip: the #5869
//      §2.2 floor (RETENTION_FLOOR_DAYS). Until then the DO keeps the
//      events, so a reader that still holds the old residency finds
//      what it expects.
//   3. The D1 store holds every event the DO is about to drop: each
//      id in the DO's sync set is present in D1. A DO that took an
//      event after the rehome's delta pass is refused rather than
//      losing that event.
//
// Draining touches only the event-log tables; the session legs'
// nonces and resume tokens stay in the DO.

import type { BridgeStore } from "./bridge-store.ts";
import type { D1BridgeStore } from "./d1-bridge-store.ts";
import { RETENTION_FLOOR_DAYS } from "./storage-contract.ts";
import type { EventLogResidencyRecord } from "./tenancy-registry.ts";

export type DrainRefusal = "drain_not_rehomed" | "drain_too_early" | "drain_target_missing";

export class DrainError extends Error {
  constructor(
    readonly code: DrainRefusal,
    message: string,
    /** Up to 5 sample missing event IDs when `code === "drain_target_missing"`. */
    readonly sampleMissingIds?: readonly string[],
  ) {
    super(message);
    this.name = "DrainError";
  }
}

export interface DrainReadiness {
  ready: boolean;
  reason: "drain_not_rehomed" | "drain_too_early" | null;
  dueAt: number | null;
  remainingMs: number | null;
}

export interface DrainReport {
  /** Stored chain events dropped from the DO. */
  events: number;
  /** Fork proof headers dropped from the DO. */
  proofHeaders: number;
  /** Waiting events dropped from the DO. */
  waiting: number;
}

/** Result of checking whether a D1 target holds every event id present in a DO source. */
export interface DrainCoverageCheck {
  covered: boolean;
  sourceCount: number;
  targetCount: number;
  missingCount: number;
  sampleMissingIds: string[];
}

/** Fleet-wide drain readiness summary for cron schedulers and operator dashboards. */
export interface DrainFleetSummary {
  total: number;
  ready: number;
  tooEarly: number;
  notRehomed: number;
  nextDueAt: number | null;
  minRemainingMs: number | null;
}

export interface DrainSummary {
  /** Total rows dropped across events, proof headers, and waiting tables. */
  totalDropped: number;
  /** True when the drain dropped zero rows across all three tables. */
  isEmpty: boolean;
}

export type DrainReadiness =
  | {
      readonly ready: true;
      readonly dueAtMs: number;
    }
  | {
      readonly ready: false;
      readonly reason: "drain_not_rehomed" | "drain_too_early";
      readonly dueAtMs: number | null;
      readonly remainingMs: number | null;
    };

/** One retention interval, in milliseconds. */
export const DRAIN_RETENTION_MS = RETENTION_FLOOR_DAYS * 24 * 60 * 60 * 1000;

/** Maximum absolute epoch-millisecond timestamp representable by JS Date. */
const MAX_DATE_MS = 8_640_000_000_000_000;

/** The earliest time the DO's event tables may be drained after a
 * flip recorded at `rehomedAt`, or null when that time is unreadable. */
export function drainDueAt(rehomedAt: string | null, retentionMs: number = DRAIN_RETENTION_MS): number | null {
  if (rehomedAt === null || !Number.isFinite(retentionMs) || retentionMs < 0) return null;
  const at = Date.parse(rehomedAt);
  if (Number.isNaN(at)) return null;
  const dueAt = at + retentionMs;
  if (!Number.isFinite(dueAt) || Math.abs(dueAt) > MAX_DATE_MS) return null;
  return dueAt;
}

/** Milliseconds remaining until a D1-resident tenant's DO event log may be
 * drained, `0` when already due, or `null` when the tenant is not D1-resident
 * or either timestamp/retention input is unreadable. */
export function drainRemainingMs(
  residency: EventLogResidencyRecord | null,
  nowMs: number,
  retentionMs: number = DRAIN_RETENTION_MS,
): number | null {
  if (residency === null || residency.eventLog !== "d1" || !Number.isFinite(nowMs)) {
    return null;
  }
  const dueAt = drainDueAt(residency.rehomedAt, retentionMs);
  if (dueAt === null) return null;
  return Math.max(0, dueAt - nowMs);
}

/** Whether a D1-resident tenant's DO event log has passed its retention
 * window and is eligible for draining at `nowMs`. */
export function isDrainDue(
  residency: EventLogResidencyRecord | null,
  nowMs: number,
  retentionMs: number = DRAIN_RETENTION_MS,
): boolean {
  const remaining = drainRemainingMs(residency, nowMs, retentionMs);
  return remaining !== null && remaining === 0;
}

/** Non-destructive readiness check for cron schedulers and operator dashboards. */
export function assessDrainReadiness(
  residency: EventLogResidencyRecord | null,
  nowMs: number,
  retentionMs: number = DRAIN_RETENTION_MS,
): DrainReadiness {
  if (residency === null || residency.eventLog !== "d1") {
    return { ready: false, reason: "drain_not_rehomed", dueAt: null, remainingMs: null };
  }
  const dueAt = drainDueAt(residency.rehomedAt, retentionMs);
  if (dueAt === null) {
    return { ready: false, reason: "drain_not_rehomed", dueAt: null, remainingMs: null };
  }
  if (!Number.isFinite(nowMs) || nowMs < dueAt) {
    return {
      ready: false,
      reason: "drain_too_early",
      dueAt,
      remainingMs: Number.isFinite(nowMs) ? dueAt - nowMs : null,
    };
  }
  return { ready: true, reason: null, dueAt, remainingMs: 0 };
}

/** Total records dropped across events, proof headers, and waiting entries. */
export function totalDrainedRecords(report: DrainReport): number {
  return report.events + report.proofHeaders + report.waiting;
}

/** True when a drain report dropped zero records across all event-log tables. */
export function isEmptyDrainReport(report: DrainReport): boolean {
  return totalDrainedRecords(report) === 0;
}

export interface DrainBatchSummary {
  total: number;
  ready: number;
  notRehomed: number;
  tooEarly: number;
  nextDueAt: number | null;
}

/** Single-pass readiness summary for fleet drain schedulers and dashboards. */
export function summarizeDrainReadiness(
  residencies: readonly (EventLogResidencyRecord | null)[],
  nowMs: number,
  retentionMs: number = DRAIN_RETENTION_MS,
): DrainBatchSummary {
  let ready = 0;
  let notRehomed = 0;
  let tooEarly = 0;
  let nextDueAt: number | null = null;
  for (const residency of residencies) {
    const assessment = assessDrainReadiness(residency, nowMs, retentionMs);
    if (assessment.ready) {
      ready++;
    } else if (assessment.reason === "drain_too_early") {
      tooEarly++;
      if (assessment.dueAt !== null && (nextDueAt === null || assessment.dueAt < nextDueAt)) {
        nextDueAt = assessment.dueAt;
      }
    } else {
      notRehomed++;
    }
  }
  return { total: residencies.length, ready, notRehomed, tooEarly, nextDueAt };
}

/** Aggregate row counts from a completed drain report for fleet telemetry. */
export function summarizeDrainReport(report: DrainReport): DrainSummary {
  const totalDropped = report.events + report.proofHeaders + report.waiting;
  return { totalDropped, isEmpty: totalDropped === 0 };
}

/** Drain the DO's event tables after a verified rehome, or refuse
 * with a DrainError that leaves the DO untouched. */
export async function drainRehomedEventLog(
  source: BridgeStore,
  target: D1BridgeStore,
  residency: EventLogResidencyRecord | null,
  nowMs: number,
  retentionMs: number = DRAIN_RETENTION_MS,
): Promise<DrainReport> {
  const readiness = assessDrainReadiness(residency, nowMs, retentionMs);
  if (!readiness.ready) {
    if (readiness.reason === "drain_not_rehomed") {
      if (residency === null || residency.eventLog !== "d1") {
        throw new DrainError(
          "drain_not_rehomed",
          "the registry does not record this tenant's event log as D1-resident; the DO keeps its events",
        );
      }
      throw new DrainError("drain_not_rehomed", "the registry records no readable flip time; the DO keeps its events");
    }
    const dueIso = readiness.dueAtMs !== null ? new Date(readiness.dueAtMs).toISOString() : "unknown";
    throw new DrainError(
      "drain_too_early",
      `one retention interval has not passed since the flip; draining is allowed from ${dueIso}`,
    );
  }
  const sourceEntries = source.syncEntries();
  if (sourceEntries.length > 0) {
    const coverage = verifyDrainTargetCoverage(sourceEntries, await target.syncEntries());
    if (!coverage.covered) {
      throw new DrainError(
        "drain_target_missing",
        `the D1 store lacks ${coverage.missingCount} event(s) the DO holds; rehome the delta before draining`,
        coverage.sampleMissingIds,
      );
    }
  }
  return source.drainEventLog();
}

/** Pure coverage check: verify every event id in `sourceEntries` exists in `targetEntries`. */
export function verifyDrainTargetCoverage(
  sourceEntries: readonly { id: string }[],
  targetEntries: readonly { id: string }[],
  maxSamples = 5,
): DrainCoverageCheck {
  const sampleLimit = Number.isSafeInteger(maxSamples) && maxSamples > 0 ? maxSamples : 0;
  if (sourceEntries.length === 0) {
    return {
      covered: true,
      sourceCount: 0,
      targetCount: targetEntries.length,
      missingCount: 0,
      sampleMissingIds: [],
    };
  }
  const held = new Set<string>();
  for (const entry of targetEntries) {
    held.add(entry.id);
  }
  let missingCount = 0;
  const sampleMissingIds: string[] = [];
  for (const entry of sourceEntries) {
    if (!held.has(entry.id)) {
      missingCount++;
      if (sampleMissingIds.length < sampleLimit) sampleMissingIds.push(entry.id);
    }
  }
  return {
    covered: missingCount === 0,
    sourceCount: sourceEntries.length,
    targetCount: targetEntries.length,
    missingCount,
    sampleMissingIds,
  };
}

/** Summarize drain readiness across a fleet of tenant residency records in one pass. */
export function summarizeDrainFleet(
  residencies: readonly (EventLogResidencyRecord | null)[],
  nowMs: number,
  retentionMs: number = DRAIN_RETENTION_MS,
): DrainFleetSummary {
  let ready = 0;
  let tooEarly = 0;
  let notRehomed = 0;
  let nextDueAt: number | null = null;
  let minRemainingMs: number | null = null;

  for (const residency of residencies) {
    const status = assessDrainReadiness(residency, nowMs, retentionMs);
    if (status.ready) {
      ready++;
    } else if (status.reason === "drain_too_early") {
      tooEarly++;
      if (status.dueAt !== null && (nextDueAt === null || status.dueAt < nextDueAt)) {
        nextDueAt = status.dueAt;
      }
      if (status.remainingMs !== null && (minRemainingMs === null || status.remainingMs < minRemainingMs)) {
        minRemainingMs = status.remainingMs;
      }
    } else {
      notRehomed++;
    }
  }

  return {
    total: residencies.length,
    ready,
    tooEarly,
    notRehomed,
    nextDueAt,
    minRemainingMs,
  };
}
