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

