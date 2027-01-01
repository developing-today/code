// Unit tests for pkgs/id-explorer/system/vm-audio.mjs.
// Oracle: verifies PCM streaming (i16->float conversion, playhead scheduling, drift clamp,
// underrun counting + callback), structured event synthesis for ALL 10 event-emitting VMs,
// high-water ring deduplication, max-16 concurrent voice cap, gesture unlock lifecycle,
// localStorage persistence (id.vm.audio.v1 + id.launchpad.audio.v1 fallback), and
// suspend/resume/reset/destroy cleanup using a deterministic fake AudioContext.

import test from "node:test";
import assert from "node:assert/strict";
import {
  createVmAudioController,
  LAUNCHPAD_AUDIO_STORAGE_KEY,
  MAX_CONCURRENT_VOICES,
  midiToHz,
  parseZztMml,
  VM_AUDIO_STORAGE_KEY,
} from "./vm-audio.mjs";

function createFakeStorage(initial = {}) {
  const map = new Map(Object.entries(initial));
  return {
    getItem(k) {
      return map.has(k) ? map.get(k) : null;
    },
    setItem(k, v) {
      map.set(k, String(v));
    },
    removeItem(k) {
      map.delete(k);
    },
    dump() {
      return Object.fromEntries(map.entries());
    },
  };
}

function createFakeAudioContextClass() {
  const instances = [];

  function makeParam(initial = 0) {
    return {
      value: initial,
      events: [],
      setValueAtTime(v, t) {
        this.value = v;
        this.events.push({ op: "set", v, t });
      },
      linearRampToValueAtTime(v, t) {
        this.value = v;
        this.events.push({ op: "ramp", v, t });
      },
      setTargetAtTime(v, t) {
        this.value = v;
        this.events.push({ op: "target", v, t });
      },
    };
  }

  class FakeAudioContext {
    constructor() {
      this.state = "suspended";
      this.sampleRate = 44100;
      this.currentTime = 1.0;
      this.destination = { kind: "destination" };
      this.gains = [];
      this.oscillators = [];
      this.bufferSources = [];
      this.panners = [];
      this.buffers = [];
      this.suspendCalls = 0;
      this.resumeCalls = 0;
      this.closeCalls = 0;
      instances.push(this);
    }

    createGain() {
      const node = {
        kind: "gain",
        gain: makeParam(1),
        connectedTo: [],
        disconnected: false,
        connect(dest) {
          this.connectedTo.push(dest);
        },
        disconnect() {
          this.disconnected = true;
        },
      };
      this.gains.push(node);
      return node;
    }

    createStereoPanner() {
      const node = {
        kind: "panner",
        pan: makeParam(0),
        connectedTo: [],
        disconnected: false,
        connect(dest) {
          this.connectedTo.push(dest);
        },
        disconnect() {
          this.disconnected = true;
        },
      };
      this.panners.push(node);
      return node;
    }

    createBuffer(channels, length, sampleRate) {
      const data = Array.from({ length: channels }, () => new Float32Array(length));
      const buf = {
        numberOfChannels: channels,
        length,
        sampleRate,
        getChannelData(c) {
          return data[c];
        },
      };
      this.buffers.push(buf);
      return buf;
    }

    createBufferSource() {
      const node = {
        kind: "bufferSource",
        buffer: null,
        loop: false,
        playbackRate: makeParam(1),
        startedAt: null,
        stoppedAt: null,
        stopped: false,
        disconnected: false,
        onended: null,
        connectedTo: [],
        connect(dest) {
          this.connectedTo.push(dest);
        },
        disconnect() {
          this.disconnected = true;
        },
        start(when = 0) {
          this.startedAt = when;
        },
        stop(when) {
          this.stopped = true;
          this.stoppedAt = when;
        },
      };
      this.bufferSources.push(node);
      return node;
    }

    createOscillator() {
      const node = {
        kind: "oscillator",
        type: "sine",
        frequency: makeParam(440),
        startedAt: null,
        stoppedAt: null,
        stopped: false,
        disconnected: false,
        onended: null,
        connectedTo: [],
        connect(dest) {
          this.connectedTo.push(dest);
        },
        disconnect() {
          this.disconnected = true;
        },
        start(when = 0) {
          this.startedAt = when;
        },
        stop(when) {
          this.stopped = true;
          this.stoppedAt = when;
        },
      };
      this.oscillators.push(node);
      return node;
    }

    resume() {
      this.resumeCalls += 1;
      this.state = "running";
      return Promise.resolve();
    }

    suspend() {
      this.suspendCalls += 1;
      this.state = "suspended";
      return Promise.resolve();
    }

    close() {
      this.closeCalls += 1;
      this.state = "closed";
      return Promise.resolve();
    }
  }

  return { FakeAudioContext, instances };
}

test("oracle: gesture unlock stays lazy before unlock() and schedules PCM with i16->float conversion, playhead advancement, drift clamp, and underruns", () => {
  const { FakeAudioContext, instances } = createFakeAudioContextClass();
  const storage = createFakeStorage();
  const underrunLog = [];
  const audio = createVmAudioController({
    AudioContextClass: FakeAudioContext,
    storage,
    onUnderrun: (count) => underrunLog.push(count),
  });

  // Before unlock(), pushing PCM or events must NOT instantiate AudioContext.
  const samples = new Int16Array([32767, -32768, 16384, -16384]);
  assert.equal(audio.pushPcm({ sampleRate: 44100, channels: 2, samples }), false);
  assert.equal(instances.length, 0);
  assert.equal(audio.getState().unlocked, false);

  // Unlock lazily creates AudioContext and resumes it.
  assert.equal(audio.unlock(), true);
  assert.equal(instances.length, 1);
  const ctx = instances[0];
  assert.equal(ctx.state, "running");
  assert.equal(audio.getState().unlocked, true);

  // First PCM frame schedules at currentTime + 0.025 and converts stereo i16 accurately.
  const frame735 = new Int16Array(735 * 2);
  frame735[0] = 32767;
  frame735[1] = -32768;
  assert.equal(audio.pushPcm({ sampleRate: 44100, channels: 2, samples: frame735 }), true);
  assert.equal(ctx.bufferSources.length, 1);
  const src0 = ctx.bufferSources[0];
  assert.ok(Math.abs(src0.startedAt - 1.025) < 1e-6);
  assert.ok(Math.abs(src0.buffer.getChannelData(0)[0] - 1.0) < 1e-4);
  assert.ok(Math.abs(src0.buffer.getChannelData(1)[0] - -1.0) < 1e-4);
  assert.equal(audio.getState().pcmFramesScheduled, 735);
  assert.equal(audio.getState().audioUnderruns, 0);

  // Second consecutive frame advances continuously from previous end time (~1.025 + 1/60).
  assert.equal(audio.pushPcm({ sampleRate: 44100, channels: 2, samples: frame735 }), true);
  const src1 = ctx.bufferSources[1];
  assert.ok(Math.abs(src1.startedAt - (1.025 + 735 / 44100)) < 1e-6);

  // Pushing 12 frames without advancing currentTime hits the +0.15s drift clamp.
  for (let i = 0; i < 12; i++) {
    audio.pushPcm({ sampleRate: 44100, channels: 2, samples: frame735 });
  }
  for (const s of ctx.bufferSources) {
    assert.ok(
      s.startedAt <= ctx.currentTime + 0.15 + 1e-6,
      `scheduled startTime ${s.startedAt} exceeded drift clamp ${ctx.currentTime + 0.15}`,
    );
  }

  // Advance currentTime far past playhead -> triggers real underrun + callback.
  ctx.currentTime = 5.0;
  assert.equal(audio.pushPcm({ sampleRate: 44100, channels: 2, samples: frame735 }), true);
  assert.equal(audio.getState().audioUnderruns, 1);
  assert.deepEqual(underrunLog, [1]);

  // Empty / null PCM is safely ignored.
  assert.equal(audio.pushPcm(null), false);
  assert.equal(audio.pushPcm({ sampleRate: 44100, channels: 2, samples: new Int16Array(0) }), false);
});

test("oracle: structured event synthesis decodes ALL 10 event-emitting VMs and deduplicates ring arrays via high-water cursor", () => {
  const { FakeAudioContext, instances } = createFakeAudioContextClass();
  const audio = createVmAudioController({
    AudioContextClass: FakeAudioContext,
    storage: createFakeStorage(),
  });
  audio.unlock();
  const ctx = instances[0];

  const cases = [
    ["wasm4", [{ frame: 1, freq1: 262, freq2: 523, duration: (2 << 24) | (4 << 16) | (6 << 8) | 12, volume: (80 << 8) | 50, channel: 0, mode: 1, pan: 1 }]],
    ["uxn", [{ frameCount: 2, channel: 0, pitch: 69, adsr: 0x1242, length: 64, addr: 0x100, volume: 0xf4 }]],
    ["tic80", [{ kind: "sfx", id: 3, note: 48, duration: 15, channel: 0, volume: 12, speed: 0, frame: 3, muted: true }]],
    ["pico8", [{ kind: "sfx", n: 4, channel: 1, offset: 0, length: 8, frame: 4, muted: true }]],
    ["liko12", [{ kind: "sfx", id: 5, frame: 5, muted: true }]],
    ["pyxel", [{ kind: "play", channel: 2, sound: 6, frame: 6, muted: true }]],
    ["lowres-nx", [{ kind: "play", voice: 0, pitch: 64, frame: 7, muted: true }]],
    ["vircon32", [{ frame: 8, channel: 0, soundId: 7, volume: 85 }]],
    ["zzt", [{ tick: 9, mml: "t+cdef#x0" }]],
    ["makecode-arcade", [{ frame: 10, freq: 440, durationMs: 120 }]],
  ];

  for (const [systemId, events] of cases) {
    audio.reset();
    ctx.currentTime += 1.0;
    const beforeOsc = ctx.oscillators.length;
    const beforeNoise = ctx.bufferSources.length;

    const played = audio.pushEvents(systemId, events);
    assert.ok(played >= 1, `${systemId} must synthesize at least 1 voice`);
    assert.ok(
      ctx.oscillators.length > beforeOsc || ctx.bufferSources.length > beforeNoise,
      `${systemId} must create WebAudio source node`,
    );

    // Pushing the exact same ring array on the next frame must NOT replay already-played events.
    const replayCount = audio.pushEvents(systemId, events);
    assert.equal(replayCount, 0, `${systemId} must not replay identical event ring`);
  }

  // Verify ZZT MML parser directly.
  const zztParsed = parseZztMml("q+c#x0");
  assert.equal(zztParsed.length, 3);
  assert.ok(Math.abs(zztParsed[0].freq - midiToHz(61)) < 0.5);
  assert.equal(zztParsed[1].isRest, true);
  assert.equal(zztParsed[2].isNoise, true);

  // Verify ring growth & wrap cursor handling.
  audio.reset();
  const ring1 = [
    { frame: 1, freq: 330, durationMs: 80 },
    { frame: 2, freq: 440, durationMs: 80 },
  ];
  assert.equal(audio.pushEvents("makecode-arcade", ring1), 2);
  const ring2 = [...ring1, { frame: 3, freq: 550, durationMs: 80 }];
  assert.equal(audio.pushEvents("makecode-arcade", ring2), 1);
  // Simulate fixed-capacity shift (dropped frame 1, appended frame 4).
  const ringWrapped = [ring2[1], ring2[2], { frame: 4, freq: 660, durationMs: 80 }];
  assert.equal(audio.pushEvents("makecode-arcade", ringWrapped), 1);
});

test("oracle: strictly enforces max-16 concurrent voice cap under heavy burst", () => {
  const { FakeAudioContext } = createFakeAudioContextClass();
  const audio = createVmAudioController({
    AudioContextClass: FakeAudioContext,
    storage: createFakeStorage(),
  });
  audio.unlock();

  const burst = Array.from({ length: 40 }, (_, i) => ({
    frame: i + 1,
    freq: 220 + i * 20,
    durationMs: 500,
  }));
  audio.pushEvents("makecode-arcade", burst);
  assert.ok(
    audio.getState().activeVoices <= MAX_CONCURRENT_VOICES,
    `activeVoices (${audio.getState().activeVoices}) must never exceed ${MAX_CONCURRENT_VOICES}`,
  );
  assert.equal(audio.getState().activeVoices, MAX_CONCURRENT_VOICES);
});

test("oracle: persists mute & volume in id.vm.audio.v1, falls back to id.launchpad.audio.v1, and updates masterGain immediately", () => {
  const { FakeAudioContext, instances } = createFakeAudioContextClass();

  // Fallback to id.launchpad.audio.v1 when id.vm.audio.v1 is absent.
  const lpStorage = createFakeStorage({
    [LAUNCHPAD_AUDIO_STORAGE_KEY]: JSON.stringify({
      sfx: false,
      music: false,
      sfxVolume: 0.4,
      musicVolume: 0.55,
    }),
  });
  const a1 = createVmAudioController({ AudioContextClass: FakeAudioContext, storage: lpStorage });
  assert.equal(a1.getState().muted, true);
  assert.equal(a1.getState().volume, 0.55);

  a1.unlock();
  const masterGain = instances[0].gains[0];
  assert.equal(masterGain.gain.value, 0);

  // Unmute and adjust volume (with clamping).
  a1.setMuted(false);
  assert.equal(masterGain.gain.value, 0.55);
  a1.setVolume(1.5);
  assert.equal(a1.getState().volume, 1);
  assert.equal(masterGain.gain.value, 1);
  a1.setVolume(0.35);
  assert.equal(masterGain.gain.value, 0.35);

  // Persisted to id.vm.audio.v1 and reloaded by fresh instance.
  const saved = JSON.parse(lpStorage.getItem(VM_AUDIO_STORAGE_KEY));
  assert.deepEqual(saved, { muted: false, volume: 0.35 });
  const a2 = createVmAudioController({ AudioContextClass: FakeAudioContext, storage: lpStorage });
  assert.equal(a2.getState().muted, false);
  assert.equal(a2.getState().volume, 0.35);
});

test("oracle: suspend(), resume(), reset(), and destroy() flush sources/voices and manage AudioContext lifecycle", () => {
  const { FakeAudioContext, instances } = createFakeAudioContextClass();
  const audio = createVmAudioController({
    AudioContextClass: FakeAudioContext,
    storage: createFakeStorage(),
  });
  audio.unlock();
  const ctx = instances[0];

  const pcm = { sampleRate: 44100, channels: 2, samples: new Int16Array(735 * 2) };
  audio.pushPcm(pcm);
  audio.pushEvents("makecode-arcade", [{ frame: 1, freq: 440, durationMs: 400 }]);
  assert.equal(audio.getState().activeVoices, 1);

  // suspend() flushes active PCM + synth voices and suspends AudioContext.
  audio.suspend();
  assert.equal(audio.getState().suspended, true);
  assert.equal(audio.getState().activeVoices, 0);
  assert.equal(ctx.state, "suspended");
  assert.equal(ctx.bufferSources[0].stopped, true);
  assert.equal(ctx.oscillators[0].stopped, true);
  // While suspended, new PCM/events are ignored.
  assert.equal(audio.pushPcm(pcm), false);
  assert.equal(audio.pushEvents("makecode-arcade", [{ frame: 2, freq: 550, durationMs: 200 }]), 0);

  // resume() resumes AudioContext and allows scheduling again.
  audio.resume();
  assert.equal(audio.getState().suspended, false);
  assert.equal(ctx.state, "running");
  assert.equal(audio.pushPcm(pcm), true);

  // reset() flushes sources and resets event cursor so frame 1 can play again on new ROM.
  audio.reset();
  assert.equal(audio.getState().activeVoices, 0);
  assert.equal(audio.pushEvents("makecode-arcade", [{ frame: 1, freq: 440, durationMs: 200 }]), 1);

  // destroy() closes AudioContext and prevents future playback.
  audio.destroy();
  assert.equal(ctx.closeCalls, 1);
  assert.equal(audio.getState().unlocked, false);
  assert.equal(audio.unlock(), false);
  assert.equal(audio.pushPcm(pcm), false);
});
