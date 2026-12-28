#!/usr/bin/env node
// Clean-room WDC 65816 mini-assembler & SNES LoROM fixture builder.
// Argument contract (#3352): takes NO arguments; any argument exits 2.
// Generates genuine homebrew.sfc (32 KiB LoROM), homebrew.smc (512B copier header),
// negative .sfc/.wasm fixtures, and manifest.json (id.cartridge-manifest/v1).

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { sha256Hex } from "../../sha256.mjs";

if (process.argv.length > 2) {
  process.stderr.write("usage: node build_fixtures.mjs  (takes no arguments)\n");
  process.exit(2);
}

const HERE = path.dirname(fileURLToPath(import.meta.url));
const LOROM_SIZE = 32_768;

// ---------- WDC 65816 Mini-Assembler ----------
class Asm65816 {
  constructor(origin = 0x8000) {
    this.origin = origin;
    this.bytes = [];
    this.labels = new Map();
    this.fixups = [];
  }

  get pc() {
    return this.origin + this.bytes.length;
  }

  label(name) {
    this.labels.set(name, this.pc);
  }

  emit(...vals) {
    for (const v of vals) this.bytes.push(v & 0xff);
  }

  emit16(v) {
    this.bytes.push(v & 0xff, (v >> 8) & 0xff);
  }

  emit24(v) {
    this.bytes.push(v & 0xff, (v >> 8) & 0xff, (v >> 16) & 0xff);
  }

  branch(op, targetLabel) {
    this.emit(op);
    this.fixups.push({ pos: this.bytes.length, pcAfter: this.pc + 1, label: targetLabel, kind: "rel8" });
    this.emit(0x00);
  }

  jmpAbsLabel(targetLabel) {
    this.emit(0x4c);
    this.fixups.push({ pos: this.bytes.length, label: targetLabel, kind: "abs16" });
    this.emit16(0x0000);
  }

  // Opcodes
  sei() { this.emit(0x78); }
  clc() { this.emit(0x18); }
  sec() { this.emit(0x38); }
  xce() { this.emit(0xfb); }
  rep(imm) { this.emit(0xc2, imm); }
  sep(imm) { this.emit(0xe2, imm); }
  nop() { this.emit(0xea); }
  wai() { this.emit(0xcb); }
  rti() { this.emit(0x40); }
  pha() { this.emit(0x48); }
  pla() { this.emit(0x68); }
  phx() { this.emit(0xda); }
  plx() { this.emit(0xfa); }
  txs() { this.emit(0x9a); }
  inx() { this.emit(0xe8); }
  ldaImm8(v) { this.emit(0xa9, v); }
  ldaDp(dp) { this.emit(0xa5, dp); }
  ldaAbs(addr) { this.emit(0xad); this.emit16(addr); }
  ldaAbsX(addr) { this.emit(0xbd); this.emit16(addr); }
  ldxImm16(v) { this.emit(0xa2); this.emit16(v); }
  staDp(dp) { this.emit(0x85, dp); }
  staAbs(addr) { this.emit(0x8d); this.emit16(addr); }
  staLong(addr24) { this.emit(0x8f); this.emit24(addr24); }
  stzDp(dp) { this.emit(0x64, dp); }
  incDp(dp) { this.emit(0xe6, dp); }
  adcImm8(v) { this.emit(0x69, v); }
  sbcImm8(v) { this.emit(0xe9, v); }
  andImm8(v) { this.emit(0x29, v); }
  bitImm8(v) { this.emit(0x89, v); }
  cpxImm16(v) { this.emit(0xe0); this.emit16(v); }
  beq(lbl) { this.branch(0xf0, lbl); }
  bne(lbl) { this.branch(0xd0, lbl); }
  bra(lbl) { this.branch(0x80, lbl); }

  finalize() {
    for (const f of this.fixups) {
      const target = this.labels.get(f.label);
      if (target === undefined) {
        throw new Error(`Unresolved 65816 label: ${f.label}`);
      }
      if (f.kind === "rel8") {
        const rel = target - f.pcAfter;
        if (rel < -128 || rel > 127) {
          throw new Error(`Branch out of range to ${f.label}: ${rel}`);
        }
        this.bytes[f.pos] = rel & 0xff;
      } else if (f.kind === "abs16") {
        this.bytes[f.pos] = target & 0xff;
        this.bytes[f.pos + 1] = (target >> 8) & 0xff;
      }
    }
    return Uint8Array.from(this.bytes);
  }
}

function encode4bppTile(pixelFn) {
  // SNES 4bpp 8x8 tile = 32 bytes (planes 0/1 in 0..15, planes 2/3 in 16..31)
  const out = new Uint8Array(32);
  for (let y = 0; y < 8; y++) {
    let p0 = 0;
    let p1 = 0;
    let p2 = 0;
    let p3 = 0;
    for (let x = 0; x < 8; x++) {
      const c = pixelFn(x, y) & 0x0f;
      const bit = 7 - x;
      if (c & 1) p0 |= 1 << bit;
      if (c & 2) p1 |= 1 << bit;
      if (c & 4) p2 |= 1 << bit;
      if (c & 8) p3 |= 1 << bit;
    }
    out[y * 2] = p0;
    out[y * 2 + 1] = p1;
    out[16 + y * 2] = p2;
    out[16 + y * 2 + 1] = p3;
  }
  return out;
}

function bgr555(r5, g5, b5) {
  return ((b5 & 0x1f) << 10) | ((g5 & 0x1f) << 5) | (r5 & 0x1f);
}

function recomputeLoRomChecksum(rom) {
  // Set complement=0xFFFF, checksum=0x0000 before summing
  rom[0x7fdc] = 0xff;
  rom[0x7fdd] = 0xff;
  rom[0x7fde] = 0x00;
  rom[0x7fdf] = 0x00;
  let sum = 0;
  for (let i = 0; i < rom.length; i++) {
    sum = (sum + rom[i]) & 0xffff;
  }
  const comp = sum ^ 0xffff;
  rom[0x7fdc] = comp & 0xff;
  rom[0x7fdd] = (comp >> 8) & 0xff;
  rom[0x7fde] = sum & 0xff;
  rom[0x7fdf] = (sum >> 8) & 0xff;
}

function buildHomebrewSfc() {
  const rom = new Uint8Array(LOROM_SIZE);
  const a = new Asm65816(0x8000);

  // Place static ROM tables at $9000 (palette), $9100 (tiles), $9400 (tilemap)
  const PAL_ADDR = 0x9000;
  const TILE_ADDR = 0x9100;
  const MAP_ADDR = 0x9400;
  const BG_CYCLE_ADDR = 0x9040;

  // --- Reset Handler ($8000) ---
  a.label("reset");
  a.sei();
  a.clc();
  a.xce(); // native 65816 mode
  a.rep(0x10); // 16-bit X, Y
  a.sep(0x20); // 8-bit A
  a.ldxImm16(0x1fff);
  a.txs();

  // Forced blank during PPU setup
  a.ldaImm8(0x80);
  a.staAbs(0x2100); // INIDISP
  a.ldaImm8(0x01);
  a.staAbs(0x2105); // BGMODE = Mode 1 (4bpp)
  a.ldaImm8(0x04);
  a.staAbs(0x2107); // BG1SC -> VRAM word $0400 (byte $0800)
  a.ldaImm8(0x00);
  a.staAbs(0x210b); // BG12NBA -> VRAM byte $0000
  a.ldaImm8(0x80);
  a.staAbs(0x2115); // VMAIN: inc +1 after $2119

  // Upload 8 BGR555 palette colors (16 bytes) to CGRAM
  a.ldaImm8(0x00);
  a.staAbs(0x2121); // CGADD = 0
  a.ldxImm16(0x0000);
  a.label("pal_loop");
  a.ldaAbsX(PAL_ADDR);
  a.staAbs(0x2122); // CGDATA
  a.inx();
  a.cpxImm16(16);
  a.bne("pal_loop");

  // Upload 4 4bpp tiles (128 bytes = 64 words) to VRAM $0000
  a.ldaImm8(0x00);
  a.staAbs(0x2116); // VMADDL
  a.staAbs(0x2117); // VMADDH
  a.ldxImm16(0x0000);
  a.label("tile_loop");
  a.ldaAbsX(TILE_ADDR);
  a.staAbs(0x2118); // VMDATAL
  a.inx();
  a.ldaAbsX(TILE_ADDR);
  a.staAbs(0x2119); // VMDATAH
  a.inx();
  a.cpxImm16(128);
  a.bne("tile_loop");

  // Upload 32x28 BG1 tilemap (896 words = 1792 bytes) to VRAM word $0400
  a.ldaImm8(0x00);
  a.staAbs(0x2116); // VMADDL = 0x00
  a.ldaImm8(0x04);
  a.staAbs(0x2117); // VMADDH = 0x04 -> word $0400
  a.ldxImm16(0x0000);
  a.label("map_loop");
  a.ldaAbsX(MAP_ADDR);
  a.staAbs(0x2118);
  a.inx();
  a.ldaAbsX(MAP_ADDR);
  a.staAbs(0x2119);
  a.inx();
  a.cpxImm16(1792);
  a.bne("map_loop");

  // Zero WRAM state variables ($0000..$0007)
  a.stzDp(0x00); // frame_lo
  a.stzDp(0x01); // frame_hi
  a.stzDp(0x02); // scroll_x
  a.stzDp(0x03); // scroll_y
  a.stzDp(0x04); // color_idx (0..3)
  a.stzDp(0x05); // joy1_h
  a.stzDp(0x06); // joy1_l
  a.stzDp(0x07); // sram_writes

  // Enable BG1, full brightness, enable VBlank NMI
  a.ldaImm8(0x01);
  a.staAbs(0x212c); // TM = BG1
  a.ldaImm8(0x0f);
  a.staAbs(0x2100); // INIDISP = brightness 15, display on
  a.ldaImm8(0x81);
  a.staAbs(0x4200); // NMITIMEN = NMI + auto-joypad

  a.label("main_loop");
  a.wai();
  a.bra("main_loop");

  // --- VBlank NMI Handler ---
  a.label("nmi_handler");
  a.pha();
  a.phx();
  a.ldaAbs(0x4210); // Ack RDNMI

  // Increment 16-bit frame counter at WRAM $0000..$0001
  a.incDp(0x00);
  a.bne("no_carry");
  a.incDp(0x01);
  a.label("no_carry");

  // Read Joypad1 ($4219 = high [B,Y,Sel,Start,Up,Down,Left,Right], $4218 = low [A,X,L,R])
  a.ldaAbs(0x4219);
  a.staDp(0x05);
  a.ldaAbs(0x4218);
  a.staDp(0x06);

  // Right (bit 0 of $05)
  a.ldaDp(0x05);
  a.bitImm8(0x01);
  a.beq("chk_left");
  a.ldaDp(0x02);
  a.clc();
  a.adcImm8(0x04);
  a.staDp(0x02);

  a.label("chk_left");
  a.ldaDp(0x05);
  a.bitImm8(0x02);
  a.beq("chk_down");
  a.ldaDp(0x02);
  a.sec();
  a.sbcImm8(0x04);
  a.staDp(0x02);

  a.label("chk_down");
  a.ldaDp(0x05);
  a.bitImm8(0x04);
  a.beq("chk_up");
  a.ldaDp(0x03);
  a.clc();
  a.adcImm8(0x04);
  a.staDp(0x03);

  a.label("chk_up");
  a.ldaDp(0x05);
  a.bitImm8(0x08);
  a.beq("chk_action");
  a.ldaDp(0x03);
  a.sec();
  a.sbcImm8(0x04);
  a.staDp(0x03);

  // Action B (bit 7 of $05) or A (bit 7 of $06) -> cycle backdrop CGRAM[0] & write SRAM
  a.label("chk_action");
  a.ldaDp(0x05);
  a.bitImm8(0x80);
  a.bne("do_action");
  a.ldaDp(0x06);
  a.bitImm8(0x80);
  a.beq("apply_scroll");

  a.label("do_action");
  a.ldaDp(0x04);
  a.clc();
  a.adcImm8(0x02);
  a.andImm8(0x06);
  a.staDp(0x04);

  // Persist to cartridge SRAM at $70:0000
  a.incDp(0x07);
  a.ldaDp(0x07);
  a.staLong(0x700000);
  a.ldaDp(0x04);
  a.staLong(0x700001);

  // Update CGRAM[0] using table at BG_CYCLE_ADDR
  a.ldaImm8(0x00);
  a.staAbs(0x2121);
  // Load X = color_idx (0, 2, 4, 6)
  a.ldxImm16(0x0000);
  a.ldaDp(0x04);
  // Simple branch table for X offset (0, 2, 4, 6)
  a.beq("bg_c0");
  a.inx(); a.inx();
  a.sec(); a.sbcImm8(0x02);
  a.beq("bg_c0");
  a.inx(); a.inx();
  a.sec(); a.sbcImm8(0x02);
  a.beq("bg_c0");
  a.inx(); a.inx();
  a.label("bg_c0");
  a.ldaAbsX(BG_CYCLE_ADDR);
  a.staAbs(0x2122);
  a.inx();
  a.ldaAbsX(BG_CYCLE_ADDR);
  a.staAbs(0x2122);

  // Apply BG1 scroll offsets ($210D / $210E write-twice)
  a.label("apply_scroll");
  a.ldaDp(0x02);
  a.staAbs(0x210d);
  a.ldaImm8(0x00);
  a.staAbs(0x210d);

  a.ldaDp(0x03);
  a.staAbs(0x210e);
  a.ldaImm8(0x00);
  a.staAbs(0x210e);

  a.plx();
  a.pla();
  a.rti();

  const code = a.finalize();
  rom.set(code, 0x0000); // $8000 -> offset 0x0000

  // Palette data at $9000 (offset 0x1000)
  const palette = [
    bgr555(3, 5, 12),   // 0: deep navy backdrop
    bgr555(4, 28, 30),  // 1: bright cyan
    bgr555(30, 24, 6),  // 2: warm gold
    bgr555(29, 9, 10),  // 3: coral red
    bgr555(8, 29, 12),  // 4: emerald green
    bgr555(28, 10, 28), // 5: magenta
    bgr555(31, 31, 31), // 6: white
    bgr555(12, 12, 16), // 7: slate
  ];
  for (let i = 0; i < palette.length; i++) {
    rom[0x1000 + i * 2] = palette[i] & 0xff;
    rom[0x1000 + i * 2 + 1] = (palette[i] >> 8) & 0xff;
  }

  // Backdrop cycle colors at $9040 (offset 0x1040)
  const bgCycle = [
    bgr555(3, 5, 12),
    bgr555(18, 4, 10),
    bgr555(4, 16, 8),
    bgr555(16, 12, 4),
  ];
  for (let i = 0; i < bgCycle.length; i++) {
    rom[0x1040 + i * 2] = bgCycle[i] & 0xff;
    rom[0x1040 + i * 2 + 1] = (bgCycle[i] >> 8) & 0xff;
  }

  // 4bpp Tiles at $9100 (offset 0x1100)
  const tile0 = encode4bppTile(() => 0);
  const tile1 = encode4bppTile((x, y) => (x === 0 || y === 0 || x === 7 || y === 7 ? 6 : 1));
  const tile2 = encode4bppTile((x, y) => (((x >> 2) ^ (y >> 2)) & 1 ? 2 : 3));
  const tile3 = encode4bppTile((x, y) => (x >= 1 && x <= 6 && y >= 1 && y <= 6 ? 4 : 5));
  rom.set(tile0, 0x1100 + 0);
  rom.set(tile1, 0x1100 + 32);
  rom.set(tile2, 0x1100 + 64);
  rom.set(tile3, 0x1100 + 96);

  // 32x28 Tilemap at $9400 (offset 0x1400)
  for (let ty = 0; ty < 28; ty++) {
    for (let tx = 0; tx < 32; tx++) {
      let tile = 0;
      if (tx === 0 || tx === 31 || ty === 0 || ty === 27) {
        tile = 1; // cyan border
      } else if (tx >= 12 && tx <= 19 && ty >= 10 && ty <= 17) {
        tile = 3; // emerald/magenta center beacon
      } else if (((tx + ty) & 1) === 0) {
        tile = 2; // gold/coral checkerboard pattern
      }
      const off = 0x1400 + (ty * 32 + tx) * 2;
      rom[off] = tile & 0xff;
      rom[off + 1] = (tile >> 8) & 0xff;
    }
  }

  // Internal LoROM header at $7FC0..$7FFF
  const title = "SNES HOMEBREW BEACON ";
  for (let i = 0; i < 21; i++) {
    rom[0x7fc0 + i] = title.charCodeAt(i);
  }
  rom[0x7fd5] = 0x20; // LoROM SlowROM
  rom[0x7fd6] = 0x02; // ROM + RAM + Battery
  rom[0x7fd7] = 0x05; // 32 KiB ROM
  rom[0x7fd8] = 0x05; // 32 KiB SRAM
  rom[0x7fd9] = 0x01; // NTSC
  rom[0x7fda] = 0x33; // developer id
  rom[0x7fdb] = 0x00; // version 0

  const nmiAddr = a.labels.get("nmi_handler");
  const resetAddr = a.labels.get("reset");
  // Native vectors
  rom[0x7fea] = nmiAddr & 0xff;
  rom[0x7feb] = (nmiAddr >> 8) & 0xff;
  // Emulation vectors
  rom[0x7ffa] = nmiAddr & 0xff;
  rom[0x7ffb] = (nmiAddr >> 8) & 0xff;
  rom[0x7ffc] = resetAddr & 0xff;
  rom[0x7ffd] = (resetAddr >> 8) & 0xff;

  recomputeLoRomChecksum(rom);
  return rom;
}

const homebrewSfc = buildHomebrewSfc();
fs.writeFileSync(path.join(HERE, "homebrew.sfc"), homebrewSfc);

// 512-byte copier headered .smc variant
const homebrewSmc = new Uint8Array(512 + homebrewSfc.length);
homebrewSmc[0] = 0x04; // 4 x 8 KiB = 32 KiB
homebrewSmc[8] = 0xaa;
homebrewSmc[9] = 0xbb;
homebrewSmc[10] = 0x04;
homebrewSmc.set(homebrewSfc, 512);
fs.writeFileSync(path.join(HERE, "homebrew.smc"), homebrewSmc);

// Negative ROM fixtures
const emptySfc = new Uint8Array(0);
fs.writeFileSync(path.join(HERE, "empty.sfc"), emptySfc);

const truncatedSfc = homebrewSfc.slice(0, 16_384);
fs.writeFileSync(path.join(HERE, "truncated.sfc"), truncatedSfc);

const badChecksumSfc = new Uint8Array(homebrewSfc);
badChecksumSfc[0x7fde] ^= 0xff;
fs.writeFileSync(path.join(HERE, "bad-checksum.sfc"), badChecksumSfc);

const badResetVecSfc = new Uint8Array(homebrewSfc);
badResetVecSfc[0x7ffc] = 0x00;
badResetVecSfc[0x7ffd] = 0x10; // $1000 < $8000 (invalid LoROM reset vector)
recomputeLoRomChecksum(badResetVecSfc);
fs.writeFileSync(path.join(HERE, "bad-reset-vector.sfc"), badResetVecSfc);

const hiromSfc = new Uint8Array(homebrewSfc);
hiromSfc[0x7fd5] = 0x21; // HiROM map mode bit 0 = 1
recomputeLoRomChecksum(hiromSfc);
fs.writeFileSync(path.join(HERE, "unsupported-hirom.sfc"), hiromSfc);

// Negative WASM fixtures
const badImportWasm = new Uint8Array([
  0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
  0x01, 0x04, 0x01, 0x60, 0x00, 0x00,
  0x02, 0x11, 0x01,
  0x03, 0x65, 0x6e, 0x76,
  0x09, 0x66, 0x6f, 0x72, 0x62, 0x69, 0x64, 0x64, 0x65, 0x6e,
  0x00, 0x00,
]);
fs.writeFileSync(path.join(HERE, "bad-import.wasm"), badImportWasm);

const oversizedMemWasm = new Uint8Array([
  0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
  0x05, 0x06, 0x01, 0x01, 0x81, 0x02, 0x81, 0x02,
]);
fs.writeFileSync(path.join(HERE, "oversized-mem.wasm"), oversizedMemWasm);

const startSectionWasm = new Uint8Array([
  0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
  0x01, 0x04, 0x01, 0x60, 0x00, 0x00,
  0x03, 0x02, 0x01, 0x00,
  0x08, 0x01, 0x00,
  0x0a, 0x04, 0x01, 0x02, 0x00, 0x0b,
]);
fs.writeFileSync(path.join(HERE, "start-section.wasm"), startSectionWasm);

// Cartridge Manifest (id.cartridge-manifest/v1)
const hbHash = sha256Hex(homebrewSfc);
const manifest = [
  {
    schema: "id.cartridge-manifest/v1",
    cartridgeId: "snes/homebrew-beacon",
    systemId: "snes",
    profileId: "snes-homebrew",
    title: "Homebrew Beacon (SNES)",
    creator: "developing.today",
    releaseDate: "2026-12-28",
    spdx: "MIT",
    upstreamUrl: "https://github.com/developing-today/code",
    upstreamRevision: "original",
    sha256: hbHash,
    sizeBytes: homebrewSfc.length,
    description:
      "Original clean-room WDC 65816 SNES LoROM homebrew fixture exercising Mode 1 4bpp BG1 tilemaps, BGR555 CGRAM palette uploads, VBlank NMI dispatch, Joypad 1 ($4218/$4219) scroll/color controls, and cartridge SRAM persistence. Zero proprietary BIOS or copyrighted ROM bytes.",
    licenseEvidence: "pkgs/id-explorer/platforms/notices/snes.json",
    quirks: {
      romMapping: "lorom",
      videoMode: 1,
      zeroProprietaryBytes: true,
    },
    keyMap: {
      ArrowLeft: "Scroll BG1 left",
      ArrowRight: "Scroll BG1 right",
      ArrowUp: "Scroll BG1 up",
      ArrowDown: "Scroll BG1 down",
      z: "Button B (cycle backdrop palette & persist SRAM)",
      x: "Button A (cycle backdrop palette & persist SRAM)",
    },
    deepLink: `/try/system/snes/cart/homebrew-beacon/?sha256=${hbHash.slice(0, 12)}`,
  },
];

fs.writeFileSync(path.join(HERE, "manifest.json"), JSON.stringify(manifest, null, 2) + "\n");
console.log(
  JSON.stringify(
    {
      homebrewSfc: homebrewSfc.length,
      homebrewSmc: homebrewSmc.length,
      homebrewSha256: hbHash,
      emptySfc: emptySfc.length,
      truncatedSfc: truncatedSfc.length,
      badChecksumSfc: badChecksumSfc.length,
      badResetVecSfc: badResetVecSfc.length,
      hiromSfc: hiromSfc.length,
      badImportWasm: badImportWasm.length,
      oversizedMemWasm: oversizedMemWasm.length,
      startSectionWasm: startSectionWasm.length,
    },
    null,
    2
  )
);
