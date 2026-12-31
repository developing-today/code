// Unit, parity, contested-zone, simulator UI, and 1x/10x scaling benchmark tests
// for Round 8 Findings #15 (Contested Zones) & #17 (Exact Incremental Placement Engine).
// Every test names its oracle per doc/agents/testing-doctrine.md.

import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

import {
  BANK,
  isValidStation,
  isServiceVoid,
  createPlacementState,
  placeNextCabinet,
  createIncrementalPlacementSession,
  computeClusterOverlay,
  computeContestedZones,
  moveCabinetManual,
  shuffleWarehouse,
  computeStateFingerprint,
} from "../super/warehouse-placement.mjs";

import {
  DEFAULT_SIM_CONFIG,
  SCALE_PRESETS,
  createSimController,
  generateNextCabinetDescriptor,
  toEngineOptions,
  renderWarehouseMap,
  mountWarehouseSim,
} from "../warehouse-sim/app.mjs";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

function buildMixedCatalog(count, seedTag = "mix") {
  const vms = ["chip8", "wasm4", "pico8", "tic80", "nes", "gba", "snes", "dos", "n64"];
  const list = [];
  for (let i = 0; i < count; i++) {
    const mod = i % 12;
    if (mod < 4) {
      list.push({
        id: `${seedTag}-roc-repo-${i}`,
        title: `Roc Repo ${i}`,
        kind: "roc",
        origin: "repo",
        isVmHost: i % 19 === 0,
      });
    } else if (mod === 4) {
      list.push({
        id: `${seedTag}-wasm-repo-${i}`,
        title: `Wasm Repo ${i}`,
        kind: "custom-wasm",
        origin: "repo",
        isVmHost: i % 17 === 0,
      });
    } else if (mod < 8) {
      const vmFamily = vms[i % vms.length];
      list.push({
        id: `${seedTag}-cart-repo-${vmFamily}-${i}`,
        title: `Repo Cart ${vmFamily} ${i}`,
        kind: "cartridge",
        vmFamily,
        origin: "repo",
      });
    } else if (mod === 8 || mod === 9) {
      list.push({
        id: `${seedTag}-roc-web-${i}`,
        title: `Roc Web ${i}`,
        kind: "roc",
        origin: "web",
      });
    } else if (mod === 10) {
      list.push({
        id: `${seedTag}-wasm-web-${i}`,
        title: `Wasm Web ${i}`,
        kind: "custom-wasm",
        origin: "web",
      });
    } else {
      const vmFamily = vms[(i * 5) % vms.length];
      list.push({
        id: `${seedTag}-cart-web-${vmFamily}-${i}`,
        title: `Web Cart ${vmFamily} ${i}`,
        kind: "cartridge",
        vmFamily,
        origin: "web",
      });
    }
  }
  return list;
}

function createMockCanvasCtx() {
  const ops = [];
  const state = {
    fillStyle: "",
    strokeStyle: "",
    lineWidth: 1,
    globalAlpha: 1,
    font: "",
  };
  return new Proxy(state, {
    get(target, prop) {
      if (prop in target) return target[prop];
      if (prop === "ops") return ops;
      return (...args) => {
        for (const a of args) {
          if (typeof a === "number") {
            assert.ok(Number.isFinite(a), `Canvas op ${String(prop)} received non-finite coordinate: ${a}`);
          }
        }
        ops.push({
          op: String(prop),
          args,
          fillStyle: target.fillStyle,
          strokeStyle: target.strokeStyle,
        });
      };
    },
    set(target, prop, value) {
      target[prop] = value;
      return true;
    },
  });
}

test("Oracle (Finding #17): createIncrementalPlacementSession is bit-identical to sequential placeNextCabinet over 260 mixed cabinets", () => {
  const opts = { seed: "r8-parity-seed-260", clusterSplitDistance: 4.5 };
  const cabs = buildMixedCatalog(260, "p260");

  // 1. Fresh empty initial state
  let seqState = createPlacementState(opts);
  const incInit = createPlacementState(opts);
  const session = createIncrementalPlacementSession(incInit, opts);

  for (let i = 0; i < cabs.length; i++) {
    const cab = cabs[i];
    const callOpts = {
      ...opts,
      reason: "auto",
      actor: "parity-test",
      timestamp: new Date(1700000000000 + i * 1000).toISOString(),
    };
    const seqRes = placeNextCabinet(seqState, cab, callOpts);
    seqState = seqRes.state;
    const incRes = session.placeNext(cab, callOpts);

    // Assert bit-identical coordinates, slot, seed, mode, cluster, and forces for EVERY cabinet
    assert.equal(incRes.placement.slot.x, seqRes.placement.slot.x, `stationX mismatch at #${i} (${cab.id})`);
    assert.equal(incRes.placement.slot.y, seqRes.placement.slot.y, `stationY mismatch at #${i} (${cab.id})`);
    assert.equal(incRes.placement.slot.slotIndex, seqRes.placement.slot.slotIndex, `slot mismatch at #${i} (${cab.id})`);
    assert.ok(Object.is(incRes.placement.worldPos.x, seqRes.placement.worldPos.x), `worldX mismatch at #${i} (${cab.id})`);
    assert.ok(Object.is(incRes.placement.worldPos.y, seqRes.placement.worldPos.y), `worldY mismatch at #${i} (${cab.id})`);
    assert.equal(incRes.placement.seed, seqRes.placement.seed, `seed mismatch at #${i} (${cab.id})`);
    assert.equal(incRes.placement.telemetry.mode, seqRes.placement.telemetry.mode, `mode mismatch at #${i} (${cab.id})`);
    assert.equal(incRes.placement.telemetry.clusterId, seqRes.placement.telemetry.clusterId, `clusterId mismatch at #${i} (${cab.id})`);
    assert.deepEqual(incRes.placement.telemetry.forces, seqRes.placement.telemetry.forces, `forces mismatch at #${i} (${cab.id})`);
    assert.equal(incRes.historyEntry.reason, seqRes.historyEntry.reason, `reason mismatch at #${i} (${cab.id})`);
  }

  // Initial state passed to session must remain unmutated
  assert.equal(incInit.placementOrder.length, 0);

  // Final fingerprint & full overlay (clusters, epicenters, edgeCurves, contestedZones) must match identically
  assert.equal(computeStateFingerprint(session.getState()), computeStateFingerprint(seqState));
  const seqOverlay = computeClusterOverlay(seqState, opts);
  const incOverlay = session.getOverlay(opts);
  assert.deepEqual(incOverlay.clusters, seqOverlay.clusters);
  assert.deepEqual(incOverlay.epicenters, seqOverlay.epicenters);
  assert.deepEqual(incOverlay.edgeCurves, seqOverlay.edgeCurves);
  assert.deepEqual(incOverlay.contestedZones, seqOverlay.contestedZones);

  // 2. Resume parity from a non-empty initialState (plus option change mid-run)
  const extraCabs = buildMixedCatalog(30, "resume");
  const resumedSession = createIncrementalPlacementSession(seqState, opts);
  let resumedSeq = seqState;
  const shiftedOpts = { ...opts, clusterSplitDistance: 3.25 };
  for (let i = 0; i < extraCabs.length; i++) {
    const c = extraCabs[i];
    const rSeq = placeNextCabinet(resumedSeq, c, shiftedOpts);
    resumedSeq = rSeq.state;
    const rInc = resumedSession.placeNext(c, shiftedOpts);
    assert.deepEqual(rInc.placement.slot, rSeq.placement.slot, `resumed slot mismatch at #${i}`);
    assert.deepEqual(rInc.placement.worldPos, rSeq.placement.worldPos, `resumed worldPos mismatch at #${i}`);
    assert.equal(rInc.placement.telemetry.mode, rSeq.placement.telemetry.mode);
  }
  assert.deepEqual(
    resumedSession.getOverlay(shiftedOpts).clusters,
    computeClusterOverlay(resumedSeq, shiftedOpts).clusters,
  );
});

test("Oracle (Finding #15): computeContestedZones detects rival cluster overlaps and mixed-group stations deterministically and shifts on moves/shuffles", () => {
  // Empty state -> zero contested zones
  const emptyState = createPlacementState({ seed: "cz-empty" });
  const emptyOverlay = computeClusterOverlay(emptyState);
  assert.deepEqual(emptyOverlay.contestedZones, []);
  assert.deepEqual(computeContestedZones(emptyState, []), []);

  // Construct controlled rival clusters (NES vs PICO-8) + a mixed-group station
  let state = createPlacementState({ seed: "cz-controlled", clusterSplitDistance: 3.5 });
  const seeds = [
    { id: "nes-1", kind: "cartridge", vmFamily: "nes", origin: "repo" },
    { id: "nes-2", kind: "cartridge", vmFamily: "nes", origin: "repo" },
    { id: "nes-3", kind: "cartridge", vmFamily: "nes", origin: "repo" },
    { id: "pico-1", kind: "cartridge", vmFamily: "pico8", origin: "repo" },
    { id: "pico-2", kind: "cartridge", vmFamily: "pico8", origin: "repo" },
    { id: "pico-3", kind: "cartridge", vmFamily: "pico8", origin: "repo" },
    { id: "roc-mix-1", kind: "roc", origin: "repo" },
    { id: "wasm-mix-1", kind: "custom-wasm", origin: "web" },
  ];
  for (const cab of seeds) {
    state = placeNextCabinet(state, cab).state;
  }

  // Place NES cluster around (4, 2) and PICO-8 cluster nearby around (5, 2) so radii overlap;
  // also place 3 distinct groups inside station (1, 1) for a high-entropy mixed station.
  state = moveCabinetManual(state, "nes-1", { slot: { x: 4, y: 2, slotIndex: 0 } }).state;
  state = moveCabinetManual(state, "nes-2", { slot: { x: 4, y: 2, slotIndex: 1 } }).state;
  state = moveCabinetManual(state, "nes-3", { slot: { x: 5, y: 2, slotIndex: 0 } }).state;
  state = moveCabinetManual(state, "pico-1", { slot: { x: 5, y: 2, slotIndex: 1 } }).state;
  state = moveCabinetManual(state, "pico-2", { slot: { x: 6, y: 2, slotIndex: 0 } }).state;
  state = moveCabinetManual(state, "pico-3", { slot: { x: 6, y: 2, slotIndex: 1 } }).state;
  state = moveCabinetManual(state, "roc-mix-1", { slot: { x: 1, y: 1, slotIndex: 0 } }).state;
  state = moveCabinetManual(state, "wasm-mix-1", { slot: { x: 1, y: 1, slotIndex: 1 } }).state;

  const overlay = computeClusterOverlay(state);
  assert.ok(Array.isArray(overlay.contestedZones), "computeClusterOverlay must return contestedZones array");
  const zones = overlay.contestedZones;
  assert.ok(zones.length >= 2, `Expected both overlap and mixed-station zones, got ${zones.length}`);

  const overlapZones = zones.filter((z) => z.kind === "cluster-overlap");
  const mixedZones = zones.filter((z) => z.kind === "mixed-station");
  assert.ok(overlapZones.length >= 1, "Must detect rival cluster overlap between NES and PICO-8");
  assert.ok(mixedZones.length >= 2, "Must detect mixed stations at (5,2) and (1,1)");

  // Validate schema, coordinates, intensity bounds (0, 1], and deterministic sort (intensity DESC, id ASC)
  for (let i = 0; i < zones.length; i++) {
    const z = zones[i];
    assert.equal(typeof z.id, "string");
    assert.ok(z.id.length > 0);
    assert.ok(z.kind === "cluster-overlap" || z.kind === "mixed-station");
    assert.ok(Number.isFinite(z.x) && Number.isFinite(z.y));
    assert.ok(Number.isFinite(z.worldX) && Number.isFinite(z.worldY));
    assert.ok(Number.isFinite(z.radius) && z.radius > 0);
    assert.ok(Number.isFinite(z.worldRadius) && z.worldRadius > 0);
    assert.ok(z.intensity > 0 && z.intensity <= 1, `intensity must be in (0, 1], got ${z.intensity}`);
    assert.ok(Array.isArray(z.groups) && z.groups.length >= 2);
    if (z.kind === "cluster-overlap") {
      assert.equal(z.rivals.length, 2);
      assert.equal(z.clusterIds.length, 2);
      assert.notEqual(z.rivals[0].groupKey, z.rivals[1].groupKey);
    } else {
      assert.ok(Number.isInteger(z.stationX) && Number.isInteger(z.stationY));
      assert.ok(z.station && z.station.distinctGroups >= 2);
    }
    if (i > 0) {
      const prev = zones[i - 1];
      assert.ok(
        prev.intensity > z.intensity || (prev.intensity === z.intensity && prev.id <= z.id),
        `Contested zones not sorted by intensity DESC, id ASC at index ${i}`,
      );
    }
  }

  // Determinism check + maxZones cap check
  const direct = computeContestedZones(state, overlay.clusters);
  assert.deepEqual(direct, zones);
  const capped = computeContestedZones(state, overlay.clusters, { maxZones: 2 });
  assert.equal(capped.length, 2);
  assert.deepEqual(capped, zones.slice(0, 2));

  // Move PICO-8 cluster far away -> NES/PICO-8 overlap zone disappears!
  let separated = moveCabinetManual(state, "pico-1", { slot: { x: 20, y: 20, slotIndex: 0 } }).state;
  separated = moveCabinetManual(separated, "pico-2", { slot: { x: 20, y: 20, slotIndex: 1 } }).state;
  separated = moveCabinetManual(separated, "pico-3", { slot: { x: 20, y: 20, slotIndex: 2 } }).state;
  const sepZones = computeClusterOverlay(separated).contestedZones;
  const nesPicoAfterMove = sepZones.filter(
    (z) => z.kind === "cluster-overlap" && z.groups.includes("cartridge:nes") && z.groups.includes("cartridge:pico8"),
  );
  assert.equal(nesPicoAfterMove.length, 0, "Separating rival clusters must clear their contested overlap zone");

  // Shuffling a populated warehouse shifts contested zones
  const simSession = createIncrementalPlacementSession(createPlacementState({ seed: "cz-shuffle" }), {
    seed: "cz-shuffle",
  });
  for (const cab of buildMixedCatalog(80, "czs")) {
    simSession.placeNext(cab);
  }
  const beforeShuffleZones = simSession.getOverlay().contestedZones;
  assert.ok(beforeShuffleZones.length > 0, "Populated 80-cabinet warehouse should have contested zones");
  const shuffled = shuffleWarehouse(simSession.snapshot(), { mode: "reroll", cycles: 1, seed: "cz-shuf-seed" });
  const afterShuffleZones = computeClusterOverlay(shuffled.state).contestedZones;
  assert.notDeepEqual(afterShuffleZones, beforeShuffleZones, "Shuffling warehouse must shift contested zones");
});

test("Oracle (Finding #15 & #17): warehouse-sim removes fast-path heuristic, wires contestedZones layer/HUD/render, and runs exact 1x preset", () => {
  const appSource = fs.readFileSync(path.join(ROOT, "warehouse-sim/app.mjs"), "utf8");
  const htmlSource = fs.readFileSync(path.join(ROOT, "warehouse-sim/index.html"), "utf8");
  const cssSource = fs.readFileSync(path.join(ROOT, "warehouse-sim/style.css"), "utf8");

  // Fast-path heuristic must be completely deleted
  assert.equal(appSource.includes("placeNextCabinetFast"), false, "placeNextCabinetFast must be deleted from app.mjs");
  assert.equal(appSource.includes("targetOccupancyFast"), false, "targetOccupancyFast must be deleted from app.mjs");

  // Default layer & HTML/CSS wiring
  assert.equal(DEFAULT_SIM_CONFIG.layers.contestedZones, true);
  assert.match(htmlSource, /id="stat-contested"/);
  assert.match(htmlSource, /id="layer-contested-zones"/);
  assert.match(cssSource, /#stat-contested/);

  // Controller + canvas rendering toggle verification
  const ctrl = createSimController({ seed: "sim-cz-render" });
  ctrl.step(90);
  const snap = ctrl.getSnapshot();
  assert.equal(snap.stats.contestedZoneCount, snap.overlay.contestedZones.length);
  assert.ok(snap.stats.contestedZoneCount > 0, "90 mixed cabinets should produce contested zones");

  const vp = { width: 1000, height: 700 };
  ctrl.fitCamera(vp.width, vp.height);

  const ctxWithCz = createMockCanvasCtx();
  renderWarehouseMap(ctxWithCz, ctrl.getSnapshot(), vp, { scanlines: false });

  ctrl.setLayer("contestedZones", false);
  const ctxNoCz = createMockCanvasCtx();
  renderWarehouseMap(ctxNoCz, ctrl.getSnapshot(), vp, { scanlines: false });

  // Disabling contestedZones must reduce stroke/arc draw operations
  const strokesWith = ctxWithCz.ops.filter((o) => o.op === "stroke").length;
  const strokesWithout = ctxNoCz.ops.filter((o) => o.op === "stroke").length;
  assert.ok(
    strokesWith > strokesWithout,
    `Enabling contestedZones must render hatched discs & tension chords (${strokesWith} vs ${strokesWithout})`,
  );
  // Legend must include Contested Zones text when labels enabled
  assert.ok(
    ctxWithCz.ops.some((o) => o.op === "fillText" && String(o.args[0]).includes("Contested Zones")),
    "On-canvas legend must include Contested Zones indicator",
  );

  // Verify mountWarehouseSim wires #stat-contested and #layer-contested-zones
  const elements = new Map();
  const makeEl = (id, props = {}) => {
    const listeners = new Map();
    const el = {
      id,
      textContent: "",
      innerHTML: "",
      checked: true,
      addEventListener(evt, fn) {
        listeners.set(evt, fn);
      },
      dispatch(evt) {
        listeners.get(evt)?.({ target: el });
      },
      ...props,
    };
    elements.set(id, el);
    return el;
  };
  makeEl("sim-canvas", {
    getContext: createMockCanvasCtx,
    getBoundingClientRect: () => ({ left: 0, top: 0, width: 800, height: 600 }),
  });
  const statContestedEl = makeEl("stat-contested");
  const layerContestedEl = makeEl("layer-contested-zones", { checked: true });

  const mounted = mountWarehouseSim({
    getElementById: (id) => elements.get(id) ?? null,
    addEventListener() {},
  });
  try {
    mounted.controller.step(60);
    const expectedCount = mounted.controller.getSnapshot().stats.contestedZoneCount;
    assert.equal(statContestedEl.textContent, String(expectedCount));
    assert.equal(mounted.controller.getSnapshot().config.layers.contestedZones, true);
    layerContestedEl.checked = false;
    layerContestedEl.dispatch("change");
    assert.equal(mounted.controller.getSnapshot().config.layers.contestedZones, false);
  } finally {
    mounted.destroy();
  }

  // Run full 1x (1,781) via createSimController and verify exact parity with createIncrementalPlacementSession
  const sim1x = createSimController({ seed: "sim-1x-exact" });
  sim1x.startPreset("1x");
  while (sim1x.getSnapshot().presetRun?.running) {
    sim1x.advancePresetBatch(500, 0);
  }
  const snap1x = sim1x.getSnapshot();
  assert.equal(snap1x.tick, SCALE_PRESETS["1x"].targetCount);
  assert.equal(snap1x.placements.length, 1781);
  assert.equal(snap1x.presetRun?.completed, true);
  assert.ok(snap1x.stats.contestedZoneCount > 0);

  // Check exact parity on cabinet #450 (which previously fell into placeNextCabinetFast!)
  const engOpts = toEngineOptions(snap1x.config);
  const verifySession = createIncrementalPlacementSession(createPlacementState(engOpts), engOpts);
  for (let i = 0; i <= 450; i++) {
    const cab = generateNextCabinetDescriptor(i, snap1x.config);
    verifySession.placeNext(cab, {
      ...engOpts,
      reason: "auto",
      actor: "warehouse-sim",
      timestamp: new Date(1700000000000 + i * 1000).toISOString(),
    });
  }
  const p450Sim = snap1x.placements[450];
  const p450Exact = verifySession.getState().placements[p450Sim.id];
  assert.deepEqual(p450Sim.slot, p450Exact.slot, "Cabinet #450 must match exact engine (zero fast-path drift)");
  assert.deepEqual(p450Sim.worldPos, p450Exact.worldPos);
  assert.equal(p450Sim.telemetry.mode, p450Exact.telemetry.mode);
});

test("Oracle (Finding #17): exact createIncrementalPlacementSession performance scaling benchmark (1x & 10x linear O(N) scaling)", () => {
  const cfg = { ...DEFAULT_SIM_CONFIG, seed: "r8-bench-scale" };
  const engOpts = toEngineOptions(cfg);

  // Pre-generate descriptors outside timing window so we measure placement engine itself
  const cabs10x = new Array(17810);
  for (let i = 0; i < 17810; i++) {
    cabs10x[i] = generateNextCabinetDescriptor(i, cfg);
  }

  // Warm up JIT slightly on a tiny 50-cabinet run so 1x vs 10x ratio reflects steady-state scaling
  const warm = createIncrementalPlacementSession(createPlacementState(engOpts), engOpts);
  for (let i = 0; i < 50; i++) warm.placeNext(cabs10x[i], engOpts);

  // Benchmark 1x (1,781 cabinets)
  const c1Start = process.cpuUsage();
  const t1Start = performance.now();
  const s1 = createIncrementalPlacementSession(createPlacementState(engOpts), engOpts);
  for (let i = 0; i < 1781; i++) {
    s1.placeNext(cabs10x[i], engOpts);
  }
  const overlay1x = s1.getOverlay(engOpts);
  const wall1x = performance.now() - t1Start;
  const c1Diff = process.cpuUsage(c1Start);
  const cpu1x = (c1Diff.user + c1Diff.system) / 1000;

  const state1x = s1.getState();
  assert.equal(state1x.placementOrder.length, 1781);
  assert.equal(Object.keys(state1x.occupiedSlots).length, 1781);
  assert.ok(overlay1x.clusters.length > 0);
  assert.ok(overlay1x.contestedZones.length > 0);

  // Benchmark 10x (17,810 cabinets)
  const c10Start = process.cpuUsage();
  const t10Start = performance.now();
  const s10 = createIncrementalPlacementSession(createPlacementState(engOpts), engOpts);
  for (let i = 0; i < 17810; i++) {
    s10.placeNext(cabs10x[i], engOpts);
  }
  const overlay10x = s10.getOverlay(engOpts);
  const wall10x = performance.now() - t10Start;
  const c10Diff = process.cpuUsage(c10Start);
  const cpu10x = (c10Diff.user + c10Diff.system) / 1000;

  const state10x = s10.getState();
  assert.equal(state10x.placementOrder.length, 17810);
  assert.equal(Object.keys(state10x.occupiedSlots).length, 17810);
  assert.ok(overlay10x.clusters.length > 0);
  assert.ok(overlay10x.contestedZones.length > 0 && overlay10x.contestedZones.length <= 64);

  // Verify zero service voids & valid slots across 10x
  for (let i = 0; i < 17810; i++) {
    const p = state10x.placements[state10x.placementOrder[i]];
    assert.equal(isValidStation(p.slot.x, p.slot.y), true);
    assert.equal(isServiceVoid(p.slot.x, p.slot.y), false);
    assert.ok(p.slot.slotIndex >= 0 && p.slot.slotIndex < BANK);
  }

  // Benchmark 10x overlay separately to confirm fast exact overlay at 17,810 cabinets
  const cOvStart = process.cpuUsage();
  const overlay10xAgain = s10.getOverlay(engOpts);
  const cOvDiff = process.cpuUsage(cOvStart);
  const cpuOv10x = (cOvDiff.user + cOvDiff.system) / 1000;
  assert.deepEqual(overlay10xAgain.contestedZones, overlay10x.contestedZones);

  const scalingRatio = cpu10x / Math.max(1, cpu1x);
  console.log(
    `[benchmark] exact incremental placement: 1x (1,781 cabs) cpu=${cpu1x.toFixed(1)}ms wall=${wall1x.toFixed(1)}ms | 10x (17,810 cabs) cpu=${cpu10x.toFixed(1)}ms wall=${wall10x.toFixed(1)}ms | overlay10x cpu=${cpuOv10x.toFixed(1)}ms | 10x/1x cpu ratio=${scalingRatio.toFixed(2)}x (clusters10x=${overlay10x.clusters.length}, contested10x=${overlay10x.contestedZones.length})`,
  );

  // Assert fast self-CPU budgets (resilient to parallel CI host load) and linear O(N) scaling
  assert.ok(cpu1x < 2500, `1x exact incremental took cpu=${cpu1x.toFixed(1)}ms (budget < 2500ms)`);
  assert.ok(cpu10x < 20000, `10x exact incremental took cpu=${cpu10x.toFixed(1)}ms (budget < 20000ms)`);
  assert.ok(cpuOv10x < 1000, `10x exact overlay took cpu=${cpuOv10x.toFixed(1)}ms (budget < 1000ms)`);
  assert.ok(
    scalingRatio < 20,
    `Expected near-linear O(N) scaling for 10x cabinets, got ${scalingRatio.toFixed(2)}x (cpu1x=${cpu1x.toFixed(1)}ms, cpu10x=${cpu10x.toFixed(1)}ms)`,
  );
});
