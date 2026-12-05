import { describe, expect, test } from "bun:test";
import {
  buildTrialCoverage,
  coverageCellKey,
  type TrialCoverageCell,
  type TrialEvidence,
} from "../src/trial-coverage.ts";

const cell = (
  overrides: Partial<TrialCoverageCell> = {},
): TrialCoverageCell => ({
  pool: "workhorse",
  canonicalTier: "medium",
  provider: "opencode-go",
  door: "go-primary",
  model: "deepseek-v4.1-flash",
  nativeVariant: "deepseek-v4.1-flash",
  eligible: true,
  wallRate: null,
  changeMarkerIds: [],
  retired: false,
  suspectedDominated: false,
  variantChanged: false,
  ...overrides,
});

const evidence = (overrides: Partial<TrialEvidence> = {}): TrialEvidence => ({
  ...cell(),
  status: "measured",
  attempts: 200,
  outcomeLabels: 200,
  knownCostObservations: 175,
  unknownCostObservations: 25,
  lastEvidenceAt: "2026-12-01T00:00:00Z",
  ...overrides,
});

describe("trial coverage inventory", () => {
  test("oracle: exact provider/door/model/native-variant keys never collapse distinct variants", () => {
    const classic = cell({ nativeVariant: "deepseek-v4.1-flash" });
    const newer = cell({
      nativeVariant: "deepseek-v4.1-flash-1107",
      variantChanged: true,
      changeMarkerIds: ["mk-deepseek-1107"],
    });
    const report = buildTrialCoverage([classic, newer], []);

    expect(report.cells).toHaveLength(2);
    expect(coverageCellKey(classic)).not.toEqual(coverageCellKey(newer));
    expect(report.cells.map((row) => row.nativeVariant)).toEqual([
      "deepseek-v4.1-flash",
      "deepseek-v4.1-flash-1107",
    ]);
    expect(
      report.cells.find(
        (row) => row.nativeVariant === "deepseek-v4.1-flash-1107",
      )?.changeMarkerIds,
    ).toEqual(["mk-deepseek-1107"]);
  });

  test("oracle: ineligible and 100%-walled cells are excluded from the eligible denominator with reasons", () => {
    const report = buildTrialCoverage(
      [
        cell({ model: "policy-blocked", eligible: false }),
        cell({ model: "always-walled", wallRate: 1 }),
        cell({ model: "available" }),
      ],
      [],
    );

    expect(report.eligibleDenominator).toBe(1);
    expect(
      report.cells.map((row) => [row.model, row.status, row.exclusionReason]),
    ).toEqual([
      [
        "always-walled",
        "ineligible",
        "provider is 100% walled in the coverage window",
      ],
      ["available", "not-tried", null],
      [
        "policy-blocked",
        "ineligible",
        "cell is ineligible under current policy",
      ],
    ]);
  });

  test("oracle: evidence status and missing outcomes/cost remain explicit", () => {
    const measured = evidence();
    const report = buildTrialCoverage(
      [
        cell(),
        cell({ model: "queued" }),
        cell({ model: "running" }),
        cell({ model: "low-tier", canonicalTier: "low" }),
      ],
      [
        measured,
        evidence({
          model: "queued",
          status: "scheduled",
          attempts: 0,
          outcomeLabels: 0,
          knownCostObservations: 0,
          unknownCostObservations: 0,
          lastEvidenceAt: null,
        }),
        evidence({
          model: "running",
          status: "active",
          attempts: 3,
          outcomeLabels: 1,
          knownCostObservations: 1,
          unknownCostObservations: 2,
          lastEvidenceAt: "2026-12-02T00:00:00Z",
        }),
        evidence({
          model: "low-tier",
          canonicalTier: "low",
          status: "inconclusive",
          attempts: 20,
          outcomeLabels: 0,
          knownCostObservations: 0,
          unknownCostObservations: 20,
          lastEvidenceAt: "2026-12-03T00:00:00Z",
        }),
      ],
    );

    expect(report.cells.find((row) => row.model === "queued")?.status).toBe(
      "scheduled",
    );
    expect(report.cells.find((row) => row.model === "running")?.status).toBe(
      "active",
    );
    expect(report.cells.find((row) => row.model === "low-tier")?.status).toBe(
      "inconclusive",
    );
    expect(report.cells.find((row) => row.model === "running")).toMatchObject({
      attempts: 3,
      outcomeLabels: 1,
      missingOutcomes: 2,
      knownCostObservations: 1,
      unknownCostObservations: 2,
      lastEvidenceAt: "2026-12-02T00:00:00Z",
    });
  });

  test("oracle: candidate priority follows the registered categories with stable key order", () => {
    const catalog = [
      cell({
        model: "changed",
        variantChanged: true,
        changeMarkerIds: ["mk-2026-12"],
      }),
      cell({ model: "dominated", suspectedDominated: true }),
      cell({ model: "low", canonicalTier: "low" }),
      cell({ model: "never-z" }),
      cell({ model: "never-a" }),
      cell({ model: "already-measured" }),
    ];
    const report = buildTrialCoverage(catalog, [
      evidence({
        model: "low",
        canonicalTier: "low",
        status: "inconclusive",
        attempts: 20,
        outcomeLabels: 0,
        knownCostObservations: 0,
        unknownCostObservations: 20,
      }),
      evidence({
        model: "dominated",
        status: "inconclusive",
        attempts: 10,
        outcomeLabels: 0,
        knownCostObservations: 0,
        unknownCostObservations: 10,
      }),
      evidence({ model: "changed", status: "measured" }),
      evidence({ model: "already-measured" }),
    ]);

    expect(
      report.candidates.map((candidate) => [
        candidate.model,
        candidate.priority,
        candidate.reason,
      ]),
    ).toEqual([
      ["never-a", 1, "safe model never tried"],
      ["never-z", 1, "safe model never tried"],
      ["low", 2, "low/high tier lacks measured support"],
      ["dominated", 3, "suspected dominated candidate"],
      ["changed", 4, "variant identity changed"],
    ]);

    const afterFirstNeverTried = buildTrialCoverage(
      catalog,
      [
        evidence({
          model: "low",
          canonicalTier: "low",
          status: "inconclusive",
          attempts: 20,
          outcomeLabels: 0,
          knownCostObservations: 0,
          unknownCostObservations: 20,
        }),
        evidence({
          model: "dominated",
          status: "inconclusive",
          attempts: 10,
          outcomeLabels: 0,
          knownCostObservations: 0,
          unknownCostObservations: 10,
        }),
        evidence({ model: "changed", status: "measured" }),
        evidence({ model: "already-measured" }),
      ],
      { lastSelectedCellKey: coverageCellKey(cell({ model: "never-a" })) },
    );
    expect(
      afterFirstNeverTried.candidates
        .slice(0, 2)
        .map((candidate) => candidate.model),
    ).toEqual(["never-z", "never-a"]);
  });

  test("oracle: report generation is deterministic and does not mutate catalog or evidence", () => {
    const catalog = [cell({ model: "b" }), cell({ model: "a" })];
    const rows = [evidence({ model: "b" })];
    const beforeCatalog = structuredClone(catalog);
    const beforeRows = structuredClone(rows);

    const first = buildTrialCoverage(catalog, rows);
    const second = buildTrialCoverage(catalog, rows);

    expect(first).toEqual(second);
    expect(catalog).toEqual(beforeCatalog);
    expect(rows).toEqual(beforeRows);
    expect(first.cells.map((row) => row.model)).toEqual(["a", "b"]);
  });
});
