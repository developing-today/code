export const CANONICAL_TRIAL_TIERS = ["low", "medium", "high"] as const;

export type CanonicalTrialTier = (typeof CANONICAL_TRIAL_TIERS)[number];
export type CoverageStatus =
  | "not-tried"
  | "scheduled"
  | "active"
  | "measured"
  | "inconclusive"
  | "ineligible"
  | "retired";
export type CoverageEvidenceStatus = Exclude<
  CoverageStatus,
  "not-tried" | "ineligible" | "retired"
>;

/** Exact D1 identity for one consumer-pool tier/member/door leaf. */
export interface TrialCoverageIdentity {
  pool: string;
  canonicalTier: CanonicalTrialTier;
  provider: string;
  door: string;
  model: string;
  /** Exact native variant from the provider/door mapping; null means unknown. */
  nativeVariant: string | null;
}

/** Current D1 catalog cell plus eligibility and trial-planning facts. */
export interface TrialCoverageCell extends TrialCoverageIdentity {
  eligible: boolean;
  eligibilityReason?: string;
  /** Fraction of attempts walled in the stated coverage window, or null if unknown. */
  wallRate: number | null;
  /** D3 change_marker IDs attached to this provider/model/variant cell. */
  changeMarkerIds: readonly string[];
  retired?: boolean;
  suspectedDominated?: boolean;
  variantChanged?: boolean;
}

/** One append-only trial result projected onto a D1 coverage cell. */
export interface TrialEvidence extends TrialCoverageIdentity {
  status: CoverageEvidenceStatus;
  attempts: number;
  outcomeLabels: number;
  knownCostObservations: number;
  unknownCostObservations: number;
  lastEvidenceAt: string | null;
}

export interface TrialCoverageRow extends TrialCoverageIdentity {
  status: CoverageStatus;
  eligible: boolean;
  exclusionReason: string | null;
  wallRate: number | null;
  changeMarkerIds: readonly string[];
  attempts: number;
  outcomeLabels: number;
  missingOutcomes: number;
  knownCostObservations: number;
  unknownCostObservations: number;
  lastEvidenceAt: string | null;
  suspectedDominated: boolean;
  variantChanged: boolean;
}

export interface TrialCoverageCandidate {
  cellKey: string;
  model: string;
  priority: number;
  reason: string;
}

export interface TrialCoverageReport {
  cells: TrialCoverageRow[];
  eligibleDenominator: number;
  testedEligibleCells: number;
  candidates: TrialCoverageCandidate[];
}

/** Stable tuple encoding: provider/model/variant strings are never normalized or merged. */
export function coverageCellKey(cell: TrialCoverageIdentity): string {
  return JSON.stringify([
    cell.pool,
    cell.canonicalTier,
    cell.provider,
    cell.door,
    cell.model,
    cell.nativeVariant,
  ]);
}

/** Deterministic key order: plain code-unit comparison. localeCompare
 * is locale-dependent and, under ICU collation, orders a suffixed
 * variant ("...-1107") before its base variant; the coverage oracle
 * requires a stable order that is identical on every machine, with a
 * base identity before its suffixed variants. */
function compareCellKeys(a: string, b: string): number {
  return a < b ? -1 : a > b ? 1 : 0;
}

function requireLabel(value: string, field: string): void {
  if (value.trim() === "")
    throw new Error(`${field} must be a non-empty string`);
}

function validateIdentity(cell: TrialCoverageIdentity): void {
  requireLabel(cell.pool, "pool");
  requireLabel(cell.provider, "provider");
  requireLabel(cell.door, "door");
  requireLabel(cell.model, "model");
  if (!CANONICAL_TRIAL_TIERS.includes(cell.canonicalTier)) {
    throw new Error(
      `unsupported canonical tier: ${String(cell.canonicalTier)}`,
    );
  }
  if (cell.nativeVariant !== null)
    requireLabel(cell.nativeVariant, "nativeVariant");
}

function validateCount(value: number, field: string): void {
  if (!Number.isSafeInteger(value) || value < 0)
    throw new Error(`${field} must be a non-negative safe integer`);
}

function priorityFor(
  cell: TrialCoverageCell,
  status: CoverageStatus,
): Omit<TrialCoverageCandidate, "cellKey"> | null {
  if (
    !cell.eligible ||
    cell.retired ||
    (cell.wallRate !== null && cell.wallRate >= 1)
  )
    return null;
  if (status === "not-tried")
    return { priority: 1, reason: "safe model never tried" };
  if (
    (cell.canonicalTier === "low" || cell.canonicalTier === "high") &&
    status !== "measured"
  ) {
    return { priority: 2, reason: "low/high tier lacks measured support" };
  }
  if (cell.suspectedDominated)
    return { priority: 3, reason: "suspected dominated candidate" };
  if (cell.variantChanged)
    return { priority: 4, reason: "variant identity changed" };
  return null;
}

/**
 * Build a deterministic, read-only coverage projection from the exact D1
 * catalog identities and D3-sourced evidence. Candidate ordering is a report
 * only; callers never route traffic from this function.
 */
export function buildTrialCoverage(
  catalog: readonly TrialCoverageCell[],
  evidence: readonly TrialEvidence[],
  options: { lastSelectedCellKey?: string | null } = {},
): TrialCoverageReport {
  const cellsByKey = new Map<string, TrialCoverageCell>();
  for (const cell of catalog) {
    validateIdentity(cell);
    if (
      cell.wallRate !== null &&
      (!Number.isFinite(cell.wallRate) ||
        cell.wallRate < 0 ||
        cell.wallRate > 1)
    ) {
      throw new Error("wallRate must be a fraction between 0 and 1, or null");
    }
    const key = coverageCellKey(cell);
    const existing = cellsByKey.get(key);
    if (existing && JSON.stringify(existing) !== JSON.stringify(cell)) {
      throw new Error(`conflicting catalog cells for ${key}`);
    }
    cellsByKey.set(key, cell);
  }

  const evidenceByKey = new Map<string, TrialEvidence[]>();
  for (const item of evidence) {
    validateIdentity(item);
    for (const [field, value] of Object.entries({
      attempts: item.attempts,
      outcomeLabels: item.outcomeLabels,
      knownCostObservations: item.knownCostObservations,
      unknownCostObservations: item.unknownCostObservations,
    })) {
      validateCount(value, field);
    }
    if (item.outcomeLabels > item.attempts)
      throw new Error("outcomeLabels cannot exceed attempts");
    if (
      item.knownCostObservations + item.unknownCostObservations >
      item.attempts
    ) {
      throw new Error("cost observations cannot exceed attempts");
    }
    if (
      item.lastEvidenceAt !== null &&
      !Number.isFinite(Date.parse(item.lastEvidenceAt))
    ) {
      throw new Error("lastEvidenceAt must be an ISO timestamp or null");
    }
    const key = coverageCellKey(item);
    if (!cellsByKey.has(key))
      throw new Error(`trial evidence has no matching catalog cell: ${key}`);
    const rows = evidenceByKey.get(key) ?? [];
    rows.push(item);
    evidenceByKey.set(key, rows);
  }

  const rows = [...cellsByKey.entries()]
    .map(
      ([key, cell]): {
        key: string;
        row: TrialCoverageRow;
        candidate: TrialCoverageCandidate | null;
      } => {
        const facts = evidenceByKey.get(key) ?? [];
        const has = (status: CoverageEvidenceStatus): boolean =>
          facts.some((fact) => fact.status === status);
        const status: CoverageStatus = cell.retired
          ? "retired"
          : !cell.eligible || (cell.wallRate !== null && cell.wallRate >= 1)
            ? "ineligible"
            : has("active")
              ? "active"
              : has("scheduled")
                ? "scheduled"
                : has("measured")
                  ? "measured"
                  : has("inconclusive")
                    ? "inconclusive"
                    : "not-tried";
        const attempts = facts.reduce((sum, fact) => sum + fact.attempts, 0);
        const outcomeLabels = facts.reduce(
          (sum, fact) => sum + fact.outcomeLabels,
          0,
        );
        const knownCostObservations = facts.reduce(
          (sum, fact) => sum + fact.knownCostObservations,
          0,
        );
        const unknownCostObservations = facts.reduce(
          (sum, fact) => sum + fact.unknownCostObservations,
          0,
        );
        const lastEvidenceAt =
          facts
            .map((fact) => fact.lastEvidenceAt)
            .filter((at): at is string => at !== null)
            .sort((a, b) => Date.parse(b) - Date.parse(a))[0] ?? null;
        const exclusionReason =
          status === "retired"
            ? (cell.eligibilityReason ?? "cell retired")
            : status === "ineligible"
              ? (cell.eligibilityReason ??
                (cell.eligible
                  ? "provider is 100% walled in the coverage window"
                  : "cell is ineligible under current policy"))
              : null;
        const row: TrialCoverageRow = {
          pool: cell.pool,
          canonicalTier: cell.canonicalTier,
          provider: cell.provider,
          door: cell.door,
          model: cell.model,
          nativeVariant: cell.nativeVariant,
          status,
          eligible: status !== "ineligible" && status !== "retired",
          exclusionReason,
          wallRate: cell.wallRate,
          changeMarkerIds: [...cell.changeMarkerIds].sort(),
          attempts,
          outcomeLabels,
          missingOutcomes: Math.max(0, attempts - outcomeLabels),
          knownCostObservations,
          unknownCostObservations,
          lastEvidenceAt,
          suspectedDominated: cell.suspectedDominated ?? false,
          variantChanged: cell.variantChanged ?? false,
        };
        const priority = priorityFor(cell, status);
        return {
          key,
          row,
          candidate: priority
            ? { cellKey: key, model: cell.model, ...priority }
            : null,
        };
      },
    )
    .sort((a, b) => compareCellKeys(a.key, b.key));

  const candidatesByPriority = new Map<number, TrialCoverageCandidate[]>();
  for (const { candidate } of rows) {
    if (!candidate) continue;
    const band = candidatesByPriority.get(candidate.priority) ?? [];
    band.push(candidate);
    candidatesByPriority.set(candidate.priority, band);
  }
  const candidates: TrialCoverageCandidate[] = [];
  for (const priority of [...candidatesByPriority.keys()].sort(
    (a, b) => a - b,
  )) {
    const band = (candidatesByPriority.get(priority) ?? []).sort((a, b) =>
      compareCellKeys(a.cellKey, b.cellKey),
    );
    const cursor = options.lastSelectedCellKey
      ? band.findIndex(
          (candidate) => candidate.cellKey === options.lastSelectedCellKey,
        )
      : -1;
    if (cursor < 0) {
      candidates.push(...band);
      continue;
    }
    candidates.push(...band.slice(cursor + 1), ...band.slice(0, cursor + 1));
  }
  const cells = rows.map(({ row }) => row);
  return {
    cells,
    eligibleDenominator: cells.filter((row) => row.eligible).length,
    testedEligibleCells: cells.filter((row) => row.eligible && row.attempts > 0)
      .length,
    candidates,
  };
}
