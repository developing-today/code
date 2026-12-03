import { describe, expect, test } from "bun:test";
import { parseQualityLinks } from "../src/quality-links.ts";

function qualityBlock(value: unknown): string {
  return `Issue details stay ordinary GitHub Markdown.\n\n<!-- pm-quality-links:v1\n${JSON.stringify(value)}\n-->\n`;
}

describe("#2072 quality-link metadata", () => {
  test("reads explicit contributing, reverted, and redo links; oracle is the versioned JSON schema", () => {
    const got = parseQualityLinks(
      qualityBlock({
        version: 1,
        contributing_prs: ["developing-today/code#101", "developing-today/code#102"],
        reverted_by: ["developing-today/code#103"],
        redone_by: ["developing-today/code#104"],
      }),
    );

    expect(got).toEqual({
      contributingPrs: ["developing-today/code#101", "developing-today/code#102"],
      revertedBy: ["developing-today/code#103"],
      redoneBy: ["developing-today/code#104"],
    });
  });

  test("does not infer relations from ordinary prose; oracle is the explicit marker only", () => {
    expect(parseQualityLinks("This change was reverted by developing-today/code#103 and fixed by #104."))
      .toBeNull();
  });

  test("rejects invalid or duplicate refs; oracle is repo-qualified unique identities", () => {
    expect(() => parseQualityLinks(qualityBlock({ version: 1, contributing_prs: ["#101"] }))).toThrow(
      /quality-links block is invalid/,
    );
    expect(() =>
      parseQualityLinks(qualityBlock({ version: 1, contributing_prs: ["developing-today/code#101", "developing-today/code#101"] })),
    ).toThrow(/quality-links block is invalid/);
  });

  test("rejects duplicate marker blocks instead of choosing one", () => {
    const block = qualityBlock({ version: 1, contributing_prs: ["developing-today/code#101"] });
    expect(() => parseQualityLinks(`${block}\n${block}`)).toThrow(/quality-links block is invalid/);
  });
});
