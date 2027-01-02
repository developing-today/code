import assert from "node:assert/strict";
import test from "node:test";
import { BUILTIN_SYSTEMS } from "../../../id-explorer/platforms/system-registry.mjs";
import { fileURLToPath } from "node:url";
import { adapterInput, generateInputStream, tickCompleted, loadAdapterWorkload, isFixtureFile } from "./workloads.mjs";
import { outputDirectory, verifyRegistry } from "./measure-adapters.mjs";

test("CLI accepts one output directory before profiling (oracle: #3352)", () => {
  assert.equal(outputDirectory(["./results"]), "./results");
  for (const args of [[], [""], ["   "], ["--out"], ["--out=x"], ["dir", "other"]]) {
    assert.throws(() => outputDirectory(args), (error) => error.message.includes(JSON.stringify(args)));
  }
});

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

test("LIKO-12 Scout restores the pinned v2 envelope after 120 deterministic inputs", async () => {
  const desc = BUILTIN_SYSTEMS.find(d => d.systemId === "liko12");
  const modulePath = fileURLToPath(new URL("../../../id-explorer/platforms/adapters/liko12.mjs", import.meta.url));
  const workload = await loadAdapterWorkload(modulePath, desc);
  assert.equal(workload.fixtureDigest, "sha256:97af0c7dc390e0899dc3bc44a636c3ddeda62f6dc5ffd644f543b2f5f63f16d3");
  const result = await workload.runIteration(workload.seed, generateInputStream(workload.seed, 120));
  assert.equal(result.ticksExecuted, 120);
  assert.equal(result.ticksSkipped, 0);
  assert.equal(result.finalDigest, "sha256:d639f2952ecf9ff83b9b6578c70a232315c10c6d8d13c28aa9da83f983e30f75");
  assert.equal(workload.pinnedExpectedDigests[120], result.finalDigest);
});

test("Genesis selects its Mega Drive .md ROM by the reviewed manifest digest", async () => {
  assert.equal(isFixtureFile("genesis", "README.md"), false);
  assert.equal(isFixtureFile("genesis", "notes.MD"), false);
  assert.equal(isFixtureFile("snes", "homebrew.md"), false);
  assert.equal(isFixtureFile("genesis", "homebrew.md"), true);
  const desc = BUILTIN_SYSTEMS.find(d => d.systemId === "genesis");
  const modulePath = fileURLToPath(new URL("../../../id-explorer/platforms/adapters/genesis.mjs", import.meta.url));
  const workload = await loadAdapterWorkload(modulePath, desc);
  assert.equal(workload.fixtureDigest, "sha256:29de582b5a8bb449fc90faa8bf36a697a13dce0a3c7c9c8c5f482fcc98a40872");
  assert.equal(workload.fixtureBytes.length, 1072);
});

test("Super-CHIP runs a full window without counting a deliberate smoke EXIT as a tick", async () => {
  const desc = BUILTIN_SYSTEMS.find(d => d.systemId === "superchip");
  const modulePath = fileURLToPath(new URL("../../../id-explorer/platforms/adapters/chip8.mjs", import.meta.url));
  const workload = await loadAdapterWorkload(modulePath, desc);
  assert.equal(workload.fixtureDigest, "sha256:236e2e031ed020703f256e0a67f82488acab7815477857ab90e232928d0a52c4");
  assert.equal(workload.fixtureBytes.length, 64);
  const result = await workload.runIteration(workload.seed, Uint8Array.from({ length: 120 }, (_, i) => i));
  assert.equal(result.ticksExecuted, 120);
  assert.equal(result.ticksSkipped, 0);
  assert.equal(result.allFramesAreTypedArray, true);
});
