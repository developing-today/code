#!/usr/bin/env node
// Reproducible clean-room Uxn fixture generator (#31697).
// Produces beacon.rom, deny-probe.rom, infinite-loop.rom, and manifest.json.
// CLI contract (#3352): accepts zero arguments; any argument exits 2.

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { sha256Hex } from "../../sha256.mjs";

if (process.argv.length > 2) {
  process.stderr.write("usage: node build_fixtures.mjs\n");
  process.exit(2);
}

const here = path.dirname(fileURLToPath(import.meta.url));
const BASE = 0x0100;

class UxnAsm {
  constructor() {
    this.bytes = [];
    this.labels = new Map();
    this.fixups = [];
  }
  get pc() {
    return BASE + this.bytes.length;
  }
  label(name) {
    this.labels.set(name, this.pc);
  }
  u8(v) {
    this.bytes.push(v & 0xff);
  }
  u16(v) {
    this.bytes.push((v >> 8) & 0xff, v & 0xff);
  }
  lit(v) {
    this.u8(0x80);
    this.u8(v);
  }
  lit2(v) {
    this.u8(0xa0);
    this.u16(v);
  }
  lit2Label(name) {
    this.u8(0xa0);
    this.fixups.push({ kind: "abs16", pos: this.bytes.length, name });
    this.u16(0);
  }
  rel16Op(op, name) {
    this.u8(op);
    this.fixups.push({ kind: "rel16", pos: this.bytes.length, name, nextPc: this.pc + 2 });
    this.u16(0);
  }
  op(b) {
    this.u8(b);
  }
  padTo(addr) {
    while (this.pc < addr) this.u8(0);
  }
  data(arr) {
    for (const b of arr) this.u8(b);
  }
  build() {
    for (const f of this.fixups) {
      if (!this.labels.has(f.name)) {
        throw new Error(`Unknown label: ${f.name}`);
      }
      const target = this.labels.get(f.name);
      const val = f.kind === "abs16" ? target : (target - f.nextPc) & 0xffff;
      this.bytes[f.pos] = (val >> 8) & 0xff;
      this.bytes[f.pos + 1] = val & 0xff;
    }
    return new Uint8Array(this.bytes);
  }
}

// Opcode constants.
const BRK = 0x00;
const JCI = 0x20;
const JMI = 0x40;
const JSI = 0x60;
const INC = 0x01;
const POP = 0x02;
const SWP = 0x04;
const DUP = 0x06;
const EQU = 0x08;
const NEQ = 0x09;
const GTH = 0x0a;
const LTH = 0x0b;
const LDZ = 0x10;
const STZ = 0x11;
const DEI = 0x16;
const DEO = 0x17;
const ADD = 0x18;
const SUB = 0x19;
const AND = 0x1c;
const S2 = 0x20;
const SK = 0x80;

function buildBeaconRom() {
  // Zero-page layout:
  // 0x00: x (u16)
  // 0x02: y (u16)
  // 0x04: frameCounter (u8)
  // 0x05: prevButtons (u8)
  //
  // Reset vector @ 0x0100:
  // Palette: c0 = #112, c1 = #fa0, c2 = #3bf, c3 = #fff
  // R nibbles: 1, f, 3, f -> 0x1f3f
  // G nibbles: 1, a, b, f -> 0x1abf
  // B nibbles: 2, 0, f, f -> 0x20ff
  const b = new UxnAsm();
  b.lit2(0x1f3f); b.lit(0x08); b.op(DEO | S2);
  b.lit2(0x1abf); b.lit(0x0a); b.op(DEO | S2);
  b.lit2(0x20ff); b.lit(0x0c); b.op(DEO | S2);

  // Initial position (x=40, y=40).
  b.lit2(40); b.lit(0x00); b.op(STZ | S2);
  b.lit2(40); b.lit(0x02); b.op(STZ | S2);
  b.lit(0); b.lit(0x04); b.op(STZ);
  b.lit(0); b.lit(0x05); b.op(STZ);

  // Set Screen vector (0x20) and Controller vector (0x80).
  b.lit2Label("on_frame"); b.lit(0x20); b.op(DEO | S2);
  b.lit2Label("on_ctrl"); b.lit(0x80); b.op(DEO | S2);
  b.op(BRK);

  // Controller vector: update x/y on button press, emit Audio0 ping on A (0x01).
  b.label("on_ctrl");
  b.lit(0x82); b.op(DEI); // buttons
  b.op(DUP); b.lit(0x40); b.op(AND); // LEFT
  b.rel16Op(JCI, "move_left");
  b.rel16Op(JMI, "check_right");
  b.label("move_left");
  b.lit(0x00); b.op(LDZ | S2); b.lit2(4); b.op(SUB | S2); b.lit(0x00); b.op(STZ | S2);

  b.label("check_right");
  b.op(DUP); b.lit(0x80); b.op(AND); // RIGHT
  b.rel16Op(JCI, "move_right");
  b.rel16Op(JMI, "check_up");
  b.label("move_right");
  b.lit(0x00); b.op(LDZ | S2); b.lit2(4); b.op(ADD | S2); b.lit(0x00); b.op(STZ | S2);

  b.label("check_up");
  b.op(DUP); b.lit(0x10); b.op(AND); // UP
  b.rel16Op(JCI, "move_up");
  b.rel16Op(JMI, "check_down");
  b.label("move_up");
  b.lit(0x02); b.op(LDZ | S2); b.lit2(4); b.op(SUB | S2); b.lit(0x02); b.op(STZ | S2);

  b.label("check_down");
  b.op(DUP); b.lit(0x20); b.op(AND); // DOWN
  b.rel16Op(JCI, "move_down");
  b.rel16Op(JMI, "check_a");
  b.label("move_down");
  b.lit(0x02); b.op(LDZ | S2); b.lit2(4); b.op(ADD | S2); b.lit(0x02); b.op(STZ | S2);

  b.label("check_a");
  b.op(DUP); b.lit(0x01); b.op(AND); // A button -> emit muted Audio0 metadata event
  b.rel16Op(JCI, "emit_audio");
  b.rel16Op(JMI, "ctrl_done");
  b.label("emit_audio");
  b.lit(0x88); b.lit(0x3e); b.op(DEO); // volume
  b.lit2(0x0102); b.lit(0x38); b.op(DEO | S2); // adsr
  b.lit(0x40); b.lit(0x3f); b.op(DEO); // trigger pitch on Audio0

  b.label("ctrl_done");
  b.lit(0x05); b.op(STZ); // save buttons
  b.op(BRK);

  // Screen frame vector:
  // 1. Fill bg layer with color 0 (fill from bottom-right 256,160 with ctrl=0x80)
  // 2. Clear fg layer with color 0 (ctrl=0xc0)
  // 3. Draw 2bpp beacon sprite on fg at (x, y)
  // 4. Draw 1bpp frame counter tick pixel at (frameCounter, 8) color 2
  // 5. Increment frameCounter
  b.label("on_frame");
  b.lit2(256); b.lit(0x28); b.op(DEO | S2);
  b.lit2(160); b.lit(0x2a); b.op(DEO | S2);
  b.lit(0x80); b.lit(0x2e); b.op(DEO); // fill bg color 0
  b.lit(0xc0); b.lit(0x2e); b.op(DEO); // fill fg color 0

  // Draw 8x8 2bpp sprite at (x, y) on fg layer (ctrl = 0x80|0x40|0x01 = 0xc1).
  b.lit(0x00); b.op(LDZ | S2); b.lit(0x28); b.op(DEO | S2);
  b.lit(0x02); b.op(LDZ | S2); b.lit(0x2a); b.op(DEO | S2);
  b.lit2Label("beacon_sprite_2bpp"); b.lit(0x2c); b.op(DEO | S2);
  b.lit(0x00); b.lit(0x26); b.op(DEO); // auto = 0
  b.lit(0xc1); b.lit(0x2f); b.op(DEO); // 2bpp, fg, blend mode 1

  // Draw 1bpp counter marker on bg at (16 + frameCounter, 8), color 2.
  b.lit(0x04); b.op(LDZ); b.lit(0x00); b.op(SWP); // u16(0, frameCounter)
  b.lit2(16); b.op(ADD | S2); b.lit(0x28); b.op(DEO | S2);
  b.lit2(8); b.lit(0x2a); b.op(DEO | S2);
  b.lit(0x02); b.lit(0x2e); b.op(DEO); // pixel bg color 2

  // Increment frameCounter in zero-page 0x04.
  b.lit(0x04); b.op(LDZ); b.op(INC); b.lit(0x04); b.op(STZ);
  b.op(BRK);

  // 8x8 2bpp beacon diamond/beacon sprite (plane 1 = outer ring color 1, plane 2 = core color 2/3).
  b.label("beacon_sprite_2bpp");
  b.data([
    // Plane 1 (low bit)
    0x3c, 0x42, 0x81, 0x99, 0x99, 0x81, 0x42, 0x3c,
    // Plane 2 (high bit)
    0x00, 0x00, 0x18, 0x3c, 0x3c, 0x18, 0x00, 0x00,
  ]);

  return b.build();
}

function buildDenyProbeRom() {
  const b = new UxnAsm();
  // Write non-zero bytes to denied ports and read them back into zero-page RAM.
  const deniedPorts = [
    0x02, // system.expansion
    0x18, // console/write
    0x70, // reserved
    0xa8, // file0
    0xb8, // file1
    0xc0, // datetime
    0xd0, // reserved/net
    0xf0, // reserved
  ];
  deniedPorts.forEach((port, idx) => {
    b.lit(0x55); b.lit(port); b.op(DEO);
    b.lit(port); b.op(DEI); b.lit(idx); b.op(STZ);
  });
  // Trigger System/state = 1 to exit cleanly after probing.
  b.lit(0x01); b.lit(0x0f); b.op(DEO);
  b.op(BRK);
  return b.build();
}

function buildInfiniteLoopRom() {
  const b = new UxnAsm();
  b.label("loop");
  b.rel16Op(JMI, "loop");
  return b.build();
}

const beacon = buildBeaconRom();
const denyProbe = buildDenyProbeRom();
const infLoop = buildInfiniteLoopRom();

fs.writeFileSync(path.join(here, "beacon.rom"), beacon);
fs.writeFileSync(path.join(here, "deny-probe.rom"), denyProbe);
fs.writeFileSync(path.join(here, "infinite-loop.rom"), infLoop);

const beaconHash = sha256Hex(beacon);
const denyHash = sha256Hex(denyProbe);
const infHash = sha256Hex(infLoop);

const manifest = [
  {
    schema: "id.cartridge-manifest/v1",
    cartridgeId: "uxn/beacon",
    systemId: "uxn",
    profileId: "uxn-varvara-v1",
    title: "Beacon",
    creator: "developing.today",
    releaseDate: "2026-12-25",
    spdx: "MIT",
    upstreamUrl: "https://github.com/developing-today/code",
    upstreamRevision: "original",
    sha256: beaconHash,
    sizeBytes: beacon.length,
    description: "Original clean-room Uxn/Varvara interactive fixture exercising palette, 2bpp sprite, pixel fill, Controller vector, Audio0 muted event metadata, and frame counter.",
    licenseEvidence: "pkgs/id-explorer/platforms/notices/uxn.json",
    quirks: {},
    keyMap: {
      ArrowLeft: "Move beacon left",
      ArrowRight: "Move beacon right",
      ArrowUp: "Move beacon up",
      ArrowDown: "Move beacon down",
      z: "Button A (muted audio ping)",
    },
    deepLink: `/try/system/uxn/cart/beacon/?sha256=${beaconHash.slice(0, 12)}`,
  },
  {
    schema: "id.cartridge-manifest/v1",
    cartridgeId: "uxn/deny-probe",
    systemId: "uxn",
    profileId: "uxn-varvara-v1",
    title: "Device Deny Probe",
    creator: "developing.today",
    releaseDate: "2026-12-25",
    spdx: "MIT",
    upstreamUrl: "https://github.com/developing-today/code",
    upstreamRevision: "original",
    sha256: denyHash,
    sizeBytes: denyProbe.length,
    description: "Negative security fixture probing System/expansion, Console, File0/1, Datetime, and reserved device ports to confirm default-deny behavior.",
    licenseEvidence: "pkgs/id-explorer/platforms/notices/uxn.json",
    quirks: { negativeFixture: true },
    keyMap: {},
    deepLink: `/try/system/uxn/cart/deny-probe/?sha256=${denyHash.slice(0, 12)}`,
  },
  {
    schema: "id.cartridge-manifest/v1",
    cartridgeId: "uxn/infinite-loop",
    systemId: "uxn",
    profileId: "uxn-varvara-v1",
    title: "Infinite Loop Guard",
    creator: "developing.today",
    releaseDate: "2026-12-25",
    spdx: "MIT",
    upstreamUrl: "https://github.com/developing-today/code",
    upstreamRevision: "original",
    sha256: infHash,
    sizeBytes: infLoop.length,
    description: "Negative fuel-budget fixture executing a self-jump loop to verify deterministic fuel_exhausted cutoff.",
    licenseEvidence: "pkgs/id-explorer/platforms/notices/uxn.json",
    quirks: { negativeFixture: true },
    keyMap: {},
    deepLink: `/try/system/uxn/cart/infinite-loop/?sha256=${infHash.slice(0, 12)}`,
  },
];

fs.writeFileSync(path.join(here, "manifest.json"), JSON.stringify(manifest, null, 2) + "\n");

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
fs.writeFileSync(path.join(here, "bad-import.wasm"), badImportWasm);

// 2. oversized-mem.wasm: declares min=257, max=257 pages (> 4 MiB = 64 pages)
const oversizedMemWasm = new Uint8Array([
  0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
  0x05, 0x06, 0x01, 0x01, 0x81, 0x02, 0x81, 0x02,
]);
fs.writeFileSync(path.join(here, "oversized-mem.wasm"), oversizedMemWasm);

// 3. start-section.wasm: contains forbidden start section (id 8)
const startSectionWasm = new Uint8Array([
  0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
  0x01, 0x04, 0x01, 0x60, 0x00, 0x00,
  0x03, 0x02, 0x01, 0x00,
  0x08, 0x01, 0x00,
  0x0a, 0x04, 0x01, 0x02, 0x00, 0x0b,
]);
fs.writeFileSync(path.join(here, "start-section.wasm"), startSectionWasm);

console.log("Generated Uxn fixtures:", {
  beacon: beacon.length,
  denyProbe: denyProbe.length,
  infiniteLoop: infLoop.length,
  badImportWasm: badImportWasm.length,
  oversizedMemWasm: oversizedMemWasm.length,
  startSectionWasm: startSectionWasm.length,
});
