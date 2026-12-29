// Round 5 E2E Tier 1 (Feature Coverage — Category-Partition): VM Layer & Options 1–4
// Features: F2 (5), F3 (6), F4 (5), F5 (5), F6 (5) = 26 tests.
// Strict opaque-box: binds ONLY to public Interface Contracts in PROJECT.md.

import assert from "node:assert/strict";
import { performance } from "node:perf_hooks";
import test from "node:test";

import { assertAdapterContract, validateDiagnostics } from "../../platforms/adapter-contract.mjs";
import {
  ALL_23_ZIG_SYSTEMS,
  ALL_25_SYSTEMS,
  CORE_WASM_REL_ALL_23,
  FANTASY_VAR_SYSTEMS,
  POSITIVE_FIXTURES,
  PRE_R5_FB_BASELINES,
  assertRecordedAdapterContract,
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
  "findWatchDescriptor",
  "listWatchPatterns",
  "listWatchDescriptors",
];

const REPLAY_EXPORTS = [
  "createRecordedAdapter",
  "replayVmRecording",
  "encodeVmReplayToRunFrames",
  "decodeRunFramesToVmReplay",
];

const PB_EXPORTS = [
  "buildSaveKey",
  "validateSaveEnvelope",
  "buildPersonalBestKey",
  "createPersonalBestEnvelope",
  "validatePersonalBestEnvelope",
  "upsertPersonalBestRecord",
];

// ===========================================================================
// Feature F2: VM-Layer Unblockers (5 tests)
// ===========================================================================

test("F2.T1.1 — NES readMemory() exposes true guest 6502 WRAM/SRAM instead of raw WASM heap (oracle: PROJECT.md F2 guest RAM map)", async () => {
  const adapter = await createSystemAdapter("nes");
  try {
    const rom = loadFixtureBytes(POSITIVE_FIXTURES.nes);
    const loaded = await adapter.load(rom);
    assert.equal(loaded.ok, true, "NES fixture must load cleanly");
    adapter.runFrame();
    adapter.runFrame();

    const dbg = adapter.getDebugState();
    assert.ok(
      typeof dbg.memorySize === "number" && dbg.memorySize > 0 && dbg.memorySize < 2_097_152,
      `NES getDebugState().memorySize must expose guest RAM (< 2 MiB raw WASM heap), got ${dbg.memorySize}`,
    );

    const wram = adapter.readMemory(0, 2048);
    assert.ok(wram instanceof Uint8Array, "NES readMemory(0, 2048) must return Uint8Array");
    assert.equal(wram.length, 2048, "NES guest WRAM window must provide 2 KiB");

    // Raw WASM linear memory starts with core scratch/ROM data rather than clean 6502 WRAM;
    // verify repeated read is deterministic and matches guest WRAM domain if exposed.
    const wram2 = adapter.readMemory(0, 2048);
    assert.deepEqual(wram2, wram, "NES guest WRAM read must be deterministic");
    if (typeof adapter.readMemoryDomain === "function") {
      const sram = adapter.readMemoryDomain("sram", 0, 8192);
      assert.ok(sram instanceof Uint8Array, "NES SRAM domain read must return Uint8Array");
    }
  } finally {
    adapter.dispose?.();
  }
});

test("F2.T1.2 — GBA readMemory() exposes true guest EWRAM/IWRAM/SRAM instead of raw WASM heap (oracle: PROJECT.md F2 GBA guest memory map)", async () => {
  const adapter = await createSystemAdapter("gba");
  try {
    const rom = loadFixtureBytes(POSITIVE_FIXTURES.gba);
    const loaded = await adapter.load(rom);
    assert.equal(loaded.ok, true, "GBA fixture must load cleanly");
    adapter.runFrame();
    adapter.runFrame();

    const dbg = adapter.getDebugState();
    assert.ok(
      typeof dbg.memorySize === "number" && dbg.memorySize > 0 && dbg.memorySize < 4_194_304,
      `GBA getDebugState().memorySize must expose guest RAM (< 4 MiB raw WASM heap), got ${dbg.memorySize}`,
    );

    const ewramSlice = adapter.readMemory(0, 4096);
    assert.ok(ewramSlice instanceof Uint8Array && ewramSlice.length === 4096, "GBA readMemory(0, 4096) must return 4 KiB guest RAM");
    const ewramAgain = adapter.readMemory(0, 4096);
    assert.deepEqual(ewramAgain, ewramSlice, "GBA guest RAM read must be deterministic");
  } finally {
    adapter.dispose?.();
  }
});

test("F2.T1.3 — Fast base64 snapshot/restore round-trip on n64, psx, and dos (oracle: PROJECT.md F2 latency psx < 600ms, dos/n64 < 250ms & bit-exact restore)", async () => {
  for (const sysId of ["dos", "psx", "n64"]) {
    const adapter = await createSystemAdapter(sysId);
    try {
      const rom = loadFixtureBytes(POSITIVE_FIXTURES[sysId]);
      const loaded = await adapter.load(rom);
      assert.equal(loaded.ok, true, `${sysId} fixture must load`);
      adapter.runFrame();
      adapter.runFrame();

      const fbBefore = sha256Hex(getFrameRgba(adapter));

      const t0 = performance.now();
      const snap = adapter.snapshot();
      const snapMs = performance.now() - t0;

      assert.equal(snap.ok, true, `${sysId} snapshot() must succeed`);
      const maxSnapMs = sysId === "psx" ? 600 : 250;
      assert.ok(
        snapMs < maxSnapMs,
        `${sysId} fast base64 snapshot() must complete under ${maxSnapMs}ms (was 114-1628ms pre-F2), took ${snapMs.toFixed(1)}ms`,
      );

      adapter.runFrame();
      const restored = adapter.restore(snap.envelope ?? snap);
      assert.equal(restored.ok, true, `${sysId} restore() must succeed`);
      const fbAfter = sha256Hex(getFrameRgba(adapter));
      assert.equal(fbAfter, fbBefore, `${sysId} restored framebuffer must match pre-snapshot bit-for-bit`);
    } finally {
      adapter.dispose?.();
    }
  }
});

test("F2.T1.4 — All 20 Zig WASM adapters (23/25 VMs) execute from precompiled { coreWasmModule } with bit-exact parity (oracle: PROJECT.md F2 workerd static .wasm support)", async () => {
  for (const sysId of ALL_23_ZIG_SYSTEMS) {
    const rom = loadFixtureBytes(POSITIVE_FIXTURES[sysId]);
    const byteAdapter = await createSystemAdapter(sysId, { useCoreModule: false });
    const modAdapter = await createSystemAdapter(sysId, { useCoreModule: true });
    try {
      const bLoad = await byteAdapter.load(rom);
      const mLoad = await modAdapter.load(rom);
      assert.equal(bLoad.ok, true, `${sysId} byte-loaded adapter must load fixture`);
      assert.equal(mLoad.ok, true, `${sysId} coreWasmModule adapter must load fixture`);

      assertAdapterContract(modAdapter);

      byteAdapter.runFrame();
      byteAdapter.runFrame();
      modAdapter.runFrame();
      modAdapter.runFrame();

      const fbBytesHash = sha256Hex(getFrameRgba(byteAdapter));
      const fbModHash = sha256Hex(getFrameRgba(modAdapter));
      assert.equal(
        fbModHash,
        fbBytesHash,
        `${sysId} { coreWasmModule } framebuffer SHA-256 must match byte-loaded adapter bit-for-bit`,
      );
    } finally {
      byteAdapter.dispose?.();
      modAdapter.dispose?.();
    }
  }
});

test("F2.T1.5 — Lightweight readVariable() helper reads live variables on all 5 fantasy consoles (oracle: PROJECT.md F2 fantasy console variable inspector)", async () => {
  const expectedVars = [
    { sysId: "pico8", checks: [["x", 32], ["y", 40], ["pings", 0]] },
    { sysId: "tic80", checks: [["x", 40], ["y", 50], ["pings", 0]] },
    { sysId: "liko12", checks: [["x", 40], ["y", 48], ["pings", 0]] },
    { sysId: "pyxel", checks: [["self.x", 40], ["self.y", 48], ["self.pings", 0]] },
    { sysId: "lowres-nx", checks: [["PX", 76], ["PY", 64], ["PINGS", 0]] },
  ];

  for (const { sysId, checks } of expectedVars) {
    assert.ok(FANTASY_VAR_SYSTEMS.includes(sysId));
    const adapter = await createSystemAdapter(sysId);
    try {
      const rom = loadFixtureBytes(POSITIVE_FIXTURES[sysId]);
      const loaded = await adapter.load(rom);
      assert.equal(loaded.ok, true, `${sysId} fixture must load`);
      adapter.runFrame();
      adapter.runFrame();

      assert.equal(
        typeof adapter.readVariable,
        "function",
        `${sysId} adapter must expose readVariable(name) helper`,
      );
      for (const [name, expected] of checks) {
        const val = adapter.readVariable(name);
        assert.equal(
          val,
          expected,
          `${sysId}.readVariable("${name}") expected ${expected}, got ${JSON.stringify(val)}`,
        );
      }
    } finally {
      adapter.dispose?.();
    }
  }
});

// ===========================================================================
// Feature F3: Option 1 — Zero-ROM-Edit RAM/State Watch (id.vm-watch/v1) (6 tests)
// ===========================================================================

test("F3.T1.1 — Registry exposes >=7 reusable pattern families and valid built-in descriptors (oracle: PROJECT.md Contract #1 listWatchPatterns & listWatchDescriptors)", async () => {
  const watch = await loadContractModule("platforms/vm-watch.mjs", WATCH_EXPORTS);

  const patterns = watch.listWatchPatterns();
  assert.ok(Array.isArray(patterns) && patterns.length >= 7, `Expected >=7 watch patterns, got ${patterns?.length}`);

  const patternIds = new Set(patterns.map((p) => p.descriptorId ?? p.patternId ?? p.id ?? p));
  const requiredPatterns = [
    "zmachine-v3-standard",
    "zzt-world-standard",
    "makecode-info-score",
    "persistent-slot-counter",
    "fantasy-var-hud",
    "chip8-vreg-or-bcd",
    "classic-console-ram",
  ];
  for (const reqId of requiredPatterns) {
    assert.ok(
      patternIds.has(reqId) || patternIds.has(`pattern:${reqId}`),
      `Missing required reusable pattern family "${reqId}" in [${[...patternIds].join(", ")}]`,
    );
  }

  const descriptors = watch.listWatchDescriptors();
  assert.ok(Array.isArray(descriptors) && descriptors.length >= 5, `Expected >=5 built-in watch descriptors, got ${descriptors?.length}`);

  for (const entry of descriptors) {
    const resolved = watch.resolveWatchDescriptor(entry.descriptorId ?? entry.id ?? entry);
    const v = watch.validateWatchDescriptor(resolved);
    assert.equal(v.ok, true, `Built-in descriptor ${resolved?.descriptorId} failed validation: ${JSON.stringify(v.errors)}`);
  }
});

test("F3.T1.2 — Multi-domain live watch evaluation across register (zzt, makecode-arcade) and storage (wasm4/counter-save) (oracle: PROJECT.md Contract #1 VmWatchResult)", async () => {
  const watch = await loadContractModule("platforms/vm-watch.mjs", WATCH_EXPORTS);

  // 1) ZZT register domain: right move collects gem (+10 score)
  const zztAdapter = await createSystemAdapter("zzt");
  try {
    const rom = loadFixtureBytes("zzt/beacon_hall.zzt");
    const romSha = sha256Hex(rom);
    assert.equal((await zztAdapter.load(rom)).ok, true);
    const desc =
      watch.findWatchDescriptor({ systemId: "zzt", cartridgeSha256: romSha }) ??
      watch.resolveWatchDescriptor({
        schema: "id.vm-watch/v1",
        descriptorId: "test/zzt-beacon",
        systemId: "zzt",
        extends: "pattern:zzt-world-standard",
      });
    const ev = watch.createWatchEvaluator(desc, zztAdapter);
    zztAdapter.runFrame();
    ev.sample(1);
    zztAdapter.setInput({ dir: "right" });
    zztAdapter.runFrame();
    ev.sample(2);
    const res = ev.finalize();
    assert.equal(res.valid, true, `ZZT watch result must be valid: ${JSON.stringify(res.invariantViolations)}`);
    assert.match(res.descriptorSha256, /^[0-9a-f]{64}$/, "descriptorSha256 must be 64-hex");
    assert.equal(res.fields.score, 10, "ZZT gem pickup must yield score=10");
    assert.ok(Array.isArray(res.boards) && res.boards.length >= 1, "ZZT watch must emit >=1 board");
    assert.equal(res.boards[0].value, 10, "ZZT primary board value must equal 10");
  } finally {
    zztAdapter.dispose?.();
  }

  // 2) MakeCode Arcade register domain: 6 alternating frames -> score=10
  const mkAdapter = await createSystemAdapter("makecode-arcade");
  try {
    const rom = loadFixtureBytes("makecode-arcade/sprite_dash.mkcd");
    const romSha = sha256Hex(rom);
    assert.equal((await mkAdapter.load(rom)).ok, true);
    const desc =
      watch.findWatchDescriptor({ systemId: "makecode-arcade", cartridgeSha256: romSha }) ??
      watch.resolveWatchDescriptor({
        schema: "id.vm-watch/v1",
        descriptorId: "test/mk-dash",
        systemId: "makecode-arcade",
        extends: "pattern:makecode-info-score",
      });
    const ev = watch.createWatchEvaluator(desc, mkAdapter);
    for (let f = 1; f <= 6; f++) {
      mkAdapter.setInput({ buttons: f % 2 === 1 ? 0x08 : 0x10 });
      mkAdapter.runFrame();
      ev.sample(f);
    }
    const res = ev.finalize();
    assert.equal(res.valid, true);
    assert.equal(res.fields.score, 10, "MakeCode Arcade sprite_dash must yield score=10");
  } finally {
    mkAdapter.dispose?.();
  }

  // 3) WASM-4 storage domain: gamepad1=1 increments disk[0] 0->1
  const w4Adapter = await createSystemAdapter("wasm4");
  try {
    const rom = loadFixtureBytes("wasm4/counter-save.wasm");
    const romSha = sha256Hex(rom);
    assert.equal((await w4Adapter.load(rom)).ok, true);
    const desc =
      watch.findWatchDescriptor({ systemId: "wasm4", cartridgeSha256: romSha }) ??
      watch.resolveWatchDescriptor({
        schema: "id.vm-watch/v1",
        descriptorId: "test/wasm4-counter",
        systemId: "wasm4",
        extends: "pattern:persistent-slot-counter",
      });
    const ev = watch.createWatchEvaluator(desc, w4Adapter);
    w4Adapter.runFrame();
    ev.sample(1);
    w4Adapter.setInput({ gamepad1: 1 });
    w4Adapter.runFrame();
    ev.sample(2);
    const res = ev.finalize();
    assert.equal(res.valid, true);
    assert.ok(res.boards.some((b) => b.value >= 1), "WASM-4 counter-save storage watch must observe incremented counter >= 1");
  } finally {
    w4Adapter.dispose?.();
  }
});

test("F3.T1.3 — Pattern inheritance (extends) with params override and findWatchDescriptor by (systemId, cartridgeSha256) (oracle: PROJECT.md Contract #1 resolveWatchDescriptor & findWatchDescriptor)", async () => {
  const watch = await loadContractModule("platforms/vm-watch.mjs", WATCH_EXPORTS);

  const custom = watch.resolveWatchDescriptor({
    schema: "id.vm-watch/v1",
    descriptorId: "custom/zzt-extended",
    systemId: "zzt",
    extends: "pattern:zzt-world-standard",
    params: { maxScoreDelta: 100 },
  });
  assert.equal(watch.validateWatchDescriptor(custom).ok, true, "Extended ZZT descriptor must validate");
  assert.ok(custom.fields && Object.keys(custom.fields).length >= 1, "Resolved descriptor must inherit pattern fields");
  assert.ok(Array.isArray(custom.boards) && custom.boards.length >= 1, "Resolved descriptor must inherit pattern boards");

  const zztSha = sha256Hex(loadFixtureBytes("zzt/beacon_hall.zzt"));
  const found = watch.findWatchDescriptor({ systemId: "zzt", cartridgeSha256: zztSha });
  assert.ok(found !== null, "findWatchDescriptor must locate pinned zzt/beacon_hall.zzt descriptor");

  const missing = watch.findWatchDescriptor({
    systemId: "glulx",
    cartridgeSha256: "f".repeat(64),
  });
  assert.equal(missing, null, "findWatchDescriptor must return null for unknown cartridge digest");
});

test("F3.T1.4 — BCD (packed BE/LE, unpacked BE), 3-hop pointer chains, and pure AST racing/KDA expressions (oracle: PROJECT.md F3 & Contract #1 pure AST)", async () => {
  const watch = await loadContractModule("platforms/vm-watch.mjs", WATCH_EXPORTS);
  const mock = createSyntheticWatchMockAdapter({ ramSize: 4096, targetHz: 60 });

  // Packed BCD BE at 0x0010: [0x12, 0x34] -> 1234
  mock._ram[0x0010] = 0x12;
  mock._ram[0x0011] = 0x34;
  // Packed BCD LE at 0x0020: [0x34, 0x12] -> 1234
  mock._ram[0x0020] = 0x34;
  mock._ram[0x0021] = 0x12;
  // Unpacked BCD BE at 0x0030: [1, 2, 3] -> 123
  mock._ram[0x0030] = 1;
  mock._ram[0x0031] = 2;
  mock._ram[0x0032] = 3;

  // 3-hop pointer chain: [0x0100] -> ptr 0x0200 -> +0x04 -> ptr 0x0300 -> +0x08 -> u32le = 777
  const dv = new DataView(mock._ram.buffer);
  dv.setUint32(0x0100, 0x0200, true);
  dv.setUint32(0x0204, 0x0300, true);
  dv.setUint32(0x0308, 777, true);

  // Combat counters: kills=8, assists=4, deaths=2 -> kda = 6
  mock._ram[0x0040] = 8;
  mock._ram[0x0041] = 4;
  mock._ram[0x0042] = 2;

  const desc = watch.resolveWatchDescriptor({
    schema: "id.vm-watch/v1",
    descriptorId: "test/bcd-ptr-ast",
    systemId: "nes",
    fields: {
      bcdBe: { domain: "ram", addr: 0x0010, type: "bcd_packed_be", bytes: 2 },
      bcdLe: { domain: "ram", addr: 0x0020, type: "bcd_packed_le", bytes: 2 },
      bcdUnpacked: { domain: "ram", addr: 0x0030, type: "bcd_unpacked_be", bytes: 3 },
      ptrVal: { domain: "ram", ptrChain: [0x0100, 0x04, 0x08], ptrType: "u32le", ptrMask: 0x0fff, type: "u32le" },
      kills: { domain: "ram", addr: 0x0040, type: "u8" },
      assists: { domain: "ram", addr: 0x0041, type: "u8" },
      deaths: { domain: "ram", addr: 0x0042, type: "u8" },
    },
    boards: [
      { boardId: "main", label: "Score", kind: "score", metric: "points", sort: "desc", value: { ref: "bcdBe" } },
      {
        boardId: "match:kda",
        label: "KDA",
        kind: "kda",
        metric: "kda",
        sort: "desc",
        value: { op: "kda", kills: { ref: "kills" }, assists: { ref: "assists" }, deaths: { ref: "deaths" } },
      },
      {
        boardId: "speedrun",
        label: "Time",
        kind: "speedrun",
        metric: "timeMs",
        sort: "asc",
        value: { op: "frameTimeMs" },
      },
    ],
  });

  const ev = watch.createWatchEvaluator(desc, mock);
  for (let f = 1; f <= 60; f++) {
    mock.runFrame();
    ev.sample(f);
  }
  const res = ev.finalize();
  assert.equal(res.valid, true);
  assert.equal(res.fields.bcdBe, 1234, "bcd_packed_be [0x12, 0x34] must decode to 1234");
  assert.equal(res.fields.bcdLe, 1234, "bcd_packed_le [0x34, 0x12] must decode to 1234");
  assert.equal(res.fields.bcdUnpacked, 123, "bcd_unpacked_be [1, 2, 3] must decode to 123");
  assert.equal(res.fields.ptrVal, 777, "3-hop ptrChain must dereference to 777");

  const kdaBoard = res.boards.find((b) => b.boardId === "match:kda");
  assert.ok(kdaBoard, "KDA board must be present");
  assert.equal(kdaBoard.value, 6, "(8 + 4) / max(1, 2) must equal 6");

  const speedBoard = res.boards.find((b) => b.boardId === "speedrun");
  assert.ok(speedBoard && speedBoard.sort === "asc", "Speedrun board must use asc sort");
  assert.equal(speedBoard.value, 1000, "60 frames at 60Hz must equal 1000ms");
});

test("F3.T1.5 — Multi-board + level progression (levels[]) + combat + getLiveHud() tracking (oracle: PROJECT.md Contract #1 VmWatchResult lifecycle)", async () => {
  const watch = await loadContractModule("platforms/vm-watch.mjs", WATCH_EXPORTS);
  const mock = createSyntheticWatchMockAdapter({ ramSize: 1024, targetHz: 60 });

  const desc = watch.resolveWatchDescriptor({
    schema: "id.vm-watch/v1",
    descriptorId: "test/multi-level-combat",
    systemId: "nes",
    fields: {
      score: { domain: "ram", addr: 0x00, type: "u16le" },
      level: { domain: "ram", addr: 0x02, type: "u8" },
      wins: { domain: "ram", addr: 0x03, type: "u8" },
      losses: { domain: "ram", addr: 0x04, type: "u8" },
      draws: { domain: "ram", addr: 0x05, type: "u8" },
      kills: { domain: "ram", addr: 0x06, type: "u8" },
      deaths: { domain: "ram", addr: 0x07, type: "u8" },
      assists: { domain: "ram", addr: 0x08, type: "u8" },
    },
    lifecycle: {
      startWhen: { op: "gt", left: { ref: "level" }, right: 0 },
      levelKey: { ref: "level" },
      terminalWhen: { op: "gte", left: { ref: "level" }, right: 3 },
    },
    combat: {
      wins: { ref: "wins" },
      losses: { ref: "losses" },
      draws: { ref: "draws" },
      kills: { ref: "kills" },
      deaths: { ref: "deaths" },
      assists: { ref: "assists" },
    },
    boards: [
      { boardId: "main", label: "Score", kind: "score", metric: "points", sort: "desc", value: { ref: "score" } },
      { boardId: "speedrun", label: "Run Time", kind: "speedrun", metric: "timeMs", sort: "asc", value: { op: "frameTimeMs" } },
    ],
  });

  const dv = new DataView(mock._ram.buffer);
  const ev = watch.createWatchEvaluator(desc, mock);

  // Level 1: frames 1..10, score 0 -> 100
  mock._ram[0x02] = 1;
  dv.setUint16(0x00, 100, true);
  for (let f = 1; f <= 10; f++) {
    mock.runFrame();
    ev.sample(f);
  }
  const hudMid = ev.getLiveHud();
  assert.ok(hudMid && typeof hudMid === "object", "getLiveHud() must return structured HUD snapshot");

  // Level 2: frames 11..20, score -> 250, combat stats updated
  mock._ram[0x02] = 2;
  dv.setUint16(0x00, 250, true);
  mock._ram[0x03] = 1; // wins
  mock._ram[0x04] = 0; // losses
  mock._ram[0x05] = 0; // draws
  mock._ram[0x06] = 6; // kills
  mock._ram[0x07] = 2; // deaths
  mock._ram[0x08] = 4; // assists
  for (let f = 11; f <= 20; f++) {
    mock.runFrame();
    ev.sample(f);
  }

  // Level 3 (terminal)
  mock._ram[0x02] = 3;
  dv.setUint16(0x00, 400, true);
  mock.runFrame();
  ev.sample(21);

  const res = ev.finalize();
  assert.equal(res.valid, true);
  assert.equal(res.terminal, true, "terminalWhen (level >= 3) must set terminal: true");
  assert.ok(Array.isArray(res.levels) && res.levels.length >= 2, `Expected >=2 level transitions recorded, got ${res.levels?.length}`);
  assert.equal(res.levels[0].enteredFrame, 1);
  assert.ok(res.levels[0].completedFrame >= 10, "Level 1 must record completedFrame");
  assert.ok(res.combat, "Result must populate combat metrics when combat fields are declared");
  assert.equal(res.combat.wins, 1);
  assert.equal(res.combat.kills, 6);
  assert.equal(res.combat.deaths, 2);
  assert.equal(res.combat.assists, 4);
  assert.equal(res.combat.kda, 5, "combat.kda must equal (6 + 4) / max(1, 2) = 5");
});

test("F3.T1.6 — Zero ROM modification guarantee under RAM-watch evaluation (oracle: ORIGINAL_REQUEST not changing cartridges themselves)", async () => {
  const watch = await loadContractModule("platforms/vm-watch.mjs", WATCH_EXPORTS);

  const romOriginal = loadFixtureBytes("zzt/beacon_hall.zzt");
  const shaBefore = sha256Hex(romOriginal);
  const inputDesc = Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "test/immutability-zzt",
    systemId: "zzt",
    extends: "pattern:zzt-world-standard",
  });

  const validation = watch.validateWatchDescriptor(watch.resolveWatchDescriptor(inputDesc));
  assert.equal(validation.ok, true);

  const adapter = await createSystemAdapter("zzt");
  try {
    assert.equal((await adapter.load(romOriginal)).ok, true);
    const ev = watch.createWatchEvaluator(watch.resolveWatchDescriptor(inputDesc), adapter);
    adapter.setInput({ dir: "right" });
    adapter.runFrame();
    ev.sample(1);
    const res = ev.finalize();
    assert.equal(res.valid, true);
    assert.equal(sha256Hex(romOriginal), shaBefore, "ROM buffer must remain bit-for-bit unmodified");
  } finally {
    adapter.dispose?.();
  }
});

// ===========================================================================
// Feature F4: Option 2 — Automatic Per-VM Full Tick Input Replays & Snapshots (5 tests)
// ===========================================================================

test("F4.T1.1 — createRecordedAdapter preserves Contract #3 across frame, instruction, and turn VMs (oracle: PROJECT.md Contract #2 & adapter-contract.mjs)", async () => {
  const replay = await loadContractModule("platforms/vm-replay.mjs", REPLAY_EXPORTS);
  const sampleSystems = ["wasm4", "chip8", "zzt", "zmachine", "pico8"];

  for (const sysId of sampleSystems) {
    const raw = await createSystemAdapter(sysId);
    const rom = loadFixtureBytes(POSITIVE_FIXTURES[sysId]);
    const romSha = sha256Hex(rom);
    const wrapped = replay.createRecordedAdapter(raw, {
      systemId: sysId,
      profileId: raw.describe().profileId,
      cartridgeSha256: romSha,
      keyframeInterval: 2,
    });
    try {
      assertAdapterContract(wrapped);
      assertRecordedAdapterContract(wrapped);
      assert.equal((await wrapped.load(rom)).ok, true, `${sysId} wrapped load must succeed`);
      wrapped.runFrame();
      wrapped.runFrame();
      wrapped.runFrame();

      const rec = wrapped.getReplayRecording();
      assert.equal(rec.schema, "id.vm-replay/v1", `${sysId} recording must use id.vm-replay/v1`);
      assert.equal(rec.systemId, sysId);
      assert.equal(rec.cartridgeSha256, romSha);
      assert.equal(rec.totalFrames, 3);
      assert.ok(Array.isArray(rec.events), `${sysId} recording must contain events[]`);
      assert.ok(Array.isArray(rec.checkpoints), `${sysId} recording must contain checkpoints[]`);
      assert.match(rec.finalStateSha256, /^[0-9a-f]{64}$/, `${sysId} finalStateSha256 must be 64-hex`);
    } finally {
      wrapped.dispose?.();
    }
  }
});

test("F4.T1.2 — Compact RLE/delta input recording omits redundant idle frames while replaying identically (oracle: PROJECT.md F4 RLE/delta compactness)", async () => {
  const replay = await loadContractModule("platforms/vm-replay.mjs", REPLAY_EXPORTS);
  const rom = loadFixtureBytes(POSITIVE_FIXTURES.chip8);
  const romSha = sha256Hex(rom);

  const raw = await createSystemAdapter("chip8");
  const wrapped = assertRecordedAdapterContract(
    replay.createRecordedAdapter(raw, {
      systemId: "chip8",
      profileId: "chip8",
      cartridgeSha256: romSha,
      keyframeInterval: 30,
    }),
  );

  let recorded;
  try {
    assert.equal((await wrapped.load(rom)).ok, true);
    for (let f = 0; f < 120; f++) {
      if (f === 0) wrapped.setInput({ keys: 0 });
      else if (f === 15) wrapped.setInput({ keys: 0x0010 });
      else if (f === 40) wrapped.setInput({ keys: 0 });
      wrapped.runFrame();
    }
    recorded = wrapped.getReplayRecording();
  } finally {
    wrapped.dispose?.();
  }

  assert.equal(recorded.totalFrames, 120);
  assert.ok(
    recorded.events.length <= 6,
    `Expected compact RLE/delta events (<=6 for 3 transitions over 120 frames), got ${recorded.events.length}`,
  );

  const fresh = await createSystemAdapter("chip8");
  try {
    const res = await replay.replayVmRecording({
      adapter: fresh,
      romBytes: rom,
      recording: recorded,
      verifyCheckpoints: true,
    });
    assert.equal(res.ok, true, `Headless replay failed: ${JSON.stringify(res.mismatch)}`);
    assert.equal(res.totalFrames, 120);
    assert.equal(res.finalStateSha256, recorded.finalStateSha256);
  } finally {
    fresh.dispose?.();
  }
});

test("F4.T1.3 — Periodic snapshots and instant seekToFrame() scrub match original framebuffer bit-for-bit across Tier S/M/L VMs (oracle: PROJECT.md F4 adaptive keyframes & seekToFrame)", async () => {
  const replay = await loadContractModule("platforms/vm-replay.mjs", REPLAY_EXPORTS);

  for (const sysId of ["zzt", "chip8", "dos"]) {
    const rom = loadFixtureBytes(POSITIVE_FIXTURES[sysId]);
    const raw = await createSystemAdapter(sysId);
    const wrapped = replay.createRecordedAdapter(raw, {
      systemId: sysId,
      profileId: raw.describe().profileId,
      cartridgeSha256: sha256Hex(rom),
      keyframeInterval: 3,
      maxKeyframes: 10,
    });
    try {
      assertRecordedAdapterContract(wrapped);
      assert.equal((await wrapped.load(rom)).ok, true);
      const fbAtFrame = new Map();
      for (let f = 1; f <= 8; f++) {
        if (sysId === "zzt" && f === 2) wrapped.setInput({ dir: "right" });
        wrapped.runFrame();
        fbAtFrame.set(f, sha256Hex(getFrameRgba(wrapped)));
      }

      const cps = wrapped.listCheckpoints();
      assert.ok(Array.isArray(cps) && cps.length >= 2, `${sysId} must capture periodic keyframes (got ${cps?.length})`);

      const seekRes = await wrapped.seekToFrame(5);
      assert.ok(seekRes === true || seekRes?.ok === true, `${sysId} seekToFrame(5) must succeed`);
      assert.equal(
        sha256Hex(getFrameRgba(wrapped)),
        fbAtFrame.get(5),
        `${sysId} seekToFrame(5) must reproduce frame 5 framebuffer bit-for-bit`,
      );
    } finally {
      wrapped.dispose?.();
    }
  }
});

test("F4.T1.4 — Deterministic headless replayVmRecording across directional ZZT, gamepad WASM-4, and text-turn Z-Machine (oracle: PROJECT.md Contract #2 replayVmRecording)", async () => {
  const replay = await loadContractModule("platforms/vm-replay.mjs", REPLAY_EXPORTS);

  const cases = [
    {
      sysId: "zzt",
      fixture: "zzt/beacon_hall.zzt",
      drive: (a) => {
        a.runFrame();
        a.setInput({ dir: "right" });
        a.runFrame();
      },
    },
    {
      sysId: "wasm4",
      fixture: "wasm4/counter-save.wasm",
      drive: (a) => {
        a.runFrame();
        a.setInput({ gamepad1: 1 });
        a.runFrame();
      },
    },
    {
      sysId: "zmachine",
      fixture: "zmachine/beacon.z3",
      drive: (a) => {
        a.runFrame();
        a.sendText("look");
        a.runFrame();
      },
    },
    {
      sysId: "makecode-arcade",
      fixture: "makecode-arcade/sprite_dash.mkcd",
      drive: (a) => {
        for (let i = 0; i < 6; i++) {
          a.setInput({ buttons: i % 2 === 0 ? 0x08 : 0x10 });
          a.runFrame();
        }
      },
    },
  ];

  for (const c of cases) {
    const rom = loadFixtureBytes(c.fixture);
    const romSha = sha256Hex(rom);
    const raw = await createSystemAdapter(c.sysId);
    const wrapped = replay.createRecordedAdapter(raw, {
      systemId: c.sysId,
      profileId: raw.describe().profileId,
      cartridgeSha256: romSha,
      keyframeInterval: 1,
    });
    let jsonStr;
    let origFbHash;
    let origRec;
    try {
      assertRecordedAdapterContract(wrapped);
      assert.equal((await wrapped.load(rom)).ok, true);
      c.drive(wrapped);
      origFbHash = sha256Hex(getFrameRgba(wrapped));
      origRec = wrapped.getReplayRecording();
      jsonStr = wrapped.exportReplayJson();
      assert.equal(typeof jsonStr, "string");
    } finally {
      wrapped.dispose?.();
    }

    const fresh = await createSystemAdapter(c.sysId);
    try {
      const parsed = JSON.parse(jsonStr);
      const res = await replay.replayVmRecording({
        adapter: fresh,
        romBytes: rom,
        recording: parsed,
        verifyCheckpoints: true,
      });
      assert.equal(res.ok, true, `${c.sysId} headless replay failed: ${JSON.stringify(res.mismatch)}`);
      assert.ok(res.checkpointsVerified >= 1, `${c.sysId} must verify >=1 checkpoint`);
      assert.equal(res.finalStateSha256, origRec.finalStateSha256);
      assert.equal(res.finalFbSha256, origFbHash);
    } finally {
      fresh.dispose?.();
    }
  }
});

test("F4.T1.5 — encodeVmReplayToRunFrames and decodeRunFramesToVmReplay lossless id.run/v1 round-trip (oracle: PROJECT.md Contract #2 id.run/v1 interop)", async () => {
  const replay = await loadContractModule("platforms/vm-replay.mjs", REPLAY_EXPORTS);
  const rom = loadFixtureBytes("zzt/beacon_hall.zzt");
  const romSha = sha256Hex(rom);

  const raw = await createSystemAdapter("zzt");
  const wrapped = replay.createRecordedAdapter(raw, {
    systemId: "zzt",
    profileId: raw.describe().profileId,
    cartridgeId: "zzt/beacon-hall",
    cartridgeSha256: romSha,
    keyframeInterval: 1,
  });

  let origRec;
  try {
    assertRecordedAdapterContract(wrapped);
    assert.equal((await wrapped.load(rom)).ok, true);
    wrapped.runFrame();
    wrapped.setInput({ dir: "right" });
    wrapped.runFrame();
    origRec = wrapped.getReplayRecording();
  } finally {
    wrapped.dispose?.();
  }

  const encoded = replay.encodeVmReplayToRunFrames(origRec, {
    appId: "zzt-beacon-hall",
    modeRoot: "system",
    boardId: "main",
  });
  assert.equal(encoded.header.format, "id.run/v1");
  assert.equal(encoded.header.modeRoot, "system");
  assert.ok(Array.isArray(encoded.frames) && encoded.frames.length >= 2, "Encoded frames must include start/input/end frames");

  const decoded = replay.decodeRunFramesToVmReplay(encoded.header, encoded.frames);
  assert.equal(decoded.schema, "id.vm-replay/v1");
  assert.equal(decoded.systemId, "zzt");
  assert.equal(decoded.cartridgeSha256, romSha);
  assert.equal(decoded.totalFrames, origRec.totalFrames);

  const fresh = await createSystemAdapter("zzt");
  try {
    const res = await replay.replayVmRecording({
      adapter: fresh,
      romBytes: rom,
      recording: decoded,
      verifyCheckpoints: true,
    });
    assert.equal(res.ok, true);
    assert.equal(res.finalStateSha256, origRec.finalStateSha256);
  } finally {
    fresh.dispose?.();
  }
});

// ===========================================================================
// Feature F5: Option 3 — Simple, Guaranteed-Zero-Impact Opt-In Host ABI (5 tests)
// ===========================================================================

test("F5.T1.1 — Conditional env.id_telemetry_v1 import on wasm4 captures opt-in guest events while beacon.wasm stays untouched (oracle: PROJECT.md F5 & Contract #3)", async () => {
  await loadContractModule("platforms/vm-telemetry.mjs");

  const optInRom = buildWasm4TelemetryGuest({ kind: "score", boardId: 0, value: 420, aux: 7 });
  const optInAdapter = await createSystemAdapter("wasm4", { extraOpts: { enableTelemetry: true } });
  try {
    const loaded = await optInAdapter.load(optInRom);
    assert.equal(loaded.ok, true, `Opt-in WASM-4 telemetry guest must load: ${JSON.stringify(loaded)}`);
    optInAdapter.runFrame();
    assert.equal(typeof optInAdapter.getTelemetryEvents, "function", "wasm4 adapter must expose getTelemetryEvents()");
    const events = optInAdapter.getTelemetryEvents();
    assert.ok(Array.isArray(events) && events.length >= 1, "Opt-in guest must emit >=1 telemetry event");
    assert.equal(events[0].kind, "score");
    assert.equal(events[0].boardId, 0);
    assert.equal(events[0].value, 420);
  } finally {
    optInAdapter.dispose?.();
  }

  // Existing unmodified fixture (does NOT declare env.id_telemetry_v1)
  const beaconAdapter = await createSystemAdapter("wasm4");
  try {
    const beaconRom = loadFixtureBytes("wasm4/beacon.wasm");
    assert.equal((await beaconAdapter.load(beaconRom)).ok, true);
    beaconAdapter.runFrame();
    beaconAdapter.runFrame();
    assert.equal(
      sha256Hex(getFrameRgba(beaconAdapter)).slice(0, 16),
      PRE_R5_FB_BASELINES.wasm4,
      "wasm4/beacon.wasm framebuffer must remain bit-exact to pre-R5 baseline",
    );
    const beaconEvents = typeof beaconAdapter.getTelemetryEvents === "function" ? beaconAdapter.getTelemetryEvents() : [];
    assert.equal(beaconEvents.length, 0, "Unmodified beacon.wasm must emit 0 telemetry events");
  } finally {
    beaconAdapter.dispose?.();
  }
});

test("F5.T1.2 — Read-only '@IDTV1:' trace prefix parser produces Contract #3 events without mutating VM state (oracle: PROJECT.md F5 trace parser)", async () => {
  const telemetry = await loadContractModule("platforms/vm-telemetry.mjs");
  const parseFn =
    telemetry.parseTelemetryTraceLine ??
    telemetry.parseTraceTelemetry ??
    telemetry.parseTelemetryLine;
  assert.equal(
    typeof parseFn,
    "function",
    `vm-telemetry.mjs must export a trace line parser (available: [${Object.keys(telemetry).join(", ")}])`,
  );

  const e1 = parseFn("@IDTV1:score,0,1500", 12);
  assert.ok(e1 && typeof e1 === "object", "Must parse valid @IDTV1:score line");
  assert.equal(e1.kind, "score");
  assert.equal(e1.boardId, 0);
  assert.equal(e1.value, 1500);

  const e2 = parseFn("@IDTV1:level,0,2,12000", 24);
  assert.ok(e2 && e2.kind === "level" && e2.value === 2, "Must parse @IDTV1:level line");

  const e3 = parseFn("@IDTV1:finish,1,45200", 60);
  assert.ok(e3 && e3.kind === "finish" && e3.boardId === 1 && e3.value === 45200, "Must parse @IDTV1:finish line");

  const ignored = parseFn("normal debug print hello world", 1);
  assert.equal(ignored, null, "Non-prefixed trace strings must return null");
});

test("F5.T1.3 — Uxn manifest-gated 0xF0..0xFF preserves deny-probe.rom 100% by default (oracle: PROJECT.md F5 & uxn_core.zig default-deny)", async () => {
  await loadContractModule("platforms/vm-telemetry.mjs");
  const adapter = await createSystemAdapter("uxn");
  try {
    const denyRom = loadFixtureBytes("uxn/deny-probe.rom");
    assert.equal((await adapter.load(denyRom)).ok, true);
    adapter.runFrame();
    const denials = adapter.getDeviceDenials();
    assert.equal(denials.total, 16, `uxn/deny-probe.rom total denials must stay 16, got ${denials.total}`);
    assert.equal(
      denials.byDevice["reserved-0xf0"],
      2,
      `uxn/deny-probe.rom reserved-0xf0 denials must stay 2 by default, got ${denials.byDevice["reserved-0xf0"]}`,
    );
  } finally {
    adapter.dispose?.();
  }
});

test("F5.T1.4 — Bit-exact zero-impact proof across ALL 25 VMs and 20 zero-import Zig cores (oracle: ORIGINAL_REQUEST guarantee no impact & PRE_R5_FB_BASELINES)", async () => {
  await loadContractModule("platforms/vm-telemetry.mjs");

  // 1) All 20 unique Zig cores still have 0 WASM imports
  const checkedCores = new Set();
  for (const sysId of ALL_23_ZIG_SYSTEMS) {
    const coreRel = CORE_WASM_REL_ALL_23[sysId];
    if (checkedCores.has(coreRel)) continue;
    checkedCores.add(coreRel);
    const coreBytes = loadFixtureBytes(coreRel);
    const inspected = inspectWasmBinary(coreBytes);
    assert.equal(inspected.ok, true, `${coreRel} failed zero-import W3C WASM inspection: ${inspected.errors.join("; ")}`);
    assert.equal(inspected.imports.length, 0, `${coreRel} must have 0 WASM imports`);
  }

  // 2) All 25 VMs match pre-R5 frame-2 FB baseline bit-for-bit & preserve ALLOWED_DIAGNOSTIC_KEYS
  for (const sysId of ALL_25_SYSTEMS) {
    const adapter = await createSystemAdapter(sysId);
    try {
      const rom = loadFixtureBytes(POSITIVE_FIXTURES[sysId]);
      assert.equal((await adapter.load(rom)).ok, true, `${sysId} fixture must load`);
      adapter.runFrame();
      adapter.runFrame();

      const fbPrefix = sha256Hex(getFrameRgba(adapter)).slice(0, 16);
      assert.equal(
        fbPrefix,
        PRE_R5_FB_BASELINES[sysId],
        `${sysId} default execution diverged from pre-R5 framebuffer baseline`,
      );
      const diagCheck = validateDiagnostics(adapter.getDiagnostics());
      assert.equal(
        diagCheck.ok,
        true,
        `${sysId} getDiagnostics() leaked non-allowlisted keys: ${JSON.stringify(diagCheck.errors)}`,
      );
    } finally {
      adapter.dispose?.();
    }
  }
});

test("F5.T1.5 — Telemetry events integrate cleanly into createRecordedAdapter and replayVmRecording when enableTelemetry: true (oracle: PROJECT.md Contracts #2 & #3)", async () => {
  await loadContractModule("platforms/vm-telemetry.mjs");
  const replay = await loadContractModule("platforms/vm-replay.mjs", REPLAY_EXPORTS);

  const rom = buildWasm4TelemetryGuest({ kind: "score", boardId: 0, value: 999 });
  const romSha = sha256Hex(rom);

  const raw = await createSystemAdapter("wasm4", { extraOpts: { enableTelemetry: true } });
  const wrapped = replay.createRecordedAdapter(raw, {
    systemId: "wasm4",
    profileId: "wasm4-v1",
    cartridgeSha256: romSha,
    enableTelemetry: true,
    keyframeInterval: 1,
  });

  let liveEvents;
  let recording;
  try {
    assertRecordedAdapterContract(wrapped);
    assert.equal((await wrapped.load(rom)).ok, true);
    wrapped.runFrame();
    wrapped.runFrame();
    liveEvents = wrapped.getTelemetryEvents();
    recording = wrapped.getReplayRecording();
  } finally {
    wrapped.dispose?.();
  }

  assert.ok(Array.isArray(liveEvents) && liveEvents.length >= 2, "Live wrapped adapter must capture telemetry events");

  const fresh = await createSystemAdapter("wasm4", { extraOpts: { enableTelemetry: true } });
  try {
    const replayed = await replay.replayVmRecording({
      adapter: fresh,
      romBytes: rom,
      recording,
      verifyCheckpoints: true,
    });
    assert.equal(replayed.ok, true);
    assert.deepEqual(
      replayed.telemetryEvents,
      liveEvents,
      "Headless replay must reproduce identical telemetryEvents[]",
    );
  } finally {
    fresh.dispose?.();
  }
});

// ===========================================================================
// Feature F6: Option 4 — Isolated Local Personal Bests (id.vm-pb/v1) (5 tests)
// ===========================================================================

test("F6.T1.1 — buildPersonalBestKey uses isolated id:pb:v1: namespace distinct from id:vm:v1: (oracle: PROJECT.md Contract #4 & save-envelope.mjs)", async () => {
  const saveEnv = await loadContractModule("platforms/save-envelope.mjs", PB_EXPORTS);
  const sha = "a".repeat(64);
  const pbKey = saveEnv.buildPersonalBestKey({
    systemId: "wasm4",
    profileId: "wasm4-v1",
    cartDigestSha256: sha,
  });
  const saveKey = saveEnv.buildSaveKey("wasm4", "wasm4-v1", sha);

  assert.ok(pbKey.startsWith("id:pb:v1:"), `Expected id:pb:v1: prefix, got "${pbKey}"`);
  assert.notEqual(pbKey, saveKey, "Personal best key must NEVER collide with save-state key");
});

test("F6.T1.2 — createPersonalBestEnvelope and validatePersonalBestEnvelope produce deep-frozen id.vm-pb/v1 envelopes (oracle: PROJECT.md Contract #4)", async () => {
  const saveEnv = await loadContractModule("platforms/save-envelope.mjs", PB_EXPORTS);
  const sha = "b".repeat(64);
  const env = saveEnv.createPersonalBestEnvelope({
    systemId: "glulx",
    profileId: "glulx-v3",
    cartId: "glulx/beacon",
    sha256: sha,
    records: [
      { boardId: "main", metric: "points", sort: "desc", value: 150, recordedAt: 1700000000000 },
    ],
  });

  assert.equal(env.schema, "id.vm-pb/v1");
  assert.equal(Object.isFrozen(env), true, "PB envelope must be deep-frozen");
  assert.equal(env.records[0].trust, "self_reported", "Option 4 PB records must carry trust: self_reported");

  const v = saveEnv.validatePersonalBestEnvelope(env, {
    systemId: "glulx",
    profileId: "glulx-v3",
    sha256: sha,
  });
  assert.equal(v.ok, true, `PB envelope validation failed: ${JSON.stringify(v)}`);
});

test("F6.T1.3 — upsertPersonalBestRecord enforces DESC (higher wins) and ASC (lower wins) independently per board (oracle: PROJECT.md Contract #4 multi-board PB upsert)", async () => {
  const saveEnv = await loadContractModule("platforms/save-envelope.mjs", PB_EXPORTS);
  const sha = "c".repeat(64);
  let env = saveEnv.createPersonalBestEnvelope({
    systemId: "nes",
    profileId: "ntsc-nrom-homebrew",
    cartId: "nes/racer",
    sha256: sha,
    records: [],
  });

  // DESC board: 100 -> 250 (replaces) -> 180 (keeps 250)
  env = unwrapPbUpsert(saveEnv.upsertPersonalBestRecord(env, { boardId: "main", metric: "score", sort: "desc", value: 100, recordedAt: 1 }));
  env = unwrapPbUpsert(saveEnv.upsertPersonalBestRecord(env, { boardId: "main", metric: "score", sort: "desc", value: 250, recordedAt: 2 }));
  env = unwrapPbUpsert(saveEnv.upsertPersonalBestRecord(env, { boardId: "main", metric: "score", sort: "desc", value: 180, recordedAt: 3 }));

  // ASC board: 45000 -> 41200 (replaces) -> 48000 (keeps 41200)
  env = unwrapPbUpsert(saveEnv.upsertPersonalBestRecord(env, { boardId: "track:1", metric: "timeMs", sort: "asc", value: 45000, recordedAt: 4 }));
  env = unwrapPbUpsert(saveEnv.upsertPersonalBestRecord(env, { boardId: "track:1", metric: "timeMs", sort: "asc", value: 41200, recordedAt: 5 }));
  env = unwrapPbUpsert(saveEnv.upsertPersonalBestRecord(env, { boardId: "track:1", metric: "timeMs", sort: "asc", value: 48000, recordedAt: 6 }));

  const mainRec = env.records.find((r) => r.boardId === "main");
  const trackRec = env.records.find((r) => r.boardId === "track:1");
  assert.equal(mainRec?.value, 250, "DESC board must keep higher value 250");
  assert.equal(trackRec?.value, 41200, "ASC board must keep lower timeMs 41200");
});

test("F6.T1.4 — Restoring an older id.vm-save/v1 state NEVER wipes or mutates id.vm-pb/v1 personal bests (oracle: PROJECT.md F6 save decoupling)", async () => {
  const saveEnv = await loadContractModule("platforms/save-envelope.mjs", PB_EXPORTS);
  const adapter = await createSystemAdapter("wasm4");
  try {
    const rom = loadFixtureBytes("wasm4/counter-save.wasm");
    const sha = sha256Hex(rom);
    assert.equal((await adapter.load(rom)).ok, true);
    adapter.runFrame();
    const earlySnap = adapter.snapshot();
    assert.equal(earlySnap.ok, true);

    const pbStore = new Map();
    const pbKey = saveEnv.buildPersonalBestKey({
      systemId: "wasm4",
      profileId: "wasm4-v1",
      cartDigestSha256: sha,
    });
    const pbEnv = saveEnv.createPersonalBestEnvelope({
      systemId: "wasm4",
      profileId: "wasm4-v1",
      cartId: "wasm4/counter-save",
      sha256: sha,
      records: [{ boardId: "main", metric: "score", sort: "desc", value: 99, recordedAt: 10 }],
    });
    pbStore.set(pbKey, pbEnv);

    // Schema isolation check: validateSaveEnvelope must reject id.vm-pb/v1
    const wrongSchema = saveEnv.validateSaveEnvelope(pbEnv);
    assert.equal(wrongSchema.ok, false, "validateSaveEnvelope must reject id.vm-pb/v1 envelopes");

    // Advance and restore older save state
    adapter.setInput({ gamepad1: 1 });
    adapter.runFrame();
    assert.equal(adapter.restore(earlySnap.envelope ?? earlySnap).ok, true);

    const preserved = pbStore.get(pbKey);
    assert.equal(preserved.records[0].value, 99, "PB value must remain untouched after save-state restore");
  } finally {
    adapter.dispose?.();
  }
});

test("F6.T1.5 — Option 4 PB envelopes work for ANY app or cartridge without RAM-watch, supporting level/racing/KDA metrics (oracle: ORIGINAL_REQUEST even ones without scores)", async () => {
  const saveEnv = await loadContractModule("platforms/save-envelope.mjs", PB_EXPORTS);
  const sha = sha256Hex(loadFixtureBytes("dos/homebrew.com"));

  let env = saveEnv.createPersonalBestEnvelope({
    systemId: "dos",
    profileId: "dos-homebrew",
    cartId: "dos/unwatched-custom",
    sha256: sha,
    records: [],
  });
  env = unwrapPbUpsert(
    saveEnv.upsertPersonalBestRecord(env, {
      boardId: "level:1",
      metric: "timeMs",
      sort: "asc",
      value: 31400,
      levelId: "level:1",
      metrics: { laps: 3, bestLapMs: 10100 },
      recordedAt: 100,
    }),
  );
  env = unwrapPbUpsert(
    saveEnv.upsertPersonalBestRecord(env, {
      boardId: "match:kda",
      metric: "kda",
      sort: "desc",
      value: 4.5,
      metrics: { wins: 3, losses: 1, kills: 9, deaths: 2, assists: 0 },
      recordedAt: 200,
    }),
  );

  const v = saveEnv.validatePersonalBestEnvelope(env, {
    systemId: "dos",
    profileId: "dos-homebrew",
    sha256: sha,
  });
  assert.equal(v.ok, true);
  assert.equal(env.records.length, 2);
  assert.equal(env.records.every((r) => r.trust === "self_reported"), true);
});
