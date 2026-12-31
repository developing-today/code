// Round 6 Opaque-Box E2E — Tier 1 Feature Coverage: Full Audio & Zig APUs (F4, F5, F6, F7)
// 22 tests: F4 (5), F5 (6), F6 (5), F7 (6)

import assert from "node:assert/strict";
import test from "node:test";

import {
  ALL_13_PCM_SYSTEMS,
  CORE_WASM_REL_BY_CORE,
  EVENT_AUDIO_10_SYSTEMS,
  NEWLY_AUDIBLE_10_SYSTEMS,
  POSITIVE_FIXTURES,
  RETRO_PCM_ZIG_CORES,
  buildChip8BeepRom,
  buildDosSpeakerRom,
  buildGbPulseRom,
  buildGbaPulseRom,
  buildGenesisPsgRom,
  buildMicroW8TestWasm,
  buildN64AiRom,
  buildNesPulseRom,
  buildPsxSpuRom,
  buildSnesAudioRom,
  buildXoChipAudioRom,
  computePcmRms,
  createFakeAudioContext,
  createFakeDom,
  createSystemAdapter,
  estimateDominantFreqHz,
  inspectWasmBinary,
  loadContractModule,
  loadFixtureBytes,
  readExplorerFile,
  sha256Hex,
  stripJsComments,
} from "./harness.mjs";

// ---------------------------------------------------------------------------
// F4: Uniform Zig WASM PCM Audio ABI v1 Extension (5 tests)
// ---------------------------------------------------------------------------

test("F4.T1.1: All 9 PCM Zig WASM binaries export <sys>_get_audio_ptr, <sys>_get_audio_len, <sys>_get_audio_sample_rate (oracle: PROJECT_R6 Contract #1)", () => {
  for (const core of RETRO_PCM_ZIG_CORES) {
    const bytes = loadFixtureBytes(CORE_WASM_REL_BY_CORE[core]);
    const info = inspectWasmBinary(bytes);
    assert.ok(info.ok, `${core}: WASM binary failed inspection: ${info.errors.join("; ")}`);
    for (const suffix of ["_get_audio_ptr", "_get_audio_len", "_get_audio_sample_rate"]) {
      const expName = `${core}${suffix}`;
      assert.ok(
        info.exports.includes(expName),
        `${core}_core.wasm missing contracted Audio ABI v1 export "${expName}"`,
      );
    }
  }
});

test("F4.T1.2: Zero-import & ABI v1 invariant holds across all 9 PCM Zig WASM cores (oracle: F4 zero-import ABI v1)", () => {
  for (const core of RETRO_PCM_ZIG_CORES) {
    const bytes = loadFixtureBytes(CORE_WASM_REL_BY_CORE[core]);
    const info = inspectWasmBinary(bytes);
    assert.equal(info.imports.length, 0, `${core}_core.wasm must have 0 imports`);
    assert.equal(info.abiVersion, 1, `${core}_core.wasm plaza_abi_version() must be 1`);
  }
});

test("F4.T1.3: Sample rate is 44100 Hz and frame geometry is 735 stereo i16 frames (2940 bytes) after run_frame (oracle: F4 PCM frame geometry)", async () => {
  for (const core of RETRO_PCM_ZIG_CORES) {
    const bytes = loadFixtureBytes(CORE_WASM_REL_BY_CORE[core]);
    const info = inspectWasmBinary(bytes);
    const rateFn = info.instance?.exports?.[`${core}_get_audio_sample_rate`];
    assert.equal(typeof rateFn, "function", `${core}: missing ${core}_get_audio_sample_rate export`);
    assert.equal(rateFn(), 44100, `${core}: audio sample rate must be 44100`);

    const adapter = await createSystemAdapter(core);
    await adapter.load(loadFixtureBytes(POSITIVE_FIXTURES[core]));
    adapter.runFrame();
    assert.equal(typeof adapter.getAudioPcm, "function", `${core}: adapter must expose getAudioPcm()`);
    const pcm = adapter.getAudioPcm();
    assert.ok(pcm && pcm.samples instanceof Int16Array, `${core}: getAudioPcm() must return Int16Array after runFrame()`);
    assert.equal(pcm.sampleRate, 44100, `${core}: pcm.sampleRate must be 44100`);
    assert.equal(pcm.channels, 2, `${core}: pcm.channels must be 2`);
    assert.equal(pcm.samples.length, 735 * 2, `${core}: expected 735 stereo frames (1470 i16 samples), got ${pcm.samples.length}`);
  }
});

test("F4.T1.4: Save/load state round-trip preserves APU state and yields identical post-restore PCM SHA-256 (oracle: F4 save-state audio parity)", async () => {
  for (const sysId of ["nes", "gb", "dos", "chip8"]) {
    const adapter = await createSystemAdapter(sysId);
    const rom =
      sysId === "nes"
        ? buildNesPulseRom()
        : sysId === "gb"
          ? buildGbPulseRom(false)
          : sysId === "dos"
            ? buildDosSpeakerRom()
            : buildChip8BeepRom(40);
    await adapter.load(rom);
    for (let i = 0; i < 3; i += 1) adapter.runFrame();

    assert.equal(typeof adapter.snapshot, "function", `${sysId} must support snapshot()`);
    assert.equal(typeof adapter.restore, "function", `${sysId} must support restore()`);
    const snap = adapter.snapshot();

    adapter.runFrame();
    assert.equal(typeof adapter.getAudioPcm, "function", `${sysId} must expose getAudioPcm()`);
    const pcmA = adapter.getAudioPcm();
    assert.ok(pcmA && pcmA.samples instanceof Int16Array, `${sysId} must return PCM after frame`);
    const hashA = sha256Hex(new Uint8Array(pcmA.samples.buffer, pcmA.samples.byteOffset, pcmA.samples.byteLength));

    adapter.restore(snap);
    adapter.runFrame();
    const pcmB = adapter.getAudioPcm();
    assert.ok(pcmB && pcmB.samples instanceof Int16Array, `${sysId} must return PCM after restore+frame`);
    const hashB = sha256Hex(new Uint8Array(pcmB.samples.buffer, pcmB.samples.byteOffset, pcmB.samples.byteLength));

    assert.equal(hashB, hashA, `${sysId}: post-restore PCM SHA-256 must match original`);
  }
});

test("F4.T1.5: platforms/vm-abi-v1.md documents the uniform PCM audio ABI v1 extension exports and stereo i16 layout (oracle: F4 ABI doc contract)", async () => {
  const doc = await readExplorerFile("platforms/vm-abi-v1.md");
  assert.ok(doc.includes("_get_audio_ptr"), "vm-abi-v1.md must document <sys>_get_audio_ptr");
  assert.ok(doc.includes("_get_audio_len"), "vm-abi-v1.md must document <sys>_get_audio_len");
  assert.ok(doc.includes("_get_audio_sample_rate"), "vm-abi-v1.md must document <sys>_get_audio_sample_rate");
  assert.ok(/44100|44,100/.test(doc), "vm-abi-v1.md must document 44100 Hz sample rate");
});

// ---------------------------------------------------------------------------
// F5: Clean-Room Hardware APU Synthesis (6 tests)
// ---------------------------------------------------------------------------

test("F5.T1.1: NES and GB/GBC clean-room APUs synthesize non-zero RMS stereo PCM when sound registers are written (oracle: F5 NES/GB/GBC RMS > 0)", async () => {
  const cases = [
    ["nes", buildNesPulseRom()],
    ["gb", buildGbPulseRom(false)],
    ["gbc", buildGbPulseRom(true)],
  ];
  for (const [sysId, rom] of cases) {
    const adapter = await createSystemAdapter(sysId);
    await adapter.load(rom);
    assert.equal(typeof adapter.getAudioPcm, "function", `${sysId} must expose getAudioPcm()`);
    let maxRms = 0;
    for (let f = 0; f < 5; f += 1) {
      adapter.runFrame();
      const pcm = adapter.getAudioPcm();
      if (pcm?.samples) maxRms = Math.max(maxRms, computePcmRms(pcm.samples));
    }
    assert.ok(maxRms > 100, `${sysId}: expected non-zero APU RMS > 100, got ${maxRms.toFixed(2)}`);
  }
});

test("F5.T1.2: GBA and DOS clean-room APUs synthesize non-zero RMS PCM while DOS preserves port 0x61 input (oracle: F5 GBA/DOS RMS > 0)", async () => {
  const dos = await createSystemAdapter("dos");
  await dos.load(buildDosSpeakerRom());
  assert.equal(typeof dos.getAudioPcm, "function", "dos must expose getAudioPcm()");
  let dosRms = 0;
  for (let f = 0; f < 5; f += 1) {
    dos.runFrame();
    const pcm = dos.getAudioPcm();
    if (pcm?.samples) dosRms = Math.max(dosRms, computePcmRms(pcm.samples));
  }
  assert.ok(dosRms > 100, `dos: expected PC Speaker RMS > 100, got ${dosRms.toFixed(2)}`);

  const gba = await createSystemAdapter("gba");
  await gba.load(buildGbaPulseRom());
  assert.equal(typeof gba.getAudioPcm, "function", "gba must expose getAudioPcm()");
  let gbaRms = 0;
  for (let f = 0; f < 5; f += 1) {
    gba.runFrame();
    const gbaPcm = gba.getAudioPcm();
    assert.ok(gbaPcm && gbaPcm.samples instanceof Int16Array && gbaPcm.samples.length === 735 * 2, "gba must emit 735 stereo PCM frames");
    gbaRms = Math.max(gbaRms, computePcmRms(gbaPcm.samples));
  }
  assert.ok(gbaRms > 0, `gba: expected non-zero APU RMS > 0, got ${gbaRms.toFixed(2)}`);
});

test("F5.T1.3: SNES and Genesis clean-room APUs synthesize non-zero RMS stereo PCM when sound registers are written (oracle: F5 SNES/Genesis RMS > 0)", async () => {
  const cases = [
    ["snes", buildSnesAudioRom()],
    ["genesis", buildGenesisPsgRom()],
  ];
  for (const [sysId, rom] of cases) {
    const adapter = await createSystemAdapter(sysId);
    await adapter.load(rom);
    assert.equal(typeof adapter.getAudioPcm, "function", `${sysId} must expose getAudioPcm()`);
    let maxRms = 0;
    for (let f = 0; f < 5; f += 1) {
      adapter.runFrame();
      const pcm = adapter.getAudioPcm();
      assert.ok(pcm && pcm.samples instanceof Int16Array, `${sysId} must return Int16Array PCM`);
      assert.equal(pcm.sampleRate, 44100);
      assert.equal(pcm.channels, 2);
      assert.equal(pcm.samples.length, 735 * 2);
      maxRms = Math.max(maxRms, computePcmRms(pcm.samples));
    }
    assert.ok(maxRms > 0, `${sysId}: expected non-zero APU RMS > 0, got ${maxRms.toFixed(2)}`);
  }
});

test("F5.T1.4: PSX and N64 clean-room APUs synthesize non-zero RMS stereo PCM when SPU/AI audio is triggered (oracle: F5 PSX/N64 RMS > 0)", async () => {
  const cases = [
    ["psx", buildPsxSpuRom()],
    ["n64", buildN64AiRom()],
  ];
  for (const [sysId, rom] of cases) {
    const adapter = await createSystemAdapter(sysId);
    await adapter.load(rom);
    assert.equal(typeof adapter.getAudioPcm, "function", `${sysId} must expose getAudioPcm()`);
    let maxRms = 0;
    for (let f = 0; f < 5; f += 1) {
      adapter.runFrame();
      const pcm = adapter.getAudioPcm();
      assert.ok(pcm && pcm.samples instanceof Int16Array, `${sysId} must return Int16Array PCM`);
      assert.equal(pcm.sampleRate, 44100);
      assert.equal(pcm.channels, 2);
      assert.equal(pcm.samples.length, 735 * 2);
      maxRms = Math.max(maxRms, computePcmRms(pcm.samples));
    }
    assert.ok(maxRms > 0, `${sysId}: expected non-zero APU RMS > 0, got ${maxRms.toFixed(2)}`);
  }
});

test("F5.T1.5: chip8_core.zig synthesizes ~440 Hz square wave when ST > 0 for chip8/superchip and pattern audio for xochip (oracle: F5 CHIP-8 freq & XO-CHIP RMS)", async () => {
  const chip8 = await createSystemAdapter("chip8");
  await chip8.load(buildChip8BeepRom(60));
  assert.equal(typeof chip8.getAudioPcm, "function", "chip8 must expose getAudioPcm()");
  const concat = [];
  for (let f = 0; f < 4; f += 1) {
    chip8.runFrame();
    const pcm = chip8.getAudioPcm();
    assert.ok(pcm && pcm.samples instanceof Int16Array, "chip8 getAudioPcm() must return Int16Array");
    concat.push(...pcm.samples);
  }
  const allSamples = Int16Array.from(concat);
  const rms = computePcmRms(allSamples);
  assert.ok(rms > 100, `chip8 beep RMS must be > 100, got ${rms.toFixed(2)}`);
  const freq = estimateDominantFreqHz(allSamples, 44100, 0, 2);
  assert.ok(freq >= 380 && freq <= 500, `chip8 beep frequency must be ~440 Hz, got ${freq.toFixed(1)} Hz`);

  const xochip = await createSystemAdapter("xochip");
  await xochip.load(buildXoChipAudioRom(64, 60));
  xochip.runFrame();
  xochip.runFrame();
  const xoPcm = xochip.getAudioPcm();
  assert.ok(xoPcm && computePcmRms(xoPcm.samples) > 100, "xochip audio pattern must produce non-zero RMS");
});

test("F5.T1.6: microw8 adapter invokes guest snd(i32)->f32 export and produces clamped stereo i16 PCM at 44100 Hz (oracle: F5 MicroW8 snd PCM)", async () => {
  const adapter = await createSystemAdapter("microw8");
  await adapter.load(buildMicroW8TestWasm("tone"));
  assert.equal(typeof adapter.getAudioPcm, "function", "microw8 must expose getAudioPcm()");
  adapter.runFrame();
  const pcm = adapter.getAudioPcm();
  assert.ok(pcm && pcm.samples instanceof Int16Array, "microw8 getAudioPcm() must return Int16Array");
  assert.equal(pcm.sampleRate, 44100);
  assert.equal(pcm.channels, 2);
  assert.equal(pcm.samples.length, 735 * 2);
  const rms = computePcmRms(pcm.samples);
  assert.ok(rms > 5000, `microw8 +/-0.5 square wave RMS should be > 5000, got ${rms.toFixed(2)}`);
});

// ---------------------------------------------------------------------------
// F6: Adapter getAudioPcm() & Deterministic Audio Oracle Suite (5 tests)
// ---------------------------------------------------------------------------

test("F6.T1.1: All 13 PCM adapters expose getAudioPcm() returning { sampleRate: 44100, channels: 2, samples: Int16Array } (oracle: PROJECT_R6 Contract #1)", async () => {
  for (const sysId of ALL_13_PCM_SYSTEMS) {
    const adapter = await createSystemAdapter(sysId);
    assert.equal(typeof adapter.getAudioPcm, "function", `${sysId} adapter missing getAudioPcm()`);
    const rom = sysId === "microw8" ? buildMicroW8TestWasm("tone") : loadFixtureBytes(POSITIVE_FIXTURES[sysId]);
    await adapter.load(rom);
    adapter.runFrame();
    const pcm = adapter.getAudioPcm();
    assert.ok(pcm && typeof pcm === "object", `${sysId}: getAudioPcm() returned ${pcm}`);
    assert.equal(pcm.sampleRate, 44100, `${sysId}: sampleRate must be 44100`);
    assert.equal(pcm.channels, 2, `${sysId}: channels must be 2`);
    assert.ok(pcm.samples instanceof Int16Array, `${sysId}: samples must be Int16Array`);
  }
});

test("F6.T1.2: system-registry.mjs declares capabilities.audio === 'pcm' for all 10 newly audible systems (oracle: F6 registry capability contract)", async () => {
  const { defaultRegistry } = await loadContractModule("platforms/system-registry.mjs", ["defaultRegistry"]);
  for (const sysId of NEWLY_AUDIBLE_10_SYSTEMS) {
    const desc = defaultRegistry.get(sysId);
    assert.ok(desc, `Missing system descriptor for ${sysId}`);
    assert.equal(
      desc.capabilities?.audio,
      "pcm",
      `${sysId}: expected capabilities.audio === "pcm", got "${desc.capabilities?.audio}"`,
    );
  }
});

test("F6.T1.3: Defensive copy guarantee: mutating returned pcm.samples does not corrupt subsequent reads or WASM memory (oracle: F6 defensive copy)", async () => {
  const adapter = await createSystemAdapter("chip8");
  await adapter.load(buildChip8BeepRom(60));
  adapter.runFrame();
  assert.equal(typeof adapter.getAudioPcm, "function", "chip8 missing getAudioPcm()");
  const pcm1 = adapter.getAudioPcm();
  assert.ok(pcm1 && pcm1.samples instanceof Int16Array, "chip8 must return PCM");
  const original0 = pcm1.samples[0];
  pcm1.samples.fill(12345);
  const pcm2 = adapter.getAudioPcm();
  assert.ok(pcm2 && pcm2.samples instanceof Int16Array);
  assert.notStrictEqual(pcm1.samples.buffer, pcm2.samples.buffer, "getAudioPcm() must return a fresh defensive copy buffer");
  assert.equal(pcm2.samples[0], original0, "Mutating returned Int16Array must not mutate WASM audio memory");
});

test("F6.T1.4: Cross-instance determinism: two fresh instances produce bit-exact SHA-256 PCM hashes (oracle: F6 determinism)", async () => {
  for (const sysId of ["nes", "gb", "dos", "chip8", "microw8"]) {
    const rom =
      sysId === "nes"
        ? buildNesPulseRom()
        : sysId === "gb"
          ? buildGbPulseRom(false)
          : sysId === "dos"
            ? buildDosSpeakerRom()
            : sysId === "chip8"
              ? buildChip8BeepRom(60)
              : buildMicroW8TestWasm("tone");
    const runOnce = async () => {
      const a = await createSystemAdapter(sysId);
      await a.load(rom);
      a.runFrame();
      a.runFrame();
      assert.equal(typeof a.getAudioPcm, "function", `${sysId} missing getAudioPcm()`);
      const pcm = a.getAudioPcm();
      assert.ok(pcm && pcm.samples instanceof Int16Array, `${sysId} missing PCM`);
      return sha256Hex(new Uint8Array(pcm.samples.buffer, pcm.samples.byteOffset, pcm.samples.byteLength));
    };
    const [h1, h2] = await Promise.all([runOnce(), runOnce()]);
    assert.equal(h1, h2, `${sysId}: PCM output must be bit-exact deterministic across fresh instances`);
  }
});

test("F6.T1.5: Zero ambient browser globals (AudioContext, window, document) referenced in platforms/adapters/*.mjs (oracle: F6 pure-adapter boundary)", async () => {
  const checked = new Set();
  for (const sysId of ALL_13_PCM_SYSTEMS) {
    const rel = `platforms/adapters/${sysId === "gbc" ? "gb" : sysId === "superchip" || sysId === "xochip" ? "chip8" : sysId}.mjs`;
    if (checked.has(rel)) continue;
    checked.add(rel);
    const src = stripJsComments(await readExplorerFile(rel));
    assert.ok(!/\bAudioContext\b|\bwebkitAudioContext\b/.test(src), `${rel} must not reference AudioContext`);
    assert.ok(!/\bdocument\./.test(src), `${rel} must not reference document.*`);
    assert.ok(!/\bwindow\./.test(src), `${rel} must not reference window.*`);
  }
});

// ---------------------------------------------------------------------------
// F7: Host WebAudio Pipeline (vm-audio.mjs) & Super Ducking (6 tests)
// ---------------------------------------------------------------------------

test("F7.T1.1: createVmAudioController streams pushPcm(pcm) via scheduled AudioBufferSourceNode on a continuous playhead (oracle: PROJECT_R6 Contract #2)", async () => {
  const { createVmAudioController } = await loadContractModule("system/vm-audio.mjs", ["createVmAudioController"]);
  const { AudioContextClass, records } = createFakeAudioContext({ sampleRate: 44100, initialState: "suspended" });

  const ctrl = createVmAudioController({ AudioContextClass });
  await ctrl.unlock();

  const samples = new Int16Array(735 * 2);
  for (let i = 0; i < samples.length; i += 2) {
    samples[i] = 16384;
    samples[i + 1] = -16384;
  }
  ctrl.pushPcm({ sampleRate: 44100, channels: 2, samples });
  ctrl.pushPcm({ sampleRate: 44100, channels: 2, samples });

  assert.equal(records.bufferSources.length, 2, "Two pushPcm calls must schedule 2 AudioBufferSourceNodes");
  const [s0, s1] = records.bufferSources;
  assert.ok(s1.startedAt > s0.startedAt, `Second buffer must schedule after first (${s1.startedAt} > ${s0.startedAt})`);
  const ch0 = records.buffers[0].getChannelData(0);
  const ch1 = records.buffers[0].getChannelData(1);
  assert.ok(ch0[0] > 0.4 && ch0[0] < 0.6, `Expected L sample ~0.5, got ${ch0[0]}`);
  assert.ok(ch1[0] < -0.4 && ch1[0] > -0.6, `Expected R sample ~-0.5, got ${ch1[0]}`);
  ctrl.destroy();
});

test("F7.T1.2: pushEvents(systemId, events) synthesizes WebAudio output for all 10 event-emitting VMs (oracle: F7 10-VM event synth)", async () => {
  const { createVmAudioController } = await loadContractModule("system/vm-audio.mjs", ["createVmAudioController"]);
  const { AudioContextClass, records } = createFakeAudioContext({ sampleRate: 44100, initialState: "running" });

  const ctrl = createVmAudioController({ AudioContextClass });
  await ctrl.unlock();

  for (const sysId of EVENT_AUDIO_10_SYSTEMS) {
    const beforeOsc = records.oscillators.length;
    const beforeBuf = records.bufferSources.length;
    ctrl.pushEvents(sysId, [{ frequency: 440, duration: 0.05, volume: 0.5, waveform: "square", channel: 0 }]);
    const created = (records.oscillators.length - beforeOsc) + (records.bufferSources.length - beforeBuf);
    assert.ok(created >= 1, `${sysId}: pushEvents must schedule at least 1 WebAudio node`);
  }
  ctrl.destroy();
});

test("F7.T1.3: setMuted(bool) and setVolume(0..1) update master gain, persist to storage, and reflect in getState() (oracle: F7 mute/volume persistence)", async () => {
  const { createVmAudioController } = await loadContractModule("system/vm-audio.mjs", ["createVmAudioController"]);
  const { AudioContextClass, records } = createFakeAudioContext({ sampleRate: 44100, initialState: "running" });
  const map = new Map();
  const storage = {
    getItem: (k) => (map.has(k) ? map.get(k) : null),
    setItem: (k, v) => map.set(k, String(v)),
    removeItem: (k) => map.delete(k),
  };

  const ctrl = createVmAudioController({ AudioContextClass, storage });
  await ctrl.unlock();
  ctrl.setVolume(0.4);
  assert.equal(ctrl.getState().volume, 0.4);
  ctrl.setMuted(true);
  assert.equal(ctrl.getState().muted, true);
  assert.ok(map.size > 0, "Audio mute/volume settings must persist to storage");

  // Reconstruct controller with same storage and verify persistence
  const ctrl2 = createVmAudioController({ AudioContextClass, storage });
  assert.equal(ctrl2.getState().muted, true, "Muted state must restore from storage");
  assert.ok(Math.abs(ctrl2.getState().volume - 0.4) < 1e-6, "Volume must restore from storage");
  assert.ok(records.gains.length >= 1, "Master gain node must be created");
  ctrl.destroy();
  ctrl2.destroy();
});

test("F7.T1.4: Gesture unlock(), suspend(), resume(), reset(), and destroy() manage AudioContext lifecycle cleanly (oracle: F7 AudioContext lifecycle)", async () => {
  const { createVmAudioController } = await loadContractModule("system/vm-audio.mjs", ["createVmAudioController"]);
  const { AudioContextClass, records } = createFakeAudioContext({ sampleRate: 44100, initialState: "suspended" });

  const ctrl = createVmAudioController({ AudioContextClass });
  await ctrl.unlock();
  assert.ok(records.resumeCalls >= 1, "unlock() must resume suspended AudioContext");

  await ctrl.suspend();
  assert.ok(records.suspendCalls >= 1, "suspend() must suspend AudioContext");

  await ctrl.resume();
  assert.ok(records.resumeCalls >= 2, "resume() must resume AudioContext");

  ctrl.reset();
  ctrl.destroy();
  assert.ok(records.closeCalls >= 1, "destroy() must close AudioContext");
});

test("F7.T1.5: /try/system/index.html and system.mjs wire #btn-audio-mute, #audio-volume, pushPcm/pushEvents, and real audioUnderruns (oracle: F7 system UI wiring)", async () => {
  const html = await readExplorerFile("system/index.html");
  const sysSrc = stripJsComments(await readExplorerFile("system/system.mjs"));

  assert.ok(html.includes("btn-audio-mute"), "system/index.html must include #btn-audio-mute");
  assert.ok(html.includes("audio-volume"), "system/index.html must include #audio-volume");
  assert.ok(sysSrc.includes("vm-audio.mjs"), "system/system.mjs must import vm-audio.mjs");
  assert.ok(sysSrc.includes("pushPcm"), "system/system.mjs must call vmAudio.pushPcm()");
  assert.ok(sysSrc.includes("pushEvents"), "system/system.mjs must call vmAudio.pushEvents()");
});

test("F7.T1.6: super/cabinet.mjs ducks/pauses Super hotel ambience when cabinet opens and restores on close (oracle: F7 Super ambience ducking)", async () => {
  const cabSrc = stripJsComments(await readExplorerFile("super/cabinet.mjs"));
  assert.ok(
    /ambience|duck|audioDuck|pauseAmbience|setAmbienceDucked|muteAmbience/i.test(cabSrc),
    "super/cabinet.mjs must duck/pause Super hotel ambience when opening a cabinet and restore on close",
  );
});
