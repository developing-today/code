import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { MUSIC_THEMES, resetSharedAudioForTests } from "../community/audio.mjs";
import {
  createMmlPlayer,
  createPlayerAudio,
  GAME_GENRE_MAP,
  GENRE_THEME_MAP,
  MAX_MML_BYTES,
  MAX_MML_DURATION_SEC,
  MAX_MML_EVENTS,
  midiToFreq,
  parseMml,
  themeForApp,
} from "../player/audio-bridge.mjs";

function makeFakeEngine() {
  let prefs = { sfx: true, music: true, sfxVolume: 0.72, musicVolume: 0.42, haptics: true, captions: true };
  const prefListeners = new Set();
  const captionListeners = new Set();
  const plays = [];
  const tones = [];
  const musicEvents = [];
  const engine = {
    musicActive: false,
    musicTheme: null,
    musicStage: 1,
    musicIntensity: 0,
    musicBoss: false,
    plays,
    tones,
    musicEvents,
    get effectiveTheme() { return engine.musicBoss ? "boss" : engine.musicTheme; },
    getPrefs() { return { ...prefs }; },
    setPrefs(patch) {
      prefs = { ...prefs, ...patch };
      for (const fn of prefListeners) fn(engine.getPrefs());
      return engine.getPrefs();
    },
    onPrefs(fn) { prefListeners.add(fn); return () => prefListeners.delete(fn); },
    onCaption(fn) { captionListeners.add(fn); return () => captionListeners.delete(fn); },
    unlock() { return {}; },
    play(cue, opts = {}) { plays.push({ cue, opts }); return true; },
    playTone(opts = {}) { tones.push(opts); return true; },
    startMusic(theme, opts = {}) {
      engine.musicActive = true;
      engine.musicTheme = theme;
      engine.musicStage = opts.stage ?? 1;
      engine.musicIntensity = opts.intensity ?? 0;
      engine.musicBoss = Boolean(opts.boss) || theme === "boss";
      musicEvents.push({ op: "start", theme, ...opts });
      return true;
    },
    updateMusic(opts = {}) {
      if (opts.theme) engine.musicTheme = opts.theme;
      if (opts.stage !== undefined) engine.musicStage = opts.stage;
      if (opts.intensity !== undefined) engine.musicIntensity = opts.intensity;
      if (opts.boss !== undefined) engine.musicBoss = Boolean(opts.boss);
      musicEvents.push({ op: "update", ...opts });
    },
    setIntensity(val) {
      engine.musicIntensity = val;
      musicEvents.push({ op: "intensity", val });
      return val;
    },
    setBossMode(enabled) {
      engine.musicBoss = Boolean(enabled);
      musicEvents.push({ op: "boss", enabled: Boolean(enabled) });
      return engine.musicBoss;
    },
    stopMusic() {
      engine.musicActive = false;
      engine.musicBoss = false;
      musicEvents.push({ op: "stop" });
    },
    openSettings() { return null; },
  };
  return engine;
}

test("oracle: zero silent games across all category === 'game' apps in packaged.json", () => {
  const packaged = JSON.parse(readFileSync(new URL("../src/packaged.json", import.meta.url), "utf8"));
  const games = packaged.filter(app => app.category === "game");
  assert.ok(games.length >= 220, `expected >= 220 games, got ${games.length}`);

  const validThemes = new Set(MUSIC_THEMES);
  const silent = [];
  const invalid = [];
  const unindexed = [];
  const counts = {};

  for (const game of games) {
    const t = themeForApp(game.id, null);
    if (!t) silent.push(`${game.id}:${game.primaryGenre}`);
    else if (!validThemes.has(t)) invalid.push(`${game.id}:${t}`);
    else counts[t] = (counts[t] || 0) + 1;

    if (!Object.hasOwn(GAME_GENRE_MAP, game.id)) unindexed.push(game.id);
    // Also verify metadata-driven resolution returns a valid theme.
    assert.ok(validThemes.has(themeForApp(game.id, null, game)));
  }

  assert.deepEqual(silent, [], `silent games found: ${silent.join(", ")}`);
  assert.deepEqual(invalid, [], `invalid themes found: ${invalid.join(", ")}`);
  assert.deepEqual(unindexed, [], `games missing from GAME_GENRE_MAP: ${unindexed.join(", ")}`);
  // Ensure multiple distinct themes are actually exercised across the catalog.
  assert.ok(Object.keys(counts).length >= 6, `expected >= 6 distinct themes used, got ${JSON.stringify(counts)}`);

  // Previously silent flagships now get fitting music themes.
  assert.equal(themeForApp("chomper-maze"), "retro8bit");
  assert.equal(themeForApp("defender-scroll"), "arcade");
  assert.equal(themeForApp("tetromino-well"), "retro8bit");
  assert.equal(themeForApp("hex-tactics"), "tactics");
  assert.equal(themeForApp("gauntlet-crawl"), "cavern");
  assert.equal(themeForApp("stunt-bike-trials"), "synthwave");
  assert.equal(themeForApp("chess"), "parlor");

  for (const [id, genre, theme] of [
    ["apex-chrono", "racing", "synthwave"],
    ["beat-cascade", "rhythm", "arcade"],
    ["citadel-duel", "arena", "tactics"],
    ["combo-forge", "fighting", "arcade"],
    ["hyperfold-maze", "puzzle", "parlor"],
    ["starfall-barrage", "shmup", "arcade"],
  ]) {
    assert.equal(GAME_GENRE_MAP[id], genre, id);
    assert.equal(themeForApp(id), theme, id);
    assert.equal(themeForApp(id, null, { primaryGenre: genre }), theme, id);
  }

  // Utilities and cue-only apps remain silent.
  assert.equal(themeForApp("irc"), null);
  assert.equal(themeForApp("unit-price"), null);
  assert.equal(themeForApp("metronome-tap-tempo"), null);
  assert.equal(themeForApp(""), null);

  // Unknown future games resolve from metadata primaryGenre/genres or category === "game".
  assert.equal(themeForApp("future-shmup", null, { category: "game", primaryGenre: "shooter" }), "arcade");
  assert.equal(themeForApp("future-indie", null, { category: "game", primaryGenre: "indie", genres: ["indie", "racing"] }), "synthwave");
  assert.equal(themeForApp("future-brand-new", null, { category: "game", primaryGenre: "mystery-new-genre" }), "retro8bit");

  for (const mapped of Object.values(GENRE_THEME_MAP)) {
    assert.ok(validThemes.has(mapped), `GENRE_THEME_MAP value ${mapped} must be in MUSIC_THEMES`);
  }
});

test("MML parser oracle: parses id-audio-mml dialect, ties, tempo changes, volume, and bounded loops", () => {
  assert.equal(Math.round(midiToFreq(69)), 440);
  assert.equal(Math.round(midiToFreq(60) * 100) / 100, 261.63);

  const simple = parseMml("t120 o4 l8 c d e f+ g- r8. >c4 <v10 a4");
  assert.equal(simple.ok, true);
  assert.equal(simple.tempo, 120);
  assert.equal(simple.notes.length, 7);
  assert.equal(simple.notes[0].midi, 60);
  assert.equal(simple.notes[3].midi, 66); // F+
  assert.equal(simple.notes[4].midi, 66); // G-
  assert.equal(simple.notes[5].midi, 72); // >c
  assert.ok(Math.abs(simple.notes[6].volume - 10 / 15) < 1e-6);

  // Tie across tempo change (matches id-audio-mml README example)
  const tied = parseMml("t120 c8&t60 c8 r8");
  assert.equal(tied.ok, true);
  assert.equal(tied.notes.length, 1);
  assert.equal(tied.notes[0].durationTicks, 16);
  // First c8 at 120bpm = 0.25s, second c8 at 60bpm = 0.50s -> 0.75s held note
  assert.ok(Math.abs(tied.notes[0].durationSec - 0.75) < 1e-5);
  assert.ok(Math.abs(tied.durationSec - 1.25) < 1e-5);

  // Dotted default length overridden by explicit length
  const dotted = parseMml("l4. c c8 c.");
  assert.equal(dotted.ok, true);
  assert.deepEqual(dotted.notes.map(n => n.durationTicks), [24, 8, 24]);

  // Bounded repeat loops including nested
  const looped = parseMml("l16 [c [e]2]2");
  assert.equal(looped.ok, true);
  assert.deepEqual(looped.notes.map(n => n.midi), [60, 64, 64, 60, 64, 64]);
});

test("MML parser PBT/adversarial oracle: rejects malformed, oversized, and CPU-bomb inputs without throwing", () => {
  const badCases = [
    null,
    undefined,
    42,
    "",
    "c".repeat(MAX_MML_BYTES + 1),
    "c\x00d",
    "t19 c",
    "t401 c",
    "o9 c",
    "o0 < c",
    "o8 > c",
    "c3",
    "c64",
    "l5 c",
    "v16 c",
    "&c",
    "c&d",
    "c&r",
    "c&",
    "[c",
    "c]",
    "[c]0",
    "[c]9",
    "[[[[[c]]]]]",
    "z4",
    "l32 " + "[c]8 ".repeat(40), // exceeds MAX_MML_EVENTS
    "t20 l1 " + "r ".repeat(8), // exceeds MAX_MML_DURATION_SEC
  ];
  for (const input of badCases) {
    const res = parseMml(input);
    assert.equal(res.ok, false, `expected failure for ${String(input).slice(0, 32)}`);
    assert.equal(res.notes.length, 0);
  }

  // Deterministic pseudo-random fuzzing: never throws, always obeys hard bounds.
  let seed = 0x1337beef;
  const rand = () => {
    seed = (seed * 1664525 + 1013904223) >>> 0;
    return seed / 4294967296;
  };
  const alphabet = "abcdefgrptolv0123456789#+-<>.[ ]&\t ";
  for (let i = 0; i < 200; i++) {
    const len = 1 + Math.floor(rand() * 80);
    let s = "";
    for (let j = 0; j < len; j++) s += alphabet[Math.floor(rand() * alphabet.length)];
    const res = parseMml(s);
    assert.equal(typeof res.ok, "boolean");
    assert.ok(res.notes.length <= MAX_MML_EVENTS);
    assert.ok(res.durationSec <= MAX_MML_DURATION_SEC + 1e-6);
    for (const n of res.notes) {
      assert.ok(Number.isFinite(n.freq) && n.freq > 0);
      assert.ok(Number.isFinite(n.durationSec) && n.durationSec > 0);
    }
  }
});

test("createMmlPlayer + records.mml/records.music oracle: plays once per song, switches themes, respects mute/pause/clear", () => {
  const engine = makeFakeEngine();
  const scheduled = [];
  const cancelled = new Set();
  const sched = (fn, ms) => {
    const id = scheduled.length;
    scheduled.push({ id, fn, ms });
    return id;
  };
  const cancel = id => cancelled.add(id);

  const mml = createMmlPlayer(engine, { scheduleFn: sched, cancelFn: cancel });
  assert.equal(mml.start("t120 c8 e8 g8", { wave: "triangle", loop: false }), true);
  assert.equal(mml.active, true);
  const initialCount = scheduled.length;
  // Same key does not reschedule duplicate timers.
  assert.equal(mml.start("t120 c8 e8 g8", { wave: "triangle", loop: false }), true);
  assert.equal(scheduled.length, initialCount);

  for (const job of scheduled) job.fn();
  assert.equal(engine.tones.length, 3);
  assert.deepEqual(engine.tones.map(t => t.wave), ["triangle", "triangle", "triangle"]);
  mml.stop();
  assert.equal(mml.active, false);

  // Now test via createPlayerAudio
  const scheduled2 = [];
  const pa = createPlayerAudio({
    id: "space-invaders",
    engine,
    installGestures: false,
    mmlScheduleFn: (fn, ms) => { const id = scheduled2.length; scheduled2.push({ id, fn, ms }); return id; },
    mmlCancelFn: () => {},
  });
  assert.equal(pa.theme, "retro8bit");
  pa.onInput("start");
  assert.equal(engine.musicActive, true);
  assert.equal(engine.musicTheme, "retro8bit");

  // records.mml replaces procedural bed with MML player
  pa.onFrame({ mml: "t140 c8 e8 g8", score: 0, lives: 3 });
  pa.onFrame({ mml: "t140 c8 e8 g8", score: 0, lives: 3 });
  assert.equal(pa.mmlActive, true);
  assert.equal(engine.musicActive, false);

  // pause stops MML; resume restarts it
  pa.syncPaused(true);
  assert.equal(pa.mmlActive, false);
  pa.syncPaused(false);
  assert.equal(pa.mmlActive, true);

  // mute_music silences music
  pa.onFrame({ music: { mute_music: true }, score: 0, lives: 3 });
  assert.equal(pa.mmlActive, false);
  assert.equal(engine.musicActive, false);

  // Clearing mml and unmuting switches back to theme override
  pa.onFrame({ music: { mml: "", theme: "synthwave", mute_music: false }, score: 10, lives: 3 });
  assert.equal(pa.mmlActive, false);
  assert.equal(pa.theme, "synthwave");
  assert.equal(engine.musicActive, true);
  assert.equal(engine.musicTheme, "synthwave");

  pa.destroy();
  resetSharedAudioForTests();
});

test("audio-bridge boss, danger intensity, and expanded cue inference oracle", () => {
  const engine = makeFakeEngine();
  const pa = createPlayerAudio({ id: "defender-scroll", engine, installGestures: false });
  assert.equal(pa.theme, "arcade");
  pa.onInput("fire");
  pa.onFrame({ score: 0, coins: 0, lives: 3, hp: 100, max_hp: 100, level: 1, combo: 0, boss_active: false });

  // Coin & combo inference
  pa.onFrame({ score: 0, coins: 1, lives: 3, hp: 100, max_hp: 100, level: 1, combo: 0, boss_active: false });
  assert.equal(engine.plays.at(-1).cue, "coin");

  pa.onFrame({ score: 0, coins: 1, lives: 3, hp: 100, max_hp: 100, level: 1, combo: 4, boss_active: false });
  assert.equal(engine.plays.at(-1).cue, "combo");

  // Low HP escalates intensity >= 0.78
  pa.onFrame({ score: 0, coins: 1, lives: 3, hp: 20, max_hp: 100, level: 1, combo: 0, boss_active: false });
  assert.ok(engine.musicIntensity >= 0.78, `expected danger intensity >= 0.78, got ${engine.musicIntensity}`);

  // Boss transition triggers boss cue and switches effectiveTheme to "boss"
  pa.onFrame({ score: 0, coins: 1, lives: 3, hp: 100, max_hp: 100, level: 2, combo: 0, boss_active: true });
  assert.equal(engine.plays.at(-1).cue, "boss");
  assert.equal(engine.musicBoss, true);
  assert.equal(engine.effectiveTheme, "boss");
  assert.ok(engine.musicIntensity >= 0.85);

  // Explicit audio_cues dispatch all 20 requested cues
  const allCues = [
    "shoot", "laser", "hit", "explosion", "jump", "land", "pickup", "coin",
    "powerup", "boss", "levelup", "clear", "parry", "dash", "combo", "hurt",
    "gameover", "menu", "place", "flip",
  ];
  const before = engine.plays.length;
  pa.onFrame({ audio_cues: allCues, score: 0, coins: 1, lives: 3, hp: 100, max_hp: 100, level: 2, combo: 0, boss_active: false });
  assert.deepEqual(engine.plays.slice(before).map(p => p.cue), allCues);
  assert.equal(engine.musicBoss, false);

  pa.setIntensity(0.6);
  assert.equal(engine.musicIntensity, 0.6);
  pa.setBossMode(true);
  assert.equal(engine.musicBoss, true);
  pa.destroy();
});

test("regression: invalid records.mml/records.music never latch activeMmlSpec and recover cleanly", () => {
  const engine = makeFakeEngine();
  const pa = createPlayerAudio({
    id: "space-invaders",
    engine,
    installGestures: false,
    mmlScheduleFn: () => 0,
    mmlCancelFn: () => {},
  });
  pa.onInput("start");
  assert.equal(engine.musicActive, true);
  assert.equal(engine.musicTheme, "retro8bit");

  // Invalid records.mml keeps procedural bed alive.
  pa.onFrame({ mml: "INVALID!!!", score: 0, lives: 3 });
  assert.equal(pa.mmlActive, false);
  assert.equal(engine.musicActive, true);

  // Invalid records.music string keeps procedural bed alive and does not latch.
  pa.onFrame({ music: "{invalid json", score: 0, lives: 3 });
  assert.equal(pa.mmlActive, false);
  assert.equal(engine.musicActive, true);

  // Valid string theme switches cleanly and calls syncMusic immediately.
  pa.onFrame({ music: "arcade", score: 0, lives: 3 });
  assert.equal(pa.theme, "arcade");
  assert.equal(engine.musicActive, true);
  assert.equal(engine.musicTheme, "arcade");

  // Valid MML -> invalid records.music falls back to procedural -> valid string theme recovers.
  pa.onFrame({ mml: "t120 c8 e8 g8", score: 0, lives: 3 });
  assert.equal(pa.mmlActive, true);
  assert.equal(engine.musicActive, false);

  pa.onFrame({ music: "{invalid json", score: 0, lives: 3 });
  assert.equal(pa.mmlActive, false);
  assert.equal(engine.musicActive, true);

  pa.onFrame({ music: "synthwave", score: 0, lives: 3 });
  assert.equal(pa.theme, "synthwave");
  assert.equal(engine.musicActive, true);
  assert.equal(engine.musicTheme, "synthwave");
  pa.destroy();
});

test("regression: string records.music syncs on first frame and boss/level transitions syncMusic once", () => {
  const engine = makeFakeEngine();
  const pa = createPlayerAudio({ id: "space-invaders", engine, installGestures: false });
  pa.onInput("start");
  assert.equal(engine.musicTheme, "retro8bit");

  // First frame with string records.music must update activeTheme AND sync engine.
  pa.onFrame({ music: "synthwave", score: 0, lives: 3, level: 1, boss_active: false });
  assert.equal(pa.theme, "synthwave");
  assert.equal(engine.musicTheme, "synthwave");

  // Single boss transition emits exactly one music event.
  const beforeBoss = engine.musicEvents.length;
  pa.onFrame({ score: 0, lives: 3, level: 1, boss_active: true });
  assert.equal(engine.musicEvents.length - beforeBoss, 1);
  assert.equal(engine.musicBoss, true);

  // Single level transition emits exactly one music event.
  const beforeLevel = engine.musicEvents.length;
  pa.onFrame({ score: 0, lives: 3, level: 2, boss_active: true });
  assert.equal(engine.musicEvents.length - beforeLevel, 1);
  assert.equal(engine.musicStage, 2);
  pa.destroy();
});

test("regression: parseMml rejects doubled ties, v0 is silent, and null opts never throw", () => {
  const badTie = parseMml("c8 & & c8");
  assert.equal(badTie.ok, false);
  assert.equal(badTie.error, "bad_tie");

  assert.equal(parseMml("C4", null).ok, true);

  const engine = makeFakeEngine();
  const jobs = [];
  const cancelled = new Set();
  const player = createMmlPlayer(engine, {
    scheduleFn: fn => { const id = jobs.length; jobs.push({ id, fn }); return id; },
    cancelFn: id => cancelled.add(id),
  });
  const flush = () => {
    for (const job of jobs.splice(0)) {
      if (!cancelled.has(job.id)) job.fn();
    }
  };
  assert.equal(player.start("C4", null), true);
  flush();
  assert.equal(engine.tones.at(-1).bus, "music");

  // v0 emits zero playTone calls (truly silent).
  const beforeV0 = engine.tones.length;
  assert.equal(player.start("v0 c4 v10 e4", { loop: false }), true);
  flush();
  assert.equal(engine.tones.length - beforeV0, 1);
  assert.equal(engine.tones.at(-1).bus, "music");
  assert.ok(engine.tones.at(-1).freq > 300); // e4, not c4
  player.stop();
});

test("regression: themeForApp uses Object.hasOwn and never leaks prototype properties", () => {
  assert.equal(themeForApp("unknown-new-game", null, { primaryGenre: "__proto__" }), null);
  assert.equal(themeForApp("unknown-new-game", null, { genres: ["__proto__"] }), null);
  assert.equal(themeForApp("unknown-new-game", null, { primaryGenre: "constructor" }), null);
  assert.equal(themeForApp("unknown-new-game", null, { genres: ["constructor"] }), null);
  assert.equal(themeForApp("unknown-new-game", null, { primaryGenre: "toString" }), null);
});

test("regression (r3): createMmlPlayer handles circular wave, empty wave, and gainScale updates", () => {
  const engine = makeFakeEngine();
  const jobs = [];
  const cancelled = new Set();
  let nextId = 0;
  const player = createMmlPlayer(engine, {
    scheduleFn: fn => { const id = nextId++; jobs.push({ id, fn }); return id; },
    cancelFn: id => cancelled.add(id),
  });
  const flush = () => {
    for (const job of jobs.splice(0)) {
      if (!cancelled.has(job.id)) job.fn();
    }
  };

  // Circular opts.wave must not throw and falls back to "square".
  const circular = {};
  circular.self = circular;
  let before = engine.tones.length;
  assert.doesNotThrow(() => assert.equal(player.start("v15 c4", { wave: circular, loop: false }), true));
  flush();
  assert.equal(engine.tones.length - before, 1);
  assert.equal(engine.tones.at(-1).wave, "square");

  // Empty wave string also normalizes consistently to "square".
  before = engine.tones.length;
  assert.equal(player.start("v15 d4", { wave: "", loop: false }), true);
  flush();
  assert.equal(engine.tones.length - before, 1);
  assert.equal(engine.tones.at(-1).wave, "square");

  // Changing gainScale alone must invalidate the key and update playback gain.
  before = engine.tones.length;
  assert.equal(player.start("v15 c4", { gainScale: 0.05, loop: false }), true);
  flush();
  assert.equal(engine.tones.length - before, 1);
  assert.ok(Math.abs(engine.tones.at(-1).gain - 0.05) < 1e-6);

  before = engine.tones.length;
  assert.equal(player.start("v15 c4", { gainScale: 0.30, loop: false }), true);
  flush();
  assert.equal(engine.tones.length - before, 1);
  assert.ok(Math.abs(engine.tones.at(-1).gain - 0.30) < 1e-6);
  player.stop();
});

test("regression (r3): restart from frame-1 loss emits 1 music event and mute_music stops active MML", () => {
  const engine = makeFakeEngine();
  const pa = createPlayerAudio({
    id: "space-invaders",
    engine,
    installGestures: false,
    mmlScheduleFn: () => 0,
    mmlCancelFn: () => {},
  });
  pa.onInput("start");

  // Frame-1 loss followed by playing restart must emit exactly 1 music event.
  pa.onFrame({ outcome: "loss", level: 3, boss_active: true });
  const beforeRestart = engine.musicEvents.length;
  pa.onFrame({ outcome: "playing", level: 1, boss_active: false });
  assert.equal(engine.musicEvents.length - beforeRestart, 1);

  // Valid MML playing, then mute_music:true with valid MML must stop active MML playback.
  pa.onFrame({ music: { mml: "t120 c8 e8" }, score: 0, lives: 3 });
  assert.equal(pa.mmlActive, true);
  pa.onFrame({ music: { mute_music: true, mml: "t120 c8 e8" }, score: 0, lives: 3 });
  assert.equal(pa.mmlActive, false);
  assert.equal(engine.musicActive, false);

  // Unmuting on next frame resumes MML cleanly.
  pa.onFrame({ music: { mute_music: false, mml: "t120 c8 e8" }, score: 0, lives: 3 });
  assert.equal(pa.mmlActive, true);
  pa.destroy();
});


