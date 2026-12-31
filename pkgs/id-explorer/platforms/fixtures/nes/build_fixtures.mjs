#!/usr/bin/env node
// Reproducible clean-room 6502 assembler & fixture generator for NES (#31719).
// Produces:
//   - homebrew.nes          (Mapper 0 NROM-128 + 8 KiB CHR, battery SRAM flag,
//                            real 6502 code, background arena, moving 16x16
//                            beacon sprite controlled by $4016, SRAM counters
//                            at $6000-$6004)
//   - bad-magic.nes         (invalid magic header)
//   - unsupported-mapper.nes (Mapper 99 — outside allowlist {0, 1, 2, 3, 4, 7, 11, 66})
//   - truncated.nes         (valid header claiming 32 KiB PRG, truncated body)
//   - trainer-flag.nes      (sets trainer bit 0x04 in header byte 6)
//   - bad-import.wasm       (WASM declaring an import section id 2)
//   - oversized-mem.wasm    (WASM declaring memory exceeding 4 MiB descriptor cap)
//   - start-section.wasm    (WASM declaring a start section id 8)
//   - manifest.json         (id.cartridge-manifest/v1 array)
// Argument contract (#3352): takes NO arguments; any argument exits 2.

import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

if (process.argv.length > 2) {
  console.error(
    `usage: build_fixtures.mjs (takes no arguments; unexpected argument: ${process.argv[2]})`
  );
  process.exit(2);
}

const HERE = path.dirname(fileURLToPath(import.meta.url));
const NOTICE_PATH = "pkgs/id-explorer/platforms/notices/nes.json";
const RELEASE_DATE = "2026-12-25";

// Tiny deterministic 2-pass 6502 assembler (supports labels & all addressing modes used here).
class Asm6502 {
  constructor(origin) {
    this.origin = origin;
    this.ops = [];
    this.labels = new Map();
    this.pc = origin;
  }

  label(name) {
    if (this.labels.has(name)) {
      throw new Error(`Duplicate label: ${name}`);
    }
    this.labels.set(name, this.pc);
    return this;
  }

  emit(bytes) {
    for (const b of bytes) {
      this.ops.push({ kind: "byte", value: b & 0xff });
      this.pc += 1;
    }
    return this;
  }

  op(opcode) {
    return this.emit([opcode]);
  }

  opImm(opcode, val) {
    return this.emit([opcode, val & 0xff]);
  }

  opZp(opcode, addr) {
    return this.emit([opcode, addr & 0xff]);
  }

  opAbs(opcode, target) {
    this.ops.push({ kind: "byte", value: opcode });
    this.ops.push({ kind: "word", target });
    this.pc += 3;
    return this;
  }

  opRel(opcode, labelName) {
    const branchNextPc = this.pc + 2;
    this.ops.push({ kind: "byte", value: opcode });
    this.ops.push({ kind: "rel", target: labelName, from: branchNextPc });
    this.pc += 2;
    return this;
  }

  bytes(arr) {
    return this.emit(arr);
  }

  padTo(addr, fill = 0xff) {
    if (addr < this.pc) {
      throw new Error(`padTo(0x${addr.toString(16)}) behind pc 0x${this.pc.toString(16)}`);
    }
    while (this.pc < addr) {
      this.ops.push({ kind: "byte", value: fill & 0xff });
      this.pc += 1;
    }
    return this;
  }

  word(target) {
    this.ops.push({ kind: "word", target });
    this.pc += 2;
    return this;
  }

  resolve(target) {
    if (typeof target === "number") return target & 0xffff;
    if (!this.labels.has(target)) {
      throw new Error(`Undefined label: ${target}`);
    }
    return this.labels.get(target);
  }

  build() {
    const out = [];
    for (const item of this.ops) {
      if (item.kind === "byte") {
        out.push(item.value);
      } else if (item.kind === "word") {
        const v = this.resolve(item.target);
        out.push(v & 0xff, (v >> 8) & 0xff);
      } else if (item.kind === "rel") {
        const target = this.resolve(item.target);
        const delta = target - item.from;
        if (delta < -128 || delta > 127) {
          throw new Error(`Branch out of range to ${item.target}: ${delta}`);
        }
        out.push(delta & 0xff);
      }
    }
    return Uint8Array.from(out);
  }
}

// Helper: encode an 8x8 2bpp NES CHR tile from 8 rows of 8 chars ('.','1','2','3').
function encodeTile(rows) {
  if (rows.length !== 8) throw new Error("CHR tile must have 8 rows");
  const lo = new Uint8Array(8);
  const hi = new Uint8Array(8);
  for (let y = 0; y < 8; y += 1) {
    const row = rows[y];
    if (row.length !== 8) throw new Error("CHR tile row must have 8 cols");
    let b0 = 0;
    let b1 = 0;
    for (let x = 0; x < 8; x += 1) {
      const ch = row[x];
      const bit = 7 - x;
      const val = ch === "1" ? 1 : ch === "2" ? 2 : ch === "3" ? 3 : 0;
      if (val & 1) b0 |= 1 << bit;
      if (val & 2) b1 |= 1 << bit;
    }
    lo[y] = b0;
    hi[y] = b1;
  }
  const tile = new Uint8Array(16);
  tile.set(lo, 0);
  tile.set(hi, 8);
  return tile;
}

function buildChrRom() {
  const chr = new Uint8Array(8192);
  // Tile 0: empty background (color 0)
  // Tile 1: subtle geometric floor checker
  chr.set(
    encodeTile([
      "11111111",
      "1......1",
      "1.2..2.1",
      "1......1",
      "1......1",
      "1.2..2.1",
      "1......1",
      "11111111",
    ]),
    1 * 16
  );
  // Tile 2: bright solid arena border brick
  chr.set(
    encodeTile([
      "33333333",
      "32222223",
      "32111123",
      "32133123",
      "32133123",
      "32111123",
      "32222223",
      "33333333",
    ]),
    2 * 16
  );
  // Tile 3: diagonal accent stripe for center pillar
  chr.set(
    encodeTile([
      "22333322",
      "23111132",
      "31222213",
      "31233213",
      "31233213",
      "31222213",
      "23111132",
      "22333322",
    ]),
    3 * 16
  );
  // Tile 4: beacon sprite quadrant TL (normal)
  chr.set(
    encodeTile([
      "....3333",
      "..332222",
      ".3221111",
      ".3213333",
      "32132222",
      "32132111",
      "32132133",
      "32132133",
    ]),
    4 * 16
  );
  // Tile 5: beacon sprite quadrant TR
  chr.set(
    encodeTile([
      "3333....",
      "222233..",
      "1111223.",
      "3333123.",
      "22223123",
      "11123123",
      "33123123",
      "33123123",
    ]),
    5 * 16
  );
  // Tile 6: beacon sprite quadrant BL
  chr.set(
    encodeTile([
      "32132133",
      "32132133",
      "32132111",
      "32132222",
      ".3213333",
      ".3221111",
      "..332222",
      "....3333",
    ]),
    6 * 16
  );
  // Tile 7: beacon sprite quadrant BR
  chr.set(
    encodeTile([
      "33123123",
      "33123123",
      "11123123",
      "22223123",
      "3333123.",
      "1111223.",
      "222233..",
      "3333....",
    ]),
    7 * 16
  );
  // Tile 8: pressed-A solid star quadrant
  chr.set(
    encodeTile([
      "33333333",
      "31111113",
      "31333313",
      "31322313",
      "31322313",
      "31333313",
      "31111113",
      "33333333",
    ]),
    8 * 16
  );
  return chr;
}

function makeInesHeader({ prg16k, chr8k, flags6 = 0, flags7 = 0, byte8 = 0, byte9 = 0 }) {
  return Uint8Array.from([
    0x4e, 0x45, 0x53, 0x1a, // "NES\x1a"
    prg16k & 0xff,
    chr8k & 0xff,
    flags6 & 0xff,
    flags7 & 0xff,
    byte8 & 0xff,
    byte9 & 0xff,
    0, 0, 0, 0, 0, 0,
  ]);
}

function buildHomebrewNes() {
  // Zero page variables:
  const ZP_X = 0x00;
  const ZP_Y = 0x01;
  const ZP_BTN = 0x02;
  const ZP_FRAME = 0x03;
  const ZP_TILE = 0x04;
  const ZP_ATTR = 0x05;
  const ZP_TMP = 0x06;
  const ZP_NMI = 0x07;

  // Battery SRAM addresses ($6000-$7FFF):
  const SRAM_A_LO = 0x6000;
  const SRAM_A_HI = 0x6001;
  const SRAM_X = 0x6002;
  const SRAM_Y = 0x6003;
  const SRAM_START = 0x6004;

  // OAM DMA shadow buffer at $0200-$02FF
  const OAM = 0x0200;

  const a = new Asm6502(0xc000);

  // ---- RESET ----
  a.label("RESET");
  a.op(0x78); // SEI
  a.op(0xd8); // CLD
  a.opImm(0xa9, 0x00); // LDA #$00
  a.opAbs(0x8d, 0x2000); // STA PPUCTRL (disable NMI)
  a.opAbs(0x8d, 0x2001); // STA PPUMASK (disable rendering)
  a.opImm(0xa2, 0xff); // LDX #$FF
  a.op(0x9a); // TXS

  // Wait for first VBlank
  a.label("WAIT_VB1");
  a.opAbs(0x2c, 0x2002); // BIT PPUSTATUS
  a.opRel(0x10, "WAIT_VB1"); // BPL WAIT_VB1

  // Clear internal WRAM ($0000-$07FF) without touching battery SRAM ($6000+)
  a.opImm(0xa9, 0x00);
  a.opImm(0xa2, 0x00);
  a.label("CLR_RAM");
  a.opZp(0x95, 0x00); // STA $00,X
  a.opAbs(0x9d, 0x0100); // STA $0100,X
  a.opAbs(0x9d, 0x0300); // STA $0300,X
  a.opAbs(0x9d, 0x0400); // STA $0400,X
  a.opAbs(0x9d, 0x0500); // STA $0500,X
  a.opAbs(0x9d, 0x0600); // STA $0600,X
  a.opAbs(0x9d, 0x0700); // STA $0700,X
  a.opImm(0xa9, 0xfe); // Hide unused sprites off-screen
  a.opAbs(0x9d, OAM); // STA $0200,X
  a.opImm(0xa9, 0x00);
  a.op(0xe8); // INX
  a.opRel(0xd0, "CLR_RAM");

  // Wait for second VBlank (PPU warm-up)
  a.label("WAIT_VB2");
  a.opAbs(0x2c, 0x2002);
  a.opRel(0x10, "WAIT_VB2");

  // Load 32 bytes of palette into $3F00
  a.opAbs(0x2c, 0x2002); // Reset latch
  a.opImm(0xa9, 0x3f);
  a.opAbs(0x8d, 0x2006);
  a.opImm(0xa9, 0x00);
  a.opAbs(0x8d, 0x2006);
  a.opImm(0xa2, 0x00);
  a.label("LOAD_PAL");
  a.opAbs(0xbd, "PALETTE"); // LDA PALETTE,X
  a.opAbs(0x8d, 0x2007); // STA PPUDATA
  a.op(0xe8);
  a.opImm(0xe0, 32); // CPX #32
  a.opRel(0xd0, "LOAD_PAL");

  // Draw bordered geometric arena in nametable $2000 (30 rows x 32 cols)
  a.opAbs(0x2c, 0x2002);
  a.opImm(0xa9, 0x20);
  a.opAbs(0x8d, 0x2006);
  a.opImm(0xa9, 0x00);
  a.opAbs(0x8d, 0x2006);

  a.opImm(0xa0, 0x00); // Y = row (0..29)
  a.label("NT_ROW");
  a.opImm(0xa2, 0x00); // X = col (0..31)
  a.label("NT_COL");
  // Default tile = 1 (floor checker)
  a.opImm(0xa9, 0x01);
  a.opImm(0xc0, 0x00); // top border?
  a.opRel(0xf0, "TILE_BORDER");
  a.opImm(0xc0, 29); // bottom border?
  a.opRel(0xf0, "TILE_BORDER");
  a.opImm(0xe0, 0x00); // left border?
  a.opRel(0xf0, "TILE_BORDER");
  a.opImm(0xe0, 31); // right border?
  a.opRel(0xf0, "TILE_BORDER");
  // Center decorative pillar at rows 12..15, cols 14..17
  a.opImm(0xc0, 12);
  a.opRel(0x90, "TILE_OUT");
  a.opImm(0xc0, 16);
  a.opRel(0xb0, "TILE_OUT");
  a.opImm(0xe0, 14);
  a.opRel(0x90, "TILE_OUT");
  a.opImm(0xe0, 18);
  a.opRel(0xb0, "TILE_OUT");
  a.opImm(0xa9, 0x03);
  a.opAbs(0x4c, "TILE_OUT");
  a.label("TILE_BORDER");
  a.opImm(0xa9, 0x02);
  a.label("TILE_OUT");
  a.opAbs(0x8d, 0x2007); // STA PPUDATA
  a.op(0xe8); // INX
  a.opImm(0xe0, 32);
  a.opRel(0xd0, "NT_COL");
  a.op(0xc8); // INY
  a.opImm(0xc0, 30);
  a.opRel(0xd0, "NT_ROW");

  // Initialize player sprite state
  a.opImm(0xa9, 120);
  a.opZp(0x85, ZP_X);
  a.opImm(0xa9, 112);
  a.opZp(0x85, ZP_Y);
  a.opImm(0xa9, 0x00);
  a.opZp(0x85, ZP_ATTR);
  a.opZp(0xa5, ZP_X);
  a.opAbs(0x8d, SRAM_X);
  a.opZp(0xa5, ZP_Y);
  a.opAbs(0x8d, SRAM_Y);

  // Build initial 16x16 metasprite in OAM shadow buffer
  a.opAbs(0x20, "BUILD_OAM");

  // Trigger initial OAM DMA
  a.opImm(0xa9, 0x00);
  a.opAbs(0x8d, 0x2003); // OAMADDR = 0
  a.opImm(0xa9, 0x02);
  a.opAbs(0x8d, 0x4014); // OAMDMA from $0200

  // Reset scroll to (0,0)
  a.opAbs(0x2c, 0x2002);
  a.opImm(0xa9, 0x00);
  a.opAbs(0x8d, 0x2005);
  a.opAbs(0x8d, 0x2005);

  // Enable NMI ($80) and enable BG + Sprites + left-8px ($1E)
  a.opImm(0xa9, 0x80);
  a.opAbs(0x8d, 0x2000);
  a.opImm(0xa9, 0x1e);
  a.opAbs(0x8d, 0x2001);

  // Main loop: wait for NMI flag
  a.label("MAIN_LOOP");
  a.opZp(0xa5, ZP_NMI);
  a.opRel(0xf0, "MAIN_LOOP");
  a.opImm(0xa9, 0x00);
  a.opZp(0x85, ZP_NMI);
  a.opAbs(0x4c, "MAIN_LOOP");

  // ---- NMI Handler ----
  a.label("NMI");
  a.op(0x48); // PHA
  a.op(0x8a); // TXA
  a.op(0x48); // PHA
  a.op(0x98); // TYA
  a.op(0x48); // PHA

  // DMA shadow OAM to PPU
  a.opImm(0xa9, 0x00);
  a.opAbs(0x8d, 0x2003);
  a.opImm(0xa9, 0x02);
  a.opAbs(0x8d, 0x4014);

  // Reset scroll
  a.opAbs(0x2c, 0x2002);
  a.opImm(0xa9, 0x00);
  a.opAbs(0x8d, 0x2005);
  a.opAbs(0x8d, 0x2005);

  // Read Controller 1 ($4016): strobe 1->0 then shift 8 bits LSB-first into ZP_BTN
  a.opImm(0xa9, 0x01);
  a.opAbs(0x8d, 0x4016);
  a.opImm(0xa9, 0x00);
  a.opAbs(0x8d, 0x4016);
  a.opImm(0xa2, 8);
  a.opImm(0xa9, 0x00);
  a.opZp(0x85, ZP_BTN);
  a.label("READ_PAD");
  a.opAbs(0xad, 0x4016); // LDA $4016
  a.op(0x4a); // LSR A -> carry = button bit
  a.opZp(0x66, ZP_BTN); // ROR ZP_BTN (after 8 reads: bit0=A, bit3=Start, bit4=Up, bit5=Down, bit6=Left, bit7=Right)
  a.op(0xca); // DEX
  a.opRel(0xd0, "READ_PAD");

  // Right (0x80)
  a.opZp(0xa5, ZP_BTN);
  a.opImm(0x29, 0x80);
  a.opRel(0xf0, "CHK_LEFT");
  a.opZp(0xa5, ZP_X);
  a.opImm(0xc9, 224);
  a.opRel(0xb0, "CHK_LEFT");
  a.op(0x18);
  a.opImm(0x69, 4);
  a.opZp(0x85, ZP_X);

  // Left (0x40)
  a.label("CHK_LEFT");
  a.opZp(0xa5, ZP_BTN);
  a.opImm(0x29, 0x40);
  a.opRel(0xf0, "CHK_DOWN");
  a.opZp(0xa5, ZP_X);
  a.opImm(0xc9, 16);
  a.opRel(0x90, "CHK_DOWN");
  a.op(0x38);
  a.opImm(0xe9, 4);
  a.opZp(0x85, ZP_X);

  // Down (0x20)
  a.label("CHK_DOWN");
  a.opZp(0xa5, ZP_BTN);
  a.opImm(0x29, 0x20);
  a.opRel(0xf0, "CHK_UP");
  a.opZp(0xa5, ZP_Y);
  a.opImm(0xc9, 208);
  a.opRel(0xb0, "CHK_UP");
  a.op(0x18);
  a.opImm(0x69, 4);
  a.opZp(0x85, ZP_Y);

  // Up (0x10)
  a.label("CHK_UP");
  a.opZp(0xa5, ZP_BTN);
  a.opImm(0x29, 0x10);
  a.opRel(0xf0, "CHK_A");
  a.opZp(0xa5, ZP_Y);
  a.opImm(0xc9, 16);
  a.opRel(0x90, "CHK_A");
  a.op(0x38);
  a.opImm(0xe9, 4);
  a.opZp(0x85, ZP_Y);

  // Button A (0x01): swap sprite tile/palette AND increment 16-bit battery SRAM counter ($6000-$6001)
  a.label("CHK_A");
  a.opImm(0xa9, 0x00);
  a.opZp(0x85, ZP_ATTR);
  a.opZp(0x85, ZP_TILE);
  a.opZp(0xa5, ZP_BTN);
  a.opImm(0x29, 0x01);
  a.opRel(0xf0, "CHK_START");
  a.opImm(0xa9, 0x01);
  a.opZp(0x85, ZP_ATTR);
  a.opZp(0x85, ZP_TILE);
  a.opAbs(0xad, SRAM_A_LO);
  a.op(0x18);
  a.opImm(0x69, 0x01);
  a.opAbs(0x8d, SRAM_A_LO);
  a.opRel(0x90, "CHK_START");
  a.opAbs(0xad, SRAM_A_HI);
  a.op(0x18);
  a.opImm(0x69, 0x01);
  a.opAbs(0x8d, SRAM_A_HI);

  // Button Start (0x08): increment SRAM_START ($6004)
  a.label("CHK_START");
  a.opZp(0xa5, ZP_BTN);
  a.opImm(0x29, 0x08);
  a.opRel(0xf0, "SAVE_POS");
  a.opAbs(0xad, SRAM_START);
  a.op(0x18);
  a.opImm(0x69, 0x01);
  a.opAbs(0x8d, SRAM_START);

  // Persist current X/Y coordinates into battery SRAM
  a.label("SAVE_POS");
  a.opZp(0xa5, ZP_X);
  a.opAbs(0x8d, SRAM_X);
  a.opZp(0xa5, ZP_Y);
  a.opAbs(0x8d, SRAM_Y);

  // Rebuild 16x16 metasprite in OAM shadow buffer
  a.opAbs(0x20, "BUILD_OAM");

  a.opZp(0xe6, ZP_FRAME);
  a.opImm(0xa9, 0x01);
  a.opZp(0x85, ZP_NMI);

  a.op(0x68); // PLA
  a.op(0xa8); // TAY
  a.op(0x68); // PLA
  a.op(0xaa); // TAX
  a.op(0x68); // PLA
  a.op(0x40); // RTI

  // ---- Subroutine: BUILD_OAM ----
  // Places 4 sprites (2x2 metasprite) at (ZP_X, ZP_Y)
  a.label("BUILD_OAM");
  // Check if A pressed (ZP_TILE != 0 -> tile 8 star)
  a.opZp(0xa5, ZP_TILE);
  a.opRel(0xd0, "OAM_STAR");

  // Normal diamond beacon (tiles 4,5,6,7)
  a.opImm(0xa9, 4);
  a.opAbs(0x8d, OAM + 1);
  a.opImm(0xa9, 5);
  a.opAbs(0x8d, OAM + 5);
  a.opImm(0xa9, 6);
  a.opAbs(0x8d, OAM + 9);
  a.opImm(0xa9, 7);
  a.opAbs(0x8d, OAM + 13);
  a.opAbs(0x4c, "OAM_COORDS");

  a.label("OAM_STAR");
  a.opImm(0xa9, 8);
  a.opAbs(0x8d, OAM + 1);
  a.opAbs(0x8d, OAM + 5);
  a.opAbs(0x8d, OAM + 9);
  a.opAbs(0x8d, OAM + 13);

  a.label("OAM_COORDS");
  // Attributes
  a.opZp(0xa5, ZP_ATTR);
  a.opAbs(0x8d, OAM + 2);
  a.opAbs(0x8d, OAM + 6);
  a.opAbs(0x8d, OAM + 10);
  a.opAbs(0x8d, OAM + 14);
  // Y positions
  a.opZp(0xa5, ZP_Y);
  a.opAbs(0x8d, OAM + 0);
  a.opAbs(0x8d, OAM + 4);
  a.op(0x18);
  a.opImm(0x69, 8);
  a.opAbs(0x8d, OAM + 8);
  a.opAbs(0x8d, OAM + 12);
  // X positions
  a.opZp(0xa5, ZP_X);
  a.opAbs(0x8d, OAM + 3);
  a.opAbs(0x8d, OAM + 11);
  a.op(0x18);
  a.opImm(0x69, 8);
  a.opAbs(0x8d, OAM + 7);
  a.opAbs(0x8d, OAM + 15);
  a.op(0x60); // RTS

  // ---- IRQ/BRK handler ----
  a.label("IRQ");
  a.op(0x40); // RTI

  // ---- Palette table (32 bytes) ----
  a.label("PALETTE");
  a.bytes([
    // BG palettes: deep navy sky, cyan/teal checker, amber/white borders
    0x0f, 0x01, 0x11, 0x30,
    0x0f, 0x06, 0x16, 0x27,
    0x0f, 0x09, 0x19, 0x2a,
    0x0f, 0x03, 0x13, 0x23,
    // Sprite palettes: bright coral/gold beacon, cyan/white pressed-A pulse
    0x0f, 0x16, 0x27, 0x30,
    0x0f, 0x12, 0x21, 0x30,
    0x0f, 0x1a, 0x2a, 0x30,
    0x0f, 0x14, 0x24, 0x30,
  ]);

  // Vectors at $FFFA-$FFFF
  a.padTo(0xfffa, 0xff);
  a.word("NMI");
  a.word("RESET");
  a.word("IRQ");
  a.padTo(0x10000, 0xff);

  const prg = a.build();
  if (prg.length !== 16384) {
    throw new Error(`Expected 16384-byte PRG-ROM, got ${prg.length}`);
  }
  const chr = buildChrRom();
  // flags6: vertical mirroring (0x01) | battery-backed SRAM (0x02) = 0x03
  const header = makeInesHeader({ prg16k: 1, chr8k: 1, flags6: 0x03, flags7: 0x00 });
  const rom = new Uint8Array(header.length + prg.length + chr.length);
  rom.set(header, 0);
  rom.set(prg, header.length);
  rom.set(chr, header.length + prg.length);
  return rom;
}

function encodeWasmStr(s) {
  const b = Buffer.from(s, "utf8");
  return Buffer.concat([Buffer.from([b.length]), b]);
}

function wasmSection(id, payload) {
  return Buffer.concat([Buffer.from([id, payload.length]), payload]);
}

function sha256Hex(bytes) {
  return crypto.createHash("sha256").update(bytes).digest("hex");
}

function writeFixture(filename, bytes) {
  const full = path.join(HERE, filename);
  fs.writeFileSync(full, bytes);
  return { filename, bytes };
}

function main() {
  const homebrew = buildHomebrewNes();
  writeFixture("homebrew.nes", homebrew);

  // Negative .nes fixtures
  const badMagic = new Uint8Array(homebrew);
  badMagic[0] = 0x42; // 'B'
  badMagic[1] = 0x41; // 'A'
  badMagic[2] = 0x44; // 'D'
  badMagic[3] = 0x00;
  writeFixture("bad-magic.nes", badMagic);

  // Mapper 99 (0x63) — outside allowlist {0, 1, 2, 3, 4, 7, 11, 66}
  const unsupportedMapper = new Uint8Array(homebrew);
  unsupportedMapper[6] = 0x30; // mapper low nibble = 3
  unsupportedMapper[7] = 0x60; // mapper high nibble = 6 -> 0x63 = 99
  writeFixture("unsupported-mapper.nes", unsupportedMapper);

  // Truncated ROM (header claims 2x16 KiB = 32 KiB PRG, file has only 1 KiB)
  const truncated = new Uint8Array(16 + 1024);
  truncated.set(makeInesHeader({ prg16k: 2, chr8k: 1, flags6: 0x00, flags7: 0x00 }), 0);
  writeFixture("truncated.nes", truncated);

  // Trainer flag set (header byte 6 bit 2 = 0x04)
  const trainer = new Uint8Array(homebrew);
  trainer[6] = 0x04;
  writeFixture("trainer-flag.nes", trainer);

  // Negative .wasm fixtures (for validateNesCoreWasm)
  const wasmHeader = Buffer.from([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

  // 1. bad-import.wasm: declares Import section (id 2) importing env.host_fn
  const badImport = Buffer.concat([
    wasmHeader,
    wasmSection(1, Buffer.from([1, 0x60, 0, 0])), // type 0: ()->()
    wasmSection(
      2,
      Buffer.concat([
        Buffer.from([1]), // 1 import
        encodeWasmStr("env"),
        encodeWasmStr("host_fn"),
        Buffer.from([0x00, 0x00]), // func, type index 0
      ])
    ),
  ]);
  writeFixture("bad-import.wasm", badImport);

  // 2. oversized-mem.wasm: memory section (id 5) declaring max = 512 pages (32 MiB > 4 MiB cap)
  const oversizedMem = Buffer.concat([
    wasmHeader,
    wasmSection(5, Buffer.from([1, 0x01, 0x80, 0x02, 0x80, 0x04])), // min=256 (16 MiB), max=512 (32 MiB)
  ]);
  writeFixture("oversized-mem.wasm", oversizedMem);

  // 3. start-section.wasm: declares Start section (id 8)
  const startSection = Buffer.concat([
    wasmHeader,
    wasmSection(1, Buffer.from([1, 0x60, 0, 0])),
    wasmSection(3, Buffer.from([1, 0])),
    wasmSection(8, Buffer.from([0])),
    wasmSection(10, Buffer.from([1, 2, 0, 0x0b])),
  ]);
  writeFixture("start-section.wasm", startSection);

  const hbSha = sha256Hex(homebrew);
  const manifest = [
    {
      schema: "id.cartridge-manifest/v1",
      cartridgeId: "nes/homebrew",
      systemId: "nes",
      profileId: "ntsc-nrom-homebrew",
      title: "Beacon NES",
      creator: "developing.today",
      releaseDate: RELEASE_DATE,
      spdx: "MIT",
      upstreamUrl: "https://github.com/developing-today/code",
      upstreamRevision: "original",
      sha256: hbSha,
      sizeBytes: homebrew.length,
      description:
        "Original clean-room NROM-128 NES homebrew fixture exercising 6502 CPU execution, VBlank NMI, PPU nametable arena, 16x16 metasprite OAM DMA, $4016 controller polling, and battery SRAM ($6000-$6004).",
      licenseEvidence: NOTICE_PATH,
      quirks: {
        mapper: 0,
        mirroring: "vertical",
        batterySram: true,
        audio: "none",
      },
      keyMap: {
        ArrowUp: "Move beacon up",
        ArrowDown: "Move beacon down",
        ArrowLeft: "Move beacon left",
        ArrowRight: "Move beacon right",
        z: "Button A (star sprite & SRAM counter)",
        x: "Button B",
        Shift: "Select",
        Enter: "Start (SRAM counter)",
      },
      deepLink: `/try/system/nes/cart/homebrew/?sha256=${hbSha.slice(0, 12)}`,
    },
  ];
  fs.writeFileSync(path.join(HERE, "manifest.json"), `${JSON.stringify(manifest, null, 2)}\n`);
  console.log(`Built homebrew.nes (${homebrew.length} B, sha256=${hbSha}) and negative fixtures.`);
}

main();
