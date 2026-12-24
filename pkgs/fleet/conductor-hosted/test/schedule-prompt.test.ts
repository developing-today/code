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
  const finalize = prompt.indexOf("FINALIZE LAPTOP CYCLE");
  const record = prompt.indexOf("conductor.ts record-cycle", finalize);
  const release = prompt.indexOf("conductor.ts release laptop", finalize);

  expect(lease).toBeGreaterThanOrEqual(0);
  expect(lease).toBeLessThan(sweep);
  expect(lease).toBeLessThan(dispatch);
  expect(prompt).toContain("claim laptop --cadence-minutes 20");
  expect(prompt).toContain("If the claim exits nonzero, stand down");
  expect(prompt).toContain("Renew with that same claim command immediately before every action");
  expect(prompt).toContain("FINALIZE LAPTOP CYCLE (always run after a successful claim, including on errors)");
  expect(prompt).toContain("put the exact failing command/result in `notes`");
  expect(prompt).toContain("use `null` for unmeasured counts");
  expect(prompt).toContain('driver: "laptop"');
  expect(prompt).toContain("finished_at");
  expect(finalize).toBeGreaterThan(lease);
  expect(record).toBeGreaterThan(finalize);
  expect(release).toBeGreaterThan(record);
});

test("conductor queue claims derive a fresh worker and lane from the current session", () => {
  // Oracle: every scheduled session must claim under the identity returned
  // for its own OpenCode session, never the shared/stale `conductor` lane.
  const identity = prompt.indexOf("SESSION-BOUND QUEUE CLAIM IDENTITY");
  const dispatch = prompt.indexOf("PHASE 2 — DISPATCH");

  expect(identity).toBeGreaterThanOrEqual(0);
  expect(identity).toBeLessThan(dispatch);
  expect(prompt).toContain("conductor.ts identity");
  expect(prompt).toContain("OPENCODE_SESSION_ID");
  expect(prompt).toContain("--worker");
  expect(prompt).toContain("--lane");
  expect(prompt).toContain("--session-id");
  expect(prompt).toContain("Do not use the bare `conductor` identity");
});
