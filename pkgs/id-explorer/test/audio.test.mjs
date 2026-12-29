import test from "node:test";
import assert from "node:assert/strict";
import {
  audioDefaults,
  getSharedAudio,
  MUSIC_THEMES,
  normalizeAudioPrefs,
  resetSharedAudioForTests,
} from "../community/audio.mjs";
import { createAudio } from "../reach/rescue-audio.mjs";
import { createMusic } from "../reach/surf-music.mjs";
import { createPlayerAudio, themeForApp } from "../player/audio-bridge.mjs";

function installMockAudioContext() {
  const stats = { contexts: 0, oscillators: 0, buffers: 0, musicSteps: 0 };
  function param(init = 0) {
    return {
      value: init,
      setValueAtTime(v) { this.value = v; },
      linearRampToValueAtTime(v) { this.value = v; },
      exponentialRampToValueAtTime(v) { this.value = v; },
      setTargetAtTime(v) { this.value = v; },
    };
  }
  class FakeContext {
    constructor() {
      stats.contexts += 1;
      this.currentTime = 1.0;
      this.sampleRate = 24000;
      this.state = "suspended";
      this.destination = { kind: "destination" };
    }
    resume() {
      this.state = "running";
      return Promise.resolve();
    }
    close() {
      this.state = "closed";
      return Promise.resolve();
    }
    createGain() {
      return { gain: param(1), connect(dest) { return dest; } };
    }
    createDynamicsCompressor() {
      return {
        threshold: param(-12),
        knee: param(12),
        ratio: param(4),
        attack: param(0.003),
        release: param(0.16),
        connect(dest) { return dest; },
      };
    }
    createBiquadFilter() {
      return { type: "lowpass", frequency: param(440), Q: param(1), connect(dest) { return dest; } };
    }
    createOscillator() {
      stats.oscillators += 1;
      return {
        type: "sine",
        frequency: param(440),
        connect(dest) { return dest; },
        start() {},
        stop() {},
      };
    }
    createBuffer(channels, length) {
      const ch = new Float32Array(length);
      return {
        channels,
        length,
        getChannelData() { return ch; },
        copyToChannel(src) { ch.set(src.subarray(0, ch.length)); },
      };
    }
    createBufferSource() {
      stats.buffers += 1;
      return {
        buffer: null,
        playbackRate: param(1),
        connect(dest) { return dest; },
        start() {},
        stop() {},
      };
    }
  }
  const previous = globalThis.AudioContext;
  globalThis.AudioContext = FakeContext;
  return {
    stats,
    restore() {
      resetSharedAudioForTests();
      if (previous === undefined) delete globalThis.AudioContext;
      else globalThis.AudioContext = previous;
    },
  };
}

test("normalizeAudioPrefs clamps volumes and sanitizes invalid values", () => {
  assert.deepEqual(normalizeAudioPrefs(null), audioDefaults);
  assert.deepEqual(
    normalizeAudioPrefs({ sfx: false, music: "yes", sfxVolume: 2.5, musicVolume: -1, haptics: 1, captions: true }),
    {
      sfx: false,
      music: audioDefaults.music,
      sfxVolume: 1,
      musicVolume: 0,
      haptics: audioDefaults.haptics,
      captions: true,
    },
  );
  assert.equal(normalizeAudioPrefs({ sfxVolume: "nan" }).sfxVolume, audioDefaults.sfxVolume);
});

test("Reach SFX and music share a single AudioContext and play safely across themes", async t => {
  const mock = installMockAudioContext();
  t.after(() => mock.restore());

  const sfx = createAudio();
  const music = createMusic();
  sfx.unlock();
  await Promise.resolve();
  assert.equal(mock.stats.contexts, 1);

  assert.equal(sfx.play("start"), true);
  assert.equal(sfx.play("upgrade"), true);
  assert.equal(music.start(1), true);
  assert.equal(mock.stats.contexts, 1, "SFX and music must share one AudioContext");
  music.update(2, 0.8);
  music.stop();
  sfx.enable(false);
  assert.equal(sfx.play("win"), false);
  music.close();
  sfx.close();

  const shared = getSharedAudio();
  for (const theme of MUSIC_THEMES) {
    assert.equal(shared.startMusic(theme, { stage: 2, intensity: 0.6 }), true);
  }
  shared.stopMusic();
});

test("shared audio degrades gracefully without AudioContext and caps polyphony", t => {
  const previous = globalThis.AudioContext;
  delete globalThis.AudioContext;
  resetSharedAudioForTests();
  t.after(() => {
    resetSharedAudioForTests();
    if (previous !== undefined) globalThis.AudioContext = previous;
  });

  const shared = getSharedAudio();
  assert.equal(shared.unlock(), null);
  assert.equal(shared.play("click"), false);
  assert.equal(shared.startMusic("arcade"), false);
  shared.stopMusic();

  const mock = installMockAudioContext();
  t.after(() => mock.restore());
  resetSharedAudioForTests();
  const active = getSharedAudio();
  active.unlock();
  for (let i = 0; i < 40; i++) active.playTone({ freq: 220 + i * 10, duration: 0.4 });
  assert.equal(mock.stats.oscillators, 24, "voice limiter caps simultaneous oscillators at 24");
});

test("Android MessagePort id.audio/v1 receives prefs/cues/music and honors hello.handlesSfx", t => {
  const mock = installMockAudioContext();
  t.after(() => mock.restore());

  const sent = [];
  let onMessage = null;
  const fakePort = {
    postMessage(msg) { sent.push(msg); },
    addEventListener(type, fn) { if (type === "message") onMessage = fn; },
    start() {},
  };

  const shared = getSharedAudio();
  shared.attachAndroidBridge(fakePort);
  assert.equal(sent[0].type, "prefs");

  // Native handles SFX natively -> Web Audio skips duplicate oscillator creation.
  onMessage({ data: { type: "hello", handlesSfx: true, handlesMusic: false } });
  const beforeOsc = mock.stats.oscillators;
  assert.equal(shared.play("score"), true);
  assert.equal(mock.stats.oscillators, beforeOsc);
  assert.equal(sent.at(-1).type, "cue");
  assert.equal(sent.at(-1).name, "score");

  shared.playTone({ freq: 523.25, duration: 0.2, wave: "triangle" });
  assert.equal(sent.at(-1).type, "tone");
  assert.equal(sent.at(-1).freq, 523.25);

  onMessage({ data: { type: "mute" } });
  assert.deepEqual([shared.getPrefs().sfx, shared.getPrefs().music], [false, false]);
  shared.detachAndroidBridge();
});

test("player audio bridge selects proper themes, infers state cues, and handles CHIP-8/metronome/alarms", t => {
  const mock = installMockAudioContext();
  t.after(() => mock.restore());

  assert.equal(themeForApp("pacifism", "arcade"), "arcade");
  assert.equal(themeForApp("aurora-reach"), "harbor");
  assert.equal(themeForApp("loomdeep"), "cavern");
  assert.equal(themeForApp("chess", "boards"), "parlor");
  assert.equal(themeForApp("irc"), null);
  assert.equal(themeForApp("unit-price"), null);
  assert.equal(themeForApp("metronome-tap-tempo"), null);

  const captions = [];
  const shared = getSharedAudio();
  shared.setPrefs({ captions: true, sfx: true, music: true });
  const pa = createPlayerAudio({
    id: "chip8",
    family: "puzzles",
    engine: shared,
    onCaption: evt => captions.push(evt.text),
    installGestures: false,
  });

  pa.onInput("x");
  assert.equal(shared.musicActive, true);
  pa.onFrame({ sound_timer: 0, score: 0, lives: 3, phase: "playing" });
  const afterBaseline = mock.stats.oscillators;
  // Explicit chip8 sound timer triggers square buzzer + score/hurt/win transitions
  pa.onFrame({ sound_timer: 4, score: 0, lives: 3, phase: "playing" });
  assert.ok(mock.stats.oscillators > afterBaseline);

  pa.onFrame({ sound_timer: 0, score: 100, lives: 3, phase: "playing" });
  assert.ok(captions.includes("Points scored"));

  pa.onFrame({ sound_timer: 0, score: 100, lives: 2, phase: "playing" });
  assert.ok(captions.includes("Damage taken"));

  pa.onFrame({ sound_timer: 0, score: 100, lives: 2, phase: "won" });
  assert.equal(shared.musicActive, false);
  assert.ok(captions.includes("Stage cleared"));

  pa.onAlarm("tea");
  assert.ok(captions.includes("Alarm: tea"));

  pa.onSave("Checkpoint");
  assert.ok(captions.includes("Checkpoint"));

  pa.toggleAudio();
  assert.equal(shared.getPrefs().sfx, false);
  pa.toggleAudio();
  assert.equal(shared.getPrefs().sfx, true);
  pa.destroy();
});

test("Android MessagePort string-mode round-trip serializes JSON payloads", t => {
  const mock = installMockAudioContext();
  t.after(() => mock.restore());

  const listeners = new Map();
  const prevAdd = globalThis.addEventListener;
  globalThis.addEventListener = (type, fn) => listeners.set(type, fn);
  t.after(() => {
    if (prevAdd) globalThis.addEventListener = prevAdd;
    else delete globalThis.addEventListener;
  });

  const sent = [];
  let portHandler = null;
  const fakePort = {
    postMessage(msg) { sent.push(msg); },
    addEventListener(type, fn) { if (type === "message") portHandler = fn; },
    start() {},
  };

  const shared = getSharedAudio();
  shared.attachAndroidBridge(fakePort, { stringMode: true });
  assert.equal(typeof sent[0], "string");
  assert.equal(JSON.parse(sent[0]).type, "prefs");

  portHandler({ data: JSON.stringify({ type: "hello", handlesSfx: true, handlesMusic: false }) });
  assert.equal(shared.play("click"), true);
  const last = JSON.parse(sent.at(-1));
  assert.equal(last.type, "cue");
  assert.equal(last.name, "click");

  portHandler({ data: JSON.stringify({ type: "setPrefs", prefs: { sfx: true, music: false } }) });
  assert.equal(shared.getPrefs().music, false);
  shared.detachAndroidBridge();
});

test("all 8 music themes schedule cleanly across stages, intensity, and boss mode", t => {
  const mock = installMockAudioContext();
  t.after(() => mock.restore());

  for (const name of ["harbor", "arcade", "cavern", "parlor", "synthwave", "tactics", "boss", "retro8bit"]) {
    assert.ok(MUSIC_THEMES.includes(name), `MUSIC_THEMES must include ${name}`);
  }
  assert.ok(MUSIC_THEMES.length >= 8);

  const sent = [];
  const fakePort = {
    postMessage(msg) { sent.push(msg); },
    addEventListener() {},
    start() {},
  };

  const shared = getSharedAudio();
  shared.setPrefs({ sfx: true, music: true });
  shared.attachAndroidBridge(fakePort);

  for (const theme of MUSIC_THEMES) {
    assert.equal(shared.startMusic(theme, { stage: 1, intensity: 0.2 }), true);
    assert.equal(shared.effectiveTheme, theme);
    shared.updateMusic({ stage: 2, intensity: 0.85 });
    assert.equal(shared.musicStage, 2);
    assert.equal(shared.musicIntensity, 0.85);
    shared.stopMusic();
  }

  // Boss mode switches effectiveTheme to "boss" and restores base theme cleanly.
  assert.equal(shared.startMusic("tactics", { stage: 1, intensity: 0.3 }), true);
  assert.equal(shared.effectiveTheme, "tactics");
  shared.setBossMode(true);
  assert.equal(shared.effectiveTheme, "boss");
  assert.equal(sent.at(-1).type, "music");
  assert.equal(sent.at(-1).state, "start");
  assert.equal(sent.at(-1).theme, "boss");
  shared.setIntensity(0.95);
  assert.equal(shared.musicIntensity, 0.95);
  shared.setBossMode(false);
  assert.equal(shared.effectiveTheme, "tactics");
  assert.equal(sent.at(-1).theme, "tactics");
  shared.stopMusic();
  shared.detachAndroidBridge();
});

test("expanded SFX cue vocabulary plays cleanly and emits captions", t => {
  const mock = installMockAudioContext();
  t.after(() => mock.restore());

  const cues = [
    "shoot", "laser", "hit", "explosion", "jump", "land", "pickup", "coin",
    "powerup", "boss", "levelup", "clear", "parry", "dash", "combo", "hurt",
    "gameover", "menu", "place", "flip",
  ];
  for (const cue of cues) {
    resetSharedAudioForTests();
    const captions = [];
    const shared = getSharedAudio();
    shared.setPrefs({ sfx: true, music: false, captions: true });
    const off = shared.onCaption(evt => captions.push(evt.cue));
    const before = mock.stats.oscillators + mock.stats.buffers;
    assert.equal(shared.play(cue, { force: true, combo: 4 }), true, `cue ${cue} must play`);
    assert.ok(mock.stats.oscillators + mock.stats.buffers > before, `cue ${cue} must synthesize a voice`);
    assert.ok(captions.includes(cue), `caption emitted for ${cue}`);
    off();
  }
});

test("regression: playTone bus='music' routes to musicGain and respects prefs.music and handlesMusic", t => {
  const prevCtor = globalThis.AudioContext;
  const gainNodes = [];
  const oscConnections = [];
  const oscStarts = [];
  function param(init = 0) {
    return {
      value: init,
      setValueAtTime(v) { assert.ok(Number.isFinite(v)); this.value = v; },
      linearRampToValueAtTime(v) { assert.ok(Number.isFinite(v)); this.value = v; },
      exponentialRampToValueAtTime(v) { assert.ok(Number.isFinite(v)); this.value = v; },
      setTargetAtTime(v) { assert.ok(Number.isFinite(v)); this.value = v; },
    };
  }
  globalThis.AudioContext = class {
    constructor() {
      this.currentTime = 1;
      this.sampleRate = 24000;
      this.state = "running";
      this.destination = { kind: "dest" };
    }
    resume() { return Promise.resolve(); }
    close() { return Promise.resolve(); }
    createGain() {
      const g = { label: `gain-${gainNodes.length}`, gain: param(1), connect(dest) { this.dest = dest; return dest; } };
      gainNodes.push(g);
      return g;
    }
    createOscillator() {
      const osc = {
        type: "sine",
        frequency: param(440),
        connect(dest) { this.dest = dest; oscConnections.push(dest); return dest; },
        start() { oscStarts.push(osc); },
        stop() {},
      };
      return osc;
    }
    createBuffer(_c, len) {
      const ch = new Float32Array(len);
      return { length: len, getChannelData() { return ch; }, copyToChannel(s) { ch.set(s.subarray(0, len)); } };
    }
    createBufferSource() {
      return { buffer: null, playbackRate: param(1), connect(d) { return d; }, start() {}, stop() {} };
    }
  };
  t.after(() => {
    resetSharedAudioForTests();
    if (prevCtor === undefined) delete globalThis.AudioContext;
    else globalThis.AudioContext = prevCtor;
  });

  const shared = getSharedAudio();
  // gainNodes: [0]=master, [1]=sfxGain, [2]=musicGain
  shared.setPrefs({ sfx: false, music: true, sfxVolume: 0.72, musicVolume: 0.42 });
  shared.unlock();
  assert.equal(gainNodes[1].gain.value, 0);
  assert.equal(gainNodes[2].gain.value, 0.42);

  // Music-bus tone plays even when SFX is muted and connects to musicGain (not sfxGain).
  assert.equal(shared.playTone({ freq: 261.63, duration: 0.1, gain: 0.08, bus: "music" }), true);
  assert.equal(oscStarts.length, 1);
  assert.equal(oscConnections[0].dest, gainNodes[2]);

  // SFX-bus tone stays silent when SFX is muted.
  assert.equal(shared.playTone({ freq: 440, duration: 0.1, gain: 0.08 }), false);
  assert.equal(oscStarts.length, 1);

  // Android handlesSfx=true, handlesMusic=false must NOT suppress or forward music-bus tones.
  const sent = [];
  let onMsg = null;
  const port = {
    postMessage(m) { sent.push(m); },
    addEventListener(type, fn) { if (type === "message") onMsg = fn; },
    removeEventListener(type, fn) { if (type === "message" && onMsg === fn) onMsg = null; },
    start() {},
  };
  shared.attachAndroidBridge(port);
  onMsg({ data: { type: "hello", handlesSfx: true, handlesMusic: false } });
  const beforeToneCount = sent.filter(m => m.type === "tone").length;
  assert.equal(shared.playTone({ freq: 330, duration: 0.1, gain: 0.08, bus: "music" }), true);
  assert.equal(oscStarts.length, 2);
  assert.equal(sent.filter(m => m.type === "tone").length, beforeToneCount);

  // Android handlesMusic=true forwards music tone with bus='music' and skips local osc.
  onMsg({ data: { type: "hello", handlesSfx: false, handlesMusic: true } });
  assert.equal(shared.playTone({ freq: 392, duration: 0.1, gain: 0.08, bus: "music" }), true);
  assert.equal(oscStarts.length, 2);
  assert.equal(sent.at(-1).type, "tone");
  assert.equal(sent.at(-1).bus, "music");

  // Music muted blocks music-bus tones even when SFX is ON.
  shared.detachAndroidBridge();
  shared.setPrefs({ sfx: true, music: false });
  assert.equal(shared.playTone({ freq: 523.25, duration: 0.1, gain: 0.08, bus: "music" }), false);
  assert.equal(oscStarts.length, 2);
  assert.equal(shared.playTone({ freq: 523.25, duration: 0.1, gain: 0.08, bus: "music", force: false }), false);
  assert.equal(shared.playTone({ freq: 523.25, duration: 0.1, gain: 0, bus: "music" }), false);
});

test("regression: hello resync preserves boss theme and boss flag", t => {
  const mock = installMockAudioContext();
  t.after(() => mock.restore());

  const sent = [];
  let onMsg = null;
  const port = {
    postMessage(m) { sent.push(m); },
    addEventListener(type, fn) { if (type === "message") onMsg = fn; },
    removeEventListener(type, fn) { if (type === "message" && onMsg === fn) onMsg = null; },
    start() {},
  };

  const shared = getSharedAudio();
  shared.setPrefs({ sfx: true, music: true });
  shared.startMusic("tactics", { stage: 2, intensity: 0.8 });
  shared.setBossMode(true);
  assert.equal(shared.effectiveTheme, "boss");

  shared.attachAndroidBridge(port);
  sent.length = 0;
  onMsg({ data: { type: "hello", handlesSfx: true, handlesMusic: true } });
  assert.equal(sent.length, 1);
  assert.equal(sent[0].type, "music");
  assert.equal(sent[0].state, "start");
  assert.equal(sent[0].theme, "boss");
  assert.equal(sent[0].boss, true);
  assert.equal(sent[0].stage, 2);
  assert.equal(sent[0].intensity, 0.8);
  shared.stopMusic();
  shared.detachAndroidBridge();
});

test("regression: attachAndroidBridge deduplicates, detach removes listeners, and enforces 4096-char limit", t => {
  const mock = installMockAudioContext();
  t.after(() => mock.restore());

  const listeners = new Set();
  const port = {
    postMessage() {},
    addEventListener(type, fn) { if (type === "message") listeners.add(fn); },
    removeEventListener(type, fn) { if (type === "message") listeners.delete(fn); },
    start() {},
  };

  const shared = getSharedAudio();
  shared.setPrefs({ sfx: true, music: true });
  shared.attachAndroidBridge(port, { stringMode: false });
  shared.attachAndroidBridge(port, { stringMode: false });
  assert.equal(listeners.size, 1);

  const [handler] = [...listeners];
  // Malformed JSON must not flip androidStringMode.
  handler({ data: "{bad json" });
  assert.equal(shared.androidStringMode, false);

  // Oversized message (> 4096 chars) must be dropped without mutating prefs.
  const huge = JSON.stringify({ type: "setPrefs", prefs: { sfx: false, music: false }, pad: "x".repeat(4200) });
  assert.ok(huge.length > 4096);
  handler({ data: huge });
  assert.equal(shared.getPrefs().sfx, true);
  assert.equal(shared.getPrefs().music, true);

  // Detach removes listener and ignores stale invocations.
  shared.detachAndroidBridge();
  assert.equal(listeners.size, 0);
  handler({ data: { type: "mute" } });
  assert.equal(shared.getPrefs().sfx, true);

  // Also verify onmessage-only port cleanup.
  const omPort = { postMessage() {}, onmessage: null };
  shared.attachAndroidBridge(omPort);
  assert.equal(typeof omPort.onmessage, "function");
  shared.detachAndroidBridge();
  assert.equal(omPort.onmessage, null);
});

test("regression: playTone and play safely handle null opts and non-finite filterFreq/buzz params", t => {
  const prevCtor = globalThis.AudioContext;
  const checkFinite = v => {
    assert.ok(Number.isFinite(v), `expected finite AudioParam value, got ${v}`);
  };
  function param(init = 0) {
    return {
      value: init,
      setValueAtTime(v) { checkFinite(v); this.value = v; },
      linearRampToValueAtTime(v) { checkFinite(v); this.value = v; },
      exponentialRampToValueAtTime(v) { checkFinite(v); this.value = v; },
      setTargetAtTime(v) { checkFinite(v); this.value = v; },
    };
  }
  globalThis.AudioContext = class {
    constructor() { this.currentTime = 1; this.sampleRate = 24000; this.state = "running"; this.destination = {}; }
    resume() { return Promise.resolve(); }
    close() { return Promise.resolve(); }
    createGain() { return { gain: param(1), connect(d) { return d; } }; }
    createBiquadFilter() { return { type: "lowpass", frequency: param(440), Q: param(1), connect(d) { return d; } }; }
    createOscillator() { return { type: "sine", frequency: param(440), connect(d) { return d; }, start() {}, stop() {} }; }
    createBuffer(_c, len) {
      const ch = new Float32Array(len);
      return { length: len, getChannelData() { return ch; }, copyToChannel(s) { ch.set(s.subarray(0, len)); } };
    }
    createBufferSource() { return { buffer: null, playbackRate: param(1), connect(d) { return d; }, start() {}, stop() {} }; }
  };
  t.after(() => {
    resetSharedAudioForTests();
    if (prevCtor === undefined) delete globalThis.AudioContext;
    else globalThis.AudioContext = prevCtor;
  });

  const shared = getSharedAudio();
  shared.setPrefs({ sfx: true, music: true });
  assert.doesNotThrow(() => shared.playTone(null));
  assert.doesNotThrow(() => shared.play("coin", null));
  assert.doesNotThrow(() => shared.playTone({ freq: 440, filterFreq: "abc" }));
  assert.doesNotThrow(() => shared.playTone({ freq: 440, filterFreq: Infinity }));
  assert.doesNotThrow(() => shared.play("buzz", { freq: "abc", duration: Infinity }));
  assert.doesNotThrow(() => shared.play("buzz", { freq: Infinity, duration: "bad" }));
});

test("regression (r3): same-port re-attach ignores primitive options and androidStringMode requires plain object with string type", t => {
  const mock = installMockAudioContext();
  t.after(() => mock.restore());

  const listeners = new Set();
  const port = {
    postMessage() {},
    addEventListener(type, fn) { if (type === "message") listeners.add(fn); },
    removeEventListener(type, fn) { if (type === "message") listeners.delete(fn); },
    start() {},
  };

  const shared = getSharedAudio();
  shared.setPrefs({ sfx: true, music: true });
  shared.attachAndroidBridge(port, { stringMode: false });

  // Same-port re-attach with truthy primitives must never throw or mutate stringMode.
  for (const badOpts of ["true", 42, true, Symbol("x"), null]) {
    assert.doesNotThrow(() => shared.attachAndroidBridge(port, badOpts));
    assert.equal(shared.androidStringMode, false);
  }

  // Non-protocol JSON payloads must NOT flip androidStringMode.
  const [handler] = [...listeners];
  for (const payload of ["[]", JSON.stringify([{ type: "hello" }]), "{}", JSON.stringify({ foo: 1 })]) {
    handler({ data: payload });
    assert.equal(shared.androidStringMode, false, `payload ${payload} must not flip androidStringMode`);
  }

  // Valid protocol object message flips androidStringMode.
  handler({ data: JSON.stringify({ type: "hello", handlesSfx: false, handlesMusic: false }) });
  assert.equal(shared.androidStringMode, true);
  shared.detachAndroidBridge();
});

