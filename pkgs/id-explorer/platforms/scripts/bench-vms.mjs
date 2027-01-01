#!/usr/bin/env node
/**
 * Deterministic VM parity golden capture and performance benchmark harness.
 *
 * Operator script argument contract (#3352):
 *   node pkgs/id-explorer/platforms/scripts/bench-vms.mjs [options]
 *
 * Declared options:
 *   --capture-baseline   Capture deterministic golden state & timings and write
 *                        pkgs/id-explorer/platforms/fixtures/<sys>/js-baseline.json
 *                        (or retro-baseline.json / gb/retro-baseline-gbc.json for retro consoles)
 *   --compare            Compare current adapters against saved baselines
 *                        (checks golden parity & reports speedup; exits 1 on parity failure)
 *   --json               Emit machine-readable JSON output to stdout
 *   --system <id>        Restrict to a specific system (repeatable); valid values:
 *                        uxn, vircon32, zmachine, glulx, zzt, makecode-arcade,
 *                        lowres-nx, tic80, pico8, liko12, pyxel, chip8,
 *                        superchip, xochip, wasm4, microw8, nes, gb, gbc, gba,
 *                        dos, snes, genesis, psx, n64
 *                        (also accepts --system=<id>)
 *   --help, -h           Show usage and exit 0
 *
 * Strict parsing:
 *   - All arguments are validated before any file I/O or VM execution.
 *   - Unknown flags, stray positional arguments, missing option values,
 *     --flag=value on boolean flags, or mutually exclusive modes
 *     (--capture-baseline with --compare) exit with status 2 naming the offending argument.
 */

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { performance } from "node:perf_hooks";

import { sha256Hex } from "../sha256.mjs";
import { createUxnAdapter, UXN_BUTTON } from "../adapters/uxn.mjs";
import { createVircon32Adapter, V32_BUTTON } from "../adapters/vircon32.mjs";
import { createZmachineAdapter } from "../adapters/zmachine.mjs";
import { createGlulxAdapter } from "../adapters/glulx.mjs";
import { createZztAdapter } from "../adapters/zzt.mjs";
import { createMakeCodeArcadeAdapter, ARCADE_BUTTON } from "../adapters/makecode-arcade.mjs";
import { createLowresNxAdapter } from "../adapters/lowres-nx.mjs";
import { createTic80Adapter } from "../adapters/tic80.mjs";
import { createPico8Adapter } from "../adapters/pico8.mjs";
import { createLiko12Adapter } from "../adapters/liko12.mjs";
import { createPyxelAdapter } from "../adapters/pyxel.mjs";
import { createChip8Adapter } from "../adapters/chip8.mjs";
import { createWasm4Adapter } from "../adapters/wasm4.mjs";
import { createMicrow8Adapter } from "../adapters/microw8.mjs";
import { createNesAdapter } from "../adapters/nes.mjs";
import { createGbAdapter, createGbcAdapter } from "../adapters/gb.mjs";
import { createGbaAdapter } from "../adapters/gba.mjs";
import { createDosAdapter } from "../adapters/dos.mjs";
import { createSnesAdapter } from "../adapters/snes.mjs";
import { createGenesisAdapter } from "../adapters/genesis.mjs";
import { createPsxAdapter } from "../adapters/psx.mjs";
import { createN64Adapter } from "../adapters/n64.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const PLATFORMS_DIR = path.resolve(HERE, "..");
const FIXTURES_DIR = path.join(PLATFORMS_DIR, "fixtures");

export const WAVE1_BASELINE_SYSTEMS = Object.freeze(["uxn", "vircon32", "zmachine", "glulx"]);
export const WAVE2_BASELINE_SYSTEMS = Object.freeze(["zzt", "makecode-arcade", "lowres-nx"]);
export const WAVE3_BASELINE_SYSTEMS = Object.freeze(["tic80", "pico8", "liko12", "pyxel"]);
export const BASELINE_SYSTEMS = Object.freeze([
  ...WAVE1_BASELINE_SYSTEMS,
  ...WAVE2_BASELINE_SYSTEMS,
  ...WAVE3_BASELINE_SYSTEMS,
]);
export const CHIP8_SYSTEMS = Object.freeze(["chip8", "superchip", "xochip"]);
export const NATIVE_GUEST_WASM_SYSTEMS = Object.freeze(["wasm4", "microw8"]);
export const RETRO_CONSOLE_SYSTEMS = Object.freeze([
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
export const SUPPORTED_SYSTEMS = Object.freeze([
  ...BASELINE_SYSTEMS,
  ...CHIP8_SYSTEMS,
  ...NATIVE_GUEST_WASM_SYSTEMS,
  ...RETRO_CONSOLE_SYSTEMS,
]);

export const NATIVE_GUEST_WASM_RATIONALE =
  "Cartridges are already WebAssembly modules executed directly by the host WASM engine with allowlisted imports and bounded linear memory; wrapping guest WASM inside a Zig WASM interpreter would cause a 10-50x performance regression with zero architectural or security benefit.";

const USAGE = [
  "Usage: node pkgs/id-explorer/platforms/scripts/bench-vms.mjs [options]",
  "",
  "Options:",
  "  --capture-baseline   Capture golden outputs & timings in js-baseline.json or retro-baseline*.json",
  "  --compare            Compare current execution against the saved baselines",
  "  --json               Emit JSON output to stdout",
  `  --system <id>        Run only for <id> (repeatable: ${SUPPORTED_SYSTEMS.join(", ")})`,
  "  --help, -h           Show this help message and exit 0",
  "",
].join("\n");

/**
 * Strict #3352 argument parser. Pure — performs no I/O.
 */
export function parseArgs(argv) {
  const opts = {
    captureBaseline: false,
    compare: false,
    json: false,
    help: false,
    systems: [],
  };

  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === "--help" || arg === "-h") {
      opts.help = true;
    } else if (arg === "--capture-baseline") {
      opts.captureBaseline = true;
    } else if (arg === "--compare") {
      opts.compare = true;
    } else if (arg === "--json") {
      opts.json = true;
    } else if (arg === "--system") {
      if (i + 1 >= argv.length || argv[i + 1].startsWith("-")) {
        return { ok: false, error: `option '--system' requires a value` };
      }
      const sys = argv[++i];
      if (!SUPPORTED_SYSTEMS.includes(sys)) {
        return {
          ok: false,
          error: `unknown system '${sys}' for '--system' (expected one of: ${SUPPORTED_SYSTEMS.join(", ")})`,
        };
      }
      if (!opts.systems.includes(sys)) opts.systems.push(sys);
    } else if (arg.startsWith("--system=")) {
      const sys = arg.slice("--system=".length);
      if (!sys) {
        return { ok: false, error: `option '--system=' requires a non-empty value` };
      }
      if (!SUPPORTED_SYSTEMS.includes(sys)) {
        return {
          ok: false,
          error: `unknown system '${sys}' for '--system' (expected one of: ${SUPPORTED_SYSTEMS.join(", ")})`,
        };
      }
      if (!opts.systems.includes(sys)) opts.systems.push(sys);
    } else if (arg.startsWith("-")) {
      return { ok: false, error: `unknown option '${arg}'` };
    } else {
      return { ok: false, error: `unexpected positional argument '${arg}'` };
    }
  }

  if (opts.captureBaseline && opts.compare) {
    return { ok: false, error: `'--capture-baseline' and '--compare' are mutually exclusive` };
  }

  if (opts.systems.length === 0) {
    opts.systems = opts.captureBaseline
      ? [...BASELINE_SYSTEMS, ...RETRO_CONSOLE_SYSTEMS]
      : [...SUPPORTED_SYSTEMS];
  }

  return { ok: true, opts };
}

function readFixtureBytes(systemId, filename) {
  const fullPath = path.join(FIXTURES_DIR, systemId, filename);
  return new Uint8Array(fs.readFileSync(fullPath));
}

function maybeReadCoreWasm(systemId) {
  const wasmSlug = systemId.replace(/-/g, "_");
  const wasmPath = path.join(FIXTURES_DIR, systemId, "core", `${wasmSlug}_core.wasm`);
  if (!fs.existsSync(wasmPath)) return null;
  return new Uint8Array(fs.readFileSync(wasmPath));
}

function roundMs(n) {
  return Number(n.toFixed(6));
}

function computeStats(samples, { opsPerSample = 1, unit = "ops/sec" } = {}) {
  const sorted = [...samples].sort((a, b) => a - b);
  const n = sorted.length;
  const sum = sorted.reduce((acc, v) => acc + v, 0);
  const meanMs = sum / n;
  const medianMs = n % 2 === 1 ? sorted[(n - 1) / 2] : (sorted[n / 2 - 1] + sorted[n / 2]) / 2;
  const p95Idx = Math.min(n - 1, Math.ceil(n * 0.95) - 1);
  const p95Ms = sorted[p95Idx];
  const minMs = sorted[0];
  const maxMs = sorted[n - 1];
  const throughputOpsPerSec = meanMs > 0 ? (1000 / meanMs) * opsPerSample : 0;
  return {
    samples: n,
    meanMs: roundMs(meanMs),
    medianMs: roundMs(medianMs),
    p95Ms: roundMs(p95Ms),
    minMs: roundMs(minMs),
    maxMs: roundMs(maxMs),
    throughputOpsPerSec: Number(throughputOpsPerSec.toFixed(2)),
    throughputUnit: unit,
  };
}

function extractDiagnosticsSubset(diag) {
  const keys = [
    "loaded",
    "running",
    "paused",
    "halted",
    "frameCount",
    "cycles",
    "pc",
    "stepMode",
    "instructionStep",
    "memBytes",
    "lastErrorCode",
    "fuelUsed",
    "maxFuelPerFrame",
    "width",
    "height",
  ];
  const subset = {};
  for (const k of keys) {
    if (k in diag) subset[k] = diag[k];
  }
  return subset;
}

function extractDebugStateShape(dbg) {
  const registers = dbg.registers && typeof dbg.registers === "object" ? { ...dbg.registers } : {};
  const flags = dbg.flags && typeof dbg.flags === "object" ? { ...dbg.flags } : {};
  const regions = Array.isArray(dbg.regions) ? dbg.regions.map((r) => r.name) : [];
  return {
    pc: dbg.pc,
    ...(dbg.sp !== undefined ? { sp: dbg.sp } : {}),
    halted: Boolean(flags.halted),
    flags,
    registersKeys: Object.keys(registers).sort(),
    registers,
    memorySize: dbg.memorySize,
    vramSize: dbg.vramSize ?? null,
    memoryRegions: regions,
  };
}

function makeAdapter(systemId, coreWasmBytes) {
  const opt = coreWasmBytes ? { coreWasmBytes } : undefined;
  switch (systemId) {
    case "uxn":
      return createUxnAdapter(opt);
    case "vircon32":
      return createVircon32Adapter(opt);
    case "zmachine":
      return createZmachineAdapter(opt);
    case "glulx":
      return createGlulxAdapter(opt);
    case "zzt":
      return createZztAdapter(opt);
    case "makecode-arcade":
      return createMakeCodeArcadeAdapter(opt);
    case "lowres-nx":
      return createLowresNxAdapter(opt);
    case "tic80":
      return createTic80Adapter(opt);
    case "pico8":
      return createPico8Adapter(opt);
    case "liko12":
      return createLiko12Adapter(opt);
    case "pyxel":
      return createPyxelAdapter(opt);
    default:
      throw new Error(`Unsupported system: ${systemId}`);
  }
}

function benchUxn() {
  const coreWasmBytes = maybeReadCoreWasm("uxn");
  const beaconRom = readFixtureBytes("uxn", "beacon.rom");
  const denyProbeRom = readFixtureBytes("uxn", "deny-probe.rom");

  // 1. Golden capture: 10 frames with deterministic button input
  const goldenAdapter = makeAdapter("uxn", coreWasmBytes);
  const loadStart = performance.now();
  const loadRes = goldenAdapter.load(beaconRom, { cartId: "uxn/beacon" });
  const singleLoadMs = performance.now() - loadStart;
  if (!loadRes.ok) throw new Error(`uxn load failed: ${JSON.stringify(loadRes)}`);

  for (let f = 1; f <= 10; f += 1) {
    if (f >= 2) {
      const buttons = f % 2 === 0 ? UXN_BUTTON.RIGHT | UXN_BUTTON.A : UXN_BUTTON.DOWN;
      goldenAdapter.setInput({ buttons });
    }
    const r = goldenAdapter.runFrame();
    if (!r.ok) throw new Error(`uxn golden frame ${f} failed: ${JSON.stringify(r)}`);
  }

  const frame = goldenAdapter.getFrame();
  const diag = goldenAdapter.getDiagnostics();
  const dbg = goldenAdapter.getDebugState();
  const audioEvents = goldenAdapter.getAudioEvents().map((e) => ({ ...e }));

  // Device denials via deny-probe.rom
  const denyAdapter = makeAdapter("uxn", coreWasmBytes);
  const denyLoad = denyAdapter.load(denyProbeRom, { cartId: "uxn/deny-probe" });
  if (!denyLoad.ok) throw new Error(`uxn deny-probe load failed: ${JSON.stringify(denyLoad)}`);
  const denyFrame = denyAdapter.runFrame();
  if (!denyFrame.ok) throw new Error(`uxn deny-probe runFrame failed: ${JSON.stringify(denyFrame)}`);
  const rawDenials = denyAdapter.getDeviceDenials();
  const deviceDenials = {
    total: rawDenials.total,
    byDevice: { ...rawDenials.byDevice },
  };

  // 2. Timing benchmark: 5 loads + 20 warmup frames + 200 measured frames
  const loadSamples = [singleLoadMs];
  for (let i = 0; i < 4; i += 1) {
    const a = makeAdapter("uxn", coreWasmBytes);
    const t0 = performance.now();
    const res = a.load(beaconRom, { cartId: "uxn/beacon" });
    loadSamples.push(performance.now() - t0);
    if (!res.ok) throw new Error(`uxn load bench failed: ${JSON.stringify(res)}`);
  }

  const benchAdapter = makeAdapter("uxn", coreWasmBytes);
  benchAdapter.load(beaconRom, { cartId: "uxn/beacon" });
  const warmupFrames = 20;
  const measuredFrames = 200;
  for (let i = 0; i < warmupFrames; i += 1) {
    benchAdapter.setInput({ buttons: i % 2 === 0 ? UXN_BUTTON.RIGHT : UXN_BUTTON.LEFT });
    benchAdapter.runFrame();
  }
  const frameSamples = [];
  for (let i = 0; i < measuredFrames; i += 1) {
    const buttons = i % 4 === 0 ? UXN_BUTTON.RIGHT | UXN_BUTTON.A : i % 4 === 2 ? UXN_BUTTON.LEFT : 0;
    benchAdapter.setInput({ buttons });
    const t0 = performance.now();
    const r = benchAdapter.runFrame();
    frameSamples.push(performance.now() - t0);
    if (!r.ok) throw new Error(`uxn bench frame ${i} failed: ${JSON.stringify(r)}`);
  }

  return {
    systemId: "uxn",
    executionTier: diag.executionTier,
    backend: coreWasmBytes ? "wasm" : "js",
    fixture: "beacon.rom",
    fixtureSha256: sha256Hex(beaconRom),
    golden: {
      framesRun: 10,
      frameWidth: frame.width,
      frameHeight: frame.height,
      frameFormat: frame.format,
      rgbaSha256: sha256Hex(frame.rgba),
      diagnosticsKeys: Object.keys(diag).sort(),
      diagnosticsSubset: extractDiagnosticsSubset(diag),
      debugStateShape: extractDebugStateShape(dbg),
      audioEvents,
      deviceDenials,
    },
    timing: {
      workload: "beacon.rom (20 warmup + 200 measured frames)",
      warmupRuns: warmupFrames,
      measuredRuns: measuredFrames,
      loadMs: computeStats(loadSamples, { unit: "loads/sec" }).medianMs,
      ...computeStats(frameSamples, { unit: "frames/sec" }),
    },
  };
}

function benchVircon32() {
  const coreWasmBytes = maybeReadCoreWasm("vircon32");
  const beaconV32 = readFixtureBytes("vircon32", "beacon.v32");

  // 1. Golden capture: 10 frames with deterministic button input
  const goldenAdapter = makeAdapter("vircon32", coreWasmBytes);
  const loadStart = performance.now();
  const loadRes = goldenAdapter.load(beaconV32, { cartId: "vircon32/beacon" });
  const singleLoadMs = performance.now() - loadStart;
  if (!loadRes.ok) throw new Error(`vircon32 load failed: ${JSON.stringify(loadRes)}`);

  for (let f = 1; f <= 10; f += 1) {
    if (f >= 2) {
      const buttons = f % 2 === 0 ? V32_BUTTON.RIGHT | V32_BUTTON.A : V32_BUTTON.DOWN;
      goldenAdapter.setInput({ buttons });
    }
    const r = goldenAdapter.runFrame();
    if (!r.ok) throw new Error(`vircon32 golden frame ${f} failed: ${JSON.stringify(r)}`);
  }

  const frame = goldenAdapter.getFrame();
  const diag = goldenAdapter.getDiagnostics();
  const dbg = goldenAdapter.getDebugState();
  const audioEvents = goldenAdapter.getAudioEvents().map((e) => ({ ...e }));
  const memoryCardHead = Array.from(goldenAdapter.getMemoryCard().subarray(0, 8));

  // 2. Timing benchmark: 5 loads + 20 warmup frames + 200 measured frames
  const loadSamples = [singleLoadMs];
  for (let i = 0; i < 4; i += 1) {
    const a = makeAdapter("vircon32", coreWasmBytes);
    const t0 = performance.now();
    const res = a.load(beaconV32, { cartId: "vircon32/beacon" });
    loadSamples.push(performance.now() - t0);
    if (!res.ok) throw new Error(`vircon32 load bench failed: ${JSON.stringify(res)}`);
  }

  const benchAdapter = makeAdapter("vircon32", coreWasmBytes);
  benchAdapter.load(beaconV32, { cartId: "vircon32/beacon" });
  const warmupFrames = 20;
  const measuredFrames = 200;
  for (let i = 0; i < warmupFrames; i += 1) {
    benchAdapter.setInput({ buttons: i % 2 === 0 ? V32_BUTTON.RIGHT : V32_BUTTON.LEFT });
    benchAdapter.runFrame();
  }
  const frameSamples = [];
  for (let i = 0; i < measuredFrames; i += 1) {
    const buttons = i % 4 === 0 ? V32_BUTTON.RIGHT | V32_BUTTON.A : i % 4 === 2 ? V32_BUTTON.LEFT : 0;
    benchAdapter.setInput({ buttons });
    const t0 = performance.now();
    const r = benchAdapter.runFrame();
    frameSamples.push(performance.now() - t0);
    if (!r.ok) throw new Error(`vircon32 bench frame ${i} failed: ${JSON.stringify(r)}`);
  }

  return {
    systemId: "vircon32",
    executionTier: diag.executionTier,
    backend: coreWasmBytes ? "wasm" : "js",
    fixture: "beacon.v32",
    fixtureSha256: sha256Hex(beaconV32),
    golden: {
      framesRun: 10,
      frameWidth: frame.width,
      frameHeight: frame.height,
      frameFormat: frame.format,
      rgbaSha256: sha256Hex(frame.rgba),
      diagnosticsKeys: Object.keys(diag).sort(),
      diagnosticsSubset: extractDiagnosticsSubset(diag),
      debugStateShape: extractDebugStateShape(dbg),
      audioEvents,
      memoryCardHead,
    },
    timing: {
      workload: "beacon.v32 (20 warmup + 200 measured frames)",
      warmupRuns: warmupFrames,
      measuredRuns: measuredFrames,
      loadMs: computeStats(loadSamples, { unit: "loads/sec" }).medianMs,
      ...computeStats(frameSamples, { unit: "frames/sec" }),
    },
  };
}

function benchZmachine() {
  const coreWasmBytes = maybeReadCoreWasm("zmachine");
  const beaconZ3 = readFixtureBytes("zmachine", "beacon.z3");
  const infLoopZ3 = readFixtureBytes("zmachine", "infinite-loop.z3");

  // 1. Golden capture: deterministic interactive session on beacon.z3
  const goldenAdapter = makeAdapter("zmachine", coreWasmBytes);
  const loadStart = performance.now();
  const loadRes = goldenAdapter.load(beaconZ3, { cartId: "zmachine/beacon-z3" });
  const singleLoadMs = performance.now() - loadStart;
  if (!loadRes.ok) throw new Error(`zmachine load failed: ${JSON.stringify(loadRes)}`);

  const startRes = goldenAdapter.runFrame();
  if (!startRes.ok) throw new Error(`zmachine initial runFrame failed: ${JSON.stringify(startRes)}`);
  for (const cmd of ["go", "take", "look", "go", "quit"]) {
    const r = goldenAdapter.sendText(cmd);
    if (!r.ok) throw new Error(`zmachine sendText('${cmd}') failed: ${JSON.stringify(r)}`);
  }

  const textOutput = goldenAdapter.getTextOutput();
  const frame = goldenAdapter.getFrame();
  const diag = goldenAdapter.getDiagnostics();
  const dbg = goldenAdapter.getDebugState();

  // 2. Load timing (5 loads)
  const loadSamples = [singleLoadMs];
  for (let i = 0; i < 4; i += 1) {
    const a = makeAdapter("zmachine", coreWasmBytes);
    const t0 = performance.now();
    const res = a.load(beaconZ3, { cartId: "zmachine/beacon-z3" });
    loadSamples.push(performance.now() - t0);
    if (!res.ok) throw new Error(`zmachine load bench failed: ${JSON.stringify(res)}`);
  }

  // 3. Primary timing benchmark: infinite-loop.z3 100k-instruction fuel run
  const fuelAdapter = makeAdapter("zmachine", coreWasmBytes);
  const fuelLoad = fuelAdapter.load(infLoopZ3, { cartId: "zmachine/infinite-loop" });
  if (!fuelLoad.ok) throw new Error(`zmachine infinite-loop load failed: ${JSON.stringify(fuelLoad)}`);
  const warmupFuel = 5;
  const measuredFuel = 30;
  for (let i = 0; i < warmupFuel; i += 1) {
    fuelAdapter.resetSameRom();
    fuelAdapter.runFrame();
  }
  const fuelSamples = [];
  for (let i = 0; i < measuredFuel; i += 1) {
    fuelAdapter.resetSameRom();
    const t0 = performance.now();
    const r = fuelAdapter.runFrame();
    fuelSamples.push(performance.now() - t0);
    if (r.code !== "fuel_exhausted") {
      throw new Error(`zmachine infinite-loop expected fuel_exhausted, got: ${JSON.stringify(r)}`);
    }
  }

  // 4. Session timing benchmark: beacon.z3 interactive turn sequence
  const sessionAdapter = makeAdapter("zmachine", coreWasmBytes);
  sessionAdapter.load(beaconZ3, { cartId: "zmachine/beacon-z3" });
  const warmupSessions = 5;
  const measuredSessions = 50;
  const runSession = () => {
    sessionAdapter.resetSameRom();
    sessionAdapter.runFrame();
    sessionAdapter.sendText("go");
    sessionAdapter.sendText("take");
    sessionAdapter.sendText("look");
    sessionAdapter.sendText("go");
    sessionAdapter.sendText("quit");
  };
  for (let i = 0; i < warmupSessions; i += 1) runSession();
  const sessionSamples = [];
  for (let i = 0; i < measuredSessions; i += 1) {
    const t0 = performance.now();
    runSession();
    sessionSamples.push(performance.now() - t0);
  }

  return {
    systemId: "zmachine",
    executionTier: diag.executionTier,
    backend: coreWasmBytes ? "wasm" : "js",
    fixture: "beacon.z3",
    fixtureSha256: sha256Hex(beaconZ3),
    golden: {
      commands: ["go", "take", "look", "go", "quit"],
      textOutput,
      textOutputSha256: sha256Hex(new TextEncoder().encode(textOutput)),
      frameWidth: frame.width,
      frameHeight: frame.height,
      frameFormat: frame.format,
      rgbaSha256: sha256Hex(frame.rgba),
      diagnosticsKeys: Object.keys(diag).sort(),
      diagnosticsSubset: extractDiagnosticsSubset(diag),
      debugStateShape: extractDebugStateShape(dbg),
    },
    timing: {
      workload: "infinite-loop.z3 (5 warmup + 30 measured 100k-instr fuel runs)",
      warmupRuns: warmupFuel,
      measuredRuns: measuredFuel,
      loadMs: computeStats(loadSamples, { unit: "loads/sec" }).medianMs,
      ...computeStats(fuelSamples, { opsPerSample: 100, unit: "k-instr/sec" }),
    },
    sessionTiming: {
      workload: "beacon.z3 (5 warmup + 50 measured 5-turn sessions)",
      warmupRuns: warmupSessions,
      measuredRuns: measuredSessions,
      ...computeStats(sessionSamples, { opsPerSample: 5, unit: "turns/sec" }),
    },
  };
}

function benchGlulx() {
  const coreWasmBytes = maybeReadCoreWasm("glulx");
  const beaconUlx = readFixtureBytes("glulx", "beacon.ulx");
  const infLoopUlx = readFixtureBytes("glulx", "infinite-loop.ulx");

  // 1. Golden capture: deterministic interactive session on beacon.ulx
  const goldenAdapter = makeAdapter("glulx", coreWasmBytes);
  const loadStart = performance.now();
  const loadRes = goldenAdapter.load(beaconUlx, { cartId: "glulx/beacon-ulx" });
  const singleLoadMs = performance.now() - loadStart;
  if (!loadRes.ok) throw new Error(`glulx load failed: ${JSON.stringify(loadRes)}`);

  const startRes = goldenAdapter.runFrame();
  if (!startRes.ok) throw new Error(`glulx initial runFrame failed: ${JSON.stringify(startRes)}`);
  for (const cmd of ["probe", "go", "take", "look", "go", "quit"]) {
    const r = goldenAdapter.sendText(cmd);
    if (!r.ok) throw new Error(`glulx sendText('${cmd}') failed: ${JSON.stringify(r)}`);
  }

  const textOutput = goldenAdapter.getTextOutput();
  const frame = goldenAdapter.getFrame();
  const diag = goldenAdapter.getDiagnostics();
  const dbg = goldenAdapter.getDebugState();
  const rawDenials = goldenAdapter.getGlkDenials();
  const glkDenials = {
    total: rawDenials.total,
    bySelector: { ...rawDenials.bySelector },
  };

  // 2. Load timing (5 loads)
  const loadSamples = [singleLoadMs];
  for (let i = 0; i < 4; i += 1) {
    const a = makeAdapter("glulx", coreWasmBytes);
    const t0 = performance.now();
    const res = a.load(beaconUlx, { cartId: "glulx/beacon-ulx" });
    loadSamples.push(performance.now() - t0);
    if (!res.ok) throw new Error(`glulx load bench failed: ${JSON.stringify(res)}`);
  }

  // 3. Primary timing benchmark: infinite-loop.ulx 100k-instruction fuel run
  const fuelAdapter = makeAdapter("glulx", coreWasmBytes);
  const fuelLoad = fuelAdapter.load(infLoopUlx, { cartId: "glulx/infinite-loop" });
  if (!fuelLoad.ok) throw new Error(`glulx infinite-loop load failed: ${JSON.stringify(fuelLoad)}`);
  const warmupFuel = 5;
  const measuredFuel = 30;
  for (let i = 0; i < warmupFuel; i += 1) {
    fuelAdapter.resetSameRom();
    fuelAdapter.runFrame();
  }
  const fuelSamples = [];
  for (let i = 0; i < measuredFuel; i += 1) {
    fuelAdapter.resetSameRom();
    const t0 = performance.now();
    const r = fuelAdapter.runFrame();
    fuelSamples.push(performance.now() - t0);
    if (r.code !== "fuel_exhausted") {
      throw new Error(`glulx infinite-loop expected fuel_exhausted, got: ${JSON.stringify(r)}`);
    }
  }

  // 4. Session timing benchmark: beacon.ulx interactive turn sequence
  const sessionAdapter = makeAdapter("glulx", coreWasmBytes);
  sessionAdapter.load(beaconUlx, { cartId: "glulx/beacon-ulx" });
  const warmupSessions = 5;
  const measuredSessions = 50;
  const runSession = () => {
    sessionAdapter.resetSameRom();
    sessionAdapter.runFrame();
    sessionAdapter.sendText("probe");
    sessionAdapter.sendText("go");
    sessionAdapter.sendText("take");
    sessionAdapter.sendText("look");
    sessionAdapter.sendText("go");
    sessionAdapter.sendText("quit");
  };
  for (let i = 0; i < warmupSessions; i += 1) runSession();
  const sessionSamples = [];
  for (let i = 0; i < measuredSessions; i += 1) {
    const t0 = performance.now();
    runSession();
    sessionSamples.push(performance.now() - t0);
  }

  return {
    systemId: "glulx",
    executionTier: diag.executionTier,
    backend: coreWasmBytes ? "wasm" : "js",
    fixture: "beacon.ulx",
    fixtureSha256: sha256Hex(beaconUlx),
    golden: {
      commands: ["probe", "go", "take", "look", "go", "quit"],
      textOutput,
      textOutputSha256: sha256Hex(new TextEncoder().encode(textOutput)),
      frameWidth: frame.width,
      frameHeight: frame.height,
      frameFormat: frame.format,
      rgbaSha256: sha256Hex(frame.rgba),
      diagnosticsKeys: Object.keys(diag).sort(),
      diagnosticsSubset: extractDiagnosticsSubset(diag),
      debugStateShape: extractDebugStateShape(dbg),
      glkDenials,
    },
    timing: {
      workload: "infinite-loop.ulx (5 warmup + 30 measured 100k-instr fuel runs)",
      warmupRuns: warmupFuel,
      measuredRuns: measuredFuel,
      loadMs: computeStats(loadSamples, { unit: "loads/sec" }).medianMs,
      ...computeStats(fuelSamples, { opsPerSample: 100, unit: "k-instr/sec" }),
    },
    sessionTiming: {
      workload: "beacon.ulx (5 warmup + 50 measured 6-turn sessions)",
      warmupRuns: warmupSessions,
      measuredRuns: measuredSessions,
      ...computeStats(sessionSamples, { opsPerSample: 6, unit: "turns/sec" }),
    },
  };
}

function benchZzt() {
  const coreWasmBytes = maybeReadCoreWasm("zzt");
  const beaconZzt = readFixtureBytes("zzt", "beacon_hall.zzt");
  const oopLoopZzt = readFixtureBytes("zzt", "oop-loop.zzt");

  // 1. Golden capture: deterministic turn & movement sequence on beacon_hall.zzt
  const goldenAdapter = makeAdapter("zzt", coreWasmBytes);
  const loadStart = performance.now();
  const loadRes = goldenAdapter.load(beaconZzt, { cartId: "zzt/beacon-hall" });
  const singleLoadMs = performance.now() - loadStart;
  if (!loadRes.ok) throw new Error(`zzt load failed: ${JSON.stringify(loadRes)}`);

  const t1 = goldenAdapter.runFrame();
  if (!t1.ok) throw new Error(`zzt golden turn 1 failed: ${JSON.stringify(t1)}`);
  const moves = ["east", "east", "east", "east", "south"];
  for (let i = 0; i < moves.length; i += 1) {
    goldenAdapter.setInput({ dir: moves[i] });
    const r = goldenAdapter.runFrame();
    if (!r.ok) throw new Error(`zzt golden move ${i + 2} (${moves[i]}) failed: ${JSON.stringify(r)}`);
  }

  const frame = goldenAdapter.getFrame();
  const textScreen = goldenAdapter.getTextScreen();
  const textOutput = textScreen.lines.join("\n");
  const diag = goldenAdapter.getDiagnostics();
  const dbg = goldenAdapter.getDebugState();
  const audioEvents = goldenAdapter.getAudioEvents().map((e) => ({ ...e }));

  // 2. Load timing (5 loads)
  const loadSamples = [singleLoadMs];
  for (let i = 0; i < 4; i += 1) {
    const a = makeAdapter("zzt", coreWasmBytes);
    const t0 = performance.now();
    const res = a.load(beaconZzt, { cartId: "zzt/beacon-hall" });
    loadSamples.push(performance.now() - t0);
    if (!res.ok) throw new Error(`zzt load bench failed: ${JSON.stringify(res)}`);
  }

  // 3. Primary timing benchmark: oop-loop.zzt 10k-fuel OOP execution run
  const fuelAdapter = makeAdapter("zzt", coreWasmBytes);
  const fuelLoad = fuelAdapter.load(oopLoopZzt, { cartId: "zzt/oop-loop" });
  if (!fuelLoad.ok) throw new Error(`zzt oop-loop load failed: ${JSON.stringify(fuelLoad)}`);
  const warmupFuel = 5;
  const measuredFuel = 30;
  for (let i = 0; i < warmupFuel; i += 1) {
    fuelAdapter.resetSameRom();
    fuelAdapter.runFrame();
  }
  const fuelSamples = [];
  for (let i = 0; i < measuredFuel; i += 1) {
    fuelAdapter.resetSameRom();
    const t0 = performance.now();
    const r = fuelAdapter.runFrame();
    fuelSamples.push(performance.now() - t0);
    if (r.code !== "oop_loop_limit") {
      throw new Error(`zzt oop-loop expected oop_loop_limit, got: ${JSON.stringify(r)}`);
    }
  }

  // 4. Session timing benchmark: beacon_hall.zzt 6-turn + render sequence
  const sessionAdapter = makeAdapter("zzt", coreWasmBytes);
  sessionAdapter.load(beaconZzt, { cartId: "zzt/beacon-hall" });
  const warmupSessions = 5;
  const measuredSessions = 50;
  const runSession = () => {
    sessionAdapter.resetSameRom();
    sessionAdapter.runFrame();
    for (const dir of moves) {
      sessionAdapter.setInput({ dir });
      sessionAdapter.runFrame();
    }
    sessionAdapter.getFrame();
  };
  for (let i = 0; i < warmupSessions; i += 1) runSession();
  const sessionSamples = [];
  for (let i = 0; i < measuredSessions; i += 1) {
    const t0 = performance.now();
    runSession();
    sessionSamples.push(performance.now() - t0);
  }

  return {
    systemId: "zzt",
    executionTier: diag.executionTier,
    backend: coreWasmBytes ? "wasm" : "js",
    fixture: "beacon_hall.zzt",
    fixtureSha256: sha256Hex(beaconZzt),
    golden: {
      framesRun: 1 + moves.length,
      moves,
      textOutput,
      textOutputSha256: sha256Hex(new TextEncoder().encode(textOutput)),
      frameWidth: frame.width,
      frameHeight: frame.height,
      frameFormat: frame.format || "rgba8888",
      rgbaSha256: sha256Hex(frame.rgba),
      diagnosticsKeys: Object.keys(diag).sort(),
      diagnosticsSubset: extractDiagnosticsSubset(diag),
      debugStateShape: extractDebugStateShape(dbg),
      audioEvents,
    },
    timing: {
      workload: "oop-loop.zzt (5 warmup + 30 measured 10k-fuel OOP runs)",
      warmupRuns: warmupFuel,
      measuredRuns: measuredFuel,
      loadMs: computeStats(loadSamples, { unit: "loads/sec" }).medianMs,
      ...computeStats(fuelSamples, { opsPerSample: 10, unit: "k-fuel/sec" }),
    },
    sessionTiming: {
      workload: "beacon_hall.zzt (5 warmup + 50 measured 6-turn + render sessions)",
      warmupRuns: warmupSessions,
      measuredRuns: measuredSessions,
      ...computeStats(sessionSamples, { opsPerSample: 6, unit: "turns/sec" }),
    },
  };
}

function benchMakecodeArcade() {
  const coreWasmBytes = maybeReadCoreWasm("makecode-arcade");
  const spriteDash = readFixtureBytes("makecode-arcade", "sprite_dash.mkcd");

  // 1. Golden capture: 10 frames with deterministic controller input exercising
  //    movement, coin collision scoring, sprite.say, muted tone, and RNG reposition
  const goldenAdapter = makeAdapter("makecode-arcade", coreWasmBytes);
  const loadStart = performance.now();
  const loadRes = goldenAdapter.load(spriteDash, { cartId: "makecode-arcade/sprite-dash" });
  const singleLoadMs = performance.now() - loadStart;
  if (!loadRes.ok) throw new Error(`makecode-arcade load failed: ${JSON.stringify(loadRes)}`);

  const goldenInputs = [
    0,
    ARCADE_BUTTON.RIGHT,
    ARCADE_BUTTON.RIGHT,
    ARCADE_BUTTON.DOWN,
    ARCADE_BUTTON.LEFT,
    ARCADE_BUTTON.RIGHT | ARCADE_BUTTON.A,
    ARCADE_BUTTON.UP,
    ARCADE_BUTTON.RIGHT,
    ARCADE_BUTTON.DOWN | ARCADE_BUTTON.B,
    ARCADE_BUTTON.LEFT,
  ];
  for (let f = 0; f < goldenInputs.length; f += 1) {
    goldenAdapter.setInput({ buttons: goldenInputs[f] });
    const r = goldenAdapter.runFrame();
    if (!r.ok) throw new Error(`makecode-arcade golden frame ${f + 1} failed: ${JSON.stringify(r)}`);
  }

  const frame = goldenAdapter.getFrame();
  const diag = goldenAdapter.getDiagnostics();
  const dbg = goldenAdapter.getDebugState();
  const audioEvents = goldenAdapter.getAudioEvents().map((e) => ({ ...e }));

  // 2. Timing benchmark: 5 loads + 20 warmup frames + 200 measured frames
  const loadSamples = [singleLoadMs];
  for (let i = 0; i < 4; i += 1) {
    const a = makeAdapter("makecode-arcade", coreWasmBytes);
    const t0 = performance.now();
    const res = a.load(spriteDash, { cartId: "makecode-arcade/sprite-dash" });
    loadSamples.push(performance.now() - t0);
    if (!res.ok) throw new Error(`makecode-arcade load bench failed: ${JSON.stringify(res)}`);
  }

  const benchAdapter = makeAdapter("makecode-arcade", coreWasmBytes);
  benchAdapter.load(spriteDash, { cartId: "makecode-arcade/sprite-dash" });
  const warmupFrames = 20;
  const measuredFrames = 200;
  for (let i = 0; i < warmupFrames; i += 1) {
    benchAdapter.setInput({ buttons: i % 2 === 0 ? ARCADE_BUTTON.RIGHT : ARCADE_BUTTON.LEFT });
    benchAdapter.runFrame();
  }
  const frameSamples = [];
  for (let i = 0; i < measuredFrames; i += 1) {
    const buttons =
      i % 4 === 0
        ? ARCADE_BUTTON.RIGHT | ARCADE_BUTTON.A
        : i % 4 === 1
          ? ARCADE_BUTTON.DOWN
          : i % 4 === 2
            ? ARCADE_BUTTON.LEFT
            : ARCADE_BUTTON.UP;
    benchAdapter.setInput({ buttons });
    const t0 = performance.now();
    const r = benchAdapter.runFrame();
    frameSamples.push(performance.now() - t0);
    if (!r.ok) throw new Error(`makecode-arcade bench frame ${i} failed: ${JSON.stringify(r)}`);
  }

  return {
    systemId: "makecode-arcade",
    executionTier: diag.executionTier,
    backend: coreWasmBytes ? "wasm" : "js",
    fixture: "sprite_dash.mkcd",
    fixtureSha256: sha256Hex(spriteDash),
    golden: {
      framesRun: goldenInputs.length,
      frameWidth: frame.width,
      frameHeight: frame.height,
      frameFormat: frame.format || "rgba8888",
      rgbaSha256: sha256Hex(frame.rgba),
      diagnosticsKeys: Object.keys(diag).sort(),
      diagnosticsSubset: extractDiagnosticsSubset(diag),
      debugStateShape: extractDebugStateShape(dbg),
      audioEvents,
    },
    timing: {
      workload: "sprite_dash.mkcd (20 warmup + 200 measured frames)",
      warmupRuns: warmupFrames,
      measuredRuns: measuredFrames,
      loadMs: computeStats(loadSamples, { unit: "loads/sec" }).medianMs,
      ...computeStats(frameSamples, { unit: "frames/sec" }),
    },
  };
}

function benchLowresNx() {
  const coreWasmBytes = maybeReadCoreWasm("lowres-nx");
  const starboxNx = readFixtureBytes("lowres-nx", "starbox.nx");

  // 1. Golden capture: 10 frames with deterministic joyMask input exercising
  //    palette/draw primitives, movement, BUTTON TAP rising-edge POKE & PLAY
  const goldenAdapter = makeAdapter("lowres-nx", coreWasmBytes);
  const loadStart = performance.now();
  const loadRes = goldenAdapter.load(starboxNx, { cartId: "lowres-nx/starbox" });
  const singleLoadMs = performance.now() - loadStart;
  if (!loadRes.ok) throw new Error(`lowres-nx load failed: ${JSON.stringify(loadRes)}`);

  // Bits: UP=1, DOWN=2, LEFT=4, RIGHT=8, A=16, B=32
  const goldenMasks = [0, 8 | 16, 8, 2 | 16, 2, 4 | 16, 4, 1 | 16, 8, 8 | 16];
  for (let f = 0; f < goldenMasks.length; f += 1) {
    goldenAdapter.setInput({ joyMask: goldenMasks[f] });
    const r = goldenAdapter.runFrame();
    if (!r.ok) throw new Error(`lowres-nx golden frame ${f + 1} failed: ${JSON.stringify(r)}`);
  }

  const frame = goldenAdapter.getFrame();
  const diag = goldenAdapter.getDiagnostics();
  const dbg = goldenAdapter.getDebugState();
  const audioEvents = goldenAdapter.getAudioEvents().map((e) => ({ ...e }));
  const storageHead = Array.from(goldenAdapter.getStorage().subarray(0, 8));

  // 2. Timing benchmark: 5 loads + 20 warmup frames + 200 measured frames
  const loadSamples = [singleLoadMs];
  for (let i = 0; i < 4; i += 1) {
    const a = makeAdapter("lowres-nx", coreWasmBytes);
    const t0 = performance.now();
    const res = a.load(starboxNx, { cartId: "lowres-nx/starbox" });
    loadSamples.push(performance.now() - t0);
    if (!res.ok) throw new Error(`lowres-nx load bench failed: ${JSON.stringify(res)}`);
  }

  const benchAdapter = makeAdapter("lowres-nx", coreWasmBytes);
  benchAdapter.load(starboxNx, { cartId: "lowres-nx/starbox" });
  const warmupFrames = 20;
  const measuredFrames = 200;
  for (let i = 0; i < warmupFrames; i += 1) {
    benchAdapter.setInput({ joyMask: i % 2 === 0 ? 8 : 4 });
    benchAdapter.runFrame();
  }
  const frameSamples = [];
  for (let i = 0; i < measuredFrames; i += 1) {
    const joyMask = i % 4 === 0 ? 8 | 16 : i % 4 === 1 ? 2 : i % 4 === 2 ? 4 : 1;
    benchAdapter.setInput({ joyMask });
    const t0 = performance.now();
    const r = benchAdapter.runFrame();
    frameSamples.push(performance.now() - t0);
    if (!r.ok) throw new Error(`lowres-nx bench frame ${i} failed: ${JSON.stringify(r)}`);
  }

  return {
    systemId: "lowres-nx",
    executionTier: diag.executionTier,
    backend: coreWasmBytes ? "wasm" : "js",
    fixture: "starbox.nx",
    fixtureSha256: sha256Hex(starboxNx),
    golden: {
      framesRun: goldenMasks.length,
      frameWidth: frame.width,
      frameHeight: frame.height,
      frameFormat: frame.format || "rgba8888",
      rgbaSha256: sha256Hex(frame.rgba),
      diagnosticsKeys: Object.keys(diag).sort(),
      diagnosticsSubset: extractDiagnosticsSubset(diag),
      debugStateShape: extractDebugStateShape(dbg),
      audioEvents,
      storageHead,
    },
    timing: {
      workload: "starbox.nx (20 warmup + 200 measured frames)",
      warmupRuns: warmupFrames,
      measuredRuns: measuredFrames,
      loadMs: computeStats(loadSamples, { unit: "loads/sec" }).medianMs,
      ...computeStats(frameSamples, { unit: "frames/sec" }),
    },
  };
}

function benchTic80() {
  const coreWasmBytes = maybeReadCoreWasm("tic80");
  const beaconTic = readFixtureBytes("tic80", "beacon.tic");

  // 1. Golden capture: 10 frames with deterministic gamepad input exercising
  //    UP(0)/DOWN(1)/LEFT(2)/RIGHT(3) movement, btnp(4) pmem persistence, sfx, and trace
  const goldenAdapter = makeAdapter("tic80", coreWasmBytes);
  const loadStart = performance.now();
  const loadRes = goldenAdapter.load(beaconTic, { cartId: "tic80/beacon" });
  const singleLoadMs = performance.now() - loadStart;
  if (!loadRes.ok) throw new Error(`tic80 load failed: ${JSON.stringify(loadRes)}`);

  // Bits: UP=1, DOWN=2, LEFT=4, RIGHT=8, A=16
  const goldenMasks = [0, 8 | 16, 8, 2 | 16, 2, 4 | 16, 4, 1 | 16, 8, 8 | 16];
  for (let f = 0; f < goldenMasks.length; f += 1) {
    goldenAdapter.setInput({ buttons: goldenMasks[f] });
    const r = goldenAdapter.runFrame();
    if (!r.ok) throw new Error(`tic80 golden frame ${f + 1} failed: ${JSON.stringify(r)}`);
  }

  const frame = goldenAdapter.getFrame();
  const diag = goldenAdapter.getDiagnostics();
  const dbg = goldenAdapter.getDebugState();
  const audioEvents = goldenAdapter.getAudioEvents().map((e) => ({ ...e }));
  const storageHead = Array.from(goldenAdapter.getPmem().subarray(0, 8));
  const traceEntries = [...goldenAdapter.getTraceEntries()];

  // 2. Timing benchmark: 5 loads + 20 warmup frames + 200 measured frames
  const loadSamples = [singleLoadMs];
  for (let i = 0; i < 4; i += 1) {
    const a = makeAdapter("tic80", coreWasmBytes);
    const t0 = performance.now();
    const res = a.load(beaconTic, { cartId: "tic80/beacon" });
    loadSamples.push(performance.now() - t0);
    if (!res.ok) throw new Error(`tic80 load bench failed: ${JSON.stringify(res)}`);
  }

  const benchAdapter = makeAdapter("tic80", coreWasmBytes);
  benchAdapter.load(beaconTic, { cartId: "tic80/beacon" });
  const warmupFrames = 20;
  const measuredFrames = 200;
  for (let i = 0; i < warmupFrames; i += 1) {
    benchAdapter.setInput({ buttons: i % 2 === 0 ? 8 : 4 });
    benchAdapter.runFrame();
  }
  const frameSamples = [];
  for (let i = 0; i < measuredFrames; i += 1) {
    const buttons = i % 4 === 0 ? 8 | 16 : i % 4 === 1 ? 2 : i % 4 === 2 ? 4 : 1;
    benchAdapter.setInput({ buttons });
    const t0 = performance.now();
    const r = benchAdapter.runFrame();
    frameSamples.push(performance.now() - t0);
    if (!r.ok) throw new Error(`tic80 bench frame ${i} failed: ${JSON.stringify(r)}`);
  }

  return {
    systemId: "tic80",
    executionTier: diag.executionTier,
    backend: coreWasmBytes ? "wasm" : "js",
    fixture: "beacon.tic",
    fixtureSha256: sha256Hex(beaconTic),
    golden: {
      framesRun: goldenMasks.length,
      frameWidth: frame.width,
      frameHeight: frame.height,
      frameFormat: frame.format || "rgba8888",
      rgbaSha256: sha256Hex(frame.rgba),
      diagnosticsKeys: Object.keys(diag).sort(),
      diagnosticsSubset: extractDiagnosticsSubset(diag),
      debugStateShape: extractDebugStateShape(dbg),
      audioEvents,
      storageHead,
      traceEntries,
    },
    timing: {
      workload: "beacon.tic (20 warmup + 200 measured frames)",
      warmupRuns: warmupFrames,
      measuredRuns: measuredFrames,
      loadMs: computeStats(loadSamples, { unit: "loads/sec" }).medianMs,
      ...computeStats(frameSamples, { unit: "frames/sec" }),
    },
  };
}

function benchPico8() {
  const coreWasmBytes = maybeReadCoreWasm("pico8");
  const beaconP8 = readFixtureBytes("pico8", "beacon.p8");

  // 1. Golden capture: 10 frames with deterministic gamepad input exercising
  //    LEFT(0)/RIGHT(1)/UP(2)/DOWN(3) movement, btnp(4) cartdata persistence, sfx, and printh
  const goldenAdapter = makeAdapter("pico8", coreWasmBytes);
  const loadStart = performance.now();
  const loadRes = goldenAdapter.load(beaconP8, { cartId: "pico8/beacon" });
  const singleLoadMs = performance.now() - loadStart;
  if (!loadRes.ok) throw new Error(`pico8 load failed: ${JSON.stringify(loadRes)}`);

  // Bits: LEFT=1, RIGHT=2, UP=4, DOWN=8, O=16
  const goldenMasks = [0, 2 | 16, 2, 8 | 16, 8, 1 | 16, 1, 4 | 16, 2, 2 | 16];
  for (let f = 0; f < goldenMasks.length; f += 1) {
    goldenAdapter.setInput({ buttons: goldenMasks[f] });
    const r = goldenAdapter.runFrame();
    if (!r.ok) throw new Error(`pico8 golden frame ${f + 1} failed: ${JSON.stringify(r)}`);
  }

  const frame = goldenAdapter.getFrame();
  const diag = goldenAdapter.getDiagnostics();
  const dbg = goldenAdapter.getDebugState();
  const audioEvents = goldenAdapter.getAudioEvents().map((e) => ({ ...e }));
  const storageHead = Array.from(goldenAdapter.getCartdata().subarray(0, 8));
  const traceEntries = [...goldenAdapter.getTraceEntries()];

  // 2. Timing benchmark: 5 loads + 20 warmup frames + 200 measured frames
  const loadSamples = [singleLoadMs];
  for (let i = 0; i < 4; i += 1) {
    const a = makeAdapter("pico8", coreWasmBytes);
    const t0 = performance.now();
    const res = a.load(beaconP8, { cartId: "pico8/beacon" });
    loadSamples.push(performance.now() - t0);
    if (!res.ok) throw new Error(`pico8 load bench failed: ${JSON.stringify(res)}`);
  }

  const benchAdapter = makeAdapter("pico8", coreWasmBytes);
  benchAdapter.load(beaconP8, { cartId: "pico8/beacon" });
  const warmupFrames = 20;
  const measuredFrames = 200;
  for (let i = 0; i < warmupFrames; i += 1) {
    benchAdapter.setInput({ buttons: i % 2 === 0 ? 2 : 1 });
    benchAdapter.runFrame();
  }
  const frameSamples = [];
  for (let i = 0; i < measuredFrames; i += 1) {
    const buttons = i % 4 === 0 ? 2 | 16 : i % 4 === 1 ? 8 : i % 4 === 2 ? 1 : 4;
    benchAdapter.setInput({ buttons });
    const t0 = performance.now();
    const r = benchAdapter.runFrame();
    frameSamples.push(performance.now() - t0);
    if (!r.ok) throw new Error(`pico8 bench frame ${i} failed: ${JSON.stringify(r)}`);
  }

  return {
    systemId: "pico8",
    executionTier: diag.executionTier,
    backend: coreWasmBytes ? "wasm" : "js",
    fixture: "beacon.p8",
    fixtureSha256: sha256Hex(beaconP8),
    golden: {
      framesRun: goldenMasks.length,
      frameWidth: frame.width,
      frameHeight: frame.height,
      frameFormat: frame.format || "rgba8888",
      rgbaSha256: sha256Hex(frame.rgba),
      diagnosticsKeys: Object.keys(diag).sort(),
      diagnosticsSubset: extractDiagnosticsSubset(diag),
      debugStateShape: extractDebugStateShape(dbg),
      audioEvents,
      storageHead,
      traceEntries,
    },
    timing: {
      workload: "beacon.p8 (20 warmup + 200 measured frames)",
      warmupRuns: warmupFrames,
      measuredRuns: measuredFrames,
      loadMs: computeStats(loadSamples, { unit: "loads/sec" }).medianMs,
      ...computeStats(frameSamples, { unit: "frames/sec" }),
    },
  };
}

function makeLikoButtons(activeIndices) {
  const buttons = new Array(16).fill(false);
  for (const idx of activeIndices) buttons[idx] = true;
  return buttons;
}

function benchLiko12() {
  const coreWasmBytes = maybeReadCoreWasm("liko12");
  const scoutLk12 = readFixtureBytes("liko12", "scout.lk12");

  // 1. Golden capture: 10 frames with deterministic button input exercising
  //    LEFT(1)/RIGHT(2)/UP(3)/DOWN(4) movement, btnp(5) save_data persistence, and sfx
  const goldenAdapter = makeAdapter("liko12", coreWasmBytes);
  const loadStart = performance.now();
  const loadRes = goldenAdapter.load(scoutLk12, { cartId: "liko12/scout" });
  const singleLoadMs = performance.now() - loadStart;
  if (!loadRes.ok) throw new Error(`liko12 load failed: ${JSON.stringify(loadRes)}`);

  const goldenButtonSets = [[], [2, 5], [2], [4, 5], [4], [1, 5], [1], [3, 5], [2], [2, 5]];
  for (let f = 0; f < goldenButtonSets.length; f += 1) {
    goldenAdapter.setInput({ buttons: makeLikoButtons(goldenButtonSets[f]) });
    const r = goldenAdapter.runFrame();
    if (!r.ok) throw new Error(`liko12 golden frame ${f + 1} failed: ${JSON.stringify(r)}`);
  }

  const frame = goldenAdapter.getFrame();
  const diag = goldenAdapter.getDiagnostics();
  const dbg = goldenAdapter.getDebugState();
  const audioEvents = goldenAdapter.getAudioEvents().map((e) => ({ ...e }));
  const storageHead = Array.from(goldenAdapter.getStorage().subarray(0, 8));

  // 2. Timing benchmark: 5 loads + 20 warmup frames + 200 measured frames
  const loadSamples = [singleLoadMs];
  for (let i = 0; i < 4; i += 1) {
    const a = makeAdapter("liko12", coreWasmBytes);
    const t0 = performance.now();
    const res = a.load(scoutLk12, { cartId: "liko12/scout" });
    loadSamples.push(performance.now() - t0);
    if (!res.ok) throw new Error(`liko12 load bench failed: ${JSON.stringify(res)}`);
  }

  const benchAdapter = makeAdapter("liko12", coreWasmBytes);
  benchAdapter.load(scoutLk12, { cartId: "liko12/scout" });
  const warmupFrames = 20;
  const measuredFrames = 200;
  const rightBtn = makeLikoButtons([2]);
  const leftBtn = makeLikoButtons([1]);
  const rightPingBtn = makeLikoButtons([2, 5]);
  const downBtn = makeLikoButtons([4]);
  const upBtn = makeLikoButtons([3]);
  for (let i = 0; i < warmupFrames; i += 1) {
    benchAdapter.setInput({ buttons: i % 2 === 0 ? rightBtn : leftBtn });
    benchAdapter.runFrame();
  }
  const frameSamples = [];
  for (let i = 0; i < measuredFrames; i += 1) {
    const buttons = i % 4 === 0 ? rightPingBtn : i % 4 === 1 ? downBtn : i % 4 === 2 ? leftBtn : upBtn;
    benchAdapter.setInput({ buttons });
    const t0 = performance.now();
    const r = benchAdapter.runFrame();
    frameSamples.push(performance.now() - t0);
    if (!r.ok) throw new Error(`liko12 bench frame ${i} failed: ${JSON.stringify(r)}`);
  }

  return {
    systemId: "liko12",
    executionTier: diag.executionTier,
    backend: coreWasmBytes ? "wasm" : "js",
    fixture: "scout.lk12",
    fixtureSha256: sha256Hex(scoutLk12),
    golden: {
      framesRun: goldenButtonSets.length,
      frameWidth: frame.width,
      frameHeight: frame.height,
      frameFormat: frame.format || "rgba8888",
      rgbaSha256: sha256Hex(frame.rgba),
      diagnosticsKeys: Object.keys(diag).sort(),
      diagnosticsSubset: extractDiagnosticsSubset(diag),
      debugStateShape: extractDebugStateShape(dbg),
      audioEvents,
      storageHead,
    },
    timing: {
      workload: "scout.lk12 (20 warmup + 200 measured frames)",
      warmupRuns: warmupFrames,
      measuredRuns: measuredFrames,
      loadMs: computeStats(loadSamples, { unit: "loads/sec" }).medianMs,
      ...computeStats(frameSamples, { unit: "frames/sec" }),
    },
  };
}

function benchPyxel() {
  const coreWasmBytes = maybeReadCoreWasm("pyxel");
  const beaconPyxapp = readFixtureBytes("pyxel", "beacon.pyxapp");

  // 1. Golden capture: 10 frames with deterministic keyboard input exercising
  //    Arrow movement, btnp(KEY_Z) save_data persistence, muted play, and f-string text
  const goldenAdapter = makeAdapter("pyxel", coreWasmBytes);
  const loadStart = performance.now();
  const loadRes = goldenAdapter.load(beaconPyxapp, { cartId: "pyxel/beacon" });
  const singleLoadMs = performance.now() - loadStart;
  if (!loadRes.ok) throw new Error(`pyxel load failed: ${JSON.stringify(loadRes)}`);

  const goldenKeys = [
    [],
    ["ArrowRight", "z"],
    ["ArrowRight"],
    ["ArrowDown", "z"],
    ["ArrowDown"],
    ["ArrowLeft", "z"],
    ["ArrowLeft"],
    ["ArrowUp", "z"],
    ["ArrowRight"],
    ["ArrowRight", "z"],
  ];
  for (let f = 0; f < goldenKeys.length; f += 1) {
    goldenAdapter.setInput({ keysDown: goldenKeys[f] });
    const r = goldenAdapter.runFrame();
    if (!r.ok) throw new Error(`pyxel golden frame ${f + 1} failed: ${JSON.stringify(r)}`);
  }

  const frame = goldenAdapter.getFrame();
  const diag = goldenAdapter.getDiagnostics();
  const dbg = goldenAdapter.getDebugState();
  const audioEvents = goldenAdapter.getAudioEvents().map((e) => ({ ...e }));
  const storageHead = Array.from(goldenAdapter.getStorage().subarray(0, 8));

  // 2. Timing benchmark: 5 loads + 20 warmup frames + 200 measured frames
  const loadSamples = [singleLoadMs];
  for (let i = 0; i < 4; i += 1) {
    const a = makeAdapter("pyxel", coreWasmBytes);
    const t0 = performance.now();
    const res = a.load(beaconPyxapp, { cartId: "pyxel/beacon" });
    loadSamples.push(performance.now() - t0);
    if (!res.ok) throw new Error(`pyxel load bench failed: ${JSON.stringify(res)}`);
  }

  const benchAdapter = makeAdapter("pyxel", coreWasmBytes);
  benchAdapter.load(beaconPyxapp, { cartId: "pyxel/beacon" });
  const warmupFrames = 20;
  const measuredFrames = 200;
  for (let i = 0; i < warmupFrames; i += 1) {
    benchAdapter.setInput({ keysDown: i % 2 === 0 ? ["ArrowRight"] : ["ArrowLeft"] });
    benchAdapter.runFrame();
  }
  const frameSamples = [];
  for (let i = 0; i < measuredFrames; i += 1) {
    const keysDown =
      i % 4 === 0
        ? ["ArrowRight", "z"]
        : i % 4 === 1
          ? ["ArrowDown"]
          : i % 4 === 2
            ? ["ArrowLeft"]
            : ["ArrowUp"];
    benchAdapter.setInput({ keysDown });
    const t0 = performance.now();
    const r = benchAdapter.runFrame();
    frameSamples.push(performance.now() - t0);
    if (!r.ok) throw new Error(`pyxel bench frame ${i} failed: ${JSON.stringify(r)}`);
  }

  return {
    systemId: "pyxel",
    executionTier: diag.executionTier,
    backend: coreWasmBytes ? "wasm" : "js",
    fixture: "beacon.pyxapp",
    fixtureSha256: sha256Hex(beaconPyxapp),
    golden: {
      framesRun: goldenKeys.length,
      frameWidth: frame.width,
      frameHeight: frame.height,
      frameFormat: frame.format || "rgba8888",
      rgbaSha256: sha256Hex(frame.rgba),
      diagnosticsKeys: Object.keys(diag).sort(),
      diagnosticsSubset: extractDiagnosticsSubset(diag),
      debugStateShape: extractDebugStateShape(dbg),
      audioEvents,
      storageHead,
    },
    timing: {
      workload: "beacon.pyxapp (20 warmup + 200 measured frames)",
      warmupRuns: warmupFrames,
      measuredRuns: measuredFrames,
      loadMs: computeStats(loadSamples, { unit: "loads/sec" }).medianMs,
      ...computeStats(frameSamples, { unit: "frames/sec" }),
    },
  };
}

const CHIP8_BENCH_FIXTURES = Object.freeze({
  chip8: "beacon.ch8",
  superchip: "beacon-schip.sc8",
  xochip: "beacon-xochip.xo8",
});

function benchChip8Family(profileId) {
  const coreWasmBytes = maybeReadCoreWasm("chip8");
  if (!coreWasmBytes) {
    throw new Error(`missing chip8_core.wasm for ${profileId}`);
  }
  const fixtureName = CHIP8_BENCH_FIXTURES[profileId];
  const romBytes = readFixtureBytes("chip8", fixtureName);

  const goldenAdapter = createChip8Adapter({ profileId, coreWasmBytes });
  const loadStart = performance.now();
  const loadRes = goldenAdapter.load(romBytes, { cartId: `${profileId}/beacon`, profileId });
  const singleLoadMs = performance.now() - loadStart;
  if (!loadRes.ok) throw new Error(`${profileId} load failed: ${JSON.stringify(loadRes)}`);
  goldenAdapter.resume();

  for (let f = 1; f <= 10; f += 1) {
    const r = goldenAdapter.runFrame();
    if (!r.ok) throw new Error(`${profileId} golden frame ${f} failed: ${JSON.stringify(r)}`);
  }

  const frame = goldenAdapter.getFrame();
  const diag = goldenAdapter.getDiagnostics();
  const dbg = goldenAdapter.getDebugState();

  const loadSamples = [singleLoadMs];
  for (let i = 0; i < 4; i += 1) {
    const a = createChip8Adapter({ profileId, coreWasmBytes });
    const t0 = performance.now();
    const res = a.load(romBytes, { cartId: `${profileId}/beacon`, profileId });
    loadSamples.push(performance.now() - t0);
    if (!res.ok) throw new Error(`${profileId} load bench failed: ${JSON.stringify(res)}`);
  }

  const benchAdapter = createChip8Adapter({ profileId, coreWasmBytes });
  benchAdapter.load(romBytes, { cartId: `${profileId}/beacon`, profileId });
  benchAdapter.resume();
  const warmupFrames = 20;
  const measuredFrames = 200;
  for (let i = 0; i < warmupFrames; i += 1) {
    benchAdapter.runFrame();
  }
  const frameSamples = [];
  for (let i = 0; i < measuredFrames; i += 1) {
    const t0 = performance.now();
    const r = benchAdapter.runFrame();
    frameSamples.push(performance.now() - t0);
    if (!r.ok) throw new Error(`${profileId} bench frame ${i} failed: ${JSON.stringify(r)}`);
  }

  return {
    systemId: profileId,
    executionTier: diag.executionTier,
    backend: "wasm",
    fixture: fixtureName,
    fixtureSha256: sha256Hex(romBytes),
    note: "Clean-room Zig chip8_core.wasm (preserves Game.roc vmHost path when host is supplied).",
    golden: {
      framesRun: 10,
      frameWidth: frame.width,
      frameHeight: frame.height,
      frameFormat: frame.format || "rgba8888",
      rgbaSha256: sha256Hex(frame.rgba),
      diagnosticsKeys: Object.keys(diag).sort(),
      diagnosticsSubset: extractDiagnosticsSubset(diag),
      debugStateShape: extractDebugStateShape(dbg),
    },
    timing: {
      workload: `${fixtureName} (20 warmup + 200 measured frames)`,
      warmupRuns: warmupFrames,
      measuredRuns: measuredFrames,
      loadMs: computeStats(loadSamples, { unit: "loads/sec" }).medianMs,
      ...computeStats(frameSamples, { unit: "frames/sec" }),
    },
  };
}

function benchNativeGuestWasm(systemId, createFn, fixtureName) {
  const romBytes = readFixtureBytes(systemId, fixtureName);

  const goldenAdapter = createFn();
  const loadStart = performance.now();
  const loadRes = goldenAdapter.load(romBytes, { cartId: `${systemId}/beacon` });
  const singleLoadMs = performance.now() - loadStart;
  if (!loadRes.ok) throw new Error(`${systemId} load failed: ${JSON.stringify(loadRes)}`);

  for (let f = 1; f <= 10; f += 1) {
    const r = goldenAdapter.runFrame();
    if (!r.ok) throw new Error(`${systemId} golden frame ${f} failed: ${JSON.stringify(r)}`);
  }

  const frame = goldenAdapter.getFrame();
  const diag = goldenAdapter.getDiagnostics();
  const dbg = goldenAdapter.getDebugState();

  const loadSamples = [singleLoadMs];
  for (let i = 0; i < 4; i += 1) {
    const a = createFn();
    const t0 = performance.now();
    const res = a.load(romBytes, { cartId: `${systemId}/beacon` });
    loadSamples.push(performance.now() - t0);
    if (!res.ok) throw new Error(`${systemId} load bench failed: ${JSON.stringify(res)}`);
  }

  const benchAdapter = createFn();
  benchAdapter.load(romBytes, { cartId: `${systemId}/beacon` });
  const warmupFrames = 20;
  const measuredFrames = 200;
  for (let i = 0; i < warmupFrames; i += 1) {
    benchAdapter.runFrame();
  }
  const frameSamples = [];
  for (let i = 0; i < measuredFrames; i += 1) {
    const t0 = performance.now();
    const r = benchAdapter.runFrame();
    frameSamples.push(performance.now() - t0);
    if (!r.ok) throw new Error(`${systemId} bench frame ${i} failed: ${JSON.stringify(r)}`);
  }

  return {
    systemId,
    executionTier: diag.executionTier,
    backend: "native-guest-wasm",
    fixture: fixtureName,
    fixtureSha256: sha256Hex(romBytes),
    note: NATIVE_GUEST_WASM_RATIONALE,
    golden: {
      framesRun: 10,
      frameWidth: frame.width,
      frameHeight: frame.height,
      frameFormat: frame.format || "rgba8888",
      rgbaSha256: sha256Hex(frame.rgba),
      diagnosticsKeys: Object.keys(diag).sort(),
      diagnosticsSubset: extractDiagnosticsSubset(diag),
      debugStateShape: extractDebugStateShape(dbg),
    },
    timing: {
      workload: `${fixtureName} (20 warmup + 200 measured frames)`,
      warmupRuns: warmupFrames,
      measuredRuns: measuredFrames,
      loadMs: computeStats(loadSamples, { unit: "loads/sec" }).medianMs,
      ...computeStats(frameSamples, { unit: "frames/sec" }),
    },
  };
}

const RETRO_BENCH_CONFIG = Object.freeze({
  nes: Object.freeze({
    fixtureDir: "nes",
    coreSlug: "nes",
    fixture: "homebrew.nes",
    createAdapter: (coreWasmBytes) => createNesAdapter({ coreWasmBytes }),
  }),
  gb: Object.freeze({
    fixtureDir: "gb",
    coreSlug: "gb",
    fixture: "homebrew.gb",
    createAdapter: (coreWasmBytes) => createGbAdapter({ coreWasmBytes }),
  }),
  gbc: Object.freeze({
    fixtureDir: "gb",
    coreSlug: "gb",
    fixture: "homebrew.gbc",
    createAdapter: (coreWasmBytes) => createGbcAdapter({ coreWasmBytes }),
  }),
  gba: Object.freeze({
    fixtureDir: "gba",
    coreSlug: "gba",
    fixture: "homebrew.gba",
    createAdapter: (coreWasmBytes) => createGbaAdapter({ coreWasmBytes }),
  }),
  dos: Object.freeze({
    fixtureDir: "dos",
    coreSlug: "dos",
    fixture: "homebrew.com",
    createAdapter: (coreWasmBytes) => createDosAdapter({ coreWasmBytes }),
  }),
  snes: Object.freeze({
    fixtureDir: "snes",
    coreSlug: "snes",
    fixture: "homebrew.sfc",
    createAdapter: (coreWasmBytes) => createSnesAdapter({ coreWasmBytes }),
  }),
  genesis: Object.freeze({
    fixtureDir: "genesis",
    coreSlug: "genesis",
    fixture: "homebrew.md",
    createAdapter: (coreWasmBytes) => createGenesisAdapter({ coreWasmBytes }),
  }),
  psx: Object.freeze({
    fixtureDir: "psx",
    coreSlug: "psx",
    fixture: "homebrew.exe",
    createAdapter: (coreWasmBytes) => createPsxAdapter({ coreWasmBytes }),
  }),
  n64: Object.freeze({
    fixtureDir: "n64",
    coreSlug: "n64",
    fixture: "homebrew.z64",
    createAdapter: (coreWasmBytes) => createN64Adapter({ coreWasmBytes }),
  }),
});

function benchRetroConsole(systemId) {
  const cfg = RETRO_BENCH_CONFIG[systemId];
  if (!cfg) throw new Error(`Unsupported retro console system: ${systemId}`);
  const coreWasmBytes = maybeReadCoreWasm(cfg.coreSlug);
  if (!coreWasmBytes) {
    throw new Error(`missing ${cfg.coreSlug}_core.wasm for ${systemId}`);
  }
  const romBytes = readFixtureBytes(cfg.fixtureDir, cfg.fixture);

  // 1. Golden capture: 10 deterministic frames on positive homebrew fixture
  const goldenFrames = 10;
  const goldenAdapter = cfg.createAdapter(coreWasmBytes);
  const loadStart = performance.now();
  const loadRes = goldenAdapter.load(romBytes, { cartId: `${systemId}/homebrew` });
  const singleLoadMs = performance.now() - loadStart;
  if (!loadRes.ok) throw new Error(`${systemId} load failed: ${JSON.stringify(loadRes)}`);

  for (let f = 1; f <= goldenFrames; f += 1) {
    const r = goldenAdapter.runFrame();
    if (!r.ok) throw new Error(`${systemId} golden frame ${f} failed: ${JSON.stringify(r)}`);
  }

  const frame = goldenAdapter.getFrame();
  const diag = goldenAdapter.getDiagnostics();
  const dbg = goldenAdapter.getDebugState();
  const pcm = typeof goldenAdapter.getAudioPcm === "function" ? goldenAdapter.getAudioPcm() : null;
  const audioPcmSamples = pcm && pcm.samples ? pcm.samples.length : 0;
  goldenAdapter.eject?.();

  // 2. Load timing: 5 loads total
  const loadSamples = [singleLoadMs];
  for (let i = 0; i < 4; i += 1) {
    const a = cfg.createAdapter(coreWasmBytes);
    const t0 = performance.now();
    const res = a.load(romBytes, { cartId: `${systemId}/homebrew` });
    loadSamples.push(performance.now() - t0);
    if (!res.ok) throw new Error(`${systemId} load bench failed: ${JSON.stringify(res)}`);
    a.eject?.();
  }

  // 3. Frame timing: 5 warmup frames + 30 measured frames
  const benchAdapter = cfg.createAdapter(coreWasmBytes);
  const benchLoad = benchAdapter.load(romBytes, { cartId: `${systemId}/homebrew` });
  if (!benchLoad.ok) throw new Error(`${systemId} bench load failed: ${JSON.stringify(benchLoad)}`);
  const warmupFrames = 5;
  const measuredFrames = 30;
  for (let i = 0; i < warmupFrames; i += 1) {
    const r = benchAdapter.runFrame();
    if (!r.ok) throw new Error(`${systemId} warmup frame ${i + 1} failed: ${JSON.stringify(r)}`);
  }
  const frameSamples = [];
  for (let i = 0; i < measuredFrames; i += 1) {
    const t0 = performance.now();
    const r = benchAdapter.runFrame();
    frameSamples.push(performance.now() - t0);
    if (!r.ok) throw new Error(`${systemId} bench frame ${i + 1} failed: ${JSON.stringify(r)}`);
  }
  benchAdapter.eject?.();

  return {
    systemId,
    executionTier: diag.executionTier,
    backend: "wasm",
    fixture: cfg.fixture,
    fixtureSha256: sha256Hex(romBytes),
    golden: {
      framesRun: goldenFrames,
      frameWidth: frame.width,
      frameHeight: frame.height,
      frameFormat: frame.format || "rgba8888",
      rgbaSha256: sha256Hex(frame.rgba),
      diagnosticsKeys: Object.keys(diag).sort(),
      diagnosticsSubset: extractDiagnosticsSubset(diag),
      debugStateShape: extractDebugStateShape(dbg),
      audioPcmSamples,
    },
    timing: {
      workload: `${cfg.fixture} (${warmupFrames} warmup + ${measuredFrames} measured frames)`,
      warmupRuns: warmupFrames,
      measuredRuns: measuredFrames,
      loadMs: computeStats(loadSamples, { unit: "loads/sec" }).medianMs,
      ...computeStats(frameSamples, { unit: "frames/sec" }),
    },
  };
}

export function runSystemBenchmark(systemId) {
  switch (systemId) {
    case "uxn":
      return benchUxn();
    case "vircon32":
      return benchVircon32();
    case "zmachine":
      return benchZmachine();
    case "glulx":
      return benchGlulx();
    case "zzt":
      return benchZzt();
    case "makecode-arcade":
      return benchMakecodeArcade();
    case "lowres-nx":
      return benchLowresNx();
    case "tic80":
      return benchTic80();
    case "pico8":
      return benchPico8();
    case "liko12":
      return benchLiko12();
    case "pyxel":
      return benchPyxel();
    case "chip8":
    case "superchip":
    case "xochip":
      return benchChip8Family(systemId);
    case "wasm4":
      return benchNativeGuestWasm("wasm4", createWasm4Adapter, "beacon.wasm");
    case "microw8":
      return benchNativeGuestWasm("microw8", createMicrow8Adapter, "beacon.wasm");
    case "nes":
    case "gb":
    case "gbc":
    case "gba":
    case "dos":
    case "snes":
    case "genesis":
    case "psx":
    case "n64":
      return benchRetroConsole(systemId);
    default:
      throw new Error(`Unsupported system: ${systemId}`);
  }
}

export function baselinePathFor(systemId) {
  if (RETRO_CONSOLE_SYSTEMS.includes(systemId)) {
    if (systemId === "gbc") {
      return path.join(FIXTURES_DIR, "gb", "retro-baseline-gbc.json");
    }
    return path.join(FIXTURES_DIR, systemId, "retro-baseline.json");
  }
  return path.join(FIXTURES_DIR, systemId, "js-baseline.json");
}

export function loadBaseline(systemId) {
  const p = baselinePathFor(systemId);
  if (!fs.existsSync(p)) return null;
  return JSON.parse(fs.readFileSync(p, "utf8"));
}

export function compareWithBaseline(current, baseline) {
  const diffs = [];
  const cg = current.golden;
  const bg = baseline.golden;
  if (RETRO_CONSOLE_SYSTEMS.includes(current.systemId)) {
    for (const field of ["systemId", "fixture", "fixtureSha256", "executionTier", "backend"]) {
      if (current[field] !== baseline[field]) diffs.push(field + " mismatch");
    }
    for (const field of ["framesRun", "frameFormat", "audioPcmSamples"]) {
      if (cg[field] !== bg[field]) diffs.push(field + " mismatch");
    }
  }

  if (cg.frameWidth !== bg.frameWidth || cg.frameHeight !== bg.frameHeight) {
    diffs.push(`dimensions mismatch: got ${cg.frameWidth}x${cg.frameHeight}, expected ${bg.frameWidth}x${bg.frameHeight}`);
  }
  if (cg.rgbaSha256 !== bg.rgbaSha256) {
    diffs.push(`rgbaSha256 mismatch: got ${cg.rgbaSha256}, expected ${bg.rgbaSha256}`);
  }
  if (JSON.stringify(cg.diagnosticsKeys) !== JSON.stringify(bg.diagnosticsKeys)) {
    diffs.push(`diagnosticsKeys mismatch`);
  }
  if (JSON.stringify(cg.diagnosticsSubset) !== JSON.stringify(bg.diagnosticsSubset)) {
    diffs.push(`diagnosticsSubset mismatch: got ${JSON.stringify(cg.diagnosticsSubset)}, expected ${JSON.stringify(bg.diagnosticsSubset)}`);
  }
  if (JSON.stringify(cg.debugStateShape) !== JSON.stringify(bg.debugStateShape)) {
    diffs.push(`debugStateShape mismatch`);
  }
  if ("textOutput" in bg && cg.textOutput !== bg.textOutput) {
    diffs.push(`textOutput mismatch`);
  }
  if ("audioEvents" in bg && JSON.stringify(cg.audioEvents) !== JSON.stringify(bg.audioEvents)) {
    diffs.push(`audioEvents mismatch`);
  }
  if ("deviceDenials" in bg && JSON.stringify(cg.deviceDenials) !== JSON.stringify(bg.deviceDenials)) {
    diffs.push(`deviceDenials mismatch`);
  }
  if ("glkDenials" in bg && JSON.stringify(cg.glkDenials) !== JSON.stringify(bg.glkDenials)) {
    diffs.push(`glkDenials mismatch`);
  }
  if ("memoryCardHead" in bg && JSON.stringify(cg.memoryCardHead) !== JSON.stringify(bg.memoryCardHead)) {
    diffs.push(`memoryCardHead mismatch`);
  }
  if ("storageHead" in bg && JSON.stringify(cg.storageHead) !== JSON.stringify(bg.storageHead)) {
    diffs.push(`storageHead mismatch`);
  }
  if ("traceEntries" in bg && JSON.stringify(cg.traceEntries) !== JSON.stringify(bg.traceEntries)) {
    diffs.push(`traceEntries mismatch`);
  }
  const speedup =
    current.timing.medianMs > 0 ? Number((baseline.timing.medianMs / current.timing.medianMs).toFixed(2)) : null;

  return {
    ok: diffs.length === 0,
    diffs,
    baselineMedianMs: baseline.timing.medianMs,
    currentMedianMs: current.timing.medianMs,
    baselineP95Ms: baseline.timing.p95Ms,
    currentP95Ms: current.timing.p95Ms,
    speedup,
  };
}

function main() {
  const parsed = parseArgs(process.argv.slice(2));
  if (!parsed.ok) {
    process.stderr.write(`bench-vms: ${parsed.error}\n${USAGE}`);
    process.exit(2);
  }

  const { opts } = parsed;
  if (opts.help) {
    process.stdout.write(USAGE);
    process.exit(0);
  }

  const results = [];
  let anyCompareFail = false;

  for (const sys of opts.systems) {
    const res = runSystemBenchmark(sys);
    const record = {
      schema: "id.vm-benchmark-baseline/v1",
      capturedAt: new Date().toISOString(),
      nodeVersion: process.version,
      ...res,
    };

    if (opts.captureBaseline) {
      const outPath = baselinePathFor(sys);
      fs.writeFileSync(outPath, JSON.stringify(record, null, 2) + "\n", "utf8");
    }

    let comparison = null;
    if (opts.compare) {
      const baseline = loadBaseline(sys);
      if (baseline) {
        comparison = compareWithBaseline(res, baseline);
        if (!comparison.ok) anyCompareFail = true;
      } else if (BASELINE_SYSTEMS.includes(sys) || RETRO_CONSOLE_SYSTEMS.includes(sys)) {
        comparison = { ok: false, diffs: [`missing baseline file: ${baselinePathFor(sys)}`] };
        anyCompareFail = true;
      }
    }

    results.push({ result: record, comparison });
  }

  if (opts.json) {
    process.stdout.write(JSON.stringify(results, null, 2) + "\n");
  } else {
    for (const { result, comparison } of results) {
      const t = result.timing;
      const line = [
        `${result.systemId.padEnd(9)}`,
        `[${result.executionTier}]`,
        `load=${t.loadMs.toFixed(3)}ms`,
        `median=${t.medianMs.toFixed(4)}ms`,
        `p95=${t.p95Ms.toFixed(4)}ms`,
        `mean=${t.meanMs.toFixed(4)}ms`,
        `tput=${t.throughputOpsPerSec} ${t.throughputUnit}`,
        `rgba=${result.golden.rgbaSha256.slice(0, 12)}`,
      ].join("  ");
      process.stdout.write(line + "\n");
      if (opts.captureBaseline) {
        process.stdout.write(`  -> wrote ${path.relative(process.cwd(), baselinePathFor(result.systemId))}\n`);
      }
      if (comparison) {
        const status = comparison.ok ? "PARITY OK" : `PARITY FAIL (${comparison.diffs.join("; ")})`;
        const sp = comparison.speedup != null ? `${comparison.speedup}x` : "n/a";
        process.stdout.write(
          `  -> compare: ${status} | baseline=${comparison.baselineMedianMs}ms current=${comparison.currentMedianMs}ms speedup=${sp}\n`,
        );
      } else if (result.note) {
        process.stdout.write(`  -> note: ${result.note}\n`);
      }
    }
  }

  if (anyCompareFail) process.exit(1);
}

const isMain =
  process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (isMain) {
  main();
}
