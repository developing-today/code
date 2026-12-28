// Comprehensive unit, parity, and statistical invariant tests for
// pkgs/id-explorer/super/warehouse-placement.mjs.
// Every test names its oracle per doc/agents/testing-doctrine.md.

import assert from "node:assert/strict";
import test from "node:test";

import {
  WAREHOUSE_W as TUBE_W,
  WAREHOUSE_H as TUBE_H,
  address as tubeAddress,
  layoutForStation as tubeLayoutForStation,
} from "./tube.mjs";

import {
  WAREHOUSE_W,
  WAREHOUSE_H,
  BANK,
  BANK_SIZE,
  MAX_GRID_COORD,
  VM_FAMILIES,
  DEFAULT_PLACEMENT_OPTIONS,
  isServiceVoid,
  isValidStation,
  isWalkInEntry,
  stationCenter,
  worldToStation,
  worldToGrid,
  gridToWorld,
  layoutForStation,
  slotBaseWorldPos,
  slotToWorldPos,
  generateSparseBlockProps,
  createPlacementState,
  placeNextCabinet,
  rerollAllCabinets,
  shuffleWarehouse,
  syncCabinetRegistration,
  moveCabinetManual,
  getFamilyAccentColor,
  computeClusterOverlay,
} from "./warehouse-placement.mjs";

function deepFreeze(obj) {
  if (!obj || typeof obj !== "object") return obj;
  Object.freeze(obj);
  for (const val of Object.values(obj)) {
    if (val && typeof val === "object" && !Object.isFrozen(val)) {
      deepFreeze(val);
    }
  }
  return obj;
}

function buildSyntheticCatalog(count = 160) {
  const vmCycle = ["chip8", "wasm4", "pico8", "tic80", "nes", "gba"];
  const list = [];
  for (let i = 0; i < count; i++) {
    const mod = i % 10;
    if (mod < 4) {
      list.push({ id: `cab-${i}`, title: `Roc Repo ${i}`, kind: "roc", origin: "repo" });
    } else if (mod === 4) {
      list.push({ id: `cab-${i}`, title: `Wasm Repo ${i}`, kind: "custom-wasm", origin: "repo" });
    } else if (mod < 8) {
      const vmFamily = vmCycle[i % vmCycle.length];
      list.push({ id: `cab-${i}`, title: `Cart ${vmFamily} ${i}`, kind: "cartridge", vmFamily, origin: "repo" });
    } else if (mod === 8) {
      list.push({ id: `cab-${i}`, title: `Roc Web ${i}`, kind: "roc", origin: "web" });
    } else {
      const vmFamily = vmCycle[i % vmCycle.length];
      list.push({ id: `cab-${i}`, title: `Cart Web ${vmFamily} ${i}`, kind: "cartridge", vmFamily, origin: "web" });
    }
  }
  return list;
}

test("Oracle: bit-exact geometry & layoutForStation parity with super/tube.mjs", () => {
  assert.equal(WAREHOUSE_W, TUBE_W);
  assert.equal(WAREHOUSE_H, TUBE_H);
  assert.equal(BANK, 24);
  assert.equal(BANK_SIZE, 24);

  const stations = [
    { x: 0, y: 0 },
    { x: 1, y: 0 },
    { x: 2, y: 1 },
    { x: 3, y: 3 },
    { x: 4, y: 4 },
    { x: 7, y: 7 },
    { x: 24, y: 25 },
    { x: MAX_GRID_COORD - 1, y: MAX_GRID_COORD - 1 },
  ];

  for (const p of stations) {
    const tubeValid = tubeAddress(p.x, p.y) !== null;
    assert.equal(isValidStation(p.x, p.y), tubeValid, `station (${p.x},${p.y}) validity mismatch`);
    assert.equal(isServiceVoid(p.x, p.y), !tubeValid, `station (${p.x},${p.y}) void mismatch`);
    if (tubeValid) {
      assert.deepEqual(layoutForStation(p), tubeLayoutForStation(p), `layoutForStation(${p.x},${p.y}) mismatch`);
    }
  }

  assert.equal(isWalkInEntry(0, 0), true);
  assert.equal(isWalkInEntry(4, 8), true);
  assert.equal(isWalkInEntry(1, 0), false);
  assert.equal(isWalkInEntry(3, 3), false);

  const center = stationCenter(3, 2);
  assert.deepEqual(center, { x: 3 * WAREHOUSE_W, y: -2 * WAREHOUSE_H });
  assert.deepEqual(worldToStation(center.x, center.y), { x: 3, y: 2 });
  assert.deepEqual(worldToGrid(center.x, center.y), { gx: 3, gy: 2 });
  assert.deepEqual(gridToWorld(3, 2), center);
});

test("Oracle: determinism, state immutability, and seed sensitivity", () => {
  const cabs = buildSyntheticCatalog(40);
  const run1 = rerollAllCabinets(cabs, { seed: "det-seed-1" });
  const run2 = rerollAllCabinets(cabs, { seed: "det-seed-1" });
  const runDiff = rerollAllCabinets(cabs, { seed: "det-seed-2" });

  assert.deepEqual(run1.placements, run2.placements);
  assert.deepEqual(run1.history, run2.history);

  // Different seeds must diverge
  const sameSlots = run1.placements.filter(
    (p, i) =>
      p.slot.x === runDiff.placements[i].slot.x &&
      p.slot.y === runDiff.placements[i].slot.y &&
      p.slot.slotIndex === runDiff.placements[i].slot.slotIndex,
  );
  assert.ok(sameSlots.length < run1.placements.length, "Different seeds should produce different placements");

  // Input state and cabinet must never be mutated (deepFreeze guard)
  const frozenState = deepFreeze(run1.state);
  const frozenCab = deepFreeze({ id: "cab-new-immutable", kind: "roc", origin: "repo" });
  const res = placeNextCabinet(frozenState, frozenCab);
  assert.equal(res.state.placementOrder.length, 41);
  assert.equal(frozenState.placementOrder.length, 40);

  // Existing cabinets never move when a new cabinet is placed
  for (const prev of run1.placements) {
    const after = res.state.placements[prev.id];
    assert.deepEqual(after.slot, prev.slot);
    assert.deepEqual(after.worldPos, prev.worldPos);
  }
});

test("Oracle: zero service-void placements, zero duplicate slots, and north-east quadrant growth", () => {
  const { placements } = rerollAllCabinets(buildSyntheticCatalog(150), { seed: "bounds-check" });
  const seenSlots = new Set();
  for (const p of placements) {
    assert.equal(isValidStation(p.slot.x, p.slot.y), true);
    assert.equal(isServiceVoid(p.slot.x, p.slot.y), false);
    assert.ok(p.slot.x >= 0 && p.slot.y >= 0);
    assert.ok(p.slot.slotIndex >= 0 && p.slot.slotIndex < BANK);
    assert.ok(p.worldPos.y <= WAREHOUSE_H, "worldPos.y must remain in north warehouse half");
    const key = `${p.slot.x},${p.slot.y},${p.slot.slotIndex}`;
    assert.equal(seenSlots.has(key), false, `Duplicate slot ${key}`);
    seenSlots.add(key);
    assert.ok(p.telemetry && typeof p.telemetry.mode === "string");
    assert.ok(p.telemetry.epicenters && Array.isArray(p.telemetry.edgeCurve));
    assert.equal(p.telemetry.edgeCurve.length, DEFAULT_PLACEMENT_OPTIONS.edgeSectors);
  }
});

test("Oracle: all 25 VM families have accent colors, unknown fallback works, and VM hosts classify as roc/custom-wasm", () => {
  assert.equal(VM_FAMILIES.length, 25);
  for (const vm of VM_FAMILIES) {
    const color = getFamilyAccentColor({ kind: "cartridge", vmFamily: vm, origin: "repo" });
    assert.match(color, /^#[0-9a-fA-F]{6}$/, `VM family ${vm} accent color must be hex`);
  }
  const unknownColor = getFamilyAccentColor({ kind: "cartridge", vmFamily: "future-console-99", origin: "repo" });
  assert.match(unknownColor, /^hsl\(\d+, 78%, 62%\)$/);

  // VM host normalization: even if vmFamily or kind="cartridge" is passed with isVmHost: true
  let state = createPlacementState({ seed: "vm-host-test" });
  const r1 = placeNextCabinet(state, { id: "host-nes", kind: "cartridge", vmFamily: "nes", origin: "repo", isVmHost: true });
  state = r1.state;
  assert.equal(r1.placement.kind, "custom-wasm");
  assert.equal(r1.placement.vmFamily, null);
  assert.equal(r1.placement.isVmHost, true);

  const r2 = placeNextCabinet(state, { id: "host-chip8", kind: "roc", vmFamily: "chip8", origin: "repo", isVmHost: true });
  assert.equal(r2.placement.kind, "roc");
  assert.equal(r2.placement.vmFamily, null);
  assert.equal(r2.placement.isVmHost, true);
});

test("Oracle: progressive sparsity with distance and 3-cabinet clumping preference", () => {
  const { state, placements } = rerollAllCabinets(buildSyntheticCatalog(200), { seed: "sparsity-clump" });

  let innerOccSum = 0;
  let innerStations = 0;
  let outerOccSum = 0;
  let outerStations = 0;
  let clumpedOuter = 0;

  for (const [stKey, ids] of Object.entries(state.stationOccupancy)) {
    const [sx, sy] = stKey.split(",").map(Number);
    const r = Math.hypot(sx, sy);
    if (r <= 2.5) {
      innerOccSum += ids.length;
      innerStations++;
    } else if (r >= 4.0) {
      outerOccSum += ids.length;
      outerStations++;
      if (ids.length >= 2) clumpedOuter++;
    }
  }

  const innerMean = innerOccSum / Math.max(1, innerStations);
  const outerMean = outerOccSum / Math.max(1, outerStations);
  assert.ok(innerStations > 0 && outerStations > 0, "Should populate both inner and outer rings");
  assert.ok(
    innerMean > outerMean,
    `Inner mean station occupancy (${innerMean.toFixed(2)}) must exceed outer (${outerMean.toFixed(2)})`,
  );
  assert.ok(
    clumpedOuter > 0,
    `Outer stations should form multi-cabinet clumps (clumpedOuter=${clumpedOuter}/${outerStations})`,
  );

  // Verify at least one unexpected_outlier lands across 200+ placements
  const outliers = placements.filter((p) => p.telemetry.mode === "unexpected_outlier");
  assert.ok(outliers.length >= 1, `Expected at least 1 unexpected_outlier in 200 placements, got ${outliers.length}`);
});

test("Oracle: family & origin forces (VM push-out, same-VM attraction vs other-VM repulsion, web halo, non-quarter-circle edge)", () => {
  const cabs = [];
  for (let i = 0; i < 60; i++) {
    cabs.push({ id: `repo-roc-${i}`, kind: "roc", origin: "repo" });
  }
  for (let i = 0; i < 30; i++) {
    cabs.push({ id: `cart-nes-${i}`, kind: "cartridge", vmFamily: "nes", origin: "repo" });
    cabs.push({ id: `cart-pico8-${i}`, kind: "cartridge", vmFamily: "pico8", origin: "repo" });
  }
  for (let i = 0; i < 30; i++) {
    cabs.push({ id: `web-roc-${i}`, kind: "roc", origin: "web" });
  }

  const { state, placements } = rerollAllCabinets(cabs, { seed: "forces-test-v1" });

  const meanRadius = (arr) =>
    arr.reduce((acc, p) => acc + Math.hypot(p.slot.x, p.slot.y), 0) / Math.max(1, arr.length);

  const repoRoc = placements.filter((p) => p.kind === "roc" && p.origin === "repo");
  const cartAll = placements.filter((p) => p.kind === "cartridge");
  const webRoc = placements.filter((p) => p.kind === "roc" && p.origin === "web");

  const rRepoRoc = meanRadius(repoRoc);
  const rCart = meanRadius(cartAll);
  const rWeb = meanRadius(webRoc);

  assert.ok(
    rCart > rRepoRoc + 0.8,
    `VM cartridges mean radius (${rCart.toFixed(2)}) should be pushed further out than repo Roc (${rRepoRoc.toFixed(2)})`,
  );
  assert.ok(
    rWeb > rRepoRoc + 0.5,
    `Web-published mean radius (${rWeb.toFixed(2)}) should orbit outside repo majority (${rRepoRoc.toFixed(2)})`,
  );

  // Same-VM attraction vs other-VM repulsion
  const nes = placements.filter((p) => p.vmFamily === "nes");
  const pico8 = placements.filter((p) => p.vmFamily === "pico8");
  const avgPairDist = (a, b) => {
    let sum = 0;
    let n = 0;
    for (let i = 0; i < a.length; i++) {
      for (let j = 0; j < b.length; j++) {
        if (a === b && i === j) continue;
        sum += Math.hypot(a[i].slot.x - b[j].slot.x, a[i].slot.y - b[j].slot.y);
        n++;
      }
    }
    return sum / Math.max(1, n);
  };
  const intraNes = avgPairDist(nes, nes);
  const interNesPico = avgPairDist(nes, pico8);
  assert.ok(
    intraNes < interNesPico,
    `Intra-VM distance (${intraNes.toFixed(2)}) should be smaller than inter-VM distance (${interNesPico.toFixed(2)})`,
  );

  // Dynamic non-quarter-circle edge curve: asymmetric placements yield non-zero radial variance
  const overlay = computeClusterOverlay(state);
  assert.equal(overlay.edgeCurves.global.length, 12);
  const radii = overlay.edgeCurves.global.map((pt) => pt.radius);
  const minR = Math.min(...radii);
  const maxR = Math.max(...radii);
  assert.ok(maxR - minR > 0.05, `Edge curve should not be a rigid quarter circle (range=${(maxR - minR).toFixed(3)})`);
});

test("Oracle: spontaneous cluster splitting recognizes >=2 clusters and randomly adds to both", () => {
  let state = createPlacementState({ seed: "split-test", clusterSplitDistance: 4.0 });
  // Place 4 NES cartridges in two far-apart manual positions (east vs north)
  for (let i = 0; i < 4; i++) {
    state = placeNextCabinet(state, { id: `nes-seed-${i}`, kind: "cartridge", vmFamily: "nes", origin: "repo" }).state;
  }
  state = moveCabinetManual(state, "nes-seed-0", { slot: { x: 10, y: 0, slotIndex: 0 } }).state;
  state = moveCabinetManual(state, "nes-seed-1", { slot: { x: 10, y: 0, slotIndex: 1 } }).state;
  state = moveCabinetManual(state, "nes-seed-2", { slot: { x: 0, y: 10, slotIndex: 0 } }).state;
  state = moveCabinetManual(state, "nes-seed-3", { slot: { x: 0, y: 10, slotIndex: 1 } }).state;

  const overlay = computeClusterOverlay(state);
  const nesClusters = overlay.clusters.filter((c) => c.groupKey === "cartridge:nes");
  assert.equal(nesClusters.length, 2, "Far-apart same-VM groups must split into 2 clusters");
  assert.equal(nesClusters[0].isSplit, true);
  assert.equal(nesClusters[1].isSplit, true);

  // Subsequent placements across distinct seeds should target both split clusters
  const targeted = new Set();
  for (let i = 0; i < 20; i++) {
    const res = placeNextCabinet(state, { id: `nes-join-${i}`, kind: "cartridge", vmFamily: "nes", origin: "repo" });
    const targetId = res.placement.telemetry.epicenters.targetCluster?.clusterId;
    if (targetId) targeted.add(targetId);
  }
  assert.equal(targeted.size, 2, `Expected new placements to randomly choose both split clusters, saw: ${[...targeted]}`);
});

test("Oracle: moveCabinetManual & syncCabinetRegistration preserve worldPos bit-for-bit", () => {
  let state = createPlacementState({ seed: "sync-test" });
  const a = placeNextCabinet(state, { id: "cab-a", kind: "roc", origin: "repo" });
  state = a.state;
  const b = placeNextCabinet(state, { id: "cab-b", kind: "roc", origin: "repo" });
  state = b.state;

  // Admin picks up cab-a and drops it directly onto cab-b's exact worldPos (without changing slot)
  const dropPos = { x: b.placement.worldPos.x + 0.375, y: b.placement.worldPos.y - 0.625 };
  const dropped = moveCabinetManual(state, "cab-a", {
    worldPos: dropPos,
    actor: "admin:drew",
    reason: "admin-pickup-drop",
    timestamp: "2026-12-28T04:00:00Z",
  });
  state = dropped.state;

  // Slot must stay unchanged before sync
  assert.deepEqual(dropped.placement.slot, a.placement.slot);
  assert.deepEqual(dropped.placement.worldPos, dropPos);
  assert.equal(dropped.historyEntry.reason, "admin-pickup-drop");

  // Trigger sync registration: must pick closest unselected slot (NOT cab-b's slot!)
  // and preserve worldPos bit-for-bit
  const synced = syncCabinetRegistration(state, "cab-a", {
    actor: "admin:drew",
    timestamp: "2026-12-28T04:01:00Z",
  });
  state = synced.state;

  assert.equal(synced.historyEntry.reason, "sync-registration");
  assert.ok(Object.is(synced.placement.worldPos.x, dropPos.x), "worldPos.x must be bit-for-bit identical");
  assert.ok(Object.is(synced.placement.worldPos.y, dropPos.y), "worldPos.y must be bit-for-bit identical");
  assert.notDeepEqual(synced.placement.slot, b.placement.slot, "Must not steal slot occupied by cab-b");

  const base = slotBaseWorldPos(synced.placement.slot);
  assert.equal(base.x + synced.placement.slotOffset.dx, synced.placement.worldPos.x);
  assert.equal(base.y + synced.placement.slotOffset.dy, synced.placement.worldPos.y);

  // Drop cab-a inside a service void (3, 3) and sync: must choose closest valid non-void slot
  const voidCenter = stationCenter(3, 3);
  const dropVoid = moveCabinetManual(state, "cab-a", { worldPos: voidCenter, reason: "admin-pickup-drop" });
  const syncVoid = syncCabinetRegistration(dropVoid.state, "cab-a");
  assert.equal(isServiceVoid(syncVoid.placement.slot.x, syncVoid.placement.slot.y), false);
  assert.ok(Object.is(syncVoid.placement.worldPos.x, voidCenter.x));
  assert.ok(Object.is(syncVoid.placement.worldPos.y, voidCenter.y));
});

test("Oracle: shuffleWarehouse supports multi-cycle nudge and reroll with zero collisions", () => {
  const { state } = rerollAllCabinets(buildSyntheticCatalog(36), { seed: "shuffle-base" });

  const nudged = shuffleWarehouse(state, { mode: "nudge", cycles: 2, seed: "shuf-1" });
  assert.equal(nudged.placements.length, 36);
  assert.equal(nudged.history.length, 72);
  assert.ok(nudged.history.every((h) => h.reason === "shuffle"));

  const seenNudge = new Set();
  for (const p of nudged.placements) {
    assert.equal(isValidStation(p.slot.x, p.slot.y), true);
    const k = `${p.slot.x},${p.slot.y},${p.slot.slotIndex}`;
    assert.equal(seenNudge.has(k), false);
    seenNudge.add(k);
  }

  const rerolled = shuffleWarehouse(state, { mode: "reroll", cycles: 2, seed: "shuf-2" });
  const rerolledAgain = shuffleWarehouse(state, { mode: "reroll", cycles: 2, seed: "shuf-2" });
  assert.equal(rerolled.placements.length, 36);
  assert.equal(rerolled.history.length, 72);
  assert.ok(rerolled.history.every((h) => h.reason === "reroll"));
  assert.deepEqual(rerolled.placements, rerolledAgain.placements);
});

test("Oracle: generateSparseBlockProps is deterministic and never overlaps occupied slots", () => {
  const station = { x: 4, y: 2 };
  const occupied = [0, 1, 2];
  const props1 = generateSparseBlockProps(station, occupied);
  const props2 = generateSparseBlockProps(station, occupied);
  assert.deepEqual(props1, props2);
  assert.ok(props1.length > 0, "Sparse outer station should generate deterministic crates/shelves");

  const layout = layoutForStation(station);
  for (const prop of props1) {
    assert.ok(prop.kind === "crate" || prop.kind === "shelf");
    for (const idx of occupied) {
      const [cx, cy] = layout[idx];
      const overlapX = Math.abs(prop.dx - cx) < prop.w / 2 + 76;
      const overlapY = Math.abs(prop.dy - cy) < prop.h / 2 + 84;
      assert.equal(overlapX && overlapY, false, "Prop must not overlap occupied cabinet slot");
    }
  }
  assert.deepEqual(generateSparseBlockProps({ x: 3, y: 3 }, []), []);
});

test("Oracle: error handling for invalid inputs and collisions", () => {
  const s0 = createPlacementState();
  assert.throws(() => placeNextCabinet(s0, { id: "" }), /non-empty string id/);
  const s1 = placeNextCabinet(s0, { id: "dup", kind: "roc", origin: "repo" }).state;
  assert.throws(() => placeNextCabinet(s1, { id: "dup", kind: "roc", origin: "repo" }), /already placed/);
  assert.throws(() => moveCabinetManual(s1, "missing", { worldPos: { x: 0, y: 0 } }), /not found/);
  assert.throws(() => moveCabinetManual(s1, "dup", { slot: { x: 3, y: 3, slotIndex: 0 } }), /Invalid target station/);
  assert.throws(() => syncCabinetRegistration(s1, "missing"), /not found/);
  assert.throws(() => shuffleWarehouse(s1, { mode: "bogus", cycles: 1 }), /Invalid shuffleWarehouse mode/);
  assert.throws(() => shuffleWarehouse(s1, { mode: "nudge", cycles: 0 }), /Invalid shuffleWarehouse cycles/);
});

test("Oracle: syncCabinetRegistration inspects y=0 ring stations when centerCell.y - ring < 0 (matches brute-force closest-slot oracle)", () => {
  const bruteForceClosest = (state, cabinetId, worldPos, maxCoord = 5) => {
    let best = null;
    let bestDistSq = Infinity;
    for (let sx = 0; sx <= maxCoord; sx++) {
      for (let sy = 0; sy <= maxCoord; sy++) {
        if (!isValidStation(sx, sy)) continue;
        const layout = layoutForStation({ x: sx, y: sy });
        const stX = sx * WAREHOUSE_W;
        const stY = -sy * WAREHOUSE_H;
        for (let slotIndex = 0; slotIndex < BANK; slotIndex++) {
          const holder = state.occupiedSlots[`${sx},${sy},${slotIndex}`];
          if (holder && holder !== cabinetId) continue;
          const bx = stX + layout[slotIndex][0];
          const by = stY + layout[slotIndex][1];
          const dx = worldPos.x - bx;
          const dy = worldPos.y - by;
          const dSq = dx * dx + dy * dy;
          if (
            dSq < bestDistSq ||
            (dSq === bestDistSq &&
              best &&
              (sx < best.x ||
                (sx === best.x && sy < best.y) ||
                (sx === best.x && sy === best.y && slotIndex < best.slotIndex)))
          ) {
            bestDistSq = dSq;
            best = { x: sx, y: sy, slotIndex };
          }
        }
      }
    }
    return best;
  };

  let state = createPlacementState({ seed: "sync-y0-boundary" });
  // Fill all 24 slots of (0, 0) and (2, 0)
  for (let i = 0; i < BANK; i++) {
    const r0 = placeNextCabinet(state, { id: `fill-0-0-${i}`, kind: "roc", origin: "repo" });
    state = moveCabinetManual(r0.state, `fill-0-0-${i}`, { slot: { x: 0, y: 0, slotIndex: i } }).state;
  }
  for (let i = 0; i < BANK; i++) {
    const r2 = placeNextCabinet(state, { id: `fill-2-0-${i}`, kind: "roc", origin: "repo" });
    state = moveCabinetManual(r2.state, `fill-2-0-${i}`, { slot: { x: 2, y: 0, slotIndex: i } }).state;
  }

  // Case 1: drop cabinet on east edge of full (0, 0) at (900, -200) -> must pick closest slot in (1, 0)
  state = placeNextCabinet(state, { id: "mover-0-0", kind: "roc", origin: "repo" }).state;
  const dropPos0 = { x: 900, y: -200 };
  state = moveCabinetManual(state, "mover-0-0", { worldPos: dropPos0 }).state;
  const oracle0 = bruteForceClosest(state, "mover-0-0", dropPos0);
  const sync0 = syncCabinetRegistration(state, "mover-0-0", { actor: "admin", timestamp: "2026-01-01T00:00:00Z" });
  assert.equal(oracle0.x, 1);
  assert.equal(oracle0.y, 0);
  assert.deepEqual(sync0.placement.slot, oracle0);
  assert.ok(Object.is(sync0.placement.worldPos.x, dropPos0.x));
  assert.ok(Object.is(sync0.placement.worldPos.y, dropPos0.y));
  const base0 = slotBaseWorldPos(sync0.placement.slot);
  assert.equal(base0.x + sync0.placement.slotOffset.dx, dropPos0.x);
  assert.equal(base0.y + sync0.placement.slotOffset.dy, dropPos0.y);

  // Case 2: drop cabinet on east edge of full (2, 0) at (2 * WAREHOUSE_W + 900, -200) -> must pick closest slot in (3, 0)
  state = placeNextCabinet(sync0.state, { id: "mover-2-0", kind: "roc", origin: "repo" }).state;
  const dropPos2 = { x: 2 * WAREHOUSE_W + 900, y: -200 };
  state = moveCabinetManual(state, "mover-2-0", { worldPos: dropPos2 }).state;
  const oracle2 = bruteForceClosest(state, "mover-2-0", dropPos2);
  const sync2 = syncCabinetRegistration(state, "mover-2-0", { actor: "admin", timestamp: "2026-01-01T00:00:01Z" });
  assert.equal(oracle2.x, 3);
  assert.equal(oracle2.y, 0);
  assert.deepEqual(sync2.placement.slot, oracle2);
  assert.ok(Object.is(sync2.placement.worldPos.x, dropPos2.x));
  assert.ok(Object.is(sync2.placement.worldPos.y, dropPos2.y));
  const base2 = slotBaseWorldPos(sync2.placement.slot);
  assert.equal(base2.x + sync2.placement.slotOffset.dx, dropPos2.x);
  assert.equal(base2.y + sync2.placement.slotOffset.dy, dropPos2.y);
});

test("Oracle: resolveOptions sanitizes NaN and non-finite numeric options to finite defaults", () => {
  let state = createPlacementState({
    seed: "nan-guard",
    edgeSectors: NaN,
    vmEdgePush: NaN,
    clusterSplitDistance: NaN,
    outlierChance: Infinity,
    sameVmAttraction: -Infinity,
    otherVmRepulsion: NaN,
    rocMagnetism: NaN,
    webEdgeRepulsion: NaN,
    clumpWeight: NaN,
    sparsityRate: NaN,
    temperature: NaN,
    modeWeights: { edge_growth: NaN, unexpected_outlier: Infinity },
  });

  assert.ok(Number.isInteger(state.options.edgeSectors) && state.options.edgeSectors >= 4);
  assert.ok(Number.isFinite(state.options.vmEdgePush));
  assert.ok(Number.isFinite(state.options.clusterSplitDistance));

  const cabinets = [
    { id: "ng-roc", kind: "roc", origin: "repo" },
    { id: "ng-cart", kind: "cartridge", vmFamily: "nes", origin: "repo" },
    { id: "ng-web", kind: "roc", origin: "web" },
  ];
  for (const cab of cabinets) {
    const res = placeNextCabinet(state, cab);
    state = res.state;
    assert.ok(Number.isFinite(res.placement.worldPos.x), `worldPos.x must be finite for ${cab.id}`);
    assert.ok(Number.isFinite(res.placement.worldPos.y), `worldPos.y must be finite for ${cab.id}`);
    assert.ok(Number.isFinite(res.placement.telemetry.forces.total), `forces.total must be finite for ${cab.id}`);
  }
});
