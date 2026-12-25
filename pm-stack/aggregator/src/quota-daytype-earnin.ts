// C4.3 criterion 3 — the earn-in comparison for the day-type and
// spike-day SHADOW records (#13259; C4 design §5, "An admitted
// adjustment must beat the unadjusted forecast in the S2 harness
// over the same history before it becomes the published forecast;
// until then it publishes as a shadow record and is scored
// alongside").
//
// What this scores: every shadow record the gatherer appended to
// quota-daytype-shadow.jsonl carries the v1 wall verbatim
// (`unadjusted.projectedWallAt`) beside the adjusted walls
// (`day_type.wallAt`, `spike_day.wallAt`). Each wall is scored
// against the realized outcome of the reset period the record was
// issued in, with the S2 harness's own rules
// (quota-forecast-accuracy.ts): the same series assembly
// (indexPercentRecords + pointsForWindow), the same period
// segmentation (segmentPeriods), the realized wall as the FIRST
// reading at/over 100% before the reset, a prediction as "the wall
// falls before the reset", outcomes tp/fp/fn/tn, and signed error
// projected − realized in minutes on true positives only.
//
// The comparison is PAIRED: an adjustment is compared with the
// unadjusted wall on exactly the records that carry that
// adjustment, so both sides see the same history. The verdict is
// deliberately conservative — an adjustment "beats" only when, on
// at least EARNIN_MIN_PAIRED_TP records where both walls were true
// positives, its median absolute wall error is strictly lower AND
// neither its precision nor its recall on the paired set is worse.
// Too few paired true positives is "insufficient", never a pass.
// Nothing here changes the published forecast; promotion is a
// separate, explicit step once a verdict is "beats".
//
// Honesty rules carried from the S2 harness:
// - A record whose period cannot be found, has no reset, or had
//   already walled when the record was issued is not scored, and
//   the reason is counted.
// - A period neither walled nor reset at asOf is open: unscored.
// - Nothing after asOf is read.
// - Consecutive shadow records inside one period are correlated
//   (one per gatherer tick); the counts describe the shadow stream
//   as published, not a thinned sample of it.
//
// Pure functions over plain values — no I/O, no clock reads. The
// CLI is scripts/quota-daytype-earnin.ts.

import {
  errorDistribution,
  indexPercentRecords,
  pointsForWindow,
  segmentPeriods,
  type ErrorDistribution,
  type ForecastOutcome,
} from "./quota-forecast-accuracy.ts";
import { canonicalShadowWindow, type DayTypeShadowRecord } from "./quota-daytype-adjustment.ts";
import type { PctPoint } from "./quota-analytics.ts";
import type { SnapshotRecord } from "./model.ts";

/** Paired true positives an adjustment needs before its error can
 * be compared at all. */
export const EARNIN_MIN_PAIRED_TP = 5;

export type EarninVariant = "unadjusted" | "day_type" | "spike_day";
export type EarninAdjustment = Exclude<EarninVariant, "unadjusted">;

export type EarninSkipReason = "no_series" | "no_period" | "no_reset" | "walled_at_issue" | "open" | "after_as_of";

export interface ScoredWall {
  outcome: ForecastOutcome;
  /** projected − realized wall, minutes; TP only. */
  errorMin: number | null;
}

export interface EarninFact {
  id: string;
  pool: string;
  serviceId: string;
  window: string;
  issuedAt: string;
  resetsAt: string;
  realizedWallAt: string | null;
  unadjusted: ScoredWall;
  day_type: ScoredWall | null;
  spike_day: ScoredWall | null;
}

export interface VariantSummary {
  scored: number;
  tp: number;
  fp: number;
  fn: number;
  tn: number;
  /** Null when no positive prediction was scored. */
  precision: number | null;
  /** Null when no realized wall was scored. */
  recall: number | null;
  wallError: ErrorDistribution | null;
}

export type EarninVerdict = "beats" | "does_not_beat" | "insufficient";

export interface AdjustmentComparison {
  adjustment: EarninAdjustment;
  /** Records carrying this adjustment that were scored. */
  pairedRecords: number;
  /** Records where both walls were true positives. */
  pairedTruePositives: number;
  unadjusted: VariantSummary;
  adjusted: VariantSummary;
  /** Error over the both-TP records only, for each side. */
  unadjustedPairedError: ErrorDistribution | null;
  adjustedPairedError: ErrorDistribution | null;
  verdict: EarninVerdict;
  reason: string;
}

export interface EarninReport {
  asOf: string;
  records: number;
  scored: number;
  skipped: Record<EarninSkipReason, number>;
  facts: EarninFact[];
  comparisons: AdjustmentComparison[];
}

function scoreWall(wallAt: string | null, resetMs: number, walledAt: number | null): ScoredWall {
  const wallMs = wallAt === null ? NaN : Date.parse(wallAt);
  const predicted = Number.isFinite(wallMs) && wallMs < resetMs;
  const outcome: ForecastOutcome = predicted ? (walledAt !== null ? "tp" : "fp") : walledAt !== null ? "fn" : "tn";
  const errorMin = outcome === "tp" && walledAt !== null ? (wallMs - walledAt) / 60_000 : null;
  return { outcome, errorMin };
}

function summarize(walls: readonly ScoredWall[]): VariantSummary {
  const count = (o: ForecastOutcome) => walls.filter((w) => w.outcome === o).length;
  const tp = count("tp");
  const fp = count("fp");
  const fn = count("fn");
  const tn = count("tn");
  const errors = walls.flatMap((w) => (w.errorMin === null ? [] : [w.errorMin]));
  return {
    scored: walls.length,
    tp,
    fp,
    fn,
    tn,
    precision: tp + fp > 0 ? tp / (tp + fp) : null,
    recall: tp + fn > 0 ? tp / (tp + fn) : null,
    wallError: errorDistribution(errors),
  };
}

/** Compare one adjustment with the unadjusted wall on the records
 * that carry it. */
export function compareAdjustment(facts: readonly EarninFact[], adjustment: EarninAdjustment): AdjustmentComparison {
  const paired = facts.filter((f) => f[adjustment] !== null);
  const unadjusted = summarize(paired.map((f) => f.unadjusted));
  const adjusted = summarize(paired.map((f) => f[adjustment] as ScoredWall));
  const bothTp = paired.filter((f) => f.unadjusted.outcome === "tp" && f[adjustment]?.outcome === "tp");
  const unadjustedPairedError = errorDistribution(bothTp.map((f) => f.unadjusted.errorMin as number));
  const adjustedPairedError = errorDistribution(bothTp.map((f) => (f[adjustment] as ScoredWall).errorMin as number));
  let verdict: EarninVerdict;
  let reason: string;
  if (bothTp.length < EARNIN_MIN_PAIRED_TP || !unadjustedPairedError || !adjustedPairedError) {
    verdict = "insufficient";
    reason = `${bothTp.length} paired true positive(s); at least ${EARNIN_MIN_PAIRED_TP} are needed to compare wall error`;
  } else {
    const errorBetter = adjustedPairedError.medianAbsMin < unadjustedPairedError.medianAbsMin;
    const notWorse = (a: number | null, u: number | null) => u === null || (a !== null && a >= u);
    const precisionOk = notWorse(adjusted.precision, unadjusted.precision);
    const recallOk = notWorse(adjusted.recall, unadjusted.recall);
    if (errorBetter && precisionOk && recallOk) {
      verdict = "beats";
      reason =
        `median |wall error| ${adjustedPairedError.medianAbsMin} min vs ${unadjustedPairedError.medianAbsMin} min ` +
        `over ${bothTp.length} paired true positives, precision and recall not worse`;
    } else {
      verdict = "does_not_beat";
      const why: string[] = [];
      if (!errorBetter) {
        why.push(
          `median |wall error| ${adjustedPairedError.medianAbsMin} min is not below ${unadjustedPairedError.medianAbsMin} min`,
        );
      }
      if (!precisionOk) why.push("precision is worse");
      if (!recallOk) why.push("recall is worse");
      reason = `${why.join("; ")} over ${bothTp.length} paired true positives`;
    }
  }
  return {
    adjustment,
    pairedRecords: paired.length,
    pairedTruePositives: bothTp.length,
    unadjusted,
    adjusted,
    unadjustedPairedError,
    adjustedPairedError,
    verdict,
    reason,
  };
}

/**
 * Score shadow records against the realized outcomes in the
 * snapshot series. `seriesFor` returns the S2 harness's points for
 * a record's service id and canonical window.
 */
export function scoreShadowRecords(args: {
  records: readonly DayTypeShadowRecord[];
  seriesFor: (serviceId: string, window: string) => readonly PctPoint[];
  asOfMs: number;
}): EarninReport {
  const { asOfMs } = args;
  const skipped: Record<EarninSkipReason, number> = {
    no_series: 0,
    no_period: 0,
    no_reset: 0,
    walled_at_issue: 0,
    open: 0,
    after_as_of: 0,
  };
  const facts: EarninFact[] = [];
  const periodCache = new Map<string, ReturnType<typeof segmentPeriods>>();
  let considered = 0;
  for (const r of args.records) {
    if (r.kind !== "daytype_shadow" || r.state !== "shadow") continue;
    considered++;
    const issuedMs = Date.parse(r.issued_at);
    if (!Number.isFinite(issuedMs) || issuedMs > asOfMs) {
      skipped.after_as_of++;
      continue;
    }
    const window = canonicalShadowWindow(r.subject.window);
    const cacheKey = `${r.subject.serviceId}|${window}`;
    let periods = periodCache.get(cacheKey);
    if (!periods) {
      const points = args.seriesFor(r.subject.serviceId, window).filter((p) => p.ts <= asOfMs);
      periods = segmentPeriods(points);
      periodCache.set(cacheKey, periods);
    }
    if (!periods.length) {
      skipped.no_series++;
      continue;
    }
    // The record's period: the earliest-resetting period that had
    // begun by issuance and resets after it.
    const candidates = periods.filter((p) => p.points.length > 0 && (p.points[0] as PctPoint).ts <= issuedMs);
    const open = candidates.filter((p) => p.resetMs === null || p.resetMs > issuedMs);
    const period = open.sort((a, b) => (a.resetMs ?? Infinity) - (b.resetMs ?? Infinity))[0];
    if (!period) {
      skipped.no_period++;
      continue;
    }
    if (period.resetMs === null || period.resetIso === null) {
      skipped.no_reset++;
      continue;
    }
    const resetMs = period.resetMs;
    const walled = period.points.find((p) => p.pct >= 100 && p.ts < resetMs);
    const walledAt = walled ? walled.ts : null;
    if (walledAt !== null && walledAt <= issuedMs) {
      skipped.walled_at_issue++;
      continue;
    }
    if (walledAt === null && resetMs > asOfMs) {
      skipped.open++;
      continue;
    }
    facts.push({
      id: r.id,
      pool: r.subject.pool,
      serviceId: r.subject.serviceId,
      window,
      issuedAt: r.issued_at,
      resetsAt: period.resetIso,
      realizedWallAt: walledAt !== null ? new Date(walledAt).toISOString() : null,
      unadjusted: scoreWall(r.unadjusted.projectedWallAt, resetMs, walledAt),
      day_type: r.day_type ? scoreWall(r.day_type.wallAt, resetMs, walledAt) : null,
      spike_day: r.spike_day ? scoreWall(r.spike_day.wallAt, resetMs, walledAt) : null,
    });
  }
  return {
    asOf: new Date(asOfMs).toISOString(),
    records: considered,
    scored: facts.length,
    skipped,
    facts,
    comparisons: [compareAdjustment(facts, "day_type"), compareAdjustment(facts, "spike_day")],
  };
}

/** The S2 harness's series lookup over a snapshot store. */
export function seriesFromSnapshots(
  records: readonly SnapshotRecord[],
): (serviceId: string, window: string) => PctPoint[] {
  const { index } = indexPercentRecords(records);
  return (serviceId, window) => pointsForWindow(index, serviceId, window);
}

function pct(n: number | null): string {
  return n === null ? "—" : `${(n * 100).toFixed(1)}%`;
}

function err(d: ErrorDistribution | null): string {
  return d === null ? "—" : `${d.medianAbsMin} / ${d.p90AbsMin} (n=${d.count})`;
}

export function renderEarninReport(report: EarninReport): string {
  const lines: string[] = [];
  lines.push(`# C4.3 earn-in: adjusted vs unadjusted walls (as of ${report.asOf})`);
  lines.push("");
  lines.push(
    `${report.records} shadow records with an adjustment; ${report.scored} scored. Skipped: ` +
      Object.entries(report.skipped)
        .map(([k, v]) => `${k} ${v}`)
        .join(", ") +
      ".",
  );
  lines.push("");
  lines.push(
    "| adjustment | paired records | paired TPs | precision (unadj → adj) | recall (unadj → adj) | median/p90 abs error, paired TPs, min (unadj → adj) | verdict |",
  );
  lines.push("| --- | --- | --- | --- | --- | --- | --- |");
  for (const c of report.comparisons) {
    lines.push(
      `| ${c.adjustment} | ${c.pairedRecords} | ${c.pairedTruePositives} | ` +
        `${pct(c.unadjusted.precision)} → ${pct(c.adjusted.precision)} | ` +
        `${pct(c.unadjusted.recall)} → ${pct(c.adjusted.recall)} | ` +
        `${err(c.unadjustedPairedError)} → ${err(c.adjustedPairedError)} | ${c.verdict} |`,
    );
  }
  lines.push("");
  for (const c of report.comparisons) lines.push(`- **${c.adjustment}:** ${c.verdict} — ${c.reason}.`);
  lines.push("");
  return lines.join("\n");
}
