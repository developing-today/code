// Shared opaque-box E2E test harness for Round 6 (F1–F12).
// Provides contract module loading, all-25-VM constants & adapter helpers,
// WASM binary inspector, audio DSP oracles, clean-room audio test ROM builders,
// Fake DOM / Fake WebAudio / Fake Gamepad stubs, isolated Python (`python3 -I`)
// and `roc test` runners, and automatic temp directory cleanup.

import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync } from "node:fs";
import { readFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
export const ID_EXPLORER_ROOT = resolve(HERE, "../..");
export const REPO_ROOT = resolve(ID_EXPLORER_ROOT, "../..");

// ---------------------------------------------------------------------------
// 1. Path & Opaque-Box Contract Module Helpers
// ---------------------------------------------------------------------------

export function resolveExplorerPath(relPath) {
  return resolve(ID_EXPLORER_ROOT, relPath);
}

export function resolveRepoPath(relPath) {
  return resolve(REPO_ROOT, relPath);
}

export function fileExists(relPath) {
  return existsSync(resolveExplorerPath(relPath));
}

export function repoFileExists(relPath) {
  return existsSync(resolveRepoPath(relPath));
}

export async function readExplorerFile(relPath) {
  return readFile(resolveExplorerPath(relPath), "utf8");
}

export async function readExplorerBytes(relPath) {
  const buf = await readFile(resolveExplorerPath(relPath));
  return new Uint8Array(buf.buffer, buf.byteOffset, buf.byteLength);
}

export async function readRepoFile(relPath) {
  return readFile(resolveRepoPath(relPath), "utf8");
}

/**
 * Reads and aggregates all `*.roc` source files under `pkgs/id/apps/<appId>/game/`.
 * Returns `{ files, combinedSource, totalLines, expectCount }`.
 */
export async function readAppGameRocSources(appId) {
  const dirRel = `pkgs/id/apps/${appId}/game`;
  const dirAbs = resolveRepoPath(dirRel);
  if (!existsSync(dirAbs)) {
    throw new assert.AssertionError({
      message: `Missing Roc game directory: ${dirRel}`,
      operator: "fileExists",
    });
  }
  const files = readdirSync(dirAbs)
    .filter((f) => f.endsWith(".roc"))
    .sort();
  if (files.length === 0) {
    throw new assert.AssertionError({
      message: `No *.roc files found in ${dirRel}`,
      operator: "nonEmpty",
    });
  }
  const chunks = [];
  let totalLines = 0;
  let expectCount = 0;
  for (const f of files) {
    const content = await readFile(join(dirAbs, f), "utf8");
    chunks.push(content);
    totalLines += content.split("\n").length;
    expectCount += (content.match(/^\s*expect\b/gm) ?? []).length;
  }
  return {
    files,
    combinedSource: chunks.join("\n"),
    totalLines,
    expectCount,
  };
}

/**
 * Dynamically imports a contracted module relative to pkgs/id-explorer/.
 * Throws a descriptive AssertionError if the file does not exist or any
 * required public export is missing. Never skips or swallows errors.
 */
export async function loadContractModule(relPath, requiredExports = []) {
  const abs = resolveExplorerPath(relPath);
  if (!existsSync(abs)) {
    throw new assert.AssertionError({
      message: `Contract module not yet implemented: ${relPath} (expected at ${abs})`,
      operator: "fileExists",
    });
  }
  let mod;
  try {
    mod = await import(pathToFileURL(abs).href);
  } catch (err) {
    throw new assert.AssertionError({
      message: `Failed to import contract module ${relPath}: ${err?.message || err}`,
      operator: "importModule",
    });
  }
  for (const name of requiredExports) {
    if (!(name in mod) || mod[name] === undefined) {
      throw new assert.AssertionError({
        message: `Missing contracted export "${name}" in ${relPath}. Available exports: [${Object.keys(mod).join(", ")}]`,
        operator: "hasExport",
      });
    }
  }
  return mod;
}

export function stripJsComments(src) {
  const s = String(src ?? "");
  let out = "";
  let i = 0;
  while (i < s.length) {
    const ch = s[i];
    const next = s[i + 1];
    if (ch === "'" || ch === '"' || ch === "`") {
      const quote = ch;
      out += ch;
      i += 1;
      while (i < s.length) {
        const c = s[i];
        out += c;
        i += 1;
        if (c === "\\" && i < s.length) {
          out += s[i];
          i += 1;
        } else if (c === quote) {
          break;
        }
      }
      continue;
    }
    if (ch === "/" && next === "/") {
      i += 2;
      while (i < s.length && s[i] !== "\n") i += 1;
      continue;
    }
    if (ch === "/" && next === "*") {
      i += 2;
      while (i < s.length && !(s[i] === "*" && s[i + 1] === "/")) {
        if (s[i] === "\n") out += "\n";
        i += 1;
      }
      i += 2;
      continue;
    }
    out += ch;
    i += 1;
  }
  return out;
}

export function sha256Hex(bytes) {
  const input = typeof bytes === "string" ? Buffer.from(bytes, "utf8") : bytes;
  return createHash("sha256").update(input).digest("hex");
}

// ---------------------------------------------------------------------------
// 2. Round 6 System, Audio & Roc Constants
// ---------------------------------------------------------------------------

export const ALL_25_SYSTEMS = Object.freeze([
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

export const RETRO_PCM_ZIG_CORES = Object.freeze([
  "nes",
  "gb",
  "gba",
  "dos",
  "snes",
  "genesis",
  "psx",
  "n64",
  "chip8",
]);

export const NEWLY_AUDIBLE_10_SYSTEMS = Object.freeze([
  "nes",
  "gb",
  "gbc",
  "gba",
  "dos",
  "snes",
  "genesis",
  "psx",
  "n64",
  "microw8",
]);

export const ALL_13_PCM_SYSTEMS = Object.freeze([
  "nes",
  "gb",
  "gbc",
  "gba",
  "dos",
  "snes",
  "genesis",
  "psx",
  "n64",
  "chip8",
  "superchip",
  "xochip",
  "microw8",
]);

export const EVENT_AUDIO_10_SYSTEMS = Object.freeze([
  "wasm4",
  "uxn",
  "tic80",
  "pico8",
  "liko12",
  "pyxel",
  "lowres-nx",
  "vircon32",
  "zzt",
  "makecode-arcade",
]);

export const FIVE_NEW_VM_REGISTRY_IDS = Object.freeze([
  "dos",
  "snes",
  "genesis",
  "psx",
  "n64",
]);

export const NEW_ROC_GAMES_R6 = Object.freeze([
  "well-plunge",
  "hex-pulse",
  "gravity-flip",
  "signal-circuit",
  "mirror-vault",
]);

export const CORE_WASM_REL_BY_CORE = Object.freeze({
  nes: "nes/core/nes_core.wasm",
  gb: "gb/core/gb_core.wasm",
  gbc: "gb/core/gb_core.wasm",
  gba: "gba/core/gba_core.wasm",
  dos: "dos/core/dos_core.wasm",
  snes: "snes/core/snes_core.wasm",
  genesis: "genesis/core/genesis_core.wasm",
  psx: "psx/core/psx_core.wasm",
  n64: "n64/core/n64_core.wasm",
  chip8: "chip8/core/chip8_core.wasm",
  superchip: "chip8/core/chip8_core.wasm",
  xochip: "chip8/core/chip8_core.wasm",
});

export const POSITIVE_FIXTURES = Object.freeze({
  wasm4: "wasm4/beacon.wasm",
  microw8: "microw8/beacon.wasm",
  chip8: "chip8/base_smoke.ch8",
  superchip: "chip8/schip_hires_smoke.ch8",
  xochip: "chip8/xochip_dualplane_smoke.ch8",
  tic80: "tic80/beacon.tic",
  pico8: "pico8/beacon.p8",
  liko12: "liko12/scout.lk12",
  pyxel: "pyxel/beacon.pyxapp",
  "lowres-nx": "lowres-nx/starbox.nx",
  uxn: "uxn/beacon.rom",
  vircon32: "vircon32/beacon.v32",
  zzt: "zzt/beacon_hall.zzt",
  "makecode-arcade": "makecode-arcade/sprite_dash.mkcd",
  zmachine: "zmachine/beacon.z3",
  glulx: "glulx/beacon.ulx",
  nes: "nes/homebrew.nes",
  gb: "gb/homebrew.gb",
  gbc: "gb/homebrew.gbc",
  gba: "gba/homebrew.gba",
  dos: "dos/homebrew.com",
  snes: "snes/homebrew.sfc",
  genesis: "genesis/homebrew.md",
  psx: "psx/homebrew.exe",
  n64: "n64/homebrew.z64",
});

export const ADAPTER_MODULE_REL = Object.freeze({
  wasm4: "platforms/adapters/wasm4.mjs",
  microw8: "platforms/adapters/microw8.mjs",
  chip8: "platforms/adapters/chip8.mjs",
  superchip: "platforms/adapters/chip8.mjs",
  xochip: "platforms/adapters/chip8.mjs",
  tic80: "platforms/adapters/tic80.mjs",
  pico8: "platforms/adapters/pico8.mjs",
  liko12: "platforms/adapters/liko12.mjs",
  pyxel: "platforms/adapters/pyxel.mjs",
  "lowres-nx": "platforms/adapters/lowres-nx.mjs",
  uxn: "platforms/adapters/uxn.mjs",
  vircon32: "platforms/adapters/vircon32.mjs",
  zzt: "platforms/adapters/zzt.mjs",
  "makecode-arcade": "platforms/adapters/makecode-arcade.mjs",
  zmachine: "platforms/adapters/zmachine.mjs",
  glulx: "platforms/adapters/glulx.mjs",
  nes: "platforms/adapters/nes.mjs",
  gb: "platforms/adapters/gb.mjs",
  gbc: "platforms/adapters/gb.mjs",
  gba: "platforms/adapters/gba.mjs",
  dos: "platforms/adapters/dos.mjs",
  snes: "platforms/adapters/snes.mjs",
  genesis: "platforms/adapters/genesis.mjs",
  psx: "platforms/adapters/psx.mjs",
  n64: "platforms/adapters/n64.mjs",
});

export function loadFixtureBytes(relPath) {
  const abs = resolveExplorerPath(join("platforms/fixtures", relPath));
  assert.ok(existsSync(abs), `Fixture file missing: ${abs}`);
  const buf = readFileSync(abs);
  return new Uint8Array(buf.buffer, buf.byteOffset, buf.byteLength);
}

export async function createSystemAdapter(systemId, { extraOpts = {} } = {}) {
  const modRel = ADAPTER_MODULE_REL[systemId];
  assert.ok(modRel, `Unknown systemId: ${systemId}`);
  const mod = await loadContractModule(modRel, ["createAdapter"]);

  const opts = {};
  if (systemId === "chip8" || systemId === "superchip" || systemId === "xochip") {
    opts.profileId = systemId;
    opts.startPaused = false;
  } else if (systemId === "gb" || systemId === "gbc") {
    opts.systemId = systemId;
  }

  const coreRel = CORE_WASM_REL_BY_CORE[systemId];
  if (coreRel) {
    const coreBytes = loadFixtureBytes(coreRel);
    if (systemId === "nes") {
      opts.wasmBytes = coreBytes;
      opts.coreWasmBytes = coreBytes;
    } else if (systemId === "gb" || systemId === "gbc") {
      opts.coreWasm = coreBytes;
      opts.coreWasmBytes = coreBytes;
    } else {
      opts.coreWasmBytes = coreBytes;
    }
  }

  return mod.createAdapter({ ...opts, ...extraOpts });
}

// ---------------------------------------------------------------------------
// 3. WASM Binary Inspector & Audio DSP Helpers
// ---------------------------------------------------------------------------

function readUleb128(bytes, offset, limit = bytes.length) {
  let result = 0;
  let shift = 0;
  let pos = offset;
  while (pos < limit) {
    const byte = bytes[pos++];
    result |= (byte & 0x7f) << shift;
    if ((byte & 0x80) === 0) return { value: result >>> 0, nextOffset: pos };
    shift += 7;
    if (shift > 35) throw new Error(`Invalid uLEB128 at ${offset}`);
  }
  throw new Error(`Truncated uLEB128 at ${offset}`);
}

export function inspectWasmBinary(bytes, opts = {}) {
  const errors = [];
  let memory = null;
  let imports = [];
  let exportsList = [];
  let abiVersion = null;
  let instance = null;
  const maxMemoryBytes = opts.maxMemoryBytes ?? 64 * 1024 * 1024;

  if (!(bytes instanceof Uint8Array) || bytes.length < 8) {
    return { ok: false, errors: ["Invalid WASM bytes"], memory, imports, exports: exportsList, abiVersion, instance };
  }
  if (
    bytes[0] !== 0x00 ||
    bytes[1] !== 0x61 ||
    bytes[2] !== 0x73 ||
    bytes[3] !== 0x6d ||
    bytes[4] !== 0x01 ||
    bytes[5] !== 0x00 ||
    bytes[6] !== 0x00 ||
    bytes[7] !== 0x00
  ) {
    return { ok: false, errors: ["Invalid WASM magic/version"], memory, imports, exports: exportsList, abiVersion, instance };
  }

  let offset = 8;
  try {
    while (offset < bytes.length) {
      const id = bytes[offset++];
      const { value: size, nextOffset } = readUleb128(bytes, offset);
      offset = nextOffset;
      const payloadEnd = offset + size;
      if (payloadEnd > bytes.length) {
        errors.push(`Truncated WASM section ${id}`);
        break;
      }
      if (id === 2) errors.push("Forbidden WASM import section (section 2)");
      if (id === 8) errors.push("Forbidden WASM start section (section 8)");
      if (id === 5) {
        const countRes = readUleb128(bytes, offset, payloadEnd);
        let memPos = countRes.nextOffset;
        if (countRes.value >= 1 && memPos < payloadEnd) {
          const flags = bytes[memPos++];
          const minRes = readUleb128(bytes, memPos, payloadEnd);
          memPos = minRes.nextOffset;
          let maxPages = null;
          if ((flags & 0x01) !== 0) {
            const maxRes = readUleb128(bytes, memPos, payloadEnd);
            maxPages = maxRes.value;
          } else {
            errors.push("Unbounded WASM memory (missing max pages)");
          }
          const minBytes = minRes.value * 65536;
          const maxBytes = maxPages !== null ? maxPages * 65536 : null;
          memory = { count: countRes.value, flags, minPages: minRes.value, maxPages, minBytes, maxBytes };
          if (maxBytes !== null && maxBytes > maxMemoryBytes) {
            errors.push(`WASM memory maxBytes ${maxBytes} > ${maxMemoryBytes}`);
          }
        }
      }
      offset = payloadEnd;
    }
  } catch (err) {
    errors.push(`WASM parse error: ${err.message}`);
  }

  try {
    const mod = new WebAssembly.Module(bytes);
    imports = WebAssembly.Module.imports(mod);
    exportsList = WebAssembly.Module.exports(mod).map((e) => e.name);
    if (imports.length > 0) errors.push(`Expected 0 imports, found ${imports.length}`);
    if (imports.length === 0) {
      instance = new WebAssembly.Instance(mod, {});
      if (typeof instance.exports.plaza_abi_version === "function") {
        abiVersion = instance.exports.plaza_abi_version();
        if (abiVersion !== 1) errors.push(`plaza_abi_version()=${abiVersion}, expected 1`);
      } else {
        errors.push("Missing plaza_abi_version()");
      }
    }
  } catch (err) {
    errors.push(`WebAssembly instantiation failed: ${err.message}`);
  }

  return {
    ok: errors.length === 0,
    errors,
    memory,
    imports,
    exports: exportsList,
    abiVersion,
    instance,
  };
}

export function computePcmRms(samples) {
  if (!samples || samples.length === 0) return 0;
  let sumSq = 0;
  for (let i = 0; i < samples.length; i += 1) {
    const s = samples[i];
    sumSq += s * s;
  }
  return Math.sqrt(sumSq / samples.length);
}

export function computePcmPeak(samples) {
  if (!samples || samples.length === 0) return 0;
  let peak = 0;
  for (let i = 0; i < samples.length; i += 1) {
    const a = Math.abs(samples[i]);
    if (a > peak) peak = a;
  }
  return peak;
}

/**
 * Estimates dominant frequency (Hz) on one channel of interleaved stereo PCM
 * via positive-going zero-crossing rate.
 */
export function estimateDominantFreqHz(samples, sampleRate = 44100, channel = 0, channels = 2) {
  if (!samples || samples.length < channels * 4) return 0;
  const nFrames = Math.floor(samples.length / channels);
  let crossings = 0;
  let prev = samples[channel];
  for (let f = 1; f < nFrames; f += 1) {
    const cur = samples[f * channels + channel];
    if (prev <= 0 && cur > 0) crossings += 1;
    prev = cur;
  }
  const durationSec = nFrames / sampleRate;
  return durationSec > 0 ? crossings / durationSec : 0;
}

// ---------------------------------------------------------------------------
// 4. Minimal Clean-Room Audio-Trigger Test ROM Builders
// ---------------------------------------------------------------------------

/** CHIP-8 ROM: sets V0 = stValue, LD ST, V0, then tight loop at 0x204. */
export function buildChip8BeepRom(stValue = 60) {
  const st = stValue & 0xff;
  return new Uint8Array([
    0x60, st, // LD V0, st
    0xf0, 0x18, // LD ST, V0
    0x12, 0x04, // JP 0x204
  ]);
}

/** XO-CHIP ROM: loads 16-byte pattern at 0x210, sets pitch & ST, loops. */
export function buildXoChipAudioRom(pitch = 64, stValue = 60) {
  const rom = new Uint8Array(32);
  // 0x200: LD I, 0x210 (A2 10)
  rom[0] = 0xa2;
  rom[1] = 0x10;
  // 0x202: AUDIO (F0 02)
  rom[2] = 0xf0;
  rom[3] = 0x02;
  // 0x204: LD V0, pitch (60 pitch)
  rom[4] = 0x60;
  rom[5] = pitch & 0xff;
  // 0x206: PITCH V0 (F0 3A)
  rom[6] = 0xf0;
  rom[7] = 0x3a;
  // 0x208: LD V1, stValue (61 stValue)
  rom[8] = 0x61;
  rom[9] = stValue & 0xff;
  // 0x20A: LD ST, V1 (F1 18)
  rom[10] = 0xf1;
  rom[11] = 0x18;
  // 0x20C: JP 0x20C (12 0C)
  rom[12] = 0x12;
  rom[13] = 0x0c;
  // 0x210..0x21F: alternating square audio pattern
  for (let i = 16; i < 32; i += 1) {
    rom[i] = i % 2 === 0 ? 0xff : 0x00;
  }
  return rom;
}

/** Minimal iNES ROM that enables NES Pulse 1 at ~440 Hz and loops. */
export function buildNesPulseRom() {
  const header = new Uint8Array(16);
  header[0] = 0x4e; // 'N'
  header[1] = 0x45; // 'E'
  header[2] = 0x53; // 'S'
  header[3] = 0x1a;
  header[4] = 1; // 1x 16 KiB PRG-ROM
  header[5] = 0; // 0 CHR-ROM (CHR-RAM)
  const prg = new Uint8Array(16384);
  // 6502 code at $8000 (mirrored at $C000):
  // LDA #$01; STA $4015 (enable Pulse 1)
  // LDA #$BF; STA $4000 (50% duty, constant vol 15)
  // LDA #$00; STA $4001 (no sweep)
  // LDA #$FD; STA $4002 (timer low -> ~440 Hz)
  // LDA #$08; STA $4003 (timer high 0 + length load)
  // loop: JMP loop
  const code = [
    0xa9, 0x01, 0x8d, 0x15, 0x40,
    0xa9, 0xbf, 0x8d, 0x00, 0x40,
    0xa9, 0x00, 0x8d, 0x01, 0x40,
    0xa9, 0xfd, 0x8d, 0x02, 0x40,
    0xa9, 0x08, 0x8d, 0x03, 0x40,
    0x4c, 0x19, 0x80,
  ];
  prg.set(code, 0);
  // Reset vector at $FFFC ($3FFC in 16K PRG) -> $8000
  prg[0x3ffc] = 0x00;
  prg[0x3ffd] = 0x80;
  // NMI & IRQ vectors -> $8019 (loop)
  prg[0x3ffa] = 0x19;
  prg[0x3ffb] = 0x80;
  prg[0x3ffe] = 0x19;
  prg[0x3fff] = 0x80;
  const out = new Uint8Array(header.length + prg.length);
  out.set(header, 0);
  out.set(prg, 16);
  return out;
}

/** Minimal 32 KiB GB/GBC ROM enabling NR52 + CH1 pulse at ~440 Hz. */
export function buildGbPulseRom(isGbc = false) {
  const rom = new Uint8Array(32768);
  // Entry point at $0100: NOP; JP $0150
  rom[0x0100] = 0x00;
  rom[0x0101] = 0xc3;
  rom[0x0102] = 0x50;
  rom[0x0103] = 0x01;
  // Nintendo logo (standard header bytes)
  const logo = [
    0xce, 0xed, 0x66, 0x66, 0xcc, 0x0d, 0x00, 0x0b,
    0x03, 0x73, 0x00, 0x83, 0x00, 0x0c, 0x00, 0x0d,
    0x00, 0x08, 0x11, 0x1f, 0x88, 0x89, 0x00, 0x0e,
    0xdc, 0xcc, 0x6e, 0xe6, 0xdd, 0xdd, 0xd9, 0x99,
    0xbb, 0xbb, 0x67, 0x63, 0x6e, 0x0e, 0xec, 0xcc,
    0xdd, 0xdc, 0x99, 0x9f, 0xbb, 0xb9, 0x33, 0x3e,
  ];
  rom.set(logo, 0x0104);
  if (isGbc) rom[0x0143] = 0x80;
  // Header checksum at $014D
  let chk = 0;
  for (let addr = 0x0134; addr <= 0x014c; addr += 1) {
    chk = (chk - rom[addr] - 1) & 0xff;
  }
  rom[0x014d] = chk;

  // Code at $0150:
  // LD A, $80; LDH ($26), A  (NR52 enable)
  // LD A, $77; LDH ($24), A  (NR50 max vol L+R)
  // LD A, $FF; LDH ($25), A  (NR51 route all)
  // LD A, $80; LDH ($11), A  (NR11 50% duty)
  // LD A, $F0; LDH ($12), A  (NR12 vol 15, no decay)
  // LD A, $00; LDH ($13), A  (NR13 freq lo)
  // LD A, $87; LDH ($14), A  (NR14 trigger + freq hi)
  // loop: JR -2
  const code = [
    0x3e, 0x80, 0xe0, 0x26,
    0x3e, 0x77, 0xe0, 0x24,
    0x3e, 0xff, 0xe0, 0x25,
    0x3e, 0x80, 0xe0, 0x11,
    0x3e, 0xf0, 0xe0, 0x12,
    0x3e, 0x00, 0xe0, 0x13,
    0x3e, 0x87, 0xe0, 0x14,
    0x18, 0xfe,
  ];
  rom.set(code, 0x0150);
  return rom;
}

/** Minimal DOS .COM binary enabling PIT Ch2 + PC Speaker at ~1000 Hz. */
export function buildDosSpeakerRom() {
  // 16-bit x86 machine code loaded at CS:0100h:
  // MOV AL, 0B6h; OUT 43h, AL   (PIT Ch2 square wave)
  // MOV AL, A9h;  OUT 42h, AL   (divisor lo = 0x04A9 = 1193 -> ~1000 Hz)
  // MOV AL, 04h;  OUT 42h, AL   (divisor hi)
  // IN  AL, 61h;  OR AL, 03h; OUT 61h, AL  (enable speaker + gate)
  // loop: JMP SHORT -2
  return new Uint8Array([
    0xb0, 0xb6, 0xe6, 0x43,
    0xb0, 0xa9, 0xe6, 0x42,
    0xb0, 0x04, 0xe6, 0x42,
    0xe4, 0x61, 0x0c, 0x03, 0xe6, 0x61,
    0xeb, 0xfe,
  ]);
}

/** Minimal clean-room GBA ARM7TDMI ROM enabling PSG CH1 square wave tone. */
export function buildGbaPulseRom() {
  const rom = new Uint8Array(1024);
  const w32 = (off, v) => {
    rom[off] = v & 0xff;
    rom[off + 1] = (v >>> 8) & 0xff;
    rom[off + 2] = (v >>> 16) & 0xff;
    rom[off + 3] = (v >>> 24) & 0xff;
  };
  // Entry branch at 0x000: B 0x0C0 -> offset = (0xC0 - 0x08) >> 2 = 0x2E
  w32(0x000, 0xea00002e);
  // Fixed header byte 0x96 at 0xB2
  rom[0xb2] = 0x96;
  // Header complement checksum at 0xBD
  let chk = 0;
  for (let i = 0xa0; i <= 0xbc; i += 1) {
    chk = (chk - rom[i]) & 0xff;
  }
  rom[0xbd] = (chk - 0x19) & 0xff;

  // ARM code at 0x0C0 (0x080000C0):
  // MOV R0, #0x04000000       (E3A00301)
  // MOV R1, #0x80             (E3A01080) ; SOUNDCNT_X enable
  // STRH R1, [R0, #0x84]      (E1C018B4)
  // MOV R1, #0xFF00           (E3A01CFF) ; SOUNDCNT_L max L+R & enable CH1
  // ORR R1, R1, #0x77         (E3811077)
  // STRH R1, [R0, #0x80]      (E1C018B0)
  // MOV R1, #0x02             (E3A01002) ; SOUNDCNT_H PSG 100%
  // STRH R1, [R0, #0x82]      (E1C018B2)
  // MOV R1, #0xF000           (E3A01CF0) ; SOUND1CNT_H vol 15, 50% duty
  // ORR R1, R1, #0x80         (E3811080)
  // STRH R1, [R0, #0x62]      (E1C016B2)
  // MOV R1, #0x8700           (E3A01C87) ; SOUND1CNT_X trigger + freq
  // STRH R1, [R0, #0x64]      (E1C016B4)
  // B .                       (EAFFFFFE)
  const insns = [
    0xe3a00301,
    0xe3a01080,
    0xe1c018b4,
    0xe3a01cff,
    0xe3811077,
    0xe1c018b0,
    0xe3a01002,
    0xe1c018b2,
    0xe3a01cf0,
    0xe3811080,
    0xe1c016b2,
    0xe3a01c87,
    0xe1c016b4,
    0xeafffffe,
  ];
  insns.forEach((word, idx) => w32(0x0c0 + idx * 4, word));
  return rom;
}

/** Minimal clean-room SNES 32 KiB LoROM enabling S-DSP Voice 0 noise via $2140-$2143. */
export function buildSnesAudioRom() {
  const rom = new Uint8Array(32768);
  const code = [];
  const emitDsp = (reg, val) => {
    // LDA #$00; STA $2141; LDA #reg; STA $2142; LDA #val; STA $2143; LDA #$DD; STA $2140
    code.push(0xa9, 0x00, 0x8d, 0x41, 0x21);
    code.push(0xa9, reg & 0x7f, 0x8d, 0x42, 0x21);
    code.push(0xa9, val & 0xff, 0x8d, 0x43, 0x21);
    code.push(0xa9, 0xdd, 0x8d, 0x40, 0x21);
  };
  // SEI
  code.push(0x78);
  // FLG ($6C) = 0x1F (unmute, noise clock 31)
  emitDsp(0x6c, 0x1f);
  // MVOLL ($0C) = 0x7F, MVOLR ($1C) = 0x7F
  emitDsp(0x0c, 0x7f);
  emitDsp(0x1c, 0x7f);
  // Voice 0: VOLL ($00)=0x7F, VOLR ($01)=0x7F, ADSR1 ($05)=0x00, GAIN ($07)=0x7F
  emitDsp(0x00, 0x7f);
  emitDsp(0x01, 0x7f);
  emitDsp(0x05, 0x00);
  emitDsp(0x07, 0x7f);
  // NON ($3D) = 0x01 (noise on voice 0), KON ($4C) = 0x01 (key on voice 0)
  emitDsp(0x3d, 0x01);
  emitDsp(0x4c, 0x01);
  // Tight loop: BRA -2 (80 FE)
  code.push(0x80, 0xfe);

  rom.set(code, 0x0000);
  // LoROM header at $7FC0..$7FFF
  const title = "SNES AUDIO TEST      ";
  for (let i = 0; i < 21; i += 1) rom[0x7fc0 + i] = title.charCodeAt(i);
  rom[0x7fd5] = 0x20; // LoROM
  rom[0x7fd7] = 0x05; // 32 KiB
  // Reset vector at $7FFC -> $8000
  rom[0x7ffc] = 0x00;
  rom[0x7ffd] = 0x80;
  // Valid checksum + complement
  let sum = 0;
  for (let i = 0; i < rom.length; i += 1) {
    if (i >= 0x7fdc && i <= 0x7fdf) continue;
    sum = (sum + rom[i]) & 0xffff;
  }
  sum = (sum + 0x01fe) & 0xffff;
  const comp = sum ^ 0xffff;
  rom[0x7fdc] = comp & 0xff;
  rom[0x7fdd] = (comp >>> 8) & 0xff;
  rom[0x7fde] = sum & 0xff;
  rom[0x7fdf] = (sum >>> 8) & 0xff;
  return rom;
}

/** Minimal clean-room Genesis 68000 ROM enabling SN76489 PSG CH0 ~440 Hz tone. */
export function buildGenesisPsgRom() {
  const rom = new Uint8Array(1024);
  const w16 = (off, v) => {
    rom[off] = (v >>> 8) & 0xff;
    rom[off + 1] = v & 0xff;
  };
  const w32 = (off, v) => {
    rom[off] = (v >>> 24) & 0xff;
    rom[off + 1] = (v >>> 16) & 0xff;
    rom[off + 2] = (v >>> 8) & 0xff;
    rom[off + 3] = v & 0xff;
  };
  // Initial SSP = 0x00FFFE00, Initial PC = 0x00000200
  w32(0x000, 0x00fffe00);
  w32(0x004, 0x00000200);
  // "SEGA MEGA DRIVE " header at 0x100
  const sig = "SEGA MEGA DRIVE ";
  for (let i = 0; i < sig.length; i += 1) rom[0x100 + i] = sig.charCodeAt(i);
  // 68000 code at 0x200:
  // MOVE.B #$8A, ($00C00011).L   ; 13FC 008A 00C0 0011 (latch CH0 tone lo = 0xA)
  // MOVE.B #$0F, ($00C00011).L   ; 13FC 000F 00C0 0011 (CH0 tone hi = 0xF -> ~440 Hz)
  // MOVE.B #$90, ($00C00011).L   ; 13FC 0090 00C0 0011 (latch CH0 vol = 0 max)
  // BRA.S -2                     ; 60FE
  const words = [
    0x13fc, 0x008a, 0x00c0, 0x0011,
    0x13fc, 0x000f, 0x00c0, 0x0011,
    0x13fc, 0x0090, 0x00c0, 0x0011,
    0x60fe,
  ];
  words.forEach((word, idx) => w16(0x200 + idx * 2, word));
  return rom;
}

/** Minimal clean-room PS-X EXE (MIPS R3000A) uploading an ADPCM block and keying on SPU Voice 0. */
export function buildPsxSpuRom() {
  const rom = new Uint8Array(4096);
  const w32 = (off, v) => {
    rom[off] = v & 0xff;
    rom[off + 1] = (v >>> 8) & 0xff;
    rom[off + 2] = (v >>> 16) & 0xff;
    rom[off + 3] = (v >>> 24) & 0xff;
  };
  const magic = "PS-X EXE";
  for (let i = 0; i < magic.length; i += 1) rom[i] = magic.charCodeAt(i);
  w32(0x10, 0x80010000); // pc0
  w32(0x18, 0x80010000); // t_addr
  w32(0x1c, 2048); // t_size
  w32(0x30, 0x801fff00); // sp

  // MIPS I little-endian at 0x800 (loaded to 0x80010000):
  // LUI $t0, 0x1F80          ; $t0 = 0x1F800000
  // ORI $t1, $zero, 0x0200   ; transfer addr = 0x0200 (0x1000 bytes into SPU RAM)
  // SH  $t1, 0x1DA6($t0)     ; SPU transfer addr
  // ORI $t1, $zero, 0x0200   ; ADPCM header: shift=0, filter=0, flags=0x02 (loop)
  // SH  $t1, 0x1DA8($t0)     ; word 0 (header + flags)
  // ORI $t1, $zero, 0x7777   ; positive ADPCM nibbles
  // SH  $t1, 0x1DA8($t0)     ; word 1..7 (non-zero waveform)
  // SH  $t1, 0x1DA8($t0)
  // SH  $t1, 0x1DA8($t0)
  // ORI $t1, $zero, 0x9999   ; negative ADPCM nibbles
  // SH  $t1, 0x1DA8($t0)
  // SH  $t1, 0x1DA8($t0)
  // SH  $t1, 0x1DA8($t0)
  // SH  $t1, 0x1DA8($t0)
  // ORI $t1, $zero, 0xC000   ; SPUCNT enable + unmute
  // SH  $t1, 0x1DAA($t0)
  // ORI $t1, $zero, 0x3FFF   ; Max main + voice volume
  // SH  $t1, 0x1D80($t0)     ; Main Vol L
  // SH  $t1, 0x1D82($t0)     ; Main Vol R
  // SH  $t1, 0x1C00($t0)     ; Voice 0 Vol L
  // SH  $t1, 0x1C02($t0)     ; Voice 0 Vol R
  // ORI $t1, $zero, 0x1000   ; Voice 0 Pitch (44.1 kHz)
  // SH  $t1, 0x1C04($t0)
  // ORI $t1, $zero, 0x0200   ; Voice 0 Start Addr
  // SH  $t1, 0x1C06($t0)
  // ORI $t1, $zero, 0x0200   ; Voice 0 Repeat Addr
  // SH  $t1, 0x1C0E($t0)
  // ORI $t1, $zero, 0x0001   ; KON voice 0
  // SH  $t1, 0x1D88($t0)
  // BEQ $zero, $zero, -4     ; loop
  // NOP
  const lui = (rt, imm) => ((0x0f << 26) | (rt << 16) | (imm & 0xffff)) >>> 0;
  const ori = (rt, rs, imm) => ((0x0d << 26) | (rs << 21) | (rt << 16) | (imm & 0xffff)) >>> 0;
  const sh = (rt, off, base) => ((0x29 << 26) | (base << 21) | (rt << 16) | (off & 0xffff)) >>> 0;
  const beq = (rs, rt, off) => ((0x04 << 26) | (rs << 21) | (rt << 16) | (off & 0xffff)) >>> 0;
  const T0 = 8;
  const T1 = 9;
  const insns = [
    lui(T0, 0x1f80),
    ori(T1, 0, 0x0200),
    sh(T1, 0x1da6, T0),
    ori(T1, 0, 0x0200),
    sh(T1, 0x1da8, T0),
    ori(T1, 0, 0x7777),
    sh(T1, 0x1da8, T0),
    sh(T1, 0x1da8, T0),
    sh(T1, 0x1da8, T0),
    ori(T1, 0, 0x9999),
    sh(T1, 0x1da8, T0),
    sh(T1, 0x1da8, T0),
    sh(T1, 0x1da8, T0),
    sh(T1, 0x1da8, T0),
    ori(T1, 0, 0xc000),
    sh(T1, 0x1daa, T0),
    ori(T1, 0, 0x3fff),
    sh(T1, 0x1d80, T0),
    sh(T1, 0x1d82, T0),
    sh(T1, 0x1c00, T0),
    sh(T1, 0x1c02, T0),
    ori(T1, 0, 0x1000),
    sh(T1, 0x1c04, T0),
    ori(T1, 0, 0x0200),
    sh(T1, 0x1c06, T0),
    sh(T1, 0x1c0e, T0),
    ori(T1, 0, 0x0001),
    sh(T1, 0x1d88, T0),
    beq(0, 0, 0xffff),
    0x00000000,
  ];
  insns.forEach((word, idx) => w32(0x800 + idx * 4, word));
  return rom;
}

/** Minimal clean-room N64 .z64 ROM (MIPS R4300i BE) triggering AI DMA from RDRAM stereo buffer. */
export function buildN64AiRom() {
  const rom = new Uint8Array(8192);
  const w32be = (off, v) => {
    rom[off] = (v >>> 24) & 0xff;
    rom[off + 1] = (v >>> 16) & 0xff;
    rom[off + 2] = (v >>> 8) & 0xff;
    rom[off + 3] = v & 0xff;
  };
  // .z64 big-endian header
  w32be(0x00, 0x80371240);
  w32be(0x08, 0x80000400); // entry_pc
  const title = "N64 AUDIO TEST      ";
  for (let i = 0; i < 20; i += 1) rom[0x20 + i] = title.charCodeAt(i);

  const lui = (rt, imm) => ((0x0f << 26) | (rt << 16) | (imm & 0xffff)) >>> 0;
  const ori = (rt, rs, imm) => ((0x0d << 26) | (rs << 21) | (rt << 16) | (imm & 0xffff)) >>> 0;
  const addiu = (rt, rs, imm) => ((0x09 << 26) | (rs << 21) | (rt << 16) | (imm & 0xffff)) >>> 0;
  const sw = (rt, off, base) => ((0x2b << 26) | (base << 21) | (rt << 16) | (off & 0xffff)) >>> 0;
  const bne = (rs, rt, off) => ((0x05 << 26) | (rs << 21) | (rt << 16) | (off & 0xffff)) >>> 0;
  const beq = (rs, rt, off) => ((0x04 << 26) | (rs << 21) | (rt << 16) | (off & 0xffff)) >>> 0;
  const T0 = 8;
  const T1 = 9;
  const T2 = 10;
  const T3 = 11;

  // Fill 1024 stereo frames (4096 bytes) at RDRAM 0x80010000 with alternating +0x4000 / -0x4000
  const insns = [
    lui(T0, 0x8001), // $t0 = 0x80010000
    ori(T1, 0, 512), // 512 pairs = 1024 frames = 4096 bytes
    lui(T2, 0x4000),
    ori(T2, T2, 0x4000), // +16384 L/R
    lui(T3, 0xc000),
    ori(T3, T3, 0xc000), // -16384 L/R
    // fill_loop: (idx 6)
    sw(T2, 0, T0),
    sw(T3, 4, T0),
    addiu(T0, T0, 8),
    addiu(T1, T1, 0xffff),
    bne(T1, 0, 0xfffb), // branch back 5 insns to sw(T2, 0, T0)
    0x00000000, // delay slot NOP
    // Configure AI MMIO at 0xA4500000
    lui(T0, 0xa450),
    lui(T1, 0x0001), // 0x00010000
    sw(T1, 0x00, T0), // AI_DRAM_ADDR
    ori(T1, 0, 1),
    sw(T1, 0x08, T0), // AI_CONTROL = 1 (DMA enable)
    ori(T1, 0, 1103), // ~44100 Hz
    sw(T1, 0x10, T0), // AI_DACRATE
    ori(T1, 0, 15),
    sw(T1, 0x14, T0), // AI_BITRATE
    ori(T1, 0, 4096),
    sw(T1, 0x04, T0), // AI_LEN = 4096 (starts DMA)
    beq(0, 0, 0xffff),
    0x00000000,
  ];
  insns.forEach((word, idx) => w32be(0x1000 + idx * 4, word));
  return rom;
}

function encodeUleb128(value) {
  const out = [];
  let v = value >>> 0;
  do {
    let b = v & 0x7f;
    v >>>= 7;
    if (v !== 0) b |= 0x80;
    out.push(b);
  } while (v !== 0);
  return out;
}

function encodeWasmStr(str) {
  const b = new TextEncoder().encode(str);
  return [...encodeUleb128(b.length), ...b];
}

function encodeWasmSec(id, payload) {
  return [id, ...encodeUleb128(payload.length), ...payload];
}

function f32Bytes(val) {
  const buf = new ArrayBuffer(4);
  new DataView(buf).setFloat32(0, val, true);
  return [...new Uint8Array(buf)];
}

/**
 * Builds a minimal valid MicroW8 guest WASM binary exporting:
 * - memory (1 page)
 * - upd() -> void
 * - optional snd(i32) -> f32 returning square wave (+/- 0.5) or NaN if mode === "nan"
 */
export function buildMicroW8TestWasm(mode = "tone") {
  const header = [0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];
  const withSnd = mode !== "silent";

  // Type section: type 0 = () -> (), type 1 = (i32) -> (f32)
  const typePayload = withSnd
    ? [2, 0x60, 0, 0, 0x60, 1, 0x7f, 1, 0x7d]
    : [1, 0x60, 0, 0];
  const funcPayload = withSnd ? [2, 0, 1] : [1, 0];
  // Memory section: 1 memory, min=4 pages (256 KiB for MicroW8 FB), max=4 pages
  const memPayload = [1, 0x01, 4, 4];
  // Export section
  const exports = [
    [...encodeWasmStr("memory"), 0x02, 0],
    [...encodeWasmStr("upd"), 0x00, 0],
  ];
  if (withSnd) {
    exports.push([...encodeWasmStr("snd"), 0x00, 1]);
  }
  const exportPayload = [exports.length, ...exports.flat()];

  // Code section:
  // func 0 (upd): nop; end
  const updBody = [0, 0x0b];
  const bodies = [[...encodeUleb128(updBody.length), ...updBody]];

  if (withSnd) {
    let sndBody;
    if (mode === "nan") {
      // f32.const NaN; end
      sndBody = [0, 0x43, 0x00, 0x00, 0xc0, 0x7f, 0x0b];
    } else if (mode === "clip") {
      // f32.const 4.0 (exceeds [-1, 1] to test clamping); end
      sndBody = [0, 0x43, ...f32Bytes(4.0), 0x0b];
    } else {
      // Square wave: if ((param0 & 64) != 0) return 0.5 else return -0.5
      // local.get 0; i32.const 64; i32.and; if (result f32) f32.const 0.5 else f32.const -0.5 end; end
      sndBody = [
        0,
        0x20, 0x00,
        0x41, 0xc0, 0x00, // i32.const 64 (SLEB128)
        0x71, // i32.and
        0x04, 0x7d, // if (result f32)
        0x43, ...f32Bytes(0.5),
        0x05, // else
        0x43, ...f32Bytes(-0.5),
        0x0b, // end if
        0x0b, // end func
      ];
    }
    bodies.push([...encodeUleb128(sndBody.length), ...sndBody]);
  }
  const codePayload = [bodies.length, ...bodies.flat()];

  return new Uint8Array([
    ...header,
    ...encodeWasmSec(1, typePayload),
    ...encodeWasmSec(3, funcPayload),
    ...encodeWasmSec(5, memPayload),
    ...encodeWasmSec(7, exportPayload),
    ...encodeWasmSec(10, codePayload),
  ]);
}

// ---------------------------------------------------------------------------
// 5. Fake DOM, Fake WebAudio & Fake Gamepad Helpers
// ---------------------------------------------------------------------------

export function createFakeDom({ href = "https://example.test/try/system/", fetchImpl = null, gamepads = [] } = {}) {
  const prevGlobals = {
    window: globalThis.window,
    document: globalThis.document,
    navigator: globalThis.navigator,
    localStorage: globalThis.localStorage,
    location: globalThis.location,
    fetch: globalThis.fetch,
    Event: globalThis.Event,
    CustomEvent: globalThis.CustomEvent,
    KeyboardEvent: globalThis.KeyboardEvent,
    PointerEvent: globalThis.PointerEvent,
  };

  let activeElement = null;
  let currentGamepads = Array.isArray(gamepads) ? [...gamepads] : [];

  class FakeClassList {
    constructor(el) {
      this._el = el;
      this._set = new Set();
    }
    _syncFromAttr(val) {
      this._set.clear();
      for (const tok of String(val ?? "").trim().split(/\s+/)) {
        if (tok) this._set.add(tok);
      }
    }
    _syncToAttr() {
      const joined = [...this._set].join(" ");
      this._el._attrs.set("class", joined);
    }
    add(...names) {
      for (const n of names) if (n) this._set.add(n);
      this._syncToAttr();
    }
    remove(...names) {
      for (const n of names) this._set.delete(n);
      this._syncToAttr();
    }
    toggle(name, force) {
      const has = this._set.has(name);
      const next = force === undefined ? !has : Boolean(force);
      if (next) this._set.add(name);
      else this._set.delete(name);
      this._syncToAttr();
      return next;
    }
    contains(name) {
      return this._set.has(name);
    }
    [Symbol.iterator]() {
      return this._set[Symbol.iterator]();
    }
  }

  class FakeNode {
    constructor(nodeType, tagName = "") {
      this.nodeType = nodeType;
      this.tagName = tagName.toUpperCase();
      this.parentNode = null;
      this.childNodes = [];
      this._attrs = new Map();
      this._listeners = new Map();
      this._text = "";
      this.style = {};
      this.dataset = new Proxy(
        {},
        {
          get: (_t, prop) => {
            if (typeof prop !== "string") return undefined;
            const attr = "data-" + prop.replace(/[A-Z]/g, (m) => "-" + m.toLowerCase());
            return this._attrs.get(attr);
          },
          set: (_t, prop, val) => {
            if (typeof prop !== "string") return true;
            const attr = "data-" + prop.replace(/[A-Z]/g, (m) => "-" + m.toLowerCase());
            this._attrs.set(attr, String(val));
            return true;
          },
          deleteProperty: (_t, prop) => {
            if (typeof prop !== "string") return true;
            const attr = "data-" + prop.replace(/[A-Z]/g, (m) => "-" + m.toLowerCase());
            this._attrs.delete(attr);
            return true;
          },
        },
      );
      this.classList = new FakeClassList(this);
      this.scrollTop = 0;
      this.scrollLeft = 0;
      this.value = "";
      this.checked = false;
      this.disabled = false;
      this.hidden = false;
      this.open = false;
      this.type = "";
      this.tabIndex = 0;
      this._innerHtmlCalls = 0;
      this._replaceChildrenCalls = 0;
    }

    get innerHTML() {
      return "";
    }
    set innerHTML(_v) {
      this._innerHtmlCalls += 1;
      throw new assert.AssertionError({
        message: "Forbidden innerHTML mutation detected (contract requires pure createElement/textContent)",
        operator: "noInnerHTML",
      });
    }

    get children() {
      return this.childNodes.filter((n) => n.nodeType === 1);
    }

    get firstChild() {
      return this.childNodes[0] ?? null;
    }

    get isConnected() {
      let cur = this;
      while (cur) {
        if (cur === fakeDocument.body || cur === fakeDocument.documentElement) return true;
        cur = cur.parentNode;
      }
      return false;
    }

    get id() {
      return this._attrs.get("id") ?? "";
    }
    set id(v) {
      this._attrs.set("id", String(v));
    }

    get className() {
      return this._attrs.get("class") ?? "";
    }
    set className(v) {
      this._attrs.set("class", String(v));
      this.classList._syncFromAttr(v);
    }

    get textContent() {
      if (this.nodeType === 3) return this._text;
      if (this.childNodes.length === 0) return this._text;
      return this.childNodes.map((c) => c.textContent).join("");
    }
    set textContent(v) {
      const s = v == null ? "" : String(v);
      this._text = s;
      if (this.nodeType === 1) {
        for (const c of this.childNodes) c.parentNode = null;
        this.childNodes = [];
      }
    }

    setAttribute(name, val) {
      const k = String(name).toLowerCase();
      const s = String(val);
      this._attrs.set(k, s);
      if (k === "class") this.classList._syncFromAttr(s);
      if (k === "open") this.open = true;
      if (k === "hidden") this.hidden = true;
      if (k === "disabled") this.disabled = true;
      if (k === "value") this.value = s;
      if (k === "type") this.type = s;
    }

    getAttribute(name) {
      const k = String(name).toLowerCase();
      return this._attrs.has(k) ? this._attrs.get(k) : null;
    }

    hasAttribute(name) {
      return this._attrs.has(String(name).toLowerCase());
    }

    removeAttribute(name) {
      const k = String(name).toLowerCase();
      this._attrs.delete(k);
      if (k === "open") this.open = false;
      if (k === "hidden") this.hidden = false;
      if (k === "disabled") this.disabled = false;
    }

    appendChild(child) {
      if (!child) return child;
      if (child.parentNode) child.parentNode.removeChild(child);
      child.parentNode = this;
      this.childNodes.push(child);
      return child;
    }

    insertBefore(child, ref) {
      if (!ref) return this.appendChild(child);
      if (child.parentNode) child.parentNode.removeChild(child);
      const idx = this.childNodes.indexOf(ref);
      child.parentNode = this;
      if (idx === -1) this.childNodes.push(child);
      else this.childNodes.splice(idx, 0, child);
      return child;
    }

    removeChild(child) {
      const idx = this.childNodes.indexOf(child);
      if (idx >= 0) {
        this.childNodes.splice(idx, 1);
        child.parentNode = null;
      }
      return child;
    }

    remove() {
      if (this.parentNode) this.parentNode.removeChild(this);
    }

    replaceChildren(...nodes) {
      this._replaceChildrenCalls += 1;
      for (const c of this.childNodes) c.parentNode = null;
      this.childNodes = [];
      for (const n of nodes) {
        if (typeof n === "string") {
          this.appendChild(fakeDocument.createTextNode(n));
        } else if (n) {
          this.appendChild(n);
        }
      }
    }

    append(...nodes) {
      for (const n of nodes) {
        if (typeof n === "string") this.appendChild(fakeDocument.createTextNode(n));
        else if (n) this.appendChild(n);
      }
    }

    addEventListener(type, fn) {
      if (typeof fn !== "function") return;
      if (!this._listeners.has(type)) this._listeners.set(type, new Set());
      this._listeners.get(type).add(fn);
    }

    removeEventListener(type, fn) {
      this._listeners.get(type)?.delete(fn);
    }

    dispatchEvent(event) {
      const ev = event && typeof event === "object" ? event : { type: String(event) };
      ev.target = ev.target ?? this;
      ev.currentTarget = this;
      ev.preventDefault = ev.preventDefault ?? (() => { ev.defaultPrevented = true; });
      ev.stopPropagation = ev.stopPropagation ?? (() => {});
      const set = this._listeners.get(ev.type);
      if (set) {
        for (const fn of [...set]) {
          fn.call(this, ev);
        }
      }
      if (ev.type === "click" && typeof this.onclick === "function") {
        this.onclick(ev);
      }
      return !ev.defaultPrevented;
    }

    click() {
      return this.dispatchEvent({ type: "click", bubbles: true });
    }

    focus() {
      activeElement = this;
    }

    blur() {
      if (activeElement === this) activeElement = null;
    }

    setPointerCapture() {}
    releasePointerCapture() {}

    getBoundingClientRect() {
      return { left: 0, top: 0, right: 320, bottom: 240, width: 320, height: 240 };
    }

    _matchesSimpleSelector(sel) {
      const s = sel.trim();
      if (!s) return false;
      if (s.startsWith("#")) return this.id === s.slice(1);
      if (s.startsWith(".")) return this.classList.contains(s.slice(1));
      const attrMatch = /^\[([a-zA-Z0-9_:-]+)(?:="([^"]*)")?\]$/.exec(s);
      if (attrMatch) {
        const val = this.getAttribute(attrMatch[1]);
        return attrMatch[2] === undefined ? val !== null : val === attrMatch[2];
      }
      const tagClassMatch = /^([a-zA-Z0-9-]+)\.([a-zA-Z0-9_-]+)$/.exec(s);
      if (tagClassMatch) {
        return this.tagName === tagClassMatch[1].toUpperCase() && this.classList.contains(tagClassMatch[2]);
      }
      const tagAttrMatch = /^([a-zA-Z0-9-]+)\[([a-zA-Z0-9_:-]+)(?:="([^"]*)")?\]$/.exec(s);
      if (tagAttrMatch) {
        if (this.tagName !== tagAttrMatch[1].toUpperCase()) return false;
        const val = this.getAttribute(tagAttrMatch[2]);
        return tagAttrMatch[3] === undefined ? val !== null : val === tagAttrMatch[3];
      }
      return this.tagName === s.toUpperCase();
    }

    querySelectorAll(selector) {
      const parts = String(selector).split(",").map((p) => p.trim()).filter(Boolean);
      const out = [];
      const walk = (node) => {
        for (const child of node.children) {
          if (parts.some((p) => child._matchesSimpleSelector(p))) {
            out.push(child);
          }
          walk(child);
        }
      };
      walk(this);
      return out;
    }

    querySelector(selector) {
      return this.querySelectorAll(selector)[0] ?? null;
    }
  }

  const storageMap = new Map();
  const fakeLocalStorage = {
    getItem(k) {
      return storageMap.has(String(k)) ? storageMap.get(String(k)) : null;
    },
    setItem(k, v) {
      storageMap.set(String(k), String(v));
    },
    removeItem(k) {
      storageMap.delete(String(k));
    },
    clear() {
      storageMap.clear();
    },
    get length() {
      return storageMap.size;
    },
  };

  const docListeners = new Map();
  const fakeDocument = {
    hidden: false,
    visibilityState: "visible",
    documentElement: new FakeNode(1, "html"),
    body: new FakeNode(1, "body"),
    head: new FakeNode(1, "head"),
    get activeElement() {
      return activeElement;
    },
    createElement(tag) {
      return new FakeNode(1, tag);
    },
    createTextNode(text) {
      const n = new FakeNode(3, "");
      n._text = String(text ?? "");
      return n;
    },
    createDocumentFragment() {
      return new FakeNode(11, "#fragment");
    },
    getElementById(id) {
      return this.body.querySelector(`#${id}`);
    },
    querySelector(sel) {
      return this.body.querySelector(sel);
    },
    querySelectorAll(sel) {
      return this.body.querySelectorAll(sel);
    },
    addEventListener(type, fn) {
      if (!docListeners.has(type)) docListeners.set(type, new Set());
      docListeners.get(type).add(fn);
    },
    removeEventListener(type, fn) {
      docListeners.get(type)?.delete(fn);
    },
    dispatchEvent(ev) {
      const set = docListeners.get(ev?.type);
      if (set) for (const fn of [...set]) fn(ev);
      return true;
    },
  };
  fakeDocument.documentElement.appendChild(fakeDocument.head);
  fakeDocument.documentElement.appendChild(fakeDocument.body);

  const winListeners = new Map();
  const parsedUrl = new URL(href);
  const fakeNavigator = {
    getGamepads() {
      return currentGamepads;
    },
    maxTouchPoints: 5,
    userAgent: "r6-e2e-fake-browser",
  };
  const fakeWindow = {
    document: fakeDocument,
    navigator: fakeNavigator,
    localStorage: fakeLocalStorage,
    location: parsedUrl,
    addEventListener(type, fn) {
      if (!winListeners.has(type)) winListeners.set(type, new Set());
      winListeners.get(type).add(fn);
    },
    removeEventListener(type, fn) {
      winListeners.get(type)?.delete(fn);
    },
    dispatchEvent(ev) {
      const set = winListeners.get(ev?.type);
      if (set) for (const fn of [...set]) fn(ev);
      return true;
    },
    setGamepads(list) {
      currentGamepads = Array.isArray(list) ? [...list] : [];
    },
  };

  const prevNavigatorDesc = Object.getOwnPropertyDescriptor(globalThis, "navigator");

  globalThis.window = fakeWindow;
  globalThis.document = fakeDocument;
  Object.defineProperty(globalThis, "navigator", {
    value: fakeNavigator,
    configurable: true,
    writable: true,
  });
  globalThis.localStorage = fakeLocalStorage;
  globalThis.location = parsedUrl;
  if (fetchImpl) globalThis.fetch = fetchImpl;

  return {
    window: fakeWindow,
    document: fakeDocument,
    navigator: fakeNavigator,
    localStorage: fakeLocalStorage,
    setGamepads(list) {
      currentGamepads = Array.isArray(list) ? [...list] : [];
    },
    setHidden(hidden) {
      fakeDocument.hidden = Boolean(hidden);
      fakeDocument.visibilityState = hidden ? "hidden" : "visible";
      fakeDocument.dispatchEvent({ type: "visibilitychange" });
    },
    restore() {
      for (const [k, v] of Object.entries(prevGlobals)) {
        if (k === "navigator") continue;
        if (v === undefined) {
          delete globalThis[k];
        } else {
          globalThis[k] = v;
        }
      }
      if (prevNavigatorDesc) {
        Object.defineProperty(globalThis, "navigator", prevNavigatorDesc);
      } else {
        delete globalThis.navigator;
      }
    },
  };
}

export function getLaunchpadApps(storeMod) {
  const dc = storeMod.discoverCatalog();
  if (Array.isArray(dc)) return dc;
  assert.ok(dc && Array.isArray(dc.apps), "discoverCatalog() must return an object with .apps array");
  return dc.apps;
}

/**
 * Deterministic Fake AudioContext recording buffers, scheduled sources,
 * oscillators, gain nodes, and suspend/resume/close lifecycle transitions.
 */
export function createFakeAudioContext({ sampleRate = 44100, initialState = "suspended" } = {}) {
  const records = {
    buffers: [],
    bufferSources: [],
    oscillators: [],
    gains: [],
    suspendCalls: 0,
    resumeCalls: 0,
    closeCalls: 0,
    instances: [],
  };

  class FakeAudioParam {
    constructor(initial = 0) {
      this.value = initial;
      this.events = [];
    }
    setValueAtTime(v, t) {
      this.value = v;
      this.events.push({ op: "setValueAtTime", v, t });
    }
    linearRampToValueAtTime(v, t) {
      this.value = v;
      this.events.push({ op: "linearRampToValueAtTime", v, t });
    }
    exponentialRampToValueAtTime(v, t) {
      this.value = v;
      this.events.push({ op: "exponentialRampToValueAtTime", v, t });
    }
    setTargetAtTime(v, t, tc) {
      this.value = v;
      this.events.push({ op: "setTargetAtTime", v, t, tc });
    }
    cancelScheduledValues(t) {
      this.events.push({ op: "cancelScheduledValues", t });
    }
  }

  class FakeAudioNode {
    constructor() {
      this.connectedTo = [];
      this.disconnected = false;
    }
    connect(dest) {
      this.connectedTo.push(dest);
      return dest;
    }
    disconnect() {
      this.disconnected = true;
    }
  }

  class FakeGainNode extends FakeAudioNode {
    constructor() {
      super();
      this.gain = new FakeAudioParam(1);
    }
  }

  class FakeAudioBuffer {
    constructor(channels, length, rate) {
      this.numberOfChannels = channels;
      this.length = length;
      this.sampleRate = rate;
      this.duration = rate > 0 ? length / rate : 0;
      this._channels = Array.from({ length: channels }, () => new Float32Array(length));
    }
    getChannelData(ch) {
      return this._channels[ch];
    }
  }

  class FakeBufferSourceNode extends FakeAudioNode {
    constructor(ctx) {
      super();
      this._ctx = ctx;
      this.buffer = null;
      this.startedAt = null;
      this.stoppedAt = null;
      this.onended = null;
    }
    start(when = 0) {
      this.startedAt = when;
    }
    stop(when) {
      const stopTime = when === undefined ? this._ctx.currentTime : when;
      this.stoppedAt = stopTime;
      if (when === undefined || stopTime <= this._ctx.currentTime) {
        if (typeof this.onended === "function") this.onended();
      }
    }
  }

  class FakeOscillatorNode extends FakeAudioNode {
    constructor(ctx) {
      super();
      this._ctx = ctx;
      this.type = "sine";
      this.frequency = new FakeAudioParam(440);
      this.startedAt = null;
      this.stoppedAt = null;
      this.onended = null;
    }
    start(when = 0) {
      this.startedAt = when;
    }
    stop(when) {
      const stopTime = when === undefined ? this._ctx.currentTime : when;
      this.stoppedAt = stopTime;
      if (when === undefined || stopTime <= this._ctx.currentTime) {
        if (typeof this.onended === "function") this.onended();
      }
    }
  }

  class FakeAudioContext {
    constructor() {
      this.state = initialState;
      this.sampleRate = sampleRate;
      this.currentTime = 0;
      this.destination = new FakeAudioNode();
      records.instances.push(this);
    }
    createGain() {
      const g = new FakeGainNode();
      records.gains.push(g);
      return g;
    }
    createBuffer(channels, length, rate) {
      const b = new FakeAudioBuffer(channels, length, rate);
      records.buffers.push(b);
      return b;
    }
    createBufferSource() {
      const s = new FakeBufferSourceNode(this);
      records.bufferSources.push(s);
      return s;
    }
    createOscillator() {
      const o = new FakeOscillatorNode(this);
      records.oscillators.push(o);
      return o;
    }
    async suspend() {
      records.suspendCalls += 1;
      if (this.state !== "closed") this.state = "suspended";
    }
    async resume() {
      records.resumeCalls += 1;
      if (this.state !== "closed") this.state = "running";
    }
    async close() {
      records.closeCalls += 1;
      this.state = "closed";
    }
  }

  return { AudioContextClass: FakeAudioContext, records };
}

// ---------------------------------------------------------------------------
// 6. Isolated Python (`python3 -I`), `roc test`, & Temp Dir Helpers
// ---------------------------------------------------------------------------

export function runPython(scriptRelPath, args = [], opts = {}) {
  const scriptAbs = resolveRepoPath(scriptRelPath);
  assert.ok(existsSync(scriptAbs), `Python script not found: ${scriptAbs}`);
  const res = spawnSync("python3", ["-I", scriptAbs, ...args], {
    cwd: opts.cwd ?? REPO_ROOT,
    encoding: "utf8",
    timeout: opts.timeoutMs ?? 60_000,
    env: opts.env ?? process.env,
  });
  return {
    status: res.status ?? -1,
    stdout: res.stdout ?? "",
    stderr: res.stderr ?? "",
    error: res.error ?? null,
  };
}

export function runPythonInline(code, opts = {}) {
  const res = spawnSync("python3", ["-I", "-c", code], {
    cwd: opts.cwd ?? REPO_ROOT,
    encoding: "utf8",
    timeout: opts.timeoutMs ?? 60_000,
    env: opts.env ?? process.env,
  });
  return {
    status: res.status ?? -1,
    stdout: res.stdout ?? "",
    stderr: res.stderr ?? "",
    error: res.error ?? null,
  };
}

export function runRocTest(appId, opts = {}) {
  const mainRoc = resolveRepoPath(`pkgs/id/apps/${appId}/game/main.roc`);
  assert.ok(existsSync(mainRoc), `Roc game main.roc not yet implemented: ${mainRoc}`);
  const res = spawnSync("roc", ["test", mainRoc], {
    cwd: opts.cwd ?? REPO_ROOT,
    encoding: "utf8",
    timeout: opts.timeoutMs ?? 120_000,
  });
  return {
    status: res.status ?? -1,
    stdout: res.stdout ?? "",
    stderr: res.stderr ?? "",
    error: res.error ?? null,
  };
}

export function createTempDir(t, prefix = "id-e2e-r6-") {
  const dir = mkdtempSync(join(tmpdir(), prefix));
  if (t && typeof t.after === "function") {
    t.after(() => {
      rmSync(dir, { recursive: true, force: true });
    });
  }
  return dir;
}
