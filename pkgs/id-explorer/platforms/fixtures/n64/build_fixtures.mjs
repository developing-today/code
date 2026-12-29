#!/usr/bin/env node
// Clean-room MIPS R4300i big-endian mini-assembler & N64 .z64 fixture builder.
// Argument contract (#3352): takes NO arguments; any argument exits 2.
// Generates genuine homebrew.z64 (zero Nintendo IPL3/CIC bytes, valid 0x80371240
// big-endian header & KSEG0 entry 0x80000400), negative .z64/.wasm fixtures,
// and manifest.json (id.cartridge-manifest/v1).

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { sha256Hex } from "../../sha256.mjs";

if (process.argv.length > 2) {
  process.stderr.write("usage: node build_fixtures.mjs  (takes no arguments)\n");
  process.exit(2);
}

const HERE = path.dirname(fileURLToPath(import.meta.url));
const ENTRY_PC = 0x80000400;
const ROM_CODE_OFFSET = 0x1000;

// ---------- MIPS R4300i Register Aliases ----------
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
  sp: 29,
  ra: 31,
};

// ---------- MIPS R4300i Big-Endian Encoders ----------
function encR(rs, rt, rd, shamt, funct) {
  return (
    (((rs & 0x1f) << 21) |
      ((rt & 0x1f) << 16) |
      ((rd & 0x1f) << 11) |
      ((shamt & 0x1f) << 6) |
      (funct & 0x3f)) >>>
    0
  );
}

function encI(op, rs, rt, imm) {
  return (
    (((op & 0x3f) << 26) |
      ((rs & 0x1f) << 21) |
      ((rt & 0x1f) << 16) |
      (imm & 0xffff)) >>>
    0
  );
}

function encJ(op, targetAddr) {
  return (((op & 0x3f) << 26) | ((targetAddr >>> 2) & 0x03ffffff)) >>> 0;
}

const mips = {
  nop: () => 0,
  sll: (rd, rt, sa) => encR(0, rt, rd, sa, 0x00),
  srl: (rd, rt, sa) => encR(0, rt, rd, sa, 0x02),
  addu: (rd, rs, rt) => encR(rs, rt, rd, 0, 0x21),
  subu: (rd, rs, rt) => encR(rs, rt, rd, 0, 0x23),
  and: (rd, rs, rt) => encR(rs, rt, rd, 0, 0x24),
  or: (rd, rs, rt) => encR(rs, rt, rd, 0, 0x25),
  xor: (rd, rs, rt) => encR(rs, rt, rd, 0, 0x26),
  slt: (rd, rs, rt) => encR(rs, rt, rd, 0, 0x2a),
  sltu: (rd, rs, rt) => encR(rs, rt, rd, 0, 0x2b),
  multu: (rs, rt) => encR(rs, rt, 0, 0, 0x19),
  mflo: (rd) => encR(0, 0, rd, 0, 0x12),
  jr: (rs) => encR(rs, 0, 0, 0, 0x08),
  addiu: (rt, rs, imm) => encI(0x09, rs, rt, imm),
  sltiu: (rt, rs, imm) => encI(0x0b, rs, rt, imm),
  andi: (rt, rs, imm) => encI(0x0c, rs, rt, imm),
  ori: (rt, rs, imm) => encI(0x0d, rs, rt, imm),
  lui: (rt, imm) => encI(0x0f, 0, rt, imm),
  lw: (rt, imm, rs) => encI(0x23, rs, rt, imm),
  lhu: (rt, imm, rs) => encI(0x25, rs, rt, imm),
  sh: (rt, imm, rs) => encI(0x29, rs, rt, imm),
  sw: (rt, imm, rs) => encI(0x2b, rs, rt, imm),
  beq: (rs, rt, rel) => encI(0x04, rs, rt, rel),
  bne: (rs, rt, rel) => encI(0x05, rs, rt, rel),
  j: (addr) => encJ(0x02, addr),
};

class Z64Builder {
  constructor(totalBytes = 8192) {
    this.buf = new Uint8Array(totalBytes);
    this.view = new DataView(this.buf.buffer);
    this.pos = ROM_CODE_OFFSET;
    this.labels = new Map();
    this.fixups = [];
  }

  curPc() {
    return (ENTRY_PC + (this.pos - ROM_CODE_OFFSET)) >>> 0;
  }

  label(name) {
    this.labels.set(name, this.curPc());
  }

  emit(word) {
    this.view.setUint32(this.pos, word >>> 0, false); // big-endian!
    this.pos += 4;
  }

  li32(rt, val) {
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

  beq(rs, rt, label) {
    const at = this.pos;
    const pc = this.curPc();
    this.emit(0);
    this.fixups.push({ kind: "branch", op: 0x04, rs, rt, at, pc, label });
  }

  bne(rs, rt, label) {
    const at = this.pos;
    const pc = this.curPc();
    this.emit(0);
    this.fixups.push({ kind: "branch", op: 0x05, rs, rt, at, pc, label });
  }

  j(label) {
    const at = this.pos;
    this.emit(0);
    this.fixups.push({ kind: "j", at, label });
  }

  finalize(title = "ID N64 HOMEBREW") {
    for (const fx of this.fixups) {
      const target = this.labels.get(fx.label);
      if (target === undefined) {
        throw new Error(`Undefined MIPS label: ${fx.label}`);
      }
      if (fx.kind === "branch") {
        const rel = ((target - (fx.pc + 4)) >> 2) & 0xffff;
        this.view.setUint32(fx.at, encI(fx.op, fx.rs, fx.rt, rel), false);
      } else if (fx.kind === "j") {
        this.view.setUint32(fx.at, mips.j(target), false);
      }
    }

    // Write .z64 big-endian header (zero Nintendo IPL3/CIC bytes)
    this.buf[0] = 0x80;
    this.buf[1] = 0x37;
    this.buf[2] = 0x12;
    this.buf[3] = 0x40;
    // Clock rate override (0 = default)
    this.view.setUint32(0x04, 0x0000000f, false);
    // Entry point (KSEG0 RDRAM)
    this.view.setUint32(0x08, ENTRY_PC, false);
    // Release version
    this.view.setUint32(0x0c, 0x00001444, false);
    // Clean-room title at 0x20..0x33 (20 ASCII bytes, space-padded)
    const padded = title.slice(0, 20).padEnd(20, " ");
    for (let i = 0; i < 20; i++) {
      this.buf[0x20 + i] = padded.charCodeAt(i) & 0x7f;
    }
    // Cartridge ID & Region ("NHBE" = N64 Homebrew)
    this.buf[0x3b] = "N".charCodeAt(0);
    this.buf[0x3c] = "H".charCodeAt(0);
    this.buf[0x3d] = "B".charCodeAt(0);
    this.buf[0x3e] = "E".charCodeAt(0);
    this.buf[0x3f] = 0x00;

    return this.buf;
  }
}

function buildHomebrewZ64() {
  const b = new Z64Builder(8192);

  // Base pointers:
  // $s0 = 0x80010000 (state struct: +0 frame_counter, +4 beacon_x, +8 beacon_y, +12 color_idx, +16 last_input)
  // $s1 = 0x80100000 (framebuffer base in RDRAM, 320x240 RGBA5551)
  // $s2 = 0xA4400000 (VI MMIO base)
  // $s3 = 0xBFC007C0 (PIF RAM Controller 1 direct base)
  b.li32(R.s0, 0x80010000);
  b.li32(R.s1, 0x80100000);
  b.li32(R.s2, 0xa4400000);
  b.li32(R.s3, 0xbfc007c0);

  // Initialize state struct in RDRAM
  b.emit(mips.sw(R.zero, 0, R.s0)); // frame_counter = 0
  b.emit(mips.ori(R.t0, R.zero, 152));
  b.emit(mips.sw(R.t0, 4, R.s0)); // beacon_x = 152
  b.emit(mips.ori(R.t0, R.zero, 112));
  b.emit(mips.sw(R.t0, 8, R.s0)); // beacon_y = 112
  b.emit(mips.sw(R.zero, 12, R.s0)); // color_idx = 0
  b.emit(mips.sw(R.zero, 16, R.s0)); // last_input = 0

  // Configure VI MMIO: VI_ORIGIN=0x00100000, VI_WIDTH=320, VI_CTRL=2 (16-bit RGBA5551)
  b.li32(R.t0, 0x00100000);
  b.emit(mips.sw(R.t0, 4, R.s2));
  b.emit(mips.ori(R.t0, R.zero, 320));
  b.emit(mips.sw(R.t0, 8, R.s2));
  b.emit(mips.ori(R.t0, R.zero, 2));
  b.emit(mips.sw(R.t0, 0, R.s2));

  // ---------- Main Frame Loop ----------
  b.label("frame_loop");

  // 1. Increment 32-bit frame_counter at 0($s0)
  b.emit(mips.lw(R.t0, 0, R.s0));
  b.emit(mips.addiu(R.t0, R.t0, 1));
  b.emit(mips.sw(R.t0, 0, R.s0));

  // 2. Read Controller 1 16-bit active-high button mask from PIF RAM 0xBFC007C0
  b.emit(mips.lhu(R.t1, 0, R.s3));
  b.emit(mips.sw(R.t1, 16, R.s0));

  // Load beacon_x ($t2), beacon_y ($t3), color_idx ($t4)
  b.emit(mips.lw(R.t2, 4, R.s0));
  b.emit(mips.lw(R.t3, 8, R.s0));
  b.emit(mips.lw(R.t4, 12, R.s0));

  // D_RIGHT (0x0100): beacon_x += 4 (if < 296)
  b.emit(mips.andi(R.t5, R.t1, 0x0100));
  b.beq(R.t5, R.zero, "chk_left");
  b.emit(mips.nop());
  b.emit(mips.sltiu(R.t6, R.t2, 296));
  b.beq(R.t6, R.zero, "chk_left");
  b.emit(mips.nop());
  b.emit(mips.addiu(R.t2, R.t2, 4));

  // D_LEFT (0x0200): beacon_x -= 4 (if >= 8)
  b.label("chk_left");
  b.emit(mips.andi(R.t5, R.t1, 0x0200));
  b.beq(R.t5, R.zero, "chk_down");
  b.emit(mips.nop());
  b.emit(mips.sltiu(R.t6, R.t2, 8));
  b.bne(R.t6, R.zero, "chk_down");
  b.emit(mips.nop());
  b.emit(mips.addiu(R.t2, R.t2, -4));

  // D_DOWN (0x0400): beacon_y += 4 (if < 216)
  b.label("chk_down");
  b.emit(mips.andi(R.t5, R.t1, 0x0400));
  b.beq(R.t5, R.zero, "chk_up");
  b.emit(mips.nop());
  b.emit(mips.sltiu(R.t6, R.t3, 216));
  b.beq(R.t6, R.zero, "chk_up");
  b.emit(mips.nop());
  b.emit(mips.addiu(R.t3, R.t3, 4));

  // D_UP (0x0800): beacon_y -= 4 (if >= 8)
  b.label("chk_up");
  b.emit(mips.andi(R.t5, R.t1, 0x0800));
  b.beq(R.t5, R.zero, "chk_action");
  b.emit(mips.nop());
  b.emit(mips.sltiu(R.t6, R.t3, 8));
  b.bne(R.t6, R.zero, "chk_action");
  b.emit(mips.nop());
  b.emit(mips.addiu(R.t3, R.t3, -4));

  // A (0x8000) | B (0x4000) | START (0x1000): increment color_idx
  b.label("chk_action");
  b.emit(mips.andi(R.t5, R.t1, 0xd000));
  b.beq(R.t5, R.zero, "save_state_vars");
  b.emit(mips.nop());
  b.emit(mips.addiu(R.t4, R.t4, 1));

  b.label("save_state_vars");
  b.emit(mips.sw(R.t2, 4, R.s0));
  b.emit(mips.sw(R.t3, 8, R.s0));
  b.emit(mips.sw(R.t4, 12, R.s0));

  // 3. Render 320x240 deterministic gradient background (4x unrolled SW = 8 pixels/iter)
  // $s4 = ptr, $s5 = y (0..239), $s6 = 240
  b.emit(mips.addu(R.s4, R.s1, R.zero));
  b.emit(mips.ori(R.s5, R.zero, 0));
  b.emit(mips.ori(R.s6, R.zero, 240));

  b.label("bg_row_loop");
  // Compute row RGBA5551 pixel:
  // r5 = (y >> 3) & 0x1F
  // g5 = ((y >> 3) + frame_counter) & 0x1F
  // b5 = ((color_idx * 4) + 10) & 0x1F
  b.emit(mips.srl(R.t5, R.s5, 3)); // y >> 3
  b.emit(mips.andi(R.t5, R.t5, 0x1f));
  b.emit(mips.sll(R.t6, R.t5, 11)); // r5 << 11

  b.emit(mips.addu(R.t7, R.t5, R.t0)); // (y >> 3) + frame_counter
  b.emit(mips.andi(R.t7, R.t7, 0x1f));
  b.emit(mips.sll(R.t7, R.t7, 6)); // g5 << 6
  b.emit(mips.or(R.t6, R.t6, R.t7));

  b.emit(mips.sll(R.t7, R.t4, 2)); // color_idx * 4
  b.emit(mips.addiu(R.t7, R.t7, 10));
  b.emit(mips.andi(R.t7, R.t7, 0x1f));
  b.emit(mips.sll(R.t7, R.t7, 1)); // b5 << 1
  b.emit(mips.or(R.t6, R.t6, R.t7));
  b.emit(mips.ori(R.t6, R.t6, 1)); // alpha = 1

  // Pack two identical 16-bit pixels into 32-bit word $t6
  b.emit(mips.sll(R.t7, R.t6, 16));
  b.emit(mips.or(R.t6, R.t6, R.t7));

  // Inner loop: 40 chunks * 16 bytes = 640 bytes (320 pixels)
  b.emit(mips.ori(R.t8, R.zero, 40));
  b.label("bg_col_loop");
  b.emit(mips.sw(R.t6, 0, R.s4));
  b.emit(mips.sw(R.t6, 4, R.s4));
  b.emit(mips.sw(R.t6, 8, R.s4));
  b.emit(mips.sw(R.t6, 12, R.s4));
  b.emit(mips.addiu(R.t8, R.t8, -1));
  b.bne(R.t8, R.zero, "bg_col_loop");
  b.emit(mips.addiu(R.s4, R.s4, 16)); // delay slot advances pointer

  b.emit(mips.addiu(R.s5, R.s5, 1));
  b.bne(R.s5, R.s6, "bg_row_loop");
  b.emit(mips.nop());

  // 4. Draw 16x16 movable beacon box at (beacon_x=$t2, beacon_y=$t3)
  // Color alternates by color_idx & 1: 0xFFC1 (bright yellow) vs 0x07FF (bright cyan)
  b.emit(mips.andi(R.t5, R.t4, 1));
  b.bne(R.t5, R.zero, "beacon_cyan");
  b.emit(mips.nop());
  b.emit(mips.ori(R.t6, R.zero, 0xffc1));
  b.j("beacon_draw");
  b.emit(mips.nop());
  b.label("beacon_cyan");
  b.emit(mips.ori(R.t6, R.zero, 0x07ff));

  b.label("beacon_draw");
  // Compute byte offset = (beacon_y * 320 + beacon_x) * 2 using real MULTU + MFLO
  b.emit(mips.ori(R.t7, R.zero, 320));
  b.emit(mips.multu(R.t3, R.t7));
  b.emit(mips.mflo(R.t7));
  b.emit(mips.addu(R.t7, R.t7, R.t2));
  b.emit(mips.sll(R.t7, R.t7, 1));
  b.emit(mips.addu(R.s4, R.s1, R.t7)); // row_ptr

  b.emit(mips.ori(R.s5, R.zero, 16)); // 16 rows
  b.label("box_row");
  b.emit(mips.addu(R.t8, R.s4, R.zero));
  b.emit(mips.ori(R.t9, R.zero, 16)); // 16 cols
  b.label("box_col");
  b.emit(mips.sh(R.t6, 0, R.t8));
  b.emit(mips.addiu(R.t9, R.t9, -1));
  b.bne(R.t9, R.zero, "box_col");
  b.emit(mips.addiu(R.t8, R.t8, 2)); // delay slot advances pixel ptr

  b.emit(mips.addiu(R.s5, R.s5, -1));
  b.bne(R.s5, R.zero, "box_row");
  b.emit(mips.addiu(R.s4, R.s4, 640)); // delay slot advances by 320*2 stride

  // 5. Wait for VBlank (VI_CURRENT >= 240), then wait for next frame wrap (VI_CURRENT < 240)
  b.label("wait_vblank");
  b.emit(mips.lw(R.t8, 16, R.s2));
  b.emit(mips.sltiu(R.t9, R.t8, 240));
  b.bne(R.t9, R.zero, "wait_vblank");
  b.emit(mips.nop());

  b.label("wait_next_frame");
  b.emit(mips.lw(R.t8, 16, R.s2));
  b.emit(mips.sltiu(R.t9, R.t8, 240));
  b.beq(R.t9, R.zero, "wait_next_frame");
  b.emit(mips.nop());

  b.j("frame_loop");
  b.emit(mips.nop());

  return b.finalize("ID N64 HOMEBREW");
}

// ---------- Write Positive & Negative .z64 Fixtures ----------
const homebrewBytes = buildHomebrewZ64();
fs.writeFileSync(path.join(HERE, "homebrew.z64"), homebrewBytes);

const emptyZ64 = new Uint8Array(0);
fs.writeFileSync(path.join(HERE, "empty.z64"), emptyZ64);

const swappedV64 = new Uint8Array(homebrewBytes);
for (let i = 0; i < swappedV64.length; i += 2) {
  const tmp = swappedV64[i];
  swappedV64[i] = swappedV64[i + 1];
  swappedV64[i + 1] = tmp;
}
fs.writeFileSync(path.join(HERE, "swapped-v64.z64"), swappedV64);

const littleN64 = new Uint8Array(homebrewBytes);
for (let i = 0; i < littleN64.length; i += 4) {
  const a = littleN64[i];
  const b0 = littleN64[i + 1];
  const c = littleN64[i + 2];
  const d = littleN64[i + 3];
  littleN64[i] = d;
  littleN64[i + 1] = c;
  littleN64[i + 2] = b0;
  littleN64[i + 3] = a;
}
fs.writeFileSync(path.join(HERE, "little-n64.z64"), littleN64);

const badMagic = new Uint8Array(homebrewBytes);
badMagic[0] = 0xde;
badMagic[1] = 0xad;
badMagic[2] = 0xbe;
badMagic[3] = 0xef;
fs.writeFileSync(path.join(HERE, "bad-magic.z64"), badMagic);

const truncated = new Uint8Array(homebrewBytes.slice(0, 2048));
fs.writeFileSync(path.join(HERE, "truncated.z64"), truncated);

const badEntry = new Uint8Array(homebrewBytes);
new DataView(badEntry.buffer).setUint32(0x08, 0x00000001, false); // unaligned & outside KSEG0 RDRAM
fs.writeFileSync(path.join(HERE, "bad-entry.z64"), badEntry);

const oversized = new Uint8Array(1048576 + 4096);
oversized.set(homebrewBytes.subarray(0, 64), 0);
fs.writeFileSync(path.join(HERE, "oversized.z64"), oversized);

// ---------- Negative .wasm Fixtures ----------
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
    cartridgeId: "n64/homebrew-beacon",
    systemId: "n64",
    profileId: "n64-homebrew",
    title: "Homebrew Beacon (N64)",
    creator: "developing.today",
    releaseDate: "2026-12-28",
    spdx: "MIT",
    upstreamUrl: "https://github.com/developing-today/code",
    upstreamRevision: "original",
    sha256: hbHash,
    sizeBytes: homebrewBytes.length,
    description:
      "Original clean-room MIPS R4300i big-endian N64 homebrew fixture (.z64) exercising VI RGBA5551 320x240 framebuffer output, RDRAM state counter, PIF Controller 1 MMIO polling, MULTU/MFLO beacon rendering, and VSync polling. Zero proprietary Nintendo IPL3/CIC bytes.",
    licenseEvidence: "pkgs/id-explorer/platforms/notices/n64.json",
    quirks: {
      firmwareFreeHle: true,
      viFormat: "rgba5551",
      zeroNintendoIpl3Bytes: true,
    },
    keyMap: {
      ArrowLeft: "Move beacon left (D-Left)",
      ArrowRight: "Move beacon right (D-Right)",
      ArrowUp: "Move beacon up (D-Up)",
      ArrowDown: "Move beacon down (D-Down)",
      z: "Button A (cycle beacon/background color)",
      x: "Button B (cycle beacon/background color)",
    },
    deepLink: `/try/system/n64/cart/homebrew-beacon/?sha256=${hbHash.slice(0, 12)}`,
  },
];

fs.writeFileSync(path.join(HERE, "manifest.json"), JSON.stringify(manifest, null, 2) + "\n");
console.log(
  JSON.stringify(
    {
      homebrewZ64: homebrewBytes.length,
      homebrewSha256: hbHash,
      emptyZ64: emptyZ64.length,
      swappedV64: swappedV64.length,
      littleN64: littleN64.length,
      badMagic: badMagic.length,
      truncated: truncated.length,
      badEntry: badEntry.length,
      oversized: oversized.length,
      badImportWasm: badImportWasm.length,
      oversizedMemWasm: oversizedMemWasm.length,
      startSectionWasm: startSectionWasm.length,
    },
    null,
    2
  )
);
