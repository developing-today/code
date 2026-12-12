// #8986 slice 4: dated markdown rendering of a design-register audit report.
// Deterministic for a given report, so a rerun on the same input renders the
// same text and a diff between two dated reports shows only real drift.
import type { RegisterAuditReport } from "./design-register-audit.ts";

const cell = (v: string) => v.replace(/\|/g, "\\|").replace(/\r?\n/g, " ");

export function renderRegisterReport(report: RegisterAuditReport): string {
  const c = report.counts;
  const lines = [
    `# Design register audit, ${report.runAt.slice(0, 10)}`,
    "",
    `- **Status:** ${report.status}`,
    `- **Run at:** ${report.runAt}`,
    `- **Board snapshot:** ${report.boardGeneratedAt ?? "unavailable"}`,
    `- **Scope:** ${report.scope}`,
    `- **Counts:** ${c.candidates} candidates, ${c.checked} checked, ${c.boardEligible} board-eligible, ${c.notBoardEligible} not board-eligible, ${c.exceptionsApplied} exceptions applied, ${c.findings} findings`,
    "",
  ];
  if (report.status === "incomplete")
    lines.push(
      "This run is incomplete: the gaps below kept part of the register unread, so it is not a clean bill of health.",
      "",
    );
  if (report.gaps.length) {
    lines.push("## Gaps", "");
    for (const g of report.gaps)
      lines.push(`- **${g.source}, ${g.kind}:** ${g.detail}${g.evidence.length ? ` (${g.evidence.join(", ")})` : ""}`);
    lines.push("");
  }
  lines.push("## Findings", "");
  if (report.findings.length) {
    lines.push("| Key | Kind | Expected | Observed | Evidence |", "| --- | --- | --- | --- | --- |");
    for (const f of report.findings)
      lines.push(
        `| \`${cell(f.key)}\` | ${f.kind} | ${cell(f.expected)} | ${cell(f.observed)} | ${f.evidence.map(cell).join("<br>")} |`,
      );
  } else lines.push(report.status === "incomplete" ? "None found in the part that was read." : "None.");
  lines.push("");
  const ineligible = report.eligibility.filter((e) => !e.boardEligible);
  if (ineligible.length) {
    lines.push("## Not board-eligible", "");
    for (const e of ineligible) lines.push(`- ${e.issueUrl}: ${e.reason}`);
    lines.push("");
  }
  return lines.join("\n");
}
