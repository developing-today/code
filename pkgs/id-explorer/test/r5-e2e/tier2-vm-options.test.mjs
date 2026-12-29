// Round 5 E2E Tier 2 (Boundary & Corner Cases — BVA): VM Layer & Options 1–4
// Features: F2 (5), F3 (6), F4 (5), F5 (5), F6 (5) = 26 tests.
// Strict opaque-box: binds ONLY to public Interface Contracts in PROJECT.md.

import assert from "node:assert/strict";
import test from "node:test";

import {
  FANTASY_VAR_SYSTEMS,
  POSITIVE_FIXTURES,
  PRE_R5_FB_BASELINES,
  assertRecordedAdapterContract,
  buildBadImportWasm,
  buildStartSectionWasm,
  buildWasm4TelemetryGuest,
  createSyntheticWatchMockAdapter,
  createSystemAdapter,
  getFrameRgba,
  inspectWasmBinary,
  loadContractModule,
  loadFixtureBytes,
  sha256Hex,
  unwrapPbUpsert,
} from "./harness.mjs";

const WATCH_EXPORTS = [
  "resolveWatchDescriptor",
  "validateWatchDescriptor",
  "createWatchEvaluator",
];

const REPLAY_EXPORTS = [
  "createRecordedAdapter",
  "replayVmRecording",
  "encodeVmReplayToRunFrames",
  "decodeRunFramesToVmReplay",
];

const PB_EXPORTS = [
  "buildPersonalBestKey",
  "createPersonalBestEnvelope",
  "validatePersonalBestEnvelope",
  "upsertPersonalBestRecord",
];

// ===========================================================================
// Feature F2 Boundaries (5 tests)
// ===========================================================================

test("F2.T2.1 — NES & GBA readMemory() guards out-of-bounds, negative, zero/NaN, and unloaded calls fail-closed (oracle: Contract #4 memory bounds)", async () => {
  for (const sysId of ["nes", "gba"]) {
    const adapter = await createSystemAdapter(sysId);
    try {
      // Unloaded adapter must return empty Uint8Array(0) without throwing
      const unloaded = adapter.readMemory(0, 16);
      assert.ok(unloaded instanceof Uint8Array && unloaded.length === 0, `${sysId} unloaded readMemory must return Uint8Array(0)`);

      assert.equal((await adapter.load(loadFixtureBytes(POSITIVE_FIXTURES[sysId]))).ok, true);
      adapter.runFrame();

      const dbg = adapter.getDebugState();
      assert.ok(dbg.memorySize < (sysId === "nes" ? 2_097_152 : 4_194_304), `${sysId} must expose guest RAM, not raw WASM heap`);

      for (const [off, len] of [[-1, 16], [0, 0], [0, -8], [Number.NaN, 16], [0xFFFFFFFF, 16], [dbg.memorySize, 16]]) {
        const res = adapter.readMemory(off, len);
        assert.ok(
          res instanceof Uint8Array && res.length === 0,
          `${sysId}.readMemory(${off}, ${len}) must return empty Uint8Array(0), got len=${res?.length}`,
        );
      }
    } finally {
      adapter.dispose?.();
    }
  }
});

test("F2.T2.2 — { coreWasmModule } & { coreWasmBytes } reject forged importing, start-section, and non-Module inputs fail-closed (oracle: W3C WASM ABI v1 security gate)", async () => {
  const badImportMod = new WebAssembly.Module(buildBadImportWasm());
  const startBytes = buildStartSectionWasm();
  const startInspect = inspectWasmBinary(startBytes);
  assert.equal(startInspect.ok, false, "buildStartSectionWasm() must fail W3C WASM inspection");
  assert.ok(
    startInspect.errors.some((e) => /start section/i.test(e)),
    `Expected start section error from inspectWasmBinary, got ${JSON.stringify(startInspect.errors)}`,
  );

  for (const sysId of ["chip8", "nes", "gba", "zzt", "n64"]) {
    const rom = loadFixtureBytes(POSITIVE_FIXTURES[sysId]);
    const forgedCases = [
      ["badImportMod", { useCoreModule: true, extraOpts: { coreWasmModule: badImportMod } }, /import/i, false],
      [
        "startSectionBytes",
        {
          useCoreModule: false,
          extraOpts:
            sysId === "nes"
              ? { coreWasmBytes: startBytes, wasmBytes: startBytes }
              : { coreWasmBytes: startBytes },
        },
        /start/i,
        false,
      ],
      [
        "nonModule",
        { useCoreModule: true, extraOpts: { coreWasmModule: "not-a-wasm-module" } },
        /invalid_input|Uint8Array|WebAssembly\.Module/i,
        true,
      ],
    ];

    for (const [label, opts, expectedPattern, allowTypeError] of forgedCases) {
      let rejected = false;
      let reason = "";
      let adapter = null;
      try {
        adapter = await createSystemAdapter(sysId, opts);
        const loadRes = await adapter.load(rom);
        if (loadRes?.ok === false) {
          rejected = true;
          reason = `${loadRes.code ?? ""} ${loadRes.reason ?? ""}`;
        }
      } catch (err) {
        assert.equal(
          err instanceof ReferenceError,
          false,
          `${sysId} (${label}) threw unexpected ReferenceError: ${err?.message}`,
        );
        if (!allowTypeError) {
          assert.equal(
            err instanceof TypeError,
            false,
            `${sysId} (${label}) threw unexpected TypeError: ${err?.message}`,
          );
        }
        rejected = true;
        reason = String(err?.message ?? err ?? "");
      } finally {
        adapter?.dispose?.();
      }
      assert.equal(rejected, true, `${sysId} MUST reject forged core (${label}) fail-closed`);
      assert.match(
        reason,
        expectedPattern,
        `${sysId} (${label}) rejection reason must match ${expectedPattern}, got: "${reason}"`,
      );
    }
  }
});

test("F2.T2.3 — Fast base64 restore() rejects corrupted/truncated payloads non-destructively on n64, psx, dos (oracle: Contract #4 non-destructive restore)", async () => {
  for (const sysId of ["dos", "psx", "n64"]) {
    const adapter = await createSystemAdapter(sysId);
    try {
      assert.equal((await adapter.load(loadFixtureBytes(POSITIVE_FIXTURES[sysId]))).ok, true);
      adapter.runFrame();
      adapter.runFrame();
      const fbBefore = sha256Hex(getFrameRgba(adapter));
      const validSnap = adapter.snapshot();
      assert.equal(validSnap.ok, true);

      const env = structuredClone(validSnap.envelope ?? validSnap);
      // Corrupt state payload base64 string (whatever field holds the base64 state)
      if (env.payload && typeof env.payload === "object") {
        for (const k of Object.keys(env.payload)) {
          if (typeof env.payload[k] === "string" && env.payload[k].length > 32) {
            env.payload[k] = "!!!not-valid-base64-corrupted===";
          }
        }
      }

      const badRes = adapter.restore(env);
      assert.equal(badRes?.ok, false, `${sysId} restore() must reject corrupted base64 payload`);
      const fbAfter = sha256Hex(getFrameRgba(adapter));
      assert.equal(fbAfter, fbBefore, `${sysId} failed restore() MUST preserve live running framebuffer undamaged`);
    } finally {
      adapter.dispose?.();
    }
  }
});

test("F2.T2.4 — Fantasy console readVariable() guards unknown names, prototype-pollution keys, and unloaded state (oracle: fail-closed variable inspector)", async () => {
  for (const sysId of FANTASY_VAR_SYSTEMS) {
    const adapter = await createSystemAdapter(sysId);
    try {
      assert.equal(typeof adapter.readVariable, "function", `${sysId} must export readVariable()`);
      // Unloaded guard
      const preLoad = adapter.readVariable("x");
      assert.ok(preLoad === undefined || preLoad === null, `${sysId} unloaded readVariable must return undefined/null`);

      assert.equal((await adapter.load(loadFixtureBytes(POSITIVE_FIXTURES[sysId]))).ok, true);
      adapter.runFrame();

      for (const badKey of ["__proto__", "constructor", "prototype", "toString", "valueOf", "nonexistent_var_xyz", "", null, undefined]) {
        const val = adapter.readVariable(badKey);
        assert.ok(
          val === undefined || val === null,
          `${sysId}.readVariable(${JSON.stringify(badKey)}) must return undefined/null without prototype leak, got ${typeof val}`,
        );
      }
    } finally {
      adapter.dispose?.();
    }
  }
});

test("F2.T2.5 — Large-RAM adapters (dos, psx, n64) produce bit-identical repeated back-to-back snapshots without drift (oracle: deterministic snapshot stability)", async () => {
  for (const sysId of ["dos", "psx", "n64"]) {
    const adapter = await createSystemAdapter(sysId);
    try {
      assert.equal((await adapter.load(loadFixtureBytes(POSITIVE_FIXTURES[sysId]))).ok, true);
      adapter.runFrame();
      const hashes = new Set();
      for (let i = 0; i < 5; i++) {
        const snap = adapter.snapshot();
        assert.equal(snap.ok, true, `${sysId} snapshot #${i + 1} failed`);
        hashes.add(sha256Hex(JSON.stringify((snap.envelope ?? snap).payload)));
      }
      assert.equal(hashes.size, 1, `${sysId} 5 consecutive idle snapshots must hash identically (got ${hashes.size} distinct)`);
    } finally {
      adapter.dispose?.();
    }
  }
});

// ===========================================================================
// Feature F3 Boundaries (6 tests)
// ===========================================================================

test("F3.T2.1 — Invalid BCD nibbles (>9) and invalid unpacked BCD digits (>9) fail closed (oracle: anti-title-screen-garbage BCD rule)", async () => {
  const watch = await loadContractModule("platforms/vm-watch.mjs", WATCH_EXPORTS);
  const mock = createSyntheticWatchMockAdapter({ ramSize: 256 });
  // Invalid packed BCD nibble 0xA in 0x9A
  mock._ram[0x00] = 0x9a;
  mock._ram[0x01] = 0x00;
  // Invalid unpacked BCD digit 12
  mock._ram[0x10] = 1;
  mock._ram[0x11] = 12;
  mock._ram[0x12] = 3;

  const desc = watch.resolveWatchDescriptor({
    schema: "id.vm-watch/v1",
    descriptorId: "test/invalid-bcd",
    systemId: "nes",
    fields: {
      packedBad: { domain: "ram", addr: 0x00, type: "bcd_packed_be", bytes: 2 },
      unpackedBad: { domain: "ram", addr: 0x10, type: "bcd_unpacked_be", bytes: 3 },
    },
    boards: [{ boardId: "main", label: "Score", kind: "score", metric: "points", sort: "desc", value: { ref: "packedBad" } }],
  });

  const ev = watch.createWatchEvaluator(desc, mock);
  mock.runFrame();
  ev.sample(1);
  const res = ev.finalize();
  assert.equal(res.fields.packedBad, null, "Packed BCD with nibble >9 (0x9A) MUST fail closed to null");
  assert.equal(res.fields.unpackedBad, null, "Unpacked BCD with digit >9 (12) MUST fail closed to null");
});

test("F3.T2.2 — Pointer chain boundary guards: depth >4 rejected at validation; null/OOB pointers return null safely (oracle: bounded pointer chains)", async () => {
  const watch = await loadContractModule("platforms/vm-watch.mjs", WATCH_EXPORTS);

  const tooDeep = {
    schema: "id.vm-watch/v1",
    descriptorId: "test/deep-ptr",
    systemId: "gba",
    fields: {
      deep: { domain: "ram", ptrChain: [0x10, 0x04, 0x04, 0x04, 0x04, 0x04], ptrType: "u32le", type: "u32le" },
    },
    boards: [{ boardId: "main", label: "Main", kind: "score", metric: "points", sort: "desc", value: { ref: "deep" } }],
  };
  const v = watch.validateWatchDescriptor(tooDeep);
  assert.equal(v.ok, false, "Pointer chain depth > 4 must fail descriptor validation");

  const mock = createSyntheticWatchMockAdapter({ ramSize: 512 });
  const dv = new DataView(mock._ram.buffer);
  dv.setUint32(0x10, 0x00000000, true); // null ptr
  dv.setUint32(0x20, 0x0000ffff, true); // OOB ptr (> 512)

  const desc = watch.resolveWatchDescriptor({
    schema: "id.vm-watch/v1",
    descriptorId: "test/null-oob-ptr",
    systemId: "gba",
    fields: {
      nullPtr: { domain: "ram", ptrChain: [0x10, 0x04], ptrType: "u32le", type: "u32le" },
      oobPtr: { domain: "ram", ptrChain: [0x20, 0x04], ptrType: "u32le", type: "u32le" },
    },
    boards: [{ boardId: "main", label: "Main", kind: "score", metric: "points", sort: "desc", value: { ref: "nullPtr" } }],
  });

  const ev = watch.createWatchEvaluator(desc, mock);
  mock.runFrame();
  ev.sample(1);
  const res = ev.finalize();
  assert.equal(res.fields.nullPtr, null, "Null pointer chain must return null safely");
  assert.equal(res.fields.oobPtr, null, "Out-of-bounds pointer chain must return null safely");
});

test("F3.T2.3 — Fail-closed invariants (deltaMax, monotonic, range) set valid:false and record invariantViolations[] (oracle: PROJECT.md Contract #1 invariants)", async () => {
  const watch = await loadContractModule("platforms/vm-watch.mjs", WATCH_EXPORTS);
  const mock = createSyntheticWatchMockAdapter({ ramSize: 256 });
  const dv = new DataView(mock._ram.buffer);

  const desc = watch.resolveWatchDescriptor({
    schema: "id.vm-watch/v1",
    descriptorId: "test/invariants",
    systemId: "nes",
    fields: {
      score: { domain: "ram", addr: 0x00, type: "u16le" },
      moves: { domain: "ram", addr: 0x02, type: "u16le" },
    },
    invariants: [
      { kind: "deltaMax", ref: "score", maxDelta: 50 },
      { kind: "monotonic", ref: "moves", direction: "non_decreasing" },
      { kind: "range", ref: "score", min: 0, max: 350 },
    ],
    boards: [{ boardId: "main", label: "Score", kind: "score", metric: "points", sort: "desc", value: { ref: "score" } }],
  });

  const ev = watch.createWatchEvaluator(desc, mock);
  dv.setUint16(0x00, 10, true);
  dv.setUint16(0x02, 5, true);
  mock.runFrame();
  ev.sample(1);

  // Trigger all three violations: score jumps 10->500 (>deltaMax 50 AND >range 350), moves drops 5->2
  dv.setUint16(0x00, 500, true);
  dv.setUint16(0x02, 2, true);
  mock.runFrame();
  ev.sample(2);

  const res = ev.finalize();
  assert.equal(res.valid, false, "Invariant violations must mark VmWatchResult.valid === false");
  assert.ok(
    Array.isArray(res.invariantViolations) && res.invariantViolations.length >= 2,
    `Expected >=2 recorded invariant violations, got ${JSON.stringify(res.invariantViolations)}`,
  );
});

test("F3.T2.4 — Pure AST security & limits: unknown op, >32 nodes, >128 regex, prototype keys rejected; div-by-zero safe (oracle: total pure AST, zero eval)", async () => {
  const watch = await loadContractModule("platforms/vm-watch.mjs", WATCH_EXPORTS);

  // 1) Unknown AST op
  const badOp = watch.validateWatchDescriptor({
    schema: "id.vm-watch/v1",
    descriptorId: "test/bad-op",
    systemId: "nes",
    fields: { a: { domain: "ram", addr: 0, type: "u8" } },
    boards: [{ boardId: "main", label: "M", kind: "score", metric: "points", sort: "desc", value: { op: "eval", code: "process.exit(1)" } }],
  });
  assert.equal(badOp.ok, false, "Unknown AST op must fail validation");

  // 2) AST > 32 nodes
  let hugeExpr = { ref: "a" };
  for (let i = 0; i < 35; i++) hugeExpr = { op: "add", args: [hugeExpr, 1] };
  const tooBig = watch.validateWatchDescriptor({
    schema: "id.vm-watch/v1",
    descriptorId: "test/huge-ast",
    systemId: "nes",
    fields: { a: { domain: "ram", addr: 0, type: "u8" } },
    boards: [{ boardId: "main", label: "M", kind: "score", metric: "points", sort: "desc", value: hugeExpr }],
  });
  assert.equal(tooBig.ok, false, "AST with >32 nodes must fail validation");

  // 3) Regex length > 128
  const badRegex = watch.validateWatchDescriptor({
    schema: "id.vm-watch/v1",
    descriptorId: "test/huge-regex",
    systemId: "zmachine",
    fields: { s: { domain: "text", regex: "a".repeat(140), group: 0, parse: "int" } },
    boards: [{ boardId: "main", label: "M", kind: "score", metric: "points", sort: "desc", value: { ref: "s" } }],
  });
  assert.equal(badRegex.ok, false, "Text regex longer than 128 chars must fail validation");

  // 4) Division by zero yields finite/null (never Infinity/NaN)
  const mock = createSyntheticWatchMockAdapter({ ramSize: 64 });
  mock._ram[0] = 10;
  mock._ram[1] = 0;
  const divDesc = watch.resolveWatchDescriptor({
    schema: "id.vm-watch/v1",
    descriptorId: "test/div-zero",
    systemId: "nes",
    fields: {
      num: { domain: "ram", addr: 0, type: "u8" },
      den: { domain: "ram", addr: 1, type: "u8" },
    },
    boards: [{ boardId: "main", label: "Ratio", kind: "score", metric: "ratio", sort: "desc", value: { op: "div", left: { ref: "num" }, right: { ref: "den" } } }],
  });
  const ev = watch.createWatchEvaluator(divDesc, mock);
  mock.runFrame();
  ev.sample(1);
  const res = ev.finalize();
  const val = res.boards[0]?.value;
  assert.ok(val === null || (typeof val === "number" && Number.isFinite(val)), `div-by-zero must never leak Infinity/NaN, got ${val}`);
});

test("F3.T2.5 — Unknown or circular extends:'pattern:...' fails closed without stack overflow (oracle: safe descriptor resolution)", async () => {
  const watch = await loadContractModule("platforms/vm-watch.mjs", WATCH_EXPORTS);

  let failedUnknown = false;
  try {
    const r = watch.resolveWatchDescriptor({
      schema: "id.vm-watch/v1",
      descriptorId: "test/unknown-parent",
      systemId: "nes",
      extends: "pattern:does-not-exist-anywhere",
    });
    if (!r || watch.validateWatchDescriptor(r).ok === false) failedUnknown = true;
  } catch (err) {
    assert.equal(
      err instanceof TypeError || err instanceof ReferenceError || err instanceof RangeError || err instanceof SyntaxError,
      false,
      `Unknown pattern error must be a domain Error, not ${err?.name}: ${err?.message}`,
    );
    assert.ok(String(err?.message ?? "").length > 0, "Unknown pattern error must have non-empty message");
    failedUnknown = true;
  }
  assert.equal(failedUnknown, true, "Extending a missing pattern must fail closed");

  let failedCircular = false;
  const cycleA = { schema: "id.vm-watch/v1", descriptorId: "pattern:cycle-a", systemId: "nes", extends: "pattern:cycle-b", fields: {}, boards: [] };
  const cycleB = { schema: "id.vm-watch/v1", descriptorId: "pattern:cycle-b", systemId: "nes", extends: "pattern:cycle-a", fields: {}, boards: [] };
  const circularReg =
    typeof watch.createWatchRegistry === "function"
      ? watch.createWatchRegistry({ patterns: [cycleA, cycleB], descriptors: [] })
      : { patterns: new Map([[cycleA.descriptorId, cycleA], [cycleB.descriptorId, cycleB]]), descriptors: new Map() };
  try {
    const r = watch.resolveWatchDescriptor(cycleA, circularReg);
    if (!r || watch.validateWatchDescriptor(r).ok === false) failedCircular = true;
  } catch (err) {
    assert.equal(
      err instanceof TypeError || err instanceof ReferenceError || err instanceof RangeError || err instanceof SyntaxError,
      false,
      `Circular extends must be detected cleanly as a domain Error, not ${err?.name}: ${err?.message}`,
    );
    assert.ok(String(err?.message ?? "").length > 0, "Circular extends error must have non-empty message");
    failedCircular = true;
  }
  assert.equal(failedCircular, true, "Circular pattern inheritance must fail closed");
});

test("F3.T2.6 — Text domain watcher honors bounded tailChars window and returns null on non-match (oracle: bounded text tail window)", async () => {
  const watch = await loadContractModule("platforms/vm-watch.mjs", WATCH_EXPORTS);
  const mock = createSyntheticWatchMockAdapter({
    systemId: "zmachine",
    textOutput: `Score: 999\n${"x".repeat(2000)}`,
  });

  const desc = watch.resolveWatchDescriptor({
    schema: "id.vm-watch/v1",
    descriptorId: "test/text-tail",
    systemId: "zmachine",
    fields: {
      score: { domain: "text", regex: "Score:\\s*(\\d+)", group: 1, parse: "int", tailChars: 256 },
    },
    boards: [{ boardId: "main", label: "Score", kind: "score", metric: "points", sort: "desc", value: { ref: "score" } }],
  });

  const ev = watch.createWatchEvaluator(desc, mock);
  mock.runFrame();
  ev.sample(1);
  assert.equal(ev.finalize().fields.score, null, "Score buried >256 chars before tail must not match tailChars=256");

  mock.setTextOutput(`${"y".repeat(2000)}\nScore: 125\n`);
  const ev2 = watch.createWatchEvaluator(desc, mock);
  mock.runFrame();
  ev2.sample(1);
  assert.equal(ev2.finalize().fields.score, 125, "Score inside last 256 chars must parse to 125");
});

// ===========================================================================
// Feature F4 Boundaries (5 tests)
// ===========================================================================

test("F4.T2.1 — Tampered checkpoint stateSha256 or finalStateSha256 is rejected by replayVmRecording (oracle: PROJECT.md Contract #2 checkpoint integrity)", async () => {
  const replay = await loadContractModule("platforms/vm-replay.mjs", REPLAY_EXPORTS);
  const rom = loadFixtureBytes("chip8/base_smoke.ch8");
  const raw = await createSystemAdapter("chip8");
  const wrapped = replay.createRecordedAdapter(raw, {
    systemId: "chip8",
    profileId: "chip8",
    cartridgeSha256: sha256Hex(rom),
    keyframeInterval: 2,
  });

  let orig;
  try {
    assertRecordedAdapterContract(wrapped);
    assert.equal((await wrapped.load(rom)).ok, true);
    for (let i = 0; i < 6; i++) wrapped.runFrame();
    orig = wrapped.getReplayRecording();
  } finally {
    wrapped.dispose?.();
  }

  const flipHex = (h) => (h[0] === "a" ? "b" : "a") + h.slice(1);

  // 1) Tampered finalStateSha256
  const badFinal = structuredClone(orig);
  badFinal.finalStateSha256 = flipHex(badFinal.finalStateSha256);
  const a1 = await createSystemAdapter("chip8");
  try {
    const r1 = await replay.replayVmRecording({ adapter: a1, romBytes: rom, recording: badFinal, verifyCheckpoints: true });
    assert.equal(r1.ok, false, "Tampered finalStateSha256 must fail replay verification");
    assert.ok(r1.mismatch, "Failed replay must report structured mismatch");
  } finally {
    a1.dispose?.();
  }

  // 2) Tampered checkpoint stateSha256
  assert.ok(orig.checkpoints.length >= 1, "Need >=1 checkpoint to tamper");
  const badCp = structuredClone(orig);
  badCp.checkpoints[0].stateSha256 = flipHex(badCp.checkpoints[0].stateSha256);
  const a2 = await createSystemAdapter("chip8");
  try {
    const r2 = await replay.replayVmRecording({ adapter: a2, romBytes: rom, recording: badCp, verifyCheckpoints: true });
    assert.equal(r2.ok, false, "Tampered checkpoint stateSha256 must fail replay verification");
    assert.ok(r2.mismatch, "Failed checkpoint must report structured mismatch");
  } finally {
    a2.dispose?.();
  }
});

test("F4.T2.2 — cartridgeSha256 mismatch (wrong ROM bytes) fails closed in replayVmRecording (oracle: ROM digest pinning)", async () => {
  const replay = await loadContractModule("platforms/vm-replay.mjs", REPLAY_EXPORTS);
  const romA = loadFixtureBytes("chip8/base_smoke.ch8");
  const romB = loadFixtureBytes("chip8/schip_hires_smoke.ch8");

  const raw = await createSystemAdapter("chip8");
  const wrapped = replay.createRecordedAdapter(raw, {
    systemId: "chip8",
    profileId: "chip8",
    cartridgeSha256: sha256Hex(romA),
    keyframeInterval: 2,
  });
  let rec;
  try {
    assertRecordedAdapterContract(wrapped);
    assert.equal((await wrapped.load(romA)).ok, true);
    wrapped.runFrame();
    wrapped.runFrame();
    rec = wrapped.getReplayRecording();
  } finally {
    wrapped.dispose?.();
  }

  const fresh = await createSystemAdapter("chip8");
  try {
    const res = await replay.replayVmRecording({ adapter: fresh, romBytes: romB, recording: rec, verifyCheckpoints: true });
    assert.equal(res.ok, false, "Wrong ROM bytes (digest mismatch) MUST fail closed");
  } finally {
    fresh.dispose?.();
  }
});

test("F4.T2.3 — maxFrames CPU cap prevents unbounded replay execution (oracle: bounded replay CPU cap)", async () => {
  const replay = await loadContractModule("platforms/vm-replay.mjs", REPLAY_EXPORTS);
  const rom = loadFixtureBytes("chip8/base_smoke.ch8");
  const raw = await createSystemAdapter("chip8");
  const wrapped = replay.createRecordedAdapter(raw, {
    systemId: "chip8",
    profileId: "chip8",
    cartridgeSha256: sha256Hex(rom),
    keyframeInterval: 10,
  });
  let rec;
  try {
    assertRecordedAdapterContract(wrapped);
    assert.equal((await wrapped.load(rom)).ok, true);
    for (let i = 0; i < 15; i++) wrapped.runFrame();
    rec = wrapped.getReplayRecording();
  } finally {
    wrapped.dispose?.();
  }

  const inflated = { ...structuredClone(rec), totalFrames: 1_000_000 };
  const fresh = await createSystemAdapter("chip8");
  try {
    const res = await replay.replayVmRecording({
      adapter: fresh,
      romBytes: rom,
      recording: inflated,
      maxFrames: 10,
    });
    assert.equal(res.ok, false, "Recording exceeding maxFrames must fail closed");
    assert.ok((res.totalFrames ?? 0) <= 10, `Replay must not execute beyond maxFrames=10 (ran ${res.totalFrames})`);
  } finally {
    fresh.dispose?.();
  }
});

test("F4.T2.4 — seekToFrame boundary values (0, current, negative, beyond totalFrames) & maxKeyframes ring-buffer cap (oracle: bounded keyframe ring buffer)", async () => {
  const replay = await loadContractModule("platforms/vm-replay.mjs", REPLAY_EXPORTS);
  const rom = loadFixtureBytes("chip8/base_smoke.ch8");
  const raw = await createSystemAdapter("chip8");
  const wrapped = replay.createRecordedAdapter(raw, {
    systemId: "chip8",
    profileId: "chip8",
    cartridgeSha256: sha256Hex(rom),
    keyframeInterval: 2,
    maxKeyframes: 4,
  });

  try {
    assertRecordedAdapterContract(wrapped);
    assert.equal((await wrapped.load(rom)).ok, true);
    for (let i = 0; i < 20; i++) wrapped.runFrame();

    const cps = wrapped.listCheckpoints();
    assert.ok(cps.length <= 4, `maxKeyframes=4 ring buffer must retain <=4 keyframes, got ${cps.length}`);

    const at0 = await wrapped.seekToFrame(0);
    assert.ok(at0 === true || at0?.ok === true, "seekToFrame(0) must succeed");

    const atEnd = await wrapped.seekToFrame(20);
    assert.ok(atEnd === true || atEnd?.ok === true, "seekToFrame(totalFrames) must succeed");

    for (const badFrame of [-5, 99999, Number.NaN]) {
      let failed = false;
      try {
        const r = await wrapped.seekToFrame(badFrame);
        if (r === false || r?.ok === false) failed = true;
      } catch (err) {
        assert.equal(
          err instanceof TypeError || err instanceof ReferenceError || err instanceof SyntaxError,
          false,
          `seekToFrame(${badFrame}) threw unexpected ${err?.name}: ${err?.message}`,
        );
        assert.ok(String(err?.message ?? "").length > 0, "seekToFrame rejection error must have non-empty message");
        failed = true;
      }
      assert.equal(failed, true, `seekToFrame(${badFrame}) must fail closed`);
    }
  } finally {
    wrapped.dispose?.();
  }
});

test("F4.T2.5 — Malformed / unsorted / wrong-schema id.vm-replay/v1 and corrupted id.run/v1 frames fail closed (oracle: fail-closed replay decoder)", async () => {
  const replay = await loadContractModule("platforms/vm-replay.mjs", REPLAY_EXPORTS);
  const rom = loadFixtureBytes("chip8/base_smoke.ch8");
  const fresh = await createSystemAdapter("chip8");
  try {
    const badCases = [
      {
        label: "wrong-schema",
        recording: {
          schema: "id.vm-replay/v99",
          systemId: "chip8",
          profileId: "chip8",
          cartridgeSha256: sha256Hex(rom),
          totalFrames: 2,
          events: [],
        },
        expectedRe: /schema/i,
      },
      {
        label: "out-of-order-events",
        recording: {
          schema: "id.vm-replay/v1",
          systemId: "chip8",
          profileId: "chip8",
          cartridgeSha256: sha256Hex(rom),
          totalFrames: 10,
          events: [
            { frame: 8, kind: "keyDown", key: "KeyA" },
            { frame: 2, kind: "keyUp", key: "KeyA" },
          ],
        },
        expectedRe: /order|monoton|sort/i,
      },
      {
        label: "negative-frame",
        recording: {
          schema: "id.vm-replay/v1",
          systemId: "chip8",
          profileId: "chip8",
          cartridgeSha256: sha256Hex(rom),
          totalFrames: 5,
          events: [{ frame: -1, kind: "keyDown", key: "KeyA" }],
        },
        expectedRe: /range|negative|frame/i,
      },
    ];
    for (const tc of badCases) {
      let failed = false;
      let diag = "";
      try {
        const res = await replay.replayVmRecording({ adapter: fresh, romBytes: rom, recording: tc.recording });
        if (res?.ok === false) {
          failed = true;
          diag = `${res.code ?? ""} ${res.reason ?? ""} ${res.error ?? ""}`.trim();
        }
      } catch (err) {
        assert.equal(
          err instanceof TypeError || err instanceof ReferenceError || err instanceof SyntaxError,
          false,
          `replayVmRecording(${tc.label}) threw unexpected ${err?.name}: ${err?.message}`,
        );
        diag = `${err?.code ?? ""} ${err?.message ?? ""}`.trim();
        assert.ok(diag.length > 0, `replayVmRecording(${tc.label}) error must have non-empty message`);
        failed = true;
      }
      assert.equal(failed, true, `Malformed recording (${tc.label}) must fail closed: ${JSON.stringify(tc.recording)}`);
      assert.doesNotMatch(
        diag,
        /invalid_profile_id|\bundefined\b/i,
        `${tc.label} must not fail early on invalid_profile_id or undefined field, got: "${diag}"`,
      );
      assert.match(
        diag,
        tc.expectedRe,
        `${tc.label} rejection reason must match ${tc.expectedRe}, got: "${diag}"`,
      );
    }

    // Corrupted decodeRunFramesToVmReplay input
    let decodeFailed = false;
    try {
      const dec = replay.decodeRunFramesToVmReplay({ format: "bogus/v0" }, []);
      if (!dec || dec.ok === false) decodeFailed = true;
    } catch (err) {
      assert.equal(
        err instanceof TypeError || err instanceof ReferenceError || err instanceof SyntaxError,
        false,
        `decodeRunFramesToVmReplay threw unexpected ${err?.name}: ${err?.message}`,
      );
      assert.ok(String(err?.message ?? "").length > 0, "decodeRunFramesToVmReplay error must have non-empty message");
      decodeFailed = true;
    }
    assert.equal(decodeFailed, true, "decodeRunFramesToVmReplay must reject invalid header/empty frames");
  } finally {
    fresh.dispose?.();
  }
});

// ===========================================================================
// Feature F5 Boundaries (5 tests)
// ===========================================================================

test("F5.T2.1 — Telemetry event ring buffer caps at <=64 events per run without crashing (oracle: Option 3 max 64 events/run cap)", async () => {
  await loadContractModule("platforms/vm-telemetry.mjs");
  const burstRom = buildWasm4TelemetryGuest({ kind: "score", boardId: 0, value: 1, emitCount: 100 });
  const adapter = await createSystemAdapter("wasm4", { extraOpts: { enableTelemetry: true } });
  try {
    assert.equal((await adapter.load(burstRom)).ok, true);
    adapter.runFrame();
    const events = adapter.getTelemetryEvents();
    assert.ok(Array.isArray(events) && events.length > 0 && events.length <= 64, `Telemetry ring buffer must cap at <=64 events, got ${events?.length}`);
  } finally {
    adapter.dispose?.();
  }
});

test("F5.T2.2 — Malformed '@IDTV1:' trace lines (unknown kind, NaN, Infinity, truncated, __proto__) are ignored safely (oracle: fail-closed trace parser)", async () => {
  const telemetry = await loadContractModule("platforms/vm-telemetry.mjs");
  const parseFn =
    telemetry.parseTelemetryTraceLine ??
    telemetry.parseTraceTelemetry ??
    telemetry.parseTelemetryLine;
  assert.equal(typeof parseFn, "function");

  for (const badLine of [
    "@IDTV1:invalid_kind,0,10",
    "@IDTV1:score,0,NaN",
    "@IDTV1:score,0,Infinity",
    "@IDTV1:score,-1,100",
    "@IDTV1:",
    "@IDTV1:__proto__,0,1",
    "@IDTV1:score",
  ]) {
    const parsed = parseFn(badLine, 1);
    assert.equal(parsed, null, `Malformed trace "${badLine}" must fail closed to null, got ${JSON.stringify(parsed)}`);
  }
});

test("F5.T2.3 — Non-allowlisted WASM-4 & MicroW8 imports remain hard-rejected after adding optional env.id_telemetry_v1 (oracle: sandbox import allowlist preservation)", async () => {
  await loadContractModule("platforms/vm-telemetry.mjs");
  for (const [sysId, badFixture] of [
    ["wasm4", "wasm4/bad-import.wasm"],
    ["microw8", "microw8/bad-import.wasm"],
  ]) {
    const adapter = await createSystemAdapter(sysId, { extraOpts: { enableTelemetry: true } });
    try {
      const badRom = loadFixtureBytes(badFixture);
      const res = await adapter.load(badRom);
      assert.equal(res.ok, false, `${sysId} MUST still reject ${badFixture} even when telemetry is enabled`);
    } finally {
      adapter.dispose?.();
    }
  }
});

test("F5.T2.4 — Uxn 0xF0..0xFF stays DENIED by default and uxn_core.wasm remains 0-import (oracle: PROJECT.md F5 Uxn default-deny)", async () => {
  await loadContractModule("platforms/vm-telemetry.mjs");
  const coreCheck = inspectWasmBinary(loadFixtureBytes("uxn/core/uxn_core.wasm"));
  assert.equal(coreCheck.ok, true, `uxn_core.wasm failed W3C inspection: ${coreCheck.errors.join("; ")}`);
  assert.equal(coreCheck.imports.length, 0, "uxn_core.wasm must retain 0 WASM imports");

  const adapter = await createSystemAdapter("uxn");
  try {
    assert.equal((await adapter.load(loadFixtureBytes("uxn/deny-probe.rom"))).ok, true);
    adapter.runFrame();
    const denials = adapter.getDeviceDenials();
    assert.equal(denials.byDevice["reserved-0xf0"], 2, "Uxn 0xF0..0xFF must stay denied without explicit opt-in");
    const events = typeof adapter.getTelemetryEvents === "function" ? adapter.getTelemetryEvents() : [];
    assert.equal(events.length, 0, "Denied 0xF0 writes must emit 0 telemetry events");
  } finally {
    adapter.dispose?.();
  }
});

test("F5.T2.5 — Telemetry disabled (enableTelemetry: false) suppresses events on opt-in guest while unmodified beacon.wasm stays bit-exact (oracle: strict opt-in semantics)", async () => {
  await loadContractModule("platforms/vm-telemetry.mjs");
  const replay = await loadContractModule("platforms/vm-replay.mjs", REPLAY_EXPORTS);

  // 1) Unmodified fixture on raw wasm4: loads cleanly, 0 telemetry events, bit-exact pre-R5 baseline
  const beaconAdapter = await createSystemAdapter("wasm4");
  try {
    const beaconRom = loadFixtureBytes("wasm4/beacon.wasm");
    const loaded = await beaconAdapter.load(beaconRom);
    assert.equal(loaded.ok, true, "Unmodified wasm4/beacon.wasm must load cleanly");
    beaconAdapter.runFrame();
    beaconAdapter.runFrame();
    const events = typeof beaconAdapter.getTelemetryEvents === "function" ? beaconAdapter.getTelemetryEvents() : [];
    assert.equal(events.length, 0, "Unmodified wasm4/beacon.wasm must emit 0 telemetry events");
    assert.equal(
      sha256Hex(getFrameRgba(beaconAdapter)).slice(0, 16),
      PRE_R5_FB_BASELINES.wasm4,
      "Unmodified wasm4/beacon.wasm must match pre-R5 framebuffer baseline bit-for-bit",
    );
  } finally {
    beaconAdapter.dispose?.();
  }

  // 2) Opt-in telemetry guest wrapped in createRecordedAdapter(..., { enableTelemetry: false })
  const optInRom = buildWasm4TelemetryGuest({ kind: "score", boardId: 0, value: 555 });
  const raw = await createSystemAdapter("wasm4");
  const wrapped = replay.createRecordedAdapter(raw, {
    systemId: "wasm4",
    profileId: raw.describe().profileId,
    cartridgeSha256: sha256Hex(optInRom),
    enableTelemetry: false,
  });
  try {
    assertRecordedAdapterContract(wrapped);
    const loaded = await wrapped.load(optInRom);
    assert.equal(loaded.ok, true, `Opt-in guest under enableTelemetry:false must load cleanly: ${JSON.stringify(loaded)}`);
    wrapped.runFrame();
    const events = wrapped.getTelemetryEvents();
    assert.equal(events.length, 0, "enableTelemetry: false must suppress all telemetry events");
  } finally {
    wrapped.dispose?.();
  }
});

// ===========================================================================
// Feature F6 Boundaries (5 tests)
// ===========================================================================

test("F6.T2.1 — buildPersonalBestKey rejects colon injection, uppercase IDs, empty tokens, and invalid SHA-256 (oracle: save-envelope.mjs key sanitizer parity)", async () => {
  const saveEnv = await loadContractModule("platforms/save-envelope.mjs", PB_EXPORTS);
  const validSha = "a".repeat(64);

  const badCases = [
    { systemId: "wasm4:evil", profileId: "wasm4-v1", cartDigestSha256: validSha },
    { systemId: "WASM4", profileId: "wasm4-v1", cartDigestSha256: validSha },
    { systemId: "", profileId: "wasm4-v1", cartDigestSha256: validSha },
    { systemId: "wasm4", profileId: "bad:profile", cartDigestSha256: validSha },
    { systemId: "wasm4", profileId: "wasm4-v1", cartDigestSha256: "not-a-sha256" },
    { systemId: "wasm4", profileId: "wasm4-v1", cartDigestSha256: "A".repeat(64) },
  ];

  for (const c of badCases) {
    assert.throws(
      () => saveEnv.buildPersonalBestKey(c),
      `buildPersonalBestKey must reject invalid input ${JSON.stringify(c)}`,
    );
  }
});

test("F6.T2.2 — Prototype-pollution & hostile-object defense in validatePersonalBestEnvelope and upsertPersonalBestRecord (oracle: save-envelope.mjs defense parity)", async () => {
  const saveEnv = await loadContractModule("platforms/save-envelope.mjs", PB_EXPORTS);
  const sha = "d".repeat(64);
  const polluted = JSON.parse(`{"schema":"id.vm-pb/v1","systemId":"wasm4","profileId":"wasm4-v1","sha256":"${sha}","__proto__":{"polluted":true},"records":[]}`);
  const v = saveEnv.validatePersonalBestEnvelope(polluted, { systemId: "wasm4", profileId: "wasm4-v1", sha256: sha });
  assert.equal(v.ok, false, "Envelope with __proto__ key must fail validation");
  assert.equal(({}).polluted, undefined, "Object.prototype must never be polluted");

  // Circular record object must fail closed (either { ok: false } or non-TypeError domain Error)
  const baseEnv = saveEnv.createPersonalBestEnvelope({
    systemId: "wasm4",
    profileId: "wasm4-v1",
    cartId: "wasm4/beacon",
    sha256: sha,
    records: [],
  });
  const circular = { boardId: "main", metric: "score", sort: "desc", value: 10, recordedAt: 1 };
  circular.self = circular;
  let circularRejected = false;
  try {
    const res = saveEnv.upsertPersonalBestRecord(baseEnv, circular);
    if (res?.ok === false) circularRejected = true;
  } catch (err) {
    assert.equal(
      err instanceof TypeError || err instanceof ReferenceError || err instanceof SyntaxError,
      false,
      `Circular PB record threw unexpected ${err?.name}: ${err?.message}`,
    );
    assert.ok(String(err?.message ?? "").length > 0, "Circular PB error must have non-empty message");
    circularRejected = true;
  }
  assert.equal(circularRejected, true, "Circular record object must be rejected fail-closed");
});

test("F6.T2.3 — Cross-cartridge and cross-system identity mismatch rejected by validatePersonalBestEnvelope (oracle: Contract #4 identity isolation)", async () => {
  const saveEnv = await loadContractModule("platforms/save-envelope.mjs", PB_EXPORTS);
  const shaA = "1".repeat(64);
  const shaB = "2".repeat(64);
  const env = saveEnv.createPersonalBestEnvelope({
    systemId: "wasm4",
    profileId: "wasm4-v1",
    cartId: "wasm4/a",
    sha256: shaA,
    records: [{ boardId: "main", metric: "score", sort: "desc", value: 50, recordedAt: 1 }],
  });

  assert.equal(saveEnv.validatePersonalBestEnvelope(env, { systemId: "chip8", profileId: "wasm4-v1", sha256: shaA }).ok, false, "systemId mismatch must fail");
  assert.equal(saveEnv.validatePersonalBestEnvelope(env, { systemId: "wasm4", profileId: "other-v1", sha256: shaA }).ok, false, "profileId mismatch must fail");
  assert.equal(saveEnv.validatePersonalBestEnvelope(env, { systemId: "wasm4", profileId: "wasm4-v1", sha256: shaB }).ok, false, "sha256 mismatch must fail");
});

test("F6.T2.4 — Non-finite values (NaN/Infinity) and verified-tier trust spoofing rejected in Option 4 PB records (oracle: Option 4 trust integrity)", async () => {
  const saveEnv = await loadContractModule("platforms/save-envelope.mjs", PB_EXPORTS);
  const sha = "e".repeat(64);
  const base = saveEnv.createPersonalBestEnvelope({
    systemId: "nes",
    profileId: "ntsc-nrom-homebrew",
    cartId: "nes/test",
    sha256: sha,
    records: [],
  });

  for (const badVal of [Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY]) {
    let rejected = false;
    try {
      const res = saveEnv.upsertPersonalBestRecord(base, {
        boardId: "main",
        metric: "score",
        sort: "desc",
        value: badVal,
        recordedAt: 1,
      });
      if (res?.ok === false) rejected = true;
    } catch (err) {
      assert.equal(
        err instanceof TypeError || err instanceof ReferenceError || err instanceof SyntaxError,
        false,
        `Non-finite PB value (${badVal}) threw unexpected ${err?.name}: ${err?.message}`,
      );
      assert.ok(String(err?.message ?? "").length > 0, "Non-finite PB error must have non-empty message");
      rejected = true;
    }
    assert.equal(rejected, true, `Non-finite value ${badVal} must be rejected fail-closed`);
  }

  // Trust spoofing must either return { ok: false }, throw a domain Error, or force trust === "self_reported"
  let spoofedRes = null;
  let rejectedSpoof = false;
  try {
    spoofedRes = saveEnv.upsertPersonalBestRecord(base, {
      boardId: "main",
      metric: "score",
      sort: "desc",
      value: 999,
      trust: "verified_replay",
      recordedAt: 2,
    });
    if (spoofedRes?.ok === false) rejectedSpoof = true;
  } catch (err) {
    assert.equal(
      err instanceof TypeError || err instanceof ReferenceError || err instanceof SyntaxError,
      false,
      `Trust spoof threw unexpected ${err?.name}: ${err?.message}`,
    );
    assert.ok(String(err?.message ?? "").length > 0, "Trust spoof error must have non-empty message");
    rejectedSpoof = true;
  }
  if (!rejectedSpoof) {
    const env = unwrapPbUpsert(spoofedRes, "trust spoof upsert");
    assert.equal(
      env.records[0].trust,
      "self_reported",
      "Option 4 PB record must NEVER retain spoofed verified_replay trust",
    );
  }
});

test("F6.T2.5 — upsertPersonalBestRecord is pure (never mutates frozen input) and enforces bounded board count (oracle: deepFreeze immutability & resource cap)", async () => {
  const saveEnv = await loadContractModule("platforms/save-envelope.mjs", PB_EXPORTS);
  const sha = "f".repeat(64);
  const initial = saveEnv.createPersonalBestEnvelope({
    systemId: "nes",
    profileId: "ntsc-nrom-homebrew",
    cartId: "nes/pure",
    sha256: sha,
    records: [{ boardId: "main", metric: "score", sort: "desc", value: 10, recordedAt: 1 }],
  });

  const next = unwrapPbUpsert(
    saveEnv.upsertPersonalBestRecord(initial, {
      boardId: "main",
      metric: "score",
      sort: "desc",
      value: 500,
      recordedAt: 2,
    }),
  );

  assert.equal(initial.records[0].value, 10, "Original PB envelope must remain unmodified");
  assert.equal(next.records[0].value, 500, "Returned PB envelope must reflect updated best");
  assert.equal(Object.isFrozen(next), true, "Returned PB envelope must be deep-frozen");

  // Resource cap check: inserting 257 distinct boards must hit bounded cap (<= 256 records)
  let cappedEnv = saveEnv.createPersonalBestEnvelope({
    systemId: "nes",
    profileId: "ntsc-nrom-homebrew",
    cartId: "nes/cap-test",
    sha256: sha,
    records: [],
  });
  let hitCap = false;
  for (let i = 0; i <= 256; i++) {
    let res;
    try {
      res = saveEnv.upsertPersonalBestRecord(cappedEnv, {
        boardId: `cap:${i}`,
        metric: "score",
        sort: "desc",
        value: i + 1,
        recordedAt: i + 1,
      });
    } catch (err) {
      assert.equal(
        err instanceof TypeError || err instanceof ReferenceError || err instanceof SyntaxError,
        false,
        `Board cap threw unexpected ${err?.name}: ${err?.message}`,
      );
      hitCap = true;
      break;
    }
    if (res?.ok === false) {
      hitCap = true;
      break;
    }
    cappedEnv = unwrapPbUpsert(res, `cap board ${i}`);
  }
  assert.equal(hitCap, true, "Inserting >256 distinct boards must hit bounded PB board-count cap");
  assert.ok(cappedEnv.records.length <= 256, `Retained PB records must stay <= 256, got ${cappedEnv.records.length}`);
});
