import { describe, expect, test } from "bun:test";
import { priorityRank } from "../src/derive.ts";

// #16860 oracle: the Today view ranks the ratified band vocabulary
// (critical, high, normal, low) with critical first; legacy `medium`
// maps explicitly to normal; the non-label `urgent` no longer ranks
// first (it falls through to the normal default like any unknown).
describe("priorityRank ratified bands (#16860)", () => {
  test("critical ranks first, then high, normal, low", () => {
    expect(priorityRank("critical")).toBe(0);
    expect(priorityRank("high")).toBe(1);
    expect(priorityRank("normal")).toBe(2);
    expect(priorityRank("low")).toBe(3);
    expect(priorityRank("critical")).toBeLessThan(priorityRank("high"));
  });
  test("legacy medium maps to normal; urgent is not a band", () => {
    expect(priorityRank("medium")).toBe(priorityRank("normal"));
    expect(priorityRank("urgent")).toBe(priorityRank("normal"));
  });
  test("absent priority ranks as normal", () => {
    expect(priorityRank(undefined)).toBe(priorityRank("normal"));
  });
});
