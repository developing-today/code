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

test("LIKO-12 R2 hardening: huge circ/circfill & negative spr id bounded safely (oracle: clipping & fuel cap)", () => {
  const disk = new TextEncoder().encode(
    "LK12;OSGame;name=circ;\n___luacode___\nfunction _draw()\n  clear(0)\n  circfill(96, 64, 1000000000, 14)\n  circ(96, 64, 1000000000, 6)\n  spr(-1, 10, 10)\nend\n"
  );
  const a = createLiko12Adapter({ maxFuelPerFrame: 20000 });
  assert.equal(a.load(disk).ok, true);
  const t0 = performance.now();
  assert.equal(a.runFrame().ok, true);
  assert.ok(performance.now() - t0 < 100, "huge circfill/circ must finish quickly");
  assert.deepEqual(pixelRgba(a.getFrame(), 96, 64), [0xda, 0xd4, 0x5e, 255]); // 14 yellow
});

test("LIKO-12 R2 hardening: string.format enforces MAX_STRING_LEN (oracle: string_limit)", () => {
  const disk = new TextEncoder().encode(
    'LK12;OSGame;name=fmt;\n___luacode___\nbig = "a"\nfor i = 1, 13 do big = big .. big end\nfunction _draw()\n  local s = string.format("%s%s%s", big, big, big)\nend\n'
  );
  const a = createLiko12Adapter();
  assert.equal(a.load(disk).ok, true);
  assert.equal(a.runFrame().code, "string_limit");
});

test("LIKO-12 R2 hardening: restoreState rejects oversized table entries (oracle: MAX_TABLE_ENTRIES)", () => {
  const a = createLiko12Adapter();
  assert.equal(a.load(scoutBytes, { cartId: "liko12/scout" }).ok, true);
  a.runFrame();
  const snap = a.snapshot();
  assert.equal(snap.ok, true);

  const big = JSON.parse(JSON.stringify(snap.envelope));
  big.payload.vmState.heap.push({ t: "tbl", entries: new Array(4097).fill([{ t: "num", v: 1 }, { t: "num", v: 2 }]) });
  assert.equal(a.restore(big).ok, false);
});

test("LIKO-12 R2 hardening: cross-frame persistent tables enforce MAX_TOTAL_ALLOC (oracle: alloc_limit)", () => {
  const disk = new TextEncoder().encode(
    "LK12;OSGame;name=alloc;\n___luacode___\nitems = {}\nfunction _update()\n  for i = 1, 500 do\n    local t = {1,2,3,4,5,6,7,8,9,10}\n    table.insert(items, t)\n  end\nend\n"
  );
  const a = createLiko12Adapter({ maxFuelPerFrame: 500000 });
  assert.equal(a.load(disk).ok, true);
  let res;
  for (let f = 0; f < 10; f++) {
    res = a.runFrame();
    if (!res.ok) break;
  }
  assert.equal(res.ok, false);
  assert.equal(res.code, "alloc_limit");
});

test("LIKO-12 R2 hardening: AST depth limits catch unary & pow chains without RangeError (oracle: ast_depth)", () => {
  const notDisk = new TextEncoder().encode("LK12;OSGame;name=d;\n___luacode___\nx = " + "not ".repeat(150) + "true\n");
  const powDisk = new TextEncoder().encode("LK12;OSGame;name=d;\n___luacode___\nx = " + "2^".repeat(150) + "2\n");
  const a = createLiko12Adapter();
  assert.equal(a.load(notDisk).code, "ast_depth");
  assert.equal(a.load(powDisk).code, "ast_depth");
});

test("LIKO-12 R2 hardening: keyDown/keyUp ignore prototype keys and parser rejects 0x, 2^10000, unsafe metadata (oracle: sandbox edges)", () => {
  const a = createLiko12Adapter();
  assert.equal(a.load(scoutBytes, { cartId: "liko12/scout" }).ok, true);
  assert.equal(a.keyDown("toString"), false);
  assert.equal(a.keyUp("__proto__"), false);

  const bareHex = new TextEncoder().encode("LK12;OSGame;name=h;\n___luacode___\nx = 0x\n");
  assert.equal(a.load(bareHex).code, "syntax_error");

  const overflowPow = new TextEncoder().encode("LK12;OSGame;name=p;\n___luacode___\nx = 2 ^ 10000\n");
  assert.equal(a.load(overflowPow).code, "numeric_overflow");

  const badMeta = new TextEncoder().encode("LK12;OSGame;author=../etc/passwd;\n___luacode___\nx = 1\n");
  assert.equal(a.load(badMeta).code, "path_traversal");
});

test("LIKO-12 R3 hardening: while-loop binary/postfix chains hit ast_depth without RangeError (oracle: MAX_AST_DEPTH)", () => {
  const cases = [
    "x = a" + ".b".repeat(5000) + "\n",
    "x = a" + "[0]".repeat(5000) + "\n",
    "x = " + "1+".repeat(5000) + "1\n",
    "x = " + "a or ".repeat(100) + "b\n",
    "x = " + "a and ".repeat(100) + "b\n",
    "x = " + "1*".repeat(100) + "1\n",
  ];
  const a = createLiko12Adapter();
  for (const src of cases) {
    const disk = new TextEncoder().encode("LK12;OSGame;name=d;\n___luacode___\n" + src);
    assert.equal(a.load(disk).code, "ast_depth", `expected ast_depth for ${src.slice(0, 24)}...`);
  }
});

test("LIKO-12 R3 hardening: string.format rejects missing args cleanly instead of TypeError (oracle: missing_format_arg)", () => {
  const a = createLiko12Adapter();
  for (const call of ['string.format("%s")', 'string.format("%d")', "string.format()"]) {
    const disk = new TextEncoder().encode(`LK12;OSGame;name=fmt;\n___luacode___\nfunction _draw()\n  local s = ${call}\nend\n`);
    assert.equal(a.load(disk).ok, true);
    assert.equal(a.runFrame().code, "missing_format_arg", `expected missing_format_arg for ${call}`);
  }
  const okDisk = new TextEncoder().encode('LK12;OSGame;name=fmt;\n___luacode___\nfunction _draw()\n  local s = string.format("%s:%d", "ok", 7)\n  if s == "ok:7" then clear(11) end\nend\n');
  assert.equal(a.load(okDisk).ok, true);
  assert.equal(a.runFrame().ok, true);
  assert.deepEqual(pixelRgba(a.getFrame(), 0, 0), [0x6d, 0xaa, 0x2c, 255]); // 11 green
});

test("LIKO-12 R3 hardening: rectfill flood halts cleanly with fuel_exhausted (oracle: proportional area fuel)", () => {
  const disk = new TextEncoder().encode(
    "LK12;OSGame;name=flood;\n___luacode___\nfunction _draw()\n  for i = 1, 2000 do\n    rectfill(0, 0, 192, 128, i)\n  end\nend\n"
  );
  const a = createLiko12Adapter();
  assert.equal(a.load(disk).ok, true);
  const t0 = performance.now();
  const r = a.runFrame();
  const elapsed = performance.now() - t0;
  assert.equal(r.ok, false);
  assert.equal(r.code, "fuel_exhausted");
  assert.ok(elapsed < 100, `rectfill flood took ${elapsed.toFixed(1)}ms, expected < 100ms`);
});

test("LIKO-12 R4 hardening: rect, line, and print floods halt cleanly with fuel_exhausted (oracle: proportional line/text fuel & <= maxFuelPerFrame)", () => {
  const cases = [
    {
      name: "rect",
      body: "for i = 1, 10000 do\n    rect(0, 0, 100000, 100000, i)\n  end",
    },
    {
      name: "line",
      body: "for i = 1, 10000 do\n    line(0, 0, 191, 127, i)\n  end",
    },
    {
      name: "print",
      body: `for i = 1, 1000 do\n    print("${"A".repeat(4000)}", 0, 0, i)\n  end`,
    },
  ];
  for (const tc of cases) {
    const disk = new TextEncoder().encode(
      `LK12;OSGame;name=dos;\n___luacode___\nfunction _draw()\n  ${tc.body}\nend\n`
    );
    const a = createLiko12Adapter();
    assert.equal(a.load(disk).ok, true);
    const t0 = performance.now();
    const r = a.runFrame();
    const elapsed = performance.now() - t0;
    const fuelUsed = a.getDiagnostics().fuelUsed;
    assert.equal(r.ok, false, `${tc.name} flood should fail`);
    assert.equal(r.code, "fuel_exhausted", `${tc.name} flood should hit fuel_exhausted`);
    assert.ok(fuelUsed <= LIKO12_SYSTEM_DESCRIPTOR.limits.maxFuelPerFrame, `${tc.name} fuelUsed ${fuelUsed} exceeded budget`);
    assert.ok(elapsed < 250, `${tc.name} flood took ${elapsed.toFixed(1)}ms, expected < 250ms`);
  }

  // Non-finite coordinates are safely ignored.
  const nanDisk = new TextEncoder().encode(
    "LK12;OSGame;name=nan;\n___luacode___\nfunction _draw()\n  line(0, 0, nil, 10, 7)\n  print('HI', 'bad', 0, 7)\nend\n"
  );
  const aNan = createLiko12Adapter();
  assert.equal(aNan.load(nanDisk).ok, true);
  assert.equal(aNan.runFrame().ok, true);

  // scout.lk12 remains well under a small fuel budget.
  const aScout = createLiko12Adapter({ maxFuelPerFrame: 1000 });
  assert.equal(aScout.load(scoutBytes, { cartId: "liko12/scout" }).ok, true);
  assert.equal(aScout.runFrame().ok, true);
  assert.ok(aScout.getDiagnostics().fuelUsed <= 1000);
});
