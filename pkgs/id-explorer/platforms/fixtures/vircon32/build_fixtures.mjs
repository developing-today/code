#!/usr/bin/env node
// Reproducible clean-room Vircon32 fixture generator (#31703).
// Assembles beacon.asm -> beacon.v32 and writes negative validation/fault fixtures
// plus manifest.json.
// CLI contract (#3352): accepts zero arguments; any argument exits 2.

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { sha256Hex } from "../../sha256.mjs";
import {
  V32_HEADER_SIZE,
  V32_MAGIC,
  V32_OP,
  V32_SUPPORTED_VERSION,
  encodeV32Instruction,
} from "../../adapters/vircon32.mjs";

if (process.argv.length > 2) {
  process.stderr.write("usage: node build_fixtures.mjs\n");
  process.exit(2);
}

const here = path.dirname(fileURLToPath(import.meta.url));

function parseReg(tok) {
  const m = /^R([0-9]|1[0-5])$/i.exec(tok);
  return m ? Number(m[1]) : null;
}

function parseIntLit(tok) {
  if (/^-?0x[0-9a-f]+$/i.test(tok)) return Number.parseInt(tok, 16) >>> 0;
  if (/^-?\d+$/.test(tok)) return Number.parseInt(tok, 10) >>> 0;
  return null;
}

function assembleV32(source) {
  const rawLines = source.split(/\r?\n/);
  const instructions = [];
  const labels = new Map();

  for (const rawLine of rawLines) {
    const line = rawLine.replace(/;.*$/, "").trim();
    if (!line) continue;
    if (line.endsWith(":")) {
      const name = line.slice(0, -1).trim();
      if (!name || labels.has(name)) {
        throw new Error(`Invalid or duplicate label: ${name}`);
      }
      labels.set(name, instructions.length * 2);
      continue;
    }
    const tokens = line.split(/\s+/);
    const mnemonic = tokens[0].toUpperCase();
    const op = V32_OP[mnemonic];
    if (op === undefined) {
      throw new Error(`Unknown mnemonic: ${mnemonic} in '${line}'`);
    }
    instructions.push({ mnemonic, op, args: tokens.slice(1), line });
  }

  const words = [];
  for (const ins of instructions) {
    const { mnemonic, op, args, line } = ins;
    const resolveImm = (tok) => {
      const lit = parseIntLit(tok);
      if (lit !== null) return lit;
      if (labels.has(tok)) return labels.get(tok);
      throw new Error(`Unknown operand '${tok}' in '${line}'`);
    };

    let pair;
    if (mnemonic === "HLT" || mnemonic === "WAIT" || mnemonic === "NOP" || mnemonic === "RET") {
      pair = encodeV32Instruction(op, 0, 0, false, 0, 0);
    } else if (mnemonic === "JMP" || mnemonic === "CALL" || mnemonic === "PUSH") {
      const r = parseReg(args[0]);
      if (r !== null) pair = encodeV32Instruction(op, 0, r, false, 0, 0);
      else pair = encodeV32Instruction(op, 0, 0, true, resolveImm(args[0]), 0);
    } else if (mnemonic === "POP") {
      const dst = parseReg(args[0]);
      if (dst === null) throw new Error(`Expected register in '${line}'`);
      pair = encodeV32Instruction(op, dst, 0, false, 0, 0);
    } else if (mnemonic === "OUT") {
      const port = resolveImm(args[0]);
      const r = parseReg(args[1]);
      if (r !== null) pair = encodeV32Instruction(op, 0, r, false, 0, port);
      else pair = encodeV32Instruction(op, 0, 0, true, resolveImm(args[1]), port);
    } else if (mnemonic === "IN") {
      const dst = parseReg(args[0]);
      if (dst === null) throw new Error(`Expected destination register in '${line}'`);
      const r = parseReg(args[1]);
      if (r !== null) pair = encodeV32Instruction(op, dst, r, false, 0, 0);
      else pair = encodeV32Instruction(op, dst, 0, true, resolveImm(args[1]), 0);
    } else {
      const dst = parseReg(args[0]);
      if (dst === null) throw new Error(`Expected destination register in '${line}'`);
      const r = parseReg(args[1]);
      if (r !== null) pair = encodeV32Instruction(op, dst, r, false, 0, 0);
      else pair = encodeV32Instruction(op, dst, 0, true, resolveImm(args[1]), 0);
    }
    words.push(pair[0], pair[1]);
  }
  return new Uint32Array(words);
}

function buildV32Cart({ title, programWords, textures = [], numSounds = 0, version = V32_SUPPORTED_VERSION, magic = V32_MAGIC }) {
  const progBytes = new Uint8Array(programWords.buffer, programWords.byteOffset, programWords.byteLength);
  let texBytesLen = 0;
  for (const t of textures) {
    texBytesLen += 8 + t.width * t.height * 4;
  }
  const progOff = V32_HEADER_SIZE;
  const texOff = texBytesLen > 0 ? progOff + progBytes.length : 0;
  const totalLen = V32_HEADER_SIZE + progBytes.length + texBytesLen;
  const out = new Uint8Array(totalLen);
  const dv = new DataView(out.buffer);

  for (let i = 0; i < Math.min(8, magic.length); i++) {
    out[i] = magic.charCodeAt(i);
  }
  dv.setUint32(0x08, version, true);
  dv.setUint32(0x0c, 1, true);
  for (let i = 0; i < Math.min(63, title.length); i++) {
    out[0x10 + i] = title.charCodeAt(i);
  }
  dv.setUint32(0x50, textures.length, true);
  dv.setUint32(0x54, numSounds, true);
  dv.setUint32(0x58, progOff, true);
  dv.setUint32(0x5c, progBytes.length, true);
  dv.setUint32(0x60, texOff, true);
  dv.setUint32(0x64, texBytesLen, true);
  dv.setUint32(0x68, 0, true);
  dv.setUint32(0x6c, 0, true);

  out.set(progBytes, progOff);
  if (texBytesLen > 0) {
    let cursor = texOff;
    for (const t of textures) {
      dv.setUint32(cursor, t.width, true);
      dv.setUint32(cursor + 4, t.height, true);
      cursor += 8;
      for (const px of t.pixels) {
        dv.setUint32(cursor, px >>> 0, true);
        cursor += 4;
      }
    }
  }
  return out;
}

// 8x8 white diamond RGBA8888 texture (0 = transparent).
const diamondRows = [
  "...##...",
  "..####..",
  ".######.",
  "###..###",
  "###..###",
  ".######.",
  "..####..",
  "...##...",
];
const diamondPixels = new Uint32Array(64);
for (let y = 0; y < 8; y++) {
  for (let x = 0; x < 8; x++) {
    diamondPixels[y * 8 + x] = diamondRows[y][x] === "#" ? 0xffffffff : 0x00000000;
  }
}

const beaconAsm = fs.readFileSync(path.join(here, "beacon.asm"), "utf8");
const beaconWords = assembleV32(beaconAsm);
const beaconBytes = buildV32Cart({
  title: "Beacon Clean-Room",
  programWords: beaconWords,
  textures: [{ width: 8, height: 8, pixels: diamondPixels }],
});

const badMagicWords = assembleV32("HLT\n");
const badMagicBytes = buildV32Cart({
  title: "Bad Magic",
  programWords: badMagicWords,
  magic: "NOPE-BAD",
});

const truncatedBytes = new Uint8Array(64);
for (let i = 0; i < 8; i++) truncatedBytes[i] = V32_MAGIC.charCodeAt(i);

const oobSectionBytes = buildV32Cart({
  title: "OOB Section",
  programWords: badMagicWords,
});
// Inflate programRomSize beyond file length.
new DataView(oobSectionBytes.buffer).setUint32(0x5c, 4096, true);

const infLoopWords = assembleV32("spin:\n  JMP spin\n");
const infLoopBytes = buildV32Cart({
  title: "Infinite Loop Guard",
  programWords: infLoopWords,
});

const oobMemoryWords = assembleV32("MOV R0 0x00100000\nLOAD R1 R0\nHLT\n");
const oobMemoryBytes = buildV32Cart({
  title: "OOB Memory Guard",
  programWords: oobMemoryWords,
});

const fixtures = [
  {
    file: "beacon.v32",
    bytes: beaconBytes,
    cartridgeId: "vircon32/beacon",
    title: "Beacon",
    description:
      "Original clean-room Vircon32-subset fixture assembled from beacon.asm exercising CPU branches, CALL/RET, gamepad IN polling, 640x360 GPU OUT rendering + texture blit, Memory Card persistence, muted SPU trigger, and WAIT frame sync.",
    quirks: {},
    keyMap: {
      ArrowLeft: "Move beacon left",
      ArrowRight: "Move beacon right",
      ArrowUp: "Move beacon up",
      ArrowDown: "Move beacon down",
      z: "Button A (muted SPU event)",
    },
  },
  {
    file: "bad-magic.v32",
    bytes: badMagicBytes,
    cartridgeId: "vircon32/bad-magic",
    title: "Bad Magic Negative Fixture",
    description: "Negative validation fixture with invalid header magic instead of V32-CART.",
    quirks: { negativeFixture: true },
    keyMap: {},
  },
  {
    file: "truncated.v32",
    bytes: truncatedBytes,
    cartridgeId: "vircon32/truncated",
    title: "Truncated Header Negative Fixture",
    description: "Negative validation fixture shorter than the 128-byte V32-CART header.",
    quirks: { negativeFixture: true },
    keyMap: {},
  },
  {
    file: "oob-section.v32",
    bytes: oobSectionBytes,
    cartridgeId: "vircon32/oob-section",
    title: "OOB Section Negative Fixture",
    description: "Negative validation fixture declaring programRomSize past EOF.",
    quirks: { negativeFixture: true },
    keyMap: {},
  },
  {
    file: "infinite-loop.v32",
    bytes: infLoopBytes,
    cartridgeId: "vircon32/infinite-loop",
    title: "Infinite Loop Guard",
    description: "Negative fuel-budget fixture running a self-jump loop to verify deterministic fuel_exhausted cutoff.",
    quirks: { negativeFixture: true },
    keyMap: {},
  },
  {
    file: "oob-memory.v32",
    bytes: oobMemoryBytes,
    cartridgeId: "vircon32/oob-memory",
    title: "OOB Memory Fault Guard",
    description: "Negative runtime fault fixture attempting LOAD past bounded 1 MiB RAM.",
    quirks: { negativeFixture: true },
    keyMap: {},
  },
];

const manifest = [];
for (const fx of fixtures) {
  fs.writeFileSync(path.join(here, fx.file), fx.bytes);
  const sha = sha256Hex(fx.bytes);
  manifest.push({
    schema: "id.cartridge-manifest/v1",
    cartridgeId: fx.cartridgeId,
    systemId: "vircon32",
    profileId: "vircon32-v1",
    title: fx.title,
    creator: "developing.today",
    releaseDate: "2026-12-25",
    spdx: "MIT",
    upstreamUrl: "https://github.com/developing-today/code",
    upstreamRevision: "original",
    sha256: sha,
    sizeBytes: fx.bytes.length,
    description: fx.description,
    licenseEvidence: "pkgs/id-explorer/platforms/notices/vircon32.json",
    quirks: fx.quirks,
    keyMap: fx.keyMap,
    deepLink: `/try/system/vircon32/cart/${fx.cartridgeId.split("/")[1]}/?sha256=${sha.slice(0, 12)}`,
  });
}

fs.writeFileSync(path.join(here, "manifest.json"), `${JSON.stringify(manifest, null, 2)}\n`);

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

// 2. oversized-mem.wasm: declares min=257, max=257 pages (> 16 MiB = 256 pages)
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

process.stdout.write(`Wrote ${fixtures.length} Vircon32 fixtures, 3 negative WASM fixtures, and manifest.json\n`);
