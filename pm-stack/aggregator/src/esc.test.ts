import { describe, expect, test } from "bun:test";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { esc } from "./esc.ts";

// #19280: esc.ts is the aggregator's one canonical HTML escaper.
// Oracle: it escapes all five HTML-significant characters (including
// the apostrophe the divergent private copies omitted), and none of
// the modules converted in #19280 defines a private escaper again.
// prompt-widget.ts is the deliberate exception: its escapeHtml uses
// numeric entities, an output contract pinned by prompts.test.ts.
describe("esc (canonical, #19280)", () => {
  test("escapes all five HTML-significant characters", () => {
    expect(esc(`&<>"'`)).toBe("&amp;&lt;&gt;&quot;&#39;");
  });

  test("null/undefined render empty; non-strings stringify", () => {
    expect(esc(null)).toBe("");
    expect(esc(undefined)).toBe("");
    expect(esc(42)).toBe("42");
  });

  test("converted modules define no private escaper", async () => {
    const converted = [
      "activity.ts",
      "ask.ts",
      "ask-proposals.ts",
      "design-boards.ts",
      "flow-charts.ts",
      "incident-page.ts",
      "outcome-page.ts",
      "quota-analytics-view.ts",
      "render-core.ts",
      "report-review.ts",
      "server-wiring.ts",
      "spend-cards.ts",
    ];
    for (const name of converted) {
      const src = await readFile(join(import.meta.dir, name), "utf8");
      expect(src).not.toMatch(/function esc\(|const esc =|const escapeHtml =/);
    }
  });
});
