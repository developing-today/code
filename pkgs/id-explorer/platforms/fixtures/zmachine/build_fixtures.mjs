#!/usr/bin/env node
// Reproducible clean-room Z-machine fixture generator (#31698).
// Produces beacon.z3, beacon.z5, negative fixtures, and manifest.json.
// Zero commercial Infocom story files.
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
const A0 = "abcdefghijklmnopqrstuvwxyz";
const A2 = " \n0123456789.,!?_#'\"/\\-:()";

function encodeZChars(str, { padTo = 0 } = {}) {
  const z = [];
  for (const ch of str) {
    if (ch === " ") {
      z.push(0);
    } else if (ch === "\n") {
      z.push(5, 7);
    } else if (ch >= "a" && ch <= "z") {
      z.push(A0.indexOf(ch) + 6);
    } else if (ch >= "A" && ch <= "Z") {
      z.push(4, A0.indexOf(ch.toLowerCase()) + 6);
    } else {
      const a2 = A2.indexOf(ch);
      if (a2 >= 2) z.push(5, a2 + 6);
      else {
        const c = ch.charCodeAt(0) & 0x3ff;
        z.push(5, 6, (c >> 5) & 0x1f, c & 0x1f);
      }
    }
  }
  if (padTo > 0) {
    z.length = Math.min(z.length, padTo);
    while (z.length < padTo) z.push(5);
  } else {
    while (z.length % 3 !== 0) z.push(5);
    if (z.length === 0) z.push(5, 5, 5);
  }
  const bytes = [];
  for (let i = 0; i < z.length; i += 3) {
    const end = i + 3 >= z.length ? 0x8000 : 0;
    const word = end | ((z[i] & 0x1f) << 10) | ((z[i + 1] & 0x1f) << 5) | (z[i + 2] & 0x1f);
    bytes.push((word >> 8) & 0xff, word & 0xff);
  }
  return bytes;
}

class ZAsm {
  constructor(version) {
    this.version = version;
    this.mem = new Array(64).fill(0);
    this.labels = new Map();
    this.fixups = [];
  }
  get pc() {
    return this.mem.length;
  }
  label(name) {
    this.labels.set(name, this.pc);
  }
  u8(v) {
    this.mem.push(v & 0xff);
  }
  u16(v) {
    this.mem.push((v >> 8) & 0xff, v & 0xff);
  }
  bytes(arr) {
    for (const b of arr) this.u8(b);
  }
  align(mult) {
    while (this.mem.length % mult !== 0) this.u8(0);
  }
  print(str) {
    this.u8(0xb2); // 0OP print
    this.bytes(encodeZChars(str));
  }
  newLine() {
    this.u8(0xbb); // 0OP new_line
  }
  quit() {
    this.u8(0xba); // 0OP quit
  }
  jumpLabel(name) {
    this.u8(0x8c); // 1OP jump large const
    this.fixups.push({ kind: "jump", pos: this.mem.length, name });
    this.u16(0);
  }
  // 2OP je var, largeConst -> branch on true to label
  jeVarConstBranch(varNum, constVal, branchOnTrue, labelName) {
    // VAR form je (0xc1), types: var (10), large (00), omitted (11,11) -> 0x8f
    this.u8(0xc1);
    this.u8(0x8f);
    this.u8(varNum);
    this.u16(constVal);
    this.emitBranch14(branchOnTrue, labelName);
  }
  jeVarConstLabel(varNum, constValLabel, branchOnTrue, labelName) {
    this.u8(0xc1);
    this.u8(0x8f);
    this.u8(varNum);
    this.fixups.push({ kind: "u16", pos: this.mem.length, name: constValLabel });
    this.u16(0);
    this.emitBranch14(branchOnTrue, labelName);
  }
  storeVarSmall(varNum, val) {
    // Long 2OP store: 0x0d (small, small)
    this.u8(0x0d);
    this.u8(varNum);
    this.u8(val);
  }
  loadwLargeSmall(baseAddr, idx, storeVar) {
    // VAR 2OP loadw: 0xcf, types: large(00), small(01), omit(11,11) -> 0x1f
    this.u8(0xcf);
    this.u8(0x1f);
    this.u16(baseAddr);
    this.u8(idx);
    this.u8(storeVar);
  }
  sread(textBuf, parseBuf, storeVar = null) {
    // VAR sread/read: 0xe4, types: large(00), large(00), omit(11,11) -> 0x0f
    this.u8(0xe4);
    this.u8(0x0f);
    this.u16(textBuf);
    this.u16(parseBuf);
    if (this.version >= 5) {
      this.u8(storeVar ?? 0);
    }
  }
  emitBranch14(branchOnTrue, labelName) {
    const flag = branchOnTrue ? 0x8000 : 0x0000;
    this.fixups.push({ kind: "branch14", pos: this.mem.length, name: labelName, flag });
    this.u16(0);
  }
  printObj(objNum) {
    // 1OP small const print_obj: 0x9a
    this.u8(0x9a);
    this.u8(objNum);
  }
  setAttr(objNum, attrNum) {
    // Long 2OP set_attr: 0x0b
    this.u8(0x0b);
    this.u8(objNum);
    this.u8(attrNum);
  }
  testAttr(objNum, attrNum, branchOnTrue, labelName) {
    // Long 2OP test_attr: 0x0a
    this.u8(0x0a);
    this.u8(objNum);
    this.u8(attrNum);
    this.emitBranch14(branchOnTrue, labelName);
  }
  build({ staticMemBase, highMemBase, dictAddr, objTableAddr, globalsAddr, initialPc }) {
    for (const f of this.fixups) {
      const target = this.labels.get(f.name);
      if (target === undefined) throw new Error(`Missing label: ${f.name}`);
      if (f.kind === "u16") {
        this.mem[f.pos] = (target >> 8) & 0xff;
        this.mem[f.pos + 1] = target & 0xff;
      } else if (f.kind === "jump") {
        const offset = target - (f.pos + 2) + 2;
        const u = offset & 0xffff;
        this.mem[f.pos] = (u >> 8) & 0xff;
        this.mem[f.pos + 1] = u & 0xff;
      } else if (f.kind === "branch14") {
        const offset = target - (f.pos + 2) + 2;
        const encoded = f.flag | (offset & 0x3fff);
        this.mem[f.pos] = (encoded >> 8) & 0xff;
        this.mem[f.pos + 1] = encoded & 0xff;
      }
    }
    const mult = this.version === 3 ? 2 : this.version === 5 ? 4 : 8;
    while (this.mem.length % mult !== 0) this.mem.push(0);

    const out = new Uint8Array(this.mem);
    const view = new DataView(out.buffer);
    out[0x00] = this.version;
    view.setUint16(0x04, highMemBase, false);
    view.setUint16(0x06, initialPc, false);
    view.setUint16(0x08, dictAddr, false);
    view.setUint16(0x0a, objTableAddr, false);
    view.setUint16(0x0c, globalsAddr, false);
    view.setUint16(0x0e, staticMemBase, false);
    view.setUint16(0x1a, out.length / mult, false);
    let sum = 0;
    for (let i = 0x40; i < out.length; i++) sum = (sum + out[i]) & 0xffff;
    view.setUint16(0x1c, sum, false);
    return out;
  }
}

function buildBeaconStory(version) {
  const a = new ZAsm(version);

  // Dynamic memory layout:
  // 0x0040..0x021f (480 bytes): globals table
  const globalsAddr = 0x0040;
  while (a.pc < globalsAddr + 480) a.u8(0);

  // Text input buffer (64 bytes) & parse buffer (2 + 4*4 = 18 bytes)
  const textBuf = a.pc;
  a.u8(40); // max chars
  while (a.pc < textBuf + 64) a.u8(0);

  const parseBuf = a.pc;
  a.u8(4); // max tokens
  while (a.pc < parseBuf + 20) a.u8(0);

  // Object table:
  // v3: 31 default words (62 B) + 2 entries * 9 B = 80 B
  // v5: 63 default words (126 B) + 2 entries * 14 B = 154 B
  const objTableAddr = a.pc;
  const defWords = version === 3 ? 31 : 63;
  for (let i = 0; i < defWords; i++) a.u16(0);

  const obj1Addr = a.pc;
  const entryLen = version === 3 ? 9 : 14;
  for (let i = 0; i < 2 * entryLen; i++) a.u8(0);

  // Property tables for object 1 (Beacon Room) and object 2 (Brass Lantern).
  const prop1Addr = a.pc;
  const name1 = encodeZChars("Beacon Room");
  a.u8(name1.length / 2);
  a.bytes(name1);
  a.u8(0); // end of properties

  const prop2Addr = a.pc;
  const name2 = encodeZChars("brass lantern");
  a.u8(name2.length / 2);
  a.bytes(name2);
  a.u8(0);

  // Fill object 1 (parent=0, sibling=0, child=2) and object 2 (parent=1, sibling=0, child=0).
  if (version === 3) {
    a.mem[obj1Addr + 6] = 2; // child
    a.mem[obj1Addr + 7] = (prop1Addr >> 8) & 0xff;
    a.mem[obj1Addr + 8] = prop1Addr & 0xff;
    const obj2Addr = obj1Addr + entryLen;
    a.mem[obj2Addr + 4] = 1; // parent
    a.mem[obj2Addr + 7] = (prop2Addr >> 8) & 0xff;
    a.mem[obj2Addr + 8] = prop2Addr & 0xff;
  } else {
    a.mem[obj1Addr + 10] = 0;
    a.mem[obj1Addr + 11] = 2; // child
    a.mem[obj1Addr + 12] = (prop1Addr >> 8) & 0xff;
    a.mem[obj1Addr + 13] = prop1Addr & 0xff;
    const obj2Addr = obj1Addr + entryLen;
    a.mem[obj2Addr + 6] = 0;
    a.mem[obj2Addr + 7] = 1; // parent
    a.mem[obj2Addr + 12] = (prop2Addr >> 8) & 0xff;
    a.mem[obj2Addr + 13] = prop2Addr & 0xff;
  }

  // Static memory starts at dictionary.
  const staticMemBase = a.pc;
  const dictAddr = a.pc;
  const dictWords = ["go", "look", "quit", "take"]; // sorted alphabetically!
  const wordBytes = version === 3 ? 4 : 6;
  const zChars = version === 3 ? 6 : 9;
  a.u8(0); // 0 word separators
  a.u8(wordBytes);
  a.u16(dictWords.length);
  for (const w of dictWords) {
    a.label(`dict_${w}`);
    a.bytes(encodeZChars(w, { padTo: zChars }));
  }

  // High memory starts at main routine.
  const highMemBase = a.pc;
  const initialPc = a.pc;

  // Global 0x10 = parsed verb dict addr
  // Object 2 attr 0 = whether lantern is carried
  a.print(`Beacon Station (v${version})`);
  a.newLine();
  a.print("You stand in the ");
  a.printObj(1);
  a.print(". A ");
  a.printObj(2);
  a.print(" glows nearby.");
  a.newLine();

  a.label("loop");
  a.print("> ");
  a.sread(textBuf, parseBuf, 0x11);
  // Load word 1 dictionary address from parseBuf + 2 -> global 0x10.
  a.loadwLargeSmall(parseBuf, 1, 0x10);
  a.jeVarConstLabel(0x10, "dict_look", true, "do_look");
  a.jeVarConstLabel(0x10, "dict_take", true, "do_take");
  a.jeVarConstLabel(0x10, "dict_go", true, "do_go");
  a.jeVarConstLabel(0x10, "dict_quit", true, "do_quit");
  a.print("Try: look, take, go, or quit.");
  a.newLine();
  a.jumpLabel("loop");

  a.label("do_look");
  a.printObj(1);
  a.print(": A quiet stone tower overlooking the sea.");
  a.newLine();
  a.testAttr(2, 0, true, "look_carrying");
  a.print("The ");
  a.printObj(2);
  a.print(" rests on the console.");
  a.newLine();
  a.jumpLabel("loop");

  a.label("look_carrying");
  a.print("You are holding the ");
  a.printObj(2);
  a.print(".");
  a.newLine();
  a.jumpLabel("loop");

  a.label("do_take");
  a.testAttr(2, 0, true, "already_taken");
  a.setAttr(2, 0);
  a.print("Taken: ");
  a.printObj(2);
  a.print(".");
  a.newLine();
  a.jumpLabel("loop");

  a.label("already_taken");
  a.print("You already hold the ");
  a.printObj(2);
  a.print(".");
  a.newLine();
  a.jumpLabel("loop");

  a.label("do_go");
  a.testAttr(2, 0, true, "go_lit");
  a.print("It is too dark to leave without the lantern.");
  a.newLine();
  a.jumpLabel("loop");

  a.label("go_lit");
  a.print("You light the beacon and step onto the harbor bridge.");
  a.newLine();
  a.jumpLabel("loop");

  a.label("do_quit");
  a.print("Goodbye.");
  a.newLine();
  a.quit();

  return a.build({ staticMemBase, highMemBase, dictAddr, objTableAddr, globalsAddr, initialPc });
}

function buildInfiniteLoopZ3() {
  const a = new ZAsm(3);
  const staticMemBase = 64;
  const highMemBase = 64;
  const initialPc = 64;
  a.label("spin");
  a.jumpLabel("spin");
  return a.build({ staticMemBase, highMemBase, dictAddr: 0, objTableAddr: 0, globalsAddr: 0, initialPc });
}

const beaconZ3 = buildBeaconStory(3);
const beaconZ5 = buildBeaconStory(5);
const infZ3 = buildInfiniteLoopZ3();

const unsupportedV6 = new Uint8Array(beaconZ5);
unsupportedV6[0] = 6;

const truncatedZ3 = beaconZ3.slice(0, 32);

const badBoundsZ5 = new Uint8Array(beaconZ5);
badBoundsZ5[0x0e] = 0xff; // static memory base far beyond EOF
badBoundsZ5[0x0f] = 0xff;

fs.writeFileSync(path.join(here, "beacon.z3"), beaconZ3);
fs.writeFileSync(path.join(here, "beacon.z5"), beaconZ5);
fs.writeFileSync(path.join(here, "infinite-loop.z3"), infZ3);
fs.writeFileSync(path.join(here, "unsupported-v6.z6"), unsupportedV6);
fs.writeFileSync(path.join(here, "truncated.z3"), truncatedZ3);
fs.writeFileSync(path.join(here, "bad-bounds.z5"), badBoundsZ5);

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

// 2. oversized-mem.wasm: declares min=65, max=65 pages (> 4 MiB = 64 pages)
const oversizedMemWasm = new Uint8Array([
  0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
  0x05, 0x04, 0x01, 0x01, 0x41, 0x41,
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

const z3Hash = sha256Hex(beaconZ3);
const z5Hash = sha256Hex(beaconZ5);

const manifest = [
  {
    schema: "id.cartridge-manifest/v1",
    cartridgeId: "zmachine/beacon-z3",
    systemId: "zmachine",
    profileId: "zmachine-v3-v5-v8",
    title: "Beacon Station (v3)",
    creator: "developing.today",
    releaseDate: "2026-12-25",
    spdx: "MIT",
    upstreamUrl: "https://github.com/developing-today/code",
    upstreamRevision: "original",
    sha256: z3Hash,
    sizeBytes: beaconZ3.length,
    description: "Original clean-room Z-machine v3 interactive fiction fixture with objects, attributes, dictionary tokenization, state branching, and quit.",
    licenseEvidence: "pkgs/id-explorer/platforms/notices/zmachine.json",
    quirks: { version: 3 },
    keyMap: { Enter: "Submit command (look, take, go, quit)" },
    deepLink: `/try/system/zmachine/cart/beacon-z3/?sha256=${z3Hash.slice(0, 12)}`,
  },
  {
    schema: "id.cartridge-manifest/v1",
    cartridgeId: "zmachine/beacon-z5",
    systemId: "zmachine",
    profileId: "zmachine-v3-v5-v8",
    title: "Beacon Station (v5)",
    creator: "developing.today",
    releaseDate: "2026-12-25",
    spdx: "MIT",
    upstreamUrl: "https://github.com/developing-today/code",
    upstreamRevision: "original",
    sha256: z5Hash,
    sizeBytes: beaconZ5.length,
    description: "Original clean-room Z-machine v5 interactive fiction fixture exercising v5 object tables, 9-char dictionary encoding, read store variable, and state branching.",
    licenseEvidence: "pkgs/id-explorer/platforms/notices/zmachine.json",
    quirks: { version: 5 },
    keyMap: { Enter: "Submit command (look, take, go, quit)" },
    deepLink: `/try/system/zmachine/cart/beacon-z5/?sha256=${z5Hash.slice(0, 12)}`,
  },
];

fs.writeFileSync(path.join(here, "manifest.json"), JSON.stringify(manifest, null, 2) + "\n");
console.log("Generated Z-machine fixtures:", {
  beaconZ3: beaconZ3.length,
  beaconZ5: beaconZ5.length,
  infZ3: infZ3.length,
  badImportWasm: badImportWasm.length,
  oversizedMemWasm: oversizedMemWasm.length,
  startSectionWasm: startSectionWasm.length,
});
