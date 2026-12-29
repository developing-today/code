import { describe, expect, test } from "bun:test";
import { loadRemediationState, runRemediation } from "../src/remediation-host.ts";
const NOW = Date.parse("2026-12-10T08:00:00Z");
function mem() {
  let v: string | null = null;
  return {
    read: async () => v,
    write: async (r: string) => {
      v = r;
    },
    get: () => v,
  };
}
describe("remediation host (#21729)", () => {
  test("allowed feed action runs once, persists, reloads with attempt", async () => {
    const s = mem();
    let calls = 0;
    const r = await runRemediation(
      {
        store: s,
        runner: async () => {
          calls++;
          return { verified: false };
        },
      },
      { facet: "feed", action: "restart-collector", incidentId: "inc-1", now: NOW, deployLocked: false },
    );
    expect(r.executed).toBe(true);
    expect(calls).toBe(1);
    const re = await loadRemediationState(s, NOW);
    expect(re.actions["feed:restart-collector"]?.attemptsUsed).toBe(1);
    expect(re.inFlight).toBeNull();
  });
  test("stateful facet executes nothing", async () => {
    const s = mem();
    let calls = 0;
    const r = await runRemediation(
      {
        store: s,
        runner: async () => {
          calls++;
          return { verified: true };
        },
      },
      { facet: "database", action: "restart-collector", incidentId: "inc-1", now: NOW, deployLocked: false },
    );
    expect(r.executed).toBe(false);
    expect(calls).toBe(0);
    expect(r.decision.blockedBy).toBe("stateful");
  });
  test("deploy lock and runner failure: refusal vs unverified attempt", async () => {
    const s = mem();
    const locked = await runRemediation(
      { store: s, runner: async () => ({ verified: true }) },
      { facet: "feed", action: "restart-collector", incidentId: "i", now: NOW, deployLocked: true },
    );
    expect(locked.executed).toBe(false);
    expect(locked.decision.blockedBy).toBe("deploy-lock");
    const failed = await runRemediation(
      {
        store: s,
        runner: async () => {
          throw new Error("boom");
        },
      },
      { facet: "feed", action: "restart-collector", incidentId: "i", now: NOW, deployLocked: false },
    );
    expect(failed.executed).toBe(true);
    expect(failed.state.actions["feed:restart-collector"]?.attemptsUsed).toBe(1);
  });
});
