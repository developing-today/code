// Round 3 E2E — Tier 2: Boundary & Corner Cases for VM WASM ABI, Fixtures & Benchmarks (F10–F14).
// Opaque-box negative, security, bounds, fuel-limit, and fail-closed tests against
// Contract #2 (Zig->wasm32-freestanding ABI), Contract #3, and Contract #4.

import test from "node:test";
import assert from "node:assert/strict";

import {
  ALL_11_REWRITTEN_SYSTEMS,
  POSITIVE_FIXTURES,
  WAVE1_SYSTEMS,
  WAVE2_SYSTEMS,
  WAVE3_SYSTEMS,
  buildBadImportWasm,
  buildOversizedMemoryWasm,
  buildStartSectionWasm,
  buildTruncatedWasm,
  buildUnboundedMemoryWasm,
  fileExists,
  loadContractModule,
  loadFixtureBytes,
  readExplorerBytes,
  readExplorerFile,
  sha256Hex,
} from "./harness.mjs";

const CORE_WASM_REL = Object.freeze({
  genesis: "platforms/fixtures/genesis/core/genesis_core.wasm",
  uxn: "platforms/fixtures/uxn/core/uxn_core.wasm",
  vircon32: "platforms/fixtures/vircon32/core/vircon32_core.wasm",
  zmachine: "platforms/fixtures/zmachine/core/zmachine_core.wasm",
  glulx: "platforms/fixtures/glulx/core/glulx_core.wasm",
  chip8: "platforms/fixtures/chip8/core/chip8_core.wasm",
  zzt: "platforms/fixtures/zzt/core/zzt_core.wasm",
  "makecode-arcade": "platforms/fixtures/makecode-arcade/core/makecode_arcade_core.wasm",
  "lowres-nx": "platforms/fixtures/lowres-nx/core/lowres_nx_core.wasm",
  tic80: "platforms/fixtures/tic80/core/tic80_core.wasm",
  pico8: "platforms/fixtures/pico8/core/pico8_core.wasm",
  liko12: "platforms/fixtures/liko12/core/liko12_core.wasm",
  pyxel: "platforms/fixtures/pyxel/core/pyxel_core.wasm",
});

function adapterRelPath(systemId) {
  return `platforms/adapters/${systemId}.mjs`;
}

async function loadCoreBytes(systemId) {
  const rel = CORE_WASM_REL[systemId];
  assert.ok(rel, `No core WASM path mapped for system "${systemId}"`);
  assert.equal(
    fileExists(rel),
    true,
    `Expected Zig WASM core binary at ${rel} for system "${systemId}"`,
  );
  return readExplorerBytes(rel);
}

async function createWasmBackedAdapter(systemId) {
  const mod = await loadContractModule(adapterRelPath(systemId), ["createAdapter"]);
  const coreWasmBytes = await loadCoreBytes(systemId);
  return mod.createAdapter({ coreWasmBytes });
}

function captureOutputFingerprint(adapter) {
  const frame = adapter.getFrame();
  const parts = [];
  if (frame?.rgba instanceof Uint8Array) parts.push(`rgba:${sha256Hex(frame.rgba)}`);
  else if (frame?.pixels instanceof Uint8Array) parts.push(`pixels:${sha256Hex(frame.pixels)}`);
  if (typeof frame?.text === "string") parts.push(`text:${sha256Hex(frame.text)}`);
  if (Array.isArray(frame?.lines)) parts.push(`lines:${sha256Hex(frame.lines.join("\n"))}`);
  return parts.join("|");
}

/**
 * Verifies that a system genuinely supports coreWasmBytes (using its real core)
 * and then strictly rejects a malicious/invalid WASM binary either at factory
 * creation or at load() time — never passing via an unrelated "unknown option" error.
 */
async function assertRejectsBadCoreWasm(systemId, badWasmBytes, label) {
  const mod = await loadContractModule(adapterRelPath(systemId), ["createAdapter"]);
  const validCoreBytes = await loadCoreBytes(systemId);

  // Confirm the adapter actually accepts valid coreWasmBytes first
  const baseline = mod.createAdapter({ coreWasmBytes: validCoreBytes });
  assert.ok(baseline && typeof baseline.load === "function", `${systemId}: valid coreWasmBytes must construct adapter`);

  let adapter = null;
  let threw = null;
  try {
    adapter = mod.createAdapter({ coreWasmBytes: badWasmBytes });
  } catch (err) {
    threw = err;
  }

  if (threw) {
    assert.doesNotMatch(
      String(threw.message || threw),
      /unknown.*option/i,
      `${systemId}: rejected ${label} because of unknown option rather than WASM validation`,
    );
    return;
  }

  const romBytes = loadFixtureBytes(POSITIVE_FIXTURES[systemId]);
  const loadRes = adapter.load(romBytes);
  assert.equal(
    loadRes?.ok,
    false,
    `${systemId}: expected ${label} to be rejected at createAdapter() or load(), but load() succeeded`,
  );
  assert.equal(
    adapter.getDiagnostics().loaded,
    false,
    `${systemId}: adapter must remain unloaded after rejecting ${label}`,
  );
}

async function assertAtomicRestoreRejections(systemId) {
  const adapter = await createWasmBackedAdapter(systemId);
  const romBytes = loadFixtureBytes(POSITIVE_FIXTURES[systemId]);
  const loadRes = adapter.load(romBytes);
  assert.equal(loadRes.ok, true, `${systemId}: load failed: ${loadRes.code ?? loadRes.reason}`);
  adapter.runFrame();
  adapter.runFrame();

  const snap = adapter.snapshot();
  assert.ok(snap && typeof snap === "object", `${systemId}: snapshot() must return object`);
  if ("ok" in snap) {
    assert.equal(snap.ok, true, `${systemId}: snapshot() failed: ${snap.code ?? snap.reason ?? "unknown"}`);
  }
  const validSnap = snap.envelope ?? snap;
  assert.ok(validSnap && typeof validSnap === "object", `${systemId}: snapshot envelope missing`);
  assert.equal(validSnap.schema, "id.vm-save/v1", `${systemId}: snapshot schema must be id.vm-save/v1`);
  const fpBefore = captureOutputFingerprint(adapter);
  const frameCountBefore = adapter.getDiagnostics().frameCount;

  // 1. Wrong systemId envelope
  const wrongSystem = structuredClone(validSnap);
  wrongSystem.systemId = systemId === "nes" ? "genesis" : "nes";
  const r1 = adapter.restore(wrongSystem);
  assert.equal(r1?.ok, false, `${systemId}: must reject wrong-system restore envelope`);

  // 2. Unknown future stateVersion envelope
  const futureVersion = structuredClone(validSnap);
  futureVersion.stateVersion = 99999;
  const r2 = adapter.restore(futureVersion);
  assert.equal(r2?.ok, false, `${systemId}: must reject future stateVersion restore envelope`);

  // 3. Tampered sha256 digest envelope
  const tamperedDigest = structuredClone(validSnap);
  tamperedDigest.sha256 = "0".repeat(64);
  const r3 = adapter.restore(tamperedDigest);
  assert.equal(r3?.ok, false, `${systemId}: must reject mismatched sha256 restore envelope`);

  // Verify live VM state was NOT mutated by any failed restore
  assert.equal(adapter.getDiagnostics().loaded, true, `${systemId}: must remain loaded after rejected restores`);
  assert.equal(
    adapter.getDiagnostics().frameCount,
    frameCountBefore,
    `${systemId}: frameCount must remain unchanged after rejected restores`,
  );
  assert.equal(
    captureOutputFingerprint(adapter),
    fpBefore,
    `${systemId}: live framebuffer/output must remain unchanged after rejected restores`,
  );
}

function stripJsComments(src) {
  return src
    .replace(/\/\*[\s\S]*?\*\//g, "")
    .replace(/(^|[^:\\])\/\/.*$/gm, "$1");
}

// ===========================================================================
// F10: Genesis Boundary & Negative Cases (5 tests)
// ===========================================================================

test("F10-B1: Genesis rejects empty.md and truncated.md ROM fixtures fail-closed (oracle: F10 Genesis ROM size validation)", async () => {
  const adapter = await createWasmBackedAdapter("genesis");
  for (const fixture of ["genesis/empty.md", "genesis/truncated.md"]) {
    const bytes = loadFixtureBytes(fixture);
    const val = adapter.validate(bytes);
    assert.equal(val.ok, false, `Genesis validate(${fixture}) must fail closed`);
    const loadRes = adapter.load(bytes);
    assert.equal(loadRes.ok, false, `Genesis load(${fixture}) must fail closed`);
    assert.equal(adapter.getDiagnostics().loaded, false);
  }
});

test("F10-B2: Genesis rejects bad-magic.md with bad_magic error (oracle: F10 Sega header magic enforcement)", async () => {
  const adapter = await createWasmBackedAdapter("genesis");
  const badMagic = loadFixtureBytes("genesis/bad-magic.md");
  const val = adapter.validate(badMagic);
  assert.equal(val.ok, false, "Genesis must reject bad-magic.md");
  assert.equal(val.code, "bad_magic", `Expected bad_magic code, got ${val.code}`);
  const loadRes = adapter.load(badMagic);
  assert.equal(loadRes.ok, false, "Genesis load(bad-magic.md) must fail closed");
});

test("F10-B3: Genesis rejects bad-import.wasm, start-section.wasm, and oversized-mem.wasm core binaries (oracle: Contract #2 WASM security gate)", async () => {
  await assertRejectsBadCoreWasm("genesis", loadFixtureBytes("genesis/bad-import.wasm"), "genesis/bad-import.wasm");
  await assertRejectsBadCoreWasm("genesis", loadFixtureBytes("genesis/start-section.wasm"), "genesis/start-section.wasm");
  await assertRejectsBadCoreWasm("genesis", loadFixtureBytes("genesis/oversized-mem.wasm"), "genesis/oversized-mem.wasm");
});

test("F10-B4: Genesis readMemory safely clamps negative, out-of-bounds, and zero-length reads without throwing (oracle: Contract #4 memory bounds safety)", async () => {
  const adapter = await createWasmBackedAdapter("genesis");
  const loadRes = adapter.load(loadFixtureBytes(POSITIVE_FIXTURES.genesis));
  assert.equal(loadRes.ok, true);
  adapter.runFrame();

  const neg = adapter.readMemory(-1, 16);
  assert.ok(neg instanceof Uint8Array, "readMemory(-1, 16) must return Uint8Array without throwing");

  const oob = adapter.readMemory(99_999_999, 16);
  assert.ok(oob instanceof Uint8Array, "readMemory(99999999, 16) must return Uint8Array without throwing");
  assert.equal(oob.length, 0, "out-of-bounds readMemory should return empty Uint8Array");

  const zero = adapter.readMemory(0, 0);
  assert.ok(zero instanceof Uint8Array && zero.length === 0, "zero-length readMemory should return empty Uint8Array");
});

test("F10-B5: Genesis rejects wrong-system and future-stateVersion restore envelopes atomically without mutating live state (oracle: Contract #3 id.vm-save/v1 atomic restore)", async () => {
  await assertAtomicRestoreRejections("genesis");
});

// ===========================================================================
// F11: Wave 1 + chip8 Boundary & Negative Cases (6 tests)
// ===========================================================================

test("F11-B1: Wave 1 and chip8 adapters reject buildBadImportWasm() with forbidden section 2 import (oracle: Contract #2 zero-import enforcement)", async () => {
  const badWasm = buildBadImportWasm();
  for (const sys of [...WAVE1_SYSTEMS, "chip8"]) {
    await assertRejectsBadCoreWasm(sys, badWasm, "buildBadImportWasm()");
  }
});

test("F11-B2: Wave 1 and chip8 adapters reject buildStartSectionWasm() with forbidden section 8 start function (oracle: Contract #2 no-start-section enforcement)", async () => {
  const badWasm = buildStartSectionWasm();
  for (const sys of [...WAVE1_SYSTEMS, "chip8"]) {
    await assertRejectsBadCoreWasm(sys, badWasm, "buildStartSectionWasm()");
  }
});

test("F11-B3: Wave 1 and chip8 adapters reject buildOversizedMemoryWasm() and buildUnboundedMemoryWasm() (oracle: Contract #2 bounded linear memory enforcement)", async () => {
  const oversized = buildOversizedMemoryWasm(2048);
  const unbounded = buildUnboundedMemoryWasm();
  for (const sys of [...WAVE1_SYSTEMS, "chip8"]) {
    await assertRejectsBadCoreWasm(sys, oversized, "buildOversizedMemoryWasm(2048)");
    await assertRejectsBadCoreWasm(sys, unbounded, "buildUnboundedMemoryWasm()");
  }
});

test("F11-B4: Wave 1 and chip8 adapters reject buildTruncatedWasm() cleanly without crashing (oracle: Contract #2 truncated WASM fail-closed)", async () => {
  const truncated = buildTruncatedWasm();
  for (const sys of [...WAVE1_SYSTEMS, "chip8"]) {
    await assertRejectsBadCoreWasm(sys, truncated, "buildTruncatedWasm()");
  }
});

test("F11-B5: Wave 1 adapters reject tampered, wrong-system, and future-stateVersion restore() envelopes atomically without mutating live VM state (oracle: Contract #3 id.vm-save/v1 atomic restore)", async () => {
  for (const sys of WAVE1_SYSTEMS) {
    await assertAtomicRestoreRejections(sys);
  }
});

test("F11-B6: Wave 1 infinite-loop and deny-probe ROMs halt boundedly via fuel exhaustion without hanging (oracle: F11 bounded fuel metering)", async () => {
  const loopFixtures = [
    ["uxn", "uxn/infinite-loop.rom"],
    ["uxn", "uxn/deny-probe.rom"],
    ["vircon32", "vircon32/infinite-loop.v32"],
    ["zmachine", "zmachine/infinite-loop.z3"],
    ["glulx", "glulx/infinite-loop.ulx"],
  ];

  for (const [sys, fixture] of loopFixtures) {
    const adapter = await createWasmBackedAdapter(sys);
    const bytes = loadFixtureBytes(fixture);
    const start = performance.now();
    const loadRes = adapter.load(bytes);
    if (loadRes.ok) {
      adapter.runFrame();
    }
    const elapsedMs = performance.now() - start;
    assert.ok(
      elapsedMs < 2000,
      `${sys} (${fixture}): bounded fuel execution took ${elapsedMs.toFixed(1)}ms (>2000ms hang risk)`,
    );
  }
});

// ===========================================================================
// F12: Sandbox Hygiene, Diagnostics & Lifecycle Boundaries (5 tests)
// ===========================================================================

test("F12-B1: Sandbox hygiene static check across all 11 rewritten adapters and chip8 forbids ambient Node/eval/network/clock/RNG APIs (oracle: F12 adapter sandbox policy)", async () => {
  const forbiddenPatterns = [
    { label: "node: specifier", re: /["'`]node:/ },
    { label: "eval()", re: /\beval\s*\(/ },
    { label: "new Function()", re: /\bnew\s+Function\s*\(/ },
    { label: "fetch()", re: /\bfetch\s*\(/ },
    { label: "Math.random()", re: /\bMath\.random\s*\(/ },
    { label: "Date.now()", re: /\bDate\.now\s*\(/ },
    { label: "process.*", re: /\bprocess\./ },
  ];

  const targets = [...ALL_11_REWRITTEN_SYSTEMS, "chip8"];
  for (const sys of targets) {
    const raw = await readExplorerFile(adapterRelPath(sys));
    const code = stripJsComments(raw);
    for (const { label, re } of forbiddenPatterns) {
      assert.doesNotMatch(
        code,
        re,
        `${adapterRelPath(sys)} violates sandbox hygiene by using forbidden ${label}`,
      );
    }
  }
});

test("F12-B2: getDiagnostics() across all 11 rewritten adapters and chip8 adheres strictly to ALLOWED_DIAGNOSTIC_KEYS with zero leaked debug fields (oracle: Contract #3 privacy-safe diagnostics allowlist)", async () => {
  const { ALLOWED_DIAGNOSTIC_KEYS, validateDiagnostics } = await loadContractModule(
    "platforms/adapter-contract.mjs",
    ["ALLOWED_DIAGNOSTIC_KEYS", "validateDiagnostics"],
  );
  const allowSet = new Set(ALLOWED_DIAGNOSTIC_KEYS);

  const targets = [...ALL_11_REWRITTEN_SYSTEMS, "chip8"];
  for (const sys of targets) {
    const adapter = await createWasmBackedAdapter(sys);
    const loadRes = adapter.load(loadFixtureBytes(POSITIVE_FIXTURES[sys]));
    assert.equal(loadRes.ok, true, `${sys}: load failed`);
    adapter.runFrame();

    const diag = adapter.getDiagnostics();
    const res = validateDiagnostics(diag);
    assert.equal(res.ok, true, `${sys}: validateDiagnostics failed: ${res.errors?.join("; ")}`);
    for (const key of Object.keys(diag)) {
      assert.equal(
        allowSet.has(key),
        true,
        `${sys}: getDiagnostics() leaked non-allowlisted key "${key}"`,
      );
    }
  }
});

test("F12-B3: readMemory(-1, 16) and readMemory(99999999, 16) never throw on any rewritten adapter or chip8 (oracle: Contract #4 memory read clamping)", async () => {
  const targets = [...ALL_11_REWRITTEN_SYSTEMS, "chip8"];
  for (const sys of targets) {
    const adapter = await createWasmBackedAdapter(sys);
    const loadRes = adapter.load(loadFixtureBytes(POSITIVE_FIXTURES[sys]));
    assert.equal(loadRes.ok, true, `${sys}: load failed`);
    adapter.runFrame();

    assert.equal(typeof adapter.readMemory, "function", `${sys}: missing readMemory()`);
    const neg = adapter.readMemory(-1, 16);
    assert.ok(neg instanceof Uint8Array, `${sys}: readMemory(-1, 16) must return Uint8Array`);
    const oob = adapter.readMemory(99_999_999, 16);
    assert.ok(oob instanceof Uint8Array, `${sys}: readMemory(99999999, 16) must return Uint8Array`);
  }
});

test("F12-B4: createAdapter({ systemId: 'wrong-sys' }) throws across all 11 rewritten adapters and chip8 (oracle: Contract #3 strict systemId factory validation)", async () => {
  const targets = [...ALL_11_REWRITTEN_SYSTEMS, "chip8"];
  for (const sys of targets) {
    const mod = await loadContractModule(adapterRelPath(sys), ["createAdapter"]);
    assert.throws(
      () => mod.createAdapter({ systemId: "wrong-sys" }),
      `${sys}: createAdapter({ systemId: "wrong-sys" }) must throw`,
    );
  }
});

test("F12-B5: step() and runFrame() called before load() fail closed cleanly without throwing uncaught exceptions (oracle: Contract #3 unloaded fail-closed lifecycle)", async () => {
  const targets = [...ALL_11_REWRITTEN_SYSTEMS, "chip8"];
  for (const sys of targets) {
    const adapter = await createWasmBackedAdapter(sys);
    assert.equal(adapter.getDiagnostics().loaded, false, `${sys}: new adapter must start unloaded`);

    const stepRes = adapter.step(1);
    if (stepRes && typeof stepRes === "object" && "ok" in stepRes) {
      assert.equal(stepRes.ok, false, `${sys}: step() before load() must report ok: false`);
    }

    const frameRes = adapter.runFrame();
    if (frameRes && typeof frameRes === "object" && "ok" in frameRes) {
      assert.equal(frameRes.ok, false, `${sys}: runFrame() before load() must report ok: false`);
    }

    assert.equal(adapter.getDiagnostics().loaded, false, `${sys}: must remain unloaded after pre-load calls`);
  }
});

// ===========================================================================
// F13: Wave 2 Boundary & Negative Cases (5 tests)
// ===========================================================================

test("F13-B1: Wave 2 adapters (zzt, makecode-arcade, lowres-nx) reject buildBadImportWasm() (oracle: Contract #2 zero-import enforcement)", async () => {
  const badWasm = buildBadImportWasm();
  for (const sys of WAVE2_SYSTEMS) {
    await assertRejectsBadCoreWasm(sys, badWasm, "buildBadImportWasm()");
  }
});

test("F13-B2: Wave 2 adapters reject buildStartSectionWasm() (oracle: Contract #2 no-start-section enforcement)", async () => {
  const badWasm = buildStartSectionWasm();
  for (const sys of WAVE2_SYSTEMS) {
    await assertRejectsBadCoreWasm(sys, badWasm, "buildStartSectionWasm()");
  }
});

test("F13-B3: Wave 2 adapters reject buildOversizedMemoryWasm() and buildUnboundedMemoryWasm() (oracle: Contract #2 bounded memory enforcement)", async () => {
  const oversized = buildOversizedMemoryWasm(2048);
  const unbounded = buildUnboundedMemoryWasm();
  for (const sys of WAVE2_SYSTEMS) {
    await assertRejectsBadCoreWasm(sys, oversized, "buildOversizedMemoryWasm(2048)");
    await assertRejectsBadCoreWasm(sys, unbounded, "buildUnboundedMemoryWasm()");
  }
});

test("F13-B4: Wave 2 adapters reject malformed and adversarial cartridges (oracle: F13 cartridge validation fail-closed)", async () => {
  const cases = [
    ["zzt", loadFixtureBytes("zzt/bad-magic.zzt"), "zzt/bad-magic.zzt"],
    ["zzt", loadFixtureBytes("zzt/truncated.zzt"), "zzt/truncated.zzt"],
    ["makecode-arcade", loadFixtureBytes("makecode-arcade/bad-schema.mkcd"), "makecode-arcade/bad-schema.mkcd"],
    ["makecode-arcade", loadFixtureBytes("makecode-arcade/proto-pollution.mkcd"), "makecode-arcade/proto-pollution.mkcd"],
    ["lowres-nx", new Uint8Array(0), "empty lowres-nx"],
    ["lowres-nx", loadFixtureBytes("lowres-nx/binary-null.nx"), "lowres-nx/binary-null.nx"],
  ];

  for (const [sys, bytes, label] of cases) {
    const adapter = await createWasmBackedAdapter(sys);
    const val = adapter.validate(bytes);
    assert.equal(val.ok, false, `${sys}: validate(${label}) must fail closed`);
    const loadRes = adapter.load(bytes);
    assert.equal(loadRes.ok, false, `${sys}: load(${label}) must fail closed`);
    assert.equal(adapter.getDiagnostics().loaded, false, `${sys}: must remain unloaded after ${label}`);
  }
});

test("F13-B5: Wave 2 adapters reject wrong-system and future-version restore() envelopes atomically without mutating live state (oracle: Contract #3 id.vm-save/v1 atomic restore)", async () => {
  for (const sys of WAVE2_SYSTEMS) {
    await assertAtomicRestoreRejections(sys);
  }
});

// ===========================================================================
// F14: Wave 3 Boundary & Negative Cases (5 tests)
// ===========================================================================

test("F14-B1: Wave 3 adapters (tic80, pico8, liko12, pyxel) reject buildBadImportWasm() (oracle: Contract #2 zero-import enforcement)", async () => {
  const badWasm = buildBadImportWasm();
  for (const sys of WAVE3_SYSTEMS) {
    await assertRejectsBadCoreWasm(sys, badWasm, "buildBadImportWasm()");
  }
});

test("F14-B2: Wave 3 adapters reject buildStartSectionWasm() (oracle: Contract #2 no-start-section enforcement)", async () => {
  const badWasm = buildStartSectionWasm();
  for (const sys of WAVE3_SYSTEMS) {
    await assertRejectsBadCoreWasm(sys, badWasm, "buildStartSectionWasm()");
  }
});

test("F14-B3: Wave 3 adapters reject buildOversizedMemoryWasm() and buildUnboundedMemoryWasm() (oracle: Contract #2 bounded memory enforcement)", async () => {
  const oversized = buildOversizedMemoryWasm(2048);
  const unbounded = buildUnboundedMemoryWasm();
  for (const sys of WAVE3_SYSTEMS) {
    await assertRejectsBadCoreWasm(sys, oversized, "buildOversizedMemoryWasm(2048)");
    await assertRejectsBadCoreWasm(sys, unbounded, "buildUnboundedMemoryWasm()");
  }
});

test("F14-B4: Wave 3 adapters reject corrupted, truncated, and empty cartridges including invalid ZIP in pyxel (oracle: F14 cartridge validation fail-closed)", async () => {
  const cases = [
    ["tic80", new Uint8Array(0), "empty tic80"],
    ["tic80", loadFixtureBytes("tic80/truncated.tic"), "tic80/truncated.tic"],
    ["tic80", loadFixtureBytes("tic80/bad-script-lang.tic"), "tic80/bad-script-lang.tic"],
    ["pico8", new Uint8Array(0), "empty pico8"],
    ["pico8", loadFixtureBytes("pico8/bad-header.p8"), "pico8/bad-header.p8"],
    ["liko12", new Uint8Array(0), "empty liko12"],
    ["liko12", loadFixtureBytes("liko12/bad-magic.lk12"), "liko12/bad-magic.lk12"],
    ["liko12", loadFixtureBytes("liko12/luajit-bytecode.lk12"), "liko12/luajit-bytecode.lk12"],
    ["pyxel", new Uint8Array(0), "empty pyxel"],
    ["pyxel", loadFixtureBytes("pyxel/corrupt.pyxapp"), "pyxel/corrupt.pyxapp"],
    ["pyxel", new TextEncoder().encode("not-a-zip-archive"), "invalid ZIP bytes in pyxel"],
  ];

  for (const [sys, bytes, label] of cases) {
    const adapter = await createWasmBackedAdapter(sys);
    const val = adapter.validate(bytes);
    assert.equal(val.ok, false, `${sys}: validate(${label}) must fail closed`);
    const loadRes = adapter.load(bytes);
    assert.equal(loadRes.ok, false, `${sys}: load(${label}) must fail closed`);
    assert.equal(adapter.getDiagnostics().loaded, false, `${sys}: must remain unloaded after ${label}`);
  }
});

test("F14-B5: Wave 3 bounded fuel/step execution halts infinite-loop cartridges cleanly without hanging (oracle: F14 bounded Lua/Python execution fuel limit)", async () => {
  const loopCases = [
    ["tic80", loadFixtureBytes("tic80/infinite-loop.tic"), "tic80/infinite-loop.tic"],
    ["pico8", loadFixtureBytes("pico8/infinite-loop.p8"), "pico8/infinite-loop.p8"],
  ];

  for (const [sys, bytes, label] of loopCases) {
    const adapter = await createWasmBackedAdapter(sys);
    const start = performance.now();
    const loadRes = adapter.load(bytes);
    if (loadRes.ok) {
      adapter.runFrame();
    }
    const elapsedMs = performance.now() - start;
    assert.ok(
      elapsedMs < 2000,
      `${sys} (${label}): bounded fuel execution took ${elapsedMs.toFixed(1)}ms (>2000ms hang risk)`,
    );
  }
});
