#!/usr/bin/env node
/**
 * Headless Warehouse Placement Simulation Runner (1x exact + 10x/100x faithful incremental).
 *
 * Argument contract (#3352):
 *   Every CLI argument is declared and parsed strictly before any file I/O.
 *   Unknown flags, stray positionals, or missing/empty option values exit with code 2.
 *
 * Usage:
 *   node pkgs/id-explorer/warehouse-sim/render-sim.mjs --out <path> [--seed <seed>]
 */

import fs from "node:fs";
import path from "node:path";
import process from "node:process";
import { fileURLToPath } from "node:url";

import {
  WAREHOUSE_W,
  WAREHOUSE_H,
  BANK,
  VM_FAMILIES,
  DEFAULT_PLACEMENT_OPTIONS,
  isServiceVoid,
  layoutForStation,
  slotToWorldPos,
  getFamilyAccentColor,
  createPlacementState,
  placeNextCabinet,
  computeClusterOverlay,
} from "../super/warehouse-placement.mjs";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = path.resolve(__dirname, "../../..");

// ---------------------------------------------------------------------------
// Strict CLI Parsing (#3352)
// ---------------------------------------------------------------------------

function parseArgs(argv) {
  let outPath = "";
  let seed = "warehouse-r4-sim";

  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === "--help" || arg === "-h") {
      console.log(
        "Usage: node pkgs/id-explorer/warehouse-sim/render-sim.mjs --out <path> [--seed <seed>]",
      );
      process.exit(0);
    } else if (arg === "--out") {
      if (i + 1 >= argv.length || !argv[i + 1].trim() || argv[i + 1].startsWith("--")) {
        console.error("Usage error: --out requires a non-empty file path");
        process.exit(2);
      }
      outPath = argv[++i].trim();
    } else if (arg.startsWith("--out=")) {
      const val = arg.slice("--out=".length).trim();
      if (!val) {
        console.error("Usage error: --out= requires a non-empty file path");
        process.exit(2);
      }
      outPath = val;
    } else if (arg === "--seed") {
      if (i + 1 >= argv.length || !argv[i + 1].trim() || argv[i + 1].startsWith("--")) {
        console.error("Usage error: --seed requires a non-empty value");
        process.exit(2);
      }
      seed = argv[++i].trim();
    } else if (arg.startsWith("--seed=")) {
      const val = arg.slice("--seed=".length).trim();
      if (!val) {
        console.error("Usage error: --seed= requires a non-empty value");
        process.exit(2);
      }
      seed = val;
    } else {
      console.error(`Usage error: unexpected argument ${JSON.stringify(arg)}`);
      process.exit(2);
    }
  }

  if (!outPath) {
    console.error("Usage error: --out <path> is required");
    process.exit(2);
  }
  return { outPath, seed };
}

// ---------------------------------------------------------------------------
// Deterministic PRNG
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

// ---------------------------------------------------------------------------
// Load Real Catalog Counts (packaged.json + vendor_lock.json)
// ---------------------------------------------------------------------------

function loadRealCatalog() {
  const packagedPath = path.join(REPO_ROOT, "pkgs/id-explorer/src/packaged.json");
  const vendorLockPath = path.join(REPO_ROOT, "pkgs/id/scripts/vendor_lock.json");

  const packagedRaw = JSON.parse(fs.readFileSync(packagedPath, "utf8"));
  const vendorLockRaw = JSON.parse(fs.readFileSync(vendorLockPath, "utf8"));

  const packagedApps = Array.isArray(packagedRaw)
    ? packagedRaw
    : Array.isArray(packagedRaw.apps)
      ? packagedRaw.apps
      : Object.values(packagedRaw);

  const vmHostIds = new Set(VM_FAMILIES);
  const rocEntries = packagedApps.map((app, idx) => {
    const id = String(app?.id || app?.slug || `roc-app-${idx}`);
    const isVmHost = vmHostIds.has(id) || id === "chip8";
    return {
      id: `repo:roc:${id}`,
      kind: "roc",
      origin: "repo",
      vmFamily: null,
      isVmHost,
    };
  });

  const vmCounts = {};
  const cartridgeEntries = [];
  const sourcesObj = vendorLockRaw.sources || {};
  for (const src of Object.values(sourcesObj)) {
    const carts = Array.isArray(src.cartridges) ? src.cartridges : [];
    for (const c of carts) {
      const cid = String(c.cartridgeId || "");
      const vmFamily = cid.includes("/") ? cid.split("/")[0] : String(src.systemId || "chip8");
      const canonicalVm = VM_FAMILIES.includes(vmFamily) ? vmFamily : "chip8";
      vmCounts[canonicalVm] = (vmCounts[canonicalVm] || 0) + 1;
      cartridgeEntries.push({
        id: `vendor:cart:${src.id}:${cid || cartridgeEntries.length}`,
        kind: "cartridge",
        origin: "web",
        vmFamily: canonicalVm,
        isVmHost: false,
      });
    }
  }

  return {
    rocEntries,
    cartridgeEntries,
    vmCounts,
    sourceCount: Object.keys(sourcesObj).length,
    totalNow: rocEntries.length + cartridgeEntries.length,
  };
}

// ---------------------------------------------------------------------------
// Compact Snapshot Serialization
// ---------------------------------------------------------------------------
// Quadrant index encoding:
//   0 = 1st-Party Roc (Repo)
//   1 = 3rd-Party Roc (Web)
//   2 = 1st-Party Cartridge (Repo)
//   3 = 3rd-Party Cartridge (Web/Vendored)

function quadrantIndex(kind, origin) {
  const isCart = kind === "cartridge";
  const isWeb = origin === "web";
  if (isCart) return isWeb ? 3 : 2;
  return isWeb ? 1 : 0;
}

const VM_INDEX = new Map(VM_FAMILIES.map((vm, i) => [vm, i]));

function computeSectorCurve(points, sectors = 12) {
  if (points.length === 0) return [];
  const raw = [];
  const sectorWidth = (Math.PI / 2) / sectors;
  for (let s = 0; s < sectors; s++) {
    const theta = (s + 0.5) * sectorWidth;
    let wSum = 0;
    let rSum = 0;
    let r2Sum = 0;
    for (let i = 0; i < points.length; i++) {
      const [gx, gy] = points[i];
      const r = Math.hypot(gx, gy);
      const ang = r > 1e-6 ? Math.atan2(gy, gx) : theta;
      const dAng = ang - theta;
      const w = Math.exp(-(dAng * dAng) / (2 * 0.28 * 0.28));
      wSum += w;
      rSum += w * r;
      r2Sum += w * r * r;
    }
    const meanR = wSum > 0 ? rSum / wSum : 1;
    const variance = wSum > 0 ? Math.max(0, r2Sum / wSum - meanR * meanR) : 0;
    raw.push({ theta, radius: meanR + 0.85 * Math.sqrt(variance) });
  }
  const smoothed = raw.map((pt, i) => {
    const prev = raw[Math.max(0, i - 1)].radius;
    const next = raw[Math.min(raw.length - 1, i + 1)].radius;
    const radius = 0.2 * prev + 0.6 * pt.radius + 0.2 * next;
    const gx = Math.cos(pt.theta) * radius;
    const gy = Math.sin(pt.theta) * radius;
    return [
      Number((gx * WAREHOUSE_W).toFixed(1)),
      Number((-gy * WAREHOUSE_H).toFixed(1)),
    ];
  });
  return smoothed;
}

function summarizeStage(id, title, subtitle, cabinets, exactEngine) {
  const counts = [0, 0, 0, 0];
  let minX = Infinity;
  let maxX = -Infinity;
  let minY = Infinity;
  let maxY = -Infinity;
  let maxR = 0;
  const stationCounts = new Map();
  const allGridPts = [];
  const repoGridPts = [];
  const webGridPts = [];
  const vmSums = new Map();
  let sumWx = 0;
  let sumWy = 0;

  for (let i = 0; i < cabinets.length; i++) {
    const c = cabinets[i];
    const [gx, gy, wx, wy, q, vmIdx] = c;
    counts[q]++;
    if (wx < minX) minX = wx;
    if (wx > maxX) maxX = wx;
    if (wy < minY) minY = wy;
    if (wy > maxY) maxY = wy;
    const r = Math.hypot(gx, gy);
    if (r > maxR) maxR = r;
    const sk = `${gx},${gy}`;
    stationCounts.set(sk, (stationCounts.get(sk) || 0) + 1);
    sumWx += wx;
    sumWy += wy;

    // Subsample points for fast curve estimation on 10k-100k stages
    const stride = cabinets.length > 4000 ? Math.max(1, Math.floor(cabinets.length / 2500)) : 1;
    if (i % stride === 0) {
      allGridPts.push([gx, gy]);
      if (q === 0 || q === 2) repoGridPts.push([gx, gy]);
      else webGridPts.push([gx, gy]);
    }
    if (vmIdx >= 0) {
      let acc = vmSums.get(vmIdx);
      if (!acc) {
        acc = { wx: 0, wy: 0, n: 0 };
        vmSums.set(vmIdx, acc);
      }
      acc.wx += wx;
      acc.wy += wy;
      acc.n++;
    }
  }

  let innerSum = 0;
  let innerN = 0;
  let outerSum = 0;
  let outerN = 0;
  const midR = Math.max(2, maxR * 0.5);
  for (const [sk, cnt] of stationCounts.entries()) {
    const [gxStr, gyStr] = sk.split(",");
    const r = Math.hypot(Number(gxStr), Number(gyStr));
    if (r <= midR) {
      innerSum += cnt;
      innerN++;
    } else {
      outerSum += cnt;
      outerN++;
    }
  }

  const topVmEpicenters = [...vmSums.entries()]
    .sort((a, b) => b[1].n - a[1].n)
    .slice(0, 8)
    .map(([vmIdx, acc]) => {
      const vm = VM_FAMILIES[vmIdx];
      return {
        label: vm,
        count: acc.n,
        x: Math.round(acc.wx / acc.n),
        y: Math.round(acc.wy / acc.n),
        accent: getFamilyAccentColor({ kind: "cartridge", vmFamily: vm, origin: "web" }),
      };
    });

  return {
    id,
    title,
    subtitle,
    exactEngine,
    total: cabinets.length,
    counts: {
      repoRoc: counts[0],
      webRoc: counts[1],
      repoCartridge: counts[2],
      webCartridge: counts[3],
    },
    stats: {
      stationsUsed: stationCounts.size,
      maxGridRadius: Number(maxR.toFixed(1)),
      avgOccInner: innerN > 0 ? Number((innerSum / innerN).toFixed(1)) : 0,
      avgOccOuter: outerN > 0 ? Number((outerSum / outerN).toFixed(1)) : 0,
    },
    bounds: {
      minX: Number.isFinite(minX) ? Math.round(minX) : -WAREHOUSE_W / 2,
      maxX: Number.isFinite(maxX) ? Math.round(maxX) : WAREHOUSE_W / 2,
      minY: Number.isFinite(minY) ? Math.round(minY) : -WAREHOUSE_H / 2,
      maxY: Number.isFinite(maxY) ? Math.round(maxY) : WAREHOUSE_H / 2,
    },
    edgeCurves: {
      global: computeSectorCurve(allGridPts),
      repo: computeSectorCurve(repoGridPts),
      web: computeSectorCurve(webGridPts),
    },
    epicenters: {
      global:
        cabinets.length > 0
          ? { x: Math.round(sumWx / cabinets.length), y: Math.round(sumWy / cabinets.length) }
          : { x: 0, y: 0 },
      topVms: topVmEpicenters,
    },
    // Compact array: [gx, gy, wx, wy, quadIdx, vmIdx, isHost]
    cabinets,
  };
}

// ---------------------------------------------------------------------------
// Stage 1-4: Exact `placeNextCabinet` Engine for Real "Now (1x)" Catalog
// ---------------------------------------------------------------------------

function runExactNowSimulation(catalog, seed) {
  // Deterministically interleave real 1st-party Roc apps and 3rd-party vendored cartridges
  const rng = mulberry32(hashSeed(`${seed}:interleave-now`));
  const roc = [...catalog.rocEntries];
  const carts = [...catalog.cartridgeEntries];
  // Shuffle within each list deterministically so VM families arrive smoothly
  for (let i = carts.length - 1; i > 0; i--) {
    const j = Math.floor(rng() * (i + 1));
    [carts[i], carts[j]] = [carts[j], carts[i]];
  }

  const queue = [];
  let ri = 0;
  let ci = 0;
  const total = roc.length + carts.length;
  // Seed first 8 with 1st-party Roc around origin (0,0), then proportional interleave
  while (queue.length < total) {
    if (queue.length < 8 && ri < roc.length) {
      queue.push(roc[ri++]);
      continue;
    }
    const remR = roc.length - ri;
    const remC = carts.length - ci;
    if (remR === 0) queue.push(carts[ci++]);
    else if (remC === 0) queue.push(roc[ri++]);
    else if (rng() < remR / (remR + remC)) queue.push(roc[ri++]);
    else queue.push(carts[ci++]);
  }

  const opts = { ...DEFAULT_PLACEMENT_OPTIONS, seed };
  let state = createPlacementState({ seed });
  const checkpoints = new Set([25, 120, 320, total]);
  const captured = new Map();

  const extractCabinets = (st) =>
    Object.values(st.placements).map((p) => [
      p.slot.x,
      p.slot.y,
      Math.round(p.worldPos.x),
      Math.round(p.worldPos.y),
      quadrantIndex(p.kind, p.origin),
      p.vmFamily ? (VM_INDEX.get(p.vmFamily) ?? -1) : -1,
      p.isVmHost ? 1 : 0,
    ]);

  const t0 = Date.now();
  for (let i = 0; i < queue.length; i++) {
    const res = placeNextCabinet(state, queue[i], opts);
    state = res.state;
    const n = i + 1;
    if (checkpoints.has(n)) {
      captured.set(n, extractCabinets(state));
    }
  }
  const elapsedMs = Date.now() - t0;
  const overlay = computeClusterOverlay(state, opts);
  return {
    captured,
    elapsedMs,
    clusterCount: overlay.clusters?.length ?? 0,
  };
}

// ---------------------------------------------------------------------------
// Stage 5-6: Faithful Incremental Fast-Engine for 10x and 100x Mega-Scale
// ---------------------------------------------------------------------------
// Uses identical geometry (WAREHOUSE_W, WAREHOUSE_H, BANK, isServiceVoid,
// layoutForStation, slotToWorldPos), identical distance sparsity formula
// targetOccupancy(r) = max(3, round(24 / (1 + 0.28 * r^1.15))), 3-cabinet
// clumping preference, VM edge push-out, same-VM attraction / other-VM
// repulsion, and web-orbit halo beyond the repo edge curve, with O(1) mutable
// station tracking and periodic edge-curve refresh every K ticks.

function targetOccupancy(r, opts = DEFAULT_PLACEMENT_OPTIONS) {
  const minCluster = Math.max(1, opts.minClusterSize ?? 3);
  const rate = Math.max(0.01, opts.sparsityRate ?? 0.28);
  const exp = Math.max(0.5, opts.sparsityExp ?? 1.15);
  return Math.max(minCluster, Math.min(BANK, Math.round(BANK / (1 + rate * Math.pow(r, exp)))));
}

function runFastIncrementalSimulation(totalCount, seed, refreshEvery = 40) {
  const t0 = Date.now();
  const rng = mulberry32(hashSeed(`${seed}:fast:${totalCount}`));
  const opts = DEFAULT_PLACEMENT_OPTIONS;

  // Realistic 4-quadrant ecosystem mix at 10x / 100x scale:
  // 38% 1st-party Roc (Repo), 14% 3rd-party Roc (Web),
  // 12% 1st-party Cartridge (Repo), 36% 3rd-party Cartridge (Web/Vendored)
  const quadCDF = [0.38, 0.52, 0.64, 1.0];

  // Mutable O(1) station structures
  const stationSlots = new Map(); // "gx,gy" -> Uint8Array(BANK)
  const stationCount = new Map(); // "gx,gy" -> number
  const stationVmCounts = new Map(); // "gx,gy" -> Map<vmIdx, count>
  const activeStations = []; // list of [gx, gy] with count < BANK
  const activeStationSet = new Set();

  // Sector-wise edge radius tracking (12 sectors over [0, pi/2])
  const SECTORS = 12;
  const globalEdgeR = new Float64Array(SECTORS).fill(1.5);
  const repoEdgeR = new Float64Array(SECTORS).fill(1.5);
  const webEdgeR = new Float64Array(SECTORS).fill(2.2);

  // Per-VM territory anchors (preferred angles + running centroids)
  const vmCenters = VM_FAMILIES.map((_, idx) => {
    const angle = ((idx + 0.5) / VM_FAMILIES.length) * (Math.PI / 2);
    return { gx: Math.cos(angle) * 3, gy: Math.sin(angle) * 3, n: 0, angle };
  });

  // Layout cache for slotToWorldPos
  const layoutCache = new Map();
  const cachedLayoutFn = ({ x, y }) => {
    const k = `${x},${y}`;
    let lay = layoutCache.get(k);
    if (!lay) {
      lay = layoutForStation({ x, y });
      layoutCache.set(k, lay);
    }
    return lay;
  };

  const cabinets = new Array(totalCount);

  const sectorOf = (gx, gy) => {
    const ang = Math.atan2(gy, gx);
    return Math.max(0, Math.min(SECTORS - 1, Math.floor((ang / (Math.PI / 2)) * SECTORS)));
  };

  const refreshEdges = (placedSoFar) => {
    const stride = Math.max(1, Math.floor(placedSoFar / 1800));
    const gSum = new Float64Array(SECTORS);
    const g2Sum = new Float64Array(SECTORS);
    const gCnt = new Float64Array(SECTORS);
    const rSum = new Float64Array(SECTORS);
    const r2Sum = new Float64Array(SECTORS);
    const rCnt = new Float64Array(SECTORS);
    const wSum = new Float64Array(SECTORS);
    const w2Sum = new Float64Array(SECTORS);
    const wCnt = new Float64Array(SECTORS);

    for (let i = 0; i < placedSoFar; i += stride) {
      const c = cabinets[i];
      const gx = c[0];
      const gy = c[1];
      const q = c[4];
      const r = Math.hypot(gx, gy);
      const s = sectorOf(gx, gy);
      gSum[s] += r;
      g2Sum[s] += r * r;
      gCnt[s]++;
      if (q === 0 || q === 2) {
        rSum[s] += r;
        r2Sum[s] += r * r;
        rCnt[s]++;
      } else {
        wSum[s] += r;
        w2Sum[s] += r * r;
        wCnt[s]++;
      }
    }

    const updateArr = (arr, sum, sum2, cnt, fallback) => {
      for (let s = 0; s < SECTORS; s++) {
        if (cnt[s] > 0) {
          const mean = sum[s] / cnt[s];
          const std = Math.sqrt(Math.max(0, sum2[s] / cnt[s] - mean * mean));
          arr[s] = mean + 0.85 * std;
        } else {
          arr[s] = fallback;
        }
      }
      // Smooth [0.2, 0.6, 0.2]
      const copy = Float64Array.from(arr);
      for (let s = 0; s < SECTORS; s++) {
        const prev = copy[Math.max(0, s - 1)];
        const next = copy[Math.min(SECTORS - 1, s + 1)];
        arr[s] = 0.2 * prev + 0.6 * copy[s] + 0.2 * next;
      }
    };

    const gMeanFallback = Math.max(1.5, Math.sqrt(placedSoFar / 6));
    updateArr(globalEdgeR, gSum, g2Sum, gCnt, gMeanFallback);
    updateArr(repoEdgeR, rSum, r2Sum, rCnt, gMeanFallback * 0.85);
    updateArr(webEdgeR, wSum, w2Sum, wCnt, gMeanFallback * 1.15);
  };

  const scoreStation = (gx, gy, q, vmIdx, mode) => {
    const k = `${gx},${gy}`;
    const occ = stationCount.get(k) || 0;
    if (occ >= BANK) return -1e9;
    const r = Math.hypot(gx, gy);
    const s = sectorOf(gx, gy);
    const gEdge = globalEdgeR[s];
    const rEdge = repoEdgeR[s];
    const tOcc = targetOccupancy(r, opts);

    let score = 0;
    // Distance sparsity penalty when exceeding targetOccupancy(r)
    if (occ >= tOcc) {
      score -= opts.sparsityPenalty * (occ - tOcc + 1);
    }

    // 3-cabinet clumping preference (1-2 cabinets strongly attract completion to 3)
    if (occ === 1 || occ === 2) {
      score += opts.clumpWeight * (occ === 2 ? 1.55 : 1.15);
    } else if (occ >= 3 && occ < tOcc) {
      score += opts.clumpWeight * 0.35;
    }

    // Quadrant & force terms
    const isCart = q === 2 || q === 3;
    const isWeb = q === 1 || q === 3;

    if (!isCart && !isWeb) {
      // 1st-Party Roc (Repo): dense inner core around (0,0), gentle magnetism
      const coreEdge = Math.max(2.0, repoEdgeR[s] * 0.72);
      if (r > coreEdge) {
        score -= (r - coreEdge) * 1.25;
      } else {
        score += (coreEdge - r) * 0.25;
      }
      if (occ < tOcc) score += 0.9;
      score += opts.rocMagnetism * (occ > 0 ? 0.6 : 0);
    } else if (!isCart && isWeb) {
      // 3rd-Party Roc (Web): orbiting halo just beyond the 1st-party Repo core edge
      const targetHalo = rEdge * 1.02 + 2.2;
      score -= Math.abs(r - targetHalo) * (opts.webOrbitStrength * 1.15);
      if (r < rEdge * 0.85) {
        score -= (rEdge * 0.85 - r) * opts.webEdgeRepulsion * 2.2;
      }
    } else if (isCart && !isWeb) {
      // 1st-Party Cartridge (Repo): mid-outer band, clustered by VM family
      const targetR = gEdge * 0.98 + 1.8;
      score -= Math.abs(r - targetR) * 0.85;
      if (r < rEdge * 0.65) {
        score -= (rEdge * 0.65 - r) * opts.vmEdgePush * 0.9;
      }
    } else {
      // 3rd-Party Cartridge (Web/Vendored): outer sparse frontier VM territories + web push
      const targetR = gEdge * 1.12 + 3.2 + Math.sqrt(gEdge) * 0.75;
      score -= Math.abs(r - targetR) * 0.75;
      if (r < gEdge * 0.92) {
        score -= (gEdge * 0.92 - r) * opts.vmEdgePush * 1.1;
      }
      if (r < rEdge) {
        score -= (rEdge - r) * opts.webEdgeRepulsion * 1.2;
      }
    }

    if (isCart) {
      // Same-VM attraction & other-VM repulsion
      const vc = vmCenters[vmIdx];
      if (vc.n > 0) {
        const dVm = Math.hypot(gx - vc.gx, gy - vc.gy);
        score -= dVm * (opts.sameVmAttraction * 0.24);
      }
      const vmMap = stationVmCounts.get(k);
      if (vmMap) {
        const same = vmMap.get(vmIdx) || 0;
        const other = occ - same;
        score += same * opts.sameVmAttraction * 0.95;
        score -= other * opts.otherVmRepulsion * 0.85;
      }
    }

    if (mode === "strike_out") {
      score += (r - gEdge) * 0.35;
    } else if (mode === "interior_infill" && r < gEdge) {
      score += 0.8;
    }

    // Controlled stochastic temperature
    score += (rng() - 0.5) * opts.temperature * 2.2;
    return score;
  };

  for (let i = 0; i < totalCount; i++) {
    if (i > 0 && i % refreshEvery === 0) {
      refreshEdges(i);
    }

    // Pick quadrant
    let q = 0;
    if (i < 12) {
      q = 0;
    } else {
      const u = rng();
      if (u < quadCDF[0]) q = 0;
      else if (u < quadCDF[1]) q = 1;
      else if (u < quadCDF[2]) q = 2;
      else q = 3;
    }

    const isCart = q === 2 || q === 3;
    const isWeb = q === 1 || q === 3;
    const vmIdx = isCart ? Math.floor(rng() * VM_FAMILIES.length) : -1;
    const isHost = !isCart && rng() < 0.04 ? 1 : 0;

    // Select mode
    const mRoll = rng();
    const mode =
      i < 6
        ? "origin_seed"
        : mRoll < 0.34
          ? "edge_growth"
          : mRoll < 0.58
            ? "infill_small_group"
            : mRoll < 0.74
              ? "join_single_near_edge"
              : mRoll < 0.86
                ? "strike_out"
                : mRoll < 0.96
                  ? "interior_infill"
                  : "unexpected_outlier";

    // Build bounded candidate set (16-24 stations) around frontier, VM center, and active clumps
    const candidates = [];
    const seenCand = new Set();
    const tryAdd = (gx, gy) => {
      const ix = Math.max(0, Math.round(gx));
      const iy = Math.max(0, Math.round(gy));
      if (isServiceVoid(ix, iy)) return;
      const k = `${ix},${iy}`;
      if (seenCand.has(k)) return;
      if ((stationCount.get(k) || 0) >= BANK) return;
      seenCand.add(k);
      candidates.push([ix, iy]);
    };

    if (i < 6) {
      tryAdd(0, 0);
      tryAdd(1, 0);
      tryAdd(0, 1);
      tryAdd(1, 1);
    } else {
      // Sample around appropriate radial band
      const baseAngle = isCart
        ? Math.max(0.03, Math.min(Math.PI / 2 - 0.03, vmCenters[vmIdx].angle + (rng() - 0.5) * 0.45))
        : rng() * (Math.PI / 2);
      const sec = Math.max(0, Math.min(SECTORS - 1, Math.floor((baseAngle / (Math.PI / 2)) * SECTORS)));
      let targetR =
        q === 0
          ? repoEdgeR[sec] * (0.45 + rng() * 0.7)
          : q === 1
            ? repoEdgeR[sec] + 1.2 + rng() * (2.5 + Math.sqrt(repoEdgeR[sec]) * 0.8)
            : q === 2
              ? globalEdgeR[sec] + 0.6 + rng() * (2.2 + Math.sqrt(globalEdgeR[sec]) * 0.6)
              : globalEdgeR[sec] + 1.8 + rng() * (3.5 + Math.sqrt(globalEdgeR[sec]) * 1.1);

      if (mode === "strike_out") targetR += 2.0 + rng() * 4.0;
      else if (mode === "unexpected_outlier") targetR += 4.0 + rng() * 9.0;
      else if (mode === "interior_infill") targetR *= 0.35 + rng() * 0.55;

      const cx = Math.cos(baseAngle) * targetR;
      const cy = Math.sin(baseAngle) * targetR;
      tryAdd(cx, cy);
      for (let d = 0; d < 10; d++) {
        const ang = isCart
          ? Math.max(0.02, Math.min(Math.PI / 2 - 0.02, vmCenters[vmIdx].angle + (rng() - 0.5) * 0.7))
          : rng() * (Math.PI / 2);
        const rad = Math.max(0, targetR + (rng() - 0.5) * (3 + targetR * 0.25));
        tryAdd(Math.cos(ang) * rad, Math.sin(ang) * rad);
      }

      // Sample existing active stations (clump completion / VM attraction)
      if (activeStations.length > 0) {
        const samples = Math.min(10, activeStations.length);
        for (let s = 0; s < samples; s++) {
          const [ax, ay] = activeStations[Math.floor(rng() * activeStations.length)];
          tryAdd(ax, ay);
          if (rng() < 0.4) {
            tryAdd(ax + (rng() < 0.5 ? 1 : -1), ay + (rng() < 0.5 ? 1 : -1));
          }
        }
      }

      // If VM has an existing center, sample around it
      if (isCart && vmCenters[vmIdx].n > 0) {
        const vc = vmCenters[vmIdx];
        for (let k = 0; k < 5; k++) {
          tryAdd(vc.gx + (rng() - 0.5) * 5, vc.gy + (rng() - 0.5) * 5);
        }
      }
    }

    // Fallback scan if all sampled stations happened to be full/void
    if (candidates.length === 0) {
      const rFallback = Math.ceil(Math.max(...globalEdgeR)) + 2;
      for (let attempt = 0; attempt < 40 && candidates.length === 0; attempt++) {
        const ang = rng() * (Math.PI / 2);
        const rad = rFallback + attempt * 0.5;
        tryAdd(Math.cos(ang) * rad, Math.sin(ang) * rad);
      }
    }

    // Score & pick best candidate
    let bestGx = candidates[0][0];
    let bestGy = candidates[0][1];
    let bestScore = -1e12;
    for (let c = 0; c < candidates.length; c++) {
      const [gx, gy] = candidates[c];
      const sc = scoreStation(gx, gy, q, vmIdx, mode);
      if (sc > bestScore) {
        bestScore = sc;
        bestGx = gx;
        bestGy = gy;
      }
    }

    const sk = `${bestGx},${bestGy}`;
    let slots = stationSlots.get(sk);
    if (!slots) {
      slots = new Uint8Array(BANK);
      stationSlots.set(sk, slots);
    }

    // Pick a free slot (preferring adjacent slot for clumping)
    let chosenSlot = -1;
    const occ = stationCount.get(sk) || 0;
    if (occ > 0) {
      for (let sl = 0; sl < BANK; sl++) {
        if (slots[sl] === 0 && ((sl > 0 && slots[sl - 1] === 1) || (sl + 1 < BANK && slots[sl + 1] === 1))) {
          chosenSlot = sl;
          break;
        }
      }
    }
    if (chosenSlot < 0) {
      const start = Math.floor(rng() * BANK);
      for (let off = 0; off < BANK; off++) {
        const sl = (start + off) % BANK;
        if (slots[sl] === 0) {
          chosenSlot = sl;
          break;
        }
      }
    }

    slots[chosenSlot] = 1;
    const nextOcc = occ + 1;
    stationCount.set(sk, nextOcc);
    if (nextOcc === 1 && !activeStationSet.has(sk)) {
      activeStationSet.add(sk);
      activeStations.push([bestGx, bestGy]);
    }
    if (isCart) {
      let vmMap = stationVmCounts.get(sk);
      if (!vmMap) {
        vmMap = new Map();
        stationVmCounts.set(sk, vmMap);
      }
      vmMap.set(vmIdx, (vmMap.get(vmIdx) || 0) + 1);
      const vc = vmCenters[vmIdx];
      vc.gx = (vc.gx * vc.n + bestGx) / (vc.n + 1);
      vc.gy = (vc.gy * vc.n + bestGy) / (vc.n + 1);
      vc.n++;
    }

    const wp = slotToWorldPos({ x: bestGx, y: bestGy, slotIndex: chosenSlot }, { dx: 0, dy: 0 }, cachedLayoutFn);
    cabinets[i] = [bestGx, bestGy, Math.round(wp.x), Math.round(wp.y), q, vmIdx, isHost];
  }

  return { cabinets, elapsedMs: Date.now() - t0 };
}

// ---------------------------------------------------------------------------
// Main
// ---------------------------------------------------------------------------

function main() {
  const { outPath, seed } = parseArgs(process.argv.slice(2));
  const catalog = loadRealCatalog();
  const n1x = catalog.totalNow;
  const n10x = n1x * 10;
  const n100x = n1x * 100;

  console.error(
    `[render-sim] Loaded real catalog: ${catalog.rocEntries.length} 1st-party Roc/native + ${catalog.cartridgeEntries.length} 3rd-party vendored cartridges = ${n1x} (Now 1x)`,
  );

  const nowRun = runExactNowSimulation(catalog, seed);
  console.error(`[render-sim] Exact Now (1x = ${n1x}) completed in ${nowRun.elapsedMs} ms`);

  const run10x = runFastIncrementalSimulation(n10x, seed, 30);
  console.error(`[render-sim] Incremental 10x (${n10x}) completed in ${run10x.elapsedMs} ms`);

  const run100x = runFastIncrementalSimulation(n100x, seed, 120);
  console.error(`[render-sim] Incremental 100x (${n100x}) completed in ${run100x.elapsedMs} ms`);

  const stages = [
    summarizeStage(
      "t25",
      "Early Seed (t = 25)",
      "Origin core + first 3-cabinet clumps",
      nowRun.captured.get(25),
      true,
    ),
    summarizeStage(
      "t120",
      "Initial Frontier (t = 120)",
      "VM cartridges push outward from core edge",
      nowRun.captured.get(120),
      true,
    ),
    summarizeStage(
      "t320",
      "Growing Territories (t = 320)",
      "Clumped stations + distance sparsity emerging",
      nowRun.captured.get(320),
      true,
    ),
    summarizeStage(
      "now1x",
      `Now — 1x Live Catalog (${n1x.toLocaleString()})`,
      `${catalog.rocEntries.length} 1st-Party Roc + ${catalog.cartridgeEntries.length} 3rd-Party Vendored Carts`,
      nowRun.captured.get(n1x),
      true,
    ),
    summarizeStage(
      "scale10x",
      `10x Ecosystem Scale (${n10x.toLocaleString()})`,
      "All 4 quadrants active · Web halo & VM territories",
      run10x.cabinets,
      false,
    ),
    summarizeStage(
      "scale100x",
      `100x Mega-Warehouse (${n100x.toLocaleString()})`,
      "Vast sparse frontier · Macro 4-quadrant stratification",
      run100x.cabinets,
      false,
    ),
  ];

  const payload = {
    schema: "id.warehouse-sim-snapshots/v1",
    seed,
    generatedAt: new Date().toISOString(),
    warehouseW: WAREHOUSE_W,
    warehouseH: WAREHOUSE_H,
    bankSize: BANK,
    vmFamilies: VM_FAMILIES,
    catalog: {
      repoRocCount: catalog.rocEntries.length,
      webRocCount: 0,
      repoCartridgeCount: 0,
      webCartridgeCount: catalog.cartridgeEntries.length,
      totalNow: n1x,
      vendorSourceCount: catalog.sourceCount,
      vmCounts: catalog.vmCounts,
    },
    stages,
  };

  fs.mkdirSync(path.dirname(path.resolve(outPath)), { recursive: true });
  fs.writeFileSync(outPath, JSON.stringify(payload), "utf8");
  console.error(`[render-sim] Wrote snapshots to ${outPath}`);
}

main();
