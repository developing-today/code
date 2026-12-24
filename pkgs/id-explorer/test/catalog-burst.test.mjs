import test from "node:test";

test("Launchpad catalog read budgets hold with 100,000 visits and 2,048 viewers", async (t) => {
  // Keep lease and projection expiry independent of CI scheduling speed.
  t.mock.timers.enable({ apis: ["Date"], now: 1_800_000_000_000 });
  await import("./catalog-burst.mjs");
});
