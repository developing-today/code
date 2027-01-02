#!/usr/bin/env node
/**
 * Headless CHIP-8 / Super-CHIP / XO-CHIP dynamic & static ROM tracer.
 *
 * Loads every ROM from `pkgs/id/apps/chip8/cartridges/manifest.json` into the
 * real `chip8_core.wasm` runtime via `createChip8Adapter` (strictly read-only;
 * never modifies any `.ch8` ROM binary), performs XO-CHIP-aware static bytecode
 * inspection AND headless dynamic instruction/frame tracing with simulated
 * keypad inputs, and reports:
 *   - Observed keypad opcodes & polled hex keys (EX9E / EXA1 / FX0A)
 *   - Static & runtime-executed FX33 BCD target addresses
 *   - Runtime-executed FX29 / FX30 hex-digit font draw registers
 *   - Runtime-executed FX55 / FX65 RAM variable save/load addresses & FX75/FX85 RPL flags
 *   - Monotonic/active RAM addresses and V-registers during interactive play vs idle
 *   - Honest classification: `bcd-score`, `vreg-score`, `ram-score`, `state-progress`, `demo`, `sandbox`
 *
 * CLI argument contract (#3352):
 *   Usage: trace_chip8_roms.mjs [--json] [--rom <cartridgeId>] [--steps <N>] [--help]
 *   - Unknown flags, missing option values, invalid integers, duplicate flags,
 *     and stray positionals exit 2 before reading any files.
 */

import fs from "node:fs";
import path from "node:path";
import crypto from "node:crypto";
import { fileURLToPath } from "node:url";

import { createChip8Adapter, buildChip8Descriptor } from "../../id-explorer/platforms/adapters/chip8.mjs";

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const REPO_ROOT = path.resolve(__dirname, "../../..");
const CHIP8_DIR = path.join(REPO_ROOT, "pkgs/id/apps/chip8/cartridges");
const ROMS_DIR = path.join(CHIP8_DIR, "roms");
const MANIFEST_PATH = path.join(CHIP8_DIR, "manifest.json");
const CORE_WASM_PATH = path.join(
  REPO_ROOT,
  "pkgs/id-explorer/platforms/fixtures/chip8/core/chip8_core.wasm",
);

const USAGE =
  "Usage: trace_chip8_roms.mjs [--json] [--rom <cartridgeId>] [--steps <N>] [--help]";

// Known genuine passive title screens / non-interactive visual demos (no gameplay score)
const PASSIVE_DEMO_IDS = new Set([
  "chip8/1dcell",
  "chip8/octoachip8story",
  "chip8/octojam1title",
  "chip8/octojam2title",
  "chip8/octojam3title",
  "chip8/octojam4title",
  "chip8/octojam5title",
  "chip8/octojam6title",
  "chip8/octojam7title",
  "chip8/octojam8title",
  "chip8/octojam9title",
  "chip8/octojam10title",
  "superchip/mondrian",
]);

// Known interactive non-scored creative tools / toys / sandboxes
const SANDBOX_IDS = new Set([
  "chip8/pumpkindressup",
  "chip8/tick",
  "xochip/superoctotrackxo",
]);

function parseArgs(argv) {
  let json = false;
  let romFilter = null;
  let steps = 4000;
  let seenJson = false;
  let seenRom = false;
  let seenSteps = false;

  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === "-h" || arg === "--help") {
      console.error(USAGE);
      process.exit(0);
    } else if (arg === "--json") {
      if (seenJson) throw new Error("Duplicate flag '--json'");
      seenJson = true;
      json = true;
    } else if (arg === "--rom" || arg.startsWith("--rom=")) {
      if (seenRom) throw new Error("Duplicate option '--rom'");
      seenRom = true;
      const val = arg === "--rom" ? argv[++i] : arg.slice("--rom=".length);
      if (!val || val.startsWith("-")) throw new Error("Option '--rom' requires a value");
      romFilter = val;
    } else if (arg === "--steps" || arg.startsWith("--steps=")) {
      if (seenSteps) throw new Error("Duplicate option '--steps'");
      seenSteps = true;
      const val = arg === "--steps" ? argv[++i] : arg.slice("--steps=".length);
      if (!val || !/^\d+$/.test(val)) throw new Error(`Invalid '--steps' value: ${val ?? ""}`);
      steps = Number.parseInt(val, 10);
      if (steps < 100 || steps > 200000) {
        throw new Error(`'--steps' must be between 100 and 200000, got ${steps}`);
      }
    } else if (arg.startsWith("-")) {
      throw new Error(`Unknown flag: ${arg}`);
    } else {
      throw new Error(`Unexpected positional argument: ${arg}`);
    }
  }
  return { json, romFilter, steps };
}

/**
 * XO-CHIP-aware static bytecode scanner.
 * Properly skips the 2-byte immediate word following `F000` (4-byte long I load)
 * and tracks:
 *   - immediate key loads (`6XNN` -> `EX9E`/`EXA1`), dynamic key polls, `FX0A`
 *   - static `ANNN`/`F000 NNNN` followed by `FX33` (BCD), `FX55`/`FX65` (reg dump/load)
 *   - `FX29`/`FX30` hex font digit draws (and which V-register is drawn)
 *   - `FX75`/`FX85` RPL persistent flag usage
 *   - `DXYN` sprite draw count, `FX15` delay timer, `FX18` sound timer
 */
export function staticAnalyzeRom(bytes, profileId) {
  const isXochip = profileId === "xochip";
  const lastImm = new Map();
  let lastI = null;
  const staticKeys = new Set();
  let hasEx9eExa1 = false;
  let hasDynamicKey = false;
  let hasWaitKey = false;
  const bcdTargets = [];
  const bcdRegs = new Set();
  const fontRegs = new Set();
  const saveTargets = [];
  let hasRplFlags = false;
  let drawCount = 0;
  let delayWrites = 0;
  let soundWrites = 0;

  let pc = 0;
  while (pc + 1 < bytes.length) {
    const op = (bytes[pc] << 8) | bytes[pc + 1];
    pc += 2;

    if (isXochip && op === 0xf000 && pc + 1 < bytes.length) {
      lastI = (bytes[pc] << 8) | bytes[pc + 1];
      pc += 2;
      continue;
    }

    const top = op >> 12;
    const x = (op >> 8) & 0xf;
    const nn = op & 0xff;
    const nnn = op & 0xfff;

    if (top === 0x6) {
      lastImm.set(x, nn);
    } else if (top === 0x7) {
      // ADD VX, NN invalidates exact immediate
      lastImm.delete(x);
    } else if (top === 0x8) {
      lastImm.delete(x);
    } else if (top === 0xa) {
      lastI = nnn;
    } else if (top === 0xd) {
      drawCount += 1;
    } else if (top === 0xe && (nn === 0x9e || nn === 0xa1)) {
      hasEx9eExa1 = true;
      if (lastImm.has(x)) {
        staticKeys.add(lastImm.get(x) & 0xf);
      } else {
        hasDynamicKey = true;
      }
    } else if (top === 0xf) {
      if (nn === 0x0a) {
        hasWaitKey = true;
        lastImm.delete(x);
      } else if (nn === 0x15) {
        delayWrites += 1;
      } else if (nn === 0x18) {
        soundWrites += 1;
      } else if (nn === 0x1e) {
        // I += VX
        lastI = null;
      } else if (nn === 0x29 || nn === 0x30) {
        fontRegs.add(x);
        lastI = null;
      } else if (nn === 0x33) {
        bcdRegs.add(x);
        if (lastI !== null && lastI >= 0x0000 && lastI <= (isXochip ? 0xfffc : 0xffa)) {
          bcdTargets.push(lastI);
        }
      } else if (nn === 0x55 || nn === 0x65) {
        if (lastI !== null && lastI >= 0x200 && lastI <= (isXochip ? 0xfff0 : 0xff0)) {
          saveTargets.push({ op: nn === 0x55 ? "FX55" : "FX65", addr: lastI, maxReg: x });
        }
        if (nn === 0x65) {
          for (let r = 0; r <= x; r += 1) lastImm.delete(r);
        }
      } else if (nn === 0x75 || nn === 0x85) {
        hasRplFlags = true;
      }
    }
  }

  // Some CHIP-8 ROMs (e.g. caveexplorer, tank) place odd-length sprite data
  // before code and jump to odd-aligned PCs. If even-parity scanning found no
  // keypad opcodes, check odd-parity alignment for EX9E/EXA1/FX0A.
  if (!hasEx9eExa1 && !hasWaitKey) {
    const oddImm = new Map();
    for (let opc = 1; opc + 1 < bytes.length; opc += 2) {
      const op = (bytes[opc] << 8) | bytes[opc + 1];
      const top = op >> 12;
      const x = (op >> 8) & 0xf;
      const nn = op & 0xff;
      if (top === 0x6) {
        oddImm.set(x, nn);
      } else if (top === 0x7 || top === 0x8) {
        oddImm.delete(x);
      } else if (top === 0xe && (nn === 0x9e || nn === 0xa1)) {
        hasEx9eExa1 = true;
        if (oddImm.has(x)) {
          staticKeys.add(oddImm.get(x) & 0xf);
        } else {
          hasDynamicKey = true;
        }
      } else if (top === 0xf && nn === 0x0a) {
        hasWaitKey = true;
        oddImm.delete(x);
      }
    }
  }

  return {
    staticKeys: [...staticKeys].sort((a, b) => a - b),
    hasEx9eExa1,
    hasDynamicKey,
    hasWaitKey,
    hasKeypadInput: hasEx9eExa1 || hasWaitKey,
    staticBcdTargets: [...new Set(bcdTargets)],
    bcdRegs: [...bcdRegs].sort((a, b) => a - b),
    fontRegs: [...fontRegs].sort((a, b) => a - b),
    saveTargets,
    hasRplFlags,
    drawCount,
    delayWrites,
    soundWrites,
  };
}

/**
 * Dynamically executes the ROM in `chip8_core.wasm` using `createChip8Adapter`.
 * Steps instruction-by-instruction to observe exact live opcodes (`FX33`, `FX29`,
 * `FX30`, `EX9E`, `EXA1`, `FX0A`, `FX55`, `FX65`) and compares RAM/V-register
 * evolution across an idle phase and an interactive input phase.
 */
export function dynamicTraceRom(romBytes, cart, wasmModule, totalSteps = 4000, staticBcdTargets = []) {
  const profileId = cart.profileId || "chip8";
  const descriptor = buildChip8Descriptor(profileId);
  const adapter = createChip8Adapter({
    descriptor,
    profileId,
    coreWasmModule: wasmModule,
  });

  const loadRes = adapter.load(romBytes, {
    cartId: cart.cartridgeId,
    quirks: cart.quirks,
    tickrate: cart.tickrate,
  });
  if (!loadRes.ok) {
    return { ok: false, error: loadRes.reason || loadRes.code || "load_failed" };
  }

  const memSize = profileId === "xochip" ? 65536 : 4096;
  const romEnd = 0x200 + romBytes.length;

  const runtimeBcdAddrs = new Map(); // addr -> count
  const runtimeFontRegs = new Map(); // regIndex -> count
  const runtimePolledKeys = new Set();
  const runtimeSaveAddrs = new Map(); // addr -> maxReg
  let runtimeWaitKeyHits = 0;
  let runtimeDraws = 0;

  const vChangeCounts = new Uint32Array(16);
  const vMaxVals = new Uint32Array(16);
  const prevV = new Uint8Array(16);

  const initialRam = adapter.readMemory(0, memSize);
  const ramChangedAfterIdle = new Set();
  const ramChangedDuringPlay = new Set();

  const idleSteps = Math.floor(totalSteps * 0.25);
  const playSteps = totalSteps - idleSteps;
  const tickEvery = Math.max(1, Math.min(30, Number(cart.tickrate) || 12));

  // Preferred key sequence: commonly used CHIP-8 controls first, then all 16 hex keys
  const keyCycle = [0x5, 0x2, 0x8, 0x4, 0x6, 0x1, 0x3, 0x7, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0x0];
  let heldKey = null;

  function sampleAndStep(stepIdx, isPlay) {
    const dbg = adapter.getDebugState();
    const pc = dbg.pc >>> 0;
    const iReg = dbg.registers.I >>> 0;
    const opBytes = adapter.readMemory(pc, 2);
    if (opBytes.length === 2) {
      const op = (opBytes[0] << 8) | opBytes[1];
      const top = op >> 12;
      const x = (op >> 8) & 0xf;
      const nn = op & 0xff;
      const vx = dbg.registers[`V${x.toString(16).toUpperCase()}`] ?? 0;

      if (top === 0xd) {
        runtimeDraws += 1;
      } else if (top === 0xe && (nn === 0x9e || nn === 0xa1)) {
        runtimePolledKeys.add(vx & 0xf);
      } else if (top === 0xf) {
        if (nn === 0x0a) {
          runtimeWaitKeyHits += 1;
        } else if (nn === 0x29 || nn === 0x30) {
          runtimeFontRegs.set(x, (runtimeFontRegs.get(x) || 0) + 1);
        } else if (nn === 0x33) {
          if (iReg >= 0x0000 && iReg + 2 < memSize) {
            runtimeBcdAddrs.set(iReg, (runtimeBcdAddrs.get(iReg) || 0) + 1);
          }
        } else if (nn === 0x55) {
          if (iReg >= 0x200 && iReg + x < memSize) {
            const prevMax = runtimeSaveAddrs.get(iReg) ?? -1;
            if (x > prevMax) runtimeSaveAddrs.set(iReg, x);
          }
        }
      }
    }

    if (isPlay) {
      // Press/release keys periodically so FX0A and EX9E/EXA1 both trigger
      const phase = stepIdx % 60;
      if (phase === 0) {
        if (heldKey !== null) adapter.keyUp(heldKey);
        const k = keyCycle[Math.floor(stepIdx / 60) % keyCycle.length];
        adapter.keyDown(k);
        heldKey = k;
      } else if (phase === 35 && heldKey !== null) {
        adapter.keyUp(heldKey);
        heldKey = null;
      }
    }

    adapter.step(1);
    if (stepIdx % tickEvery === 0) {
      adapter.tickTimer(1);
    }

    const post = adapter.getDebugState();
    for (let r = 0; r < 15; r += 1) {
      const val = post.registers[`V${r.toString(16).toUpperCase()}`] ?? 0;
      if (stepIdx > 0 && val !== prevV[r]) {
        vChangeCounts[r] += 1;
      }
      if (val > vMaxVals[r]) vMaxVals[r] = val;
      prevV[r] = val;
    }
  }

  for (let s = 0; s < idleSteps; s += 1) {
    sampleAndStep(s, false);
  }
  const afterIdleRam = adapter.readMemory(0, memSize);
  for (let a = 0x200; a < memSize; a += 1) {
    if (afterIdleRam[a] !== initialRam[a]) {
      ramChangedAfterIdle.add(a);
    }
  }

  for (let s = 0; s < playSteps; s += 1) {
    sampleAndStep(idleSteps + s, true);
  }
  if (heldKey !== null) {
    adapter.keyUp(heldKey);
    heldKey = null;
  }

  const finalRam = adapter.readMemory(0, memSize);
  for (let a = 0x200; a < memSize; a += 1) {
    if (finalRam[a] !== afterIdleRam[a]) {
      ramChangedDuringPlay.add(a);
    }
  }

  const finalDbg = adapter.getDebugState();
  const bcdSorted = [...runtimeBcdAddrs.entries()]
    .sort((a, b) => b[1] - a[1] || a[0] - b[0])
    .map(([addr, count]) => ({ addr, hex: `0x${addr.toString(16).padStart(4, "0")}`, count }));

  const fontRegsSorted = [...runtimeFontRegs.entries()]
    .sort((a, b) => b[1] - a[1] || a[0] - b[0])
    .map(([reg, count]) => ({ reg: `V${reg.toString(16).toUpperCase()}`, count }));

  const saveAddrsSorted = [...runtimeSaveAddrs.entries()]
    .sort((a, b) => a[0] - b[0])
    .map(([addr, maxReg]) => ({
      addr,
      hex: `0x${addr.toString(16).padStart(4, "0")}`,
      maxReg,
      afterRom: addr >= romEnd,
    }));

  const activeRegs = [];
  for (let r = 0; r < 15; r += 1) {
    if (vChangeCounts[r] > 0) {
      activeRegs.push({
        reg: `V${r.toString(16).toUpperCase()}`,
        changes: vChangeCounts[r],
        max: vMaxVals[r],
      });
    }
  }
  activeRegs.sort((a, b) => b.changes - a.changes);

  // Pick a stable RAM variable written during interactive play (preferring FX55 targets, then play-mutated RAM)
  const playOnlyRam = [...ramChangedDuringPlay].filter((a) => !ramChangedAfterIdle.has(a));
  const candidateRam =
    saveAddrsSorted.length > 0
      ? saveAddrsSorted[0].addr
      : playOnlyRam.length > 0
        ? playOnlyRam[0]
        : ramChangedDuringPlay.size > 0
          ? [...ramChangedDuringPlay][0]
          : ramChangedAfterIdle.size > 0
            ? [...ramChangedAfterIdle][0]
            : null;

  const isValidBcd3 = (ram, addr) =>
    Number.isInteger(addr) &&
    addr >= 0 &&
    addr + 2 < ram.length &&
    ram[addr] <= 9 &&
    ram[addr + 1] <= 9 &&
    ram[addr + 2] <= 9;

  // Filter static FX33 targets to those whose initial 3 RAM bytes are valid unpacked BCD (0..9)
  // so frame-0 evaluation in vm-watch.mjs never fails closed on sprite/code bytes.
  const validStaticBcdTargets = staticBcdTargets.filter((addr) => isValidBcd3(initialRam, addr));
  // Also ensure any runtime FX33 target selected is valid BCD at frame 0 and after runtime execution.
  const validRuntimeBcdAddrs = bcdSorted.filter(
    (entry) => isValidBcd3(initialRam, entry.addr) && isValidBcd3(finalRam, entry.addr),
  );

  return {
    ok: true,
    halted: Boolean(finalDbg.flags?.halted),
    pc: finalDbg.pc,
    cycles: finalDbg.cycleCount,
    runtimePolledKeys: [...runtimePolledKeys].sort((a, b) => a - b),
    runtimeWaitKeyHits,
    runtimeDraws,
    runtimeBcdAddrs: validRuntimeBcdAddrs,
    validStaticBcdTargets,
    runtimeFontRegs: fontRegsSorted,
    runtimeSaveAddrs: saveAddrsSorted,
    ramChangedIdleCount: ramChangedAfterIdle.size,
    ramChangedPlayCount: ramChangedDuringPlay.size,
    playOnlyRamCount: playOnlyRam.length,
    candidateRamAddr: candidateRam,
    activeRegs: activeRegs.slice(0, 6),
  };
}

export function traceAllChip8Roms({ romFilter = null, steps = 4000 } = {}) {
  const manifest = JSON.parse(fs.readFileSync(MANIFEST_PATH, "utf8"));
  const wasmBytes = fs.readFileSync(CORE_WASM_PATH);
  const wasmModule = new WebAssembly.Module(wasmBytes);

  const romsBySha = new Map();
  for (const name of fs.readdirSync(ROMS_DIR).sort()) {
    const full = path.join(ROMS_DIR, name);
    if (!fs.statSync(full).isFile()) continue;
    const data = fs.readFileSync(full);
    const sha = crypto.createHash("sha256").update(data).digest("hex");
    romsBySha.set(sha, { name, data });
  }

  const results = [];
  for (const cart of manifest.cartridges) {
    if (romFilter && cart.cartridgeId !== romFilter) continue;
    const romEntry = romsBySha.get(cart.sha256);
    if (!romEntry) {
      throw new Error(`Missing ROM on disk for ${cart.cartridgeId} (${cart.sha256})`);
    }
    const stat = staticAnalyzeRom(romEntry.data, cart.profileId || "chip8");
    const dyn = dynamicTraceRom(romEntry.data, cart, wasmModule, steps, stat.staticBcdTargets);

    const combinedKeys = [
      ...new Set([...stat.staticKeys, ...(dyn.runtimePolledKeys || [])]),
    ].sort((a, b) => a - b);

    const isPassiveDemo = PASSIVE_DEMO_IDS.has(cart.cartridgeId);
    const isSandbox = SANDBOX_IDS.has(cart.cartridgeId);

    const bcdAddr =
      dyn.runtimeBcdAddrs?.[0]?.addr ?? dyn.validStaticBcdTargets?.[0] ?? null;

    let classification;
    if (isPassiveDemo) {
      classification = "demo";
    } else if (isSandbox) {
      classification = "sandbox";
    } else if (bcdAddr !== null) {
      classification = "bcd-score";
    } else if (dyn.runtimeFontRegs?.length > 0 || stat.fontRegs.length > 0) {
      classification = "font-vreg";
    } else if (dyn.candidateRamAddr !== null || stat.saveTargets.length > 0) {
      classification = "ram-state";
    } else {
      classification = "vreg-state";
    }

    results.push({
      cartridgeId: cart.cartridgeId,
      profileId: cart.profileId || "chip8",
      title: cart.title,
      sha256: cart.sha256,
      romFile: romEntry.name,
      classification,
      combinedKeys,
      hasKeypadInput: stat.hasKeypadInput || (dyn.runtimePolledKeys?.length ?? 0) > 0 || (dyn.runtimeWaitKeyHits ?? 0) > 0,
      hasWaitKey: stat.hasWaitKey || (dyn.runtimeWaitKeyHits ?? 0) > 0,
      bcdAddr,
      static: stat,
      dynamic: dyn,
    });
  }

  return results;
}

if (process.argv[1] && path.resolve(process.argv[1]) === __filename) {
  let opts;
  try {
    opts = parseArgs(process.argv.slice(2));
  } catch (err) {
    console.error(`ERROR: ${err.message}`);
    console.error(USAGE);
    process.exit(2);
  }

  const results = traceAllChip8Roms(opts);
  if (opts.json) {
    process.stdout.write(JSON.stringify({ count: results.length, results }, null, 2) + "\n");
  } else {
    const byClass = {};
    for (const r of results) {
      byClass[r.classification] = (byClass[r.classification] || 0) + 1;
    }
    console.log(`Traced ${results.length} CHIP-8/S-CHIP/XO-CHIP ROMs via chip8_core.wasm:`);
    for (const [k, v] of Object.entries(byClass).sort()) {
      console.log(`  ${k}: ${v}`);
    }
    for (const r of results) {
      const bcdStr = r.bcdAddr !== null ? `bcd=0x${r.bcdAddr.toString(16).padStart(4, "0")}` : "bcd=none";
      const keysStr = r.combinedKeys.map((k) => k.toString(16)).join(",") || (r.hasWaitKey ? "wait-any" : "none");
      const fontStr = r.dynamic.runtimeFontRegs?.[0]?.reg || (r.static.fontRegs[0] !== undefined ? `V${r.static.fontRegs[0].toString(16).toUpperCase()}` : "-");
      const ramStr = r.dynamic.candidateRamAddr !== null ? `0x${r.dynamic.candidateRamAddr.toString(16).padStart(4, "0")}` : "-";
      console.log(
        `  ${r.cartridgeId.padEnd(28)} ${r.classification.padEnd(11)} ${bcdStr.padEnd(11)} font=${fontStr.padEnd(3)} ram=${ramStr.padEnd(6)} keys=${keysStr}`,
      );
    }
  }
}
