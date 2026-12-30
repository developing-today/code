#!/usr/bin/env node
// Generates MicroW8 .uw8 wrapper, negative anti-bomb / WASM fixtures, and manifest.json (#31700).
// CLI contract (#3352): accepts zero arguments; any argument exits 2.

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { sha256Hex } from "../../sha256.mjs";

if (process.argv.length > 2) {
  process.stderr.write("usage: node generate_negative_fixtures.mjs\n");
  process.exit(2);
}

const here = path.dirname(fileURLToPath(import.meta.url));
const beaconWasm = new Uint8Array(fs.readFileSync(path.join(here, "beacon.wasm")));
const badImportWasm = new Uint8Array(fs.readFileSync(path.join(here, "bad-import.wasm")));

function wrapUw8(payload, declaredUncompressedSize, compression = 0) {
  const out = new Uint8Array(12 + payload.length);
  const view = new DataView(out.buffer);
  out.set([0x55, 0x57, 0x38, 0x00], 0); // "UW8\0"
  view.setUint32(4, declaredUncompressedSize >>> 0, true);
  out[8] = compression & 0xff;
  out.set(payload, 12);
  return out;
}

// 1. Valid uncompressed .uw8 container wrapping beacon.wasm.
const beaconUw8 = wrapUw8(beaconWasm, beaconWasm.length, 0);
fs.writeFileSync(path.join(here, "beacon.uw8"), beaconUw8);

// 2. Decompression bomb .uw8 (declares 200 KiB uncompressed from 16-byte payload -> 12800:1 ratio).
const bombUw8 = wrapUw8(new Uint8Array(16), 200 * 1024, 1);
fs.writeFileSync(path.join(here, "bomb.uw8"), bombUw8);

// 3. Bad magic .uw8.
const badMagicUw8 = new Uint8Array([0x58, 0x58, 0x58, 0x00, 16, 0, 0, 0, 0, 0, 0, 0, 0]);
fs.writeFileSync(path.join(here, "bad-magic.uw8"), badMagicUw8);

// 4. Oversized memory WASM (declares 5 pages > 4 pages / 256 KiB cap).
const oversizedMemWasm = new Uint8Array([
  0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
  0x05, 0x04, 0x01, 0x01, 0x05, 0x05, // memory section: min=5, max=5
]);
fs.writeFileSync(path.join(here, "oversized-mem.wasm"), oversizedMemWasm);

// 5. Forbidden start section WASM.
const startSectionWasm = new Uint8Array([
  0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
  0x01, 0x04, 0x01, 0x60, 0x00, 0x00, // type () -> ()
  0x03, 0x02, 0x01, 0x00,             // func 0
  0x08, 0x01, 0x00,                   // start func 0 (forbidden!)
  0x0a, 0x04, 0x01, 0x02, 0x00, 0x0b, // code: end
]);
fs.writeFileSync(path.join(here, "start-section.wasm"), startSectionWasm);

const wasmHash = sha256Hex(beaconWasm);
const uw8Hash = sha256Hex(beaconUw8);

const manifest = [
  {
    schema: "id.cartridge-manifest/v1",
    cartridgeId: "microw8/beacon-wasm",
    systemId: "microw8",
    profileId: "microw8-v1",
    title: "Beacon (.wasm)",
    creator: "developing.today",
    releaseDate: "2026-12-25",
    spdx: "MIT",
    upstreamUrl: "https://github.com/developing-today/code",
    upstreamRevision: "original",
    sha256: wasmHash,
    sizeBytes: beaconWasm.length,
    description: "Original clean-room MicroW8 Zig 0.16.0 fixture exercising 320x240 8bpp framebuffer, custom 256-color palette, TIME_MS, BUTTONS, MOUSE_X/Y, and allowlisted drawing helpers.",
    licenseEvidence: "pkgs/id-explorer/platforms/notices/microw8.json",
    quirks: { format: "wasm" },
    keyMap: {
      ArrowLeft: "Left",
      ArrowRight: "Right",
      ArrowUp: "Up",
      ArrowDown: "Down",
      z: "Button A (expand pulse)",
    },
    deepLink: `/try/system/microw8/cart/beacon-wasm/?sha256=${wasmHash.slice(0, 12)}`,
  },
  {
    schema: "id.cartridge-manifest/v1",
    cartridgeId: "microw8/beacon-uw8",
    systemId: "microw8",
    profileId: "microw8-v1",
    title: "Beacon (.uw8)",
    creator: "developing.today",
    releaseDate: "2026-12-25",
    spdx: "MIT",
    upstreamUrl: "https://github.com/developing-today/code",
    upstreamRevision: "original",
    sha256: uw8Hash,
    sizeBytes: beaconUw8.length,
    description: "Beacon packaged in a validated uncompressed .uw8 container header.",
    licenseEvidence: "pkgs/id-explorer/platforms/notices/microw8.json",
    quirks: { format: "uw8" },
    keyMap: {
      ArrowLeft: "Left",
      ArrowRight: "Right",
      ArrowUp: "Up",
      ArrowDown: "Down",
      z: "Button A (expand pulse)",
    },
    deepLink: `/try/system/microw8/cart/beacon-uw8/?sha256=${uw8Hash.slice(0, 12)}`,
  },
];

fs.writeFileSync(path.join(here, "manifest.json"), JSON.stringify(manifest, null, 2) + "\n");
console.log("Generated MicroW8 artifacts:", {
  beaconWasm: beaconWasm.length,
  beaconUw8: beaconUw8.length,
  badImportWasm: badImportWasm.length,
  bombUw8: bombUw8.length,
});
