import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";

const prompt = readFileSync(
  resolve(import.meta.dir, "../../../../doc/fleet-schedules/openchamber-conductor.prompt.md"),
  "utf8",
);

test("the laptop conductor holds the hosted lease around its session cycle", () => {
  const lease = prompt.indexOf("HOSTED CONTROL-PLANE LEASE");
  const sweep = prompt.indexOf("PHASE 1 — SWEEP");
  const dispatch = prompt.indexOf("PHASE 2 — DISPATCH");
  const record = prompt.indexOf("record-cycle");
  const release = prompt.indexOf("release laptop");

  expect(lease).toBeGreaterThanOrEqual(0);
  expect(lease).toBeLessThan(sweep);
  expect(lease).toBeLessThan(dispatch);
  expect(prompt).toContain("claim laptop --cadence-minutes 20");
  expect(prompt).toContain("If the claim exits nonzero, stand down");
  expect(prompt).toContain("renew the lease immediately before every action");
  expect(prompt).toContain("driver: \"laptop\"");
  expect(prompt).toContain("finished_at");
  expect(record).toBeGreaterThan(lease);
  expect(release).toBeGreaterThan(record);
});
