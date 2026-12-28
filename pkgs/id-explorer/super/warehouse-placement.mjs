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

export function slotBaseWorldPos(slot, layoutFn = layoutForStation) {
  const layout = layoutFn({ x: slot.x, y: slot.y });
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

export function computeStateFingerprint(state) {
  const placements = state?.placements ?? {};
  const ids = Object.keys(placements).sort();
  let h = 0x811c9dc5;
  for (let i = 0; i < ids.length; i++) {
    const p = placements[ids[i]];
    const sig = `${p.id}|${p.slot.x}|${p.slot.y}|${p.slot.slotIndex}|${Math.round(p.worldPos.x)}|${Math.round(p.worldPos.y)}|${p.kind}|${p.vmFamily ?? ""}|${p.origin}`;
    h = fnv1a32(sig, h);
  }
  return mix32(h).toString(16).padStart(8, "0");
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
// Dynamic Edge Curves & Cluster Overlay
// ---------------------------------------------------------------------------

function computeEdgeCurve(items, sectors = 12) {
  const points = [];
  if (!items || items.length === 0) {
    for (let k = 0; k < sectors; k++) {
      const angle = ((k + 0.5) * (Math.PI / 2)) / sectors;
      const radius = 1.0;
      const gx = radius * Math.cos(angle);
      const gy = radius * Math.sin(angle);
      const world = gridToWorld(gx, gy);
      points.push({ sector: k, angle, radius, gx, gy, x: world.x, y: world.y });
    }
    return points;
  }

  const polar = items.map((p) => {
    const g = worldToGrid(p.worldPos.x, p.worldPos.y);
    const gx = Math.max(0, g.gx);
    const gy = Math.max(0, g.gy);
    const r = Math.hypot(gx, gy);
    const theta = r > 1e-6 ? Math.atan2(gy, gx) : Math.PI / 4;
    return { r, theta };
  });

  const sigma = (Math.PI / (2 * sectors)) * 1.45;
  const rawRadii = new Array(sectors);

  for (let k = 0; k < sectors; k++) {
    const thetaK = ((k + 0.5) * (Math.PI / 2)) / sectors;
    let wSum = 0;
    let rSum = 0;
    let minR = Infinity;
    let maxR = 0;

    for (let i = 0; i < polar.length; i++) {
      const dTheta = polar[i].theta - thetaK;
      const w = Math.exp(-((dTheta / sigma) ** 2));
      wSum += w;
      rSum += w * polar[i].r;
      if (w > 0.08) {
        if (polar[i].r < minR) minR = polar[i].r;
        if (polar[i].r > maxR) maxR = polar[i].r;
      }
    }

    if (wSum < 1e-6) {
      // Fall back to global mean radius if sector has negligible weight
      const meanAll = polar.reduce((acc, v) => acc + v.r, 0) / polar.length;
      rawRadii[k] = Math.max(1.0, meanAll);
    } else {
      const meanR = rSum / wSum;
      let varSum = 0;
      for (let i = 0; i < polar.length; i++) {
        const dTheta = polar[i].theta - thetaK;
        const w = Math.exp(-((dTheta / sigma) ** 2));
        varSum += w * (polar[i].r - meanR) ** 2;
      }
      const stdR = Math.sqrt(varSum / wSum);
      const frontier = meanR + 0.85 * stdR;
      const clamped = Number.isFinite(minR) && maxR > 0
        ? Math.max(minR, Math.min(maxR + 0.35, frontier))
        : frontier;
      rawRadii[k] = Math.max(0.85, clamped);
    }
  }

  // Smooth once across adjacent sectors [0.2, 0.6, 0.2]
  for (let k = 0; k < sectors; k++) {
    const prev = rawRadii[Math.max(0, k - 1)];
    const curr = rawRadii[k];
    const next = rawRadii[Math.min(sectors - 1, k + 1)];
    const radius = 0.2 * prev + 0.6 * curr + 0.2 * next;
    const angle = ((k + 0.5) * (Math.PI / 2)) / sectors;
    const gx = radius * Math.cos(angle);
    const gy = radius * Math.sin(angle);
    const world = gridToWorld(gx, gy);
    points.push({ sector: k, angle, radius, gx, gy, x: world.x, y: world.y });
  }

  return points;
}

function sampleEdgeRadius(curve, theta) {
  if (!curve || curve.length === 0) return 1.0;
  const clampedTheta = Math.max(0, Math.min(Math.PI / 2, theta));
  if (clampedTheta <= curve[0].angle) return curve[0].radius;
  const last = curve[curve.length - 1];
  if (clampedTheta >= last.angle) return last.radius;

  for (let i = 0; i < curve.length - 1; i++) {
    const a = curve[i];
    const b = curve[i + 1];
    if (clampedTheta >= a.angle && clampedTheta <= b.angle) {
      const t = (clampedTheta - a.angle) / Math.max(1e-9, b.angle - a.angle);
      return a.radius + t * (b.radius - a.radius);
    }
  }
  return last.radius;
}

function signedEdgeDist(gx, gy, curve) {
  const r = Math.hypot(gx, gy);
  const theta = r > 1e-6 ? Math.atan2(Math.max(0, gy), Math.max(0, gx)) : Math.PI / 4;
  return r - sampleEdgeRadius(curve, theta);
}

function computeEpicenter(items, label, accent) {
  if (!items || items.length === 0) return null;
  let sumGx = 0;
  let sumGy = 0;
  for (let i = 0; i < items.length; i++) {
    const g = worldToGrid(items[i].worldPos.x, items[i].worldPos.y);
    sumGx += g.gx;
    sumGy += g.gy;
  }
  const gx = sumGx / items.length;
  const gy = sumGy / items.length;
  const world = gridToWorld(gx, gy);
  return {
    gx,
    gy,
    x: world.x,
    y: world.y,
    count: items.length,
    label,
    accent,
  };
}

export function computeClusterOverlay(state, options = {}) {
  const opts = resolveOptions(state?.options ?? DEFAULT_PLACEMENT_OPTIONS, options);
  const splitDist = Math.max(0.5, Number(opts.clusterSplitDistance ?? 4.5));
  const sectors = Math.max(4, Math.floor(opts.edgeSectors ?? 12));
  const all = Object.values(state?.placements ?? {});

  // Partition into groups
  const byGroup = new Map();
  const byOrigin = { repo: [], web: [] };
  const byKind = { roc: [], "custom-wasm": [], cartridge: [] };
  const byVmFamily = new Map();

  for (let i = 0; i < all.length; i++) {
    const p = all[i];
    const gk = groupKeyFor(p);
    if (!byGroup.has(gk)) byGroup.set(gk, []);
    byGroup.get(gk).push(p);

    if (p.origin === "web") byOrigin.web.push(p);
    else byOrigin.repo.push(p);

    if (byKind[p.kind]) byKind[p.kind].push(p);

    if (p.kind === "cartridge" && p.vmFamily) {
      if (!byVmFamily.has(p.vmFamily)) byVmFamily.set(p.vmFamily, []);
      byVmFamily.get(p.vmFamily).push(p);
    }
  }

  // Single-linkage connected components per group for spontaneous cluster splitting
  const clusters = [];
  const sortedGroupKeys = [...byGroup.keys()].sort();

  for (const gk of sortedGroupKeys) {
    const members = byGroup.get(gk).slice().sort((a, b) => (a.id < b.id ? -1 : a.id > b.id ? 1 : 0));
    const coords = members.map((m) => worldToGrid(m.worldPos.x, m.worldPos.y));
    const visited = new Uint8Array(members.length);
    const rawComponents = [];

    for (let i = 0; i < members.length; i++) {
      if (visited[i]) continue;
      const queue = [i];
      visited[i] = 1;
      const comp = [];
      while (queue.length > 0) {
        const u = queue.shift();
        comp.push(u);
        for (let v = 0; v < members.length; v++) {
          if (visited[v]) continue;
          const d = Math.hypot(coords[u].gx - coords[v].gx, coords[u].gy - coords[v].gy);
          if (d <= splitDist) {
            visited[v] = 1;
            queue.push(v);
          }
        }
      }
      rawComponents.push(comp);
    }

    // Stable deterministic ordering of split clusters
    rawComponents.sort((a, b) => {
      const idA = members[a[0]].id;
      const idB = members[b[0]].id;
      return idA < idB ? -1 : idA > idB ? 1 : 0;
    });

    const isSplit = rawComponents.length > 1;
    for (let cIdx = 0; cIdx < rawComponents.length; cIdx++) {
      const indices = rawComponents[cIdx];
      let sumGx = 0;
      let sumGy = 0;
      const memberIds = [];
      for (const idx of indices) {
        sumGx += coords[idx].gx;
        sumGy += coords[idx].gy;
        memberIds.push(members[idx].id);
      }
      const gx = sumGx / indices.length;
      const gy = sumGy / indices.length;
      const worldCenter = gridToWorld(gx, gy);

      let maxGridR = 0.45;
      let maxWorldR = 320;
      for (const idx of indices) {
        const dg = Math.hypot(coords[idx].gx - gx, coords[idx].gy - gy);
        if (dg + 0.45 > maxGridR) maxGridR = dg + 0.45;
        const dw = Math.hypot(members[idx].worldPos.x - worldCenter.x, members[idx].worldPos.y - worldCenter.y);
        if (dw + 320 > maxWorldR) maxWorldR = dw + 320;
      }

      const sample = members[indices[0]];
      const accent = sample.familyAccent || getFamilyAccentColor(sample);
      clusters.push({
        clusterId: `${gk}#${cIdx + 1}`,
        groupKey: gk,
        kind: sample.kind,
        vmFamily: sample.vmFamily ?? null,
        origin: sample.origin,
        count: indices.length,
        memberIds,
        isSplit,
        splitIndex: cIdx + 1,
        splitTotal: rawComponents.length,
        center: { gx, gy },
        worldCenter,
        radius: maxGridR,
        worldRadius: maxWorldR,
        accent,
      });
    }
  }

  const epicenters = {
    global: computeEpicenter(all, "global", "#6dffad"),
    byOrigin: {
      repo: computeEpicenter(byOrigin.repo, "repo", "#f5b041"),
      web: computeEpicenter(byOrigin.web, "web", "#2dd4bf"),
    },
    byKind: {
      roc: computeEpicenter(byKind.roc, "roc", FAMILY_ACCENT_PALETTE["roc:repo"]),
      "custom-wasm": computeEpicenter(byKind["custom-wasm"], "custom-wasm", FAMILY_ACCENT_PALETTE["custom-wasm:repo"]),
      cartridge: computeEpicenter(byKind.cartridge, "cartridge", "#7ce8ff"),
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

  const edgeCurves = {
    global: computeEdgeCurve(all, sectors),
    byOrigin: {
      repo: byOrigin.repo.length > 0 ? computeEdgeCurve(byOrigin.repo, sectors) : null,
      web: byOrigin.web.length > 0 ? computeEdgeCurve(byOrigin.web, sectors) : null,
    },
    byKind: {
      roc: byKind.roc.length > 0 ? computeEdgeCurve(byKind.roc, sectors) : null,
      "custom-wasm": byKind["custom-wasm"].length > 0 ? computeEdgeCurve(byKind["custom-wasm"], sectors) : null,
      cartridge: byKind.cartridge.length > 0 ? computeEdgeCurve(byKind.cartridge, sectors) : null,
    },
    byVmFamily: {},
    allCartridges: byKind.cartridge.length > 0 ? computeEdgeCurve(byKind.cartridge, sectors) : null,
  };

  for (const [vm, list] of byVmFamily.entries()) {
    epicenters.byVmFamily[vm] = computeEpicenter(list, vm, getFamilyAccentColor({ kind: "cartridge", vmFamily: vm, origin: "repo" }));
    edgeCurves.byVmFamily[vm] = computeEdgeCurve(list, sectors);
  }
  for (const gk of sortedGroupKeys) {
    const list = byGroup.get(gk);
    epicenters.byGroup[gk] = computeEpicenter(list, gk, list[0].familyAccent || getFamilyAccentColor(list[0]));
  }

  return { clusters, epicenters, edgeCurves };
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

function scoreCandidate(cand, mode, cab, overlay, targetCluster, opts, state = null, nudgeAnchor = null) {
  const gx = cand.x;
  const gy = cand.y;
  const r = Math.hypot(gx, gy);
  const globalCurve = overlay.edgeCurves.global;
  const dGlobal = signedEdgeDist(gx, gy, globalCurve);

  // 1. Edge & Mode Force
  const vmShift = cab.kind === "cartridge" ? (opts.vmEdgePush ?? 2.2) : 0;
  let edgeForce = 0;

  if (mode === "origin_seed") {
    edgeForce = 2.4 * Math.exp(-((r / 1.4) ** 2));
  } else if (mode === "edge_growth") {
    const targetD = 0.45 + vmShift;
    edgeForce = 2.2 * Math.exp(-(((dGlobal - targetD) / 1.65) ** 2));
  } else if (mode === "infill_small_group") {
    const targetD = -0.1 + vmShift * 0.85;
    edgeForce = 1.6 * Math.exp(-(((dGlobal - targetD) / 2.2) ** 2));
  } else if (mode === "join_single_near_edge") {
    const targetD = 0.25 + vmShift * 0.9;
    edgeForce = 1.8 * Math.exp(-(((dGlobal - targetD) / 1.8) ** 2));
  } else if (mode === "strike_out") {
    const targetD = 2.6 + vmShift;
    edgeForce = 2.5 * Math.exp(-(((dGlobal - targetD) / 1.8) ** 2));
  } else if (mode === "interior_infill") {
    const effD = dGlobal - vmShift * 0.5;
    if (effD < -0.25) {
      // Decays exponentially further inside from the edge curve
      edgeForce = 2.1 * Math.exp(effD / 2.6);
    } else {
      edgeForce = -1.2 * Math.abs(effD + 0.25);
    }
  } else if (mode === "unexpected_outlier") {
    const targetD = 6.2 + vmShift * 0.6;
    edgeForce = 2.6 * Math.exp(-(((dGlobal - targetD) / 2.8) ** 2));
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
    const dRoc = Math.hypot(gx - rocEpi.gx, gy - rocEpi.gy);
    rocMagnetism = (opts.rocMagnetism ?? 0.35) / (1 + dRoc * 0.25);
  }

  // 4. Same-VM Attraction & Other-VM Repulsion (cartridges only)
  let sameVmAttraction = 0;
  let otherVmRepulsion = 0;
  if (cab.kind === "cartridge") {
    if (targetCluster && mode !== "unexpected_outlier") {
      const dSame = Math.hypot(gx - targetCluster.center.gx, gy - targetCluster.center.gy);
      const scale = mode === "strike_out" ? 0.45 : 1.0;
      sameVmAttraction = scale * (opts.sameVmAttraction ?? 2.4) * Math.exp(-dSame / 4.2);
    }

    let repSum = 0;
    for (let i = 0; i < overlay.clusters.length; i++) {
      const c = overlay.clusters[i];
      if (c.kind !== "cartridge" || c.vmFamily === cab.vmFamily) continue;
      const dOther = Math.hypot(gx - c.center.gx, gy - c.center.gy);
      repSum += ((opts.otherVmRepulsion ?? 1.8) * 1.25) / (dOther + 0.85);
    }
    // Also factor station-level family composition so distinct VM families don't
    // accidentally clump into the exact same station via generic clumpForce.
    if (state && cand.occ > 0) {
      const stIds = getOwn(state.stationOccupancy, stationKeyOf(gx, gy)) ?? [];
      let sameCount = 0;
      let otherVmCount = 0;
      for (let i = 0; i < stIds.length; i++) {
        const p = getOwn(state.placements, stIds[i]);
        if (!p || p.kind !== "cartridge") continue;
        if (p.vmFamily === cab.vmFamily) sameCount++;
        else otherVmCount++;
      }
      if (sameCount > 0) {
        sameVmAttraction += 0.45 * Math.min(3, sameCount);
      }
      if (otherVmCount > 0) {
        repSum += 0.9 * Math.min(3, otherVmCount);
      }
    }
    // Also gently factor the all-cartridges edge curve
    if (overlay.edgeCurves.allCartridges) {
      const dAllCart = signedEdgeDist(gx, gy, overlay.edgeCurves.allCartridges);
      if (dAllCart < -1.0) {
        repSum += 0.25 * Math.min(2.0, Math.abs(dAllCart + 1.0));
      }
    }
    otherVmRepulsion = -Math.min(6.0, repSum);
  }

  // 5. Web-Published Orbit Force (attracted to majority center, pushed away from majority edge)
  let webOrbitForce = 0;
  if (cab.origin === "web" && mode !== "origin_seed") {
    const majorityCurve = overlay.edgeCurves.byOrigin.repo ?? globalCurve;
    const dEdge = signedEdgeDist(gx, gy, majorityCurve);
    const orbitStr = opts.webOrbitStrength ?? 1.4;
    const edgeRep = opts.webEdgeRepulsion ?? 1.35;
    const centerAttr = opts.webCenterAttraction ?? 1.15;

    if (dEdge < 0) {
      // Inside majority: pulled toward edge and pushed out
      webOrbitForce = -(1.25 + Math.abs(dEdge) * 0.65) * orbitStr;
    } else if (dEdge < 1.5) {
      // Near majority edge: repulsion growing stronger closer to edge
      webOrbitForce = -edgeRep / (dEdge + 0.45);
    } else {
      // Beyond majority edge: halo where attraction to center balances repulsion
      webOrbitForce = centerAttr * Math.exp(-(((dEdge - 2.6) / 2.2) ** 2));
    }
  }

  // 6. Optional Nudge Tether (used during shuffleWarehouse mode='nudge')
  let nudgeTether = 0;
  if (nudgeAnchor) {
    const dAnchor = Math.hypot(gx - nudgeAnchor.gx, gy - nudgeAnchor.gy);
    nudgeTether = -(opts.nudgeTetherWeight ?? 0.55) * dAnchor;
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

function softmaxSample(scoredCandidates, temperature, rng) {
  const sorted = scoredCandidates
    .slice()
    .sort((a, b) => (b.score.total - a.score.total) || (a.cand.x - b.cand.x) || (a.cand.y - b.cand.y));
  const top = sorted.slice(0, Math.min(24, sorted.length));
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

function chooseSlotInStation(state, station, layoutFn, rng) {
  const layout = layoutFn({ x: station.x, y: station.y });
  const occupiedIndices = [];
  const freeIndices = [];
  for (let i = 0; i < BANK; i++) {
    if (getOwn(state.occupiedSlots, slotKeyOf(station.x, station.y, i))) {
      occupiedIndices.push(i);
    } else {
      freeIndices.push(i);
    }
  }
  if (freeIndices.length === 0) {
    throw new Error(`Station (${station.x}, ${station.y}) has no free slots`);
  }
  if (occupiedIndices.length === 0) {
    return freeIndices[Math.floor(rng() * freeIndices.length)];
  }

  // Tight 3-cabinet clumping inside the station:
  // If occ % 3 !== 0, pick free slot closest to the most recent incomplete clump.
  // If occ % 3 === 0, pick a free slot further away to seed a fresh trio in another bay.
  const wantClose = occupiedIndices.length % 3 !== 0;
  const anchorIdx = occupiedIndices[occupiedIndices.length - 1];
  const anchorPt = layout[anchorIdx];

  const ranked = freeIndices
    .map((idx) => {
      const pt = layout[idx];
      const d = Math.hypot(pt[0] - anchorPt[0], pt[1] - anchorPt[1]);
      return { idx, d };
    })
    .sort((a, b) => (wantClose ? a.d - b.d : b.d - a.d) || (a.idx - b.idx));

  // Pick deterministically among top 2 closest/furthest for slight natural variety
  const poolSize = Math.min(2, ranked.length);
  return ranked[Math.floor(rng() * poolSize)].idx;
}

// ---------------------------------------------------------------------------
// Core Public API (Interface Contract #1)
// ---------------------------------------------------------------------------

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
  const scored = candidates.map((cand) => ({
    cand,
    score: scoreCandidate(cand, mode, cab, overlay, targetCluster, opts, state),
  }));
  const chosen = softmaxSample(scored, opts.temperature, rng);
  const slotIndex = chooseSlotInStation(state, chosen.cand, layoutFn, rng);

  const slot = { x: chosen.cand.x, y: chosen.cand.y, slotIndex };
  const slotOffset = { dx: 0, dy: 0 };
  const worldPos = slotToWorldPos(slot, slotOffset, layoutFn);
  const familyAccent = getFamilyAccentColor(cab);

  // Determine clusterId after placement
  const splitDist = Math.max(0.5, Number(opts.clusterSplitDistance ?? 4.5));
  const placedGrid = worldToGrid(worldPos.x, worldPos.y);
  let chosenClusterId = `${gk}#1`;
  const sameGroupClusters = overlay.clusters.filter((c) => c.groupKey === gk);
  if (sameGroupClusters.length > 0) {
    let nearest = null;
    let nearestDist = Infinity;
    for (const c of sameGroupClusters) {
      const d = Math.hypot(placedGrid.gx - c.center.gx, placedGrid.gy - c.center.gy);
      if (d < nearestDist) {
        nearestDist = d;
        nearest = c;
      }
    }
    if (nearest && nearestDist <= splitDist) {
      chosenClusterId = nearest.clusterId;
    } else {
      chosenClusterId = `${gk}#${sameGroupClusters.length + 1}`;
    }
  }

  const telemetry = buildTelemetry(overlay, mode, targetCluster, chosenClusterId, chosen.score.forces, cab);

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

export function rerollAllCabinets(cabinets, options = {}) {
  if (!Array.isArray(cabinets)) {
    throw new Error("rerollAllCabinets expects an array of cabinet descriptors");
  }
  let state = createPlacementState(options);
  const reason = options.reason ?? "migration";
  const actor = options.actor ?? "migration";
  const timestamp = options.timestamp ?? new Date(0).toISOString();

  for (let i = 0; i < cabinets.length; i++) {
    const res = placeNextCabinet(state, cabinets[i], {
      ...options,
      reason,
      actor,
      timestamp,
    });
    state = res.state;
  }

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
  const reason = move.reason === "admin-pickup-drop" ? "admin-pickup-drop" : "admin-move";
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
