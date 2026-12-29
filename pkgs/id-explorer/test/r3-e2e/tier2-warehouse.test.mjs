// Round 3 E2E Test Suite — Tier 2: Boundary & Corner Cases (Warehouse, Persistent Cabinets, Admin & Simulator: F1–F9)
// Opaque-box boundary, negative, and corner-case tests against PROJECT.md Interface Contract #1 and ORIGINAL_REQUEST.md.

import test from "node:test";
import assert from "node:assert/strict";
import {
  loadContractModule,
  readExplorerFile,
  fileExists,
  createMockCatalogDb,
  createMockSuperWorldDb,
  createMockWebSocket,
  makeActor,
  makeStoreRequest,
  makeGetStoreRequest,
  createFakeDom,
  sha256Hex,
} from "./harness.mjs";

const ADMIN_ID = "u-" + "a".repeat(64);
const USER_ID = "u-" + "b".repeat(64);
const USER_B_ID = "u-" + "c".repeat(64);
const USER_C_ID = "u-" + "d".repeat(64);
const GUEST_ID = "u-" + "0".repeat(64);

const PLACEMENT_EXPORTS = [
  "createPlacementState",
  "placeNextCabinet",
  "rerollAllCabinets",
  "shuffleWarehouse",
  "syncCabinetRegistration",
  "moveCabinetManual",
  "getFamilyAccentColor",
  "computeClusterOverlay",
];

function slotKey(slot) {
  return `${slot.x},${slot.y},${slot.slotIndex}`;
}

function isServiceVoid(slot) {
  return slot.x % 4 === 3 && slot.y % 4 === 3;
}

function makeSampleCabinet(id, overrides = {}) {
  return {
    id: String(id),
    kind: "roc",
    vmFamily: null,
    origin: "repo",
    title: `Cabinet ${id}`,
    ...overrides,
  };
}

function makePackagePayload(name, extra = {}) {
  const bytes = new TextEncoder().encode(`pkg:${name}:${extra.version ?? "1.0.0"}`).buffer;
  const sha256 = sha256Hex(new Uint8Array(bytes));
  return {
    listing: {
      namespace: extra.namespace ?? USER_ID,
      name,
      title: extra.title ?? `Title ${name}`,
      description: extra.description ?? "Boundary test app",
      version: extra.version ?? "1.0.0",
      shards: extra.shards ?? 1,
      kind: extra.kind ?? "app",
      primaryGenre: extra.primaryGenre ?? "arcade",
      genres: extra.genres ?? ["arcade"],
      ...(extra.systemId ? { systemId: extra.systemId } : {}),
    },
    bytes,
    sha256,
    filename: extra.filename ?? `${name}.wasm`,
  };
}

async function discoverWarehouseSimEntry() {
  assert.ok(fileExists("warehouse-sim/index.html"), "warehouse-sim/index.html must exist");
  const html = await readExplorerFile("warehouse-sim/index.html");
  const match = html.match(/<script\b[^>]*type=["']module["'][^>]*src=["']([^"']+)["'][^>]*>/i);
  assert.ok(match && match[1], "warehouse-sim/index.html must load an external ES module script");
  return `warehouse-sim/${match[1].replace(/^\.\//, "")}`;
}

function assertExpectedDomainError(err, context) {
  assert.ok(err instanceof Error, `${context}: expected an Error instance`);
  assert.ok(
    !(err instanceof TypeError) && !(err instanceof ReferenceError) && !(err instanceof SyntaxError),
    `${context}: unexpected ${err.name} (not a validation rejection): ${err.message}`,
  );
  assert.ok(err.message.length > 0, `${context}: rejection error must have a non-empty message`);
}

function createWarehouseSim(simMod, canvas, seed) {
  const createSim =
    simMod.createSimController ??
    simMod.createSimulator ??
    simMod.createWarehouseSimulator ??
    simMod.WarehouseSimulator;
  assert.equal(
    typeof createSim,
    "function",
    "warehouse-sim module must export createSimController / createSimulator / createWarehouseSimulator",
  );
  return typeof createSim.prototype?.tick === "function" || typeof createSim.prototype?.step === "function"
    ? new createSim({ canvas, seed })
    : createSim({ canvas, seed });
}

function getSimSnapshot(sim) {
  return typeof sim.getSnapshot === "function"
    ? sim.getSnapshot()
    : typeof sim.getState === "function"
      ? sim.getState()
      : sim.state;
}

function getSimPlacementsList(st) {
  const placements = st?.placements ?? st?.placementState?.placements;
  if (placements instanceof Map) return [...placements.values()];
  if (Array.isArray(placements)) return placements;
  if (placements && typeof placements === "object") return Object.values(placements);
  return [];
}

function getSimPlacementCount(st) {
  const placements = st?.placements ?? st?.placementState?.placements;
  if (placements instanceof Map) return placements.size;
  if (Array.isArray(placements)) return placements.length;
  if (placements && typeof placements === "object") return Object.keys(placements).length;
  return st?.count ?? 0;
}

function renderWarehouseSim(simMod, sim, canvas) {
  if (typeof sim.render === "function") {
    sim.render();
  } else if (typeof simMod.renderWarehouseMap === "function") {
    const ctx = canvas.getContext("2d");
    const snap = getSimSnapshot(sim);
    simMod.renderWarehouseMap(ctx, snap, {
      width: canvas.width || 1024,
      height: canvas.height || 768,
    });
  }
}

// ============================================================================
// F1 Boundary & Corner Cases (5 tests)
// ============================================================================

test("F1.B1: zero-coordinate (0,0) boundary is valid and negative slot coordinates are rejected (oracle: PROJECT.md Contract #1 grid bounds)", async () => {
  const wp = await loadContractModule("super/warehouse-placement.mjs", PLACEMENT_EXPORTS);
  let state = wp.createPlacementState({ seed: "zero-boundary" });
  const first = wp.placeNextCabinet(state, makeSampleCabinet("zero-0"));
  state = first.state;
  assert.ok(first.placement.slot.x >= 0 && first.placement.slot.y >= 0, "initial slot must be in non-negative quadrant (>= 0, >= 0)");

  assert.throws(
    () =>
      wp.moveCabinetManual(state, "zero-0", {
        slot: { x: -1, y: 0, slotIndex: 0 },
        worldPos: { x: -2176, y: 0 },
        actor: ADMIN_ID,
        reason: "admin-move",
        timestamp: 1700000001000,
      }),
    "negative grid slot coordinate x=-1 must be rejected",
  );
  assert.throws(
    () =>
      wp.moveCabinetManual(state, "zero-0", {
        slot: { x: 0, y: -2, slotIndex: 0 },
        worldPos: { x: 0, y: 3584 },
        actor: ADMIN_ID,
        reason: "admin-move",
        timestamp: 1700000002000,
      }),
    "negative grid slot coordinate y=-2 must be rejected",
  );
});

test("F1.B2: service voids (3,3) and (7,7) are never assigned as cabinet slots (oracle: super/tube.mjs void invariant)", async () => {
  const wp = await loadContractModule("super/warehouse-placement.mjs", PLACEMENT_EXPORTS);
  let state = wp.createPlacementState({ seed: "void-avoidance" });

  for (let i = 0; i < 160; i++) {
    const res = wp.placeNextCabinet(state, makeSampleCabinet(`v-${i}`));
    state = res.state;
    assert.ok(!isServiceVoid(res.placement.slot), `cabinet v-${i} illegally placed in service void (${res.placement.slot.x},${res.placement.slot.y})`);
  }

  assert.throws(
    () =>
      wp.moveCabinetManual(state, "v-0", {
        slot: { x: 3, y: 3, slotIndex: 0 },
        worldPos: { x: 3 * 2176, y: -3 * 1792 },
        actor: ADMIN_ID,
        reason: "admin-move",
        timestamp: 1700000003000,
      }),
    "explicit manual slot assignment to service void (3,3) must be rejected",
  );
  assert.throws(
    () =>
      wp.moveCabinetManual(state, "v-0", {
        slot: { x: 7, y: 7, slotIndex: 0 },
        worldPos: { x: 7 * 2176, y: -7 * 1792 },
        actor: ADMIN_ID,
        reason: "admin-move",
        timestamp: 1700000004000,
      }),
    "explicit manual slot assignment to service void (7,7) must be rejected",
  );
});

test("F1.B3: large warehouse (500+ cabinets) stays finite, non-negative, and collision-free (oracle: ORIGINAL_REQUEST large warehouse scale)", async () => {
  const wp = await loadContractModule("super/warehouse-placement.mjs", PLACEMENT_EXPORTS);
  let state = wp.createPlacementState({ seed: "scale-520" });
  const slots = new Set();

  for (let i = 0; i < 520; i++) {
    const res = wp.placeNextCabinet(state, makeSampleCabinet(`big-${i}`, {
      kind: i % 4 === 0 ? "cartridge" : "roc",
      vmFamily: i % 4 === 0 ? ["nes", "gb", "chip8", "pico8"][i % 4] : null,
      origin: i % 5 === 0 ? "web" : "repo",
    }));
    state = res.state;
    const { slot, worldPos } = res.placement;
    assert.ok(Number.isFinite(worldPos.x) && Number.isFinite(worldPos.y), `non-finite worldPos at cabinet ${i}`);
    assert.ok(slot.x >= 0 && slot.y >= 0 && !isServiceVoid(slot), `invalid slot at cabinet ${i}`);
    const k = slotKey(slot);
    assert.ok(!slots.has(k), `slot collision at ${k} on cabinet ${i}`);
    slots.add(k);
  }
  assert.equal(slots.size, 520);
});

test("F1.B4: duplicate cabinet ID placement is rejected or idempotent without double-slotting (oracle: PROJECT.md Contract #1 unique cabinet ID)", async () => {
  const wp = await loadContractModule("super/warehouse-placement.mjs", PLACEMENT_EXPORTS);
  let state = wp.createPlacementState({ seed: "dup-id-check" });
  const first = wp.placeNextCabinet(state, makeSampleCabinet("dup-cab"));
  state = first.state;

  let second = null;
  let threw = false;
  try {
    second = wp.placeNextCabinet(state, makeSampleCabinet("dup-cab"));
  } catch (err) {
    assertExpectedDomainError(err, "F1.B4 duplicate cabinet ID");
    threw = true;
  }

  if (!threw) {
    assert.deepEqual(second.placement.slot, first.placement.slot, "idempotent duplicate placement must not allocate a second slot");
    const all = second.state.placements instanceof Map
      ? [...second.state.placements.values()]
      : Array.isArray(second.state.placements)
        ? second.state.placements
        : Object.values(second.state.placements ?? {});
    const matching = all.filter((p) => p.id === "dup-cab");
    assert.equal(matching.length, 1, "duplicate cabinet ID must never appear twice in state");
  }
});

test("F1.B5: empty or missing seed falls back deterministically to cabinet id (oracle: ORIGINAL_REQUEST deterministic seed fallback)", async () => {
  const wp = await loadContractModule("super/warehouse-placement.mjs", PLACEMENT_EXPORTS);
  const cabNoSeed = { id: "fallback-seed-id-42", kind: "roc", vmFamily: null, origin: "repo" };

  const runA = wp.placeNextCabinet(wp.createPlacementState(), cabNoSeed, { timestamp: 1700000000000 });
  const runB = wp.placeNextCabinet(wp.createPlacementState(), { ...cabNoSeed, seed: "" }, { timestamp: 1700000000000 });

  assert.deepEqual(runA.placement.slot, runB.placement.slot, "missing and empty seed must deterministically derive from cabinet id");
  assert.deepEqual(runA.placement.worldPos, runB.placement.worldPos);
  assert.ok(runA.placement.seed != null && String(runA.placement.seed).length > 0, "effective seed must be recorded");
});

// ============================================================================
// F2 Boundary & Corner Cases (5 tests)
// ============================================================================

test("F2.B1: unknown or null vmFamily is handled safely without NaN forces (oracle: PROJECT.md Contract #1 vmFamily safety)", async () => {
  const wp = await loadContractModule("super/warehouse-placement.mjs", PLACEMENT_EXPORTS);
  let state = wp.createPlacementState({ seed: "unknown-vmfamily" });

  const r1 = wp.placeNextCabinet(state, { id: "unk-1", kind: "cartridge", vmFamily: "nonexistent-console-999", origin: "web" });
  state = r1.state;
  const r2 = wp.placeNextCabinet(state, { id: "unk-2", kind: "cartridge", vmFamily: null, origin: "repo" });

  for (const r of [r1, r2]) {
    assert.ok(Number.isFinite(r.placement.worldPos.x) && Number.isFinite(r.placement.worldPos.y), "worldPos must be finite");
    for (const val of Object.values(r.placement.telemetry.forces ?? {})) {
      if (typeof val === "number") assert.ok(Number.isFinite(val), "force magnitude must not be NaN/Infinity");
    }
  }
});

test("F2.B2: isVmHost: true with non-null vmFamily is normalized or rejected so VM host never lands as cartridge (oracle: ORIGINAL_REQUEST VM host classification)", async () => {
  const wp = await loadContractModule("super/warehouse-placement.mjs", PLACEMENT_EXPORTS);
  const state = wp.createPlacementState({ seed: "vm-host-guard" });

  let res = null;
  let threw = false;
  try {
    res = wp.placeNextCabinet(state, {
      id: "bad-host",
      kind: "cartridge",
      isVmHost: true,
      vmFamily: "nes",
      origin: "repo",
    });
  } catch (err) {
    assertExpectedDomainError(err, "F2.B2 isVmHost validation");
    threw = true;
  }

  if (!threw) {
    assert.ok(
      res.placement.kind === "roc" || res.placement.kind === "custom-wasm",
      `VM host must be normalized to roc or custom-wasm, got ${res.placement.kind}`,
    );
    assert.equal(res.placement.vmFamily, null, "VM host must normalize vmFamily to null");
  }
});

test("F2.B3: single-cabinet family (no same-family neighbors) produces finite forces and valid telemetry (oracle: PROJECT.md Contract #1 zero-neighbor stability)", async () => {
  const wp = await loadContractModule("super/warehouse-placement.mjs", PLACEMENT_EXPORTS);
  let state = wp.createPlacementState({ seed: "solo-family" });
  state = wp.placeNextCabinet(state, makeSampleCabinet("r1", { kind: "roc" })).state;
  const solo = wp.placeNextCabinet(state, makeSampleCabinet("solo-zzt", { kind: "cartridge", vmFamily: "zzt", origin: "repo" }));

  assert.ok(Number.isFinite(solo.placement.worldPos.x) && Number.isFinite(solo.placement.worldPos.y));
  assert.ok(solo.placement.telemetry && typeof solo.placement.telemetry.forces === "object");
  for (const val of Object.values(solo.placement.telemetry.forces)) {
    if (typeof val === "number") assert.ok(Number.isFinite(val), "solo family force must be finite");
  }
});

test("F2.B4: all-same-family batch vs mixed-family batch both remain collision-free and produce valid overlays (oracle: ORIGINAL_REQUEST family grouping)", async () => {
  const wp = await loadContractModule("super/warehouse-placement.mjs", PLACEMENT_EXPORTS);

  let sameState = wp.createPlacementState({ seed: "same-family-batch" });
  for (let i = 0; i < 24; i++) {
    sameState = wp.placeNextCabinet(sameState, makeSampleCabinet(`s-${i}`, { kind: "cartridge", vmFamily: "gb" })).state;
  }
  const sameOverlay = wp.computeClusterOverlay(sameState);
  assert.ok(sameOverlay.clusters.length >= 1, "all-same-family batch must produce at least one cluster");

  let mixedState = wp.createPlacementState({ seed: "mixed-family-batch" });
  const fams = ["nes", "gb", "snes", "chip8"];
  for (let i = 0; i < 24; i++) {
    mixedState = wp.placeNextCabinet(mixedState, makeSampleCabinet(`m-${i}`, { kind: "cartridge", vmFamily: fams[i % fams.length] })).state;
  }
  const mixedOverlay = wp.computeClusterOverlay(mixedState);
  assert.ok(mixedOverlay.clusters.length >= 2, "mixed-family batch must separate into multiple clusters");
});

test("F2.B5: extreme force weight overrides (zero weights and huge repulsion) remain bounded without NaN/Infinity (oracle: PROJECT.md Contract #1 numerical stability)", async () => {
  const wp = await loadContractModule("super/warehouse-placement.mjs", PLACEMENT_EXPORTS);

  for (const weights of [
    { clumpWeight: 0, edgePush: 0, familyAttract: 0, familyRepel: 0 },
    { clumpWeight: 1000, edgePush: 1000, familyAttract: 1000, familyRepel: 1000 },
  ]) {
    let state = wp.createPlacementState({ seed: "extreme-weights", weights });
    for (let i = 0; i < 12; i++) {
      const res = wp.placeNextCabinet(state, makeSampleCabinet(`ew-${i}`, {
        kind: i % 2 === 0 ? "cartridge" : "roc",
        vmFamily: i % 2 === 0 ? "nes" : null,
      }), { weights });
      state = res.state;
      assert.ok(Number.isFinite(res.placement.worldPos.x) && Number.isFinite(res.placement.worldPos.y), "worldPos must remain finite under extreme weights");
      assert.ok(res.placement.slot.x >= 0 && res.placement.slot.y >= 0, "slot must remain in non-negative quadrant");
    }
  }
});

// ============================================================================
// F3 Boundary & Corner Cases (5 tests)
// ============================================================================

test("F3.B1: shuffleWarehouse rejects invalid mode and rejects or clamps invalid cycles (0, -1, 99, NaN) (oracle: PROJECT.md Contract #1 shuffleWarehouse validation)", async () => {
  const wp = await loadContractModule("super/warehouse-placement.mjs", PLACEMENT_EXPORTS);
  const init = wp.rerollAllCabinets([makeSampleCabinet("sh-1"), makeSampleCabinet("sh-2")], { seed: "sh-val" });

  assert.throws(
    () => wp.shuffleWarehouse(init.state, { mode: "teleport", cycles: 1 }),
    "invalid shuffle mode must throw",
  );

  for (const badCycles of [0, -2, 10, Number.NaN]) {
    let threw = false;
    let out = null;
    try {
      out = wp.shuffleWarehouse(init.state, { mode: "nudge", cycles: badCycles, seed: "clamp-check" });
    } catch (err) {
      assertExpectedDomainError(err, `F3.B1 invalid cycles=${badCycles}`);
      threw = true;
    }
    if (!threw) {
      const placements = Array.isArray(out.placements) ? out.placements : Object.values(out.placements);
      assert.equal(placements.length, 2, `clamped shuffle for cycles=${badCycles} must still preserve placements`);
      assert.ok(out.history.length <= 2 * 3, `cycles=${badCycles} must be clamped to at most 3 cycles`);
    }
  }
});

test("F3.B2: rerollAllCabinets([]) on empty list returns valid empty state and empty history (oracle: PROJECT.md Contract #1 empty reroll)", async () => {
  const wp = await loadContractModule("super/warehouse-placement.mjs", PLACEMENT_EXPORTS);
  const res = wp.rerollAllCabinets([], { seed: "empty-reroll" });
  const placements = Array.isArray(res.placements) ? res.placements : Object.values(res.placements ?? {});
  assert.equal(placements.length, 0);
  assert.ok(Array.isArray(res.history) && res.history.length === 0);
  assert.ok(res.state != null);
});

test("F3.B3: computeClusterOverlay and telemetry stay valid on 0-cabinet and 1-cabinet states (oracle: PROJECT.md Contract #1 small-N overlay)", async () => {
  const wp = await loadContractModule("super/warehouse-placement.mjs", PLACEMENT_EXPORTS);
  const emptyState = wp.createPlacementState({ seed: "small-n" });
  const emptyOverlay = wp.computeClusterOverlay(emptyState);
  assert.ok(Array.isArray(emptyOverlay.clusters) && emptyOverlay.clusters.length === 0);
  assert.ok(emptyOverlay.epicenters != null && typeof emptyOverlay.epicenters === "object");
  assert.ok(emptyOverlay.edgeCurves != null && typeof emptyOverlay.edgeCurves === "object");

  const one = wp.placeNextCabinet(emptyState, makeSampleCabinet("only-one"));
  const oneOverlay = wp.computeClusterOverlay(one.state);
  assert.ok(Array.isArray(oneOverlay.clusters) && oneOverlay.clusters.length >= 1);
  assert.ok(one.placement.telemetry.epicenters != null);
  assert.ok(one.placement.telemetry.edgeCurve != null);
});

test("F3.B4: consecutive shuffles produce strictly increasing history seq and preserve unique slots (oracle: PROJECT.md Contract #1 monotonic shuffle history)", async () => {
  const wp = await loadContractModule("super/warehouse-placement.mjs", PLACEMENT_EXPORTS);
  const catalog = Array.from({ length: 12 }, (_, i) => makeSampleCabinet(`cs-${i}`));
  const init = wp.rerollAllCabinets(catalog, { seed: "consec-0" });
  const s1 = wp.shuffleWarehouse(init.state, { mode: "nudge", cycles: 1, seed: "consec-1" });
  const s2 = wp.shuffleWarehouse(s1.state, { mode: "reroll", cycles: 1, seed: "consec-2" });

  const combinedSeqs = [...init.history, ...s1.history, ...s2.history].map((h) => h.seq);
  for (let i = 1; i < combinedSeqs.length; i++) {
    assert.ok(combinedSeqs[i] > combinedSeqs[i - 1], `history seq must strictly increase (${combinedSeqs[i]} <= ${combinedSeqs[i - 1]})`);
  }
  const finalPlacements = Array.isArray(s2.placements) ? s2.placements : Object.values(s2.placements);
  assert.equal(new Set(finalPlacements.map((p) => slotKey(p.slot))).size, catalog.length);
});

test("F3.B5: deterministic shuffle replay with explicit seed matches bit-for-bit across independent runs (oracle: PROJECT.md Contract #1 deterministic shuffle)", async () => {
  const wp = await loadContractModule("super/warehouse-placement.mjs", PLACEMENT_EXPORTS);
  const catalog = Array.from({ length: 15 }, (_, i) => makeSampleCabinet(`rep-${i}`));
  const initA = wp.rerollAllCabinets(catalog, { seed: "replay-base" });
  const initB = wp.rerollAllCabinets(catalog, { seed: "replay-base" });

  const shA = wp.shuffleWarehouse(initA.state, { mode: "nudge", cycles: 2, seed: "replay-shuf" });
  const shB = wp.shuffleWarehouse(initB.state, { mode: "nudge", cycles: 2, seed: "replay-shuf" });

  const pA = Array.isArray(shA.placements) ? shA.placements : Object.values(shA.placements);
  const pB = Array.isArray(shB.placements) ? shB.placements : Object.values(shB.placements);
  assert.equal(pA.length, pB.length);
  for (let i = 0; i < pA.length; i++) {
    assert.deepEqual(pA[i].slot, pB[i].slot);
    assert.deepEqual(pA[i].worldPos, pB[i].worldPos);
  }
});

// ============================================================================
// F4 Boundary & Corner Cases (5 tests)
// ============================================================================

test("F4.B1: simulator handles 0-tick render and reset back to 0 placements cleanly (oracle: PROJECT.md F4 simulator reset)", async (t) => {
  const dom = createFakeDom();
  t.after(() => dom.restore());

  const entryPath = await discoverWarehouseSimEntry();
  const simMod = await loadContractModule(entryPath);

  const canvas = dom.document.createElement("canvas");
  canvas.width = 1024;
  canvas.height = 768;
  const sim = createWarehouseSim(simMod, canvas, "sim-reset");

  renderWarehouseSim(simMod, sim, canvas);
  const stepFn = sim.tick ?? sim.step;
  stepFn.call(sim);
  stepFn.call(sim);
  assert.equal(getSimPlacementCount(getSimSnapshot(sim)), 2, "two ticks must produce 2 placements before reset");

  assert.equal(typeof sim.reset, "function", "simulator must expose reset()");
  sim.reset();

  const count = getSimPlacementCount(getSimSnapshot(sim));
  assert.equal(count, 0, "reset() must clear placements back to 0");
});

test("F4.B2: rapid tick burst of 50 ticks produces no NaN canvas coordinates (oracle: PROJECT.md F4 canvas coordinate finiteness)", async (t) => {
  const dom = createFakeDom();
  t.after(() => dom.restore());

  const entryPath = await discoverWarehouseSimEntry();
  const simMod = await loadContractModule(entryPath);

  const canvas = dom.document.createElement("canvas");
  canvas.width = 1024;
  canvas.height = 768;
  const sim = createWarehouseSim(simMod, canvas, "sim-burst-50");

  const stepFn = sim.tick ?? sim.step;
  for (let i = 0; i < 50; i++) stepFn.call(sim);
  renderWarehouseSim(simMod, sim, canvas);

  const ctx = canvas.getContext("2d");
  assert.ok(ctx.ops.length > 0, "burst render must emit draw calls");
  for (const op of ctx.ops) {
    for (const arg of op.args) {
      if (typeof arg === "number") {
        assert.ok(Number.isFinite(arg), `canvas op ${op.op} received non-finite coordinate: ${arg}`);
      }
    }
  }
});

test("F4.B3: extreme toggle ratios (100% cartridges, 100% web-published, 0% clumping) do not crash (oracle: ORIGINAL_REQUEST simulator ratio extremes)", async (t) => {
  const dom = createFakeDom();
  t.after(() => dom.restore());

  const entryPath = await discoverWarehouseSimEntry();
  const simMod = await loadContractModule(entryPath);

  const canvas = dom.document.createElement("canvas");
  canvas.width = 1024;
  canvas.height = 768;
  const sim = createWarehouseSim(simMod, canvas, "sim-extremes");

  const setOpts = sim.setOptions ?? sim.updateSettings ?? sim.setConfig;
  const stepFn = sim.tick ?? sim.step;
  assert.equal(typeof setOpts, "function");

  for (const cfg of [
    {
      cartridgeRatio: 1,
      webRatio: 0,
      clumpWeight: 0,
      ratios: { repoRoc: 0, repoCustomWasm: 0, repoCartridge: 100, webRoc: 0, webCustomWasm: 0, webCartridge: 0 },
      grouping: { clumpPreference: 0 },
    },
    {
      cartridgeRatio: 0,
      webRatio: 1,
      clumpWeight: 0,
      ratios: { repoRoc: 0, repoCustomWasm: 0, repoCartridge: 0, webRoc: 100, webCustomWasm: 0, webCartridge: 0 },
      grouping: { clumpPreference: 0 },
    },
    {
      cartridgeRatio: 1,
      webRatio: 1,
      clumpWeight: 0,
      ratios: { repoRoc: 0, repoCustomWasm: 0, repoCartridge: 0, webRoc: 0, webCustomWasm: 0, webCartridge: 100 },
      grouping: { clumpPreference: 0 },
    },
  ]) {
    setOpts.call(sim, cfg);
    for (let i = 0; i < 6; i++) stepFn.call(sim);
  }
  renderWarehouseSim(simMod, sim, canvas);

  const snap = getSimSnapshot(sim);
  const placements = getSimPlacementsList(snap);
  assert.ok(placements.length >= 18, `expected >= 18 placements after 3x6 extreme ticks, got ${placements.length}`);
  for (const p of placements) {
    assert.ok(
      Number.isFinite(p?.worldPos?.x) && Number.isFinite(p?.worldPos?.y),
      `placement ${p?.id} must have finite worldPos under extreme configs`,
    );
  }
  const ctx = canvas.getContext("2d");
  assert.ok(ctx.ops.length > 0, "extreme config render must emit canvas draw operations");
  for (const op of ctx.ops) {
    for (const arg of op.args) {
      if (typeof arg === "number") {
        assert.ok(Number.isFinite(arg), `canvas op ${op.op} received non-finite coordinate under extreme config: ${arg}`);
      }
    }
  }
});

test("F4.B4: pause and resume preserve exact placement state (oracle: PROJECT.md F4 pause/resume invariant)", async (t) => {
  const dom = createFakeDom();
  t.after(() => dom.restore());

  const entryPath = await discoverWarehouseSimEntry();
  const simMod = await loadContractModule(entryPath);

  const canvas = dom.document.createElement("canvas");
  canvas.width = 1024;
  canvas.height = 768;
  const sim = createWarehouseSim(simMod, canvas, "sim-pause");

  const stepFn = sim.tick ?? sim.step;
  for (let i = 0; i < 5; i++) stepFn.call(sim);

  const pauseFn = sim.pause ?? sim.stop;
  const resumeFn = sim.resume ?? sim.start ?? sim.play;
  assert.equal(typeof pauseFn, "function", "simulator must expose pause()/stop()");
  assert.equal(typeof resumeFn, "function", "simulator must expose resume()/start()/play()");

  pauseFn.call(sim);
  const before = structuredClone(getSimSnapshot(sim));
  const beforeCount = getSimPlacementCount(before);
  assert.ok(beforeCount >= 5, `expected at least 5 placements before pause/resume, got ${beforeCount}`);

  resumeFn.call(sim);
  pauseFn.call(sim);
  const after = getSimSnapshot(sim);
  const afterCount = getSimPlacementCount(after);
  assert.equal(
    afterCount,
    beforeCount,
    "pause/resume without ticking must preserve exact placement count",
  );
});

test("F4.B5: unknown or out-of-range toggle values are rejected or clamped cleanly without NaN (oracle: PROJECT.md F4 toggle validation)", async (t) => {
  const dom = createFakeDom();
  t.after(() => dom.restore());

  const entryPath = await discoverWarehouseSimEntry();
  const simMod = await loadContractModule(entryPath);

  const canvas = dom.document.createElement("canvas");
  canvas.width = 1024;
  canvas.height = 768;
  const sim = createWarehouseSim(simMod, canvas, "sim-bad-toggles");

  const setOpts = sim.setOptions ?? sim.updateSettings ?? sim.setConfig;
  const stepFn = sim.tick ?? sim.step;
  assert.equal(typeof setOpts, "function");

  try {
    setOpts.call(sim, {
      cartridgeRatio: -5,
      webRatio: 999,
      clumpWeight: Number.NaN,
      unknownFlag: "bogus",
      ratios: { repoRoc: -5, repoCartridge: 999 },
      grouping: { clumpPreference: Number.NaN },
    });
  } catch (err) {
    assertExpectedDomainError(err, "F4.B5 invalid toggle rejection");
  }
  stepFn.call(sim);
  renderWarehouseSim(simMod, sim, canvas);

  const ctx = canvas.getContext("2d");
  assert.ok(ctx.ops.length > 0, "render after bad toggle input must still emit canvas draw operations");
  for (const op of ctx.ops) {
    for (const arg of op.args) {
      if (typeof arg === "number") assert.ok(Number.isFinite(arg), "canvas must never receive NaN after bad toggle input");
    }
  }
});

// ============================================================================
// F5 Boundary & Corner Cases (5 tests)
// ============================================================================

test("F5.B1: guest actor cannot publish out-of-repo app (rejected with 403) (oracle: Catalog.checkPublisher guest exclusion)", async (t) => {
  const { Catalog } = await loadContractModule("src/catalog.mjs", ["Catalog"]);
  const db = createMockCatalogDb();
  t.after(() => db.close());

  const catalog = new Catalog(db.sql, []);
  const guest = makeActor({ id: GUEST_ID, guest: true, admin: false });

  assert.throws(
    () => db.transactionSync(() => catalog.publish(guest, makePackagePayload("guest-app", { namespace: GUEST_ID }))),
    (err) => err && err.status === 403,
    "guest publish must fail with HTTP 403",
  );
});

test("F5.B2: publishing into reserved 'id' namespace is rejected with 403 (oracle: Catalog.checkPublisher reserved namespace)", async (t) => {
  const { Catalog } = await loadContractModule("src/catalog.mjs", ["Catalog"]);
  const db = createMockCatalogDb();
  t.after(() => db.close());

  const catalog = new Catalog(db.sql, []);
  const publisher = makeActor({ id: USER_ID, admin: false });

  assert.throws(
    () => db.transactionSync(() => catalog.publish(publisher, makePackagePayload("spoofed-id", { namespace: "id" }))),
    (err) => err && err.status === 403,
    "publishing into reserved 'id' namespace must fail with 403",
  );
});

test("F5.B3: hidden out-of-repo app is excluded from visible public catalog while retaining its reserved placement (oracle: PROJECT.md F5/F6 hidden placement retention)", async (t) => {
  const { Catalog } = await loadContractModule("src/catalog.mjs", ["Catalog"]);
  const db = createMockCatalogDb();
  t.after(() => db.close());

  const catalog = new Catalog(db.sql, []);
  const publisher = makeActor({ id: USER_ID, admin: false });
  const admin = makeActor({ id: ADMIN_ID, admin: true });
  const guest = makeActor({ id: GUEST_ID, guest: true });

  const { id } = db.transactionSync(() => catalog.publish(publisher, makePackagePayload("hide-me")));
  const beforeRow = db.sql.exec("SELECT * FROM cabinet_placements WHERE id = ?", id).toArray()[0];
  assert.ok(beforeRow, "published app must have a placement row");

  db.transactionSync(() => catalog.write(admin, { op: "hide", id, hidden: true }));

  const publicSnap = catalog.read(guest);
  assert.ok(!publicSnap.listings.some((l) => l.id === id), "hidden app must not appear in public listings");
  const afterRow = db.sql.exec("SELECT * FROM cabinet_placements WHERE id = ?", id).toArray()[0];
  assert.deepEqual(afterRow, beforeRow, "hiding an app must retain its reserved placement row");
});

test("F5.B4: malformed and javascript: launch URLs are rejected by cabinetURL (oracle: super/cabinet.mjs URL safety)", async () => {
  const { cabinetURL } = await loadContractModule("super/cabinet.mjs", ["cabinetURL"]);
  const origin = "https://id.test";

  assert.equal(cabinetURL({ id: "x1", launch: "javascript:alert(1)" }, origin), null);
  assert.equal(cabinetURL({ id: "x2", launch: "data:text/html,<script>alert(1)</script>" }, origin), null);
  assert.equal(cabinetURL({ id: "x3", launch: "https://evil.example/try/player/" }, origin), null);
  assert.equal(cabinetURL({ id: "x4", launch: "https://user:pass@id.test/try/player/" }, origin), null);
  assert.equal(cabinetURL({ id: "x5", launch: "/not-try/player/" }, origin), null);
});

test("F5.B5: repeated publishes across different out-of-repo namespaces receive distinct non-colliding cabinet slots (oracle: PROJECT.md F5 collision freedom)", async (t) => {
  const { Catalog } = await loadContractModule("src/catalog.mjs", ["Catalog"]);
  const db = createMockCatalogDb();
  t.after(() => db.close());

  const catalog = new Catalog(db.sql, []);
  const actors = [USER_ID, USER_B_ID, USER_C_ID].map((id) => makeActor({ id, admin: false }));
  const ids = [];

  for (let i = 0; i < actors.length; i++) {
    for (let j = 0; j < 2; j++) {
      const { id } = db.transactionSync(() =>
        catalog.publish(actors[i], makePackagePayload(`ns-app-${i}-${j}`, { namespace: actors[i].id })),
      );
      ids.push(id);
    }
  }

  const rows = db.sql.exec("SELECT * FROM cabinet_placements").toArray();
  assert.equal(rows.length, ids.length, "every published app across namespaces must have a placement");
  const slotKeys = new Set(rows.map((r) => `${r.slot_x ?? r.tile_x ?? r.x},${r.slot_y ?? r.tile_y ?? r.y},${r.slot_index ?? r.slot}`));
  assert.equal(slotKeys.size, ids.length, "all multi-namespace placements must occupy distinct slots");
});

// ============================================================================
// F6 Boundary & Corner Cases (5 tests)
// ============================================================================

test("F6.B1: hiding first cabinet in catalog does not shift slots of cabinets 2..N (oracle: PROJECT.md F6 no index shift)", async (t) => {
  const { Catalog } = await loadContractModule("src/catalog.mjs", ["Catalog"]);
  const db = createMockCatalogDb();
  t.after(() => db.close());

  const catalog = new Catalog(db.sql, []);
  const pub = makeActor({ id: USER_ID, admin: false });
  const admin = makeActor({ id: ADMIN_ID, admin: true });

  const ids = [];
  for (let i = 0; i < 5; i++) {
    ids.push(db.transactionSync(() => catalog.publish(pub, makePackagePayload(`seq-app-${i}`))).id);
  }
  const beforeRest = ids.slice(1).map((id) => db.sql.exec("SELECT * FROM cabinet_placements WHERE id = ?", id).toArray()[0]);

  db.transactionSync(() => catalog.write(admin, { op: "hide", id: ids[0], hidden: true }));

  const afterRest = ids.slice(1).map((id) => db.sql.exec("SELECT * FROM cabinet_placements WHERE id = ?", id).toArray()[0]);
  assert.deepEqual(afterRest, beforeRest, "hiding cabinet 0 must not shift slots of cabinets 1..4");
});

test("F6.B2: re-publishing an app 5 times creates 0 spurious move history entries (oracle: ORIGINAL_REQUEST updates do not move cabinets)", async (t) => {
  const { Catalog } = await loadContractModule("src/catalog.mjs", ["Catalog"]);
  const db = createMockCatalogDb();
  t.after(() => db.close());

  const catalog = new Catalog(db.sql, []);
  const pub = makeActor({ id: USER_ID, admin: false });

  const { id } = db.transactionSync(() => catalog.publish(pub, makePackagePayload("repub-5", { version: "1.0.0" })));
  const initialCount = db.sql.exec("SELECT count(*) AS n FROM cabinet_location_history WHERE id = ?", id).one().n;
  assert.equal(initialCount, 1, "initial publish should create exactly 1 placement history entry");

  for (let v = 2; v <= 6; v++) {
    db.transactionSync(() => catalog.publish(pub, makePackagePayload("repub-5", { version: `${v}.0.0` })));
  }

  const finalCount = db.sql.exec("SELECT count(*) AS n FROM cabinet_location_history WHERE id = ?", id).one().n;
  assert.equal(finalCount, initialCount, "5 re-publishes must create 0 spurious cabinet move history entries");
});

test("F6.B3: attempting to mutate or delete cabinet_location_history via public store API is rejected (oracle: PROJECT.md F6 append-only history)", async (t) => {
  const { Catalog } = await loadContractModule("src/catalog.mjs", ["Catalog"]);
  const { storeResponse } = await loadContractModule("src/store.mjs", ["storeResponse"]);
  const db = createMockCatalogDb();
  t.after(() => db.close());

  const catalog = new Catalog(db.sql, []);
  const pub = makeActor({ id: USER_ID, admin: false });
  const admin = makeActor({ id: ADMIN_ID, admin: true });

  const { id } = db.transactionSync(() => catalog.publish(pub, makePackagePayload("append-only-hist")));
  const beforeRows = db.sql
    .exec("SELECT * FROM cabinet_location_history WHERE id = ? ORDER BY seq ASC", id)
    .toArray();
  assert.ok(beforeRows.length >= 1, "cabinet_location_history table must exist and contain initial placement row");

  for (const op of ["cabinet_history_delete", "cabinet_history_clear", "delete_cabinet_history"]) {
    const res = await storeResponse(makeStoreRequest(op, { id }), db, admin, null, null);
    assert.ok(res.status >= 400 && res.status < 500, `history mutation op "${op}" must be rejected with 4xx, got ${res.status}`);
  }

  const afterRows = db.sql
    .exec("SELECT * FROM cabinet_location_history WHERE id = ? ORDER BY seq ASC", id)
    .toArray();
  assert.deepEqual(afterRows, beforeRows, "cabinet_location_history rows must remain completely unchanged in SQLite after rejected mutation attempts");
});

test("F6.B4: querying placement or history for unknown cabinet ID returns safe empty/404 response without 500 (oracle: PROJECT.md F6 safe query boundary)", async (t) => {
  const { storeResponse } = await loadContractModule("src/store.mjs", ["storeResponse"]);
  const db = createMockCatalogDb();
  t.after(() => db.close());

  const admin = makeActor({ id: ADMIN_ID, admin: true });
  const res = await storeResponse(
    makeGetStoreRequest({ cabinetHistory: "does-not-exist-99999" }),
    db,
    admin,
    null,
    null,
  );
  assert.ok(res.status === 200 || res.status === 404, `unknown cabinet history query must return 200 (empty) or 404, got ${res.status}`);
  if (res.status === 200) {
    const body = await res.json();
    assert.ok(
      Array.isArray(body) || Array.isArray(body?.history) || Array.isArray(body?.entries),
      `cabinetHistory query must return a history array or { history/entries } payload, got keys: ${body && typeof body === "object" ? Object.keys(body).join(", ") : typeof body}`,
    );
    assert.equal(body?.listings, undefined, "cabinetHistory query must not fall through to full catalog snapshot");
    const entries = Array.isArray(body) ? body : body.history ?? body.entries;
    assert.equal(entries.length, 0, "unknown cabinet ID must return empty history list");
  }
});

test("F6.B5: rolled-back transactionSync leaves no partial placement row or orphaned history row (oracle: Catalog DO SQLite atomicity)", async (t) => {
  const { Catalog } = await loadContractModule("src/catalog.mjs", ["Catalog"]);
  const db = createMockCatalogDb();
  t.after(() => db.close());

  const catalog = new Catalog(db.sql, []);
  const pub = makeActor({ id: USER_ID, admin: false });

  assert.throws(() => {
    db.transactionSync(() => {
      catalog.publish(pub, makePackagePayload("rollback-app"));
      throw new Error("simulated failure after publish");
    });
  }, /simulated failure/);

  const placements = db.sql.exec("SELECT * FROM cabinet_placements").toArray();
  const history = db.sql.exec("SELECT * FROM cabinet_location_history").toArray();
  assert.equal(placements.length, 0, "rolled-back publish must leave 0 cabinet_placements rows");
  assert.equal(history.length, 0, "rolled-back publish must leave 0 cabinet_location_history rows");
});

// ============================================================================
// F7 Boundary & Corner Cases (5 tests)
// ============================================================================

test("F7.B1: negative or out-of-bounds world coordinates in tube.mjs return safe tile objects without throwing (oracle: super/tube.mjs bounds safety)", async () => {
  const tube = await loadContractModule("super/tube.mjs", ["warehouse"]);
  const wh = tube.warehouse({
    player: { x: 0, y: 0 },
    catalog: [{ id: "p1", title: "P1" }],
    placements: () => new Map(),
    people: () => [],
    local: (_k, d) => d,
    save: () => {},
    online: () => true,
    say: () => {},
    close: () => {},
    sound: () => {},
  });

  const neg = wh.objects(-50000, 50000);
  assert.ok(Array.isArray(neg), "negative/out-of-bounds query must return an array safely");
});

test("F7.B2: cabinet with large slotOffset renders at exact worldPos without clipping or NaN (oracle: PROJECT.md F7 large offset rendering)", async () => {
  const tube = await loadContractModule("super/tube.mjs", ["warehouse"]);
  const exactPos = { x: 1840.25, y: -1420.75 };
  const placements = new Map([
    [
      "big-offset",
      {
        id: "big-offset",
        slot: { x: 0, y: 0, slotIndex: 0 },
        worldPos: exactPos,
        slotOffset: { dx: 1500.25, dy: -1100.75 },
        familyAccent: "#44ddaa",
      },
    ],
  ]);

  const wh = tube.warehouse({
    player: exactPos,
    catalog: [{ id: "big-offset", title: "Big Offset" }],
    placements: () => placements,
    people: () => [],
    local: (_k, d) => d,
    save: () => {},
    online: () => true,
    say: () => {},
    close: () => {},
    sound: () => {},
  });

  const found = wh.objects(exactPos.x, exactPos.y).find((o) => o.kind === "cabinet" && o.game?.id === "big-offset");
  assert.ok(found, "cabinet with large slotOffset must be found at its exact worldPos");
  assert.equal(found.x, exactPos.x);
  assert.equal(found.y, exactPos.y);
});

test("F7.B3: cabinet missing a placement record falls back cleanly without crashing warehouse.objects() (oracle: PROJECT.md F7 missing placement fallback)", async () => {
  const tube = await loadContractModule("super/tube.mjs", ["warehouse"]);
  const wh = tube.warehouse({
    player: { x: 0, y: 0 },
    catalog: [
      { id: "has-placement", title: "Has Placement" },
      { id: "missing-placement", title: "Missing Placement" },
    ],
    placements: () =>
      new Map([
        [
          "has-placement",
          {
            id: "has-placement",
            slot: { x: 0, y: 0, slotIndex: 0 },
            worldPos: { x: 300, y: -200 },
            slotOffset: { dx: 0, dy: 0 },
          },
        ],
      ]),
    people: () => [],
    local: (_k, d) => d,
    save: () => {},
    online: () => true,
    say: () => {},
    close: () => {},
    sound: () => {},
  });

  const objs = wh.objects(300, -200);
  assert.ok(Array.isArray(objs), "missing placement record must not crash warehouse.objects()");
  const placed = objs.find((o) => o.kind === "cabinet" && o.game?.id === "has-placement");
  assert.ok(placed, "cabinet with placement record must be rendered by warehouse.objects()");
  assert.equal(placed.x, 300, "has-placement must render at supplied worldPos.x (300)");
  assert.equal(placed.y, -200, "has-placement must render at supplied worldPos.y (-200)");
});

test("F7.B4: tile (3,3) service void remains non-cabinet even with custom placements (oracle: super/tube.mjs void non-cabinet invariant)", async () => {
  const tube = await loadContractModule("super/tube.mjs", ["warehouse"]);
  const voidCenter = { x: 3 * tube.WAREHOUSE_W, y: -3 * tube.WAREHOUSE_H };
  const placements = new Map([
    [
      "void-test",
      {
        id: "void-test",
        slot: { x: 3, y: 3, slotIndex: 0 },
        worldPos: voidCenter,
        slotOffset: { dx: 0, dy: 0 },
        familyAccent: "#ff5555",
      },
    ],
  ]);
  const wh = tube.warehouse({
    player: voidCenter,
    catalog: [{ id: "void-test", title: "Void Test" }],
    placements: () => placements,
    people: () => [],
    local: (_k, d) => d,
    save: () => {},
    online: () => true,
    say: () => {},
    close: () => {},
    sound: () => {},
  });

  const objs = wh.objects(voidCenter.x, voidCenter.y);
  const cabs = objs.filter((o) => o.kind === "cabinet");
  assert.equal(cabs.length, 0, "service void tile (3,3) must contain 0 cabinets even when a custom placement targets (3,3)");
});

test("F7.B5: getFamilyAccentColor fallback for unknown/missing vmFamily returns valid CSS color string (oracle: PROJECT.md Contract #1 accent color fallback)", async () => {
  const wp = await loadContractModule("super/warehouse-placement.mjs", PLACEMENT_EXPORTS);
  for (const input of [
    { id: "x", kind: "cartridge", vmFamily: "unknown-vm-xyz" },
    { id: "y", kind: "unknown" },
    {},
    null,
  ]) {
    const color = wp.getFamilyAccentColor(input);
    assert.equal(typeof color, "string", "accent fallback must be a string");
    assert.ok(/^#[0-9a-f]{3,8}$|^hsl|^rgb/i.test(color.trim()), `accent fallback "${color}" must be a valid CSS color`);
  }
});

// ============================================================================
// F8 Boundary & Corner Cases (5 tests)
// ============================================================================

test("F8.B1: syncCabinetRegistration on unknown cabinetId throws cleanly (oracle: PROJECT.md Contract #1 unknown cabinetId)", async () => {
  const wp = await loadContractModule("super/warehouse-placement.mjs", PLACEMENT_EXPORTS);
  const state = wp.createPlacementState({ seed: "sync-unknown" });
  assert.throws(
    () => wp.syncCabinetRegistration(state, "does-not-exist", { actor: ADMIN_ID, timestamp: 1700000000000 }),
    "syncCabinetRegistration must throw for unknown cabinetId",
  );
});

test("F8.B2: syncCabinetRegistration picks NEXT closest unselected slot when nearest slot is occupied (oracle: ORIGINAL_REQUEST closest unselected slot)", async () => {
  const wp = await loadContractModule("super/warehouse-placement.mjs", PLACEMENT_EXPORTS);
  let state = wp.createPlacementState({ seed: "sync-occupied-nearest" });

  const c1 = wp.placeNextCabinet(state, makeSampleCabinet("occupant"));
  state = c1.state;
  const c2 = wp.placeNextCabinet(state, makeSampleCabinet("mover"));
  state = c2.state;

  // Drop mover right on top of occupant's worldPos
  const targetPos = { x: c1.placement.worldPos.x + 2.5, y: c1.placement.worldPos.y - 1.25 };
  const moved = wp.moveCabinetManual(state, "mover", {
    worldPos: targetPos,
    actor: ADMIN_ID,
    reason: "admin-pickup-drop",
    timestamp: 1700000100000,
  });
  state = moved.state ?? state;

  const synced = wp.syncCabinetRegistration(state, "mover", {
    actor: ADMIN_ID,
    timestamp: 1700000105000,
  });

  assert.notEqual(
    slotKey(synced.placement.slot),
    slotKey(c1.placement.slot),
    "syncCabinetRegistration must NEVER collide with already-occupied nearest slot",
  );
  assert.ok(Object.is(synced.placement.worldPos.x, targetPos.x), "worldPos.x must still be bit-exact");
  assert.ok(Object.is(synced.placement.worldPos.y, targetPos.y), "worldPos.y must still be bit-exact");
});

test("F8.B3: syncCabinetRegistration on a cabinet already at its closest slot preserves exact worldPos and slot (oracle: PROJECT.md Contract #1 idempotent sync)", async () => {
  const wp = await loadContractModule("super/warehouse-placement.mjs", PLACEMENT_EXPORTS);
  let state = wp.createPlacementState({ seed: "sync-noop" });
  const c1 = wp.placeNextCabinet(state, makeSampleCabinet("already-closest"));
  state = c1.state;

  const synced = wp.syncCabinetRegistration(state, "already-closest", {
    actor: ADMIN_ID,
    timestamp: 1700000200000,
  });

  assert.deepEqual(synced.placement.slot, c1.placement.slot, "cabinet already at its closest slot should keep that slot");
  assert.ok(Object.is(synced.placement.worldPos.x, c1.placement.worldPos.x), "worldPos.x must be bit-exact");
  assert.ok(Object.is(synced.placement.worldPos.y, c1.placement.worldPos.y), "worldPos.y must be bit-exact");
});

test("F8.B4: non-admin WebSocket pickup/drop/sync returns 'Admin access required' (oracle: PROJECT.md F8 root-admin enforcement)", async (t) => {
  const { SuperWorld } = await loadContractModule("super/world.mjs", ["SuperWorld"]);
  const db = createMockSuperWorldDb();
  t.after(() => db.close());

  const sockets = [];
  const ctx = {
    storage: db,
    getWebSockets: () => sockets,
    acceptWebSocket: (ws) => sockets.push(ws),
  };
  const world = new SuperWorld(ctx, {});
  const userWs = createMockWebSocket(USER_ID, { rootAdmin: false, attachment: { tokens: 35 } });
  sockets.push(userWs);

  await world.webSocketMessage(
    userWs,
    JSON.stringify({ type: "hi", key: "00000000-0000-4000-8000-000000000002", name: "Visitor" }),
  );

  for (const [idx, msg] of [
    { type: "admin", op: "cabinet-pickup", cabinetId: "pong" },
    { type: "admin", op: "cabinet-drop", cabinetId: "pong", x: 200, y: -200 },
    { type: "admin", op: "cabinet-sync-registration", cabinetId: "pong" },
  ].entries()) {
    userWs.packets.length = 0;
    await world.webSocketMessage(userWs, JSON.stringify({ ...msg, request: idx + 1 }));
    const denied = userWs.packets.some(
      (p) => p && p.type === "admin" && /admin access required/i.test(String(p.error ?? "")),
    );
    assert.ok(
      denied,
      `non-admin ${msg.op} must respond with { type: "admin", error: "Admin access required" }, got: ${JSON.stringify(userWs.packets)}`,
    );
  }
});

test("F8.B5: dropping at extreme or negative world coordinates is handled/clamped safely without NaN (oracle: PROJECT.md Contract #1 worldPos bounds)", async () => {
  const wp = await loadContractModule("super/warehouse-placement.mjs", PLACEMENT_EXPORTS);
  let state = wp.createPlacementState({ seed: "extreme-drop" });
  const c1 = wp.placeNextCabinet(state, makeSampleCabinet("drop-extreme"));
  state = c1.state;

  assert.throws(
    () =>
      wp.moveCabinetManual(state, "drop-extreme", {
        worldPos: { x: Number.NaN, y: -100 },
        actor: ADMIN_ID,
        reason: "admin-pickup-drop",
        timestamp: 1700000300000,
      }),
    "NaN worldPos must be rejected",
  );

  let threw = false;
  let moved = null;
  try {
    moved = wp.moveCabinetManual(state, "drop-extreme", {
      worldPos: { x: -999999, y: 999999 },
      actor: ADMIN_ID,
      reason: "admin-pickup-drop",
      timestamp: 1700000305000,
    });
  } catch (err) {
    assertExpectedDomainError(err, "F8.B5 extreme worldPos");
    threw = true;
  }
  if (!threw) {
    assert.ok(Number.isFinite(moved.placement.worldPos.x) && Number.isFinite(moved.placement.worldPos.y));
    assert.ok(Number.isFinite(moved.placement.slotOffset.dx) && Number.isFinite(moved.placement.slotOffset.dy));
  }
});

// ============================================================================
// F9 Boundary & Corner Cases (5 tests)
// ============================================================================

test("F9.B1: non-admin authenticated user is rejected with 403 on cabinet move, sync, shuffle, featured, and arcade-layout ops (oracle: PROJECT.md F9 admin auth)", async (t) => {
  const { storeResponse } = await loadContractModule("src/store.mjs", ["storeResponse"]);
  const db = createMockCatalogDb();
  t.after(() => db.close());

  const user = makeActor({ id: USER_ID, admin: false });
  const ops = [
    ["cabinet_move", { id: "pong", worldPos: { x: 100, y: -100 } }],
    ["cabinet_sync", { id: "pong" }],
    ["warehouse_shuffle", { mode: "nudge", cycles: 1 }],
    ["feature", { id: "pong", featured: true }],
    ["arcade_layout", { slots: ["pong"] }],
  ];

  for (const [op, payload] of ops) {
    const res = await storeResponse(makeStoreRequest(op, payload), db, user, null, null);
    assert.equal(res.status, 403, `non-admin ${op} must return 403, got ${res.status}`);
  }
});

test("F9.B2: guest actor is rejected with 403 on all admin store ops (oracle: PROJECT.md F9 guest denial)", async (t) => {
  const { storeResponse } = await loadContractModule("src/store.mjs", ["storeResponse"]);
  const db = createMockCatalogDb();
  t.after(() => db.close());

  const guest = makeActor({ id: GUEST_ID, guest: true, admin: false });
  for (const [op, payload] of [
    ["cabinet_move", { id: "pong", worldPos: { x: 100, y: -100 } }],
    ["cabinet_sync", { id: "pong" }],
    ["warehouse_shuffle", { mode: "nudge", cycles: 1 }],
    ["feature", { id: "pong", featured: true }],
    ["arcade_layout", { slots: ["pong"] }],
  ]) {
    const res = await storeResponse(makeStoreRequest(op, payload), db, guest, null, null);
    assert.equal(res.status, 403, `guest ${op} must return 403, got ${res.status}`);
  }
});

test("F9.B3: publisher API token (idp_*, admin: false) is rejected with 403 on admin ops (oracle: src/store.mjs token scope enforcement)", async (t) => {
  const { storeResponse } = await loadContractModule("src/store.mjs", ["storeResponse"]);
  const db = createMockCatalogDb();
  t.after(() => db.close());

  const tokenActor = makeActor({
    id: USER_ID,
    admin: false,
    apiToken: true,
    scopes: ["read", "publish", "rollback"],
  });

  for (const [op, payload] of [
    ["cabinet_move", { id: "pong", worldPos: { x: 100, y: -100 } }],
    ["feature", { id: "pong", featured: true }],
    ["arcade_layout", { slots: ["pong"] }],
  ]) {
    const res = await storeResponse(makeStoreRequest(op, payload), db, tokenActor, null, null);
    assert.equal(res.status, 403, `publisher API token ${op} must return 403, got ${res.status}`);
  }
});

test("F9.B4: invalid Arcade room layout (>24 slots, duplicate slots, unknown app IDs) rejected with 400 (oracle: PROJECT.md F9 arcade layout validation)", async (t) => {
  const { storeResponse } = await loadContractModule("src/store.mjs", ["storeResponse"]);
  const db = createMockCatalogDb();
  t.after(() => db.close());

  const admin = makeActor({ id: ADMIN_ID, admin: true });
  const listData = await (await storeResponse(makeGetStoreRequest(), db, admin, null, null)).json();
  const validIds = listData.listings.slice(0, 26).map((l) => l.id);

  // First confirm arcade_layout is supported for valid input so 400 checks cannot pass on "Unknown catalog command"
  const okRes = await storeResponse(
    makeStoreRequest("arcade_layout", { slots: validIds.slice(0, 4) }),
    db,
    admin,
    null,
    null,
  );
  assert.equal(okRes.status, 200, `valid arcade_layout must succeed with 200 before testing invalid layouts, got ${okRes.status}`);

  // >24 slots
  const tooMany = await storeResponse(
    makeStoreRequest("arcade_layout", { slots: validIds.slice(0, 25) }),
    db,
    admin,
    null,
    null,
  );
  assert.equal(tooMany.status, 400, `>24 arcade slots must return 400, got ${tooMany.status}`);

  // Duplicate slots
  const dup = await storeResponse(
    makeStoreRequest("arcade_layout", { slots: [validIds[0], validIds[0]] }),
    db,
    admin,
    null,
    null,
  );
  assert.equal(dup.status, 400, `duplicate arcade slots must return 400, got ${dup.status}`);

  // Unknown app ID
  const unknown = await storeResponse(
    makeStoreRequest("arcade_layout", { slots: ["definitely-unknown-app-id-99999"] }),
    db,
    admin,
    null,
    null,
  );
  assert.equal(unknown.status, 400, `unknown app ID in arcade_layout must return 400, got ${unknown.status}`);
});

test("F9.B5: super/sw.mjs precache list matches build-starter.sh staged super/ files with warehouse-placement.mjs included (oracle: PROJECT.md F9 SW/staging parity)", async () => {
  const buildSh = await readExplorerFile("build-starter.sh");
  const swMjs = await readExplorerFile("super/sw.mjs");

  const filesMatch = swMjs.match(/const\s+files\s*=\s*\[([\s\S]*?)\]/);
  assert.ok(filesMatch, "super/sw.mjs must declare precache files array");
  const swFiles = [...filesMatch[1].matchAll(/'([^']+)'|"([^"]+)"/g)].map((m) => m[1] ?? m[2]);

  assert.ok(swFiles.includes("warehouse-placement.mjs"), "super/sw.mjs precache list must include warehouse-placement.mjs");

  const localSuperFiles = swFiles.filter((f) => f !== "./" && !f.startsWith("../"));
  for (const f of localSuperFiles) {
    assert.ok(
      buildSh.includes(f),
      `super/sw.mjs precaches "${f}" which must be staged in build-starter.sh`,
    );
  }
});
