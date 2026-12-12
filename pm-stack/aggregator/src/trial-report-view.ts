import type { TrialReport } from "./trial-report.ts";

/**
 * D4-S5 (#19793): human-readable rendering of a TrialReport.
 *
 * Pure and deterministic: the same report always renders byte-identical
 * markdown, so a rendered report can be diffed, attached to a review,
 * or archived next to the trial evidence. Rendering never mutates the
 * report and never writes route configuration.
 */

function fmt(value: number | null, digits = 3): string {
  return value === null ? "n/a" : value.toFixed(digits);
}

function fmtUsd(value: number | null): string {
  return value === null ? "n/a" : `$${value.toFixed(4)}`;
}

export function renderTrialReportMarkdown(report: TrialReport): string {
  const lines: string[] = [];
  lines.push(`# Trial report: ${report.trialId} (revision ${report.revision})`);
  lines.push("");
  lines.push(`- D1 overlay: ${report.d1Overlay}`);
  lines.push(
    `- Evidence: D3 schema ${report.evidenceVersions.d3SchemaVersion}` +
      (report.evidenceVersions.aaBatchVersion ? `, AA batch ${report.evidenceVersions.aaBatchVersion}` : "") +
      (report.evidenceVersions.changeMarkerIds.length
        ? `, change markers ${report.evidenceVersions.changeMarkerIds.join(", ")}`
        : ""),
  );
  lines.push(`- Disposition: ${report.disposition}${report.stopped ? " (stopped)" : ""}`);
  if (report.stopReasons.length) lines.push(`- Stop reasons: ${report.stopReasons.join("; ")}`);
  lines.push(`- Recommendation: ${report.recommendation}`);
  lines.push(`- Reviewer action: ${report.reviewerAction}`);
  lines.push("");
  lines.push("## Totals");
  lines.push("");
  lines.push(`- Assigned attempts: ${report.totals.assignedAttempts}`);
  lines.push(`- Excluded attempts: ${report.totals.excludedAttempts}`);
  lines.push(`- Walled attempts: ${report.totals.walledAttempts}`);
  lines.push(`- Completed attempts: ${report.totals.completedAttempts}`);
  lines.push(`- Cost bases: ${report.totals.costBases.length ? report.totals.costBases.join(", ") : "none"}`);
  lines.push("");
  lines.push("## Arms");
  lines.push("");
  lines.push("| Arm | Role | Assigned | Outcome coverage | Sufficient | Cost/success (recorded) | Cost/success (AA) |");
  lines.push("| --- | --- | ---: | ---: | --- | ---: | ---: |");
  for (const arm of report.arms) {
    lines.push(
      `| ${arm.armId} | ${arm.role} | ${arm.assignedRoots} | ${fmt(arm.outcomeCoverage)} | ${arm.sufficient ? "yes" : "no"} | ${fmtUsd(arm.costPerSuccessByBasisUsd.recorded_paid)} | ${fmtUsd(arm.costPerSuccessByBasisUsd.derived_aa)} |`,
    );
  }
  lines.push("");
  lines.push("## Coverage");
  lines.push("");
  lines.push(
    `- Coverage cells: ${report.coverage.testedEligibleCells} tested of ${report.coverage.eligibleCells} eligible (${report.coverage.totalCells} total), tested fraction ${fmt(report.coverage.testedFraction)}`,
  );
  lines.push("");
  lines.push("## Rollback");
  lines.push("");
  lines.push(`- Control mapping retained: arm ${report.rollback.controlArmId}`);
  lines.push(`- Treatment arm(s): ${report.rollback.treatmentArmIds.join(", ") || "none"}`);
  lines.push(`- Revert criteria: ${report.rollback.revertCriteria.join("; ") || "none"}`);
  lines.push("");
  return lines.join("\n");
}
