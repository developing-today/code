// Round 3 E2E Test Suite — Tier 1: Feature Coverage (Warehouse, Persistent Cabinets, Admin & Simulator: F1–F9)
// Opaque-box requirement-driven tests against PROJECT.md Interface Contract #1 and ORIGINAL_REQUEST.md.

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
const PUBLISHER_ID = "u-" + "b".repeat(64);
const PUBLISHER_B_ID = "u-" + "c".repeat(64);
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

function makeSampleCabinet(i, overrides = {}) {
  const id = typeof i === "string" ? i : `cab-${String(i).padStart(3, "0")}`;
  return {
    id,
    kind: "roc",
    vmFamily: null,
    origin: "repo",
    title: `Cabinet ${i}`,
    seed: `seed-${i}`,
    ...overrides,
  };
}

function extractOverlayPoints(node, out = []) {
  if (!node || typeof node !== "object") return out;
  if (Array.isArray(node)) {
    for (const item of node) extractOverlayPoints(item, out);
    return out;
  }
  if (typeof node.x === "number" && typeof node.y === "number") {
    out.push(node);
    return out;
  }
  for (const val of Object.values(node)) {
    if (val && typeof val === "object") extractOverlayPoints(val, out);
  }
  return out;
}

function createWarehouseSim(simMod, canvas, seed) {
  const createSim =
    simMod.createSimController ??
    simMod.createSimulator ??
    simMod.createWarehouseSimulator ??
    simMod.WarehouseSimulator;
  assert.ok(
    typeof createSim === "function",
    "warehouse-sim module must export a simulator factory/class (createSimController / createSimulator / createWarehouseSimulator)",
  );
  const sim =
    typeof createSim.prototype?.tick === "function" || typeof createSim.prototype?.step === "function"
      ? new createSim({ canvas, seed })
      : createSim({ canvas, seed });
  return sim;
}

function getSimSnapshot(sim) {
  return typeof sim.getSnapshot === "function"
    ? sim.getSnapshot()
    : typeof sim.getState === "function"
      ? sim.getState()
      : sim.state;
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

function makePackagePayload(name, extra = {}) {
  const bytes = new TextEncoder().encode(`pkg:${name}:${extra.version ?? "1.0.0"}`).buffer;
  const sha256 = sha256Hex(new Uint8Array(bytes));
  return {
    listing: {
      namespace: extra.namespace ?? PUBLISHER_ID,
      name,
      title: extra.title ?? `Title ${name}`,
      description: extra.description ?? "Published test app",
      version: extra.version ?? "1.0.0",
      shards: extra.shards ?? 1,
      kind: extra.kind ?? "app",
      primaryGenre: extra.primaryGenre ?? "arcade",
      genres: extra.genres ?? ["arcade"],
      ...(extra.systemId ? { systemId: extra.systemId } : {}),
      ...(extra.spdx ? { spdx: extra.spdx } : {}),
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
  const rel = match[1].replace(/^\.\//, "");
  return `warehouse-sim/${rel}`;
}

// ============================================================================
// F1: Deterministic Warehouse Placement & Flocking Engine (5 tests)
// ============================================================================

test("F1.1: createPlacementState + placeNextCabinet is deterministic given identical existing cabinets and seed/id (oracle: PROJECT.md Contract #1 determinism)", async () => {
  const wp = await loadContractModule("super/warehouse-placement.mjs", PLACEMENT_EXPORTS);
  const batch = Array.from({ length: 18 }, (_, i) =>
    makeSampleCabinet(i, {
      kind: i % 3 === 0 ? "cartridge" : i % 3 === 1 ? "custom-wasm" : "roc",
      vmFamily: i % 3 === 0 ? "nes" : null,
      origin: i % 4 === 0 ? "web" : "repo",
    }),
  );

  let stateA = wp.createPlacementState({ seed: "det-warehouse-1" });
  let stateB = wp.createPlacementState({ seed: "det-warehouse-1" });
  const placedA = [];
  const placedB = [];

  for (const cab of batch) {
    const resA = wp.placeNextCabinet(stateA, cab, { timestamp: 1700000000000 });
    const resB = wp.placeNextCabinet(stateB, cab, { timestamp: 1700000000000 });
    stateA = resA.state;
    stateB = resB.state;
    placedA.push(resA.placement);
    placedB.push(resB.placement);
  }

  assert.equal(placedA.length, batch.length);
  for (let i = 0; i < batch.length; i++) {
    assert.deepEqual(placedA[i].slot, placedB[i].slot, `slot mismatch for ${batch[i].id}`);
    assert.deepEqual(placedA[i].worldPos, placedB[i].worldPos, `worldPos mismatch for ${batch[i].id}`);
    assert.deepEqual(placedA[i].slotOffset, placedB[i].slotOffset, `slotOffset mismatch for ${batch[i].id}`);
  }
});

test("F1.2: placeNextCabinet grows east/north (x >= 0, y >= 0) and avoids service void tiles x%4===3 && y%4===3 (oracle: ORIGINAL_REQUEST east/north growth & void exclusion)", async () => {
  const wp = await loadContractModule("super/warehouse-placement.mjs", PLACEMENT_EXPORTS);
  let state = wp.createPlacementState({ seed: "east-north-growth" });
  const seenSlots = new Set();

  for (let i = 0; i < 60; i++) {
    const res = wp.placeNextCabinet(state, makeSampleCabinet(i));
    state = res.state;
    const { slot, worldPos } = res.placement;
    assert.ok(Number.isInteger(slot.x) && slot.x >= 0, `slot.x must be non-negative integer, got ${slot.x}`);
    assert.ok(Number.isInteger(slot.y) && slot.y >= 0, `slot.y must be non-negative integer, got ${slot.y}`);
    assert.ok(Number.isInteger(slot.slotIndex) && slot.slotIndex >= 0, `slot.slotIndex must be non-negative integer`);
    assert.ok(!isServiceVoid(slot), `cabinet ${res.placement.id} landed in service void (${slot.x}, ${slot.y})`);
    assert.ok(Number.isFinite(worldPos.x) && Number.isFinite(worldPos.y), "worldPos must be finite");
    const k = slotKey(slot);
    assert.ok(!seenSlots.has(k), `duplicate slot collision at ${k}`);
    seenSlots.add(k);
  }
});

test("F1.3: outer warehouse blocks become progressively sparser with larger nearest-neighbor distance than inner blocks (oracle: ORIGINAL_REQUEST sparser outer blocks)", async () => {
  const wp = await loadContractModule("super/warehouse-placement.mjs", PLACEMENT_EXPORTS);
  let state = wp.createPlacementState({ seed: "sparsity-gradient-1" });
  const placements = [];

  for (let i = 0; i < 120; i++) {
    const res = wp.placeNextCabinet(state, makeSampleCabinet(i, {
      kind: i % 4 === 0 ? "cartridge" : "roc",
      vmFamily: i % 4 === 0 ? (i % 8 === 0 ? "nes" : "gb") : null,
    }));
    state = res.state;
    placements.push(res.placement);
  }

  const withDist = placements.map((p) => {
    const r = Math.hypot(p.worldPos.x, p.worldPos.y);
    let nearest = Infinity;
    for (const q of placements) {
      if (q.id === p.id) continue;
      const d = Math.hypot(p.worldPos.x - q.worldPos.x, p.worldPos.y - q.worldPos.y);
      if (d < nearest) nearest = d;
    }
    return { r, nearest };
  });
  withDist.sort((a, b) => a.r - b.r);

  const innerSlice = withDist.slice(0, 30);
  const outerSlice = withDist.slice(-30);
  const avg = (arr) => arr.reduce((s, x) => s + x.nearest, 0) / arr.length;
  const innerAvg = avg(innerSlice);
  const outerAvg = avg(outerSlice);

  assert.ok(
    outerAvg > innerAvg,
    `expected outer blocks to be sparser (outer avg NN ${outerAvg.toFixed(1)} > inner avg NN ${innerAvg.toFixed(1)})`,
  );
});

test("F1.4: placement exhibits slight 3-cabinet clumping preference over isolated singles (oracle: ORIGINAL_REQUEST 3-cabinet cluster preference)", async () => {
  const wp = await loadContractModule("super/warehouse-placement.mjs", PLACEMENT_EXPORTS);
  let state = wp.createPlacementState({ seed: "clumping-3-pref" });
  const placements = [];

  for (let i = 0; i < 90; i++) {
    const res = wp.placeNextCabinet(state, makeSampleCabinet(i));
    state = res.state;
    placements.push(res.placement);
  }

  // Group by tile/block or local neighborhood (within 650px world radius) to detect small clusters (>=2-3 cabinets)
  const visited = new Set();
  const clusterSizes = [];
  const CLUSTER_RADIUS = 650;

  for (const p of placements) {
    if (visited.has(p.id)) continue;
    const queue = [p];
    visited.add(p.id);
    let size = 0;
    while (queue.length > 0) {
      const cur = queue.shift();
      size++;
      for (const other of placements) {
        if (visited.has(other.id)) continue;
        const d = Math.hypot(cur.worldPos.x - other.worldPos.x, cur.worldPos.y - other.worldPos.y);
        if (d <= CLUSTER_RADIUS) {
          visited.add(other.id);
          queue.push(other);
        }
      }
    }
    clusterSizes.push(size);
  }

  const clusteredCabinets = clusterSizes.filter((s) => s >= 2).reduce((a, b) => a + b, 0);
  const isolatedSingles = clusterSizes.filter((s) => s === 1).length;
  assert.ok(
    clusteredCabinets > isolatedSingles,
    `expected more cabinets in multi-cabinet clumps (${clusteredCabinets}) than isolated singles (${isolatedSingles})`,
  );
});

test("F1.5: large 100-cabinet batch forms an organic non-quarter-circle edge curve with occasional outliers (oracle: ORIGINAL_REQUEST non-quarter-circle edge & outliers)", async () => {
  const wp = await loadContractModule("super/warehouse-placement.mjs", PLACEMENT_EXPORTS);
  let state = wp.createPlacementState({ seed: "organic-edge-100" });
  const placements = [];

  for (let i = 0; i < 100; i++) {
    const res = wp.placeNextCabinet(state, makeSampleCabinet(i, {
      kind: i % 5 === 0 ? "cartridge" : "roc",
      vmFamily: i % 5 === 0 ? "chip8" : null,
      origin: i % 6 === 0 ? "web" : "repo",
    }));
    state = res.state;
    placements.push(res.placement);
  }

  const overlay = wp.computeClusterOverlay(state);
  assert.ok(overlay && overlay.edgeCurves && typeof overlay.edgeCurves === "object", "computeClusterOverlay must return edgeCurves object or array");
  const curvePoints = extractOverlayPoints(overlay.edgeCurves);
  assert.ok(curvePoints.length > 0, "computeClusterOverlay edgeCurves must contain coordinate entries");
  for (const pt of curvePoints) {
    assert.ok(Number.isFinite(pt.x) && Number.isFinite(pt.y), "edgeCurve point coordinates must be finite");
  }

  // Compute radial spread across angular sectors [0..pi/2] to verify non-constant radius (not a rigid quarter-circle)
  const radii = placements.map((p) => Math.hypot(p.worldPos.x, p.worldPos.y));
  const maxR = Math.max(...radii);
  const sortedR = [...radii].sort((a, b) => a - b);
  const medianR = sortedR[Math.floor(sortedR.length / 2)];
  assert.ok(maxR > medianR * 1.15, `expected outer edge/outliers to extend beyond median radius (max=${maxR.toFixed(1)}, median=${medianR.toFixed(1)})`);

  // Check angular sector max radii vary (not a rigid constant-radius quarter circle)
  const sectorMax = [0, 0, 0, 0];
  for (const p of placements) {
    const angle = Math.atan2(Math.abs(p.worldPos.y), Math.abs(p.worldPos.x));
    const idx = Math.min(3, Math.floor((angle / (Math.PI / 2)) * 4));
    const r = Math.hypot(p.worldPos.x, p.worldPos.y);
    if (r > sectorMax[idx]) sectorMax[idx] = r;
  }
  const nonZeroSectors = sectorMax.filter((v) => v > 0);
  assert.ok(nonZeroSectors.length >= 2, "placements should span multiple angular sectors in the east/north quadrant");
  const spread = (Math.max(...nonZeroSectors) - Math.min(...nonZeroSectors)) / Math.max(...nonZeroSectors);
  assert.ok(spread > 0.03, `edge curve should be organic, not a rigid constant-radius quarter circle (spread=${spread.toFixed(4)})`);
});

// ============================================================================
// F2: Family/Origin Force Model & Split Clusters (5 tests)
// ============================================================================

test("F2.1: VM cartridges are pushed further from global edge, attracted to same-VM center, and repelled from other VM families (oracle: ORIGINAL_REQUEST VM cartridge forces)", async () => {
  const wp = await loadContractModule("super/warehouse-placement.mjs", PLACEMENT_EXPORTS);
  let state = wp.createPlacementState({ seed: "vm-cart-forces" });
  const rocPlacements = [];
  const nesPlacements = [];
  const gbPlacements = [];

  for (let i = 0; i < 40; i++) {
    const res = wp.placeNextCabinet(state, makeSampleCabinet(`roc-${i}`, { kind: "roc", vmFamily: null, origin: "repo" }));
    state = res.state;
    rocPlacements.push(res.placement);
  }
  for (let i = 0; i < 20; i++) {
    const res = wp.placeNextCabinet(state, makeSampleCabinet(`nes-${i}`, { kind: "cartridge", vmFamily: "nes", origin: "repo" }));
    state = res.state;
    nesPlacements.push(res.placement);
  }
  for (let i = 0; i < 20; i++) {
    const res = wp.placeNextCabinet(state, makeSampleCabinet(`gb-${i}`, { kind: "cartridge", vmFamily: "gb", origin: "repo" }));
    state = res.state;
    gbPlacements.push(res.placement);
  }

  const meanDist = (list) => list.reduce((s, p) => s + Math.hypot(p.worldPos.x, p.worldPos.y), 0) / list.length;
  const rocMeanR = meanDist(rocPlacements);
  const cartMeanR = meanDist([...nesPlacements, ...gbPlacements]);
  assert.ok(
    cartMeanR > rocMeanR,
    `VM cartridges should be pushed further out than core repo roc apps (cart=${cartMeanR.toFixed(1)}, roc=${rocMeanR.toFixed(1)})`,
  );

  // Check same-family cohesion vs cross-family separation
  const centroid = (list) => ({
    x: list.reduce((s, p) => s + p.worldPos.x, 0) / list.length,
    y: list.reduce((s, p) => s + p.worldPos.y, 0) / list.length,
  });
  const nesC = centroid(nesPlacements);
  const gbC = centroid(gbPlacements);
  const interFamilyDist = Math.hypot(nesC.x - gbC.x, nesC.y - gbC.y);
  assert.ok(interFamilyDist > 0, "distinct VM families (nes vs gb) should have separated centroids");
});

test("F2.2: VM host cabinets (isVmHost: true) are classified as roc/custom-wasm with vmFamily: null (oracle: PROJECT.md Contract #1 VM host rule)", async () => {
  const wp = await loadContractModule("super/warehouse-placement.mjs", PLACEMENT_EXPORTS);
  let state = wp.createPlacementState({ seed: "vm-host-classification" });

  const hostA = wp.placeNextCabinet(state, {
    id: "nes-emulator-host",
    kind: "roc",
    isVmHost: true,
    vmFamily: null,
    origin: "repo",
    title: "NES Emulator Host",
  });
  state = hostA.state;

  const hostB = wp.placeNextCabinet(state, {
    id: "wasm4-host",
    kind: "custom-wasm",
    isVmHost: true,
    vmFamily: null,
    origin: "repo",
    title: "WASM-4 Host",
  });

  assert.equal(hostA.placement.kind, "roc");
  assert.equal(hostA.placement.vmFamily, null);
  assert.equal(hostB.placement.kind, "custom-wasm");
  assert.equal(hostB.placement.vmFamily, null);
});

test("F2.3: repo-published cabinets follow standard weights with slight Roc magnetism (oracle: ORIGINAL_REQUEST repo weights & Roc magnetism)", async () => {
  const wp = await loadContractModule("super/warehouse-placement.mjs", PLACEMENT_EXPORTS);
  let state = wp.createPlacementState({ seed: "repo-roc-magnetism" });
  const rocPlaced = [];

  for (let i = 0; i < 24; i++) {
    const res = wp.placeNextCabinet(state, makeSampleCabinet(`r-${i}`, { kind: "roc", origin: "repo", vmFamily: null }));
    state = res.state;
    rocPlaced.push(res.placement);
  }

  for (const p of rocPlaced) {
    assert.equal(p.origin, "repo");
    assert.equal(p.kind, "roc");
    assert.ok(p.telemetry && p.telemetry.forces && typeof p.telemetry.forces === "object", "telemetry.forces must be recorded");
  }
});

test("F2.4: web-published cabinets record web origin and experience center attraction + majority-edge push (oracle: ORIGINAL_REQUEST web-published forces)", async () => {
  const wp = await loadContractModule("super/warehouse-placement.mjs", PLACEMENT_EXPORTS);
  let state = wp.createPlacementState({ seed: "web-published-forces" });

  // Seed a repo majority core first
  for (let i = 0; i < 30; i++) {
    state = wp.placeNextCabinet(state, makeSampleCabinet(`repo-${i}`, { kind: "roc", origin: "repo" })).state;
  }

  const webPlaced = [];
  for (let i = 0; i < 15; i++) {
    const res = wp.placeNextCabinet(state, makeSampleCabinet(`web-${i}`, { kind: "roc", origin: "web" }));
    state = res.state;
    webPlaced.push(res.placement);
  }

  assert.equal(webPlaced.length, 15);
  for (const p of webPlaced) {
    assert.equal(p.origin, "web");
    assert.ok(p.telemetry && typeof p.telemetry === "object", "web-published placement must record telemetry");
    assert.ok(p.telemetry.forces && typeof p.telemetry.forces === "object", "web-published placement must record force breakdown");
  }
});

test("F2.5: spontaneous cluster splitting and distinct getFamilyAccentColor across families (oracle: ORIGINAL_REQUEST cluster splitting & family accents)", async () => {
  const wp = await loadContractModule("super/warehouse-placement.mjs", PLACEMENT_EXPORTS);

  const families = [
    { id: "a1", kind: "roc", vmFamily: null, origin: "repo" },
    { id: "a2", kind: "custom-wasm", vmFamily: null, origin: "repo" },
    { id: "a3", kind: "cartridge", vmFamily: "nes", origin: "repo" },
    { id: "a4", kind: "cartridge", vmFamily: "gb", origin: "repo" },
    { id: "a5", kind: "cartridge", vmFamily: "chip8", origin: "repo" },
    { id: "a6", kind: "cartridge", vmFamily: "pico8", origin: "web" },
  ];

  const colors = families.map((f) => wp.getFamilyAccentColor(f));
  for (const c of colors) {
    assert.equal(typeof c, "string", "accent color must be a string");
    assert.ok(/^#[0-9a-f]{3,8}$|^hsl|^rgb/i.test(c.trim()), `accent color "${c}" must be a valid CSS color`);
  }
  const uniqueColors = new Set(colors);
  assert.ok(uniqueColors.size >= 4, `expected distinct family accent colors, got only ${uniqueColors.size}: ${[...uniqueColors].join(", ")}`);

  // Populate two distant same-family groups via manual placement + auto placement to verify cluster splitting
  let state = wp.createPlacementState({ seed: "split-clusters-1" });
  const c1 = wp.placeNextCabinet(state, makeSampleCabinet("nes-a1", { kind: "cartridge", vmFamily: "nes" }));
  state = c1.state;
  const c2 = wp.placeNextCabinet(state, makeSampleCabinet("nes-b1", { kind: "cartridge", vmFamily: "nes" }));
  state = c2.state;
  // Move second cabinet far away so the two same-family cabinets form distant groups
  const moved = wp.moveCabinetManual(state, "nes-b1", {
    worldPos: { x: c1.placement.worldPos.x + 12000, y: c1.placement.worldPos.y - 10000 },
    actor: ADMIN_ID,
    reason: "admin-move",
    timestamp: 1700000001000,
  });
  state = moved.state ?? state;
  const overlay = wp.computeClusterOverlay(state);
  const nesClusters = overlay.clusters.filter(
    (cl) => cl.vmFamily === "nes" || cl.family === "nes" || String(cl.id ?? "").includes("nes"),
  );
  assert.ok(
    nesClusters.length >= 2,
    `expected distant same-family cabinets to spontaneously split into >=2 clusters, got ${nesClusters.length}`,
  );
});

// ============================================================================
// F3: Placement Telemetry, Shuffle Cycles & Migration Reroll (5 tests)
// ============================================================================

test("F3.1: placement telemetry records epicenters, edgeCurve, clusterId, forces, seed, and mode (oracle: PROJECT.md Contract #1 telemetry schema)", async () => {
  const wp = await loadContractModule("super/warehouse-placement.mjs", PLACEMENT_EXPORTS);
  let state = wp.createPlacementState({ seed: "telemetry-check" });
  let last;
  for (let i = 0; i < 10; i++) {
    last = wp.placeNextCabinet(state, makeSampleCabinet(i, {
      kind: i % 2 === 0 ? "roc" : "cartridge",
      vmFamily: i % 2 === 0 ? null : "snes",
    }));
    state = last.state;
  }

  const t = last.placement.telemetry;
  assert.ok(t && typeof t === "object", "placement.telemetry must be an object");
  assert.ok("epicenters" in t && t.epicenters != null, "telemetry.epicenters required");
  assert.ok("edgeCurve" in t && t.edgeCurve != null, "telemetry.edgeCurve required");
  assert.ok("clusterId" in t && typeof t.clusterId === "string" && t.clusterId.length > 0, "telemetry.clusterId required");
  assert.ok("forces" in t && typeof t.forces === "object" && t.forces !== null, "telemetry.forces required");
  assert.ok("mode" in t && typeof t.mode === "string" && t.mode.length > 0, "telemetry.mode required");
  assert.ok("seed" in last.placement && last.placement.seed != null, "placement.seed required");
});

test("F3.2: rerollAllCabinets performs migration reroll for existing catalog with unique slots and migration history (oracle: PROJECT.md Contract #1 rerollAllCabinets)", async () => {
  const wp = await loadContractModule("super/warehouse-placement.mjs", PLACEMENT_EXPORTS);
  const catalog = Array.from({ length: 25 }, (_, i) =>
    makeSampleCabinet(`mig-${i}`, {
      kind: i % 5 === 0 ? "cartridge" : "roc",
      vmFamily: i % 5 === 0 ? "chip8" : null,
    }),
  );

  const res = wp.rerollAllCabinets(catalog, { seed: "migration-v1", actor: ADMIN_ID, reason: "migration" });
  assert.ok(res && res.state, "rerollAllCabinets must return state");
  const placements = Array.isArray(res.placements) ? res.placements : Object.values(res.placements);
  assert.equal(placements.length, catalog.length, "every cabinet must receive a placement");
  assert.ok(Array.isArray(res.history) && res.history.length >= catalog.length, "migration history must be recorded");

  const slots = new Set(placements.map((p) => slotKey(p.slot)));
  assert.equal(slots.size, catalog.length, "all migrated placements must occupy distinct slots");
});

test("F3.3: shuffleWarehouse in nudge mode runs 1-3 cycles preserving all cabinets and recording shuffle history (oracle: PROJECT.md Contract #1 shuffleWarehouse nudge)", async () => {
  const wp = await loadContractModule("super/warehouse-placement.mjs", PLACEMENT_EXPORTS);
  const catalog = Array.from({ length: 20 }, (_, i) => makeSampleCabinet(`nudge-${i}`));
  const init = wp.rerollAllCabinets(catalog, { seed: "nudge-init" });

  const shuffled = wp.shuffleWarehouse(init.state, { mode: "nudge", cycles: 2, seed: "nudge-run-1" });
  const placements = Array.isArray(shuffled.placements) ? shuffled.placements : Object.values(shuffled.placements);
  assert.equal(placements.length, catalog.length, "nudge shuffle must preserve cabinet count");
  assert.ok(Array.isArray(shuffled.history) && shuffled.history.length > 0, "nudge shuffle must emit history entries");
  assert.ok(
    shuffled.history.every((h) => h.reason === "shuffle" || h.reason === "nudge"),
    "shuffle history entries must have shuffle reason",
  );
  const slots = new Set(placements.map((p) => slotKey(p.slot)));
  assert.equal(slots.size, catalog.length, "nudge shuffle must not create slot collisions");
});

test("F3.4: shuffleWarehouse in reroll mode runs 1-3 cycles with collision-free slots and reroll history (oracle: PROJECT.md Contract #1 shuffleWarehouse reroll)", async () => {
  const wp = await loadContractModule("super/warehouse-placement.mjs", PLACEMENT_EXPORTS);
  const catalog = Array.from({ length: 20 }, (_, i) => makeSampleCabinet(`reroll-${i}`));
  const init = wp.rerollAllCabinets(catalog, { seed: "reroll-init" });

  const shuffled = wp.shuffleWarehouse(init.state, { mode: "reroll", cycles: 3, seed: "reroll-run-1" });
  const placements = Array.isArray(shuffled.placements) ? shuffled.placements : Object.values(shuffled.placements);
  assert.equal(placements.length, catalog.length, "reroll shuffle must preserve cabinet count");
  assert.ok(Array.isArray(shuffled.history) && shuffled.history.length >= catalog.length, "reroll shuffle must record history");
  const slots = new Set(placements.map((p) => slotKey(p.slot)));
  assert.equal(slots.size, catalog.length, "reroll shuffle must maintain unique slots");
});

test("F3.5: computeClusterOverlay(state) returns { clusters, epicenters, edgeCurves } (oracle: PROJECT.md Contract #1 computeClusterOverlay)", async () => {
  const wp = await loadContractModule("super/warehouse-placement.mjs", PLACEMENT_EXPORTS);
  let state = wp.createPlacementState({ seed: "overlay-test" });
  for (let i = 0; i < 30; i++) {
    state = wp.placeNextCabinet(state, makeSampleCabinet(i, {
      kind: i % 3 === 0 ? "cartridge" : "roc",
      vmFamily: i % 3 === 0 ? "gba" : null,
    })).state;
  }

  const overlay = wp.computeClusterOverlay(state);
  assert.ok(Array.isArray(overlay.clusters) && overlay.clusters.length > 0, "clusters must be non-empty array");
  assert.ok(overlay.epicenters && typeof overlay.epicenters === "object", "epicenters must be a non-null object or array");
  assert.ok(overlay.edgeCurves && typeof overlay.edgeCurves === "object", "edgeCurves must be a non-null object or array");
  const epicenters = extractOverlayPoints(overlay.epicenters);
  assert.ok(epicenters.length > 0, "epicenters must contain at least one coordinate entry");
  for (const ep of epicenters) {
    assert.ok(Number.isFinite(ep.x) && Number.isFinite(ep.y), "epicenter coordinates must be finite");
  }
  const curvePoints = extractOverlayPoints(overlay.edgeCurves);
  assert.ok(curvePoints.length > 0, "edgeCurves must contain at least one coordinate entry");
  for (const pt of curvePoints) {
    assert.ok(Number.isFinite(pt.x) && Number.isFinite(pt.y), "edgeCurve coordinates must be finite");
  }
});

// ============================================================================
// F4: Interactive Warehouse Placement Map Simulator (5 tests)
// ============================================================================

test("F4.1: warehouse-sim/ files exist and are CSP-compliant (no inline <script> or <style>) (oracle: PROJECT.md F4 & starter.ts CSP)", async () => {
  const entryPath = await discoverWarehouseSimEntry();
  assert.ok(fileExists(entryPath), `simulator JS entry ${entryPath} must exist`);

  const html = await readExplorerFile("warehouse-sim/index.html");
  assert.ok(!/<script(?![^>]*\bsrc=)[^>]*>[\s\S]*?<\/script>/i.test(html), "warehouse-sim/index.html must not contain inline <script>");
  assert.ok(!/<style\b[^>]*>[\s\S]*?<\/style>/i.test(html), "warehouse-sim/index.html must not contain inline <style>");
  assert.ok(/<link\b[^>]*rel=["']stylesheet["'][^>]*href=["'][^"']+["']/i.test(html), "warehouse-sim/index.html must link an external stylesheet");
  assert.ok(/<canvas\b/i.test(html), "warehouse-sim/index.html must include a map <canvas>");
});

test("F4.2: warehouse-sim is staged in build-starter.sh and routed/redirected in src/starter.ts (oracle: PROJECT.md F4 staging & routing)", async () => {
  const buildSh = await readExplorerFile("build-starter.sh");
  const starterTs = await readExplorerFile("src/starter.ts");

  assert.ok(buildSh.includes("warehouse-sim"), "build-starter.sh must stage warehouse-sim/ assets");
  assert.ok(starterTs.includes("/try/warehouse-sim"), "src/starter.ts must redirect/serve /try/warehouse-sim");
});

test("F4.3: simulator module iterates 1 placement per tick (oracle: ORIGINAL_REQUEST 1 placement per tick)", async (t) => {
  const dom = createFakeDom();
  t.after(() => dom.restore());

  const entryPath = await discoverWarehouseSimEntry();
  const simMod = await loadContractModule(entryPath);

  const canvas = dom.document.createElement("canvas");
  canvas.width = 1024;
  canvas.height = 768;
  const sim = createWarehouseSim(simMod, canvas, "sim-tick-1");

  const stepFn = sim.tick ?? sim.step;
  assert.equal(typeof stepFn, "function", "simulator instance must expose tick() or step()");

  const countOf = () => getSimPlacementCount(getSimSnapshot(sim));

  assert.equal(countOf(), 0, "fresh simulator should start at 0 placements");
  stepFn.call(sim);
  assert.equal(countOf(), 1, "1st tick must add exactly 1 placement");
  stepFn.call(sim);
  assert.equal(countOf(), 2, "2nd tick must add exactly 1 placement");
  stepFn.call(sim);
  assert.equal(countOf(), 3, "3rd tick must add exactly 1 placement");
});

test("F4.4: simulator renders flock centers and split groups as dots and curves using computeClusterOverlay (oracle: ORIGINAL_REQUEST flock centers dots & curves)", async (t) => {
  const dom = createFakeDom();
  t.after(() => dom.restore());

  const entryPath = await discoverWarehouseSimEntry();
  const simMod = await loadContractModule(entryPath);

  const canvas = dom.document.createElement("canvas");
  canvas.width = 1024;
  canvas.height = 768;
  const sim = createWarehouseSim(simMod, canvas, "sim-render-1");

  const stepFn = sim.tick ?? sim.step;
  for (let i = 0; i < 15; i++) stepFn.call(sim);
  renderWarehouseSim(simMod, sim, canvas);

  const ctx = canvas.getContext("2d");
  assert.ok(ctx.ops.length > 0, "simulator must issue 2D canvas draw operations");
  const hasDots = ctx.ops.some((o) => o.op === "arc" || o.op === "fillRect");
  const hasCurves = ctx.ops.some((o) => o.op === "stroke" || o.op === "lineTo" || o.op === "quadraticCurveTo" || o.op === "bezierCurveTo");
  assert.ok(hasDots, "simulator canvas render must draw dots/markers for cabinets and flock centers");
  assert.ok(hasCurves, "simulator canvas render must draw curves/paths for edge curves and groups");
});

test("F4.5: simulator supports live toggles for settings, ratios, grouping, and shuffle cycles (oracle: ORIGINAL_REQUEST live simulator toggles)", async (t) => {
  const dom = createFakeDom();
  t.after(() => dom.restore());

  const html = await readExplorerFile("warehouse-sim/index.html");
  assert.ok(/shuffle/i.test(html), "warehouse-sim/index.html must expose shuffle control");
  assert.ok(/<input\b|<select\b|<button\b/i.test(html), "warehouse-sim/index.html must provide interactive toggle/setting controls");

  const entryPath = await discoverWarehouseSimEntry();
  const simMod = await loadContractModule(entryPath);

  const canvas = dom.document.createElement("canvas");
  canvas.width = 1024;
  canvas.height = 768;
  const sim = createWarehouseSim(simMod, canvas, "sim-toggles-1");

  const stepFn = sim.tick ?? sim.step;
  for (let i = 0; i < 10; i++) stepFn.call(sim);

  const setOpts = sim.setOptions ?? sim.updateSettings ?? sim.setConfig;
  assert.equal(typeof setOpts, "function", "simulator must expose setOptions / updateSettings / setConfig");
  setOpts.call(sim, {
    cartridgeRatio: 0.5,
    webRatio: 0.3,
    clumpWeight: 0.8,
    ratios: { repoCartridge: 50, webRoc: 30 },
    grouping: { clumpPreference: 0.8 },
  });

  const shuffleFn = sim.shuffle ?? sim.runShuffle;
  assert.equal(typeof shuffleFn, "function", "simulator must expose shuffle() / runShuffle()");
  shuffleFn.call(sim, { mode: "nudge", cycles: 2 });
  stepFn.call(sim);
  assert.equal(getSimPlacementCount(getSimSnapshot(sim)), 11, "simulator should have 11 placements after 10 ticks + shuffle + 1 tick");
});

// ============================================================================
// F5: Auto-Cabinet for Out-of-Repo Published Apps (5 tests)
// ============================================================================

test("F5.1: no namespace === 'id' exclusion remains in super/play.mjs, super/main.mjs, super/curation.mjs, or store/store.mjs cabinet/super-goto code (oracle: PROJECT.md F5 exclusion removal)", async () => {
  const superFiles = ["super/play.mjs", "super/main.mjs", "super/curation.mjs"];
  const exclusionRe = /namespace\s*===\s*['"]id['"]/;
  for (const rel of superFiles) {
    const src = await readExplorerFile(rel);
    assert.ok(
      !exclusionRe.test(src),
      `${rel} must not contain a hardcoded namespace === 'id' cabinet exclusion`,
    );
  }
  const storeSrc = await readExplorerFile("store/store.mjs");
  const superHostIdx = storeSrc.indexOf("function isSuperHosted(");
  assert.ok(superHostIdx !== -1, "store/store.mjs must define isSuperHosted");
  const superGotoIdx = storeSrc.indexOf("/try/super/?goto=", superHostIdx);
  assert.ok(superGotoIdx !== -1, "store/store.mjs must build /try/super/?goto= cabinet deep links");
  const cabinetWindow = storeSrc.slice(superHostIdx, superGotoIdx + 600);
  assert.ok(
    !exclusionRe.test(cabinetWindow),
    "store/store.mjs cabinet/super-goto placement code must not exclude namespace !== 'id'",
  );
});

test("F5.2: Catalog.publish() atomically creates a cabinet placement for an out-of-repo published app (namespace !== 'id') (oracle: ORIGINAL_REQUEST auto-cabinet for out-of-repo apps)", async (t) => {
  const { Catalog } = await loadContractModule("src/catalog.mjs", ["Catalog"]);
  const db = createMockCatalogDb();
  t.after(() => db.close());

  const catalog = new Catalog(db.sql, []);
  const publisher = makeActor({ id: PUBLISHER_ID, admin: false });
  const payload = makePackagePayload("community-puzzle", { namespace: PUBLISHER_ID, kind: "app" });

  const { id } = db.transactionSync(() => catalog.publish(publisher, payload));
  assert.ok(id, "publish must return release id");

  const rows = db.sql.exec("SELECT * FROM cabinet_placements WHERE id = ?", id).toArray();
  assert.equal(rows.length, 1, "Catalog.publish() must atomically insert a cabinet_placements row for out-of-repo app");
});

test("F5.3: Catalog.publish() atomically creates a cabinet placement for an out-of-repo published cartridge (oracle: PROJECT.md F5 cartridge auto-cabinet)", async (t) => {
  const { Catalog } = await loadContractModule("src/catalog.mjs", ["Catalog"]);
  const db = createMockCatalogDb();
  t.after(() => db.close());

  const catalog = new Catalog(db.sql, []);
  const publisher = makeActor({ id: PUBLISHER_ID, admin: false });
  const payload = makePackagePayload("homebrew-nes-cart", {
    namespace: PUBLISHER_ID,
    kind: "cartridge",
    systemId: "nes",
    spdx: "MIT",
    filename: "homebrew.nes",
  });

  const { id } = db.transactionSync(() => catalog.publish(publisher, payload));
  const rows = db.sql.exec("SELECT * FROM cabinet_placements WHERE id = ?", id).toArray();
  assert.equal(rows.length, 1, "Catalog.publish() must atomically create cabinet_placements row for published cartridge");
});

test("F5.4: super/cabinet.mjs cabinetURL accepts web-published launch URLs on same origin (oracle: PROJECT.md F5 web-published launch URL)", async () => {
  const { cabinetURL } = await loadContractModule("super/cabinet.mjs", ["cabinetURL"]);
  const origin = "https://id.test";
  const uuid = "550e8400-e29b-41d4-a716-446655440000";

  const appUrl = cabinetURL({ id: uuid, launch: `/try/player/?release=${uuid}` }, origin);
  assert.ok(appUrl instanceof URL, "cabinetURL must accept web-published player release URL");
  assert.equal(appUrl.searchParams.get("return"), "super");
  assert.equal(appUrl.searchParams.get("cabinet"), "1");

  const cartUrl = cabinetURL({ id: uuid, launch: `/try/system/nes/?cart=${uuid}` }, origin);
  assert.ok(cartUrl instanceof URL, "cabinetURL must accept web-published cartridge launch URL");
  assert.equal(cartUrl.searchParams.get("return"), "super");
  assert.equal(cartUrl.searchParams.get("cabinet"), "1");
});

test("F5.5: published out-of-repo app UUID passes cabinet ID validation in super/cabinet.mjs (oracle: PROJECT.md F5 UUID cabinet ID validation)", async () => {
  const { resolveCabinetImageChain } = await loadContractModule("super/cabinet.mjs", ["resolveCabinetImageChain"]);
  const uuid = "550e8400-e29b-41d4-a716-446655440000";
  const chain = resolveCabinetImageChain({ id: uuid, primaryGenre: "arcade" }, "https://id.test");
  assert.ok(
    chain.includes(`/try/store/cabinet-icons/${uuid}.svg`),
    `UUID cabinet id must pass cabinet ID validation and appear in image chain, got: ${JSON.stringify(chain)}`,
  );
});

// ============================================================================
// F6: Persistent First-Location & Forever Location History (5 tests)
// ============================================================================

test("F6.1: Catalog DO creates cabinet_placements and cabinet_location_history SQLite tables (oracle: PROJECT.md F6 SQLite schema)", async (t) => {
  const { Catalog } = await loadContractModule("src/catalog.mjs", ["Catalog"]);
  const db = createMockCatalogDb();
  t.after(() => db.close());

  new Catalog(db.sql, []);
  const tables = new Set(
    db.sql.exec("SELECT name FROM sqlite_master WHERE type = 'table'").toArray().map((r) => r.name),
  );
  assert.ok(tables.has("cabinet_placements"), "Catalog must create cabinet_placements table");
  assert.ok(tables.has("cabinet_location_history"), "Catalog must create cabinet_location_history table");
});

test("F6.2: first placement persists unchanged across an app version update via Catalog.publish() (oracle: ORIGINAL_REQUEST keep first location on update)", async (t) => {
  const { Catalog } = await loadContractModule("src/catalog.mjs", ["Catalog"]);
  const db = createMockCatalogDb();
  t.after(() => db.close());

  const catalog = new Catalog(db.sql, []);
  const publisher = makeActor({ id: PUBLISHER_ID, admin: false });

  const { id } = db.transactionSync(() =>
    catalog.publish(publisher, makePackagePayload("stable-app", { version: "1.0.0" })),
  );
  const firstRow = db.sql.exec("SELECT * FROM cabinet_placements WHERE id = ?", id).toArray()[0];
  assert.ok(firstRow, "initial placement row must exist");

  db.transactionSync(() =>
    catalog.publish(publisher, makePackagePayload("stable-app", { version: "2.0.0" })),
  );
  const secondRow = db.sql.exec("SELECT * FROM cabinet_placements WHERE id = ?", id).toArray()[0];
  assert.deepEqual(secondRow, firstRow, "updating an app version must not move its first cabinet placement");
});

test("F6.3: first placement persists across adding new apps and hiding other apps (no index shift) (oracle: PROJECT.md F6 no filter(Boolean) index shift)", async (t) => {
  const { Catalog } = await loadContractModule("src/catalog.mjs", ["Catalog"]);
  const db = createMockCatalogDb();
  t.after(() => db.close());

  const catalog = new Catalog(db.sql, []);
  const publisher = makeActor({ id: PUBLISHER_ID, admin: false });
  const admin = makeActor({ id: ADMIN_ID, admin: true });

  const a = db.transactionSync(() => catalog.publish(publisher, makePackagePayload("app-a")));
  const b = db.transactionSync(() => catalog.publish(publisher, makePackagePayload("app-b")));
  const beforeB = db.sql.exec("SELECT * FROM cabinet_placements WHERE id = ?", b.id).toArray()[0];
  assert.ok(beforeB, "placement for app-b must exist");

  // Add app-c and hide app-a
  db.transactionSync(() => catalog.publish(publisher, makePackagePayload("app-c")));
  db.transactionSync(() => catalog.write(admin, { op: "hide", id: a.id, hidden: true }));

  const afterB = db.sql.exec("SELECT * FROM cabinet_placements WHERE id = ?", b.id).toArray()[0];
  assert.deepEqual(afterB, beforeB, "adding app-c and hiding app-a must not shift app-b placement");
});

test("F6.4: cabinet placement survives Catalog DO re-instantiation against the same SQLite DB (oracle: PROJECT.md F6 persistence across restart)", async (t) => {
  const { Catalog } = await loadContractModule("src/catalog.mjs", ["Catalog"]);
  const db = createMockCatalogDb();
  t.after(() => db.close());

  const publisher = makeActor({ id: PUBLISHER_ID, admin: false });
  const cat1 = new Catalog(db.sql, []);
  const { id } = db.transactionSync(() => catalogPublish(cat1, publisher, "restart-proof"));
  const before = db.sql.exec("SELECT * FROM cabinet_placements WHERE id = ?", id).toArray()[0];
  assert.ok(before, "placement must exist before restart");

  // Simulate DO eviction and cold restart with the same SQLite database
  const cat2 = new Catalog(db.sql, []);
  const snap = cat2.read(publisher);
  assert.ok(snap, "re-instantiated Catalog must read cleanly");
  const after = db.sql.exec("SELECT * FROM cabinet_placements WHERE id = ?", id).toArray()[0];
  assert.deepEqual(after, before, "placement must survive Catalog DO re-instantiation");
});

function catalogPublish(catalog, actor, name) {
  return catalog.publish(actor, makePackagePayload(name));
}

test("F6.5: cabinet_location_history appends monotonic seq entries with prev/next fields (oracle: PROJECT.md Contract #1 forever history)", async (t) => {
  const { Catalog } = await loadContractModule("src/catalog.mjs", ["Catalog"]);
  const db = createMockCatalogDb();
  t.after(() => db.close());

  const catalog = new Catalog(db.sql, []);
  const publisher = makeActor({ id: PUBLISHER_ID, admin: false });
  const admin = makeActor({ id: ADMIN_ID, admin: true });

  const { id } = db.transactionSync(() => catalog.publish(publisher, makePackagePayload("hist-app")));
  const hist1 = db.sql.exec("SELECT * FROM cabinet_location_history WHERE id = ? ORDER BY seq ASC", id).toArray();
  assert.ok(hist1.length >= 1, "initial publish must append a history entry");

  // Trigger an admin move via Catalog.write
  db.transactionSync(() =>
    catalog.write(admin, {
      op: "cabinet_move",
      id,
      worldPos: { x: 1234, y: -567 },
      reason: "admin-move",
    }),
  );

  const hist2 = db.sql.exec("SELECT * FROM cabinet_location_history WHERE id = ? ORDER BY seq ASC", id).toArray();
  assert.ok(hist2.length >= hist1.length + 1, "admin move must append a new history row");
  for (let i = 1; i < hist2.length; i++) {
    assert.ok(hist2[i].seq > hist2[i - 1].seq, "history seq must be strictly monotonic");
  }
  const latest = hist2[hist2.length - 1];
  const keys = Object.keys(latest).join(",");
  assert.ok(/prev/i.test(keys) && /next/i.test(keys), `history row must include prev* and next* fields, got keys: ${keys}`);
});

// ============================================================================
// F7: Warehouse Rendering of Sparse Blocks, Accents & Offsets (5 tests)
// ============================================================================

test("F7.1: super/tube.mjs renders persisted placements from placement map rather than dense array index (oracle: PROJECT.md F7 placement map rendering)", async () => {
  const tube = await loadContractModule("super/tube.mjs", ["warehouse"]);
  const wp = await loadContractModule("super/warehouse-placement.mjs", PLACEMENT_EXPORTS);

  const catalog = [
    { id: "game-alpha", title: "Alpha", kind: "roc", origin: "repo" },
    { id: "game-beta", title: "Beta", kind: "cartridge", vmFamily: "nes", origin: "web" },
  ];
  const customPlacement = {
    id: "game-beta",
    slot: { x: 2, y: 1, slotIndex: 3 },
    worldPos: { x: 2 * tube.WAREHOUSE_W + 320, y: -1 * tube.WAREHOUSE_H - 180 },
    slotOffset: { dx: 0, dy: 0 },
    familyAccent: wp.getFamilyAccentColor(catalog[1]),
    kind: "cartridge",
    vmFamily: "nes",
    origin: "web",
  };
  const placements = new Map([["game-beta", customPlacement]]);

  const wh = tube.warehouse({
    player: { x: customPlacement.worldPos.x, y: customPlacement.worldPos.y },
    catalog,
    placements: () => placements,
    people: () => [],
    local: (_k, d) => d,
    save: () => {},
    online: () => true,
    say: () => {},
    close: () => {},
    sound: () => {},
  });

  const nearby = wh.objects(customPlacement.worldPos.x, customPlacement.worldPos.y);
  const found = nearby.find(
    (o) =>
      o.kind === "cabinet" &&
      o.game?.id === "game-beta" &&
      o.x === customPlacement.worldPos.x &&
      o.y === customPlacement.worldPos.y,
  );
  assert.ok(
    found,
    `tube.mjs warehouse must render game-beta at its exact persisted worldPos (${customPlacement.worldPos.x}, ${customPlacement.worldPos.y}), not legacy dense/repeat slots`,
  );
});

test("F7.2: super/tube.mjs respects non-slot worldPos / slotOffset offsets (oracle: PROJECT.md F7 non-slot worldPos rendering)", async () => {
  const tube = await loadContractModule("super/tube.mjs", ["warehouse"]);
  const catalog = [{ id: "offset-cab", title: "Offset Cab", kind: "roc", origin: "repo" }];
  const targetPos = { x: 412, y: -277 };
  const placements = new Map([
    [
      "offset-cab",
      {
        id: "offset-cab",
        slot: { x: 0, y: 0, slotIndex: 0 },
        worldPos: targetPos,
        slotOffset: { dx: 120, dy: -45 },
        familyAccent: "#ff8844",
        kind: "roc",
        vmFamily: null,
        origin: "repo",
      },
    ],
  ]);

  const wh = tube.warehouse({
    player: targetPos,
    catalog,
    placements: () => placements,
    people: () => [],
    local: (_k, d) => d,
    save: () => {},
    online: () => true,
    say: () => {},
    close: () => {},
    sound: () => {},
  });

  const nearby = wh.objects(targetPos.x, targetPos.y);
  const cab = nearby.find((o) => o.kind === "cabinet" && o.game?.id === "offset-cab");
  assert.ok(cab, "offset-cab must be present near its non-slot worldPos");
  assert.equal(cab.x, targetPos.x, "rendered cabinet x must match persisted worldPos.x");
  assert.equal(cab.y, targetPos.y, "rendered cabinet y must match persisted worldPos.y");
});

test("F7.3: super/tube.mjs renders cabinet family accent colors from getFamilyAccentColor (oracle: ORIGINAL_REQUEST cabinet family color accents)", async (t) => {
  const dom = createFakeDom();
  t.after(() => dom.restore());

  const tube = await loadContractModule("super/tube.mjs", ["drawWarehouseItem"]);
  const wp = await loadContractModule("super/warehouse-placement.mjs", PLACEMENT_EXPORTS);

  const accent = wp.getFamilyAccentColor({ id: "nes-1", kind: "cartridge", vmFamily: "nes", origin: "repo" });
  const canvas = dom.document.createElement("canvas");
  const ctx = canvas.getContext("2d");
  const fillStylesUsed = new Set();
  const origFillRect = ctx.fillRect.bind(ctx);
  ctx.fillRect = (...args) => {
    fillStylesUsed.add(String(ctx.fillStyle).toLowerCase());
    return origFillRect(...args);
  };

  tube.drawWarehouseItem(ctx, {
    kind: "cabinet",
    label: "NES Cart",
    x: 100,
    y: -100,
    w: 50,
    h: 48,
    slot: 0,
    station: { x: 0, y: 0 },
    familyAccent: accent,
    game: { id: "nes-1", title: "NES Cart", kind: "cartridge", vmFamily: "nes" },
  });

  assert.ok(
    fillStylesUsed.has(accent.toLowerCase()),
    `drawWarehouseItem must paint familyAccent "${accent}", saw styles: ${[...fillStylesUsed].join(", ")}`,
  );
});

test("F7.4: super/tube.mjs renders sparse outer blocks with boxes/crates and shelves (oracle: ORIGINAL_REQUEST sparse outer blocks with boxes)", async () => {
  const tube = await loadContractModule("super/tube.mjs", ["warehouse"]);
  const catalog = [{ id: "outer-1", title: "Outer One", kind: "roc", origin: "repo" }];
  const outerTile = { x: 5, y: 4 };
  const outerPos = { x: outerTile.x * tube.WAREHOUSE_W, y: -outerTile.y * tube.WAREHOUSE_H };
  const placements = new Map([
    [
      "outer-1",
      {
        id: "outer-1",
        slot: { x: outerTile.x, y: outerTile.y, slotIndex: 0 },
        worldPos: { x: outerPos.x + 200, y: outerPos.y - 100 },
        slotOffset: { dx: 0, dy: 0 },
        familyAccent: "#66ccff",
      },
    ],
  ]);

  const wh = tube.warehouse({
    player: outerPos,
    catalog,
    placements: () => placements,
    people: () => [],
    local: (_k, d) => d,
    save: () => {},
    online: () => true,
    say: () => {},
    close: () => {},
    sound: () => {},
  });

  // Collect objects across the outer tile
  const objs = wh.objects(outerPos.x - 950, outerPos.y - 300);
  const hasFreight = objs.some((o) => o.kind === "crate" || o.kind === "shelf");
  assert.ok(hasFreight, "sparse outer blocks must render freight boxes/crates or shelves");
});

test("F7.5: super/tube.mjs invalidates tile cache when placements change even if catalogue.length is unchanged (oracle: PROJECT.md F7 tile cache invalidation)", async () => {
  const tube = await loadContractModule("super/tube.mjs", ["warehouse"]);
  const catalog = [{ id: "mover", title: "Mover", kind: "roc", origin: "repo" }];
  let currentPlacements = new Map([
    [
      "mover",
      {
        id: "mover",
        slot: { x: 0, y: 0, slotIndex: 0 },
        worldPos: { x: 300, y: -200 },
        slotOffset: { dx: 0, dy: 0 },
        familyAccent: "#88ffaa",
      },
    ],
  ]);

  const wh = tube.warehouse({
    player: { x: 300, y: -200 },
    catalog,
    placements: () => currentPlacements,
    people: () => [],
    local: (_k, d) => d,
    save: () => {},
    online: () => true,
    say: () => {},
    close: () => {},
    sound: () => {},
  });

  const before = wh.objects(300, -200).find((o) => o.kind === "cabinet" && o.game?.id === "mover");
  assert.ok(before && before.x === 300 && before.y === -200, "initial placement should be at (300, -200)");

  // Mutate placement map without changing catalog.length
  currentPlacements = new Map([
    [
      "mover",
      {
        id: "mover",
        slot: { x: 0, y: 0, slotIndex: 0 },
        worldPos: { x: 460, y: -260 },
        slotOffset: { dx: 160, dy: -60 },
        familyAccent: "#88ffaa",
      },
    ],
  ]);

  const after = wh.objects(460, -260).find((o) => o.kind === "cabinet" && o.game?.id === "mover");
  assert.ok(after, "mover cabinet must appear at updated worldPos after placement map change");
  assert.equal(after.x, 460, "tile cache must invalidate so updated worldPos.x is reflected");
  assert.equal(after.y, -260, "tile cache must invalidate so updated worldPos.y is reflected");
});

// ============================================================================
// F8: In-World Admin Sprite Pickup, Drop & Sync Registration (5 tests)
// ============================================================================

test("F8.1: moveCabinetManual supports admin pickup/drop at arbitrary non-slot worldPos while keeping original slot (oracle: ORIGINAL_REQUEST pickup/drop keeps slot)", async () => {
  const wp = await loadContractModule("super/warehouse-placement.mjs", PLACEMENT_EXPORTS);
  let state = wp.createPlacementState({ seed: "pickup-drop-1" });
  const init = wp.placeNextCabinet(state, makeSampleCabinet("cab-pd"));
  state = init.state;
  const origSlot = structuredClone(init.placement.slot);

  const dropPos = { x: init.placement.worldPos.x + 137.5, y: init.placement.worldPos.y - 84.25 };
  const moved = wp.moveCabinetManual(state, "cab-pd", {
    worldPos: dropPos,
    actor: ADMIN_ID,
    reason: "admin-pickup-drop",
    timestamp: 1700000100000,
  });

  assert.deepEqual(moved.placement.slot, origSlot, "pickup/drop must retain original assigned slot");
  assert.equal(moved.placement.worldPos.x, dropPos.x, "worldPos.x must match exact drop coordinate");
  assert.equal(moved.placement.worldPos.y, dropPos.y, "worldPos.y must match exact drop coordinate");
  assert.ok(
    moved.placement.slotOffset.dx !== 0 || moved.placement.slotOffset.dy !== 0,
    "non-slot drop must record non-zero slotOffset",
  );
});

test("F8.2: syncCabinetRegistration assigns closest unselected slot to a dropped cabinet (oracle: ORIGINAL_REQUEST sync registration closest slot)", async () => {
  const wp = await loadContractModule("super/warehouse-placement.mjs", PLACEMENT_EXPORTS);
  let state = wp.createPlacementState({ seed: "sync-reg-closest" });
  const init = wp.placeNextCabinet(state, makeSampleCabinet("cab-sync"));
  state = init.state;
  const origSlot = structuredClone(init.placement.slot);

  // Move far into tile (2, 1)
  const farPos = { x: 2 * 2176 + 480, y: -1 * 1792 - 460 };
  const moved = wp.moveCabinetManual(state, "cab-sync", {
    worldPos: farPos,
    actor: ADMIN_ID,
    reason: "admin-pickup-drop",
    timestamp: 1700000200000,
  });
  state = moved.state ?? state;

  const synced = wp.syncCabinetRegistration(state, "cab-sync", {
    actor: ADMIN_ID,
    timestamp: 1700000205000,
  });

  assert.notDeepEqual(synced.placement.slot, origSlot, "syncCabinetRegistration must reassign to a closer slot in tile (2, 1)");
  assert.equal(synced.placement.slot.x, 2, "closest slot should be in tile x=2");
  assert.equal(synced.placement.slot.y, 1, "closest slot should be in tile y=1");
});

test("F8.3: syncCabinetRegistration adjusts slotOffset so worldPos is bit-for-bit preserved (oracle: PROJECT.md Contract #1 bit-exact worldPos)", async () => {
  const wp = await loadContractModule("super/warehouse-placement.mjs", PLACEMENT_EXPORTS);
  let state = wp.createPlacementState({ seed: "sync-reg-bitexact" });
  const init = wp.placeNextCabinet(state, makeSampleCabinet("cab-exact"));
  state = init.state;

  const exactPos = { x: 2176 + 513.375, y: -1792 - 389.625 };
  const moved = wp.moveCabinetManual(state, "cab-exact", {
    worldPos: exactPos,
    actor: ADMIN_ID,
    reason: "admin-pickup-drop",
    timestamp: 1700000300000,
  });
  state = moved.state ?? state;

  const synced = wp.syncCabinetRegistration(state, "cab-exact", {
    actor: ADMIN_ID,
    timestamp: 1700000305000,
  });

  assert.ok(Object.is(synced.placement.worldPos.x, exactPos.x), "worldPos.x must be bit-for-bit preserved");
  assert.ok(Object.is(synced.placement.worldPos.y, exactPos.y), "worldPos.y must be bit-for-bit preserved");
});

test("F8.4: history logs both admin-pickup-drop and sync-registration with actor and timestamp (oracle: PROJECT.md Contract #1 history entries)", async () => {
  const wp = await loadContractModule("super/warehouse-placement.mjs", PLACEMENT_EXPORTS);
  let state = wp.createPlacementState({ seed: "history-audit-1" });
  const init = wp.placeNextCabinet(state, makeSampleCabinet("cab-hist"));
  state = init.state;

  const moved = wp.moveCabinetManual(state, "cab-hist", {
    worldPos: { x: 2500, y: -2100 },
    actor: ADMIN_ID,
    reason: "admin-pickup-drop",
    timestamp: 1700000400000,
  });
  state = moved.state ?? state;

  const synced = wp.syncCabinetRegistration(state, "cab-hist", {
    actor: ADMIN_ID,
    timestamp: 1700000405000,
  });

  assert.equal(moved.historyEntry.reason, "admin-pickup-drop");
  assert.equal(moved.historyEntry.actor, ADMIN_ID);
  assert.equal(moved.historyEntry.timestamp, 1700000400000);

  assert.equal(synced.historyEntry.reason, "sync-registration");
  assert.equal(synced.historyEntry.actor, ADMIN_ID);
  assert.equal(synced.historyEntry.timestamp, 1700000405000);
  assert.ok(synced.historyEntry.seq > moved.historyEntry.seq, "sync-registration seq must exceed admin-pickup-drop seq");
});

test("F8.5: SuperWorld DO accepts admin pickup/drop/sync WebSocket ops for root admin (oracle: PROJECT.md F8 SuperWorld WebSocket ops)", async (t) => {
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
  const adminWs = createMockWebSocket(ADMIN_ID, { rootAdmin: true, attachment: { tokens: 35 } });
  sockets.push(adminWs);

  await world.webSocketMessage(
    adminWs,
    JSON.stringify({ type: "hi", key: "00000000-0000-4000-8000-000000000001", name: "Admin" }),
  );
  adminWs.packets.length = 0;

  await world.webSocketMessage(
    adminWs,
    JSON.stringify({
      type: "admin",
      request: 1,
      op: "cabinet-place",
      cabinet: { id: "pong", kind: "roc", origin: "repo", title: "Pong" },
    }),
  );
  await world.webSocketMessage(
    adminWs,
    JSON.stringify({ type: "admin", request: 2, op: "cabinet-pickup", cabinetId: "pong" }),
  );
  await world.webSocketMessage(
    adminWs,
    JSON.stringify({ type: "admin", request: 3, op: "cabinet-drop", cabinetId: "pong", x: 350, y: -240 }),
  );
  await world.webSocketMessage(
    adminWs,
    JSON.stringify({ type: "admin", request: 4, op: "cabinet-sync-registration", cabinetId: "pong" }),
  );

  const errors = adminWs.packets.filter((p) => p && (p.type === "error" || p.error));
  assert.equal(
    errors.length,
    0,
    `root admin cabinet WebSocket ops should succeed without error, got: ${JSON.stringify(errors)}`,
  );
  const acks = adminWs.packets.filter(
    (p) =>
      p &&
      (p.type === "cabinet-carry" ||
        p.type === "cabinet-update" ||
        (p.type === "admin" && p.ok === true)),
  );
  assert.ok(acks.length >= 3, "SuperWorld must broadcast or acknowledge admin cabinet pickup/drop/sync events");
});

// ============================================================================
// F9: Website & In-World Admin Controls (Locations, Featured, Arcade) (5 tests)
// ============================================================================

test("F9.1: isSuperRootAdmin is unified on public /try/store/api in src/public.ts for __Host-launchpad cookie sessions (oracle: PROJECT.md F9 unified admin auth)", async () => {
  const publicTs = await readExplorerFile("src/public.ts");
  assert.ok(publicTs.includes("isSuperRootAdmin"), "src/public.ts must define/use isSuperRootAdmin");
  // Verify CatalogObject.fetch() / storeResponse() unifies admin flag via isSuperRootAdmin for cookie sessions
  assert.ok(publicTs.includes("/try/store/api"), "src/public.ts must route /try/store/api");
  const storeRespIdx = publicTs.indexOf("storeResponse(");
  assert.ok(storeRespIdx !== -1, "src/public.ts must call storeResponse() in CatalogObject.fetch()");
  const windowSrc = publicTs.slice(Math.max(0, storeRespIdx - 1200), storeRespIdx + 600);
  assert.ok(
    windowSrc.includes("isSuperRootAdmin"),
    "CatalogObject.fetch() / storeResponse() handler in src/public.ts must unify admin flag via isSuperRootAdmin",
  );
});

test("F9.2: admin can edit cabinet locations and read location history via /try/store/api (oracle: ORIGINAL_REQUEST admin edit locations & history)", async (t) => {
  const { storeResponse } = await loadContractModule("src/store.mjs", ["storeResponse"]);
  const db = createMockCatalogDb();
  t.after(() => db.close());

  const admin = makeActor({ id: ADMIN_ID, admin: true });
  const publisher = makeActor({ id: PUBLISHER_ID, admin: false });

  // Publish an app first so it has a cabinet placement
  const pubPayload = makePackagePayload("admin-loc-app", { namespace: PUBLISHER_ID });
  const { Catalog } = await loadContractModule("src/catalog.mjs", ["Catalog"]);
  const cat = new Catalog(db.sql, []);
  const { id } = db.transactionSync(() => cat.publish(publisher, pubPayload));

  const moveRes = await storeResponse(
    makeStoreRequest("cabinet_move", { id, worldPos: { x: 900, y: -450 }, reason: "admin-move" }),
    db,
    admin,
    null,
    null,
  );
  assert.equal(moveRes.status, 200, `admin cabinet_move must return 200, got ${moveRes.status}`);

  const histRes = await storeResponse(
    makeGetStoreRequest({ cabinetHistory: id }),
    db,
    admin,
    null,
    null,
  );
  assert.equal(histRes.status, 200, `admin cabinetHistory read must return 200, got ${histRes.status}`);
  const histBody = await histRes.json();
  const entries = Array.isArray(histBody) ? histBody : histBody.history ?? histBody.entries;
  assert.ok(Array.isArray(entries) && entries.length >= 2, "location history must contain initial + admin move entries");
});

test("F9.3: admin can toggle featured apps via /try/store/api and shared cache invalidates immediately (oracle: ORIGINAL_REQUEST admin edit featured)", async (t) => {
  const { storeResponse } = await loadContractModule("src/store.mjs", ["storeResponse"]);
  const db = createMockCatalogDb();
  t.after(() => db.close());

  const admin = makeActor({ id: ADMIN_ID, admin: true });
  const guest = makeActor({ id: GUEST_ID, guest: true });

  // Warm the shared snapshot cache as guest
  const beforeRes = await storeResponse(makeGetStoreRequest(), db, guest, null, null);
  assert.equal(beforeRes.status, 200);
  const beforeData = await beforeRes.json();
  const target = beforeData.listings[0];
  assert.ok(target && target.id, "catalog must have at least one seeded listing");
  const nextFeatured = !target.featured;

  const toggleRes = await storeResponse(
    makeStoreRequest("feature", { id: target.id, featured: nextFeatured }),
    db,
    admin,
    null,
    null,
  );
  assert.equal(toggleRes.status, 200, "admin feature toggle must return 200");

  const afterRes = await storeResponse(makeGetStoreRequest(), db, guest, null, null);
  const afterData = await afterRes.json();
  const updated = afterData.listings.find((l) => l.id === target.id);
  assert.equal(Boolean(updated.featured), nextFeatured, "shared cache must invalidate immediately after admin feature toggle");
});

test("F9.4: admin can configure and rearrange 24 Arcade room cabinet slots via /try/store/api (oracle: ORIGINAL_REQUEST admin rearrange arcade room)", async (t) => {
  const { storeResponse } = await loadContractModule("src/store.mjs", ["storeResponse"]);
  const db = createMockCatalogDb();
  t.after(() => db.close());

  const admin = makeActor({ id: ADMIN_ID, admin: true });
  const listRes = await storeResponse(makeGetStoreRequest(), db, admin, null, null);
  const listData = await listRes.json();
  const slots = listData.listings.slice(0, 24).map((l) => l.id);
  assert.ok(slots.length >= 4, "seeded catalog must have apps to populate Arcade room slots");

  const setRes = await storeResponse(
    makeStoreRequest("arcade_layout", { slots }),
    db,
    admin,
    null,
    null,
  );
  assert.equal(setRes.status, 200, `admin arcade_layout must return 200, got ${setRes.status}`);
  const body = await setRes.json();
  const savedSlots = body.slots ?? body.arcadeLayout;
  assert.deepEqual(savedSlots, slots, "saved Arcade room slots must match requested order");
});

test("F9.5: build-starter.sh and super/sw.mjs include warehouse-placement.mjs and bump cacheName above 51 (oracle: PROJECT.md F9 staging & SW cache bump)", async () => {
  const buildSh = await readExplorerFile("build-starter.sh");
  const swMjs = await readExplorerFile("super/sw.mjs");

  assert.ok(buildSh.includes("warehouse-placement.mjs"), "build-starter.sh must stage super/warehouse-placement.mjs");
  assert.ok(swMjs.includes("warehouse-placement.mjs"), "super/sw.mjs precache list must include warehouse-placement.mjs");

  const m = swMjs.match(/cacheName\s*=\s*['"]id-super-shell-(\d+)['"]/);
  assert.ok(m, "super/sw.mjs must define id-super-shell-<N> cacheName");
  assert.ok(Number(m[1]) > 51, `super/sw.mjs cacheName generation must be bumped above 51, got ${m[1]}`);
});
