import { describe, expect, test } from "bun:test";
import { buildOutcomeView } from "../src/outcome-view.ts";
import { renderOutcomesPage, renderQualityLinksSection } from "../src/outcome-page.ts";
import type { OutcomeQualityLink } from "../src/outcome-quality-links.ts";

/** #2072 slice 3 (queue task 27156): the outcomes UI renders the
 *  explicit quality links the API exposes. Oracle: the API
 *  qualityLinks fixture below — the rendered page must carry each
 *  link's relation kind, subject, related PRs, and evidence URL,
 *  with the subject's GitHub noun decided by the link kind
 *  (revert/redo subjects are PRs, a contributors subject is the
 *  issue; related refs are always PRs). An empty fixture renders
 *  the honest empty state; nothing is inferred or dropped. */

const LINKS: OutcomeQualityLink[] = [
  {
    id: "pr-202-reverted",
    kind: "pr-reverted-by",
    subjectRef: "developing-today/code#202",
    relatedPullRequests: ["developing-today/code#404"],
    evidenceUrl: "https://github.com/developing-today/code/pull/404#issuecomment-55",
  },
  {
    id: "pr-303-redone",
    kind: "pr-redone-by",
    subjectRef: "developing-today/code#303",
    relatedPullRequests: ["developing-today/code#505"],
    evidenceUrl: "https://github.com/developing-today/code/pull/505",
  },
  {
    id: "issue-101-contributors",
    kind: "issue-contributors",
    subjectRef: "developing-today/code#101",
    relatedPullRequests: ["developing-today/code#202", "developing-today/code#303"],
    evidenceUrl: "https://github.com/developing-today/code/issues/101#issuecomment-123",
  },
];

describe("outcomes UI quality links (#2072 slice 3)", () => {
  test("renders each link's kind, subject, related PRs, and evidence URL", () => {
    const page = renderOutcomesPage(buildOutcomeView([], LINKS), "2026-12-03T08:30:00Z");
    // Relation kinds, labelled for a human reader.
    expect(page).toContain("PR reverted by");
    expect(page).toContain("PR redone by");
    expect(page).toContain("Issue contributors");
    // Subjects, linked with the noun their kind implies.
    expect(page).toContain('href="https://github.com/developing-today/code/pull/202"');
    expect(page).toContain('href="https://github.com/developing-today/code/pull/303"');
    expect(page).toContain('href="https://github.com/developing-today/code/issues/101"');
    expect(page).toContain(">developing-today/code#101</a>");
    // Related PRs, linked as PRs.
    expect(page).toContain('href="https://github.com/developing-today/code/pull/404"');
    expect(page).toContain('href="https://github.com/developing-today/code/pull/505"');
    expect(page).toContain(">developing-today/code#404</a>");
    // Evidence URLs, verbatim from the records.
    expect(page).toContain('href="https://github.com/developing-today/code/pull/404#issuecomment-55"');
    expect(page).toContain('href="https://github.com/developing-today/code/issues/101#issuecomment-123"');
    // Every fixture link is present, keyed by its curator id.
    for (const link of LINKS) {
      expect(page).toContain(`data-quality-link-id="${link.id}"`);
      expect(page).toContain(`data-quality-link-kind="${link.kind}"`);
    }
  });

  test("empty qualityLinks render an honest empty state, not a silent section", () => {
    const section = renderQualityLinksSection(buildOutcomeView([], []));
    expect(section).toContain("No curated quality links recorded.");
    expect(section).not.toContain("quality-link\"");
    const page = renderOutcomesPage(buildOutcomeView([], []), "2026-12-03T08:30:00Z");
    expect(page).toContain("No curated quality links recorded.");
    // The ledger's own empty state is stated too: absence is not zero.
    expect(page).toContain("absence, not zero activity");
  });

  test("rendered fields are HTML-escaped even if a record bypassed validation", () => {
    const hostile: OutcomeQualityLink = {
      id: 'x"><script>alert(1)</script>',
      kind: "pr-reverted-by",
      subjectRef: "developing-today/code#202",
      relatedPullRequests: ["developing-today/code#404"],
      evidenceUrl: "https://github.com/developing-today/code/pull/404",
    };
    const page = renderOutcomesPage(buildOutcomeView([], [hostile]), "2026-12-03T08:30:00Z");
    expect(page).not.toContain("<script>alert(1)</script>");
    expect(page).toContain("&lt;script&gt;");
  });
});
