export type CoverageSlot = "baseline" | "current" | "weekly";

/** One agg_coverage_reports row: a file slot with its report stamp
 * and the file's fixed rotation anchor riding on it (migration
 * 20261129_0006). */
export interface CoverageReportRow {
  slot: CoverageSlot;
  generatedAt: string;
  anchorAt: string | null;
}

/** One agg_coverage_repos row, keyed under its report slot. Counts
 * are non-negative integers, or null when that count's query failed
 * ("unavailable, not zero", #3992). */
export interface CoverageRepoRow {
  slot: CoverageSlot;
  repo: string;
  openIssues: number | null;
  gateNow: number | null;
  gateNext: number | null;
  staleOpenIssues: number | null;
  staleIssuesCollectedAt: string | null;
  staleIssuesError: string | null;
  poolItems: number | null;
  poolUnsetStatus: number | null;
  poolUnsetArea: number | null;
}

export interface CoverageSnapshot {
  reports: CoverageReportRow[];
  repos: CoverageRepoRow[];
}

/** Backfill and the later live writer share this narrow remote contract. */
export interface CoverageRemote {
  loadAll(): Promise<CoverageSnapshot>;
  insertReports(rows: readonly CoverageReportRow[]): Promise<void>;
  insertRepos(rows: readonly CoverageRepoRow[]): Promise<void>;
}

export interface CoverageBackfillReport {
  mode: "dry-run" | "apply";
  sourceCount: number;
  sourceRepoCount: number;
  alreadyPresent: number;
  reposAlreadyPresent: number;
  imported: number;
  reposImported: number;
  conflictingSlots: string[];
  conflictingRepoKeys: string[];
  verified: boolean;
}

const SLOTS: readonly CoverageSlot[] = ["baseline", "current", "weekly"];

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function normalizedInstant(value: unknown, what: string): string {
  if (typeof value !== "string") throw new Error(`${what} is not a timestamp string`);
  const epoch = Date.parse(value);
  if (!Number.isFinite(epoch)) throw new Error(`${what} is not parseable`);
  return new Date(epoch).toISOString();
}

function optionalInstant(value: unknown, what: string): string | null {
  if (value === undefined || value === null) return null;
  return normalizedInstant(value, what);
}

/** One census count as the collector emits it (#3992): a non-negative
 * integer, or null when that count's query failed. A missing field is
 * not a count the file carries, so it is refused rather than defaulted. */
function censusCount(row: Record<string, unknown>, field: string, what: string): number | null {
  const value = row[field];
  if (value === null) return null;
  if (typeof value !== "number" || !Number.isInteger(value) || value < 0) {
    throw new Error(`invalid ${what}: ${field} must be a non-negative integer or null`);
  }
  return value;
}

function parseReport(
  value: unknown,
  slot: CoverageSlot,
  anchorAt: string | null,
): { report: CoverageReportRow; repos: CoverageRepoRow[] } {
  if (!isRecord(value)) throw new Error(`coverage ${slot} report must be an object or null`);
  const generatedAt = normalizedInstant(value.generatedAt, `coverage ${slot} generatedAt`);
  if (!Array.isArray(value.repos)) throw new Error(`coverage ${slot} report must have a repos array`);

  const repos: CoverageRepoRow[] = [];
  const seen = new Set<string>();
  for (const [index, candidate] of value.repos.entries()) {
    const what = `coverage ${slot} repo at row ${index}`;
    if (!isRecord(candidate)) throw new Error(`invalid ${what}: expected an object`);
    const repo = candidate.repo;
    if (typeof repo !== "string" || repo.trim() === "")
      throw new Error(`invalid ${what}: repo must be a non-empty string`);
    if (seen.has(repo)) throw new Error(`duplicate coverage repo key ${JSON.stringify(`${slot}/${repo}`)}`);
    seen.add(repo);
    const openIssues = censusCount(candidate, "openIssues", what);
    const gateNow = censusCount(candidate, "gateNow", what);
    const gateNext = censusCount(candidate, "gateNext", what);
    // The gate-vs-total ordering the reader states (isRepoCensus):
    // decidable only when both sides were actually counted.
    if (gateNow !== null && openIssues !== null && gateNow > openIssues) {
      throw new Error(`invalid ${what}: gateNow exceeds openIssues`);
    }
    if (gateNext !== null && openIssues !== null && gateNext > openIssues) {
      throw new Error(`invalid ${what}: gateNext exceeds openIssues`);
    }
    if (
      candidate.staleIssuesError !== undefined &&
      candidate.staleIssuesError !== null &&
      typeof candidate.staleIssuesError !== "string"
    ) {
      throw new Error(`invalid ${what}: staleIssuesError must be a string or null`);
    }
    repos.push({
      slot,
      repo,
      openIssues,
      gateNow,
      gateNext,
      staleOpenIssues: censusCount(candidate, "staleOpenIssues", what),
      staleIssuesCollectedAt: optionalInstant(candidate.staleIssuesCollectedAt, `${what} staleIssuesCollectedAt`),
      staleIssuesError: typeof candidate.staleIssuesError === "string" ? candidate.staleIssuesError : null,
      poolItems: censusCount(candidate, "poolItems", what),
      poolUnsetStatus: censusCount(candidate, "poolUnsetStatus", what),
      poolUnsetArea: censusCount(candidate, "poolUnsetArea", what),
    });
  }
  return { report: { slot, generatedAt, anchorAt }, repos };
}

/** Parse without the coverage store's missing/corrupt-reads-as-null
 * recovery behavior: a backfill either imports the whole file
 * faithfully or refuses it. */
export function parseCoverageBackfillFile(value: unknown): CoverageSnapshot {
  if (!isRecord(value)) {
    throw new Error("coverage file must be an object envelope");
  }
  if (!("current" in value) || value.current === null || value.current === undefined) {
    throw new Error("coverage file must carry a current report");
  }
  if (!("baseline" in value)) {
    throw new Error("coverage file must carry a baseline slot (a report or null)");
  }
  const anchorAt = optionalInstant(value.anchorAt, "coverage anchorAt");

  const reports: CoverageReportRow[] = [];
  const repos: CoverageRepoRow[] = [];
  for (const slot of SLOTS) {
    const slotValue = value[slot];
    if (slotValue === null || slotValue === undefined) {
      if (slot === "current") throw new Error("coverage file must carry a current report");
      continue;
    }
    const parsed = parseReport(slotValue, slot, anchorAt);
    reports.push(parsed.report);
    repos.push(...parsed.repos);
  }
  return { reports, repos };
}

function repoKey(row: CoverageRepoRow): string {
  return `${row.slot}/${row.repo}`;
}

function canonicalReport(row: CoverageReportRow): string {
  return JSON.stringify({
    slot: row.slot,
    generatedAt: new Date(row.generatedAt).toISOString(),
    anchorAt: row.anchorAt === null ? null : new Date(row.anchorAt).toISOString(),
  });
}

function canonicalRepo(row: CoverageRepoRow): string {
  return JSON.stringify({
    slot: row.slot,
    repo: row.repo,
    openIssues: row.openIssues,
    gateNow: row.gateNow,
    gateNext: row.gateNext,
    staleOpenIssues: row.staleOpenIssues,
    staleIssuesCollectedAt:
      row.staleIssuesCollectedAt === null ? null : new Date(row.staleIssuesCollectedAt).toISOString(),
    staleIssuesError: row.staleIssuesError,
    poolItems: row.poolItems,
    poolUnsetStatus: row.poolUnsetStatus,
    poolUnsetArea: row.poolUnsetArea,
  });
}

export interface CoverageBackfillPlan {
  reportImports: CoverageReportRow[];
  repoImports: CoverageRepoRow[];
  alreadyPresent: number;
  reposAlreadyPresent: number;
  conflictingSlots: string[];
  conflictingRepoKeys: string[];
}

/** Slot/repo-keyed merge oracle: identical rows stay, absent rows
 * append, and different content under one key is an all-or-nothing
 * conflict. A backfill never overwrites a row a live writer may
 * already have produced in the mutable cache tables. */
export function planCoverageBackfill(source: CoverageSnapshot, existing: CoverageSnapshot): CoverageBackfillPlan {
  const existingReports = new Map<string, CoverageReportRow>();
  for (const row of existing.reports) {
    if (existingReports.has(row.slot))
      throw new Error(`duplicate remote coverage report slot ${JSON.stringify(row.slot)}`);
    existingReports.set(row.slot, row);
  }
  const reportImports: CoverageReportRow[] = [];
  const conflictingSlots: string[] = [];
  let alreadyPresent = 0;
  const seenSourceSlots = new Set<string>();
  for (const row of source.reports) {
    if (seenSourceSlots.has(row.slot))
      throw new Error(`duplicate source coverage report slot ${JSON.stringify(row.slot)}`);
    seenSourceSlots.add(row.slot);
    const current = existingReports.get(row.slot);
    if (!current) reportImports.push(row);
    else if (canonicalReport(current) === canonicalReport(row)) alreadyPresent++;
    else conflictingSlots.push(row.slot);
  }

  const existingRepos = new Map<string, CoverageRepoRow>();
  for (const row of existing.repos) {
    if (existingRepos.has(repoKey(row))) {
      throw new Error(`duplicate remote coverage repo key ${JSON.stringify(repoKey(row))}`);
    }
    existingRepos.set(repoKey(row), row);
  }
  const repoImports: CoverageRepoRow[] = [];
  const conflictingRepoKeys: string[] = [];
  let reposAlreadyPresent = 0;
  const seenSourceRepos = new Set<string>();
  for (const row of source.repos) {
    if (seenSourceRepos.has(repoKey(row))) {
      throw new Error(`duplicate source coverage repo key ${JSON.stringify(repoKey(row))}`);
    }
    seenSourceRepos.add(repoKey(row));
    const current = existingRepos.get(repoKey(row));
    if (!current) repoImports.push(row);
    else if (canonicalRepo(current) === canonicalRepo(row)) reposAlreadyPresent++;
    else conflictingRepoKeys.push(repoKey(row));
  }

  return { reportImports, repoImports, alreadyPresent, reposAlreadyPresent, conflictingSlots, conflictingRepoKeys };
}

export async function backfillCoverageToRemote(
  source: CoverageSnapshot,
  remote: CoverageRemote,
  apply: boolean,
): Promise<CoverageBackfillReport> {
  const initial = planCoverageBackfill(source, await remote.loadAll());
  const hasConflicts = initial.conflictingSlots.length > 0 || initial.conflictingRepoKeys.length > 0;
  const report: CoverageBackfillReport = {
    mode: apply ? "apply" : "dry-run",
    sourceCount: source.reports.length,
    sourceRepoCount: source.repos.length,
    alreadyPresent: initial.alreadyPresent,
    reposAlreadyPresent: initial.reposAlreadyPresent,
    imported: hasConflicts ? 0 : initial.reportImports.length,
    reposImported: hasConflicts ? 0 : initial.repoImports.length,
    conflictingSlots: initial.conflictingSlots,
    conflictingRepoKeys: initial.conflictingRepoKeys,
    verified: false,
  };
  if (hasConflicts || !apply) return report;

  // Reports land before repos: agg_coverage_repos holds a RESTRICT
  // foreign key to the report slot.
  if (initial.reportImports.length > 0) await remote.insertReports(initial.reportImports);
  if (initial.repoImports.length > 0) await remote.insertRepos(initial.repoImports);

  const verified = planCoverageBackfill(source, await remote.loadAll());
  if (
    verified.conflictingSlots.length > 0 ||
    verified.conflictingRepoKeys.length > 0 ||
    verified.alreadyPresent !== source.reports.length ||
    verified.reposAlreadyPresent !== source.repos.length
  ) {
    throw new Error(
      `agg_coverage readback mismatch (missing reports ${source.reports.length - verified.alreadyPresent}, ` +
        `missing repos ${source.repos.length - verified.reposAlreadyPresent}, ` +
        `conflicts ${verified.conflictingSlots.length + verified.conflictingRepoKeys.length})`,
    );
  }
  report.verified = true;
  return report;
}
