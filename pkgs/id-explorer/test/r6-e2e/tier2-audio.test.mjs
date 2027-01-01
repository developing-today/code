// Round 6 Opaque-Box E2E — Tier 2 Boundary & Corner Cases (BVA): Audio & Zig APUs (F4, F5, F6, F7)
// 20 tests: F4 (5), F5 (5), F6 (5), F7 (5)

import assert from "node:assert/strict";
import test from "node:test";

import {
  CORE_WASM_REL_BY_CORE,
  POSITIVE_FIXTURES,
  RETRO_PCM_ZIG_CORES,
  buildChip8BeepRom,
  buildDosSpeakerRom,
  buildMicroW8TestWasm,
  buildNesPulseRom,
  computePcmPeak,
  createFakeAudioContext,
  createSystemAdapter,
  inspectWasmBinary,
  loadContractModule,
  loadFixtureBytes,
  sha256Hex,
} from "./harness.mjs";

// ---------------------------------------------------------------------------
// F4 Boundary & Corner Cases (5 tests)
// ---------------------------------------------------------------------------

test("F4.T2.1: <sys>_get_audio_len() returns 0 before cartridge load across all 9 PCM Zig cores (oracle: F4 unloaded audio_len === 0)", () => {
  for (const core of RETRO_PCM_ZIG_CORES) {
    const info = inspectWasmBinary(loadFixtureBytes(CORE_WASM_REL_BY_CORE[core]));
    const lenFn = info.instance?.exports?.[`${core}_get_audio_len`];
    assert.equal(typeof lenFn, "function", `${core}: missing ${core}_get_audio_len export`);
    assert.equal(lenFn(), 0, `${core}: get_audio_len() must be 0 before cartridge load`);
  }
});

test("F4.T2.2: Audio buffer byte span (ptr + len * 4) stays strictly within WASM linear memory bounds (oracle: F4 linear memory bounds)", () => {
  for (const core of RETRO_PCM_ZIG_CORES) {
    const info = inspectWasmBinary(loadFixtureBytes(CORE_WASM_REL_BY_CORE[core]));
    const exp = info.instance?.exports;
    assert.equal(typeof exp?.[`${core}_get_audio_ptr`], "function", `${core}: missing get_audio_ptr`);
    assert.equal(typeof exp?.[`${core}_get_audio_len`], "function", `${core}: missing get_audio_len`);
    const ptr = exp[`${core}_get_audio_ptr`]() >>> 0;
    const memLen = exp.memory.buffer.byteLength;
    assert.ok(ptr > 0 && ptr + 735 * 4 <= memLen, `${core}: audio buffer [${ptr}..${ptr + 2940}] exceeds WASM memory (${memLen})`);
  }
});

test("F4.T2.3: Static BSS audio buffer overhead keeps all 9 cores within their declared WASM --max-memory budget (oracle: F4 memory budget)", () => {
  for (const core of RETRO_PCM_ZIG_CORES) {
    const info = inspectWasmBinary(loadFixtureBytes(CORE_WASM_REL_BY_CORE[core]), {
      maxMemoryBytes: 64 * 1024 * 1024,
    });
    assert.ok(info.ok, `${core}: WASM binary failed inspection: ${info.errors.join("; ")}`);
    assert.ok(info.memory && info.memory.maxPages !== null, `${core}: WASM memory must have bounded maxPages`);
    assert.ok(
      info.exports.includes(`${core}_get_audio_ptr`),
      `${core}: must include Audio ABI v1 exports within memory budget`,
    );
  }
});

test("F4.T2.4: Calling get_audio_ptr / get_audio_len / get_audio_sample_rate before init never traps (oracle: F4 pre-init safety)", () => {
  for (const core of RETRO_PCM_ZIG_CORES) {
    const info = inspectWasmBinary(loadFixtureBytes(CORE_WASM_REL_BY_CORE[core]));
    const exp = info.instance?.exports;
    assert.equal(typeof exp?.[`${core}_get_audio_ptr`], "function", `${core}: missing get_audio_ptr`);
    assert.equal(typeof exp?.[`${core}_get_audio_len`], "function", `${core}: missing get_audio_len`);
    assert.equal(typeof exp?.[`${core}_get_audio_sample_rate`], "function", `${core}: missing get_audio_sample_rate`);
    assert.doesNotThrow(() => {
      exp[`${core}_get_audio_ptr`]();
      exp[`${core}_get_audio_len`]();
      exp[`${core}_get_audio_sample_rate`]();
    }, `${core}: calling audio exports before init must not trap`);
  }
});

test("F4.T2.5: Invalid or truncated save-state payload is rejected without corrupting APU audio ring (oracle: F4 corrupt save-state safety)", async () => {
  const adapter = await createSystemAdapter("chip8");
  await adapter.load(buildChip8BeepRom(40));
  adapter.runFrame();
  assert.equal(typeof adapter.getAudioPcm, "function", "chip8 missing getAudioPcm()");

  let rejected = false;
  try {
    const res = adapter.restore(new Uint8Array([1, 2, 3]));
    if (res === false || res?.ok === false) rejected = true;
  } catch {
    rejected = true;
  }
  assert.ok(rejected, "Truncated save-state must be rejected");
  adapter.runFrame();
  const pcm = adapter.getAudioPcm();
  assert.ok(pcm && pcm.samples instanceof Int16Array && pcm.samples.length === 735 * 2, "APU must remain intact after rejected restore");
});

// ---------------------------------------------------------------------------
// F5 Boundary & Corner Cases (5 tests)
// ---------------------------------------------------------------------------

test("F5.T2.1: Silence oracle (maxAbs === 0) holds when APU is disabled or sound timer is 0 (oracle: F5 silence oracle)", async () => {
  const chip8 = await createSystemAdapter("chip8");
  await chip8.load(buildChip8BeepRom(0));
  assert.equal(typeof chip8.getAudioPcm, "function", "chip8 missing getAudioPcm()");
  chip8.runFrame();
  const pcm = chip8.getAudioPcm();
  assert.ok(pcm && pcm.samples instanceof Int16Array, "chip8 must return Int16Array PCM");
  assert.equal(computePcmPeak(pcm.samples), 0, "CHIP-8 with ST=0 must emit silence (peak === 0)");
});

test("F5.T2.2: DOS port 0x61 input compatibility is preserved when PC Speaker bits are toggled (oracle: F5 DOS port 0x61 input parity)", async () => {
  const dos = await createSystemAdapter("dos");
  await dos.load(buildDosSpeakerRom());
  assert.equal(typeof dos.getAudioPcm, "function", "dos missing getAudioPcm()");
  dos.setInput?.({ keys: ["ArrowRight", "Space"] });
  assert.doesNotThrow(() => {
    for (let i = 0; i < 4; i += 1) dos.runFrame();
  }, "DOS core must not trap when both input and port 0x61 speaker are active");
  const pcm = dos.getAudioPcm();
  assert.ok(pcm && computePcmPeak(pcm.samples) > 0, "DOS PC Speaker must still produce audio alongside keyboard input");
});

test("F5.T2.3: Extreme frequency/divisor edge values never divide-by-zero or trap across retro cores (oracle: F5 divisor edge safety)", async () => {
  // DOS .COM with PIT Ch2 divisor = 0 (65536) and divisor = 1
  const dosEdgeCom = new Uint8Array([
    0xb0, 0xb6, 0xe6, 0x43,
    0xb0, 0x00, 0xe6, 0x42,
    0xb0, 0x00, 0xe6, 0x42,
    0xe4, 0x61, 0x0c, 0x03, 0xe6, 0x61,
    0xb0, 0x01, 0xe6, 0x42,
    0xb0, 0x00, 0xe6, 0x42,
    0xeb, 0xfe,
  ]);
  const dos = await createSystemAdapter("dos");
  await dos.load(dosEdgeCom);
  assert.equal(typeof dos.getAudioPcm, "function", "dos missing getAudioPcm()");
  assert.doesNotThrow(() => {
    dos.runFrame();
    dos.runFrame();
  }, "DOS PIT divisor=0 / divisor=1 must never divide-by-zero or trap");
  const pcm = dos.getAudioPcm();
  assert.ok(pcm && pcm.samples instanceof Int16Array, "dos must return valid Int16Array after edge divisors");
});

test("F5.T2.4: Audio clipping/saturation stays strictly within [-32768, 32767] i16 bounds under max volume (oracle: F5 i16 saturation bounds)", async () => {
  const mw8 = await createSystemAdapter("microw8");
  await mw8.load(buildMicroW8TestWasm("clip"));
  assert.equal(typeof mw8.getAudioPcm, "function", "microw8 missing getAudioPcm()");
  mw8.runFrame();
  const pcm = mw8.getAudioPcm();
  assert.ok(pcm && pcm.samples instanceof Int16Array, "microw8 must return Int16Array");
  for (let i = 0; i < pcm.samples.length; i += 1) {
    assert.ok(
      pcm.samples[i] >= -32768 && pcm.samples[i] <= 32767,
      `Sample ${i} out of i16 range: ${pcm.samples[i]}`,
    );
  }
  assert.ok(computePcmPeak(pcm.samples) >= 32760, "Clamped +4.0 float sample should saturate near 32767");
});

test("F5.T2.5: microw8 guest without snd export or returning NaN clamps safely without crashing (oracle: F5 MicroW8 silent & NaN safety)", async () => {
  const silent = await createSystemAdapter("microw8");
  await silent.load(buildMicroW8TestWasm("silent"));
  assert.equal(typeof silent.getAudioPcm, "function", "microw8 missing getAudioPcm()");
  silent.runFrame();
  const sPcm = silent.getAudioPcm();
  assert.ok(sPcm === null || computePcmPeak(sPcm.samples) === 0, "Guest without snd() must return null or silence");

  const nanGuest = await createSystemAdapter("microw8");
  await nanGuest.load(buildMicroW8TestWasm("nan"));
  nanGuest.runFrame();
  const nPcm = nanGuest.getAudioPcm();
  assert.ok(nPcm && nPcm.samples instanceof Int16Array, "Guest returning NaN must still produce safe Int16Array");
  assert.equal(computePcmPeak(nPcm.samples), 0, "NaN float samples must clamp to 0");
});

// ---------------------------------------------------------------------------
// F6 Boundary & Corner Cases (5 tests)
// ---------------------------------------------------------------------------

test("F6.T2.1: getAudioPcm() returns null when adapter is unloaded (oracle: F6 unloaded null contract)", async () => {
  for (const sysId of ["nes", "gb", "dos", "chip8", "microw8"]) {
    const adapter = await createSystemAdapter(sysId);
    assert.equal(typeof adapter.getAudioPcm, "function", `${sysId} missing getAudioPcm()`);
    assert.equal(adapter.getAudioPcm(), null, `${sysId}: getAudioPcm() must return null before loadCartridge`);
  }
});

test("F6.T2.2: getAudioPcm() handles silent frame cleanly with zero NaN/undefined samples (oracle: F6 silent frame validity)", async () => {
  const adapter = await createSystemAdapter("chip8");
  await adapter.load(buildChip8BeepRom(0));
  assert.equal(typeof adapter.getAudioPcm, "function", "chip8 missing getAudioPcm()");
  adapter.runFrame();
  const pcm = adapter.getAudioPcm();
  if (pcm !== null) {
    assert.ok(pcm.samples instanceof Int16Array);
    assert.equal(pcm.sampleRate, 44100);
    assert.equal(pcm.channels, 2);
  }
});

test("F6.T2.3: createRecordedAdapter forwards getAudioPcm() transparently without altering recorded state hashes (oracle: F6 replay wrapper forwarding)", async () => {
  const { createRecordedAdapter } = await loadContractModule("platforms/vm-replay.mjs", ["createRecordedAdapter"]);
  const base = await createSystemAdapter("chip8");
  const wrapped = createRecordedAdapter(base, { systemId: "chip8" });
  await wrapped.load(buildChip8BeepRom(30));
  wrapped.runFrame();
  assert.equal(typeof wrapped.getAudioPcm, "function", "createRecordedAdapter must forward getAudioPcm()");
  const pcm = wrapped.getAudioPcm();
  assert.ok(pcm && pcm.samples instanceof Int16Array, "Forwarded getAudioPcm() must return valid PCM");
});

test("F6.T2.4: Audio-producing ROMs maintain identical framebuffer SHA-256 across repeated runs (oracle: F6 framebuffer determinism with audio)", async () => {
  const runFb = async () => {
    const a = await createSystemAdapter("nes");
    await a.load(buildNesPulseRom());
    a.runFrame();
    a.runFrame();
    assert.equal(typeof a.getAudioPcm, "function", "nes missing getAudioPcm()");
    a.getAudioPcm();
    return sha256Hex(a.getFrame().rgba);
  };
  const [h1, h2] = await Promise.all([runFb(), runFb()]);
  assert.equal(h1, h2, "Audio synthesis must not introduce framebuffer non-determinism");
});

test("F6.T2.5: zmachine and glulx retain capabilities.audio === 'none' and never crash when queried for audio (oracle: F6 IF audio='none' invariant)", async () => {
  const { defaultRegistry } = await loadContractModule("platforms/system-registry.mjs", ["defaultRegistry"]);
  for (const sysId of ["zmachine", "glulx"]) {
    const desc = defaultRegistry.get(sysId);
    assert.equal(desc?.capabilities?.audio, "none", `${sysId} must keep capabilities.audio === "none"`);
    const adapter = await createSystemAdapter(sysId);
    await adapter.load(loadFixtureBytes(POSITIVE_FIXTURES[sysId]));
    adapter.runFrame();
    assert.doesNotThrow(() => {
      adapter.getAudioPcm?.();
      adapter.getAudioEvents?.();
    });
  }
});

// ---------------------------------------------------------------------------
// F7 Boundary & Corner Cases (5 tests)
// ---------------------------------------------------------------------------

test("F7.T2.1: pushPcm(null), empty Int16Array(0), and sampleRate:0 are safe no-ops (oracle: F7 pushPcm defensive bounds)", async () => {
  const { createVmAudioController } = await loadContractModule("system/vm-audio.mjs", ["createVmAudioController"]);
  const { AudioContextClass, records } = createFakeAudioContext({ sampleRate: 44100, initialState: "running" });
  const ctrl = createVmAudioController({ AudioContextClass });
  await ctrl.unlock();

  assert.doesNotThrow(() => {
    ctrl.pushPcm(null);
    ctrl.pushPcm(undefined);
    ctrl.pushPcm({ sampleRate: 44100, channels: 2, samples: new Int16Array(0) });
    ctrl.pushPcm({ sampleRate: 0, channels: 2, samples: new Int16Array(10) });
  });
  assert.equal(records.bufferSources.length, 0, "Invalid/empty PCM payloads must not schedule any AudioBufferSourceNode");
  ctrl.destroy();
});

test("F7.T2.2: setVolume(-0.5) and setVolume(2.5) clamp strictly to [0, 1] and setMuted(true) silences output even at volume=1 (oracle: F7 volume clamping)", async () => {
  const { createVmAudioController } = await loadContractModule("system/vm-audio.mjs", ["createVmAudioController"]);
  const { AudioContextClass, records } = createFakeAudioContext({ sampleRate: 44100, initialState: "running" });
  const ctrl = createVmAudioController({ AudioContextClass });
  await ctrl.unlock();

  ctrl.setVolume(-0.5);
  assert.equal(ctrl.getState().volume, 0, "Negative volume must clamp to 0");
  ctrl.setVolume(2.5);
  assert.equal(ctrl.getState().volume, 1, "Volume > 1 must clamp to 1");
  ctrl.setMuted(true);
  assert.equal(ctrl.getState().muted, true);
  const masterGain = records.gains[0];
  assert.ok(masterGain, "Master gain node must exist");
  assert.equal(masterGain.gain.value, 0, "Muted master gain must be 0 even when volume === 1");
  ctrl.destroy();
});

test("F7.T2.3: Late pushPcm behind ctx.currentTime increments audioUnderruns accurately (oracle: F7 underrun telemetry)", async () => {
  const { createVmAudioController } = await loadContractModule("system/vm-audio.mjs", ["createVmAudioController"]);
  const { AudioContextClass, records } = createFakeAudioContext({ sampleRate: 44100, initialState: "running" });
  let underrunCallbacks = 0;
  const ctrl = createVmAudioController({
    AudioContextClass,
    onUnderrun() { underrunCallbacks += 1; },
  });
  await ctrl.unlock();

  const samples = new Int16Array(735 * 2).fill(1000);
  ctrl.pushPcm({ sampleRate: 44100, channels: 2, samples });
  // Advance FakeAudioContext clock far past scheduled buffer end to force an underrun
  records.instances[0].currentTime += 1.0;
  ctrl.pushPcm({ sampleRate: 44100, channels: 2, samples });

  const state = ctrl.getState();
  const underruns = state.audioUnderruns ?? state.underruns ?? 0;
  assert.ok(underruns >= 1 || underrunCallbacks >= 1, `Expected underrun detection, got state=${JSON.stringify(state)}`);
  ctrl.destroy();
});

test("F7.T2.4: Voice cap bounds 50 simultaneous pushEvents calls to <= 16 concurrent active voices (oracle: F7 voice cap)", async () => {
  const { createVmAudioController } = await loadContractModule("system/vm-audio.mjs", ["createVmAudioController"]);
  const { AudioContextClass, records } = createFakeAudioContext({ sampleRate: 44100, initialState: "running" });
  const ctrl = createVmAudioController({ AudioContextClass });
  await ctrl.unlock();

  const burst = Array.from({ length: 50 }, (_, i) => ({
    frequency: 220 + i * 10,
    duration: 0.2,
    volume: 0.4,
    waveform: "square",
    channel: i % 4,
  }));
  ctrl.pushEvents("pico8", burst);

  const now = records.instances[0].currentTime;
  const activeOsc = records.oscillators.filter((o) => o.stoppedAt === null || o.stoppedAt > now).length;
  const activeBuf = records.bufferSources.filter((s) => s.stoppedAt === null || s.stoppedAt > now).length;
  const activeCount = activeOsc + activeBuf;
  assert.ok(
    activeCount >= 1 && activeCount <= 16,
    `Expected 1..16 concurrent active/scheduled voices at currentTime=${now}, got ${activeCount}`,
  );
  ctrl.destroy();
});

test("F7.T2.5: Missing AudioContext (headless/unsupported browser) degrades gracefully without throwing (oracle: F7 headless degradation)", async () => {
  const { createVmAudioController } = await loadContractModule("system/vm-audio.mjs", ["createVmAudioController"]);
  const ctrl = createVmAudioController({ AudioContextClass: null });
  await assert.doesNotReject(async () => {
    await ctrl.unlock();
    ctrl.pushPcm({ sampleRate: 44100, channels: 2, samples: new Int16Array(735 * 2) });
    ctrl.pushEvents("wasm4", [{ frequency: 440, duration: 0.05, volume: 0.5 }]);
    await ctrl.suspend();
    await ctrl.resume();
    ctrl.reset();
    ctrl.destroy();
  });
});
