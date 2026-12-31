#!/usr/bin/env node
// Build script for original MIT OR Apache-2.0 MicroW8 starter cartridges.
// Compiles each Zig 0.16.0 source under src/*.zig to a bounded MicroW8 .uw8
// container and smoke-tests every cartridge inside createMicrow8Adapter().
// CLI contract (#3352): accepts zero arguments; any argument exits 2.

import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { createMicrow8Adapter } from "../../adapters/microw8.mjs";
import { defaultRegistry } from "../../system-registry.mjs";
import { sha256Hex } from "../../sha256.mjs";

if (process.argv.length > 2) {
  process.stderr.write("usage: node build.mjs\n");
  process.exit(2);
}

const here = path.dirname(fileURLToPath(import.meta.url));
const srcDir = path.join(here, "src");

const CARTS = [
  "arcade-dodge",
  "tunnel-racer",
  "breakout-bounce",
  "starfield-shooter",
  "pong-duel",
  "maze-runner",
  "rhythm-pulse",
  "gravity-hopper",
];

function wrapUw8(wasmBytes) {
  const out = new Uint8Array(12 + wasmBytes.length);
  const view = new DataView(out.buffer);
  out.set([0x55, 0x57, 0x38, 0x00], 0); // "UW8\0"
  view.setUint32(4, wasmBytes.length >>> 0, true);
  out[8] = 0; // uncompressed
  out.set(wasmBytes, 12);
  return out;
}

const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "mw8-starters-"));
try {
  for (const slug of CARTS) {
    const zigPath = path.join(srcDir, `${slug}.zig`);
    const wasmPath = path.join(tmpDir, `${slug}.wasm`);
    const uw8Path = path.join(here, `${slug}.uw8`);

    execFileSync(
      "zig",
      [
        "build-exe",
        zigPath,
        "-target", "wasm32-freestanding",
        "-fno-entry",
        "-O", "ReleaseSmall",
        "-fstrip",
        "--export=start",
        "--export=upd",
        "--import-memory",
        "--initial-memory=262144",
        "--max-memory=262144",
        "--global-base=81920",
        "--stack", "16384",
        `-femit-bin=${wasmPath}`,
      ],
      { stdio: "inherit" },
    );

    const wasmBytes = new Uint8Array(fs.readFileSync(wasmPath));
    const uw8Bytes = wrapUw8(wasmBytes);
    fs.writeFileSync(uw8Path, uw8Bytes);

    // Independent live smoke test in createMicrow8Adapter
    const adapter = createMicrow8Adapter(defaultRegistry.get("microw8"));
    const loaded = await adapter.load(uw8Bytes, { cartridgeId: `microw8/${slug}` });
    if (!loaded.ok) {
      throw new Error(`MicroW8 load failed for ${slug}: ${JSON.stringify(loaded)}`);
    }
    let lastHash = "";
    const keys = [
      ["ArrowRight"],
      ["ArrowRight", "z"],
      ["ArrowLeft"],
      ["ArrowUp", "z"],
      ["ArrowDown"],
    ];
    for (let f = 0; f < 15; f++) {
      const activeKeys = keys[f % keys.length];
      for (const k of activeKeys) adapter.keyDown(k);
      const res = adapter.runFrame();
      for (const k of activeKeys) adapter.keyUp(k);
      if (!res || res.ok === false) {
        throw new Error(`MicroW8 runFrame ${f} failed for ${slug}: ${JSON.stringify(res)}`);
      }
      const fb = adapter.getFrame();
      const rgba = fb && (fb.rgba || fb.pixels);
      if (!fb || fb.width !== 320 || fb.height !== 240 || !rgba) {
        throw new Error(`Invalid framebuffer for ${slug}: ${JSON.stringify(fb && Object.keys(fb))}`);
      }
      let nonBg = 0;
      const r0 = rgba[0], g0 = rgba[1], b0 = rgba[2];
      for (let p = 0; p < rgba.length; p += 4) {
        if (rgba[p] !== r0 || rgba[p + 1] !== g0 || rgba[p + 2] !== b0) {
          nonBg += 1;
          if (nonBg >= 50) break;
        }
      }
      if (nonBg < 50) {
        throw new Error(`MicroW8 frame ${f} appears blank for ${slug} (nonBg=${nonBg})`);
      }
      lastHash = sha256Hex(rgba);
    }
    console.log(`MICROW8_STARTER_OK ${slug}.uw8 bytes=${uw8Bytes.length} sha256=${sha256Hex(uw8Bytes).slice(0, 12)} frame15=${lastHash.slice(0, 12)}`);
  }
} finally {
  fs.rmSync(tmpDir, { recursive: true, force: true });
}
