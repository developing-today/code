// AA dataset-version index and per-batch cache shape (#3302).
//
// The selectable versions come from ainventory.sources rows with
// kind='drive-workbook' — the complete register. ingest_batches is optional
// metadata: recent workbook rows have no matching row, so a missing join
// must never hide a batch.
//
// Carriers of the same workbook (re-imports with different timestamps) are
// collapsed only when a stable fingerprint of the batch-bound semantic data
// matches. source_ref, inserted_counts, names and timestamps are NOT dedupe
// keys: the packet records repeated refs/count metadata that do not imply
// identical content.
import { createHash } from "node:crypto";
import type { AaBatchSummary, AaSection } from "./model.ts";
import { isBatchUuid } from "./aa-batch-sql.ts";

/** One raw ainventory.sources workbook row (AA_BATCH_INDEX_SQL shape). */
export interface AaBatchIndexRow {
  importBatch: string;
  name: string | null;
  importedAt: string | null;
  driveModifiedAt: string | null;
  ranAt: string | null;
  insertedCounts: Record<string, number> | null;
}

/** The on-disk shape of one cached batch payload. */
export interface AaBatchCacheEntry {
  batch: string;
  configFingerprint: string;
  fingerprint: string;
  /** sha256 of the current-price overlay the section was built
   * with (aaPricesFingerprint). Absent/null on entries written
   * before the overlay was validity-keyed; such entries are
   * treated as stale and rebuilt. */
  pricesFingerprint?: string | null;
  /** Current-measurement fingerprint and query scope used to build the
   * configs/CAI sections. Latest is current; historical batches are as-of. */
  measurementsFingerprint?: string | null;
  measurementsScope?: "current" | "as-of";
  /** aaPayloadSql revision the section was built with
   * (AA_PAYLOAD_SQL_REVISION in aa-batch-sql.ts). Absent on entries
   * written before the revision was stamped; the collector reads those
   * as revision 0 and rebuilds them when the SQL semantics have moved
   * on (#8817). */
  sqlRevision?: number;
  builtAt: string;
  section: AaSection;
}

function str(v: unknown): string | null {
  return typeof v === "string" && v !== "" ? v : null;
}

function counts(v: unknown): Record<string, number> | null {
  if (typeof v !== "object" || v === null || Array.isArray(v)) return null;
  const out: Record<string, number> = {};
  for (const [k, n] of Object.entries(v)) {
    if (typeof n === "number" && Number.isFinite(n)) out[k] = n;
  }
  return Object.keys(out).length > 0 ? out : null;
}

/**
 * Parse AA_BATCH_INDEX_SQL's `batches` array. Rows without a uuid batch id
 * are dropped; everything else is optional metadata. Sorted newest first.
 */
export function parseBatchIndex(raw: unknown): AaBatchIndexRow[] {
  if (!Array.isArray(raw)) return [];
  const rows: AaBatchIndexRow[] = [];
  const seen = new Set<string>();
  for (const entry of raw) {
    if (typeof entry !== "object" || entry === null) continue;
    const r = entry as Record<string, unknown>;
    const importBatch = str(r.importBatch);
    if (!importBatch || !isBatchUuid(importBatch) || seen.has(importBatch)) continue;
    seen.add(importBatch);
    rows.push({
      importBatch,
      name: str(r.name),
      importedAt: str(r.importedAt),
      driveModifiedAt: str(r.driveModifiedAt),
      ranAt: str(r.ranAt),
      insertedCounts: counts(r.insertedCounts),
    });
  }
  return rows.sort((a, b) => (b.importedAt ?? "").localeCompare(a.importedAt ?? ""));
}

/** Join D1's authoritative source register with optional Turso payload metadata. */
export function mergeAinventoryBatchIndex(sources: unknown, ingestMetadata: unknown): AaBatchIndexRow[] {
  if (!Array.isArray(sources)) throw new Error("fleet-config returned a malformed ainventory source list");
  if (!Array.isArray(ingestMetadata)) throw new Error("Turso returned malformed AA ingest metadata");
  const metadataByBatch = new Map<string, Record<string, unknown>>();
  for (const entry of ingestMetadata) {
    if (typeof entry !== "object" || entry === null) continue;
    const row = entry as Record<string, unknown>;
    const id = str(row.importBatch);
    if (!id || !isBatchUuid(id)) continue;
    let insertedCounts: unknown = row.insertedCounts;
    if (typeof insertedCounts === "string") {
      try { insertedCounts = JSON.parse(insertedCounts); } catch { insertedCounts = null; }
    }
    metadataByBatch.set(id, { ranAt: row.ranAt, insertedCounts });
  }
  return parseBatchIndex(sources.map((entry) => {
    if (typeof entry !== "object" || entry === null) return entry;
    const row = entry as Record<string, unknown>;
    const id = str(row.importBatch);
    return { ranAt: null, insertedCounts: null, ...row, ...(id ? metadataByBatch.get(id) : {}) };
  }));
}

/**
 * Fingerprint of the current-price overlay (v_current_prices) a
 * section was built with. Prices are NOT batch-bound data — the
 * page presents them as the current overlay — so they stay out of
 * aaBatchFingerprint (batch identity) and carry their own validity
 * key instead: when the live overlay changes, every cached
 * section's prices (and its price-derived catalog) are stale and
 * the cache must rebuild, however fresh its batch data and config
 * still are. Rows are normalized to the AaPrice field set and
 * sorted, so a raw payload row and a parsed section price hash
 * identically.
 */
export function aaPricesFingerprint(prices: unknown): string {
  const rows = Array.isArray(prices) ? prices : [];
  const numOrNull = (v: unknown): number | null => (typeof v === "number" && Number.isFinite(v) ? v : null);
  const norm = rows
    .map((p) => {
      const r = (p ?? {}) as Record<string, unknown>;
      return {
        modelName: str(r.modelName),
        inputPer1M: numOrNull(r.inputPer1M),
        outputPer1M: numOrNull(r.outputPer1M),
        cacheReadPer1M: numOrNull(r.cacheReadPer1M),
        cacheWritePer1M: numOrNull(r.cacheWritePer1M),
        contextMinTokens: numOrNull(r.contextMinTokens),
        contextMaxTokens: numOrNull(r.contextMaxTokens),
        windowKind: str(r.windowKind),
      };
    })
    .sort((a, b) => canonicalJson(a).localeCompare(canonicalJson(b)));
  return createHash("sha256").update(canonicalJson(norm)).digest("hex");
}

/** Human label: import date plus a shortened workbook name. */
export function batchLabel(row: Pick<AaBatchIndexRow, "name" | "importedAt" | "driveModifiedAt">): string {
  const date = (row.importedAt ?? row.driveModifiedAt ?? "").slice(0, 10);
  const name = row.name?.trim() ?? "";
  const short = name.length > 46 ? `${name.slice(0, 45)}…` : name;
  if (date && short) return `${date} · ${short}`;
  return date || short || "unnamed workbook";
}

/** Stable JSON: object keys sorted at every level. */
export function canonicalJson(value: unknown): string {
  if (Array.isArray(value)) return `[${value.map(canonicalJson).join(",")}]`;
  if (typeof value === "object" && value !== null) {
    const entries = Object.entries(value as Record<string, unknown>)
      .filter(([, v]) => v !== undefined)
      .sort(([a], [b]) => a.localeCompare(b));
    return `{${entries.map(([k, v]) => `${JSON.stringify(k)}:${canonicalJson(v)}`).join(",")}}`;
  }
  return JSON.stringify(value) ?? "null";
}

/**
 * Fingerprint of the batch-bound semantic data only. `prices` is the
 * non-batch v_current_prices overlay and source timestamps are carrier
 * identity, so neither takes part. Two batches with the same fingerprint
 * render the same tables/charts and are offered once.
 */
export function aaBatchFingerprint(raw: {
  rankings?: unknown;
  thresholds?: unknown;
  configs?: unknown;
  testRunRows?: unknown;
  cai?: unknown;
  sources?: unknown;
}): string {
  const sources = Array.isArray(raw.sources)
    ? raw.sources.map((s) => {
        const r = (s ?? {}) as Record<string, unknown>;
        return { name: str(r.name), kind: str(r.kind) };
      })
    : [];
  const semantic = {
    rankings: raw.rankings ?? [],
    thresholds: raw.thresholds ?? [],
    configs: raw.configs ?? [],
    testRunRows: raw.testRunRows ?? [],
    cai: raw.cai ?? [],
    sources,
  };
  return createHash("sha256").update(canonicalJson(semantic)).digest("hex");
}

/**
 * Turn the index + known cache fingerprints into the section's selector
 * list. Newest first; a carrier whose fingerprint matches an already-kept
 * entry is dropped. Null fingerprints (not built yet) are never collapsed
 * because identity is unproven.
 */
export function summarizeBatches(
  rows: AaBatchIndexRow[],
  cache: Map<string, { fingerprint: string | null; cached: boolean }>,
): AaBatchSummary[] {
  const kept: AaBatchSummary[] = [];
  const seen = new Set<string>();
  for (const row of rows) {
    const meta = cache.get(row.importBatch);
    const fingerprint = meta?.fingerprint ?? null;
    if (fingerprint && seen.has(fingerprint)) continue;
    if (fingerprint) seen.add(fingerprint);
    kept.push({
      importBatch: row.importBatch,
      name: row.name,
      importedAt: row.importedAt,
      driveModifiedAt: row.driveModifiedAt,
      ranAt: row.ranAt,
      insertedCounts: row.insertedCounts,
      label: batchLabel(row),
      fingerprint,
      cached: meta?.cached ?? false,
      latest: kept.length === 0,
    });
  }
  // Only presentation changes here. A label collision is not evidence that
  // two imports carry identical data; the fingerprint rule above decides that.
  const baseCounts = new Map<string, number>();
  for (const { label } of kept) baseCounts.set(label, (baseCounts.get(label) ?? 0) + 1);
  const used = new Set(baseCounts.keys());
  // Assign tie-breaker labels by stable batch ID, not query order. Sort a
  // shallow copy so the ordering and selected/latest identity are unchanged.
  const collisions = kept.filter((batch) => baseCounts.get(batch.label) !== 1);
  collisions.sort((a, b) => (a.importBatch < b.importBatch ? -1 : a.importBatch > b.importBatch ? 1 : 0));
  collisions.forEach((batch, index) => {
    const time = batch.importedAt ? Date.parse(batch.importedAt) : NaN;
    const imported = Number.isFinite(time) ? new Date(time).toISOString() : "unknown import time";
    const counts = Object.entries(batch.insertedCounts ?? {});
    counts.sort(([a], [b]) => a.localeCompare(b));
    const rows = counts.map(([table, count]) => `${table}: ${count}`).join(", ");
    const detail = `${batch.label} · ${imported}${rows ? ` · ${rows}` : ""}`;
    let label = detail;
    // Exact timestamp/count ties and missing metadata still need unique labels.
    for (let suffix = index + 1; used.has(label); suffix++) label = `${detail} · import ${suffix}`;
    used.add(label);
    batch.label = label;
  });
  return kept;
}

/** The per-batch cache filename; uuids only, so the name is path-safe. */
export function aaCacheFileName(batch: string): string {
  if (!isBatchUuid(batch)) throw new Error("aa cache: invalid batch uuid");
  return `aa-batch-${batch}.json`;
}

/** Structural check for a cached payload file. */
export function isAaBatchCacheEntry(v: unknown): v is AaBatchCacheEntry {
  if (typeof v !== "object" || v === null) return false;
  const e = v as Partial<AaBatchCacheEntry>;
  return (
    typeof e.batch === "string" &&
    isBatchUuid(e.batch) &&
    typeof e.configFingerprint === "string" &&
    typeof e.fingerprint === "string" &&
    (e.pricesFingerprint === undefined || e.pricesFingerprint === null || typeof e.pricesFingerprint === "string") &&
    (e.measurementsFingerprint === undefined ||
      e.measurementsFingerprint === null ||
      typeof e.measurementsFingerprint === "string") &&
    (e.measurementsScope === undefined || e.measurementsScope === "current" || e.measurementsScope === "as-of") &&
    (e.sqlRevision === undefined || typeof e.sqlRevision === "number") &&
    typeof e.builtAt === "string" &&
    typeof e.section === "object" &&
    e.section !== null
  );
}
