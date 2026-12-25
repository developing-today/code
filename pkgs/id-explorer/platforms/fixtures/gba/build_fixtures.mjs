#!/usr/bin/env node
// Clean-room ARM7TDMI (ARM + Thumb) mini-assembler & GBA fixture builder (Epic #31813, #31718).
// Argument contract (#3352): takes NO arguments; any argument exits 2.
// Generates genuine homebrew.gba (zero Nintendo logo bytes, valid 0x96 + 0xBD header),
// negative .gba/.wasm fixtures, and manifest.json (id.cartridge-manifest/v1).

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { sha256Hex } from "../../sha256.mjs";

if (process.argv.length > 2) {
  process.stderr.write("usage: node build_fixtures.mjs  (takes no arguments)\n");
  process.exit(2);
}

const HERE = path.dirname(fileURLToPath(import.meta.url));
const ROM_BASE = 0x08000000;

// ---------- ARMv4T Encoders ----------
const COND_AL = 0xe;
const COND_EQ = 0x0;
const COND_NE = 0x1;
const COND_GE = 0xa;
const COND_LT = 0xb;
const COND_GT = 0xc;
const COND_LE = 0xd;

function encDpImm(cond, op, s, rn, rd, imm8, rot = 0) {
  return (
    (((cond & 0xf) << 28) |
      (1 << 25) |
      ((op & 0xf) << 21) |
      ((s & 1) << 20) |
      ((rn & 0xf) << 16) |
      ((rd & 0xf) << 12) |
      ((rot & 0xf) << 8) |
      (imm8 & 0xff)) >>>
    0
  );
}

function encDpReg(cond, op, s, rn, rd, rm, shiftType = 0, shiftImm = 0) {
  return (
    (((cond & 0xf) << 28) |
      ((op & 0xf) << 21) |
      ((s & 1) << 20) |
      ((rn & 0xf) << 16) |
      ((rd & 0xf) << 12) |
      ((shiftImm & 0x1f) << 7) |
      ((shiftType & 3) << 5) |
      (rm & 0xf)) >>>
    0
  );
}

function encodeArmImm(val) {
  const u = val >>> 0;
  for (let rot = 0; rot < 16; rot++) {
    const r = rot * 2;
    const rotated = r === 0 ? u : ((u << r) | (u >>> (32 - r))) >>> 0;
    if (rotated <= 0xff) {
      return { imm8: rotated, rot };
    }
  }
  return null;
}

const arm = {
  nop: () => encDpReg(COND_AL, 13, 0, 0, 0, 0),
  movImm: (rd, val, cond = COND_AL) => {
    const e = encodeArmImm(val);
    if (!e) throw new Error(`Cannot encode ARM imm 0x${(val >>> 0).toString(16)}`);
    return encDpImm(cond, 13, 0, 0, rd, e.imm8, e.rot);
  },
  movReg: (rd, rm, cond = COND_AL) => encDpReg(cond, 13, 0, 0, rd, rm),
  addImm: (rd, rn, val, cond = COND_AL, s = 0) => {
    const e = encodeArmImm(val);
    if (!e) throw new Error(`Cannot encode ARM add imm ${val}`);
    return encDpImm(cond, 4, s, rn, rd, e.imm8, e.rot);
  },
  subImm: (rd, rn, val, cond = COND_AL, s = 0) => {
    const e = encodeArmImm(val);
    if (!e) throw new Error(`Cannot encode ARM sub imm ${val}`);
    return encDpImm(cond, 2, s, rn, rd, e.imm8, e.rot);
  },
  addReg: (rd, rn, rm, shiftType = 0, shiftImm = 0, cond = COND_AL) =>
    encDpReg(cond, 4, 0, rn, rd, rm, shiftType, shiftImm),
  orrImm: (rd, rn, val, cond = COND_AL) => {
    const e = encodeArmImm(val);
    if (!e) throw new Error(`Cannot encode ARM orr imm 0x${(val >>> 0).toString(16)}`);
    return encDpImm(cond, 12, 0, rn, rd, e.imm8, e.rot);
  },
  orrReg: (rd, rn, rm, cond = COND_AL) => encDpReg(cond, 12, 0, rn, rd, rm),
  andImm: (rd, rn, val, cond = COND_AL, s = 0) => {
    const e = encodeArmImm(val);
    if (!e) throw new Error(`Cannot encode ARM and imm 0x${(val >>> 0).toString(16)}`);
    return encDpImm(cond, 0, s, rn, rd, e.imm8, e.rot);
  },
  tstImm: (rn, val, cond = COND_AL) => {
    const e = encodeArmImm(val);
    if (!e) throw new Error(`Cannot encode ARM tst imm 0x${(val >>> 0).toString(16)}`);
    return encDpImm(cond, 8, 1, rn, 0, e.imm8, e.rot);
  },
  cmpImm: (rn, val, cond = COND_AL) => {
    const e = encodeArmImm(val);
    if (!e) throw new Error(`Cannot encode ARM cmp imm ${val}`);
    return encDpImm(cond, 10, 1, rn, 0, e.imm8, e.rot);
  },
  cmpReg: (rn, rm, cond = COND_AL) => encDpReg(cond, 10, 1, rn, 0, rm),
  mul: (rd, rm, rs, cond = COND_AL) =>
    (((cond & 0xf) << 28) | ((rd & 0xf) << 16) | ((rs & 0xf) << 8) | 0x90 | (rm & 0xf)) >>> 0,
  mla: (rd, rm, rs, rn, cond = COND_AL) =>
    (((cond & 0xf) << 28) |
      (1 << 21) |
      ((rd & 0xf) << 16) |
      ((rn & 0xf) << 12) |
      ((rs & 0xf) << 8) |
      0x90 |
      (rm & 0xf)) >>>
    0,
  ldrImm: (rd, rn, off = 0, cond = COND_AL) => {
    const u = off >= 0 ? 1 : 0;
    const a = Math.abs(off) & 0xfff;
    return (((cond & 0xf) << 28) | 0x05100000 | (u << 23) | ((rn & 0xf) << 16) | ((rd & 0xf) << 12) | a) >>> 0;
  },
  strImm: (rd, rn, off = 0, cond = COND_AL) => {
    const u = off >= 0 ? 1 : 0;
    const a = Math.abs(off) & 0xfff;
    return (((cond & 0xf) << 28) | 0x05000000 | (u << 23) | ((rn & 0xf) << 16) | ((rd & 0xf) << 12) | a) >>> 0;
  },
  ldrbImm: (rd, rn, off = 0, cond = COND_AL) => {
    const u = off >= 0 ? 1 : 0;
    const a = Math.abs(off) & 0xfff;
    return (((cond & 0xf) << 28) | 0x05500000 | (u << 23) | ((rn & 0xf) << 16) | ((rd & 0xf) << 12) | a) >>> 0;
  },
  strbImm: (rd, rn, off = 0, cond = COND_AL) => {
    const u = off >= 0 ? 1 : 0;
    const a = Math.abs(off) & 0xfff;
    return (((cond & 0xf) << 28) | 0x05400000 | (u << 23) | ((rn & 0xf) << 16) | ((rd & 0xf) << 12) | a) >>> 0;
  },
  ldrhImm: (rd, rn, off = 0, cond = COND_AL) => {
    const u = off >= 0 ? 1 : 0;
    const a = Math.abs(off) & 0xff;
    return (
      (((cond & 0xf) << 28) |
        0x015000b0 |
        (u << 23) |
        ((rn & 0xf) << 16) |
        ((rd & 0xf) << 12) |
        (((a >> 4) & 0xf) << 8) |
        (a & 0xf)) >>>
      0
    );
  },
  strhImm: (rd, rn, off = 0, cond = COND_AL) => {
    const u = off >= 0 ? 1 : 0;
    const a = Math.abs(off) & 0xff;
    return (
      (((cond & 0xf) << 28) |
        0x014000b0 |
        (u << 23) |
        ((rn & 0xf) << 16) |
        ((rd & 0xf) << 12) |
        (((a >> 4) & 0xf) << 8) |
        (a & 0xf)) >>>
      0
    );
  },
  b: (curOff, targetOff, cond = COND_AL) => {
    const rel = (targetOff - (curOff + 8)) >> 2;
    return (((cond & 0xf) << 28) | 0x0a000000 | (rel & 0x00ffffff)) >>> 0;
  },
  bl: (curOff, targetOff, cond = COND_AL) => {
    const rel = (targetOff - (curOff + 8)) >> 2;
    return (((cond & 0xf) << 28) | 0x0b000000 | (rel & 0x00ffffff)) >>> 0;
  },
  bx: (rm, cond = COND_AL) => (((cond & 0xf) << 28) | 0x012fff10 | (rm & 0xf)) >>> 0,
  swi: (num, cond = COND_AL) => (((cond & 0xf) << 28) | 0x0f000000 | ((num & 0xff) << 16)) >>> 0,
  push: (rlist, cond = COND_AL) => (((cond & 0xf) << 28) | 0x092d0000 | (rlist & 0xffff)) >>> 0,
  pop: (rlist, cond = COND_AL) => (((cond & 0xf) << 28) | 0x08bd0000 | (rlist & 0xffff)) >>> 0,
};

const thumb = {
  addImm3: (rd, rs, imm3) => (0x1c00 | ((imm3 & 7) << 6) | ((rs & 7) << 3) | (rd & 7)) & 0xffff,
  addImm8: (rd, imm8) => (0x3000 | ((rd & 7) << 8) | (imm8 & 0xff)) & 0xffff,
  andReg: (rd, rs) => (0x4000 | ((rs & 7) << 3) | (rd & 7)) & 0xffff,
  movImm: (rd, imm8) => (0x2000 | ((rd & 7) << 8) | (imm8 & 0xff)) & 0xffff,
  lslImm: (rd, rs, imm5) => (((imm5 & 0x1f) << 6) | ((rs & 7) << 3) | (rd & 7)) & 0xffff,
  bx: (rm) => (0x4700 | ((rm & 0xf) << 3)) & 0xffff,
};

class RomBuilder {
  constructor() {
    this.buf = new Uint8Array(4096);
    this.view = new DataView(this.buf.buffer);
    this.pos = 0xc0; // code starts after 192-byte header
    this.labels = new Map();
    this.fixups = [];
    this.pool = [];
  }
  align4() {
    while (this.pos % 4 !== 0) this.buf[this.pos++] = 0;
  }
  label(name) {
    this.labels.set(name, this.pos);
  }
  emit32(word) {
    this.align4();
    this.view.setUint32(this.pos, word >>> 0, true);
    this.pos += 4;
  }
  emit16(half) {
    this.view.setUint16(this.pos, half & 0xffff, true);
    this.pos += 2;
  }
  b(label, cond = COND_AL) {
    const at = this.pos;
    this.emit32(0);
    this.fixups.push({ kind: "b", at, label, cond });
  }
  bl(label, cond = COND_AL) {
    const at = this.pos;
    this.emit32(0);
    this.fixups.push({ kind: "bl", at, label, cond });
  }
  ldrConst(rd, value) {
    const at = this.pos;
    this.emit32(0);
    const val = value >>> 0;
    let poolLabel = this.pool.find((p) => p.val === val)?.label;
    if (!poolLabel) {
      poolLabel = `__lit_${this.pool.length}`;
      this.pool.push({ label: poolLabel, val });
    }
    this.fixups.push({ kind: "ldrPool", at, rd, label: poolLabel });
  }
  ldrAddr(rd, label, thumbBit = 0) {
    const at = this.pos;
    this.emit32(0);
    const poolLabel = `__addr_${label}_${thumbBit}_${at}`;
    this.pool.push({ label: poolLabel, sym: label, thumbBit });
    this.fixups.push({ kind: "ldrPool", at, rd, label: poolLabel });
  }
  finalize(title = "ID GBA HB") {
    this.align4();
    // Emit literal pool
    for (const item of this.pool) {
      this.label(item.label);
      if (item.sym) {
        const target = this.labels.get(item.sym);
        if (target === undefined) throw new Error(`Missing symbol ${item.sym}`);
        this.emit32((ROM_BASE + target) | item.thumbBit);
      } else {
        this.emit32(item.val);
      }
    }
    // Resolve fixups
    for (const f of this.fixups) {
      const target = this.labels.get(f.label);
      if (target === undefined) throw new Error(`Missing label ${f.label}`);
      if (f.kind === "b") {
        this.view.setUint32(f.at, arm.b(f.at, target, f.cond), true);
      } else if (f.kind === "bl") {
        this.view.setUint32(f.at, arm.bl(f.at, target, f.cond), true);
      } else if (f.kind === "ldrPool") {
        const off = target - (f.at + 8);
        this.view.setUint32(f.at, arm.ldrImm(f.rd, 15, off), true);
      }
    }
    // Write GBA header (ZERO Nintendo logo bytes at 0x04..0x9F!)
    const entryOff = this.labels.get("entry");
    if (entryOff === undefined) throw new Error("Missing entry label");
    this.view.setUint32(0x00, arm.b(0x00, entryOff), true);
    // Title (0xA0..0xAB, 12 bytes ASCII)
    for (let i = 0; i < 12; i++) {
      this.buf[0xa0 + i] = i < title.length ? title.charCodeAt(i) : 0;
    }
    // Game code (0xAC..0xAF) & maker code (0xB0..0xB1)
    const gameCode = "IDHB";
    for (let i = 0; i < 4; i++) this.buf[0xac + i] = gameCode.charCodeAt(i);
    this.buf[0xb0] = "0".charCodeAt(0);
    this.buf[0xb1] = "1".charCodeAt(0);
    // Fixed value 0x96 at 0xB2
    this.buf[0xb2] = 0x96;
    // Complement checksum at 0xBD
    let chk = 0;
    for (let i = 0xa0; i <= 0xbc; i++) chk = (chk - this.buf[i]) & 0xff;
    chk = (chk - 0x19) & 0xff;
    this.buf[0xbd] = chk;

    return this.buf.slice(0, this.pos);
  }
}

function rgb555(r5, g5, b5) {
  return ((b5 & 0x1f) << 10) | ((g5 & 0x1f) << 5) | (r5 & 0x1f);
}

// ---------- Build genuine homebrew.gba ----------
function buildHomebrewGba() {
  const b = new RomBuilder();

  // State layout in IWRAM (0x03000100):
  //   +0: player X (u32, initially 112)
  //   +4: player Y (u32, initially 72)
  //   +8: colorIndex (u32, initially 0)
  //   +12: prevA (u32, for edge-triggered color/SRAM write)
  //   +16: sramCounter (u32)
  //   +20: bgFillWord (u32, two BGR555 pixels)
  //   +24: divResult (u32, stores SWI 0x06 result)
  //   +28: frameCounter (u32)
  //   +32..+47: color table (4 × u32 BGR555)
  const STATE = 0x03000100;
  const SRAM = 0x0e000000;
  const VRAM = 0x06000000;
  const IO = 0x04000000;

  // BGR555 palette choices
  const BG_COLOR = rgb555(2, 5, 11); // deep slate navy
  const BG_FILL_WORD = ((BG_COLOR << 16) | BG_COLOR) >>> 0;
  const BORDER_COLOR = rgb555(6, 18, 28); // cyan-blue frame
  const COLORS = [
    rgb555(31, 24, 4), // amber gold
    rgb555(4, 30, 16), // emerald green
    rgb555(31, 9, 14), // coral rose
    rgb555(10, 22, 31), // sky blue
  ];

  // Genuine ARM IRQ handler (called by HLE BIOS trampoline via [0x03007FFC]).
  // Entry: r0 = 0x04000000, lr = HLE return sentinel.
  b.label("irq_handler");
  b.emit32(arm.ldrhImm(1, 0, 0x202)); // r1 = IF (WAIT: 0x202 doesn't fit 8-bit imm! Use addImm r0, #0x200)
  // Wait — fix above! Offset 0x202 exceeds 8-bit LDRH immediate (max 0xFF)!
  // Rewind 4 bytes and emit cleanly:
  b.pos -= 4;
  b.emit32(arm.addImm(0, 0, 0x200)); // r0 = 0x04000200
  b.emit32(arm.ldrhImm(1, 0, 2)); // r1 = IF (0x04000202)
  b.emit32(arm.andImm(1, 1, 1)); // mask VBlank bit
  b.emit32(arm.strhImm(1, 0, 2)); // write-1-to-clear IF
  b.ldrConst(2, 0x03007ff8); // r2 = BIOS_INTR_CHECK
  b.emit32(arm.ldrhImm(3, 2, 0));
  b.emit32(arm.orrReg(3, 3, 1));
  b.emit32(arm.strhImm(3, 2, 0));
  b.emit32(arm.bx(14)); // return to HLE IRQ epilogue

  // Thumb helper subroutine: input r0 = color index, r1 = frame counter
  // Returns r0 = (index & 3) so ARM->Thumb->ARM BX round-trip is exercised every frame!
  b.align4();
  b.label("thumb_color_mask");
  b.emit16(thumb.movImm(2, 3));
  b.emit16(thumb.andReg(0, 2));
  b.emit16(thumb.bx(14)); // return to ARM!
  b.align4();

  // Entry point
  b.label("entry");
  b.ldrConst(10, STATE); // r10 = STATE base
  b.ldrConst(11, IO); // r11 = IO base (0x04000000)

  // Initialize state variables in IWRAM
  b.emit32(arm.movImm(0, 112)); // x = 112
  b.emit32(arm.strImm(0, 10, 0));
  b.emit32(arm.movImm(0, 72)); // y = 72
  b.emit32(arm.strImm(0, 10, 4));
  b.emit32(arm.movImm(0, 0)); // colorIdx = 0
  b.emit32(arm.strImm(0, 10, 8));
  b.emit32(arm.strImm(0, 10, 12)); // prevA = 0
  b.emit32(arm.strImm(0, 10, 16)); // sramCounter = 0
  b.emit32(arm.strImm(0, 10, 28)); // frameCounter = 0
  b.ldrConst(0, BG_FILL_WORD);
  b.emit32(arm.strImm(0, 10, 20));

  // Populate 4-color table in IWRAM
  for (let i = 0; i < COLORS.length; i++) {
    b.ldrConst(0, COLORS[i]);
    b.emit32(arm.strImm(0, 10, 32 + i * 4));
  }

  // Exercise HLE SWI 0x06 (Div): 240 / 16 = 15 (stored in STATE+24)
  b.emit32(arm.movImm(0, 240));
  b.emit32(arm.movImm(1, 16));
  b.emit32(arm.swi(0x06));
  b.emit32(arm.strImm(0, 10, 24));

  // Install genuine ARM IRQ handler at [0x03007FFC]
  b.ldrConst(1, 0x03007ffc);
  b.ldrAddr(0, "irq_handler", 0);
  b.emit32(arm.strImm(0, 1, 0));

  // Configure DISPCNT = 0x0403 (Mode 3 + BG2 enable)
  b.ldrConst(0, 0x0403);
  b.emit32(arm.strhImm(0, 11, 0));

  // Configure DISPSTAT = 0x0008 (VBlank IRQ enable)
  b.emit32(arm.movImm(0, 0x0008));
  b.emit32(arm.strhImm(0, 11, 0x04));

  // Configure IE = 0x0001 (VBlank), IME = 1
  b.emit32(arm.addImm(2, 11, 0x200));
  b.emit32(arm.movImm(0, 1));
  b.emit32(arm.strhImm(0, 2, 0)); // IE = 1
  b.emit32(arm.strhImm(0, 2, 8)); // IME = 1

  // Clear initial frame via SWI 0x0B (CpuSet 32-bit fill: 240*160*2 / 4 = 19200 words)
  b.emit32(arm.addImm(0, 10, 20)); // src = &bgFillWord
  b.ldrConst(1, VRAM); // dst = VRAM
  b.ldrConst(2, (1 << 26) | (1 << 24) | 19200);
  b.emit32(arm.swi(0x0b));

  // Draw top/bottom 2px border frame once (lines 0..1 and 158..159)
  b.ldrConst(4, BORDER_COLOR);
  b.ldrConst(5, VRAM);
  b.ldrConst(6, 480); // 2 lines * 240 px
  b.label("border_top");
  b.emit32(arm.strhImm(4, 5, 0));
  b.emit32(arm.addImm(5, 5, 2));
  b.emit32(arm.subImm(6, 6, 1, COND_AL, 1));
  b.b("border_top", COND_NE);

  b.ldrConst(5, VRAM + 158 * 240 * 2);
  b.ldrConst(6, 480);
  b.label("border_bot");
  b.emit32(arm.strhImm(4, 5, 0));
  b.emit32(arm.addImm(5, 5, 2));
  b.emit32(arm.subImm(6, 6, 1, COND_AL, 1));
  b.b("border_bot", COND_NE);

  // Write initial SRAM signature ("GB") + x, y, counter
  b.ldrConst(9, SRAM);
  b.emit32(arm.movImm(0, 0x47)); // 'G'
  b.emit32(arm.strbImm(0, 9, 0));
  b.emit32(arm.movImm(0, 0x42)); // 'B'
  b.emit32(arm.strbImm(0, 9, 1));
  b.emit32(arm.movImm(0, 0));
  b.emit32(arm.strbImm(0, 9, 2)); // press counter = 0

  // ---------- Main Frame Loop ----------
  b.label("main_loop");

  // Increment frame counter
  b.emit32(arm.ldrImm(0, 10, 28));
  b.emit32(arm.addImm(0, 0, 1));
  b.emit32(arm.strImm(0, 10, 28));

  // Erase old 16x16 marker at (x, y) using background color
  b.emit32(arm.ldrImm(0, 10, 0)); // r0 = x
  b.emit32(arm.ldrImm(1, 10, 4)); // r1 = y
  b.ldrConst(2, BG_COLOR);
  b.bl("draw_box_16");

  // Read KEYINPUT (active-low at 0x04000130)
  b.emit32(arm.addImm(2, 11, 0x100));
  b.emit32(arm.ldrhImm(7, 2, 0x30)); // r7 = KEYINPUT

  // Load current x, y
  b.emit32(arm.ldrImm(4, 10, 0)); // x
  b.emit32(arm.ldrImm(5, 10, 4)); // y

  // Right (bit 4 == 0)
  b.emit32(arm.tstImm(7, 1 << 4));
  b.emit32(arm.addImm(4, 4, 2, COND_EQ));
  // Left (bit 5 == 0)
  b.emit32(arm.tstImm(7, 1 << 5));
  b.emit32(arm.subImm(4, 4, 2, COND_EQ));
  // Up (bit 6 == 0)
  b.emit32(arm.tstImm(7, 1 << 6));
  b.emit32(arm.subImm(5, 5, 2, COND_EQ));
  // Down (bit 7 == 0)
  b.emit32(arm.tstImm(7, 1 << 7));
  b.emit32(arm.addImm(5, 5, 2, COND_EQ));

  // Clamp x to [8, 216]
  b.emit32(arm.cmpImm(4, 8));
  b.emit32(arm.movImm(4, 8, COND_LT));
  b.emit32(arm.cmpImm(4, 216));
  b.emit32(arm.movImm(4, 216, COND_GT));
  // Clamp y to [8, 136]
  b.emit32(arm.cmpImm(5, 8));
  b.emit32(arm.movImm(5, 8, COND_LT));
  b.emit32(arm.cmpImm(5, 136));
  b.emit32(arm.movImm(5, 136, COND_GT));

  b.emit32(arm.strImm(4, 10, 0));
  b.emit32(arm.strImm(5, 10, 4));

  // Check Button A (bit 0 == 0) edge-trigger -> cycle color & persist to SRAM
  b.emit32(arm.tstImm(7, 1 << 0));
  b.b("a_released", COND_NE);

  // A is pressed: check prevA
  b.emit32(arm.ldrImm(0, 10, 12));
  b.emit32(arm.cmpImm(0, 0));
  b.b("a_done", COND_NE);
  b.emit32(arm.movImm(0, 1));
  b.emit32(arm.strImm(0, 10, 12));

  // Increment colorIdx and call Thumb helper via BX to mask & 3!
  b.emit32(arm.ldrImm(0, 10, 8));
  b.emit32(arm.addImm(0, 0, 1));
  b.ldrAddr(3, "thumb_color_mask", 1); // Thumb bit = 1!
  b.emit32(arm.movReg(14, 15)); // lr = pc + 8 -> points at strImm below!
  b.emit32(arm.bx(3));
  b.emit32(arm.strImm(0, 10, 8)); // store masked colorIdx

  // Increment SRAM counter and persist (counter, x, y, colorIdx)
  b.emit32(arm.ldrImm(1, 10, 16));
  b.emit32(arm.addImm(1, 1, 1));
  b.emit32(arm.strImm(1, 10, 16));
  b.ldrConst(9, SRAM);
  b.emit32(arm.strbImm(1, 9, 2)); // count
  b.emit32(arm.strbImm(4, 9, 3)); // x
  b.emit32(arm.strbImm(5, 9, 4)); // y
  b.emit32(arm.strbImm(0, 9, 5)); // colorIdx
  b.b("a_done");

  b.label("a_released");
  b.emit32(arm.movImm(0, 0));
  b.emit32(arm.strImm(0, 10, 12));

  b.label("a_done");
  // Load marker color from table[colorIdx]
  b.emit32(arm.ldrImm(0, 10, 8));
  b.emit32(arm.addImm(1, 10, 32));
  b.emit32(arm.addReg(1, 1, 0, 0, 2)); // table + colorIdx * 4
  b.emit32(arm.ldrImm(2, 1, 0));

  // Draw 16x16 marker at (x, y)
  b.emit32(arm.ldrImm(0, 10, 0));
  b.emit32(arm.ldrImm(1, 10, 4));
  b.bl("draw_box_16");

  // Wait for VBlank via HLE SWI 0x05 (VBlankIntrWait)
  b.emit32(arm.swi(0x05));
  b.b("main_loop");

  // Subroutine: draw_box_16(r0 = x, r1 = y, r2 = bgr555)
  b.label("draw_box_16");
  b.emit32(arm.push((1 << 4) | (1 << 5) | (1 << 6) | (1 << 7) | (1 << 14)));
  b.emit32(arm.movImm(4, 240));
  b.emit32(arm.mla(5, 1, 4, 0)); // r5 = y * 240 + x
  b.ldrConst(6, VRAM);
  b.emit32(arm.addReg(5, 6, 5, 0, 1)); // r5 = VRAM + (y*240 + x) * 2
  b.emit32(arm.movImm(6, 16)); // 16 rows
  b.label("box_row");
  b.emit32(arm.movImm(7, 16)); // 16 cols
  b.emit32(arm.movReg(4, 5));
  b.label("box_col");
  b.emit32(arm.strhImm(2, 4, 0));
  b.emit32(arm.addImm(4, 4, 2));
  b.emit32(arm.subImm(7, 7, 1, COND_AL, 1));
  b.b("box_col", COND_NE);
  b.ldrConst(4, 480); // 240 * 2 bytes stride
  b.emit32(arm.addReg(5, 5, 4));
  b.emit32(arm.subImm(6, 6, 1, COND_AL, 1));
  b.b("box_row", COND_NE);
  b.emit32(arm.pop((1 << 4) | (1 << 5) | (1 << 6) | (1 << 7) | (1 << 15)));

  return b.finalize("ID GBA HB");
}

// ---------- Negative .gba Fixtures ----------
function recomputeGbaChecksum(buf) {
  let chk = 0;
  for (let i = 0xa0; i <= 0xbc; i++) chk = (chk - buf[i]) & 0xff;
  chk = (chk - 0x19) & 0xff;
  buf[0xbd] = chk;
}

const homebrewBytes = buildHomebrewGba();
fs.writeFileSync(path.join(HERE, "homebrew.gba"), homebrewBytes);

const badChecksum = new Uint8Array(homebrewBytes);
badChecksum[0xbd] ^= 0xff;
fs.writeFileSync(path.join(HERE, "bad-checksum.gba"), badChecksum);

const badFixedByte = new Uint8Array(homebrewBytes);
badFixedByte[0xb2] = 0x00;
recomputeGbaChecksum(badFixedByte);
fs.writeFileSync(path.join(HERE, "bad-fixed-byte.gba"), badFixedByte);

const truncated = new Uint8Array(homebrewBytes.slice(0, 100));
fs.writeFileSync(path.join(HERE, "truncated.gba"), truncated);

const badEntry = new Uint8Array(homebrewBytes);
new DataView(badEntry.buffer).setUint32(0, arm.nop(), true); // NOP instead of B!
fs.writeFileSync(path.join(HERE, "bad-entry.gba"), badEntry);

// ---------- Negative .wasm Fixtures ----------
// 1. bad-import.wasm: imports env.forbidden () -> ()
const badImportWasm = new Uint8Array([
  0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
  0x01, 0x04, 0x01, 0x60, 0x00, 0x00, // type 0: () -> ()
  0x02, 0x11, 0x01, // import section: 1 import
  0x03, 0x65, 0x6e, 0x76, // module "env"
  0x09, 0x66, 0x6f, 0x72, 0x62, 0x69, 0x64, 0x64, 0x65, 0x6e, // name "forbidden"
  0x00, 0x00, // func, type 0
]);
fs.writeFileSync(path.join(HERE, "bad-import.wasm"), badImportWasm);

// 2. oversized-mem.wasm: declares min=257, max=257 pages (> 16 MiB = 256 pages)
// LEB128(257) = [0x81, 0x02]
const oversizedMemWasm = new Uint8Array([
  0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
  0x05, 0x06, 0x01, 0x01, 0x81, 0x02, 0x81, 0x02,
]);
fs.writeFileSync(path.join(HERE, "oversized-mem.wasm"), oversizedMemWasm);

// 3. start-section.wasm: contains forbidden start section (id 8)
const startSectionWasm = new Uint8Array([
  0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
  0x01, 0x04, 0x01, 0x60, 0x00, 0x00, // type () -> ()
  0x03, 0x02, 0x01, 0x00, // func 0
  0x08, 0x01, 0x00, // start func 0 (forbidden!)
  0x0a, 0x04, 0x01, 0x02, 0x00, 0x0b, // code: end
]);
fs.writeFileSync(path.join(HERE, "start-section.wasm"), startSectionWasm);

// ---------- Cartridge Manifest (id.cartridge-manifest/v1) ----------
const hbHash = sha256Hex(homebrewBytes);
const manifest = [
  {
    schema: "id.cartridge-manifest/v1",
    cartridgeId: "gba/homebrew-beacon",
    systemId: "gba",
    profileId: "gba-hle-homebrew",
    title: "Homebrew Beacon (GBA)",
    creator: "developing.today",
    releaseDate: "2026-12-25",
    spdx: "MIT",
    upstreamUrl: "https://github.com/developing-today/code",
    upstreamRevision: "original",
    sha256: hbHash,
    sizeBytes: homebrewBytes.length,
    description:
      "Original clean-room ARM7TDMI (ARM + Thumb) GBA homebrew fixture exercising Mode 3 BGR555 framebuffer, HLE SWI (CpuSet/Div/VBlankIntrWait), real IRQ handler dispatch, BX ARM/Thumb round-trip, KEYINPUT active-low polling, and SRAM persistence. Zero Nintendo logo bytes and zero proprietary BIOS.",
    licenseEvidence: "pkgs/id-explorer/platforms/notices/gba.json",
    quirks: {
      firmwareFreeHle: true,
      videoMode: 3,
      zeroNintendoLogoBytes: true,
    },
    keyMap: {
      ArrowLeft: "Move beacon left",
      ArrowRight: "Move beacon right",
      ArrowUp: "Move beacon up",
      ArrowDown: "Move beacon down",
      z: "Button A (cycle color & persist SRAM)",
    },
    deepLink: `/try/system/gba/cart/homebrew-beacon/?sha256=${hbHash.slice(0, 12)}`,
  },
];

fs.writeFileSync(path.join(HERE, "manifest.json"), JSON.stringify(manifest, null, 2) + "\n");
console.log(
  JSON.stringify(
    {
      homebrewGba: homebrewBytes.length,
      homebrewSha256: hbHash,
      badChecksum: badChecksum.length,
      badFixedByte: badFixedByte.length,
      truncated: truncated.length,
      badEntry: badEntry.length,
      badImportWasm: badImportWasm.length,
      oversizedMemWasm: oversizedMemWasm.length,
      startSectionWasm: startSectionWasm.length,
    },
    null,
    2
  )
);
