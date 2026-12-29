import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { assertAdapterContract, validateDiagnostics } from "../adapter-contract.mjs";
import {
  createMicrow8Adapter,
  validateMicrow8Binary,
  MW8_WIDTH,
  MW8_HEIGHT,
  MW8_BUTTON,
  MW8_MAX_ROM_BYTES,
} from "../adapters/microw8.mjs";
import { validateCartridgeManifest } from "../cartridge-manifest.mjs";
import { sha256Hex } from "../sha256.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const fixturesDir = path.resolve(here, "../fixtures/microw8");
const beaconWasm = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "beacon.wasm")));
const beaconUw8 = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "beacon.uw8")));
const badImportWasm = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "bad-import.wasm")));
const bombUw8 = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "bomb.uw8")));
const badMagicUw8 = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "bad-magic.uw8")));
const oversizedMemWasm = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "oversized-mem.wasm")));
const startSectionWasm = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "start-section.wasm")));
const manifest = JSON.parse(fs.readFileSync(path.join(fixturesDir, "manifest.json"), "utf8"));

function pixelRgba(rgba, x, y) {
  const i = (y * MW8_WIDTH + x) * 4;
  return [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]];
}

test("MicroW8 adapter satisfies Contract #3 with honest frame stepMode (oracle: adapter-contract.mjs)", () => {
  const adapter = createMicrow8Adapter();
  const desc = assertAdapterContract(adapter);
  assert.equal(desc.systemId, "microw8");
  assert.equal(desc.profileId, "microw8-v1");
  assert.equal(desc.capabilities.stepMode, "frame");
  assert.equal(desc.cabinetRoute, "/try/system/microw8/");

  const diag = adapter.getDiagnostics();
  assert.equal(validateDiagnostics(diag).ok, true);
  assert.equal(diag.instructionStep, false);
  assert.equal(diag.executionTier, "browser-wasm-sync");
});

test("MicroW8 validator enforces anti-bomb guards, import allowlist, memory cap, and start-section ban (oracle: negative fixtures)", () => {
  assert.equal(validateMicrow8Binary(beaconWasm).ok, true);
  assert.equal(validateMicrow8Binary(beaconUw8).format, "uw8");
  assert.equal(validateMicrow8Binary(badImportWasm).code, "disallowed_import");
  assert.equal(validateMicrow8Binary(bombUw8).code, "decompression_bomb");
  assert.equal(validateMicrow8Binary(badMagicUw8).code, "bad_magic");
  assert.equal(validateMicrow8Binary(oversizedMemWasm).code, "memory_too_large");
  assert.equal(validateMicrow8Binary(startSectionWasm).code, "start_section_forbidden");
  assert.equal(validateMicrow8Binary(new Uint8Array(MW8_MAX_ROM_BYTES + 1)).code, "rom_too_large");

  // Compressed mode 1 within ratio must still fail closed as unsupported_compression.
  const payload = new Uint8Array(100);
  const compHdr = new Uint8Array(12 + payload.length);
  const dv = new DataView(compHdr.buffer);
  compHdr.set([0x55, 0x57, 0x38, 0x00], 0);
  dv.setUint32(4, 200, true);
  compHdr[8] = 1;
  assert.equal(validateMicrow8Binary(compHdr).code, "unsupported_compression");

  // Declared uncompressed size > maxRomBytes fails closed as oversized_rom.
  const overHdr = new Uint8Array(24);
  const ov = new DataView(overHdr.buffer);
  overHdr.set([0x55, 0x57, 0x38, 0x00], 0);
  ov.setUint32(4, MW8_MAX_ROM_BYTES + 1, true);
  overHdr[8] = 0;
  assert.equal(validateMicrow8Binary(overHdr).code, "oversized_rom");
});

for (const [label, romBytes, cartId] of [
  ["wasm", beaconWasm, "microw8/beacon-wasm"],
  ["uw8", beaconUw8, "microw8/beacon-uw8"],
]) {
  test(`MicroW8 ${label} beacon renders 320x240 8bpp palette, tracks BUTTONS & MOUSE, and snapshots atomically (oracle: beacon.zig)`, () => {
    const adapter = createMicrow8Adapter();
    assert.equal(adapter.load(romBytes, { cartId }).ok, true);

    const f1 = adapter.runFrame();
    assert.equal(f1.ok, true);
    assert.equal(f1.frameCount, 1);
    assert.equal(f1.frameDirty, true);

    const frame1 = adapter.getFrame();
    assert.equal(frame1.width, MW8_WIDTH);
    assert.equal(frame1.height, MW8_HEIGHT);
    assert.equal(frame1.rgba.length, MW8_WIDTH * MW8_HEIGHT * 4);

    // Background color 0 = #0f172a at (5, 5); initial mouse cursor at (0, 0) is color 4 = #22c55e.
    assert.deepEqual(pixelRgba(frame1.rgba, 5, 5), [0x0f, 0x17, 0x2a, 255]);
    assert.deepEqual(pixelRgba(frame1.rgba, 0, 0), [0x22, 0xc5, 0x5e, 255]);
    // Horizon line @ y=180 color 3 = #38bdf8.
    assert.deepEqual(pixelRgba(frame1.rgba, 10, 180), [0x38, 0xbd, 0xf8, 255]);
    // Marker center @ (120, 100) color 1 = #e2fafc.
    assert.deepEqual(pixelRgba(frame1.rgba, 120, 100), [0xe2, 0xfa, 0xfc, 255]);
    // Marker ring @ (128, 100) color 2 = #f59e0b.
    assert.deepEqual(pixelRgba(frame1.rgba, 128, 100), [0xf5, 0x9e, 0x0b, 255]);

    const snap = adapter.snapshot();
    assert.equal(snap.ok, true);

    // Move RIGHT + DOWN and place mouse pixel at (200, 50).
    adapter.setInput({ buttons: MW8_BUTTON.RIGHT | MW8_BUTTON.DOWN, mouseX: 200, mouseY: 50 });
    adapter.runFrame();
    const frame2 = adapter.getFrame();
    // Marker moved to (124, 104).
    assert.deepEqual(pixelRgba(frame2.rgba, 124, 104), [0xe2, 0xfa, 0xfc, 255]);
    // Mouse pixel @ (200, 50) color 4 = #22c55e.
    assert.deepEqual(pixelRgba(frame2.rgba, 200, 50), [0x22, 0xc5, 0x5e, 255]);

    // Mismatched restore fails atomically.
    assert.equal(adapter.restore({ ...snap.envelope, systemId: "wasm4" }).ok, false);
    assert.equal(adapter.getDiagnostics().frameCount, 2);

    // Valid restore rewinds frameCount and mouse/marker state.
    assert.equal(adapter.restore(snap.envelope).ok, true);
    assert.equal(adapter.getDiagnostics().frameCount, 1);
    const restored = adapter.getFrame();
    assert.deepEqual(pixelRgba(restored.rgba, 120, 100), [0xe2, 0xfa, 0xfc, 255]);
    assert.deepEqual(pixelRgba(restored.rgba, 200, 50), [0x0f, 0x17, 0x2a, 255]);
  });
}

test("MicroW8 manifest validates against schema and disk SHA-256 digests (oracle: cartridge-manifest.schema.json)", () => {
  assert.equal(manifest.length, 2);
  const files = {
    "microw8/beacon-wasm": beaconWasm,
    "microw8/beacon-uw8": beaconUw8,
  };
  for (const entry of manifest) {
    const res = validateCartridgeManifest(entry);
    assert.equal(res.ok, true, res.ok ? "" : res.errors.join("; "));
    assert.equal(entry.sizeBytes, files[entry.cartridgeId].length);
    assert.equal(entry.sha256, sha256Hex(files[entry.cartridgeId]));
  }
});

// Helper to encode a minimal valid WASM v1 module from section byte arrays.
function buildWasm(sections) {
  const encodeU32 = (n) => {
    const out = [];
    let v = n >>> 0;
    do {
      let b = v & 0x7f;
      v >>>= 7;
      if (v !== 0) b |= 0x80;
      out.push(b);
    } while (v !== 0);
    return out;
  };
  const bytes = [0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];
  for (const [id, payload] of sections) {
    bytes.push(id, ...encodeU32(payload.length), ...payload);
  }
  return new Uint8Array(bytes);
}

test("MicroW8 validator rejects unbounded guest memory, 0-page memory, and global/table imports (oracle: W3C WASM spec + 4-page cap)", () => {
  // Guest memory section (id=5): count=1, flags=0x00 (no max!), min=1.
  const noMaxMem = buildWasm([[5, [1, 0x00, 0x01]]]);
  assert.equal(validateMicrow8Binary(noMaxMem).code, "memory_limit_exceeded");

  // Guest memory section (id=5): count=1, flags=0x01, min=0, max=2.
  const zeroPageMem = buildWasm([[5, [1, 0x01, 0x00, 0x02]]]);
  assert.equal(validateMicrow8Binary(zeroPageMem).code, "memory_too_small");

  // Global import (kind=3) from env.
  const envBytes = [3, 0x65, 0x6e, 0x76]; // "env"
  const gName = [1, 0x67]; // "g"
  const globalImport = buildWasm([[2, [1, ...envBytes, ...gName, 0x03, 0x7f, 0x00]]]);
  assert.equal(validateMicrow8Binary(globalImport).code, "disallowed_import");

  // Table import (kind=1) from env.
  const tName = [1, 0x74]; // "t"
  const tableImport = buildWasm([[2, [1, ...envBytes, ...tName, 0x01, 0x70, 0x00, 0x01]]]);
  assert.equal(validateMicrow8Binary(tableImport).code, "disallowed_import");
});

test("MicroW8 clips huge rectangleOutline/circle/circleOutline args to framebuffer bounds in <50ms (oracle: 320x240 bounds)", () => {
  const encStr = (s) => [s.length, ...Array.from(s, (c) => c.charCodeAt(0))];
  const i32Const = (v) => {
    const out = [0x41];
    let n = v | 0;
    while (true) {
      let b = n & 0x7f;
      n >>= 7;
      if ((n === 0 && (b & 0x40) === 0) || (n === -1 && (b & 0x40) !== 0)) {
        out.push(b);
        break;
      }
      out.push(b | 0x80);
    }
    return out;
  };
  // Type 0: (i32, i32, i32, i32, i32) -> ()
  // Type 1: (i32, i32, i32, i32) -> ()
  // Type 2: () -> ()
  const typeSec = [3, 0x60, 5, 0x7f, 0x7f, 0x7f, 0x7f, 0x7f, 0, 0x60, 4, 0x7f, 0x7f, 0x7f, 0x7f, 0, 0x60, 0, 0];
  const importSec = [
    3,
    ...encStr("env"), ...encStr("rectangleOutline"), 0, 0,
    ...encStr("env"), ...encStr("circle"), 0, 1,
    ...encStr("env"), ...encStr("circleOutline"), 0, 1,
  ];
  const funcSec = [1, 2]; // func 3 is type () -> ()
  const memSec = [1, 0x01, 0x02, 0x04]; // min=2, max=4
  const exportSec = [2, ...encStr("memory"), 2, 0, ...encStr("upd"), 0, 3];
  const body = [
    0, // 0 locals
    ...i32Const(0), ...i32Const(0), ...i32Const(0x3fffffff), ...i32Const(0x3fffffff), ...i32Const(1), 0x10, 0,
    ...i32Const(160), ...i32Const(120), ...i32Const(0x3fffffff), ...i32Const(2), 0x10, 1,
    ...i32Const(160), ...i32Const(120), ...i32Const(0x3fffffff), ...i32Const(3), 0x10, 2,
    0x0b,
  ];
  const codeSec = [1, body.length, ...body];
  const wasm = buildWasm([[1, typeSec], [2, importSec], [3, funcSec], [5, memSec], [7, exportSec], [10, codeSec]]);

  const adapter = createMicrow8Adapter();
  assert.equal(adapter.load(wasm, { cartId: "microw8/dos-clip-test" }).ok, true);
  const t0 = performance.now();
  const res = adapter.runFrame();
  const elapsed = performance.now() - t0;
  assert.equal(res.ok, true);
  assert.ok(elapsed < 50, `drawing with 0x3fffffff args took ${elapsed.toFixed(2)}ms (>= 50ms)`);
});

test("MicroW8 refreshes memBytes/memView after start() calls memory.grow(1) (oracle: WASM detached buffer)", () => {
  const encStr = (s) => [s.length, ...Array.from(s, (c) => c.charCodeAt(0))];
  const typeSec = [1, 0x60, 0, 0];
  const importSec = [0];
  const funcSec = [2, 0, 0]; // start, upd
  const memSec = [1, 0x01, 0x01, 0x04]; // min=1, max=4
  const exportSec = [3, ...encStr("memory"), 2, 0, ...encStr("start"), 0, 0, ...encStr("upd"), 0, 1];
  const startBody = [0, 0x41, 0x01, 0x40, 0x00, 0x1a, 0x0b]; // drop(memory.grow(1))
  const updBody = [0, 0x41, 0xf8, 0x00, 0x41, 0x05, 0x3a, 0x00, 0x00, 0x0b]; // i32.store8(0x78, 5)
  const codeSec = [2, startBody.length, ...startBody, updBody.length, ...updBody];
  const wasm = buildWasm([[1, typeSec], [2, importSec], [3, funcSec], [5, memSec], [7, exportSec], [10, codeSec]]);

  const adapter = createMicrow8Adapter();
  assert.equal(adapter.load(wasm, { cartId: "microw8/grow-in-start" }).ok, true);
  assert.equal(adapter.getDiagnostics().memBytes, 2 * 65536);
  const f1 = adapter.runFrame();
  assert.equal(f1.ok, true);
  assert.equal(f1.frameCount, 1);
  assert.equal(f1.frameDirty, true);
});

test("MicroW8 snapshot/restore rejects non-canonical base64 and stays within 25 ms budget (oracle: RFC 4648 & alerting-thresholds.json)", () => {
  const adapter = createMicrow8Adapter();
  assert.equal(adapter.load(beaconWasm, { cartId: "microw8/beacon" }).ok, true);
  assert.equal(adapter.runFrame().ok, true);

  const t0 = performance.now();
  const snap = adapter.snapshot();
  const snapMs = performance.now() - t0;
  assert.equal(snap.ok, true);
  assert.ok(snapMs < 25, `MicroW8 snapshot() took ${snapMs.toFixed(2)}ms (>= 25ms cap)`);

  // Non-canonical base64 (embedded whitespace / invalid chars) must be rejected atomically.
  const badWs = structuredClone(snap.envelope);
  badWs.payload.memoryBase64 = ` ${badWs.payload.memoryBase64.slice(1)}`;
  assert.equal(adapter.restore(badWs).ok, false);

  const badChar = structuredClone(snap.envelope);
  badChar.payload.memoryBase64 = `!${badChar.payload.memoryBase64.slice(1)}`;
  assert.equal(adapter.restore(badChar).ok, false);

  // Valid envelope round-trips cleanly within 25 ms.
  const t1 = performance.now();
  const rest = adapter.restore(snap.envelope);
  const restMs = performance.now() - t1;
  assert.equal(rest.ok, true);
  assert.ok(restMs < 25, `MicroW8 restore() took ${restMs.toFixed(2)}ms (>= 25ms cap)`);
});
