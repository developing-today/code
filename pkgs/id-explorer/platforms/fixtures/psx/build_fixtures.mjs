#!/usr/bin/env node
// Clean-room MIPS R3000A mini-assembler & PS-X EXE fixture builder.
// Argument contract (#3352): takes NO arguments; any argument exits 2.
// Generates genuine homebrew.exe (zero Sony BIOS bytes, valid 2048-byte "PS-X EXE" header),
// negative .exe/.wasm fixtures, and manifest.json (id.cartridge-manifest/v1).

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { sha256Hex } from "../../sha256.mjs";

if (process.argv.length > 2) {
  process.stderr.write("usage: node build_fixtures.mjs  (takes no arguments)\n");
  process.exit(2);
}

const HERE = path.dirname(fileURLToPath(import.meta.url));
const LOAD_ADDR = 0x80010000;
const GP_BASE = 0x80020000;
const SP_INIT = 0x801ffff0;
const HEADER_SIZE = 2048;

// MIPS R3000A registers
const R = {
  zero: 0,
  at: 1,
  v0: 2,
  v1: 3,
  a0: 4,
  a1: 5,
  a2: 6,
  a3: 7,
  t0: 8,
  t1: 9,
  t2: 10,
  t3: 11,
  t4: 12,
  t5: 13,
  t6: 14,
  t7: 15,
  s0: 16,
  s1: 17,
  s2: 18,
  s3: 19,
  s4: 20,
  s5: 21,
  s6: 22,
  s7: 23,
  t8: 24,
  t9: 25,
  gp: 28,
  sp: 29,
  fp: 30,
  ra: 31,
};

// MIPS I Encoders
const mips = {
  nop: () => 0x00000000,
  rType: (rs, rt, rd, shamt, funct) =>
    (((rs & 0x1f) << 21) | ((rt & 0x1f) << 16) | ((rd & 0x1f) << 11) | ((shamt & 0x1f) << 6) | (funct & 0x3f)) >>> 0,
  iType: (op, rs, rt, imm) =>
    (((op & 0x3f) << 26) | ((rs & 0x1f) << 21) | ((rt & 0x1f) << 16) | (imm & 0xffff)) >>> 0,
  jType: (op, targetAddr) => (((op & 0x3f) << 26) | ((targetAddr >>> 2) & 0x03ffffff)) >>> 0,

  sll: (rd, rt, shamt) => mips.rType(0, rt, rd, shamt, 0x00),
  addu: (rd, rs, rt) => mips.rType(rs, rt, rd, 0, 0x21),
  or: (rd, rs, rt) => mips.rType(rs, rt, rd, 0, 0x25),
  nor: (rd, rs, rt) => mips.rType(rs, rt, rd, 0, 0x27),
  slti: (rt, rs, imm) => mips.iType(0x0a, rs, rt, imm),
  addiu: (rt, rs, imm) => mips.iType(0x09, rs, rt, imm),
  andi: (rt, rs, imm) => mips.iType(0x0c, rs, rt, imm),
  ori: (rt, rs, imm) => mips.iType(0x0d, rs, rt, imm),
  lui: (rt, imm) => mips.iType(0x0f, 0, rt, imm),
  lw: (rt, off, rs) => mips.iType(0x23, rs, rt, off),
  sw: (rt, off, rs) => mips.iType(0x2b, rs, rt, off),
  beq: (rs, rt, relWords) => mips.iType(0x04, rs, rt, relWords),
  bne: (rs, rt, relWords) => mips.iType(0x05, rs, rt, relWords),
};

class MipsBuilder {
  constructor(baseAddr) {
    this.baseAddr = baseAddr >>> 0;
    this.words = [];
    this.labels = new Map();
    this.fixups = [];
  }

  pc() {
    return (this.baseAddr + this.words.length * 4) >>> 0;
  }

  label(name) {
    this.labels.set(name, this.words.length);
  }

  emit(word) {
    this.words.push(word >>> 0);
  }

  li(rt, val) {
    const u = val >>> 0;
    const hi = (u >>> 16) & 0xffff;
    const lo = u & 0xffff;
    if (hi === 0) {
      this.emit(mips.ori(rt, R.zero, lo));
    } else if (lo === 0) {
      this.emit(mips.lui(rt, hi));
    } else {
      this.emit(mips.lui(rt, hi));
      this.emit(mips.ori(rt, rt, lo));
    }
  }

  beqLabel(rs, rt, name) {
    const idx = this.words.length;
    this.emit(mips.beq(rs, rt, 0));
    this.fixups.push({ idx, kind: "branch", name, rs, rt, op: 0x04 });
    this.emit(mips.nop()); // branch delay slot
  }

  bneLabel(rs, rt, name) {
    const idx = this.words.length;
    this.emit(mips.bne(rs, rt, 0));
    this.fixups.push({ idx, kind: "branch", name, rs, rt, op: 0x05 });
    this.emit(mips.nop()); // branch delay slot
  }

  jLabel(name) {
    const idx = this.words.length;
    this.emit(0);
    this.fixups.push({ idx, kind: "jump", name });
    this.emit(mips.nop()); // branch delay slot
  }

  finish() {
    for (const fx of this.fixups) {
      if (!this.labels.has(fx.name)) {
        throw new Error(`Undefined MIPS label: ${fx.name}`);
      }
      const targetWord = this.labels.get(fx.name);
      if (fx.kind === "branch") {
        const rel = targetWord - (fx.idx + 1);
        this.words[fx.idx] = mips.iType(fx.op, fx.rs, fx.rt, rel);
      } else if (fx.kind === "jump") {
        const targetAddr = (this.baseAddr + targetWord * 4) >>> 0;
        this.words[fx.idx] = mips.jType(0x02, targetAddr);
      }
    }
    const out = new Uint8Array(this.words.length * 4);
    const dv = new DataView(out.buffer);
    for (let i = 0; i < this.words.length; i++) {
      dv.setUint32(i * 4, this.words[i], true);
    }
    return out;
  }
}

function buildHomebrewPsxExe() {
  const b = new MipsBuilder(LOAD_ADDR);

  // $s0 = 0x1F800000 (IO base)
  // $gp = 0x80020000 (state base in Main RAM)
  // State layout at $gp:
  //   +0x00: frameCounter
  //   +0x04: beaconX (144)
  //   +0x08: beaconY (104)
  //   +0x0C: colorIdx (0..3)
  //   +0x10: lastInput (active-high 14-bit)
  //   +0x14: prevCross (0/1)
  //   +0x20..+0x2F: 4 x 24-bit RGB beacon colors (0x00BBGGRR)
  b.emit(mips.lui(R.s0, 0x1f80));

  // Initialize RAM state
  b.emit(mips.sw(R.zero, 0x00, R.gp)); // frameCounter = 0
  b.li(R.t0, 144);
  b.emit(mips.sw(R.t0, 0x04, R.gp)); // beaconX = 144
  b.li(R.t0, 104);
  b.emit(mips.sw(R.t0, 0x08, R.gp)); // beaconY = 104
  b.emit(mips.sw(R.zero, 0x0c, R.gp)); // colorIdx = 0
  b.emit(mips.sw(R.zero, 0x10, R.gp)); // lastInput = 0
  b.emit(mips.sw(R.zero, 0x14, R.gp)); // prevCross = 0

  // Populate 4-color table (0x00BBGGRR)
  const colors = [0x0020d8ff, 0x0060f040, 0x007048ff, 0x00ff9830];
  for (let i = 0; i < colors.length; i++) {
    b.li(R.t0, colors[i]);
    b.emit(mips.sw(R.t0, 0x20 + i * 4, R.gp));
  }

  // GPU GP1 init: reset, display start (0,0), display enable
  b.emit(mips.sw(R.zero, 0x1814, R.s0)); // GP1 0x00 Reset
  b.li(R.t0, 0x05000000);
  b.emit(mips.sw(R.t0, 0x1814, R.s0)); // GP1 0x05 Display start (0,0)
  b.li(R.t0, 0x03000000);
  b.emit(mips.sw(R.t0, 0x1814, R.s0)); // GP1 0x03 Display enable

  // GPU GP0 drawing area: (0,0) .. (319,239), offset (0,0)
  b.li(R.t0, 0xe3000000);
  b.emit(mips.sw(R.t0, 0x1810, R.s0));
  b.li(R.t0, (0xe4 << 24) | (239 << 10) | 319);
  b.emit(mips.sw(R.t0, 0x1810, R.s0));
  b.li(R.t0, 0xe5000000);
  b.emit(mips.sw(R.t0, 0x1810, R.s0));

  // ---------- Main Frame Loop ----------
  b.label("frame_loop");

  // Increment frameCounter at 0($gp)
  b.emit(mips.lw(R.t0, 0x00, R.gp));
  b.emit(mips.addiu(R.t0, R.t0, 1));
  b.emit(mips.sw(R.t0, 0x00, R.gp));

  // Read Joypad MMIO 0x1F801040 (active-low in low 16 bits) -> active-high in $s1
  b.emit(mips.lw(R.t0, 0x1040, R.s0));
  b.emit(mips.nor(R.s1, R.t0, R.zero));
  b.emit(mips.andi(R.s1, R.s1, 0x3fff));
  b.emit(mips.sw(R.s1, 0x10, R.gp));

  // Load beaconX ($s2) and beaconY ($s3)
  b.emit(mips.lw(R.s2, 0x04, R.gp));
  b.emit(mips.lw(R.s3, 0x08, R.gp));

  // LEFT (bit 5 = 0x20)
  b.emit(mips.andi(R.t0, R.s1, 0x0020));
  b.beqLabel(R.t0, R.zero, "chk_right");
  b.emit(mips.addiu(R.s2, R.s2, -4));
  b.emit(mips.slti(R.t1, R.s2, 16));
  b.beqLabel(R.t1, R.zero, "chk_right");
  b.li(R.s2, 16);

  // RIGHT (bit 3 = 0x08)
  b.label("chk_right");
  b.emit(mips.andi(R.t0, R.s1, 0x0008));
  b.beqLabel(R.t0, R.zero, "chk_up");
  b.emit(mips.addiu(R.s2, R.s2, 4));
  b.emit(mips.slti(R.t1, R.s2, 289));
  b.bneLabel(R.t1, R.zero, "chk_up");
  b.li(R.s2, 288);

  // UP (bit 2 = 0x04)
  b.label("chk_up");
  b.emit(mips.andi(R.t0, R.s1, 0x0004));
  b.beqLabel(R.t0, R.zero, "chk_down");
  b.emit(mips.addiu(R.s3, R.s3, -4));
  b.emit(mips.slti(R.t1, R.s3, 16));
  b.beqLabel(R.t1, R.zero, "chk_down");
  b.li(R.s3, 16);

  // DOWN (bit 4 = 0x10)
  b.label("chk_down");
  b.emit(mips.andi(R.t0, R.s1, 0x0010));
  b.beqLabel(R.t0, R.zero, "chk_cross");
  b.emit(mips.addiu(R.s3, R.s3, 4));
  b.emit(mips.slti(R.t1, R.s3, 209));
  b.bneLabel(R.t1, R.zero, "chk_cross");
  b.li(R.s3, 208);

  // CROSS (bit 12 = 0x1000): edge-triggered colorIdx cycle
  b.label("chk_cross");
  b.emit(mips.andi(R.t0, R.s1, 0x1000));
  b.beqLabel(R.t0, R.zero, "cross_released");
  b.emit(mips.lw(R.t1, 0x14, R.gp)); // prevCross
  b.bneLabel(R.t1, R.zero, "store_pos");
  b.li(R.t2, 1);
  b.emit(mips.sw(R.t2, 0x14, R.gp));
  b.emit(mips.lw(R.t3, 0x0c, R.gp));
  b.emit(mips.addiu(R.t3, R.t3, 1));
  b.emit(mips.andi(R.t3, R.t3, 3));
  b.emit(mips.sw(R.t3, 0x0c, R.gp));
  b.jLabel("store_pos");

  b.label("cross_released");
  b.emit(mips.sw(R.zero, 0x14, R.gp));

  // Save updated beaconX / beaconY
  b.label("store_pos");
  b.emit(mips.sw(R.s2, 0x04, R.gp));
  b.emit(mips.sw(R.s3, 0x08, R.gp));

  // 1) GP0 0x02 Fill Rect: clear 320x240 to deep slate navy (R=16, G=24, B=56 -> 0x02381810)
  b.li(R.t0, 0x02381810);
  b.emit(mips.sw(R.t0, 0x1810, R.s0));
  b.emit(mips.sw(R.zero, 0x1810, R.s0)); // (0, 0)
  b.li(R.t0, (240 << 16) | 320);
  b.emit(mips.sw(R.t0, 0x1810, R.s0));

  // 2) GP0 0x60 Top & Bottom Cyan-Blue Border Bars (320x8)
  b.li(R.t0, 0x60d09020);
  b.emit(mips.sw(R.t0, 0x1810, R.s0));
  b.emit(mips.sw(R.zero, 0x1810, R.s0)); // (0, 0)
  b.li(R.t1, (8 << 16) | 320);
  b.emit(mips.sw(R.t1, 0x1810, R.s0));

  b.emit(mips.sw(R.t0, 0x1810, R.s0));
  b.li(R.t2, 232 << 16);
  b.emit(mips.sw(R.t2, 0x1810, R.s0)); // (0, 232)
  b.emit(mips.sw(R.t1, 0x1810, R.s0));

  // 3) GP0 0x20 Flat Triangle emblem at top-left
  b.li(R.t0, 0x2040c8f8);
  b.emit(mips.sw(R.t0, 0x1810, R.s0));
  b.li(R.t0, (20 << 16) | 16);
  b.emit(mips.sw(R.t0, 0x1810, R.s0));
  b.li(R.t0, (20 << 16) | 48);
  b.emit(mips.sw(R.t0, 0x1810, R.s0));
  b.li(R.t0, (48 << 16) | 32);
  b.emit(mips.sw(R.t0, 0x1810, R.s0));

  // 4) GP0 0x60 Movable 32x32 Beacon Rectangle at (beaconX, beaconY)
  b.emit(mips.lw(R.t0, 0x0c, R.gp)); // colorIdx
  b.emit(mips.sll(R.t0, R.t0, 2)); // colorIdx * 4
  b.emit(mips.addu(R.t0, R.gp, R.t0));
  b.emit(mips.lw(R.t1, 0x20, R.t0)); // RGB24
  b.li(R.t2, 0x60000000);
  b.emit(mips.or(R.t1, R.t1, R.t2));
  b.emit(mips.sw(R.t1, 0x1810, R.s0)); // cmd + color

  b.emit(mips.sll(R.t2, R.s3, 16)); // y << 16
  b.emit(mips.or(R.t2, R.t2, R.s2)); // (y << 16) | x
  b.emit(mips.sw(R.t2, 0x1810, R.s0)); // xy

  b.li(R.t2, (32 << 16) | 32);
  b.emit(mips.sw(R.t2, 0x1810, R.s0)); // 32x32

  // 5) Wait for VBlank via I_STAT (0x1F801070 bit 0)
  b.label("wait_vblank");
  b.emit(mips.lw(R.t0, 0x1070, R.s0));
  b.emit(mips.andi(R.t0, R.t0, 1));
  b.beqLabel(R.t0, R.zero, "wait_vblank");
  // Acknowledge VBlank by clearing bit 0
  b.emit(mips.sw(R.zero, 0x1070, R.s0));
  b.jLabel("frame_loop");

  const code = b.finish();
  const exe = new Uint8Array(HEADER_SIZE + code.length);
  const dv = new DataView(exe.buffer);

  // Write "PS-X EXE" magic
  const magic = "PS-X EXE";
  for (let i = 0; i < magic.length; i++) {
    exe[i] = magic.charCodeAt(i);
  }
  dv.setUint32(0x10, LOAD_ADDR, true); // initial PC
  dv.setUint32(0x14, GP_BASE, true); // initial GP
  dv.setUint32(0x18, LOAD_ADDR, true); // load address
  dv.setUint32(0x1c, code.length, true); // text size
  dv.setUint32(0x30, SP_INIT, true); // SP base
  dv.setUint32(0x34, 0, true); // SP offset

  const marker = "PlayStation Homebrew Beacon (Clean-Room MIT)";
  for (let i = 0; i < marker.length; i++) {
    exe[0x4c + i] = marker.charCodeAt(i);
  }
  exe.set(code, HEADER_SIZE);
  return exe;
}

const homebrewBytes = buildHomebrewPsxExe();
fs.writeFileSync(path.join(HERE, "homebrew.exe"), homebrewBytes);

// Negative PS-X EXE fixtures
fs.writeFileSync(path.join(HERE, "empty.exe"), new Uint8Array(0));

const truncated = new Uint8Array(homebrewBytes.slice(0, 512));
fs.writeFileSync(path.join(HERE, "truncated.exe"), truncated);

const badMagic = new Uint8Array(homebrewBytes);
const fakeMagic = "NOT-PSX!";
for (let i = 0; i < 8; i++) badMagic[i] = fakeMagic.charCodeAt(i);
fs.writeFileSync(path.join(HERE, "bad-magic.exe"), badMagic);

const badLoadAddr = new Uint8Array(homebrewBytes);
new DataView(badLoadAddr.buffer).setUint32(0x18, 0x90000000, true);
fs.writeFileSync(path.join(HERE, "bad-load-addr.exe"), badLoadAddr);

const oversized = new Uint8Array(1_048_576 + 16);
oversized.set(homebrewBytes.subarray(0, Math.min(homebrewBytes.length, oversized.length)));
fs.writeFileSync(path.join(HERE, "oversized.exe"), oversized);

// Negative .wasm Fixtures
const badImportWasm = new Uint8Array([
  0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
  0x01, 0x04, 0x01, 0x60, 0x00, 0x00, // type 0: () -> ()
  0x02, 0x11, 0x01, // import section: 1 import
  0x03, 0x65, 0x6e, 0x76, // module "env"
  0x09, 0x66, 0x6f, 0x72, 0x62, 0x69, 0x64, 0x64, 0x65, 0x6e, // name "forbidden"
  0x00, 0x00, // func, type 0
]);
fs.writeFileSync(path.join(HERE, "bad-import.wasm"), badImportWasm);

const oversizedMemWasm = new Uint8Array([
  0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
  0x05, 0x06, 0x01, 0x01, 0x81, 0x02, 0x81, 0x02, // min=257, max=257 pages (> 16 MiB)
]);
fs.writeFileSync(path.join(HERE, "oversized-mem.wasm"), oversizedMemWasm);

const startSectionWasm = new Uint8Array([
  0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
  0x01, 0x04, 0x01, 0x60, 0x00, 0x00,
  0x03, 0x02, 0x01, 0x00,
  0x08, 0x01, 0x00, // start func 0 (forbidden)
  0x0a, 0x04, 0x01, 0x02, 0x00, 0x0b,
]);
fs.writeFileSync(path.join(HERE, "start-section.wasm"), startSectionWasm);

// Cartridge Manifest (id.cartridge-manifest/v1)
const hbHash = sha256Hex(homebrewBytes);
const manifest = [
  {
    schema: "id.cartridge-manifest/v1",
    cartridgeId: "psx/homebrew-beacon",
    systemId: "psx",
    profileId: "psx-homebrew",
    title: "Homebrew Beacon (PSX)",
    creator: "developing.today",
    releaseDate: "2026-12-28",
    spdx: "MIT",
    upstreamUrl: "https://github.com/developing-today/code",
    upstreamRevision: "original",
    sha256: hbHash,
    sizeBytes: homebrewBytes.length,
    description:
      "Original clean-room MIPS R3000A PS-X EXE homebrew fixture exercising GPU GP0/GP1 Fill Rect, Flat Triangle, and Monochrome Rect commands into 1 MiB BGR555 VRAM (320x240 RGBA8888), Joypad MMIO 0x1F801040 polling, and I_STAT VBlank sync. Zero Sony BIOS bytes.",
    licenseEvidence: "pkgs/id-explorer/platforms/notices/psx.json",
    quirks: {
      firmwareFreeHle: true,
      zeroSonyBiosBytes: true,
      format: "ps-x-exe",
    },
    keyMap: {
      ArrowLeft: "Move beacon left",
      ArrowRight: "Move beacon right",
      ArrowUp: "Move beacon up",
      ArrowDown: "Move beacon down",
      z: "Cross button (cycle beacon color)",
    },
    deepLink: `/try/system/psx/cart/homebrew-beacon/?sha256=${hbHash.slice(0, 12)}`,
  },
];

fs.writeFileSync(path.join(HERE, "manifest.json"), JSON.stringify(manifest, null, 2) + "\n");
console.log(
  JSON.stringify(
    {
      homebrewExe: homebrewBytes.length,
      homebrewSha256: hbHash,
      empty: 0,
      truncated: truncated.length,
      badMagic: badMagic.length,
      badLoadAddr: badLoadAddr.length,
      oversized: oversized.length,
      badImportWasm: badImportWasm.length,
      oversizedMemWasm: oversizedMemWasm.length,
      startSectionWasm: startSectionWasm.length,
    },
    null,
    2
  )
);
