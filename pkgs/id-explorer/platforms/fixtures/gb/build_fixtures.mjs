#!/usr/bin/env node
// Clean-room SM83 assembler & deterministic fixture builder for GB / GBC (#31717).
// Produces homebrew.gb (DMG MBC1), homebrew.gbc (CGB MBC5), negative test fixtures,
// and manifest.json (id.cartridge-manifest/v1).
// ZERO proprietary Nintendo boot ROM or logo bitmap bytes.
// CLI contract (#3352): accepts zero arguments; any argument exits 2.

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { sha256Hex } from "../../sha256.mjs";

if (process.argv.length > 2) {
  process.stderr.write(
    `error: unexpected argument: ${process.argv[2]}\nusage: node build_fixtures.mjs  (takes no arguments)\n`
  );
  process.exit(2);
}

const here = path.dirname(fileURLToPath(import.meta.url));

// Minimal two-pass SM83 binary emitter with exact symbolic labels.
class Asm {
  constructor(base = 0) {
    this.base = base;
    this.bytes = [];
    this.labels = new Map();
    this.fixups = [];
  }
  get pc() {
    return this.base + this.bytes.length;
  }
  org(addr) {
    if (addr < this.pc) {
      throw new Error(`org 0x${addr.toString(16)} backwards from 0x${this.pc.toString(16)}`);
    }
    while (this.pc < addr) this.bytes.push(0x00);
  }
  label(name) {
    if (this.labels.has(name)) throw new Error(`duplicate label: ${name}`);
    this.labels.set(name, this.pc);
  }
  db(...vals) {
    for (const v of vals) {
      if (Array.isArray(v)) this.db(...v);
      else this.bytes.push(v & 0xff);
    }
  }
  dw(val) {
    if (typeof val === "string") {
      this.fixups.push({ type: "abs16", pos: this.bytes.length, label: val });
      this.bytes.push(0, 0);
    } else {
      this.bytes.push(val & 0xff, (val >> 8) & 0xff);
    }
  }
  emitRel(op, target) {
    this.bytes.push(op);
    if (typeof target === "string") {
      this.fixups.push({ type: "rel8", pos: this.bytes.length, label: target, pcAfter: this.pc + 1 });
      this.bytes.push(0);
    } else {
      this.bytes.push(target & 0xff);
    }
  }
  // Common SM83 instructions
  nop() { this.db(0x00); }
  halt() { this.db(0x76); }
  di() { this.db(0xf3); }
  ei() { this.db(0xfb); }
  ret() { this.db(0xc9); }
  reti() { this.db(0xd9); }
  scf() { this.db(0x37); }
  cpl() { this.db(0x2f); }
  ld_a_n(n) { this.db(0x3e, n); }
  ld_b_n(n) { this.db(0x06, n); }
  ld_c_n(n) { this.db(0x0e, n); }
  ld_d_n(n) { this.db(0x16, n); }
  ld_e_n(n) { this.db(0x1e, n); }
  ld_h_n(n) { this.db(0x26, n); }
  ld_l_n(n) { this.db(0x2e, n); }
  ld_bc_nn(nn) { this.db(0x01); this.dw(nn); }
  ld_de_nn(nn) { this.db(0x11); this.dw(nn); }
  ld_hl_nn(nn) { this.db(0x21); this.dw(nn); }
  ld_sp_nn(nn) { this.db(0x31); this.dw(nn); }
  ld_nn_a(nn) { this.db(0xea); this.dw(nn); }
  ld_a_nn(nn) { this.db(0xfa); this.dw(nn); }
  ldh_n_a(n) { this.db(0xe0, n); }
  ldh_a_n(n) { this.db(0xf0, n); }
  ld_hli_a() { this.db(0x22); }
  ld_a_hli() { this.db(0x2a); }
  ld_hl_a() { this.db(0x77); }
  ld_a_hl() { this.db(0x7e); }
  ld_a_de() { this.db(0x1a); }
  ld_hl_d() { this.db(0x72); }
  ld_b_a() { this.db(0x47); }
  ld_c_a() { this.db(0x4f); }
  ld_d_a() { this.db(0x57); }
  ld_e_a() { this.db(0x5f); }
  ld_a_b() { this.db(0x78); }
  ld_a_c() { this.db(0x79); }
  ld_a_d() { this.db(0x7a); }
  ld_a_e() { this.db(0x7b); }
  ld_c_b() { this.db(0x48); }
  inc_a() { this.db(0x3c); }
  dec_a() { this.db(0x3d); }
  inc_b() { this.db(0x04); }
  dec_b() { this.db(0x05); }
  inc_c() { this.db(0x0c); }
  dec_c() { this.db(0x0d); }
  inc_d() { this.db(0x14); }
  inc_e() { this.db(0x1c); }
  dec_e() { this.db(0x1d); }
  inc_de() { this.db(0x13); }
  inc_hl() { this.db(0x23); }
  inc_bc() { this.db(0x03); }
  dec_bc() { this.db(0x0b); }
  dec_hl_mem() { this.db(0x35); }
  inc_hl_mem() { this.db(0x34); }
  add_a_n(n) { this.db(0xc6, n); }
  sub_n(n) { this.db(0xd6, n); }
  and_n(n) { this.db(0xe6, n); }
  and_b() { this.db(0xa0); }
  xor_a() { this.db(0xaf); }
  xor_n(n) { this.db(0xee, n); }
  xor_b() { this.db(0xa8); }
  or_a() { this.db(0xb7); }
  or_c() { this.db(0xb1); }
  or_n(n) { this.db(0xf6, n); }
  cp_n(n) { this.db(0xfe, n); }
  cp_b() { this.db(0xb8); }
  bit_b_a(bit) { this.db(0xcb, 0x47 | ((bit & 7) << 3)); }
  jr(t) { this.emitRel(0x18, t); }
  jr_nz(t) { this.emitRel(0x20, t); }
  jr_z(t) { this.emitRel(0x28, t); }
  jr_nc(t) { this.emitRel(0x30, t); }
  jr_c(t) { this.emitRel(0x38, t); }
  jp(t) { this.db(0xc3); this.dw(t); }
  call(t) { this.db(0xcd); this.dw(t); }
  push_af() { this.db(0xf5); }
  pop_af() { this.db(0xf1); }

  resolve() {
    for (const f of this.fixups) {
      const addr = this.labels.get(f.label);
      if (addr === undefined) throw new Error(`unresolved label: ${f.label}`);
      if (f.type === "abs16") {
        this.bytes[f.pos] = addr & 0xff;
        this.bytes[f.pos + 1] = (addr >> 8) & 0xff;
      } else {
        const diff = addr - f.pcAfter;
        if (diff < -128 || diff > 127) {
          throw new Error(`rel8 out of range for ${f.label}: ${diff}`);
        }
        this.bytes[f.pos] = diff & 0xff;
      }
    }
    return Uint8Array.from(this.bytes);
  }
}

function rgb888To555(r, g, b) {
  return (r >> 3) | ((g >> 3) << 5) | ((b >> 3) << 10);
}

function cgbPaletteBytes(colors) {
  const out = [];
  for (const [r, g, b] of colors) {
    const v = rgb888To555(r, g, b);
    out.push(v & 0xff, (v >> 8) & 0xff);
  }
  return out;
}

function finalizeCartHeader(rom, { title, cgbFlag, cartType, romSizeCode, ramSizeCode }) {
  // ZERO proprietary Nintendo logo bytes (0x0104..0x0133 left 0x00).
  rom.fill(0x00, 0x0104, 0x0134);
  rom.fill(0x00, 0x0134, 0x014e);

  const enc = new TextEncoder().encode(title.slice(0, 15));
  rom.set(enc, 0x0134);
  rom[0x0143] = cgbFlag;
  rom[0x0144] = 0x44; // 'D'
  rom[0x0145] = 0x54; // 'T'
  rom[0x0146] = 0x00; // SGB flag off
  rom[0x0147] = cartType;
  rom[0x0148] = romSizeCode;
  rom[0x0149] = ramSizeCode;
  rom[0x014a] = 0x01; // non-JP
  rom[0x014b] = 0x33; // new licensee
  rom[0x014c] = 0x00; // version 0

  // Pan Docs header complement checksum over 0x0134..0x014C
  let x = 0;
  for (let i = 0x0134; i <= 0x014c; i++) {
    x = (x - rom[i] - 1) & 0xff;
  }
  rom[0x014d] = x;

  // Global checksum (0x014E..0x014F)
  rom[0x014e] = 0;
  rom[0x014f] = 0;
  let sum = 0;
  for (let i = 0; i < rom.length; i++) sum = (sum + rom[i]) & 0xffff;
  rom[0x014e] = (sum >> 8) & 0xff;
  rom[0x014f] = sum & 0xff;
}

// Original 2bpp tile artwork (16 bytes per 8x8 tile)
const TILE_EMPTY_CHECKER = [
  0x55, 0x00, 0xaa, 0x00, 0x55, 0x00, 0xaa, 0x00,
  0x55, 0x00, 0xaa, 0x00, 0x55, 0x00, 0xaa, 0x00,
];
const TILE_BORDER = [
  0xff, 0xff, 0xc3, 0x81, 0xa5, 0xbd, 0x81, 0x99,
  0x81, 0x99, 0xa5, 0xbd, 0xc3, 0x81, 0xff, 0xff,
];
const TILE_SPRITE_A = [
  0x18, 0x18, 0x3c, 0x24, 0x7e, 0x5a, 0xff, 0xc3,
  0xff, 0xc3, 0x7e, 0x5a, 0x3c, 0x24, 0x18, 0x18,
];
const TILE_SPRITE_B = [
  0x3c, 0x3c, 0x42, 0x7e, 0x99, 0xe7, 0xbd, 0xc3,
  0xbd, 0xc3, 0x99, 0xe7, 0x42, 0x7e, 0x3c, 0x3c,
];
const TILE_CGB_BANK1_STAR = [
  0x18, 0x00, 0x3c, 0x18, 0x7e, 0x3c, 0xff, 0x7e,
  0xff, 0x7e, 0x7e, 0x3c, 0x3c, 0x18, 0x18, 0x00,
];

function buildSharedLoop(a, { spriteAttrToggle }) {
  // HRAM layout:
  // 0xFF80 = vblank flag
  // 0xFF81 = sprY (OAM Y, starts 72)
  // 0xFF82 = sprX (OAM X, starts 84)
  // 0xFF83 = sprTile (2 or 3)
  // 0xFF84 = prevA (0 or 1)
  // 0xFF85 = sprAttr (0 or 1 palette on CGB)
  a.label("loop");
  a.halt();
  a.ldh_a_n(0x80);
  a.or_a();
  a.jr_z("loop");
  a.xor_a();
  a.ldh_n_a(0x80);

  // Poll D-pad (select bit 4 = 0 -> write 0x20 to P1)
  a.ld_a_n(0x20);
  a.ldh_n_a(0x00);
  a.ldh_a_n(0x00);
  a.ldh_a_n(0x00); // settle
  a.cpl();
  a.and_n(0x0f);
  a.ld_b_a(); // B = D-pad active-high (0=R, 1=L, 2=U, 3=D)

  // Right (bit 0)
  a.ld_a_b();
  a.and_n(0x01);
  a.jr_z("no_right");
  a.ldh_a_n(0x82);
  a.cp_n(152);
  a.jr_nc("no_right");
  a.add_a_n(2);
  a.ldh_n_a(0x82);
  a.label("no_right");

  // Left (bit 1)
  a.ld_a_b();
  a.and_n(0x02);
  a.jr_z("no_left");
  a.ldh_a_n(0x82);
  a.cp_n(16);
  a.jr_c("no_left");
  a.sub_n(2);
  a.ldh_n_a(0x82);
  a.label("no_left");

  // Up (bit 2)
  a.ld_a_b();
  a.and_n(0x04);
  a.jr_z("no_up");
  a.ldh_a_n(0x81);
  a.cp_n(24);
  a.jr_c("no_up");
  a.sub_n(2);
  a.ldh_n_a(0x81);
  a.label("no_up");

  // Down (bit 3)
  a.ld_a_b();
  a.and_n(0x08);
  a.jr_z("no_down");
  a.ldh_a_n(0x81);
  a.cp_n(144);
  a.jr_nc("no_down");
  a.add_a_n(2);
  a.ldh_n_a(0x81);
  a.label("no_down");

  // Poll Action buttons (select bit 5 = 0 -> write 0x10 to P1)
  a.ld_a_n(0x10);
  a.ldh_n_a(0x00);
  a.ldh_a_n(0x00);
  a.ldh_a_n(0x00);
  a.cpl();
  a.and_n(0x01); // bit0 = A button
  a.ld_c_a();
  a.ldh_a_n(0x84); // prevA
  a.ld_b_a();
  a.ld_a_c();
  a.ldh_n_a(0x84);
  // Rising edge if C == 1 and B == 0
  a.or_a();
  a.jr_z("no_a_press");
  a.ld_a_b();
  a.or_a();
  a.jr_nz("no_a_press");

  // Toggle sprite tile 2 <-> 3
  a.ldh_a_n(0x83);
  a.xor_n(0x01);
  a.ldh_n_a(0x83);
  if (spriteAttrToggle) {
    a.ldh_a_n(0x85);
    a.xor_n(0x01);
    a.ldh_n_a(0x85);
  }
  // Increment 16-bit LE battery SRAM counter at 0xA000..0xA001
  a.ld_hl_nn(0xa000);
  a.ld_a_hl();
  a.inc_a();
  a.ld_hli_a();
  a.jr_nz("no_carry");
  a.inc_hl_mem();
  a.label("no_carry");
  a.label("no_a_press");

  // Update shadow OAM at 0xC000..0xC003, then trigger OAM DMA (0xFF46 = 0xC0)
  a.ld_hl_nn(0xc000);
  a.ldh_a_n(0x81);
  a.ld_hli_a(); // Y
  a.ldh_a_n(0x82);
  a.ld_hli_a(); // X
  a.ldh_a_n(0x83);
  a.ld_hli_a(); // Tile
  a.ldh_a_n(0x85);
  a.ld_hli_a(); // Attr
  a.ld_a_n(0xc0);
  a.ldh_n_a(0x46); // OAM DMA transfer

  a.jp("loop");
}

function buildDmgRom() {
  const rom = new Uint8Array(64 * 1024); // 64 KiB, 4 banks (MBC1)
  const a = new Asm(0);

  // VBlank interrupt handler at 0x0040
  a.org(0x0040);
  a.push_af();
  a.ld_a_n(0x01);
  a.ldh_n_a(0x80);
  a.pop_af();
  a.reti();

  // Entry point at 0x0100
  a.org(0x0100);
  a.nop();
  a.jp("main");

  // Main code after cartridge header at 0x0150
  a.org(0x0150);
  a.label("main");
  a.di();
  a.ld_sp_nn(0xfffe);
  a.xor_a();
  a.ldh_n_a(0x40); // LCD off

  // Enable MBC1 SRAM (0x0A -> 0x0000) and select bank 1
  a.ld_a_n(0x0a);
  a.ld_nn_a(0x0000);
  a.ld_a_n(0x01);
  a.ld_nn_a(0x2000);

  // Initialize SRAM magic 'DT' at 0xA002..0xA003 if absent
  a.ld_a_nn(0xa002);
  a.cp_n(0x44);
  a.jr_nz("init_sram");
  a.ld_a_nn(0xa003);
  a.cp_n(0x54);
  a.jr_z("sram_ok");
  a.label("init_sram");
  a.xor_a();
  a.ld_nn_a(0xa000);
  a.ld_nn_a(0xa001);
  a.ld_a_n(0x44);
  a.ld_nn_a(0xa002);
  a.ld_a_n(0x54);
  a.ld_nn_a(0xa003);
  a.label("sram_ok");

  // Copy 4 tiles (64 bytes) to VRAM 0x8000
  a.ld_de_nn("tiles_dmg");
  a.ld_hl_nn(0x8000);
  a.ld_b_n(64);
  a.label("copy_tiles");
  a.ld_a_de();
  a.ld_hli_a();
  a.inc_de();
  a.dec_b();
  a.jr_nz("copy_tiles");

  // Build framed 32x18 visible tilemap at 0x9800
  a.ld_hl_nn(0x9800);
  a.ld_c_n(18); // rows
  a.label("row_loop");
  a.ld_b_n(20); // visible cols
  a.label("col_loop");
  // Border on top/bottom row or left/right col
  a.ld_a_c();
  a.cp_n(18);
  a.jr_z("put_border");
  a.cp_n(1);
  a.jr_z("put_border");
  a.ld_a_b();
  a.cp_n(20);
  a.jr_z("put_border");
  a.cp_n(1);
  a.jr_z("put_border");
  a.xor_a();
  a.jr("put_tile");
  a.label("put_border");
  a.ld_a_n(1);
  a.label("put_tile");
  a.ld_hli_a();
  a.dec_b();
  a.jr_nz("col_loop");
  // Advance 12 offscreen columns to next row
  a.ld_b_n(12);
  a.label("skip_cols");
  a.inc_hl();
  a.dec_b();
  a.jr_nz("skip_cols");
  a.dec_c();
  a.jr_nz("row_loop");

  // Clear shadow OAM page 0xC000..0xC09F
  a.ld_hl_nn(0xc000);
  a.ld_b_n(160);
  a.xor_a();
  a.label("clr_oam");
  a.ld_hli_a();
  a.dec_b();
  a.jr_nz("clr_oam");

  // Init HRAM sprite state
  a.xor_a();
  a.ldh_n_a(0x80); // vblank flag
  a.ld_a_n(72);
  a.ldh_n_a(0x81); // sprY
  a.ld_a_n(84);
  a.ldh_n_a(0x82); // sprX
  a.ld_a_n(2);
  a.ldh_n_a(0x83); // sprTile
  a.xor_a();
  a.ldh_n_a(0x84); // prevA
  a.ldh_n_a(0x85); // sprAttr

  // Initial OAM DMA
  a.ld_hl_nn(0xc000);
  a.ld_a_n(72);
  a.ld_hli_a();
  a.ld_a_n(84);
  a.ld_hli_a();
  a.ld_a_n(2);
  a.ld_hli_a();
  a.xor_a();
  a.ld_hli_a();
  a.ld_a_n(0xc0);
  a.ldh_n_a(0x46);

  // Palettes & LCD on
  a.ld_a_n(0xe4);
  a.ldh_n_a(0x47); // BGP
  a.ldh_n_a(0x48); // OBP0
  a.ld_a_n(0x1b);
  a.ldh_n_a(0x49); // OBP1
  a.xor_a();
  a.ldh_n_a(0x42); // SCY
  a.ldh_n_a(0x43); // SCX
  a.ld_a_n(0x93);
  a.ldh_n_a(0x40); // LCDC: LCD on, BG on, OBJ on, unsigned tiles
  a.ld_a_n(0x01);
  a.ldh_n_a(0xff); // IE: VBlank
  a.ei();

  buildSharedLoop(a, { spriteAttrToggle: false });

  a.label("tiles_dmg");
  a.db(TILE_EMPTY_CHECKER, TILE_BORDER, TILE_SPRITE_A, TILE_SPRITE_B);

  const code = a.resolve();
  rom.set(code, 0);
  // Bank 2 marker for MBC1 banking verification
  rom[0x8000] = 0x5a;
  rom[0x8001] = 0xa5;
  // Bank 3 marker
  rom[0xc000] = 0x33;

  finalizeCartHeader(rom, {
    title: "DT-HOMEBREW-GB",
    cgbFlag: 0x00, // DMG only
    cartType: 0x03, // MBC1 + RAM + Battery
    romSizeCode: 0x01, // 64 KiB
    ramSizeCode: 0x02, // 8 KiB
  });
  return rom;
}

function buildCgbRom() {
  const rom = new Uint8Array(64 * 1024); // 64 KiB, 4 banks (MBC5)
  const a = new Asm(0);

  // VBlank interrupt handler
  a.org(0x0040);
  a.push_af();
  a.ld_a_n(0x01);
  a.ldh_n_a(0x80);
  a.pop_af();
  a.reti();

  // Entry point
  a.org(0x0100);
  a.nop();
  a.jp("main");

  a.org(0x0150);
  a.label("main");
  a.di();
  a.ld_sp_nn(0xfffe);
  a.xor_a();
  a.ldh_n_a(0x40); // LCD off

  // Enable MBC5 SRAM (0x0A -> 0x0000), select ROM bank 1
  a.ld_a_n(0x0a);
  a.ld_nn_a(0x0000);
  a.ld_a_n(0x01);
  a.ld_nn_a(0x2000);

  // Init SRAM magic 'DC' at 0xA002..0xA003
  a.ld_a_nn(0xa002);
  a.cp_n(0x44);
  a.jr_nz("init_sram");
  a.ld_a_nn(0xa003);
  a.cp_n(0x43);
  a.jr_z("sram_ok");
  a.label("init_sram");
  a.xor_a();
  a.ld_nn_a(0xa000);
  a.ld_nn_a(0xa001);
  a.ld_a_n(0x44);
  a.ld_nn_a(0xa002);
  a.ld_a_n(0x43);
  a.ld_nn_a(0xa003);
  a.label("sram_ok");

  // Program CGB BG Color Palettes (4 palettes x 4 colors x 2 bytes = 32 bytes)
  a.ld_a_n(0x80); // index 0 + auto-increment
  a.ldh_n_a(0x68); // BCPS
  a.ld_hl_nn("bg_pals");
  a.ld_b_n(32);
  a.label("copy_bg_pal");
  a.ld_a_hli();
  a.ldh_n_a(0x69); // BCPD
  a.dec_b();
  a.jr_nz("copy_bg_pal");

  // Program CGB OBJ Color Palettes (2 palettes = 16 bytes)
  a.ld_a_n(0x80);
  a.ldh_n_a(0x6a); // OCPS
  a.ld_hl_nn("obj_pals");
  a.ld_b_n(16);
  a.label("copy_obj_pal");
  a.ld_a_hli();
  a.ldh_n_a(0x6b); // OCPD
  a.dec_b();
  a.jr_nz("copy_obj_pal");

  // Copy 4 tiles to VRAM Bank 0
  a.xor_a();
  a.ldh_n_a(0x4f); // VBK = 0
  a.ld_de_nn("tiles_cgb_b0");
  a.ld_hl_nn(0x8000);
  a.ld_b_n(64);
  a.label("copy_t0");
  a.ld_a_de();
  a.ld_hli_a();
  a.inc_de();
  a.dec_b();
  a.jr_nz("copy_t0");

  // Copy star tile to VRAM Bank 1 tile slot 1 (0x8010)
  a.ld_a_n(0x01);
  a.ldh_n_a(0x4f); // VBK = 1
  a.ld_de_nn("tile_cgb_b1");
  a.ld_hl_nn(0x8010);
  a.ld_b_n(16);
  a.label("copy_t1");
  a.ld_a_de();
  a.ld_hli_a();
  a.inc_de();
  a.dec_b();
  a.jr_nz("copy_t1");

  // Write VRAM Bank 0 tile indices (0x9800): border = 1, interior = 0
  a.xor_a();
  a.ldh_n_a(0x4f); // VBK = 0
  a.ld_hl_nn(0x9800);
  a.ld_c_n(18);
  a.label("map_row");
  a.ld_b_n(20);
  a.label("map_col");
  a.ld_a_c();
  a.cp_n(18);
  a.jr_z("mb");
  a.cp_n(1);
  a.jr_z("mb");
  a.ld_a_b();
  a.cp_n(20);
  a.jr_z("mb");
  a.cp_n(1);
  a.jr_z("mb");
  a.xor_a();
  a.jr("mp");
  a.label("mb");
  a.ld_a_n(1);
  a.label("mp");
  a.ld_hli_a();
  a.dec_b();
  a.jr_nz("map_col");
  a.ld_b_n(12);
  a.label("ms");
  a.inc_hl();
  a.dec_b();
  a.jr_nz("ms");
  a.dec_c();
  a.jr_nz("map_row");

  // Write VRAM Bank 1 attributes (4 distinct RGB palettes across quadrants + bank-1 star border!)
  a.ld_a_n(0x01);
  a.ldh_n_a(0x4f); // VBK = 1
  a.ld_hl_nn(0x9800);
  a.ld_c_n(18);
  a.label("attr_row");
  a.ld_b_n(20);
  a.label("attr_col");
  // Border cells use tile bank 1 (bit 3 = 0x08) + palette 1
  a.ld_a_c();
  a.cp_n(18);
  a.jr_z("ab");
  a.cp_n(1);
  a.jr_z("ab");
  a.ld_a_b();
  a.cp_n(20);
  a.jr_z("ab");
  a.cp_n(1);
  a.jr_z("ab");
  // Quadrant palette selection: top-left=0, top-right=1, bot-left=2, bot-right=3
  a.ld_d_n(0);
  a.ld_a_c();
  a.cp_n(10); // bottom half (c <= 9)
  a.jr_nc("top_half");
  a.ld_d_n(2);
  a.label("top_half");
  a.ld_a_b();
  a.cp_n(11); // right half (b <= 10)
  a.jr_nc("put_attr_d");
  a.inc_d();
  a.label("put_attr_d");
  a.ld_hl_d();
  a.inc_hl();
  a.jr("attr_next");
  a.label("ab");
  a.ld_a_n(0x09); // VRAM bank 1 + palette 1
  a.ld_hli_a();
  a.label("attr_next");
  a.dec_b();
  a.jr_nz("attr_col");
  a.ld_b_n(12);
  a.label("as");
  a.inc_hl();
  a.dec_b();
  a.jr_nz("as");
  a.dec_c();
  a.jr_nz("attr_row");

  // Back to VRAM bank 0
  a.xor_a();
  a.ldh_n_a(0x4f);

  // Clear shadow OAM
  a.ld_hl_nn(0xc000);
  a.ld_b_n(160);
  a.xor_a();
  a.label("clr_oam");
  a.ld_hli_a();
  a.dec_b();
  a.jr_nz("clr_oam");

  // Init HRAM sprite state
  a.xor_a();
  a.ldh_n_a(0x80);
  a.ld_a_n(72);
  a.ldh_n_a(0x81);
  a.ld_a_n(84);
  a.ldh_n_a(0x82);
  a.ld_a_n(2);
  a.ldh_n_a(0x83);
  a.xor_a();
  a.ldh_n_a(0x84);
  a.ldh_n_a(0x85); // CGB OBJ palette 0

  // Initial OAM DMA
  a.ld_hl_nn(0xc000);
  a.ld_a_n(72);
  a.ld_hli_a();
  a.ld_a_n(84);
  a.ld_hli_a();
  a.ld_a_n(2);
  a.ld_hli_a();
  a.xor_a();
  a.ld_hli_a();
  a.ld_a_n(0xc0);
  a.ldh_n_a(0x46);

  // LCD on + VBlank IRQ
  a.xor_a();
  a.ldh_n_a(0x42);
  a.ldh_n_a(0x43);
  a.ld_a_n(0x93);
  a.ldh_n_a(0x40);
  a.ld_a_n(0x01);
  a.ldh_n_a(0xff);
  a.ei();

  buildSharedLoop(a, { spriteAttrToggle: true });

  a.label("bg_pals");
  a.db(
    cgbPaletteBytes([[20, 40, 120], [60, 180, 240], [160, 220, 255], [240, 248, 255]]), // Q0: cyan/navy
    cgbPaletteBytes([[140, 20, 40], [230, 90, 50], [250, 190, 60], [255, 245, 220]]),  // Q1: crimson/gold
    cgbPaletteBytes([[16, 96, 56], [48, 192, 112], [144, 240, 160], [235, 255, 240]]), // Q2: emerald
    cgbPaletteBytes([[96, 24, 140], [180, 60, 220], [245, 130, 210], [255, 235, 250]]) // Q3: violet/magenta
  );

  a.label("obj_pals");
  a.db(
    cgbPaletteBytes([[0, 0, 0], [255, 230, 30], [255, 110, 20], [255, 255, 255]]),     // OBJ0: bright yellow/orange
    cgbPaletteBytes([[0, 0, 0], [40, 255, 255], [255, 50, 220], [255, 255, 255]])      // OBJ1: cyan/magenta
  );

  a.label("tiles_cgb_b0");
  a.db(TILE_EMPTY_CHECKER, TILE_BORDER, TILE_SPRITE_A, TILE_SPRITE_B);
  a.label("tile_cgb_b1");
  a.db(TILE_CGB_BANK1_STAR);

  const code = a.resolve();
  rom.set(code, 0);
  // Bank 2 marker for MBC5 banking verification
  rom[0x8000] = 0xc5;
  rom[0x8001] = 0x5c;

  finalizeCartHeader(rom, {
    title: "DT-HOMEBREW-GBC",
    cgbFlag: 0xc0, // CGB only
    cartType: 0x1b, // MBC5 + RAM + Battery
    romSizeCode: 0x01, // 64 KiB
    ramSizeCode: 0x03, // 32 KiB
  });
  return rom;
}

// --- Build positive homebrew ROMs ---
const dmgRom = buildDmgRom();
const cgbRom = buildCgbRom();
fs.writeFileSync(path.join(here, "homebrew.gb"), dmgRom);
fs.writeFileSync(path.join(here, "homebrew.gbc"), cgbRom);

// --- Build negative ROM fixtures ---
// 1. bad-checksum.gb
const badCk = new Uint8Array(dmgRom);
badCk[0x014d] ^= 0xff;
fs.writeFileSync(path.join(here, "bad-checksum.gb"), badCk);

// 2. unsupported-mapper.gb (MBC2 = 0x05 with valid header checksum)
const badMapper = new Uint8Array(dmgRom);
badMapper[0x0147] = 0x05;
let mx = 0;
for (let i = 0x0134; i <= 0x014c; i++) mx = (mx - badMapper[i] - 1) & 0xff;
badMapper[0x014d] = mx;
fs.writeFileSync(path.join(here, "unsupported-mapper.gb"), badMapper);

// 3. truncated.gb (256 bytes)
fs.writeFileSync(path.join(here, "truncated.gb"), dmgRom.slice(0, 256));

// 4. bad-rom-size.gb (32 KiB file claiming 64 KiB ROM code 0x01 with valid checksum)
const badSize = new Uint8Array(32 * 1024);
badSize.set(dmgRom.slice(0, 32 * 1024));
badSize[0x0148] = 0x01; // claims 64 KiB
let sx = 0;
for (let i = 0x0134; i <= 0x014c; i++) sx = (sx - badSize[i] - 1) & 0xff;
badSize[0x014d] = sx;
fs.writeFileSync(path.join(here, "bad-rom-size.gb"), badSize);

// --- Build negative WASM fixtures ---
// 5. bad-import.wasm (declares an import from "env"."forbidden")
const badImportWasm = new Uint8Array([
  0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
  // Type section: 1 type () -> ()
  0x01, 0x04, 0x01, 0x60, 0x00, 0x00,
  // Import section (id=2): 1 import env.x func type 0
  0x02, 0x09, 0x01, 0x03, 0x65, 0x6e, 0x76, 0x01, 0x78, 0x00, 0x00,
]);
fs.writeFileSync(path.join(here, "bad-import.wasm"), badImportWasm);

// 6. oversized-mem.wasm (declares 257 pages > 256 pages / 16 MiB cap; LEB128(257) = 0x81, 0x02)
const oversizedMemWasm = new Uint8Array([
  0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
  0x05, 0x06, 0x01, 0x01, 0x81, 0x02, 0x81, 0x02,
]);
fs.writeFileSync(path.join(here, "oversized-mem.wasm"), oversizedMemWasm);

// 7. start-section.wasm (forbidden start section id=8)
const startSectionWasm = new Uint8Array([
  0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
  0x01, 0x04, 0x01, 0x60, 0x00, 0x00,
  0x03, 0x02, 0x01, 0x00,
  0x08, 0x01, 0x00,
  0x0a, 0x04, 0x01, 0x02, 0x00, 0x0b,
]);
fs.writeFileSync(path.join(here, "start-section.wasm"), startSectionWasm);

// --- Write manifest.json (id.cartridge-manifest/v1) ---
const dmgHash = sha256Hex(dmgRom);
const cgbHash = sha256Hex(cgbRom);

const manifest = [
  {
    schema: "id.cartridge-manifest/v1",
    cartridgeId: "gb/homebrew-beacon",
    systemId: "gb",
    profileId: "dmg-homebrew",
    title: "Homebrew Beacon (DMG)",
    creator: "developing.today",
    releaseDate: "2026-12-25",
    spdx: "MIT",
    upstreamUrl: "https://github.com/developing-today/code",
    upstreamRevision: "original",
    sha256: dmgHash,
    sizeBytes: dmgRom.length,
    description: "Original clean-room Game Boy (DMG) SM83 homebrew ROM with MBC1 + 8 KiB battery SRAM, framed tile background, controllable OAM DMA sprite, and joypad A-button SRAM counter.",
    licenseEvidence: "pkgs/id-explorer/platforms/notices/gb.json",
    quirks: { mapper: "mbc1", cgbFlag: "0x00", hasBatterySram: true },
    keyMap: {
      ArrowRight: "Right",
      ArrowLeft: "Left",
      ArrowUp: "Up",
      ArrowDown: "Down",
      z: "A (toggle sprite & increment SRAM)",
      x: "B",
      Shift: "Select",
      Enter: "Start",
    },
    deepLink: `/try/system/gb/cart/homebrew-beacon/?sha256=${dmgHash.slice(0, 12)}`,
  },
  {
    schema: "id.cartridge-manifest/v1",
    cartridgeId: "gbc/homebrew-prism",
    systemId: "gbc",
    profileId: "cgb-homebrew",
    title: "Homebrew Prism (CGB)",
    creator: "developing.today",
    releaseDate: "2026-12-25",
    spdx: "MIT",
    upstreamUrl: "https://github.com/developing-today/code",
    upstreamRevision: "original",
    sha256: cgbHash,
    sizeBytes: cgbRom.length,
    description: "Original clean-room Game Boy Color (CGB-only) SM83 homebrew ROM with MBC5 + 32 KiB battery SRAM, RGB555 multi-palette quadrants, VRAM bank 1 tile attributes, controllable OAM DMA sprite, and palette-switching A-button SRAM counter.",
    licenseEvidence: "pkgs/id-explorer/platforms/notices/gb.json",
    quirks: { mapper: "mbc5", cgbFlag: "0xC0", hasBatterySram: true },
    keyMap: {
      ArrowRight: "Right",
      ArrowLeft: "Left",
      ArrowUp: "Up",
      ArrowDown: "Down",
      z: "A (cycle RGB palette & increment SRAM)",
      x: "B",
      Shift: "Select",
      Enter: "Start",
    },
    deepLink: `/try/system/gbc/cart/homebrew-prism/?sha256=${cgbHash.slice(0, 12)}`,
  },
];

fs.writeFileSync(path.join(here, "manifest.json"), JSON.stringify(manifest, null, 2) + "\n");
console.log("Generated GB/GBC fixtures:", {
  homebrewGb: dmgRom.length,
  homebrewGbc: cgbRom.length,
  dmgHash: dmgHash.slice(0, 12),
  cgbHash: cgbHash.slice(0, 12),
});
