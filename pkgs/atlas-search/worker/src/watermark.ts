/**
 * Corpus watermark keeper (#18630, slice A4 of #9092; design
 * doc/2026-12-02T23-02-56Z_design_atlas_search_v1_9092 §5.1).
 *
 * `corpus_watermark` is a monotonic integer the staging promote gate
 * increments whenever a promote lands new or changed chunks in a
 * served shard. The service reads it at start and on shard refresh
 * and returns it on each response as `versions.corpus_watermark`.
 * The Worker's half of that contract lives here and in
 * watermark_do.ts: the Worker keeps the highest value it has seen in
 * a single coordinating Durable Object, and a lower value reaching
 * the Worker is ignored and logged (§5.1 monotonicity).
 *
 * This module is the pure core: the monotonic apply, the validation
 * of an incoming value, and the extraction of the field from a
 * service answer. The DO (watermark_do.ts) is the thin durable
 * shell around applyWatermark. Consumers of the kept value: the
 * §5.2 staleness rule (#18631, src/staleness.ts) reads it as its
 * current watermark, and #10154 / #10166 name this issue as the
 * publisher they depend on.
 */

/** The one coordinating DO instance's name: there is exactly one keeper per deployment. */
export const WATERMARK_COORDINATOR_NAME = "corpus";

/** A corpus watermark is a non-negative safe integer; anything else is not a watermark. */
export function isCorpusWatermark(value: unknown): value is number {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0;
}

export type WatermarkOutcome =
  /** The incoming value is higher than the stored one (or the first seen): stored. */
  | "advanced"
  /** The incoming value equals the stored one: nothing changes. */
  | "unchanged"
  /** The incoming value is lower than the stored one: ignored (§5.1), and logged by the caller. */
  | "ignored-lower"
  /** The incoming value is not a corpus watermark at all: ignored. */
  | "rejected";

export interface WatermarkApply {
  /** The value the keeper holds after the apply (the incoming value only when it advanced). */
  value: number | null;
  outcome: WatermarkOutcome;
}

/**
 * The monotonic apply (§5.1): the keeper holds the highest value it
 * has seen. A lower value never moves it backwards; an invalid value
 * never moves it at all.
 */
export function applyWatermark(current: number | null, incoming: unknown): WatermarkApply {
  if (!isCorpusWatermark(incoming)) return { value: current, outcome: "rejected" };
  if (current === null || incoming > current) return { value: incoming, outcome: "advanced" };
  if (incoming === current) return { value: current, outcome: "unchanged" };
  return { value: current, outcome: "ignored-lower" };
}

/**
 * Extract `versions.corpus_watermark` from a search answer. The
 * service result rides inside the Worker's envelope as `result`, and
 * the §G envelope carries `versions` on the result; a top-level
 * `versions` on the payload itself is also accepted so the keeper
 * works whichever surface produced the answer. Returns null when no
 * valid watermark is present — absence is not an observation.
 */
export function extractCorpusWatermark(payload: unknown): number | null {
  if (typeof payload !== "object" || payload === null || Array.isArray(payload)) return null;
  const outer = payload as Record<string, unknown>;
  const fromVersions = (v: unknown): number | null => {
    if (typeof v !== "object" || v === null || Array.isArray(v)) return null;
    const w = (v as Record<string, unknown>).corpus_watermark;
    return isCorpusWatermark(w) ? w : null;
  };
  const direct = fromVersions(outer.versions);
  if (direct !== null) return direct;
  if (typeof outer.result === "object" && outer.result !== null && !Array.isArray(outer.result)) {
    return fromVersions((outer.result as Record<string, unknown>).versions);
  }
  return null;
}

/**
 * Best-effort observation: extract the watermark from a search
 * answer and hand it to the coordinating DO. Observation never
 * fails a search — every error is swallowed — because the keeper is
 * a freshness input, not part of the answer's correctness. Returns
 * the observed value, or null when the answer carried none or the
 * hand-off failed.
 */
export async function observeCorpusWatermark(
  coordinator: DurableObjectNamespace,
  payload: unknown,
): Promise<number | null> {
  const watermark = extractCorpusWatermark(payload);
  if (watermark === null) return null;
  try {
    const stub = coordinator.get(coordinator.idFromName(WATERMARK_COORDINATOR_NAME));
    await stub.fetch("https://do/observe", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ corpus_watermark: watermark }),
    });
  } catch {
    return null;
  }
  return watermark;
}
