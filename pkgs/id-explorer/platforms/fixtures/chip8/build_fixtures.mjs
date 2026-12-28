#!/usr/bin/env node
// Clean-room CHIP-8 / Super-CHIP / XO-CHIP deterministic fixture & negative WASM builder.
// Argument contract (#3352): takes NO arguments; any argument exits 2.
// Generates deterministic homebrew ROMs (`beacon.ch8`, `beacon-schip.sc8`, `beacon-xochip.xo8`)
// and negative WASM fixtures (`bad-import.wasm`, `oversized-mem.wasm`, `start-section.wasm`).

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { sha256Hex } from "../../sha256.mjs";

if (process.argv.length > 2) {
  process.stderr.write("usage: node build_fixtures.mjs  (takes no arguments)\n");
  process.exit(2);
}

const HERE = path.dirname(fileURLToPath(import.meta.url));
const ROM_BASE = 0x200;

class Chip8Asm {
  constructor() {
    this.bytes = [];
    this.labels = new Map();
    this.fixups = [];
  }
  pc() {
    return ROM_BASE + this.bytes.length;
  }
  label(name) {
    this.labels.set(name, this.pc());
  }
  op(word) {
    this.bytes.push((word >> 8) & 0xff, word & 0xff);
  }
  opRef(prefixNibble, target) {
    const idx = this.bytes.length;
    this.bytes.push((prefixNibble << 4) & 0xf0, 0x00);
    this.fixups.push({ kind: "nnn", idx, prefixNibble, target });
  }
  f000Ref(target) {
    this.op(0xf000);
    const idx = this.bytes.length;
    this.bytes.push(0x00, 0x00);
    this.fixups.push({ kind: "u16", idx, target });
  }
  data(...vals) {
    for (const v of vals) this.bytes.push(v & 0xff);
  }
  finalize() {
    for (const f of this.fixups) {
      const addr = this.labels.get(f.target);
      if (addr === undefined) {
        throw new Error(`Undefined label: ${f.target}`);
      }
      if (f.kind === "nnn") {
        this.bytes[f.idx] = ((f.prefixNibble << 4) | ((addr >> 8) & 0x0f)) & 0xff;
        this.bytes[f.idx + 1] = addr & 0xff;
      } else if (f.kind === "u16") {
        this.bytes[f.idx] = (addr >> 8) & 0xff;
        this.bytes[f.idx + 1] = addr & 0xff;
      }
    }
    return new Uint8Array(this.bytes);
  }
}

// 1. beacon.ch8 (Base CHIP-8 64x32):
//    - Initializes V0=12, V1=8, V2=5 (key 5), V3=20 (timer), sets DT=20, ST=10
//    - Draws 8x4 beacon sprite at (V0, V1)
//    - Loop: checks if key V2 (key 5) is pressed; if pressed, increments V0 by 2 and redraws sprite
//    - Increments V4 counter each iteration so cycles/registers evolve deterministically
function buildBeaconChip8() {
  const a = new Chip8Asm();
  a.op(0x00e0); // CLS
  a.op(0x600c); // V0 = 12 (x)
  a.op(0x6108); // V1 = 8  (y)
  a.op(0x6205); // V2 = 5  (key 5)
  a.op(0x6314); // V3 = 20
  a.op(0xf315); // DT = V3
  a.op(0x630a); // V3 = 10
  a.op(0xf318); // ST = V3
  a.opRef(0xa, "sprite"); // I = sprite
  a.op(0xd014); // DRW V0, V1, 4

  a.label("loop");
  a.op(0x7401); // V4 += 1
  a.op(0xe2a1); // SKNP V2 (skip next if key 5 NOT pressed)
  a.opRef(0x2, "on_key"); // CALL on_key
  a.opRef(0x1, "loop"); // JP loop

  a.label("on_key");
  a.op(0x7002); // V0 += 2
  a.op(0x7501); // V5 += 1 (input response counter)
  a.opRef(0xa, "sprite"); // I = sprite
  a.op(0xd014); // DRW V0, V1, 4
  a.op(0x00ee); // RET

  a.label("sprite");
  a.data(0xff, 0x81, 0x81, 0xff);
  return a.finalize();
}

// 2. beacon-schip.sc8 (Super-CHIP 128x64 hi-res):
//    - 00FF enable hi-res (128x64)
//    - Store V0..V2 in RPL via FX75, clobber V0..V2, reload via FX85
//    - Draw 8x10 big hex digit 'A' via FX30 + D01A
//    - Draw 16x16 sprite via DXY0
//    - Scroll right 4 px (00FB) and down 2 px (00C2)
//    - Loop incrementing V4
function buildBeaconSchip() {
  const a = new Chip8Asm();
  a.op(0x00ff); // Hi-res 128x64
  a.op(0x6010); // V0 = 16
  a.op(0x610c); // V1 = 12
  a.op(0x620a); // V2 = 0x0A
  a.op(0xf275); // Store V0..V2 to RPL[0..2]
  a.op(0x6000); // Clobber V0
  a.op(0x6100); // Clobber V1
  a.op(0x6200); // Clobber V2
  a.op(0xf285); // Restore V0..V2 from RPL[0..2]
  a.op(0xf230); // I = bigfont('A')
  a.op(0xd01a); // DRW V0, V1, 10 (8x10 big font)
  a.op(0x6030); // V0 = 48
  a.op(0x6110); // V1 = 16
  a.opRef(0xa, "sprite16"); // I = sprite16
  a.op(0xd010); // DXY0: draw 16x16 sprite
  a.op(0x00fb); // Scroll right 4
  a.op(0x00c2); // Scroll down 2

  a.label("loop");
  a.op(0x7401); // V4 += 1
  a.opRef(0x1, "loop");

  a.label("sprite16");
  // 16x16 hollow diamond (32 bytes)
  a.data(
    0x01, 0x80, 0x03, 0xc0, 0x06, 0x60, 0x0c, 0x30,
    0x18, 0x18, 0x30, 0x0c, 0x60, 0x06, 0xc0, 0x03,
    0xc0, 0x03, 0x60, 0x06, 0x30, 0x0c, 0x18, 0x18,
    0x0c, 0x30, 0x06, 0x60, 0x03, 0xc0, 0x01, 0x80
  );
  return a.finalize();
}

// 3. beacon-xochip.xo8 (XO-CHIP 128x64 2-plane 4-color):
//    - 00FF enable hi-res
//    - Tests F000 NNNN 4-byte skip: 3000 (V0==0 true) skips F000 DEAD cleanly!
//    - Uses F000 NNNN to load 16-bit I for audio pattern (F002) and sets pitch (FX3A)
//    - Tests 5XY2 / 5XY3 register range save/load
//    - Draws plane 1 (color 1), plane 2 (color 2), and overlapping plane 3 (color 3) so all 4 palette colors appear!
//    - Loops incrementing V4
function buildBeaconXochip() {
  const a = new Chip8Asm();
  a.op(0x00ff); // Hi-res 128x64
  a.op(0x6000); // V0 = 0
  a.op(0x3000); // SE V0, 0 -> MUST skip the 4-byte F000 DEAD instruction!
  a.op(0xf000);
  a.op(0xdead); // Should be skipped (I stays 0, not 0xDEAD)
  a.op(0x66aa); // V6 = 0xAA (proves we landed right after F000 DEAD)

  // Load 16-byte audio pattern via F000 NNNN + F002 and set pitch via FX3A
  a.f000Ref("audio_pat");
  a.op(0xf002); // Load audio pattern
  a.op(0x6780); // V7 = 128
  a.op(0xf73a); // Pitch = 128

  // Test 5XY2 / 5XY3 (save V6..V7 to scratch, clobber, reload)
  a.f000Ref("scratch");
  a.op(0x5672); // Save V6..V7 to mem[I..]
  a.op(0x6600); // Clobber V6
  a.op(0x6700); // Clobber V7
  a.op(0x5673); // Load V6..V7 from mem[I..]

  // Draw plane 1 (color 1 = green) at (8, 8)
  a.op(0xf101); // planes = 1
  a.op(0x6008); // V0 = 8
  a.op(0x6108); // V1 = 8
  a.f000Ref("box8");
  a.op(0xd018); // DRW V0, V1, 8 -> plane 1 only

  // Draw plane 2 (color 2 = yellow) at (12, 8) -> overlaps (12..15, 8..15) creating color 3 = white!
  a.op(0xf201); // planes = 2
  a.op(0x600c); // V0 = 12
  a.f000Ref("box8");
  a.op(0xd018); // DRW V0, V1, 8 -> plane 2 only, overlaps plane 1

  // Select both planes (planes = 3)
  a.op(0xf301);

  a.label("loop");
  a.op(0x7401); // V4 += 1
  a.opRef(0x1, "loop");

  a.label("box8");
  a.data(0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff);

  a.label("audio_pat");
  a.data(
    0xaa, 0x55, 0xaa, 0x55, 0xf0, 0x0f, 0xf0, 0x0f,
    0xcc, 0x33, 0xcc, 0x33, 0xff, 0x00, 0xff, 0x00
  );

  a.label("scratch");
  a.data(0x00, 0x00, 0x00, 0x00);
  return a.finalize();
}

const beaconCh8 = buildBeaconChip8();
const beaconSchip = buildBeaconSchip();
const beaconXochip = buildBeaconXochip();

fs.writeFileSync(path.join(HERE, "beacon.ch8"), beaconCh8);
fs.writeFileSync(path.join(HERE, "beacon-schip.sc8"), beaconSchip);
fs.writeFileSync(path.join(HERE, "beacon-xochip.xo8"), beaconXochip);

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

// 2. oversized-mem.wasm: declares min=65, max=65 pages (> 4 MiB = 64 pages)
const oversizedMemWasm = new Uint8Array([
  0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
  0x05, 0x04, 0x01, 0x01, 0x41, 0x41,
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

console.log(
  JSON.stringify(
    {
      beaconCh8: { bytes: beaconCh8.length, sha256: sha256Hex(beaconCh8) },
      beaconSchip: { bytes: beaconSchip.length, sha256: sha256Hex(beaconSchip) },
      beaconXochip: { bytes: beaconXochip.length, sha256: sha256Hex(beaconXochip) },
      badImportWasm: badImportWasm.length,
      oversizedMemWasm: oversizedMemWasm.length,
      startSectionWasm: startSectionWasm.length,
    },
    null,
    2
  )
);
