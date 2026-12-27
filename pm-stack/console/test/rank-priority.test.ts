// Rank → queue priority: the console files owner work at the
// `fleet.queue` v1 profile value of the rank's band (#16858).
//
// Oracle: the ratified profile itself — `doc/agents/priority-model.md`
// and `pkgs/fleet/crates/fleet-queue/src/work/priority.rs`, restated
// here by hand and not read from the code under test. The values are
// exact: expedite = 15 and next-up = 25 are Drew's #7030 ratified
// bands, and a value is never snapped to a neighbouring scale step.
// If a future scale edit changes the profile, this test is supposed
// to fail loudly until the mapping is re-ratified — that is the point
// of pinning it.
import { describe, expect, test } from "bun:test";
import { PRIORITY_SCALE, RANK_PRIORITY, RANKS } from "../src/ops.ts";

describe("rank priority mapping (#16858)", () => {
  test("every rank files at its band's exact profile value", () => {
    expect(RANK_PRIORITY).toEqual({
      expedite: 15,
      "priority/critical": 10,
      now: 20,
      "priority/high": 20,
      next: 25,
      none: 40,
    });
  });

  test("expedite files under critical, never tied with it", () => {
    expect(RANK_PRIORITY.expedite).toBeGreaterThan(RANK_PRIORITY["priority/critical"]);
    expect(RANK_PRIORITY.expedite).toBeLessThan(RANK_PRIORITY["priority/high"]);
  });

  test("the console scale is the full profile step set, bands included", () => {
    expect([...PRIORITY_SCALE]).toEqual([10, 15, 20, 25, 30, 40, 50, 70, 90]);
  });

  test("every rank's value is a step on the console scale", () => {
    for (const rank of [...RANKS, "none"] as const) {
      expect(PRIORITY_SCALE).toContain(RANK_PRIORITY[rank]);
    }
  });
});
