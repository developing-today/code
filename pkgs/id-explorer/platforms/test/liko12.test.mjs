import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

import { assertAdapterContract, validateDiagnostics } from "../adapter-contract.mjs";
import { validateCartridgeManifest } from "../cartridge-manifest.mjs";
import { sha256Hex } from "../sha256.mjs";
import { validateSystemDescriptor } from "../system-registry.mjs";
import {
  LIKO12_SYSTEM_DESCRIPTOR,
  createLiko12Adapter,
  parseLk12Disk,
} from "../adapters/liko12.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const fixturesDir = path.resolve(here, "../fixtures/liko12");
const adapterPath = path.resolve(here, "../adapters/liko12.mjs");

const readFixture = (name) => new Uint8Array(fs.readFileSync(path.join(fixturesDir, name)));
const scoutBytes = readFixture("scout.lk12");
const badMagicBytes = readFixture("bad-magic.lk12");
const bytecodeBytes = readFixture("luajit-bytecode.lk12");
const sandboxEscapeBytes = readFixture("sandbox-escape.lk12");
const pathTraversalBytes = readFixture("path-traversal.lk12");
const tooManySectionsBytes = readFixture("too-many-sections.lk12");

function pixelRgba(frame, x, y) {
  const i = (y * frame.width + x) * 4;
  return [frame.rgba[i], frame.rgba[i + 1], frame.rgba[i + 2], frame.rgba[i + 3]];
}

test("LIKO-12 descriptor and adapter satisfy Contracts #1 and #3 (oracle: system-registry.mjs & adapter-contract.mjs)", () => {
  const descRes = validateSystemDescriptor(LIKO12_SYSTEM_DESCRIPTOR);
  assert.equal(descRes.ok, true, descRes.ok ? "" : descRes.errors.join("; "));
  assert.equal(descRes.value.cabinetRoute, "/try/system/liko12/");
  assert.equal(descRes.value.status, "experimental");

  const adapter = createLiko12Adapter();
  assertAdapterContract(adapter);
  const diag = adapter.getDiagnostics();
  assert.equal(validateDiagnostics(diag).ok, true);
  assert.equal(diag.instructionStep, false);
});

test("LIKO-12 fixture manifest matches schema and scout.lk12 digest (oracle: cartridge-manifest.schema.json)", () => {
  const manifest = JSON.parse(fs.readFileSync(path.join(fixturesDir, "manifest.json"), "utf8"));
  assert.equal(manifest.length, 1);
  const res = validateCartridgeManifest(manifest[0]);
  assert.equal(res.ok, true, res.ok ? "" : res.errors.join("; "));
  assert.equal(manifest[0].sha256, sha256Hex(scoutBytes));
  assert.equal(manifest[0].sizeBytes, scoutBytes.length);
});

test("LIKO-12 adapter source contains zero forbidden host/Native_DLL/FFI APIs (oracle: M0 isolation policy)", () => {
  const src = fs.readFileSync(adapterPath, "utf8");
  for (const banned of [
    /\bimport\s+.*["']node:/,
    /\brequire\s*\(/,
    /\beval\s*\(/,
    /\bnew\s+Function\s*\(/,
    /\bchild_process\b/,
    /\bfetch\s*\(/,
    /\bMath\.random\s*\(/,
    /\bDate\.now\s*\(/,
    /Native_DLLs/i,
  ]) {
    assert.equal(banned.test(src), false, `liko12 adapter matched banned pattern ${banned}`);
  }
});

test("scout.lk12 parses DiskOS sections, renders 192x128 framebuffer, handles input, and persists save_data (oracle: scout.lk12 coords & palette)", () => {
  const parsed = parseLk12Disk(scoutBytes);
  assert.equal(parsed.ok, true);
  assert.equal(parsed.diskKind, "OSGame");
  assert.equal(parsed.spriteW, 8);
  assert.equal(parsed.spriteH, 8);

  const adapter = createLiko12Adapter();
  const mutable = new Uint8Array(scoutBytes);
  assert.equal(adapter.load(mutable, { cartId: "liko12/scout" }).ok, true);
  mutable.fill(0);

  const f1 = adapter.runFrame();
  assert.equal(f1.ok, true);
  const frame1 = adapter.getFrame();
  assert.equal(frame1.width, 192);
  assert.equal(frame1.height, 128);
  // clear(2) = #30346d
  assert.deepEqual(pixelRgba(frame1, 100, 60), [0x30, 0x34, 0x6d, 255]);
  // rectFill(10,10,24,16,11) + rect(10,10,24,16,15)
  assert.deepEqual(pixelRgba(frame1, 10, 10), [0xde, 0xee, 0xd6, 255]);
  assert.deepEqual(pixelRgba(frame1, 16, 16), [0x6d, 0xaa, 0x2c, 255]);
  // circleFill(140,36,10,13) center cyan (#6dc2ca)
  assert.deepEqual(pixelRgba(frame1, 140, 36), [0x6d, 0xc2, 0xca, 255]);
  // spr(0, 40, 48) center (43,51) pixel value 8 (#597dce)
  assert.deepEqual(pixelRgba(frame1, 43, 51), [0x59, 0x7d, 0xce, 255]);

  adapter.keyDown("ArrowRight");
  adapter.keyDown("z");
  assert.equal(adapter.runFrame().ok, true);
  const frame2 = adapter.getFrame();
  assert.deepEqual(pixelRgba(frame2, 45, 51), [0x59, 0x7d, 0xce, 255]);
  assert.equal(adapter.getStorage()[0], 1);
  assert.equal(adapter.getAudioEvents().length, 1);
  assert.equal(adapter.getAudioEvents()[0].muted, true);

  adapter.pause();
  assert.equal(adapter.runFrame().ran, false);
  assert.equal(adapter.step().frameCount, 3);

  assert.equal(adapter.resetSameRom().ok, true);
  assert.equal(adapter.runFrame().ok, true);
  assert.deepEqual(pixelRgba(adapter.getFrame(), 43, 51), [0x59, 0x7d, 0xce, 255]);
});

test("LIKO-12 rejects hostile/corrupt disks and preserves prior cart atomically (oracle: .lk12 parser & sandbox contract)", () => {
  const adapter = createLiko12Adapter();
  assert.equal(adapter.load(scoutBytes, { cartId: "liko12/scout" }).ok, true);
  adapter.runFrame();
  const prevHash = adapter.getDiagnostics().guestHash;

  assert.equal(adapter.load(badMagicBytes).code, "invalid_magic");
  assert.equal(adapter.load(bytecodeBytes).code, "bytecode_forbidden");
  assert.equal(adapter.load(sandboxEscapeBytes).code, "forbidden_api");
  assert.equal(adapter.load(pathTraversalBytes).code, "path_traversal");
  assert.equal(adapter.load(tooManySectionsBytes).code, "too_many_sections");

  assert.equal(adapter.getDiagnostics().guestHash, prevHash);
  assert.equal(adapter.getDiagnostics().frameCount, 1);
});

test("LIKO-12 snapshot/restore round-trips state and detects mismatches & cyclic heaps (oracle: Contract #4 & 3-color DFS)", () => {
  const adapter = createLiko12Adapter();
  assert.equal(adapter.load(scoutBytes, { cartId: "liko12/scout" }).ok, true);
  adapter.keyDown("ArrowRight");
  adapter.keyDown("z");
  adapter.runFrame();
  const snap = adapter.snapshot();
  assert.equal(snap.ok, true);
  const fSaved = adapter.getFrame();

  adapter.runFrame();
  adapter.runFrame();
  assert.equal(adapter.restore(snap.envelope).ok, true);
  assert.equal(adapter.getDiagnostics().frameCount, 1);
  assert.deepEqual(adapter.getFrame().rgba, fSaved.rgba);

  assert.equal(adapter.restore({ ...snap.envelope, systemId: "pyxel" }).code, "system_mismatch");
  assert.equal(adapter.restore({ ...snap.envelope, stateVersion: 42 }).code, "future_state_version");

  const cyclic = JSON.parse(JSON.stringify(snap.envelope));
  const id = cyclic.payload.vmState.heap.length;
  cyclic.payload.vmState.heap.push({ t: "tbl", entries: [[{ t: "num", v: 1 }, { t: "ref", id }]] });
  assert.equal(adapter.restore(cyclic).code, "cyclic_heap");
});

test("LIKO-12 enforces fuel budget on infinite loops (oracle: fuel_exhausted)", () => {
  const infDisk = new TextEncoder().encode("LK12;OSGame;name=inf;\n___luacode___\nfunction _draw()\n  while true do end\nend\n");
  const adapter = createLiko12Adapter({ maxFuelPerFrame: 500 });
  assert.equal(adapter.load(infDisk).ok, true);
  assert.equal(adapter.runFrame().code, "fuel_exhausted");
});

test("LIKO-12 build_fixtures.mjs enforces #3352 strict zero-arg CLI contract (oracle: exit code 2)", () => {
  const res = spawnSync(process.execPath, [path.join(fixturesDir, "build_fixtures.mjs"), "--extra"], { encoding: "utf8" });
  assert.equal(res.status, 2);
});
