import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { sha256Hex } from "../sha256.mjs";
import { defaultRegistry } from "../system-registry.mjs";
import {
  VM_REPLAY_SCHEMA,
  VM_REPLAY_MAX_TEXT_LEN,
  SNAPSHOT_TIERS,
  createRecordedAdapter,
  validateVmReplayRecording,
  computeRecordingSha256,
  replayVmRecording,
  encodeVmReplayToRunFrames,
  decodeRunFramesToVmReplay,
} from "../vm-replay.mjs";
import {
  reimportRunBundle,
  exportRunJson,
  exportRunPack,
} from "../../../id/examples/roc-web-wasm/web/live-session.mjs";
import { createWasm4Adapter } from "../adapters/wasm4.mjs";
import { createMicrow8Adapter } from "../adapters/microw8.mjs";
import { createChip8Adapter } from "../adapters/chip8.mjs";
import { createPico8Adapter } from "../adapters/pico8.mjs";
import { createTic80Adapter } from "../adapters/tic80.mjs";
import { createLiko12Adapter } from "../adapters/liko12.mjs";
import { createPyxelAdapter } from "../adapters/pyxel.mjs";
import { createLowresNxAdapter } from "../adapters/lowres-nx.mjs";
import { createUxnAdapter } from "../adapters/uxn.mjs";
import { createVircon32Adapter } from "../adapters/vircon32.mjs";
import { createZztAdapter } from "../adapters/zzt.mjs";
import { createMakeCodeArcadeAdapter } from "../adapters/makecode-arcade.mjs";
import { createZmachineAdapter } from "../adapters/zmachine.mjs";
import { createGlulxAdapter } from "../adapters/glulx.mjs";
import { createNesAdapter } from "../adapters/nes.mjs";
import { createGbAdapter, createGbcAdapter } from "../adapters/gb.mjs";
import { createGbaAdapter } from "../adapters/gba.mjs";
import { createDosAdapter } from "../adapters/dos.mjs";
import { createSnesAdapter } from "../adapters/snes.mjs";
import { createGenesisAdapter } from "../adapters/genesis.mjs";
import { createPsxAdapter } from "../adapters/psx.mjs";
import { createN64Adapter } from "../adapters/n64.mjs";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const FIXTURES_DIR = path.resolve(__dirname, "../fixtures");

const modCache = new Map();
function loadMod(relPath) {
  if (!modCache.has(relPath)) {
    modCache.set(relPath, new WebAssembly.Module(fs.readFileSync(path.join(FIXTURES_DIR, relPath))));
  }
  return modCache.get(relPath);
}

function buildUxnTelemetryRom() {
  const code = [];
  const deoByte = (port, val) => {
    code.push(0x80, val & 0xff, 0x80, port & 0xff, 0x17);
  };
  deoByte(0xf0, 0); // kind = score
  deoByte(0xf1, 0x03); // flags = 3
  deoByte(0xf2, 0x00);
  deoByte(0xf3, 0x05); // boardId = 5
  deoByte(0xf4, 0x00);
  deoByte(0xf5, 0x00);
  deoByte(0xf6, 0x01);
  deoByte(0xf7, 0xf4); // valueLo = 500
  deoByte(0xf8, 0x00);
  deoByte(0xf9, 0x00);
  deoByte(0xfa, 0x00);
  deoByte(0xfb, 0x00);
  deoByte(0xfc, 0x00);
  deoByte(0xfd, 0x2a); // aux1 = 42
  deoByte(0xfe, 0x07); // aux2 = 7
  deoByte(0xff, 0x01); // commit
  code.push(0x00); // BRK
  return new Uint8Array(code);
}

test("Contract #2 deterministic record -> replay -> verified_replay across all 25 VMs with precompiled coreWasmModule (oracle: bit-identical state, frame & watch parity)", () => {
  const chip8Mod = loadMod("chip8/core/chip8_core.wasm");
  const gbMod = loadMod("gb/core/gb_core.wasm");

  const specs = [
    {
      name: "wasm4/counter-save",
      rom: "wasm4/counter-save.wasm",
      make: () => createWasm4Adapter(),
      drive: (a) => {
        a.keyDown("z"); a.runFrame();
        a.keyUp("z"); a.runFrame();
        a.keyDown("z"); a.runFrame();
      },
      minScore: 2,
    },
    {
      name: "microw8/beacon",
      rom: "microw8/beacon.uw8",
      make: () => createMicrow8Adapter(),
      drive: (a) => { for (let i = 0; i < 6; i++) a.runFrame(); },
      minScore: 1,
    },
    {
      name: "chip8/beacon",
      rom: "chip8/beacon.ch8",
      mod: chip8Mod,
      make: (m) => createChip8Adapter({ coreWasmModule: m }),
      drive: (a) => { a.resume(); a.keyDown("5"); for (let i = 0; i < 8; i++) a.runFrame(); a.keyUp("5"); a.runFrame(); },
      minScore: 1,
    },
    {
      name: "superchip/beacon-schip",
      rom: "chip8/beacon-schip.sc8",
      mod: chip8Mod,
      make: (m) => createChip8Adapter({ profileId: "superchip", coreWasmModule: m }),
      drive: (a) => { a.resume(); for (let i = 0; i < 6; i++) a.runFrame(); },
      minScore: 1,
    },
    {
      name: "xochip/beacon-xochip",
      rom: "chip8/beacon-xochip.xo8",
      mod: chip8Mod,
      make: (m) => createChip8Adapter({ profileId: "xochip", coreWasmModule: m }),
      drive: (a) => { a.resume(); for (let i = 0; i < 6; i++) a.runFrame(); },
      minScore: 1,
    },
    {
      name: "pico8/beacon",
      rom: "pico8/beacon.p8",
      mod: loadMod("pico8/core/pico8_core.wasm"),
      make: (m) => createPico8Adapter({ coreWasmModule: m }),
      drive: (a) => { a.keyDown("z"); a.runFrame(); a.keyUp("z"); a.runFrame(); },
      minScore: 1,
    },
    {
      name: "tic80/beacon",
      rom: "tic80/beacon.tic",
      mod: loadMod("tic80/core/tic80_core.wasm"),
      make: (m) => createTic80Adapter({ coreWasmModule: m }),
      drive: (a) => { a.keyDown("z"); a.runFrame(); a.keyUp("z"); a.runFrame(); },
      minScore: 1,
    },
    {
      name: "liko12/scout",
      rom: "liko12/scout.lk12",
      mod: loadMod("liko12/core/liko12_core.wasm"),
      make: (m) => createLiko12Adapter({ coreWasmModule: m }),
      drive: (a) => { a.keyDown("z"); a.runFrame(); a.keyUp("z"); a.runFrame(); },
      minScore: 1,
    },
    {
      name: "pyxel/beacon",
      rom: "pyxel/beacon.pyxapp",
      mod: loadMod("pyxel/core/pyxel_core.wasm"),
      make: (m) => createPyxelAdapter({ coreWasmModule: m }),
      drive: (a) => { a.keyDown("z"); a.runFrame(); a.keyUp("z"); a.runFrame(); },
      minScore: 1,
    },
    {
      name: "lowres-nx/starbox",
      rom: "lowres-nx/starbox.nx",
      mod: loadMod("lowres-nx/core/lowres_nx_core.wasm"),
      make: (m) => createLowresNxAdapter({ coreWasmModule: m }),
      drive: (a) => { a.keyDown("z"); a.runFrame(); a.runFrame(); a.keyUp("z"); a.runFrame(); },
      minScore: 1,
    },
    {
      name: "uxn/beacon",
      rom: "uxn/beacon.rom",
      mod: loadMod("uxn/core/uxn_core.wasm"),
      make: (m) => createUxnAdapter({ coreWasmModule: m }),
      drive: (a) => { a.keyDown("ArrowRight"); for (let i = 0; i < 4; i++) a.runFrame(); },
      minScore: 1,
    },
    {
      name: "vircon32/beacon",
      rom: "vircon32/beacon.v32",
      mod: loadMod("vircon32/core/vircon32_core.wasm"),
      make: (m) => createVircon32Adapter({ coreWasmModule: m }),
      drive: (a) => { for (let i = 0; i < 4; i++) a.runFrame(); },
      minScore: 1,
    },
    {
      name: "zzt/beacon-hall",
      rom: "zzt/beacon_hall.zzt",
      mod: loadMod("zzt/core/zzt_core.wasm"),
      make: (m) => createZztAdapter({ coreWasmModule: m }),
      drive: (a) => { a.keyDown("ArrowRight"); for (let i = 0; i < 10; i++) a.runFrame(); },
      minScore: 10,
    },
    {
      name: "makecode-arcade/sprite-dash",
      rom: "makecode-arcade/sprite_dash.mkcd",
      mod: loadMod("makecode-arcade/core/makecode_arcade_core.wasm"),
      make: (m) => createMakeCodeArcadeAdapter({ coreWasmModule: m }),
      drive: (a) => { a.keyDown("ArrowRight"); for (let i = 0; i < 4; i++) a.runFrame(); a.keyUp("ArrowRight"); a.runFrame(); },
      minScore: 10,
    },
    {
      name: "zmachine/beacon",
      rom: "zmachine/beacon.z3",
      mod: loadMod("zmachine/core/zmachine_core.wasm"),
      make: (m) => createZmachineAdapter({ coreWasmModule: m }),
      drive: (a) => { a.runFrame(); a.sendText("take"); a.runFrame(); a.sendText("go"); a.runFrame(); },
      minScore: 100,
    },
    {
      name: "glulx/beacon",
      rom: "glulx/beacon.ulx",
      mod: loadMod("glulx/core/glulx_core.wasm"),
      make: (m) => createGlulxAdapter({ coreWasmModule: m }),
      drive: (a) => { a.runFrame(); a.sendText("take"); a.runFrame(); a.sendText("go"); a.runFrame(); },
      minScore: 100,
    },
    {
      name: "nes/homebrew",
      rom: "nes/homebrew.nes",
      mod: loadMod("nes/core/nes_core.wasm"),
      make: (m) => createNesAdapter({ coreWasmModule: m }),
      drive: (a) => { a.keyDown("z"); for (let i = 0; i < 4; i++) a.runFrame(); a.keyUp("z"); a.runFrame(); },
      minScore: 1,
    },
    {
      name: "gba/homebrew",
      rom: "gba/homebrew.gba",
      mod: loadMod("gba/core/gba_core.wasm"),
      make: (m) => createGbaAdapter({ coreWasmModule: m }),
      drive: (a) => { a.keyDown("z"); for (let i = 0; i < 4; i++) a.runFrame(); a.keyUp("z"); a.runFrame(); },
      minScore: 1,
    },
    {
      name: "gb/homebrew",
      rom: "gb/homebrew.gb",
      mod: gbMod,
      make: (m) => createGbAdapter({ coreWasmModule: m }),
      drive: (a) => { a.keyDown("z"); for (let i = 0; i < 4; i++) a.runFrame(); },
      minScore: 1,
    },
    {
      name: "gbc/homebrew",
      rom: "gb/homebrew.gbc",
      mod: gbMod,
      make: (m) => createGbcAdapter({ coreWasmModule: m }),
      drive: (a) => { a.keyDown("z"); for (let i = 0; i < 4; i++) a.runFrame(); },
      minScore: 1,
    },
    {
      name: "dos/homebrew",
      rom: "dos/homebrew.com",
      mod: loadMod("dos/core/dos_core.wasm"),
      make: (m) => createDosAdapter({ coreWasmModule: m }),
      drive: (a) => { for (let i = 0; i < 4; i++) a.runFrame(); },
      minScore: 1,
    },
    {
      name: "snes/homebrew",
      rom: "snes/homebrew.sfc",
      mod: loadMod("snes/core/snes_core.wasm"),
      make: (m) => createSnesAdapter({ coreWasmModule: m }),
      drive: (a) => { a.keyDown("z"); for (let i = 0; i < 4; i++) a.runFrame(); },
      minScore: 1,
    },
    {
      name: "genesis/homebrew",
      rom: "genesis/homebrew-genesis.gen",
      mod: loadMod("genesis/core/genesis_core.wasm"),
      make: (m) => createGenesisAdapter({ coreWasmModule: m }),
      drive: (a) => { for (let i = 0; i < 4; i++) a.runFrame(); },
      minScore: 1,
    },
    {
      name: "psx/homebrew",
      rom: "psx/homebrew.exe",
      mod: loadMod("psx/core/psx_core.wasm"),
      make: (m) => createPsxAdapter({ coreWasmModule: m }),
      drive: (a) => { for (let i = 0; i < 4; i++) a.runFrame(); },
      minScore: 1,
    },
    {
      name: "n64/homebrew",
      rom: "n64/homebrew.z64",
      mod: loadMod("n64/core/n64_core.wasm"),
      make: (m) => createN64Adapter({ coreWasmModule: m }),
      drive: (a) => { for (let i = 0; i < 4; i++) a.runFrame(); },
      minScore: 1,
    },
  ];

  assert.equal(specs.length, 25, "must cover all 25 VM profiles");

  for (const s of specs) {
    const romBytes = fs.readFileSync(path.join(FIXTURES_DIR, s.rom));
    const recAdapter = createRecordedAdapter(s.make(s.mod), {
      keyframeInterval: 2,
      maxKeyframes: 4,
    });

    // Verify all 6 Contract #2 methods exist on wrapped adapter
    assert.equal(typeof recAdapter.getReplayRecording, "function");
    assert.equal(typeof recAdapter.exportReplayJson, "function");
    assert.equal(typeof recAdapter.listCheckpoints, "function");
    assert.equal(typeof recAdapter.seekToFrame, "function");
    assert.equal(typeof recAdapter.getLiveWatchHud, "function");
    assert.equal(typeof recAdapter.getTelemetryEvents, "function");

    assert.equal(recAdapter.load(romBytes).ok, true, `${s.name} initial load failed`);
    s.drive(recAdapter);

    // Live watch HUD & telemetry events on every VM (never undefined!)
    const hud = recAdapter.getLiveWatchHud();
    assert.ok(hud, `${s.name} expected live watch HUD`);
    const liveTel = recAdapter.getTelemetryEvents();
    assert.ok(Array.isArray(liveTel), `${s.name} getTelemetryEvents() must return array`);

    // Checkpoints captured with both stateSha256 & fbSha256
    const cps = recAdapter.listCheckpoints();
    assert.ok(cps.length >= 1, `${s.name} expected at least 1 periodic checkpoint`);
    assert.equal(typeof cps[0].stateSha256, "string");
    assert.equal(typeof cps[0].fbSha256, "string");

    // getReplayRecording() & exportReplayJson() round-trip
    const recording = recAdapter.getReplayRecording();
    assert.equal(recording.schema, VM_REPLAY_SCHEMA);
    assert.equal(recording.cartridgeSha256, sha256Hex(romBytes));
    assert.equal(typeof recording.finalStateSha256, "string");
    assert.equal(typeof recording.finalFbSha256, "string");

    const exportedJson = recAdapter.exportReplayJson();
    const parsedCheck = validateVmReplayRecording(JSON.parse(exportedJson));
    assert.equal(parsedCheck.ok, true, `${s.name} exportReplayJson validation failed: ${parsedCheck.reason}`);
    assert.equal(parsedCheck.value.recordingSha256, recording.recordingSha256);

    // Lossless Contract #2 id.run/v1 { header, frames } codec round-trip
    const { header, frames } = encodeVmReplayToRunFrames(recording, {
      appId: s.name,
      modeRoot: "system",
      boardId: "main",
    });
    assert.equal(header.format, "id.run/v1");
    assert.ok(Array.isArray(frames) && frames.length >= 2);
    const decoded = decodeRunFramesToVmReplay(header, frames);
    assert.equal(decoded.recordingSha256, recording.recordingSha256);
    assert.equal(decoded.totalFrames, recording.totalFrames);

    // Fresh adapter headless verification returning Contract #2 shape
    const verifyRes = replayVmRecording({
      adapter: s.make(s.mod),
      romBytes,
      coreWasmModule: s.mod,
      recording: decoded,
      verifyCheckpoints: true,
    });
    assert.equal(verifyRes.ok, true, `${s.name} replay failed: ${verifyRes.code} ${verifyRes.reason}`);
    assert.equal(verifyRes.totalFrames, recording.totalFrames);
    assert.equal(verifyRes.finalStateSha256, recording.finalStateSha256);
    assert.equal(verifyRes.finalFbSha256, recording.finalFbSha256);
    assert.equal(verifyRes.checkpointsVerified, cps.length);
    assert.ok(verifyRes.watchResult && verifyRes.watchResult.valid);
    assert.ok(Array.isArray(verifyRes.telemetryEvents));
    assert.equal(verifyRes.verified, true);
    assert.equal(verifyRes.trust, "verified_replay");
    assert.ok(verifyRes.watchResult.boards.length >= 1);
    assert.ok(
      verifyRes.watchResult.boards[0].value >= s.minScore,
      `${s.name} expected verified score >= ${s.minScore}, got ${verifyRes.watchResult.boards[0].value}`,
    );
  }
});

test("Contract #2 adaptive Tier S/M/L periodic snapshots, ring buffer eviction, and O(1)+fast-forward seekToFrame (oracle: bit-exact scrub & tip hash preservation)", () => {
  assert.equal(SNAPSHOT_TIERS.S.maxBytes, 131_072);
  assert.equal(SNAPSHOT_TIERS.M.maxBytes, 1_048_576);
  assert.equal(SNAPSHOT_TIERS.L.maxBytes, Infinity);

  // 1. Auto-tier classification across Tier S (zmachine, wasm4), Tier M (nes), Tier L (dos, psx, n64)
  {
    const zmRec = createRecordedAdapter(
      createZmachineAdapter({ coreWasmModule: loadMod("zmachine/core/zmachine_core.wasm") }),
    );
    zmRec.load(fs.readFileSync(path.join(FIXTURES_DIR, "zmachine/beacon.z3")));
    zmRec.runFrame();
    assert.equal(zmRec.getKeyframeStats().tier, "S");
    assert.equal(zmRec.getKeyframeStats().keyframeInterval, 1);
    assert.equal(zmRec.listCheckpoints().length, 1);

    const w4Rec = createRecordedAdapter(createWasm4Adapter(), { keyframeInterval: 1 });
    w4Rec.load(fs.readFileSync(path.join(FIXTURES_DIR, "wasm4/counter-save.wasm")));
    w4Rec.runFrame();
    assert.equal(w4Rec.getKeyframeStats().tier, "S");

    const nesRec = createRecordedAdapter(
      createNesAdapter({ coreWasmModule: loadMod("nes/core/nes_core.wasm") }),
      { keyframeInterval: 1 },
    );
    nesRec.load(fs.readFileSync(path.join(FIXTURES_DIR, "nes/homebrew.nes")));
    nesRec.runFrame();
    assert.equal(nesRec.getKeyframeStats().tier, "M");

    const dosRec = createRecordedAdapter(
      createDosAdapter({ coreWasmModule: loadMod("dos/core/dos_core.wasm") }),
      { keyframeInterval: 1 },
    );
    dosRec.load(fs.readFileSync(path.join(FIXTURES_DIR, "dos/homebrew.com")));
    dosRec.runFrame();
    assert.equal(dosRec.getKeyframeStats().tier, "L");
  }

  // 2. Bounded ring buffer eviction & exact seekToFrame across frame 0, evicted frame 3, mid frame 9, tip frame 10
  const romBytes = fs.readFileSync(path.join(FIXTURES_DIR, "wasm4/counter-save.wasm"));
  const w4 = createRecordedAdapter(createWasm4Adapter(), {
    keyframeInterval: 2,
    maxKeyframes: 2,
  });
  assert.equal(w4.load(romBytes).ok, true);

  // Also record reference hashes at every frame 0..10 using a separate adapter
  const ref = createWasm4Adapter();
  assert.equal(ref.load(romBytes).ok, true);
  const refFb = [sha256Hex(ref.getFrame().rgba)];

  for (let f = 0; f < 10; f++) {
    if (f % 2 === 0) {
      w4.keyDown("z");
      ref.keyDown("z");
    } else {
      w4.keyUp("z");
      ref.keyUp("z");
    }
    w4.runFrame();
    ref.runFrame();
    refFb.push(sha256Hex(ref.getFrame().rgba));
  }

  const cps = w4.listCheckpoints();
  assert.equal(cps.length, 2);
  assert.deepEqual(cps.map((c) => c.frame), [8, 10]);
  assert.deepEqual(cps.map((c) => c.hasKeyframe), [true, true]);
  assert.equal(w4.getKeyframeStats().retainedKeyframes, 2);
  assert.equal(w4.getKeyframeStats().evictedKeyframes, 3);

  const trueTipRecording = w4.getReplayRecording();

  // Seek backward to frame 0 (resets via resetSameRom)
  const s0 = w4.seekToFrame(0);
  assert.equal(s0.ok, true);
  assert.equal(s0.frameIndex, 0);
  assert.equal(s0.keyframeUsed, null);
  assert.equal(s0.fastForwardedFrames, 0);
  assert.equal(s0.fbSha256, refFb[0]);

  // Scrubbing backward MUST NOT overwrite end-of-recording hashes in getReplayRecording()!
  const recWhileScrubbed = w4.getReplayRecording();
  assert.equal(recWhileScrubbed.finalStateSha256, trueTipRecording.finalStateSha256);
  assert.equal(recWhileScrubbed.finalFbSha256, trueTipRecording.finalFbSha256);
  assert.equal(recWhileScrubbed.recordingSha256, trueTipRecording.recordingSha256);

  // Seek to evicted frame 3 (resetSameRom + fast-forward 3 frames)
  const s3 = w4.seekToFrame(3);
  assert.equal(s3.ok, true);
  assert.equal(s3.keyframeUsed, null);
  assert.equal(s3.fastForwardedFrames, 3);
  assert.equal(s3.fbSha256, refFb[3]);

  // Seek to frame 9 (restores keyframe 8 + fast-forwards 1 frame)
  const s9 = w4.seekToFrame(9);
  assert.equal(s9.ok, true);
  assert.equal(s9.keyframeUsed, 8);
  assert.equal(s9.fastForwardedFrames, 1);
  assert.equal(s9.fbSha256, refFb[9]);

  // Seek forward to tip frame 10 (restores keyframe 10 + 0 fast-forward)
  const s10 = w4.seekToFrame(10);
  assert.equal(s10.ok, true);
  assert.equal(s10.keyframeUsed, 10);
  assert.equal(s10.fastForwardedFrames, 0);
  assert.equal(s10.fbSha256, refFb[10]);

  // Out-of-range seeks fail closed
  assert.equal(w4.seekToFrame(-1).ok, false);
  assert.equal(w4.seekToFrame(999).ok, false);
  assert.equal(w4.seekToFrame(1.5).ok, false);

  // 3. Paused-on-load/reset CHIP-8 / Super-CHIP / XO-CHIP seekToFrame works cleanly
  const chip8Mod = loadMod("chip8/core/chip8_core.wasm");
  for (const [profileId, romRel] of [
    ["chip8", "chip8/beacon.ch8"],
    ["superchip", "chip8/beacon-schip.sc8"],
    ["xochip", "chip8/beacon-xochip.xo8"],
  ]) {
    const rom = fs.readFileSync(path.join(FIXTURES_DIR, romRel));
    const c8 = createRecordedAdapter(
      createChip8Adapter({
        descriptor: defaultRegistry.get(profileId),
        profileId,
        coreWasmModule: chip8Mod,
      }),
      { keyframeInterval: 4, maxKeyframes: 1 },
    );
    assert.equal(c8.load(rom).ok, true);
    c8.resume();
    for (let i = 0; i < 6; i++) c8.runFrame();
    const expectedTip = c8.getReplayRecording();
    // Seek to frame 2 (before keyframe 4 -> resetSameRom which starts paused!)
    const seek2 = c8.seekToFrame(2);
    assert.equal(seek2.ok, true, `${profileId} seekToFrame(2) failed`);
    assert.equal(seek2.fastForwardedFrames, 2);
    // Seek forward to tip 6 (restores keyframe 4 + fast-forwards 2 frames)
    const seek6 = c8.seekToFrame(6);
    assert.equal(seek6.ok, true, `${profileId} seekToFrame(6) failed`);
    assert.equal(seek6.keyframeUsed, 4);
    assert.equal(seek6.fbSha256, expectedTip.finalFbSha256);
    assert.equal(seek6.stateSha256, expectedTip.finalStateSha256);
  }
});

test("Contract #2 preserves pendingFrameDirty across all 9 getFrame()-clearing adapters on checkpoint frames (oracle: unwrapped dirty parity)", () => {
  const chip8Mod = loadMod("chip8/core/chip8_core.wasm");
  const clearingSpecs = [
    { name: "dos", rom: "dos/homebrew.com", make: () => createDosAdapter({ coreWasmModule: loadMod("dos/core/dos_core.wasm") }) },
    { name: "chip8", rom: "chip8/beacon.ch8", resume: true, make: () => createChip8Adapter({ coreWasmModule: chip8Mod }) },
    { name: "superchip", rom: "chip8/beacon-schip.sc8", resume: true, make: () => createChip8Adapter({ descriptor: defaultRegistry.get("superchip"), profileId: "superchip", coreWasmModule: chip8Mod }) },
    { name: "xochip", rom: "chip8/beacon-xochip.xo8", resume: true, make: () => createChip8Adapter({ descriptor: defaultRegistry.get("xochip"), profileId: "xochip", coreWasmModule: chip8Mod }) },
    { name: "snes", rom: "snes/homebrew.sfc", make: () => createSnesAdapter({ coreWasmModule: loadMod("snes/core/snes_core.wasm") }) },
    { name: "genesis", rom: "genesis/homebrew-genesis.gen", make: () => createGenesisAdapter({ coreWasmModule: loadMod("genesis/core/genesis_core.wasm") }) },
    { name: "liko12", rom: "liko12/scout.lk12", make: () => createLiko12Adapter({ coreWasmModule: loadMod("liko12/core/liko12_core.wasm") }) },
    { name: "pyxel", rom: "pyxel/beacon.pyxapp", make: () => createPyxelAdapter({ coreWasmModule: loadMod("pyxel/core/pyxel_core.wasm") }) },
    { name: "lowres-nx", rom: "lowres-nx/starbox.nx", make: () => createLowresNxAdapter({ coreWasmModule: loadMod("lowres-nx/core/lowres_nx_core.wasm") }) },
  ];

  for (const s of clearingSpecs) {
    const rom = fs.readFileSync(path.join(FIXTURES_DIR, s.rom));
    const raw = s.make();
    const wrapped = createRecordedAdapter(s.make(), { keyframeInterval: 2, maxKeyframes: 2 });
    assert.equal(raw.load(rom).ok, true);
    assert.equal(wrapped.load(rom).ok, true);
    if (s.resume) {
      raw.resume();
      wrapped.resume();
    }
    // Consume initial dirty after load
    raw.getFrame();
    wrapped.getFrame();

    // Run 2 frames: frame 2 triggers internal checkpoint getFrame()
    raw.runFrame();
    wrapped.runFrame();
    raw.getFrame();
    wrapped.getFrame();

    raw.runFrame();
    wrapped.runFrame();
    const rawFrame = raw.getFrame();
    const wrappedFrame = wrapped.getFrame();
    assert.equal(
      wrappedFrame.dirty,
      rawFrame.dirty,
      `${s.name}: checkpoint hashing cleared dirty flag (expected ${rawFrame.dirty}, got ${wrappedFrame.dirty})`,
    );
    assert.equal(wrappedFrame.dirty, true, `${s.name}: expected dirty === true on checkpoint frame 2`);
  }
});

test("Contract #2 compact RLE/delta input recording deduplicates held keys, unheld keyUp, unchanged setInput, and emits inputDelta (oracle: bit-exact replay parity)", () => {
  const romBytes = fs.readFileSync(path.join(FIXTURES_DIR, "wasm4/counter-save.wasm"));
  const recAdapter = createRecordedAdapter(createWasm4Adapter(), { keyframeInterval: 2 });
  assert.equal(recAdapter.load(romBytes).ok, true);

  // 100 duplicate keyDown("z") -> 1 event; unheld keyUp("x") -> 0 events
  for (let i = 0; i < 100; i++) recAdapter.keyDown("z");
  recAdapter.keyUp("x");
  recAdapter.runFrame();

  // 100 identical setInput -> 1 event; 1-field change -> inputDelta
  for (let i = 0; i < 100; i++) {
    recAdapter.setInput({ gamepad1: 1, mouseX: 10, mouseY: 20, mouseButtons: 0 });
  }
  recAdapter.runFrame();
  recAdapter.setInput({ gamepad1: 1, mouseX: 42, mouseY: 20, mouseButtons: 0 });
  recAdapter.runFrame();
  recAdapter.keyUp("z");
  recAdapter.runFrame();

  const rec = recAdapter.getReplayRecording();
  assert.equal(rec.events.filter((e) => e.kind === "keyDown").length, 1);
  // keyUp("x") before setInput was dropped (0), while keyUp("z") after setInput is preserved (1)
  assert.equal(rec.events.filter((e) => e.kind === "keyUp").length, 1);
  assert.equal(rec.events.filter((e) => e.kind === "setInput").length, 1);
  const deltas = rec.events.filter((e) => e.kind === "inputDelta");
  assert.equal(deltas.length, 1);
  assert.deepEqual(deltas[0].delta, { mouseX: 42 });

  const verify = replayVmRecording({
    adapter: createWasm4Adapter(),
    romBytes,
    recording: rec,
  });
  assert.equal(verify.ok, true);
  assert.equal(verify.finalStateSha256, rec.finalStateSha256);
  assert.equal(verify.finalFbSha256, rec.finalFbSha256);
});

test("Contract #2 live id.run/v1 interop with live-session.mjs (reimportRunBundle, exportRunJson, exportRunPack) & tamper rejection (oracle: id.run/v1 wire spec)", () => {
  const romBytes = fs.readFileSync(path.join(FIXTURES_DIR, "wasm4/counter-save.wasm"));
  const recAdapter = createRecordedAdapter(createWasm4Adapter(), { keyframeInterval: 2 });
  assert.equal(recAdapter.load(romBytes).ok, true);
  recAdapter.keyDown("z");
  recAdapter.runFrame();
  recAdapter.keyUp("z");
  recAdapter.runFrame();
  recAdapter.keyDown("z");
  recAdapter.runFrame();
  const recording = recAdapter.getReplayRecording();

  const { header, frames } = encodeVmReplayToRunFrames(recording, {
    appId: "chip8/down8",
    modeRoot: "system",
    boardId: "main",
  });

  // appId sanitized from "/" -> "-", original preserved in settings.sourceAppId
  assert.equal(header.appId, "chip8-down8");
  assert.equal(header.settings.sourceAppId, "chip8/down8");
  assert.equal(header.modeRoot, "system");
  assert.equal(header.settings.boardId, "main");
  assert.equal(frames[0].kind, "start");
  assert.equal(frames[0].dtMs, 0);
  assert.equal(frames[0].mode, undefined);
  assert.equal(frames[frames.length - 1].kind, "end");
  assert.equal(frames[frames.length - 1].mode, undefined);

  // Live interop with live-session.mjs reimportRunBundle, exportRunJson, exportRunPack
  const reimportedRaw = reimportRunBundle({ format: "id.run/v1", header, frames });
  assert.equal(reimportedRaw.bundle.header.runId, header.runId);
  assert.equal(reimportedRaw.bundle.frames.length, frames.length);

  const jsonExport = exportRunJson({ header, frames });
  const reimportedJson = reimportRunBundle(jsonExport);
  assert.equal(reimportedJson.bundle.header.settingsHash, header.settingsHash);

  const packExport = exportRunPack({ header, frames });
  const reimportedPack = reimportRunBundle(packExport);
  assert.equal(reimportedPack.bundle.frames.length, frames.length);

  // Lossless decode back to VmReplayV1
  const decoded = decodeRunFramesToVmReplay(reimportedPack.bundle.header, reimportedPack.bundle.frames);
  assert.equal(decoded.recordingSha256, recording.recordingSha256);

  // Tampered settingsHash or mutated frame throws coded Error
  assert.throws(
    () => decodeRunFramesToVmReplay({ ...header, settingsHash: "0".repeat(64) }, frames),
    /settingsHash/i,
  );
  const tickIdx = frames.findIndex((f) => f.kind === "tick");
  assert.ok(tickIdx >= 1);
  const mutatedTickFrames = frames.map((f, idx) =>
    idx === tickIdx ? { ...f, payload: { ...f.payload, vmFrames: 99 } } : f,
  );
  assert.throws(() => decodeRunFramesToVmReplay(header, mutatedTickFrames));
  const mutatedInputFrames = frames.map((f, idx) =>
    idx === 1 ? { ...f, payload: { ...f.payload, extraField: 99 } } : f,
  );
  assert.throws(() => decodeRunFramesToVmReplay(header, mutatedInputFrames));
});

test("Contract #2 replayVmRecording forwards enableTelemetry (Uxn 0xF0), honors verifyCheckpoints:false, and reports structured mismatch on all 4 tamper kinds (oracle: security & telemetry invariants)", () => {
  // 1. Uxn opt-in telemetry forwarding during record & replay
  const uxnMod = loadMod("uxn/core/uxn_core.wasm");
  const telRom = buildUxnTelemetryRom();
  const uxnRec = createRecordedAdapter(createUxnAdapter({ coreWasmModule: uxnMod }), {
    enableTelemetry: true,
    keyframeInterval: 1,
  });
  assert.equal(uxnRec.load(telRom).ok, true);
  uxnRec.runFrame();
  assert.equal(uxnRec.getTelemetryEvents().length, 1);
  assert.equal(uxnRec.getTelemetryEvents()[0].value, 500);
  const uxnRecording = uxnRec.getReplayRecording();
  assert.equal(uxnRecording.enableTelemetry, true);

  const uxnVerify = replayVmRecording({
    adapter: createUxnAdapter({ coreWasmModule: uxnMod }),
    romBytes: telRom,
    coreWasmModule: uxnMod,
    recording: uxnRecording,
  });
  assert.equal(uxnVerify.ok, true);
  assert.equal(uxnVerify.telemetryEvents.length, 1);
  assert.equal(uxnVerify.telemetryEvents[0].value, 500);

  // 2. All 4 structured mismatch kinds + verifyCheckpoints:false + ROM & digest tamper
  const romBytes = fs.readFileSync(path.join(FIXTURES_DIR, "wasm4/counter-save.wasm"));
  const recAdapter = createRecordedAdapter(createWasm4Adapter(), { keyframeInterval: 2 });
  assert.equal(recAdapter.load(romBytes).ok, true);
  recAdapter.keyDown("z");
  recAdapter.runFrame();
  recAdapter.keyUp("z");
  recAdapter.runFrame();
  recAdapter.keyDown("z");
  recAdapter.runFrame();
  recAdapter.runFrame();
  const recording = recAdapter.stopRecording();

  // ROM mismatch
  const badRom = new Uint8Array(romBytes);
  badRom[badRom.length - 1] ^= 0xff;
  const romMismatch = replayVmRecording({ adapter: createWasm4Adapter(), romBytes: badRom, recording });
  assert.equal(romMismatch.ok, false);
  assert.equal(romMismatch.code, "cartridge_digest_mismatch");

  // Tampered event without recomputing recordingSha256
  const evTamper = replayVmRecording({
    adapter: createWasm4Adapter(),
    romBytes,
    recording: { ...recording, events: [{ frame: 0, kind: "keyDown", key: "x" }] },
  });
  assert.equal(evTamper.ok, false);
  assert.equal(evTamper.code, "recording_digest_mismatch");

  // Checkpoint state mismatch -> structured mismatch.kind === "checkpoint_state"
  const badCpState = replayVmRecording({
    adapter: createWasm4Adapter(),
    romBytes,
    recording: {
      ...recording,
      recordingSha256: null,
      checkpoints: [{ frame: 2, stateSha256: "f".repeat(64), fbSha256: recording.checkpoints[0].fbSha256 }],
    },
  });
  assert.equal(badCpState.ok, false);
  assert.equal(badCpState.code, "checkpoint_mismatch");
  assert.equal(badCpState.mismatch.frame, 2);
  assert.equal(badCpState.mismatch.kind, "checkpoint_state");
  assert.equal(badCpState.mismatch.expected, "f".repeat(64));

  // Checkpoint fb mismatch -> structured mismatch.kind === "checkpoint_fb"
  const badCpFb = replayVmRecording({
    adapter: createWasm4Adapter(),
    romBytes,
    recording: {
      ...recording,
      recordingSha256: null,
      checkpoints: [{ frame: 2, stateSha256: recording.checkpoints[0].stateSha256, fbSha256: "d".repeat(64) }],
    },
  });
  assert.equal(badCpFb.ok, false);
  assert.equal(badCpFb.code, "checkpoint_mismatch");
  assert.equal(badCpFb.mismatch.kind, "checkpoint_fb");

  // verifyCheckpoints: false skips checkpoint checks (checkpointsVerified === 0) while still verifying final hashes
  const skipCpOk = replayVmRecording({
    adapter: createWasm4Adapter(),
    romBytes,
    verifyCheckpoints: false,
    recording: {
      ...recording,
      recordingSha256: null,
      checkpoints: [{ frame: 2, stateSha256: "f".repeat(64), fbSha256: "d".repeat(64) }],
    },
  });
  assert.equal(skipCpOk.ok, true);
  assert.equal(skipCpOk.checkpointsVerified, 0);

  // Final state mismatch -> mismatch.kind === "final_state"
  const badFinalState = replayVmRecording({
    adapter: createWasm4Adapter(),
    romBytes,
    recording: {
      ...recording,
      recordingSha256: null,
      checkpoints: [],
      finalStateSha256: "c".repeat(64),
    },
  });
  assert.equal(badFinalState.ok, false);
  assert.equal(badFinalState.code, "state_digest_mismatch");
  assert.equal(badFinalState.mismatch.kind, "final_state");

  // Final fb mismatch -> mismatch.kind === "final_fb"
  const badFinalFb = replayVmRecording({
    adapter: createWasm4Adapter(),
    romBytes,
    recording: {
      ...recording,
      recordingSha256: null,
      checkpoints: [],
      finalFbSha256: "e".repeat(64),
      finalFrameSha256: "e".repeat(64),
    },
  });
  assert.equal(badFinalFb.ok, false);
  assert.equal(badFinalFb.code, "frame_digest_mismatch");
  assert.equal(badFinalFb.mismatch.kind, "final_fb");

  // Non-monotonic event timestamps fail validation
  const badOrder = validateVmReplayRecording({
    ...recording,
    recordingSha256: null,
    events: [
      { frame: 2, kind: "keyDown", key: "z" },
      { frame: 1, kind: "keyUp", key: "z" },
    ],
  });
  assert.equal(badOrder.ok, false);
  assert.equal(badOrder.code, "events_not_monotonic");
});

test("Contract #2 security hardening: single-read TOCTOU safety, nested forbidden keys, revoked Proxy, and throwing getter (oracle: F4 security invariants)", () => {
  const validSha = "a".repeat(64);

  // 1. TOCTOU getter read count === 1
  let frameReads = 0;
  const toctouRec = {
    schema: VM_REPLAY_SCHEMA,
    systemId: "wasm4",
    profileId: "wasm4-v1",
    cartridgeId: "wasm4/test",
    cartridgeSha256: validSha,
    seed: 0,
    totalFrames: 4,
    events: [
      {
        get frame() {
          frameReads += 1;
          return frameReads === 1 ? 1 : 999999;
        },
        kind: "keyDown",
        key: "z",
      },
    ],
    checkpoints: [],
  };
  const tocRes = validateVmReplayRecording(toctouRec);
  assert.equal(tocRes.ok, true);
  assert.equal(frameReads, 1, `expected single read (1), observed ${frameReads}`);
  assert.equal(tocRes.value.events[0].frame, 1);

  // 2. Nested __proto__ / constructor / prototype inside events & checkpoints rejected
  const nestedProtoEvent = JSON.parse(
    `{"schema":"id.vm-replay/v1","systemId":"wasm4","profileId":"wasm4-v1","cartridgeSha256":"${validSha}","totalFrames":2,"events":[{"frame":0,"kind":"setInput","input":{"__proto__":{"pwn":1}}}],"checkpoints":[]}`,
  );
  const resProtoEv = validateVmReplayRecording(nestedProtoEvent);
  assert.equal(resProtoEv.ok, false);
  assert.equal(resProtoEv.code, "forbidden_key");

  const nestedProtoCp = JSON.parse(
    `{"schema":"id.vm-replay/v1","systemId":"wasm4","profileId":"wasm4-v1","cartridgeSha256":"${validSha}","totalFrames":2,"events":[],"checkpoints":[{"frame":1,"stateSha256":"${validSha}","__proto__":{"pwn":1}}]}`,
  );
  const resProtoCp = validateVmReplayRecording(nestedProtoCp);
  assert.equal(resProtoCp.ok, false);
  assert.equal(resProtoCp.code, "forbidden_key");

  // 3. Revoked Proxy & throwing getter never crash validateVmReplayRecording
  const { proxy, revoke } = Proxy.revocable({}, {});
  revoke();
  const revRes = validateVmReplayRecording(proxy);
  assert.equal(revRes.ok, false);
  assert.equal(revRes.code, "unreadable_recording");

  const throwingObj = {
    get schema() {
      throw new Error("boom");
    },
  };
  const throwRes = validateVmReplayRecording(throwingObj);
  assert.equal(throwRes.ok, false);
  assert.equal(throwRes.code, "unreadable_recording");

  // decodeRunFramesToVmReplay rejects revoked Proxy / nested __proto__ cleanly
  assert.throws(() => decodeRunFramesToVmReplay(proxy, []), /unreadable/i);
  const badHdr = JSON.parse(`{"format":"id.run/v1","__proto__":{"x":1}}`);
  assert.throws(() => decodeRunFramesToVmReplay(badHdr, []), /forbidden key/i);
});

test("F2 guest RAM readMemory/readMemoryDomain on NES & GBA and fast snapshot base64 on N64/PSX/DOS (oracle: F2 performance & guest-bus contracts)", () => {
  // NES guest 6502 WRAM ($0000-$07FF) + SRAM ($6000-$7FFF)
  const nesMod = loadMod("nes/core/nes_core.wasm");
  const nesRom = fs.readFileSync(path.join(FIXTURES_DIR, "nes/homebrew.nes"));
  const nes = createNesAdapter({ coreWasmModule: nesMod });
  assert.equal(nes.load(nesRom).ok, true);
  nes.keyDown("z");
  nes.runFrame();
  nes.runFrame();
  const nesDbg = nes.getDebugState();
  assert.equal(nesDbg.memorySize, 0x10000);
  assert.equal(nesDbg.regions[0].name, "wram");
  assert.equal(nesDbg.regions[0].offset, 0x0000);
  const sramDirect = nes.getSram();
  const sramViaBus = nes.readMemory(0x6000, 16);
  const sramViaDomain = nes.readMemoryDomain("sram", 0, 16);
  assert.deepEqual(sramViaBus, sramDirect.slice(0, 16));
  assert.deepEqual(sramViaDomain, sramDirect.slice(0, 16));

  // GBA guest EWRAM + IWRAM + SRAM + bus addressing
  const gbaMod = loadMod("gba/core/gba_core.wasm");
  const gbaRom = fs.readFileSync(path.join(FIXTURES_DIR, "gba/homebrew.gba"));
  const gba = createGbaAdapter({ coreWasmModule: gbaMod });
  assert.equal(gba.load(gbaRom).ok, true);
  gba.keyDown("z");
  gba.runFrame();
  gba.runFrame();
  const gbaDbg = gba.getDebugState();
  assert.equal(gbaDbg.memorySize, 256 * 1024 + 32 * 1024 + 64 * 1024);
  assert.equal(gbaDbg.regions[0].name, "ewram");
  assert.equal(gbaDbg.regions[1].name, "iwram");
  const gbaSram = gba.getSramBytes();
  assert.deepEqual(gba.readMemory(0x0e000000, 16), gbaSram.slice(0, 16));
  assert.deepEqual(gba.readMemoryDomain("sram", 0, 16), gbaSram.slice(0, 16));
  assert.deepEqual(gba.readMemory(0x0300011c, 4), gba.readMemoryDomain("iwram", 0x011c, 4));

  // Fast base64 snapshot & restore assertions on N64, PSX, and DOS
  const largeVmSpecs = [
    {
      name: "n64",
      rom: "n64/homebrew.z64",
      make: () => createN64Adapter({ coreWasmModule: loadMod("n64/core/n64_core.wasm") }),
    },
    {
      name: "psx",
      rom: "psx/homebrew.exe",
      make: () => createPsxAdapter({ coreWasmModule: loadMod("psx/core/psx_core.wasm") }),
    },
    {
      name: "dos",
      rom: "dos/homebrew.com",
      make: () => createDosAdapter({ coreWasmModule: loadMod("dos/core/dos_core.wasm") }),
    },
  ];
  for (const s of largeVmSpecs) {
    const rom = fs.readFileSync(path.join(FIXTURES_DIR, s.rom));
    const adapter = s.make();
    assert.equal(adapter.load(rom).ok, true, `${s.name} load failed`);
    adapter.runFrame();
    adapter.runFrame();
    const fbBefore = sha256Hex(adapter.getFrame().rgba);

    const t0 = performance.now();
    const snap = adapter.snapshot();
    const snapMs = performance.now() - t0;
    assert.equal(snap.ok, true, `${s.name} snapshot failed`);
    const b64 = snap.envelope.payload.stateBase64;
    assert.equal(typeof b64, "string", `${s.name} expected stateBase64 string`);
    assert.ok(b64.length > 1_000_000, `${s.name} expected large stateBase64 (>1MB), got ${b64.length}`);
    assert.ok(/^[A-Za-z0-9+/]+=*$/.test(b64), `${s.name} stateBase64 must be valid base64`);
    assert.ok(snapMs < 2000, `${s.name} snapshot took too long (${snapMs.toFixed(1)}ms)`);

    // Advance 2 more frames, restore, verify bit-exact framebuffer & state parity
    adapter.runFrame();
    adapter.runFrame();
    const restoreRes = adapter.restore(snap.envelope);
    assert.equal(restoreRes.ok, true, `${s.name} restore failed`);
    assert.equal(sha256Hex(adapter.getFrame().rgba), fbBefore, `${s.name} post-restore FB diverged`);
    const snap2 = adapter.snapshot();
    assert.equal(snap2.ok, true);
    assert.equal(snap2.envelope.payload.stateBase64, b64, `${s.name} post-restore stateBase64 diverged`);
  }
});

test("F4 Iter3 hardening: decodeRunFramesToVmReplay rejects extra keys, start/end payload tamper, nowMs drift/mixing, invalid runId, and array forbidden keys (oracle: id.run/v1 strict decode)", () => {
  const romBytes = fs.readFileSync(path.join(FIXTURES_DIR, "wasm4/counter-save.wasm"));
  const recAdapter = createRecordedAdapter(createWasm4Adapter(), { keyframeInterval: 2 });
  assert.equal(recAdapter.load(romBytes).ok, true);
  recAdapter.keyDown("z");
  recAdapter.runFrame();
  recAdapter.keyUp("z");
  recAdapter.runFrame();
  const recording = recAdapter.getReplayRecording();

  const { header, frames } = encodeVmReplayToRunFrames(recording, {
    appId: "wasm4/counter-save",
    startedAt: 1000,
  });

  // 1. Extra header & consent keys rejected
  assert.throws(
    () => decodeRunFramesToVmReplay({ ...header, evilExtraHeaderKey: true }, frames),
    (err) => err?.code === "unexpected_header_key",
  );
  assert.throws(
    () =>
      decodeRunFramesToVmReplay(
        { ...header, consent: { ...header.consent, evilConsent: true } },
        frames,
      ),
    (err) => err?.code === "unexpected_header_key",
  );

  // 2. Extra frame key rejected
  const extraFrameKey = structuredClone(frames);
  extraFrameKey[0].evilExtraFrameKey = "pwn";
  assert.throws(
    () => decodeRunFramesToVmReplay(header, extraFrameKey),
    (err) => err?.code === "unexpected_frame_key",
  );

  // 3. Start frame payload tampering rejected (systemId, profileId, cartridgeSha256, totalFrames)
  for (const [k, v] of [
    ["systemId", "nes"],
    ["profileId", "nes-v1"],
    ["cartridgeSha256", "f".repeat(64)],
    ["totalFrames", 999],
  ]) {
    const fStart = structuredClone(frames);
    fStart[0].payload[k] = v;
    assert.throws(
      () => decodeRunFramesToVmReplay(header, fStart),
      (err) => err?.code === "start_frame_mismatch",
      `expected start frame tamper of '${k}' to fail closed`,
    );
  }

  // 4. End frame payload & stateHash tampering rejected
  for (const mutate of [
    (end) => { end.payload.totalFrames = 999; },
    (end) => { end.payload.recordingSha256 = "f".repeat(64); },
    (end) => { end.payload.finalStateSha256 = "f".repeat(64); },
    (end) => { end.payload.finalFbSha256 = "f".repeat(64); },
    (end) => { end.stateHash = "f".repeat(64); },
    (end) => { delete end.stateHash; },
  ]) {
    const fEnd = structuredClone(frames);
    mutate(fEnd.at(-1));
    assert.throws(
      () => decodeRunFramesToVmReplay(header, fEnd),
      (err) => err?.code === "end_frame_mismatch",
    );
  }

  // 5. Strict nowMs invariants: frames[0].nowMs === header.startedAt, no mixed presence, all-omitted allowed
  const shiftedNow = structuredClone(frames);
  for (const f of shiftedNow) f.nowMs += 500;
  assert.throws(
    () => decodeRunFramesToVmReplay(header, shiftedNow),
    (err) => err?.code === "invalid_start_frame",
  );

  const mixedNow = structuredClone(frames);
  delete mixedNow[1].nowMs;
  assert.throws(
    () => decodeRunFramesToVmReplay(header, mixedNow),
    (err) => err?.code === "invalid_run_frame",
  );

  const omittedAllNow = structuredClone(frames);
  for (const f of omittedAllNow) delete f.nowMs;
  const decodedNoNow = decodeRunFramesToVmReplay(header, omittedAllNow);
  assert.equal(decodedNoNow.recordingSha256, recording.recordingSha256);

  // 6. Tightened RUN_ID_RE matches src/runs.mjs (/^[a-zA-Z0-9_-]{8,128}$/)
  assert.throws(
    () => encodeVmReplayToRunFrames(recording, { runId: "bad:run/id.1" }),
    (err) => err?.code === "invalid_run_id",
  );
  assert.throws(
    () => encodeVmReplayToRunFrames(recording, { runId: "short1" }),
    (err) => err?.code === "invalid_run_id",
  );
  const poolEncoded = encodeVmReplayToRunFrames(recording, { appId: "pool", modeRoot: "system" });
  assert.equal(poolEncoded.header.consent.publicGraph, false);

  // 7. Array own FORBIDDEN_KEYS rejected in snapshotUntrustedJsonOnce
  const arrProto = structuredClone(recording);
  Object.defineProperty(arrProto.events, "__proto__", { value: { evil: 1 }, enumerable: true });
  const arrProtoRes = validateVmReplayRecording(arrProto);
  assert.equal(arrProtoRes.ok, false);
  assert.equal(arrProtoRes.code, "forbidden_key");

  const cpCtor = structuredClone(recording);
  Object.defineProperty(cpCtor.checkpoints, "constructor", { value: "bad", enumerable: true });
  const cpCtorRes = validateVmReplayRecording(cpCtor);
  assert.equal(cpCtorRes.ok, false);
  assert.equal(cpCtorRes.code, "forbidden_key");

  const framesArrProto = structuredClone(frames);
  Object.defineProperty(framesArrProto, "prototype", { value: {}, enumerable: true });
  assert.throws(
    () => decodeRunFramesToVmReplay(header, framesArrProto),
    (err) => err?.code === "forbidden_key",
  );
});

test("F4 Iter3 hardening: replayVmRecording verifies frame-0 checkpoints and fails closed on forged frame-0 digests (oracle: frame-0 checkpoint integrity)", () => {
  const romBytes = fs.readFileSync(path.join(FIXTURES_DIR, "wasm4/counter-save.wasm"));
  const recAdapter = createRecordedAdapter(createWasm4Adapter(), { keyframeInterval: 2 });
  assert.equal(recAdapter.load(romBytes).ok, true);
  // Capture authentic frame-0 digests
  const f0Rec = recAdapter.getReplayRecording();
  recAdapter.keyDown("z");
  recAdapter.runFrame();
  recAdapter.keyUp("z");
  recAdapter.runFrame();
  const baseRec = recAdapter.getReplayRecording();

  // Forged frame-0 stateSha256 MUST fail closed
  const forgedState = structuredClone(baseRec);
  forgedState.checkpoints = [
    { frame: 0, stateSha256: "f".repeat(64), fbSha256: f0Rec.finalFbSha256 },
    ...baseRec.checkpoints,
  ];
  forgedState.recordingSha256 = computeRecordingSha256(forgedState);
  const resState = replayVmRecording({
    adapter: createWasm4Adapter(),
    romBytes,
    recording: forgedState,
    verifyCheckpoints: true,
  });
  assert.equal(resState.ok, false);
  assert.equal(resState.code, "checkpoint_mismatch");
  assert.equal(resState.mismatch.frame, 0);
  assert.equal(resState.mismatch.kind, "checkpoint_state");

  // Forged frame-0 fbSha256 MUST fail closed
  const forgedFb = structuredClone(baseRec);
  forgedFb.checkpoints = [
    { frame: 0, stateSha256: f0Rec.finalStateSha256, fbSha256: "e".repeat(64) },
  ];
  forgedFb.recordingSha256 = computeRecordingSha256(forgedFb);
  const resFb = replayVmRecording({
    adapter: createWasm4Adapter(),
    romBytes,
    recording: forgedFb,
    verifyCheckpoints: true,
  });
  assert.equal(resFb.ok, false);
  assert.equal(resFb.code, "checkpoint_mismatch");
  assert.equal(resFb.mismatch.frame, 0);
  assert.equal(resFb.mismatch.kind, "checkpoint_fb");

  // Authentic frame-0 checkpoint passes and increments checkpointsVerified
  const validF0 = structuredClone(baseRec);
  validF0.checkpoints = [
    { frame: 0, stateSha256: f0Rec.finalStateSha256, fbSha256: f0Rec.finalFbSha256 },
    ...baseRec.checkpoints,
  ];
  validF0.recordingSha256 = computeRecordingSha256(validF0);
  const resOk = replayVmRecording({
    adapter: createWasm4Adapter(),
    romBytes,
    recording: validF0,
    verifyCheckpoints: true,
  });
  assert.equal(resOk.ok, true);
  assert.equal(resOk.checkpointsVerified, validF0.checkpoints.length);
});

test("F4 Iter3 hardening: seekToFrame(mid)+runFrame truncates cleanly, stopRecording()+runFrame freezes recording, resetSameRom forwards args, and NaN intervals fall back safely (oracle: recording integrity)", () => {
  const romBytes = fs.readFileSync(path.join(FIXTURES_DIR, "wasm4/counter-save.wasm"));

  // Case A: seekToFrame(2) + runFrame() (and input mutation) truncates timeline deterministically
  {
    const rec = createRecordedAdapter(createWasm4Adapter(), { keyframeInterval: 2 });
    assert.equal(rec.load(romBytes).ok, true);
    rec.keyDown("z"); rec.runFrame(); // 1
    rec.keyUp("z"); rec.runFrame(); // 2 (checkpoint)
    rec.keyDown("z"); rec.runFrame(); // 3
    rec.keyUp("z"); rec.runFrame(); // 4 (checkpoint)
    rec.runFrame(); // 5

    assert.equal(rec.seekToFrame(2).ok, true);
    rec.runFrame(); // advances 2 -> 3 on truncated branch
    const afterTrunc = rec.getReplayRecording();
    assert.equal(afterTrunc.totalFrames, 3);
    assert.deepEqual(afterTrunc.checkpoints.map((c) => c.frame), [2]);
    const rep = replayVmRecording({
      adapter: createWasm4Adapter(),
      romBytes,
      recording: afterTrunc,
      verifyCheckpoints: true,
    });
    assert.equal(rep.ok, true, `truncated replay failed: ${rep.code}: ${rep.reason}`);
    assert.equal(rep.totalFrames, 3);

    // Also test seekToFrame(2) + new keyDown + 2 frames (past next checkpoint at frame 4)
    assert.equal(rec.seekToFrame(2).ok, true);
    rec.keyDown("z");
    rec.runFrame(); // 3
    rec.keyUp("z");
    rec.runFrame(); // 4 (fresh checkpoint)
    const afterBranch = rec.getReplayRecording();
    assert.equal(afterBranch.totalFrames, 4);
    assert.deepEqual(afterBranch.checkpoints.map((c) => c.frame), [2, 4]);
    const rep2 = replayVmRecording({
      adapter: createWasm4Adapter(),
      romBytes,
      recording: afterBranch,
      verifyCheckpoints: true,
    });
    assert.equal(rep2.ok, true, `re-branched replay failed: ${rep2.code}: ${rep2.reason}`);
    assert.equal(rep2.checkpointsVerified, 2);
  }

  // Case B: stopRecording() freezes snapshot so subsequent frames/inputs never mutate it
  {
    const rec = createRecordedAdapter(createWasm4Adapter(), { keyframeInterval: 2 });
    assert.equal(rec.load(romBytes).ok, true);
    rec.keyDown("z"); rec.runFrame();
    rec.keyUp("z"); rec.runFrame();
    const stopped = rec.stopRecording();
    const stoppedJson = rec.exportReplayJson();

    // Mutate adapter after stopRecording()
    rec.keyDown("z");
    rec.runFrame();
    rec.keyUp("z");
    rec.runFrame();

    const later = rec.getReplayRecording();
    assert.equal(later.totalFrames, stopped.totalFrames);
    assert.equal(later.finalStateSha256, stopped.finalStateSha256);
    assert.equal(later.finalFbSha256, stopped.finalFbSha256);
    assert.equal(later.recordingSha256, stopped.recordingSha256);
    assert.equal(rec.exportReplayJson(), stoppedJson);

    const rep = replayVmRecording({
      adapter: createWasm4Adapter(),
      romBytes,
      recording: later,
      verifyCheckpoints: true,
    });
    assert.equal(rep.ok, true, `post-stop replay failed: ${rep.code}: ${rep.reason}`);
  }

  // Case C: wrapped.resetSameRom forwards { preserveDisk: false } to wasm4
  {
    const rec = createRecordedAdapter(createWasm4Adapter(), { keyframeInterval: 2 });
    assert.equal(rec.load(romBytes).ok, true);
    rec.keyDown("z"); rec.runFrame();
    rec.keyUp("z"); rec.runFrame();
    assert.ok(rec.getDiskBuffer()[0] >= 1, "expected counter disk[0] >= 1");
    assert.equal(rec.resetSameRom({ preserveDisk: false }).ok, true);
    assert.equal(rec.getDiskBuffer()[0], 0, "expected preserveDisk:false to clear disk[0]");
  }

  // Case D: NaN / Infinity keyframeInterval and maxKeyframes fall back to finite defaults
  for (const badVal of [Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY]) {
    const rec = createRecordedAdapter(createWasm4Adapter(), {
      keyframeInterval: badVal,
      maxKeyframes: badVal,
    });
    assert.equal(rec.load(romBytes).ok, true);
    const stats = rec.getKeyframeStats();
    assert.equal(Number.isFinite(stats.keyframeInterval), true);
    assert.equal(stats.keyframeInterval > 0, true);
    assert.equal(Number.isFinite(stats.maxKeyframes), true);
    assert.equal(stats.maxKeyframes > 0, true);
  }
});

test("F4 Iter3 hardening: seekToFrame(0..4) is bit-exact (stateSha256 & fbSha256) across ALL 25/25 VMs including dos & gba (oracle: all-25-VM seek parity)", () => {
  const chip8Mod = loadMod("chip8/core/chip8_core.wasm");
  const gbMod = loadMod("gb/core/gb_core.wasm");
  const all25 = [
    { name: "wasm4", rom: "wasm4/counter-save.wasm", make: () => createWasm4Adapter() },
    { name: "microw8", rom: "microw8/beacon.uw8", make: () => createMicrow8Adapter() },
    { name: "chip8", rom: "chip8/beacon.ch8", make: () => createChip8Adapter({ coreWasmModule: chip8Mod }), unpause: true },
    { name: "superchip", rom: "chip8/beacon-schip.sc8", make: () => createChip8Adapter({ profileId: "superchip", coreWasmModule: chip8Mod }), unpause: true },
    { name: "xochip", rom: "chip8/beacon-xochip.xo8", make: () => createChip8Adapter({ profileId: "xochip", coreWasmModule: chip8Mod }), unpause: true },
    { name: "pico8", rom: "pico8/beacon.p8", make: () => createPico8Adapter({ coreWasmModule: loadMod("pico8/core/pico8_core.wasm") }) },
    { name: "tic80", rom: "tic80/beacon.tic", make: () => createTic80Adapter({ coreWasmModule: loadMod("tic80/core/tic80_core.wasm") }) },
    { name: "liko12", rom: "liko12/scout.lk12", make: () => createLiko12Adapter({ coreWasmModule: loadMod("liko12/core/liko12_core.wasm") }) },
    { name: "pyxel", rom: "pyxel/beacon.pyxapp", make: () => createPyxelAdapter({ coreWasmModule: loadMod("pyxel/core/pyxel_core.wasm") }) },
    { name: "lowres-nx", rom: "lowres-nx/starbox.nx", make: () => createLowresNxAdapter({ coreWasmModule: loadMod("lowres-nx/core/lowres_nx_core.wasm") }) },
    { name: "uxn", rom: "uxn/beacon.rom", make: () => createUxnAdapter({ coreWasmModule: loadMod("uxn/core/uxn_core.wasm") }) },
    { name: "vircon32", rom: "vircon32/beacon.v32", make: () => createVircon32Adapter({ coreWasmModule: loadMod("vircon32/core/vircon32_core.wasm") }) },
    { name: "zzt", rom: "zzt/beacon_hall.zzt", make: () => createZztAdapter({ coreWasmModule: loadMod("zzt/core/zzt_core.wasm") }) },
    { name: "makecode-arcade", rom: "makecode-arcade/sprite_dash.mkcd", make: () => createMakeCodeArcadeAdapter({ coreWasmModule: loadMod("makecode-arcade/core/makecode_arcade_core.wasm") }) },
    { name: "zmachine", rom: "zmachine/beacon.z3", make: () => createZmachineAdapter({ coreWasmModule: loadMod("zmachine/core/zmachine_core.wasm") }) },
    { name: "glulx", rom: "glulx/beacon.ulx", make: () => createGlulxAdapter({ coreWasmModule: loadMod("glulx/core/glulx_core.wasm") }) },
    { name: "nes", rom: "nes/homebrew.nes", make: () => createNesAdapter({ coreWasmModule: loadMod("nes/core/nes_core.wasm") }) },
    { name: "gb", rom: "gb/homebrew.gb", make: () => createGbAdapter({ coreWasmModule: gbMod }) },
    { name: "gbc", rom: "gb/homebrew.gbc", make: () => createGbcAdapter({ coreWasmModule: gbMod }) },
    { name: "gba", rom: "gba/homebrew.gba", make: () => createGbaAdapter({ coreWasmModule: loadMod("gba/core/gba_core.wasm") }) },
    { name: "dos", rom: "dos/homebrew.com", make: () => createDosAdapter({ coreWasmModule: loadMod("dos/core/dos_core.wasm") }) },
    { name: "snes", rom: "snes/homebrew.sfc", make: () => createSnesAdapter({ coreWasmModule: loadMod("snes/core/snes_core.wasm") }) },
    { name: "genesis", rom: "genesis/homebrew-genesis.gen", make: () => createGenesisAdapter({ coreWasmModule: loadMod("genesis/core/genesis_core.wasm") }) },
    { name: "psx", rom: "psx/homebrew.exe", make: () => createPsxAdapter({ coreWasmModule: loadMod("psx/core/psx_core.wasm") }) },
    { name: "n64", rom: "n64/homebrew.z64", make: () => createN64Adapter({ coreWasmModule: loadMod("n64/core/n64_core.wasm") }) },
  ];
  assert.equal(all25.length, 25);

  for (const s of all25) {
    const romBytes = fs.readFileSync(path.join(FIXTURES_DIR, s.rom));
    const rec = createRecordedAdapter(s.make(), { keyframeInterval: 2, maxKeyframes: 4 });
    assert.equal(rec.load(romBytes).ok, true, `${s.name}: load failed`);
    if (s.unpause && typeof rec.resume === "function") rec.resume();

    const expected = [];
    {
      const r0 = rec.getReplayRecording();
      expected.push({ stateSha256: r0.finalStateSha256, fbSha256: r0.finalFbSha256 });
    }
    for (let f = 1; f <= 4; f++) {
      if (f === 1 && typeof rec.keyDown === "function") rec.keyDown("z");
      if (f === 3 && typeof rec.keyUp === "function") rec.keyUp("z");
      rec.runFrame();
      const rf = rec.getReplayRecording();
      expected.push({ stateSha256: rf.finalStateSha256, fbSha256: rf.finalFbSha256 });
    }

    for (const target of [0, 1, 2, 3, 4, 0]) {
      const seek = rec.seekToFrame(target);
      assert.equal(seek.ok, true, `${s.name}: seekToFrame(${target}) failed: ${seek.reason}`);
      assert.equal(
        seek.stateSha256,
        expected[target].stateSha256,
        `${s.name}: seekToFrame(${target}) stateSha256 diverged`,
      );
      assert.equal(
        seek.fbSha256,
        expected[target].fbSha256,
        `${s.name}: seekToFrame(${target}) fbSha256 diverged`,
      );
    }
  }
});

test("F4 Iter4 hardening: seekToFrame + branching preserves watchDescriptor history, catches deltaMax:0 on mid->mid+1, and keeps getLiveWatchHud in sync while preserving tip watchResult (oracle: replayVmRecording parity)", () => {
  // Scenario 1: Blinded deltaMax: 0 invariant caught on seekToFrame(2) + direct runFrame()
  {
    const rom = new Uint8Array([0xde, 0xad, 0xbe, 0xef]);
    const romSha = sha256Hex(rom);
    const makeMock = () => {
      let f = 0;
      const ram = new Uint8Array(16);
      const sync = () => {
        ram[0] = f >= 3 ? 5 : 0;
      };
      return {
        describe: () => ({
          systemId: "nes",
          profileId: "nes-v1",
          display: { refreshHz: 60 },
          capabilities: { stepMode: "frame" },
        }),
        load: () => {
          f = 0;
          sync();
          return { ok: true, digest: romSha };
        },
        resetSameRom: () => {
          f = 0;
          sync();
          return { ok: true };
        },
        runFrame: () => {
          f += 1;
          sync();
          return { ok: true };
        },
        snapshot: () => ({ ok: true, envelope: { schema: "id.vm-save/v1", payload: { f, b0: ram[0] } } }),
        restore: (env) => {
          f = env.payload.f;
          sync();
          return { ok: true };
        },
        readMemory: (off, len) => ram.slice(off, off + len),
        getFrame: () => ({ rgba: new Uint8Array([f & 0xff, 0, 0, 255]), dirty: false }),
        getDiagnostics: () => ({ loaded: true, paused: false, frameCount: f }),
      };
    };
    const desc = {
      schema: "id.vm-watch/v1",
      descriptorId: "test/seek-delta0",
      systemId: "nes",
      fields: { score: { domain: "ram", addr: 0, type: "u8" } },
      invariants: [{ kind: "deltaMax", ref: "score", maxDelta: 0 }],
      boards: [{ boardId: "main", sort: "desc", value: { ref: "score" } }],
    };

    const rec = createRecordedAdapter(makeMock(), { keyframeInterval: 2, watchDescriptor: desc });
    assert.equal(rec.load(rom).ok, true);
    for (let i = 0; i < 4; i++) rec.runFrame();
    assert.equal(rec.getReplayRecording().watchResult.valid, false);

    assert.equal(rec.seekToFrame(2).ok, true);
    assert.equal(rec.getLiveWatchHud().valid, true);
    assert.equal(rec.getLiveWatchHud().frameIndex, 2);
    // Tip watchResult remains preserved while scrubbed without branching
    assert.equal(rec.getReplayRecording().watchResult.valid, false);

    // Direct runFrame() across frame 2 -> 3 MUST catch deltaMax: 0
    rec.runFrame();
    rec.runFrame();
    const afterBranch = rec.getReplayRecording();
    assert.equal(afterBranch.watchResult.valid, false);
    assert.ok(afterBranch.watchResult.invariantViolations.some((v) => v.startsWith("deltaMax:score:5>0")));

    const rep = replayVmRecording({
      adapter: makeMock(),
      romBytes: rom,
      recording: afterBranch,
      watchDescriptor: desc,
    });
    assert.equal(rep.ok, false);
    assert.equal(rep.code, "watch_invariant_violation");
    assert.deepEqual(afterBranch.watchResult, rep.watchResult);
  }

  // Scenarios 2 & 3: wasm4/counter-save.wasm levels parity on seekToFrame(2)+branch AND HUD sync at seekToFrame(0)
  {
    const romBytes = fs.readFileSync(path.join(FIXTURES_DIR, "wasm4/counter-save.wasm"));
    const desc = {
      schema: "id.vm-watch/v1",
      descriptorId: "test/w4-counter-levels",
      systemId: "wasm4",
      fields: { counter: { domain: "storage", addr: 0, type: "u8" } },
      lifecycle: { levelKey: "counter" },
      boards: [{ boardId: "main", sort: "desc", value: { ref: "counter" } }],
    };

    const rec = createRecordedAdapter(createWasm4Adapter(), {
      keyframeInterval: 2,
      watchDescriptor: desc,
    });
    assert.equal(rec.load(romBytes).ok, true);
    rec.keyDown("z"); rec.runFrame(); // 1 -> counter=1
    rec.keyUp("z"); rec.runFrame();   // 2 -> counter=1
    rec.keyDown("z"); rec.runFrame(); // 3 -> counter=2
    rec.keyUp("z"); rec.runFrame();   // 4 -> counter=2
    rec.runFrame();                   // 5 -> counter=2

    // Scenario 3: seekToFrame(0) refreshes getLiveWatchHud() immediately while preserving tip watchResult
    assert.equal(rec.seekToFrame(0).ok, true);
    assert.equal(rec.getLiveWatchHud().frameIndex, 0);
    assert.equal(rec.getLiveWatchHud().fields.counter, 0);
    assert.equal(rec.getReplayRecording().watchResult.fields.counter, 2);

    // Scenario 2: seekToFrame(2) + keyDown/runFrame produces bit-identical watchResult to replayVmRecording
    assert.equal(rec.seekToFrame(2).ok, true);
    assert.equal(rec.getLiveWatchHud().frameIndex, 2);
    assert.equal(rec.getLiveWatchHud().fields.counter, 1);
    rec.keyDown("z"); rec.runFrame(); // 3
    rec.keyUp("z"); rec.runFrame();   // 4
    rec.runFrame();                   // 5

    const branched = rec.getReplayRecording();
    const rep = replayVmRecording({
      adapter: createWasm4Adapter(),
      romBytes,
      recording: branched,
      watchDescriptor: desc,
      verifyCheckpoints: true,
    });
    assert.equal(rep.ok, true, `branched replay failed: ${rep.code}: ${rep.reason}`);
    assert.deepEqual(branched.watchResult, rep.watchResult);
    assert.equal(branched.watchResult.levels[0].enteredFrame, 0);
    assert.equal(branched.watchResult.levels[0].elapsedMs, 83);
    assert.equal(branched.watchResult.levels[0].scoreDelta, 2);
  }
});

test("F4 Iter4 hardening: CHIP-8 numeric/held keys & paused runFrame parity, maxKeyframes ring buffer bound, structured mismatch on all digest tampers, and enableTelemetry:false suppression (oracle: Contract #2)", () => {
  const chip8Mod = loadMod("chip8/core/chip8_core.wasm");
  const chip8Rom = fs.readFileSync(path.join(FIXTURES_DIR, "chip8/beacon.ch8"));
  const w4Rom = fs.readFileSync(path.join(FIXTURES_DIR, "wasm4/counter-save.wasm"));

  // 1. CHIP-8 numeric keys (keyDown(1)/keyDown(5)), held-key across keyframe, faithful paused-frame recording, & seekToFrame(7) parity
  {
    const rec = createRecordedAdapter(createChip8Adapter({ coreWasmModule: chip8Mod }), {
      keyframeInterval: 4,
    });
    assert.equal(rec.load(chip8Rom).ok, true);
    const pausedFb0 = sha256Hex(rec.getFrame().rgba);
    // Calling runFrame() before resume() while paused faithfully records paused frames with unchanged FB
    rec.runFrame();
    rec.runFrame();
    const pausedRec = rec.getReplayRecording();
    assert.equal(pausedRec.totalFrames, 2);
    assert.equal(pausedRec.startPaused, true);
    assert.equal(sha256Hex(rec.getFrame().rgba), pausedFb0);

    rec.resume();
    const expectedFbs = [];
    const expectedStates = [];
    for (let i = 0; i < 12; i++) {
      if (i === 1) rec.keyDown(1);
      if (i === 4) rec.keyDown(5);
      if (i === 7) {
        rec.keyUp(1);
        rec.keyUp(5);
      }
      rec.runFrame();
      expectedFbs.push(sha256Hex(rec.getFrame().rgba));
      expectedStates.push(rec.snapshot().envelope.payload.stateSha256);
    }

    // Frame 7 = 2 paused frames + 5 resumed frames (expectedFbs[4] / expectedStates[4])
    const seek7 = rec.seekToFrame(7);
    assert.equal(seek7.ok, true);
    assert.equal(seek7.fbSha256, expectedFbs[4]);
    assert.equal(rec.snapshot().envelope.payload.stateSha256, expectedStates[4]);

    // seekToFrame(0) while unpaused keeps adapter unpaused so subsequent runFrame works
    const seek0 = rec.seekToFrame(0);
    assert.equal(seek0.ok, true);
    assert.equal(rec.getDiagnostics().paused, false);

    const recording = rec.getReplayRecording();
    assert.equal(recording.totalFrames, 14);
    assert.equal(recording.startPaused, true);
    assert.ok(
      recording.events.some((ev) => ev.frame === 2 && ev.kind === "resume"),
      "expected { frame: 2, kind: 'resume' } transition event",
    );
    assert.ok(recording.events.length >= 5);
    const rep = replayVmRecording({
      adapter: createChip8Adapter({ coreWasmModule: chip8Mod }),
      romBytes: chip8Rom,
      recording,
      verifyCheckpoints: true,
    });
    assert.equal(rep.ok, true, `CHIP-8 replay failed: ${rep.code}: ${rep.reason}`);

    // Round-trip startPaused + resume transition through id.run/v1 frames codec
    const encoded = encodeVmReplayToRunFrames(recording, { appId: "chip8/beacon", modeRoot: "system" });
    const decoded = decodeRunFramesToVmReplay(encoded.header, encoded.frames);
    assert.equal(decoded.startPaused, true);
    assert.equal(decoded.recordingSha256, recording.recordingSha256);
    const decodedRep = replayVmRecording({
      adapter: createChip8Adapter({ coreWasmModule: chip8Mod }),
      romBytes: chip8Rom,
      recording: decoded,
      verifyCheckpoints: true,
    });
    assert.equal(decodedRep.ok, true, `Decoded CHIP-8 replay failed: ${decodedRep.code}: ${decodedRep.reason}`);
  }

  // 2. maxKeyframes: 4 over 40 frames with keyframeInterval: 4 bounds listCheckpoints() & recording.checkpoints to <= 4
  {
    const rec = createRecordedAdapter(createWasm4Adapter(), {
      keyframeInterval: 4,
      maxKeyframes: 4,
    });
    assert.equal(rec.load(w4Rom).ok, true);
    for (let i = 0; i < 40; i++) {
      if (i === 10) rec.keyDown("z");
      if (i === 12) rec.keyUp("z");
      rec.runFrame();
    }
    const cps = rec.listCheckpoints();
    assert.equal(cps.length, 4);
    assert.deepEqual(cps.map((c) => c.frame), [28, 32, 36, 40]);
    assert.equal(rec.getKeyframeStats().evictedKeyframes, 6);

    const recording = rec.getReplayRecording();
    assert.equal(recording.checkpoints.length, 4);
    assert.equal(rec.seekToFrame(3).ok, true);
    assert.equal(rec.seekToFrame(30).ok, true);

    const rep = replayVmRecording({
      adapter: createWasm4Adapter(),
      romBytes: w4Rom,
      recording,
      verifyCheckpoints: true,
    });
    assert.equal(rep.ok, true);
    assert.equal(rep.checkpointsVerified, 4);

    // 3. Tampered finalStateSha256 (with AND without recomputing recordingSha256) ALWAYS yields structured mismatch
    const tamperedStaleHash = { ...recording, finalStateSha256: "f".repeat(64) };
    const rStale = replayVmRecording({
      adapter: createWasm4Adapter(),
      romBytes: w4Rom,
      recording: tamperedStaleHash,
    });
    assert.equal(rStale.ok, false);
    assert.equal(rStale.code, "recording_digest_mismatch");
    assert.equal(rStale.mismatch.kind, "recording_digest");
    assert.equal(rStale.mismatch.frame, 40);
    assert.equal(typeof rStale.mismatch.expected, "string");
    assert.equal(typeof rStale.mismatch.actual, "string");

    const tamperedRehash = { ...recording, finalStateSha256: "f".repeat(64), recordingSha256: null };
    tamperedRehash.recordingSha256 = computeRecordingSha256(tamperedRehash);
    const rRehash = replayVmRecording({
      adapter: createWasm4Adapter(),
      romBytes: w4Rom,
      recording: tamperedRehash,
    });
    assert.equal(rRehash.ok, false);
    assert.equal(rRehash.code, "state_digest_mismatch");
    assert.equal(rRehash.mismatch.kind, "final_state");
    assert.equal(rRehash.mismatch.frame, 40);
    assert.equal(rRehash.mismatch.expected, "f".repeat(64));
  }

  // 4. enableTelemetry: false explicitly suppresses BOTH host-ABI and trace telemetry events
  {
    const rom = new Uint8Array([1, 2, 3, 4]);
    const romSha = sha256Hex(rom);
    const makeTelMock = () => {
      let f = 0;
      return {
        describe: () => ({
          systemId: "wasm4",
          profileId: "wasm4-v1",
          display: { refreshHz: 60 },
          capabilities: { stepMode: "frame" },
        }),
        load: () => {
          f = 0;
          return { ok: true, digest: romSha };
        },
        resetSameRom: () => {
          f = 0;
          return { ok: true };
        },
        runFrame: () => {
          f += 1;
          return { ok: true };
        },
        snapshot: () => ({ ok: true, envelope: { schema: "id.vm-save/v1", payload: { f } } }),
        restore: (e) => {
          f = e.payload.f;
          return { ok: true };
        },
        getFrame: () => ({ rgba: new Uint8Array(4), dirty: false }),
        getDiagnostics: () => ({ loaded: true, paused: false, frameCount: f }),
        getTelemetryEvents: () => [
          { frame: 1, kind: "score", boardId: 0, value: 42, aux1: 0, aux2: 0, flags: 0 },
        ],
        getTraceEntries: () => ["@IDTV1:score,0,99"],
      };
    };

    const recOff = createRecordedAdapter(makeTelMock(), { enableTelemetry: false });
    assert.equal(recOff.load(rom).ok, true);
    recOff.runFrame();
    assert.deepEqual(recOff.getTelemetryEvents(), []);
    assert.deepEqual(recOff.getReplayRecording().telemetryEvents, []);

    const repOff = replayVmRecording({
      adapter: makeTelMock(),
      romBytes: rom,
      recording: recOff.getReplayRecording(),
      enableTelemetry: false,
    });
    assert.equal(repOff.ok, true);
    assert.deepEqual(repOff.telemetryEvents, []);

    const recOn = createRecordedAdapter(makeTelMock(), { enableTelemetry: true });
    assert.equal(recOn.load(rom).ok, true);
    recOn.runFrame();
    assert.equal(recOn.getTelemetryEvents().length, 2);
    assert.equal(recOn.getReplayRecording().telemetryEvents.length, 2);
  }
});

test("F4 Iter5 hardening: alias keyUp across gamepad & CHIP-8 adapters, CHIP-8 setInput+keyUp seek parity, fail-closed pinned descriptorSha256 with null watch, and Uxn loadMeta.enableTelemetry isolation (oracle: Contract #2)", () => {
  const chip8Mod = loadMod("chip8/core/chip8_core.wasm");
  const chip8Rom = fs.readFileSync(path.join(FIXTURES_DIR, "chip8/beacon.ch8"));
  const uxnMod = loadMod("uxn/core/uxn_core.wasm");
  const picoMod = loadMod("pico8/core/pico8_core.wasm");

  // 1. Gamepad adapters: keyDown("Z") + keyUp("z") (plus re-press keyDown("Z")) records & replays cleanly
  const gamepadCases = [
    {
      name: "wasm4",
      make: () => createWasm4Adapter(),
      rom: fs.readFileSync(path.join(FIXTURES_DIR, "wasm4/counter-save.wasm")),
    },
    {
      name: "nes",
      make: () => createNesAdapter({ coreWasmModule: loadMod("nes/core/nes_core.wasm") }),
      rom: fs.readFileSync(path.join(FIXTURES_DIR, "nes/homebrew.nes")),
    },
    {
      name: "gb",
      make: () => createGbAdapter({ coreWasmModule: loadMod("gb/core/gb_core.wasm") }),
      rom: fs.readFileSync(path.join(FIXTURES_DIR, "gb/homebrew.gb")),
    },
    {
      name: "gba",
      make: () => createGbaAdapter({ coreWasmModule: loadMod("gba/core/gba_core.wasm") }),
      rom: fs.readFileSync(path.join(FIXTURES_DIR, "gba/homebrew.gba")),
    },
    {
      name: "snes",
      make: () => createSnesAdapter({ coreWasmModule: loadMod("snes/core/snes_core.wasm") }),
      rom: fs.readFileSync(path.join(FIXTURES_DIR, "snes/homebrew.sfc")),
    },
    {
      name: "genesis",
      make: () => createGenesisAdapter({ coreWasmModule: loadMod("genesis/core/genesis_core.wasm") }),
      rom: fs.readFileSync(path.join(FIXTURES_DIR, "genesis/homebrew.md")),
    },
    {
      name: "pico8",
      make: () => createPico8Adapter({ coreWasmModule: picoMod }),
      rom: fs.readFileSync(path.join(FIXTURES_DIR, "pico8/beacon.p8")),
    },
    {
      name: "tic80",
      make: () => createTic80Adapter({ coreWasmModule: loadMod("tic80/core/tic80_core.wasm") }),
      rom: fs.readFileSync(path.join(FIXTURES_DIR, "tic80/beacon.tic")),
    },
  ];
  for (const tc of gamepadCases) {
    const rec = createRecordedAdapter(tc.make(), { keyframeInterval: 2 });
    assert.equal(rec.load(tc.rom).ok, true, `${tc.name} load failed`);
    rec.keyDown("Z");
    rec.runFrame();
    rec.keyUp("z"); // case-alias release
    rec.keyUp("z"); // duplicate release must still deduplicate
    rec.runFrame();
    rec.keyDown("Z"); // re-press after alias release must NOT be deduplicated
    rec.runFrame();
    rec.keyUp("Z");
    rec.runFrame();

    const recording = rec.getReplayRecording();
    const kinds = recording.events.map((e) => `${e.kind}:${e.key}`);
    assert.deepEqual(
      kinds,
      ["keyDown:Z", "keyUp:z", "keyDown:Z", "keyUp:Z"],
      `${tc.name} unexpected recorded events: ${JSON.stringify(kinds)}`,
    );

    const rep = replayVmRecording({
      adapter: tc.make(),
      romBytes: tc.rom,
      recording,
      verifyCheckpoints: true,
    });
    assert.equal(rep.ok, true, `${tc.name} alias keyUp replay failed: ${rep.code}: ${rep.reason}`);

    // Verify seek + branch preserves identical alias-release deduplication state
    assert.equal(rec.seekToFrame(2).ok, true);
    rec.keyUp("z"); // already released at frame 1 -> must remain deduplicated after truncate
    rec.keyDown("Z");
    rec.runFrame();
    const branched = rec.getReplayRecording();
    const repBranched = replayVmRecording({
      adapter: tc.make(),
      romBytes: tc.rom,
      recording: branched,
      verifyCheckpoints: true,
    });
    assert.equal(
      repBranched.ok,
      true,
      `${tc.name} post-scrub alias branch failed: ${repBranched.code}: ${repBranched.reason}`,
    );
  }

  // 1b. Cross-key hardware button aliases (Space->z on wasm4, ArrowLeft->a on gb, c->z on pico8)
  {
    const crossCases = [
      {
        name: "wasm4-space-z",
        make: () => createWasm4Adapter(),
        rom: fs.readFileSync(path.join(FIXTURES_DIR, "wasm4/counter-save.wasm")),
        down: " ",
        up: "z",
      },
      {
        name: "gb-arrowleft-a",
        make: () => createGbAdapter({ coreWasmModule: loadMod("gb/core/gb_core.wasm") }),
        rom: fs.readFileSync(path.join(FIXTURES_DIR, "gb/homebrew.gb")),
        down: "ArrowLeft",
        up: "a",
      },
      {
        name: "pico8-c-z",
        make: () => createPico8Adapter({ coreWasmModule: picoMod }),
        rom: fs.readFileSync(path.join(FIXTURES_DIR, "pico8/beacon.p8")),
        down: "c",
        up: "z",
      },
    ];
    for (const cc of crossCases) {
      const rec = createRecordedAdapter(cc.make(), { keyframeInterval: 2 });
      assert.equal(rec.load(cc.rom).ok, true);
      rec.keyDown(cc.down);
      rec.runFrame();
      rec.keyUp(cc.up);
      rec.runFrame();
      const recording = rec.getReplayRecording();
      assert.deepEqual(
        recording.events.map((e) => `${e.kind}:${e.key}`),
        [`keyDown:${cc.down}`, `keyUp:${cc.up}`],
        `${cc.name} should record cross-key alias release`,
      );
      const rep = replayVmRecording({
        adapter: cc.make(),
        romBytes: cc.rom,
        recording,
        verifyCheckpoints: true,
      });
      assert.equal(rep.ok, true, `${cc.name} replay failed: ${rep.code}: ${rep.reason}`);
    }
  }

  // 2. CHIP-8 keyDown("A") + keyUp(10) and keyDown(" 5 ") + keyUp(5) normalize & replay cleanly
  {
    const rec = createRecordedAdapter(createChip8Adapter({ coreWasmModule: chip8Mod }), {
      keyframeInterval: 2,
    });
    assert.equal(rec.load(chip8Rom).ok, true);
    rec.resume();
    rec.keyDown("A");
    rec.runFrame();
    rec.keyDown(" 5 ");
    rec.runFrame();
    rec.keyUp(10);
    rec.runFrame();
    rec.keyUp(5);
    rec.runFrame();
    rec.runFrame();

    const recording = rec.getReplayRecording();
    assert.deepEqual(
      recording.events.map((e) => `${e.kind}:${e.key}`),
      ["keyDown:a", "keyDown:5", "keyUp:a", "keyUp:5"],
    );
    const rep = replayVmRecording({
      adapter: createChip8Adapter({ coreWasmModule: chip8Mod }),
      romBytes: chip8Rom,
      recording,
      verifyCheckpoints: true,
    });
    assert.equal(rep.ok, true, `CHIP-8 mixed-case/numeric keyUp replay failed: ${rep.code}: ${rep.reason}`);
  }

  // 3. CHIP-8 setInput({ keys }) + keyUp across keyframe boundary preserves unaffected held keys in seekToFrame(5)
  {
    const rec = createRecordedAdapter(createChip8Adapter({ coreWasmModule: chip8Mod }), {
      keyframeInterval: 4,
    });
    assert.equal(rec.load(chip8Rom).ok, true);
    rec.resume();
    const keys1and5 = new Array(16).fill(false);
    keys1and5[1] = true;
    keys1and5[5] = true;
    const states = [];
    const fbs = [];
    for (let f = 0; f < 8; f++) {
      if (f === 1) rec.setInput({ keys: keys1and5 });
      if (f === 2) rec.keyUp(5); // key 1 MUST remain held across keyframe 4
      rec.runFrame();
      states.push(rec.snapshot().envelope.payload.stateSha256);
      fbs.push(sha256Hex(rec.getFrame().rgba));
    }

    const seek5 = rec.seekToFrame(5);
    assert.equal(seek5.ok, true);
    assert.equal(seek5.keyframeUsed, 4);
    assert.equal(rec.snapshot().envelope.payload.stateSha256, states[4]);
    assert.equal(seek5.fbSha256, fbs[4]);
  }

  // 4. Pinned / tampered descriptorSha256 MUST fail closed even when resolvedWatch === null
  {
    const customPicoCart = new TextEncoder().encode(
      "pico-8 cartridge // http://www.pico-8.com\nversion 41\n__lua__\nx=0\nfunction _update() x=x+1 end\nfunction _draw() cls(0) end\n",
    );
    const rec = createRecordedAdapter(createPico8Adapter({ coreWasmModule: picoMod }), {
      keyframeInterval: 2,
    });
    assert.equal(rec.load(customPicoCart).ok, true);
    rec.runFrame();
    rec.runFrame();
    const baseRec = rec.getReplayRecording();
    assert.equal(baseRec.descriptorSha256, null);

    const tampered = {
      ...baseRec,
      descriptorSha256: "f".repeat(64),
      recordingSha256: null,
    };
    tampered.recordingSha256 = computeRecordingSha256(tampered);

    const rep = replayVmRecording({
      adapter: createPico8Adapter({ coreWasmModule: picoMod }),
      romBytes: customPicoCart,
      recording: tampered,
    });
    assert.equal(rep.ok, false);
    assert.equal(rep.code, "descriptor_digest_mismatch");
    assert.deepEqual(rep.mismatch, {
      frame: 0,
      kind: "descriptor_digest",
      expected: "f".repeat(64),
      actual: null,
    });
  }

  // 5. enableTelemetry: false MUST block loadMeta.enableTelemetry: true and loadMeta.quirks.idTelemetryV1: true on Uxn
  {
    const uxnTelRom = buildUxnTelemetryRom();
    const rec = createRecordedAdapter(createUxnAdapter({ coreWasmModule: uxnMod }), {
      enableTelemetry: false,
      keyframeInterval: 2,
    });
    assert.equal(
      rec.load(uxnTelRom, { enableTelemetry: true, quirks: { idTelemetryV1: true } }).ok,
      true,
    );
    rec.runFrame();
    rec.runFrame();
    const rOff = rec.getReplayRecording();
    assert.equal(rOff.enableTelemetry, false);
    assert.deepEqual(rOff.telemetryEvents, []);

    const rep = replayVmRecording({
      adapter: createUxnAdapter({ coreWasmModule: uxnMod }),
      romBytes: uxnTelRom,
      recording: rOff,
      enableTelemetry: false,
      loadMeta: { enableTelemetry: true, quirks: { idTelemetryV1: true } },
    });
    assert.equal(rep.ok, true, `Uxn replay with enableTelemetry:false failed: ${rep.code}: ${rep.reason}`);
    assert.deepEqual(rep.telemetryEvents, []);
  }
});

test("F4 Iter6 hardening: Uxn quirks.idTelemetryV1 tracking, Pyxel numeric keycodes replay parity, and rejected setInput preserving CHIP-8 held keys across keyframes (oracle: Contract #2)", () => {
  const uxnMod = loadMod("uxn/core/uxn_core.wasm");
  const pyxelMod = loadMod("pyxel/core/pyxel_core.wasm");
  const chip8Mod = loadMod("chip8/core/chip8_core.wasm");
  const uxnTelRom = buildUxnTelemetryRom();
  const pyxelRom = fs.readFileSync(path.join(FIXTURES_DIR, "pyxel/beacon.pyxapp"));
  const chip8Rom = fs.readFileSync(path.join(FIXTURES_DIR, "chip8/beacon.ch8"));

  // 1a. Uxn default createRecordedAdapter + load(rom, { quirks: { idTelemetryV1: true } })
  {
    const rec = createRecordedAdapter(createUxnAdapter({ coreWasmModule: uxnMod }), {
      keyframeInterval: 2,
    });
    assert.equal(rec.load(uxnTelRom, { quirks: { idTelemetryV1: true } }).ok, true);
    rec.runFrame();
    rec.runFrame();
    const recording = rec.getReplayRecording();
    assert.equal(recording.enableTelemetry, true);
    assert.equal(recording.telemetryEvents.length, 1);

    // Replay with matching loadMeta
    const repWithMeta = replayVmRecording({
      adapter: createUxnAdapter({ coreWasmModule: uxnMod }),
      romBytes: uxnTelRom,
      recording,
      loadMeta: { quirks: { idTelemetryV1: true } },
      verifyCheckpoints: true,
    });
    assert.equal(
      repWithMeta.ok,
      true,
      `Uxn quirks.idTelemetryV1 replay with loadMeta failed: ${repWithMeta.code}: ${repWithMeta.reason}`,
    );
    assert.equal(repWithMeta.telemetryEvents.length, 1);

    // Replay without loadMeta (inherits recording.enableTelemetry === true)
    const repNoMeta = replayVmRecording({
      adapter: createUxnAdapter({ coreWasmModule: uxnMod }),
      romBytes: uxnTelRom,
      recording,
      verifyCheckpoints: true,
    });
    assert.equal(
      repNoMeta.ok,
      true,
      `Uxn quirks.idTelemetryV1 replay without loadMeta failed: ${repNoMeta.code}: ${repNoMeta.reason}`,
    );
    assert.equal(repNoMeta.telemetryEvents.length, 1);
  }

  // 1b. Uxn default createRecordedAdapter + load(rom, { enableTelemetry: false, quirks: { idTelemetryV1: true } })
  {
    const rec = createRecordedAdapter(createUxnAdapter({ coreWasmModule: uxnMod }), {
      keyframeInterval: 2,
    });
    assert.equal(
      rec.load(uxnTelRom, { enableTelemetry: false, quirks: { idTelemetryV1: true } }).ok,
      true,
    );
    rec.runFrame();
    rec.runFrame();
    const recording = rec.getReplayRecording();
    assert.equal(recording.enableTelemetry, false);
    assert.deepEqual(recording.telemetryEvents, []);
    assert.equal(rec.unwrap().getDeviceDenials().byDevice["reserved-0xf0"], 16);

    const rep = replayVmRecording({
      adapter: createUxnAdapter({ coreWasmModule: uxnMod }),
      romBytes: uxnTelRom,
      recording,
      loadMeta: { quirks: { idTelemetryV1: true } },
      verifyCheckpoints: true,
    });
    assert.equal(
      rep.ok,
      true,
      `Uxn explicit meta.enableTelemetry:false replay failed: ${rep.code}: ${rep.reason}`,
    );
    assert.deepEqual(rep.telemetryEvents, []);
  }

  // 2. Pyxel numeric keycodes: keyDown(122)+keyUp(122), keyDown(122)+keyUp("z"), keyDown(0x4000004f)+keyUp("ArrowRight"), and mouse code 0x50000001
  {
    const pyxelCases = [
      { name: "num-122-to-122", down: 122, up: 122, expected: ["keyDown:z", "keyUp:z"] },
      { name: "num-122-to-z", down: 122, up: "z", expected: ["keyDown:z", "keyUp:z"] },
      {
        name: "num-right-to-ArrowRight",
        down: 0x4000004f,
        up: "ArrowRight",
        expected: ["keyDown:ArrowRight", "keyUp:ArrowRight"],
      },
      {
        name: "num-mouse-left",
        down: 0x50000001,
        up: 0x50000001,
        expected: ["keyDown:pyxel:1342177281", "keyUp:pyxel:1342177281"],
      },
    ];
    for (const tc of pyxelCases) {
      const rec = createRecordedAdapter(createPyxelAdapter({ coreWasmModule: pyxelMod }), {
        keyframeInterval: 2,
      });
      assert.equal(rec.load(pyxelRom).ok, true);
      assert.equal(rec.keyDown(tc.down), true);
      rec.runFrame();
      assert.equal(rec.keyUp(tc.up), true);
      rec.runFrame();
      rec.runFrame();
      const recording = rec.getReplayRecording();
      assert.deepEqual(
        recording.events.map((e) => `${e.kind}:${e.key}`),
        tc.expected,
        `Pyxel ${tc.name} unexpected normalized events`,
      );
      const rep = replayVmRecording({
        adapter: createPyxelAdapter({ coreWasmModule: pyxelMod }),
        romBytes: pyxelRom,
        recording,
        verifyCheckpoints: true,
      });
      assert.equal(rep.ok, true, `Pyxel ${tc.name} replay failed: ${rep.code}: ${rep.reason}`);
    }
  }

  // 3. Rejected chip8.setInput({ bad: 1 }) MUST NOT clear heldKeys or corrupt seekToFrame(5) across keyframe 4
  {
    const rec = createRecordedAdapter(createChip8Adapter({ coreWasmModule: chip8Mod }), {
      keyframeInterval: 4,
    });
    assert.equal(rec.load(chip8Rom).ok, true);
    rec.resume();
    rec.keyDown(1);
    const states = [];
    const fbs = [];
    rec.runFrame(); // frame 1
    states.push(rec.snapshot().envelope.payload.stateSha256);
    fbs.push(sha256Hex(rec.getFrame().rgba));

    const badRes = rec.setInput({ bad: 1 });
    assert.equal(badRes.ok, false);
    for (let f = 1; f < 8; f++) {
      rec.runFrame();
      states.push(rec.snapshot().envelope.payload.stateSha256);
      fbs.push(sha256Hex(rec.getFrame().rgba));
    }

    const recording = rec.getReplayRecording();
    assert.deepEqual(
      recording.events.map((e) => `${e.kind}:${e.key ?? ""}`),
      ["keyDown:1"],
      "Rejected setInput must not be recorded",
    );

    const seek5 = rec.seekToFrame(5);
    assert.equal(seek5.ok, true);
    assert.equal(seek5.keyframeUsed, 4);
    assert.equal(rec.snapshot().envelope.payload.stateSha256, states[4]);
    assert.equal(seek5.fbSha256, fbs[4]);

    const rep = replayVmRecording({
      adapter: createChip8Adapter({ coreWasmModule: chip8Mod }),
      romBytes: chip8Rom,
      recording,
      verifyCheckpoints: true,
    });
    assert.equal(rep.ok, true, `CHIP-8 rejected setInput replay failed: ${rep.code}: ${rep.reason}`);
  }
});

test("F4/F5 Iter7 hardening: strict !effectiveTelemetry & !activeEnableTelemetry gating on PICO-8 @IDTV1: trace and WASM-4 env.id_telemetry_v1 (oracle: Contract #2 & #3)", () => {
  const picoMod = loadMod("pico8/core/pico8_core.wasm");

  // Minimal WASM-4 cartridge declaring & invoking env.id_telemetry_v1(kind, boardId, valueLo, valueHi, aux)
  const encodeUleb = (v) => {
    const out = [];
    let n = v >>> 0;
    do {
      let b = n & 0x7f;
      n >>>= 7;
      if (n !== 0) b |= 0x80;
      out.push(b);
    } while (n !== 0);
    return out;
  };
  const encodeSleb = (v) => {
    const out = [];
    let n = v | 0;
    while (true) {
      const b = n & 0x7f;
      n >>= 7;
      if ((n === 0 && (b & 0x40) === 0) || (n === -1 && (b & 0x40) !== 0)) {
        out.push(b);
        break;
      }
      out.push(b | 0x80);
    }
    return out;
  };
  const encStr = (s) => {
    const bytes = [...new TextEncoder().encode(s)];
    return [...encodeUleb(bytes.length), ...bytes];
  };
  const encSec = (id, body) => [id, ...encodeUleb(body.length), ...body];
  const buildWasm4TelemetryRom = () => {
    const typeSec = encSec(1, [2, 0x60, 5, 0x7f, 0x7f, 0x7f, 0x7f, 0x7f, 0, 0x60, 0, 0]);
    const importSec = encSec(2, [
      2,
      ...encStr("env"), ...encStr("memory"), 0x02, 0x01, 1, 1,
      ...encStr("env"), ...encStr("id_telemetry_v1"), 0x00, 0,
    ]);
    const funcSec = encSec(3, [2, 1, 1]);
    const exportSec = encSec(7, [2, ...encStr("start"), 0x00, 1, ...encStr("update"), 0x00, 2]);
    const startBody = [
      0,
      0x41, ...encodeSleb(1), 0x41, ...encodeSleb(0), 0x41, ...encodeSleb(1),
      0x41, ...encodeSleb(0), 0x41, ...encodeSleb(7), 0x10, 0, 0x0b,
    ];
    const updBody = [
      0,
      0x41, ...encodeSleb(0), 0x41, ...encodeSleb(0), 0x41, ...encodeSleb(999),
      0x41, ...encodeSleb(0), 0x41, ...encodeSleb(0), 0x10, 0, 0x0b,
    ];
    const codeSec = encSec(10, [
      2,
      ...encodeUleb(startBody.length), ...startBody,
      ...encodeUleb(updBody.length), ...updBody,
    ]);
    return new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, ...typeSec, ...importSec, ...funcSec, ...exportSec, ...codeSec]);
  };

  // 1. PICO-8 "@IDTV1:" trace cart under enableTelemetry: false, default omitted, and enableTelemetry: true
  const picoCart = new TextEncoder().encode(
    'pico-8 cartridge // http://www.pico-8.com\nversion 41\n__lua__\nx=0\nfunction _update()\n x=x+1\n if x==1 then printh("@IDTV1:score,0,777") end\nend\nfunction _draw() cls(0) end\n',
  );
  for (const label of ["explicit-false", "default-omitted"]) {
    const opts = label === "explicit-false" ? { enableTelemetry: false, keyframeInterval: 1 } : { keyframeInterval: 1 };
    const pRec = createRecordedAdapter(createPico8Adapter({ coreWasmModule: picoMod }), opts);
    assert.equal(pRec.load(picoCart).ok, true, `pico8 ${label} load failed`);
    pRec.runFrame();
    assert.deepEqual(pRec.getTelemetryEvents(), [], `pico8 ${label} getTelemetryEvents must be []`);
    const pRecording = pRec.getReplayRecording();
    assert.equal(pRecording.enableTelemetry, false, `pico8 ${label} recording.enableTelemetry must be false`);
    assert.deepEqual(pRecording.telemetryEvents, [], `pico8 ${label} recording.telemetryEvents must be []`);

    // Replay WITHOUT passing explicit enableTelemetry override -> inherits recording.enableTelemetry === false
    const pRep = replayVmRecording({
      adapter: createPico8Adapter({ coreWasmModule: picoMod }),
      romBytes: picoCart,
      recording: pRecording,
      verifyCheckpoints: true,
    });
    assert.equal(pRep.ok, true, `pico8 ${label} replay failed: ${pRep.code}: ${pRep.reason}`);
    assert.deepEqual(pRep.telemetryEvents, [], `pico8 ${label} replay must NOT leak @IDTV1: trace events`);
  }

  {
    const pRecOn = createRecordedAdapter(createPico8Adapter({ coreWasmModule: picoMod }), {
      enableTelemetry: true,
      keyframeInterval: 1,
    });
    assert.equal(pRecOn.load(picoCart).ok, true);
    pRecOn.runFrame();
    const pRecordingOn = pRecOn.getReplayRecording();
    assert.equal(pRecordingOn.enableTelemetry, true);
    assert.equal(pRecordingOn.telemetryEvents.length, 1);
    assert.equal(pRecordingOn.telemetryEvents[0].kind, "score");
    assert.equal(pRecordingOn.telemetryEvents[0].value, 777);

    const pRepOn = replayVmRecording({
      adapter: createPico8Adapter({ coreWasmModule: picoMod }),
      romBytes: picoCart,
      recording: pRecordingOn,
      verifyCheckpoints: true,
    });
    assert.equal(pRepOn.ok, true);
    assert.equal(pRepOn.telemetryEvents.length, 1);
    assert.equal(pRepOn.telemetryEvents[0].value, 777);
  }

  // 2. WASM-4 opt-in env.id_telemetry_v1 cart under enableTelemetry: false, default omitted, and enableTelemetry: true
  const w4TelRom = buildWasm4TelemetryRom();
  for (const label of ["explicit-false", "default-omitted"]) {
    const opts = label === "explicit-false" ? { enableTelemetry: false, keyframeInterval: 1 } : { keyframeInterval: 1 };
    const w4Rec = createRecordedAdapter(createWasm4Adapter(), opts);
    assert.equal(w4Rec.load(w4TelRom).ok, true, `wasm4 ${label} load failed`);
    w4Rec.runFrame();
    assert.deepEqual(w4Rec.getTelemetryEvents(), [], `wasm4 ${label} getTelemetryEvents must be []`);
    const w4Recording = w4Rec.getReplayRecording();
    assert.equal(w4Recording.enableTelemetry, false, `wasm4 ${label} recording.enableTelemetry must be false`);
    assert.deepEqual(w4Recording.telemetryEvents, [], `wasm4 ${label} recording.telemetryEvents must be []`);

    // Replay WITHOUT passing explicit enableTelemetry override -> inherits recording.enableTelemetry === false
    const w4Rep = replayVmRecording({
      adapter: createWasm4Adapter(),
      romBytes: w4TelRom,
      recording: w4Recording,
      verifyCheckpoints: true,
    });
    assert.equal(w4Rep.ok, true, `wasm4 ${label} replay failed: ${w4Rep.code}: ${w4Rep.reason}`);
    assert.deepEqual(w4Rep.telemetryEvents, [], `wasm4 ${label} replay must NOT leak env.id_telemetry_v1 events`);
  }

  {
    const w4RecOn = createRecordedAdapter(createWasm4Adapter(), {
      enableTelemetry: true,
      keyframeInterval: 1,
    });
    assert.equal(w4RecOn.load(w4TelRom).ok, true);
    w4RecOn.runFrame();
    const w4RecordingOn = w4RecOn.getReplayRecording();
    assert.equal(w4RecordingOn.enableTelemetry, true);
    assert.ok(w4RecordingOn.telemetryEvents.length >= 2);
    assert.ok(w4RecordingOn.telemetryEvents.some((e) => e.kind === "score" && e.value === 999));

    const w4RepOn = replayVmRecording({
      adapter: createWasm4Adapter(),
      romBytes: w4TelRom,
      recording: w4RecordingOn,
      verifyCheckpoints: true,
    });
    assert.equal(w4RepOn.ok, true);
    assert.deepEqual(w4RepOn.telemetryEvents, w4RecordingOn.telemetryEvents);
  }
});

test("F4 Iter9 hardening: snapshotUntrustedJsonOnce rejects non-number Proxy array .length smuggling and ownKeys TOCTOU; sendText watch sampling parity holds across live, seekToFrame, and replayVmRecording (oracle: fail-closed array length/ownKeys checks; bit-exact live/seek/replay watchResult)", () => {
  // 1. Proxy array .length non-number / [Symbol.toPrimitive] smuggling attacks fail closed
  let frameReads = 0;
  let keyReads = 0;
  const evilEv = new Proxy(
    { frame: 0, kind: "keyDown", key: "a" },
    {
      get(t, p, r) {
        if (p === Symbol.toPrimitive) return () => 0;
        if (p === "frame") return ++frameReads <= 5 ? 0 : -99999;
        if (p === "key") return ++keyReads <= 3 ? "a" : "X".repeat(50000);
        return Reflect.get(t, p, r);
      },
    },
  );
  const proxyWithLength = (fakeLen) =>
    new Proxy([], {
      get(t, p, r) {
        return p === "length" ? fakeLen : Reflect.get(t, p, r);
      },
    });

  const baseRec = {
    schema: VM_REPLAY_SCHEMA,
    systemId: "nes",
    profileId: "nes",
    cartridgeId: "nes/test",
    cartridgeSha256: "a".repeat(64),
    seed: 0,
    enableTelemetry: false,
    totalFrames: 10,
    events: [],
    checkpoints: [],
  };

  // Attack on events
  const evSmuggleRes = validateVmReplayRecording({ ...baseRec, events: proxyWithLength(evilEv) });
  assert.equal(evSmuggleRes.ok, false);
  assert.equal(evSmuggleRes.code, "invalid_type");

  // Attack on checkpoints
  const evilCp = new Proxy(
    { frame: 0, stateSha256: "b".repeat(64) },
    {
      get(t, p, r) {
        if (p === Symbol.toPrimitive) return () => 0;
        if (p === "frame") return -123;
        return Reflect.get(t, p, r);
      },
    },
  );
  const cpSmuggleRes = validateVmReplayRecording({ ...baseRec, checkpoints: proxyWithLength(evilCp) });
  assert.equal(cpSmuggleRes.ok, false);
  assert.equal(cpSmuggleRes.code, "invalid_type");

  // Attack on nested events[0].input.arr (string, undefined, NaN, negative, float, Infinity)
  for (const badLen of ["smuggled_string", undefined, NaN, -1, 1.5, Infinity, () => "pwned"]) {
    const nestedRes = validateVmReplayRecording({
      ...baseRec,
      events: [{ frame: 0, kind: "setInput", input: { arr: proxyWithLength(badLen) } }],
    });
    assert.equal(nestedRes.ok, false, `expected bad array length ${String(badLen)} to fail closed`);
    assert.equal(nestedRes.code, "invalid_type");
  }

  // Attack on header.participants in decodeRunFramesToVmReplay
  const validRec = validateVmReplayRecording(baseRec);
  assert.equal(validRec.ok, true);
  const { header, frames } = encodeVmReplayToRunFrames(validRec.value, {
    appId: "nes-test",
    modeRoot: "system",
  });
  const smuggledParticipants = proxyWithLength({ evil: true });
  assert.throws(
    () => decodeRunFramesToVmReplay({ ...header, participants: smuggledParticipants }, frames),
    (err) => err?.code === "invalid_type",
  );

  // 2. Single-read Reflect.ownKeys() TOCTOU defense in validateVmReplayRecording & decodeRunFramesToVmReplay
  const makeFlipObjProxy = (baseObj, secondCallExtras) => {
    let calls = 0;
    const baseKeys = Object.keys(baseObj);
    const proxy = new Proxy(baseObj, {
      ownKeys() {
        calls += 1;
        return calls === 1 ? baseKeys : [...baseKeys, ...secondCallExtras];
      },
      getOwnPropertyDescriptor(t, p) {
        if (Object.prototype.hasOwnProperty.call(t, p)) {
          return Reflect.getOwnPropertyDescriptor(t, p);
        }
        return { enumerable: true, configurable: true, value: "injected" };
      },
      get(t, p, r) {
        if (Object.prototype.hasOwnProperty.call(t, p)) {
          return Reflect.get(t, p, r);
        }
        return "injected";
      },
    });
    return { proxy, getCalls: () => calls };
  };

  const symEvil = Symbol("evil");
  const flipInput = makeFlipObjProxy({ a: 1 }, [symEvil, "__proto__", "constructor"]);
  const flipRecRes = validateVmReplayRecording({
    ...baseRec,
    events: [{ frame: 0, kind: "setInput", input: flipInput.proxy }],
  });
  assert.equal(flipRecRes.ok, true);
  assert.equal(flipInput.getCalls(), 1, "snapshotUntrustedJsonOnce must invoke ownKeys strictly once on plain object");
  assert.deepEqual(flipRecRes.value.events[0].input, { a: 1 });
  assert.equal(Object.getPrototypeOf(flipRecRes.value.events[0].input), Object.prototype);

  // Flipping ownKeys on an array must also invoke ownKeys strictly once
  let arrOwnKeysCalls = 0;
  const flipArr = new Proxy([1, 2], {
    ownKeys(t) {
      arrOwnKeysCalls += 1;
      return arrOwnKeysCalls === 1 ? Reflect.ownKeys(t) : [...Reflect.ownKeys(t), symEvil, "__proto__"];
    },
  });
  const flipArrRes = validateVmReplayRecording({
    ...baseRec,
    events: [{ frame: 0, kind: "setInput", input: { vals: flipArr } }],
  });
  assert.equal(flipArrRes.ok, true);
  assert.equal(arrOwnKeysCalls, 1, "snapshotUntrustedJsonOnce must invoke ownKeys strictly once on array");
  assert.deepEqual(flipArrRes.value.events[0].input.vals, [1, 2]);

  // Direct symbol key on header in decodeRunFramesToVmReplay fails closed with forbidden_key and single ownKeys call
  let symHdrCalls = 0;
  const symHeader = new Proxy(
    { ...header },
    {
      ownKeys(t) {
        symHdrCalls += 1;
        return [...Reflect.ownKeys(t), symEvil];
      },
    },
  );
  assert.throws(
    () => decodeRunFramesToVmReplay(symHeader, frames),
    (err) => err?.code === "forbidden_key",
  );
  assert.equal(symHdrCalls, 1);

  // 3. Exact sendText watch sampling parity across live, seekToFrame, and replayVmRecording
  const makeTextAdventureAdapter = () => {
    let score = 0;
    let room = 1;
    let ticks = 0;
    let loaded = false;
    const render = () => {
      const pixels = new Uint8ClampedArray(16);
      pixels[0] = score & 0xff;
      pixels[1] = (score >> 8) & 0xff;
      pixels[2] = room & 0xff;
      pixels[3] = 255;
      return { width: 2, height: 2, pixels, dirty: true };
    };
    return {
      systemId: "zmachine",
      profileId: "zmachine",
      describe() {
        return {
          systemId: "zmachine",
          profileId: "zmachine",
          capabilities: { stepMode: "turn", snapshot: true },
        };
      },
      load(_romBytes) {
        score = 0;
        room = 1;
        ticks = 0;
        loaded = true;
        return { ok: true };
      },
      reset() {
        score = 0;
        room = 1;
        ticks = 0;
        return { ok: true };
      },
      sendText(cmd) {
        if (!loaded) return { ok: false, code: "not_loaded" };
        if (cmd === "step50") score += 50;
        else if (cmd === "room2") room = 2;
        else if (cmd === "room3") room = 3;
        else if (cmd === "cheat200") score += 200;
        else if (cmd === "drop150") score -= 150;
        return { ok: true };
      },
      runFrame() {
        ticks += 1;
        return { ok: true };
      },
      getFrame: render,
      readVariable(name) {
        if (name === "score") return score;
        if (name === "room") return room;
        return undefined;
      },
      snapshot() {
        return {
          ok: true,
          envelope: {
            schema: "id.vm-save/v1",
            payload: { score, room, ticks },
          },
        };
      },
      restore(env) {
        score = env.payload.score;
        room = env.payload.room;
        ticks = env.payload.ticks;
        return { ok: true };
      },
      getDiagnostics() {
        return { paused: false, frameDirty: true };
      },
    };
  };

  const romBytes = new Uint8Array([0x03, 0x00, 0x01, 0x02]);
  const cartSha = sha256Hex(romBytes);
  const textWatch = {
    schema: "id.vm-watch/v1",
    descriptorId: "test/iter9-sendtext-parity",
    systemId: "zmachine",
    fields: {
      score: { domain: "variable", name: "score", default: 0 },
      room: { domain: "variable", name: "room", default: 1 },
    },
    lifecycle: {
      startWhen: { op: "gt", args: [{ ref: "score" }, 0] },
      levelKey: { ref: "room" },
    },
    invariants: [
      { kind: "monotonic", ref: "score", direction: "non_decreasing" },
      { kind: "deltaMax", ref: "score", maxDelta: 60 },
    ],
    boards: [{ boardId: "main", sort: "desc", value: { ref: "score" } }],
  };

  // Case A: Turn-based multi-sendText level transitions at frame 0 (0 runFrame calls)
  {
    const live = createRecordedAdapter(makeTextAdventureAdapter(), {
      systemId: "zmachine",
      profileId: "zmachine",
      cartridgeId: "zmachine/iter9-levels",
      cartridgeSha256: cartSha,
      watchDescriptor: textWatch,
      keyframeInterval: 1,
    });
    assert.equal(live.load(romBytes).ok, true);
    live.sendText("step50");
    live.sendText("room2");
    live.sendText("step50");
    live.sendText("room3");
    live.sendText("step50");

    const liveRec = live.getReplayRecording();
    assert.equal(liveRec.totalFrames, 0);
    assert.equal(liveRec.watchResult.valid, true);
    assert.equal(liveRec.watchResult.levels.length, 3);
    assert.deepEqual(
      liveRec.watchResult.levels.map((l) => ({ levelId: l.levelId, scoreDelta: l.scoreDelta })),
      [
        { levelId: "1", scoreDelta: 0 },
        { levelId: "2", scoreDelta: 50 },
        { levelId: "3", scoreDelta: 50 },
      ],
    );

    // Headless replayVmRecording must match live watchResult bit-for-bit
    const rep = replayVmRecording({
      adapter: makeTextAdventureAdapter(),
      romBytes,
      recording: liveRec,
      watchDescriptor: textWatch,
      verifyCheckpoints: true,
    });
    assert.equal(rep.ok, true, `expected multi-sendText replay ok, got ${rep.code}: ${rep.reason}`);
    assert.deepEqual(rep.watchResult, liveRec.watchResult);

    // seekToFrame(0) on the live recorder must also match live watchResult bit-for-bit
    const seek0 = live.seekToFrame(0);
    assert.equal(seek0.ok, true);
    assert.deepEqual(live.getReplayRecording().watchResult, liveRec.watchResult);
  }

  // Case B: Cheat + drop sendText sequence before runFrame must fail closed identically in live, seekToFrame, and replayVmRecording
  {
    const live = createRecordedAdapter(makeTextAdventureAdapter(), {
      systemId: "zmachine",
      profileId: "zmachine",
      cartridgeId: "zmachine/iter9-cheat",
      cartridgeSha256: cartSha,
      watchDescriptor: textWatch,
      keyframeInterval: 1,
    });
    assert.equal(live.load(romBytes).ok, true);
    live.sendText("step50");
    live.runFrame(); // frame 1 (valid, score = 50)
    live.sendText("cheat200"); // score = 250 (+200 > 60)
    live.sendText("drop150"); // score = 100 (250 -> 100 monotonic + 150 > 60)
    live.runFrame(); // frame 2

    const liveRec = live.getReplayRecording();
    assert.equal(liveRec.watchResult.valid, false);
    assert.deepEqual(liveRec.watchResult.invariantViolations, [
      "deltaMax:score:200>60",
      "monotonic:score:250->100",
      "deltaMax:score:150>60",
    ]);

    // Headless replayVmRecording must fail closed with watch_invariant_violation and identical 3 violations
    const rep = replayVmRecording({
      adapter: makeTextAdventureAdapter(),
      romBytes,
      recording: liveRec,
      watchDescriptor: textWatch,
      verifyCheckpoints: true,
    });
    assert.equal(rep.ok, false);
    assert.equal(rep.code, "watch_invariant_violation");
    assert.deepEqual(rep.watchResult, liveRec.watchResult);

    // Seeking back to 0 then forward to 2 must reproduce exact 3 violations
    assert.equal(live.seekToFrame(0).ok, true);
    assert.equal(live.seekToFrame(2).ok, true);
    assert.deepEqual(live.getReplayRecording().watchResult, liveRec.watchResult);

    // Seeking back to frame 1 (before cheat) and branching cleanly must recover valid=true and pass replay
    assert.equal(live.seekToFrame(1).ok, true);
    live.sendText("step50");
    live.runFrame();
    const cleanRec = live.getReplayRecording();
    assert.equal(cleanRec.watchResult.valid, true);
    assert.deepEqual(cleanRec.watchResult.invariantViolations, []);
    const cleanRep = replayVmRecording({
      adapter: makeTextAdventureAdapter(),
      romBytes,
      recording: cleanRec,
      watchDescriptor: textWatch,
      verifyCheckpoints: true,
    });
    assert.equal(cleanRep.ok, true, `expected clean branched replay ok, got ${cleanRep.code}: ${cleanRep.reason}`);
    assert.deepEqual(cleanRep.watchResult, cleanRec.watchResult);
  }
});

test("F4 Iter10 hardening: trailing keyDown/keyUp/step watch parity across live, seekToFrame, and replayVmRecording; decodeRunFramesToVmReplay rejects non-boolean enableTelemetry and step count:null; wrapped.sendText truncation parity (oracle: bit-exact live/seek/replay parity & fail-closed codec)", () => {
  // 1A. Real wasm4/counter-save.wasm: monotonic strictly_increasing + trailing keyUp("z") at totalFrames
  const w4Rom = fs.readFileSync(path.join(FIXTURES_DIR, "wasm4/counter-save.wasm"));
  {
    const strictDesc = {
      schema: "id.vm-watch/v1",
      descriptorId: "test/iter10-w4-strict-trailing-keyup",
      systemId: "wasm4",
      fields: { counter: { domain: "storage", addr: 0, type: "u8" } },
      invariants: [{ kind: "monotonic", ref: "counter", direction: "strictly_increasing" }],
      boards: [{ boardId: "main", sort: "desc", value: { ref: "counter" } }],
    };
    const live = createRecordedAdapter(createWasm4Adapter(), {
      keyframeInterval: 1,
      watchDescriptor: strictDesc,
    });
    assert.equal(live.load(w4Rom).ok, true);
    live.keyDown("z");
    live.runFrame(); // frame 1: counter 0 -> 1 (valid)
    live.keyUp("z"); // trailing keyUp at frame === totalFrames === 1

    const rec = live.getReplayRecording();
    assert.equal(rec.totalFrames, 1);
    assert.equal(rec.watchResult.valid, true);
    assert.deepEqual(rec.watchResult.invariantViolations, []);

    const rep = replayVmRecording({
      adapter: createWasm4Adapter(),
      romBytes: w4Rom,
      recording: rec,
      watchDescriptor: strictDesc,
      verifyCheckpoints: true,
    });
    assert.equal(rep.ok, true, `expected strictly_increasing replay ok, got ${rep.code}: ${rep.reason}`);
    assert.deepEqual(rep.watchResult, rec.watchResult);

    assert.equal(live.seekToFrame(0).ok, true);
    assert.equal(live.seekToFrame(1).ok, true);
    assert.equal(live.getLiveWatchHud().valid, true);
    assert.equal(live.getLiveWatchHud().violationsCount, 0);
    assert.deepEqual(live.getReplayRecording().watchResult, rec.watchResult);
  }

  // 1B. Real wasm4/counter-save.wasm: prevRef delta board + trailing keyUp("z") at totalFrames
  {
    const deltaDesc = {
      schema: "id.vm-watch/v1",
      descriptorId: "test/iter10-w4-prevref-trailing-keyup",
      systemId: "wasm4",
      fields: { counter: { domain: "storage", addr: 0, type: "u8" } },
      boards: [
        {
          boardId: "delta",
          sort: "desc",
          value: { op: "sub", left: { ref: "counter", default: 0 }, right: { prevRef: "counter", default: 0 } },
        },
      ],
    };
    const live = createRecordedAdapter(createWasm4Adapter(), {
      keyframeInterval: 1,
      watchDescriptor: deltaDesc,
    });
    assert.equal(live.load(w4Rom).ok, true);
    live.keyDown("z");
    live.runFrame(); // counter 0 -> 1, delta = 1
    live.keyUp("z"); // trailing keyUp at frame 1 (would corrupt prevRef delta to 0 if phantom re-sample occurred)

    const rec = live.getReplayRecording();
    assert.equal(rec.watchResult.boards[0].value, 1);

    const rep = replayVmRecording({
      adapter: createWasm4Adapter(),
      romBytes: w4Rom,
      recording: rec,
      watchDescriptor: deltaDesc,
      verifyCheckpoints: true,
    });
    assert.equal(rep.ok, true, `expected prevRef replay ok, got ${rep.code}: ${rep.reason}`);
    assert.equal(rep.watchResult.boards[0].value, 1);
    assert.deepEqual(rep.watchResult, rec.watchResult);

    assert.equal(live.seekToFrame(0).ok, true);
    assert.equal(live.seekToFrame(1).ok, true);
    assert.equal(live.getLiveWatchHud().primaryBoard.value, 1);
    assert.deepEqual(live.getReplayRecording().watchResult, rec.watchResult);
  }

  // 1C. Real wasm4/counter-save.wasm: range violation non-duplication with trailing keyUp("z")
  {
    const rangeDesc = {
      schema: "id.vm-watch/v1",
      descriptorId: "test/iter10-w4-range-trailing-keyup",
      systemId: "wasm4",
      fields: { counter: { domain: "storage", addr: 0, type: "u8" } },
      invariants: [{ kind: "range", ref: "counter", min: 0, max: 1 }],
      boards: [{ boardId: "main", sort: "desc", value: { ref: "counter" } }],
    };
    const live = createRecordedAdapter(createWasm4Adapter(), {
      keyframeInterval: 1,
      watchDescriptor: rangeDesc,
    });
    assert.equal(live.load(w4Rom).ok, true);
    live.keyDown("z");
    live.runFrame(); // frame 1: counter = 1 (ok)
    live.keyUp("z");
    live.runFrame(); // frame 2: release edge
    live.keyDown("z");
    live.runFrame(); // frame 3: counter = 2 (1 violation)
    live.keyUp("z"); // trailing keyUp at frame 3 (must NOT duplicate violation!)

    const rec = live.getReplayRecording();
    assert.equal(rec.watchResult.valid, false);
    assert.deepEqual(rec.watchResult.invariantViolations, ["range:counter:2"]);

    const rep = replayVmRecording({
      adapter: createWasm4Adapter(),
      romBytes: w4Rom,
      recording: rec,
      watchDescriptor: rangeDesc,
      verifyCheckpoints: true,
    });
    assert.equal(rep.ok, false);
    assert.equal(rep.code, "watch_invariant_violation");
    assert.deepEqual(rep.watchResult, rec.watchResult);

    assert.equal(live.seekToFrame(0).ok, true);
    assert.equal(live.seekToFrame(3).ok, true);
    assert.equal(live.getLiveWatchHud().violationsCount, 1);
    assert.deepEqual(live.getReplayRecording().watchResult, rec.watchResult);
  }

  // 1D. Real chip8/beacon.ch8: trailing step() at totalFrames preserves live/seek/replay watch parity
  {
    const c8Rom = fs.readFileSync(path.join(FIXTURES_DIR, "chip8/beacon.ch8"));
    const c8Mod = loadMod("chip8/core/chip8_core.wasm");
    const pcDesc = {
      schema: "id.vm-watch/v1",
      descriptorId: "test/iter10-c8-trailing-step",
      systemId: "chip8",
      fields: { pc: { domain: "register", name: "pc", default: 0 } },
      boards: [{ boardId: "main", sort: "desc", value: { ref: "pc" } }],
    };
    const live = createRecordedAdapter(createChip8Adapter({ coreWasmModule: c8Mod }), {
      keyframeInterval: 1,
      watchDescriptor: pcDesc,
    });
    assert.equal(live.load(c8Rom).ok, true);
    live.resume();
    live.runFrame();
    live.step(); // trailing step() at frame === totalFrames === 1

    const rec = live.getReplayRecording();
    const livePc = rec.watchResult.fields.pc;
    assert.ok(typeof livePc === "number" && livePc > 0);

    const rep = replayVmRecording({
      adapter: createChip8Adapter({ coreWasmModule: c8Mod }),
      romBytes: c8Rom,
      recording: rec,
      watchDescriptor: pcDesc,
      verifyCheckpoints: true,
    });
    assert.equal(rep.ok, true, `expected chip8 trailing step replay ok, got ${rep.code}: ${rep.reason}`);
    assert.equal(rep.watchResult.fields.pc, livePc);
    assert.deepEqual(rep.watchResult, rec.watchResult);

    assert.equal(live.seekToFrame(0).ok, true);
    assert.equal(live.seekToFrame(1).ok, true);
    assert.equal(live.getLiveWatchHud().fields.pc, livePc);
    assert.deepEqual(live.getReplayRecording().watchResult, rec.watchResult);
  }

  // 2. decodeRunFramesToVmReplay rejects non-boolean enableTelemetry and step payload count: null
  {
    const canonJson = (v) => {
      if (v === null) return "null";
      if (typeof v === "boolean") return v ? "true" : "false";
      if (typeof v === "number") return JSON.stringify(Object.is(v, -0) ? 0 : v);
      if (typeof v === "string") return JSON.stringify(v);
      if (Array.isArray(v)) return `[${v.map((x) => canonJson(x === undefined ? null : x)).join(",")}]`;
      const keys = Object.keys(v)
        .filter((k) => v[k] !== undefined)
        .sort();
      return `{${keys.map((k) => `${JSON.stringify(k)}:${canonJson(v[k])}`).join(",")}}`;
    };

    const validRec = validateVmReplayRecording({
      schema: VM_REPLAY_SCHEMA,
      systemId: "chip8",
      profileId: "chip8",
      cartridgeId: "chip8/test",
      cartridgeSha256: "a".repeat(64),
      seed: 0,
      enableTelemetry: false,
      totalFrames: 1,
      events: [{ frame: 0, kind: "step", count: 2 }],
      checkpoints: [],
    });
    assert.equal(validRec.ok, true);
    const { header, frames } = encodeVmReplayToRunFrames(validRec.value, {
      appId: "chip8-test",
      modeRoot: "system",
    });

    // 2A. Non-boolean enableTelemetry ("false", 1, null) must fail closed with invalid_enable_telemetry
    for (const badTel of ["false", 1, null, "true", {}]) {
      const badSettings = { ...header.settings, enableTelemetry: badTel, recordingSha256: null };
      const badHeader = { ...header, settings: badSettings, settingsHash: sha256Hex(canonJson(badSettings)) };
      const badFrames = frames.map((f, idx) =>
        idx === frames.length - 1 ? { ...f, payload: { ...f.payload, recordingSha256: null } } : f,
      );
      assert.throws(
        () => decodeRunFramesToVmReplay(badHeader, badFrames),
        (err) => err?.code === "invalid_enable_telemetry",
        `expected invalid_enable_telemetry for enableTelemetry=${JSON.stringify(badTel)}`,
      );
    }

    // 2B. step frame payload.count = null (and 0, -1, "2") must fail closed with invalid_event_payload
    const stepIdx = frames.findIndex((f) => f.kind === "input" && f.payload?.vmKind === "step");
    assert.ok(stepIdx >= 0);
    for (const badCount of [null, 0, -1, "2", 1.5]) {
      const badSettings = { ...header.settings, recordingSha256: null };
      const badHeader = { ...header, settings: badSettings, settingsHash: sha256Hex(canonJson(badSettings)) };
      const badFrames = frames.map((f, idx) => {
        if (idx === stepIdx) return { ...f, payload: { ...f.payload, count: badCount } };
        if (idx === frames.length - 1) return { ...f, payload: { ...f.payload, recordingSha256: null } };
        return f;
      });
      assert.throws(
        () => decodeRunFramesToVmReplay(badHeader, badFrames),
        (err) => err?.code === "invalid_event_payload",
        `expected invalid_event_payload for step count=${JSON.stringify(badCount)}`,
      );
    }

    // Valid step frame round-trip still works cleanly
    const decodedOk = decodeRunFramesToVmReplay(header, frames);
    assert.deepEqual(decodedOk.events, [{ frame: 0, kind: "step", count: 2 }]);
  }

  // 3. wrapped.sendText("a".repeat(300)) truncates BEFORE adapter.sendText so live & replay match bit-for-bit
  {
    const makeLenSensitiveTextAdapter = () => {
      let received = [];
      let totalChars = 0;
      return {
        systemId: "zmachine",
        profileId: "zmachine",
        describe() {
          return { systemId: "zmachine", profileId: "zmachine", capabilities: { stepMode: "turn", snapshot: true } };
        },
        load() {
          received = [];
          totalChars = 0;
          return { ok: true };
        },
        reset() {
          received = [];
          totalChars = 0;
          return { ok: true };
        },
        sendText(text) {
          received.push(text);
          totalChars += typeof text === "string" ? text.length : 0;
          return { ok: true };
        },
        runFrame() {
          return { ok: true };
        },
        getFrame() {
          const pixels = new Uint8ClampedArray(16);
          pixels[0] = totalChars & 0xff;
          pixels[1] = (totalChars >> 8) & 0xff;
          pixels[3] = 255;
          return { width: 2, height: 2, pixels, dirty: true };
        },
        readVariable(name) {
          return name === "totalChars" ? totalChars : undefined;
        },
        snapshot() {
          return { ok: true, envelope: { schema: "id.vm-save/v1", payload: { received: received.slice(), totalChars } } };
        },
        restore(env) {
          received = env.payload.received.slice();
          totalChars = env.payload.totalChars;
          return { ok: true };
        },
        getDiagnostics() {
          return { paused: false, frameDirty: true };
        },
      };
    };

    const romBytes = new Uint8Array([0x03, 0x10, 0x20, 0x30]);
    const lenDesc = {
      schema: "id.vm-watch/v1",
      descriptorId: "test/iter10-sendtext-truncate",
      systemId: "zmachine",
      fields: { totalChars: { domain: "variable", name: "totalChars", default: 0 } },
      boards: [{ boardId: "main", sort: "desc", value: { ref: "totalChars" } }],
    };
    const live = createRecordedAdapter(makeLenSensitiveTextAdapter(), {
      systemId: "zmachine",
      profileId: "zmachine",
      cartridgeId: "zmachine/iter10-truncate",
      cartridgeSha256: sha256Hex(romBytes),
      watchDescriptor: lenDesc,
      keyframeInterval: 1,
    });
    assert.equal(live.load(romBytes).ok, true);
    const overlong = "a".repeat(300);
    assert.equal(live.sendText(overlong).ok, true);
    live.runFrame();

    const rec = live.getReplayRecording();
    assert.equal(rec.events.length, 1);
    assert.equal(rec.events[0].text.length, VM_REPLAY_MAX_TEXT_LEN);
    assert.equal(rec.watchResult.fields.totalChars, VM_REPLAY_MAX_TEXT_LEN);

    const rep = replayVmRecording({
      adapter: makeLenSensitiveTextAdapter(),
      romBytes,
      recording: rec,
      watchDescriptor: lenDesc,
      verifyCheckpoints: true,
    });
    assert.equal(rep.ok, true, `expected truncated sendText replay ok, got ${rep.code}: ${rep.reason}`);
    assert.equal(rep.finalStateSha256, rec.finalStateSha256);
    assert.deepEqual(rep.watchResult, rec.watchResult);

    assert.equal(live.seekToFrame(0).ok, true);
    assert.equal(live.seekToFrame(1).ok, true);
    assert.equal(live.getLiveWatchHud().fields.totalChars, VM_REPLAY_MAX_TEXT_LEN);
  }
});

test("F4 Iter12 hardening: maxFrames & maxEvents freeze cleanly into immutable stoppedSnapshot without post-cap drift, and encodeVmReplayToRunFrames rejects startedAt safe-integer overflow (oracle: bit-exact replayVmRecording parity, immutable recordingSha256 across seekToFrame, and fail-closed codec)", () => {
  const w4Rom = fs.readFileSync(path.join(FIXTURES_DIR, "wasm4/counter-save.wasm"));

  // 1. maxFrames: 2 with real wasm4/counter-save.wasm continuing gameplay past cap
  {
    const recA = createRecordedAdapter(createWasm4Adapter(), {
      maxFrames: 2,
      keyframeInterval: 1,
    });
    assert.equal(recA.load(w4Rom).ok, true);
    recA.keyDown("z");
    recA.runFrame(); // frame 1 (score=1)
    recA.keyUp("z");
    recA.runFrame(); // frame 2 (score=1) -- reaches maxFrames=2

    const atCap = recA.getReplayRecording();
    assert.equal(atCap.totalFrames, 2);
    assert.equal(atCap.truncated, false);
    assert.equal(atCap.watchResult.boards[0].value, 1);

    // Player keeps playing 2 more frames past cap
    recA.keyDown("z");
    recA.runFrame(); // frame 3 (live score=2)
    recA.keyUp("z");
    recA.runFrame(); // frame 4 (live score=2)

    const postCap = recA.getReplayRecording();
    assert.equal(postCap.totalFrames, 2);
    assert.equal(postCap.truncated, true);
    assert.equal(postCap.events.length, 2);
    assert.equal(postCap.events.filter((e) => e.frame >= 2).length, 0);
    assert.equal(postCap.watchResult.boards[0].value, 1);
    assert.equal(postCap.recordingSha256, atCap.recordingSha256);

    const exportedJson = recA.exportReplayJson();
    const rep = replayVmRecording({
      adapter: createWasm4Adapter(),
      romBytes: w4Rom,
      recording: JSON.parse(exportedJson),
      verifyCheckpoints: true,
    });
    assert.equal(rep.ok, true, `post-maxFrames replay failed: ${rep.code}: ${rep.reason}`);
    assert.equal(rep.totalFrames, 2);
    assert.equal(rep.finalStateSha256, postCap.finalStateSha256);
    assert.equal(rep.finalFbSha256, postCap.finalFbSha256);
    assert.deepEqual(rep.watchResult, postCap.watchResult);

    // seekToFrame(2) must never mutate recordingSha256 or exported JSON
    const shaBefore = postCap.recordingSha256;
    assert.equal(recA.seekToFrame(2).ok, true);
    assert.equal(recA.getReplayRecording().recordingSha256, shaBefore);
    assert.equal(recA.getReplayRecording().truncated, true);
    assert.equal(recA.exportReplayJson(), exportedJson);
  }

  // 2. maxEvents: 2 with real wasm4/counter-save.wasm exceeding event cap
  {
    const recB = createRecordedAdapter(createWasm4Adapter(), {
      maxEvents: 2,
      keyframeInterval: 1,
    });
    assert.equal(recB.load(w4Rom).ok, true);
    recB.keyDown("z"); // event 1 (frame 0)
    recB.runFrame();   // frame 1 (score=1)
    recB.keyUp("z");   // event 2 (frame 1)
    recB.runFrame();   // frame 2 (score=1) -- now at eventCap=2

    const atEventCap = recB.getReplayRecording();
    assert.equal(atEventCap.truncated, false);
    assert.equal(atEventCap.events.length, 2);
    assert.equal(atEventCap.totalFrames, 2);

    // Next new input exceeds maxEvents=2: freezes cleanly at pre-drop state while live VM keeps running
    recB.keyDown("z");
    recB.runFrame();
    recB.keyUp("z");
    recB.runFrame();

    const postEventCap = recB.getReplayRecording();
    assert.equal(postEventCap.truncated, true);
    assert.equal(postEventCap.events.length, 2);
    assert.equal(postEventCap.totalFrames, 2);
    assert.equal(postEventCap.watchResult.boards[0].value, 1);
    assert.equal(postEventCap.recordingSha256, atEventCap.recordingSha256);

    const exportedJson = recB.exportReplayJson();
    const rep = replayVmRecording({
      adapter: createWasm4Adapter(),
      romBytes: w4Rom,
      recording: JSON.parse(exportedJson),
      verifyCheckpoints: true,
    });
    assert.equal(rep.ok, true, `post-maxEvents replay failed: ${rep.code}: ${rep.reason}`);
    assert.equal(rep.totalFrames, 2);
    assert.equal(rep.finalStateSha256, postEventCap.finalStateSha256);
    assert.equal(rep.finalFbSha256, postEventCap.finalFbSha256);
    assert.deepEqual(rep.watchResult, postEventCap.watchResult);

    assert.equal(recB.seekToFrame(2).ok, true);
    assert.equal(recB.getReplayRecording().recordingSha256, postEventCap.recordingSha256);
    assert.equal(recB.getReplayRecording().truncated, true);
  }

  // 3. encodeVmReplayToRunFrames rejects startedAt + totalFrames * frameDurationMs overflow
  {
    const baseRec = validateVmReplayRecording({
      schema: VM_REPLAY_SCHEMA,
      systemId: "nes",
      profileId: "nes-v1",
      cartridgeId: "nes/test",
      cartridgeSha256: "a".repeat(64),
      totalFrames: 2,
      events: [],
      checkpoints: [],
    }).value;

    assert.throws(
      () =>
        encodeVmReplayToRunFrames(baseRec, {
          appId: "nes/test",
          startedAt: Number.MAX_SAFE_INTEGER - 5,
          frameDurationMs: 16,
        }),
      (err) => err && err.code === "invalid_started_at",
    );

    // Exact MAX_SAFE_INTEGER boundary must still succeed and decode cleanly
    const boundary = encodeVmReplayToRunFrames(baseRec, {
      appId: "nes/test",
      startedAt: Number.MAX_SAFE_INTEGER - 32,
      frameDurationMs: 16,
    });
    const decoded = decodeRunFramesToVmReplay(boundary.header, boundary.frames);
    assert.equal(decoded.totalFrames, 2);
    assert.equal(decoded.recordingSha256, baseRec.recordingSha256);
  }
});

test("M6 Phase 1: ZZT one-shot input patterns and Uxn repeated ASCII key presses replay bit-exact (oracle: bit-exact replayVmRecording checkpoint & final state parity)", () => {
  const zztMod = loadMod("zzt/core/zzt_core.wasm");
  const zztRom = fs.readFileSync(path.join(FIXTURES_DIR, "zzt/beacon_hall.zzt"));
  const uxnMod = loadMod("uxn/core/uxn_core.wasm");
  const uxnRom = fs.readFileSync(path.join(FIXTURES_DIR, "uxn/beacon.rom"));

  // 1. ZZT tap-release-tap same direction: keyDown -> runFrame -> keyUp (returns false) -> keyDown -> runFrame
  {
    const rec = createRecordedAdapter(createZztAdapter({ coreWasmModule: zztMod }), { keyframeInterval: 1 });
    assert.equal(rec.load(zztRom).ok, true);
    rec.keyDown("ArrowRight");
    rec.runFrame();
    const stateAfterOneMove = rec.snapshot().envelope.payload.stateSha256;
    assert.equal(rec.keyUp("ArrowRight"), false);
    rec.keyDown("ArrowRight");
    rec.runFrame();
    const stateAfterTwoMoves = rec.snapshot().envelope.payload.stateSha256;
    assert.notEqual(stateAfterTwoMoves, stateAfterOneMove, "ZZT player must advance on second move");

    const recording = rec.getReplayRecording();
    assert.deepEqual(
      recording.events,
      [
        { frame: 0, kind: "keyDown", key: "ArrowRight" },
        { frame: 1, kind: "keyDown", key: "ArrowRight" },
      ],
      "ZZT tap-release-tap must record both keyDown events without no-op keyUp",
    );
    const rep = replayVmRecording({
      adapter: createZztAdapter({ coreWasmModule: zztMod }),
      romBytes: zztRom,
      recording,
      verifyCheckpoints: true,
    });
    assert.equal(rep.ok, true, `ZZT tap-release-tap replay failed: ${rep.code}: ${rep.reason}`);
  }

  // 2. ZZT consecutive same-direction keyDown across frames without keyUp
  {
    const rec = createRecordedAdapter(createZztAdapter({ coreWasmModule: zztMod }), { keyframeInterval: 1 });
    assert.equal(rec.load(zztRom).ok, true);
    rec.keyDown("ArrowRight");
    rec.runFrame();
    rec.keyDown("ArrowRight");
    rec.runFrame();

    const recording = rec.getReplayRecording();
    assert.deepEqual(recording.events, [
      { frame: 0, kind: "keyDown", key: "ArrowRight" },
      { frame: 1, kind: "keyDown", key: "ArrowRight" },
    ]);
    const rep = replayVmRecording({
      adapter: createZztAdapter({ coreWasmModule: zztMod }),
      romBytes: zztRom,
      recording,
      verifyCheckpoints: true,
    });
    assert.equal(rep.ok, true, `ZZT consecutive keyDown replay failed: ${rep.code}: ${rep.reason}`);
  }

  // 3. ZZT consecutive identical setInput({ dir: "right" }) across frames
  {
    const rec = createRecordedAdapter(createZztAdapter({ coreWasmModule: zztMod }), { keyframeInterval: 1 });
    assert.equal(rec.load(zztRom).ok, true);
    rec.setInput({ dir: "right" });
    rec.runFrame();
    rec.setInput({ dir: "right" });
    rec.runFrame();

    const recording = rec.getReplayRecording();
    assert.deepEqual(recording.events, [
      { frame: 0, kind: "setInput", input: { dir: "right" } },
      { frame: 1, kind: "setInput", input: { dir: "right" } },
    ]);
    const rep = replayVmRecording({
      adapter: createZztAdapter({ coreWasmModule: zztMod }),
      romBytes: zztRom,
      recording,
      verifyCheckpoints: true,
    });
    assert.equal(rep.ok, true, `ZZT consecutive setInput replay failed: ${rep.code}: ${rep.reason}`);
  }

  // 4. ZZT same-frame direction override: ArrowRight -> ArrowLeft -> ArrowRight -> runFrame
  {
    const rec = createRecordedAdapter(createZztAdapter({ coreWasmModule: zztMod }), { keyframeInterval: 1 });
    assert.equal(rec.load(zztRom).ok, true);
    rec.keyDown("ArrowRight");
    rec.keyDown("ArrowLeft");
    rec.keyDown("ArrowRight");
    rec.runFrame();

    const recording = rec.getReplayRecording();
    assert.deepEqual(recording.events, [
      { frame: 0, kind: "keyDown", key: "ArrowRight" },
      { frame: 0, kind: "keyDown", key: "ArrowLeft" },
      { frame: 0, kind: "keyDown", key: "ArrowRight" },
    ]);
    const rep = replayVmRecording({
      adapter: createZztAdapter({ coreWasmModule: zztMod }),
      romBytes: zztRom,
      recording,
      verifyCheckpoints: true,
    });
    assert.equal(rep.ok, true, `ZZT same-frame direction override replay failed: ${rep.code}: ${rep.reason}`);
  }

  // 5. Uxn repeated ASCII "a" key presses (keyUp("a") returns false, must clear heldKeys without no-op keyUp)
  {
    const rec = createRecordedAdapter(createUxnAdapter({ coreWasmModule: uxnMod }), { keyframeInterval: 1 });
    assert.equal(rec.load(uxnRom).ok, true);
    assert.equal(rec.keyDown("a"), true);
    rec.runFrame();
    assert.equal(rec.keyUp("a"), false);
    assert.equal(rec.keyDown("a"), true);
    rec.runFrame();

    const recording = rec.getReplayRecording();
    assert.deepEqual(
      recording.events,
      [
        { frame: 0, kind: "keyDown", key: "a" },
        { frame: 1, kind: "keyDown", key: "a" },
      ],
      "Uxn repeated ASCII 'a' must record both keyDown events",
    );
    const rep = replayVmRecording({
      adapter: createUxnAdapter({ coreWasmModule: uxnMod }),
      romBytes: uxnRom,
      recording,
      verifyCheckpoints: true,
    });
    assert.equal(rep.ok, true, `Uxn repeated ASCII 'a' replay failed: ${rep.code}: ${rep.reason}`);
  }
});

test("M6 Phase 1 Iter 2 (Defects A-E): sendText/step resume ordering, scrubbed runFrame eventCap freeze, Uxn edge-triggered keyDown/scrub-branch, non-CHIP-8 runFrame({force}), and no-op/rejected inputs at eventCap (oracle: bit-exact replayVmRecording & id.run/v1 codec parity)", () => {
  const zmMod = loadMod("zmachine/core/zmachine_core.wasm");
  const zmRom = fs.readFileSync(path.join(FIXTURES_DIR, "zmachine/beacon.z3"));
  const glulxMod = loadMod("glulx/core/glulx_core.wasm");
  const glulxRom = fs.readFileSync(path.join(FIXTURES_DIR, "glulx/beacon.gblorb"));
  const dosMod = loadMod("dos/core/dos_core.wasm");
  const dosRom = fs.readFileSync(path.join(FIXTURES_DIR, "dos/homebrew.com"));
  const chip8Mod = loadMod("chip8/core/chip8_core.wasm");
  const chip8Rom = fs.readFileSync(path.join(FIXTURES_DIR, "chip8/beacon.ch8"));
  const nesMod = loadMod("nes/core/nes_core.wasm");
  const nesRom = fs.readFileSync(path.join(FIXTURES_DIR, "nes/homebrew.nes"));
  const uxnMod = loadMod("uxn/core/uxn_core.wasm");
  const uxnRom = fs.readFileSync(path.join(FIXTURES_DIR, "uxn/beacon.rom"));

  // Defect A1: Z-Machine & Glulx pause -> runFrame -> resume -> sendText("look") (with & without trailing runFrame) + codec round-trip
  for (const spec of [
    {
      name: "zmachine",
      appId: "zmachine/beacon",
      rom: zmRom,
      make: () => createZmachineAdapter({ coreWasmModule: zmMod }),
    },
    {
      name: "glulx",
      appId: "glulx/beacon",
      rom: glulxRom,
      make: () => createGlulxAdapter({ coreWasmModule: glulxMod }),
    },
  ]) {
    for (const trailingRunFrame of [true, false]) {
      const rec = createRecordedAdapter(spec.make(), { keyframeInterval: 1 });
      assert.equal(rec.load(spec.rom).ok, true, `${spec.name} load failed`);
      rec.runFrame(); // frame 1 (unpaused)
      rec.pause();
      rec.runFrame(); // frame 2 (paused -> emits pause at frame 1)
      rec.resume();
      const stRes = rec.sendText("look");
      assert.equal(stRes.ok, true, `${spec.name} sendText('look') failed: ${stRes.reason}`);
      if (trailingRunFrame) rec.runFrame(); // frame 3

      const recording = rec.getReplayRecording();
      assert.deepEqual(
        recording.events,
        [
          { frame: 1, kind: "pause" },
          { frame: 2, kind: "resume" },
          { frame: 2, kind: "sendText", text: "look" },
        ],
        `${spec.name} (trailing=${trailingRunFrame}) must emit resume BEFORE sendText`,
      );

      const rep = replayVmRecording({
        adapter: spec.make(),
        romBytes: spec.rom,
        recording,
        verifyCheckpoints: true,
      });
      assert.equal(
        rep.ok,
        true,
        `${spec.name} (trailing=${trailingRunFrame}) replay failed: ${rep.code}: ${rep.reason}`,
      );
      assert.equal(rep.finalStateSha256, recording.finalStateSha256);
      assert.equal(rep.finalFbSha256, recording.finalFbSha256);

      // id.run/v1 codec round-trip
      const encoded = encodeVmReplayToRunFrames(recording, { appId: spec.appId, modeRoot: "system" });
      const decoded = decodeRunFramesToVmReplay(encoded.header, encoded.frames);
      assert.equal(decoded.recordingSha256, recording.recordingSha256);
      const repDecoded = replayVmRecording({
        adapter: spec.make(),
        romBytes: spec.rom,
        recording: decoded,
        verifyCheckpoints: true,
      });
      assert.equal(
        repDecoded.ok,
        true,
        `${spec.name} (trailing=${trailingRunFrame}) decoded replay failed: ${repDecoded.code}: ${repDecoded.reason}`,
      );
    }

    // Also test sendText hitting 2-slot eventCap (resume + sendText) cleanly after a paused frame
    {
      const rec = createRecordedAdapter(spec.make(), { keyframeInterval: 1, maxEvents: 2 });
      assert.equal(rec.load(spec.rom).ok, true);
      rec.runFrame(); // f1
      rec.pause();
      rec.runFrame(); // f2 (event 1: pause)
      rec.resume();
      // Needs 2 slots (resume + sendText), total 3 > maxEvents(2) -> must freeze at pre-sendText frame-2 state
      assert.equal(rec.sendText("look").ok, true);
      const frozen = rec.getReplayRecording();
      assert.equal(frozen.truncated, true);
      assert.equal(frozen.totalFrames, 2);
      assert.deepEqual(frozen.events, [{ frame: 1, kind: "pause" }]);
      const rep = replayVmRecording({
        adapter: spec.make(),
        romBytes: spec.rom,
        recording: frozen,
        verifyCheckpoints: true,
      });
      assert.equal(rep.ok, true, `${spec.name} 2-slot cap freeze replay failed: ${rep.code}: ${rep.reason}`);
    }
  }

  // Defect A2: Pause-gated instructionStep adapter (DOS) step() after paused frame + resume
  for (const trailingRunFrame of [true, false]) {
    const rec = createRecordedAdapter(createDosAdapter({ coreWasmModule: dosMod }), { keyframeInterval: 1 });
    assert.equal(rec.load(dosRom).ok, true);
    rec.runFrame(); // f1
    rec.pause();
    rec.runFrame(); // f2 (paused -> emits pause at frame 1)
    // step() while still paused returns { ok: true, ran: false } and must NOT emit an event
    const pausedStep = rec.step();
    assert.equal(pausedStep.ok, true);
    assert.equal(pausedStep.ran, false);
    rec.resume();
    const liveStep = rec.step();
    assert.equal(liveStep.ok, true);
    assert.equal(liveStep.ran, true);
    if (trailingRunFrame) rec.runFrame(); // f3

    const recording = rec.getReplayRecording();
    assert.deepEqual(
      recording.events,
      [
        { frame: 1, kind: "pause" },
        { frame: 2, kind: "resume" },
        { frame: 2, kind: "step" },
      ],
      `DOS (trailing=${trailingRunFrame}) must emit resume BEFORE step and ignore paused no-op step`,
    );
    const rep = replayVmRecording({
      adapter: createDosAdapter({ coreWasmModule: dosMod }),
      romBytes: dosRom,
      recording,
      verifyCheckpoints: true,
    });
    assert.equal(
      rep.ok,
      true,
      `DOS step after paused frame (trailing=${trailingRunFrame}) replay failed: ${rep.code}: ${rep.reason}`,
    );
  }

  // Defect B: Scrubbed runFrame() hitting eventCap (maxEvents: 1) on paused -> resumed transition (CHIP-8 & NES)
  {
    // CHIP-8: keyDown("1") at frame 0, 2 paused frames, seekToFrame(1), resume(), runFrame()
    const rec = createRecordedAdapter(createChip8Adapter({ coreWasmModule: chip8Mod }), {
      maxEvents: 1,
      keyframeInterval: 1,
    });
    assert.equal(rec.load(chip8Rom).ok, true);
    assert.equal(rec.keyDown("1").ok, true); // event 1 at frame 0
    rec.runFrame(); // f1 (paused)
    rec.runFrame(); // f2 (paused)
    assert.equal(rec.seekToFrame(1).ok, true);
    rec.resume();
    rec.runFrame(); // would emit resume at frame 1 -> exceeds maxEvents: 1 -> must freeze at frame 1 pre-frame state

    const frozen = rec.getReplayRecording();
    assert.equal(frozen.totalFrames, 1);
    assert.equal(frozen.truncated, true);
    assert.equal(frozen.startPaused, true);
    assert.deepEqual(frozen.events, [{ frame: 0, kind: "keyDown", key: "1" }]);

    const rep = replayVmRecording({
      adapter: createChip8Adapter({ coreWasmModule: chip8Mod }),
      romBytes: chip8Rom,
      recording: frozen,
      verifyCheckpoints: true,
    });
    assert.equal(rep.ok, true, `CHIP-8 scrubbed runFrame eventCap replay failed: ${rep.code}: ${rep.reason}`);
    assert.equal(rep.finalStateSha256, frozen.finalStateSha256);
    assert.equal(rep.finalFbSha256, frozen.finalFbSha256);
  }

  {
    // NES: runFrame (f1), pause, runFrame (f2, emits pause), runFrame (f3), seekToFrame(2), resume, runFrame
    const rec = createRecordedAdapter(createNesAdapter({ coreWasmModule: nesMod }), {
      maxEvents: 1,
      maxFrames: 10,
      keyframeInterval: 1,
    });
    assert.equal(rec.load(nesRom).ok, true);
    rec.runFrame(); // f1
    rec.pause();
    rec.runFrame(); // f2 (event 1: pause at frame 1)
    rec.runFrame(); // f3 (paused)
    assert.equal(rec.seekToFrame(2).ok, true);
    rec.resume();
    rec.runFrame(); // would emit resume at frame 2 -> exceeds maxEvents: 1 -> must freeze at frame 2 pre-frame state

    const frozen = rec.getReplayRecording();
    assert.equal(frozen.totalFrames, 2);
    assert.equal(frozen.truncated, true);
    assert.deepEqual(frozen.events, [{ frame: 1, kind: "pause" }]);

    const rep = replayVmRecording({
      adapter: createNesAdapter({ coreWasmModule: nesMod }),
      romBytes: nesRom,
      recording: frozen,
      verifyCheckpoints: true,
    });
    assert.equal(rep.ok, true, `NES scrubbed runFrame eventCap replay failed: ${rep.code}: ${rep.reason}`);
    assert.equal(rep.finalStateSha256, frozen.finalStateSha256);
    assert.equal(rep.finalFbSha256, frozen.finalFbSha256);
  }

  // Defect C: Uxn scrub-and-branch ASCII, mixed ArrowRight+ASCII scrub-and-branch, and repeated keyDown without keyUp
  {
    // C1: beacon.rom scrub-and-branch keyDown("a") -> runFrame -> keyUp("a") -> runFrame x2 -> seekToFrame(2) -> keyDown("a") -> runFrame
    const rec = createRecordedAdapter(createUxnAdapter({ coreWasmModule: uxnMod }), { keyframeInterval: 1 });
    assert.equal(rec.load(uxnRom).ok, true);
    assert.equal(rec.keyDown("a"), true);
    rec.runFrame(); // f1
    assert.equal(rec.keyUp("a"), false);
    rec.runFrame(); // f2
    rec.runFrame(); // f3
    assert.equal(rec.seekToFrame(2).ok, true);
    assert.equal(rec.keyDown("a"), true);
    rec.runFrame(); // f3 (branched)

    const recording = rec.getReplayRecording();
    assert.deepEqual(recording.events, [
      { frame: 0, kind: "keyDown", key: "a" },
      { frame: 2, kind: "keyDown", key: "a" },
    ]);
    const rep = replayVmRecording({
      adapter: createUxnAdapter({ coreWasmModule: uxnMod }),
      romBytes: uxnRom,
      recording,
      verifyCheckpoints: true,
    });
    assert.equal(rep.ok, true, `Uxn scrub-and-branch 'a' replay failed: ${rep.code}: ${rep.reason}`);
  }

  {
    // C2: Mixed ArrowRight + ASCII "a"/"b" scrub-and-branch on beacon.rom
    const rec = createRecordedAdapter(createUxnAdapter({ coreWasmModule: uxnMod }), { keyframeInterval: 1 });
    assert.equal(rec.load(uxnRom).ok, true);
    assert.equal(rec.keyDown("ArrowRight"), true);
    assert.equal(rec.keyDown("a"), true);
    rec.runFrame(); // f1
    assert.equal(rec.keyUp("ArrowRight"), true);
    assert.equal(rec.keyDown("b"), true);
    rec.runFrame(); // f2
    rec.runFrame(); // f3
    assert.equal(rec.seekToFrame(2).ok, true);
    assert.equal(rec.keyDown("b"), true);
    rec.runFrame(); // f3 (branched)

    const recording = rec.getReplayRecording();
    assert.deepEqual(recording.events, [
      { frame: 0, kind: "keyDown", key: "ArrowRight" },
      { frame: 0, kind: "keyDown", key: "a" },
      { frame: 1, kind: "keyUp", key: "ArrowRight" },
      { frame: 1, kind: "keyDown", key: "b" },
      { frame: 2, kind: "keyDown", key: "b" },
    ]);
    const rep = replayVmRecording({
      adapter: createUxnAdapter({ coreWasmModule: uxnMod }),
      romBytes: uxnRom,
      recording,
      verifyCheckpoints: true,
    });
    assert.equal(rep.ok, true, `Uxn mixed ArrowRight+ASCII scrub-and-branch failed: ${rep.code}: ${rep.reason}`);
  }

  {
    // C3: Repeated keyDown("a") and dual button+ASCII keyDown("z") WITHOUT keyUp
    const rec = createRecordedAdapter(createUxnAdapter({ coreWasmModule: uxnMod }), { keyframeInterval: 1 });
    assert.equal(rec.load(uxnRom).ok, true);
    assert.equal(rec.keyDown("a"), true);
    rec.runFrame(); // f1
    assert.equal(rec.keyDown("a"), true);
    rec.runFrame(); // f2
    assert.equal(rec.keyDown("z"), true);
    rec.runFrame(); // f3
    assert.equal(rec.keyDown("z"), true);
    rec.runFrame(); // f4

    const recording = rec.getReplayRecording();
    assert.deepEqual(recording.events, [
      { frame: 0, kind: "keyDown", key: "a" },
      { frame: 1, kind: "keyDown", key: "a" },
      { frame: 2, kind: "keyDown", key: "z" },
      { frame: 3, kind: "keyDown", key: "z" },
    ]);
    const rep = replayVmRecording({
      adapter: createUxnAdapter({ coreWasmModule: uxnMod }),
      romBytes: uxnRom,
      recording,
      verifyCheckpoints: true,
    });
    assert.equal(rep.ok, true, `Uxn repeated 'a' & 'z' without keyUp replay failed: ${rep.code}: ${rep.reason}`);
  }

  // Defect D: Non-CHIP-8 runFrame({ force: true }) emits NO bogus resume/pause; CHIP-8 force still works
  {
    const rec = createRecordedAdapter(createNesAdapter({ coreWasmModule: nesMod }), { keyframeInterval: 1 });
    assert.equal(rec.load(nesRom).ok, true);
    rec.pause();
    rec.runFrame(); // f1 (paused)
    const forcedRes = rec.runFrame({ force: true }); // f2 (NES ignores force, stays paused)
    assert.equal(rec.getDiagnostics().paused, true);
    assert.equal(forcedRes.ran, false);
    rec.runFrame(); // f3 (paused)

    const recording = rec.getReplayRecording();
    assert.equal(recording.startPaused, true);
    assert.equal(recording.totalFrames, 3);
    assert.deepEqual(recording.events, [], "paused NES runFrame({ force: true }) must emit zero resume/pause events");
    const rep = replayVmRecording({
      adapter: createNesAdapter({ coreWasmModule: nesMod }),
      romBytes: nesRom,
      recording,
      verifyCheckpoints: true,
    });
    assert.equal(rep.ok, true, `NES paused runFrame({ force: true }) replay failed: ${rep.code}: ${rep.reason}`);
  }

  {
    const rec = createRecordedAdapter(createChip8Adapter({ coreWasmModule: chip8Mod }), { keyframeInterval: 1 });
    assert.equal(rec.load(chip8Rom).ok, true);
    rec.runFrame(); // f1 (paused)
    const forcedRes = rec.runFrame({ force: true }); // f2 (CHIP-8 honors force -> runs unpaused)
    assert.equal(forcedRes.skipped, false);
    rec.runFrame(); // f3 (paused again)

    const recording = rec.getReplayRecording();
    assert.equal(recording.startPaused, true);
    assert.equal(recording.totalFrames, 3);
    assert.deepEqual(recording.events, [
      { frame: 1, kind: "resume" },
      { frame: 2, kind: "pause" },
    ]);
    const rep = replayVmRecording({
      adapter: createChip8Adapter({ coreWasmModule: chip8Mod }),
      romBytes: chip8Rom,
      recording,
      verifyCheckpoints: true,
    });
    assert.equal(rep.ok, true, `CHIP-8 runFrame({ force: true }) replay failed: ${rep.code}: ${rep.reason}`);
  }

  // Defect E: No-op / rejected inputs at eventCap: 1 (scrubbed & unscrubbed) must NOT truncate or freeze
  {
    // E1: NES keyUp("UnmappedKeyXYZ") unscrubbed & scrubbed at maxEvents: 1
    const recUnscrubbed = createRecordedAdapter(createNesAdapter({ coreWasmModule: nesMod }), {
      maxEvents: 1,
      keyframeInterval: 1,
    });
    assert.equal(recUnscrubbed.load(nesRom).ok, true);
    assert.equal(recUnscrubbed.keyDown("ArrowRight"), true); // event 1
    recUnscrubbed.runFrame(); // f1
    assert.equal(recUnscrubbed.keyUp("UnmappedKeyXYZ"), false); // rejected no-op at eventCap
    recUnscrubbed.runFrame(); // f2
    const rNesUn = recUnscrubbed.getReplayRecording();
    assert.equal(rNesUn.truncated, false);
    assert.equal(rNesUn.totalFrames, 2);
    assert.equal(
      replayVmRecording({
        adapter: createNesAdapter({ coreWasmModule: nesMod }),
        romBytes: nesRom,
        recording: rNesUn,
        verifyCheckpoints: true,
      }).ok,
      true,
    );

    const recScrubbed = createRecordedAdapter(createNesAdapter({ coreWasmModule: nesMod }), {
      maxEvents: 1,
      keyframeInterval: 1,
    });
    assert.equal(recScrubbed.load(nesRom).ok, true);
    assert.equal(recScrubbed.keyDown("ArrowRight"), true); // event 1
    recScrubbed.runFrame(); // f1
    recScrubbed.runFrame(); // f2
    recScrubbed.runFrame(); // f3
    assert.equal(recScrubbed.seekToFrame(2).ok, true);
    assert.equal(recScrubbed.keyUp("UnmappedKeyXYZ"), false); // rejected no-op while scrubbed at eventCap
    const rNesSc = recScrubbed.getReplayRecording();
    assert.equal(rNesSc.truncated, false);
    assert.equal(rNesSc.totalFrames, 3);
    assert.equal(
      replayVmRecording({
        adapter: createNesAdapter({ coreWasmModule: nesMod }),
        romBytes: nesRom,
        recording: rNesSc,
        verifyCheckpoints: true,
      }).ok,
      true,
    );
  }

  {
    // E2: Uxn keyUp("a") unscrubbed & scrubbed at maxEvents: 1
    const recUnscrubbed = createRecordedAdapter(createUxnAdapter({ coreWasmModule: uxnMod }), {
      maxEvents: 1,
      keyframeInterval: 1,
    });
    assert.equal(recUnscrubbed.load(uxnRom).ok, true);
    assert.equal(recUnscrubbed.keyDown("a"), true); // event 1
    recUnscrubbed.runFrame(); // f1
    assert.equal(recUnscrubbed.keyUp("a"), false); // no-op ASCII keyUp at eventCap
    recUnscrubbed.runFrame(); // f2
    const rUxnUn = recUnscrubbed.getReplayRecording();
    assert.equal(rUxnUn.truncated, false);
    assert.equal(rUxnUn.totalFrames, 2);
    assert.equal(
      replayVmRecording({
        adapter: createUxnAdapter({ coreWasmModule: uxnMod }),
        romBytes: uxnRom,
        recording: rUxnUn,
        verifyCheckpoints: true,
      }).ok,
      true,
    );

    const recScrubbed = createRecordedAdapter(createUxnAdapter({ coreWasmModule: uxnMod }), {
      maxEvents: 1,
      keyframeInterval: 1,
    });
    assert.equal(recScrubbed.load(uxnRom).ok, true);
    assert.equal(recScrubbed.keyDown("a"), true); // event 1
    recScrubbed.runFrame(); // f1
    recScrubbed.runFrame(); // f2
    assert.equal(recScrubbed.seekToFrame(1).ok, true);
    assert.equal(recScrubbed.keyUp("a"), false); // no-op ASCII keyUp while scrubbed at eventCap
    const rUxnSc = recScrubbed.getReplayRecording();
    assert.equal(rUxnSc.truncated, false);
    assert.equal(rUxnSc.totalFrames, 2);
    assert.equal(
      replayVmRecording({
        adapter: createUxnAdapter({ coreWasmModule: uxnMod }),
        romBytes: uxnRom,
        recording: rUxnSc,
        verifyCheckpoints: true,
      }).ok,
      true,
    );
  }

  {
    // E3: CHIP-8 rejected keyDown("NotAHexKey") & rejected setInput("garbage") unscrubbed & scrubbed at maxEvents: 1
    const rec = createRecordedAdapter(createChip8Adapter({ coreWasmModule: chip8Mod }), {
      maxEvents: 1,
      keyframeInterval: 1,
    });
    assert.equal(rec.load(chip8Rom).ok, true);
    rec.resume();
    assert.equal(rec.keyDown("5").ok, true); // event 1
    rec.runFrame(); // f1
    assert.equal(rec.keyDown("NotAHexKey").ok, false);
    assert.equal(rec.setInput("garbage").ok, false);
    rec.runFrame(); // f2
    rec.runFrame(); // f3
    assert.equal(rec.seekToFrame(2).ok, true);
    assert.equal(rec.keyDown("NotAHexKey").ok, false);
    assert.equal(rec.setInput("garbage").ok, false);
    const rChip8 = rec.getReplayRecording();
    assert.equal(rChip8.truncated, false);
    assert.equal(rChip8.totalFrames, 3);
    assert.equal(
      replayVmRecording({
        adapter: createChip8Adapter({ coreWasmModule: chip8Mod }),
        romBytes: chip8Rom,
        recording: rChip8,
        verifyCheckpoints: true,
      }).ok,
      true,
    );

    // And a genuinely accepted input at eventCap: 1 while scrubbed DOES truncate & freeze cleanly at pre-call frame-2 state
    assert.equal(rec.keyUp("5").ok, true);
    const rFrozen = rec.getReplayRecording();
    assert.equal(rFrozen.truncated, true);
    assert.equal(rFrozen.totalFrames, 2);
    assert.deepEqual(rFrozen.events, [{ frame: 0, kind: "keyDown", key: "5" }]);
    const repFrozen = replayVmRecording({
      adapter: createChip8Adapter({ coreWasmModule: chip8Mod }),
      romBytes: chip8Rom,
      recording: rFrozen,
      verifyCheckpoints: true,
    });
    assert.equal(
      repFrozen.ok,
      true,
      `CHIP-8 scrubbed accepted keyUp at eventCap freeze replay failed: ${repFrozen.code}: ${repFrozen.reason}`,
    );
    assert.equal(repFrozen.finalStateSha256, rFrozen.finalStateSha256);
    assert.equal(repFrozen.finalFbSha256, rFrozen.finalFbSha256);
  }
});

test("M6 Phase 1 Iter 3 regressions: sendText input-dedup invalidation on ZZT & CHIP-8 (live + scrub-branch) and ZZT one-shot keyUp no-op guard (oracle: Contract #2 bit-exact replay & cap fidelity)", () => {
  const zztMod = loadMod("zzt/core/zzt_core.wasm");
  const zztRom = fs.readFileSync(path.join(FIXTURES_DIR, "zzt/beacon_hall.zzt"));
  const chip8Mod = loadMod("chip8/core/chip8_core.wasm");
  const chip8Rom = fs.readFileSync(path.join(FIXTURES_DIR, "chip8/beacon.ch8"));

  // 1. ZZT: keyDown("ArrowRight") -> sendText("north") -> keyDown("ArrowRight") -> runFrame()
  {
    const rec = createRecordedAdapter(createZztAdapter({ coreWasmModule: zztMod }), {
      keyframeInterval: 1,
    });
    assert.equal(rec.load(zztRom).ok, true);
    assert.equal(rec.keyDown("ArrowRight"), true);
    assert.equal(rec.sendText("north").ok, true);
    assert.equal(rec.keyDown("ArrowRight"), true);
    rec.runFrame();

    const recording = rec.getReplayRecording();
    assert.deepEqual(recording.events, [
      { frame: 0, kind: "keyDown", key: "ArrowRight" },
      { frame: 0, kind: "sendText", text: "north" },
      { frame: 0, kind: "keyDown", key: "ArrowRight" },
    ]);
    const rep = replayVmRecording({
      adapter: createZztAdapter({ coreWasmModule: zztMod }),
      romBytes: zztRom,
      recording,
      verifyCheckpoints: true,
    });
    assert.equal(rep.ok, true, `ZZT keyDown->sendText->keyDown replay failed: ${rep.code}: ${rep.reason}`);
    assert.equal(rep.finalStateSha256, recording.finalStateSha256);
    assert.equal(rep.finalFbSha256, recording.finalFbSha256);
  }

  // 2. ZZT: setInput({ dir: "right" }) -> sendText("north") -> setInput({ dir: "right" }) -> runFrame()
  {
    const rec = createRecordedAdapter(createZztAdapter({ coreWasmModule: zztMod }), {
      keyframeInterval: 1,
    });
    assert.equal(rec.load(zztRom).ok, true);
    rec.setInput({ dir: "right" });
    assert.equal(rec.sendText("north").ok, true);
    rec.setInput({ dir: "right" });
    rec.runFrame();

    const recording = rec.getReplayRecording();
    assert.deepEqual(recording.events, [
      { frame: 0, kind: "setInput", input: { dir: "right" } },
      { frame: 0, kind: "sendText", text: "north" },
      { frame: 0, kind: "setInput", input: { dir: "right" } },
    ]);
    const rep = replayVmRecording({
      adapter: createZztAdapter({ coreWasmModule: zztMod }),
      romBytes: zztRom,
      recording,
      verifyCheckpoints: true,
    });
    assert.equal(rep.ok, true, `ZZT setInput->sendText->setInput replay failed: ${rep.code}: ${rep.reason}`);
    assert.equal(rep.finalStateSha256, recording.finalStateSha256);
    assert.equal(rep.finalFbSha256, recording.finalFbSha256);
  }

  // 3a. CHIP-8: resume() -> keyDown("5") -> sendText('{"kind":"KeyUp","key":5}') -> keyDown("5") -> runFrame()
  {
    const rec = createRecordedAdapter(createChip8Adapter({ coreWasmModule: chip8Mod }), {
      keyframeInterval: 1,
    });
    assert.equal(rec.load(chip8Rom).ok, true);
    rec.resume();
    assert.equal(rec.keyDown("5").ok, true);
    assert.equal(rec.sendText('{"kind":"KeyUp","key":5}').ok, true);
    assert.equal(rec.keyDown("5").ok, true);
    rec.runFrame();

    const recording = rec.getReplayRecording();
    assert.deepEqual(recording.events, [
      { frame: 0, kind: "keyDown", key: "5" },
      { frame: 0, kind: "sendText", text: '{"kind":"KeyUp","key":5}' },
      { frame: 0, kind: "keyDown", key: "5" },
    ]);
    const rep = replayVmRecording({
      adapter: createChip8Adapter({ coreWasmModule: chip8Mod }),
      romBytes: chip8Rom,
      recording,
      verifyCheckpoints: true,
    });
    assert.equal(rep.ok, true, `CHIP-8 keyDown->sendText(KeyUp)->keyDown replay failed: ${rep.code}: ${rep.reason}`);
    assert.equal(rep.finalStateSha256, recording.finalStateSha256);
    assert.equal(rep.finalFbSha256, recording.finalFbSha256);
  }

  // 3b. CHIP-8: resume() -> sendText('{"kind":"KeyDown","key":5}') -> keyUp("5") -> runFrame() (live + scrub-and-branch)
  {
    const rec = createRecordedAdapter(createChip8Adapter({ coreWasmModule: chip8Mod }), {
      keyframeInterval: 1,
    });
    assert.equal(rec.load(chip8Rom).ok, true);
    rec.resume();
    assert.equal(rec.sendText('{"kind":"KeyDown","key":5}').ok, true);
    assert.equal(rec.keyUp("5").ok, true);
    rec.runFrame();

    const recording = rec.getReplayRecording();
    assert.deepEqual(recording.events, [
      { frame: 0, kind: "sendText", text: '{"kind":"KeyDown","key":5}' },
      { frame: 0, kind: "keyUp", key: "5" },
    ]);
    const rep = replayVmRecording({
      adapter: createChip8Adapter({ coreWasmModule: chip8Mod }),
      romBytes: chip8Rom,
      recording,
      verifyCheckpoints: true,
    });
    assert.equal(rep.ok, true, `CHIP-8 sendText(KeyDown)->keyUp replay failed: ${rep.code}: ${rep.reason}`);

    // Scrub-and-branch after sendText(KeyUp): keyDown("5") -> sendText(KeyUp 5) -> runFrame x2 -> seekToFrame(1) -> keyDown("5") -> runFrame
    const recBranchDown = createRecordedAdapter(createChip8Adapter({ coreWasmModule: chip8Mod }), {
      keyframeInterval: 1,
    });
    assert.equal(recBranchDown.load(chip8Rom).ok, true);
    recBranchDown.resume();
    assert.equal(recBranchDown.keyDown("5").ok, true);
    assert.equal(recBranchDown.sendText('{"kind":"KeyUp","key":5}').ok, true);
    recBranchDown.runFrame(); // f1
    recBranchDown.runFrame(); // f2
    assert.equal(recBranchDown.seekToFrame(1).ok, true);
    assert.equal(recBranchDown.keyDown("5").ok, true);
    recBranchDown.runFrame(); // f2 (branched)

    const branchedDown = recBranchDown.getReplayRecording();
    assert.deepEqual(branchedDown.events, [
      { frame: 0, kind: "keyDown", key: "5" },
      { frame: 0, kind: "sendText", text: '{"kind":"KeyUp","key":5}' },
      { frame: 1, kind: "keyDown", key: "5" },
    ]);
    const repBranchDown = replayVmRecording({
      adapter: createChip8Adapter({ coreWasmModule: chip8Mod }),
      romBytes: chip8Rom,
      recording: branchedDown,
      verifyCheckpoints: true,
    });
    assert.equal(
      repBranchDown.ok,
      true,
      `CHIP-8 scrub-and-branch keyDown after sendText(KeyUp) failed: ${repBranchDown.code}: ${repBranchDown.reason}`,
    );

    // Scrub-and-branch after sendText(KeyDown): sendText(KeyDown 5) -> runFrame x2 -> seekToFrame(1) -> keyUp("5") -> runFrame
    const recBranchUp = createRecordedAdapter(createChip8Adapter({ coreWasmModule: chip8Mod }), {
      keyframeInterval: 1,
    });
    assert.equal(recBranchUp.load(chip8Rom).ok, true);
    recBranchUp.resume();
    assert.equal(recBranchUp.sendText('{"kind":"KeyDown","key":5}').ok, true);
    recBranchUp.runFrame(); // f1
    recBranchUp.runFrame(); // f2
    assert.equal(recBranchUp.seekToFrame(1).ok, true);
    assert.equal(recBranchUp.keyUp("5").ok, true);
    recBranchUp.runFrame(); // f2 (branched)

    const branchedUp = recBranchUp.getReplayRecording();
    assert.deepEqual(branchedUp.events, [
      { frame: 0, kind: "sendText", text: '{"kind":"KeyDown","key":5}' },
      { frame: 1, kind: "keyUp", key: "5" },
    ]);
    const repBranchUp = replayVmRecording({
      adapter: createChip8Adapter({ coreWasmModule: chip8Mod }),
      romBytes: chip8Rom,
      recording: branchedUp,
      verifyCheckpoints: true,
    });
    assert.equal(
      repBranchUp.ok,
      true,
      `CHIP-8 scrub-and-branch keyUp after sendText(KeyDown) failed: ${repBranchUp.code}: ${repBranchUp.reason}`,
    );
  }

  // 4. ZZT same-frame keyDown -> keyUp -> keyDown at maxEvents: 1 & normal cap, plus cross-frame tap-release-tap
  {
    const recCap1 = createRecordedAdapter(createZztAdapter({ coreWasmModule: zztMod }), {
      maxEvents: 1,
      keyframeInterval: 1,
    });
    assert.equal(recCap1.load(zztRom).ok, true);
    assert.equal(recCap1.keyDown("ArrowRight"), true);
    assert.equal(recCap1.keyUp("ArrowRight"), false);
    assert.equal(recCap1.keyDown("ArrowRight"), true);
    recCap1.runFrame();

    const rCap1 = recCap1.getReplayRecording();
    assert.equal(rCap1.totalFrames, 1);
    assert.equal(rCap1.truncated, false);
    assert.deepEqual(rCap1.events, [{ frame: 0, kind: "keyDown", key: "ArrowRight" }]);
    const repCap1 = replayVmRecording({
      adapter: createZztAdapter({ coreWasmModule: zztMod }),
      romBytes: zztRom,
      recording: rCap1,
      verifyCheckpoints: true,
    });
    assert.equal(repCap1.ok, true, `ZZT same-frame keyDown->keyUp->keyDown at maxEvents:1 failed: ${repCap1.code}: ${repCap1.reason}`);

    const recNormal = createRecordedAdapter(createZztAdapter({ coreWasmModule: zztMod }), {
      keyframeInterval: 1,
    });
    assert.equal(recNormal.load(zztRom).ok, true);
    assert.equal(recNormal.keyDown("ArrowRight"), true);
    assert.equal(recNormal.keyUp("ArrowRight"), false);
    assert.equal(recNormal.keyDown("ArrowRight"), true);
    recNormal.runFrame();

    const rNormal = recNormal.getReplayRecording();
    assert.equal(rNormal.totalFrames, 1);
    assert.equal(rNormal.truncated, false);
    assert.deepEqual(rNormal.events, [{ frame: 0, kind: "keyDown", key: "ArrowRight" }]);
    const repNormal = replayVmRecording({
      adapter: createZztAdapter({ coreWasmModule: zztMod }),
      romBytes: zztRom,
      recording: rNormal,
      verifyCheckpoints: true,
    });
    assert.equal(repNormal.ok, true, `ZZT same-frame keyDown->keyUp->keyDown normal cap failed: ${repNormal.code}: ${repNormal.reason}`);

    // Cross-frame tap-release-tap remains bit-exact
    const recCross = createRecordedAdapter(createZztAdapter({ coreWasmModule: zztMod }), {
      keyframeInterval: 1,
    });
    assert.equal(recCross.load(zztRom).ok, true);
    assert.equal(recCross.keyDown("ArrowRight"), true);
    recCross.runFrame(); // f1
    assert.equal(recCross.keyUp("ArrowRight"), false);
    assert.equal(recCross.keyDown("ArrowRight"), true);
    recCross.runFrame(); // f2

    const rCross = recCross.getReplayRecording();
    assert.equal(rCross.totalFrames, 2);
    assert.deepEqual(rCross.events, [
      { frame: 0, kind: "keyDown", key: "ArrowRight" },
      { frame: 1, kind: "keyDown", key: "ArrowRight" },
    ]);
    const repCross = replayVmRecording({
      adapter: createZztAdapter({ coreWasmModule: zztMod }),
      romBytes: zztRom,
      recording: rCross,
      verifyCheckpoints: true,
    });
    assert.equal(repCross.ok, true, `ZZT cross-frame tap-release-tap failed: ${repCross.code}: ${repCross.reason}`);
    assert.equal(repCross.finalStateSha256, rCross.finalStateSha256);
    assert.equal(repCross.finalFbSha256, rCross.finalFbSha256);
  }
});

test("M6 Phase 1 Iter 4 security & regressions: CHIP-8 sendText keypad-only allowlist, seekToFrame sendText keyframe parity, non-instructionStep step fail-closed + step budget, and paused ZZT reconstructInputState (oracle: fail-closed validation & bit-exact replay)", () => {
  const chip8Mod = loadMod("chip8/core/chip8_core.wasm");
  const zztMod = loadMod("zzt/core/zzt_core.wasm");
  const tic80Mod = loadMod("tic80/core/tic80_core.wasm");
  const dosMod = loadMod("dos/core/dos_core.wasm");
  const zztRom = fs.readFileSync(path.join(FIXTURES_DIR, "zzt/beacon_hall.zzt"));
  const tic80Rom = fs.readFileSync(path.join(FIXTURES_DIR, "tic80/beacon.tic"));
  const dosRom = fs.readFileSync(path.join(FIXTURES_DIR, "dos/homebrew.com"));

  const chip8Profiles = [
    { profileId: "chip8", romPath: "chip8/beacon.ch8" },
    { profileId: "superchip", romPath: "chip8/beacon-schip.sc8" },
    { profileId: "xochip", romPath: "chip8/beacon-xochip.xo8" },
  ];

  // 1. Fix 3: CHIP-8 / Super-CHIP / XO-CHIP seekToFrame() keyframe restore + branch & non-branching parity after sendText KeyDown/KeyUp
  for (const { profileId, romPath } of chip8Profiles) {
    const rom = fs.readFileSync(path.join(FIXTURES_DIR, romPath));
    const makeAdapter = () => createChip8Adapter({ profileId, coreWasmModule: chip8Mod });

    // 1A. sendText(KeyDown 5) -> runFrame x2 -> seekToFrame(1) (non-branching parity + plain runFrame + unrelated keyDown("6") branch)
    for (const branchKey of [null, "6"]) {
      const rec = createRecordedAdapter(makeAdapter(), {
        systemId: profileId,
        profileId,
        keyframeInterval: 1,
      });
      assert.equal(rec.load(rom).ok, true);
      rec.resume();
      assert.equal(rec.sendText(JSON.stringify({ kind: "KeyDown", key: 5 })).ok, true);
      rec.runFrame();
      rec.runFrame();
      const cp1 = rec.listCheckpoints().find((c) => c.frame === 1);
      assert.ok(cp1?.stateSha256);

      const seek1 = rec.seekToFrame(1);
      assert.equal(seek1.ok, true);
      assert.equal(seek1.keyframeUsed, 1);
      assert.equal(
        seek1.stateSha256,
        cp1.stateSha256,
        `${profileId} seekToFrame(1) after sendText(KeyDown 5) must preserve exact KF1 state`,
      );

      if (branchKey) {
        assert.equal(rec.keyDown(branchKey).ok, true);
      }
      rec.runFrame();

      const r = rec.getReplayRecording();
      const rep = replayVmRecording({
        adapter: makeAdapter(),
        romBytes: rom,
        recording: r,
        verifyCheckpoints: true,
      });
      assert.equal(
        rep.ok,
        true,
        `${profileId} sendText(KeyDown 5)->seekToFrame(1)->${branchKey ?? "runFrame"} failed: ${rep.code}: ${rep.reason}`,
      );
      assert.equal(rep.finalStateSha256, r.finalStateSha256);
      assert.equal(rep.finalFbSha256, r.finalFbSha256);
    }

    // 1B. keyDown("5") -> sendText(KeyUp 5) -> runFrame x2 -> seekToFrame(1) -> (runFrame / keyDown("6") + runFrame)
    for (const branchKey of [null, "6"]) {
      const rec = createRecordedAdapter(makeAdapter(), {
        systemId: profileId,
        profileId,
        keyframeInterval: 1,
      });
      assert.equal(rec.load(rom).ok, true);
      rec.resume();
      assert.equal(rec.keyDown("5").ok, true);
      assert.equal(rec.sendText(JSON.stringify({ kind: "KeyUp", key: 5 })).ok, true);
      rec.runFrame();
      rec.runFrame();
      const cp1 = rec.listCheckpoints().find((c) => c.frame === 1);
      assert.ok(cp1?.stateSha256);

      const seek1 = rec.seekToFrame(1);
      assert.equal(seek1.ok, true);
      assert.equal(seek1.stateSha256, cp1.stateSha256);

      if (branchKey) {
        assert.equal(rec.keyDown(branchKey).ok, true);
      }
      rec.runFrame();

      const r = rec.getReplayRecording();
      const rep = replayVmRecording({
        adapter: makeAdapter(),
        romBytes: rom,
        recording: r,
        verifyCheckpoints: true,
      });
      assert.equal(
        rep.ok,
        true,
        `${profileId} keyDown->sendText(KeyUp 5)->seekToFrame(1)->${branchKey ?? "runFrame"} failed: ${rep.code}: ${rep.reason}`,
      );
      assert.equal(rep.finalStateSha256, r.finalStateSha256);
      assert.equal(rep.finalFbSha256, r.finalFbSha256);
    }

    // 1C. setInput({ keys: [5: true] }) -> sendText(KeyUp 5) -> runFrame x2 -> seekToFrame(1) -> runFrame
    {
      const keys = new Array(16).fill(false);
      keys[5] = true;
      const rec = createRecordedAdapter(makeAdapter(), {
        systemId: profileId,
        profileId,
        keyframeInterval: 1,
      });
      assert.equal(rec.load(rom).ok, true);
      rec.resume();
      assert.equal(rec.setInput({ keys }).ok, true);
      assert.equal(rec.sendText(JSON.stringify({ kind: "KeyUp", key: 5 })).ok, true);
      rec.runFrame();
      rec.runFrame();
      assert.equal(rec.seekToFrame(1).ok, true);
      rec.runFrame();

      const r = rec.getReplayRecording();
      const rep = replayVmRecording({
        adapter: makeAdapter(),
        romBytes: rom,
        recording: r,
        verifyCheckpoints: true,
      });
      assert.equal(
        rep.ok,
        true,
        `${profileId} setInput->sendText(KeyUp 5)->seekToFrame(1)->runFrame failed: ${rep.code}: ${rep.reason}`,
      );
      assert.equal(rep.finalStateSha256, r.finalStateSha256);
    }

    // 1D. Non-branching keyframeInterval: 2 -> seekToFrame(3) matches live frame 3 state bit-exact
    {
      const rec = createRecordedAdapter(makeAdapter(), {
        systemId: profileId,
        profileId,
        keyframeInterval: 2,
      });
      assert.equal(rec.load(rom).ok, true);
      rec.resume();
      assert.equal(rec.sendText(JSON.stringify({ kind: "KeyDown", key: "A" })).ok, true);
      assert.equal(rec.keyDown("6").ok, true);
      rec.runFrame();
      rec.runFrame();
      rec.runFrame();
      const liveEndState = rec.getReplayRecording().finalStateSha256;

      const seek3 = rec.seekToFrame(3);
      assert.equal(seek3.ok, true);
      assert.equal(seek3.keyframeUsed, 2);
      assert.equal(
        seek3.stateSha256,
        liveEndState,
        `${profileId} non-branching seekToFrame(3) with keyframeInterval:2 must match live frame 3 state`,
      );
    }
  }

  // 2. Fix 1: CHIP-8-family sendText strictly rejects non-keypad commands (live, validate, decode, replay)
  {
    const chip8Rom = fs.readFileSync(path.join(FIXTURES_DIR, "chip8/beacon.ch8"));
    const chip8Sha = sha256Hex(chip8Rom);
    const forbiddenPayloads = [
      JSON.stringify({ kind: "LoadHex", hex: "65ff1200" }),
      JSON.stringify({ kind: "Eject" }),
      JSON.stringify({ kind: "Reset" }),
      JSON.stringify({ kind: "RunFrame", force: true }),
      JSON.stringify({ kind: "Step", count: 10 }),
      JSON.stringify({ kind: "Tick", count: 10 }),
      JSON.stringify({ kind: "Pause" }),
      JSON.stringify({ kind: "Resume" }),
      JSON.stringify({ kind: "KeyDown", key: 5, extra: 1 }),
      '{"kind":"KeyDown","key":5,"__proto__":{"polluted":true}}',
      JSON.stringify({ kind: "KeyDown", key: 16 }),
      JSON.stringify({ kind: "KeyDown", key: -1 }),
      JSON.stringify({ kind: "KeyDown", key: "zz" }),
      "not-json",
      "",
    ];

    // Live wrapped.sendText at maxEvents: 1 must reject without touching adapter or freezing/truncating
    const rec = createRecordedAdapter(createChip8Adapter({ coreWasmModule: chip8Mod }), {
      maxEvents: 1,
      keyframeInterval: 1,
    });
    assert.equal(rec.load(chip8Rom).ok, true);
    rec.resume();
    assert.equal(rec.keyDown("5").ok, true); // consumes the 1 event slot
    for (const payload of forbiddenPayloads) {
      const r = rec.sendText(payload);
      assert.equal(r.ok, false, `wrapped.sendText must reject ${payload}`);
      assert.equal(r.code, "disallowed_send_text", `expected disallowed_send_text for ${payload}`);
    }
    rec.runFrame();
    const recording = rec.getReplayRecording();
    assert.equal(recording.truncated, false, "rejected CHIP-8 sendText must not freeze or truncate");
    assert.equal(recording.totalFrames, 1);
    assert.deepEqual(recording.events, [{ frame: 0, kind: "keyDown", key: "5" }]);
    const rep = replayVmRecording({
      adapter: createChip8Adapter({ coreWasmModule: chip8Mod }),
      romBytes: chip8Rom,
      recording,
      verifyCheckpoints: true,
    });
    assert.equal(rep.ok, true, `recording after rejected CHIP-8 sendText must replay cleanly: ${rep.code}`);

    // validateVmReplayRecording & replayVmRecording must reject every forbidden payload across chip8/superchip/xochip
    for (const sysId of ["chip8", "superchip", "xochip"]) {
      for (const payload of forbiddenPayloads) {
        const forged = {
          schema: VM_REPLAY_SCHEMA,
          systemId: sysId,
          profileId: sysId,
          cartridgeId: `${sysId}/beacon`,
          cartridgeSha256: chip8Sha,
          seed: 0,
          enableTelemetry: false,
          totalFrames: 1,
          events: [{ frame: 0, kind: "sendText", text: payload }],
          checkpoints: [],
        };
        const val = validateVmReplayRecording(forged);
        assert.equal(val.ok, false, `validateVmReplayRecording must reject ${sysId} payload ${payload}`);
        assert.equal(val.code, "disallowed_send_text");

        const repForged = replayVmRecording({
          adapter: createChip8Adapter({ profileId: sysId, coreWasmModule: chip8Mod }),
          romBytes: chip8Rom,
          recording: forged,
        });
        assert.equal(repForged.ok, false);
        assert.equal(repForged.code, "disallowed_send_text");
      }
    }
  }

  // 3. Fix 2: ev.kind === "step" rejected on non-instructionStep systems + step budget enforced on instructionStep systems
  {
    const zztSha = sha256Hex(zztRom);
    const ticSha = sha256Hex(tic80Rom);
    const dosSha = sha256Hex(dosRom);
    const chip8Rom = fs.readFileSync(path.join(FIXTURES_DIR, "chip8/beacon.ch8"));
    const chip8Sha = sha256Hex(chip8Rom);

    // 3A. Non-instructionStep systems (zzt, tic80) fail closed with unsupported_step_event
    for (const [sysId, rom, sha, makeAdapter] of [
      ["zzt", zztRom, zztSha, () => createZztAdapter({ coreWasmModule: zztMod })],
      ["tic80", tic80Rom, ticSha, () => createTic80Adapter({ coreWasmModule: tic80Mod })],
    ]) {
      const forged = {
        schema: VM_REPLAY_SCHEMA,
        systemId: sysId,
        profileId: sysId,
        cartridgeId: `${sysId}/forged`,
        cartridgeSha256: sha,
        seed: 0,
        enableTelemetry: false,
        totalFrames: 1,
        events: [{ frame: 0, kind: "step", count: 50 }],
        checkpoints: [],
      };
      const val = validateVmReplayRecording(forged);
      assert.equal(val.ok, false, `validateVmReplayRecording must reject step on ${sysId}`);
      assert.equal(val.code, "unsupported_step_event");

      const rep = replayVmRecording({
        adapter: makeAdapter(),
        romBytes: rom,
        recording: forged,
      });
      assert.equal(rep.ok, false);
      assert.equal(rep.code, "unsupported_step_event");
    }

    // 3B. Dynamic runtime check in replayVmRecording for custom/mock adapter with instructionStep !== true
    {
      const customRom = new Uint8Array([1, 2, 3, 4]);
      const customSha = sha256Hex(customRom);
      let stepCalled = 0;
      const customAdapter = {
        describe: () => ({ systemId: "custom-frame-vm", profileId: "custom-frame-vm", capabilities: { stepMode: "frame" } }),
        load: () => ({ ok: true, digest: customSha }),
        getDiagnostics: () => ({ loaded: true, paused: false, instructionStep: false }),
        runFrame: () => ({ ok: true }),
        step: () => {
          stepCalled += 1;
          return { ok: true };
        },
        snapshot: () => ({ ok: true, envelope: { payload: { s: stepCalled } } }),
        getFrame: () => ({ rgba: new Uint8Array(4), width: 1, height: 1, dirty: false }),
      };
      const customRec = {
        schema: VM_REPLAY_SCHEMA,
        systemId: "custom-frame-vm",
        profileId: "custom-frame-vm",
        cartridgeId: "custom-frame-vm/test",
        cartridgeSha256: customSha,
        seed: 0,
        enableTelemetry: false,
        totalFrames: 1,
        events: [{ frame: 0, kind: "step", count: 5 }],
        checkpoints: [],
      };
      const rep = replayVmRecording({ adapter: customAdapter, romBytes: customRom, recording: customRec });
      assert.equal(rep.ok, false);
      assert.equal(rep.code, "unsupported_step_event");
      assert.equal(stepCalled, 0, "adapter.step() must never be invoked when instructionStep !== true");
    }

    // 3C. Total instruction-step budget enforcement on instructionStep: true systems (dos & chip8)
    for (const [sysId, rom, sha, makeAdapter] of [
      ["dos", dosRom, dosSha, () => createDosAdapter({ coreWasmModule: dosMod })],
      ["chip8", chip8Rom, chip8Sha, () => createChip8Adapter({ coreWasmModule: chip8Mod })],
    ]) {
      const excessiveRec = {
        schema: VM_REPLAY_SCHEMA,
        systemId: sysId,
        profileId: sysId,
        cartridgeId: `${sysId}/step-dos`,
        cartridgeSha256: sha,
        seed: 0,
        enableTelemetry: false,
        totalFrames: 1,
        events: [
          { frame: 0, kind: "step", count: 10_000 },
          { frame: 0, kind: "step", count: 1 },
        ],
        checkpoints: [],
      };
      const valExceed = validateVmReplayRecording(excessiveRec, { maxFrames: 1 });
      assert.equal(valExceed.ok, false);
      assert.equal(valExceed.code, "step_budget_exceeded");

      const repExceed = replayVmRecording({
        adapter: makeAdapter(),
        romBytes: rom,
        recording: excessiveRec,
        maxFrames: 1,
      });
      assert.equal(repExceed.ok, false);
      assert.equal(repExceed.code, "step_budget_exceeded");

      // Custom maxSteps option also fails closed cleanly
      const smallStepRec = {
        schema: VM_REPLAY_SCHEMA,
        systemId: sysId,
        profileId: sysId,
        cartridgeId: `${sysId}/step-cap`,
        cartridgeSha256: sha,
        seed: 0,
        enableTelemetry: false,
        totalFrames: 1,
        events: [{ frame: 0, kind: "step", count: 25 }],
        checkpoints: [],
      };
      const repCustomCap = replayVmRecording({
        adapter: makeAdapter(),
        romBytes: rom,
        recording: smallStepRec,
        maxFrames: 1,
        maxSteps: 10,
      });
      assert.equal(repCustomCap.ok, false);
      assert.equal(repCustomCap.code, "step_budget_exceeded");
    }
  }

  // 4. Fix 4: Paused ZZT seekToFrame(1) scrub-and-branch at maxEvents: 1 (F2-ZZT-4 keyDown & DEEP-7 setInput)
  {
    // 4A. F2-ZZT-4: pause() -> keyDown("ArrowRight") -> runFrame x2 -> seekToFrame(1) -> keyDown("ArrowRight") -> runFrame
    const recKey = createRecordedAdapter(createZztAdapter({ coreWasmModule: zztMod }), {
      maxEvents: 1,
      keyframeInterval: 1,
    });
    assert.equal(recKey.load(zztRom).ok, true);
    recKey.pause();
    assert.equal(recKey.keyDown("ArrowRight"), true);
    recKey.runFrame(); // f1 (paused)
    recKey.runFrame(); // f2 (paused)
    assert.equal(recKey.seekToFrame(1).ok, true);
    assert.equal(recKey.keyDown("ArrowRight"), true);
    recKey.runFrame(); // f2 (branched, paused)

    const rKey = recKey.getReplayRecording();
    assert.equal(rKey.totalFrames, 2);
    assert.equal(rKey.truncated, false);
    assert.equal(rKey.events.length, 1);
    assert.deepEqual(rKey.events, [{ frame: 0, kind: "keyDown", key: "ArrowRight" }]);
    const repKey = replayVmRecording({
      adapter: createZztAdapter({ coreWasmModule: zztMod }),
      romBytes: zztRom,
      recording: rKey,
      verifyCheckpoints: true,
    });
    assert.equal(repKey.ok, true, `paused ZZT keyDown scrub-branch failed: ${repKey.code}: ${repKey.reason}`);
    assert.equal(repKey.finalStateSha256, rKey.finalStateSha256);
    assert.equal(repKey.finalFbSha256, rKey.finalFbSha256);

    // 4B. DEEP-7: pause() -> setInput({ dir: "right" }) -> runFrame x2 -> seekToFrame(1) -> setInput({ dir: "right" }) -> runFrame
    const recSet = createRecordedAdapter(createZztAdapter({ coreWasmModule: zztMod }), {
      maxEvents: 1,
      keyframeInterval: 1,
    });
    assert.equal(recSet.load(zztRom).ok, true);
    recSet.pause();
    recSet.setInput({ dir: "right" });
    recSet.runFrame(); // f1 (paused)
    recSet.runFrame(); // f2 (paused)
    assert.equal(recSet.seekToFrame(1).ok, true);
    recSet.setInput({ dir: "right" });
    recSet.runFrame(); // f2 (branched, paused)

    const rSet = recSet.getReplayRecording();
    assert.equal(rSet.totalFrames, 2);
    assert.equal(rSet.truncated, false);
    assert.equal(rSet.events.length, 1);
    assert.deepEqual(rSet.events, [{ frame: 0, kind: "setInput", input: { dir: "right" } }]);
    const repSet = replayVmRecording({
      adapter: createZztAdapter({ coreWasmModule: zztMod }),
      romBytes: zztRom,
      recording: rSet,
      verifyCheckpoints: true,
    });
    assert.equal(repSet.ok, true, `paused ZZT setInput scrub-branch failed: ${repSet.code}: ${repSet.reason}`);
    assert.equal(repSet.finalStateSha256, rSet.finalStateSha256);
    assert.equal(repSet.finalFbSha256, rSet.finalFbSha256);

    // 4C. Unpaused ZZT frame still clears pending input on seekToFrame(2) so re-sending ArrowRight IS recorded
    const recUnpaused = createRecordedAdapter(createZztAdapter({ coreWasmModule: zztMod }), {
      keyframeInterval: 1,
    });
    assert.equal(recUnpaused.load(zztRom).ok, true);
    recUnpaused.pause();
    assert.equal(recUnpaused.keyDown("ArrowRight"), true);
    recUnpaused.runFrame(); // f1 (paused -> input preserved)
    recUnpaused.resume();
    recUnpaused.runFrame(); // f2 (unpaused -> input consumed & cleared)
    recUnpaused.runFrame(); // f3
    assert.equal(recUnpaused.seekToFrame(2).ok, true);
    assert.equal(recUnpaused.keyDown("ArrowRight"), true);
    recUnpaused.runFrame(); // f3 (branched with fresh ArrowRight)

    const rUnpaused = recUnpaused.getReplayRecording();
    assert.equal(rUnpaused.totalFrames, 3);
    assert.deepEqual(rUnpaused.events, [
      { frame: 0, kind: "keyDown", key: "ArrowRight" },
      { frame: 1, kind: "resume" },
      { frame: 2, kind: "keyDown", key: "ArrowRight" },
    ]);
    const repUnpaused = replayVmRecording({
      adapter: createZztAdapter({ coreWasmModule: zztMod }),
      romBytes: zztRom,
      recording: rUnpaused,
      verifyCheckpoints: true,
    });
    assert.equal(repUnpaused.ok, true, `paused->unpaused ZZT scrub-branch failed: ${repUnpaused.code}: ${repUnpaused.reason}`);
    assert.equal(repUnpaused.finalStateSha256, rUnpaused.finalStateSha256);
  }
});

test("M6 Phase 1 Iter 5 security & regressions: CHIP-8 sendText parser-differential elimination + canonicalization, turn-based sendText maxFrames charging, and event-loop maxWallMs enforcement (oracle: strict 2-member grammar, fail-closed frame/wall budgets, bit-exact replay)", () => {
  const chip8Mod = loadMod("chip8/core/chip8_core.wasm");
  const zmachineMod = loadMod("zmachine/core/zmachine_core.wasm");
  const glulxMod = loadMod("glulx/core/glulx_core.wasm");
  const dosMod = loadMod("dos/core/dos_core.wasm");

  const chip8Rom = fs.readFileSync(path.join(FIXTURES_DIR, "chip8/beacon.ch8"));
  const schipRom = fs.readFileSync(path.join(FIXTURES_DIR, "chip8/beacon-schip.sc8"));
  const xochipRom = fs.readFileSync(path.join(FIXTURES_DIR, "chip8/beacon-xochip.xo8"));
  const zmachineRom = fs.readFileSync(path.join(FIXTURES_DIR, "zmachine/beacon.z3"));
  const glulxRom = fs.readFileSync(path.join(FIXTURES_DIR, "glulx/beacon.ulx"));
  const dosRom = fs.readFileSync(path.join(FIXTURES_DIR, "dos/homebrew.com"));

  // 1. Fix 1: CHIP-8 parser-differential payloads rejected across wrapped.sendText, validateVmReplayRecording, and replayVmRecording
  {
    const parserDiffPayloads = [
      '{"kind":"Challenge","kind":"KeyDown","key":5}',
      '{"kind":"RunFrame","kind":"KeyDown","key":5}',
      '{"kind":"Step","kind":"KeyDown","key":5}',
      '{"kind":"Tick","kind":"KeyDown","key":5}',
      '{"kind":"Reset","kind":"KeyDown","key":5}',
      '{"kind":"Eject","kind":"KeyDown","key":5}',
      '{"kind":"Pause","kind":"KeyDown","key":5}',
      '{"kind":"Resume","kind":"KeyDown","key":5}',
      '{"kind":"LoadHex","kind":"KeyDown","key":5}',
      '{"\\u006bind":"Reset","kind":"KeyDown","key":5}',
      '{"kind":"KeyDown","key":0,"key":5}',
      '{"kind":"KeyDown","key":-0}',
      '{"kind":"KeyDown","key":5.0}',
      '{"kind":"KeyDown","key":1e1}',
      '{"kind":"KeyDown","key":" 5 "}',
      '{"kind":"KeyDown",\u00a0"key":5}',
      '{"kind":"Key\\u0044own","key":5}',
    ];

    // 1A. Live wrapped.sendText at maxEvents: 1 rejects all 17 payloads without freezing or truncating
    const rec = createRecordedAdapter(createChip8Adapter({ coreWasmModule: chip8Mod }), {
      systemId: "chip8",
      profileId: "chip8",
      maxEvents: 1,
      keyframeInterval: 1,
    });
    assert.equal(rec.load(chip8Rom).ok, true);
    rec.resume();
    for (const payload of parserDiffPayloads) {
      const r = rec.sendText(payload);
      assert.equal(r.ok, false, `wrapped.sendText must reject parser-diff payload: ${payload}`);
      assert.equal(r.code, "disallowed_send_text");
    }
    assert.equal(rec.sendText('{"kind":"KeyDown","key":"A"}').ok, true);
    rec.runFrame();
    const recorded = rec.getReplayRecording();
    assert.equal(recorded.truncated, false, "rejected parser-diff payloads must not freeze or truncate");
    assert.deepEqual(recorded.events, [{ frame: 0, kind: "sendText", text: '{"kind":"KeyDown","key":10}' }]);
    const repRecorded = replayVmRecording({
      adapter: createChip8Adapter({ coreWasmModule: chip8Mod }),
      romBytes: chip8Rom,
      recording: recorded,
      verifyCheckpoints: true,
    });
    assert.equal(repRecorded.ok, true, `canonicalized CHIP-8 recording must replay bit-exact: ${repRecorded.code}`);
    assert.equal(repRecorded.finalStateSha256, recorded.finalStateSha256);

    // 1B. validateVmReplayRecording & replayVmRecording fail closed across chip8, superchip, xochip
    for (const [profileId, rom] of [
      ["chip8", chip8Rom],
      ["superchip", schipRom],
      ["xochip", xochipRom],
    ]) {
      const romSha = sha256Hex(rom);
      for (const payload of parserDiffPayloads) {
        const forged = {
          schema: VM_REPLAY_SCHEMA,
          systemId: profileId,
          profileId,
          cartridgeId: `${profileId}/parser-diff`,
          cartridgeSha256: romSha,
          seed: 0,
          enableTelemetry: false,
          totalFrames: 1,
          events: [{ frame: 0, kind: "sendText", text: payload }],
          checkpoints: [],
        };
        const val = validateVmReplayRecording(forged);
        assert.equal(val.ok, false, `${profileId} validateVmReplayRecording must reject ${payload}`);
        assert.equal(val.code, "disallowed_send_text");

        const rep = replayVmRecording({
          adapter: createChip8Adapter({ profileId, coreWasmModule: chip8Mod }),
          romBytes: rom,
          recording: forged,
        });
        assert.equal(rep.ok, false, `${profileId} replayVmRecording must reject ${payload}`);
        assert.equal(rep.code, "disallowed_send_text");
      }
    }

    // 1C. Canonicalization of both member orders & hex string keys on live record + legacy replay dispatch
    const recCanon = createRecordedAdapter(createChip8Adapter({ coreWasmModule: chip8Mod }), {
      systemId: "chip8",
      profileId: "chip8",
      keyframeInterval: 1,
    });
    assert.equal(recCanon.load(chip8Rom).ok, true);
    recCanon.resume();
    assert.equal(recCanon.sendText('{"kind":"KeyDown","key":"A"}').ok, true);
    assert.equal(recCanon.sendText('{"key":5,"kind":"KeyDown"}').ok, true);
    assert.equal(recCanon.sendText(' { "key" : "f" , "kind" : "KeyUp" } ').ok, true);
    recCanon.runFrame();
    const rCanon = recCanon.getReplayRecording();
    assert.deepEqual(rCanon.events, [
      { frame: 0, kind: "sendText", text: '{"kind":"KeyDown","key":10}' },
      { frame: 0, kind: "sendText", text: '{"kind":"KeyDown","key":5}' },
      { frame: 0, kind: "sendText", text: '{"kind":"KeyUp","key":15}' },
    ]);
    const repCanon = replayVmRecording({
      adapter: createChip8Adapter({ coreWasmModule: chip8Mod }),
      romBytes: chip8Rom,
      recording: rCanon,
      verifyCheckpoints: true,
    });
    assert.equal(repCanon.ok, true, `canonicalized multi-order CHIP-8 replay failed: ${repCanon.code}`);
    assert.equal(repCanon.finalStateSha256, rCanon.finalStateSha256);

    // Pre-existing recording with non-canonical allowed forms dispatches canonical integer-key JSON to adapter.sendText
    const legacyRec = {
      schema: VM_REPLAY_SCHEMA,
      systemId: "chip8",
      profileId: "chip8",
      cartridgeId: "chip8/beacon",
      cartridgeSha256: sha256Hex(chip8Rom),
      seed: 0,
      enableTelemetry: false,
      totalFrames: 1,
      events: [
        { frame: 0, kind: "sendText", text: '{"kind":"KeyDown","key":"A"}' },
        { frame: 0, kind: "sendText", text: '{"key":5,"kind":"KeyDown"}' },
        { frame: 0, kind: "sendText", text: ' { "key" : "f" , "kind" : "KeyUp" } ' },
      ],
      checkpoints: [],
      finalStateSha256: rCanon.finalStateSha256,
      finalFbSha256: rCanon.finalFbSha256,
    };
    const baseChip8 = createChip8Adapter({ coreWasmModule: chip8Mod });
    const dispatchedTexts = [];
    const spyChip8 = {
      ...baseChip8,
      sendText(t) {
        dispatchedTexts.push(t);
        return baseChip8.sendText(t);
      },
    };
    const repLegacy = replayVmRecording({
      adapter: spyChip8,
      romBytes: chip8Rom,
      recording: legacyRec,
    });
    assert.equal(repLegacy.ok, true, `legacy allowed CHIP-8 sendText replay failed: ${repLegacy.code}: ${repLegacy.reason}`);
    assert.deepEqual(dispatchedTexts, [
      '{"kind":"KeyDown","key":10}',
      '{"kind":"KeyDown","key":5}',
      '{"kind":"KeyUp","key":15}',
    ]);
  }

  // 2. Fix 2A: zmachine & glulx turn-executing sendText charged against maxFrames + dynamic stepMode: "turn" check
  {
    for (const [sysId, rom, makeAdapter] of [
      ["zmachine", zmachineRom, () => createZmachineAdapter({ coreWasmModule: zmachineMod })],
      ["glulx", glulxRom, () => createGlulxAdapter({ coreWasmModule: glulxMod })],
    ]) {
      const romSha = sha256Hex(rom);

      // totalFrames: 1 + 2 sendText = 3 > maxFrames: 2 -> fails closed with max_frames_exceeded
      const overBudget = {
        schema: VM_REPLAY_SCHEMA,
        systemId: sysId,
        profileId: sysId,
        cartridgeId: `${sysId}/beacon`,
        cartridgeSha256: romSha,
        seed: 0,
        enableTelemetry: false,
        totalFrames: 1,
        events: [
          { frame: 0, kind: "sendText", text: "take" },
          { frame: 0, kind: "sendText", text: "go" },
        ],
        checkpoints: [],
      };
      const valOver = validateVmReplayRecording(overBudget, { maxFrames: 2 });
      assert.equal(valOver.ok, false, `${sysId} totalFrames:1 + 2 sendText must exceed maxFrames:2`);
      assert.equal(valOver.code, "max_frames_exceeded");

      const repOver = replayVmRecording({
        adapter: makeAdapter(),
        romBytes: rom,
        recording: overBudget,
        maxFrames: 2,
      });
      assert.equal(repOver.ok, false, `${sysId} replayVmRecording must reject over-budget turn sendText`);
      assert.equal(repOver.code, "max_frames_exceeded");

      // totalFrames: 1 + 1 sendText = 2 <= maxFrames: 2 -> succeeds
      const withinBudget = {
        schema: VM_REPLAY_SCHEMA,
        systemId: sysId,
        profileId: sysId,
        cartridgeId: `${sysId}/beacon`,
        cartridgeSha256: romSha,
        seed: 0,
        enableTelemetry: false,
        totalFrames: 1,
        events: [{ frame: 0, kind: "sendText", text: "take" }],
        checkpoints: [],
      };
      const valOk = validateVmReplayRecording(withinBudget, { maxFrames: 2 });
      assert.equal(valOk.ok, true, `${sysId} totalFrames:1 + 1 sendText must pass maxFrames:2`);

      const repOk = replayVmRecording({
        adapter: makeAdapter(),
        romBytes: rom,
        recording: withinBudget,
        maxFrames: 2,
      });
      assert.equal(repOk.ok, true, `${sysId} totalFrames:1 + 1 sendText replay must pass maxFrames:2: ${repOk.code}`);
    }

    // Dynamic custom mock adapter with capabilities.stepMode === "turn"
    const customRom = new Uint8Array([0xde, 0xad, 0xbe, 0xef]);
    const customSha = sha256Hex(customRom);
    let loadCount = 0;
    let sendTextCount = 0;
    const makeTurnMock = () => ({
      describe: () => ({
        systemId: "custom-turn-vm",
        profileId: "custom-turn-vm",
        capabilities: { stepMode: "turn" },
      }),
      load: () => {
        loadCount += 1;
        return { ok: true, digest: customSha };
      },
      getDiagnostics: () => ({ loaded: true, paused: false, instructionStep: false }),
      sendText: () => {
        sendTextCount += 1;
        return { ok: true };
      },
      runFrame: () => ({ ok: true }),
      snapshot: () => ({ ok: true, envelope: { payload: { turns: sendTextCount } } }),
      getFrame: () => ({ rgba: new Uint8Array(4), width: 1, height: 1, dirty: false }),
    });
    const customOver = {
      schema: VM_REPLAY_SCHEMA,
      systemId: "custom-turn-vm",
      profileId: "custom-turn-vm",
      cartridgeId: "custom-turn-vm/test",
      cartridgeSha256: customSha,
      seed: 0,
      enableTelemetry: false,
      totalFrames: 1,
      events: [
        { frame: 0, kind: "sendText", text: "look" },
        { frame: 0, kind: "sendText", text: "go" },
      ],
      checkpoints: [],
    };
    const repCustomOver = replayVmRecording({
      adapter: makeTurnMock(),
      romBytes: customRom,
      recording: customOver,
      maxFrames: 2,
    });
    assert.equal(repCustomOver.ok, false);
    assert.equal(repCustomOver.code, "max_frames_exceeded");
    assert.equal(loadCount, 0, "over-budget custom turn adapter must fail before load()");
    assert.equal(sendTextCount, 0, "over-budget custom turn adapter must never execute sendText()");

    const customWithin = {
      ...customOver,
      events: [{ frame: 0, kind: "sendText", text: "look" }],
    };
    const repCustomOk = replayVmRecording({
      adapter: makeTurnMock(),
      romBytes: customRom,
      recording: customWithin,
      maxFrames: 2,
    });
    assert.equal(repCustomOk.ok, true, `within-budget custom turn adapter must pass: ${repCustomOk.code}`);
    assert.equal(sendTextCount, 1);
  }

  // 3. Fix 2B: Event-loop maxWallMs timeout enforced in both per-frame and trailing loops
  {
    const dosSha = sha256Hex(dosRom);
    for (const evFrame of [0, 1]) {
      const burstEvents = Array.from({ length: 20_000 }, () => ({
        frame: evFrame,
        kind: "sendText",
        text: "abcdef0123456789",
      }));
      const burstRec = {
        schema: VM_REPLAY_SCHEMA,
        systemId: "dos",
        profileId: "dos",
        cartridgeId: "dos/homebrew",
        cartridgeSha256: dosSha,
        seed: 0,
        enableTelemetry: false,
        totalFrames: 1,
        events: burstEvents,
        checkpoints: [],
      };
      const repTimeout = replayVmRecording({
        adapter: createDosAdapter({ coreWasmModule: dosMod }),
        romBytes: dosRom,
        recording: burstRec,
        maxFrames: 1,
        maxWallMs: 1,
      });
      assert.equal(repTimeout.ok, false, `DOS sendText burst at frame=${evFrame} must fail with replay_wall_timeout`);
      assert.equal(repTimeout.code, "replay_wall_timeout");
    }

    // Per-turn maxWallMs check for slow turn-based sendText (both per-frame and trailing loops)
    const slowRom = new Uint8Array([0x11, 0x22, 0x33, 0x44]);
    const slowSha = sha256Hex(slowRom);
    for (const evFrame of [0, 1]) {
      let turnsExecuted = 0;
      const slowTurnAdapter = {
        describe: () => ({
          systemId: "slow-turn-vm",
          profileId: "slow-turn-vm",
          execution: { stepMode: "turn" },
        }),
        load: () => ({ ok: true, digest: slowSha }),
        getDiagnostics: () => ({ loaded: true, paused: false, instructionStep: false }),
        sendText: () => {
          turnsExecuted += 1;
          const end = performance.now() + 3;
          while (performance.now() < end) {
            // busy-wait ~3ms to simulate expensive turn
          }
          return { ok: true };
        },
        runFrame: () => ({ ok: true }),
        snapshot: () => ({ ok: true, envelope: { payload: { turnsExecuted } } }),
        getFrame: () => ({ rgba: new Uint8Array(4), width: 1, height: 1, dirty: false }),
      };
      const slowRec = {
        schema: VM_REPLAY_SCHEMA,
        systemId: "slow-turn-vm",
        profileId: "slow-turn-vm",
        cartridgeId: "slow-turn-vm/test",
        cartridgeSha256: slowSha,
        seed: 0,
        enableTelemetry: false,
        totalFrames: 1,
        events: Array.from({ length: 6 }, () => ({ frame: evFrame, kind: "sendText", text: "wait" })),
        checkpoints: [],
      };
      const repSlow = replayVmRecording({
        adapter: slowTurnAdapter,
        romBytes: slowRom,
        recording: slowRec,
        maxFrames: 10,
        maxWallMs: 2,
      });
      assert.equal(repSlow.ok, false, `slow turn sendText at frame=${evFrame} must fail with replay_wall_timeout`);
      assert.equal(repSlow.code, "replay_wall_timeout");
      assert.ok(turnsExecuted < 6, `expected early abort before 6 turns, executed ${turnsExecuted}`);
    }
  }
});

test("M6 Phase 1 Iter 6 security & regressions: step inner-loop & per-checkpoint maxWallMs enforcement, ZZT sendText maxFrames parity, and adapter-desc CHIP-8 allowlist guard (oracle: real-clock wall-budget enforcement, bit-exact ZZT parity, fail-closed CHIP-8 alias guard)", () => {
  const dosMod = loadMod("dos/core/dos_core.wasm");
  const n64Mod = loadMod("n64/core/n64_core.wasm");
  const zztMod = loadMod("zzt/core/zzt_core.wasm");
  const chip8Mod = loadMod("chip8/core/chip8_core.wasm");

  const dosRom = fs.readFileSync(path.join(FIXTURES_DIR, "dos/homebrew.com"));
  const n64Rom = fs.readFileSync(path.join(FIXTURES_DIR, "n64/homebrew.z64"));
  const zztRom = fs.readFileSync(path.join(FIXTURES_DIR, "zzt/beacon_hall.zzt"));
  const chip8Rom = fs.readFileSync(path.join(FIXTURES_DIR, "chip8/beacon.ch8"));

  // 1. Fix 1A: dos/homebrew.com & n64/homebrew.z64 1x step(10,000) at frame:0 and trailing frame:1 under maxWallMs:5 abort quickly
  for (const spec of [
    {
      systemId: "dos",
      cartridgeId: "dos/homebrew",
      rom: dosRom,
      make: () => createDosAdapter({ coreWasmModule: dosMod }),
    },
    {
      systemId: "n64",
      cartridgeId: "n64/homebrew",
      rom: n64Rom,
      make: () => createN64Adapter({ coreWasmModule: n64Mod }),
    },
  ]) {
    const romSha = sha256Hex(spec.rom);
    for (const evFrame of [0, 1]) {
      const rec = {
        schema: VM_REPLAY_SCHEMA,
        systemId: spec.systemId,
        profileId: spec.systemId,
        cartridgeId: spec.cartridgeId,
        cartridgeSha256: romSha,
        seed: 0,
        enableTelemetry: false,
        totalFrames: 1,
        events: [{ frame: evFrame, kind: "step", count: 10_000 }],
        checkpoints: [],
      };
      const tStart = performance.now();
      const rep = replayVmRecording({
        adapter: spec.make(),
        romBytes: spec.rom,
        recording: rec,
        maxFrames: 1,
        maxWallMs: 5,
      });
      const elapsed = performance.now() - tStart;
      assert.equal(
        rep.ok,
        false,
        `${spec.systemId} step(10,000) at frame=${evFrame} under maxWallMs:5 must fail closed`,
      );
      assert.equal(rep.code, "replay_wall_timeout");
      assert.ok(
        elapsed < 1000,
        `${spec.systemId} step(10,000) at frame=${evFrame} took ${elapsed.toFixed(1)}ms (expected < 1000ms)`,
      );
    }
  }

  // 2. Fix 1B: n64/homebrew.z64 63 checkpoints in totalFrames:63 under maxWallMs:5 aborts quickly (both frame-0 & per-frame checkpoints)
  {
    const n64Sha = sha256Hex(n64Rom);
    // Capture genuine frame-0 and frame-1 Tier-L state digests via a 1-frame live recording
    const n64Live = createRecordedAdapter(createN64Adapter({ coreWasmModule: n64Mod }), {
      keyframeInterval: 1,
    });
    assert.equal(n64Live.load(n64Rom).ok, true);
    const frame0StateSha256 = n64Live.getReplayRecording().finalStateSha256;
    n64Live.runFrame();
    const frame1StateSha256 = n64Live.getReplayRecording().finalStateSha256;
    assert.ok(frame0StateSha256, "expected genuine frame-0 N64 state digest");
    assert.ok(frame1StateSha256, "expected genuine frame-1 N64 state digest");

    // 2A. 63 checkpoints starting at frame 0 (hits post-verifyCheckpointAt(0) wall check)
    const cpsWithFrame0 = Array.from({ length: 63 }, (_, i) => ({
      frame: i,
      stateSha256: i === 0 ? frame0StateSha256 : frame1StateSha256,
    }));
    const t0Start = performance.now();
    const repCp0 = replayVmRecording({
      adapter: createN64Adapter({ coreWasmModule: n64Mod }),
      romBytes: n64Rom,
      recording: {
        schema: VM_REPLAY_SCHEMA,
        systemId: "n64",
        profileId: "n64",
        cartridgeId: "n64/homebrew",
        cartridgeSha256: n64Sha,
        seed: 0,
        enableTelemetry: false,
        totalFrames: 63,
        events: [],
        checkpoints: cpsWithFrame0,
      },
      maxFrames: 63,
      maxWallMs: 5,
    });
    const elapsedCp0 = performance.now() - t0Start;
    assert.equal(repCp0.ok, false, "N64 63-checkpoint replay (from frame 0) must fail closed under maxWallMs:5");
    assert.equal(repCp0.code, "replay_wall_timeout");
    assert.ok(
      elapsedCp0 < 1500,
      `N64 63-checkpoint replay (from frame 0) took ${elapsedCp0.toFixed(1)}ms (expected < 1500ms)`,
    );

    // 2B. 63 checkpoints starting at frame 1..63 (hits per-frame / post-verifyCheckpointAt(nextFrame) wall check)
    const cpsFromFrame1 = Array.from({ length: 63 }, (_, i) => ({
      frame: i + 1,
      stateSha256: frame1StateSha256,
    }));
    const t1Start = performance.now();
    const repCp1 = replayVmRecording({
      adapter: createN64Adapter({ coreWasmModule: n64Mod }),
      romBytes: n64Rom,
      recording: {
        schema: VM_REPLAY_SCHEMA,
        systemId: "n64",
        profileId: "n64",
        cartridgeId: "n64/homebrew",
        cartridgeSha256: n64Sha,
        seed: 0,
        enableTelemetry: false,
        totalFrames: 63,
        events: [],
        checkpoints: cpsFromFrame1,
      },
      maxFrames: 63,
      maxWallMs: 5,
    });
    const elapsedCp1 = performance.now() - t1Start;
    assert.equal(repCp1.ok, false, "N64 63-checkpoint replay (from frame 1) must fail closed under maxWallMs:5");
    assert.equal(repCp1.code, "replay_wall_timeout");
    assert.ok(
      elapsedCp1 < 1500,
      `N64 63-checkpoint replay (from frame 1) took ${elapsedCp1.toFixed(1)}ms (expected < 1500ms)`,
    );
  }

  // 3. Fix 2: Real zzt/beacon_hall 5-turn sendText("north") + runFrame() vs keyDown("ArrowUp") + runFrame() under maxFrames:5
  {
    const recSendText = createRecordedAdapter(createZztAdapter({ coreWasmModule: zztMod }), {
      maxFrames: 5,
      keyframeInterval: 1,
    });
    assert.equal(recSendText.load(zztRom).ok, true);
    for (let i = 0; i < 5; i++) {
      assert.equal(recSendText.sendText("north").ok, true);
      recSendText.runFrame();
    }
    const zztSendRec = recSendText.getReplayRecording();
    assert.equal(zztSendRec.totalFrames, 5);
    assert.equal(zztSendRec.truncated, false);
    assert.equal(zztSendRec.events.filter((e) => e.kind === "sendText").length, 5);

    const recKeyDown = createRecordedAdapter(createZztAdapter({ coreWasmModule: zztMod }), {
      maxFrames: 5,
      keyframeInterval: 1,
    });
    assert.equal(recKeyDown.load(zztRom).ok, true);
    for (let i = 0; i < 5; i++) {
      assert.equal(recKeyDown.keyDown("ArrowUp"), true);
      recKeyDown.runFrame();
    }
    const zztKeyRec = recKeyDown.getReplayRecording();
    assert.equal(zztKeyRec.totalFrames, 5);
    assert.equal(zztKeyRec.truncated, false);

    // Both produce bit-identical final state and pass validateVmReplayRecording + replayVmRecording at maxFrames:5
    assert.equal(zztSendRec.finalStateSha256, zztKeyRec.finalStateSha256);
    assert.equal(zztSendRec.finalFbSha256, zztKeyRec.finalFbSha256);

    const valSend = validateVmReplayRecording(zztSendRec, { maxFrames: 5 });
    assert.equal(valSend.ok, true, `ZZT sendText validate failed: ${valSend.code}: ${valSend.reason}`);
    const valKey = validateVmReplayRecording(zztKeyRec, { maxFrames: 5 });
    assert.equal(valKey.ok, true, `ZZT keyDown validate failed: ${valKey.code}: ${valKey.reason}`);

    const repSend = replayVmRecording({
      adapter: createZztAdapter({ coreWasmModule: zztMod }),
      romBytes: zztRom,
      recording: zztSendRec,
      maxFrames: 5,
      verifyCheckpoints: true,
    });
    assert.equal(repSend.ok, true, `ZZT sendText replay failed at maxFrames:5: ${repSend.code}: ${repSend.reason}`);
    assert.equal(repSend.finalStateSha256, zztSendRec.finalStateSha256);
    assert.equal(repSend.finalFbSha256, zztSendRec.finalFbSha256);

    const repKey = replayVmRecording({
      adapter: createZztAdapter({ coreWasmModule: zztMod }),
      romBytes: zztRom,
      recording: zztKeyRec,
      maxFrames: 5,
      verifyCheckpoints: true,
    });
    assert.equal(repKey.ok, true, `ZZT keyDown replay failed at maxFrames:5: ${repKey.code}: ${repKey.reason}`);
    assert.equal(repKey.finalStateSha256, repSend.finalStateSha256);
    assert.equal(repKey.finalFbSha256, repSend.finalFbSha256);
  }

  // 4. Fix 3: createRecordedAdapter with custom alias over real CHIP-8 adapter still enforces CHIP-8 sendText allowlist
  {
    const aliased = createRecordedAdapter(createChip8Adapter({ coreWasmModule: chip8Mod }), {
      systemId: "custom-alias",
      profileId: "custom-alias",
      keyframeInterval: 1,
    });
    assert.equal(aliased.load(chip8Rom).ok, true);
    aliased.resume();
    const blocked = aliased.sendText('{"kind":"LoadHex","hex":"65ff"}');
    assert.equal(blocked.ok, false, "aliased CHIP-8 adapter must reject LoadHex sendText");
    assert.equal(blocked.code, "disallowed_send_text");

    const allowed = aliased.sendText('{"kind":"KeyDown","key":"A"}');
    assert.equal(allowed.ok, true, "aliased CHIP-8 adapter must still allow canonicalized keypad sendText");
    aliased.runFrame();
    const aliasRec = aliased.getReplayRecording();
    assert.deepEqual(aliasRec.events, [{ frame: 0, kind: "sendText", text: '{"kind":"KeyDown","key":10}' }]);
  }
});

test("M6 Phase 1 Iter 7 security regressions: forged ZZT systemId/profileId cannot exempt real Glulx, real Z-Machine, or custom stepMode:'turn' adapters from turn-based sendText maxFrames/maxWallMs budgets; real ZZT 5-turn parity & CHIP-8 desc.profileId guard hold (oracle: fail-closed max_frames_exceeded with 0 sendText calls, real-clock wall-budget enforcement, bit-exact ZZT parity)", () => {
  const glulxMod = loadMod("glulx/core/glulx_core.wasm");
  const zmachineMod = loadMod("zmachine/core/zmachine_core.wasm");
  const zztMod = loadMod("zzt/core/zzt_core.wasm");
  const chip8Mod = loadMod("chip8/core/chip8_core.wasm");

  const glulxRom = fs.readFileSync(path.join(FIXTURES_DIR, "glulx/beacon.ulx"));
  const zmachineRom = fs.readFileSync(path.join(FIXTURES_DIR, "zmachine/beacon.z3"));
  const zztRom = fs.readFileSync(path.join(FIXTURES_DIR, "zzt/beacon_hall.zzt"));
  const chip8Rom = fs.readFileSync(path.join(FIXTURES_DIR, "chip8/beacon.ch8"));

  const wrapSpySendText = (adapter) => {
    let sendTextCalls = 0;
    const origSendText = adapter.sendText.bind(adapter);
    const spied = {
      ...adapter,
      sendText(text) {
        sendTextCalls += 1;
        return origSendText(text);
      },
    };
    return { adapter: spied, getSendTextCalls: () => sendTextCalls };
  };

  // 1. Real glulx/beacon.ulx with forged { systemId: "zzt", profileId: "glulx-v3" }, 500 x sendText("look"), maxFrames: 1
  {
    const forgedGlulxRec = {
      schema: VM_REPLAY_SCHEMA,
      systemId: "zzt",
      profileId: "glulx-v3",
      cartridgeId: "glulx/beacon",
      cartridgeSha256: sha256Hex(glulxRom),
      seed: 0,
      enableTelemetry: false,
      totalFrames: 1,
      events: Array.from({ length: 500 }, () => ({ frame: 0, kind: "sendText", text: "look" })),
      checkpoints: [],
    };
    const valRes = validateVmReplayRecording(forgedGlulxRec, { maxFrames: 1 });
    assert.equal(valRes.ok, false, "forged glulx-v3 recording must fail closed statically in validateVmReplayRecording");
    assert.equal(valRes.code, "max_frames_exceeded");

    const { adapter, getSendTextCalls } = wrapSpySendText(
      createGlulxAdapter({ coreWasmModule: glulxMod }),
    );
    const repRes = replayVmRecording({
      adapter,
      romBytes: glulxRom,
      recording: forgedGlulxRec,
      maxFrames: 1,
    });
    assert.equal(repRes.ok, false, "forged glulx-v3 recording must fail closed in replayVmRecording");
    assert.equal(repRes.code, "max_frames_exceeded");
    assert.equal(getSendTextCalls(), 0, "forged glulx-v3 recording must execute 0 sendText turns");
  }

  // 2. Real zmachine/beacon.z3 with forged { systemId: "zzt", profileId: "zmachine-v3-v5-v8" }, 500 x sendText("look"), maxFrames: 1
  {
    const forgedZmRec = {
      schema: VM_REPLAY_SCHEMA,
      systemId: "zzt",
      profileId: "zmachine-v3-v5-v8",
      cartridgeId: "zmachine/beacon",
      cartridgeSha256: sha256Hex(zmachineRom),
      seed: 0,
      enableTelemetry: false,
      totalFrames: 1,
      events: Array.from({ length: 500 }, () => ({ frame: 0, kind: "sendText", text: "look" })),
      checkpoints: [],
    };
    const valRes = validateVmReplayRecording(forgedZmRec, { maxFrames: 1 });
    assert.equal(valRes.ok, false, "forged zmachine-v3-v5-v8 recording must fail closed statically in validateVmReplayRecording");
    assert.equal(valRes.code, "max_frames_exceeded");

    const { adapter, getSendTextCalls } = wrapSpySendText(
      createZmachineAdapter({ coreWasmModule: zmachineMod }),
    );
    const repRes = replayVmRecording({
      adapter,
      romBytes: zmachineRom,
      recording: forgedZmRec,
      maxFrames: 1,
    });
    assert.equal(repRes.ok, false, "forged zmachine-v3-v5-v8 recording must fail closed in replayVmRecording");
    assert.equal(repRes.code, "max_frames_exceeded");
    assert.equal(getSendTextCalls(), 0, "forged zmachine-v3-v5-v8 recording must execute 0 sendText turns");
  }

  // 3. Custom capabilities.stepMode: "turn" AND execution.stepMode: "turn" adapters with forged ZZT profileId/systemId
  {
    const fakeRom = new Uint8Array([0x49, 0x46, 0x00, 0x01]);
    const fakeSha = sha256Hex(fakeRom);

    const makeCustomTurnAdapter = ({ modeLocation, slowTurnMs = 0 }) => {
      let sendTextCalls = 0;
      let frameCount = 0;
      const desc =
        modeLocation === "capabilities"
          ? { systemId: "custom-if", profileId: "custom-if-v1", capabilities: { stepMode: "turn" } }
          : { systemId: "custom-if", profileId: "custom-if-v1", execution: { stepMode: "turn" } };
      return {
        getSendTextCalls: () => sendTextCalls,
        adapter: {
          describe: () => desc,
          load: () => ({ ok: true }),
          reset: () => ({ ok: true }),
          sendText() {
            sendTextCalls += 1;
            if (slowTurnMs > 0) {
              const until = performance.now() + slowTurnMs;
              while (performance.now() < until) {
                // busy wait to exercise per-turn wall-clock enforcement
              }
            }
            return { ok: true };
          },
          runFrame() {
            frameCount += 1;
            return { ok: true };
          },
          getFrame() {
            return { width: 1, height: 1, rgba: new Uint8ClampedArray([0, 0, 0, 255]) };
          },
          snapshot() {
            return {
              ok: true,
              envelope: { schema: "id.vm-save/v1", payload: { sendTextCalls, frameCount } },
            };
          },
          getDiagnostics() {
            return { paused: false, instructionStep: false };
          },
        },
      };
    };

    const spoofVariants = [
      { label: "spoofed profileId='zzt'", systemId: "custom-if", profileId: "zzt" },
      { label: "spoofed systemId='zzt'", systemId: "zzt", profileId: "custom-if-v1" },
    ];

    for (const modeLocation of ["capabilities", "execution"]) {
      for (const variant of spoofVariants) {
        // 3A. Budget check under maxFrames: 1, maxWallMs: 5 -> must fail closed with max_frames_exceeded and 0 sendText calls
        const { adapter, getSendTextCalls } = makeCustomTurnAdapter({ modeLocation, slowTurnMs: 10 });
        const rec = {
          schema: VM_REPLAY_SCHEMA,
          systemId: variant.systemId,
          profileId: variant.profileId,
          cartridgeId: "custom-if/test",
          cartridgeSha256: fakeSha,
          seed: 0,
          enableTelemetry: false,
          totalFrames: 1,
          events: Array.from({ length: 63 }, () => ({ frame: 0, kind: "sendText", text: "look" })),
          checkpoints: [],
        };
        const rep = replayVmRecording({
          adapter,
          romBytes: fakeRom,
          recording: rec,
          maxFrames: 1,
          maxWallMs: 5,
        });
        assert.equal(
          rep.ok,
          false,
          `${modeLocation}.stepMode='turn' with ${variant.label} must fail closed under maxFrames:1`,
        );
        assert.equal(rep.code, "max_frames_exceeded");
        assert.equal(
          getSendTextCalls(),
          0,
          `${modeLocation}.stepMode='turn' with ${variant.label} must execute 0 sendText calls`,
        );

        // 3B. Even when maxFrames permits 64 turns, per-turn maxWallMs: 5 must abort well before all 63 slow turns execute
        const slow = makeCustomTurnAdapter({ modeLocation, slowTurnMs: 10 });
        const tStart = performance.now();
        const slowRep = replayVmRecording({
          adapter: slow.adapter,
          romBytes: fakeRom,
          recording: rec,
          maxFrames: 100,
          maxWallMs: 5,
        });
        const elapsed = performance.now() - tStart;
        assert.equal(
          slowRep.ok,
          false,
          `${modeLocation}.stepMode='turn' with ${variant.label} must abort on per-turn maxWallMs:5`,
        );
        assert.equal(slowRep.code, "replay_wall_timeout");
        assert.ok(
          slow.getSendTextCalls() <= 3,
          `${modeLocation}.stepMode='turn' with ${variant.label} executed ${slow.getSendTextCalls()} turns under maxWallMs:5 (expected <= 3)`,
        );
        assert.ok(
          elapsed < 250,
          `${modeLocation}.stepMode='turn' with ${variant.label} took ${elapsed.toFixed(1)}ms under maxWallMs:5 (expected < 250ms)`,
        );
      }
    }
  }

  // 4. Confirm real zzt/beacon_hall (desc.systemId === "zzt") 5-turn sendText("north") + runFrame() at maxFrames: 5 STILL passes 100%
  {
    const zztAdapter = createZztAdapter({ coreWasmModule: zztMod });
    assert.equal(zztAdapter.describe().systemId, "zzt");
    const rec = createRecordedAdapter(zztAdapter, { maxFrames: 5, keyframeInterval: 1 });
    assert.equal(rec.load(zztRom).ok, true);
    for (let i = 0; i < 5; i++) {
      assert.equal(rec.sendText("north").ok, true);
      rec.runFrame();
    }
    const recording = rec.getReplayRecording();
    assert.equal(recording.systemId, "zzt");
    assert.equal(recording.totalFrames, 5);
    assert.equal(recording.events.filter((e) => e.kind === "sendText").length, 5);

    const val = validateVmReplayRecording(recording, { maxFrames: 5 });
    assert.equal(val.ok, true, `real ZZT 5-turn sendText validate failed: ${val.code}: ${val.reason}`);

    const rep = replayVmRecording({
      adapter: createZztAdapter({ coreWasmModule: zztMod }),
      romBytes: zztRom,
      recording,
      maxFrames: 5,
      verifyCheckpoints: true,
    });
    assert.equal(rep.ok, true, `real ZZT 5-turn sendText replay failed: ${rep.code}: ${rep.reason}`);
    assert.equal(rep.finalStateSha256, recording.finalStateSha256);
    assert.equal(rep.finalFbSha256, recording.finalFbSha256);
  }

  // 5. Defense-in-depth: CHIP-8 adapter whose desc.systemId is aliased but desc.profileId is "superchip" still blocks LoadHex
  {
    const rawChip8 = createChip8Adapter({ profileId: "superchip", coreWasmModule: chip8Mod });
    let rawSendTextCalls = 0;
    const origDesc = rawChip8.describe();
    const origSend = rawChip8.sendText.bind(rawChip8);
    const wrappedChip8 = {
      ...rawChip8,
      describe: () => ({ ...origDesc, systemId: "custom-chip", profileId: "superchip" }),
      sendText(text) {
        rawSendTextCalls += 1;
        return origSend(text);
      },
    };
    const recorded = createRecordedAdapter(wrappedChip8, {
      systemId: "custom-chip",
      profileId: "custom-chip-v1",
    });
    assert.equal(recorded.load(chip8Rom).ok, true);
    recorded.resume();
    const blockedLive = recorded.sendText('{"kind":"LoadHex","hex":"65ff"}');
    assert.equal(blockedLive.ok, false);
    assert.equal(blockedLive.code, "disallowed_send_text");
    assert.equal(rawSendTextCalls, 0);

    const forgedChip8Rec = {
      schema: VM_REPLAY_SCHEMA,
      systemId: "custom-chip",
      profileId: "custom-chip-v1",
      cartridgeId: "custom-chip/beacon",
      cartridgeSha256: sha256Hex(chip8Rom),
      seed: 0,
      enableTelemetry: false,
      totalFrames: 1,
      events: [{ frame: 0, kind: "sendText", text: '{"kind":"LoadHex","hex":"65ff"}' }],
      checkpoints: [],
    };
    const blockedReplay = replayVmRecording({
      adapter: wrappedChip8,
      romBytes: chip8Rom,
      recording: forgedChip8Rec,
      maxFrames: 1,
    });
    assert.equal(blockedReplay.ok, false);
    assert.equal(blockedReplay.code, "disallowed_send_text");
    assert.equal(rawSendTextCalls, 0);
  }
});

test("T1.03 runtime wiring: createRecordedAdapter and encodeVmReplayToRunFrames invoke adapter.getCanonicalBoardId and adapter.getReplayMetadata (oracle: live adapter contract)", () => {
  const chip8Mod = loadMod("chip8/core/chip8_core.wasm");
  const rawChip8 = createChip8Adapter({ profileId: "chip8", coreWasmModule: chip8Mod });
  const chip8Rom = new Uint8Array([0x60, 0x01, 0x12, 0x00]);

  let boardIdCalls = 0;
  let replayMetaCalls = 0;
  const spiedAdapter = {
    ...rawChip8,
    getCanonicalBoardId(slug) {
      boardIdCalls += 1;
      return rawChip8.getCanonicalBoardId(slug);
    },
    getReplayMetadata() {
      replayMetaCalls += 1;
      return rawChip8.getReplayMetadata();
    },
  };

  const recorded = createRecordedAdapter(spiedAdapter, {
    cartridgeId: "chip8/beacon",
  });
  assert.equal(replayMetaCalls, 1, "createRecordedAdapter must invoke adapter.getReplayMetadata");
  assert.equal(recorded.getReplayMetadata()?.schema, "id.vm-replay/v1");
  assert.equal(recorded.getReplayMetadata()?.systemId, "chip8");

  assert.equal(recorded.load(chip8Rom).ok, true);
  assert.equal(recorded.getCanonicalBoardId(), "system:chip8:cart:beacon");
  assert.equal(boardIdCalls, 1, "recorded.getCanonicalBoardId() must invoke adapter.getCanonicalBoardId");

  recorded.resume();
  recorded.runFrame();
  const rec = recorded.stopRecording();

  const encoded = encodeVmReplayToRunFrames(rec, { adapter: spiedAdapter });
  assert.equal(boardIdCalls, 2, "encodeVmReplayToRunFrames must invoke adapter.getCanonicalBoardId");
  assert.equal(replayMetaCalls, 2, "encodeVmReplayToRunFrames must invoke adapter.getReplayMetadata");
  assert.equal(encoded.header.settings.boardId, "system:chip8:cart:beacon");
  assert.equal(encoded.header.settings.replayMetadata?.schema, "id.vm-replay/v1");
  assert.equal(encoded.header.settings.replayMetadata?.systemId, "chip8");
});

test("Phase 5 Iter 2 regression: vm-replay forwards cartSlug to createWatchEvaluator across live/seek/replay and routes 0-arg & 1-arg wrapped.getCanonicalBoardId consistently (oracle: canonicalBoardId parity & fail-closed slug normalization)", () => {
  const chip8Mod = loadMod("chip8/core/chip8_core.wasm");
  const chip8Rom = fs.readFileSync(path.join(FIXTURES_DIR, "chip8/beacon.ch8"));
  const cartSha = sha256Hex(chip8Rom);

  // Watch descriptor matched by cartridgeSha256 ONLY (omitting cartridgeId!)
  const shaOnlyWatch = {
    schema: "id.vm-watch/v1",
    descriptorId: "test/p5i2-sha-only-watch",
    systemId: "chip8",
    cartridgeSha256: cartSha,
    fields: { pc: { domain: "register", name: "pc", default: 0 } },
    boards: [{ boardId: "main", sort: "desc", value: { ref: "pc" } }],
  };

  const makeChip8 = () => createChip8Adapter({ profileId: "chip8", coreWasmModule: chip8Mod });
  const recorded = createRecordedAdapter(makeChip8(), {
    cartridgeId: "chip8/beacon",
    cartridgeSha256: cartSha,
    watchDescriptor: shaOnlyWatch,
    keyframeInterval: 2,
  });
  assert.equal(recorded.load(chip8Rom).ok, true);

  // 1. Both 0-arg and 1-arg wrapped.getCanonicalBoardId route through resolveAdapterCanonicalBoardId
  assert.equal(recorded.getCanonicalBoardId(), "system:chip8:cart:beacon");
  assert.equal(recorded.getCanonicalBoardId("chip8/beacon"), "system:chip8:cart:beacon");
  assert.equal(recorded.getCanonicalBoardId("beacon"), "system:chip8:cart:beacon");
  assert.equal(recorded.getCanonicalBoardId("chip8/other-cart"), "system:chip8:cart:other-cart");
  // Malformed slugs fail closed to null (never throwing)
  assert.equal(recorded.getCanonicalBoardId("bad slug!"), null);
  assert.equal(recorded.getCanonicalBoardId(""), null);
  assert.equal(recorded.getCanonicalBoardId("<script>"), null);

  // Hostile adapter returning XSS or throwing fails closed to null on both 0-arg and 1-arg calls
  const hostileRaw = makeChip8();
  const hostileRec = createRecordedAdapter(
    {
      ...hostileRaw,
      getCanonicalBoardId: () => "<script>alert(1)</script>",
    },
    { cartridgeId: "chip8/beacon" },
  );
  assert.equal(hostileRec.getCanonicalBoardId(), null);
  assert.equal(hostileRec.getCanonicalBoardId("chip8/beacon"), null);

  const throwingRec = createRecordedAdapter(
    {
      ...hostileRaw,
      getCanonicalBoardId: () => {
        throw new Error("boom");
      },
    },
    { cartridgeId: "chip8/beacon" },
  );
  assert.equal(throwingRec.getCanonicalBoardId(), null);
  assert.equal(throwingRec.getCanonicalBoardId("chip8/beacon"), null);

  // 2. cartSlug forwarded into createWatchEvaluator in live, seekToFrame, and replayVmRecording
  recorded.resume();
  recorded.runFrame();
  recorded.runFrame();
  recorded.runFrame();

  assert.equal(recorded.getLiveWatchHud()?.canonicalBoardId, "system:chip8:cart:beacon");

  // Seek to frame 1 (re-creates evaluator without keyframe at frame 1) and back to frame 3
  assert.equal(recorded.seekToFrame(1).ok, true);
  assert.equal(recorded.getLiveWatchHud()?.canonicalBoardId, "system:chip8:cart:beacon");
  assert.equal(recorded.seekToFrame(3).ok, true);
  assert.equal(recorded.getLiveWatchHud()?.canonicalBoardId, "system:chip8:cart:beacon");

  const rec = recorded.stopRecording();
  assert.equal(rec.watchResult?.canonicalBoardId, "system:chip8:cart:beacon");

  const rep = replayVmRecording({
    adapter: makeChip8(),
    romBytes: chip8Rom,
    recording: rec,
    watchDescriptor: shaOnlyWatch,
    verifyCheckpoints: true,
  });
  assert.equal(rep.ok, true, `expected sha-only watch replay ok, got ${rep.code}: ${rep.reason}`);
  assert.equal(rep.watchResult?.canonicalBoardId, "system:chip8:cart:beacon");
  assert.deepEqual(rep.watchResult, rec.watchResult);
});









test("CHIP-8 independent ticks and non-default pacing survive seeking and run-frame replay (#31684)", () => {
  const coreWasmModule = loadMod("chip8/core/chip8_core.wasm");
  // Set both timers to 9 and loop at 0x206.
  const romBytes = Uint8Array.of(0x60, 9, 0xf0, 0x15, 0xf0, 0x18, 0x12, 6);
  for (const profileId of ["chip8", "superchip", "xochip"]) {
    const make = () => createChip8Adapter({
      descriptor: defaultRegistry.get(profileId), profileId, coreWasmModule,
    });
    const live = createRecordedAdapter(make(), { systemId: profileId, profileId });
    assert.equal(live.load(romBytes, { tickrate: 7, profileId }).ok, true);
    live.step(3);
    live.tickTimer();
    live.tickTimer();
    assert.equal(live.getRecords().dt, 7);
    live.resume();
    live.runFrame();
    live.pause();
    live.tickTimer(1);
    assert.equal(live.getRecords().cycles, 10);
    assert.equal(live.getRecords().dt, 5);
    const recording = live.getReplayRecording();
    assert.equal(recording.startPaused, true);
    assert.equal(recording.chip8Tickrate, 7);
    assert.deepEqual(recording.events, [
      { frame: 0, kind: "step", count: 3 },
      { frame: 0, kind: "tickTimer", count: 2 },
      { frame: 0, kind: "resume" },
      { frame: 1, kind: "pause" },
      { frame: 1, kind: "tickTimer" },
    ]);
    const { header, frames } = encodeVmReplayToRunFrames(recording);
    const decoded = decodeRunFramesToVmReplay(header, frames);
    assert.equal(decoded.recordingSha256, recording.recordingSha256);
    assert.deepEqual(decoded.events, recording.events);
    const result = replayVmRecording({ adapter: make(), romBytes, recording: decoded, verifyCheckpoints: true });
    assert.equal(result.ok, true, result.reason);
    assert.equal(result.finalStateSha256, recording.finalStateSha256);
    assert.equal(live.seekToFrame(0).ok, true);
    assert.equal(live.seekToFrame(1).stateSha256, recording.finalStateSha256);

    const validate = (fields) => validateVmReplayRecording({ ...recording, ...fields });
    assert.equal(validate({ chip8Tickrate: 8 }).ok, false, "pacing changes the canonical hash");
    assert.equal(validate({ chip8Tickrate: 1001 }).code, "invalid_tickrate");
    assert.equal(validate({ events: [{ frame: 0, kind: "tickTimer", count: 601 }] }).code, "invalid_event_payload");
    assert.equal(validateVmReplayRecording(recording, { maxSteps: 5 }).code, "step_budget_exceeded");
    assert.equal(validate({ systemId: "wasm4", profileId: "default" }).code, "invalid_tickrate");
    assert.equal(live.resetSameRom().ok, true);
    assert.equal(live.getReplayRecording().chip8Tickrate, 7);
    assert.equal(live.load(romBytes, { profileId }).ok, true);
    assert.equal(live.getReplayRecording().chip8Tickrate, undefined);
  }
});

test("oracle: unlocked CHIP-8 replay tracks each accepted profile, with and without custom pacing", () => {
  const coreWasmModule = loadMod("chip8/core/chip8_core.wasm");
  const make = () => createChip8Adapter({ coreWasmModule });
  const live = createRecordedAdapter(make());
  const romBytes = Uint8Array.of(0x60, 9, 0xf0, 0x15, 0xf0, 0x18, 0x12, 6);
  for (const meta of [
    { profileId: "xochip", tickrate: 7 },
    { profileId: "superchip" },
    { profileId: "chip8", tickrate: 13 },
    { profileId: "xochip" },
  ]) {
    const loaded = live.load(romBytes, meta);
    assert.ok(loaded.ok, loaded.reason);
    assert.equal(loaded.profileId, meta.profileId);
    live.step(3);
    live.tickTimer();
    live.resume();
    live.runFrame();
    const recorded = live.getReplayRecording();
    assert.equal(recorded.systemId, "chip8");
    assert.equal(recorded.profileId, meta.profileId);
    assert.equal(recorded.chip8Tickrate, meta.tickrate);
    const {header, frames} = encodeVmReplayToRunFrames(recorded);
    const decoded = decodeRunFramesToVmReplay(header, frames);
    const next = make();
    const result = replayVmRecording({ adapter: next, romBytes, recording: decoded, verifyCheckpoints: true });
    assert.ok(result.ok, result.reason);
    assert.equal(next.getRecords().cart_profile, meta.profileId);
    assert.equal(next.getRecords().tickrate, loaded.tickrate);
    assert.equal(result.finalStateSha256, recorded.finalStateSha256);
    assert.equal(live.load(new Uint8Array(), { profileId: "chip8" }).ok, false);
    assert.equal(live.getReplayRecording().profileId, meta.profileId);
  }
});
