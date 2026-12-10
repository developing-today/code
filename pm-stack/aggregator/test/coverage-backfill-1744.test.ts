import { describe, expect, test } from "bun:test";
import {
  backfillCoverageToRemote,
  parseCoverageBackfillFile,
  type CoverageRemote,
  type CoverageReportRow,
  type CoverageRepoRow,
  type CoverageSnapshot,
} from "../src/coverage-backfill.ts";

interface TestRepo {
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

function repoRow(repo: string, openIssues: number | null = 12): TestRepo {
  return {
    repo,
    openIssues,
    gateNow: 3,
    gateNext: 4,
    staleOpenIssues: 1,
    staleIssuesCollectedAt: "2026-11-30T11:00:00Z",
    staleIssuesError: null,
    poolItems: 5,
    poolUnsetStatus: 2,
    poolUnsetArea: 1,
  };
}

function report(generatedAt: string, repos: TestRepo[]) {
  return { generatedAt, repos };
}

function snapshotFile(overrides: Record<string, unknown> = {}) {
  return {
    baseline: report("2026-11-23T12:00:00Z", [repoRow("developing-today/code")]),
    current: report("2026-11-30T12:00:00Z", [repoRow("developing-today/code"), repoRow("dezren39/fleet", 7)]),
    weekly: null,
    anchorAt: "2026-11-24T00:00:00Z",
    ...overrides,
  };
}

function snapshot(overrides: Record<string, unknown> = {}): CoverageSnapshot {
  return parseCoverageBackfillFile(snapshotFile(overrides));
}

function remoteWith(initial: CoverageSnapshot, calls: string[] = []): CoverageRemote {
  const state: CoverageSnapshot = { reports: [...initial.reports], repos: [...initial.repos] };
  return {
    async loadAll() {
      return {
        reports: state.reports.map((row) => ({ ...row })),
        repos: state.repos.map((row) => ({ ...row })),
      };
    },
    async insertReports(rows: readonly CoverageReportRow[]) {
      calls.push("reports");
      state.reports.push(...rows.map((row) => ({ ...row })));
    },
    async insertRepos(rows: readonly CoverageRepoRow[]) {
      calls.push("repos");
      state.repos.push(...rows.map((row) => ({ ...row })));
    },
  };
}

const EMPTY: CoverageSnapshot = { reports: [], repos: [] };

describe("agg_coverage backfill", () => {
  test("dry-run plans the slot/repo-keyed union and preserves remote-only rows", async () => {
    const remote = remoteWith(snapshot());
    const bigger = snapshot({
      weekly: report("2026-11-30T12:00:00Z", [repoRow("developing-today/code")]),
    });
    const result = await backfillCoverageToRemote(bigger, remote, false);

    expect(result).toMatchObject({
      mode: "dry-run",
      sourceCount: 3,
      sourceRepoCount: 4,
      alreadyPresent: 2,
      reposAlreadyPresent: 3,
      imported: 1,
      reposImported: 1,
      verified: false,
    });
    expect(result.conflictingSlots).toEqual([]);
    const after = await remote.loadAll();
    expect(after.reports.map(({ slot }) => slot)).toEqual(["baseline", "current"]);
  });

  test("does not write any rows when a slot has different content", async () => {
    const calls: string[] = [];
    const remote = remoteWith(snapshot(), calls);
    const changed = snapshot({ anchorAt: "2026-11-25T00:00:00Z" });
    const result = await backfillCoverageToRemote(changed, remote, true);

    expect(result.conflictingSlots).toEqual(["baseline", "current"]);
    expect(result.imported).toBe(0);
    expect(result.reposImported).toBe(0);
    expect(result.verified).toBe(false);
    expect(calls).toEqual([]);
  });

  test("a conflicting repo row blocks report-only imports (all-or-nothing)", async () => {
    const calls: string[] = [];
    const remote = remoteWith(snapshot(), calls);
    const changed = snapshot({
      current: report("2026-11-30T12:00:00Z", [repoRow("developing-today/code", 99), repoRow("dezren39/fleet", 7)]),
      weekly: report("2026-11-30T12:00:00Z", [repoRow("developing-today/code")]),
    });
    const result = await backfillCoverageToRemote(changed, remote, true);

    expect(result.conflictingRepoKeys).toEqual(["current/developing-today/code"]);
    expect(result.imported).toBe(0);
    expect(calls).toEqual([]);
  });

  test("apply inserts reports before repos and verifies the full source on fresh readback", async () => {
    const calls: string[] = [];
    const remote = remoteWith(EMPTY, calls);
    const result = await backfillCoverageToRemote(snapshot(), remote, true);

    expect(result).toMatchObject({
      mode: "apply",
      sourceCount: 2,
      sourceRepoCount: 3,
      imported: 2,
      reposImported: 3,
      verified: true,
    });
    expect(calls).toEqual(["reports", "repos"]);
    const after = await remote.loadAll();
    expect(after.reports.map(({ slot }) => slot).sort()).toEqual(["baseline", "current"]);
    expect(after.repos).toHaveLength(3);
  });

  test("a null-count row (unavailable, not zero) round-trips as null", async () => {
    const remote = remoteWith(EMPTY);
    const withNulls = snapshot({
      current: report("2026-11-30T12:00:00Z", [
        { ...repoRow("developing-today/code"), openIssues: null, gateNow: null, gateNext: null },
      ]),
    });
    const result = await backfillCoverageToRemote(withNulls, remote, true);
    expect(result.verified).toBe(true);
    const after = await remote.loadAll();
    expect(after.repos.find(({ slot }) => slot === "current")?.openIssues).toBeNull();
  });

  test("rejects a file with no current report", () => {
    expect(() => parseCoverageBackfillFile({ baseline: null })).toThrow(/current report/);
  });

  test("rejects duplicate repos within one report", () => {
    const dup = snapshotFile({
      current: report("2026-11-30T12:00:00Z", [repoRow("developing-today/code"), repoRow("developing-today/code")]),
    });
    expect(() => parseCoverageBackfillFile(dup)).toThrow(/duplicate coverage repo key/);
  });

  test("rejects a negative or fractional census count", () => {
    const negative = snapshotFile({
      current: report("2026-11-30T12:00:00Z", [{ ...repoRow("developing-today/code"), openIssues: -1 }]),
    });
    expect(() => parseCoverageBackfillFile(negative)).toThrow(/non-negative integer or null/);
    const fractional = snapshotFile({
      current: report("2026-11-30T12:00:00Z", [{ ...repoRow("developing-today/code"), poolItems: 1.5 }]),
    });
    expect(() => parseCoverageBackfillFile(fractional)).toThrow(/non-negative integer or null/);
  });

  test("rejects gate counts that exceed the counted total", () => {
    const impossible = snapshotFile({
      current: report("2026-11-30T12:00:00Z", [{ ...repoRow("developing-today/code", 2), gateNow: 3 }]),
    });
    expect(() => parseCoverageBackfillFile(impossible)).toThrow(/gateNow exceeds openIssues/);
  });
});
