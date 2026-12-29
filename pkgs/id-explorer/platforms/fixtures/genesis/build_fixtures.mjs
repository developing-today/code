#!/usr/bin/env node
// Clean-room Motorola 68000 mini-assembler & Sega Genesis / Mega Drive fixture builder.
// Argument contract (#3352): takes NO arguments; any argument exits 2.
// Generates genuine homebrew.md (68K vector table + "SEGA MEGA DRIVE " header + real 68K opcodes),
// negative ROM fixtures, negative WASM fixtures, and manifest.json (id.cartridge-manifest/v1).

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { sha256Hex } from "../../sha256.mjs";

if (process.argv.length > 2) {
  process.stderr.write("usage: node build_fixtures.mjs  (takes no arguments)\n");
  process.exit(2);
}

const HERE = path.dirname(fileURLToPath(import.meta.url));

// ---------- Motorola 68000 Big-Endian Mini-Assembler ----------

class M68kBuilder {
  constructor() {
    this.buf = new Uint8Array(8192);
    this.pos = 0x0200; // Code starts right after 512-byte vector table + Sega header
    this.labels = new Map();
    this.fixups = [];
  }

  label(name) {
    this.labels.set(name, this.pos);
  }

  w16(val) {
    const u = val & 0xffff;
    this.buf[this.pos++] = (u >> 8) & 0xff;
    this.buf[this.pos++] = u & 0xff;
  }

  w32(val) {
    const u = val >>> 0;
    this.buf[this.pos++] = (u >>> 24) & 0xff;
    this.buf[this.pos++] = (u >>> 16) & 0xff;
    this.buf[this.pos++] = (u >>> 8) & 0xff;
    this.buf[this.pos++] = u & 0xff;
  }

  // MOVEA.L #imm32, An
  moveaLImm(an, imm32) {
    this.w16(0x207c | ((an & 7) << 9));
    this.w32(imm32);
  }

  // MOVE.W #imm16, (An)
  moveWImmToInd(an, imm16) {
    this.w16(0x30bc | ((an & 7) << 9));
    this.w16(imm16);
  }

  // MOVE.L #imm32, (An)
  moveLImmToInd(an, imm32) {
    this.w16(0x20bc | ((an & 7) << 9));
    this.w32(imm32);
  }

  // MOVE.W #imm16, Dn
  moveWImmToD(dn, imm16) {
    this.w16(0x303c | ((dn & 7) << 9));
    this.w16(imm16);
  }

  // MOVE.L #imm32, Dn
  moveLImmToD(dn, imm32) {
    this.w16(0x203c | ((dn & 7) << 9));
    this.w32(imm32);
  }

  // MOVEQ #imm8, Dn
  moveq(dn, imm8) {
    this.w16(0x7000 | ((dn & 7) << 9) | (imm8 & 0xff));
  }

  // MOVE.W Dn, (An)
  moveWDToInd(dn, an) {
    this.w16(0x3080 | ((an & 7) << 9) | (dn & 7));
  }

  // MOVE.L Dn, (An)
  moveLDToInd(dn, an) {
    this.w16(0x2080 | ((an & 7) << 9) | (dn & 7));
  }

  // MOVE.W #imm16, d16(An)
  moveWImmToDisp(an, disp16, imm16) {
    this.w16(0x317c | ((an & 7) << 9));
    this.w16(imm16);
    this.w16(disp16 & 0xffff);
  }

  // MOVE.L #imm32, d16(An)
  moveLImmToDisp(an, disp16, imm32) {
    this.w16(0x217c | ((an & 7) << 9));
    this.w32(imm32);
    this.w16(disp16 & 0xffff);
  }

  // MOVE.W d16(An), Dn
  moveWDispToD(an, disp16, dn) {
    this.w16(0x3028 | ((dn & 7) << 9) | (an & 7));
    this.w16(disp16 & 0xffff);
  }

  // MOVE.W Dn, d16(An)
  moveWDToDisp(dn, an, disp16) {
    this.w16(0x3140 | ((an & 7) << 9) | (dn & 7));
    this.w16(disp16 & 0xffff);
  }

  // MOVE.B #imm8, (xxx).L
  moveBImmToAbsL(addr32, imm8) {
    this.w16(0x13fc);
    this.w16(imm8 & 0xff);
    this.w32(addr32);
  }

  // MOVE.B (xxx).L, Dn
  moveBAbsLToD(addr32, dn) {
    this.w16(0x1039 | ((dn & 7) << 9));
    this.w32(addr32);
  }

  // MOVE.W (An)+, Dn
  moveWPostIncToD(an, dn) {
    this.w16(0x3018 | ((dn & 7) << 9) | (an & 7));
  }

  // MOVE.W #imm16, SR
  moveWImmToSr(imm16) {
    this.w16(0x46fc);
    this.w16(imm16);
  }

  // ADDQ.L #q, (An)
  addqLToInd(q, an) {
    this.w16(0x5090 | (((q & 7) << 9)) | (an & 7));
  }

  // ADDQ.W #q, d16(An)
  addqWToDisp(q, an, disp16) {
    this.w16(0x5068 | (((q & 7) << 9)) | (an & 7));
    this.w16(disp16 & 0xffff);
  }

  // ADDQ.W #q, Dn
  addqWToD(q, dn) {
    this.w16(0x5040 | ((q & 7) << 9) | (dn & 7));
  }

  // SUBQ.W #q, Dn
  subqWToD(q, dn) {
    this.w16(0x5140 | ((q & 7) << 9) | (dn & 7));
  }

  // ADD.W Ds, Dd
  addWReg(ds, dd) {
    this.w16(0xd040 | ((dd & 7) << 9) | (ds & 7));
  }

  // ANDI.W #imm16, Dn
  andiW(dn, imm16) {
    this.w16(0x0240 | (dn & 7));
    this.w16(imm16);
  }

  // ORI.L #imm32, Dn
  oriL(dn, imm32) {
    this.w16(0x0080 | (dn & 7));
    this.w32(imm32);
  }

  // CMPI.W #imm16, Dn
  cmpiW(dn, imm16) {
    this.w16(0x0c40 | (dn & 7));
    this.w16(imm16);
  }

  // LSL.W #cnt, Dn (cnt 1..8)
  lslWImm(cnt, dn) {
    this.w16(0xe148 | (((cnt & 7) << 9)) | (dn & 7));
  }

  // LSL.L #cnt, Dn (cnt 1..8)
  lslLImm(cnt, dn) {
    this.w16(0xe188 | (((cnt & 7) << 9)) | (dn & 7));
  }

  // SWAP Dn
  swap(dn) {
    this.w16(0x4840 | (dn & 7));
  }

  // BTST #bit, Dn
  btstImmD(bit, dn) {
    this.w16(0x0800 | (dn & 7));
    this.w16(bit & 31);
  }

  // DBF Dn, label
  dbf(dn, targetLabel) {
    this.w16(0x51c8 | (dn & 7));
    const base = this.pos;
    this.fixups.push({ pos: this.pos, base, label: targetLabel, kind: "rel16" });
    this.w16(0);
  }

  // BRA.W label
  bra(targetLabel) {
    this.w16(0x6000);
    const base = this.pos;
    this.fixups.push({ pos: this.pos, base, label: targetLabel, kind: "rel16" });
    this.w16(0);
  }

  // BSR.W label
  bsr(targetLabel) {
    this.w16(0x6100);
    const base = this.pos;
    this.fixups.push({ pos: this.pos, base, label: targetLabel, kind: "rel16" });
    this.w16(0);
  }

  // Bcc.W label (cc: 6=NE, 7=EQ, 12=GE, 13=LT, 14=GT, 15=LE)
  bcc(cc, targetLabel) {
    this.w16(0x6000 | ((cc & 0xf) << 8));
    const base = this.pos;
    this.fixups.push({ pos: this.pos, base, label: targetLabel, kind: "rel16" });
    this.w16(0);
  }

  // LEA label(PC), An
  leaPc(targetLabel, an) {
    this.w16(0x41fa | ((an & 7) << 9));
    const base = this.pos;
    this.fixups.push({ pos: this.pos, base, label: targetLabel, kind: "rel16" });
    this.w16(0);
  }

  // MOVE.W d8(An, Dn.W), Dm  (index reg = Dn word)
  moveWIdxToD(an, idxDn, dstDn) {
    this.w16(0x3030 | ((dstDn & 7) << 9) | (an & 7));
    this.w16((idxDn & 7) << 12); // D-reg, word, disp=0
  }

  nop() {
    this.w16(0x4e71);
  }

  rts() {
    this.w16(0x4e75);
  }

  rte() {
    this.w16(0x4e73);
  }

  stop(imm16) {
    this.w16(0x4e72);
    this.w16(imm16);
  }

  finalize({ consoleMagic = "SEGA MEGA DRIVE ", title = "HOMEBREW BEACON (GENESIS)" } = {}) {
    // Resolve branch/LEA fixups
    for (const fx of this.fixups) {
      const target = this.labels.get(fx.label);
      if (target === undefined) {
        throw new Error(`Unresolved 68K label: ${fx.label}`);
      }
      const disp = target - fx.base;
      if (disp < -32768 || disp > 32767) {
        throw new Error(`68K rel16 displacement out of range for ${fx.label}: ${disp}`);
      }
      const u = disp & 0xffff;
      this.buf[fx.pos] = (u >> 8) & 0xff;
      this.buf[fx.pos + 1] = u & 0xff;
    }

    // Pad ROM to even 16-byte boundary (>= 1024 bytes)
    while (this.pos < 1024 || (this.pos & 15) !== 0) {
      this.buf[this.pos++] = 0;
    }
    const romLen = this.pos;
    const out = this.buf.slice(0, romLen);
    const dv = new DataView(out.buffer);

    // 68000 Vector Table (0x0000..0x00FF)
    const entryAddr = this.labels.get("entry") ?? 0x0200;
    const vblankAddr = this.labels.get("vblank_handler") ?? entryAddr;
    dv.setUint32(0x0000, 0x00fffe00, false); // Initial SSP
    dv.setUint32(0x0004, entryAddr, false); // Initial PC
    dv.setUint32(0x0078, vblankAddr, false); // Level 6 (VBlank) IRQ autovector

    // Sega Mega Drive / Genesis Header (0x0100..0x01FF)
    const writeAscii = (off, str, len) => {
      for (let i = 0; i < len; i++) {
        out[off + i] = i < str.length ? str.charCodeAt(i) & 0x7f : 0x20;
      }
    };
    writeAscii(0x0100, consoleMagic, 16);
    writeAscii(0x0110, "(C)DT   2026.DEC", 16);
    writeAscii(0x0120, title, 48);
    writeAscii(0x0150, title, 48);
    writeAscii(0x0180, "GM 00000001-00", 14);
    writeAscii(0x0190, "J               ", 16);

    // ROM / RAM bounds
    dv.setUint32(0x01a0, 0x00000000, false);
    dv.setUint32(0x01a4, romLen - 1, false);
    dv.setUint32(0x01a8, 0x00ff0000, false);
    dv.setUint32(0x01ac, 0x00ffffff, false);

    // Standard Sega header checksum (sum of 16-bit big-endian words from 0x0200..EOF)
    let sum = 0;
    for (let i = 0x0200; i < romLen; i += 2) {
      sum = (sum + dv.getUint16(i, false)) & 0xffff;
    }
    dv.setUint16(0x018e, sum, false);

    return out;
  }
}

// Genesis 9-bit color: 0000BBB0GGG0RRR0
function cramColor(r3, g3, b3) {
  return ((b3 & 7) << 9) | ((g3 & 7) << 5) | ((r3 & 7) << 1);
}

// Build VDP VRAM write command (32-bit) for address A (0..0xFFFF)
function vdpVramWriteCmd(addr) {
  const hi = 0x4000 | (addr & 0x3fff);
  const lo = (addr >> 14) & 3;
  return (((hi << 16) | lo) >>> 0);
}

function buildHomebrewGenesis(opts = {}) {
  const b = new M68kBuilder();

  // Entry point at 0x0200
  b.label("entry");

  // A0 = VDP Control (0x00C00004), A1 = VDP Data (0x00C00000), A2 = 68K RAM state (0x00FF0000)
  b.moveaLImm(0, 0x00c00004);
  b.moveaLImm(1, 0x00c00000);
  b.moveaLImm(2, 0x00ff0000);

  // Configure VDP registers
  const vdpInitRegs = [
    [0, 0x04], // Mode set 1
    [1, 0x64], // Display enable (0x40) + VInt enable (0x20) + Genesis mode (0x04)
    [2, 0x30], // Plane A nametable at 0xC000
    [4, 0x07], // Plane B nametable at 0xE000
    [7, 0x01], // Backdrop = CRAM index 1
    [11, 0x00], // Full screen scroll
    [13, 0x2c], // HScroll table at 0xB000
    [15, 0x02], // Auto-increment = 2 bytes
    [16, 0x01], // Plane size 64x32 tiles
  ];
  for (const [r, val] of vdpInitRegs) {
    b.moveWImmToInd(0, 0x8000 | (r << 8) | val);
  }

  // Load 8 CRAM palette colors (CRAM write at 0x0000: cmd 0xC0000000)
  b.moveLImmToInd(0, 0xc0000000);
  const initPalette = [
    cramColor(0, 0, 0), // 0: transparent
    cramColor(1, 1, 3), // 1: deep indigo backdrop
    cramColor(1, 5, 7), // 2: cyan border
    cramColor(2, 2, 4), // 3: slate checker
    cramColor(7, 5, 1), // 4: amber gold beacon (dynamic!)
    cramColor(1, 7, 3), // 5: emerald accent
    cramColor(7, 2, 3), // 6: coral
    cramColor(2, 6, 7), // 7: sky blue
  ];
  for (const col of initPalette) {
    b.moveWImmToInd(1, col);
  }

  // Write 4 tile patterns into VRAM starting at tile 1 (VRAM 0x0020)
  b.moveLImmToInd(0, vdpVramWriteCmd(0x0020));

  // Tile 1 (border): solid color 2 (0x2222 per word, 16 words)
  b.moveq(3, 15);
  b.moveWImmToD(4, 0x2222);
  b.label("tile1_loop");
  b.moveWDToInd(4, 1);
  b.dbf(3, "tile1_loop");

  // Tile 2 (checker): alternating 0x3311 / 0x1133 (16 words)
  b.moveq(3, 7);
  b.label("tile2_loop");
  b.moveWImmToInd(1, 0x3311);
  b.moveWImmToInd(1, 0x1133);
  b.dbf(3, "tile2_loop");

  // Tile 3 (beacon): solid color 4 (0x4444, 16 words)
  b.moveq(3, 15);
  b.moveWImmToD(4, 0x4444);
  b.label("tile3_loop");
  b.moveWDToInd(4, 1);
  b.dbf(3, "tile3_loop");

  // Fill Plane A (0xC000, 28 rows x 64 cols = 1792 words) with tile 2
  b.moveLImmToInd(0, vdpVramWriteCmd(0xc000));
  b.moveWImmToD(3, 1791);
  b.moveWImmToD(4, 0x0002);
  b.label("bg_fill_loop");
  b.moveWDToInd(4, 1);
  b.dbf(3, "bg_fill_loop");

  // Draw top border row (row 0, 40 tiles of tile 1)
  b.moveLImmToInd(0, vdpVramWriteCmd(0xc000));
  b.moveq(3, 39);
  b.moveWImmToD(4, 0x0001);
  b.label("top_border_loop");
  b.moveWDToInd(4, 1);
  b.dbf(3, "top_border_loop");

  // Draw bottom border row (row 27 -> 0xC000 + 27*128 = 0xCD80, 40 tiles of tile 1)
  b.moveLImmToInd(0, vdpVramWriteCmd(0xcd80));
  b.moveq(3, 39);
  b.moveWImmToD(4, 0x0001);
  b.label("bot_border_loop");
  b.moveWDToInd(4, 1);
  b.dbf(3, "bot_border_loop");

  // Initialize RAM variables at A2 (0xFF0000)
  // +0: frame_counter (u32 = 0)
  // +4: beacon_x (u16 = 18)
  // +6: beacon_y (u16 = 12)
  // +8: color_idx (u16 = 0)
  // +10: joy_hi (u16 = 0x7F)
  // +12: joy_lo (u16 = 0x33)
  // +14: vblank_ticks (u16 = 0)
  b.moveLImmToDisp(2, 0, 0);
  b.moveWImmToDisp(2, 4, 18);
  b.moveWImmToDisp(2, 6, 12);
  b.moveWImmToDisp(2, 8, 0);
  b.moveWImmToDisp(2, 10, 0x7f);
  b.moveWImmToDisp(2, 12, 0x33);
  b.moveWImmToDisp(2, 14, 0);

  // Configure Joypad 1 TH line as output (0x40)
  b.moveBImmToAbsL(0x00a10009, 0x40);
  b.moveBImmToAbsL(0x00a10003, 0x40);

  // Draw initial beacon before entering loop
  b.moveWImmToD(6, 0x0003);
  b.bsr("draw_beacon");

  // Enable Level 6 VBlank interrupts (SR = 0x2000)
  b.moveWImmToSr(0x2000);

  // ---------- Main Frame Loop ----------
  b.label("main_loop");
  b.stop(0x2000); // Wait cleanly for Level 6 VBlank IRQ

  // Increment 32-bit frame counter at 0xFF0000
  b.addqLToInd(1, 2);

  // Poll Joypad 1: TH=1 -> D0, TH=0 -> D1
  b.moveBImmToAbsL(0x00a10003, 0x40);
  b.nop();
  b.moveBAbsLToD(0x00a10003, 0);
  b.andiW(0, 0x00ff);
  b.moveWDToDisp(0, 2, 10);

  b.moveBImmToAbsL(0x00a10003, 0x00);
  b.nop();
  b.moveBAbsLToD(0x00a10003, 1);
  b.andiW(1, 0x00ff);
  b.moveWDToDisp(1, 2, 12);

  b.moveBImmToAbsL(0x00a10003, 0x40);

  // Erase old 2x2 beacon (tile 2)
  b.moveWImmToD(6, 0x0002);
  b.bsr("draw_beacon");

  // Load beacon_x -> D4, beacon_y -> D5
  b.moveWDispToD(2, 4, 4);
  b.moveWDispToD(2, 6, 5);

  // Check UP (D0 bit 0 == 0)
  b.btstImmD(0, 0);
  b.bcc(6, "no_up"); // BNE (bit set = not pressed)
  b.cmpiW(5, 2);
  b.bcc(15, "no_up"); // BLE
  b.subqWToD(1, 5);
  b.label("no_up");

  // Check DOWN (D0 bit 1 == 0)
  b.btstImmD(1, 0);
  b.bcc(6, "no_down");
  b.cmpiW(5, 24);
  b.bcc(12, "no_down"); // BGE
  b.addqWToD(1, 5);
  b.label("no_down");

  // Check LEFT (D0 bit 2 == 0)
  b.btstImmD(2, 0);
  b.bcc(6, "no_left");
  b.cmpiW(4, 1);
  b.bcc(15, "no_left");
  b.subqWToD(1, 4);
  b.label("no_left");

  // Check RIGHT (D0 bit 3 == 0)
  b.btstImmD(3, 0);
  b.bcc(6, "no_right");
  b.cmpiW(4, 37);
  b.bcc(12, "no_right");
  b.addqWToD(1, 4);
  b.label("no_right");

  // Save updated beacon_x, beacon_y
  b.moveWDToDisp(4, 2, 4);
  b.moveWDToDisp(5, 2, 6);

  // Check Button B (D0 bit 4 == 0) or Button A (D1 bit 4 == 0) -> cycle beacon CRAM color
  b.btstImmD(4, 0);
  b.bcc(7, "do_color"); // BEQ (pressed)
  b.btstImmD(4, 1);
  b.bcc(6, "no_color"); // BNE (not pressed)

  b.label("do_color");
  b.moveWDispToD(2, 8, 7);
  b.addqWToD(1, 7);
  b.andiW(7, 3);
  b.moveWDToDisp(7, 2, 8);
  b.lslWImm(1, 7); // word offset = color_idx * 2
  b.leaPc("color_table", 3);
  b.moveWIdxToD(3, 7, 7); // D7 = color_table[color_idx]
  // Write CRAM entry 4 (byte offset 8 -> cmd 0xC0080000)
  b.moveLImmToInd(0, 0xc0080000);
  b.moveWDToInd(7, 1);

  b.label("no_color");

  // Draw new 2x2 beacon (tile 3)
  b.moveWImmToD(6, 0x0003);
  b.bsr("draw_beacon");

  b.bra("main_loop");

  // ---------- Subroutine: draw_beacon ----------
  // Draws a 2x2 block of tile word in D6 at (beacon_x, beacon_y) on Plane A (0xC000).
  b.label("draw_beacon");
  b.moveWDispToD(2, 6, 3); // D3 = y
  b.lslWImm(7, 3); // D3 = y * 128 (64 tiles/row * 2 bytes/tile)
  b.moveWDispToD(2, 4, 7); // D7 = x
  b.lslWImm(1, 7); // D7 = x * 2
  b.addWReg(7, 3); // D3 = offset within Plane A (0..3583)

  // Row 0 of beacon: VRAM addr = 0xC000 + D3 -> cmd hi = 0x4000 | (0x0000 + D3), lo = 3
  b.moveq(7, 0);
  b.addWReg(3, 7);
  b.swap(7);
  b.oriL(7, 0x40000003); // 0xC000 = (3 << 14) | 0x0000
  b.moveLDToInd(7, 0);
  b.moveWDToInd(6, 1);
  b.moveWDToInd(6, 1);

  // Row 1 of beacon: offset + 128
  b.moveLImmToD(7, 128);
  b.addWReg(3, 7);
  b.swap(7);
  b.oriL(7, 0x40000003);
  b.moveLDToInd(7, 0);
  b.moveWDToInd(6, 1);
  b.moveWDToInd(6, 1);
  b.rts();

  // ---------- Level 6 VBlank IRQ Handler ----------
  b.label("vblank_handler");
  b.addqWToDisp(1, 2, 14); // Increment vblank_ticks at 0xFF000E
  b.rte();

  // ---------- 4-Color Beacon CRAM Table ----------
  b.label("color_table");
  b.w16(cramColor(7, 5, 1)); // Amber gold
  b.w16(cramColor(1, 7, 3)); // Emerald
  b.w16(cramColor(7, 2, 3)); // Coral rose
  b.w16(cramColor(2, 6, 7)); // Sky blue

  return b.finalize(opts);
}

// ---------- Write Positive & Negative ROM Fixtures ----------

const homebrewBytes = buildHomebrewGenesis({
  consoleMagic: "SEGA MEGA DRIVE ",
  title: "HOMEBREW BEACON (GENESIS)",
});
fs.writeFileSync(path.join(HERE, "homebrew.md"), homebrewBytes);

const homebrewGenBytes = buildHomebrewGenesis({
  consoleMagic: "SEGA GENESIS    ",
  title: "HOMEBREW BEACON (US GEN)",
});
fs.writeFileSync(path.join(HERE, "homebrew-genesis.gen"), homebrewGenBytes);

// Negative 1: empty.md
fs.writeFileSync(path.join(HERE, "empty.md"), new Uint8Array(0));

// Negative 2: truncated.md (< 512 bytes)
fs.writeFileSync(path.join(HERE, "truncated.md"), homebrewBytes.slice(0, 256));

// Negative 3: bad-magic.md (missing SEGA header at 0x0100)
const badMagic = new Uint8Array(homebrewBytes);
badMagic[0x0100] = 0x58; // 'X' instead of 'S'
fs.writeFileSync(path.join(HERE, "bad-magic.md"), badMagic);

// Negative 4: bad-vector.md (odd / out-of-range initial PC at 0x0004)
const badVector = new Uint8Array(homebrewBytes);
new DataView(badVector.buffer).setUint32(0x0004, 0x00000101, false);
fs.writeFileSync(path.join(HERE, "bad-vector.md"), badVector);

// Negative 5: bad-bounds.md (romStart != 0)
const badBounds = new Uint8Array(homebrewBytes);
new DataView(badBounds.buffer).setUint32(0x01a0, 0x00010000, false);
fs.writeFileSync(path.join(HERE, "bad-bounds.md"), badBounds);

// ---------- Negative WASM Fixtures ----------
// 1. bad-import.wasm: imports env.forbidden () -> ()
const badImportWasm = new Uint8Array([
  0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
  0x01, 0x04, 0x01, 0x60, 0x00, 0x00,
  0x02, 0x11, 0x01,
  0x03, 0x65, 0x6e, 0x76,
  0x09, 0x66, 0x6f, 0x72, 0x62, 0x69, 0x64, 0x64, 0x65, 0x6e,
  0x00, 0x00,
]);
fs.writeFileSync(path.join(HERE, "bad-import.wasm"), badImportWasm);

// 2. oversized-mem.wasm: declares min=257, max=257 pages (> 16 MiB = 256 pages)
const oversizedMemWasm = new Uint8Array([
  0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
  0x05, 0x06, 0x01, 0x01, 0x81, 0x02, 0x81, 0x02,
]);
fs.writeFileSync(path.join(HERE, "oversized-mem.wasm"), oversizedMemWasm);

// 3. start-section.wasm: contains forbidden start section (id 8)
const startSectionWasm = new Uint8Array([
  0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
  0x01, 0x04, 0x01, 0x60, 0x00, 0x00,
  0x03, 0x02, 0x01, 0x00,
  0x08, 0x01, 0x00,
  0x0a, 0x04, 0x01, 0x02, 0x00, 0x0b,
]);
fs.writeFileSync(path.join(HERE, "start-section.wasm"), startSectionWasm);

// ---------- Cartridge Manifest (id.cartridge-manifest/v1) ----------
const hbHash = sha256Hex(homebrewBytes);
const manifest = [
  {
    schema: "id.cartridge-manifest/v1",
    cartridgeId: "genesis/homebrew-beacon",
    systemId: "genesis",
    profileId: "genesis-homebrew",
    title: "Homebrew Beacon (Genesis / Mega Drive)",
    creator: "developing.today",
    releaseDate: "2026-12-28",
    spdx: "MIT",
    upstreamUrl: "https://github.com/developing-today/code",
    upstreamRevision: "original",
    sha256: hbHash,
    sizeBytes: homebrewBytes.length,
    description:
      "Original clean-room Motorola 68000 Genesis / Mega Drive homebrew fixture exercising 68K vector boot, VDP CRAM/VRAM control & data ports, 320x224 Plane A 4bpp tiles, Level 6 VBlank IRQ, and Joypad 1 TH-muxed input. Zero proprietary Sega TMSS or BIOS bytes.",
    licenseEvidence: "pkgs/id-explorer/platforms/notices/genesis.json",
    quirks: {
      tmssFreeBoot: true,
      displayMode: "h40-320x224",
      zeroProprietaryBios: true,
    },
    keyMap: {
      ArrowUp: "Move beacon up",
      ArrowDown: "Move beacon down",
      ArrowLeft: "Move beacon left",
      ArrowRight: "Move beacon right",
      z: "Button A (cycle beacon CRAM color)",
      x: "Button B (cycle beacon CRAM color)",
      c: "Button C",
      Enter: "Start",
    },
    deepLink: `/try/system/genesis/cart/homebrew-beacon/?sha256=${hbHash.slice(0, 12)}`,
  },
];

fs.writeFileSync(path.join(HERE, "manifest.json"), JSON.stringify(manifest, null, 2) + "\n");
console.log(
  JSON.stringify(
    {
      homebrewMd: homebrewBytes.length,
      homebrewSha256: hbHash,
      homebrewGenesisGen: homebrewGenBytes.length,
      badMagic: badMagic.length,
      badVector: badVector.length,
      badBounds: badBounds.length,
      badImportWasm: badImportWasm.length,
      oversizedMemWasm: oversizedMemWasm.length,
      startSectionWasm: startSectionWasm.length,
    },
    null,
    2
  )
);
