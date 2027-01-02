// Round 8 Independent Opaque-Box E2E Tests — Tier 1B:
// Retro Console Zig Cores, VM Vendoring, Attribution Notices, Catalog Scale,
// 25/25 Benchmarks, Metadata/Doc Drift, and Baseline Non-Regression.
//
// Scope: Findings #7, #12, #13, #14, #18, #19 + Pass-1 B1–B6, C1–C7, D2, D3, E6.
// Zero network calls, zero skipped tests, zero tautologies.

import assert from "node:assert/strict";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { performance } from "node:perf_hooks";
import test from "node:test";

import {
  ALL_25_SYSTEMS,
  CORE_WASM_REL_BY_CORE,
  DOS_PROBE_CONSTANTS,
  ID_DIR,
  ID_EXPLORER_DIR,
  NES_PROBE_CONSTANTS,
  POSITIVE_FIXTURES,
  buildCorruptMzExe,
  buildMinimalGbaMode5Rom,
  buildMinimalNesRom,
  buildValidMzExe,
  catalogDb,
  createSystemAdapter,
  inspectWasmBinary,
  isCommitPinnedGitHubBlobUrl,
  isCommitPinnedGitHubTreeUrl,
  isCommitPinnedVendorUrl,
  loadFixtureBytes,
  readRepoJson,
  readRepoText,
  requireFile,
  requireModule,
  sha256Hex,
  stripJsComments,
} from "./harness.mjs";

const LOWER_SHA40_RE = /^[0-9a-f]{40}$/;

const RETRO_9_SYSTEMS = Object.freeze([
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

const EVENT_AUDIO_8_DRIFT_SYSTEMS = Object.freeze([
  "tic80",
  "pico8",
  "liko12",
  "pyxel",
  "lowres-nx",
  "vircon32",
  "zzt",
  "makecode-arcade",
]);

const STRICTLY_PERMISSIVE_SPDX_TOKENS = new Set([
  "MIT",
  "MIT-0",
  "BSD-2-Clause",
  "BSD-3-Clause",
  "BSD-3-Clause-Clear",
  "0BSD",
  "Apache-2.0",
  "ISC",
  "Zlib",
  "Unlicense",
  "CC0-1.0",
  "BSL-1.0",
  "WTFPL",
  "Public-Domain",
]);

const COMMERCIAL_SAFE_CARTRIDGE_SPDX_TOKENS = new Set([
  ...STRICTLY_PERMISSIVE_SPDX_TOKENS,
  "MPL-2.0",
  "CC-BY-3.0",
  "CC-BY-4.0",
]);

const FORBIDDEN_VM_LICENSE_RE = /\b(A?GPL|LGPL|MPL|SSPL|BUSL|CommonsClause|CC-BY-NC|NC)\b/i;
const FORBIDDEN_CARTRIDGE_LICENSE_RE = /\b(A?GPL|LGPL|SSPL|BUSL|CommonsClause|CC-BY-NC|NC)\b/i;

function splitSpdxTokens(spdx) {
  return spdx
    .replace(/[()]/g, " ")
    .split(/\s+(?:OR|AND|WITH)\s+/i)
    .map((t) => t.trim())
    .filter(Boolean);
}

function isStrictlyPermissiveSpdx(spdx) {
  if (typeof spdx !== "string" || !spdx.trim()) return false;
  if (FORBIDDEN_VM_LICENSE_RE.test(spdx)) return false;
  const tokens = splitSpdxTokens(spdx);
  return tokens.length > 0 && tokens.every((tok) => STRICTLY_PERMISSIVE_SPDX_TOKENS.has(tok));
}

function isCommercialSafeCartridgeSpdx(spdx) {
  if (typeof spdx !== "string" || !spdx.trim()) return false;
  if (FORBIDDEN_CARTRIDGE_LICENSE_RE.test(spdx)) return false;
  const tokens = splitSpdxTokens(spdx);
  return tokens.length > 0 && tokens.every((tok) => COMMERCIAL_SAFE_CARTRIDGE_SPDX_TOKENS.has(tok));
}

function listOnDiskRocAppSlugs() {
  const appsDir = join(ID_DIR, "apps");
  return readdirSync(appsDir, { withFileTypes: true })
    .filter((d) => d.isDirectory() && existsSync(join(appsDir, d.name, "app.toml")))
    .map((d) => d.name)
    .sort();
}

function countNonBlankRgbaPixels(rgba) {
  let count = 0;
  for (let i = 0; i + 3 < rgba.length; i += 4) {
    if (rgba[i] !== 0 || rgba[i + 1] !== 0 || rgba[i + 2] !== 0) {
      count += 1;
    }
  }
  return count;
}

function countDistinctRgbaColors(rgba) {
  const seen = new Set();
  for (let i = 0; i + 3 < rgba.length; i += 4) {
    const key = ((rgba[i] << 24) | (rgba[i + 1] << 16) | (rgba[i + 2] << 8) | rgba[i + 3]) >>> 0;
    seen.add(key);
    if (seen.size >= 16) break;
  }
  return seen.size;
}

function extractBalancedBlock(source, anchorRe, openChar = "{", closeChar = "}") {
  const match = anchorRe.exec(source);
  if (!match) return null;
  const searchFrom = match.index + match[0].length - (match[0].endsWith(openChar) ? 1 : 0);
  const openIdx = source.indexOf(openChar, searchFrom);
  if (openIdx < 0) return null;
  let depth = 0;
  let quote = null;
  for (let i = openIdx; i < source.length; i += 1) {
    const ch = source[i];
    if (quote) {
      if (ch === "\\") {
        i += 1;
        continue;
      }
      if (ch === quote) quote = null;
      continue;
    }
    if (ch === "'" || ch === '"' || ch === "`") {
      quote = ch;
      continue;
    }
    if (ch === openChar) depth += 1;
    else if (ch === closeChar) {
      depth -= 1;
      if (depth === 0) return source.slice(match.index, i + 1);
    }
  }
  return null;
}

// ---------------------------------------------------------------------------
// Clean-Room Hardware Probe Builders (Derived Strictly from Public Specs)
// ---------------------------------------------------------------------------

/**
 * Clean-room GBA ARM7TDMI ROM exercising Affine OBJ rendering (Mode 0, OBJ enabled,
 * 1D mapping, OAM entry 0 with attr0 bit 8 = affine enabled at (0,0), identity affine
 * matrix PA=0x0100, PB=0, PC=0, PD=0x0100, pure red 8x8 tile).
 */
function buildGbaAffineObjProbeRom({ colorBgr555 = 0x001f } = {}) {
  const rom = new Uint8Array(1024);
  const w32 = (off, v) => {
    rom[off] = v & 0xff;
    rom[off + 1] = (v >>> 8) & 0xff;
    rom[off + 2] = (v >>> 16) & 0xff;
    rom[off + 3] = (v >>> 24) & 0xff;
  };

  w32(0x000, 0xea00002e); // B 0x0C0
  rom[0xb2] = 0x96;
  let chk = 0;
  for (let i = 0xa0; i <= 0xbc; i += 1) chk = (chk - rom[i]) & 0xff;
  rom[0xbd] = (chk - 0x19) & 0xff;

  const col = colorBgr555 & 0x7fff;
  const colLo = col & 0xff;
  const colHi = (col >>> 8) & 0x7f;

  const insns = [
    // DISPCNT (0x04000000) = 0x1040 (Mode 0 + OBJ enable + 1D OBJ)
    0xe3a00301, // MOV R0, #0x04000000
    0xe3a01a01, // MOV R1, #0x1000
    0xe3811040, // ORR R1, R1, #0x40
    0xe1c010b0, // STRH R1, [R0, #0]

    // OBJ Palette 0 color 1 (0x05000202) = colorBgr555
    0xe3a00405, // MOV R0, #0x05000000
    0xe2800c02, // ADD R0, R0, #0x200 (rot=0xC -> 2 ROR 24 = 0x0200)
    0xe3a01000 | colLo,
    0xe3811c00 | colHi,
    0xe1c010b2, // STRH R1, [R0, #2]

    // OBJ VRAM tile 1 (0x06010020..0x0601003F) = 0x11111111 (all pixels color index 1)
    0xe3a00406, // MOV R0, #0x06000000
    0xe2800801, // ADD R0, R0, #0x10000
    0xe2800020, // ADD R0, R0, #0x20
    0xe3a01011, // MOV R1, #0x11
    0xe3811c11, // ORR R1, R1, #0x1100
    0xe3811811, // ORR R1, R1, #0x110000
    0xe3811411, // ORR R1, R1, #0x11000000
    0xe5801000, // STR R1, [R0, #0]
    0xe5801004, // STR R1, [R0, #4]
    0xe5801008, // STR R1, [R0, #8]
    0xe580100c, // STR R1, [R0, #12]
    0xe5801010, // STR R1, [R0, #16]
    0xe5801014, // STR R1, [R0, #20]
    0xe5801018, // STR R1, [R0, #24]
    0xe580101c, // STR R1, [R0, #28]

    // OAM (0x07000000): Entry 0 = Affine OBJ at (0,0), 8x8, tile 1, affine group 0
    // attr0 = 0x0100, attr1 = 0x0000, attr2 = 0x0001
    // Affine matrix 0: PA(off 6)=0x0100, PB(off 14)=0, PC(off 22)=0, PD(off 30)=0x0100
    0xe3a00407, // MOV R0, #0x07000000
    0xe3a01c01, // MOV R1, #0x0100
    0xe1c010b0, // STRH R1, [R0, #0]  (attr0 = 0x0100)
    0xe3a02000, // MOV R2, #0
    0xe1c020b2, // STRH R2, [R0, #2]  (attr1 = 0x0000)
    0xe3a03001, // MOV R3, #1
    0xe1c030b4, // STRH R3, [R0, #4]  (attr2 = 0x0001)
    0xe1c010b6, // STRH R1, [R0, #6]  (PA = 0x0100)
    0xe1c020be, // STRH R2, [R0, #14] (PB = 0x0000)
    0xe1c021b6, // STRH R2, [R0, #22] (PC = 0x0000)
    0xe1c011be, // STRH R1, [R0, #30] (PD = 0x0100)

    // Hide remaining OAM entries 1..3 (attr0 = 0x0200 disabled) to keep clean scene
    0xe3a01c02, // MOV R1, #0x0200
    0xe1c010b8, // STRH R1, [R0, #8]
    0xe1c011b0, // STRH R1, [R0, #16]
    0xe1c011b8, // STRH R1, [R0, #24]

    0xeafffffe, // B .
  ];
  insns.forEach((word, idx) => w32(0x0c0 + idx * 4, word));
  return rom;
}

/**
 * Clean-room 32 KiB SNES LoROM probe exercising Mode 7 signed 16x8 hardware multiply
 * (`$211B` M7A = 0x0123 = 291, `$211C` M7B = 0x05 = 5 -> `$2134-$2136` = 1455 = 0x0005AF)
 * and OAM register writes, storing a CPU execution sentinel `0x5A` at WRAM `$000F` and
 * the 24-bit hardware multiply result at WRAM `$0010..$0012`.
 */
function buildSnesMode7MulProbeRom() {
  const rom = new Uint8Array(32768);
  const code = [
    0x78, // SEI
    0x18, 0xfb, // CLC; XCE (native mode)
    0xe2, 0x30, // SEP #$30 (8-bit A/X/Y)
    // Sentinel 0x5A -> WRAM $000F
    0xa9, 0x5a, 0x85, 0x0f,
    // Write M7A ($211B) = 0x0123 (291): low byte 0x23, then high byte 0x01
    0xa9, 0x23, 0x8d, 0x1b, 0x21,
    0xa9, 0x01, 0x8d, 0x1b, 0x21,
    // Write M7B ($211C) = 0x05 (5)
    0xa9, 0x05, 0x8d, 0x1c, 0x21,
    // Read 24-bit product from $2134/$2135/$2136 -> WRAM $0010..$0012
    0xad, 0x34, 0x21, 0x85, 0x10,
    0xad, 0x35, 0x21, 0x85, 0x11,
    0xad, 0x36, 0x21, 0x85, 0x12,
    // Exercise OAM address/data write ($2102/$2103/$2104) cleanly
    0xa9, 0x00, 0x8d, 0x02, 0x21,
    0xa9, 0x00, 0x8d, 0x03, 0x21,
    0xa9, 0x20, 0x8d, 0x04, 0x21,
    0xa9, 0x20, 0x8d, 0x04, 0x21,
    // Loop forever (BRA -2)
    0x80, 0xfe,
  ];
  rom.set(code, 0x0000); // LoROM $8000
  rom[0x0100] = 0x40; // RTI at $8100

  // Internal LoROM header at $7FC0..$7FFF
  const title = "SNES R8 MODE7 PROBE  ";
  for (let i = 0; i < 21; i += 1) rom[0x7fc0 + i] = title.charCodeAt(i);
  rom[0x7fd5] = 0x20; // LoROM SlowROM
  rom[0x7fd6] = 0x00; // ROM only
  rom[0x7fd7] = 0x05; // 32 KiB
  rom[0x7fd8] = 0x00;
  rom[0x7fd9] = 0x01; // NTSC
  rom[0x7fda] = 0x33;
  rom[0x7fdb] = 0x00;

  // Vectors: NMI = $8100, RESET = $8000
  rom[0x7fea] = 0x00; rom[0x7feb] = 0x81;
  rom[0x7ffa] = 0x00; rom[0x7ffb] = 0x81;
  rom[0x7ffc] = 0x00; rom[0x7ffd] = 0x80;

  // Recompute SNES LoROM checksum
  rom[0x7fdc] = 0xff; rom[0x7fdd] = 0xff;
  rom[0x7fde] = 0x00; rom[0x7fdf] = 0x00;
  let sum = 0;
  for (let i = 0; i < rom.length; i += 1) sum = (sum + rom[i]) & 0xffff;
  const comp = sum ^ 0xffff;
  rom[0x7fdc] = comp & 0xff;
  rom[0x7fdd] = (comp >>> 8) & 0xff;
  rom[0x7fde] = sum & 0xff;
  rom[0x7fdf] = (sum >>> 8) & 0xff;
  return rom;
}

/**
 * Clean-room Sega Genesis / Mega Drive 68000 ROM probe exercising Z80 bus arbitration
 * (`0xA11100` BUSREQ / `0xA11200` RESET):
 * 1) Asserts BUSREQ=0x0100, RESET=0x0100, reads byte `0xA11100` -> RAM `0x0010` (word, low byte at `0x0011`; bit 0 should be 0 = bus granted to 68K).
 * 2) Releases BUSREQ=0x0000, keeps RESET=0x0100 (Z80 running), reads byte `0xA11100` -> RAM `0x0012` (word, low byte at `0x0013`; bit 0 MUST be 1 = Z80 owns bus!).
 * 3) Writes sentinel `0xA55A` to RAM `0x000E`.
 */
function buildGenesisZ80BusProbeRom() {
  const rom = new Uint8Array(4096);
  const dv = new DataView(rom.buffer);

  // 68K vectors
  dv.setUint32(0x0000, 0x00fffe00, false); // Initial SSP
  dv.setUint32(0x0004, 0x00000200, false); // Initial PC
  dv.setUint32(0x0078, 0x00000280, false); // VBlank IRQ autovector

  const writeAscii = (off, str, len) => {
    for (let i = 0; i < len; i += 1) {
      rom[off + i] = i < str.length ? str.charCodeAt(i) & 0x7f : 0x20;
    }
  };
  writeAscii(0x0100, "SEGA MEGA DRIVE ", 16);
  writeAscii(0x0110, "(C)DT   2026.DEC", 16);
  writeAscii(0x0120, "GENESIS R8 Z80 BUS ARBITRATION PROBE", 48);
  writeAscii(0x0150, "GENESIS R8 Z80 BUS ARBITRATION PROBE", 48);
  writeAscii(0x0180, "GM 00000008-00", 14);
  writeAscii(0x0190, "J               ", 16);
  dv.setUint32(0x01a0, 0x00000000, false);
  dv.setUint32(0x01a4, rom.length - 1, false);
  dv.setUint32(0x01a8, 0x00ff0000, false);
  dv.setUint32(0x01ac, 0x00ffffff, false);

  let pos = 0x0200;
  const w16 = (v) => {
    dv.setUint16(pos, v & 0xffff, false);
    pos += 2;
  };
  const w32 = (v) => {
    dv.setUint32(pos, v >>> 0, false);
    pos += 4;
  };

  // A2 = 0x00FF0000 (68K RAM), A3 = 0x00A11100 (Z80 BUSREQ), A4 = 0x00A11200 (Z80 RESET)
  w16(0x247c); w32(0x00ff0000); // MOVEA.L #0x00FF0000, A2
  w16(0x267c); w32(0x00a11100); // MOVEA.L #0x00A11100, A3
  w16(0x287c); w32(0x00a11200); // MOVEA.L #0x00A11200, A4

  // Phase 1: BUSREQ = 0x0100 (request), RESET = 0x0100 (run) -> 68K holds bus (bit 0 == 0)
  w16(0x36bc); w16(0x0100); // MOVE.W #0x0100, (A3)
  w16(0x38bc); w16(0x0100); // MOVE.W #0x0100, (A4)
  w16(0x7000); // MOVEQ #0, D0
  w16(0x1039); w32(0x00a11100); // MOVE.B (0x00A11100).L, D0
  w16(0x3540); w16(0x0010); // MOVE.W D0, 0x0010(A2)

  // Phase 2: BUSREQ = 0x0000 (release), RESET = 0x0100 (deassert reset -> Z80 running, bit 0 == 1)
  w16(0x36bc); w16(0x0000); // MOVE.W #0x0000, (A3)
  w16(0x38bc); w16(0x0100); // MOVE.W #0x0100, (A4)
  w16(0x7200); // MOVEQ #0, D1
  w16(0x1239); w32(0x00a11100); // MOVE.B (0x00A11100).L, D1
  w16(0x3541); w16(0x0012); // MOVE.W D1, 0x0012(A2)

  // Write CPU sentinel 0xA55A to 0x000E(A2)
  w16(0x357c); w16(0xa55a); w16(0x000e); // MOVE.W #0xA55A, 0x000E(A2)

  // Infinite loop: BRA.S -2
  w16(0x60fe);

  // VBlank RTE at 0x0280
  dv.setUint16(0x0280, 0x4e73, false);

  // Standard Sega header checksum (words from 0x0200..EOF)
  let sum = 0;
  for (let i = 0x0200; i < rom.length; i += 2) {
    sum = (sum + dv.getUint16(i, false)) & 0xffff;
  }
  dv.setUint16(0x018e, sum, false);
  return rom;
}

/**
 * Clean-room PS-X EXE probe exercising GTE COP2 (`MTC2`/`MFC2` on VXY0) and
 * DMA Ch6 OTC (`0x1F8010E0..0x1F8010E8` reverse ordering table clear).
 * Writes CPU sentinel `0x50535838` to RAM `0x18000`, GTE round-trip `0x00200010` to `0x18004`,
 * and triggers 4-word OTC clear at `0x1900C -> 0x19000` (terminator `0x00FFFFFF`).
 */
function buildPsxGteOtcProbeExe() {
  const LOAD_ADDR = 0x80010000;
  const HEADER_SIZE = 2048;
  const words = [];

  const iType = (op, rs, rt, imm) =>
    (((op & 0x3f) << 26) | ((rs & 0x1f) << 21) | ((rt & 0x1f) << 16) | (imm & 0xffff)) >>> 0;
  const jType = (op, addr) => (((op & 0x3f) << 26) | ((addr >>> 2) & 0x03ffffff)) >>> 0;
  const lui = (rt, imm) => iType(0x0f, 0, rt, imm);
  const ori = (rt, rs, imm) => iType(0x0d, rs, rt, imm);
  const sw = (rt, off, rs) => iType(0x2b, rs, rt, off);
  const mtc0 = (rt, rd) => ((0x10 << 26) | (0x04 << 21) | ((rt & 0x1f) << 16) | ((rd & 0x1f) << 11)) >>> 0;
  const mtc2 = (rt, rd) => ((0x12 << 26) | (0x04 << 21) | ((rt & 0x1f) << 16) | ((rd & 0x1f) << 11)) >>> 0;
  const mfc2 = (rt, rd) => ((0x12 << 26) | (0x00 << 21) | ((rt & 0x1f) << 16) | ((rd & 0x1f) << 11)) >>> 0;
  const li = (rt, val) => {
    const u = val >>> 0;
    const hi = (u >>> 16) & 0xffff;
    const lo = u & 0xffff;
    if (hi === 0) words.push(ori(rt, 0, lo));
    else if (lo === 0) words.push(lui(rt, hi));
    else {
      words.push(lui(rt, hi));
      words.push(ori(rt, rt, lo));
    }
  };

  const T0 = 8, T1 = 9, S0 = 16, S1 = 17;
  li(S0, 0x1f800000); // I/O base
  li(S1, 0x80018000); // RAM probe output struct

  // 1) Sentinel "PSX8" (0x50535838) -> RAM 0x18000
  li(T0, 0x50535838);
  words.push(sw(T0, 0, S1));

  // 2) Enable COP2 (CU2 = bit 30) in CP0 Status ($12) + GTE MTC2/MFC2 round-trip on VXY0 ($0)
  words.push(lui(T0, 0x4000));
  words.push(mtc0(T0, 12));
  words.push(0); // nop
  li(T0, 0x00200010);
  words.push(mtc2(T0, 0));
  words.push(0); // nop
  words.push(mfc2(T1, 0));
  words.push(0); // nop
  words.push(sw(T1, 4, S1)); // RAM 0x18004

  // 3) DMA Ch6 OTC: enable Ch6 in DPCR (0x1F8010F0), clear 4-word OT at 0x1900C..0x19000
  li(T0, 0x08000000);
  words.push(sw(T0, 0x10f0, S0)); // DPCR
  li(T0, 0x0001900c);
  words.push(sw(T0, 0x10e0, S0)); // D6_MADR
  li(T0, 0x00000004);
  words.push(sw(T0, 0x10e4, S0)); // D6_BCR = 4 words
  li(T0, 0x11000002);
  words.push(sw(T0, 0x10e8, S0)); // D6_CHCR = reverse + start + trigger

  // 4) Spin cleanly
  const spinAddr = (LOAD_ADDR + words.length * 4) >>> 0;
  words.push(jType(0x02, spinAddr));
  words.push(0); // delay slot nop

  const codeBytes = words.length * 4;
  const exe = new Uint8Array(HEADER_SIZE + codeBytes);
  const dv = new DataView(exe.buffer);
  const magic = "PS-X EXE";
  for (let i = 0; i < magic.length; i += 1) exe[i] = magic.charCodeAt(i);
  dv.setUint32(0x10, LOAD_ADDR, true); // PC
  dv.setUint32(0x14, 0x80020000, true); // GP
  dv.setUint32(0x18, LOAD_ADDR, true); // load addr
  dv.setUint32(0x1c, codeBytes, true); // text size
  dv.setUint32(0x30, 0x801ffff0, true); // SP base
  dv.setUint32(0x34, 0, true);
  for (let i = 0; i < words.length; i += 1) {
    dv.setUint32(HEADER_SIZE + i * 4, words[i], true);
  }
  return exe;
}

/**
 * Clean-room N64 `.z64` big-endian probe exercising:
 * - COP1 FPU (`MTC1` / `ADD.S` / `MFC1`: 1.5f + 2.25f = 3.75f = 0x40700000 -> RDRAM 0x10004)
 * - RSP DMEM (`0xA4000000` read/write echo 0x12345678 -> RDRAM 0x10008)
 * - PI DMA (`0xA4600000` cart 0x10001800 -> RDRAM 0x00012000, copying 0xCAFEBABE)
 * Writes CPU sentinel `0x4E363438` ("N648") to RDRAM `0x10000`.
 */
function buildN64HardwareProbeZ64() {
  const ENTRY_PC = 0x80000400;
  const ROM_CODE_OFFSET = 0x1000;
  const rom = new Uint8Array(8192);
  const dv = new DataView(rom.buffer);

  // Big-endian .z64 header
  rom[0] = 0x80; rom[1] = 0x37; rom[2] = 0x12; rom[3] = 0x40;
  dv.setUint32(0x04, 0x0000000f, false);
  dv.setUint32(0x08, ENTRY_PC, false);
  dv.setUint32(0x0c, 0x00001444, false);
  const title = "N64 R8 HW PROBE     ";
  for (let i = 0; i < 20; i += 1) rom[0x20 + i] = title.charCodeAt(i);
  rom[0x3b] = 0x4e; rom[0x3c] = 0x48; rom[0x3d] = 0x42; rom[0x3e] = 0x45;

  // Cart ROM payload at 0x1800 (cart addr 0x10001800) for PI DMA verification
  dv.setUint32(0x1800, 0xcafebabe, false);
  dv.setUint32(0x1804, 0xfeedface, false);

  const words = [];
  const iType = (op, rs, rt, imm) =>
    (((op & 0x3f) << 26) | ((rs & 0x1f) << 21) | ((rt & 0x1f) << 16) | (imm & 0xffff)) >>> 0;
  const jType = (op, addr) => (((op & 0x3f) << 26) | ((addr >>> 2) & 0x03ffffff)) >>> 0;
  const lui = (rt, imm) => iType(0x0f, 0, rt, imm);
  const ori = (rt, rs, imm) => iType(0x0d, rs, rt, imm);
  const lw = (rt, off, rs) => iType(0x23, rs, rt, off);
  const sw = (rt, off, rs) => iType(0x2b, rs, rt, off);
  const mtc0 = (rt, rd) => ((0x10 << 26) | (0x04 << 21) | ((rt & 0x1f) << 16) | ((rd & 0x1f) << 11)) >>> 0;
  const mtc1 = (rt, fs) => ((0x11 << 26) | (0x04 << 21) | ((rt & 0x1f) << 16) | ((fs & 0x1f) << 11)) >>> 0;
  const mfc1 = (rt, fs) => ((0x11 << 26) | (0x00 << 21) | ((rt & 0x1f) << 16) | ((fs & 0x1f) << 11)) >>> 0;
  const addS = (fd, fs, ft) =>
    ((0x11 << 26) | (0x10 << 21) | ((ft & 0x1f) << 16) | ((fs & 0x1f) << 11) | ((fd & 0x1f) << 6) | 0x00) >>> 0;

  const li32 = (rt, val) => {
    const u = val >>> 0;
    const hi = (u >>> 16) & 0xffff;
    const lo = u & 0xffff;
    if (hi === 0) words.push(ori(rt, 0, lo));
    else if (lo === 0) words.push(lui(rt, hi));
    else {
      words.push(lui(rt, hi));
      words.push(ori(rt, rt, lo));
    }
  };

  const T0 = 8, T1 = 9, T2 = 10, T3 = 11, T4 = 12, S0 = 16, S1 = 17, S2 = 18;
  li32(S0, 0x80010000); // Output struct in RDRAM

  // 1) Sentinel "N648" (0x4E363438) -> RDRAM 0x10000
  li32(T0, 0x4e363438);
  words.push(sw(T0, 0, S0));

  // 2) COP1 FPU: enable CU1 (bit 29) in CP0 Status ($12), compute 1.5f + 2.25f = 3.75f
  words.push(lui(T0, 0x2000));
  words.push(mtc0(T0, 12));
  words.push(0); // nop
  li32(T0, 0x3fc00000); // 1.5f
  words.push(mtc1(T0, 2)); // $f2
  li32(T1, 0x40100000); // 2.25f
  words.push(mtc1(T1, 4)); // $f4
  words.push(0); // nop
  words.push(addS(6, 2, 4)); // $f6 = $f2 + $f4 = 3.75f (0x40700000)
  words.push(mfc1(T2, 6));
  words.push(0); // nop
  words.push(sw(T2, 4, S0)); // RDRAM 0x10004

  // 3) RSP DMEM (0xA4000000) read/write round-trip
  li32(S1, 0xa4000000);
  li32(T3, 0x12345678);
  words.push(sw(T3, 0, S1));
  words.push(lw(T4, 0, S1));
  words.push(sw(T4, 8, S0)); // RDRAM 0x10008

  // 4) PI DMA (0xA4600000): copy 16 bytes from cart 0x10001800 -> RDRAM 0x00012000
  li32(S2, 0xa4600000);
  li32(T0, 0x00012000);
  words.push(sw(T0, 0, S2)); // PI_DRAM_ADDR
  li32(T0, 0x10001800);
  words.push(sw(T0, 4, S2)); // PI_CART_ADDR
  words.push(ori(T0, 0, 15));
  words.push(sw(T0, 12, S2)); // PI_WR_LEN = 15 (16 bytes)

  // 5) Spin cleanly
  const spinPc = (ENTRY_PC + words.length * 4) >>> 0;
  words.push(jType(0x02, spinPc));
  words.push(0); // delay slot nop

  for (let i = 0; i < words.length; i += 1) {
    dv.setUint32(ROM_CODE_OFFSET + i * 4, words[i], false);
  }
  return rom;
}

// ===========================================================================
// 1. Finding #7 + Pass-1 C3: Retro Console Zig Cores Completeness (All 7 + SHAs)
// ===========================================================================

test("F7/C3 — NES core supports Mappers 1 (MMC1), 4 (MMC3+IRQ), 7 (AxROM) with verified bank switching, RGBA & save/load round-trip", async () => {
  for (const [mapper, label] of [[1, "MMC1"], [4, "MMC3"], [7, "AxROM"]]) {
    const adapter = await createSystemAdapter("nes");
    try {
      const rom = buildMinimalNesRom(mapper);
      const loadRes = await adapter.load(rom, { title: `r8-nes-m${mapper}.nes` });
      assert.notEqual(
        loadRes?.code,
        "unsupported_mapper",
        `NES Mapper ${mapper} (${label}) must be supported (got ${JSON.stringify(loadRes)})`,
      );
      assert.equal(
        loadRes?.ok,
        true,
        `NES Mapper ${mapper} (${label}) load failed: ${JSON.stringify(loadRes)}`,
      );

      for (let i = 0; i < 4; i += 1) {
        const step = adapter.runFrame();
        assert.notEqual(step?.ok, false, `NES Mapper ${mapper} runFrame #${i + 1} failed`);
      }

      // Verify real 6502 execution, initial bank 0 read, and actual PRG bank switch via NES WRAM
      const readNesByte = (addr) => {
        const buf = adapter.readMemory(addr, 1);
        assert.ok(
          buf instanceof Uint8Array && buf.length >= 1,
          `NES Mapper ${mapper} (${label}) readMemory(0x${addr.toString(16)}) must return a byte`,
        );
        return buf[0];
      };
      const cpuSentinel = readNesByte(NES_PROBE_CONSTANTS.CPU_SENTINEL_ADDR);
      const bank0Marker = readNesByte(NES_PROBE_CONSTANTS.BANK0_CHECK_ADDR);
      const switchedMarker = readNesByte(NES_PROBE_CONSTANTS.BANK_MARKER_ADDR);
      const expectedSwitched = NES_PROBE_CONSTANTS.MAPPER_EXPECTED_MARKERS[mapper];

      assert.equal(
        cpuSentinel,
        NES_PROBE_CONSTANTS.CPU_SENTINEL_VALUE,
        `NES Mapper ${mapper} (${label}) CPU sentinel at 0x${NES_PROBE_CONSTANTS.CPU_SENTINEL_ADDR.toString(16)} must be 0x${NES_PROBE_CONSTANTS.CPU_SENTINEL_VALUE.toString(16)}, got 0x${cpuSentinel.toString(16)}`,
      );
      assert.equal(
        bank0Marker,
        NES_PROBE_CONSTANTS.BANK0_MARKER,
        `NES Mapper ${mapper} (${label}) initial bank 0 marker at 0x${NES_PROBE_CONSTANTS.BANK0_CHECK_ADDR.toString(16)} must be 0x${NES_PROBE_CONSTANTS.BANK0_MARKER.toString(16)}, got 0x${bank0Marker.toString(16)}`,
      );
      assert.equal(
        switchedMarker,
        expectedSwitched,
        `NES Mapper ${mapper} (${label}) switched PRG bank marker at 0x${NES_PROBE_CONSTANTS.BANK_MARKER_ADDR.toString(16)} must be 0x${expectedSwitched.toString(16)} (proving real bank switching), got 0x${switchedMarker.toString(16)}`,
      );

      if (mapper === 4) {
        const irqMarker = readNesByte(NES_PROBE_CONSTANTS.MMC3_IRQ_MARKER_ADDR);
        const irqCount = readNesByte(NES_PROBE_CONSTANTS.MMC3_IRQ_COUNT_ADDR);
        assert.equal(
          irqMarker,
          NES_PROBE_CONSTANTS.MMC3_IRQ_EXPECTED,
          `NES Mapper 4 (MMC3) scanline IRQ marker at 0x${NES_PROBE_CONSTANTS.MMC3_IRQ_MARKER_ADDR.toString(16)} must be 0x${NES_PROBE_CONSTANTS.MMC3_IRQ_EXPECTED.toString(16)}, got 0x${irqMarker.toString(16)}`,
        );
        assert.ok(
          irqCount >= 1,
          `NES Mapper 4 (MMC3) scanline IRQ count at 0x${NES_PROBE_CONSTANTS.MMC3_IRQ_COUNT_ADDR.toString(16)} must be >= 1, got ${irqCount}`,
        );
      }

      const frame = adapter.getFrame();
      assert.equal(frame.width, 256, `NES Mapper ${mapper} frame width must be 256`);
      assert.equal(frame.height, 240, `NES Mapper ${mapper} frame height must be 240`);
      assert.equal(frame.rgba.byteLength, 256 * 240 * 4, `NES Mapper ${mapper} RGBA length mismatch`);

      const snap = adapter.snapshot();
      assert.equal(snap?.ok, true, `NES Mapper ${mapper} snapshot must succeed`);
      assert.ok(snap.envelope, `NES Mapper ${mapper} snapshot must return an envelope`);
      adapter.runFrame();
      const restored = adapter.restore(snap.envelope);
      assert.equal(restored?.ok, true, `NES Mapper ${mapper} restore round-trip failed`);
      const frameAfterRestore = adapter.getFrame();
      assert.equal(
        sha256Hex(frameAfterRestore.rgba),
        sha256Hex(frame.rgba),
        `NES Mapper ${mapper} snapshot/restore must reproduce identical RGBA frame`,
      );
    } finally {
      adapter.eject?.();
    }
  }

  // Fail-closed check: genuinely unsupported mapper (99) must still be rejected cleanly
  const badAdapter = await createSystemAdapter("nes");
  try {
    let rejected = false;
    try {
      const badRes = await badAdapter.load(buildMinimalNesRom(99), { title: "unsupported-m99.nes" });
      rejected = badRes?.ok === false;
    } catch {
      rejected = true;
    }
    assert.equal(rejected, true, "NES adapter must reject unsupported Mapper 99 fail-closed");
  } finally {
    badAdapter.eject?.();
  }
});

test("F7/C3 — DOS core executes valid MZ .EXE, renders Mode 03h text, runs sandboxed INT 21h FS, and registers .exe", async () => {
  const regMod = await requireModule("platforms/system-registry.mjs", ["defaultRegistry"]);
  const dosDesc = regMod.defaultRegistry.get("dos");
  assert.ok(dosDesc, "dos descriptor must exist in system-registry.mjs");
  const exts = dosDesc.cartridge?.extensions ?? dosDesc.extensions ?? [];
  assert.ok(
    exts.includes(".exe"),
    `dos system-registry descriptor must include ".exe" in extensions (got: ${JSON.stringify(exts)})`,
  );

  const adapter = await createSystemAdapter("dos");
  try {
    const mzExe = buildValidMzExe({ message: "R8OK" });
    let loadRes;
    try {
      loadRes = await adapter.load(mzExe, { title: "r8-probe.exe" });
    } catch (err) {
      assert.fail(`DOS MZ .EXE threw instead of loading cleanly: ${err?.message || err}`);
    }
    assert.equal(
      loadRes?.ok,
      true,
      `DOS MZ .EXE must load cleanly (not ERR_UNSUPPORTED_MZ_EXE); got ${JSON.stringify(loadRes)}`,
    );

    for (let i = 0; i < 4; i += 1) {
      adapter.runFrame();
    }

    // Verify sandboxed INT 21h did NOT touch host filesystem
    assert.equal(
      existsSync(resolve(process.cwd(), "TEST.TXT")),
      false,
      "DOS INT 21h file creation must be strictly sandboxed and never touch host CWD",
    );

    // Verify 8086 entry execution, MZ segment relocation #0, and sandboxed INT 21h virtual FS round-trip
    const readDosByte = (addr) => {
      const buf = adapter.readMemory(addr, 1);
      assert.ok(
        buf instanceof Uint8Array && buf.length >= 1,
        `DOS readMemory(0x${addr.toString(16)}) must return a byte`,
      );
      return buf[0];
    };
    const dosCpuSentinel = readDosByte(DOS_PROBE_CONSTANTS.CPU_SENTINEL_ADDR);
    const dosRelocOk = readDosByte(DOS_PROBE_CONSTANTS.RELOC_OK_ADDR);
    const dosFsOk = readDosByte(DOS_PROBE_CONSTANTS.FS_OK_ADDR);
    const dosFsLen = readDosByte(DOS_PROBE_CONSTANTS.FS_LEN_ADDR);
    const dosReadbackBytes = adapter.readMemory(DOS_PROBE_CONSTANTS.FS_READBACK_ADDR, 4);
    const dosReadbackText = new TextDecoder().decode(dosReadbackBytes);

    assert.equal(
      dosCpuSentinel,
      DOS_PROBE_CONSTANTS.CPU_SENTINEL_VALUE,
      `DOS MZ .EXE CPU sentinel at 0x${DOS_PROBE_CONSTANTS.CPU_SENTINEL_ADDR.toString(16)} must be 0x${DOS_PROBE_CONSTANTS.CPU_SENTINEL_VALUE.toString(16)}, got 0x${dosCpuSentinel.toString(16)}`,
    );
    assert.equal(
      dosRelocOk,
      DOS_PROBE_CONSTANTS.RELOC_OK_VALUE,
      `DOS MZ .EXE relocation sentinel at 0x${DOS_PROBE_CONSTANTS.RELOC_OK_ADDR.toString(16)} must be 0x${DOS_PROBE_CONSTANTS.RELOC_OK_VALUE.toString(16)} (proving MZ relocation #0 was applied), got 0x${dosRelocOk.toString(16)}`,
    );
    assert.equal(
      dosFsOk,
      DOS_PROBE_CONSTANTS.FS_OK_VALUE,
      `DOS INT 21h sandboxed FS sentinel at 0x${DOS_PROBE_CONSTANTS.FS_OK_ADDR.toString(16)} must be 0x${DOS_PROBE_CONSTANTS.FS_OK_VALUE.toString(16)} (proving 3Ch/40h/3Eh/3Dh/3Fh round-trip succeeded), got 0x${dosFsOk.toString(16)}`,
    );
    assert.equal(
      dosFsLen,
      4,
      `DOS INT 21h AH=3Fh read count at 0x${DOS_PROBE_CONSTANTS.FS_LEN_ADDR.toString(16)} must equal 4, got ${dosFsLen}`,
    );
    assert.equal(
      dosReadbackText,
      "R8OK",
      `DOS INT 21h virtual FS readback at 0x${DOS_PROBE_CONSTANTS.FS_READBACK_ADDR.toString(16)}.. must decode to "R8OK", got ${JSON.stringify(dosReadbackText)}`,
    );

    // Verify Mode 03h text rendered visible non-blank pixels into 320x200 RGBA
    const frame = adapter.getFrame();
    assert.equal(frame.width, 320, "DOS RGBA frame width must be 320");
    assert.equal(frame.height, 200, "DOS RGBA frame height must be 200");
    assert.equal(frame.rgba.byteLength, 320 * 200 * 4);
    assert.ok(
      countNonBlankRgbaPixels(frame.rgba) > 10,
      "DOS Mode 03h MZ .EXE printing 'R8OK' must render visible non-blank text pixels",
    );
    assert.ok(
      countDistinctRgbaColors(frame.rgba) >= 2,
      "DOS Mode 03h frame must contain at least foreground + background colors",
    );

    // Verify VGA text buffer at physical 0xB8000 contains printed 'R8OK' characters
    const textMem = adapter.readMemory(DOS_PROBE_CONSTANTS.VGA_TEXT_ADDR, 16);
    const printedChars = [textMem[0], textMem[2], textMem[4], textMem[6]]
      .map((c) => String.fromCharCode(c))
      .join("");
    assert.equal(
      printedChars,
      "R8OK",
      `Expected VGA text buffer at 0xB8000 to contain "R8OK", got ${JSON.stringify(printedChars)}`,
    );

    // Verify save/load round-trip
    const snap = adapter.snapshot();
    assert.equal(snap?.ok, true, "DOS snapshot must succeed");
    const restored = adapter.restore(snap.envelope);
    assert.equal(restored?.ok, true, "DOS restore round-trip failed");
  } finally {
    adapter.eject?.();
  }

  // Fail-closed check: corrupt MZ .EXE must be rejected
  const corruptAdapter = await createSystemAdapter("dos");
  try {
    let rejected = false;
    try {
      const bad = await corruptAdapter.load(buildCorruptMzExe(), { title: "corrupt.exe" });
      rejected = bad?.ok === false;
    } catch {
      rejected = true;
    }
    assert.equal(rejected, true, "DOS adapter must reject corrupt/truncated MZ .EXE fail-closed");
  } finally {
    corruptAdapter.eject?.();
  }
});

test("F7/C3 — GBA core renders Mode 5 BGR555 bitmap and Affine OBJ sprites cleanly", async () => {
  // 1) Mode 5 (160x128 BGR555 bitmap)
  const mode5Adapter = await createSystemAdapter("gba");
  try {
    const rom = buildMinimalGbaMode5Rom({ colorBgr555: 0x001f });
    const loadRes = await mode5Adapter.load(rom, { title: "r8-mode5.gba" });
    assert.equal(loadRes?.ok, true, `GBA Mode 5 ROM failed to load: ${JSON.stringify(loadRes)}`);
    for (let i = 0; i < 3; i += 1) mode5Adapter.runFrame();

    const frame = mode5Adapter.getFrame();
    assert.equal(frame.width, 240);
    assert.equal(frame.height, 160);
    assert.equal(frame.rgba.byteLength, 240 * 160 * 4);
    const [r, g, b] = [frame.rgba[0], frame.rgba[1], frame.rgba[2]];
    assert.ok(
      r >= 240 && g === 0 && b === 0,
      `GBA Mode 5 top-left pixel must be pure red (R>=240, G=0, B=0); got RGB(${r},${g},${b})`,
    );
  } finally {
    mode5Adapter.eject?.();
  }

  // 2) Affine OBJ rendering (OAM attr0 bit 8 = 0x0100 with identity matrix)
  const affineAdapter = await createSystemAdapter("gba");
  try {
    const affineRom = buildGbaAffineObjProbeRom({ colorBgr555: 0x001f });
    const loadRes = await affineAdapter.load(affineRom, { title: "r8-affine-obj.gba" });
    assert.equal(loadRes?.ok, true, `GBA Affine OBJ ROM failed to load: ${JSON.stringify(loadRes)}`);
    for (let i = 0; i < 3; i += 1) affineAdapter.runFrame();

    const frame = affineAdapter.getFrame();
    const [r, g, b] = [frame.rgba[0], frame.rgba[1], frame.rgba[2]];
    assert.ok(
      r >= 240 && g === 0 && b === 0,
      `GBA Affine OBJ sprite at (0,0) must render red (R>=240, G=0, B=0); got RGB(${r},${g},${b})`,
    );
  } finally {
    affineAdapter.eject?.();
  }
});

test("F7/C3 — SNES core runs fixture + Mode 7 hardware multiply ($211B/$211C -> $2134-$2136)", async () => {
  // 1) Positive fixture load, render, and save/load state
  const fixAdapter = await createSystemAdapter("snes");
  try {
    const fixRes = await fixAdapter.load(loadFixtureBytes(POSITIVE_FIXTURES.snes), { title: "homebrew.sfc" });
    assert.equal(fixRes?.ok, true);
    for (let i = 0; i < 3; i += 1) fixAdapter.runFrame();
    const frame = fixAdapter.getFrame();
    assert.equal(frame.width, 256);
    assert.equal(frame.height, 224);
    assert.ok(countDistinctRgbaColors(frame.rgba) >= 2, "SNES fixture must render non-flat frame");
    const snap = fixAdapter.snapshot();
    assert.equal(snap?.ok, true);
    assert.equal(fixAdapter.restore(snap.envelope)?.ok, true);
  } finally {
    fixAdapter.eject?.();
  }

  // 2) Hardware probe: Mode 7 16x8 signed multiply (291 * 5 = 1455 = 0x0005AF)
  const probeAdapter = await createSystemAdapter("snes");
  try {
    const probeRom = buildSnesMode7MulProbeRom();
    const res = await probeAdapter.load(probeRom, { title: "r8-mode7-probe.sfc" });
    assert.equal(res?.ok, true, `SNES Mode 7 probe ROM failed to load: ${JSON.stringify(res)}`);
    for (let i = 0; i < 2; i += 1) probeAdapter.runFrame();

    const wram = probeAdapter.readMemory(0x000f, 4);
    assert.equal(wram[0], 0x5a, "SNES 65816 CPU sentinel 0x5A must execute into WRAM $000F");
    const product = wram[1] | (wram[2] << 8) | (wram[3] << 16);
    assert.equal(
      product,
      1455,
      `SNES Mode 7 hardware multiply ($211B=0x0123 * $211C=0x05) at $2134-$2136 must equal 1455 (0x0005AF); got ${product} (0x${product.toString(16)})`,
    );
  } finally {
    probeAdapter.eject?.();
  }
});

test("F7/C3 — Genesis core runs fixture + Z80 0xA11100/0xA11200 bus arbitration probe", async () => {
  // 1) Positive fixture load, render, and save/load state
  const fixAdapter = await createSystemAdapter("genesis");
  try {
    const fixRes = await fixAdapter.load(loadFixtureBytes(POSITIVE_FIXTURES.genesis), { title: "homebrew.md" });
    assert.equal(fixRes?.ok, true);
    for (let i = 0; i < 3; i += 1) fixAdapter.runFrame();
    const frame = fixAdapter.getFrame();
    assert.equal(frame.width, 320);
    assert.equal(frame.height, 224);
    assert.ok(countDistinctRgbaColors(frame.rgba) >= 2, "Genesis fixture must render non-flat frame");
    const snap = fixAdapter.snapshot();
    assert.equal(snap?.ok, true);
    assert.equal(fixAdapter.restore(snap.envelope)?.ok, true);
  } finally {
    fixAdapter.eject?.();
  }

  // 2) Hardware probe: Z80 BUSREQ/RESET arbitration at 0xA11100 / 0xA11200
  const probeAdapter = await createSystemAdapter("genesis");
  try {
    const probeRom = buildGenesisZ80BusProbeRom();
    const res = await probeAdapter.load(probeRom, { title: "r8-z80-bus.md" });
    assert.equal(res?.ok, true, `Genesis Z80 probe ROM failed to load: ${JSON.stringify(res)}`);
    for (let i = 0; i < 2; i += 1) probeAdapter.runFrame();

    const ram = probeAdapter.readMemory(0x000e, 6);
    const sentinel = (ram[0] << 8) | ram[1];
    assert.equal(sentinel, 0xa55a, `Genesis 68K sentinel must equal 0xA55A, got 0x${sentinel.toString(16)}`);
    const busGrantedByte = ram[3];
    const z80RunningByte = ram[5];
    assert.equal(
      busGrantedByte & 0x01,
      0,
      `Genesis 0xA11100 bit 0 must be 0 when 68K holds BUSREQ (got 0x${busGrantedByte.toString(16)})`,
    );
    assert.equal(
      z80RunningByte & 0x01,
      1,
      `Genesis 0xA11100 bit 0 must be 1 when BUSREQ=0 and RESET=1 (Z80 running, not unconditionally 0x00; got 0x${z80RunningByte.toString(16)})`,
    );
  } finally {
    probeAdapter.eject?.();
  }
});

test("F7/C3 — PSX core runs fixture + GTE COP2 (MTC2/MFC2) & DMA Ch6 OTC hardware probe", async () => {
  // 1) Positive fixture load, render, and save/load state
  const fixAdapter = await createSystemAdapter("psx");
  try {
    const fixRes = await fixAdapter.load(loadFixtureBytes(POSITIVE_FIXTURES.psx), { title: "homebrew.exe" });
    assert.equal(fixRes?.ok, true);
    for (let i = 0; i < 3; i += 1) fixAdapter.runFrame();
    const frame = fixAdapter.getFrame();
    assert.equal(frame.width, 320);
    assert.equal(frame.height, 240);
    assert.ok(countDistinctRgbaColors(frame.rgba) >= 2, "PSX fixture must render non-flat frame");
    const snap = fixAdapter.snapshot();
    assert.equal(snap?.ok, true);
    assert.equal(fixAdapter.restore(snap.envelope)?.ok, true);
  } finally {
    fixAdapter.eject?.();
  }

  // 2) Hardware probe: GTE COP2 VXY0 round-trip + DMA Ch6 OTC reverse linked list
  const probeAdapter = await createSystemAdapter("psx");
  try {
    const probeExe = buildPsxGteOtcProbeExe();
    const res = await probeAdapter.load(probeExe, { title: "r8-gte-otc.exe" });
    assert.equal(res?.ok, true, `PSX GTE/OTC probe EXE failed to load: ${JSON.stringify(res)}`);
    for (let i = 0; i < 2; i += 1) probeAdapter.runFrame();

    const outMem = probeAdapter.readMemory(0x18000, 8);
    const outDv = new DataView(outMem.buffer, outMem.byteOffset, outMem.byteLength);
    const sentinel = outDv.getUint32(0, true);
    const gteReadback = outDv.getUint32(4, true);
    assert.equal(sentinel, 0x50535838, `PSX MIPS R3000A sentinel must be 0x50535838, got 0x${sentinel.toString(16)}`);
    assert.equal(
      gteReadback,
      0x00200010,
      `PSX GTE COP2 MTC2/MFC2 VXY0 readback must equal 0x00200010, got 0x${gteReadback.toString(16)}`,
    );

    const otcMem = probeAdapter.readMemory(0x19000, 16);
    const otcDv = new DataView(otcMem.buffer, otcMem.byteOffset, otcMem.byteLength);
    const otcTail = otcDv.getUint32(0, true);
    const otcHead = otcDv.getUint32(12, true);
    assert.equal(
      otcTail,
      0x00ffffff,
      `PSX DMA Ch6 OTC tail at 0x19000 must equal terminator 0x00FFFFFF, got 0x${otcTail.toString(16)}`,
    );
    assert.equal(
      otcHead,
      0x00019008,
      `PSX DMA Ch6 OTC head at 0x1900C must link to 0x00019008, got 0x${otcHead.toString(16)}`,
    );
  } finally {
    probeAdapter.eject?.();
  }
});

test("F7/C3 — N64 core runs fixture + COP1 FPU (ADD.S), RSP DMEM, and PI DMA hardware probe", async () => {
  // 1) Positive fixture load, render, and save/load state
  const fixAdapter = await createSystemAdapter("n64");
  try {
    const fixRes = await fixAdapter.load(loadFixtureBytes(POSITIVE_FIXTURES.n64), { title: "homebrew.z64" });
    assert.equal(fixRes?.ok, true);
    for (let i = 0; i < 3; i += 1) fixAdapter.runFrame();
    const frame = fixAdapter.getFrame();
    assert.equal(frame.width, 320);
    assert.equal(frame.height, 240);
    assert.ok(countDistinctRgbaColors(frame.rgba) >= 2, "N64 fixture must render non-flat frame");
    const snap = fixAdapter.snapshot();
    assert.equal(snap?.ok, true);
    assert.equal(fixAdapter.restore(snap.envelope)?.ok, true);
  } finally {
    fixAdapter.eject?.();
  }

  // 2) Hardware probe: COP1 ADD.S (1.5 + 2.25 = 3.75), RSP DMEM echo, PI DMA cart->RDRAM
  const probeAdapter = await createSystemAdapter("n64");
  try {
    const probeRom = buildN64HardwareProbeZ64();
    const res = await probeAdapter.load(probeRom, { title: "r8-hw-probe.z64" });
    assert.equal(res?.ok, true, `N64 hardware probe ROM failed to load: ${JSON.stringify(res)}`);
    for (let i = 0; i < 2; i += 1) probeAdapter.runFrame();

    const outMem = probeAdapter.readMemory(0x10000, 12);
    const outDv = new DataView(outMem.buffer, outMem.byteOffset, outMem.byteLength);
    const sentinel = outDv.getUint32(0, false);
    const fpuResult = outDv.getUint32(4, false);
    const dmemEcho = outDv.getUint32(8, false);
    assert.equal(sentinel, 0x4e363438, `N64 R4300i sentinel must be 0x4E363438, got 0x${sentinel.toString(16)}`);
    assert.equal(
      fpuResult,
      0x40700000,
      `N64 COP1 ADD.S (1.5f + 2.25f) must yield 0x40700000 (3.75f), got 0x${fpuResult.toString(16)}`,
    );
    assert.equal(
      dmemEcho,
      0x12345678,
      `N64 RSP DMEM (0xA4000000) read/write round-trip must yield 0x12345678, got 0x${dmemEcho.toString(16)}`,
    );

    const dmaMem = probeAdapter.readMemory(0x12000, 4);
    const dmaWord = new DataView(dmaMem.buffer, dmaMem.byteOffset, dmaMem.byteLength).getUint32(0, false);
    assert.equal(
      dmaWord,
      0xcafebabe,
      `N64 PI DMA (0xA4600000) must copy 0xCAFEBABE from cart 0x10001800 to RDRAM 0x12000, got 0x${dmaWord.toString(16)}`,
    );
  } finally {
    probeAdapter.eject?.();
  }
});

test("F7 — VM_CORE_SHA256_MAP matches actual on-disk SHA-256 of ALL 23 Zig WASM cores", async () => {
  const mod = await requireModule("src/vm-score-verifier.mjs", [
    "VM_CORE_SYSTEM_MAP",
    "VM_CORE_SHA256_MAP",
  ]);
  const systems = Object.keys(mod.VM_CORE_SYSTEM_MAP).sort();
  assert.equal(systems.length, 23, `Expected 23 Zig-backed VMs in VM_CORE_SYSTEM_MAP, got ${systems.length}`);

  const mismatches = [];
  for (const sysId of systems) {
    const relFromSrc = mod.VM_CORE_SYSTEM_MAP[sysId];
    const absPath = resolve(ID_EXPLORER_DIR, "src", relFromSrc);
    assert.ok(existsSync(absPath), `Missing .wasm binary for ${sysId}: ${absPath}`);
    const actualSha = sha256Hex(readFileSync(absPath));
    const expectedSha = mod.VM_CORE_SHA256_MAP[sysId];
    if (actualSha !== expectedSha) {
      mismatches.push(`${sysId}: pinned=${expectedSha} actual=${actualSha}`);
    }
  }
  assert.deepEqual(
    mismatches,
    [],
    `VM_CORE_SHA256_MAP out of sync with on-disk .wasm binaries:\n${mismatches.join("\n")}`,
  );
});

// ===========================================================================
// 2. Finding #12 + Pass-1 B4 & B6: 25/25 VM Vendoring & Pinned Registry/Notices
// ===========================================================================

test("F12/B6 — vendor_sources.json & vendor_lock.json cover ALL 25/25 VMs as strictly permissive mirrored kind='vm' sources", async () => {
  const sourcesDoc = readRepoJson("pkgs/id/scripts/vendor_sources.json");
  const lockDoc = readRepoJson("pkgs/id/scripts/vendor_lock.json");
  assert.ok(Array.isArray(sourcesDoc?.sources), "vendor_sources.json must have a sources array");
  assert.ok(lockDoc?.sources && typeof lockDoc.sources === "object", "vendor_lock.json must have a sources map");

  const vmSources = sourcesDoc.sources.filter((s) => s.kind === "vm");
  const coveredSystemIds = new Set();
  for (const src of vmSources) {
    if (typeof src.systemId === "string" && src.systemId !== "multi") {
      coveredSystemIds.add(src.systemId);
    }
    if (Array.isArray(src.systemIds)) {
      for (const sysId of src.systemIds) {
        if (typeof sysId === "string" && sysId && sysId !== "multi") {
          coveredSystemIds.add(sysId);
        }
      }
    }
  }
  const missingSystems = ALL_25_SYSTEMS.filter((sysId) => !coveredSystemIds.has(sysId));
  assert.deepEqual(
    missingSystems,
    [],
    `vendor_sources.json kind="vm" must cover ALL 25/25 systems; missing (${missingSystems.length}): ${missingSystems.join(", ")}`,
  );

  const violations = [];
  for (const src of vmSources) {
    if (!isStrictlyPermissiveSpdx(src.declaredSpdx)) {
      violations.push(`${src.id} (${src.systemId}): non-permissive declaredSpdx=${src.declaredSpdx}`);
    }
    if (src.copyleftFamily !== "none") {
      violations.push(`${src.id} (${src.systemId}): copyleftFamily=${src.copyleftFamily} (must be "none")`);
    }
    const locked = lockDoc.sources[src.id];
    if (!locked) {
      violations.push(`${src.id} (${src.systemId}): missing from vendor_lock.json`);
      continue;
    }
    if (locked.mirrored !== true) {
      violations.push(`${src.id}: vendor_lock.json mirrored=${locked.mirrored} (must be true)`);
    }
    if (!LOWER_SHA40_RE.test(String(locked.upstreamRevision || ""))) {
      violations.push(`${src.id}: invalid upstreamRevision=${locked.upstreamRevision}`);
    }
    if (!LOWER_SHA40_RE.test(String(locked.vendorRevision || ""))) {
      violations.push(`${src.id}: invalid vendorRevision=${locked.vendorRevision}`);
    }
    if (!isCommitPinnedGitHubTreeUrl(locked.upstreamUrl, locked.upstreamRevision)) {
      violations.push(`${src.id}: unpinned upstreamUrl=${locked.upstreamUrl}`);
    }
    if (!isCommitPinnedVendorUrl(locked.vendorUrl, locked.vendorRevision)) {
      violations.push(`${src.id}: unpinned vendorUrl=${locked.vendorUrl}`);
    }
  }

  assert.deepEqual(
    violations,
    [],
    `VM vendoring policy/lockfile violations (${violations.length}):\n${violations.join("\n")}`,
  );
});

test("F12/B4 — All 25/25 BUILTIN_SYSTEMS in system-registry.mjs have 40-char revision and commit-pinned upstreamUrl, vendorUrl, and licenseUrl", async () => {
  const regMod = await requireModule("platforms/system-registry.mjs", ["BUILTIN_SYSTEMS"]);
  assert.equal(regMod.BUILTIN_SYSTEMS.length, 25, "Expected exactly 25 BUILTIN_SYSTEMS");

  const errors = [];
  for (const desc of regMod.BUILTIN_SYSTEMS) {
    const lic = desc.license || {};
    const rev = lic.revision;
    if (!LOWER_SHA40_RE.test(String(rev || ""))) {
      errors.push(`${desc.systemId}: license.revision is not a 40-char lowercase SHA (${JSON.stringify(rev)})`);
      continue;
    }
    if (!isCommitPinnedGitHubTreeUrl(lic.upstreamUrl, rev)) {
      errors.push(`${desc.systemId}: license.upstreamUrl not commit-SHA pinned tree URL (${JSON.stringify(lic.upstreamUrl)})`);
    }
    if (!isCommitPinnedVendorUrl(lic.vendorUrl, rev)) {
      errors.push(`${desc.systemId}: license.vendorUrl not commit-SHA pinned vendor URL (${JSON.stringify(lic.vendorUrl)})`);
    }
    if (!isCommitPinnedGitHubBlobUrl(lic.licenseUrl, rev)) {
      errors.push(`${desc.systemId}: license.licenseUrl not commit-SHA pinned blob URL (${JSON.stringify(lic.licenseUrl)})`);
    }
  }

  assert.deepEqual(
    errors,
    [],
    `system-registry.mjs commit-pinning failures (${errors.length}):\n${errors.slice(0, 20).join("\n")}`,
  );
});

test("F12/B4 — All pkgs/id-explorer/platforms/notices/*.json manifests have 40-char revision and commit-pinned upstreamUrl & vendorUrl", async () => {
  const noticesDir = resolve(ID_EXPLORER_DIR, "platforms/notices");
  const jsonFiles = readdirSync(noticesDir)
    .filter((f) => f.endsWith(".json"))
    .sort();
  assert.ok(jsonFiles.length >= 20, `Expected >= 20 notice JSON files, got ${jsonFiles.length}`);

  const errors = [];
  for (const file of jsonFiles) {
    const manifest = readRepoJson(`pkgs/id-explorer/platforms/notices/${file}`);
    const rev = manifest.revision;
    if (!LOWER_SHA40_RE.test(String(rev || ""))) {
      errors.push(`${file}: revision is not a 40-char lowercase SHA (${JSON.stringify(rev)})`);
      continue;
    }
    if (!isCommitPinnedGitHubTreeUrl(manifest.upstreamUrl, rev)) {
      errors.push(`${file}: upstreamUrl not commit-SHA pinned tree URL (${JSON.stringify(manifest.upstreamUrl)})`);
    }
    if (!isCommitPinnedVendorUrl(manifest.vendorUrl, manifest.vendorRevision || rev)) {
      errors.push(`${file}: vendorUrl not commit-SHA pinned vendor URL (${JSON.stringify(manifest.vendorUrl)})`);
    }
  }

  assert.deepEqual(
    errors,
    [],
    `platforms/notices/*.json commit-pinning failures (${errors.length}):\n${errors.join("\n")}`,
  );
});

// ===========================================================================
// 3. Finding #13 + Pass-1 B1, B2, B3: Clickable Commit-Pinned licenseUrl & Re-Fire
// ===========================================================================

test("F13/B2 — 100% of packaged.json (>=388) and vendored-cartridges.json (>=1,393) entries populate commit-pinned licenseUrl", async () => {
  const packaged = readRepoJson("pkgs/id-explorer/src/packaged.json");
  const pkgEntries = Array.isArray(packaged)
    ? packaged
    : Array.isArray(packaged?.apps)
      ? packaged.apps
      : Object.values(packaged || {});
  assert.ok(pkgEntries.length >= 388, `Expected >= 388 packaged.json entries, got ${pkgEntries.length}`);

  const badPkg = [];
  for (const entry of pkgEntries) {
    if (!isCommitPinnedGitHubBlobUrl(entry?.licenseUrl, entry?.sourceCommit)) {
      badPkg.push(`${entry?.id ?? entry?.slug ?? "?"}: licenseUrl=${JSON.stringify(entry?.licenseUrl)}`);
    }
  }
  assert.deepEqual(
    badPkg,
    [],
    `packaged.json missing/unpinned licenseUrl (${badPkg.length}/${pkgEntries.length}): ${badPkg.slice(0, 5).join("; ")}`,
  );

  const vendored = readRepoJson("pkgs/id-explorer/src/vendored-cartridges.json");
  const cartEntries = Array.isArray(vendored)
    ? vendored
    : Array.isArray(vendored?.cartridges)
      ? vendored.cartridges
      : [];
  assert.ok(
    cartEntries.length >= 1393,
    `Expected >= 1,393 vendored-cartridges.json entries, got ${cartEntries.length}`,
  );

  const badCarts = [];
  for (const entry of cartEntries) {
    if (!isCommitPinnedGitHubBlobUrl(entry?.licenseUrl, entry?.upstreamRevision)) {
      badCarts.push(`${entry?.cartridgeId ?? "?"}: licenseUrl=${JSON.stringify(entry?.licenseUrl)}`);
    }
  }
  assert.deepEqual(
    badCarts,
    [],
    `vendored-cartridges.json missing/unpinned licenseUrl (${badCarts.length}/${cartEntries.length}): ${badCarts.slice(0, 5).join("; ")}`,
  );
});

test("F13/B2 — Store catalog seeds (>=418 visible listings via discoverCatalog & /try/store/api) populate commit-pinned licenseUrl on 100% of entries", async (t) => {
  const storeMod = await requireModule("src/store.mjs", [
    "discoverCatalog",
    "storeActor",
    "storeResponse",
  ]);
  const disc = storeMod.discoverCatalog({ includeFixtures: false });
  const discApps = Array.isArray(disc?.apps) ? disc.apps : [];
  assert.ok(
    discApps.length >= 418,
    `Expected >= 418 visible seeds from discoverCatalog({ includeFixtures: false }), got ${discApps.length}`,
  );

  const db = catalogDb();
  t.after(() => db.close());
  const actor = await storeMod.storeActor("issuer/r8-e2e", "r8@example.org", "r8@example.org");
  const res = await storeMod.storeResponse(new Request("https://id.test/try/store/api"), db, actor);
  assert.equal(res.status, 200, `GET /try/store/api returned status ${res.status}`);
  const payload = await res.json();
  const listings = Array.isArray(payload?.listings) ? payload.listings.filter((x) => !x.hidden) : [];
  assert.ok(
    listings.length >= 418,
    `Expected >= 418 visible listings from /try/store/api, got ${listings.length}`,
  );

  const missing = [];
  for (const item of listings) {
    if (!isCommitPinnedGitHubBlobUrl(item?.licenseUrl)) {
      missing.push(`${item?.id ?? "?"}: licenseUrl=${JSON.stringify(item?.licenseUrl)}`);
    }
  }
  assert.deepEqual(
    missing,
    [],
    `Store /try/store/api visible listings missing/unpinned licenseUrl (${missing.length}/${listings.length}): ${missing.slice(0, 5).join("; ")}`,
  );
});

test("F13/B2 — super/play.mjs and super/main.mjs propagate commit-pinned licenseUrl into cabinet listings and mountCabinetNotice", async () => {
  const playMod = await requireModule("super/play.mjs", ["catalog"]);
  const sampleSha = "a".repeat(40);
  const sampleLicenseUrl = `https://github.com/developing-today/code/blob/${sampleSha}/LICENSE-MIT`;

  const cat = playMod.catalog([
    {
      id: "r8-license-probe-game",
      title: "R8 License Probe",
      launch: "/try/player/?app=r8-license-probe-game",
      kind: "roc-world",
      category: "game",
      license: "MIT OR Apache-2.0",
      licenseUrl: sampleLicenseUrl,
    },
  ]);
  const found = cat.find((item) => item.id === "r8-license-probe-game");
  assert.ok(found, "Probe game must appear in super/play.mjs catalog()");
  assert.equal(
    found.licenseUrl,
    sampleLicenseUrl,
    `super/play.mjs catalog() dropped licenseUrl (CATALOG_META_FIELDS must include 'licenseUrl')`,
  );

  // Verify super/main.mjs forwards licenseUrl in listing hydration AND mountCabinetNotice
  const mainSrc = stripJsComments(readRepoText("pkgs/id-explorer/super/main.mjs"));
  const mountNoticeBlock = extractBalancedBlock(
    mainSrc,
    /\b(?:function\s+mountCabinetNotice\s*\(|(?:const|let|var)\s+mountCabinetNotice\s*=)/,
    "{",
    "}",
  );
  assert.ok(mountNoticeBlock, "Could not locate mountCabinetNotice in super/main.mjs");
  const showNoticeCall = extractBalancedBlock(
    mountNoticeBlock,
    /\bshowSuperFirstLoadNotice\s*\(/,
    "(",
    ")",
  );
  assert.ok(showNoticeCall, "Could not locate showSuperFirstLoadNotice(...) call inside mountCabinetNotice");
  assert.match(
    showNoticeCall,
    /\blicenseUrl\b/,
    "super/main.mjs mountCabinetNotice() must pass licenseUrl to showSuperFirstLoadNotice",
  );

  const catalogHydrationBlock = extractBalancedBlock(
    mainSrc,
    /\bfor\s*\(\s*(?:const|let|var)\s+entry\s+of\s+api\.catalog\s*\)/,
    "{",
    "}",
  );
  assert.ok(catalogHydrationBlock, "Could not locate api.catalog hydration loop in super/main.mjs");
  assert.match(
    catalogHydrationBlock,
    /\bentry\.licenseUrl\s*=|\bObject\.assign\s*\(\s*entry\b[\s\S]*\blicenseUrl\b/,
    "super/main.mjs listing hydration must assign licenseUrl onto api.catalog entries",
  );
  assert.match(
    catalogHydrationBlock,
    /\bmeta\??\.licenseUrl\b|\{[^}]*\blicenseUrl\b[^}]*\}\s*=\s*meta\b/,
    "super/main.mjs listing hydration must read licenseUrl from meta (e.g., meta?.licenseUrl or destructuring)",
  );
});

test("F13/B3 — system/system.mjs exports triggerFirstLoadNoticeForCurrentLoad, preserves licenseUrl in normalizers, and re-fires on switches", async () => {
  const sysMod = await requireModule("system/system.mjs", [
    "triggerFirstLoadNoticeForCurrentLoad",
    "normalizeVendoredCartridgeEntry",
    "normalizeRocAppEntry",
  ]);
  assert.equal(
    typeof sysMod.triggerFirstLoadNoticeForCurrentLoad,
    "function",
    "triggerFirstLoadNoticeForCurrentLoad must be an exported function",
  );

  const sha = "b".repeat(40);
  const pinnedLicenseUrl = `https://github.com/example-org/example-repo/blob/${sha}/LICENSE`;
  const pinnedUpstreamUrl = `https://github.com/example-org/example-repo/blob/${sha}/cart.p8`;
  const pinnedVendorUrl = `https://github.com/developing-today-vendored/example-repo/blob/${sha}/cart.p8`;

  const normCart = sysMod.normalizeVendoredCartridgeEntry(
    {
      cartridgeId: "pico8/r8-probe",
      systemId: "pico8",
      slug: "r8-probe",
      title: "R8 Probe Cart",
      author: "Clean-Room Author",
      spdx: "MIT",
      licenseFile: "LICENSE",
      licenseUrl: pinnedLicenseUrl,
      sha256: "c".repeat(64),
      upstreamRevision: sha,
      upstreamUrl: pinnedUpstreamUrl,
      vendorRevision: sha,
      vendorUrl: pinnedVendorUrl,
    },
    "pico8",
  );
  assert.equal(
    normCart?.licenseUrl,
    pinnedLicenseUrl,
    `normalizeVendoredCartridgeEntry must preserve commit-pinned licenseUrl (got ${JSON.stringify(normCart?.licenseUrl)})`,
  );

  const rocSha = "d".repeat(40);
  const rocLicenseUrl = `https://github.com/developing-today/code/blob/${rocSha}/LICENSE-MIT`;
  const rocSourceUrl = `https://github.com/developing-today/code/tree/${rocSha}/pkgs/id/apps/asteroids`;
  const normRoc = sysMod.normalizeRocAppEntry(
    {
      id: "asteroids",
      title: "Asteroids",
      license: "MIT OR Apache-2.0",
      licenseUrl: rocLicenseUrl,
      sourceUrl: rocSourceUrl,
      copyright: "Copyright developing.today LLC & contributors to the project.",
    },
    null,
  );
  assert.equal(
    normRoc?.licenseUrl,
    rocLicenseUrl,
    `normalizeRocAppEntry must preserve commit-pinned licenseUrl (got ${JSON.stringify(normRoc?.licenseUrl)})`,
  );

  // Verify triggerFirstLoadNoticeForCurrentLoad is wired into in-page switch/load handlers
  const sysSrc = stripJsComments(readRepoText("pkgs/id-explorer/system/system.mjs"));
  const callSites = sysSrc.match(/\btriggerFirstLoadNoticeForCurrentLoad\s*\(/g) ?? [];
  assert.ok(
    callSites.length >= 4,
    `Expected triggerFirstLoadNoticeForCurrentLoad(...) to be invoked across in-page cartridge/system/Roc/local switches (>=4 sites), found ${callSites.length}`,
  );
});

// ===========================================================================
// 4. Finding #14 + Pass-1 E6: Low-Count VMs, Wave 15, #28437 Crosswalk & #28451
// ===========================================================================

test("F14/E6 — Every one of all 25 VMs has >10 unique commercial-safe cartridges (and zzt, microw8, glulx each >= 15)", async () => {
  const vendored = readRepoJson("pkgs/id-explorer/src/vendored-cartridges.json");
  const carts = Array.isArray(vendored)
    ? vendored
    : Array.isArray(vendored?.cartridges)
      ? vendored.cartridges
      : [];
  assert.ok(carts.length >= 1393, `Expected >= 1,393 vendored cartridges, got ${carts.length}`);

  const seenIds = new Set();
  const duplicateIds = [];
  const forbiddenLicenses = [];
  const countsBySystem = new Map(ALL_25_SYSTEMS.map((s) => [s, 0]));

  for (const c of carts) {
    if (seenIds.has(c.cartridgeId)) {
      duplicateIds.push(c.cartridgeId);
    } else {
      seenIds.add(c.cartridgeId);
    }
    const spdx = c.spdx || c.license || "";
    if (!isCommercialSafeCartridgeSpdx(spdx)) {
      forbiddenLicenses.push(`${c.cartridgeId}: ${spdx}`);
    }
    if (countsBySystem.has(c.systemId)) {
      countsBySystem.set(c.systemId, countsBySystem.get(c.systemId) + 1);
    }
  }

  assert.deepEqual(duplicateIds, [], `Duplicate cartridgeIds found: ${duplicateIds.slice(0, 10).join(", ")}`);
  assert.deepEqual(
    forbiddenLicenses,
    [],
    `Non-permissive/commercial-unsafe cartridge licenses found: ${forbiddenLicenses.slice(0, 10).join(", ")}`,
  );

  const lowVms = [];
  for (const sysId of ALL_25_SYSTEMS) {
    const count = countsBySystem.get(sysId) ?? 0;
    const minRequired = sysId === "zzt" || sysId === "microw8" || sysId === "glulx" ? 15 : 11;
    if (count < minRequired) {
      lowVms.push(`${sysId}=${count} (required >=${minRequired})`);
    }
  }
  assert.deepEqual(
    lowVms,
    [],
    `Low-count VMs below R8 catalog thresholds: ${lowVms.join(", ")}`,
  );
});

test("F14/E6 — #28437 zero-loss crosswalk (>=1,413 entries), #28451 148 hardware targets, and Wave 15 pure-Roc games (>=392 apps)", async () => {
  // 1) Wave 15 on-disk pure-Roc apps growth beyond 387 baseline
  const slugs = listOnDiskRocAppSlugs();
  assert.ok(
    slugs.length >= 392,
    `Expected Wave 15 original pure-Roc games to lift pkgs/id/apps/*/app.toml count >= 392 (baseline 387), got ${slugs.length}`,
  );

  // 2) #28437 zero-loss crosswalk JSON
  const crosswalk = readRepoJson("doc/roc-arcade-program/catalog-crosswalk.json");
  const entries = Array.isArray(crosswalk)
    ? crosswalk
    : [
        ...(Array.isArray(crosswalk?.entries)
          ? crosswalk.entries
          : Array.isArray(crosswalk?.items)
            ? crosswalk.items
            : []),
        ...(Array.isArray(crosswalk?.tags) ? crosswalk.tags : []),
      ];
  const totalCount = Number(
    crosswalk?.summary?.total_entries ??
      crosswalk?.summary?.totalEntries ??
      crosswalk?.summary?.total ??
      crosswalk?.total ??
      crosswalk?.totalEntries ??
      entries.length,
  );
  assert.ok(
    totalCount >= 1413 && entries.length >= 1413,
    `catalog-crosswalk.json must classify all >=1,413 #28437 items (summary=${totalCount}, entries=${entries.length})`,
  );
  const unclassified = entries.filter((e) => {
    const bucket = String(e?.bucket ?? e?.classification ?? e?.status ?? "").trim().toLowerCase();
    return !bucket || bucket === "unclassified" || bucket === "unknown" || bucket === "missing";
  });
  assert.equal(
    unclassified.length,
    0,
    `catalog-crosswalk.json must have 0 unclassified entries, found ${unclassified.length}`,
  );

  // 3) #28451 148 hardware targets documentation
  const hwDoc = readRepoText("doc/roc-arcade-program/platforms/HARDWARE_TARGETS.md");
  const tableRows = hwDoc
    .split("\n")
    .filter((line) => /^\|\s*`?(?:#?\d+|[A-Za-z0-9])/.test(line.trim()))
    .filter((line) => !/^\|\s*-+/.test(line.trim()) && !/^\|\s*(#|ID|Target|Platform|Name)\s*\|/i.test(line.trim()));
  assert.ok(
    tableRows.length >= 148,
    `doc/roc-arcade-program/platforms/HARDWARE_TARGETS.md must document all 148 #28451 hardware targets (found ${tableRows.length} rows)`,
  );
});

// ===========================================================================
// 5. Finding #18 + Pass-1 C1 & C2: 25/25 VM Benchmarks Including All 9 Retro Cores
// ===========================================================================

test("F18/C1/C2 — bench-vms.mjs SUPPORTED_SYSTEMS covers ALL 25/25 VMs (including all 9 retro console Zig cores)", async () => {
  const benchMod = await requireModule("platforms/scripts/bench-vms.mjs", ["SUPPORTED_SYSTEMS"]);
  const supported = new Set(benchMod.SUPPORTED_SYSTEMS);
  const missing = ALL_25_SYSTEMS.filter((s) => !supported.has(s));
  assert.deepEqual(
    missing,
    [],
    `bench-vms.mjs SUPPORTED_SYSTEMS must cover ALL 25/25 VMs; missing (${missing.length}): ${missing.join(", ")}`,
  );
  assert.equal(
    supported.size,
    25,
    `Expected 25 unique systems in bench-vms.mjs SUPPORTED_SYSTEMS, got ${supported.size}`,
  );
});

test("F18/C1/C2 — All 9 retro console Zig cores expose zero-import plaza_abi_version()===1 and run <16.67ms median frame budget", async () => {
  const budgetMs = 16.67;
  for (const sysId of RETRO_9_SYSTEMS) {
    // 1) Binary ABI & zero-import verification
    const coreRel = CORE_WASM_REL_BY_CORE[sysId];
    assert.ok(coreRel, `Missing CORE_WASM_REL_BY_CORE entry for ${sysId}`);
    const coreBytes = loadFixtureBytes(coreRel);
    const inspected = inspectWasmBinary(coreBytes);
    assert.equal(
      inspected.ok,
      true,
      `${sysId} core WASM failed ABI inspection: ${inspected.errors.join("; ")}`,
    );
    assert.equal(inspected.abiVersion, 1, `${sysId} plaza_abi_version() must equal 1`);
    assert.equal(inspected.imports.length, 0, `${sysId} core WASM must have 0 imports`);

    // 2) Live deterministic timing probe (5 warmup + 25 measured frames; 1 clean retry burst on transient OS preemption spike)
    const adapter = await createSystemAdapter(sysId);
    try {
      const fixBytes = loadFixtureBytes(POSITIVE_FIXTURES[sysId]);
      const loadRes = await adapter.load(fixBytes, { title: POSITIVE_FIXTURES[sysId] });
      assert.equal(loadRes?.ok, true, `${sysId} positive fixture failed to load`);
      for (let w = 0; w < 5; w += 1) adapter.runFrame();

      const sampleBurst = () => {
        const samples = [];
        for (let i = 0; i < 25; i += 1) {
          const t0 = performance.now();
          adapter.runFrame();
          samples.push(performance.now() - t0);
        }
        samples.sort((a, b) => a - b);
        return {
          medianMs: samples[Math.floor(samples.length / 2)],
          p25Ms: samples[Math.floor(samples.length / 4)],
        };
      };

      const burst1 = sampleBurst();
      let bestMedianMs = burst1.medianMs;
      let bestP25Ms = burst1.p25Ms;
      let retryDetail = "";
      if (burst1.medianMs >= budgetMs) {
        const burst2 = sampleBurst();
        bestMedianMs = Math.min(burst1.medianMs, burst2.medianMs);
        bestP25Ms = Math.min(burst1.p25Ms, burst2.p25Ms);
        retryDetail = ` [burst1=${burst1.medianMs.toFixed(3)}ms, burst2=${burst2.medianMs.toFixed(3)}ms]`;
      }
      assert.ok(
        bestMedianMs < budgetMs,
        `${sysId} median frame time ${bestMedianMs.toFixed(3)}ms (p25=${bestP25Ms.toFixed(3)}ms)${retryDetail} exceeded 60Hz budget (${budgetMs}ms)`,
      );

      const frame = adapter.getFrame();
      assert.ok(
        frame?.rgba instanceof Uint8Array && frame.rgba.byteLength === frame.width * frame.height * 4,
        `${sysId} must return valid RGBA framebuffer`,
      );
    } finally {
      adapter.eject?.();
    }
  }
});

// ===========================================================================
// 6. Finding #19 + Pass-1 C4, D2, E6: Metadata & Doc Drift (19A, 19B, 19C)
// ===========================================================================

test("F19A/C4 — All 8 event-audio VMs report capabilities.audio === 'tone' and ZERO of 25 VMs report 'muted-metadata'", async () => {
  const regMod = await requireModule("platforms/system-registry.mjs", [
    "BUILTIN_SYSTEMS",
    "defaultRegistry",
  ]);

  const wrongEventAudio = [];
  for (const sysId of EVENT_AUDIO_8_DRIFT_SYSTEMS) {
    const desc = regMod.defaultRegistry.get(sysId);
    assert.ok(desc, `Missing system descriptor for ${sysId}`);
    if (desc.capabilities?.audio !== "tone") {
      wrongEventAudio.push(`${sysId}: capabilities.audio=${JSON.stringify(desc.capabilities?.audio)}`);
    }
  }
  assert.deepEqual(
    wrongEventAudio,
    [],
    `Event-audio VMs must report capabilities.audio === "tone": ${wrongEventAudio.join(", ")}`,
  );

  const mutedMetadata = regMod.BUILTIN_SYSTEMS.filter((d) => d.capabilities?.audio === "muted-metadata").map(
    (d) => d.systemId,
  );
  assert.deepEqual(
    mutedMetadata,
    [],
    `ZERO VMs in system-registry.mjs may report "muted-metadata"; found: ${mutedMetadata.join(", ")}`,
  );
});

test("F19B/D2 — super/play.mjs includes 'cartridge-machine' VM hosts (e.g. wasm-4), deduplicates chip-8, and cabinet-registry has zero dupes", async () => {
  const playMod = await requireModule("super/play.mjs", ["catalog"]);
  const regMod = await requireModule("super/cabinet-registry.mjs", ["CABINET_REGISTRY"]);

  // 1) Zero duplicates in CABINET_REGISTRY
  const seen = new Set();
  const dupes = [];
  for (const slug of regMod.CABINET_REGISTRY) {
    if (seen.has(slug)) dupes.push(slug);
    else seen.add(slug);
  }
  assert.deepEqual(dupes, [], `super/cabinet-registry.mjs contains duplicate cabinet slugs: ${dupes.join(", ")}`);

  // 2) 'cartridge-machine' VM host cabinet (wasm-4) is eligible, while chip-8 remains deduplicated against chip8
  const cat = playMod.catalog([
    {
      id: "wasm-4",
      title: "WASM-4",
      kind: "cartridge-machine",
      category: "cartridge-machine",
      launch: "/try/system/?system=wasm4",
      isVmHost: true,
    },
    {
      id: "chip8",
      title: "CHIP-8",
      kind: "roc-world",
      category: "game",
      launch: "/try/player/?app=chip8",
    },
    {
      id: "chip-8",
      title: "CHIP-8 Alias",
      kind: "cartridge-machine",
      category: "cartridge-machine",
      launch: "/try/system/?system=chip8",
    },
  ]);

  const ids = cat.map((item) => item.id);
  assert.ok(
    ids.includes("wasm-4"),
    `super/play.mjs catalog() must include 'cartridge-machine' VM host 'wasm-4' (not filtered by NON_GAME_KINDS)`,
  );
  assert.ok(ids.includes("chip8"), "Canonical 'chip8' must remain in catalog");
  assert.equal(
    ids.includes("chip-8"),
    false,
    "Semantic duplicate alias 'chip-8' must remain deduplicated against 'chip8'",
  );
  assert.equal(
    new Set(ids).size,
    ids.length,
    "super/play.mjs catalog() must never emit duplicate cabinet IDs",
  );
});

test("F19C/E6 — CENSUS.json, games/INDEX.md, and STATUS.md match exact on-disk pkgs/id/apps/*/app.toml count with zero lag", async () => {
  const onDiskSlugs = listOnDiskRocAppSlugs();
  const actualCount = onDiskSlugs.length;
  assert.ok(actualCount >= 387, `Expected >= 387 on-disk Roc apps, got ${actualCount}`);

  // 1) CENSUS.json exact match
  const census = readRepoJson("doc/roc-arcade-program/CENSUS.json");
  assert.equal(
    census?.summary?.apps_total,
    actualCount,
    `CENSUS.json summary.apps_total (${census?.summary?.apps_total}) lags on-disk pkgs/id/apps/ count (${actualCount})`,
  );
  assert.equal(
    Array.isArray(census?.apps) ? census.apps.length : -1,
    actualCount,
    `CENSUS.json apps.length (${census?.apps?.length}) must equal on-disk count (${actualCount})`,
  );
  assert.equal(
    census?.summary?.apps_failed,
    0,
    `CENSUS.json summary.apps_failed must be 0, got ${census?.summary?.apps_failed}`,
  );
  assert.equal(
    Array.isArray(census?.summary?.thin_apps) ? census.summary.thin_apps.length : -1,
    0,
    `CENSUS.json summary.thin_apps must be empty, got ${JSON.stringify(census?.summary?.thin_apps)}`,
  );

  // 2) games/INDEX.md covers 100% of on-disk app slugs
  const indexMd = readRepoText("doc/roc-arcade-program/games/INDEX.md");
  const indexedSlugs = new Set();
  for (const line of indexMd.split("\n")) {
    const m = line.match(/^\|\s*`([a-z0-9][a-z0-9-]*)`\s*\|/);
    if (m) indexedSlugs.add(m[1]);
  }
  const missingFromIndex = onDiskSlugs.filter((slug) => !indexedSlugs.has(slug));
  assert.deepEqual(
    missingFromIndex,
    [],
    `doc/roc-arcade-program/games/INDEX.md lags on-disk apps (missing ${missingFromIndex.length}): ${missingFromIndex.slice(0, 10).join(", ")}`,
  );

  // 3) STATUS.md reports the exact on-disk pkgs/id/apps/ manifest count
  const statusMd = readRepoText("doc/roc-arcade-program/STATUS.md");
  const manifestRowMatch = statusMd.match(/\|\s*`pkgs\/id\/apps\/`\s*manifests\s*\|[^|]*\|\s*\*\*(\d+)\*\*/);
  assert.ok(manifestRowMatch, "Could not locate `pkgs/id/apps/` manifests count row in STATUS.md");
  const statusCount = Number(manifestRowMatch[1]);
  assert.equal(
    statusCount,
    actualCount,
    `doc/roc-arcade-program/STATUS.md manifest count (${statusCount}) lags actual on-disk count (${actualCount})`,
  );
});

// ===========================================================================
// 7. Pass-1 B5, C5, C6, C7, D3: Baseline Non-Regression Across All 25 VMs
// ===========================================================================

test("Pass-1 C5/C6/C7 — All 25/25 VMs load positive fixtures, step frames, and expose readMemory/writeMemory debugging APIs", async () => {
  const verMod = await requireModule("src/vm-score-verifier.mjs", ["VM_CORE_SYSTEM_MAP"]);

  for (const sysId of ALL_25_SYSTEMS) {
    const fixRel = POSITIVE_FIXTURES[sysId];
    assert.ok(fixRel, `Missing positive fixture mapping for ${sysId}`);

    const extraOpts = {};
    if (verMod.VM_CORE_SYSTEM_MAP[sysId]) {
      const corePath = resolve(ID_EXPLORER_DIR, "src", verMod.VM_CORE_SYSTEM_MAP[sysId]);
      const buf = readFileSync(corePath);
      const coreBytes = new Uint8Array(buf.buffer, buf.byteOffset, buf.byteLength);
      extraOpts.coreWasmBytes = coreBytes;
      if (sysId === "nes") extraOpts.wasmBytes = coreBytes;
      if (sysId === "gb" || sysId === "gbc") extraOpts.coreWasm = coreBytes;
    }

    const adapter = await createSystemAdapter(sysId, { extraOpts });
    try {
      const loadRes = await adapter.load(loadFixtureBytes(fixRel), { title: fixRel });
      assert.equal(loadRes?.ok, true, `${sysId} positive fixture ${fixRel} failed to load: ${JSON.stringify(loadRes)}`);

      for (let i = 0; i < 2; i += 1) {
        const step = adapter.runFrame();
        assert.notEqual(step?.ok, false, `${sysId} runFrame #${i + 1} failed`);
      }

      assert.equal(typeof adapter.readMemory, "function", `${sysId} adapter must expose readMemory()`);
      assert.equal(typeof adapter.writeMemory, "function", `${sysId} adapter must expose writeMemory()`);
      const sample = adapter.readMemory(0, 16);
      assert.ok(
        sample instanceof Uint8Array && sample.length > 0,
        `${sysId} readMemory(0, 16) must return a non-empty Uint8Array`,
      );
    } finally {
      adapter.eject?.();
    }
  }
});

test("Pass-1 B5/C5/C6/C7/D3 — system/index.html exposes controller, pause/step/debugger, upload & Go-to-App UI; vendor_lock has 0 unmirrored sources", async () => {
  const html = readRepoText("pkgs/id-explorer/system/index.html");
  const requiredElementIds = [
    "vm-controller-pad",
    "btn-toggle-controller",
    "btn-run",
    "btn-pause",
    "btn-step",
    "btn-step-instr",
    "btn-toggle-debugger",
    "debugger-mount",
    "cartridge-file-input",
    "cartridge-search",
    "active-app-link",
  ];
  for (const id of requiredElementIds) {
    assert.ok(
      html.includes(`id="${id}"`),
      `pkgs/id-explorer/system/index.html missing required interactive/debugger control id="${id}"`,
    );
  }

  // Pass-1 B5: vendor_lock.json must have zero unmirrored entries
  const lockDoc = readRepoJson("pkgs/id/scripts/vendor_lock.json");
  const allLocked = Object.values(lockDoc?.sources || {});
  assert.ok(allLocked.length >= 200, `Expected >= 200 locked vendor sources, got ${allLocked.length}`);
  const unmirrored = allLocked.filter((s) => s.mirrored !== true).map((s) => s.id);
  assert.deepEqual(
    unmirrored,
    [],
    `vendor_lock.json must have zero unmirrored entries; found (${unmirrored.length}): ${unmirrored.slice(0, 10).join(", ")}`,
  );

  // Verify debugger-panel module exists and is importable
  requireFile("pkgs/id-explorer/system/debugger-panel.mjs");
  await requireModule("system/debugger-panel.mjs", [
    "createDebuggerController",
    "createDebuggerPanelView",
  ]);
});
