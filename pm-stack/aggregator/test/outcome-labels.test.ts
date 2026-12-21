import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import {
  OUTCOME_DETECTION_KINDS,
  OUTCOME_GROUPS,
  OUTCOME_POLARITIES,
  loadOutcomeLabels,
  outcomeLabel,
  outcomeLabelNames,
  parseOutcomeLabels,
  validateOutcomeLabels,
} from "../src/outcome-labels.ts";

// #20677 (D6-S7): the outcome label registry — the shipped
// pm-stack/outcome-labels.json is the D6 §4.5 vocabulary (34 labels:
// 12 lifecycle, 7 impact, 15 judgement), and the validator is the
// gate every later D6 piece reads through. The expected-name list is
// pinned here so adding or dropping a label is a deliberate change
// to this test.

const EXPECTED_NAMES = [
  // lifecycle (12)
  "pr-merged",
  "issue-resolved",
  "issue-made",
  "canceled",
  "pr-closed-incomplete",
  "closed-incomplete",
  "duplicate-work",
  "work-not-pushed",
  "pr-reverted",
  "commit-reverted",
  "rework",
  "work-undone",
  // impact (7)
  "caused-incident",
  "data-loss",
  "significant-expense",
  "slow",
  "heavy",
  "network",
  "not-scalable",
  // judgement (15)
  "invalid",
  "unclear",
  "misunderstood",
  "too-big",
  "overcomplicated",
  "oversimplified",
  "simple",
  "perfect",
  "safe",
  "fixed",
  "partial",
  "cheaper-than-expectation",
  "unneeded-worry",
  "overtested",
  "undertested",
];

const REGISTRY_PATH = new URL("../../outcome-labels.json", import.meta.url).pathname;

function shippedRaw(): Record<string, unknown> {
  return JSON.parse(readFileSync(REGISTRY_PATH, "utf8")) as Record<string, unknown>;
}

function mutated(fn: (draft: Record<string, any>) => void): Record<string, unknown> {
  const draft = structuredClone(shippedRaw()) as Record<string, any>;
  fn(draft);
  return draft;
}

describe("shipped registry", () => {
  const registry = loadOutcomeLabels();

  test("carries a version", () => {
    expect(registry.version).toBe(1);
  });

  test("lists exactly the 34 expected names, in table order", () => {
    expect(outcomeLabelNames(registry)).toEqual(EXPECTED_NAMES);
  });

  test("group counts are 12 lifecycle, 7 impact, 15 judgement", () => {
    const counts = { lifecycle: 0, impact: 0, judgement: 0 };
    for (const label of registry.labels) counts[label.group] += 1;
    expect(counts).toEqual({ lifecycle: 12, impact: 7, judgement: 15 });
  });

  test("every label uses the closed polarity / group / detection vocabularies", () => {
    for (const label of registry.labels) {
      expect(OUTCOME_POLARITIES).toContain(label.polarity);
      expect(OUTCOME_GROUPS).toContain(label.group);
      expect(label.detection.length).toBeGreaterThan(0);
      for (const kind of label.detection) expect(OUTCOME_DETECTION_KINDS).toContain(kind);
      expect(label.definition.length).toBeGreaterThan(0);
    }
  });

  test("project is true by default for exactly the five named labels", () => {
    const projected = registry.labels.filter((label) => label.project).map((label) => label.name);
    expect(projected.sort()).toEqual(
      ["caused-incident", "data-loss", "duplicate-work", "misunderstood", "pr-reverted"].sort(),
    );
  });

  test("no shipped label carries a severity (the scale is registry-level)", () => {
    for (const label of registry.labels) expect(label.severity).toBeUndefined();
  });

  test("severity scale is the provisional 0–5 scale for negative labels", () => {
    expect(registry.severityScale.appliesTo).toBe("negative");
    expect(registry.severityScale.provisional).toBe(true);
    expect(registry.severityScale.levels.map((level) => level.level)).toEqual([0, 1, 2, 3, 4, 5]);
  });

  test("rework window and Q4 bands are present and provisional", () => {
    expect(registry.reworkWindow).toEqual({
      days: 14,
      fileOverlapPercent: 50,
      sameLinkedIssue: true,
      provisional: true,
    });
    expect(registry.thresholds.quotaBand.provisional).toBe(true);
    expect(registry.thresholds.prSizeNorm.provisional).toBe(true);
  });

  test("parseOutcomeLabels accepts the shipped file text", () => {
    const parsed = parseOutcomeLabels(readFileSync(REGISTRY_PATH, "utf8"));
    expect(parsed.version).toBe(registry.version);
    expect(outcomeLabelNames(parsed)).toEqual(EXPECTED_NAMES);
  });
});

describe("lookup", () => {
  const registry = loadOutcomeLabels();

  test("returns the label for a known name", () => {
    const label = outcomeLabel(registry, "misunderstood");
    expect(label.polarity).toBe("negative");
    expect(label.group).toBe("judgement");
    expect(label.project).toBe(true);
  });

  test("an unknown label fails naming the registry version", () => {
    let message = "";
    try {
      outcomeLabel(registry, "not-a-label");
    } catch (err) {
      message = err instanceof Error ? err.message : String(err);
    }
    expect(message).toContain("not-a-label");
    expect(message).toContain(`version ${registry.version}`);
  });
});

describe("validator rejections", () => {
  test("rejects a duplicate name", () => {
    const dup = mutated((draft) => {
      draft.labels.push({ ...draft.labels[0] });
    });
    expect(() => validateOutcomeLabels(dup)).toThrow(/duplicate label name/);
  });

  test("rejects an unknown polarity", () => {
    const bad = mutated((draft) => {
      draft.labels[0].polarity = "mixed";
    });
    expect(() => validateOutcomeLabels(bad)).toThrow(/unknown polarity/);
  });

  test("rejects an unknown detection kind", () => {
    const bad = mutated((draft) => {
      draft.labels[0].detection = ["auto-magic"];
    });
    expect(() => validateOutcomeLabels(bad)).toThrow(/unknown detection kind/);
  });

  test("rejects a severity on a positive label", () => {
    const bad = mutated((draft) => {
      const label = draft.labels.find((row: any) => row.polarity === "positive");
      label.severity = 2;
    });
    expect(() => validateOutcomeLabels(bad)).toThrow(/severity on a positive label/);
  });

  test("rejects a severity on a neutral label", () => {
    const bad = mutated((draft) => {
      const label = draft.labels.find((row: any) => row.polarity === "neutral");
      label.severity = 0;
    });
    expect(() => validateOutcomeLabels(bad)).toThrow(/severity on a neutral label/);
  });

  test("rejects a file with no version", () => {
    const bad = mutated((draft) => {
      delete draft.version;
    });
    expect(() => validateOutcomeLabels(bad)).toThrow(/no version/);
  });

  test("accepts a severity on a negative label", () => {
    const ok = mutated((draft) => {
      const label = draft.labels.find((row: any) => row.polarity === "negative");
      label.severity = 3;
    });
    expect(validateOutcomeLabels(ok).labels.find((label) => label.severity === 3)).toBeDefined();
  });
});
