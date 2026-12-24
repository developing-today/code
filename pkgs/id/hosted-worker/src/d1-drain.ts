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

/** Drain the DO's event tables after a verified rehome, or refuse
 * with a DrainError that leaves the DO untouched. */
export async function drainRehomedEventLog(
  source: BridgeStore,
  target: D1BridgeStore,
  residency: EventLogResidencyRecord | null,
  nowMs: number,
  retentionMs: number = DRAIN_RETENTION_MS,
): Promise<DrainReport> {
  if (residency === null || residency.eventLog !== "d1") {
    throw new DrainError(
      "drain_not_rehomed",
      "the registry does not record this tenant's event log as D1-resident; the DO keeps its events",
    );
  }
  const dueAt = drainDueAt(residency.rehomedAt, retentionMs);
  if (dueAt === null) {
    throw new DrainError("drain_not_rehomed", "the registry records no readable flip time; the DO keeps its events");
  }
  if (!Number.isFinite(nowMs) || nowMs < dueAt) {
    throw new DrainError(
      "drain_too_early",
      `one retention interval has not passed since the flip; draining is allowed from ${new Date(dueAt).toISOString()}`,
    );
  }
  const sourceEntries = source.syncEntries();
  if (sourceEntries.length > 0) {
    const held = new Set<string>();
    for (const entry of await target.syncEntries()) {
      held.add(entry.id);
    }
    let missingCount = 0;
    const sampleMissingIds: string[] = [];
    for (const entry of sourceEntries) {
      if (!held.has(entry.id)) {
        missingCount++;
        if (sampleMissingIds.length < 5) sampleMissingIds.push(entry.id);
      }
    }
    if (missingCount > 0) {
      throw new DrainError(
        "drain_target_missing",
        `the D1 store lacks ${missingCount} event(s) the DO holds; rehome the delta before draining`,
        sampleMissingIds,
      );
    }
  }
  return source.drainEventLog();
}
