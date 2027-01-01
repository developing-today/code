import assert from "node:assert/strict";
import test from "node:test";
import { BUILTIN_SYSTEMS } from "../../../id-explorer/platforms/system-registry.mjs";
import { adapterInput, tickCompleted } from "./workloads.mjs";
import { verifyRegistry } from "./measure-adapters.mjs";

test("aliases and gamepad shapes target the actual input channels", () => {
  for (const profile of ["chip8", "superchip", "xochip"]) {
    const keys = adapterInput(profile, 5).keys;
    assert.equal(keys.length, 16);
    assert.deepEqual(keys.slice(0, 3), [true, false, true]);
  }
  assert.equal(adapterInput("gbc", 7), 7);
  assert.equal(adapterInput("liko12", 4).buttons[2], true);
  assert.equal(adapterInput("zzt", 2).dir, "left");
  assert.deepEqual(adapterInput("pyxel", 3).keysDown, ["ArrowUp", "ArrowDown"]);
});

test("idle frames and refused updates never count as useful guest work", () => {
  assert.equal(tickCompleted({ ok: true, ran: true }), true);
  for (const result of [{ ok: false }, { ran: false }, { skipped: true }, { paused: true },
    { error: "fuel" }, { completed: false }, { records: { halted: true } }]) {
    assert.equal(tickCompleted({ ok: true, ...result }), false);
  }
});

test("reject registry omissions, duplicates, profile substitutions and partial timings", () => {
  const results = BUILTIN_SYSTEMS.map(({ systemId, profileId }) => ({
    workload: { systemId, profileId, ticksExecuted: 120, ticksSkipped: 0 },
    repetitions: 3, status: "ok", budget: { reasons: [] },
  }));
  verifyRegistry({ results });
  assert.throws(() => verifyRegistry({ results: results.slice(1) }));
  assert.throws(() => verifyRegistry({ results: [...results, results[0]] }));
  for (const change of [{ profileId: "wrong" }, { ticksSkipped: 1 }, { ticksExecuted: 119 }]) {
    const changed = structuredClone(results);
    Object.assign(changed[0].workload, change);
    assert.throws(() => verifyRegistry({ results: changed }));
  }
});
