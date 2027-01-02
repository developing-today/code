// Pure ESM deterministic warehouse placement, flocking, cluster splitting,
// migration reroll, shuffle, and registration-sync engine.
// Zero DOM, zero SQLite, zero external dependencies, zero imports from tube.mjs.

export const WAREHOUSE_W = 2176;
export const WAREHOUSE_H = 1792;
export const WAREHOUSE_HALF_W = WAREHOUSE_W / 2;
export const WAREHOUSE_HALF_H = WAREHOUSE_H / 2;
export const BANK = 24;
export const BANK_SIZE = BANK;
export const MAX_GRID_COORD = 2 ** 31 - 1;
export const MAX_WORLD_COORD = 1e7;

// Canonical 25 cartridge-machine VM families from platforms/system-registry.mjs.
export const VM_FAMILIES = Object.freeze([
  "wasm4",
  "chip8",
  "superchip",
  "xochip",
  "tic80",
  "uxn",
  "zmachine",
  "glulx",
  "pico8",
  "microw8",
  "pyxel",
  "vircon32",
  "liko12",
  "zzt",
  "makecode-arcade",
  "lowres-nx",
  "nes",
  "gb",
  "gbc",
  "gba",
  "dos",
  "snes",
  "genesis",
  "psx",
  "n64",
]);

export const FAMILY_ACCENT_PALETTE = Object.freeze({
  // 25 VM cartridge families
  wasm4: "#7ce8ff",
  chip8: "#5ee89b",
  superchip: "#38d39f",
  xochip: "#20b883",
  tic80: "#ff6b9d",
  uxn: "#a78bfa",
  zmachine: "#e9c46a",
  glulx: "#d4a373",
  pico8: "#ff4d6d",
  microw8: "#48cae4",
  pyxel: "#f472b6",
  vircon32: "#c084fc",
  liko12: "#fb7185",
  zzt: "#facc15",
  "makecode-arcade": "#fb923c",
  "lowres-nx": "#a3e635",
  nes: "#ef4444",
  gb: "#84cc16",
  gbc: "#22c55e",
  gba: "#6366f1",
  dos: "#eab308",
  snes: "#8b5cf6",
  genesis: "#3b82f6",
  psx: "#06b6d4",
  n64: "#10b981",
  // Non-cartridge accents by kind + origin
  "roc:repo": "#f5b041",
  "roc:web": "#ff8c5a",
  "custom-wasm:repo": "#38bdf8",
  "custom-wasm:web": "#2dd4bf",
});

export const DEFAULT_PLACEMENT_OPTIONS = Object.freeze({
  seed: "warehouse-v1",
  minClusterSize: 3,
  sparsityRate: 0.28,
  sparsityExp: 1.15,
  sparsityPenalty: 1.6,
  clumpWeight: 1.35,
  vmEdgePush: 2.2,
  sameVmAttraction: 2.4,
  otherVmRepulsion: 1.8,
  rocMagnetism: 0.35,
  webEdgeRepulsion: 1.35,
  webCenterAttraction: 1.15,
  webOrbitStrength: 1.4,
  clusterSplitDistance: 4.5,
  nudgeTetherWeight: 0.55,
  temperature: 0.72,
  edgeSectors: 12,
  modeWeights: Object.freeze({
    edge_growth: 0.34,
    infill_small_group: 0.24,
    join_single_near_edge: 0.16,
    strike_out: 0.12,
    interior_infill: 0.10,
    unexpected_outlier: 0.04,
  }),
});

// ---------------------------------------------------------------------------
// Deterministic Hashing & PRNG
// ---------------------------------------------------------------------------

function fnv1a32(str, h = 0x811c9dc5) {
  let hash = h >>> 0;
  for (let i = 0; i < str.length; i++) {
    hash ^= str.charCodeAt(i);
    hash = Math.imul(hash, 0x01000193) >>> 0;
  }
  return hash >>> 0;
}

function mix32(h) {
  let x = h >>> 0;
  x ^= x >>> 16;
  x = Math.imul(x, 0x85ebca6b) >>> 0;
  x ^= x >>> 13;
  x = Math.imul(x, 0xc2b2ae35) >>> 0;
  x ^= x >>> 16;
  return x >>> 0;
}

function createRng(seedU32) {
  let a = seedU32 >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

// ---------------------------------------------------------------------------
// Geometry & Canonical Station Layout (bit-exact parity with super/tube.mjs)
// ---------------------------------------------------------------------------

export function isServiceVoid(x, y) {
  return (
    Number.isInteger(x) &&
    Number.isInteger(y) &&
    x >= 0 &&
    y >= 0 &&
    x % 4 === 3 &&
    y % 4 === 3
  );
}

export function isValidStation(x, y) {
  return (
    Number.isInteger(x) &&
    Number.isInteger(y) &&
    x >= 0 &&
    x <= MAX_GRID_COORD &&
    y >= 0 &&
    y <= MAX_GRID_COORD &&
    !(x % 4 === 3 && y % 4 === 3)
  );
}

export function isWalkInEntry(x, y) {
  return isValidStation(x, y) && x % 4 === 0 && y % 4 === 0;
}

export const isWalkInStation = isWalkInEntry;

export function stationCenter(x, y) {
  return { x: x * WAREHOUSE_W, y: -y * WAREHOUSE_H };
}

export function worldToStation(wx, wy) {
  return {
    x: Math.min(MAX_GRID_COORD, Math.max(0, Math.round(wx / WAREHOUSE_W))),
    y: Math.min(MAX_GRID_COORD, Math.max(0, Math.round(-wy / WAREHOUSE_H))),
  };
}

export function worldToGrid(wx, wy) {
  return {
    gx: wx / WAREHOUSE_W,
    gy: -wy / WAREHOUSE_H,
  };
}

export function gridToWorld(gx, gy) {
  return {
    x: gx * WAREHOUSE_W,
    y: -gy * WAREHOUSE_H,
  };
}

function stationSeed({ x, y }) {
  let n = Math.imul(x, 0x9e3779b1) ^ Math.imul(y, 0x85ebca77) ^ 0x243f6a88;
  n = Math.imul(n ^ (n >>> 16), 0x7feb352d);
  n = Math.imul(n ^ (n >>> 15), 0x846ca68b);
  return (n ^ (n >>> 16)) >>> 0;
}

// Exact port of layoutForStation(p) from pkgs/id-explorer/super/tube.mjs:442-496.
export function layoutForStation(p) {
  let seed = stationSeed(p);
  const next = (n) => {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
    return Math.floor((seed / 4294967296) * n);
  };
  const layout = [];
  const bays = p.y ? 4 : 2;
  const sparse = p.y && (seed & 4) ? seed % 4 : -1;
  const ring = Math.min(6, Math.floor(Math.max(p.x, p.y) / 4));
  for (let bay = 0; bay < bays; bay++) {
    const points = [];
    const dense = sparse >= 0 && (bay + 2) % 4 === sparse;
    const perBay = bay === sparse ? 3 : dense ? 9 : BANK / bays;
    const right = bay % 2 === 1;
    const south = p.y !== 0 && (bay === 1 || bay === 2);
    const stagger = next(2);
    const transpose = next(2);
    const phase = (next(360) * Math.PI) / 180;
    for (let i = 0; i < perBay; i++) {
      let dx;
      let dy;
      if (bay === sparse) {
        const angle = phase + (2 * Math.PI * i) / 3;
        dx = 286 * Math.cos(angle);
        dy = 286 * Math.sin(angle);
      } else if (dense) {
        dx = ((i % 3) - 1) * 260 + (Math.floor(i / 3) % 2 ? 22 : -22);
        dy = (Math.floor(i / 3) - 1) * 267;
      } else if (stagger) {
        const cols = p.y ? 3 : 4;
        const rows = perBay / cols;
        const row = Math.floor(i / cols);
        dx = ((i % cols) - (cols - 1) / 2) * (p.y ? 258 : 185) + (row % 2 ? 27 : -27);
        dy = (row - (rows - 1) / 2) * (p.y ? 490 : 266) + (i % 2 ? (p.y ? 23 : 16) : p.y ? -23 : -16);
      } else {
        const radius = p.y ? 282 : i < 8 ? 307 : 130;
        const angle = phase + (2 * Math.PI * i) / (p.y ? 6 : i < 8 ? 8 : 4) + (i >= 8 ? Math.PI / 8 : 0);
        dx = radius * Math.cos(angle);
        dy = radius * Math.sin(angle);
      }
      if (transpose) [dx, dy] = [dy, dx];
      const jitter = p.y ? 19 : 15;
      const halfJitter = jitter >> 1;
      const x = 482 + Math.round(dx) + next(jitter) - halfJitter + (p.y ? ring * 6 : 0);
      const y = (p.y ? 465 : 500) + Math.round(dy) + next(jitter) - halfJitter + (p.y ? ring * 6 : 0);
      points.push([right ? x : -x, south ? y : -y]);
    }
    for (let i = 0; i < perBay; i++) {
      const index = next(points.length);
      const slot = i >= 6 && dense ? (i - 3) * bays + sparse : i * bays + bay;
      layout[slot] = points.splice(index, 1)[0];
    }
  }
  return layout;
}

const LAYOUT_CACHE = new Map();
const LAYOUT_CACHE_MAX = 8192;

function cachedLayoutForStation(p) {
  const key = `${p.x},${p.y}`;
  let layout = LAYOUT_CACHE.get(key);
  if (!layout) {
    layout = layoutForStation(p);
    if (LAYOUT_CACHE.size >= LAYOUT_CACHE_MAX) {
      LAYOUT_CACHE.clear();
    }
    LAYOUT_CACHE.set(key, layout);
  }
  return layout;
}

function resolveLayoutFn(layoutFn) {
  return !layoutFn || layoutFn === layoutForStation ? cachedLayoutForStation : layoutFn;
}

export function slotBaseWorldPos(slot, layoutFn = layoutForStation) {
  const layout = resolveLayoutFn(layoutFn)({ x: slot.x, y: slot.y });
  const offset = layout[slot.slotIndex];
  if (!offset) {
    throw new Error(`Invalid slotIndex ${slot.slotIndex} for station (${slot.x}, ${slot.y})`);
  }
  return {
    x: slot.x * WAREHOUSE_W + offset[0],
    y: -slot.y * WAREHOUSE_H + offset[1],
  };
}

export function slotToWorldPos(slot, slotOffset = { dx: 0, dy: 0 }, layoutFn = layoutForStation) {
  const base = slotBaseWorldPos(slot, layoutFn);
  return {
    x: base.x + (slotOffset?.dx ?? 0),
    y: base.y + (slotOffset?.dy ?? 0),
  };
}

// Deterministically generate warehouse dressing (crates & shelves) in sparse
// unoccupied areas of a station without overlapping occupied cabinets, irises,
// tube, terminal, ceiling drop, or floor stencils.
export function generateSparseBlockProps(station, occupiedSlotIndices = [], options = {}) {
  if (!station || !isValidStation(station.x, station.y)) return [];
  const layoutFn = options.layoutForStation ?? layoutForStation;
  const layout = layoutFn({ x: station.x, y: station.y });
  const occupiedSet = new Set(occupiedSlotIndices);
  const r = Math.hypot(station.x, station.y);

  // Reserved non-cabinet keep-out rectangles (center-relative dx, dy, halfW, halfH).
  const keepOuts = [
    // Central iris / tube / terminal / intersection drop zone
    { dx: 0, dy: 0, hw: 240, hh: 150 },
    // Outlet irises
    { dx: -744, dy: 0, hw: 110, hh: 110 },
    { dx: 744, dy: 0, hw: 110, hh: 110 },
    { dx: 0, dy: -610, hw: 110, hh: 110 },
    { dx: 0, dy: 610, hw: 110, hh: 110 },
    // Floor stencils at (±560, 0)
    { dx: -560, dy: 0, hw: 120, hh: 80 },
    { dx: 560, dy: 0, hw: 120, hh: 80 },
  ];

  // Add occupied cabinet footprints as keep-outs (cabinet footprint ~ 96x112 + margin).
  for (const idx of occupiedSet) {
    const pt = layout[idx];
    if (pt) {
      keepOuts.push({ dx: pt[0], dy: pt[1], hw: 76, hh: 84 });
    }
  }

  const overlapsKeepOut = (dx, dy, w, h) => {
    const hw = w / 2 + 12;
    const hh = h / 2 + 12;
    if (station.y === 0 && dy + hh > 180) return true; // south front wall at dy=+208
    if (Math.abs(dx) + hw > WAREHOUSE_HALF_W - 64) return true;
    if (Math.abs(dy) + hh > WAREHOUSE_HALF_H - 64) return true;
    for (const k of keepOuts) {
      if (Math.abs(dx - k.dx) < hw + k.hw && Math.abs(dy - k.dy) < hh + k.hh) {
        return true;
      }
    }
    return false;
  };

  const seed = mix32(stationSeed(station) ^ 0x51a9e371);
  const rng = createRng(seed);
  const freeSlots = [];
  for (let i = 0; i < BANK; i++) {
    if (!occupiedSet.has(i)) freeSlots.push(i);
  }

  // More crates/shelves appear in sparser/outer blocks, while still leaving open floor.
  const desiredMax = Math.min(
    freeSlots.length,
    Math.max(2, Math.min(10, Math.round(2 + r * 0.65 + (freeSlots.length / BANK) * 4))),
  );
  const props = [];

  for (let i = 0; i < freeSlots.length && props.length < desiredMax; i++) {
    // Deterministic Fisher-Yates pick
    const pickIdx = i + Math.floor(rng() * (freeSlots.length - i));
    const slotIdx = freeSlots[pickIdx];
    freeSlots[pickIdx] = freeSlots[i];
    freeSlots[i] = slotIdx;

    if (rng() > 0.55) continue;
    const pt = layout[slotIdx];
    if (!pt) continue;

    const isShelf = rng() < 0.42;
    const w = isShelf ? 108 : 54 + Math.floor(rng() * 24);
    const h = isShelf ? 44 : 46 + Math.floor(rng() * 22);
    const dx = Math.round(pt[0] + (rng() - 0.5) * 32);
    const dy = Math.round(pt[1] + (rng() - 0.5) * 32);

    if (overlapsKeepOut(dx, dy, w, h)) continue;

    props.push({ kind: isShelf ? "shelf" : "crate", dx, dy, w, h });
    keepOuts.push({ dx, dy, hw: w / 2 + 12, hh: h / 2 + 12 });
  }

  return props;
}

// ---------------------------------------------------------------------------
// Accent Colors & Cabinet Descriptor Normalization
// ---------------------------------------------------------------------------

export function getFamilyAccentColor(cabinet) {
  if (!cabinet || typeof cabinet !== "object") {
    return FAMILY_ACCENT_PALETTE["roc:repo"];
  }
  const normalized = normalizeCabinetDescriptor(cabinet, { allowMissingId: true });
  if (normalized.kind === "cartridge" && normalized.vmFamily) {
    if (Object.prototype.hasOwnProperty.call(FAMILY_ACCENT_PALETTE, normalized.vmFamily)) {
      return FAMILY_ACCENT_PALETTE[normalized.vmFamily];
    }
    const hue = fnv1a32(`vm:${normalized.vmFamily}`) % 360;
    return `hsl(${hue}, 78%, 62%)`;
  }
  const key = `${normalized.kind}:${normalized.origin}`;
  return FAMILY_ACCENT_PALETTE[key] ?? FAMILY_ACCENT_PALETTE["roc:repo"];
}

function normalizeCabinetDescriptor(cabinet, { allowMissingId = false } = {}) {
  if (!cabinet || typeof cabinet !== "object") {
    throw new Error("Cabinet descriptor must be an object");
  }
  const id = typeof cabinet.id === "string" ? cabinet.id.trim() : "";
  if (!allowMissingId && !id) {
    throw new Error("Cabinet descriptor requires a non-empty string id");
  }
  const origin = cabinet.origin === "web" ? "web" : "repo";
  const isVmHost = Boolean(cabinet.isVmHost);

  let kind;
  let vmFamily;

  if (isVmHost) {
    // VM host cabinets NEVER classify as their cartridges' VM kind.
    kind = cabinet.kind === "roc" ? "roc" : "custom-wasm";
    vmFamily = null;
  } else if (cabinet.kind === "cartridge") {
    kind = "cartridge";
    const rawVm = typeof cabinet.vmFamily === "string" ? cabinet.vmFamily.trim().toLowerCase() : "";
    vmFamily = rawVm || "chip8";
  } else if (cabinet.kind === "custom-wasm") {
    kind = "custom-wasm";
    vmFamily = null;
  } else {
    kind = "roc";
    vmFamily = null;
  }

  const rawSeed = cabinet.seed !== undefined && cabinet.seed !== null ? String(cabinet.seed).trim() : "";

  return {
    id,
    kind,
    vmFamily,
    origin,
    isVmHost,
    title: typeof cabinet.title === "string" ? cabinet.title : id,
    seed: rawSeed || id,
  };
}

function groupKeyFor(item) {
  if (item.kind === "cartridge") {
    return `cartridge:${item.vmFamily || "chip8"}`;
  }
  return `${item.kind}:${item.origin}`;
}

function slotKeyOf(x, y, slotIndex) {
  return `${x},${y},${slotIndex}`;
}

function stationKeyOf(x, y) {
  return `${x},${y}`;
}

// ---------------------------------------------------------------------------
// Options Resolution (supports both canonical engine keys and simulator aliases)
// ---------------------------------------------------------------------------

function sanitizeFinite(value, fallback) {
  if (value === undefined || value === null || value === "") return fallback;
  const n = Number(value);
  return Number.isFinite(n) ? n : fallback;
}

function resolveOptions(base = DEFAULT_PLACEMENT_OPTIONS, overrides = {}) {
  const merged = {
    ...DEFAULT_PLACEMENT_OPTIONS,
    ...base,
    ...overrides,
  };

  // Alias support for simulator / external callers
  if (overrides?.splitThreshold !== undefined) {
    const n = Number(overrides.splitThreshold);
    if (Number.isFinite(n)) merged.clusterSplitDistance = n;
  } else if (base?.splitThreshold !== undefined && overrides?.clusterSplitDistance === undefined) {
    const n = Number(base.splitThreshold);
    if (Number.isFinite(n)) merged.clusterSplitDistance = n;
  }
  if (overrides?.vmPushOut !== undefined) {
    const n = Number(overrides.vmPushOut);
    if (Number.isFinite(n)) merged.vmEdgePush = n;
  }
  if (overrides?.webMajorityEdgeRepulsion !== undefined) {
    const n = Number(overrides.webMajorityEdgeRepulsion);
    if (Number.isFinite(n)) merged.webEdgeRepulsion = n;
  }
  if (overrides?.clumpPreference !== undefined) {
    const n = Number(overrides.clumpPreference);
    if (Number.isFinite(n)) merged.clumpWeight = n;
  }
  if (overrides?.sparsityRamp !== undefined) {
    const n = Number(overrides.sparsityRamp);
    if (Number.isFinite(n)) {
      merged.sparsityRate = DEFAULT_PLACEMENT_OPTIONS.sparsityRate * Math.max(0.05, n);
    }
  }

  // Sanitize all canonical numeric options against NaN / Infinity / non-numeric values
  for (const [key, defVal] of Object.entries(DEFAULT_PLACEMENT_OPTIONS)) {
    if (typeof defVal === "number") {
      merged[key] = sanitizeFinite(merged[key], defVal);
    }
  }
  merged.minClusterSize = Math.max(1, Math.floor(merged.minClusterSize));
  merged.edgeSectors = Math.max(4, Math.min(360, Math.floor(merged.edgeSectors)));
  merged.clusterSplitDistance = Math.max(0.5, merged.clusterSplitDistance);
  merged.sparsityRate = Math.max(0.01, merged.sparsityRate);
  merged.sparsityExp = Math.max(0.5, merged.sparsityExp);
  merged.temperature = Math.max(0.08, merged.temperature);
  merged.seed =
    merged.seed !== undefined && merged.seed !== null
      ? String(merged.seed)
      : DEFAULT_PLACEMENT_OPTIONS.seed;

  const baseModeWeights = {
    ...DEFAULT_PLACEMENT_OPTIONS.modeWeights,
    ...(base?.modeWeights ?? {}),
    ...(overrides?.modeWeights ?? {}),
  };

  if (overrides?.outlierProbability !== undefined) {
    const n = Number(overrides.outlierProbability);
    if (Number.isFinite(n)) {
      baseModeWeights.unexpected_outlier = Math.max(0, Math.min(0.5, n));
    }
  } else if (overrides?.outlierChance !== undefined) {
    const n = Number(overrides.outlierChance);
    if (Number.isFinite(n)) {
      baseModeWeights.unexpected_outlier = Math.max(0, Math.min(0.5, n));
    }
  }
  if (overrides?.edgeGrowthBalance !== undefined) {
    const n = Number(overrides.edgeGrowthBalance);
    if (Number.isFinite(n)) {
      const bal = Math.max(0, Math.min(1, n));
      baseModeWeights.edge_growth = 0.14 + bal * 0.36;
      baseModeWeights.strike_out = 0.04 + bal * 0.14;
      baseModeWeights.interior_infill = 0.24 - bal * 0.18;
      baseModeWeights.infill_small_group = 0.28 - bal * 0.08;
    }
  }

  for (const [k, defVal] of Object.entries(DEFAULT_PLACEMENT_OPTIONS.modeWeights)) {
    baseModeWeights[k] = Math.max(0, sanitizeFinite(baseModeWeights[k], defVal));
  }

  merged.modeWeights = Object.freeze(baseModeWeights);
  return merged;
}

// ---------------------------------------------------------------------------
// Null-Prototype Dict & Clone Helpers (A-01, A-09)
// ---------------------------------------------------------------------------

function nullMap(src) {
  const out = Object.create(null);
  if (src && typeof src === "object") {
    const keys = Object.keys(src);
    for (let i = 0; i < keys.length; i++) {
      out[keys[i]] = src[keys[i]];
    }
  }
  return out;
}

function getOwn(obj, key) {
  return obj && typeof obj === "object" && Object.hasOwn(obj, key) ? obj[key] : undefined;
}

function setInNullMap(src, key, value) {
  const out = nullMap(src);
  out[key] = value;
  return out;
}

function cloneSlot(s) {
  return s ? { x: s.x, y: s.y, slotIndex: s.slotIndex } : null;
}

function cloneWorldPos(p) {
  return p ? { x: p.x, y: p.y } : null;
}

function cloneSlotOffset(o) {
  return o ? { dx: o.dx, dy: o.dy } : null;
}

function cloneTelemetry(t) {
  if (!t || typeof t !== "object") return t;
  return structuredClone(t);
}

function clonePlacement(p) {
  if (!p) return p;
  return {
    ...p,
    slot: cloneSlot(p.slot),
    worldPos: cloneWorldPos(p.worldPos),
    slotOffset: cloneSlotOffset(p.slotOffset),
    telemetry: cloneTelemetry(p.telemetry),
  };
}

function cloneHistoryEntry(entry) {
  if (!entry) return entry;
  return {
    ...entry,
    prevSlot: cloneSlot(entry.prevSlot),
    nextSlot: cloneSlot(entry.nextSlot),
    prevWorldPos: cloneWorldPos(entry.prevWorldPos),
    nextWorldPos: cloneWorldPos(entry.nextWorldPos),
    prevSlotOffset: cloneSlotOffset(entry.prevSlotOffset),
    nextSlotOffset: cloneSlotOffset(entry.nextSlotOffset),
    telemetry: cloneTelemetry(entry.telemetry),
  };
}

// ---------------------------------------------------------------------------
// State Creation & Fingerprinting
// ---------------------------------------------------------------------------

export function createPlacementState(options = {}) {
  const resolved = resolveOptions(DEFAULT_PLACEMENT_OPTIONS, options);
  return {
    version: 1,
    options: resolved,
    placements: Object.create(null),
    placementOrder: [],
    occupiedSlots: Object.create(null),
    stationOccupancy: Object.create(null),
    history: [],
    seqByCabinet: Object.create(null),
    historySeq: 0,
  };
}

function placementFingerprintHashes(p) {
  const sig = `${p.id}|${p.slot.x}|${p.slot.y}|${p.slot.slotIndex}|${Math.round(p.worldPos.x)}|${Math.round(p.worldPos.y)}|${p.kind}|${p.vmFamily ?? ""}|${p.origin}`;
  const h1 = mix32(fnv1a32(sig, 0x811c9dc5));
  const h2 = mix32(fnv1a32(sig, 0x9e3779b9) ^ 0x517cc1b7);
  return [h1, h2];
}

function finalizeFingerprint(fpXor, fpSum, count) {
  const h =
    (fpXor ^
      Math.imul((fpSum ^ 0x9e3779b9) >>> 0, 0x85ebca6b) ^
      Math.imul(count >>> 0, 0x27d4eb2d)) >>>
    0;
  return mix32(h).toString(16).padStart(8, "0");
}

export function computeStateFingerprint(state) {
  const placements = state?.placements ?? {};
  const ids = Object.keys(placements);
  let fpXor = 0;
  let fpSum = 0;
  for (let i = 0; i < ids.length; i++) {
    const [h1, h2] = placementFingerprintHashes(placements[ids[i]]);
    fpXor = (fpXor ^ h1) >>> 0;
    fpSum = (fpSum + h2) >>> 0;
  }
  return finalizeFingerprint(fpXor, fpSum, ids.length);
}

function orderedPlacementsOf(state) {
  const placements = state?.placements;
  if (!placements) return [];
  const order = Array.isArray(state.placementOrder) ? state.placementOrder : [];
  const out = [];
  const seen = new Set();
  for (let i = 0; i < order.length; i++) {
    const id = order[i];
    const p = getOwn(placements, id);
    if (p && !seen.has(id)) {
      seen.add(id);
      out.push(p);
    }
  }
  const keys = Object.keys(placements);
  if (out.length < keys.length) {
    for (let i = 0; i < keys.length; i++) {
      const id = keys[i];
      if (!seen.has(id)) {
        seen.add(id);
        out.push(placements[id]);
      }
    }
  }
  return out;
}

function cloneStateWith(state, patch) {
  return {
    version: state.version ?? 1,
    options: patch.options ?? state.options,
    placements: patch.placements ?? state.placements,
    placementOrder: patch.placementOrder ?? state.placementOrder,
    occupiedSlots: patch.occupiedSlots ?? state.occupiedSlots,
    stationOccupancy: patch.stationOccupancy ?? state.stationOccupancy,
    history: patch.history ?? state.history,
    seqByCabinet: patch.seqByCabinet ?? state.seqByCabinet,
    historySeq: patch.historySeq ?? state.historySeq ?? 0,
  };
}

function removeCabinetFromState(state, cabinetId) {
  const existing = getOwn(state.placements, cabinetId);
  if (!existing) return state;

  const placements = nullMap(state.placements);
  delete placements[cabinetId];

  const placementOrder = state.placementOrder.filter((id) => id !== cabinetId);

  const occupiedSlots = nullMap(state.occupiedSlots);
  delete occupiedSlots[slotKeyOf(existing.slot.x, existing.slot.y, existing.slot.slotIndex)];

  const stKey = stationKeyOf(existing.slot.x, existing.slot.y);
  const stationOccupancy = nullMap(state.stationOccupancy);
  const remaining = (getOwn(stationOccupancy, stKey) ?? []).filter((id) => id !== cabinetId);
  if (remaining.length > 0) {
    stationOccupancy[stKey] = remaining;
  } else {
    delete stationOccupancy[stKey];
  }

  return cloneStateWith(state, {
    placements,
    placementOrder,
    occupiedSlots,
    stationOccupancy,
  });
}

// ---------------------------------------------------------------------------
// Dynamic Edge Curves, Incremental Accumulators, Spatial Union-Find & Contested Zones
// ---------------------------------------------------------------------------

function createEdgeCurveAcc(sectors = 12) {
  const sigma = (Math.PI / (2 * sectors)) * 1.45;
  const invSigma = 1 / sigma;
  const thetaK = new Float64Array(sectors);
  const cosK = new Float64Array(sectors);
  const sinK = new Float64Array(sectors);
  for (let k = 0; k < sectors; k++) {
    const angle = ((k + 0.5) * (Math.PI / 2)) / sectors;
    thetaK[k] = angle;
    cosK[k] = Math.cos(angle);
    sinK[k] = Math.sin(angle);
  }
  const minR = new Float64Array(sectors);
  minR.fill(Infinity);
  return {
    sectors,
    invSigma,
    thetaK,
    cosK,
    sinK,
    wSum: new Float64Array(sectors),
    rSum: new Float64Array(sectors),
    r2Sum: new Float64Array(sectors),
    minR,
    maxR: new Float64Array(sectors),
    rawRadii: new Float64Array(sectors),
    totalR: 0,
    count: 0,
    dirty: true,
    cachedCurve: null,
  };
}

function addPointToEdgeCurveAcc(acc, gx, gy) {
  const pgx = gx > 0 ? gx : 0;
  const pgy = gy > 0 ? gy : 0;
  const r = Math.hypot(pgx, pgy);
  const theta = r > 1e-6 ? Math.atan2(pgy, pgx) : Math.PI / 4;
  acc.totalR += r;
  acc.count += 1;
  const sectors = acc.sectors;
  const invSigma = acc.invSigma;
  const thetaK = acc.thetaK;
  const wSum = acc.wSum;
  const rSum = acc.rSum;
  const r2Sum = acc.r2Sum;
  const minR = acc.minR;
  const maxR = acc.maxR;
  const r2 = r * r;
  for (let k = 0; k < sectors; k++) {
    const d = (theta - thetaK[k]) * invSigma;
    const w = Math.exp(-(d * d));
    wSum[k] += w;
    rSum[k] += w * r;
    r2Sum[k] += w * r2;
    if (w > 0.08) {
      if (r < minR[k]) minR[k] = r;
      if (r > maxR[k]) maxR[k] = r;
    }
  }
  acc.dirty = true;
}

function finalizeEdgeCurveAcc(acc, defaultWhenEmpty = true) {
  if (!acc) return null;
  if (acc.count === 0 && !defaultWhenEmpty) return null;
  if (!acc.dirty && acc.cachedCurve) return acc.cachedCurve;
  const sectors = acc.sectors;
  const points = new Array(sectors);
  if (acc.count === 0) {
    for (let k = 0; k < sectors; k++) {
      const angle = acc.thetaK[k];
      const radius = 1.0;
      const gx = radius * acc.cosK[k];
      const gy = radius * acc.sinK[k];
      points[k] = {
        sector: k,
        angle,
        radius,
        gx,
        gy,
        x: gx * WAREHOUSE_W,
        y: -gy * WAREHOUSE_H,
      };
    }
    acc.cachedCurve = points;
    acc.dirty = false;
    return points;
  }

  const rawRadii = acc.rawRadii;
  const meanAll = acc.totalR / acc.count;
  for (let k = 0; k < sectors; k++) {
    const ws = acc.wSum[k];
    if (ws < 1e-6) {
      rawRadii[k] = Math.max(1.0, meanAll);
    } else {
      const meanR = acc.rSum[k] / ws;
      const varNum = Math.max(0, acc.r2Sum[k] - meanR * meanR * ws);
      const stdR = Math.sqrt(varNum / ws);
      const frontier = meanR + 0.85 * stdR;
      const mn = acc.minR[k];
      const mx = acc.maxR[k];
      const clamped =
        Number.isFinite(mn) && mx > 0 ? Math.max(mn, Math.min(mx + 0.35, frontier)) : frontier;
      rawRadii[k] = Math.max(0.85, clamped);
    }
  }

  for (let k = 0; k < sectors; k++) {
    const prev = rawRadii[k > 0 ? k - 1 : 0];
    const curr = rawRadii[k];
    const next = rawRadii[k < sectors - 1 ? k + 1 : sectors - 1];
    const radius = 0.2 * prev + 0.6 * curr + 0.2 * next;
    const angle = acc.thetaK[k];
    const gx = radius * acc.cosK[k];
    const gy = radius * acc.sinK[k];
    points[k] = {
      sector: k,
      angle,
      radius,
      gx,
      gy,
      x: gx * WAREHOUSE_W,
      y: -gy * WAREHOUSE_H,
    };
  }
  acc.cachedCurve = points;
  acc.dirty = false;
  return points;
}

function computeEdgeCurve(items, sectors = 12) {
  const acc = createEdgeCurveAcc(sectors);
  if (items && items.length > 0) {
    for (let i = 0; i < items.length; i++) {
      const g = worldToGrid(items[i].worldPos.x, items[i].worldPos.y);
      addPointToEdgeCurveAcc(acc, g.gx, g.gy);
    }
  }
  return finalizeEdgeCurveAcc(acc, true);
}

function sampleEdgeRadius(curve, theta) {
  const n = curve ? curve.length : 0;
  if (n === 0) return 1.0;
  const clampedTheta = theta < 0 ? 0 : theta > Math.PI / 2 ? Math.PI / 2 : theta;
  const c0 = curve[0];
  if (clampedTheta <= c0.angle) return c0.radius;
  const last = curve[n - 1];
  if (clampedTheta >= last.angle) return last.radius;

  const step = Math.PI / 2 / n;
  let i = Math.floor((clampedTheta - c0.angle) / step);
  if (i < 0) i = 0;
  else if (i >= n - 1) i = n - 2;
  const a = curve[i];
  const b = curve[i + 1];
  if (clampedTheta >= a.angle && clampedTheta <= b.angle) {
    const t = (clampedTheta - a.angle) / (b.angle - a.angle > 1e-9 ? b.angle - a.angle : 1e-9);
    return a.radius + t * (b.radius - a.radius);
  }

  for (let j = 0; j < n - 1; j++) {
    const ca = curve[j];
    const cb = curve[j + 1];
    if (clampedTheta >= ca.angle && clampedTheta <= cb.angle) {
      const t = (clampedTheta - ca.angle) / Math.max(1e-9, cb.angle - ca.angle);
      return ca.radius + t * (cb.radius - ca.radius);
    }
  }
  return last.radius;
}

function signedEdgeDistFromPolar(r, theta, curve) {
  return r - sampleEdgeRadius(curve, theta);
}

function signedEdgeDist(gx, gy, curve) {
  const r = Math.sqrt(gx * gx + gy * gy);
  const theta = r > 1e-6 ? Math.atan2(gy > 0 ? gy : 0, gx > 0 ? gx : 0) : Math.PI / 4;
  return signedEdgeDistFromPolar(r, theta, curve);
}

function createEpicenterAcc(label, accent) {
  return { sumGx: 0, sumGy: 0, count: 0, label, accent, dirty: true, cached: null };
}

function addPointToEpicenterAcc(acc, gx, gy) {
  acc.sumGx += gx;
  acc.sumGy += gy;
  acc.count += 1;
  acc.dirty = true;
}

function finalizeEpicenterAcc(acc) {
  if (!acc || acc.count === 0) return null;
  if (!acc.dirty && acc.cached) return acc.cached;
  const gx = acc.sumGx / acc.count;
  const gy = acc.sumGy / acc.count;
  const world = gridToWorld(gx, gy);
  acc.cached = {
    gx,
    gy,
    x: world.x,
    y: world.y,
    count: acc.count,
    label: acc.label,
    accent: acc.accent,
  };
  acc.dirty = false;
  return acc.cached;
}

function computeEpicenter(items, label, accent) {
  if (!items || items.length === 0) return null;
  const acc = createEpicenterAcc(label, accent);
  for (let i = 0; i < items.length; i++) {
    const g = worldToGrid(items[i].worldPos.x, items[i].worldPos.y);
    addPointToEpicenterAcc(acc, g.gx, g.gy);
  }
  return finalizeEpicenterAcc(acc);
}

// Spatial-hashed Union-Find for single-linkage connected components (d <= splitDist).
// cellSize = splitDist / 1.415 guarantees every pair inside the same cell has distance
// strictly < splitDist (clique -> O(1) cell skipping) and every pair with d <= splitDist
// lies within the 5x5 cell neighborhood (|dx| <= 2, |dy| <= 2).
function createGroupUnionFind(groupKey, splitDist, samplePlacement) {
  const cellSize = splitDist / 1.415;
  const invCellSize = 1 / cellSize;
  const splitDistSq = splitDist * splitDist;
  const parent = [];
  const compCount = [];
  const compSumGx = [];
  const compSumGy = [];
  const compMinId = [];
  const nodeGx = [];
  const nodeGy = [];
  const nodeWx = [];
  const nodeWy = [];
  const nodeId = [];
  const roots = new Set();
  const cells = new Map();

  const kind = samplePlacement.kind;
  const vmFamily = samplePlacement.vmFamily ?? null;
  const origin = samplePlacement.origin;
  const accent = samplePlacement.familyAccent || getFamilyAccentColor(samplePlacement);

  let dirtySummary = true;
  let cachedSummaries = [];

  const find = (i) => {
    let r = i;
    while (parent[r] !== r) r = parent[r];
    let curr = i;
    while (parent[curr] !== r) {
      const next = parent[curr];
      parent[curr] = r;
      curr = next;
    }
    return r;
  };

  const union = (a, b) => {
    let ra = find(a);
    let rb = find(b);
    if (ra === rb) return ra;
    if (ra > rb) {
      const tmp = ra;
      ra = rb;
      rb = tmp;
    }
    parent[rb] = ra;
    compCount[ra] += compCount[rb];
    compSumGx[ra] += compSumGx[rb];
    compSumGy[ra] += compSumGy[rb];
    if (compMinId[rb] < compMinId[ra]) {
      compMinId[ra] = compMinId[rb];
    }
    roots.delete(rb);
    return ra;
  };

  const addNode = (p, gx, gy) => {
    const idx = nodeId.length;
    nodeId.push(p.id);
    nodeGx.push(gx);
    nodeGy.push(gy);
    nodeWx.push(p.worldPos.x);
    nodeWy.push(p.worldPos.y);
    parent.push(idx);
    compCount.push(1);
    compSumGx.push(gx);
    compSumGy.push(gy);
    compMinId.push(p.id);
    roots.add(idx);

    const cx = Math.floor(gx * invCellSize);
    const cy = Math.floor(gy * invCellSize);
    const useIntKey = cx >= -32768 && cx < 32768 && cy >= -32768 && cy < 32768;
    const ownKey = useIntKey ? (cx + 32768) * 65536 + (cy + 32768) : `${cx},${cy}`;
    let ownCell = cells.get(ownKey);
    if (ownCell) {
      union(idx, ownCell[0]);
      ownCell.push(idx);
    } else {
      ownCell = [idx];
      cells.set(ownKey, ownCell);
    }

    const useNbInt = cx >= -32766 && cx < 32766 && cy >= -32766 && cy < 32766;
    for (let dx = -2; dx <= 2; dx++) {
      const ncx = cx + dx;
      const rowBase = useNbInt ? (ncx + 32768) * 65536 + 32768 : 0;
      for (let dy = -2; dy <= 2; dy++) {
        if (dx === 0 && dy === 0) continue;
        const nb = cells.get(useNbInt ? rowBase + (cy + dy) : `${ncx},${cy + dy}`);
        if (!nb) continue;
        if (find(idx) === find(nb[0])) continue;
        for (let j = 0; j < nb.length; j++) {
          const q = nb[j];
          const dgx = gx - nodeGx[q];
          const dgy = gy - nodeGy[q];
          if (dgx * dgx + dgy * dgy <= splitDistSq) {
            union(idx, q);
            break;
          }
        }
      }
    }
    dirtySummary = true;
  };

  const getSortedRoots = () => {
    const arr = [...roots];
    if (arr.length > 1) {
      arr.sort((a, b) => (compMinId[a] < compMinId[b] ? -1 : compMinId[a] > compMinId[b] ? 1 : 0));
    }
    return arr;
  };

  const getClusterSummaries = () => {
    if (!dirtySummary) return cachedSummaries;
    const sortedRoots = getSortedRoots();
    const total = sortedRoots.length;
    const isSplit = total > 1;
    const out = new Array(total);
    for (let cIdx = 0; cIdx < total; cIdx++) {
      const r = sortedRoots[cIdx];
      const cnt = compCount[r];
      const gx = compSumGx[r] / cnt;
      const gy = compSumGy[r] / cnt;
      out[cIdx] = {
        clusterId: `${groupKey}#${cIdx + 1}`,
        groupKey,
        kind,
        vmFamily,
        origin,
        count: cnt,
        isSplit,
        splitIndex: cIdx + 1,
        splitTotal: total,
        center: { gx, gy },
        worldCenter: gridToWorld(gx, gy),
        accent,
      };
    }
    cachedSummaries = out;
    dirtySummary = false;
    return out;
  };

  const buildFullClusters = () => {
    const sortedRoots = getSortedRoots();
    const total = sortedRoots.length;
    const isSplit = total > 1;
    const rootToSlot = new Map();
    const memberIdsBySlot = new Array(total);
    const maxGridR = new Float64Array(total);
    const maxWorldR = new Float64Array(total);
    const centersGx = new Float64Array(total);
    const centersGy = new Float64Array(total);
    const worldCenters = new Array(total);

    for (let cIdx = 0; cIdx < total; cIdx++) {
      const r = sortedRoots[cIdx];
      rootToSlot.set(r, cIdx);
      memberIdsBySlot[cIdx] = [];
      maxGridR[cIdx] = 0.45;
      maxWorldR[cIdx] = 320;
      const cnt = compCount[r];
      const gx = compSumGx[r] / cnt;
      const gy = compSumGy[r] / cnt;
      centersGx[cIdx] = gx;
      centersGy[cIdx] = gy;
      worldCenters[cIdx] = gridToWorld(gx, gy);
    }

    for (let i = 0; i < nodeId.length; i++) {
      const slot = rootToSlot.get(find(i));
      memberIdsBySlot[slot].push(nodeId[i]);
      const dg = Math.hypot(nodeGx[i] - centersGx[slot], nodeGy[i] - centersGy[slot]) + 0.45;
      if (dg > maxGridR[slot]) maxGridR[slot] = dg;
      const wc = worldCenters[slot];
      const dw = Math.hypot(nodeWx[i] - wc.x, nodeWy[i] - wc.y) + 320;
      if (dw > maxWorldR[slot]) maxWorldR[slot] = dw;
    }

    const out = new Array(total);
    for (let cIdx = 0; cIdx < total; cIdx++) {
      const ids = memberIdsBySlot[cIdx];
      ids.sort();
      out[cIdx] = {
        clusterId: `${groupKey}#${cIdx + 1}`,
        groupKey,
        kind,
        vmFamily,
        origin,
        count: ids.length,
        memberIds: ids,
        isSplit,
        splitIndex: cIdx + 1,
        splitTotal: total,
        center: { gx: centersGx[cIdx], gy: centersGy[cIdx] },
        worldCenter: worldCenters[cIdx],
        radius: maxGridR[cIdx],
        worldRadius: maxWorldR[cIdx],
        accent,
      };
    }
    return out;
  };

  return {
    groupKey,
    addNode,
    getClusterSummaries,
    buildFullClusters,
  };
}

export function computeContestedZones(state, clusters = [], options = {}, _mixedStationsOverride = null) {
  const contestMargin = Math.max(0, sanitizeFinite(options?.contestMargin, 0.75));
  const minClusterMembers = Math.max(1, Math.floor(sanitizeFinite(options?.minClusterMembers, 2)));
  const maxZones = Math.max(0, Math.floor(sanitizeFinite(options?.maxZones, 64)));
  if (maxZones === 0) return [];

  const zones = [];
  const clusterList = Array.isArray(clusters) ? clusters : [];

  // Class A: Rival cluster territory overlap / boundary zones
  for (let i = 0; i < clusterList.length; i++) {
    const a = clusterList[i];
    if (!a || (a.count ?? 0) < minClusterMembers) continue;
    const rA = Math.max(0.45, Number(a.radius) || 0.45);
    for (let j = i + 1; j < clusterList.length; j++) {
      const b = clusterList[j];
      if (!b || a.groupKey === b.groupKey || (b.count ?? 0) < minClusterMembers) continue;
      const rB = Math.max(0.45, Number(b.radius) || 0.45);
      const reach = rA + rB + contestMargin;
      const d = Math.hypot(a.center.gx - b.center.gx, a.center.gy - b.center.gy);
      if (d >= reach) continue;

      const [first, second] = a.clusterId <= b.clusterId ? [a, b] : [b, a];
      const r1 = Math.max(0.45, Number(first.radius) || 0.45);
      const r2 = Math.max(0.45, Number(second.radius) || 0.45);
      const overlapDepth = Math.min(1, Math.max(0, (reach - d) / Math.max(0.5, reach)));
      const balance = (2 * Math.min(first.count, second.count)) / (first.count + second.count);
      const intensity = round4(Math.max(0.0001, Math.min(1, overlapDepth * balance)));

      let gx;
      let gy;
      if (d > 1e-6) {
        const tStart = Math.max(0, d - r2 - contestMargin * 0.5);
        const tEnd = Math.min(d, r1 + contestMargin * 0.5);
        const t = ((tStart + tEnd) * 0.5) / d;
        gx = first.center.gx + (second.center.gx - first.center.gx) * t;
        gy = first.center.gy + (second.center.gy - first.center.gy) * t;
      } else {
        gx = (first.center.gx + second.center.gx) * 0.5;
        gy = (first.center.gy + second.center.gy) * 0.5;
      }

      const world = gridToWorld(gx, gy);
      const zoneRadius = round4(
        Math.max(0.45, Math.min(Math.min(rA, rB), Math.max(0.45, (reach - d) * 0.55))),
      );
      const zoneWorldRadius = Math.round(
        Math.max(360, zoneRadius * ((WAREHOUSE_W + WAREHOUSE_H) * 0.5)),
      );
      const groups = [first.groupKey, second.groupKey].sort();

      zones.push({
        id: `overlap:${first.clusterId}|${second.clusterId}`,
        kind: "cluster-overlap",
        x: round4(gx),
        y: round4(gy),
        center: { gx: round4(gx), gy: round4(gy) },
        worldX: Math.round(world.x),
        worldY: Math.round(world.y),
        worldCenter: { x: Math.round(world.x), y: Math.round(world.y) },
        radius: zoneRadius,
        worldRadius: zoneWorldRadius,
        intensity,
        overlapDepth: round4(overlapDepth),
        balance: round4(balance),
        groups,
        clusterIds: [first.clusterId, second.clusterId],
        rivals: [
          {
            clusterId: first.clusterId,
            groupKey: first.groupKey,
            count: first.count,
            gx: first.center.gx,
            gy: first.center.gy,
            worldX: first.worldCenter.x,
            worldY: first.worldCenter.y,
            accent: first.accent,
          },
          {
            clusterId: second.clusterId,
            groupKey: second.groupKey,
            count: second.count,
            gx: second.center.gx,
            gy: second.center.gy,
            worldX: second.worldCenter.x,
            worldY: second.worldCenter.y,
            accent: second.accent,
          },
        ],
      });
    }
  }

  // Class B: Mixed-group occupied stations (>= 2 distinct groupKeys)
  const pushMixedStation = (sx, sy, countsByGroup, totalOcc) => {
    const distinctGroups = countsByGroup.size;
    if (distinctGroups < 2 || totalOcc < 2) return;
    let entropy = 0;
    for (const c of countsByGroup.values()) {
      const p = c / totalOcc;
      if (p > 0) entropy -= p * Math.log2(p);
    }
    const maxEntropy = Math.log2(distinctGroups);
    const normEntropy = maxEntropy > 0 ? Math.min(1, entropy / maxEntropy) : 0;
    const diversityBoost = Math.min(
      1,
      0.55 + 0.15 * (distinctGroups - 1) + 0.05 * Math.min(6, totalOcc),
    );
    const intensity = round4(Math.max(0.0001, Math.min(1, normEntropy * diversityBoost)));
    const groups = [...countsByGroup.keys()].sort();
    const groupCounts = {};
    for (let i = 0; i < groups.length; i++) {
      groupCounts[groups[i]] = countsByGroup.get(groups[i]);
    }
    const world = stationCenter(sx, sy);

    zones.push({
      id: `mixed:${sx},${sy}`,
      kind: "mixed-station",
      x: sx,
      y: sy,
      stationX: sx,
      stationY: sy,
      center: { gx: sx, gy: sy },
      worldX: world.x,
      worldY: world.y,
      worldCenter: { x: world.x, y: world.y },
      radius: 0.55,
      worldRadius: Math.round(Math.min(WAREHOUSE_W, WAREHOUSE_H) * 0.42),
      intensity,
      entropy: round4(entropy),
      normalizedEntropy: round4(normEntropy),
      groups,
      station: {
        x: sx,
        y: sy,
        occupancy: totalOcc,
        distinctGroups,
        groupCounts,
      },
    });
  };

  if (_mixedStationsOverride) {
    for (const stRec of _mixedStationsOverride.values()) {
      if (stRec.groupCounts && stRec.groupCounts.size >= 2) {
        pushMixedStation(stRec.x, stRec.y, stRec.groupCounts, stRec.occ);
      }
    }
  } else if (state?.stationOccupancy && state?.placements) {
    const occKeys = Object.keys(state.stationOccupancy);
    for (let i = 0; i < occKeys.length; i++) {
      const stKey = occKeys[i];
      const cabIds = state.stationOccupancy[stKey];
      if (!Array.isArray(cabIds) || cabIds.length < 2) continue;
      const countsByGroup = new Map();
      let totalOcc = 0;
      for (let j = 0; j < cabIds.length; j++) {
        const p = getOwn(state.placements, cabIds[j]);
        if (!p) continue;
        const gk = groupKeyFor(p);
        countsByGroup.set(gk, (countsByGroup.get(gk) ?? 0) + 1);
        totalOcc++;
      }
      if (countsByGroup.size >= 2) {
        const comma = stKey.indexOf(",");
        const sx = Number(stKey.slice(0, comma));
        const sy = Number(stKey.slice(comma + 1));
        pushMixedStation(sx, sy, countsByGroup, totalOcc);
      }
    }
  }

  zones.sort((a, b) => b.intensity - a.intensity || (a.id < b.id ? -1 : a.id > b.id ? 1 : 0));
  return zones.length > maxZones ? zones.slice(0, maxZones) : zones;
}

export function computeClusterOverlay(state, options = {}) {
  const opts = resolveOptions(state?.options ?? DEFAULT_PLACEMENT_OPTIONS, options);
  const splitDist = Math.max(0.5, Number(opts.clusterSplitDistance ?? 4.5));
  const sectors = Math.max(4, Math.floor(opts.edgeSectors ?? 12));
  const all = orderedPlacementsOf(state);

  const globalCurveAcc = createEdgeCurveAcc(sectors);
  const originCurveAcc = {
    repo: createEdgeCurveAcc(sectors),
    web: createEdgeCurveAcc(sectors),
  };
  const kindCurveAcc = {
    roc: createEdgeCurveAcc(sectors),
    "custom-wasm": createEdgeCurveAcc(sectors),
    cartridge: createEdgeCurveAcc(sectors),
  };
  const vmCurveAcc = new Map();

  const globalEpiAcc = createEpicenterAcc("global", "#6dffad");
  const originEpiAcc = {
    repo: createEpicenterAcc("repo", "#f5b041"),
    web: createEpicenterAcc("web", "#2dd4bf"),
  };
  const kindEpiAcc = {
    roc: createEpicenterAcc("roc", FAMILY_ACCENT_PALETTE["roc:repo"]),
    "custom-wasm": createEpicenterAcc("custom-wasm", FAMILY_ACCENT_PALETTE["custom-wasm:repo"]),
    cartridge: createEpicenterAcc("cartridge", "#7ce8ff"),
  };
  const vmEpiAcc = new Map();
  const groupEpiAcc = new Map();
  const groupUfs = new Map();

  for (let i = 0; i < all.length; i++) {
    const p = all[i];
    const g = worldToGrid(p.worldPos.x, p.worldPos.y);
    const gk = groupKeyFor(p);

    addPointToEdgeCurveAcc(globalCurveAcc, g.gx, g.gy);
    addPointToEpicenterAcc(globalEpiAcc, g.gx, g.gy);

    const originKey = p.origin === "web" ? "web" : "repo";
    addPointToEdgeCurveAcc(originCurveAcc[originKey], g.gx, g.gy);
    addPointToEpicenterAcc(originEpiAcc[originKey], g.gx, g.gy);

    if (kindCurveAcc[p.kind]) {
      addPointToEdgeCurveAcc(kindCurveAcc[p.kind], g.gx, g.gy);
      addPointToEpicenterAcc(kindEpiAcc[p.kind], g.gx, g.gy);
    }

    if (p.kind === "cartridge" && p.vmFamily) {
      let vc = vmCurveAcc.get(p.vmFamily);
      if (!vc) {
        vc = createEdgeCurveAcc(sectors);
        vmCurveAcc.set(p.vmFamily, vc);
      }
      addPointToEdgeCurveAcc(vc, g.gx, g.gy);

      let ve = vmEpiAcc.get(p.vmFamily);
      if (!ve) {
        ve = createEpicenterAcc(
          p.vmFamily,
          getFamilyAccentColor({ kind: "cartridge", vmFamily: p.vmFamily, origin: "repo" }),
        );
        vmEpiAcc.set(p.vmFamily, ve);
      }
      addPointToEpicenterAcc(ve, g.gx, g.gy);
    }

    let ge = groupEpiAcc.get(gk);
    if (!ge) {
      ge = createEpicenterAcc(gk, p.familyAccent || getFamilyAccentColor(p));
      groupEpiAcc.set(gk, ge);
    }
    addPointToEpicenterAcc(ge, g.gx, g.gy);

    let uf = groupUfs.get(gk);
    if (!uf) {
      uf = createGroupUnionFind(gk, splitDist, p);
      groupUfs.set(gk, uf);
    }
    uf.addNode(p, g.gx, g.gy);
  }

  const clusters = [];
  const sortedGroupKeys = [...groupUfs.keys()].sort();
  for (let i = 0; i < sortedGroupKeys.length; i++) {
    const gk = sortedGroupKeys[i];
    const groupClusters = groupUfs.get(gk).buildFullClusters();
    for (let j = 0; j < groupClusters.length; j++) {
      clusters.push(groupClusters[j]);
    }
  }

  const epicenters = {
    global: finalizeEpicenterAcc(globalEpiAcc),
    byOrigin: {
      repo: finalizeEpicenterAcc(originEpiAcc.repo),
      web: finalizeEpicenterAcc(originEpiAcc.web),
    },
    byKind: {
      roc: finalizeEpicenterAcc(kindEpiAcc.roc),
      "custom-wasm": finalizeEpicenterAcc(kindEpiAcc["custom-wasm"]),
      cartridge: finalizeEpicenterAcc(kindEpiAcc.cartridge),
    },
    byVmFamily: {},
    byGroup: {},
    clusters: clusters.map((c) => ({
      clusterId: c.clusterId,
      groupKey: c.groupKey,
      gx: c.center.gx,
      gy: c.center.gy,
      x: c.worldCenter.x,
      y: c.worldCenter.y,
      count: c.count,
      isSplit: c.isSplit,
      label: c.vmFamily
        ? c.isSplit
          ? `${c.vmFamily} #${c.splitIndex}`
          : c.vmFamily
        : c.isSplit
          ? `${c.groupKey} #${c.splitIndex}`
          : c.groupKey,
      accent: c.accent,
    })),
  };

  const cartCurve = finalizeEdgeCurveAcc(kindCurveAcc.cartridge, false);
  const edgeCurves = {
    global: finalizeEdgeCurveAcc(globalCurveAcc, true),
    byOrigin: {
      repo: finalizeEdgeCurveAcc(originCurveAcc.repo, false),
      web: finalizeEdgeCurveAcc(originCurveAcc.web, false),
    },
    byKind: {
      roc: finalizeEdgeCurveAcc(kindCurveAcc.roc, false),
      "custom-wasm": finalizeEdgeCurveAcc(kindCurveAcc["custom-wasm"], false),
      cartridge: cartCurve,
    },
    byVmFamily: {},
    allCartridges: cartCurve,
  };

  for (const [vm, acc] of vmEpiAcc.entries()) {
    epicenters.byVmFamily[vm] = finalizeEpicenterAcc(acc);
  }
  for (const [vm, acc] of vmCurveAcc.entries()) {
    edgeCurves.byVmFamily[vm] = finalizeEdgeCurveAcc(acc, true);
  }
  for (let i = 0; i < sortedGroupKeys.length; i++) {
    const gk = sortedGroupKeys[i];
    epicenters.byGroup[gk] = finalizeEpicenterAcc(groupEpiAcc.get(gk));
  }

  const contestedZones = computeContestedZones(state, clusters, opts);
  return { clusters, epicenters, edgeCurves, contestedZones };
}

// ---------------------------------------------------------------------------
// Placement Scoring, Mode Selection, Candidate Generation & Slot Choice
// ---------------------------------------------------------------------------

function targetOccupancy(r, opts) {
  const minCluster = Math.max(1, opts.minClusterSize ?? 3);
  const rate = Math.max(0.01, opts.sparsityRate ?? 0.28);
  const exp = Math.max(0.5, opts.sparsityExp ?? 1.15);
  return Math.max(minCluster, Math.min(BANK, Math.round(BANK / (1 + rate * Math.pow(r, exp)))));
}

function selectPlacementMode(totalPlaced, rng, opts) {
  if (totalPlaced < 6) {
    return "origin_seed";
  }
  const weights = opts.modeWeights ?? DEFAULT_PLACEMENT_OPTIONS.modeWeights;
  const entries = [
    ["edge_growth", Math.max(0, weights.edge_growth ?? 0.34)],
    ["infill_small_group", Math.max(0, weights.infill_small_group ?? 0.24)],
    ["join_single_near_edge", Math.max(0, weights.join_single_near_edge ?? 0.16)],
    ["strike_out", Math.max(0, weights.strike_out ?? 0.12)],
    ["interior_infill", Math.max(0, weights.interior_infill ?? 0.10)],
    ["unexpected_outlier", Math.max(0, weights.unexpected_outlier ?? 0.04)],
  ];
  const sum = entries.reduce((acc, [, w]) => acc + w, 0);
  if (sum <= 0) return "edge_growth";
  let roll = rng() * sum;
  for (let i = 0; i < entries.length; i++) {
    roll -= entries[i][1];
    if (roll <= 0) return entries[i][0];
  }
  return entries[entries.length - 1][0];
}

function pickTargetCluster(clusters, groupKey, rng) {
  const groupClusters = clusters.filter((c) => c.groupKey === groupKey);
  if (groupClusters.length === 0) return null;
  if (groupClusters.length === 1) return groupClusters[0];
  const weights = groupClusters.map((c) => Math.pow(c.count, 0.7));
  const total = weights.reduce((a, b) => a + b, 0);
  let r = rng() * total;
  for (let i = 0; i < groupClusters.length; i++) {
    r -= weights[i];
    if (r <= 0) return groupClusters[i];
  }
  return groupClusters[groupClusters.length - 1];
}

function generateCandidates(state, overlay, mode, cab, targetCluster, opts, rng) {
  const map = new Map();
  const add = (x, y) => {
    if (!isValidStation(x, y)) return;
    const k = stationKeyOf(x, y);
    if (map.has(k)) return;
    const occ = (getOwn(state.stationOccupancy, k) ?? []).length;
    if (occ >= BANK) return;
    map.set(k, { x, y, occ });
  };

  if (mode === "origin_seed") {
    for (let x = 0; x <= 2; x++) {
      for (let y = 0; y <= 2; y++) {
        add(x, y);
      }
    }
    return [...map.values()].sort((a, b) => (a.x - b.x) || (a.y - b.y));
  }

  // 1. All currently occupied stations with free slots + immediate neighbors
  const occKeys = Object.keys(state.stationOccupancy).sort();
  for (let i = 0; i < occKeys.length; i++) {
    const [sx, sy] = occKeys[i].split(",").map(Number);
    add(sx, sy);
    if (mode !== "interior_infill") {
      add(sx + 1, sy);
      add(sx, sy + 1);
      add(sx + 1, sy + 1);
      if (sx > 0) add(sx - 1, sy);
      if (sy > 0) add(sx, sy - 1);
    }
  }

  // 2. Frontier stations along the global dynamic edge curve
  const vmShift = cab.kind === "cartridge" ? (opts.vmEdgePush ?? 2.2) : 0;
  const webShift = cab.origin === "web" ? 1.5 : 0;
  const curve = overlay.edgeCurves.global;
  let rOffsetMin = -1.5;
  let rOffsetMax = 2.5;
  if (mode === "strike_out") {
    rOffsetMin = 1.2;
    rOffsetMax = 4.5;
  } else if (mode === "unexpected_outlier") {
    rOffsetMin = 4.0;
    rOffsetMax = 9.5;
  } else if (mode === "interior_infill") {
    rOffsetMin = -4.0;
    rOffsetMax = 0.5;
  }

  for (let k = 0; k < curve.length; k++) {
    const pt = curve[k];
    const baseR = pt.radius + vmShift + webShift;
    const steps = mode === "unexpected_outlier" ? 4 : 3;
    for (let s = 0; s <= steps; s++) {
      const frac = s / steps;
      const r = Math.max(0, baseR + rOffsetMin + frac * (rOffsetMax - rOffsetMin));
      const gx = Math.max(0, Math.round(r * Math.cos(pt.angle)));
      const gy = Math.max(0, Math.round(r * Math.sin(pt.angle)));
      add(gx, gy);
      add(gx + 1, gy);
      add(gx, gy + 1);
    }
  }

  // 3. Stations near target cluster (supports split-cluster joining & same-VM attraction)
  if (targetCluster && mode !== "unexpected_outlier") {
    const cx = Math.max(0, Math.round(targetCluster.center.gx));
    const cy = Math.max(0, Math.round(targetCluster.center.gy));
    const rad = mode === "strike_out" ? 3 : 2;
    for (let dx = -rad; dx <= rad; dx++) {
      for (let dy = -rad; dy <= rad; dy++) {
        add(cx + dx, cy + dy);
      }
    }
  }

  // 4. For unexpected_outlier, also sprinkle a few deterministic surprise spots
  if (mode === "unexpected_outlier") {
    const maxR = curve.reduce((m, p) => Math.max(m, p.radius), 1.5);
    for (let i = 0; i < 10; i++) {
      const angle = rng() * (Math.PI / 2);
      const r = maxR + 4.0 + rng() * 6.5;
      add(Math.max(0, Math.round(r * Math.cos(angle))), Math.max(0, Math.round(r * Math.sin(angle))));
    }
  }

  // Fallback if all nearby stations somehow saturated
  if (map.size === 0) {
    const maxR = Math.ceil(curve.reduce((m, p) => Math.max(m, p.radius), 1)) + 3;
    for (let x = 0; x <= maxR + 2; x++) {
      for (let y = 0; y <= maxR + 2; y++) {
        add(x, y);
        if (map.size >= 32) break;
      }
      if (map.size >= 32) break;
    }
  }

  return [...map.values()].sort((a, b) => (a.x - b.x) || (a.y - b.y));
}

function buildScoringContext(mode, cab, overlay, targetCluster, opts, prebuiltOtherCartClusters = null) {
  const isCart = cab.kind === "cartridge";
  let otherCartClusters = prebuiltOtherCartClusters;
  if (isCart && otherCartClusters === null && overlay.clusters && overlay.clusters.length > 0) {
    const coords = [];
    for (let i = 0; i < overlay.clusters.length; i++) {
      const c = overlay.clusters[i];
      if (c.kind !== "cartridge" || c.vmFamily === cab.vmFamily) continue;
      coords.push(c.center.gx, c.center.gy);
    }
    otherCartClusters = coords;
  }
  const rocEpi = cab.kind === "roc" ? overlay.epicenters.byKind.roc : null;
  const globalCurve = overlay.edgeCurves.global;
  const allCartCurve = isCart ? overlay.edgeCurves.allCartridges : null;
  const majorityCurve =
    cab.origin === "web" && mode !== "origin_seed"
      ? overlay.edgeCurves.byOrigin.repo ?? globalCurve
      : null;

  return {
    mode,
    isCart,
    vmFamily: cab.vmFamily,
    isWeb: cab.origin === "web",
    vmShift: isCart ? opts.vmEdgePush ?? 2.2 : 0,
    clumpW: opts.clumpWeight ?? 1.35,
    sparsityPen: opts.sparsityPenalty ?? 1.6,
    minCluster: Math.max(1, opts.minClusterSize ?? 3),
    sparsityRate: Math.max(0.01, opts.sparsityRate ?? 0.28),
    sparsityExp: Math.max(0.5, opts.sparsityExp ?? 1.15),
    rocMag: opts.rocMagnetism ?? 0.35,
    rocEpi,
    hasTarget: isCart && Boolean(targetCluster) && mode !== "unexpected_outlier",
    targetGx: targetCluster ? targetCluster.center.gx : 0,
    targetGy: targetCluster ? targetCluster.center.gy : 0,
    sameVmScale: (mode === "strike_out" ? 0.45 : 1.0) * (opts.sameVmAttraction ?? 2.4),
    otherVmRepNum: (opts.otherVmRepulsion ?? 1.8) * 1.25,
    otherCartClusters,
    globalCurve,
    allCartCurve,
    majorityCurve,
    orbitStr: opts.webOrbitStrength ?? 1.4,
    edgeRep: opts.webEdgeRepulsion ?? 1.35,
    centerAttr: opts.webCenterAttraction ?? 1.15,
    nudgeWeight: opts.nudgeTetherWeight ?? 0.55,
  };
}

function scoreCandidateScalar(
  gx,
  gy,
  occ,
  r,
  theta,
  cap,
  sameCount,
  otherVmCount,
  sctx,
  nudgeAnchor = null,
) {
  const mode = sctx.mode;
  const dGlobal = signedEdgeDistFromPolar(r, theta, sctx.globalCurve);
  const vmShift = sctx.vmShift;

  // 1. Edge & Mode Force
  let edgeForce = 0;
  if (mode === "origin_seed") {
    const t = r / 1.4;
    edgeForce = 2.4 * Math.exp(-(t * t));
  } else if (mode === "edge_growth") {
    const t = (dGlobal - (0.45 + vmShift)) / 1.65;
    edgeForce = 2.2 * Math.exp(-(t * t));
  } else if (mode === "infill_small_group") {
    const t = (dGlobal - (-0.1 + vmShift * 0.85)) / 2.2;
    edgeForce = 1.6 * Math.exp(-(t * t));
  } else if (mode === "join_single_near_edge") {
    const t = (dGlobal - (0.25 + vmShift * 0.9)) / 1.8;
    edgeForce = 1.8 * Math.exp(-(t * t));
  } else if (mode === "strike_out") {
    const t = (dGlobal - (2.6 + vmShift)) / 1.8;
    edgeForce = 2.5 * Math.exp(-(t * t));
  } else if (mode === "interior_infill") {
    const effD = dGlobal - vmShift * 0.5;
    if (effD < -0.25) {
      edgeForce = 2.1 * Math.exp(effD / 2.6);
    } else {
      edgeForce = -1.2 * Math.abs(effD + 0.25);
    }
  } else if (mode === "unexpected_outlier") {
    const t = (dGlobal - (6.2 + vmShift * 0.6)) / 2.8;
    edgeForce = 2.6 * Math.exp(-(t * t));
  }

  // 2. Clumping & Progressive Sparsity
  let clumpForce = 0;
  let sparsityPenalty = 0;
  if (occ === 1) {
    clumpForce =
      sctx.clumpW *
      (mode === "join_single_near_edge" ? 1.55 : mode === "infill_small_group" ? 1.15 : 0.85);
  } else if (occ === 2) {
    clumpForce = sctx.clumpW * (mode === "infill_small_group" ? 1.55 : 1.15);
  } else if (occ === 0) {
    if (mode === "strike_out" || mode === "unexpected_outlier") {
      clumpForce = 0.85;
    } else if (mode === "infill_small_group" || mode === "join_single_near_edge") {
      clumpForce = -0.65;
    }
  } else if (occ < cap) {
    clumpForce = sctx.clumpW * 0.22;
  }

  if (occ >= cap) {
    sparsityPenalty = -sctx.sparsityPen * (occ - cap + 1);
  }

  // 3. Roc Magnetism
  let rocMagnetism = 0;
  if (sctx.rocEpi) {
    const dx = gx - sctx.rocEpi.gx;
    const dy = gy - sctx.rocEpi.gy;
    rocMagnetism = sctx.rocMag / (1 + Math.sqrt(dx * dx + dy * dy) * 0.25);
  }

  // 4. Same-VM Attraction & Other-VM Repulsion (cartridges only)
  let sameVmAttraction = 0;
  let otherVmRepulsion = 0;
  if (sctx.isCart) {
    if (sctx.hasTarget) {
      const dx = gx - sctx.targetGx;
      const dy = gy - sctx.targetGy;
      sameVmAttraction = sctx.sameVmScale * Math.exp(-Math.sqrt(dx * dx + dy * dy) / 4.2);
    }

    let repSum = 0;
    const otherCoords = sctx.otherCartClusters;
    if (otherCoords) {
      const repNum = sctx.otherVmRepNum;
      for (let i = 0; i < otherCoords.length; i += 2) {
        const dx = gx - otherCoords[i];
        const dy = gy - otherCoords[i + 1];
        repSum += repNum / (Math.sqrt(dx * dx + dy * dy) + 0.85);
      }
    }

    if (sameCount > 0) {
      sameVmAttraction += 0.45 * (sameCount < 3 ? sameCount : 3);
    }
    if (otherVmCount > 0) {
      repSum += 0.9 * (otherVmCount < 3 ? otherVmCount : 3);
    }

    if (sctx.allCartCurve) {
      const dAllCart = signedEdgeDistFromPolar(r, theta, sctx.allCartCurve);
      if (dAllCart < -1.0) {
        const a = Math.abs(dAllCart + 1.0);
        repSum += 0.25 * (a < 2.0 ? a : 2.0);
      }
    }
    otherVmRepulsion = -(repSum < 6.0 ? repSum : 6.0);
  }

  // 5. Web-Published Orbit Force
  let webOrbitForce = 0;
  if (sctx.majorityCurve) {
    const dEdge = signedEdgeDistFromPolar(r, theta, sctx.majorityCurve);
    if (dEdge < 0) {
      webOrbitForce = -(1.25 + Math.abs(dEdge) * 0.65) * sctx.orbitStr;
    } else if (dEdge < 1.5) {
      webOrbitForce = -sctx.edgeRep / (dEdge + 0.45);
    } else {
      const t = (dEdge - 2.6) / 2.2;
      webOrbitForce = sctx.centerAttr * Math.exp(-(t * t));
    }
  }

  // 6. Optional Nudge Tether
  let nudgeTether = 0;
  if (nudgeAnchor) {
    const dx = gx - nudgeAnchor.gx;
    const dy = gy - nudgeAnchor.gy;
    nudgeTether = -sctx.nudgeWeight * Math.sqrt(dx * dx + dy * dy);
  }

  return (
    edgeForce +
    clumpForce +
    sparsityPenalty +
    rocMagnetism +
    sameVmAttraction +
    otherVmRepulsion +
    webOrbitForce +
    nudgeTether
  );
}

function stationCartCounts(state, gx, gy, vmFamily) {
  let sameCount = 0;
  let otherVmCount = 0;
  const stIds = getOwn(state.stationOccupancy, stationKeyOf(gx, gy)) ?? [];
  for (let i = 0; i < stIds.length; i++) {
    const p = getOwn(state.placements, stIds[i]);
    if (!p || p.kind !== "cartridge") continue;
    if (p.vmFamily === vmFamily) sameCount++;
    else otherVmCount++;
  }
  return [sameCount, otherVmCount];
}

function scoreCandidate(cand, mode, cab, overlay, targetCluster, opts, state = null, nudgeAnchor = null) {
  const gx = cand.x;
  const gy = cand.y;
  const r = Math.sqrt(gx * gx + gy * gy);
  const theta = r > 1e-6 ? Math.atan2(gy > 0 ? gy : 0, gx > 0 ? gx : 0) : Math.PI / 4;
  const globalCurve = overlay.edgeCurves.global;
  const dGlobal = signedEdgeDistFromPolar(r, theta, globalCurve);

  // 1. Edge & Mode Force
  const vmShift = cab.kind === "cartridge" ? (opts.vmEdgePush ?? 2.2) : 0;
  let edgeForce = 0;

  if (mode === "origin_seed") {
    const t = r / 1.4;
    edgeForce = 2.4 * Math.exp(-(t * t));
  } else if (mode === "edge_growth") {
    const targetD = 0.45 + vmShift;
    const t = (dGlobal - targetD) / 1.65;
    edgeForce = 2.2 * Math.exp(-(t * t));
  } else if (mode === "infill_small_group") {
    const targetD = -0.1 + vmShift * 0.85;
    const t = (dGlobal - targetD) / 2.2;
    edgeForce = 1.6 * Math.exp(-(t * t));
  } else if (mode === "join_single_near_edge") {
    const targetD = 0.25 + vmShift * 0.9;
    const t = (dGlobal - targetD) / 1.8;
    edgeForce = 1.8 * Math.exp(-(t * t));
  } else if (mode === "strike_out") {
    const targetD = 2.6 + vmShift;
    const t = (dGlobal - targetD) / 1.8;
    edgeForce = 2.5 * Math.exp(-(t * t));
  } else if (mode === "interior_infill") {
    const effD = dGlobal - vmShift * 0.5;
    if (effD < -0.25) {
      edgeForce = 2.1 * Math.exp(effD / 2.6);
    } else {
      edgeForce = -1.2 * Math.abs(effD + 0.25);
    }
  } else if (mode === "unexpected_outlier") {
    const targetD = 6.2 + vmShift * 0.6;
    const t = (dGlobal - targetD) / 2.8;
    edgeForce = 2.6 * Math.exp(-(t * t));
  }

  // 2. Clumping & Progressive Sparsity
  const clumpW = opts.clumpWeight ?? 1.35;
  const cap = targetOccupancy(r, opts);
  let clumpForce = 0;
  let sparsityPenalty = 0;

  if (cand.occ === 1) {
    clumpForce = clumpW * (mode === "join_single_near_edge" ? 1.55 : mode === "infill_small_group" ? 1.15 : 0.85);
  } else if (cand.occ === 2) {
    clumpForce = clumpW * (mode === "infill_small_group" ? 1.55 : 1.15);
  } else if (cand.occ === 0) {
    if (mode === "strike_out" || mode === "unexpected_outlier") {
      clumpForce = 0.85;
    } else if (mode === "infill_small_group" || mode === "join_single_near_edge") {
      clumpForce = -0.65;
    }
  } else if (cand.occ < cap) {
    clumpForce = clumpW * 0.22;
  }

  if (cand.occ >= cap) {
    sparsityPenalty = -(opts.sparsityPenalty ?? 1.6) * (cand.occ - cap + 1);
  }

  // 3. Roc Magnetism
  let rocMagnetism = 0;
  if (cab.kind === "roc" && overlay.epicenters.byKind.roc) {
    const rocEpi = overlay.epicenters.byKind.roc;
    const dx = gx - rocEpi.gx;
    const dy = gy - rocEpi.gy;
    rocMagnetism = (opts.rocMagnetism ?? 0.35) / (1 + Math.sqrt(dx * dx + dy * dy) * 0.25);
  }

  // 4. Same-VM Attraction & Other-VM Repulsion (cartridges only)
  let sameVmAttraction = 0;
  let otherVmRepulsion = 0;
  if (cab.kind === "cartridge") {
    if (targetCluster && mode !== "unexpected_outlier") {
      const dx = gx - targetCluster.center.gx;
      const dy = gy - targetCluster.center.gy;
      const scale = mode === "strike_out" ? 0.45 : 1.0;
      sameVmAttraction = scale * (opts.sameVmAttraction ?? 2.4) * Math.exp(-Math.sqrt(dx * dx + dy * dy) / 4.2);
    }

    let repSum = 0;
    const repNum = (opts.otherVmRepulsion ?? 1.8) * 1.25;
    for (let i = 0; i < overlay.clusters.length; i++) {
      const c = overlay.clusters[i];
      if (c.kind !== "cartridge" || c.vmFamily === cab.vmFamily) continue;
      const dx = gx - c.center.gx;
      const dy = gy - c.center.gy;
      repSum += repNum / (Math.sqrt(dx * dx + dy * dy) + 0.85);
    }
    if (state && cand.occ > 0) {
      const [sameCount, otherVmCount] = stationCartCounts(state, gx, gy, cab.vmFamily);
      if (sameCount > 0) {
        sameVmAttraction += 0.45 * (sameCount < 3 ? sameCount : 3);
      }
      if (otherVmCount > 0) {
        repSum += 0.9 * (otherVmCount < 3 ? otherVmCount : 3);
      }
    }
    if (overlay.edgeCurves.allCartridges) {
      const dAllCart = signedEdgeDistFromPolar(r, theta, overlay.edgeCurves.allCartridges);
      if (dAllCart < -1.0) {
        const a = Math.abs(dAllCart + 1.0);
        repSum += 0.25 * (a < 2.0 ? a : 2.0);
      }
    }
    otherVmRepulsion = -(repSum < 6.0 ? repSum : 6.0);
  }

  // 5. Web-Published Orbit Force (attracted to majority center, pushed away from majority edge)
  let webOrbitForce = 0;
  if (cab.origin === "web" && mode !== "origin_seed") {
    const majorityCurve = overlay.edgeCurves.byOrigin.repo ?? globalCurve;
    const dEdge = signedEdgeDistFromPolar(r, theta, majorityCurve);
    const orbitStr = opts.webOrbitStrength ?? 1.4;
    const edgeRep = opts.webEdgeRepulsion ?? 1.35;
    const centerAttr = opts.webCenterAttraction ?? 1.15;

    if (dEdge < 0) {
      webOrbitForce = -(1.25 + Math.abs(dEdge) * 0.65) * orbitStr;
    } else if (dEdge < 1.5) {
      webOrbitForce = -edgeRep / (dEdge + 0.45);
    } else {
      const t = (dEdge - 2.6) / 2.2;
      webOrbitForce = centerAttr * Math.exp(-(t * t));
    }
  }

  // 6. Optional Nudge Tether (used during shuffleWarehouse mode='nudge')
  let nudgeTether = 0;
  if (nudgeAnchor) {
    const dx = gx - nudgeAnchor.gx;
    const dy = gy - nudgeAnchor.gy;
    nudgeTether = -(opts.nudgeTetherWeight ?? 0.55) * Math.sqrt(dx * dx + dy * dy);
  }

  const total =
    edgeForce +
    clumpForce +
    sparsityPenalty +
    rocMagnetism +
    sameVmAttraction +
    otherVmRepulsion +
    webOrbitForce +
    nudgeTether;

  return {
    total,
    forces: {
      edgeForce: round4(edgeForce),
      clumpForce: round4(clumpForce),
      sparsityPenalty: round4(sparsityPenalty),
      rocMagnetism: round4(rocMagnetism),
      sameVmAttraction: round4(sameVmAttraction),
      otherVmRepulsion: round4(otherVmRepulsion),
      webOrbitForce: round4(webOrbitForce),
      ...(nudgeAnchor ? { nudgeTether: round4(nudgeTether) } : {}),
      total: round4(total),
    },
  };
}

function round4(n) {
  return Math.round(n * 10000) / 10000;
}

const TOP_K = 24;

function isBetterCandidate(scoreA, xA, yA, scoreB, xB, yB) {
  if (scoreA !== scoreB) return scoreA > scoreB;
  if (xA !== xB) return xA < xB;
  return yA < yB;
}

function insertTopK(top, x, y, occ, total) {
  const len = top.length;
  if (len >= TOP_K) {
    const worst = top[TOP_K - 1];
    if (!isBetterCandidate(total, x, y, worst.total, worst.x, worst.y)) return;
  }
  let pos = len < TOP_K ? len : TOP_K - 1;
  while (pos > 0) {
    const prev = top[pos - 1];
    if (isBetterCandidate(total, x, y, prev.total, prev.x, prev.y)) {
      if (pos < TOP_K) top[pos] = prev;
      pos--;
    } else {
      break;
    }
  }
  top[pos] = { x, y, occ, total };
}

function softmaxSampleTop(top, temperature, rng) {
  const temp = Math.max(0.08, temperature ?? 0.72);
  const maxScore = top[0].total;
  const n = top.length;
  const weights = new Float64Array(n);
  let sum = 0;
  for (let i = 0; i < n; i++) {
    const w = Math.exp((top[i].total - maxScore) / temp);
    weights[i] = w;
    sum += w;
  }
  let r = rng() * sum;
  for (let i = 0; i < n; i++) {
    r -= weights[i];
    if (r <= 0) return top[i];
  }
  return top[n - 1];
}

function softmaxSample(scoredCandidates, temperature, rng) {
  const sorted = scoredCandidates
    .slice()
    .sort((a, b) => (b.score.total - a.score.total) || (a.cand.x - b.cand.x) || (a.cand.y - b.cand.y));
  const top = sorted.slice(0, Math.min(TOP_K, sorted.length));
  const temp = Math.max(0.08, temperature ?? 0.72);
  const maxScore = top[0].score.total;
  const weights = top.map((item) => Math.exp((item.score.total - maxScore) / temp));
  const sum = weights.reduce((a, b) => a + b, 0);
  let r = rng() * sum;
  for (let i = 0; i < top.length; i++) {
    r -= weights[i];
    if (r <= 0) return top[i];
  }
  return top[top.length - 1];
}

function chooseSlotFromMask(station, slotMask, layoutFn, rng) {
  const layout = resolveLayoutFn(layoutFn)({ x: station.x, y: station.y });
  let occCount = 0;
  let freeCount = 0;
  let lastOccIdx = -1;
  for (let i = 0; i < BANK; i++) {
    if (slotMask & (1 << i)) {
      occCount++;
      lastOccIdx = i;
    } else {
      freeCount++;
    }
  }
  if (freeCount === 0) {
    throw new Error(`Station (${station.x}, ${station.y}) has no free slots`);
  }
  if (occCount === 0) {
    return Math.floor(rng() * BANK);
  }

  const wantClose = occCount % 3 !== 0;
  const anchorPt = layout[lastOccIdx];
  const ax = anchorPt[0];
  const ay = anchorPt[1];

  let best1Idx = -1;
  let best1D = wantClose ? Infinity : -1;
  let best2Idx = -1;
  let best2D = wantClose ? Infinity : -1;

  for (let i = 0; i < BANK; i++) {
    if (slotMask & (1 << i)) continue;
    const pt = layout[i];
    const d = Math.hypot(pt[0] - ax, pt[1] - ay);
    if (wantClose ? d < best1D : d > best1D) {
      best2Idx = best1Idx;
      best2D = best1D;
      best1Idx = i;
      best1D = d;
    } else if (wantClose ? d < best2D : d > best2D) {
      best2Idx = i;
      best2D = d;
    }
  }

  const poolSize = best2Idx >= 0 ? 2 : 1;
  const pick = Math.floor(rng() * poolSize);
  return pick === 0 ? best1Idx : best2Idx;
}

function chooseSlotInStation(state, station, layoutFn, rng) {
  let slotMask = 0;
  for (let i = 0; i < BANK; i++) {
    if (getOwn(state.occupiedSlots, slotKeyOf(station.x, station.y, i))) {
      slotMask |= 1 << i;
    }
  }
  return chooseSlotFromMask(station, slotMask, layoutFn, rng);
}

// ---------------------------------------------------------------------------
// Core Public API (Interface Contract #1 & #5)
// ---------------------------------------------------------------------------

function resolveChosenClusterId(clusters, gk, placedGrid, splitDist) {
  let chosenClusterId = `${gk}#1`;
  let sameCount = 0;
  let nearest = null;
  let nearestDist = Infinity;
  for (let i = 0; i < clusters.length; i++) {
    const c = clusters[i];
    if (c.groupKey !== gk) continue;
    sameCount++;
    const d = Math.hypot(placedGrid.gx - c.center.gx, placedGrid.gy - c.center.gy);
    if (d < nearestDist) {
      nearestDist = d;
      nearest = c;
    }
  }
  if (sameCount > 0) {
    if (nearest && nearestDist <= splitDist) {
      chosenClusterId = nearest.clusterId;
    } else {
      chosenClusterId = `${gk}#${sameCount + 1}`;
    }
  }
  return chosenClusterId;
}

function buildTelemetry(overlay, mode, targetCluster, chosenClusterId, forces, cab) {
  const relevantEpicenters = {
    global: overlay.epicenters.global,
    repo: overlay.epicenters.byOrigin.repo,
    web: overlay.epicenters.byOrigin.web,
    kind: overlay.epicenters.byKind[cab.kind] ?? null,
    ...(cab.kind === "cartridge" && cab.vmFamily
      ? {
          vmFamily: overlay.epicenters.byVmFamily[cab.vmFamily] ?? null,
          allCartridges: overlay.epicenters.byKind.cartridge ?? null,
        }
      : {}),
    ...(targetCluster
      ? {
          targetCluster: {
            clusterId: targetCluster.clusterId,
            gx: targetCluster.center.gx,
            gy: targetCluster.center.gy,
            x: targetCluster.worldCenter.x,
            y: targetCluster.worldCenter.y,
            count: targetCluster.count,
          },
        }
      : {}),
  };

  return {
    epicenters: relevantEpicenters,
    edgeCurve: overlay.edgeCurves.global,
    clusterId: chosenClusterId,
    forces,
    mode,
  };
}

export function placeNextCabinet(state, cabinet, options = {}) {
  if (!state || typeof state !== "object" || !state.placements) {
    throw new Error("placeNextCabinet requires a valid PlacementState");
  }
  const cab = normalizeCabinetDescriptor(cabinet);
  if (getOwn(state.placements, cab.id)) {
    throw new Error(`Cabinet "${cab.id}" is already placed`);
  }

  const opts = resolveOptions(state.options, options);
  const layoutFn = opts.layoutForStation ?? layoutForStation;
  const reason = options.reason ?? "auto";
  const actor = options.actor ?? "system";
  const timestamp = options.timestamp ?? new Date(0).toISOString();
  const salt = options.salt ? String(options.salt) : "";

  const fingerprint = computeStateFingerprint(state);
  const seedInput = `${opts.seed ?? "warehouse-v1"}:${fingerprint}:${cab.seed}${salt ? ":" + salt : ""}`;
  const seedU32 = mix32(fnv1a32(seedInput));
  const seedStr = `wh1:${seedU32.toString(16).padStart(8, "0")}`;
  const rng = createRng(seedU32);

  const overlay = computeClusterOverlay(state, opts);
  const totalPlaced = state.placementOrder.length;
  const mode = selectPlacementMode(totalPlaced, rng, opts);
  const gk = groupKeyFor(cab);
  const targetCluster = pickTargetCluster(overlay.clusters, gk, rng);

  const candidates = generateCandidates(state, overlay, mode, cab, targetCluster, opts, rng);
  const sctx = buildScoringContext(mode, cab, overlay, targetCluster, opts);
  const top = [];
  for (let i = 0; i < candidates.length; i++) {
    const cand = candidates[i];
    const gx = cand.x;
    const gy = cand.y;
    const r = Math.sqrt(gx * gx + gy * gy);
    const theta = r > 1e-6 ? Math.atan2(gy > 0 ? gy : 0, gx > 0 ? gx : 0) : Math.PI / 4;
    const cap = targetOccupancy(r, opts);
    let sameCount = 0;
    let otherVmCount = 0;
    if (sctx.isCart && cand.occ > 0) {
      [sameCount, otherVmCount] = stationCartCounts(state, gx, gy, cab.vmFamily);
    }
    const total = scoreCandidateScalar(gx, gy, cand.occ, r, theta, cap, sameCount, otherVmCount, sctx);
    insertTopK(top, gx, gy, cand.occ, total);
  }
  const chosenTop = softmaxSampleTop(top, opts.temperature, rng);
  const chosenScore = scoreCandidate(chosenTop, mode, cab, overlay, targetCluster, opts, state);
  const slotIndex = chooseSlotInStation(state, chosenTop, layoutFn, rng);

  const slot = { x: chosenTop.x, y: chosenTop.y, slotIndex };
  const slotOffset = { dx: 0, dy: 0 };
  const worldPos = slotToWorldPos(slot, slotOffset, layoutFn);
  const familyAccent = getFamilyAccentColor(cab);

  const splitDist = Math.max(0.5, Number(opts.clusterSplitDistance ?? 4.5));
  const placedGrid = worldToGrid(worldPos.x, worldPos.y);
  const chosenClusterId = resolveChosenClusterId(overlay.clusters, gk, placedGrid, splitDist);

  const telemetry = buildTelemetry(overlay, mode, targetCluster, chosenClusterId, chosenScore.forces, cab);

  const placement = {
    id: cab.id,
    title: cab.title,
    slot,
    worldPos,
    slotOffset,
    familyAccent,
    kind: cab.kind,
    vmFamily: cab.vmFamily,
    origin: cab.origin,
    isVmHost: cab.isVmHost,
    placedAt: timestamp,
    seed: seedStr,
    telemetry,
  };

  const nextSeq = Math.max(state.historySeq ?? 0, getOwn(state.seqByCabinet, cab.id) ?? 0) + 1;
  const historyEntry = {
    id: cab.id,
    seq: nextSeq,
    timestamp,
    actor,
    reason,
    prevSlot: cloneSlot(options._prevSlot),
    nextSlot: cloneSlot(slot),
    prevWorldPos: cloneWorldPos(options._prevWorldPos),
    nextWorldPos: cloneWorldPos(worldPos),
    prevSlotOffset: cloneSlotOffset(options._prevSlotOffset),
    nextSlotOffset: cloneSlotOffset(slotOffset),
    telemetry: cloneTelemetry(telemetry),
  };

  const stKey = stationKeyOf(slot.x, slot.y);
  const nextPlacements = setInNullMap(state.placements, cab.id, placement);
  const nextOrder = [...state.placementOrder, cab.id];
  const nextOccupiedSlots = setInNullMap(
    state.occupiedSlots,
    slotKeyOf(slot.x, slot.y, slot.slotIndex),
    cab.id,
  );
  const nextStationOccupancy = setInNullMap(
    state.stationOccupancy,
    stKey,
    [...(getOwn(state.stationOccupancy, stKey) ?? []), cab.id],
  );
  const nextHistory = [...state.history, historyEntry];
  const nextSeqByCabinet = setInNullMap(state.seqByCabinet, cab.id, nextSeq);

  const nextState = cloneStateWith(state, {
    placements: nextPlacements,
    placementOrder: nextOrder,
    occupiedSlots: nextOccupiedSlots,
    stationOccupancy: nextStationOccupancy,
    history: nextHistory,
    seqByCabinet: nextSeqByCabinet,
    historySeq: nextSeq,
  });

  return { placement: clonePlacement(placement), historyEntry: cloneHistoryEntry(historyEntry), state: nextState };
}

// ---------------------------------------------------------------------------
// Exact Incremental Placement Session (O(1) overlay & candidate maintenance,
// bit-identical parity with sequential placeNextCabinet)
// ---------------------------------------------------------------------------

const STAMP_DIM = 256;
const STAMP_SHIFT = 8;
const POLAR_SECTORS = 12;
const POLAR_SECTOR_STEP = (Math.PI / 2) / POLAR_SECTORS;
const POLAR_COS_LO = new Float64Array(POLAR_SECTORS);
const POLAR_COS_HI = new Float64Array(POLAR_SECTORS);
const POLAR_SIN_LO = new Float64Array(POLAR_SECTORS);
const POLAR_SIN_HI = new Float64Array(POLAR_SECTORS);
for (let s = 0; s < POLAR_SECTORS; s++) {
  const tLo = s * POLAR_SECTOR_STEP;
  const tHi = (s + 1) * POLAR_SECTOR_STEP;
  POLAR_COS_LO[s] = Math.cos(tHi); // cos is decreasing on [0, PI/2]
  POLAR_COS_HI[s] = Math.cos(tLo);
  POLAR_SIN_LO[s] = Math.sin(tLo); // sin is increasing on [0, PI/2]
  POLAR_SIN_HI[s] = Math.sin(tHi);
}

function intervalDistTo(lo, hi, target) {
  if (hi < target) return target - hi;
  if (lo > target) return lo - target;
  return 0;
}

function computeSectorCurveBounds(curve, outMin, outMax) {
  if (!curve || curve.length === 0) {
    outMin.fill(1.0);
    outMax.fill(1.0);
    return;
  }
  const n = curve.length;
  for (let s = 0; s < POLAR_SECTORS; s++) {
    const tLo = s * POLAR_SECTOR_STEP;
    const tHi = (s + 1) * POLAR_SECTOR_STEP;
    const rLo = sampleEdgeRadius(curve, tLo);
    const rHi = sampleEdgeRadius(curve, tHi);
    let mn = rLo < rHi ? rLo : rHi;
    let mx = rLo > rHi ? rLo : rHi;
    for (let k = 0; k < n; k++) {
      const a = curve[k].angle;
      if (a > tLo && a < tHi) {
        const r = curve[k].radius;
        if (r < mn) mn = r;
        if (r > mx) mx = r;
      }
    }
    outMin[s] = mn;
    outMax[s] = mx;
  }
}

function polarRangeBaseUpperBound(
  sec,
  rMin,
  rMax,
  sctx,
  gMinR,
  gMaxR,
  mMinR,
  mMaxR,
) {
  const dMin = rMin - gMaxR;
  const dMax = rMax - gMinR;
  const mode = sctx.mode;
  const vmShift = sctx.vmShift;

  let edgeMax = 0;
  if (mode === "edge_growth") {
    const g = intervalDistTo(dMin, dMax, 0.45 + vmShift) / 1.65;
    edgeMax = 2.2 * Math.exp(-(g * g));
  } else if (mode === "infill_small_group") {
    const g = intervalDistTo(dMin, dMax, -0.1 + vmShift * 0.85) / 2.2;
    edgeMax = 1.6 * Math.exp(-(g * g));
  } else if (mode === "join_single_near_edge") {
    const g = intervalDistTo(dMin, dMax, 0.25 + vmShift * 0.9) / 1.8;
    edgeMax = 1.8 * Math.exp(-(g * g));
  } else if (mode === "strike_out") {
    const g = intervalDistTo(dMin, dMax, 2.6 + vmShift) / 1.8;
    edgeMax = 2.5 * Math.exp(-(g * g));
  } else if (mode === "unexpected_outlier") {
    const g = intervalDistTo(dMin, dMax, 6.2 + vmShift * 0.6) / 2.8;
    edgeMax = 2.6 * Math.exp(-(g * g));
  } else if (mode === "interior_infill") {
    const effMin = dMin - vmShift * 0.5;
    const effMax = dMax - vmShift * 0.5;
    if (effMax < -0.25) {
      edgeMax = 2.1 * Math.exp(effMax / 2.6);
    } else if (effMin >= -0.25) {
      edgeMax = -1.2 * (effMin + 0.25);
    } else {
      edgeMax = 2.1 * Math.exp(-0.25 / 2.6);
    }
  } else {
    edgeMax = 2.6;
  }

  const xMin = rMin * POLAR_COS_LO[sec];
  const xMax = rMax * POLAR_COS_HI[sec];
  const yMin = rMin * POLAR_SIN_LO[sec];
  const yMax = rMax * POLAR_SIN_HI[sec];

  let rocMax = 0;
  if (sctx.rocEpi) {
    const dx = intervalDistTo(xMin, xMax, sctx.rocEpi.gx);
    const dy = intervalDistTo(yMin, yMax, sctx.rocEpi.gy);
    rocMax = sctx.rocMag / (1 + Math.sqrt(dx * dx + dy * dy) * 0.25);
  }

  let targetVmMax = 0;
  if (sctx.isCart && sctx.hasTarget) {
    const dx = intervalDistTo(xMin, xMax, sctx.targetGx);
    const dy = intervalDistTo(yMin, yMax, sctx.targetGy);
    targetVmMax = sctx.sameVmScale * Math.exp(-Math.sqrt(dx * dx + dy * dy) / 4.2);
  }

  let webMax = 0;
  if (sctx.majorityCurve) {
    const mMin = rMin - mMaxR;
    const mMax = rMax - mMinR;
    if (mMax < 0) {
      webMax = -(1.25 + -mMax * 0.65) * sctx.orbitStr;
    } else if (mMax < 1.5) {
      const rightMax = -sctx.edgeRep / (mMax + 0.45);
      // Account for discontinuity at dEdge = 0 when interval straddles 0
      webMax = mMin < 0 ? Math.max(-1.25 * sctx.orbitStr, rightMax) : rightMax;
    } else if (mMin >= 1.5) {
      const g = intervalDistTo(mMin, mMax, 2.6) / 2.2;
      webMax = sctx.centerAttr * Math.exp(-(g * g));
    } else {
      webMax = sctx.centerAttr;
    }
  }

  return edgeMax + rocMax + targetVmMax + webMax;
}

function polarRangeMinOtherVmRep(sec, rMin, rMax, sctx, repNeededToPrune) {
  const otherCoords = sctx.otherCartClusters;
  if (!otherCoords || otherCoords.length === 0) return 0;
  const xMin = rMin * POLAR_COS_LO[sec];
  const xMax = rMax * POLAR_COS_HI[sec];
  const yMin = rMin * POLAR_SIN_LO[sec];
  const yMax = rMax * POLAR_SIN_HI[sec];
  const repNum = sctx.otherVmRepNum;
  let repMin = 0;
  for (let i = 0; i < otherCoords.length; i += 2) {
    const cx = otherCoords[i];
    const cy = otherCoords[i + 1];
    const dx1 = Math.abs(xMin - cx);
    const dx2 = Math.abs(xMax - cx);
    const dxMax = dx1 > dx2 ? dx1 : dx2;
    const dy1 = Math.abs(yMin - cy);
    const dy2 = Math.abs(yMax - cy);
    const dyMax = dy1 > dy2 ? dy1 : dy2;
    repMin += repNum / (Math.sqrt(dxMax * dxMax + dyMax * dyMax) + 0.85);
    if (repMin >= 6.0) return 6.0;
    if (repMin > repNeededToPrune) return repMin;
  }
  return repMin;
}

function scoreCandidateScalarPruned(
  gx,
  gy,
  occ,
  r,
  theta,
  cap,
  sameCount,
  otherVmCount,
  sctx,
  pruneThreshold,
) {
  const mode = sctx.mode;
  const dGlobal = signedEdgeDistFromPolar(r, theta, sctx.globalCurve);
  const vmShift = sctx.vmShift;

  // 1. Edge & Mode Force
  let edgeForce = 0;
  if (mode === "origin_seed") {
    const t = r / 1.4;
    edgeForce = 2.4 * Math.exp(-(t * t));
  } else if (mode === "edge_growth") {
    const t = (dGlobal - (0.45 + vmShift)) / 1.65;
    edgeForce = 2.2 * Math.exp(-(t * t));
  } else if (mode === "infill_small_group") {
    const t = (dGlobal - (-0.1 + vmShift * 0.85)) / 2.2;
    edgeForce = 1.6 * Math.exp(-(t * t));
  } else if (mode === "join_single_near_edge") {
    const t = (dGlobal - (0.25 + vmShift * 0.9)) / 1.8;
    edgeForce = 1.8 * Math.exp(-(t * t));
  } else if (mode === "strike_out") {
    const t = (dGlobal - (2.6 + vmShift)) / 1.8;
    edgeForce = 2.5 * Math.exp(-(t * t));
  } else if (mode === "interior_infill") {
    const effD = dGlobal - vmShift * 0.5;
    if (effD < -0.25) {
      edgeForce = 2.1 * Math.exp(effD / 2.6);
    } else {
      edgeForce = -1.2 * Math.abs(effD + 0.25);
    }
  } else if (mode === "unexpected_outlier") {
    const t = (dGlobal - (6.2 + vmShift * 0.6)) / 2.8;
    edgeForce = 2.6 * Math.exp(-(t * t));
  }

  // 2. Clumping & Progressive Sparsity
  let clumpForce = 0;
  let sparsityPenalty = 0;
  if (occ === 1) {
    clumpForce =
      sctx.clumpW *
      (mode === "join_single_near_edge" ? 1.55 : mode === "infill_small_group" ? 1.15 : 0.85);
  } else if (occ === 2) {
    clumpForce = sctx.clumpW * (mode === "infill_small_group" ? 1.55 : 1.15);
  } else if (occ === 0) {
    if (mode === "strike_out" || mode === "unexpected_outlier") {
      clumpForce = 0.85;
    } else if (mode === "infill_small_group" || mode === "join_single_near_edge") {
      clumpForce = -0.65;
    }
  } else if (occ < cap) {
    clumpForce = sctx.clumpW * 0.22;
  }

  if (occ >= cap) {
    sparsityPenalty = -sctx.sparsityPen * (occ - cap + 1);
  }

  // 3. Roc Magnetism
  let rocMagnetism = 0;
  if (sctx.rocEpi) {
    const dx = gx - sctx.rocEpi.gx;
    const dy = gy - sctx.rocEpi.gy;
    rocMagnetism = sctx.rocMag / (1 + Math.sqrt(dx * dx + dy * dy) * 0.25);
  }

  // 5. Web-Published Orbit Force (computed before expensive cartridge cluster loop for tighter pruning)
  let webOrbitForce = 0;
  if (sctx.majorityCurve) {
    const dEdge = signedEdgeDistFromPolar(r, theta, sctx.majorityCurve);
    if (dEdge < 0) {
      webOrbitForce = -(1.25 + Math.abs(dEdge) * 0.65) * sctx.orbitStr;
    } else if (dEdge < 1.5) {
      webOrbitForce = -sctx.edgeRep / (dEdge + 0.45);
    } else {
      const t = (dEdge - 2.6) / 2.2;
      webOrbitForce = sctx.centerAttr * Math.exp(-(t * t));
    }
  }

  // 4. Same-VM Attraction & Other-VM Repulsion (cartridges only)
  if (!sctx.isCart) {
    return edgeForce + clumpForce + sparsityPenalty + rocMagnetism + webOrbitForce;
  }

  let sameVmAttraction = 0;
  if (sctx.hasTarget) {
    const dx = gx - sctx.targetGx;
    const dy = gy - sctx.targetGy;
    sameVmAttraction = sctx.sameVmScale * Math.exp(-Math.sqrt(dx * dx + dy * dy) / 4.2);
  }
  if (sameCount > 0) {
    sameVmAttraction += 0.45 * (sameCount < 3 ? sameCount : 3);
  }

  const upperBeforeRep =
    edgeForce + clumpForce + sparsityPenalty + rocMagnetism + sameVmAttraction + webOrbitForce;

  // Exact branch-and-bound: otherVmRepulsion is strictly <= 0 when otherVmRepNum >= 0
  if (upperBeforeRep < pruneThreshold) {
    return -Infinity;
  }

  let repSum = 0;
  if (otherVmCount > 0) {
    repSum += 0.9 * (otherVmCount < 3 ? otherVmCount : 3);
  }
  if (sctx.allCartCurve) {
    const dAllCart = signedEdgeDistFromPolar(r, theta, sctx.allCartCurve);
    if (dAllCart < -1.0) {
      const a = Math.abs(dAllCart + 1.0);
      repSum += 0.25 * (a < 2.0 ? a : 2.0);
    }
  }
  if (upperBeforeRep - (repSum < 6.0 ? repSum : 6.0) < pruneThreshold) {
    return -Infinity;
  }

  const otherCoords = sctx.otherCartClusters;
  if (otherCoords && repSum < 6.0) {
    const repNum = sctx.otherVmRepNum;
    const maxRepAllowed = upperBeforeRep - pruneThreshold;
    for (let i = 0; i < otherCoords.length; i += 2) {
      const dx = gx - otherCoords[i];
      const dy = gy - otherCoords[i + 1];
      repSum += repNum / (Math.sqrt(dx * dx + dy * dy) + 0.85);
      if (repSum >= 6.0) break;
      if (repSum > maxRepAllowed) return -Infinity;
    }
  }

  const otherVmRepulsion = -(repSum < 6.0 ? repSum : 6.0);
  return upperBeforeRep + otherVmRepulsion;
}

export function createIncrementalPlacementSession(initialState = null, options = {}) {
  const baseState = initialState && typeof initialState === "object" && initialState.placements
    ? initialState
    : createPlacementState(options);
  let sessionOpts = resolveOptions(baseState.options ?? DEFAULT_PLACEMENT_OPTIONS, options);
  let sessionSplitDist = Math.max(0.5, Number(sessionOpts.clusterSplitDistance ?? 4.5));
  let sessionSectors = Math.max(4, Math.floor(sessionOpts.edgeSectors ?? 12));
  let capRate = Math.max(0.01, sessionOpts.sparsityRate ?? 0.28);
  let capExp = Math.max(0.5, sessionOpts.sparsityExp ?? 1.15);
  let capMin = Math.max(1, sessionOpts.minClusterSize ?? 3);

  // Cache for fast resolveOptions when caller passes the same options object repeatedly
  let lastCallOptsRef = null;
  let lastResolvedCallOpts = sessionOpts;

  // Internal mutable state copy (never mutates caller's initialState)
  const internalState = {
    version: baseState.version ?? 1,
    options: sessionOpts,
    placements: nullMap(baseState.placements),
    placementOrder: Array.isArray(baseState.placementOrder) ? [...baseState.placementOrder] : [],
    occupiedSlots: nullMap(baseState.occupiedSlots),
    stationOccupancy: Object.create(null),
    history: Array.isArray(baseState.history) ? [...baseState.history] : [],
    seqByCabinet: nullMap(baseState.seqByCabinet),
    historySeq: baseState.historySeq ?? 0,
  };
  if (baseState.stationOccupancy) {
    const stKeys = Object.keys(baseState.stationOccupancy);
    for (let i = 0; i < stKeys.length; i++) {
      internalState.stationOccupancy[stKeys[i]] = [...baseState.stationOccupancy[stKeys[i]]];
    }
  }

  // Incremental fingerprint accumulators
  let fpXor = 0;
  let fpSum = 0;
  let fpCount = 0;

  // Incremental edge curve accumulators
  let globalCurveAcc;
  let originCurveAcc;
  let kindCurveAcc;
  let vmCurveAcc;

  // Incremental epicenter accumulators
  let globalEpiAcc;
  let originEpiAcc;
  let kindEpiAcc;
  let vmEpiAcc;
  let groupEpiAcc;

  // Incremental spatial-hashed Union-Find per groupKey
  let groupUfs;
  let sortedGroupKeysDirty = true;
  let sortedGroupKeys = [];
  let cartClustersVersion = 0;
  let otherCartCoordsCacheVersion = -1;
  const otherCartCoordsCache = new Map();

  // Incremental station records:
  //   globalTier0: rare stations with occ === 1 || occ === 2 (clump targets, typically < 30 total!)
  //   globalTier1: rare stations with 3 <= occ < cap (inner open stations, typically < 20 total!)
  //   polarCellsBySector[sec][b]: 2D polar cells holding ONLY:
  //     t2 (index 0): occ >= 3 && occ >= cap && occ < BANK (capped -> sparsityPenalty <= -sparsityPen)
  //     t3 (index 1): occ === 0 (empty frontier neighbors -> stationSameMax === 0)
  // Keeping rare tier-0/1 stations global drops cell tier upper bounds by 1.5–3.7 full points!
  const stationRecs = new Map();
  const stationGrid = new Array(STAMP_DIM * STAMP_DIM).fill(null);
  const globalTier0 = [];
  const globalTier1 = [];
  const polarCellsBySector = Array.from({ length: POLAR_SECTORS }, () => []);
  const sectorMinShell = new Int32Array(POLAR_SECTORS);
  sectorMinShell.fill(0x7fffffff);
  const sectorMaxShell = new Int32Array(POLAR_SECTORS);
  sectorMaxShell.fill(-1);
  const mixedStations = new Map();
  const vmBitMap = new Map();
  let nextVmBitIdx = 0;
  const getVmBit = (vm) => {
    if (!vm) return 0;
    let bit = vmBitMap.get(vm);
    if (bit === undefined) {
      bit = nextVmBitIdx < 30 ? 1 << nextVmBitIdx++ : 1 << 30;
      vmBitMap.set(vm, bit);
    }
    return bit;
  };

  // Reusable scratch buffers for sector curve bounds
  const gSecMin = new Float64Array(POLAR_SECTORS);
  const gSecMax = new Float64Array(POLAR_SECTORS);
  const mSecMin = new Float64Array(POLAR_SECTORS);
  const mSecMax = new Float64Array(POLAR_SECTORS);
  const acSecMin = new Float64Array(POLAR_SECTORS);
  const acSecMax = new Float64Array(POLAR_SECTORS);

  // Reusable O(1) stamp buffer & zero-allocation top-K scratch buffers
  const seenStamp = new Uint32Array(STAMP_DIM * STAMP_DIM);
  let stampId = 0;
  const topX = new Int32Array(TOP_K);
  const topY = new Int32Array(TOP_K);
  const topOcc = new Int32Array(TOP_K);
  const topScore = new Float64Array(TOP_K);
  const softmaxWeights = new Float64Array(TOP_K);

  // Per-tick hoisted scratch variables (eliminates 50k+ closure allocations per 10x run)
  let tLen = 0;
  let tCandCount = 0;
  let tStamp = 0;
  let tOverflowSeen = null;
  let tSctx = null;
  let tCanPrune = false;
  let tCabVmFamily = null;
  let tIsInterior = false;
  let tCabVmBit = 0;
  let tTier2Base = 0;
  let tTier3Bonus = 0;

  const insertTopTyped = (x, y, occ, total) => {
    const len = tLen;
    if (len >= TOP_K) {
      const ws = topScore[TOP_K - 1];
      if (total < ws) return;
      if (total === ws) {
        const wx = topX[TOP_K - 1];
        if (x > wx || (x === wx && y >= topY[TOP_K - 1])) return;
      }
    }
    let pos = len < TOP_K ? len : TOP_K - 1;
    while (pos > 0) {
      const ps = topScore[pos - 1];
      const better =
        total !== ps
          ? total > ps
          : x !== topX[pos - 1]
            ? x < topX[pos - 1]
            : y < topY[pos - 1];
      if (better) {
        if (pos < TOP_K) {
          topScore[pos] = ps;
          topX[pos] = topX[pos - 1];
          topY[pos] = topY[pos - 1];
          topOcc[pos] = topOcc[pos - 1];
        }
        pos--;
      } else {
        break;
      }
    }
    topScore[pos] = total;
    topX[pos] = x;
    topY[pos] = y;
    topOcc[pos] = occ;
    if (len < TOP_K) tLen = len + 1;
  };

  const softmaxPickTopTyped = (temperature, rng) => {
    const temp = Math.max(0.08, temperature ?? 0.72);
    const maxS = topScore[0];
    const n = tLen;
    let sum = 0;
    for (let i = 0; i < n; i++) {
      const w = Math.exp((topScore[i] - maxS) / temp);
      softmaxWeights[i] = w;
      sum += w;
    }
    let r = rng() * sum;
    let pick = n - 1;
    for (let i = 0; i < n; i++) {
      r -= softmaxWeights[i];
      if (r <= 0) {
        pick = i;
        break;
      }
    }
    return { x: topX[pick], y: topY[pick], occ: topOcc[pick], total: topScore[pick] };
  };

  const coordKey = (x, y) => (x < 65536 && y < 65536 ? x * 65536 + y : `${x},${y}`);

  const computeCapForR = (r, rate, exp, minC) =>
    Math.max(minC, Math.min(BANK, Math.round(BANK / (1 + rate * Math.pow(r, exp)))));

  const tierOfRec = (rec) => {
    if (rec.occ >= BANK) return -1;
    if (rec.occ === 0) return 3;
    if (rec.occ <= 2) return 0;
    return rec.occ < rec.cap ? 1 : 2;
  };

  const getOrCreatePolarCell = (sec, b) => {
    const sectorArr = polarCellsBySector[sec];
    let cell = sectorArr[b];
    if (!cell) {
      cell = { sec, b, t2: [], t3: [], totalCount: 0, vmMask: 0 };
      sectorArr[b] = cell;
      if (b < sectorMinShell[sec]) sectorMinShell[sec] = b;
      if (b > sectorMaxShell[sec]) sectorMaxShell[sec] = b;
    }
    return cell;
  };

  const removeRecFromTier = (rec) => {
    const t = rec.tier;
    if (t < 0) return;
    const idx = rec.tierIdx;
    let arr;
    let cell = null;
    if (t === 0) arr = globalTier0;
    else if (t === 1) arr = globalTier1;
    else {
      cell = polarCellsBySector[rec.sec][rec.rBucket];
      arr = t === 2 ? cell.t2 : cell.t3;
    }
    const last = arr.pop();
    if (idx < arr.length) {
      arr[idx] = last;
      last.tierIdx = idx;
    }
    if (cell) cell.totalCount--;
    rec.tier = -1;
    rec.tierIdx = -1;
  };

  const placeRecInTier = (rec, newTier) => {
    if (rec.tier === newTier) return;
    if (rec.tier >= 0) removeRecFromTier(rec);
    if (newTier < 0) return;
    let arr;
    if (newTier === 0) {
      arr = globalTier0;
    } else if (newTier === 1) {
      arr = globalTier1;
    } else {
      const cell = getOrCreatePolarCell(rec.sec, rec.rBucket);
      arr = newTier === 2 ? cell.t2 : cell.t3;
      cell.totalCount++;
    }
    rec.tier = newTier;
    rec.tierIdx = arr.length;
    arr.push(rec);
  };

  const getOrCreateStationRec = (x, y) => {
    const inGrid = x < STAMP_DIM && y < STAMP_DIM;
    const gridIdx = inGrid ? (x << STAMP_SHIFT) | y : -1;
    let rec = inGrid ? stationGrid[gridIdx] : stationRecs.get(coordKey(x, y));
    if (!rec) {
      const key = coordKey(x, y);
      const r = Math.sqrt(x * x + y * y);
      const theta = r > 1e-6 ? Math.atan2(y, x) : Math.PI / 4;
      const secRaw = Math.floor(theta / POLAR_SECTOR_STEP);
      const sec = secRaw < 0 ? 0 : secRaw >= POLAR_SECTORS ? POLAR_SECTORS - 1 : secRaw;
      rec = {
        key,
        x,
        y,
        r,
        rBucket: Math.floor(r),
        theta,
        sec,
        occ: 0,
        slotMask: 0,
        totalCarts: 0,
        cartByVm: null,
        groupCounts: null,
        capRate: capRate,
        capExp: capExp,
        capMin: capMin,
        cap: computeCapForR(r, capRate, capExp, capMin),
        inFrontier: false,
        tier: -1,
        tierIdx: -1,
      };
      stationRecs.set(key, rec);
      if (inGrid) stationGrid[gridIdx] = rec;
    }
    return rec;
  };

  const getStationCap = (rec, sctx) => {
    if (
      rec.capRate === sctx.sparsityRate &&
      rec.capExp === sctx.sparsityExp &&
      rec.capMin === sctx.minCluster
    ) {
      return rec.cap;
    }
    const c = computeCapForR(rec.r, sctx.sparsityRate, sctx.sparsityExp, sctx.minCluster);
    rec.capRate = sctx.sparsityRate;
    rec.capExp = sctx.sparsityExp;
    rec.capMin = sctx.minCluster;
    rec.cap = c;
    return c;
  };

  const registerFrontierNeighbors = (sx, sy) => {
    const addFrontier = (nx, ny) => {
      if (!isValidStation(nx, ny)) return;
      const nRec = getOrCreateStationRec(nx, ny);
      if (!nRec.inFrontier) {
        nRec.inFrontier = true;
        if (nRec.occ < BANK) {
          placeRecInTier(nRec, tierOfRec(nRec));
        }
      }
    };
    addFrontier(sx, sy);
    addFrontier(sx + 1, sy);
    addFrontier(sx, sy + 1);
    addFrontier(sx + 1, sy + 1);
    if (sx > 0) addFrontier(sx - 1, sy);
    if (sy > 0) addFrontier(sx, sy - 1);
  };

  const rebuildCapTiersIfNeeded = (sctx) => {
    if (
      sctx.sparsityRate === capRate &&
      sctx.sparsityExp === capExp &&
      sctx.minCluster === capMin
    ) {
      return;
    }
    capRate = sctx.sparsityRate;
    capExp = sctx.sparsityExp;
    capMin = sctx.minCluster;
    for (const rec of stationRecs.values()) {
      rec.cap = computeCapForR(rec.r, capRate, capExp, capMin);
      rec.capRate = capRate;
      rec.capExp = capExp;
      rec.capMin = capMin;
      if (rec.inFrontier && rec.occ < BANK) {
        placeRecInTier(rec, tierOfRec(rec));
      }
    }
  };

  const resetCurveAccs = (sectors) => {
    globalCurveAcc = createEdgeCurveAcc(sectors);
    originCurveAcc = {
      repo: createEdgeCurveAcc(sectors),
      web: createEdgeCurveAcc(sectors),
    };
    kindCurveAcc = {
      roc: createEdgeCurveAcc(sectors),
      "custom-wasm": createEdgeCurveAcc(sectors),
      cartridge: createEdgeCurveAcc(sectors),
    };
    vmCurveAcc = new Map();
  };

  const resetEpiAccs = () => {
    globalEpiAcc = createEpicenterAcc("global", "#6dffad");
    originEpiAcc = {
      repo: createEpicenterAcc("repo", "#f5b041"),
      web: createEpicenterAcc("web", "#2dd4bf"),
    };
    kindEpiAcc = {
      roc: createEpicenterAcc("roc", FAMILY_ACCENT_PALETTE["roc:repo"]),
      "custom-wasm": createEpicenterAcc("custom-wasm", FAMILY_ACCENT_PALETTE["custom-wasm:repo"]),
      cartridge: createEpicenterAcc("cartridge", "#7ce8ff"),
    };
    vmEpiAcc = new Map();
    groupEpiAcc = new Map();
  };

  const addPlacementToCurves = (p, gx, gy) => {
    addPointToEdgeCurveAcc(globalCurveAcc, gx, gy);
    const originKey = p.origin === "web" ? "web" : "repo";
    addPointToEdgeCurveAcc(originCurveAcc[originKey], gx, gy);
    if (kindCurveAcc[p.kind]) {
      addPointToEdgeCurveAcc(kindCurveAcc[p.kind], gx, gy);
    }
    if (p.kind === "cartridge" && p.vmFamily) {
      let vc = vmCurveAcc.get(p.vmFamily);
      if (!vc) {
        vc = createEdgeCurveAcc(sessionSectors);
        vmCurveAcc.set(p.vmFamily, vc);
      }
      addPointToEdgeCurveAcc(vc, gx, gy);
    }
  };

  const addPlacementToEpis = (p, gx, gy, gk) => {
    addPointToEpicenterAcc(globalEpiAcc, gx, gy);
    const originKey = p.origin === "web" ? "web" : "repo";
    addPointToEpicenterAcc(originEpiAcc[originKey], gx, gy);
    if (kindEpiAcc[p.kind]) {
      addPointToEpicenterAcc(kindEpiAcc[p.kind], gx, gy);
    }
    if (p.kind === "cartridge" && p.vmFamily) {
      let ve = vmEpiAcc.get(p.vmFamily);
      if (!ve) {
        ve = createEpicenterAcc(
          p.vmFamily,
          getFamilyAccentColor({ kind: "cartridge", vmFamily: p.vmFamily, origin: "repo" }),
        );
        vmEpiAcc.set(p.vmFamily, ve);
      }
      addPointToEpicenterAcc(ve, gx, gy);
    }
    let ge = groupEpiAcc.get(gk);
    if (!ge) {
      ge = createEpicenterAcc(gk, p.familyAccent || getFamilyAccentColor(p));
      groupEpiAcc.set(gk, ge);
    }
    addPointToEpicenterAcc(ge, gx, gy);
  };

  const addPlacementToUf = (p, gx, gy, gk) => {
    let uf = groupUfs.get(gk);
    if (!uf) {
      uf = createGroupUnionFind(gk, sessionSplitDist, p);
      groupUfs.set(gk, uf);
      sortedGroupKeysDirty = true;
    }
    uf.addNode(p, gx, gy);
    if (p.kind === "cartridge") {
      cartClustersVersion++;
    }
  };

  const addPlacementToStations = (p, gk) => {
    const sx = p.slot.x;
    const sy = p.slot.y;
    const rec = getOrCreateStationRec(sx, sy);
    const wasEmpty = rec.occ === 0;
    rec.occ += 1;
    rec.slotMask |= 1 << p.slot.slotIndex;
    if (p.kind === "cartridge") {
      rec.totalCarts += 1;
      if (!rec.cartByVm) rec.cartByVm = new Map();
      rec.cartByVm.set(p.vmFamily, (rec.cartByVm.get(p.vmFamily) ?? 0) + 1);
      getOrCreatePolarCell(rec.sec, rec.rBucket).vmMask |= getVmBit(p.vmFamily);
    }
    if (!rec.groupCounts) rec.groupCounts = new Map();
    rec.groupCounts.set(gk, (rec.groupCounts.get(gk) ?? 0) + 1);
    if (rec.groupCounts.size >= 2) {
      mixedStations.set(rec.key, rec);
    }

    if (wasEmpty) {
      registerFrontierNeighbors(sx, sy);
    }
    rec.inFrontier = true;
    placeRecInTier(rec, tierOfRec(rec));
  };

  const indexPlacementIncremental = (p) => {
    const [h1, h2] = placementFingerprintHashes(p);
    fpXor = (fpXor ^ h1) >>> 0;
    fpSum = (fpSum + h2) >>> 0;
    fpCount += 1;

    const g = worldToGrid(p.worldPos.x, p.worldPos.y);
    const gk = groupKeyFor(p);
    addPlacementToCurves(p, g.gx, g.gy);
    addPlacementToEpis(p, g.gx, g.gy, gk);
    addPlacementToUf(p, g.gx, g.gy, gk);
    addPlacementToStations(p, gk);
  };

  const ensureCurvesForSectors = (sectors) => {
    if (sectors === sessionSectors) return;
    sessionSectors = sectors;
    resetCurveAccs(sectors);
    const all = orderedPlacementsOf(internalState);
    for (let i = 0; i < all.length; i++) {
      const p = all[i];
      const g = worldToGrid(p.worldPos.x, p.worldPos.y);
      addPlacementToCurves(p, g.gx, g.gy);
    }
  };

  const ensureUfsForSplitDist = (splitDist) => {
    if (splitDist === sessionSplitDist) return;
    sessionSplitDist = splitDist;
    groupUfs = new Map();
    sortedGroupKeysDirty = true;
    cartClustersVersion++;
    const all = orderedPlacementsOf(internalState);
    for (let i = 0; i < all.length; i++) {
      const p = all[i];
      const g = worldToGrid(p.worldPos.x, p.worldPos.y);
      addPlacementToUf(p, g.gx, g.gy, groupKeyFor(p));
    }
  };

  // Initialize from initialState
  resetCurveAccs(sessionSectors);
  resetEpiAccs();
  groupUfs = new Map();
  const initialOrdered = orderedPlacementsOf(internalState);
  for (let i = 0; i < initialOrdered.length; i++) {
    indexPlacementIncremental(initialOrdered[i]);
  }

  const getSortedGroupKeys = () => {
    if (sortedGroupKeysDirty) {
      sortedGroupKeys = [...groupUfs.keys()].sort();
      sortedGroupKeysDirty = false;
    }
    return sortedGroupKeys;
  };

  const getOtherCartCoordsForVm = (vmFamily, clusters) => {
    if (otherCartCoordsCacheVersion !== cartClustersVersion) {
      otherCartCoordsCache.clear();
      otherCartCoordsCacheVersion = cartClustersVersion;
    }
    const key = vmFamily ?? "";
    let cached = otherCartCoordsCache.get(key);
    if (cached !== undefined) return cached;
    let count = 0;
    for (let i = 0; i < clusters.length; i++) {
      const c = clusters[i];
      if (c.kind === "cartridge" && c.vmFamily !== vmFamily) count++;
    }
    if (count === 0) {
      cached = null;
    } else {
      cached = new Float64Array(count * 2);
      let idx = 0;
      for (let i = 0; i < clusters.length; i++) {
        const c = clusters[i];
        if (c.kind !== "cartridge" || c.vmFamily === vmFamily) continue;
        cached[idx++] = c.center.gx;
        cached[idx++] = c.center.gy;
      }
    }
    otherCartCoordsCache.set(key, cached);
    return cached;
  };

  const buildLightweightOverlayForCab = (cab, gk) => {
    const isCart = cab.kind === "cartridge";
    let clusters;
    if (isCart) {
      const keys = getSortedGroupKeys();
      clusters = [];
      for (let i = 0; i < keys.length; i++) {
        const list = groupUfs.get(keys[i]).getClusterSummaries();
        for (let j = 0; j < list.length; j++) {
          clusters.push(list[j]);
        }
      }
    } else {
      const uf = groupUfs.get(gk);
      clusters = uf ? uf.getClusterSummaries() : [];
    }

    const epicenters = {
      global: finalizeEpicenterAcc(globalEpiAcc),
      byOrigin: {
        repo: finalizeEpicenterAcc(originEpiAcc.repo),
        web: finalizeEpicenterAcc(originEpiAcc.web),
      },
      byKind: {
        roc: cab.kind === "roc" ? finalizeEpicenterAcc(kindEpiAcc.roc) : null,
        "custom-wasm": cab.kind === "custom-wasm" ? finalizeEpicenterAcc(kindEpiAcc["custom-wasm"]) : null,
        cartridge: isCart ? finalizeEpicenterAcc(kindEpiAcc.cartridge) : null,
      },
      byVmFamily: {},
    };
    if (isCart && cab.vmFamily) {
      const vmEpi = vmEpiAcc.get(cab.vmFamily);
      if (vmEpi) epicenters.byVmFamily[cab.vmFamily] = finalizeEpicenterAcc(vmEpi);
    }

    const cartCurve = isCart ? finalizeEdgeCurveAcc(kindCurveAcc.cartridge, false) : null;
    const edgeCurves = {
      global: finalizeEdgeCurveAcc(globalCurveAcc, true),
      byOrigin: {
        repo: cab.origin === "web" ? finalizeEdgeCurveAcc(originCurveAcc.repo, false) : null,
        web: null,
      },
      byKind: {
        roc: null,
        "custom-wasm": null,
        cartridge: cartCurve,
      },
      allCartridges: cartCurve,
    };
    return { clusters, epicenters, edgeCurves };
  };

  const getOverlay = (callOptions = {}) => {
    const opts =
      callOptions === lastCallOptsRef
        ? lastResolvedCallOpts
        : resolveOptions(sessionOpts, callOptions);
    const splitDist = Math.max(0.5, Number(opts.clusterSplitDistance ?? 4.5));
    const sectors = Math.max(4, Math.floor(opts.edgeSectors ?? 12));
    ensureCurvesForSectors(sectors);
    ensureUfsForSplitDist(splitDist);

    const keys = getSortedGroupKeys();
    const clusters = [];
    for (let i = 0; i < keys.length; i++) {
      const list = groupUfs.get(keys[i]).buildFullClusters();
      for (let j = 0; j < list.length; j++) {
        clusters.push(list[j]);
      }
    }

    const epicenters = {
      global: finalizeEpicenterAcc(globalEpiAcc),
      byOrigin: {
        repo: finalizeEpicenterAcc(originEpiAcc.repo),
        web: finalizeEpicenterAcc(originEpiAcc.web),
      },
      byKind: {
        roc: finalizeEpicenterAcc(kindEpiAcc.roc),
        "custom-wasm": finalizeEpicenterAcc(kindEpiAcc["custom-wasm"]),
        cartridge: finalizeEpicenterAcc(kindEpiAcc.cartridge),
      },
      byVmFamily: {},
      byGroup: {},
      clusters: clusters.map((c) => ({
        clusterId: c.clusterId,
        groupKey: c.groupKey,
        gx: c.center.gx,
        gy: c.center.gy,
        x: c.worldCenter.x,
        y: c.worldCenter.y,
        count: c.count,
        isSplit: c.isSplit,
        label: c.vmFamily
          ? c.isSplit
            ? `${c.vmFamily} #${c.splitIndex}`
            : c.vmFamily
          : c.isSplit
            ? `${c.groupKey} #${c.splitIndex}`
            : c.groupKey,
        accent: c.accent,
      })),
    };

    const cartCurve = finalizeEdgeCurveAcc(kindCurveAcc.cartridge, false);
    const edgeCurves = {
      global: finalizeEdgeCurveAcc(globalCurveAcc, true),
      byOrigin: {
        repo: finalizeEdgeCurveAcc(originCurveAcc.repo, false),
        web: finalizeEdgeCurveAcc(originCurveAcc.web, false),
      },
      byKind: {
        roc: finalizeEdgeCurveAcc(kindCurveAcc.roc, false),
        "custom-wasm": finalizeEdgeCurveAcc(kindCurveAcc["custom-wasm"], false),
        cartridge: cartCurve,
      },
      byVmFamily: {},
      allCartridges: cartCurve,
    };

    for (const [vm, acc] of vmEpiAcc.entries()) {
      epicenters.byVmFamily[vm] = finalizeEpicenterAcc(acc);
    }
    for (const [vm, acc] of vmCurveAcc.entries()) {
      edgeCurves.byVmFamily[vm] = finalizeEdgeCurveAcc(acc, true);
    }
    for (let i = 0; i < keys.length; i++) {
      const gk = keys[i];
      epicenters.byGroup[gk] = finalizeEpicenterAcc(groupEpiAcc.get(gk));
    }

    const contestedZones = computeContestedZones(internalState, clusters, opts, mixedStations);
    return { clusters, epicenters, edgeCurves, contestedZones };
  };

  const considerRec = (rec) => {
    const x = rec.x;
    const y = rec.y;
    if (x < STAMP_DIM && y < STAMP_DIM) {
      const sIdx = (x << STAMP_SHIFT) | y;
      if (seenStamp[sIdx] === tStamp) return;
      seenStamp[sIdx] = tStamp;
    } else {
      if (!tOverflowSeen) tOverflowSeen = new Set();
      if (tOverflowSeen.has(rec.key)) return;
      tOverflowSeen.add(rec.key);
    }
    const occ = rec.occ;
    if (occ >= BANK) return;
    tCandCount++;
    const sctx = tSctx;
    const cap = occ > 0 ? getStationCap(rec, sctx) : 1;
    let sameCount = 0;
    let otherVmCount = 0;
    if (sctx.isCart && occ > 0 && rec.totalCarts > 0) {
      sameCount = rec.cartByVm ? rec.cartByVm.get(tCabVmFamily) ?? 0 : 0;
      otherVmCount = rec.totalCarts - sameCount;
    }
    const pruneThreshold =
      tCanPrune && tLen >= TOP_K ? topScore[TOP_K - 1] - 1e-12 : -Infinity;
    const total = scoreCandidateScalarPruned(
      x,
      y,
      occ,
      rec.r,
      rec.theta,
      cap,
      sameCount,
      otherVmCount,
      sctx,
      pruneThreshold,
    );
    if (total === -Infinity) return;
    insertTopTyped(x, y, occ, total);
  };

  const considerCoords = (x, y) => {
    if (!isValidStation(x, y)) return;
    let rec;
    if (x < STAMP_DIM && y < STAMP_DIM) {
      const sIdx = (x << STAMP_SHIFT) | y;
      if (seenStamp[sIdx] === tStamp) return;
      seenStamp[sIdx] = tStamp;
      rec = stationGrid[sIdx];
    } else {
      const ck = coordKey(x, y);
      if (!tOverflowSeen) tOverflowSeen = new Set();
      if (tOverflowSeen.has(ck)) return;
      tOverflowSeen.add(ck);
      rec = stationRecs.get(ck);
    }
    const occ = rec ? rec.occ : 0;
    if (occ >= BANK) return;
    tCandCount++;
    const sctx = tSctx;
    let r;
    let theta;
    let cap;
    let sameCount = 0;
    let otherVmCount = 0;
    if (rec) {
      r = rec.r;
      theta = rec.theta;
      cap = occ > 0 ? getStationCap(rec, sctx) : 1;
      if (sctx.isCart && occ > 0 && rec.totalCarts > 0) {
        sameCount = rec.cartByVm ? rec.cartByVm.get(tCabVmFamily) ?? 0 : 0;
        otherVmCount = rec.totalCarts - sameCount;
      }
    } else {
      r = Math.sqrt(x * x + y * y);
      theta = r > 1e-6 ? Math.atan2(y, x) : Math.PI / 4;
      cap = 1; // occ === 0 never triggers occ < cap or occ >= cap (minCluster >= 1)
    }
    const pruneThreshold =
      tCanPrune && tLen >= TOP_K ? topScore[TOP_K - 1] - 1e-12 : -Infinity;
    const total = scoreCandidateScalarPruned(
      x,
      y,
      occ,
      r,
      theta,
      cap,
      sameCount,
      otherVmCount,
      sctx,
      pruneThreshold,
    );
    if (total === -Infinity) return;
    insertTopTyped(x, y, occ, total);
  };

  const visitCell = (sec, b, cell, gMin, gMax, mMin, mMax, acMin) => {
    const t2 = cell.t2;
    const t3 = cell.t3;
    const has2 = t2.length > 0;
    const has3 = !tIsInterior && t3.length > 0;
    if (!has2 && !has3) return;

    const sctx = tSctx;
    if (tCanPrune && tLen >= TOP_K) {
      const sameBonus = sctx.isCart && (cell.vmMask & tCabVmBit) !== 0 ? 1.35 : 0;
      const t2Bonus = tTier2Base + sameBonus;
      const cellTierMax =
        has2 && has3 ? (t2Bonus > tTier3Bonus ? t2Bonus : tTier3Bonus) : has2 ? t2Bonus : tTier3Bonus;

      const threshold = topScore[TOP_K - 1] - 1e-12;
      const baseUb = polarRangeBaseUpperBound(sec, b, b + 1, sctx, gMin, gMax, mMin, mMax);
      if (baseUb + cellTierMax < threshold) return;

      let effBaseUb = baseUb;
      if (sctx.isCart) {
        let repMin = 0;
        if (sctx.allCartCurve) {
          const dAllMax = b + 1 - acMin;
          if (dAllMax < -1.0) {
            const a = -(dAllMax + 1.0);
            repMin = 0.25 * (a < 2.0 ? a : 2.0);
          }
        }
        const repNeeded = baseUb + cellTierMax - threshold;
        if (repMin <= repNeeded) {
          repMin += polarRangeMinOtherVmRep(sec, b, b + 1, sctx, repNeeded - repMin);
          if (repMin > 6.0) repMin = 6.0;
        }
        effBaseUb = baseUb - repMin;
        if (effBaseUb + cellTierMax < threshold) return;
      }

      if (has3 && effBaseUb + tTier3Bonus >= threshold) {
        for (let i = 0; i < t3.length; i++) considerRec(t3[i]);
      }
      if (has2 && effBaseUb + t2Bonus >= (tLen >= TOP_K ? topScore[TOP_K - 1] - 1e-12 : -Infinity)) {
        for (let i = 0; i < t2.length; i++) considerRec(t2[i]);
      }
    } else {
      for (let i = 0; i < t2.length; i++) considerRec(t2[i]);
      if (has3) {
        for (let i = 0; i < t3.length; i++) considerRec(t3[i]);
      }
    }
  };

  const placeNext = (cabinet, callOptions = null) => {
    const cab = normalizeCabinetDescriptor(cabinet);
    if (getOwn(internalState.placements, cab.id)) {
      throw new Error(`Cabinet "${cab.id}" is already placed`);
    }

    let opts;
    if (!callOptions) {
      opts = sessionOpts;
    } else if (callOptions === lastCallOptsRef) {
      opts = lastResolvedCallOpts;
    } else {
      opts = resolveOptions(sessionOpts, callOptions);
      lastCallOptsRef = callOptions;
      lastResolvedCallOpts = opts;
    }

    const splitDist = Math.max(0.5, Number(opts.clusterSplitDistance ?? 4.5));
    const sectors = Math.max(4, Math.floor(opts.edgeSectors ?? 12));
    ensureCurvesForSectors(sectors);
    ensureUfsForSplitDist(splitDist);

    const layoutFn = opts.layoutForStation ?? layoutForStation;
    const reason = callOptions?.reason ?? "auto";
    const actor = callOptions?.actor ?? "system";
    const timestamp = callOptions?.timestamp ?? new Date(0).toISOString();
    const salt = callOptions?.salt ? String(callOptions.salt) : "";

    const fingerprint = finalizeFingerprint(fpXor, fpSum, fpCount);
    const seedInput = `${opts.seed ?? "warehouse-v1"}:${fingerprint}:${cab.seed}${salt ? ":" + salt : ""}`;
    const seedU32 = mix32(fnv1a32(seedInput));
    const seedStr = `wh1:${seedU32.toString(16).padStart(8, "0")}`;
    const rng = createRng(seedU32);

    const gk = groupKeyFor(cab);
    const overlay = buildLightweightOverlayForCab(cab, gk);

    const totalPlaced = internalState.placementOrder.length;
    const mode = selectPlacementMode(totalPlaced, rng, opts);
    const targetCluster = pickTargetCluster(overlay.clusters, gk, rng);
    const otherCartCoords =
      cab.kind === "cartridge" ? getOtherCartCoordsForVm(cab.vmFamily, overlay.clusters) : null;
    const sctx = buildScoringContext(mode, cab, overlay, targetCluster, opts, otherCartCoords);
    rebuildCapTiersIfNeeded(sctx);

    const canPrune =
      sctx.clumpW >= 0 &&
      sctx.sparsityPen >= 0 &&
      sctx.rocMag >= 0 &&
      sctx.sameVmScale >= 0 &&
      sctx.otherVmRepNum >= 0 &&
      sctx.orbitStr >= 0 &&
      sctx.edgeRep >= 0 &&
      sctx.centerAttr >= 0;

    // Candidate generation + exact scalar scoring into pre-allocated top-24 TypedArrays
    stampId = (stampId + 1) >>> 0;
    if (stampId === 0) {
      seenStamp.fill(0);
      stampId = 1;
    }
    tStamp = stampId;
    tOverflowSeen = null;
    tLen = 0;
    tCandCount = 0;
    tSctx = sctx;
    tCanPrune = canPrune;
    tCabVmFamily = cab.vmFamily;

    if (mode === "origin_seed") {
      for (let x = 0; x <= 2; x++) {
        for (let y = 0; y <= 2; y++) {
          considerCoords(x, y);
        }
      }
    } else {
      // Evaluate highest-scoring neighborhoods FIRST so top-24 threshold starts high immediately:
      // 3. Stations near target cluster (gives immediate high sameVmAttraction threshold for cartridges!)
      if (targetCluster && mode !== "unexpected_outlier") {
        const cx = Math.max(0, Math.round(targetCluster.center.gx));
        const cy = Math.max(0, Math.round(targetCluster.center.gy));
        const rad = mode === "strike_out" ? 3 : 2;
        for (let dx = -rad; dx <= rad; dx++) {
          for (let dy = -rad; dy <= rad; dy++) {
            considerCoords(cx + dx, cy + dy);
          }
        }
      }

      // 1a. Scan tiny globalTier0 (occ=1..2) and globalTier1 (3<=occ<cap) early
      for (let i = 0; i < globalTier0.length; i++) considerRec(globalTier0[i]);
      for (let i = 0; i < globalTier1.length; i++) considerRec(globalTier1[i]);

      // 2. Frontier stations along the global dynamic edge curve
      // Evaluate peak middle steps (s=1,2) and sectors near targetCluster first so top-24
      // reaches maximum early and prunes remaining candidates before the other-VM loop.
      const vmShift = cab.kind === "cartridge" ? (opts.vmEdgePush ?? 2.2) : 0;
      const webShift = cab.origin === "web" ? 1.5 : 0;
      const curve = overlay.edgeCurves.global;
      let rOffsetMin = -1.5;
      let rOffsetMax = 2.5;
      if (mode === "strike_out") {
        rOffsetMin = 1.2;
        rOffsetMax = 4.5;
      } else if (mode === "unexpected_outlier") {
        rOffsetMin = 4.0;
        rOffsetMax = 9.5;
      } else if (mode === "interior_infill") {
        rOffsetMin = -4.0;
        rOffsetMax = 0.5;
      }

      const steps = mode === "unexpected_outlier" ? 4 : 3;
      const cosK = globalCurveAcc.cosK;
      const sinK = globalCurveAcc.sinK;
      const rSpan = rOffsetMax - rOffsetMin;
      const nCurve = curve.length;
      const stepOrder = steps === 4 ? [2, 1, 3, 0, 4] : [1, 2, 0, 3];
      let startK = 0;
      if (sctx.hasTarget && nCurve > 0) {
        const tTheta = Math.atan2(sctx.targetGy > 0 ? sctx.targetGy : 0, sctx.targetGx > 0 ? sctx.targetGx : 0);
        startK = Math.max(0, Math.min(nCurve - 1, Math.floor((tTheta / (Math.PI / 2)) * nCurve)));
      }
      for (let so = 0; so <= steps; so++) {
        const frac = stepOrder[so] / steps;
        const rOff = rOffsetMin + frac * rSpan;
        for (let ki = 0; ki < nCurve; ki++) {
          const k = (startK + ki) % nCurve;
          const rad = curve[k].radius + vmShift + webShift + rOff;
          const clampedRad = rad > 0 ? rad : 0;
          const gx = Math.round(clampedRad * cosK[k]);
          const gy = Math.round(clampedRad * sinK[k]);
          const cgx = gx > 0 ? gx : 0;
          const cgy = gy > 0 ? gy : 0;
          considerCoords(cgx, cgy);
          considerCoords(cgx + 1, cgy);
          considerCoords(cgx, cgy + 1);
        }
      }

      // 4. Unexpected outlier spots (consumes rng() identically to generateCandidates)
      if (mode === "unexpected_outlier") {
        let maxR = 1.5;
        for (let k = 0; k < curve.length; k++) {
          if (curve[k].radius > maxR) maxR = curve[k].radius;
        }
        for (let i = 0; i < 10; i++) {
          const angle = rng() * (Math.PI / 2);
          const rad = maxR + 4.0 + rng() * 6.5;
          considerCoords(
            Math.max(0, Math.round(rad * Math.cos(angle))),
            Math.max(0, Math.round(rad * Math.sin(angle))),
          );
        }
      }

      // 1b. Exact O(1) analytical radial window + tight 8-shell super-block + t2/t3 branch-and-bound
      computeSectorCurveBounds(curve, gSecMin, gSecMax);
      if (sctx.majorityCurve) {
        computeSectorCurveBounds(sctx.majorityCurve, mSecMin, mSecMax);
      }
      if (sctx.allCartCurve) {
        computeSectorCurveBounds(sctx.allCartCurve, acSecMin, acSecMax);
      }
      const isInterior = mode === "interior_infill";
      tIsInterior = isInterior;
      tCabVmBit = sctx.isCart ? getVmBit(cab.vmFamily) : 0;
      const stationSameMax = sctx.isCart ? 1.35 : 0;
      tTier2Base = -sctx.sparsityPen;
      tTier3Bonus =
        mode === "strike_out" || mode === "unexpected_outlier"
          ? 0.85
          : mode === "infill_small_group" || mode === "join_single_near_edge"
            ? -0.65
            : 0;
      const maxCellTierAll = isInterior
        ? tTier2Base + stationSameMax
        : Math.max(tTier2Base + stationSameMax, tTier3Bonus);
      const baseNonEdgeWithoutTarget =
        maxCellTierAll +
        (sctx.rocEpi ? sctx.rocMag : 0) +
        (sctx.majorityCurve ? sctx.centerAttr : 0);

      let gPeak = 0;
      let gTargetD = 0;
      let gWidth = 0;
      if (mode === "edge_growth") {
        gPeak = 2.2;
        gTargetD = 0.45 + vmShift;
        gWidth = 1.65;
      } else if (mode === "infill_small_group") {
        gPeak = 1.6;
        gTargetD = -0.1 + vmShift * 0.85;
        gWidth = 2.2;
      } else if (mode === "join_single_near_edge") {
        gPeak = 1.8;
        gTargetD = 0.25 + vmShift * 0.9;
        gWidth = 1.8;
      } else if (mode === "strike_out") {
        gPeak = 2.5;
        gTargetD = 2.6 + vmShift;
        gWidth = 1.8;
      } else if (mode === "unexpected_outlier") {
        gPeak = 2.6;
        gTargetD = 6.2 + vmShift * 0.6;
        gWidth = 2.8;
      }
      const interiorPeak = 2.1 * Math.exp(-0.25 / 2.6);

      for (let sec = 0; sec < POLAR_SECTORS; sec++) {
        let bLo = sectorMinShell[sec];
        let bHi = sectorMaxShell[sec];
        if (bHi < bLo) continue;

        const sectorCells = polarCellsBySector[sec];
        const gMin = gSecMin[sec];
        const gMax = gSecMax[sec];
        const mMin = mSecMin[sec];
        const mMax = mSecMax[sec];
        const acMin = acSecMin[sec];

        // Analytical O(1) radial shell window with exact per-sector targetCluster bound
        if (canPrune && tLen >= TOP_K) {
          let secTargetMax = 0;
          if (sctx.isCart && sctx.hasTarget) {
            const xMin = bLo * POLAR_COS_LO[sec];
            const xMax = (bHi + 1) * POLAR_COS_HI[sec];
            const yMin = bLo * POLAR_SIN_LO[sec];
            const yMax = (bHi + 1) * POLAR_SIN_HI[sec];
            const dx = intervalDistTo(xMin, xMax, sctx.targetGx);
            const dy = intervalDistTo(yMin, yMax, sctx.targetGy);
            secTargetMax = sctx.sameVmScale * Math.exp(-Math.sqrt(dx * dx + dy * dy) / 4.2);
          }
          const threshold = topScore[TOP_K - 1] - 1e-12;
          const reqEdge = threshold - (baseNonEdgeWithoutTarget + secTargetMax);
          if (reqEdge > 0) {
            if (gPeak > 0) {
              if (reqEdge > gPeak) continue;
              const maxGap = gWidth * Math.sqrt(Math.log(gPeak / reqEdge)) + 1e-6;
              const wLo = Math.floor(gMin + gTargetD - maxGap - 1);
              const wHi = Math.ceil(gMax + gTargetD + maxGap);
              if (wLo > bLo) bLo = wLo;
              if (wHi < bHi) bHi = wHi;
            } else if (isInterior) {
              if (reqEdge > interiorPeak) continue;
              const wLo = Math.floor(gMin + vmShift * 0.5 + 2.6 * Math.log(reqEdge / 2.1) - 1);
              const wHi = Math.ceil(gMax + vmShift * 0.5 - 0.25);
              if (wLo > bLo) bLo = wLo;
              if (wHi < bHi) bHi = wHi;
            }
            if (bHi < bLo) continue;
          }
        }

        // Tight 8-shell radial super-block pruning when range is wide
        if (canPrune && tLen >= TOP_K && bHi - bLo >= 8) {
          for (let cHi = bHi; cHi >= bLo; cHi -= 8) {
            const cLo = cHi - 7 > bLo ? cHi - 7 : bLo;
            let blkHas2 = false;
            let blkHas3 = false;
            let blkVmMask = 0;
            for (let b = cHi; b >= cLo; b--) {
              const c = sectorCells[b];
              if (c && c.totalCount > 0) {
                if (c.t2.length > 0) blkHas2 = true;
                if (!isInterior && c.t3.length > 0) blkHas3 = true;
                blkVmMask |= c.vmMask;
              }
            }
            if (!blkHas2 && !blkHas3) continue;

            const blkSame = sctx.isCart && (blkVmMask & tCabVmBit) !== 0 ? 1.35 : 0;
            const blkT2 = tTier2Base + blkSame;
            const blkTierMax =
              blkHas2 && blkHas3 ? (blkT2 > tTier3Bonus ? blkT2 : tTier3Bonus) : blkHas2 ? blkT2 : tTier3Bonus;

            const threshold = topScore[TOP_K - 1] - 1e-12;
            const blockUb = polarRangeBaseUpperBound(sec, cLo, cHi + 1, sctx, gMin, gMax, mMin, mMax);
            if (blockUb + blkTierMax < threshold) continue;
            if (sctx.isCart) {
              let repMin = 0;
              if (sctx.allCartCurve) {
                const dAllMax = cHi + 1 - acMin;
                if (dAllMax < -1.0) {
                  const a = -(dAllMax + 1.0);
                  repMin = 0.25 * (a < 2.0 ? a : 2.0);
                }
              }
              const repNeeded = blockUb + blkTierMax - threshold;
              if (repMin <= repNeeded) {
                repMin += polarRangeMinOtherVmRep(sec, cLo, cHi + 1, sctx, repNeeded - repMin);
                if (repMin > 6.0) repMin = 6.0;
              }
              if (blockUb - repMin + blkTierMax < threshold) continue;
            }
            for (let b = cHi; b >= cLo; b--) {
              const cell = sectorCells[b];
              if (cell && cell.totalCount > 0) {
                visitCell(sec, b, cell, gMin, gMax, mMin, mMax, acMin);
              }
            }
          }
        } else {
          for (let b = bHi; b >= bLo; b--) {
            const cell = sectorCells[b];
            if (cell && cell.totalCount > 0) {
              visitCell(sec, b, cell, gMin, gMax, mMin, mMax, acMin);
            }
          }
        }
      }

      // Fallback if all nearby stations saturated
      if (tCandCount === 0) {
        let maxR = 1;
        for (let k = 0; k < curve.length; k++) {
          if (curve[k].radius > maxR) maxR = curve[k].radius;
        }
        const lim = Math.ceil(maxR) + 5;
        for (let x = 0; x <= lim && tCandCount < 32; x++) {
          for (let y = 0; y <= lim && tCandCount < 32; y++) {
            considerCoords(x, y);
          }
        }
      }
    }

    const chosenTop = softmaxPickTopTyped(opts.temperature, rng);
    const chosenScore = scoreCandidate(chosenTop, mode, cab, overlay, targetCluster, opts, internalState);
    const chosenRec =
      chosenTop.x < STAMP_DIM && chosenTop.y < STAMP_DIM
        ? stationGrid[(chosenTop.x << STAMP_SHIFT) | chosenTop.y]
        : stationRecs.get(coordKey(chosenTop.x, chosenTop.y));
    const slotIndex = chooseSlotFromMask(chosenTop, chosenRec ? chosenRec.slotMask : 0, layoutFn, rng);

    const slot = { x: chosenTop.x, y: chosenTop.y, slotIndex };
    const slotOffset = { dx: 0, dy: 0 };
    const worldPos = slotToWorldPos(slot, slotOffset, layoutFn);
    const familyAccent = getFamilyAccentColor(cab);

    const placedGrid = worldToGrid(worldPos.x, worldPos.y);
    const chosenClusterId = resolveChosenClusterId(overlay.clusters, gk, placedGrid, splitDist);
    const telemetry = buildTelemetry(overlay, mode, targetCluster, chosenClusterId, chosenScore.forces, cab);

    const placement = {
      id: cab.id,
      title: cab.title,
      slot,
      worldPos,
      slotOffset,
      familyAccent,
      kind: cab.kind,
      vmFamily: cab.vmFamily,
      origin: cab.origin,
      isVmHost: cab.isVmHost,
      placedAt: timestamp,
      seed: seedStr,
      telemetry,
    };

    const nextSeq = Math.max(internalState.historySeq ?? 0, getOwn(internalState.seqByCabinet, cab.id) ?? 0) + 1;
    const historyEntry = {
      id: cab.id,
      seq: nextSeq,
      timestamp,
      actor,
      reason,
      prevSlot: cloneSlot(callOptions?._prevSlot),
      nextSlot: cloneSlot(slot),
      prevWorldPos: cloneWorldPos(callOptions?._prevWorldPos),
      nextWorldPos: cloneWorldPos(worldPos),
      prevSlotOffset: cloneSlotOffset(callOptions?._prevSlotOffset),
      nextSlotOffset: cloneSlotOffset(slotOffset),
      telemetry,
    };

    // In-place internal state mutation (zero O(N) cloning)
    const stKey = stationKeyOf(slot.x, slot.y);
    internalState.placements[cab.id] = placement;
    internalState.placementOrder.push(cab.id);
    internalState.occupiedSlots[slotKeyOf(slot.x, slot.y, slot.slotIndex)] = cab.id;
    let occList = getOwn(internalState.stationOccupancy, stKey);
    if (!occList) {
      occList = [];
      internalState.stationOccupancy[stKey] = occList;
    }
    occList.push(cab.id);
    internalState.history.push(historyEntry);
    internalState.seqByCabinet[cab.id] = nextSeq;
    internalState.historySeq = nextSeq;

    // O(1) incremental index updates
    indexPlacementIncremental(placement);

    return { placement, historyEntry, state: internalState };
  };

  const getState = () => internalState;

  const snapshot = () => {
    const stationOccCopy = Object.create(null);
    const stKeys = Object.keys(internalState.stationOccupancy);
    for (let i = 0; i < stKeys.length; i++) {
      stationOccCopy[stKeys[i]] = [...internalState.stationOccupancy[stKeys[i]]];
    }
    return {
      version: internalState.version,
      options: internalState.options,
      placements: nullMap(internalState.placements),
      placementOrder: [...internalState.placementOrder],
      occupiedSlots: nullMap(internalState.occupiedSlots),
      stationOccupancy: stationOccCopy,
      history: [...internalState.history],
      seqByCabinet: nullMap(internalState.seqByCabinet),
      historySeq: internalState.historySeq,
    };
  };

  const setOptions = (nextOptions = {}) => {
    sessionOpts = resolveOptions(sessionOpts, nextOptions);
    lastCallOptsRef = null;
    lastResolvedCallOpts = sessionOpts;
    internalState.options = sessionOpts;
    const splitDist = Math.max(0.5, Number(sessionOpts.clusterSplitDistance ?? 4.5));
    const sectors = Math.max(4, Math.floor(sessionOpts.edgeSectors ?? 12));
    ensureCurvesForSectors(sectors);
    ensureUfsForSplitDist(splitDist);
  };

  return {
    placeNext,
    getState,
    snapshot,
    getOverlay,
    setOptions,
  };
}

export function rerollAllCabinets(cabinets, options = {}) {
  if (!Array.isArray(cabinets)) {
    throw new Error("rerollAllCabinets expects an array of cabinet descriptors");
  }
  const session = createIncrementalPlacementSession(createPlacementState(options), options);
  const reason = options.reason ?? "migration";
  const actor = options.actor ?? "migration";
  const timestamp = options.timestamp ?? new Date(0).toISOString();

  for (let i = 0; i < cabinets.length; i++) {
    session.placeNext(cabinets[i], {
      ...options,
      reason,
      actor,
      timestamp,
    });
  }

  const state = session.snapshot();
  return {
    placements: state.placementOrder.map((id) => clonePlacement(getOwn(state.placements, id))),
    history: state.history.map(cloneHistoryEntry),
    state,
  };
}

export function shuffleWarehouse(state, options = {}) {
  if (!state || typeof state !== "object" || !state.placements) {
    throw new Error("shuffleWarehouse requires a valid PlacementState");
  }
  const mode = options.mode ?? "nudge";
  if (mode !== "nudge" && mode !== "reroll") {
    throw new Error(`Invalid shuffleWarehouse mode "${mode}" (expected "nudge" or "reroll")`);
  }
  const cycles = options.cycles ?? 1;
  if (!Number.isInteger(cycles) || cycles < 1 || cycles > 3) {
    throw new Error(`Invalid shuffleWarehouse cycles "${cycles}" (expected integer in 1..3)`);
  }

  const actor = options.actor ?? "admin";
  const timestamp = options.timestamp ?? new Date(0).toISOString();
  const baseSeed = options.seed !== undefined && options.seed !== null
    ? String(options.seed)
    : computeStateFingerprint(state);
  const opts = resolveOptions(state.options, options);
  const layoutFn = opts.layoutForStation ?? layoutForStation;

  let current = state;
  const newHistory = [];
  const sortedIds = Object.keys(state.placements).sort();

  if (mode === "reroll") {
    for (let cycle = 1; cycle <= cycles; cycle++) {
      for (let i = 0; i < sortedIds.length; i++) {
        const id = sortedIds[i];
        const prev = getOwn(current.placements, id);
        if (!prev) continue;
        const stripped = removeCabinetFromState(current, id);
        const descriptor = {
          id: prev.id,
          title: prev.title,
          kind: prev.kind,
          vmFamily: prev.vmFamily,
          origin: prev.origin,
          isVmHost: prev.isVmHost,
          seed: prev.id,
        };
        const res = placeNextCabinet(stripped, descriptor, {
          ...opts,
          reason: "reroll",
          actor,
          timestamp,
          salt: `${baseSeed}:reroll:c${cycle}:${id}`,
          _prevSlot: prev.slot,
          _prevWorldPos: prev.worldPos,
          _prevSlotOffset: prev.slotOffset,
        });
        current = res.state;
        newHistory.push(res.historyEntry);
      }
    }
  } else {
    // mode === 'nudge': record initial grid positions before tick 1
    const anchors = new Map();
    for (const id of sortedIds) {
      const p = getOwn(state.placements, id);
      anchors.set(id, worldToGrid(p.worldPos.x, p.worldPos.y));
    }

    for (let tick = 1; tick <= cycles; tick++) {
      for (let i = 0; i < sortedIds.length; i++) {
        const id = sortedIds[i];
        const prev = getOwn(current.placements, id);
        if (!prev) continue;
        const stripped = removeCabinetFromState(current, id);
        const overlay = computeClusterOverlay(stripped, opts);
        const seedU32 = mix32(fnv1a32(`${baseSeed}:nudge:t${tick}:${id}:${computeStateFingerprint(stripped)}`));
        const rng = createRng(seedU32);
        const cab = {
          id: prev.id,
          title: prev.title,
          kind: prev.kind,
          vmFamily: prev.vmFamily,
          origin: prev.origin,
          isVmHost: prev.isVmHost,
          seed: prev.id,
        };
        const gk = groupKeyFor(cab);
        const targetCluster = pickTargetCluster(overlay.clusters, gk, rng);

        // Local neighborhood within Chebyshev radius <= 2 of current station
        const localCands = [];
        for (let dx = -2; dx <= 2; dx++) {
          for (let dy = -2; dy <= 2; dy++) {
            const nx = prev.slot.x + dx;
            const ny = prev.slot.y + dy;
            if (!isValidStation(nx, ny)) continue;
            const occ = (getOwn(stripped.stationOccupancy, stationKeyOf(nx, ny)) ?? []).length;
            if (occ >= BANK) continue;
            localCands.push({ x: nx, y: ny, occ });
          }
        }
        if (localCands.length === 0) {
          localCands.push({ x: prev.slot.x, y: prev.slot.y, occ: 0 });
        }

        const anchor = anchors.get(id);
        const scored = localCands.map((cand) => ({
          cand,
          score: scoreCandidate(cand, "edge_growth", cab, overlay, targetCluster, opts, stripped, anchor),
        }));
        const chosen = softmaxSample(scored, opts.temperature, rng);
        const slotIndex = chooseSlotInStation(stripped, chosen.cand, layoutFn, rng);
        const nextSlot = { x: chosen.cand.x, y: chosen.cand.y, slotIndex };
        const nextSlotOffset = { dx: 0, dy: 0 };
        const nextWorldPos = slotToWorldPos(nextSlot, nextSlotOffset, layoutFn);

        const telemetry = buildTelemetry(
          overlay,
          "nudge",
          targetCluster,
          prev.telemetry?.clusterId ?? `${gk}#1`,
          chosen.score.forces,
          cab,
        );

        const nextPlacement = {
          ...prev,
          slot: nextSlot,
          worldPos: nextWorldPos,
          slotOffset: nextSlotOffset,
          seed: `wh1:${seedU32.toString(16).padStart(8, "0")}`,
          telemetry,
        };

        const nextSeq = Math.max(stripped.historySeq ?? 0, getOwn(stripped.seqByCabinet, id) ?? 0) + 1;
        const historyEntry = {
          id,
          seq: nextSeq,
          timestamp,
          actor,
          reason: "shuffle",
          prevSlot: cloneSlot(prev.slot),
          nextSlot: cloneSlot(nextSlot),
          prevWorldPos: cloneWorldPos(prev.worldPos),
          nextWorldPos: cloneWorldPos(nextWorldPos),
          prevSlotOffset: cloneSlotOffset(prev.slotOffset),
          nextSlotOffset: cloneSlotOffset(nextSlotOffset),
          telemetry: cloneTelemetry(telemetry),
        };

        const stKey = stationKeyOf(nextSlot.x, nextSlot.y);
        current = cloneStateWith(stripped, {
          placements: setInNullMap(stripped.placements, id, nextPlacement),
          placementOrder: [...stripped.placementOrder, id],
          occupiedSlots: setInNullMap(
            stripped.occupiedSlots,
            slotKeyOf(nextSlot.x, nextSlot.y, nextSlot.slotIndex),
            id,
          ),
          stationOccupancy: setInNullMap(
            stripped.stationOccupancy,
            stKey,
            [...(getOwn(stripped.stationOccupancy, stKey) ?? []), id],
          ),
          history: [...stripped.history, historyEntry],
          seqByCabinet: setInNullMap(stripped.seqByCabinet, id, nextSeq),
          historySeq: nextSeq,
        });
        newHistory.push(historyEntry);
      }
    }
  }

  return {
    placements: current.placementOrder.map((id) => clonePlacement(getOwn(current.placements, id))),
    history: newHistory.map(cloneHistoryEntry),
    state: current,
  };
}

export function moveCabinetManual(state, cabinetId, move = {}) {
  if (!state || typeof state !== "object" || !state.placements) {
    throw new Error("moveCabinetManual requires a valid PlacementState");
  }
  const prev = getOwn(state.placements, cabinetId);
  if (!prev) {
    throw new Error(`Cabinet "${cabinetId}" not found in placement state`);
  }

  const layoutFn = state.options?.layoutForStation ?? layoutForStation;
  const actor = move.actor ?? "admin";
  const reason =
    move.reason === "admin-pickup-drop" || move.reason === "admin-web-move"
      ? move.reason
      : "admin-move";
  const timestamp = move.timestamp ?? new Date(0).toISOString();

  let nextSlot = cloneSlot(prev.slot);
  if (move.slot !== undefined && move.slot !== null) {
    const { x, y, slotIndex } = move.slot;
    if (!isValidStation(x, y)) {
      throw new Error(`Invalid target station (${x}, ${y})`);
    }
    if (!Number.isInteger(slotIndex) || slotIndex < 0 || slotIndex >= BANK) {
      throw new Error(`Invalid target slotIndex ${slotIndex}`);
    }
    const targetKey = slotKeyOf(x, y, slotIndex);
    const holder = getOwn(state.occupiedSlots, targetKey);
    if (holder && holder !== cabinetId) {
      throw new Error(`Target slot (${x}, ${y}, ${slotIndex}) is already occupied by "${holder}"`);
    }
    nextSlot = { x, y, slotIndex };
  }

  let nextWorldPos;
  if (move.worldPos !== undefined && move.worldPos !== null) {
    if (!Number.isFinite(move.worldPos.x) || !Number.isFinite(move.worldPos.y)) {
      throw new Error("moveCabinetManual requires finite worldPos { x, y }");
    }
    if (Math.abs(move.worldPos.x) > MAX_WORLD_COORD || Math.abs(move.worldPos.y) > MAX_WORLD_COORD) {
      throw new Error(
        `moveCabinetManual worldPos (${move.worldPos.x}, ${move.worldPos.y}) exceeds maximum coordinate bound ±${MAX_WORLD_COORD}`,
      );
    }
    nextWorldPos = { x: move.worldPos.x, y: move.worldPos.y };
  } else if (move.slot) {
    nextWorldPos = slotBaseWorldPos(nextSlot, layoutFn);
  } else {
    throw new Error("moveCabinetManual requires worldPos or slot");
  }

  const nextBase = slotBaseWorldPos(nextSlot, layoutFn);
  const nextSlotOffset = {
    dx: nextWorldPos.x - nextBase.x,
    dy: nextWorldPos.y - nextBase.y,
  };

  const nextPlacement = {
    ...prev,
    slot: nextSlot,
    worldPos: nextWorldPos,
    slotOffset: nextSlotOffset,
  };

  const nextSeq = Math.max(state.historySeq ?? 0, getOwn(state.seqByCabinet, cabinetId) ?? 0) + 1;
  const historyEntry = {
    id: cabinetId,
    seq: nextSeq,
    timestamp,
    actor,
    reason,
    prevSlot: cloneSlot(prev.slot),
    nextSlot: cloneSlot(nextSlot),
    prevWorldPos: cloneWorldPos(prev.worldPos),
    nextWorldPos: cloneWorldPos(nextWorldPos),
    prevSlotOffset: cloneSlotOffset(prev.slotOffset),
    nextSlotOffset: cloneSlotOffset(nextSlotOffset),
  };

  // Update slot/station occupancy if slot changed
  let nextOccupiedSlots = state.occupiedSlots;
  let nextStationOccupancy = state.stationOccupancy;
  if (
    prev.slot.x !== nextSlot.x ||
    prev.slot.y !== nextSlot.y ||
    prev.slot.slotIndex !== nextSlot.slotIndex
  ) {
    nextOccupiedSlots = nullMap(state.occupiedSlots);
    delete nextOccupiedSlots[slotKeyOf(prev.slot.x, prev.slot.y, prev.slot.slotIndex)];
    nextOccupiedSlots[slotKeyOf(nextSlot.x, nextSlot.y, nextSlot.slotIndex)] = cabinetId;

    const prevStKey = stationKeyOf(prev.slot.x, prev.slot.y);
    const nextStKey = stationKeyOf(nextSlot.x, nextSlot.y);
    if (prevStKey !== nextStKey) {
      nextStationOccupancy = nullMap(state.stationOccupancy);
      const rem = (getOwn(nextStationOccupancy, prevStKey) ?? []).filter((id) => id !== cabinetId);
      if (rem.length > 0) nextStationOccupancy[prevStKey] = rem;
      else delete nextStationOccupancy[prevStKey];
      nextStationOccupancy[nextStKey] = [...(getOwn(nextStationOccupancy, nextStKey) ?? []), cabinetId];
    }
  }

  const nextState = cloneStateWith(state, {
    placements: setInNullMap(state.placements, cabinetId, nextPlacement),
    occupiedSlots: nextOccupiedSlots,
    stationOccupancy: nextStationOccupancy,
    history: [...state.history, historyEntry],
    seqByCabinet: setInNullMap(state.seqByCabinet, cabinetId, nextSeq),
    historySeq: nextSeq,
  });

  return { placement: clonePlacement(nextPlacement), historyEntry: cloneHistoryEntry(historyEntry), state: nextState };
}

export function syncCabinetRegistration(state, cabinetId, options = {}) {
  if (!state || typeof state !== "object" || !state.placements) {
    throw new Error("syncCabinetRegistration requires a valid PlacementState");
  }
  const prev = getOwn(state.placements, cabinetId);
  if (!prev) {
    throw new Error(`Cabinet "${cabinetId}" not found in placement state`);
  }

  const layoutFn = state.options?.layoutForStation ?? layoutForStation;
  const actor = options.actor ?? "admin";
  const timestamp = options.timestamp ?? new Date(0).toISOString();
  const wx = prev.worldPos.x;
  const wy = prev.worldPos.y;
  const centerCell = worldToStation(wx, wy);

  let bestSlot = null;
  let bestDistSq = Infinity;

  const inspectStation = (sx, sy) => {
    if (!isValidStation(sx, sy)) return;
    const layout = layoutFn({ x: sx, y: sy });
    const stX = sx * WAREHOUSE_W;
    const stY = -sy * WAREHOUSE_H;
    for (let slotIndex = 0; slotIndex < BANK; slotIndex++) {
      const holder = getOwn(state.occupiedSlots, slotKeyOf(sx, sy, slotIndex));
      if (holder && holder !== cabinetId) continue;
      const pt = layout[slotIndex];
      const bx = stX + pt[0];
      const by = stY + pt[1];
      const dx = wx - bx;
      const dy = wy - by;
      const dSq = dx * dx + dy * dy;
      if (
        dSq < bestDistSq ||
        (dSq === bestDistSq &&
          bestSlot &&
          (sx < bestSlot.x ||
            (sx === bestSlot.x && sy < bestSlot.y) ||
            (sx === bestSlot.x && sy === bestSlot.y && slotIndex < bestSlot.slotIndex)))
      ) {
        bestDistSq = dSq;
        bestSlot = { x: sx, y: sy, slotIndex };
      }
    }
  };

  // Expanding Chebyshev rings until minimum possible ring distance exceeds bestDistSq
  for (let ring = 0; ring <= 128; ring++) {
    if (ring === 0) {
      inspectStation(centerCell.x, centerCell.y);
    } else {
      const minX = Math.max(0, centerCell.x - ring);
      const maxX = centerCell.x + ring;
      const minY = Math.max(0, centerCell.y - ring);
      const maxY = centerCell.y + ring;

      for (let sx = minX; sx <= maxX; sx++) {
        if (centerCell.y - ring >= 0) inspectStation(sx, centerCell.y - ring);
        inspectStation(sx, centerCell.y + ring);
      }
      const syStart = centerCell.y - ring >= 0 ? minY + 1 : minY;
      for (let sy = syStart; sy <= maxY - 1; sy++) {
        if (centerCell.x - ring >= 0) inspectStation(centerCell.x - ring, sy);
        inspectStation(centerCell.x + ring, sy);
      }
    }

    if (bestSlot) {
      // Conservative lower bound on distance from (wx, wy) to any slot in ring + 1
      const minGapX = Math.max(0, ring * WAREHOUSE_W - WAREHOUSE_W);
      const minGapY = Math.max(0, ring * WAREHOUSE_H - WAREHOUSE_H);
      const minPossibleDist = Math.min(minGapX, minGapY);
      if (minPossibleDist * minPossibleDist > bestDistSq) {
        break;
      }
    }
  }

  if (!bestSlot) {
    throw new Error(`No available valid warehouse slot found for cabinet "${cabinetId}"`);
  }

  const nextBase = slotBaseWorldPos(bestSlot, layoutFn);
  // Preserve worldPos bit-for-bit!
  const nextWorldPos = { x: prev.worldPos.x, y: prev.worldPos.y };
  const nextSlotOffset = {
    dx: nextWorldPos.x - nextBase.x,
    dy: nextWorldPos.y - nextBase.y,
  };

  const nextPlacement = {
    ...prev,
    slot: bestSlot,
    worldPos: nextWorldPos,
    slotOffset: nextSlotOffset,
  };

  const nextSeq = Math.max(state.historySeq ?? 0, getOwn(state.seqByCabinet, cabinetId) ?? 0) + 1;
  const historyEntry = {
    id: cabinetId,
    seq: nextSeq,
    timestamp,
    actor,
    reason: "sync-registration",
    prevSlot: cloneSlot(prev.slot),
    nextSlot: cloneSlot(bestSlot),
    prevWorldPos: cloneWorldPos(prev.worldPos),
    nextWorldPos: cloneWorldPos(nextWorldPos),
    prevSlotOffset: cloneSlotOffset(prev.slotOffset),
    nextSlotOffset: cloneSlotOffset(nextSlotOffset),
  };

  const nextOccupiedSlots = nullMap(state.occupiedSlots);
  delete nextOccupiedSlots[slotKeyOf(prev.slot.x, prev.slot.y, prev.slot.slotIndex)];
  nextOccupiedSlots[slotKeyOf(bestSlot.x, bestSlot.y, bestSlot.slotIndex)] = cabinetId;

  const prevStKey = stationKeyOf(prev.slot.x, prev.slot.y);
  const nextStKey = stationKeyOf(bestSlot.x, bestSlot.y);
  let nextStationOccupancy = state.stationOccupancy;
  if (prevStKey !== nextStKey) {
    nextStationOccupancy = nullMap(state.stationOccupancy);
    const rem = (getOwn(nextStationOccupancy, prevStKey) ?? []).filter((id) => id !== cabinetId);
    if (rem.length > 0) nextStationOccupancy[prevStKey] = rem;
    else delete nextStationOccupancy[prevStKey];
    nextStationOccupancy[nextStKey] = [...(getOwn(nextStationOccupancy, nextStKey) ?? []), cabinetId];
  }

  const nextState = cloneStateWith(state, {
    placements: setInNullMap(state.placements, cabinetId, nextPlacement),
    occupiedSlots: nextOccupiedSlots,
    stationOccupancy: nextStationOccupancy,
    history: [...state.history, historyEntry],
    seqByCabinet: setInNullMap(state.seqByCabinet, cabinetId, nextSeq),
    historySeq: nextSeq,
  });

  return { placement: clonePlacement(nextPlacement), historyEntry: cloneHistoryEntry(historyEntry), state: nextState };
}
