/**
 * Worker query-cache staleness rule (#18631, slice A5 of #9092;
 * design doc/2026-12-02T23-02-56Z_design_atlas_search_v1_9092 §5.2).
 *
 * This replaces the indefinite-retention rule of the per-query
 * `QueryCache` Durable Object (#6788: an entry, once complete, was
 * served verbatim forever) with the watermark rule of §5.2. It is the
 * pure decision core, in the style of freshness.ts (#9134) and
 * cache_contract.ts (#10154): no I/O, no clock — the caller supplies
 * `now`, the current corpus watermark, and when that watermark was
 * first observed to have advanced past the entry's fill watermark.
 *
 * The corpus watermark itself is published by A4 (#18630): a
 * monotonic integer the promote gate increments when a promote lands
 * new or changed chunks. This module consumes the value; it does not
 * own the counter.
 *
 * Rules (§5.2, exact):
 *
 *   1. An entry whose fill watermark equals the current watermark is
 *      fresh and serves.
 *   2. An entry whose fill watermark is older is stale. It may still
 *      serve while `now − watermark_advanced_at ≤ staleness_window`,
 *      with `stale: true` reported for the answer. Past the window it
 *      does not serve: the request runs and refreshes the entry.
 *   3. The default `staleness_window` is 10 minutes (600 s). It is a
 *      configuration value, and it is reported in each answer's
 *      `versions` (see stalenessVersionsFragment) so a served answer
 *      names the bound it was served under.
 *   4. If the watermark is unknown — the coordinating DO is empty or
 *      unreachable, so no current value exists — the entry is treated
 *      as stale beyond the window: the cache fails closed and the
 *      request runs uncached.
 *
 * Flags (§5.3), which the §9 model test exercises alongside the
 * watermark events:
 *
 *   - `realtime`: serve only a fresh entry. A stale entry is not
 *     served even inside the window; the request runs and refreshes.
 *   - `no_cache`: do not read the cache at all; the request runs and
 *     the result refreshes the entry.
 *
 * Fail-closed edges the design leaves to the rule, resolved here the
 * same way freshness.ts resolves its uncertainties (never widen):
 *
 *   - A lost advance event (the watermark advanced but no advance
 *     time was observed) cannot prove the entry is inside the
 *     window, so the request runs.
 *   - A current watermark lower than the fill watermark contradicts
 *     §5.1 monotonicity (the keeper ignores lower values), so the
 *     view is untrustworthy and the request runs.
 *   - An advance time in the future makes the age comparison
 *     meaningless, so the request runs.
 *
 * Combination rule (#18631): this decision is necessary, not
 * sufficient. #10154's cache-contract check (policy epoch, event
 * gap, lease) must also pass before an entry serves — both must
 * pass, per the issue and §5.2 rule 4.
 */

/** Staleness configuration (design §5.2 rule 3). */
export interface StalenessConfig {
  /** Seconds a stale entry may still serve after the watermark advanced. */
  stalenessWindowSeconds: number;
}

export const DEFAULT_STALENESS_CONFIG: StalenessConfig = {
  stalenessWindowSeconds: 10 * 60,
};

function positiveFiniteOr(value: number | undefined, fallback: number): number {
  return value !== undefined && Number.isFinite(value) && value > 0 ? value : fallback;
}

/**
 * Resolve a partial override against the defaults. An override is
 * honored only when it is a positive finite number: a bad config
 * value must never widen the window past its default.
 */
export function resolveStalenessConfig(overrides?: Partial<StalenessConfig>): StalenessConfig {
  return {
    stalenessWindowSeconds: positiveFiniteOr(
      overrides?.stalenessWindowSeconds,
      DEFAULT_STALENESS_CONFIG.stalenessWindowSeconds,
    ),
  };
}

/** The fill-time fact every cached entry records (design §5.2). */
export interface StaleEntryFacts {
  /** The corpus watermark when the entry was filled; null when the entry predates watermark recording. */
  fillWatermark: number | null;
}

/** Everything the rule needs about the moment of the read. */
export interface StalenessContext {
  /** Current wall-clock time, unix seconds. */
  now: number;
  /**
   * The current corpus watermark (the highest value the coordinating
   * DO has seen, §5.1), or null when it is unknown — the DO is empty
   * or unreachable.
   */
  currentWatermark: number | null;
  /**
   * When the current watermark was first observed to have advanced
   * past the entry's fill watermark (unix seconds), or null when no
   * advance was observed — either the watermark never advanced past
   * this entry, or the advance event was lost.
   */
  watermarkAdvancedAt: number | null;
  /** §5.3: serve only a fresh entry. */
  realtime?: boolean;
  /** §5.3: do not read the cache; run and refresh. */
  noCache?: boolean;
}

/** Why the rule reached its verdict — the serve/run log's reason surface. */
export type StalenessReason =
  /** Entry watermark equals the current watermark: fresh. */
  | "fresh"
  /** Stale, but inside the staleness window: serves with stale: true. */
  | "stale-within-window"
  /** Stale and past the staleness window: runs and refreshes. */
  | "stale-beyond-window"
  /** The current (or fill) watermark is unknown: fail closed, run uncached. */
  | "watermark-unknown"
  /** The current watermark is below the fill watermark: §5.1 monotonicity violated, fail closed. */
  | "watermark-regressed"
  /** The watermark advanced but the advance time was never observed (lost event): cannot prove the window, run. */
  | "advance-time-unknown"
  /** The advance time is in the future: the age comparison cannot be trusted, run. */
  | "clock-skew"
  /** realtime: a stale entry is never served, even inside the window. */
  | "realtime"
  /** no_cache: the cache is not read; run and refresh. */
  | "no-cache";

export interface StalenessDecision {
  /** "serve" the cached entry, or "run" the query (refreshing the entry). */
  action: "serve" | "run";
  /** True only when a stale entry serves inside the window; reported on the answer (§5.2 rule 2). */
  stale: boolean;
  reason: StalenessReason;
  /** The window that applied, seconds — the value answers report in `versions`. */
  stalenessWindowSeconds: number;
}

/**
 * The §5.2 staleness decision for one cached entry. Pure: every
 * uncertainty (unknown watermark, lost advance event, regressed
 * view, future advance time) resolves to "run", never to a serve
 * the rule cannot prove is inside its bound.
 */
export function evaluateStaleness(
  entry: StaleEntryFacts,
  context: StalenessContext,
  config: StalenessConfig = DEFAULT_STALENESS_CONFIG,
): StalenessDecision {
  const base = { stalenessWindowSeconds: config.stalenessWindowSeconds };

  if (context.noCache) {
    return { ...base, action: "run", stale: false, reason: "no-cache" };
  }

  if (entry.fillWatermark === null || context.currentWatermark === null) {
    // §5.2 rule 4: unknown watermark fails closed.
    return { ...base, action: "run", stale: false, reason: "watermark-unknown" };
  }

  if (context.currentWatermark < entry.fillWatermark) {
    return { ...base, action: "run", stale: false, reason: "watermark-regressed" };
  }

  if (context.currentWatermark === entry.fillWatermark) {
    return { ...base, action: "serve", stale: false, reason: "fresh" };
  }

  // The watermark has advanced past the entry: the entry is stale.
  if (context.realtime) {
    return { ...base, action: "run", stale: false, reason: "realtime" };
  }
  if (context.watermarkAdvancedAt === null) {
    return { ...base, action: "run", stale: false, reason: "advance-time-unknown" };
  }
  const ageSeconds = context.now - context.watermarkAdvancedAt;
  if (ageSeconds < 0) {
    return { ...base, action: "run", stale: false, reason: "clock-skew" };
  }
  return ageSeconds <= config.stalenessWindowSeconds
    ? { ...base, action: "serve", stale: true, reason: "stale-within-window" }
    : { ...base, action: "run", stale: false, reason: "stale-beyond-window" };
}

/**
 * The `versions` fragment an answer carries for this rule (§5.2
 * rule 3): the staleness window the answer was decided under, in
 * seconds. Shaped to merge into the §G versions envelope
 * (alongside A4's `corpus_watermark`) without renaming.
 */
export function stalenessVersionsFragment(
  config: StalenessConfig = DEFAULT_STALENESS_CONFIG,
): { staleness_window_seconds: number } {
  return { staleness_window_seconds: config.stalenessWindowSeconds };
}
