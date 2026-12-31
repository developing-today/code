// Interactive Warehouse Placement Map Simulator (zero-build ESM).
// Imports the shared pure placement engine directly from ../super/warehouse-placement.mjs.

import {
  WAREHOUSE_W,
  WAREHOUSE_H,
  VM_FAMILIES as ENGINE_VM_FAMILIES,
  isServiceVoid,
  worldToGrid,
  generateSparseBlockProps,
  createPlacementState,
  createIncrementalPlacementSession,
  rerollAllCabinets,
  shuffleWarehouse,
  getFamilyAccentColor,
} from "../super/warehouse-placement.mjs";

const DEFAULT_ACTIVE_VMS = ["chip8", "wasm4", "pico8", "tic80", "nes", "gba"];

export const VM_FAMILIES = Object.freeze([
  ...DEFAULT_ACTIVE_VMS,
  ...ENGINE_VM_FAMILIES.filter((vm) => !DEFAULT_ACTIVE_VMS.includes(vm)),
]);

export const SCALE_PRESETS = Object.freeze({
  "1x": Object.freeze({
    key: "1x",
    label: "1x Now",
    targetCount: 1781,
    batchSize: 25,
    description: "Current live catalog scale (388 packaged + 1,393 cartridges = 1,781)",
  }),
  "10x": Object.freeze({
    key: "10x",
    label: "10x",
    targetCount: 17810,
    batchSize: 250,
    description: "10x ecosystem scale (17,810 cabinets)",
  }),
  "100x": Object.freeze({
    key: "100x",
    label: "100x",
    targetCount: 178100,
    batchSize: 1500,
    description: "100x mega-warehouse scale (178,100 cabinets)",
  }),
});

export const QUADRANT_PALETTE = Object.freeze({
  repoRoc: Object.freeze({
    fill: "#fbbf24",
    stroke: "#18181b",
    ring: null,
    shape: "circle",
    label: "1st-Party Roc (Repo)",
  }),
  webRoc: Object.freeze({
    fill: "#fb7185",
    stroke: "#18181b",
    ring: "#ffe4e6",
    shape: "ring-circle",
    label: "3rd-Party Roc (Web)",
  }),
  repoCartridge: Object.freeze({
    fill: "#22d3ee",
    stroke: "#083344",
    ring: null,
    shape: "square",
    label: "1st-Party Cartridge (Repo)",
  }),
  webCartridge: Object.freeze({
    fill: "#a855f7",
    stroke: "#2e1065",
    ring: "#f3e8ff",
    shape: "framed-diamond",
    label: "3rd-Party Cartridge (Web)",
  }),
});

export function getCabinetQuadrant(placement) {
  const isCartridge = placement?.kind === "cartridge";
  const isWeb = placement?.origin === "web";
  if (isCartridge) {
    return isWeb ? "webCartridge" : "repoCartridge";
  }
  return isWeb ? "webRoc" : "repoRoc";
}

export const DEFAULT_SIM_CONFIG = Object.freeze({
  seed: "warehouse-sim-1",
  speed: 12,
  autoFit: true,
  colorMode: "quadrant",
  ratios: Object.freeze({
    repoRoc: 35,
    repoCustomWasm: 10,
    repoCartridge: 25,
    webRoc: 12,
    webCustomWasm: 6,
    webCartridge: 12,
    vmHostProb: 0.08,
  }),
  activeVmFamilies: Object.freeze([...DEFAULT_ACTIVE_VMS]),
  grouping: Object.freeze({
    clumpPreference: 1.35,
    sparsityRamp: 1.0,
    outlierProbability: 0.04,
    edgeGrowthBalance: 0.65,
  }),
  forces: Object.freeze({
    vmPushOut: 2.2,
    sameVmAttraction: 2.4,
    otherVmRepulsion: 1.8,
    rocMagnetism: 0.35,
    webMajorityEdgeRepulsion: 1.35,
  }),
  splitThreshold: 4.5,
  shuffle: Object.freeze({
    mode: "nudge",
    cycles: 2,
  }),
  layers: Object.freeze({
    edgeCurves: true,
    epicenters: true,
    splitClusters: true,
    contestedZones: true,
    blockGrid: true,
    boxesShelves: true,
    originRing: true,
    labels: true,
  }),
});

// ---------------------------------------------------------------------------
// Deterministic Generator PRNG
// ---------------------------------------------------------------------------

function hashSeed(str) {
  let h = 0x811c9dc5;
  for (let i = 0; i < str.length; i++) {
    h ^= str.charCodeAt(i);
    h = Math.imul(h, 0x01000193) >>> 0;
  }
  h ^= h >>> 16;
  h = Math.imul(h, 0x85ebca6b) >>> 0;
  h ^= h >>> 13;
  h = Math.imul(h, 0xc2b2ae35) >>> 0;
  return (h ^ (h >>> 16)) >>> 0;
}

function mulberry32(seedU32) {
  let a = seedU32 >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

function mergeConfig(base, patch = {}) {
  return {
    seed: patch.seed !== undefined ? String(patch.seed) : base.seed,
    speed: patch.speed !== undefined ? Math.max(1, Math.min(60, Number(patch.speed) || 12)) : base.speed,
    autoFit: patch.autoFit !== undefined ? Boolean(patch.autoFit) : base.autoFit,
    colorMode:
      patch.colorMode === "vm-family" || patch.colorMode === "quadrant"
        ? patch.colorMode
        : base.colorMode,
    ratios: { ...base.ratios, ...(patch.ratios ?? {}) },
    activeVmFamilies: Array.isArray(patch.activeVmFamilies)
      ? [...patch.activeVmFamilies]
      : [...base.activeVmFamilies],
    grouping: { ...base.grouping, ...(patch.grouping ?? {}) },
    forces: { ...base.forces, ...(patch.forces ?? {}) },
    splitThreshold:
      patch.splitThreshold !== undefined
        ? Math.max(1.0, Number(patch.splitThreshold) || 4.5)
        : base.splitThreshold,
    shuffle: { ...base.shuffle, ...(patch.shuffle ?? {}) },
    layers: { ...base.layers, ...(patch.layers ?? {}) },
  };
}

export function generateNextCabinetDescriptor(index, config = DEFAULT_SIM_CONFIG) {
  const cfg = mergeConfig(DEFAULT_SIM_CONFIG, config);
  const cabSeed = `${cfg.seed}:cab:${index}`;
  const rng = mulberry32(hashSeed(cabSeed));

  const buckets = [
    { weight: Math.max(0, Number(cfg.ratios.repoRoc) || 0), origin: "repo", kind: "roc" },
    { weight: Math.max(0, Number(cfg.ratios.repoCustomWasm) || 0), origin: "repo", kind: "custom-wasm" },
    { weight: Math.max(0, Number(cfg.ratios.repoCartridge) || 0), origin: "repo", kind: "cartridge" },
    { weight: Math.max(0, Number(cfg.ratios.webRoc) || 0), origin: "web", kind: "roc" },
    { weight: Math.max(0, Number(cfg.ratios.webCustomWasm) || 0), origin: "web", kind: "custom-wasm" },
    { weight: Math.max(0, Number(cfg.ratios.webCartridge) || 0), origin: "web", kind: "cartridge" },
  ];

  const totalWeight = buckets.reduce((acc, b) => acc + b.weight, 0);
  let chosen = buckets[0];
  if (totalWeight > 0) {
    let roll = rng() * totalWeight;
    for (let i = 0; i < buckets.length; i++) {
      roll -= buckets[i].weight;
      if (roll <= 0) {
        chosen = buckets[i];
        break;
      }
    }
  }

  let isVmHost = false;
  let vmFamily = null;
  const activeVms = cfg.activeVmFamilies.length > 0 ? cfg.activeVmFamilies : ["chip8"];

  if (chosen.kind === "cartridge") {
    vmFamily = activeVms[Math.floor(rng() * activeVms.length)];
  } else {
    const vmHostProb = Math.max(0, Math.min(1, Number(cfg.ratios.vmHostProb) || 0));
    if (rng() < vmHostProb) {
      isVmHost = true;
      vmFamily = null;
    }
  }

  const labelKind = isVmHost
    ? `VM Host (${chosen.kind})`
    : chosen.kind === "cartridge"
      ? `${vmFamily} Cart`
      : chosen.kind === "custom-wasm"
        ? "Custom WASM"
        : "Roc App";

  return {
    id: `sim-cab-${index}`,
    title: `${labelKind} #${index + 1}`,
    kind: chosen.kind,
    vmFamily,
    origin: chosen.origin,
    isVmHost,
    seed: cabSeed,
  };
}

export function toEngineOptions(config = DEFAULT_SIM_CONFIG) {
  const cfg = mergeConfig(DEFAULT_SIM_CONFIG, config);
  return {
    seed: cfg.seed,
    clumpPreference: cfg.grouping.clumpPreference,
    sparsityRamp: cfg.grouping.sparsityRamp,
    outlierProbability: cfg.grouping.outlierProbability,
    edgeGrowthBalance: cfg.grouping.edgeGrowthBalance,
    vmPushOut: cfg.forces.vmPushOut,
    sameVmAttraction: cfg.forces.sameVmAttraction,
    otherVmRepulsion: cfg.forces.otherVmRepulsion,
    rocMagnetism: cfg.forces.rocMagnetism,
    webMajorityEdgeRepulsion: cfg.forces.webMajorityEdgeRepulsion,
    splitThreshold: cfg.splitThreshold,
  };
}

// ---------------------------------------------------------------------------
// Camera Transforms
// ---------------------------------------------------------------------------

export function worldToScreen(wx, wy, camera, viewport) {
  return {
    x: (wx - camera.x) * camera.zoom + viewport.width / 2,
    y: (wy - camera.y) * camera.zoom + viewport.height / 2,
  };
}

export function screenToWorld(sx, sy, camera, viewport) {
  return {
    x: (sx - viewport.width / 2) / camera.zoom + camera.x,
    y: (sy - viewport.height / 2) / camera.zoom + camera.y,
  };
}

// ---------------------------------------------------------------------------
// Simulation Controller (Headless & Node-Testable)
// ---------------------------------------------------------------------------

function computeStats(placements, overlay) {
  const byKind = { roc: 0, "custom-wasm": 0, cartridge: 0 };
  const byOrigin = { repo: 0, web: 0 };
  const byVmFamily = {};
  const byMode = {};

  for (let i = 0; i < placements.length; i++) {
    const p = placements[i];
    byKind[p.kind] = (byKind[p.kind] ?? 0) + 1;
    byOrigin[p.origin] = (byOrigin[p.origin] ?? 0) + 1;
    if (p.vmFamily) byVmFamily[p.vmFamily] = (byVmFamily[p.vmFamily] ?? 0) + 1;
    const mode = p.telemetry?.mode ?? "auto";
    byMode[mode] = (byMode[mode] ?? 0) + 1;
  }

  const splitGroups = new Set();
  for (let i = 0; i < overlay.clusters.length; i++) {
    if (overlay.clusters[i].isSplit) {
      splitGroups.add(overlay.clusters[i].groupKey);
    }
  }

  return {
    total: placements.length,
    byKind,
    byOrigin,
    byVmFamily,
    byMode,
    clusterCount: overlay.clusters.length,
    splitFamilyCount: splitGroups.size,
    contestedZoneCount: Array.isArray(overlay.contestedZones) ? overlay.contestedZones.length : 0,
  };
}

export function createSimController(initialConfig = {}) {
  let config = mergeConfig(DEFAULT_SIM_CONFIG, initialConfig);
  let state = createPlacementState(toEngineOptions(config));
  let session = createIncrementalPlacementSession(state, toEngineOptions(config));
  state = session.getState();
  let cabinets = [];
  let overlay = session.getOverlay(toEngineOptions(config));
  let tick = 0;
  let playing = false;
  let presetRun = null;
  let selectedId = null;
  let camera = { x: WAREHOUSE_W * 1.2, y: -WAREHOUSE_H * 1.2, zoom: 0.06 };
  let lastShuffleTrails = [];
  const listeners = new Set();

  const placementsArray = () => state.placementOrder.map((id) => state.placements[id]);

  const getSnapshot = () => {
    const placements = placementsArray();
    return {
      tick,
      playing,
      presetRun: presetRun ? { ...presetRun } : null,
      config,
      state,
      placements,
      history: state.history,
      overlay,
      selectedId,
      selectedPlacement: selectedId ? state.placements[selectedId] ?? null : null,
      camera: { ...camera },
      lastShuffleTrails,
      stats: computeStats(placements, overlay),
    };
  };

  const notify = () => {
    const snap = getSnapshot();
    for (const fn of listeners) {
      fn(snap);
    }
  };

  const recomputeOverlay = () => {
    overlay = session.getOverlay(toEngineOptions(config));
  };

  const setConfig = (patch = {}) => {
    config = mergeConfig(config, patch);
    session.setOptions(toEngineOptions(config));
    recomputeOverlay();
    notify();
  };

  const setLayer = (name, enabled) => {
    config = mergeConfig(config, { layers: { [name]: Boolean(enabled) } });
    notify();
  };

  const placeOneInternal = (engOpts) => {
    const cab = generateNextCabinetDescriptor(tick, config);
    const timestamp = new Date(1700000000000 + tick * 1000).toISOString();
    session.placeNext(cab, {
      ...engOpts,
      reason: "auto",
      actor: "warehouse-sim",
      timestamp,
    });
    state = session.getState();
    cabinets.push(cab);
    tick++;
  };

  const step = (count = 1) => {
    const steps = Math.max(1, Math.floor(count));
    const engOpts = toEngineOptions(config);
    lastShuffleTrails = [];
    for (let i = 0; i < steps; i++) {
      placeOneInternal(engOpts);
    }
    recomputeOverlay();
    notify();
    return getSnapshot();
  };

  const startPreset = (presetKey, opts = {}) => {
    const preset = Object.hasOwn(SCALE_PRESETS, presetKey) ? SCALE_PRESETS[presetKey] : null;
    if (!preset) {
      throw new Error(`Unknown scale preset: ${String(presetKey)}`);
    }
    if (opts.seed !== undefined) {
      config = mergeConfig(config, { seed: String(opts.seed) });
    }
    tick = 0;
    playing = false;
    cabinets = [];
    selectedId = null;
    lastShuffleTrails = [];
    const engOpts = toEngineOptions(config);
    session = createIncrementalPlacementSession(createPlacementState(engOpts), engOpts);
    state = session.getState();
    const targetCount =
      Number.isInteger(opts.targetCount) && opts.targetCount > 0 ? opts.targetCount : preset.targetCount;
    const batchSize =
      Number.isInteger(opts.batchSize) && opts.batchSize > 0 ? opts.batchSize : preset.batchSize;
    presetRun = {
      key: preset.key,
      label: preset.label,
      targetCount,
      batchSize,
      running: true,
      completed: false,
    };
    recomputeOverlay();
    notify();
    return getSnapshot();
  };

  const advancePresetBatch = (maxCount = null, timeBudgetMs = 14) => {
    if (!presetRun || !presetRun.running) return getSnapshot();
    const remaining = Math.max(0, presetRun.targetCount - tick);
    if (remaining === 0) {
      presetRun = { ...presetRun, running: false, completed: true };
      recomputeOverlay();
      notify();
      return getSnapshot();
    }
    const batchLimit =
      Number.isInteger(maxCount) && maxCount > 0
        ? Math.min(remaining, maxCount)
        : Math.min(remaining, presetRun.batchSize);
    const engOpts = toEngineOptions(config);
    const startMs = typeof performance !== "undefined" ? performance.now() : Date.now();
    lastShuffleTrails = [];
    for (let i = 0; i < batchLimit; i++) {
      placeOneInternal(engOpts);
      if (timeBudgetMs > 0 && i >= 0) {
        const elapsed = (typeof performance !== "undefined" ? performance.now() : Date.now()) - startMs;
        if (elapsed >= timeBudgetMs) break;
      }
    }
    if (tick >= presetRun.targetCount) {
      presetRun = { ...presetRun, running: false, completed: true };
    }
    recomputeOverlay();
    notify();
    return getSnapshot();
  };

  const cancelPreset = () => {
    if (presetRun && presetRun.running) {
      presetRun = { ...presetRun, running: false };
      notify();
    }
    return getSnapshot();
  };

  const play = () => {
    let changed = false;
    if (presetRun && presetRun.running) {
      presetRun = { ...presetRun, running: false };
      changed = true;
    }
    if (!playing) {
      playing = true;
      changed = true;
    }
    if (changed) notify();
  };

  const pause = () => {
    let changed = false;
    if (playing) {
      playing = false;
      changed = true;
    }
    if (presetRun && presetRun.running) {
      presetRun = { ...presetRun, running: false };
      changed = true;
    }
    if (changed) notify();
  };

  const togglePlay = () => {
    if (presetRun && presetRun.running) {
      presetRun = { ...presetRun, running: false };
    }
    playing = !playing;
    notify();
  };

  const reset = (newSeed) => {
    if (newSeed !== undefined) {
      config = mergeConfig(config, { seed: String(newSeed) });
    }
    tick = 0;
    playing = false;
    presetRun = null;
    cabinets = [];
    selectedId = null;
    lastShuffleTrails = [];
    const engOpts = toEngineOptions(config);
    session = createIncrementalPlacementSession(createPlacementState(engOpts), engOpts);
    state = session.getState();
    recomputeOverlay();
    notify();
    return getSnapshot();
  };

  const rerollAll = (newSeed) => {
    if (presetRun && presetRun.running) {
      presetRun = { ...presetRun, running: false };
    }
    if (newSeed !== undefined) {
      config = mergeConfig(config, { seed: String(newSeed) });
    }
    lastShuffleTrails = [];
    const engOpts = toEngineOptions(config);
    if (cabinets.length === 0) {
      session = createIncrementalPlacementSession(createPlacementState(engOpts), engOpts);
      state = session.getState();
    } else {
      const res = rerollAllCabinets(cabinets, {
        ...engOpts,
        reason: "reroll",
        actor: "warehouse-sim",
      });
      session = createIncrementalPlacementSession(res.state, engOpts);
      state = session.getState();
    }
    recomputeOverlay();
    notify();
    return getSnapshot();
  };

  const runShuffle = (opts = {}) => {
    if (presetRun && presetRun.running) {
      presetRun = { ...presetRun, running: false };
    }
    if (state.placementOrder.length === 0) return getSnapshot();
    const mode = opts.mode ?? config.shuffle.mode ?? "nudge";
    const cycles = Math.max(1, Math.min(3, Math.floor(opts.cycles ?? config.shuffle.cycles ?? 2)));
    const seed = opts.seed ?? `${config.seed}:shuffle:${state.history.length}`;

    const beforeMap = new Map();
    for (const id of state.placementOrder) {
      const p = state.placements[id];
      beforeMap.set(id, { x: p.worldPos.x, y: p.worldPos.y, accent: p.familyAccent });
    }

    const engOpts = toEngineOptions(config);
    const res = shuffleWarehouse(state, {
      ...engOpts,
      mode,
      cycles,
      seed,
      actor: "warehouse-sim",
    });
    session = createIncrementalPlacementSession(res.state, engOpts);
    state = session.getState();

    const trails = [];
    for (const id of state.placementOrder) {
      const prev = beforeMap.get(id);
      const next = state.placements[id];
      if (!prev || !next) continue;
      if (Math.hypot(next.worldPos.x - prev.x, next.worldPos.y - prev.y) > 1) {
        trails.push({
          id,
          from: { x: prev.x, y: prev.y },
          to: { x: next.worldPos.x, y: next.worldPos.y },
          accent: next.familyAccent,
        });
      }
    }
    lastShuffleTrails = trails;
    recomputeOverlay();
    notify();
    return getSnapshot();
  };

  const selectCabinet = (id) => {
    selectedId = id && state.placements[id] ? id : null;
    notify();
  };

  const hitTest = (worldX, worldY, hitRadiusWorld = 240) => {
    let best = null;
    let bestDist = hitRadiusWorld;
    for (const id of state.placementOrder) {
      const p = state.placements[id];
      const d = Math.hypot(p.worldPos.x - worldX, p.worldPos.y - worldY);
      if (d <= bestDist) {
        bestDist = d;
        best = p;
      }
    }
    return best;
  };

  const setCamera = (patch = {}) => {
    const nextX =
      patch.x !== undefined && patch.x !== null && patch.x !== "" ? Number(patch.x) : camera.x;
    const nextY =
      patch.y !== undefined && patch.y !== null && patch.y !== "" ? Number(patch.y) : camera.y;
    const nextZoomRaw =
      patch.zoom !== undefined && patch.zoom !== null && patch.zoom !== ""
        ? Number(patch.zoom)
        : camera.zoom;
    camera = {
      x: Number.isFinite(nextX) ? nextX : camera.x,
      y: Number.isFinite(nextY) ? nextY : camera.y,
      zoom: Number.isFinite(nextZoomRaw)
        ? Math.max(0.002, Math.min(1.5, nextZoomRaw))
        : camera.zoom,
    };
    notify();
  };

  const panBy = (dxScreen, dyScreen) => {
    if (!Number.isFinite(dxScreen) || !Number.isFinite(dyScreen)) return;
    if (!Number.isFinite(camera.zoom) || camera.zoom <= 0) return;
    const nextX = camera.x - dxScreen / camera.zoom;
    const nextY = camera.y - dyScreen / camera.zoom;
    if (!Number.isFinite(nextX) || !Number.isFinite(nextY)) return;
    camera = {
      ...camera,
      x: nextX,
      y: nextY,
    };
    notify();
  };

  const zoomAt = (factor, screenX, screenY, viewport) => {
    if (
      !Number.isFinite(factor) ||
      factor <= 0 ||
      !Number.isFinite(screenX) ||
      !Number.isFinite(screenY)
    ) {
      return;
    }
    const before = screenToWorld(screenX, screenY, camera, viewport);
    const nextZoom = Math.max(0.002, Math.min(1.5, camera.zoom * factor));
    const nextCam = { ...camera, zoom: nextZoom };
    const after = screenToWorld(screenX, screenY, nextCam, viewport);
    const nextX = nextCam.x + (before.x - after.x);
    const nextY = nextCam.y + (before.y - after.y);
    if (!Number.isFinite(nextX) || !Number.isFinite(nextY) || !Number.isFinite(nextZoom)) return;
    camera = {
      x: nextX,
      y: nextY,
      zoom: nextZoom,
    };
    notify();
  };

  const fitCamera = (viewportWidth, viewportHeight) => {
    const w = Math.max(100, viewportWidth || 900);
    const h = Math.max(100, viewportHeight || 600);
    let minX = -WAREHOUSE_W * 0.6;
    let maxX = WAREHOUSE_W * 1.6;
    let minY = -WAREHOUSE_H * 1.6;
    let maxY = WAREHOUSE_H * 0.6;

    const placements = placementsArray();
    for (let i = 0; i < placements.length; i++) {
      const { x, y } = placements[i].worldPos;
      if (x < minX) minX = x;
      if (x > maxX) maxX = x;
      if (y < minY) minY = y;
      if (y > maxY) maxY = y;
    }

    const globalCurve = overlay.edgeCurves?.global ?? [];
    for (let i = 0; i < globalCurve.length; i++) {
      const pt = globalCurve[i];
      if (pt.x < minX) minX = pt.x;
      if (pt.x > maxX) maxX = pt.x;
      if (pt.y < minY) minY = pt.y;
      if (pt.y > maxY) maxY = pt.y;
    }

    const spanX = Math.max(WAREHOUSE_W, (maxX - minX) * 1.24);
    const spanY = Math.max(WAREHOUSE_H, (maxY - minY) * 1.24);
    const zoom = Math.max(0.002, Math.min(1.5, Math.min(w / spanX, h / spanY)));
    camera = {
      x: (minX + maxX) / 2,
      y: (minY + maxY) / 2,
      zoom,
    };
    notify();
    return { ...camera };
  };

  const subscribe = (fn) => {
    listeners.add(fn);
    return () => listeners.delete(fn);
  };

  return {
    getSnapshot,
    setConfig,
    setLayer,
    step,
    startPreset,
    advancePresetBatch,
    cancelPreset,
    play,
    pause,
    togglePlay,
    reset,
    rerollAll,
    runShuffle,
    selectCabinet,
    hitTest,
    setCamera,
    panBy,
    zoomAt,
    fitCamera,
    subscribe,
  };
}

// ---------------------------------------------------------------------------
// Pure Canvas 2D Renderer (Node-safe with mock ctx)
// ---------------------------------------------------------------------------

function strokeSmoothCurve(ctx, pts) {
  if (!pts || pts.length < 2) return;
  ctx.beginPath();
  ctx.moveTo(pts[0].x, pts[0].y);
  for (let i = 1; i < pts.length - 1; i++) {
    const mx = (pts[i].x + pts[i + 1].x) / 2;
    const my = (pts[i].y + pts[i + 1].y) / 2;
    ctx.quadraticCurveTo(pts[i].x, pts[i].y, mx, my);
  }
  const last = pts[pts.length - 1];
  ctx.lineTo(last.x, last.y);
  ctx.stroke();
}

function drawDashedLine(ctx, x1, y1, x2, y2, dashLen = 6, gapLen = 4) {
  const dx = x2 - x1;
  const dy = y2 - y1;
  const dist = Math.hypot(dx, dy);
  if (dist < 1e-3) return;
  const ux = dx / dist;
  const uy = dy / dist;
  const stride = Math.max(2, dashLen + gapLen);
  ctx.beginPath();
  for (let pos = 0; pos < dist; pos += stride) {
    const end = Math.min(dist, pos + dashLen);
    ctx.moveTo(x1 + ux * pos, y1 + uy * pos);
    ctx.lineTo(x1 + ux * end, y1 + uy * end);
  }
  ctx.stroke();
}

function drawHatchedConflictDisc(ctx, cx, cy, radPx, fillStyle, hatchStyle, borderStyle, borderWidth) {
  ctx.save();
  ctx.fillStyle = fillStyle;
  ctx.beginPath();
  ctx.arc(cx, cy, radPx, 0, Math.PI * 2);
  ctx.fill();

  // Diagonal 45-degree hatch lines clipped analytically to the disc
  const step = Math.max(6, Math.min(14, radPx / 3));
  const r2 = radPx * radPx;
  ctx.strokeStyle = hatchStyle;
  ctx.lineWidth = 1.1;
  ctx.beginPath();
  for (let c = -radPx * 1.4; c <= radPx * 1.4; c += step) {
    // Line y = x + c intersected with x^2 + y^2 = r^2 -> 2x^2 + 2cx + (c^2 - r^2) = 0
    const disc = 2 * r2 - c * c;
    if (disc <= 0) continue;
    const halfSpan = Math.sqrt(disc) / 2;
    const xA = -c / 2 - halfSpan;
    const yA = xA + c;
    const xB = -c / 2 + halfSpan;
    const yB = xB + c;
    ctx.moveTo(cx + xA, cy + yA);
    ctx.lineTo(cx + xB, cy + yB);
  }
  ctx.stroke();

  ctx.strokeStyle = borderStyle;
  ctx.lineWidth = borderWidth;
  ctx.beginPath();
  ctx.arc(cx, cy, radPx, 0, Math.PI * 2);
  ctx.stroke();
  ctx.restore();
}

export function renderWarehouseMap(ctx, snapshot, viewport, options = {}) {
  const width = Math.max(1, viewport?.width ?? 800);
  const height = Math.max(1, viewport?.height ?? 600);
  const camera = snapshot?.camera ?? { x: 0, y: 0, zoom: 0.06 };
  const layers = snapshot?.config?.layers ?? DEFAULT_SIM_CONFIG.layers;
  const placements = snapshot?.placements ?? [];
  const overlay = snapshot?.overlay ?? { clusters: [], epicenters: { clusters: [] }, edgeCurves: { global: [] } };
  const trails = snapshot?.lastShuffleTrails ?? [];

  // 1. Background fill
  ctx.save();
  ctx.fillStyle = "#041b13";
  ctx.fillRect(0, 0, width, height);

  const tl = screenToWorld(0, 0, camera, { width, height });
  const br = screenToWorld(width, height, camera, { width, height });
  const minGx = Math.max(0, Math.floor(Math.min(tl.x, br.x) / WAREHOUSE_W) - 1);
  const maxGx = Math.max(minGx + 1, Math.ceil(Math.max(tl.x, br.x) / WAREHOUSE_W) + 1);
  const minGy = Math.max(0, Math.floor(-Math.max(tl.y, br.y) / WAREHOUSE_H) - 1);
  const maxGy = Math.max(minGy + 1, Math.ceil(-Math.min(tl.y, br.y) / WAREHOUSE_H) + 1);

  // 2. Warehouse Block Grid
  if (layers.blockGrid) {
    const stride = Math.max(1, Math.ceil((maxGx - minGx) / 40), Math.ceil((maxGy - minGy) / 40));
    ctx.strokeStyle = "#143d29";
    ctx.lineWidth = 1;
    ctx.beginPath();
    for (let gx = minGx - (minGx % stride); gx <= maxGx; gx += stride) {
      const wx = gx * WAREHOUSE_W - WAREHOUSE_W / 2;
      const s = worldToScreen(wx, 0, camera, { width, height });
      ctx.moveTo(s.x, 0);
      ctx.lineTo(s.x, height);
    }
    for (let gy = minGy - (minGy % stride); gy <= maxGy; gy += stride) {
      const wy = -gy * WAREHOUSE_H + WAREHOUSE_H / 2;
      const s = worldToScreen(0, wy, camera, { width, height });
      ctx.moveTo(0, s.y);
      ctx.lineTo(width, s.y);
    }
    ctx.stroke();

    // Service voids shading when zoomed in enough
    if (stride === 1 && camera.zoom >= 0.015) {
      ctx.fillStyle = "rgba(8, 22, 16, 0.72)";
      for (let gx = minGx; gx <= maxGx; gx++) {
        for (let gy = minGy; gy <= maxGy; gy++) {
          if (!isServiceVoid(gx, gy)) continue;
          const p0 = worldToScreen(gx * WAREHOUSE_W - WAREHOUSE_W / 2, -gy * WAREHOUSE_H - WAREHOUSE_H / 2, camera, { width, height });
          const wPx = WAREHOUSE_W * camera.zoom;
          const hPx = WAREHOUSE_H * camera.zoom;
          ctx.fillRect(p0.x, p0.y, wPx, hPx);
        }
      }
    }

    // Bright East & North origin axes
    const originScreen = worldToScreen(0, 0, camera, { width, height });
    ctx.strokeStyle = "#2b7550";
    ctx.lineWidth = 1.5;
    ctx.beginPath();
    ctx.moveTo(originScreen.x, originScreen.y);
    ctx.lineTo(width, originScreen.y);
    ctx.moveTo(originScreen.x, originScreen.y);
    ctx.lineTo(originScreen.x, 0);
    ctx.stroke();

    // Origin (0,0) diamond marker
    ctx.fillStyle = "#6dffad";
    ctx.beginPath();
    ctx.moveTo(originScreen.x, originScreen.y - 7);
    ctx.lineTo(originScreen.x + 7, originScreen.y);
    ctx.lineTo(originScreen.x, originScreen.y + 7);
    ctx.lineTo(originScreen.x - 7, originScreen.y);
    ctx.closePath();
    ctx.fill();
  }

  // 3. Deterministic Boxes & Shelves in occupied stations
  if (layers.boxesShelves && snapshot?.state?.stationOccupancy) {
    const occEntries = Object.entries(snapshot.state.stationOccupancy);
    ctx.fillStyle = "#1c4734";
    ctx.strokeStyle = "#2c664a";
    ctx.lineWidth = 1;
    for (let i = 0; i < occEntries.length; i++) {
      const [stKey, cabIds] = occEntries[i];
      const [sx, sy] = stKey.split(",").map(Number);
      if (sx < minGx - 1 || sx > maxGx + 1 || sy < minGy - 1 || sy > maxGy + 1) continue;
      const occupiedIndices = cabIds
        .map((id) => snapshot.state.placements[id]?.slot?.slotIndex)
        .filter((v) => Number.isInteger(v));
      const props = generateSparseBlockProps({ x: sx, y: sy }, occupiedIndices);
      for (let j = 0; j < props.length; j++) {
        const pr = props[j];
        const wx = sx * WAREHOUSE_W + pr.dx;
        const wy = -sy * WAREHOUSE_H + pr.dy;
        const s = worldToScreen(wx, wy, camera, { width, height });
        const pw = Math.max(2, pr.w * camera.zoom);
        const ph = Math.max(2, pr.h * camera.zoom);
        ctx.fillRect(s.x - pw / 2, s.y - ph / 2, pw, ph);
      }
    }
  }

  // 4. Split Cluster Bounds
  if (layers.splitClusters && overlay.clusters?.length > 0) {
    for (let i = 0; i < overlay.clusters.length; i++) {
      const c = overlay.clusters[i];
      const sc = worldToScreen(c.worldCenter.x, c.worldCenter.y, camera, { width, height });
      const radPx = Math.max(12, c.worldRadius * camera.zoom);

      ctx.save();
      ctx.globalAlpha = c.isSplit ? 0.14 : 0.08;
      ctx.fillStyle = c.accent;
      ctx.beginPath();
      ctx.arc(sc.x, sc.y, radPx, 0, Math.PI * 2);
      ctx.fill();

      ctx.globalAlpha = c.isSplit ? 0.72 : 0.35;
      ctx.strokeStyle = c.accent;
      ctx.lineWidth = c.isSplit ? 1.8 : 1.1;
      if (typeof ctx.setLineDash === "function") {
        ctx.setLineDash(c.isSplit ? [6, 4] : [3, 5]);
      }
      ctx.beginPath();
      ctx.arc(sc.x, sc.y, radPx, 0, Math.PI * 2);
      ctx.stroke();
      ctx.restore();
    }
  }

  // 5. Dynamic Edge Curves
  if (layers.edgeCurves && overlay.edgeCurves) {
    const drawCurve = (curve, color, lineWidth, dash) => {
      if (!curve || curve.length < 2) return;
      const pts = curve.map((pt) => worldToScreen(pt.x, pt.y, camera, { width, height }));
      ctx.save();
      ctx.strokeStyle = color;
      ctx.lineWidth = lineWidth;
      if (typeof ctx.setLineDash === "function") ctx.setLineDash(dash);
      strokeSmoothCurve(ctx, pts);
      ctx.restore();
    };

    if (overlay.edgeCurves.byOrigin?.repo) {
      drawCurve(overlay.edgeCurves.byOrigin.repo, "rgba(245, 176, 65, 0.55)", 1.5, [4, 4]);
    }
    if (overlay.edgeCurves.byOrigin?.web) {
      drawCurve(overlay.edgeCurves.byOrigin.web, "rgba(45, 212, 191, 0.6)", 1.5, [3, 3]);
    }
    if (overlay.edgeCurves.byVmFamily) {
      for (const [vm, curve] of Object.entries(overlay.edgeCurves.byVmFamily)) {
        drawCurve(curve, getFamilyAccentColor({ kind: "cartridge", vmFamily: vm, origin: "repo" }), 1.2, [2, 5]);
      }
    }
    if (overlay.edgeCurves.global) {
      drawCurve(overlay.edgeCurves.global, "#6dffad", 2.2, [8, 5]);
    }
  }

  // 5b. Contested Zones (Rival Cluster Overlaps & Mixed-Group Stations)
  if (layers.contestedZones && overlay.contestedZones?.length > 0) {
    const zones = overlay.contestedZones;
    for (let i = 0; i < zones.length; i++) {
      const z = zones[i];
      const sc = worldToScreen(z.worldX, z.worldY, camera, { width, height });
      const isOverlap = z.kind === "cluster-overlap";
      const radPx = Math.max(isOverlap ? 16 : 10, (z.worldRadius || 600) * camera.zoom);
      const t = Math.max(0.15, Math.min(1, Number(z.intensity) || 0.5));

      const onScreen =
        sc.x + radPx >= -24 &&
        sc.x - radPx <= width + 24 &&
        sc.y + radPx >= -24 &&
        sc.y - radPx <= height + 24;

      if (onScreen) {
        const fillStyle = isOverlap
          ? `rgba(239, 68, 68, ${(0.08 + 0.16 * t).toFixed(3)})`
          : `rgba(245, 158, 11, ${(0.1 + 0.18 * t).toFixed(3)})`;
        const hatchStyle = isOverlap
          ? `rgba(249, 115, 22, ${(0.28 + 0.36 * t).toFixed(3)})`
          : `rgba(251, 191, 36, ${(0.3 + 0.38 * t).toFixed(3)})`;
        const borderStyle = isOverlap
          ? `rgba(239, 68, 68, ${(0.45 + 0.42 * t).toFixed(3)})`
          : `rgba(245, 158, 11, ${(0.5 + 0.4 * t).toFixed(3)})`;
        drawHatchedConflictDisc(ctx, sc.x, sc.y, radPx, fillStyle, hatchStyle, borderStyle, isOverlap ? 1.5 : 1.3);
      }

      // Dashed tension chord connecting rival cluster epicenters
      if (isOverlap && Array.isArray(z.rivals) && z.rivals.length >= 2) {
        const a = worldToScreen(z.rivals[0].worldX, z.rivals[0].worldY, camera, { width, height });
        const b = worldToScreen(z.rivals[1].worldX, z.rivals[1].worldY, camera, { width, height });
        ctx.save();
        ctx.strokeStyle = `rgba(248, 113, 113, ${(0.42 + 0.46 * t).toFixed(3)})`;
        ctx.lineWidth = 1.5;
        drawDashedLine(ctx, a.x, a.y, b.x, b.y, 6, 4);

        if (onScreen) {
          ctx.fillStyle = "#f97316";
          ctx.beginPath();
          ctx.moveTo(sc.x, sc.y - 4);
          ctx.lineTo(sc.x + 4, sc.y);
          ctx.lineTo(sc.x, sc.y + 4);
          ctx.lineTo(sc.x - 4, sc.y);
          ctx.closePath();
          ctx.fill();
        }
        ctx.restore();
      }
    }
  }

  // 6. Shuffle Trails
  if (trails.length > 0) {
    ctx.save();
    ctx.globalAlpha = 0.55;
    ctx.lineWidth = 1.4;
    for (let i = 0; i < trails.length; i++) {
      const tr = trails[i];
      const a = worldToScreen(tr.from.x, tr.from.y, camera, { width, height });
      const b = worldToScreen(tr.to.x, tr.to.y, camera, { width, height });
      ctx.strokeStyle = tr.accent || "#ffca55";
      ctx.beginPath();
      ctx.moveTo(a.x, a.y);
      ctx.lineTo(b.x, b.y);
      ctx.stroke();
    }
    ctx.restore();
  }

  // 7. Cabinets (4-Quadrant Kind × Party Shapes & Colors)
  const colorMode = snapshot?.config?.colorMode === "vm-family" ? "vm-family" : "quadrant";
  const dotRadius = Math.max(3.2, Math.min(10, 88 * camera.zoom));

  const drawDiamond = (cx, cy, r) => {
    ctx.beginPath();
    ctx.moveTo(cx, cy - r);
    ctx.lineTo(cx + r, cy);
    ctx.lineTo(cx, cy + r);
    ctx.lineTo(cx - r, cy);
    ctx.closePath();
  };

  for (let i = 0; i < placements.length; i++) {
    const p = placements[i];
    const s = worldToScreen(p.worldPos.x, p.worldPos.y, camera, { width, height });
    if (s.x < -20 || s.x > width + 20 || s.y < -20 || s.y > height + 20) continue;

    const quadKey = getCabinetQuadrant(p);
    const quad = QUADRANT_PALETTE[quadKey];
    const fill = colorMode === "quadrant" ? quad.fill : (p.familyAccent || getFamilyAccentColor(p));

    if (p.kind === "cartridge") {
      if (p.origin === "web") {
        // 3rd-Party Cartridge (Web/Vendored): Framed Diamond
        const dr = dotRadius * 1.18;
        ctx.fillStyle = fill;
        ctx.strokeStyle = quad.stroke;
        ctx.lineWidth = 1.2;
        drawDiamond(s.x, s.y, dr);
        ctx.fill();
        ctx.stroke();

        if (layers.originRing) {
          ctx.strokeStyle = quad.ring || "#f3e8ff";
          ctx.lineWidth = 1.5;
          drawDiamond(s.x, s.y, dr + 2.4);
          ctx.stroke();
        }
      } else {
        // 1st-Party Cartridge (Repo): Solid Square
        const half = dotRadius * 0.92;
        const size = half * 2;
        ctx.fillStyle = fill;
        ctx.fillRect(s.x - half, s.y - half, size, size);
        ctx.strokeStyle = quad.stroke;
        ctx.lineWidth = 1.1;
        ctx.strokeRect(s.x - half, s.y - half, size, size);
      }
    } else {
      // Roc / Custom-WASM: Circle (Solid for 1st-party Repo, Ringed for 3rd-party Web)
      ctx.fillStyle = fill;
      ctx.strokeStyle = quad.stroke;
      ctx.lineWidth = 1.1;
      ctx.beginPath();
      ctx.arc(s.x, s.y, dotRadius, 0, Math.PI * 2);
      ctx.fill();
      ctx.stroke();

      if (layers.originRing) {
        if (p.origin === "web") {
          ctx.strokeStyle = quad.ring || "#ffe4e6";
          ctx.lineWidth = 1.6;
          ctx.beginPath();
          ctx.arc(s.x, s.y, dotRadius + 2.4, 0, Math.PI * 2);
          ctx.stroke();
        }
        if (p.isVmHost) {
          ctx.fillStyle = "#ffffff";
          ctx.beginPath();
          ctx.arc(s.x, s.y, Math.max(1.5, dotRadius * 0.38), 0, Math.PI * 2);
          ctx.fill();
        }
      }
    }

    if (p.id === snapshot.selectedId) {
      ctx.strokeStyle = "#ffca55";
      ctx.lineWidth = 2.4;
      ctx.beginPath();
      ctx.arc(s.x, s.y, dotRadius + 5.5, 0, Math.PI * 2);
      ctx.stroke();
    }
  }

  // 8. Epicenter Dots (Flock Centers & Split Groups)
  if (layers.epicenters && overlay.epicenters) {
    const drawEpicenter = (epi, size) => {
      if (!epi) return;
      const s = worldToScreen(epi.x, epi.y, camera, { width, height });
      ctx.save();
      ctx.fillStyle = epi.accent || "#6dffad";
      ctx.strokeStyle = "#041b13";
      ctx.lineWidth = 2;
      ctx.beginPath();
      ctx.arc(s.x, s.y, size, 0, Math.PI * 2);
      ctx.fill();
      ctx.stroke();

      ctx.strokeStyle = "#ffffff";
      ctx.lineWidth = 1.2;
      ctx.beginPath();
      ctx.moveTo(s.x - size - 3, s.y);
      ctx.lineTo(s.x + size + 3, s.y);
      ctx.moveTo(s.x, s.y - size - 3);
      ctx.lineTo(s.x, s.y + size + 3);
      ctx.stroke();
      ctx.restore();
    };

    drawEpicenter(overlay.epicenters.global, 6);
    for (let i = 0; i < (overlay.epicenters.clusters?.length ?? 0); i++) {
      drawEpicenter(overlay.epicenters.clusters[i], 4.5);
    }
  }

  // 9. Labels & On-Canvas Legend
  if (layers.labels) {
    ctx.save();
    ctx.font = "12px ui-monospace, SFMono-Regular, Menlo, Consolas, monospace";
    ctx.fillStyle = "#a9f5cb";

    // Compass & Origin label
    const originS = worldToScreen(0, 0, camera, { width, height });
    ctx.fillText("(0,0)", originS.x + 10, originS.y + 4);
    ctx.fillText("N ↑  E →", 14, 24);

    // Cluster labels
    const clusterEpis = overlay.epicenters?.clusters ?? [];
    for (let i = 0; i < clusterEpis.length; i++) {
      const ep = clusterEpis[i];
      const s = worldToScreen(ep.x, ep.y, camera, { width, height });
      if (s.x < 0 || s.x > width || s.y < 0 || s.y > height) continue;
      ctx.fillStyle = ep.accent || "#edf4f7";
      ctx.fillText(`${ep.label} (${ep.count})`, s.x + 8, s.y - 6);
    }

    // 4-Quadrant Swatch & Contested Zone Legend bottom-left
    const legW = 296;
    const legH = 148;
    const legX = 12;
    const legY = height - legH - 12;
    ctx.fillStyle = "rgba(11, 17, 23, 0.88)";
    ctx.fillRect(legX, legY, legW, legH);
    ctx.strokeStyle = "#2a3a4d";
    ctx.lineWidth = 1;
    ctx.strokeRect(legX, legY, legW, legH);

    const sx = legX + 18;
    const rowY = [legY + 18, legY + 37, legY + 56, legY + 75, legY + 95];

    // 1. 1st-Party Roc (Repo) — Solid Gold Circle
    ctx.fillStyle = QUADRANT_PALETTE.repoRoc.fill;
    ctx.strokeStyle = QUADRANT_PALETTE.repoRoc.stroke;
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.arc(sx, rowY[0] - 4, 5, 0, Math.PI * 2);
    ctx.fill();
    ctx.stroke();
    ctx.fillStyle = "#edf4f7";
    ctx.fillText("1st-Party Roc (Repo) · Circle", sx + 14, rowY[0]);

    // 2. 3rd-Party Roc (Web) — Ringed Coral Circle
    ctx.fillStyle = QUADRANT_PALETTE.webRoc.fill;
    ctx.beginPath();
    ctx.arc(sx, rowY[1] - 4, 4.5, 0, Math.PI * 2);
    ctx.fill();
    ctx.strokeStyle = QUADRANT_PALETTE.webRoc.ring;
    ctx.lineWidth = 1.4;
    ctx.beginPath();
    ctx.arc(sx, rowY[1] - 4, 7, 0, Math.PI * 2);
    ctx.stroke();
    ctx.fillStyle = "#edf4f7";
    ctx.fillText("3rd-Party Roc (Web) · Ringed", sx + 14, rowY[1]);

    // 3. 1st-Party Cartridge (Repo) — Solid Cyan Square
    ctx.fillStyle = QUADRANT_PALETTE.repoCartridge.fill;
    ctx.fillRect(sx - 4.5, rowY[2] - 8.5, 9, 9);
    ctx.strokeStyle = QUADRANT_PALETTE.repoCartridge.stroke;
    ctx.lineWidth = 1;
    ctx.strokeRect(sx - 4.5, rowY[2] - 8.5, 9, 9);
    ctx.fillStyle = "#edf4f7";
    ctx.fillText("1st-Party Cart (Repo) · Square", sx + 14, rowY[2]);

    // 4. 3rd-Party Cartridge (Web) — Framed Violet Diamond
    ctx.fillStyle = QUADRANT_PALETTE.webCartridge.fill;
    drawDiamond(sx, rowY[3] - 4, 5.2);
    ctx.fill();
    ctx.strokeStyle = QUADRANT_PALETTE.webCartridge.ring;
    ctx.lineWidth = 1.3;
    drawDiamond(sx, rowY[3] - 4, 7.6);
    ctx.stroke();
    ctx.fillStyle = "#edf4f7";
    ctx.fillText("3rd-Party Cart (Web) · Diamond", sx + 14, rowY[3]);

    // 5. Contested Zones — Hatched Amber-Red Disc
    drawHatchedConflictDisc(
      ctx,
      sx,
      rowY[4] - 4,
      6.2,
      "rgba(239, 68, 68, 0.24)",
      "rgba(249, 115, 22, 0.72)",
      "rgba(239, 68, 68, 0.85)",
      1.2,
    );
    ctx.fillStyle = "#fdba74";
    ctx.fillText(
      `Contested Zones (${overlay.contestedZones?.length ?? 0}) · Hatched`,
      sx + 14,
      rowY[4],
    );

    // Edge curves + Epicenter + Status line
    ctx.fillStyle = "#6dffad";
    ctx.fillText("Pip: VM Host · Dashed: Edge · +: Epi", legX + 10, legY + 118);
    ctx.fillStyle = "#9eb3c4";
    ctx.fillText(
      `Tick ${snapshot?.tick ?? 0} · ${placements.length} cabs · ${colorMode === "quadrant" ? "4-Quadrant" : "VM Accent"}`,
      legX + 10,
      legY + 136,
    );
    ctx.restore();
  }

  // 10. Subtle vector scanlines
  if (options.scanlines !== false) {
    ctx.fillStyle = "rgba(0, 0, 0, 0.08)";
    for (let y = 0; y < height; y += 6) {
      ctx.fillRect(0, y, width, 1);
    }
  }

  ctx.restore();
}

// ---------------------------------------------------------------------------
// DOM Bootstrap (Strictly Browser-Guarded)
// ---------------------------------------------------------------------------

export function mountWarehouseSim(doc = document) {
  const canvas = doc.getElementById("sim-canvas");
  if (!canvas) return null;
  const ctx = canvas.getContext("2d");
  const controller = createSimController();

  let viewport = { width: 900, height: 600 };
  let drag = null;
  let rafId = null;
  let lastFrameMs = 0;
  let accumulator = 0;

  const resizeCanvas = () => {
    const rect = canvas.getBoundingClientRect();
    const dpr = typeof window !== "undefined" ? window.devicePixelRatio || 1 : 1;
    viewport = { width: Math.max(200, Math.round(rect.width)), height: Math.max(200, Math.round(rect.height)) };
    canvas.width = Math.round(viewport.width * dpr);
    canvas.height = Math.round(viewport.height * dpr);
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    renderWarehouseMap(ctx, controller.getSnapshot(), viewport);
  };

  const escapeHtml = (s) =>
    String(s ?? "")
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;")
      .replace(/'/g, "&#39;");

  const renderHudAndInspector = (snap) => {
    const setText = (id, text) => {
      const el = doc.getElementById(id);
      if (el) el.textContent = text;
    };
    setText("stat-count", String(snap.stats.total));
    setText("stat-clusters", String(snap.stats.clusterCount));
    setText("stat-splits", String(snap.stats.splitFamilyCount));
    setText("stat-contested", String(snap.stats.contestedZoneCount ?? 0));
    setText("stat-origin", `${snap.stats.byOrigin.repo} / ${snap.stats.byOrigin.web}`);
    setText("stat-zoom", `${Math.round(snap.camera.zoom * 1000) / 10}%`);

    const pr = snap.presetRun;
    if (pr) {
      const stateLabel = pr.running ? "running" : pr.completed ? "done" : "paused";
      setText(
        "preset-status",
        `${pr.label}: ${snap.stats.total.toLocaleString()} / ${pr.targetCount.toLocaleString()} (${stateLabel})`,
      );
    } else {
      setText("preset-status", "");
    }
    for (const key of Object.keys(SCALE_PRESETS)) {
      const btn = doc.getElementById(`btn-preset-${key}`);
      if (!btn) continue;
      const isActive = Boolean(pr && pr.key === key && (pr.running || pr.completed));
      btn.classList?.toggle("preset-active", isActive);
      btn.setAttribute?.("aria-pressed", String(isActive));
    }

    const inspector = doc.getElementById("inspector-body");
    if (inspector) {
      const sel = snap.selectedPlacement;
      if (!sel) {
        inspector.innerHTML =
          '<p class="muted-note">Click any cabinet on the map to inspect placement telemetry and forces.</p>';
      } else {
        const f = sel.telemetry?.forces ?? {};
        const histCount = snap.history.filter((h) => h.id === sel.id).length;
        inspector.innerHTML = `
          <dl>
            <dt>ID</dt><dd>${escapeHtml(sel.id)}</dd>
            <dt>Title</dt><dd>${escapeHtml(sel.title)}</dd>
            <dt>Kind / Origin</dt><dd>${escapeHtml(sel.kind)} · ${escapeHtml(sel.origin)}${sel.isVmHost ? " (VM Host)" : ""}</dd>
            <dt>VM Family</dt><dd>${escapeHtml(sel.vmFamily ?? "none")} <span class="vm-swatch" style="background:${escapeHtml(sel.familyAccent)}"></span></dd>
            <dt>Slot</dt><dd>(${sel.slot.x}, ${sel.slot.y}) #${sel.slot.slotIndex}</dd>
            <dt>World Pos</dt><dd>(${Math.round(sel.worldPos.x)}, ${Math.round(sel.worldPos.y)})</dd>
            <dt>Mode</dt><dd>${escapeHtml(sel.telemetry?.mode ?? "auto")}</dd>
            <dt>Cluster</dt><dd>${escapeHtml(sel.telemetry?.clusterId ?? "n/a")}</dd>
            <dt>Seed</dt><dd>${escapeHtml(sel.seed)}</dd>
            <dt>Forces</dt><dd>edge=${f.edgeForce ?? 0}, clump=${f.clumpForce ?? 0}, sameVM=${f.sameVmAttraction ?? 0}, otherVM=${f.otherVmRepulsion ?? 0}, web=${f.webOrbitForce ?? 0}</dd>
            <dt>History</dt><dd>${histCount} entries</dd>
          </dl>
        `;
      }
    }
  };

  controller.subscribe((snap) => {
    renderHudAndInspector(snap);
    renderWarehouseMap(ctx, snap, viewport);
  });

  // Render VM family pills
  const pillsContainer = doc.getElementById("vm-family-pills");
  const syncVmPills = () => {
    if (!pillsContainer) return;
    const activeSet = new Set(controller.getSnapshot().config.activeVmFamilies);
    pillsContainer.innerHTML = "";
    for (const vm of VM_FAMILIES) {
      const label = doc.createElement("label");
      label.className = "vm-pill";
      const cb = doc.createElement("input");
      cb.type = "checkbox";
      cb.checked = activeSet.has(vm);
      cb.addEventListener("change", () => {
        const next = new Set(controller.getSnapshot().config.activeVmFamilies);
        if (cb.checked) next.add(vm);
        else next.delete(vm);
        if (next.size === 0) next.add(vm);
        controller.setConfig({ activeVmFamilies: [...next] });
        const countInput = doc.getElementById("inp-vm-family-count");
        const countOut = doc.getElementById("out-vm-family-count");
        if (countInput) countInput.value = String(next.size);
        if (countOut) countOut.textContent = String(next.size);
      });
      const swatch = doc.createElement("span");
      swatch.className = "vm-swatch";
      swatch.style.background = getFamilyAccentColor({ kind: "cartridge", vmFamily: vm, origin: "repo" });
      label.append(cb, swatch, doc.createTextNode(vm));
      pillsContainer.append(label);
    }
  };
  syncVmPills();

  const onClick = (id, fn) => {
    const el = doc.getElementById(id);
    if (el) el.addEventListener("click", fn);
  };

  onClick("btn-play", () => controller.play());
  onClick("btn-pause", () => controller.pause());
  onClick("btn-step-1", () => {
    controller.step(1);
    if (controller.getSnapshot().config.autoFit) controller.fitCamera(viewport.width, viewport.height);
  });
  onClick("btn-step-10", () => {
    controller.step(10);
    if (controller.getSnapshot().config.autoFit) controller.fitCamera(viewport.width, viewport.height);
  });
  onClick("btn-step-50", () => {
    controller.step(50);
    if (controller.getSnapshot().config.autoFit) controller.fitCamera(viewport.width, viewport.height);
  });
  onClick("btn-reset", () => {
    controller.reset();
    controller.fitCamera(viewport.width, viewport.height);
  });
  onClick("btn-reroll", () => {
    controller.rerollAll();
    if (controller.getSnapshot().config.autoFit) controller.fitCamera(viewport.width, viewport.height);
  });
  for (const key of Object.keys(SCALE_PRESETS)) {
    onClick(`btn-preset-${key}`, () => {
      controller.startPreset(key);
      if (controller.getSnapshot().config.autoFit) controller.fitCamera(viewport.width, viewport.height);
    });
  }
  onClick("btn-rand-seed", () => {
    const nextSeed = `warehouse-sim-${Math.floor(Math.random() * 99999)}`;
    const inp = doc.getElementById("inp-seed");
    if (inp) inp.value = nextSeed;
    controller.setConfig({ seed: nextSeed });
  });
  onClick("btn-zoom-in", () => controller.zoomAt(1.3, viewport.width / 2, viewport.height / 2, viewport));
  onClick("btn-zoom-out", () => controller.zoomAt(1 / 1.3, viewport.width / 2, viewport.height / 2, viewport));
  onClick("btn-fit", () => controller.fitCamera(viewport.width, viewport.height));
  onClick("btn-origin", () => controller.setCamera({ x: 0, y: 0, zoom: 0.08 }));
  onClick("btn-shuffle", () => {
    const mode = doc.getElementById("sel-shuffle-mode")?.value || "nudge";
    const cycles = Number(doc.getElementById("inp-shuffle-cycles")?.value || 2);
    const snap = controller.runShuffle({ mode, cycles });
    const status = doc.getElementById("shuffle-status");
    if (status) {
      status.textContent = `${mode} ×${cycles}: ${snap.lastShuffleTrails.length} moved`;
    }
  });

  // Bind sliders & toggles
  const bindRange = (id, outId, format, apply) => {
    const el = doc.getElementById(id);
    const out = doc.getElementById(outId);
    if (!el) return;
    el.addEventListener("input", () => {
      const val = Number(el.value);
      if (out) out.textContent = format(val);
      apply(val);
    });
  };

  bindRange("inp-speed", "out-speed", (v) => `${v}/s`, (v) => controller.setConfig({ speed: v }));
  bindRange("ratio-repo-roc", "out-ratio-repo-roc", String, (v) => controller.setConfig({ ratios: { repoRoc: v } }));
  bindRange("ratio-repo-wasm", "out-ratio-repo-wasm", String, (v) => controller.setConfig({ ratios: { repoCustomWasm: v } }));
  bindRange("ratio-repo-cart", "out-ratio-repo-cart", String, (v) => controller.setConfig({ ratios: { repoCartridge: v } }));
  bindRange("ratio-web-roc", "out-ratio-web-roc", String, (v) => controller.setConfig({ ratios: { webRoc: v } }));
  bindRange("ratio-web-wasm", "out-ratio-web-wasm", String, (v) => controller.setConfig({ ratios: { webCustomWasm: v } }));
  bindRange("ratio-web-cart", "out-ratio-web-cart", String, (v) => controller.setConfig({ ratios: { webCartridge: v } }));
  bindRange("ratio-vm-host", "out-ratio-vm-host", (v) => `${v}%`, (v) => controller.setConfig({ ratios: { vmHostProb: v / 100 } }));
  bindRange("inp-vm-family-count", "out-vm-family-count", String, (v) => {
    controller.setConfig({ activeVmFamilies: VM_FAMILIES.slice(0, Math.max(1, Math.min(25, v))) });
    syncVmPills();
  });

  bindRange("weight-clump", "out-weight-clump", (v) => v.toFixed(2), (v) => controller.setConfig({ grouping: { clumpPreference: v } }));
  bindRange("weight-sparsity", "out-weight-sparsity", (v) => v.toFixed(2), (v) => controller.setConfig({ grouping: { sparsityRamp: v } }));
  bindRange("weight-outlier", "out-weight-outlier", (v) => v.toFixed(2), (v) => controller.setConfig({ grouping: { outlierProbability: v } }));
  bindRange("weight-edge-balance", "out-weight-edge-balance", (v) => v.toFixed(2), (v) => controller.setConfig({ grouping: { edgeGrowthBalance: v } }));

  bindRange("force-vm-push", "out-force-vm-push", (v) => v.toFixed(1), (v) => controller.setConfig({ forces: { vmPushOut: v } }));
  bindRange("force-same-vm", "out-force-same-vm", (v) => v.toFixed(1), (v) => controller.setConfig({ forces: { sameVmAttraction: v } }));
  bindRange("force-other-vm", "out-force-other-vm", (v) => v.toFixed(1), (v) => controller.setConfig({ forces: { otherVmRepulsion: v } }));
  bindRange("force-roc-mag", "out-force-roc-mag", (v) => v.toFixed(2), (v) => controller.setConfig({ forces: { rocMagnetism: v } }));
  bindRange("force-web-edge", "out-force-web-edge", (v) => v.toFixed(2), (v) => controller.setConfig({ forces: { webMajorityEdgeRepulsion: v } }));
  bindRange("inp-split-threshold", "out-split-threshold", (v) => v.toFixed(2), (v) => controller.setConfig({ splitThreshold: v }));
  bindRange("inp-shuffle-cycles", "out-shuffle-cycles", String, (v) => controller.setConfig({ shuffle: { cycles: v } }));

  const seedInput = doc.getElementById("inp-seed");
  if (seedInput) {
    seedInput.addEventListener("change", () => controller.setConfig({ seed: seedInput.value.trim() || "warehouse-sim-1" }));
  }

  const autoFitInput = doc.getElementById("chk-autofit");
  if (autoFitInput) {
    autoFitInput.addEventListener("change", () => controller.setConfig({ autoFit: autoFitInput.checked }));
  }

  const colorModeSelect = doc.getElementById("sel-color-mode");
  if (colorModeSelect) {
    colorModeSelect.addEventListener("change", () => {
      controller.setConfig({ colorMode: colorModeSelect.value });
    });
  }

  const layerBindings = [
    ["layer-edge-curves", "edgeCurves"],
    ["layer-epicenters", "epicenters"],
    ["layer-split-clusters", "splitClusters"],
    ["layer-contested-zones", "contestedZones"],
    ["layer-block-grid", "blockGrid"],
    ["layer-boxes-shelves", "boxesShelves"],
    ["layer-origin-ring", "originRing"],
    ["layer-labels", "labels"],
  ];
  for (const [elId, key] of layerBindings) {
    const el = doc.getElementById(elId);
    if (el) el.addEventListener("change", () => controller.setLayer(key, el.checked));
  }

  // Pointer pan/zoom/select on canvas
  canvas.addEventListener("pointerdown", (e) => {
    if (drag || e.button !== 0) return;
    drag = { id: e.pointerId, x: e.clientX, y: e.clientY, moved: false };
    try {
      canvas.setPointerCapture?.(e.pointerId);
    } catch {
      // The pointer may have expired. Without capture, only track it inside the canvas.
    }
  });

  const cancelDrag = (e) => {
    if (drag?.id === e.pointerId) drag = null;
  };
  canvas.addEventListener("pointercancel", cancelDrag);
  canvas.addEventListener("lostpointercapture", cancelDrag);
  canvas.addEventListener("pointerleave", (e) => {
    if (!canvas.hasPointerCapture?.(e.pointerId)) cancelDrag(e);
  });

  canvas.addEventListener("pointermove", (e) => {
    if (drag && drag.id !== e.pointerId) return;
    const rect = canvas.getBoundingClientRect();
    const sx = e.clientX - rect.left;
    const sy = e.clientY - rect.top;
    const snap = controller.getSnapshot();
    const world = screenToWorld(sx, sy, snap.camera, viewport);
    const grid = worldToGrid(world.x, world.y);
    const coordsEl = doc.getElementById("cursor-coords");
    if (coordsEl) {
      coordsEl.textContent = `Grid (${grid.gx.toFixed(1)}, ${grid.gy.toFixed(1)}) · World (${Math.round(world.x)}, ${Math.round(world.y)})`;
    }
    if (drag) {
      const dx = e.clientX - drag.x;
      const dy = e.clientY - drag.y;
      // Keep the press origin until the gesture crosses the tap tolerance.
      if (!drag.moved && Math.hypot(dx, dy) <= 2) return;
      drag.moved = true;
      drag.x = e.clientX;
      drag.y = e.clientY;
      controller.panBy(dx, dy);
    }
  });

  canvas.addEventListener("pointerup", (e) => {
    if (!drag || drag.id !== e.pointerId) return;
    const tap = !drag.moved && Math.hypot(e.clientX - drag.x, e.clientY - drag.y) <= 2;
    drag = null;
    if (tap) {
      const rect = canvas.getBoundingClientRect();
      const sx = e.clientX - rect.left;
      const sy = e.clientY - rect.top;
      const snap = controller.getSnapshot();
      const world = screenToWorld(sx, sy, snap.camera, viewport);
      const hitRadius = Math.max(180, 14 / snap.camera.zoom);
      const hit = controller.hitTest(world.x, world.y, hitRadius);
      controller.selectCabinet(hit ? hit.id : null);
    }
  });

  canvas.addEventListener(
    "wheel",
    (e) => {
      e.preventDefault();
      const rect = canvas.getBoundingClientRect();
      const factor = e.deltaY < 0 ? 1.15 : 1 / 1.15;
      controller.zoomAt(factor, e.clientX - rect.left, e.clientY - rect.top, viewport);
    },
    { passive: false },
  );

  // Keyboard shortcuts
  doc.addEventListener("keydown", (e) => {
    if (e.target && (e.target.tagName === "INPUT" || e.target.tagName === "SELECT")) return;
    if (e.code === "Space") {
      e.preventDefault();
      controller.togglePlay();
    } else if (e.key === ".") {
      controller.step(1);
    } else if (e.key === "+" || e.key === "=") {
      controller.zoomAt(1.25, viewport.width / 2, viewport.height / 2, viewport);
    } else if (e.key === "-") {
      controller.zoomAt(1 / 1.25, viewport.width / 2, viewport.height / 2, viewport);
    } else if (e.key === "0") {
      controller.fitCamera(viewport.width, viewport.height);
    }
  });

  // Animation loop
  const frame = (now) => {
    const dt = lastFrameMs > 0 ? Math.min(0.1, (now - lastFrameMs) / 1000) : 0;
    lastFrameMs = now;
    const snap = controller.getSnapshot();
    if (snap.presetRun?.running) {
      controller.advancePresetBatch();
      if (controller.getSnapshot().config.autoFit) {
        controller.fitCamera(viewport.width, viewport.height);
      }
    } else if (snap.playing) {
      accumulator += dt * snap.config.speed;
      const steps = Math.floor(accumulator);
      if (steps > 0) {
        accumulator -= steps;
        controller.step(Math.min(steps, 10));
        if (controller.getSnapshot().config.autoFit) {
          controller.fitCamera(viewport.width, viewport.height);
        }
      }
    }
    if (typeof requestAnimationFrame === "function") {
      rafId = requestAnimationFrame(frame);
    }
  };

  if (typeof ResizeObserver !== "undefined") {
    const ro = new ResizeObserver(resizeCanvas);
    ro.observe(canvas);
  }
  resizeCanvas();
  controller.fitCamera(viewport.width, viewport.height);
  if (typeof requestAnimationFrame === "function") {
    rafId = requestAnimationFrame(frame);
  }

  return {
    controller,
    destroy() {
      if (rafId !== null && typeof cancelAnimationFrame === "function") {
        cancelAnimationFrame(rafId);
      }
    },
  };
}

if (typeof document !== "undefined") {
  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", () => mountWarehouseSim(document), { once: true });
  } else {
    mountWarehouseSim(document);
  }
}
