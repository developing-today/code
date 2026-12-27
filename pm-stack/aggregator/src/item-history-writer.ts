// Weekly item-history capture writer (#23272).
//
// Slice 1 of #3981 (`item-history.ts`) built the versioned capture
// source — the record shape, the pure `captureItemHistory` seam, and
// the append-only store — but nothing ever called it: the writer was
// explicitly deferred, and the store sat wired but empty. This module
// is that writer. It deliberately creates no second collector and no
// new schedule: it rides the existing coverage weekly-anchor lifecycle
// (`coverageSnapshot` in server-wiring.ts, rotated by
// `nextCoverageSnapshot`), capturing the pool the request already
// fetched at the moment a new week anchors.
//
// Cutoff rule (`weeklyItemHistoryCutoff`):
// - First anchor (no stored snapshot): the anchor itself — the
//   baseline cutoff the next week's transitions are measured against.
//   Without it the first rotation's cutoff would have no predecessor
//   and week 1 would yield no throughput.
// - Rotation (stored anchor aged >= a week): the nominal week
//   boundary, stored.anchorAt + COVERAGE_WEEK_MS. It is derived from
//   the stored anchor, not from `now`, so a delayed retry reuses the
//   same cutoffAt instead of silently shifting the week (triage
//   default on #23272). The actual observation time is honestly
//   recorded in coverage.fetchedAt.
// - Same week: null — nothing to capture.
//
// Honesty rules (from #3981 / #23272 acceptance):
// - An unavailable pool is recorded as a cutoff with
//   `complete: false, unavailable: true` and no items — never as a
//   fabricated complete zero-activity week. Derivations skip
//   incomplete cutoffs entirely (`weeklyTransitions`).
// - Retries reuse the same cutoffAt, and the store dedupes by
//   cutoffAt, so a retry after a partial write cannot double-count
//   the week.
// - A failed capture never claims a successful week: the caller
//   defers the coverage rotation so the next request retries, and
//   the failure is logged. The panel itself is never broken by a
//   writer failure.

import {
  captureItemHistory,
  type ItemHistoryCoverage,
  type ItemHistoryCutoff,
} from "./item-history.ts";
import {
  COVERAGE_WEEK_MS,
  isValidAnchorAt,
  type CoverageSnapshotFile,
} from "./coverage.ts";
import type { ProjectPoolItem } from "./model.ts";

/** The collector/source name recorded on every written cutoff. */
export const ITEM_HISTORY_SOURCE = "projects-pool";

/** The store surface the writer needs: append-only, deduped by
 * `cutoffAt` (see `ItemHistoryStore.append`). A structural type so
 * tests can inject a flaky store without touching disk. */
export interface ItemHistoryWriterStore {
  append(cutoff: ItemHistoryCutoff): Promise<boolean>;
}

/**
 * The cutoff a rotation closes, or null when no new anchor was
 * established and nothing is due. See the module header for the
 * cutoff rule.
 */
export function weeklyItemHistoryCutoff(
  stored: CoverageSnapshotFile | null,
  next: CoverageSnapshotFile,
): string | null {
  if (!next.anchorAt) return null;
  if (!stored) return next.anchorAt;
  const prevAnchor = isValidAnchorAt(stored.anchorAt)
    ? stored.anchorAt
    : stored.current.generatedAt;
  if (next.anchorAt === prevAnchor) return null;
  // A rotation from a snapshot whose anchor was poisoned or predates
  // anchors (#5196): no trustworthy anchor to derive a boundary
  // from, so the new anchor itself is the cutoff.
  if (!isValidAnchorAt(stored.anchorAt)) return next.anchorAt;
  return new Date(
    new Date(stored.anchorAt).getTime() + COVERAGE_WEEK_MS,
  ).toISOString();
}

export interface WeeklyCaptureInput {
  pool: ProjectPoolItem[];
  /** False when the pool fetch failed: the cutoff is recorded as
   * incomplete/unavailable, never as a zero week. */
  poolAvailable: boolean;
  cutoffAt: string;
  /** When the pool was fetched (ISO). Recorded on the cutoff so a
   * late rotation stays distinguishable from a timely one. */
  fetchedAt: string;
}

export interface WeeklyCaptureResult {
  cutoffAt: string;
  /** False when the cutoff was already recorded (a retry after a
   * partial write, or a second rotation attempt for the same week). */
  appended: boolean;
  attempts: number;
  /** Null on success; the failure message when every attempt
   * failed. The caller defers the rotation on a non-null error. */
  error: string | null;
}

/**
 * Capture one weekly cutoff into the store, retrying transient
 * store failures with the SAME cutoffAt (up to `maxAttempts`
 * attempts). Never throws: a persistent failure is reported in
 * `error` so the caller can defer the rotation and surface it
 * instead of claiming a successful week.
 */
export async function captureWeeklyItemHistory(
  store: ItemHistoryWriterStore,
  input: WeeklyCaptureInput,
  maxAttempts = 3,
): Promise<WeeklyCaptureResult> {
  const coverage: ItemHistoryCoverage = {
    source: ITEM_HISTORY_SOURCE,
    fetchedAt: input.fetchedAt,
    complete: input.poolAvailable,
    unavailable: !input.poolAvailable,
  };
  const cutoff = captureItemHistory(input.pool, coverage, input.cutoffAt);
  let lastError: unknown = null;
  for (let attempt = 1; attempt <= maxAttempts; attempt++) {
    try {
      const appended = await store.append(cutoff);
      return { cutoffAt: input.cutoffAt, appended, attempts: attempt, error: null };
    } catch (error) {
      lastError = error;
    }
  }
  return {
    cutoffAt: input.cutoffAt,
    appended: false,
    attempts: maxAttempts,
    error: lastError instanceof Error ? lastError.message : String(lastError),
  };
}
