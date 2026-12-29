#!/usr/bin/env node
// Reproducible clean-room Glulx fixture generator (#31698).
// Produces beacon.ulx, beacon.gblorb, negative fixtures, and manifest.json.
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

class GlulxAsm {
  constructor() {
    this.bytes = new Array(256).fill(0); // 256-byte aligned ROM header area
    this.labels = new Map();
    this.fixups = [];
  }
  get pc() {
    return this.bytes.length;
  }
  align(n) {
    while (this.bytes.length % n !== 0) this.bytes.push(0);
  }
  label(name) {
    this.labels.set(name, this.pc);
  }
  u8(v) {
    this.bytes.push(v & 0xff);
  }
  u32(v) {
    this.bytes.push((v >>> 24) & 0xff, (v >>> 16) & 0xff, (v >>> 8) & 0xff, v & 0xff);
  }
  packModes(modes) {
    for (let i = 0; i < modes.length; i += 2) {
      const lo = modes[i] & 0x0f;
      const hi = i + 1 < modes.length ? modes[i + 1] & 0x0f : 0;
      this.u8(lo | (hi << 4));
    }
  }
  op(code) {
    if (code < 0x80) {
      this.u8(code);
    } else if (code < 0x4000) {
      this.u8(0x80 | ((code >>> 8) & 0x3f));
      this.u8(code & 0xff);
    } else {
      this.u8(0xc0 | ((code >>> 24) & 0x3f));
      this.u8((code >>> 16) & 0xff);
      this.u8((code >>> 8) & 0xff);
      this.u8(code & 0xff);
    }
  }
  e0(name, str) {
    this.label(name);
    this.u8(0xe0);
    for (let i = 0; i < str.length; i++) this.u8(str.charCodeAt(i) & 0xff);
    this.u8(0);
  }
  e2(name, str) {
    this.label(name);
    this.u8(0xe2);
    this.u8(0); this.u8(0); this.u8(0);
    for (const ch of str) this.u32(ch.codePointAt(0));
    this.u32(0);
  }
  ref32(name) {
    this.fixups.push({ kind: "abs32", pos: this.bytes.length, name });
    this.u32(0);
  }
  branch32(name) {
    this.fixups.push({ kind: "branch32", pos: this.bytes.length, name });
    this.u32(0);
  }
  // Helper: push immediate 32-bit value onto stack (copy imm32, stack).
  pushImm(val) {
    this.op(0x40);
    this.packModes([3, 8]);
    this.u32(val >>> 0);
  }
  pushLabel(name) {
    this.op(0x40);
    this.packModes([3, 8]);
    this.ref32(name);
  }
  glk(selector, argc, storeLocal = null) {
    this.op(0x130);
    if (storeLocal === null) {
      this.packModes([3, 1, 0]);
    } else {
      this.packModes([3, 1, 9]);
    }
    this.u32(selector);
    this.u8(argc);
    if (storeLocal !== null) this.u8(storeLocal);
  }
  streamStr(labelName) {
    this.op(0x72);
    this.packModes([3]);
    this.ref32(labelName);
  }
  jump(labelName) {
    this.op(0x20);
    this.packModes([3]);
    this.branch32(labelName);
  }
  jeqImmBranch(localOff, imm8, labelName) {
    this.op(0x24);
    this.packModes([9, 1, 3]);
    this.u8(localOff);
    this.u8(imm8);
    this.branch32(labelName);
  }
  jzLocalBranch(localOff, labelName) {
    this.op(0x22);
    this.packModes([9, 3]);
    this.u8(localOff);
    this.branch32(labelName);
  }
  aloadb(addr, idx, localOff) {
    this.op(0x4a);
    this.packModes([3, 1, 9]);
    this.u32(addr);
    this.u8(idx);
    this.u8(localOff);
  }
  setLocalImm(localOff, imm) {
    this.op(0x40);
    this.packModes([1, 9]);
    this.u8(imm);
    this.u8(localOff);
  }
  build({ ramStart, startFunc, stackSize = 4096 }) {
    this.align(256);
    const extStart = this.bytes.length;
    const endMem = extStart;
    for (const f of this.fixups) {
      const target = this.labels.get(f.name);
      if (target === undefined) throw new Error(`Unknown label: ${f.name}`);
      const val = f.kind === "abs32" ? target >>> 0 : (target - (f.pos + 4) + 2) >>> 0;
      this.bytes[f.pos] = (val >>> 24) & 0xff;
      this.bytes[f.pos + 1] = (val >>> 16) & 0xff;
      this.bytes[f.pos + 2] = (val >>> 8) & 0xff;
      this.bytes[f.pos + 3] = val & 0xff;
    }
    const out = new Uint8Array(this.bytes);
    const view = new DataView(out.buffer);
    out[0] = 0x47; out[1] = 0x6c; out[2] = 0x75; out[3] = 0x6c; // "Glul"
    view.setUint32(4, 0x00030103, false); // version 3.1.3
    view.setUint32(8, ramStart, false);
    view.setUint32(12, extStart, false);
    view.setUint32(16, endMem, false);
    view.setUint32(20, stackSize, false);
    view.setUint32(24, startFunc, false);
    return out;
  }
}

function buildBeaconUlx() {
  const a = new GlulxAsm();
  // ROM starts at 256 (0x100).
  const startFunc = a.pc;

  // Stack-local function (0xc1) with 3 u32 locals:
  // offset 0: winId
  // offset 4: firstChar
  // offset 8: hasLantern
  a.u8(0xc1);
  a.u8(4); a.u8(3);
  a.u8(0); a.u8(0);

  // RAM layout (allocated at ramStart calculated below; we reserve 0x800..0x900).
  const RAM_START = 0x0400;
  const EVENT_BUF = RAM_START + 0x00;
  const LINE_BUF = RAM_START + 0x20;

  // glk_window_open(0, 0, 0, 3, 0) -> winId (args pushed in reverse for stack order)
  a.pushImm(0); a.pushImm(3); a.pushImm(0); a.pushImm(0); a.pushImm(0);
  a.glk(0x0023, 5, 0);

  // glk_set_window(winId)
  a.op(0x40); a.packModes([9, 8]); a.u8(0);
  a.glk(0x002f, 1, null);

  // Print intro using both E0 and E2 strings.
  a.streamStr("str_banner");
  a.streamStr("str_unicode");

  // Command loop:
  a.label("loop");
  a.streamStr("str_prompt");

  // glk_request_line_event(winId, LINE_BUF, 64, 0)
  a.pushImm(0); a.pushImm(64); a.pushImm(LINE_BUF);
  a.op(0x40); a.packModes([9, 8]); a.u8(0);
  a.glk(0x00d0, 4, null);

  // glk_select(EVENT_BUF)
  a.pushImm(EVENT_BUF);
  a.glk(0x00c0, 1, null);

  // Load first byte of LINE_BUF into local 4.
  a.aloadb(LINE_BUF, 0, 4);
  a.jeqImmBranch(4, "l".charCodeAt(0), "cmd_look");
  a.jeqImmBranch(4, "t".charCodeAt(0), "cmd_take");
  a.jeqImmBranch(4, "g".charCodeAt(0), "cmd_go");
  a.jeqImmBranch(4, "p".charCodeAt(0), "cmd_probe");
  a.jeqImmBranch(4, "q".charCodeAt(0), "cmd_quit");
  a.streamStr("str_help");
  a.jump("loop");

  a.label("cmd_look");
  a.streamStr("str_look");
  a.jzLocalBranch(8, "look_desk");
  a.streamStr("str_holding");
  a.jump("loop");
  a.label("look_desk");
  a.streamStr("str_on_desk");
  a.jump("loop");

  a.label("cmd_take");
  a.setLocalImm(8, 1);
  a.streamStr("str_taken");
  a.jump("loop");

  a.label("cmd_go");
  a.jzLocalBranch(8, "go_dark");
  a.streamStr("str_go_win");
  a.jump("loop");
  a.label("go_dark");
  a.streamStr("str_go_dark");
  a.jump("loop");

  a.label("cmd_probe");
  // Probe default-denied file selector (0x0060) and sound selector (0x00f0).
  a.glk(0x0060, 0, null);
  a.glk(0x00f0, 0, null);
  a.streamStr("str_probed");
  a.jump("loop");

  a.label("cmd_quit");
  a.streamStr("str_bye");
  a.glk(0x0001, 0, null);

  // String table (still in ROM < RAM_START).
  a.e0("str_banner", "Glulx Beacon Observatory\n");
  a.e2("str_unicode", "Signal ready.\n");
  a.e0("str_prompt", "> ");
  a.e0("str_help", "Commands: look, take, go, probe, quit.\n");
  a.e0("str_look", "A brass dome overlooking the tide.\n");
  a.e0("str_on_desk", "A lantern sits on the chart desk.\n");
  a.e0("str_holding", "You carry the lit lantern.\n");
  a.e0("str_taken", "Taken: lantern.\n");
  a.e0("str_go_dark", "Too dark to descend without the lantern.\n");
  a.e0("str_go_win", "You sweep the beacon across the bay.\n");
  a.e0("str_probed", "Restricted Glk selectors denied.\n");
  a.e0("str_bye", "Goodbye.\n");

  if (a.pc > RAM_START) {
    throw new Error(`ROM exceeded RAM_START (${a.pc} > ${RAM_START})`);
  }
  a.align(RAM_START);
  // Reserve 256 bytes of writable RAM.
  for (let i = 0; i < 256; i++) a.u8(0);

  return a.build({ ramStart: RAM_START, startFunc, stackSize: 4096 });
}

function wrapInBlorb(ulxBytes) {
  const pad = ulxBytes.length & 1;
  const formBodySize = 4 + 8 + ulxBytes.length + pad;
  const out = new Uint8Array(8 + formBodySize);
  const view = new DataView(out.buffer);
  out.set([0x46, 0x4f, 0x52, 0x4d], 0); // "FORM"
  view.setUint32(4, formBodySize, false);
  out.set([0x49, 0x46, 0x52, 0x53], 8); // "IFRS"
  out.set([0x47, 0x4c, 0x55, 0x4c], 12); // "GLUL"
  view.setUint32(16, ulxBytes.length, false);
  out.set(ulxBytes, 20);
  return out;
}

function buildBadBlorb() {
  const out = new Uint8Array(20);
  const view = new DataView(out.buffer);
  out.set([0x46, 0x4f, 0x52, 0x4d], 0);
  view.setUint32(4, 12, false);
  out.set([0x49, 0x46, 0x52, 0x53], 8);
  out.set([0x4e, 0x4f, 0x50, 0x45], 12); // "NOPE" chunk
  view.setUint32(16, 0, false);
  return out;
}

function buildInfiniteLoopUlx() {
  const a = new GlulxAsm();
  const startFunc = a.pc;
  a.u8(0xc1); a.u8(0); a.u8(0);
  a.label("spin");
  a.jump("spin");
  a.align(0x0400);
  for (let i = 0; i < 256; i++) a.u8(0);
  return a.build({ ramStart: 0x0400, startFunc, stackSize: 4096 });
}

const beaconUlx = buildBeaconUlx();
const beaconBlorb = wrapInBlorb(beaconUlx);
const badBlorb = buildBadBlorb();
const infUlx = buildInfiniteLoopUlx();

const badMagic = new Uint8Array(beaconUlx);
badMagic[0] = 0x58; // "Xlul"

const badVersion = new Uint8Array(beaconUlx);
badVersion[4] = 0x00; badVersion[5] = 0x04; // major v4 unsupported

const truncated = beaconUlx.slice(0, 16);

fs.writeFileSync(path.join(here, "beacon.ulx"), beaconUlx);
fs.writeFileSync(path.join(here, "beacon.gblorb"), beaconBlorb);
fs.writeFileSync(path.join(here, "bad-blorb.gblorb"), badBlorb);
fs.writeFileSync(path.join(here, "infinite-loop.ulx"), infUlx);
fs.writeFileSync(path.join(here, "bad-magic.ulx"), badMagic);
fs.writeFileSync(path.join(here, "bad-version.ulx"), badVersion);
fs.writeFileSync(path.join(here, "truncated.ulx"), truncated);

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

// 2. oversized-mem.wasm: declares min=385, max=385 pages (> 24 MiB = 384 pages)
const oversizedMemWasm = new Uint8Array([
  0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
  0x05, 0x06, 0x01, 0x01, 0x81, 0x03, 0x81, 0x03,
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

const ulxHash = sha256Hex(beaconUlx);
const blorbHash = sha256Hex(beaconBlorb);

const manifest = [
  {
    schema: "id.cartridge-manifest/v1",
    cartridgeId: "glulx/beacon-ulx",
    systemId: "glulx",
    profileId: "glulx-v3",
    title: "Beacon Observatory (.ulx)",
    creator: "developing.today",
    releaseDate: "2026-12-25",
    spdx: "MIT",
    upstreamUrl: "https://github.com/developing-today/code",
    upstreamRevision: "original",
    sha256: ulxHash,
    sizeBytes: beaconUlx.length,
    description: "Original clean-room Glulx v3 interactive story exercising Glk window, line input, E0/E2 strings, state branching, default-deny Glk selector probing, and glk_exit.",
    licenseEvidence: "pkgs/id-explorer/platforms/notices/glulx.json",
    quirks: { container: "ulx" },
    keyMap: { Enter: "Submit command (look, take, go, probe, quit)" },
    deepLink: `/try/system/glulx/cart/beacon-ulx/?sha256=${ulxHash.slice(0, 12)}`,
  },
  {
    schema: "id.cartridge-manifest/v1",
    cartridgeId: "glulx/beacon-gblorb",
    systemId: "glulx",
    profileId: "glulx-v3",
    title: "Beacon Observatory (.gblorb)",
    creator: "developing.today",
    releaseDate: "2026-12-25",
    spdx: "MIT",
    upstreamUrl: "https://github.com/developing-today/code",
    upstreamRevision: "original",
    sha256: blorbHash,
    sizeBytes: beaconBlorb.length,
    description: "Beacon Observatory wrapped in a strictly bounded Blorb FORM...IFRS container with GLUL chunk.",
    licenseEvidence: "pkgs/id-explorer/platforms/notices/glulx.json",
    quirks: { container: "gblorb" },
    keyMap: { Enter: "Submit command (look, take, go, probe, quit)" },
    deepLink: `/try/system/glulx/cart/beacon-gblorb/?sha256=${blorbHash.slice(0, 12)}`,
  },
];

fs.writeFileSync(path.join(here, "manifest.json"), JSON.stringify(manifest, null, 2) + "\n");
console.log("Generated Glulx fixtures:", {
  beaconUlx: beaconUlx.length,
  beaconBlorb: beaconBlorb.length,
  infUlx: infUlx.length,
  badImportWasm: badImportWasm.length,
  oversizedMemWasm: oversizedMemWasm.length,
  startSectionWasm: startSectionWasm.length,
});
