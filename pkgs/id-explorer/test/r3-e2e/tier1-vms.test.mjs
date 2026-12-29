// Round 3 E2E — Tier 1: Feature Coverage for VM WASM ABI, Fixtures & Benchmarks (F10–F14).
// Opaque-box requirement-driven tests against Contract #2 (Zig->wasm32-freestanding ABI),
// Contract #3 (adapter-contract.mjs), and Contract #4 (live debugger inspection).

import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";

import {
  ALL_11_REWRITTEN_SYSTEMS,
  CHIP8_FAMILY,
  NATIVE_WASM_SYSTEMS,
  POSITIVE_FIXTURES,
  REPO_ROOT,
  WAVE1_SYSTEMS,
  WAVE2_SYSTEMS,
  WAVE3_SYSTEMS,
  fileExists,
  inspectWasmBinary,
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
  superchip: "platforms/fixtures/chip8/core/chip8_core.wasm",
  xochip: "platforms/fixtures/chip8/core/chip8_core.wasm",
  zzt: "platforms/fixtures/zzt/core/zzt_core.wasm",
  "makecode-arcade": "platforms/fixtures/makecode-arcade/core/makecode_arcade_core.wasm",
  "lowres-nx": "platforms/fixtures/lowres-nx/core/lowres_nx_core.wasm",
  tic80: "platforms/fixtures/tic80/core/tic80_core.wasm",
  pico8: "platforms/fixtures/pico8/core/pico8_core.wasm",
  liko12: "platforms/fixtures/liko12/core/liko12_core.wasm",
  pyxel: "platforms/fixtures/pyxel/core/pyxel_core.wasm",
});

const CORE_ZIG_REL = Object.freeze({
  zzt: "platforms/fixtures/zzt/core/zzt_core.zig",
  "makecode-arcade": "platforms/fixtures/makecode-arcade/core/makecode_arcade_core.zig",
  "lowres-nx": "platforms/fixtures/lowres-nx/core/lowres_nx_core.zig",
  tic80: "platforms/fixtures/tic80/core/tic80_core.zig",
  pico8: "platforms/fixtures/pico8/core/pico8_core.zig",
  liko12: "platforms/fixtures/liko12/core/liko12_core.zig",
  pyxel: "platforms/fixtures/pyxel/core/pyxel_core.zig",
});

function adapterRelPath(systemId) {
  if (systemId === "superchip" || systemId === "xochip") {
    return "platforms/adapters/chip8.mjs";
  }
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
  const opts = { coreWasmBytes };
  if (systemId === "superchip" || systemId === "xochip") {
    opts.profileId = systemId;
  }
  return mod.createAdapter(opts);
}

function advanceVm(adapter, count = 4) {
  const desc = adapter.describe();
  const stepMode = desc.capabilities?.stepMode;
  for (let i = 0; i < count; i += 1) {
    if (stepMode === "turn") {
      adapter.runFrame();
    } else {
      adapter.runFrame();
    }
  }
}

function assertContract4DebugSurface(adapter, systemId) {
  assert.equal(
    typeof adapter.getDebugState,
    "function",
    `${systemId}: missing Contract #4 getDebugState()`,
  );
  assert.equal(
    typeof adapter.readMemory,
    "function",
    `${systemId}: missing Contract #4 readMemory(offset, len)`,
  );
  assert.equal(
    typeof adapter.getVramSnapshot,
    "function",
    `${systemId}: missing Contract #4 getVramSnapshot()`,
  );

  const debugState = adapter.getDebugState();
  assert.ok(debugState && typeof debugState === "object", `${systemId}: getDebugState() must return object`);
  assert.equal(
    Number.isInteger(debugState.memorySize) && debugState.memorySize > 0,
    true,
    `${systemId}: getDebugState().memorySize must be a positive integer, got ${debugState.memorySize}`,
  );

  const mem = adapter.readMemory(0, 16);
  assert.ok(mem instanceof Uint8Array, `${systemId}: readMemory(0, 16) must return Uint8Array`);
  assert.ok(mem.length > 0 && mem.length <= 16, `${systemId}: readMemory(0, 16) returned ${mem.length} bytes`);

  const vram = adapter.getVramSnapshot();
  assert.ok(vram && typeof vram === "object", `${systemId}: getVramSnapshot() must return object`);
  assert.equal(
    Number.isInteger(vram.width) && vram.width > 0,
    true,
    `${systemId}: getVramSnapshot().width must be positive integer`,
  );
  assert.equal(
    Number.isInteger(vram.height) && vram.height > 0,
    true,
    `${systemId}: getVramSnapshot().height must be positive integer`,
  );
  assert.ok(
    vram.pixels && typeof vram.pixels.byteLength === "number" && vram.pixels.byteLength > 0,
    `${systemId}: getVramSnapshot().pixels must be non-empty typed array`,
  );
}

function captureOutputFingerprint(adapter) {
  const frame = adapter.getFrame();
  assert.ok(frame && typeof frame === "object", "getFrame() must return an object");
  const parts = [];
  if (frame.rgba instanceof Uint8Array) {
    parts.push(`rgba:${sha256Hex(frame.rgba)}`);
  } else if (frame.pixels instanceof Uint8Array) {
    parts.push(`pixels:${sha256Hex(frame.pixels)}`);
  }
  if (typeof frame.text === "string") {
    parts.push(`text:${sha256Hex(frame.text)}`);
  }
  if (Array.isArray(frame.lines)) {
    parts.push(`lines:${sha256Hex(frame.lines.join("\n"))}`);
  }
  assert.ok(parts.length > 0, "getFrame() must expose rgba/pixels or text/lines output");
  return parts.join("|");
}

function assertSnapshotRestoreAndReset(adapter, systemId) {
  const snap = adapter.snapshot();
  assert.ok(snap && typeof snap === "object", `${systemId}: snapshot() must return object`);
  if ("ok" in snap) {
    assert.equal(snap.ok, true, `${systemId}: snapshot() failed: ${snap.code ?? snap.reason ?? "unknown"}`);
  }
  const envelope = snap.envelope ?? snap;
  assert.ok(envelope && typeof envelope === "object", `${systemId}: snapshot envelope missing`);
  assert.equal(envelope.schema, "id.vm-save/v1", `${systemId}: snapshot schema must be id.vm-save/v1`);
  const isChip8Profile = systemId === "superchip" || systemId === "xochip";
  assert.equal(
    envelope.systemId,
    isChip8Profile ? "chip8" : systemId,
    `${systemId}: snapshot systemId mismatch`,
  );
  if (isChip8Profile) {
    assert.equal(envelope.profileId, systemId, `${systemId}: snapshot profileId mismatch`);
  }

  const fpBefore = captureOutputFingerprint(adapter);
  advanceVm(adapter, 5);
  const restoreRes = adapter.restore(envelope);
  assert.equal(
    restoreRes?.ok,
    true,
    `${systemId}: restore(envelope) failed: ${restoreRes?.code ?? restoreRes?.reason ?? "unknown"}`,
  );
  const fpAfterRestore = captureOutputFingerprint(adapter);
  assert.equal(
    fpAfterRestore,
    fpBefore,
    `${systemId}: framebuffer/output after restore() must match snapshot point`,
  );

  const resetRes = adapter.resetSameRom();
  assert.equal(
    resetRes?.ok,
    true,
    `${systemId}: resetSameRom() failed: ${resetRes?.code ?? resetRes?.reason ?? "unknown"}`,
  );
  assert.equal(adapter.getDiagnostics().loaded, true, `${systemId}: must remain loaded after resetSameRom()`);
}

function extractCoreWasmPathsBlock(systemSrc) {
  const match = systemSrc.match(/const\s+CORE_WASM_PATHS\s*=\s*Object\.freeze\(\{([\s\S]*?)\}\);/);
  assert.ok(match, "Expected CORE_WASM_PATHS = Object.freeze({...}) in system/system.mjs");
  return match[1];
}

// ===========================================================================
// F10: Fix Pre-Existing genesis.test.mjs .md Fixture Defect (5 tests)
// ===========================================================================

test("F10.1: .gitattributes declares binary rule for Genesis .md ROM fixtures (oracle: F10 gitattributes binary protection)", () => {
  const gitattributesPath = resolve(REPO_ROOT, ".gitattributes");
  const content = readFileSync(gitattributesPath, "utf8");
  const lines = content
    .split(/\r?\n/)
    .map((l) => l.trim())
    .filter((l) => l && !l.startsWith("#"));

  const matchingLine = lines.find(
    (line) =>
      line.includes("platforms/fixtures/genesis/") &&
      line.includes("*.md") &&
      (/(?:^|\s)binary(?:\s|$)/.test(line) || /(?:^|\s)-text(?:\s|$)/.test(line)),
  );
  assert.ok(
    matchingLine,
    `Expected .gitattributes to declare a binary or -text rule for platforms/fixtures/genesis/*.md`,
  );
});

test("F10.2: Genesis homebrew.md SHA-256 and byte length match manifest.json (oracle: F10 manifest integrity 29de582b...)", async () => {
  const EXPECTED_SHA256 = "29de582b5a8bb449fc90faa8bf36a697a13dce0a3c7c9c8c5f482fcc98a40872";
  const romBytes = loadFixtureBytes(POSITIVE_FIXTURES.genesis);
  const manifestRaw = await readExplorerFile("platforms/fixtures/genesis/manifest.json");
  const manifest = JSON.parse(manifestRaw);

  assert.equal(Array.isArray(manifest) && manifest.length >= 1, true, "genesis manifest.json must be non-empty array");
  const entry = manifest.find((m) => m.cartridgeId === "genesis/homebrew-beacon") ?? manifest[0];
  assert.equal(entry.sha256, EXPECTED_SHA256, "manifest.json sha256 must match canonical Genesis fixture digest");
  assert.equal(sha256Hex(romBytes), EXPECTED_SHA256, "homebrew.md on-disk SHA-256 must match manifest (no CRLF corruption)");
  assert.equal(romBytes.length, entry.sizeBytes, "homebrew.md byte length must match manifest sizeBytes");
});

test("F10.3: Genesis adapter validates homebrew.md, loads coreWasmBytes, and runs frames at browser-wasm-sync (oracle: F10 genesis adapter execution)", async () => {
  const romBytes = loadFixtureBytes(POSITIVE_FIXTURES.genesis);
  const adapter = await createWasmBackedAdapter("genesis");

  const val = adapter.validate(romBytes);
  assert.equal(val.ok, true, `Genesis validate(homebrew.md) failed: ${val.code ?? val.reason}`);

  const loadRes = adapter.load(romBytes);
  assert.equal(loadRes.ok, true, `Genesis load(homebrew.md) failed: ${loadRes.code ?? loadRes.reason}`);

  advanceVm(adapter, 5);
  const diag = adapter.getDiagnostics();
  assert.equal(diag.executionTier, "browser-wasm-sync");
  assert.equal(diag.loaded, true);
  assert.ok(diag.frameCount >= 5, `Expected frameCount >= 5, got ${diag.frameCount}`);

  const frame = adapter.getFrame();
  assert.ok(frame.rgba instanceof Uint8Array, "Genesis getFrame().rgba must be Uint8Array");
  assert.equal(frame.rgba.length, 320 * 224 * 4, "Genesis framebuffer must be 320x224 RGBA");
});

test("F10.4: genesis_core.wasm passes independent W3C WASM ABI v1 inspection (oracle: Contract #2 zero-import bounded memory plaza_abi_version=1)", async () => {
  const coreBytes = await loadCoreBytes("genesis");
  const report = inspectWasmBinary(coreBytes);
  assert.equal(report.ok, true, `genesis_core.wasm failed W3C ABI inspection: ${report.errors.join("; ")}`);
  assert.equal(report.imports.length, 0);
  assert.equal(report.abiVersion, 1);
  assert.ok(report.memory && report.memory.maxPages !== null, "genesis_core.wasm must declare bounded memory");
});

test("F10.5: Genesis adapter satisfies Contract #3 and Contract #4 debugger inspection after running frames (oracle: Contract #3 assertAdapterContract & Contract #4 live debug)", async () => {
  const { assertAdapterContract, validateDiagnostics } = await loadContractModule(
    "platforms/adapter-contract.mjs",
    ["assertAdapterContract", "validateDiagnostics"],
  );
  const adapter = await createWasmBackedAdapter("genesis");
  const loadRes = adapter.load(loadFixtureBytes(POSITIVE_FIXTURES.genesis));
  assert.equal(loadRes.ok, true, `Genesis load failed: ${loadRes.code ?? loadRes.reason}`);
  advanceVm(adapter, 3);

  assertAdapterContract(adapter);
  const diagRes = validateDiagnostics(adapter.getDiagnostics());
  assert.equal(diagRes.ok, true, diagRes.errors?.join("; "));
  assertContract4DebugSurface(adapter, "genesis");
});

// ===========================================================================
// F11: WASM ABI Wave 1 (uxn, vircon32, zmachine, glulx) + chip8_core.zig (6 tests)
// ===========================================================================

test("F11.1: Wave 1 cores (uxn, vircon32, zmachine, glulx) and chip8_core.wasm pass W3C WASM ABI v1 inspection (oracle: Contract #2 zero-import bounded memory plaza_abi_version=1)", async () => {
  const targets = [...WAVE1_SYSTEMS, "chip8"];
  for (const sys of targets) {
    const coreBytes = await loadCoreBytes(sys);
    const report = inspectWasmBinary(coreBytes);
    assert.equal(
      report.ok,
      true,
      `${sys} core WASM failed W3C ABI v1 inspection: ${report.errors.join("; ")}`,
    );
    assert.equal(report.imports.length, 0, `${sys}: expected 0 WASM imports`);
    assert.equal(report.abiVersion, 1, `${sys}: expected plaza_abi_version() === 1`);
    assert.equal(
      report.sections.some((s) => s.id === 2 || s.id === 8),
      false,
      `${sys}: forbidden section 2 (import) or section 8 (start) found`,
    );
    assert.ok(report.memory && report.memory.count === 1 && report.memory.maxPages !== null, `${sys}: must have single bounded memory`);
  }
});

test("F11.2: Wave 1 adapters load coreWasmBytes, report browser-wasm-sync, and pass Contract #3 + diagnostics (oracle: F11 Contract #3 & executionTier honesty)", async () => {
  const { assertAdapterContract, validateDiagnostics } = await loadContractModule(
    "platforms/adapter-contract.mjs",
    ["assertAdapterContract", "validateDiagnostics"],
  );

  for (const sys of WAVE1_SYSTEMS) {
    const adapter = await createWasmBackedAdapter(sys);
    const romBytes = loadFixtureBytes(POSITIVE_FIXTURES[sys]);
    const loadRes = adapter.load(romBytes);
    assert.equal(loadRes.ok, true, `${sys}: load(${POSITIVE_FIXTURES[sys]}) failed: ${loadRes.code ?? loadRes.reason}`);
    advanceVm(adapter, 2);

    assertAdapterContract(adapter);
    const diag = adapter.getDiagnostics();
    const diagRes = validateDiagnostics(diag);
    assert.equal(diagRes.ok, true, `${sys}: diagnostics invalid: ${diagRes.errors?.join("; ")}`);
    assert.equal(
      diag.executionTier,
      "browser-wasm-sync",
      `${sys}: expected executionTier === "browser-wasm-sync", got "${diag.executionTier}"`,
    );
  }
});

test("F11.3: Wave 1 adapters execute positive fixtures deterministically and round-trip snapshot/restore and resetSameRom (oracle: F11 deterministic execution & id.vm-save/v1)", async () => {
  for (const sys of WAVE1_SYSTEMS) {
    const adapter = await createWasmBackedAdapter(sys);
    const romBytes = loadFixtureBytes(POSITIVE_FIXTURES[sys]);
    const loadRes = adapter.load(romBytes);
    assert.equal(loadRes.ok, true, `${sys}: load failed: ${loadRes.code ?? loadRes.reason}`);
    advanceVm(adapter, 3);
    assertSnapshotRestoreAndReset(adapter, sys);
  }
});

test("F11.4: chip8, superchip, and xochip run positive smoke fixtures on default chip8_core.wasm at browser-wasm-sync (oracle: F11 chip8_core.zig multi-profile execution)", async () => {
  const { assertAdapterContract, validateDiagnostics } = await loadContractModule(
    "platforms/adapter-contract.mjs",
    ["assertAdapterContract", "validateDiagnostics"],
  );

  for (const profile of CHIP8_FAMILY) {
    const adapter = await createWasmBackedAdapter(profile);
    const romBytes = loadFixtureBytes(POSITIVE_FIXTURES[profile]);
    const loadRes = adapter.load(romBytes);
    assert.equal(loadRes.ok, true, `${profile}: load(${POSITIVE_FIXTURES[profile]}) failed: ${loadRes.code ?? loadRes.reason}`);

    advanceVm(adapter, 5);
    assertAdapterContract(adapter);
    const diag = adapter.getDiagnostics();
    const diagRes = validateDiagnostics(diag);
    assert.equal(diagRes.ok, true, `${profile}: diagnostics invalid: ${diagRes.errors?.join("; ")}`);
    assert.equal(
      diag.executionTier,
      "browser-wasm-sync",
      `${profile}: expected executionTier === "browser-wasm-sync", got "${diag.executionTier}"`,
    );
    assertContract4DebugSurface(adapter, profile);
    assertSnapshotRestoreAndReset(adapter, profile);
  }
});

test("F11.5: chip8 adapter preserves legacy Roc vmHost bridge parity alongside coreWasmBytes mode (oracle: F11 Game.roc vmHost compatibility)", async () => {
  const chip8Mod = await loadContractModule("platforms/adapters/chip8.mjs", ["createAdapter"]);
  const dispatched = [];
  const state = {
    has_cart: false,
    cart_id: "",
    cart_profile: "chip8",
    cart_rom: "",
    fb_w: 64,
    fb_h: 32,
    pc: 512,
    i: 0,
    sp: 0,
    dt: 0,
    st: 0,
    halted: false,
    error: "",
  };

  const mockVmHost = {
    executionTier: "roc-wasm",
    dispatch(action) {
      dispatched.push(action);
      try {
        const parsed = typeof action === "string" ? JSON.parse(action) : action;
        if (parsed?.kind === "LoadHex") {
          state.has_cart = true;
          state.cart_id = parsed.id;
          state.cart_profile = parsed.profile;
          state.cart_rom = parsed.hex;
          state.pc = 512;
          state.halted = false;
          state.error = "";
        } else if (parsed?.kind === "Step" || parsed?.kind === "Tick") {
          state.pc += 2;
        }
      } catch {
        // Non-JSON command ignored by minimal mock
      }
      return { ok: true };
    },
    records() {
      return JSON.stringify(state);
    },
    snapshot() {
      return JSON.stringify(state);
    },
    restore(raw) {
      Object.assign(state, JSON.parse(raw));
      return { ok: true };
    },
    view() {
      return "";
    },
  };

  const hostAdapter = chip8Mod.createAdapter({ host: mockVmHost });
  const romBytes = loadFixtureBytes(POSITIVE_FIXTURES.chip8);
  const loadRes = hostAdapter.load(romBytes);
  assert.equal(loadRes.ok, true, `vmHost chip8 load failed: ${loadRes.code ?? loadRes.reason}`);
  hostAdapter.step(1);
  assert.ok(dispatched.length >= 2, "vmHost bridge must receive LoadHex and Step dispatched actions");
  assert.equal(hostAdapter.getDiagnostics().loaded, true);
  assert.equal(hostAdapter.getDiagnostics().executionTier, "roc-wasm");
});

test("F11.6: system/system.mjs CORE_WASM_PATHS registers Wave 1 + chip8 family with coreWasmBytes and wasm4/microw8 remain native browser-wasm-sync (oracle: F11 system registry & native WASM rationale)", async () => {
  const systemSrc = await readExplorerFile("system/system.mjs");
  const block = extractCoreWasmPathsBlock(systemSrc);

  for (const sys of [...WAVE1_SYSTEMS, ...CHIP8_FAMILY]) {
    const keyRe = new RegExp(`(?:["']${sys}["']|\\b${sys}\\b)\\s*:\\s*\\{[^}]*optionKey\\s*:\\s*["']coreWasmBytes["']`);
    assert.match(
      block,
      keyRe,
      `CORE_WASM_PATHS in system/system.mjs must register "${sys}" with optionKey: "coreWasmBytes"`,
    );
  }

  for (const nativeSys of NATIVE_WASM_SYSTEMS) {
    const mod = await loadContractModule(adapterRelPath(nativeSys), ["createAdapter"]);
    const adapter = mod.createAdapter();
    const loadRes = adapter.load(loadFixtureBytes(POSITIVE_FIXTURES[nativeSys]));
    assert.equal(loadRes.ok, true, `${nativeSys}: native guest-WASM load failed`);
    adapter.runFrame();
    assert.equal(
      adapter.getDiagnostics().executionTier,
      "browser-wasm-sync",
      `${nativeSys} must remain native guest-WASM at executionTier "browser-wasm-sync"`,
    );
  }
});

// ===========================================================================
// F12: Equal-Shape Parity & Performance Benchmark Harness (5 tests)
// ===========================================================================

test("F12.1: Benchmark harness files vm-benchmark.test.mjs and bench-vms.mjs exist and are valid ESM (oracle: F12 benchmark harness deliverables)", async () => {
  assert.equal(
    fileExists("platforms/test/vm-benchmark.test.mjs"),
    true,
    "Expected platforms/test/vm-benchmark.test.mjs to exist",
  );
  assert.equal(
    fileExists("platforms/scripts/bench-vms.mjs"),
    true,
    "Expected platforms/scripts/bench-vms.mjs to exist",
  );

  const testSrc = await readExplorerFile("platforms/test/vm-benchmark.test.mjs");
  const scriptSrc = await readExplorerFile("platforms/scripts/bench-vms.mjs");
  assert.ok(testSrc.trim().length > 100, "vm-benchmark.test.mjs must be non-trivial ESM");
  assert.ok(scriptSrc.trim().length > 100, "bench-vms.mjs must be non-trivial ESM");
  assert.match(testSrc, /\bimport\b/, "vm-benchmark.test.mjs must be ESM");
  assert.match(scriptSrc, /\bimport\b/, "bench-vms.mjs must be ESM");
});

test("F12.2: All 11 rewritten VMs, chip8, wasm4, and microw8 expose Contract #4 debug snapshots without leaking keys into getDiagnostics() (oracle: F12 Contract #4 parity & diagnostics allowlist)", async () => {
  const { validateDiagnostics } = await loadContractModule(
    "platforms/adapter-contract.mjs",
    ["validateDiagnostics"],
  );

  const wasmBackedTargets = [...ALL_11_REWRITTEN_SYSTEMS, "chip8"];
  for (const sys of wasmBackedTargets) {
    const adapter = await createWasmBackedAdapter(sys);
    const loadRes = adapter.load(loadFixtureBytes(POSITIVE_FIXTURES[sys]));
    assert.equal(loadRes.ok, true, `${sys}: load failed: ${loadRes.code ?? loadRes.reason}`);
    advanceVm(adapter, 2);

    assertContract4DebugSurface(adapter, sys);
    const diag = adapter.getDiagnostics();
    const diagRes = validateDiagnostics(diag);
    assert.equal(diagRes.ok, true, `${sys}: getDiagnostics() leaked disallowed keys: ${diagRes.errors?.join("; ")}`);
  }

  for (const sys of NATIVE_WASM_SYSTEMS) {
    const mod = await loadContractModule(adapterRelPath(sys), ["createAdapter"]);
    const adapter = mod.createAdapter();
    const loadRes = adapter.load(loadFixtureBytes(POSITIVE_FIXTURES[sys]));
    assert.equal(loadRes.ok, true, `${sys}: load failed: ${loadRes.code ?? loadRes.reason}`);
    advanceVm(adapter, 2);

    assertContract4DebugSurface(adapter, sys);
    const diagRes = validateDiagnostics(adapter.getDiagnostics());
    assert.equal(diagRes.ok, true, `${sys}: getDiagnostics() invalid: ${diagRes.errors?.join("; ")}`);
  }
});

test("F12.3: Wave 1 Zig WASM cores produce bit-identical output across repeated deterministic fixture+input runs (oracle: F12 deterministic replay parity)", async () => {
  for (const sys of WAVE1_SYSTEMS) {
    const romBytes = loadFixtureBytes(POSITIVE_FIXTURES[sys]);

    const runOnce = async () => {
      const adapter = await createWasmBackedAdapter(sys);
      const loadRes = adapter.load(romBytes);
      assert.equal(loadRes.ok, true, `${sys}: load failed`);
      const desc = adapter.describe();
      if (desc.capabilities.stepMode === "turn") {
        adapter.runFrame();
        adapter.sendText("look");
        adapter.runFrame();
      } else {
        adapter.runFrame();
        adapter.keyDown("ArrowRight");
        adapter.runFrame();
        adapter.runFrame();
        adapter.keyUp("ArrowRight");
        adapter.runFrame();
      }
      return {
        fp: captureOutputFingerprint(adapter),
        mem: sha256Hex(adapter.readMemory(0, 64)),
      };
    };

    const first = await runOnce();
    const second = await runOnce();
    assert.equal(second.fp, first.fp, `${sys}: repeated run produced non-deterministic frame/text output`);
    assert.equal(second.mem, first.mem, `${sys}: repeated run produced non-deterministic memory state`);
  }
});

test("F12.4: Wave 1 and chip8 Zig WASM cores execute 60 frames/turns within real-time frame budget (oracle: F12 performance throughput budget)", async () => {
  const targets = [...WAVE1_SYSTEMS, "chip8"];
  for (const sys of targets) {
    const adapter = await createWasmBackedAdapter(sys);
    const loadRes = adapter.load(loadFixtureBytes(POSITIVE_FIXTURES[sys]));
    assert.equal(loadRes.ok, true, `${sys}: load failed`);

    // Warm up 2 frames
    advanceVm(adapter, 2);

    const start = performance.now();
    advanceVm(adapter, 60);
    const elapsedMs = performance.now() - start;

    // 60 frames at 60Hz = 1000ms real-time budget; WASM cores must complete well within 1000ms
    assert.ok(
      elapsedMs < 1000,
      `${sys}: 60 frames took ${elapsedMs.toFixed(2)}ms, exceeding 1000ms real-time 60Hz budget`,
    );
  }
});

test("F12.5: Benchmark harness covers all 11 rewritten VMs plus chip8, wasm4, and microw8 (oracle: F12 full VM benchmark coverage)", async () => {
  assert.equal(fileExists("platforms/scripts/bench-vms.mjs"), true, "bench-vms.mjs must exist");
  assert.equal(fileExists("platforms/test/vm-benchmark.test.mjs"), true, "vm-benchmark.test.mjs must exist");

  const combined =
    (await readExplorerFile("platforms/scripts/bench-vms.mjs")) +
    "\n" +
    (await readExplorerFile("platforms/test/vm-benchmark.test.mjs"));

  const requiredSystems = [...ALL_11_REWRITTEN_SYSTEMS, "chip8", ...NATIVE_WASM_SYSTEMS];
  for (const sys of requiredSystems) {
    assert.ok(
      combined.includes(`"${sys}"`) || combined.includes(`'${sys}'`),
      `Benchmark harness must cover system "${sys}"`,
    );
  }
});

// ===========================================================================
// F13: WASM ABI Wave 2: zzt, makecode-arcade, lowres-nx (5 tests)
// ===========================================================================

test("F13.1: Wave 2 cores (zzt, makecode-arcade, lowres-nx) pass independent W3C WASM ABI v1 inspection (oracle: Contract #2 zero-import bounded memory plaza_abi_version=1)", async () => {
  for (const sys of WAVE2_SYSTEMS) {
    const coreBytes = await loadCoreBytes(sys);
    const report = inspectWasmBinary(coreBytes);
    assert.equal(
      report.ok,
      true,
      `${sys} core WASM failed W3C ABI v1 inspection: ${report.errors.join("; ")}`,
    );
    assert.equal(report.imports.length, 0, `${sys}: expected 0 WASM imports`);
    assert.equal(report.abiVersion, 1, `${sys}: expected plaza_abi_version() === 1`);
    assert.equal(
      report.sections.some((s) => s.id === 2 || s.id === 8),
      false,
      `${sys}: forbidden section 2 or 8 found`,
    );
    assert.ok(report.memory && report.memory.count === 1 && report.memory.maxPages !== null, `${sys}: must declare single bounded memory`);
  }
});

test("F13.2: zzt adapter loads zzt_core.wasm + beacon_hall.zzt at browser-wasm-sync and passes Contract #3, #4, and snapshot/restore (oracle: F13 zzt WASM ABI parity)", async () => {
  const { assertAdapterContract, validateDiagnostics } = await loadContractModule(
    "platforms/adapter-contract.mjs",
    ["assertAdapterContract", "validateDiagnostics"],
  );
  const adapter = await createWasmBackedAdapter("zzt");
  const loadRes = adapter.load(loadFixtureBytes(POSITIVE_FIXTURES.zzt));
  assert.equal(loadRes.ok, true, `zzt load failed: ${loadRes.code ?? loadRes.reason}`);
  advanceVm(adapter, 4);

  assertAdapterContract(adapter);
  const diag = adapter.getDiagnostics();
  assert.equal(validateDiagnostics(diag).ok, true);
  assert.equal(diag.executionTier, "browser-wasm-sync");
  assertContract4DebugSurface(adapter, "zzt");
  assertSnapshotRestoreAndReset(adapter, "zzt");
});

test("F13.3: makecode-arcade adapter loads makecode_arcade_core.wasm + sprite_dash.mkcd at browser-wasm-sync and passes Contract #3, #4, and snapshot/restore (oracle: F13 makecode-arcade WASM ABI parity)", async () => {
  const { assertAdapterContract, validateDiagnostics } = await loadContractModule(
    "platforms/adapter-contract.mjs",
    ["assertAdapterContract", "validateDiagnostics"],
  );
  const adapter = await createWasmBackedAdapter("makecode-arcade");
  const loadRes = adapter.load(loadFixtureBytes(POSITIVE_FIXTURES["makecode-arcade"]));
  assert.equal(loadRes.ok, true, `makecode-arcade load failed: ${loadRes.code ?? loadRes.reason}`);
  advanceVm(adapter, 4);

  assertAdapterContract(adapter);
  const diag = adapter.getDiagnostics();
  assert.equal(validateDiagnostics(diag).ok, true);
  assert.equal(diag.executionTier, "browser-wasm-sync");
  assertContract4DebugSurface(adapter, "makecode-arcade");
  assertSnapshotRestoreAndReset(adapter, "makecode-arcade");
});

test("F13.4: lowres-nx adapter loads lowres_nx_core.wasm + starbox.nx at browser-wasm-sync and passes Contract #3, #4, and snapshot/restore (oracle: F13 lowres-nx WASM ABI parity)", async () => {
  const { assertAdapterContract, validateDiagnostics } = await loadContractModule(
    "platforms/adapter-contract.mjs",
    ["assertAdapterContract", "validateDiagnostics"],
  );
  const adapter = await createWasmBackedAdapter("lowres-nx");
  const loadRes = adapter.load(loadFixtureBytes(POSITIVE_FIXTURES["lowres-nx"]));
  assert.equal(loadRes.ok, true, `lowres-nx load failed: ${loadRes.code ?? loadRes.reason}`);
  advanceVm(adapter, 4);

  assertAdapterContract(adapter);
  const diag = adapter.getDiagnostics();
  assert.equal(validateDiagnostics(diag).ok, true);
  assert.equal(diag.executionTier, "browser-wasm-sync");
  assertContract4DebugSurface(adapter, "lowres-nx");
  assertSnapshotRestoreAndReset(adapter, "lowres-nx");
});

test("F13.5: Wave 2 systems are registered in system/system.mjs CORE_WASM_PATHS and Zig core sources exist (oracle: F13 system registration & Zig source presence)", async () => {
  const systemSrc = await readExplorerFile("system/system.mjs");
  const block = extractCoreWasmPathsBlock(systemSrc);

  for (const sys of WAVE2_SYSTEMS) {
    const keyRe = new RegExp(`(?:["']${sys}["']|\\b${sys}\\b)\\s*:\\s*\\{[^}]*optionKey\\s*:\\s*["']coreWasmBytes["']`);
    assert.match(
      block,
      keyRe,
      `CORE_WASM_PATHS in system/system.mjs must register "${sys}" with optionKey: "coreWasmBytes"`,
    );
    const zigRel = CORE_ZIG_REL[sys];
    assert.equal(fileExists(zigRel), true, `Expected Zig core source at ${zigRel}`);
  }
});

// ===========================================================================
// F14: WASM ABI Wave 3: tic80, pico8, liko12 (_shared/lua_subset.zig) + pyxel (6 tests)
// ===========================================================================

test("F14.1: Shared _shared/lua_subset.zig and all 4 Wave 3 cores (tic80, pico8, liko12, pyxel) exist and pass W3C WASM ABI v1 inspection (oracle: F14 Contract #2 shared Lua subset & Pyxel core)", async () => {
  assert.equal(
    fileExists("platforms/fixtures/_shared/lua_subset.zig"),
    true,
    "Expected shared Lua subset engine at platforms/fixtures/_shared/lua_subset.zig",
  );

  for (const sys of WAVE3_SYSTEMS) {
    const coreBytes = await loadCoreBytes(sys);
    const report = inspectWasmBinary(coreBytes);
    assert.equal(
      report.ok,
      true,
      `${sys} core WASM failed W3C ABI v1 inspection: ${report.errors.join("; ")}`,
    );
    assert.equal(report.imports.length, 0, `${sys}: expected 0 WASM imports`);
    assert.equal(report.abiVersion, 1, `${sys}: expected plaza_abi_version() === 1`);
    assert.equal(
      report.sections.some((s) => s.id === 2 || s.id === 8),
      false,
      `${sys}: forbidden section 2 or 8 found`,
    );
    assert.ok(report.memory && report.memory.count === 1 && report.memory.maxPages !== null, `${sys}: must declare single bounded memory`);
  }
});

test("F14.2: tic80 adapter loads tic80_core.wasm + beacon.tic at browser-wasm-sync and passes Contract #3, #4, and snapshot/restore (oracle: F14 tic80 WASM ABI parity)", async () => {
  const { assertAdapterContract, validateDiagnostics } = await loadContractModule(
    "platforms/adapter-contract.mjs",
    ["assertAdapterContract", "validateDiagnostics"],
  );
  const adapter = await createWasmBackedAdapter("tic80");
  const loadRes = adapter.load(loadFixtureBytes(POSITIVE_FIXTURES.tic80));
  assert.equal(loadRes.ok, true, `tic80 load failed: ${loadRes.code ?? loadRes.reason}`);
  advanceVm(adapter, 4);

  assertAdapterContract(adapter);
  const diag = adapter.getDiagnostics();
  assert.equal(validateDiagnostics(diag).ok, true);
  assert.equal(diag.executionTier, "browser-wasm-sync");
  assertContract4DebugSurface(adapter, "tic80");
  assertSnapshotRestoreAndReset(adapter, "tic80");
});

test("F14.3: pico8 adapter loads pico8_core.wasm + beacon.p8 at browser-wasm-sync and passes Contract #3, #4, and snapshot/restore (oracle: F14 pico8 WASM ABI parity)", async () => {
  const { assertAdapterContract, validateDiagnostics } = await loadContractModule(
    "platforms/adapter-contract.mjs",
    ["assertAdapterContract", "validateDiagnostics"],
  );
  const adapter = await createWasmBackedAdapter("pico8");
  const loadRes = adapter.load(loadFixtureBytes(POSITIVE_FIXTURES.pico8));
  assert.equal(loadRes.ok, true, `pico8 load failed: ${loadRes.code ?? loadRes.reason}`);
  advanceVm(adapter, 4);

  assertAdapterContract(adapter);
  const diag = adapter.getDiagnostics();
  assert.equal(validateDiagnostics(diag).ok, true);
  assert.equal(diag.executionTier, "browser-wasm-sync");
  assertContract4DebugSurface(adapter, "pico8");
  assertSnapshotRestoreAndReset(adapter, "pico8");
});

test("F14.4: liko12 adapter loads liko12_core.wasm + scout.lk12 at browser-wasm-sync and passes Contract #3, #4, and snapshot/restore (oracle: F14 liko12 WASM ABI parity)", async () => {
  const { assertAdapterContract, validateDiagnostics } = await loadContractModule(
    "platforms/adapter-contract.mjs",
    ["assertAdapterContract", "validateDiagnostics"],
  );
  const adapter = await createWasmBackedAdapter("liko12");
  const loadRes = adapter.load(loadFixtureBytes(POSITIVE_FIXTURES.liko12));
  assert.equal(loadRes.ok, true, `liko12 load failed: ${loadRes.code ?? loadRes.reason}`);
  advanceVm(adapter, 4);

  assertAdapterContract(adapter);
  const diag = adapter.getDiagnostics();
  assert.equal(validateDiagnostics(diag).ok, true);
  assert.equal(diag.executionTier, "browser-wasm-sync");
  assertContract4DebugSurface(adapter, "liko12");
  assertSnapshotRestoreAndReset(adapter, "liko12");
});

test("F14.5: pyxel adapter loads pyxel_core.wasm + beacon.pyxapp (DEFLATE/ZIP + Python subset) at browser-wasm-sync and passes Contract #3, #4, and snapshot/restore (oracle: F14 pyxel WASM ABI parity)", async () => {
  const { assertAdapterContract, validateDiagnostics } = await loadContractModule(
    "platforms/adapter-contract.mjs",
    ["assertAdapterContract", "validateDiagnostics"],
  );
  const adapter = await createWasmBackedAdapter("pyxel");
  const loadRes = adapter.load(loadFixtureBytes(POSITIVE_FIXTURES.pyxel));
  assert.equal(loadRes.ok, true, `pyxel load failed: ${loadRes.code ?? loadRes.reason}`);
  advanceVm(adapter, 4);

  assertAdapterContract(adapter);
  const diag = adapter.getDiagnostics();
  assert.equal(validateDiagnostics(diag).ok, true);
  assert.equal(diag.executionTier, "browser-wasm-sync");
  assertContract4DebugSurface(adapter, "pyxel");
  assertSnapshotRestoreAndReset(adapter, "pyxel");
});

test("F14.6: Wave 3 systems are registered in system/system.mjs CORE_WASM_PATHS and Zig core sources exist (oracle: F14 system registration & Zig source presence)", async () => {
  const systemSrc = await readExplorerFile("system/system.mjs");
  const block = extractCoreWasmPathsBlock(systemSrc);

  for (const sys of WAVE3_SYSTEMS) {
    const keyRe = new RegExp(`(?:["']${sys}["']|\\b${sys}\\b)\\s*:\\s*\\{[^}]*optionKey\\s*:\\s*["']coreWasmBytes["']`);
    assert.match(
      block,
      keyRe,
      `CORE_WASM_PATHS in system/system.mjs must register "${sys}" with optionKey: "coreWasmBytes"`,
    );
    const zigRel = CORE_ZIG_REL[sys];
    assert.equal(fileExists(zigRel), true, `Expected Zig core source at ${zigRel}`);
  }
});
