// Shared procedural Web Audio SFX engine, adaptive music sequencer, and
// Android MessagePort audio bridge for ID Launchpad. Zero external assets or
// network fetches so every host CSP (`media-src 'none'`, offline HTML bundles)
// remains intact.

export const audioKey = "id.launchpad.audio.v1";

export const audioDefaults = Object.freeze({
  sfx: true,
  music: true,
  sfxVolume: 0.72,
  musicVolume: 0.42,
  haptics: true,
  captions: false,
});

export const MUSIC_THEMES = Object.freeze([
  "harbor",
  "arcade",
  "cavern",
  "parlor",
  "synthwave",
  "tactics",
  "boss",
  "retro8bit",
]);

const MAX_VOICES = 24;
const SAMPLE_RATE = 24000;
const ANDROID_AUDIO_MAX_CHARS = 4096;

const clamp01 = value => {
  const n = Number(value);
  if (!Number.isFinite(n)) return null;
  return Math.round(Math.min(1, Math.max(0, n)) * 100) / 100;
};

export function normalizeAudioPrefs(raw) {
  const src = raw && typeof raw === "object" ? raw : {};
  return {
    sfx: typeof src.sfx === "boolean" ? src.sfx : audioDefaults.sfx,
    music: typeof src.music === "boolean" ? src.music : audioDefaults.music,
    sfxVolume: clamp01(src.sfxVolume) ?? audioDefaults.sfxVolume,
    musicVolume: clamp01(src.musicVolume) ?? audioDefaults.musicVolume,
    haptics: typeof src.haptics === "boolean" ? src.haptics : audioDefaults.haptics,
    captions: typeof src.captions === "boolean" ? src.captions : audioDefaults.captions,
  };
}

function isReducedMotion() {
  try {
    return typeof globalThis.matchMedia === "function" &&
      globalThis.matchMedia("(prefers-reduced-motion: reduce)").matches;
  } catch {
    return false;
  }
}

function storage() {
  try {
    const s = globalThis.localStorage;
    return s && typeof s.getItem === "function" && typeof s.setItem === "function" ? s : null;
  } catch {
    return null;
  }
}

function audioCtor() {
  return globalThis.AudioContext || globalThis.webkitAudioContext || null;
}

const CAPTION_LABELS = {
  step: "Step",
  dash: "Dash",
  rock: "Blocked",
  fox: "Fox sighted",
  bear: "Bear alert",
  rabbit: "Rabbit hopped",
  fuel: "Fuel collected",
  star: "Star collected",
  hurt: "Damage taken",
  start: "Started",
  win: "Stage cleared",
  clear: "Stage cleared",
  loss: "Round lost",
  gameover: "Game over",
  upgrade: "Upgrade unlocked",
  powerup: "Power-up acquired",
  complete: "Victory",
  low: "Low resource warning",
  move: "Move placed",
  place: "Piece placed",
  flip: "Flipped",
  capture: "Piece captured",
  card: "Card played",
  dice: "Dice rolled",
  check: "Checked",
  invalid: "Invalid move",
  draw: "Turn draw",
  shoot: "Shot fired",
  laser: "Laser fired",
  hit: "Target hit",
  parry: "Parry",
  combo: "Combo",
  jump: "Jump",
  land: "Landed",
  score: "Points scored",
  coin: "Coin collected",
  pickup: "Item collected",
  boss: "Boss approaching",
  explosion: "Impact",
  tick: "Tick",
  buzz: "Tone",
  message: "New message",
  send: "Message sent",
  alarm: "Alarm triggered",
  save: "Saved",
  levelup: "Level up",
  menu: "Menu",
  click: "Action",
};

// Shared D-major / pentatonic / arcade / cavern / parlor music tables.
const HARBOR_BASS = [
  146.83, 0, 0, 0, 0, 0, 146.83, 0, 196.00, 0, 0, 0, 164.81, 0, 0, 0,
  146.83, 0, 0, 0, 0, 0, 196.00, 0, 220.00, 0, 0, 0, 196.00, 0, 164.81, 0,
  123.47, 0, 0, 0, 0, 0, 146.83, 0, 164.81, 0, 0, 0, 146.83, 0, 0, 0,
  110.00, 0, 0, 0, 146.83, 0, 0, 0, 164.81, 0, 0, 0, 110.00, 0, 0, 0,
  146.83, 0, 0, 0, 146.83, 0, 196.00, 0, 164.81, 0, 0, 0, 146.83, 0, 0, 0,
  196.00, 0, 0, 0, 196.00, 0, 220.00, 0, 164.81, 0, 0, 0, 146.83, 0, 0, 0,
  123.47, 0, 0, 0, 164.81, 0, 196.00, 0, 220.00, 0, 0, 0, 164.81, 0, 0, 0,
  146.83, 0, 0, 0, 110.00, 0, 164.81, 0, 146.83, 0, 0, 0, 0, 0, 110.00, 0,
];
const HARBOR_STAGE1 = {
  lead: [
    587.33, 0, 659.25, 0, 739.99, 0, 0, 0, 587.33, 0, 0, 0, 440.00, 0, 0, 0,
    587.33, 0, 739.99, 0, 880.00, 0, 0, 0, 739.99, 0, 659.25, 0, 0, 0, 0, 0,
    493.88, 0, 587.33, 0, 659.25, 0, 0, 0, 587.33, 0, 0, 0, 440.00, 0, 0, 0,
    659.25, 0, 587.33, 0, 493.88, 0, 440.00, 0, 587.33, 0, 0, 0, 0, 0, 0, 0,
    587.33, 0, 739.99, 0, 880.00, 0, 0, 0, 987.77, 0, 880.00, 0, 739.99, 0, 0, 0,
    659.25, 0, 739.99, 0, 880.00, 0, 739.99, 0, 659.25, 0, 0, 0, 587.33, 0, 0, 0,
    493.88, 0, 659.25, 0, 739.99, 0, 0, 0, 880.00, 0, 739.99, 0, 659.25, 0, 0, 0,
    587.33, 0, 440.00, 0, 493.88, 0, 659.25, 0, 587.33, 0, 0, 0, 0, 0, 0, 0,
  ],
  bell: [
    1174.66, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1479.98, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 1760.00, 0, 0, 0, 0, 0, 0, 0, 1479.98, 0, 0, 0,
    0, 0, 0, 0, 1174.66, 0, 0, 0, 0, 0, 1318.51, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 987.77, 0, 0, 0, 1174.66, 0, 0, 0, 0, 0, 0, 0,
    1479.98, 0, 0, 0, 0, 0, 0, 0, 1760.00, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 1318.51, 0, 0, 0, 1479.98, 0, 0, 0, 0, 0, 1174.66, 0, 0, 0,
    0, 0, 0, 0, 1479.98, 0, 0, 0, 0, 0, 1760.00, 0, 0, 0, 0, 0,
    1174.66, 0, 0, 0, 0, 0, 1318.51, 0, 1174.66, 0, 0, 0, 0, 0, 0, 0,
  ],
  pad: [
    [293.66, 440.00, 587.33], 0, [392.00, 493.88, 587.33], [329.63, 440.00, 659.25],
    [293.66, 440.00, 739.99], 0, [392.00, 587.33, 739.99], [329.63, 440.00, 659.25],
    [246.94, 369.99, 587.33], 0, [293.66, 440.00, 659.25], 0,
    [220.00, 329.63, 587.33], 0, [293.66, 440.00, 659.25], [220.00, 329.63, 587.33],
    [293.66, 440.00, 739.99], 0, [392.00, 587.33, 739.99], [329.63, 440.00, 659.25],
    [392.00, 493.88, 739.99], 0, [329.63, 493.88, 659.25], [293.66, 440.00, 587.33],
    [246.94, 369.99, 659.25], 0, [329.63, 493.88, 739.99], 0,
    [293.66, 440.00, 587.33], 0, [220.00, 329.63, 440.00], [293.66, 440.00, 587.33],
  ],
};
const HARBOR_STAGE2 = {
  lead: [
    587.33, 739.99, 880.00, 0, 739.99, 880.00, 1174.66, 0, 880.00, 0, 739.99, 0, 659.25, 0, 739.99, 0,
    587.33, 739.99, 987.77, 0, 880.00, 0, 739.99, 0, 659.25, 739.99, 880.00, 0, 659.25, 0, 0, 0,
    493.88, 587.33, 739.99, 0, 880.00, 0, 739.99, 0, 659.25, 0, 587.33, 0, 440.00, 0, 587.33, 0,
    659.25, 0, 739.99, 0, 880.00, 0, 739.99, 659.25, 587.33, 0, 0, 0, 440.00, 0, 0, 0,
    587.33, 880.00, 987.77, 0, 1174.66, 0, 987.77, 0, 880.00, 0, 739.99, 0, 880.00, 0, 0, 0,
    783.99, 0, 880.00, 0, 987.77, 0, 880.00, 739.99, 659.25, 0, 587.33, 0, 739.99, 0, 0, 0,
    493.88, 659.25, 739.99, 0, 880.00, 0, 987.77, 0, 1174.66, 0, 987.77, 0, 880.00, 0, 739.99, 0,
    659.25, 0, 739.99, 0, 880.00, 0, 659.25, 0, 587.33, 0, 0, 0, 440.00, 0, 0, 0,
  ],
  bell: [
    1479.98, 0, 0, 0, 1174.66, 0, 0, 0, 1479.98, 0, 1760.00, 0, 0, 0, 0, 0,
    0, 0, 1760.00, 0, 0, 0, 1479.98, 0, 0, 0, 0, 0, 1318.51, 0, 0, 0,
    1174.66, 0, 0, 0, 0, 0, 1479.98, 0, 0, 0, 1318.51, 0, 0, 0, 0, 0,
    1318.51, 0, 0, 0, 1479.98, 0, 0, 0, 1174.66, 0, 0, 0, 0, 0, 0, 0,
    1479.98, 0, 0, 0, 1760.00, 0, 0, 0, 0, 0, 1479.98, 0, 1174.66, 0, 0, 0,
    1567.98, 0, 0, 0, 1760.00, 0, 0, 0, 1318.51, 0, 0, 0, 1479.98, 0, 0, 0,
    1174.66, 0, 0, 0, 1479.98, 0, 0, 0, 1760.00, 0, 0, 0, 1479.98, 0, 0, 0,
    1318.51, 0, 1479.98, 0, 1760.00, 0, 1318.51, 0, 1174.66, 0, 0, 0, 0, 0, 0, 0,
  ],
  pad: [
    [293.66, 440.00, 739.99], [329.63, 493.88, 659.25], [392.00, 587.33, 739.99], [329.63, 440.00, 659.25],
    [293.66, 440.00, 739.99], 0, [392.00, 587.33, 880.00], [329.63, 440.00, 659.25],
    [246.94, 369.99, 587.33], [293.66, 440.00, 659.25], [329.63, 493.88, 739.99], 0,
    [220.00, 329.63, 587.33], [246.94, 369.99, 587.33], [293.66, 440.00, 659.25], [220.00, 329.63, 587.33],
    [293.66, 440.00, 739.99], 0, [392.00, 587.33, 880.00], [329.63, 440.00, 659.25],
    [392.00, 493.88, 783.99], 0, [329.63, 493.88, 659.25], [293.66, 440.00, 587.33],
    [246.94, 369.99, 659.25], 0, [329.63, 493.88, 739.99], [392.00, 587.33, 880.00],
    [329.63, 493.88, 659.25], 0, [220.00, 329.63, 587.33], [293.66, 440.00, 587.33],
  ],
};

// C minor energetic 128-step (8-bar) chiptune pattern for arcade titles.
const ARCADE_BASS = [
  130.81, 0, 130.81, 0, 155.56, 0, 130.81, 0, 174.61, 0, 155.56, 0, 196.00, 0, 155.56, 0,
  116.54, 0, 116.54, 0, 146.83, 0, 116.54, 0, 130.81, 0, 146.83, 0, 155.56, 0, 130.81, 0,
  103.83, 0, 103.83, 0, 130.81, 0, 103.83, 0, 116.54, 0, 116.54, 0, 146.83, 0, 116.54, 0,
  98.00, 0, 98.00, 0, 123.47, 0, 146.83, 0, 130.81, 0, 146.83, 0, 155.56, 0, 196.00, 0,
  130.81, 0, 196.00, 0, 130.81, 0, 155.56, 0, 174.61, 0, 207.65, 0, 174.61, 0, 196.00, 0,
  116.54, 0, 174.61, 0, 116.54, 0, 146.83, 0, 155.56, 0, 196.00, 0, 155.56, 0, 130.81, 0,
  103.83, 0, 155.56, 0, 103.83, 0, 130.81, 0, 116.54, 0, 174.61, 0, 146.83, 0, 116.54, 0,
  98.00, 0, 146.83, 0, 196.00, 0, 146.83, 0, 130.81, 0, 155.56, 0, 196.00, 0, 123.47, 0,
];
const ARCADE_LEAD = [
  523.25, 0, 622.25, 783.99, 0, 622.25, 587.33, 0, 523.25, 622.25, 783.99, 1046.50, 0, 932.33, 783.99, 0,
  466.16, 0, 587.33, 698.46, 0, 587.33, 523.25, 0, 622.25, 0, 587.33, 0, 523.25, 0, 392.00, 0,
  415.30, 0, 523.25, 622.25, 0, 523.25, 466.16, 0, 466.16, 587.33, 698.46, 0, 587.33, 466.16, 0, 0,
  392.00, 0, 493.88, 587.33, 783.99, 0, 622.25, 0, 523.25, 0, 587.33, 0, 622.25, 0, 783.99, 0,
  1046.50, 0, 932.33, 783.99, 0, 622.25, 783.99, 0, 830.61, 0, 783.99, 698.46, 0, 622.25, 587.33, 0,
  932.33, 0, 783.99, 698.46, 0, 587.33, 622.25, 0, 783.99, 0, 698.46, 622.25, 0, 523.25, 0, 0,
  830.61, 0, 698.46, 622.25, 0, 523.25, 622.25, 0, 698.46, 0, 622.25, 587.33, 0, 466.16, 0, 0,
  783.99, 0, 622.25, 587.33, 493.88, 0, 587.33, 0, 523.25, 0, 622.25, 783.99, 1046.50, 0, 0, 0,
];
const ARCADE_ARP = [
  261.63, 311.13, 392.00, 523.25, 392.00, 311.13, 261.63, 392.00, 349.23, 415.30, 523.25, 698.46, 523.25, 415.30, 349.23, 523.25,
  233.08, 293.66, 349.23, 466.16, 349.23, 293.66, 233.08, 349.23, 261.63, 311.13, 392.00, 523.25, 392.00, 311.13, 261.63, 392.00,
  207.65, 261.63, 311.13, 415.30, 311.13, 261.63, 207.65, 311.13, 233.08, 293.66, 349.23, 466.16, 349.23, 293.66, 233.08, 349.23,
  196.00, 246.94, 293.66, 392.00, 293.66, 246.94, 196.00, 293.66, 261.63, 311.13, 392.00, 523.25, 392.00, 311.13, 392.00, 523.25,
];

// D Dorian atmospheric 64-step (4-bar) underground bells & bass for cavern / realm quests.
const CAVERN_BASS = [
  146.83, 0, 0, 0, 0, 0, 146.83, 0, 174.61, 0, 0, 0, 0, 0, 164.81, 0,
  130.81, 0, 0, 0, 0, 0, 130.81, 0, 110.00, 0, 0, 0, 130.81, 0, 0, 0,
  116.54, 0, 0, 0, 0, 0, 130.81, 0, 146.83, 0, 0, 0, 0, 0, 164.81, 0,
  110.00, 0, 0, 0, 146.83, 0, 0, 0, 130.81, 0, 0, 0, 110.00, 0, 0, 0,
];
const CAVERN_BELL = [
  587.33, 0, 0, 698.46, 0, 0, 880.00, 0, 0, 0, 783.99, 0, 0, 659.25, 0, 0,
  523.25, 0, 0, 659.25, 0, 0, 783.99, 0, 0, 0, 659.25, 0, 587.33, 0, 0, 0,
  466.16, 0, 0, 587.33, 0, 0, 698.46, 0, 0, 0, 880.00, 0, 0, 783.99, 0, 0,
  659.25, 0, 0, 587.33, 0, 0, 523.25, 0, 440.00, 0, 0, 0, 587.33, 0, 0, 0,
];
const CAVERN_ARP = [
  293.66, 0, 440.00, 0, 523.25, 0, 440.00, 0, 349.23, 0, 440.00, 0, 523.25, 0, 659.25, 0,
  261.63, 0, 392.00, 0, 440.00, 0, 392.00, 0, 220.00, 0, 329.63, 0, 440.00, 0, 329.63, 0,
  233.08, 0, 349.23, 0, 440.00, 0, 349.23, 0, 293.66, 0, 440.00, 0, 587.33, 0, 440.00, 0,
  220.00, 0, 329.63, 0, 392.00, 0, 329.63, 0, 261.63, 0, 329.63, 0, 293.66, 0, 0, 0,
];
const CAVERN_CHORDS = [
  [293.66, 440.00, 523.25], [349.23, 440.00, 587.33], [261.63, 392.00, 493.88], [220.00, 329.63, 440.00],
  [233.08, 349.23, 440.00], [293.66, 440.00, 587.33], [220.00, 329.63, 523.25], [220.00, 293.66, 440.00],
];

// Warm G major 64-step (4-bar) acoustic parlor loop for tabletop / cards / puzzles.
const PARLOR_BASS = [
  196.00, 0, 0, 0, 246.94, 0, 0, 0, 293.66, 0, 0, 0, 246.94, 0, 0, 0,
  164.81, 0, 0, 0, 220.00, 0, 0, 0, 146.83, 0, 0, 0, 196.00, 0, 0, 0,
  130.81, 0, 0, 0, 164.81, 0, 0, 0, 196.00, 0, 0, 0, 246.94, 0, 0, 0,
  220.00, 0, 0, 0, 196.00, 0, 0, 0, 146.83, 0, 0, 0, 196.00, 0, 0, 0,
];
const PARLOR_PLUCK = [
  392.00, 0, 493.88, 0, 587.33, 0, 0, 0, 783.99, 0, 587.33, 0, 493.88, 0, 0, 0,
  329.63, 0, 440.00, 0, 587.33, 0, 0, 0, 659.25, 0, 587.33, 0, 493.88, 0, 0, 0,
  523.25, 0, 659.25, 0, 783.99, 0, 0, 0, 659.25, 0, 587.33, 0, 493.88, 0, 0, 0,
  440.00, 0, 523.25, 0, 587.33, 0, 659.25, 0, 587.33, 0, 493.88, 0, 392.00, 0, 0, 0,
];
const PARLOR_BELL = [
  783.99, 0, 0, 0, 0, 0, 0, 0, 987.77, 0, 0, 0, 0, 0, 0, 0,
  659.25, 0, 0, 0, 0, 0, 0, 0, 739.99, 0, 0, 0, 783.99, 0, 0, 0,
  1046.50, 0, 0, 0, 0, 0, 0, 0, 987.77, 0, 0, 0, 0, 0, 0, 0,
  880.00, 0, 0, 0, 739.99, 0, 0, 0, 783.99, 0, 0, 0, 0, 0, 0, 0,
];
const PARLOR_CHORDS = [
  [196.00, 293.66, 493.88], [196.00, 329.63, 493.88], [164.81, 246.94, 392.00], [146.83, 293.66, 369.99],
  [130.81, 261.63, 392.00], [196.00, 293.66, 493.88], [220.00, 329.63, 392.00], [146.83, 293.66, 369.99],
];

// A minor driving 128-step (8-bar) synthwave bassline & soaring saw lead.
const SYNTH_BASS = [
  110.00, 0, 110.00, 0, 110.00, 0, 110.00, 0, 110.00, 0, 110.00, 0, 110.00, 130.81, 146.83, 0,
  87.31, 0, 87.31, 0, 87.31, 0, 87.31, 0, 87.31, 0, 87.31, 0, 98.00, 0, 110.00, 0,
  130.81, 0, 130.81, 0, 130.81, 0, 130.81, 0, 130.81, 0, 130.81, 0, 146.83, 0, 130.81, 0,
  98.00, 0, 98.00, 0, 98.00, 0, 98.00, 0, 98.00, 0, 110.00, 0, 123.47, 0, 98.00, 0,
  110.00, 0, 220.00, 0, 110.00, 0, 220.00, 0, 110.00, 0, 196.00, 0, 164.81, 0, 130.81, 0,
  87.31, 0, 174.61, 0, 87.31, 0, 174.61, 0, 87.31, 0, 164.81, 0, 130.81, 0, 110.00, 0,
  130.81, 0, 261.63, 0, 130.81, 0, 261.63, 0, 130.81, 0, 246.94, 0, 196.00, 0, 164.81, 0,
  98.00, 0, 196.00, 0, 98.00, 0, 196.00, 0, 123.47, 0, 146.83, 0, 164.81, 0, 98.00, 0,
];
const SYNTH_LEAD = [
  440.00, 0, 0, 0, 523.25, 0, 659.25, 0, 0, 0, 587.33, 0, 523.25, 0, 493.88, 0,
  523.25, 0, 0, 0, 659.25, 0, 698.46, 0, 0, 0, 659.25, 0, 523.25, 0, 440.00, 0,
  523.25, 0, 0, 0, 783.99, 0, 659.25, 0, 0, 0, 587.33, 0, 523.25, 0, 0, 0,
  493.88, 0, 587.33, 0, 783.99, 0, 659.25, 0, 587.33, 0, 493.88, 0, 440.00, 0, 0, 0,
  880.00, 0, 0, 0, 783.99, 0, 659.25, 0, 0, 0, 587.33, 0, 659.25, 0, 783.99, 0,
  698.46, 0, 0, 0, 659.25, 0, 523.25, 0, 0, 0, 587.33, 0, 659.25, 0, 0, 0,
  783.99, 0, 0, 0, 880.00, 0, 987.77, 0, 0, 0, 880.00, 0, 783.99, 0, 659.25, 0,
  587.33, 0, 659.25, 0, 783.99, 0, 659.25, 0, 587.33, 0, 493.88, 0, 440.00, 0, 0, 0,
];
const SYNTH_ARP = [
  220.00, 261.63, 329.63, 440.00, 220.00, 261.63, 329.63, 440.00, 220.00, 261.63, 329.63, 440.00, 261.63, 329.63, 440.00, 523.25,
  174.61, 220.00, 261.63, 349.23, 174.61, 220.00, 261.63, 349.23, 174.61, 220.00, 261.63, 349.23, 220.00, 261.63, 349.23, 440.00,
  261.63, 329.63, 392.00, 523.25, 261.63, 329.63, 392.00, 523.25, 261.63, 329.63, 392.00, 523.25, 329.63, 392.00, 523.25, 659.25,
  196.00, 246.94, 293.66, 392.00, 196.00, 246.94, 293.66, 392.00, 196.00, 246.94, 293.66, 392.00, 246.94, 293.66, 392.00, 493.88,
];
const SYNTH_CHORDS = [
  [220.00, 261.63, 329.63], [174.61, 220.00, 261.63], [261.63, 329.63, 392.00], [196.00, 246.94, 293.66],
];

// E minor thoughtful 64-step (4-bar) harmonic arpeggios & pulse for tactics / strategy.
const TACTICS_BASS = [
  164.81, 0, 0, 0, 164.81, 0, 0, 0, 196.00, 0, 0, 0, 185.00, 0, 0, 0,
  146.83, 0, 0, 0, 146.83, 0, 0, 0, 130.81, 0, 0, 0, 123.47, 0, 0, 0,
  164.81, 0, 0, 0, 246.94, 0, 0, 0, 196.00, 0, 0, 0, 220.00, 0, 0, 0,
  146.83, 0, 0, 0, 185.00, 0, 0, 0, 123.47, 0, 0, 0, 164.81, 0, 0, 0,
];
const TACTICS_ARP = [
  329.63, 0, 392.00, 493.88, 0, 392.00, 493.88, 0, 392.00, 0, 493.88, 587.33, 0, 493.88, 369.99, 0,
  293.66, 0, 369.99, 440.00, 0, 369.99, 440.00, 0, 261.63, 0, 329.63, 392.00, 0, 246.94, 329.63, 0,
  329.63, 0, 493.88, 659.25, 0, 493.88, 587.33, 0, 392.00, 0, 493.88, 659.25, 0, 440.00, 587.33, 0,
  293.66, 0, 440.00, 587.33, 0, 369.99, 493.88, 0, 246.94, 0, 369.99, 493.88, 0, 329.63, 0, 0,
];
const TACTICS_BELL = [
  659.25, 0, 0, 0, 0, 0, 739.99, 0, 783.99, 0, 0, 0, 659.25, 0, 0, 0,
  587.33, 0, 0, 0, 0, 0, 659.25, 0, 523.25, 0, 0, 0, 493.88, 0, 0, 0,
  659.25, 0, 0, 0, 783.99, 0, 0, 0, 987.77, 0, 0, 0, 880.00, 0, 0, 0,
  739.99, 0, 0, 0, 659.25, 0, 587.33, 0, 493.88, 0, 0, 0, 659.25, 0, 0, 0,
];
const TACTICS_CHORDS = [
  [164.81, 246.94, 392.00], [196.00, 246.94, 369.99], [146.83, 220.00, 369.99], [130.81, 246.94, 329.63],
];

// D harmonic minor / Phrygian urgent 128-step (8-bar) boss battle theme.
const BOSS_BASS = [
  146.83, 146.83, 0, 146.83, 155.56, 0, 146.83, 0, 146.83, 146.83, 0, 146.83, 174.61, 0, 164.81, 0,
  116.54, 116.54, 0, 116.54, 130.81, 0, 116.54, 0, 110.00, 110.00, 0, 110.00, 138.59, 0, 164.81, 0,
  146.83, 146.83, 0, 146.83, 185.00, 0, 174.61, 0, 155.56, 155.56, 0, 155.56, 146.83, 0, 138.59, 0,
  110.00, 110.00, 138.59, 0, 164.81, 0, 220.00, 0, 110.00, 0, 116.54, 0, 130.81, 0, 138.59, 0,
  146.83, 0, 220.00, 146.83, 155.56, 0, 233.08, 155.56, 146.83, 0, 220.00, 146.83, 174.61, 0, 261.63, 0,
  116.54, 0, 233.08, 116.54, 130.81, 0, 261.63, 130.81, 110.00, 0, 220.00, 110.00, 138.59, 164.81, 220.00, 0,
  155.56, 0, 233.08, 155.56, 146.83, 0, 220.00, 146.83, 116.54, 0, 174.61, 116.54, 110.00, 0, 164.81, 0,
  110.00, 110.00, 0, 138.59, 164.81, 0, 220.00, 164.81, 146.83, 0, 138.59, 0, 116.54, 0, 110.00, 0,
];
const BOSS_LEAD = [
  587.33, 0, 622.25, 0, 587.33, 0, 523.25, 466.16, 440.00, 0, 554.37, 0, 587.33, 0, 0, 0,
  698.46, 0, 622.25, 0, 587.33, 0, 466.16, 0, 554.37, 0, 440.00, 0, 659.25, 0, 0, 0,
  880.00, 0, 783.99, 698.46, 622.25, 0, 587.33, 0, 698.46, 0, 622.25, 587.33, 554.37, 0, 440.00, 0,
  554.37, 587.33, 659.25, 0, 880.00, 0, 659.25, 0, 554.37, 0, 622.25, 0, 587.33, 0, 0, 0,
  1174.66, 0, 1108.73, 880.00, 932.33, 0, 880.00, 0, 783.99, 0, 698.46, 622.25, 587.33, 0, 880.00, 0,
  932.33, 0, 880.00, 783.99, 880.00, 0, 698.46, 0, 659.25, 0, 554.37, 0, 880.00, 0, 0, 0,
  932.33, 0, 880.00, 783.99, 698.46, 0, 622.25, 0, 587.33, 0, 698.46, 0, 880.00, 0, 1108.73, 0,
  1174.66, 0, 932.33, 0, 880.00, 0, 659.25, 0, 554.37, 0, 622.25, 0, 587.33, 0, 0, 0,
];
const BOSS_ARP = [
  293.66, 440.00, 587.33, 440.00, 311.13, 466.16, 622.25, 466.16, 293.66, 440.00, 587.33, 440.00, 277.18, 440.00, 554.37, 440.00,
  233.08, 349.23, 466.16, 349.23, 261.63, 392.00, 523.25, 392.00, 220.00, 329.63, 440.00, 329.63, 277.18, 329.63, 554.37, 440.00,
];

// Classic C major / A minor 128-step (8-bar) NES-style 8-bit cabinet theme.
const RETRO_BASS = [
  130.81, 0, 196.00, 0, 130.81, 0, 196.00, 0, 174.61, 0, 261.63, 0, 174.61, 0, 196.00, 0,
  220.00, 0, 164.81, 0, 220.00, 0, 164.81, 0, 196.00, 0, 146.83, 0, 196.00, 0, 146.83, 0,
  174.61, 0, 130.81, 0, 174.61, 0, 130.81, 0, 130.81, 0, 196.00, 0, 130.81, 0, 196.00, 0,
  146.83, 0, 220.00, 0, 196.00, 0, 146.83, 0, 130.81, 0, 164.81, 0, 196.00, 0, 130.81, 0,
  220.00, 0, 130.81, 0, 220.00, 0, 164.81, 0, 174.61, 0, 130.81, 0, 174.61, 0, 220.00, 0,
  196.00, 0, 123.47, 0, 196.00, 0, 146.83, 0, 130.81, 0, 196.00, 0, 164.81, 0, 130.81, 0,
  146.83, 0, 174.61, 0, 220.00, 0, 174.61, 0, 164.81, 0, 196.00, 0, 246.94, 0, 196.00, 0,
  174.61, 0, 196.00, 0, 220.00, 0, 246.94, 0, 261.63, 0, 196.00, 0, 130.81, 0, 0, 0,
];
const RETRO_LEAD = [
  523.25, 0, 659.25, 783.99, 0, 659.25, 1046.50, 0, 880.00, 0, 783.99, 659.25, 0, 587.33, 523.25, 0,
  440.00, 0, 523.25, 659.25, 0, 587.33, 523.25, 0, 392.00, 0, 493.88, 587.33, 0, 659.25, 587.33, 0,
  523.25, 0, 659.25, 880.00, 0, 783.99, 659.25, 0, 523.25, 659.25, 783.99, 1046.50, 0, 987.77, 783.99, 0,
  659.25, 0, 587.33, 523.25, 587.33, 0, 783.99, 0, 523.25, 0, 392.00, 0, 523.25, 0, 0, 0,
  880.00, 0, 987.77, 1046.50, 0, 880.00, 783.99, 0, 698.46, 0, 880.00, 1046.50, 0, 880.00, 698.46, 0,
  783.99, 0, 880.00, 987.77, 0, 783.99, 659.25, 0, 523.25, 0, 659.25, 783.99, 0, 659.25, 0, 0,
  587.33, 0, 698.46, 880.00, 0, 783.99, 698.46, 0, 659.25, 0, 783.99, 987.77, 0, 880.00, 783.99, 0,
  880.00, 0, 987.77, 0, 1046.50, 0, 987.77, 0, 1046.50, 0, 783.99, 0, 523.25, 0, 0, 0,
];
const RETRO_HARMONY = [
  329.63, 0, 392.00, 523.25, 0, 392.00, 659.25, 0, 523.25, 0, 440.00, 392.00, 0, 349.23, 329.63, 0,
  261.63, 0, 329.63, 440.00, 0, 392.00, 329.63, 0, 246.94, 0, 293.66, 392.00, 0, 493.88, 392.00, 0,
  349.23, 0, 440.00, 523.25, 0, 493.88, 392.00, 0, 329.63, 392.00, 523.25, 659.25, 0, 587.33, 493.88, 0,
  392.00, 0, 349.23, 329.63, 349.23, 0, 493.88, 0, 329.63, 0, 261.63, 0, 329.63, 0, 0, 0,
];

function renderSample(duration, fn) {
  const frames = Math.max(1, Math.round(SAMPLE_RATE * duration));
  const data = new Float32Array(frames);
  let state = 0;
  for (let i = 0; i < frames; i++) {
    const t = i / SAMPLE_RATE;
    state = fn(t, i, state, frames, data);
  }
  return data;
}

function buildNoiseArray(seconds = 0.5) {
  const len = Math.max(1, Math.round(SAMPLE_RATE * seconds));
  const data = new Float32Array(len);
  for (let i = 0; i < len; i++) data[i] = Math.random() * 2 - 1;
  return data;
}

function buildMusicSamples() {
  const kick = renderSample(0.22, (t, _i, _s, _n, out) => {
    const env = Math.exp(-t * 19);
    const freq = 104 - 58 * Math.min(1, t / 0.085);
    out[_i] = Math.sin(2 * Math.PI * freq * t) * env * 0.58;
  });
  const rim = renderSample(0.06, (t, _i, _s, _n, out) => {
    const env = Math.exp(-t * 78);
    out[_i] = (Math.sin(2 * Math.PI * 1080 * t) * 0.55 + Math.sin(2 * Math.PI * 1760 * t) * 0.25) * env * 0.30;
  });
  let salt = 0x5d17;
  const nextRand = () => {
    salt = (salt * 1664525 + 1013904223) >>> 0;
    return ((salt >>> 16) / 65535) * 2 - 1;
  };
  const shaker = renderSample(0.045, (t, i, state, _n, out) => {
    const raw = nextRand();
    const env = Math.exp(-t * 68);
    out[i] = (raw - state * 0.72) * env * 0.14;
    return raw;
  });
  const snare = renderSample(0.14, (t, i, state, _n, out) => {
    const raw = nextRand();
    const noiseEnv = Math.exp(-t * 28);
    const bodyEnv = Math.exp(-t * 42);
    const body = Math.sin(2 * Math.PI * (190 - 50 * Math.min(1, t / 0.06)) * t) * bodyEnv * 0.36;
    out[i] = ((raw - state * 0.45) * noiseEnv * 0.26) + body;
    return raw;
  });
  const hihat = renderSample(0.032, (t, i, state, _n, out) => {
    const raw = nextRand();
    const env = Math.exp(-t * 95);
    out[i] = (raw - state * 0.85) * env * 0.14;
    return raw;
  });
  const bass = renderSample(0.38, (t, i, _s, _n, out) => {
    const env = Math.min(1, t / 0.008) * Math.exp(-t * 8.5);
    const ph = 2 * Math.PI * 220 * t;
    out[i] = (Math.sin(ph) * 0.72 + Math.sin(ph * 2) * 0.22) * env * 0.50;
  });
  const sub = renderSample(0.30, (t, i, _s, _n, out) => {
    const env = Math.min(1, t / 0.005) * Math.exp(-t * 7.2);
    const ph = 2 * Math.PI * 110 * t;
    const sawVal = 2 * ((110 * t) % 1) - 1;
    out[i] = (Math.sin(ph) * 0.62 + sawVal * 0.24 + Math.sin(ph * 2) * 0.14) * env * 0.48;
  });
  const keys = renderSample(0.34, (t, i, _s, _n, out) => {
    const env = Math.min(1, t / 0.01) * Math.exp(-t * 7.8);
    const ph = 2 * Math.PI * 440 * t;
    out[i] = (Math.sin(ph) * 0.78 + Math.sin(ph * 2) * 0.16 + Math.sin(ph * 3) * 0.04) * env * 0.34;
  });
  const bell = renderSample(0.46, (t, i, _s, _n, out) => {
    const env = Math.min(1, t / 0.006) * Math.exp(-t * 6.5);
    const ph = 2 * Math.PI * 880 * t;
    out[i] = (Math.sin(ph) * 0.72 + Math.sin(ph * 2) * 0.20) * env * 0.28;
  });
  const pluck = renderSample(0.28, (t, i, _s, _n, out) => {
    const env = Math.min(1, t / 0.004) * Math.exp(-t * 11.5);
    const ph = 2 * Math.PI * 440 * t;
    const tri = 2 * Math.abs(2 * ((440 * t) % 1) - 1) - 1;
    out[i] = (Math.sin(ph) * 0.65 + tri * 0.28) * env * 0.32;
  });
  const square = renderSample(0.22, (t, i, _s, _n, out) => {
    const env = Math.min(1, t / 0.003) * Math.exp(-t * 9.5);
    const phase = (440 * t) % 1;
    const sq = phase < 0.5 ? 0.85 : -0.85;
    out[i] = (sq * 0.65 + Math.sin(2 * Math.PI * 440 * t) * 0.35) * env * 0.28;
  });
  const pulse = renderSample(0.18, (t, i, _s, _n, out) => {
    const env = Math.min(1, t / 0.003) * Math.exp(-t * 12.5);
    const phase = (440 * t) % 1;
    const p25 = phase < 0.25 ? 0.9 : -0.35;
    out[i] = (p25 * 0.62 + Math.sin(2 * Math.PI * 440 * t) * 0.28) * env * 0.26;
  });
  const saw = renderSample(0.32, (t, i, _s, _n, out) => {
    const env = Math.min(1, t / 0.008) * Math.exp(-t * 6.2);
    const ph = 2 * Math.PI * 440 * t;
    // Softened additive saw (5 harmonics) avoids harsh aliasing.
    const val = Math.sin(ph) * 0.55 + Math.sin(ph * 2) * 0.26 + Math.sin(ph * 3) * 0.14 + Math.sin(ph * 4) * 0.08 + Math.sin(ph * 5) * 0.05;
    out[i] = val * env * 0.30;
  });
  return { kick, rim, shaker, snare, hihat, bass, sub, keys, bell, pluck, square, pulse, saw };
}

class SharedAudioEngine {
  constructor() {
    this.prefs = this.#readPrefs();
    this.ctx = null;
    this.compressor = null;
    this.masterGain = null;
    this.sfxGain = null;
    this.musicGain = null;
    this.noiseBuffer = null;
    this.musicBuffers = null;
    this.primed = false;
    this.voices = 0;
    this.prefsListeners = new Set();
    this.captionListeners = new Set();
    this.lastPlayed = new Map();

    // Active music state
    this.musicTimer = null;
    this.musicActive = false;
    this.musicTheme = "harbor";
    this.musicStage = 1;
    this.musicIntensity = 0;
    this.musicBoss = false;
    this.musicStep = 0;
    this.musicNextAt = 0;

    // Android MessagePort bridge (`id.audio/v1`)
    this.androidPort = null;
    this.androidStringMode = false;
    this._androidMessageHandler = null;
    this.remoteState = { handlesSfx: false, handlesMusic: false };

    this.#bindStorageAndPort();
  }

  #readPrefs() {
    const s = storage();
    if (!s) return { ...audioDefaults };
    try {
      const saved = s.getItem(audioKey);
      return saved ? normalizeAudioPrefs(JSON.parse(saved)) : { ...audioDefaults };
    } catch {
      return { ...audioDefaults };
    }
  }

  #bindStorageAndPort() {
    if (typeof globalThis.addEventListener !== "function") return;
    globalThis.addEventListener("storage", event => {
      if (event.key !== audioKey && event.key !== null) return;
      this.prefs = this.#readPrefs();
      this.#syncBusGains();
      this.#emitPrefs();
    });
    globalThis.addEventListener("message", event => {
      const port = event?.ports?.[0];
      if (!port) return;
      let data = event.data;
      let stringMode = false;
      if (typeof data === "string") {
        if (!data || data.length > ANDROID_AUDIO_MAX_CHARS) return;
        stringMode = true;
        if (data !== "id.audio/v1") {
          try { data = JSON.parse(data); } catch { return; }
        }
      }
      const channel = typeof data === "string" ? data : data?.channel;
      if (channel !== "id.audio/v1") return;
      this.attachAndroidBridge(port, { stringMode });
    });
    if (globalThis.__idAudioPort) {
      this.attachAndroidBridge(globalThis.__idAudioPort, {
        stringMode: Boolean(globalThis.__idAudioPortStringMode),
      });
    }
  }

  attachAndroidBridge(port, options = {}) {
    if (!port || typeof port.postMessage !== "function") return;
    if (this.androidPort === port) {
      if (options && typeof options === "object" && "stringMode" in options) {
        this.androidStringMode = Boolean(options.stringMode);
      }
      return port;
    }
    if (this.androidPort) this.detachAndroidBridge();
    this.androidPort = port;
    this.androidStringMode = Boolean(options?.stringMode);
    const handler = event => {
      if (this.androidPort !== port) return;
      this.#handleAndroidMessage(event?.data);
    };
    this._androidMessageHandler = handler;
    if (typeof port.addEventListener === "function") {
      port.addEventListener("message", handler);
    } else if ("onmessage" in port) {
      port.onmessage = handler;
    }
    try { port.start?.(); } catch {}
    this.#postAndroid({ type: "prefs", prefs: this.prefs });
    return port;
  }

  detachAndroidBridge() {
    const old = this.androidPort;
    if (old && this._androidMessageHandler) {
      if (typeof old.removeEventListener === "function") {
        try { old.removeEventListener("message", this._androidMessageHandler); } catch {}
      }
      if ("onmessage" in old && old.onmessage === this._androidMessageHandler) {
        try { old.onmessage = null; } catch {}
      }
    }
    this._androidMessageHandler = null;
    this.androidPort = null;
    this.androidStringMode = false;
    this.remoteState = { handlesSfx: false, handlesMusic: false };
  }

  #handleAndroidMessage(raw) {
    let msg = raw;
    if (typeof raw === "string") {
      if (!raw || raw.length > ANDROID_AUDIO_MAX_CHARS) return;
      try { msg = JSON.parse(raw); } catch { return; }
      if (msg && typeof msg === "object" && !Array.isArray(msg) && typeof msg.type === "string") {
        this.androidStringMode = true;
      }
    }
    if (!msg || typeof msg !== "object") return;
    if (msg.type === "hello") {
      this.remoteState = {
        handlesSfx: Boolean(msg.handlesSfx),
        handlesMusic: Boolean(msg.handlesMusic),
      };
      if (this.musicActive) {
        this.#postAndroid({
          type: "music",
          state: "start",
          theme: this.effectiveTheme,
          stage: this.musicStage,
          intensity: this.musicIntensity,
          boss: this.musicBoss,
        });
      }
    } else if (msg.type === "setPrefs" && msg.prefs) {
      this.setPrefs(msg.prefs, { fromAndroid: true });
    } else if (msg.type === "mute") {
      this.setPrefs({ sfx: false, music: false }, { fromAndroid: true });
    } else if (msg.type === "haptic") {
      // Acknowledgement / no-op from host.
    }
  }

  #postAndroid(payload) {
    if (!this.androidPort) return;
    try {
      this.androidPort.postMessage(this.androidStringMode ? JSON.stringify(payload) : payload);
    } catch {
      this.detachAndroidBridge();
    }
  }

  #syncBusGains() {
    if (!this.ctx || !this.sfxGain || !this.musicGain) return;
    const now = this.ctx.currentTime;
    const sVol = this.prefs.sfx ? this.prefs.sfxVolume : 0;
    const mVol = this.musicForced ? (this.prefs.musicVolume || audioDefaults.musicVolume) : (this.prefs.music ? this.prefs.musicVolume : 0);
    if (typeof this.sfxGain.gain?.setTargetAtTime === "function") {
      this.sfxGain.gain.setTargetAtTime(sVol, now, 0.015);
      this.musicGain.gain.setTargetAtTime(mVol, now, 0.025);
    } else {
      if (this.sfxGain.gain) this.sfxGain.gain.value = sVol;
      if (this.musicGain.gain) this.musicGain.gain.value = mVol;
    }
  }

  #emitPrefs() {
    const snap = this.getPrefs();
    for (const listener of this.prefsListeners) {
      try { listener(snap); } catch {}
    }
    if (typeof globalThis.dispatchEvent === "function" && typeof globalThis.CustomEvent === "function") {
      try {
        globalThis.dispatchEvent(new globalThis.CustomEvent("id-audio", { detail: snap }));
      } catch {}
    }
  }

  getPrefs() {
    return { ...this.prefs };
  }

  setPrefs(patch, options = {}) {
    const next = normalizeAudioPrefs({ ...this.prefs, ...patch });
    this.prefs = next;
    const s = storage();
    if (s) {
      try { s.setItem(audioKey, JSON.stringify(next)); } catch {}
    }
    this.#syncBusGains();
    if (!options?.fromAndroid) {
      this.#postAndroid({ type: "prefs", prefs: next, userInitiated: true });
    }
    if (!next.music && this.musicActive && !this.musicForced) {
      this.#haltMusicLoop();
    } else if (next.music && this.musicActive && !this.musicTimer && !this.remoteState.handlesMusic) {
      const ctx = this.unlock();
      if (ctx) {
        this.#syncBusGains();
        this.musicNextAt = ctx.currentTime + 0.04;
        this.musicTimer = setInterval(() => this.#pumpMusic(), 45);
        this.#pumpMusic();
      }
    }
    this.#emitPrefs();
    return this.getPrefs();
  }

  onPrefs(listener) {
    this.prefsListeners.add(listener);
    return () => this.prefsListeners.delete(listener);
  }

  onCaption(listener) {
    this.captionListeners.add(listener);
    return () => this.captionListeners.delete(listener);
  }

  #emitCaption(cue, custom) {
    if (!this.prefs.captions) return;
    const text = custom || CAPTION_LABELS[cue] || String(cue || "");
    if (!text) return;
    const event = { cue, text, at: Date.now() };
    for (const fn of this.captionListeners) {
      try { fn(event); } catch {}
    }
  }

  getContext() {
    if (this.ctx) return this.ctx;
    const Ctor = audioCtor();
    if (!Ctor) return null;
    try {
      const ctx = new Ctor();
      this.ctx = ctx;
      const dest = ctx.destination;
      const master = ctx.createGain();
      const sfx = ctx.createGain();
      const music = ctx.createGain();
      let busTarget = master;
      if (typeof ctx.createDynamicsCompressor === "function") {
        const comp = ctx.createDynamicsCompressor();
        comp.threshold.value = -12;
        comp.knee.value = 12;
        comp.ratio.value = 4;
        comp.attack.value = 0.003;
        comp.release.value = 0.16;
        comp.connect(dest);
        master.connect(comp);
        this.compressor = comp;
      } else {
        master.connect(dest);
      }
      master.gain.value = 0.92;
      sfx.gain.value = this.prefs.sfx ? this.prefs.sfxVolume : 0;
      music.gain.value = this.prefs.music ? this.prefs.musicVolume : 0;
      sfx.connect(busTarget);
      music.connect(busTarget);
      this.masterGain = master;
      this.sfxGain = sfx;
      this.musicGain = music;
      return ctx;
    } catch {
      return null;
    }
  }

  unlock() {
    const ctx = this.getContext();
    this.#postAndroid({ type: "unlock" });
    if (!ctx) return null;
    if (!this.primed) {
      this.primed = true;
      try {
        const buf = ctx.createBuffer(1, 1, ctx.sampleRate || SAMPLE_RATE);
        const src = ctx.createBufferSource();
        src.buffer = buf;
        src.connect(ctx.destination);
        src.start(0);
      } catch {}
    }
    if (ctx.state === "suspended") {
      try { Promise.resolve(ctx.resume()).catch(() => {}); } catch {}
    }
    return ctx;
  }

  #ensureNoise(ctx) {
    if (this.noiseBuffer) return this.noiseBuffer;
    const raw = buildNoiseArray(0.5);
    const buf = ctx.createBuffer(1, raw.length, SAMPLE_RATE);
    if (typeof buf.copyToChannel === "function") buf.copyToChannel(raw, 0);
    else buf.getChannelData(0).set(raw);
    this.noiseBuffer = buf;
    return buf;
  }

  #ensureMusicBuffers(ctx) {
    if (this.musicBuffers) return this.musicBuffers;
    const samples = buildMusicSamples();
    const out = {};
    for (const [key, data] of Object.entries(samples)) {
      const buf = ctx.createBuffer(1, data.length, SAMPLE_RATE);
      if (typeof buf.copyToChannel === "function") buf.copyToChannel(data, 0);
      else buf.getChannelData(0).set(data);
      out[key] = buf;
    }
    this.musicBuffers = out;
    return out;
  }

  #acquireVoice(ms) {
    if (this.voices >= MAX_VOICES) return false;
    this.voices += 1;
    setTimeout(() => {
      this.voices = Math.max(0, this.voices - 1);
    }, Math.max(20, Math.round(ms) + 25));
    return true;
  }

  #vibrate(ms) {
    if (!this.prefs.haptics || !ms || isReducedMotion()) return;
    try {
      if (typeof globalThis.navigator?.vibrate === "function") {
        globalThis.navigator.vibrate(ms);
      }
    } catch {}
  }

  playTone(opts = {}) {
    const safeOpts = opts && typeof opts === "object" ? opts : {};
    const isMusic = safeOpts.bus === "music";
    const force = Boolean(safeOpts.force);
    if (!force && !(isMusic ? this.prefs.music : this.prefs.sfx)) return false;
    const rawGain = Number(safeOpts.gain);
    if (isMusic && Number.isFinite(rawGain) && rawGain <= 0) return false;
    const rawFreq = Number(safeOpts.freq);
    const freq = Math.max(40, Math.min(4800, Number.isFinite(rawFreq) && rawFreq > 0 ? rawFreq : 440));
    const rawDuration = Number(safeOpts.duration);
    const duration = Math.max(0.02, Math.min(1.6, Number.isFinite(rawDuration) && rawDuration > 0 ? rawDuration : 0.14));
    const gainLevel = Math.max(0.005, Math.min(0.6, Number.isFinite(rawGain) && rawGain > 0 ? rawGain : 0.12));
    const type = typeof safeOpts.wave === "string" && safeOpts.wave
      ? safeOpts.wave
      : (typeof safeOpts.type === "string" && safeOpts.type ? safeOpts.type : "sine");
    const rawDelay = Number(safeOpts.delay);
    const delay = Math.max(0, Math.min(1.5, Number.isFinite(rawDelay) && rawDelay > 0 ? rawDelay : 0));
    const rawPitchEnd = Number(safeOpts.pitchEnd);
    const pitchEnd = safeOpts.pitchEnd && Number.isFinite(rawPitchEnd) && rawPitchEnd > 0
      ? Math.max(40, Math.min(4800, rawPitchEnd))
      : null;

    const handledByAndroid = isMusic ? this.remoteState.handlesMusic : this.remoteState.handlesSfx;
    if (!isMusic || handledByAndroid) {
      this.#postAndroid({
        type: "tone",
        ...(isMusic ? { bus: "music" } : {}),
        freq,
        duration,
        wave: type,
        gain: gainLevel,
        delay,
        pitchEnd,
      });
    }
    if (safeOpts.caption) this.#emitCaption("buzz", safeOpts.caption);
    if (handledByAndroid) return true;

    const ctx = this.unlock();
    const targetGain = isMusic ? this.musicGain : this.sfxGain;
    if (!ctx || !targetGain) return false;
    if (!this.#acquireVoice((delay + duration) * 1000)) return false;

    const now = ctx.currentTime + delay;
    const osc = ctx.createOscillator();
    const g = ctx.createGain();
    osc.type = type;
    osc.frequency.setValueAtTime(freq, now);
    if (pitchEnd) osc.frequency.exponentialRampToValueAtTime(Math.max(20, pitchEnd), now + duration);

    const rawAttack = Number(safeOpts.attack);
    const attack = Math.max(0.002, Math.min(0.04, Number.isFinite(rawAttack) && rawAttack > 0 ? rawAttack : 0.006));
    g.gain.setValueAtTime(0.0001, now);
    g.gain.linearRampToValueAtTime(gainLevel, now + attack);
    g.gain.exponentialRampToValueAtTime(0.0001, now + duration);

    let tail = g;
    const rawFilter = Number(safeOpts.filterFreq);
    if (Number.isFinite(rawFilter) && rawFilter > 0 && typeof ctx.createBiquadFilter === "function") {
      const f = ctx.createBiquadFilter();
      f.type = "lowpass";
      f.frequency.setValueAtTime(Math.max(40, Math.min(20000, rawFilter)), now);
      f.connect(g);
      tail = f;
    }
    osc.connect(tail);
    g.connect(targetGain);
    osc.start(now);
    osc.stop(now + duration + 0.02);
    return true;
  }

  play(cue, opts = {}) {
    if (!cue) return false;
    const safeOpts = opts && typeof opts === "object" ? opts : {};
    const force = Boolean(safeOpts.force);
    if (!force && !this.prefs.sfx) return false;

    const nowMs = Date.now();
    const minGapMs = cue === "step" || cue === "tick" || cue === "move" ? (isReducedMotion() ? 140 : 45) : 0;
    if (minGapMs > 0 && nowMs - (this.lastPlayed.get(cue) || 0) < minGapMs) return false;
    this.lastPlayed.set(cue, nowMs);

    const rawScale = Number(safeOpts.scale);
    const scale = Math.max(0.1, Math.min(2, Number.isFinite(rawScale) && rawScale > 0 ? rawScale : 1));
    const rawPitch = Number(safeOpts.pitch);
    const pitch = Math.max(0.5, Math.min(2, Number.isFinite(rawPitch) && rawPitch > 0 ? rawPitch : 1));
    const hapticMs = safeOpts.hapticMs ?? (cue === "hurt" || cue === "explosion" ? 28 : cue === "win" || cue === "complete" ? 24 : 0);
    if (hapticMs) this.#vibrate(hapticMs);
    this.#emitCaption(cue, safeOpts.caption);

    this.#postAndroid({ type: "cue", name: cue, opts: { pitch, scale } });
    if (this.remoteState.handlesSfx) return true;

    const ctx = this.unlock();
    if (!ctx || !this.sfxGain) return false;

    const t = ctx.currentTime;
    const tone = (startAt, freqStart, freqEnd, dur, wave, gain, filterFreq) => {
      if (!this.#acquireVoice((startAt - t + dur) * 1000)) return;
      const osc = ctx.createOscillator();
      const g = ctx.createGain();
      osc.type = wave;
      osc.frequency.setValueAtTime(freqStart * pitch, startAt);
      if (freqEnd !== freqStart) {
        osc.frequency.exponentialRampToValueAtTime(Math.max(20, freqEnd * pitch), startAt + dur);
      }
      g.gain.setValueAtTime(0.0001, startAt);
      g.gain.linearRampToValueAtTime(gain * scale, startAt + 0.006);
      g.gain.exponentialRampToValueAtTime(0.0001, startAt + dur);
      if (Number.isFinite(filterFreq) && filterFreq > 0 && typeof ctx.createBiquadFilter === "function") {
        const f = ctx.createBiquadFilter();
        f.type = "lowpass";
        f.frequency.setValueAtTime(Math.max(40, Math.min(20000, filterFreq)), startAt);
        osc.connect(f).connect(g);
      } else {
        osc.connect(g);
      }
      g.connect(this.sfxGain);
      osc.start(startAt);
      osc.stop(startAt + dur + 0.02);
    };

    const noise = (startAt, freq, q, dur, gain) => {
      if (!this.#acquireVoice((startAt - t + dur) * 1000)) return;
      const src = ctx.createBufferSource();
      src.buffer = this.#ensureNoise(ctx);
      let chain = src;
      if (typeof ctx.createBiquadFilter === "function") {
        const f = ctx.createBiquadFilter();
        f.type = "bandpass";
        f.frequency.setValueAtTime(freq, startAt);
        f.Q.value = q;
        chain = src.connect(f);
      }
      const g = ctx.createGain();
      g.gain.setValueAtTime(0.0001, startAt);
      g.gain.linearRampToValueAtTime(gain * scale, startAt + 0.005);
      g.gain.exponentialRampToValueAtTime(0.0001, startAt + dur);
      chain.connect(g).connect(this.sfxGain);
      src.start(startAt);
      src.stop(startAt + dur + 0.02);
    };

    switch (cue) {
      case "step":
        tone(t, 260, 175, 0.06, "triangle", 0.075);
        noise(t, 760, 1.5, 0.055, 0.045);
        break;
      case "dash":
        tone(t, 293.66, 587.33, 0.14, "sine", 0.11);
        noise(t, 1200, 1.2, 0.11, 0.065);
        break;
      case "rock":
        tone(t, 130, 82, 0.09, "triangle", 0.10);
        break;
      case "fox":
        [739.99, 987.77].forEach((hz, i) => tone(t + i * 0.065, hz, hz * 1.02, 0.11, "sine", 0.10));
        break;
      case "bear":
        tone(t, 123.47, 92.50, 0.22, "sawtooth", 0.11, 340);
        break;
      case "rabbit":
        [739.99, 880, 1174.66].forEach((hz, i) => tone(t + i * 0.045, hz, hz, 0.075, "sine", 0.09));
        break;
      case "fuel":
        [440, 587.33, 739.99].forEach((hz, i) => tone(t + i * 0.045, hz, hz, 0.10, "triangle", 0.11));
        break;
      case "star":
        [587.33, 739.99, 880, 1174.66].forEach((hz, i) => tone(t + i * 0.045, hz, hz, 0.13, "sine", 0.11));
        break;
      case "hurt":
        tone(t, 190, 82, 0.24, "sawtooth", 0.14, 420);
        noise(t, 340, 1.1, 0.18, 0.09);
        break;
      case "start":
        [293.66, 440, 587.33].forEach((hz, i) => tone(t + i * 0.045, hz, hz, 0.12, "triangle", 0.09));
        break;
      case "win":
      case "levelup":
        [587.33, 739.99, 880, 1174.66].forEach((hz, i) => tone(t + i * 0.06, hz, hz, 0.18, "triangle", 0.11));
        break;
      case "loss":
        [329.63, 293.66, 220].forEach((hz, i) => tone(t + i * 0.10, hz, hz * 0.96, 0.17, "triangle", 0.11));
        break;
      case "upgrade":
        [440, 587.33, 739.99, 880, 1174.66].forEach((hz, i) => tone(t + i * 0.055, hz, hz, 0.16, "sine", 0.11));
        break;
      case "complete":
        [587.33, 739.99, 880, 1174.66, 1479.98].forEach((hz, i) => tone(t + i * 0.065, hz, hz, 0.24, "triangle", 0.12));
        break;
      case "low":
        tone(t, 392, 349.23, 0.13, "sine", 0.085);
        break;
      case "move":
        tone(t, 330, 290, 0.055, "sine", 0.075);
        break;
      case "capture":
        tone(t, 440, 622.25, 0.09, "triangle", 0.10);
        noise(t, 1100, 1.8, 0.05, 0.04);
        break;
      case "card":
        noise(t, 1800, 1.2, 0.055, 0.07);
        tone(t, 520, 420, 0.05, "sine", 0.05);
        break;
      case "dice":
        [0, 0.045, 0.09].forEach(d => noise(t + d, 1400 + d * 4000, 1.8, 0.04, 0.075));
        break;
      case "check":
        [523.25, 659.25].forEach((hz, i) => tone(t + i * 0.06, hz, hz, 0.12, "triangle", 0.10));
        break;
      case "invalid":
        tone(t, 180, 138, 0.14, "sawtooth", 0.085, 520);
        break;
      case "draw":
        [392, 440, 392].forEach((hz, i) => tone(t + i * 0.08, hz, hz, 0.14, "sine", 0.08));
        break;
      case "shoot":
        tone(t, 760, 240, 0.09, "square", 0.065, 1600);
        break;
      case "hit":
        tone(t, 280, 110, 0.11, "triangle", 0.10);
        noise(t, 920, 1.4, 0.07, 0.05);
        break;
      case "jump":
        tone(t, 240, 520, 0.11, "sine", 0.085);
        break;
      case "score":
      case "pickup":
        [523.25, 783.99].forEach((hz, i) => tone(t + i * 0.05, hz, hz, 0.11, "triangle", 0.095));
        break;
      case "explosion":
        tone(t, 140, 48, 0.30, "sawtooth", 0.14, 380);
        noise(t, 440, 0.8, 0.28, 0.12);
        break;
      case "tick":
        tone(t, safeOpts.accent ? 987.77 : 740, safeOpts.accent ? 987.77 : 740, 0.032, "triangle", safeOpts.accent ? 0.12 : 0.085);
        break;
      case "buzz": {
        const rawBuzzFreq = Number(safeOpts.freq);
        const buzzFreq = Math.max(40, Math.min(4800, Number.isFinite(rawBuzzFreq) && rawBuzzFreq > 0 ? rawBuzzFreq : 440));
        const rawBuzzDur = Number(safeOpts.duration);
        const buzzDur = Math.max(0.05, Math.min(1.6, Number.isFinite(rawBuzzDur) && rawBuzzDur > 0 ? rawBuzzDur : 0.12));
        const buzzWave = typeof safeOpts.wave === "string" && safeOpts.wave ? safeOpts.wave : "square";
        tone(t, buzzFreq, buzzFreq, buzzDur, buzzWave, 0.075, 1400);
        break;
      }
      case "message":
        [587.33, 880].forEach((hz, i) => tone(t + i * 0.055, hz, hz, 0.09, "sine", 0.065));
        break;
      case "send":
        tone(t, 440, 587.33, 0.075, "sine", 0.065);
        break;
      case "alarm":
        [0, 0.16, 0.32].forEach(d => {
          tone(t + d, 880, 880, 0.11, "triangle", 0.13);
          tone(t + d + 0.05, 1174.66, 1174.66, 0.09, "sine", 0.09);
        });
        break;
      case "save":
        [440, 659.25].forEach((hz, i) => tone(t + i * 0.05, hz, hz, 0.09, "sine", 0.07));
        break;
      case "laser":
        tone(t, 1480, 320, 0.14, "sawtooth", 0.075, 2200);
        tone(t + 0.015, 980, 220, 0.11, "square", 0.045, 1800);
        break;
      case "land":
        tone(t, 165, 72, 0.08, "triangle", 0.09);
        noise(t, 380, 1.4, 0.05, 0.04);
        break;
      case "coin":
        tone(t, 987.77, 987.77, 0.065, "square", 0.07, 2400);
        tone(t + 0.065, 1318.51, 1318.51, 0.16, "square", 0.075, 2600);
        break;
      case "powerup":
        [523.25, 659.25, 783.99, 1046.50, 1318.51].forEach((hz, i) =>
          tone(t + i * 0.045, hz, hz * 1.03, 0.12, "square", 0.065, 2200));
        break;
      case "boss":
        [146.83, 138.59, 130.81, 110.00].forEach((hz, i) =>
          tone(t + i * 0.11, hz, hz * 0.96, 0.22, "sawtooth", 0.12, 480));
        noise(t, 300, 1.0, 0.38, 0.07);
        break;
      case "clear":
        [523.25, 659.25, 783.99, 1046.50, 1318.51].forEach((hz, i) =>
          tone(t + i * 0.06, hz, hz, 0.20, "triangle", 0.11));
        break;
      case "parry":
        tone(t, 1244.51, 1760, 0.09, "triangle", 0.11);
        tone(t + 0.02, 1864.66, 1396.91, 0.13, "sine", 0.09);
        noise(t, 2600, 2.2, 0.055, 0.05);
        break;
      case "combo": {
        const rawCombo = Number(safeOpts.combo);
        const combo = Number.isFinite(rawCombo) ? rawCombo : 1;
        const base = 523.25 * Math.pow(1.06, Math.min(12, Math.max(0, combo)));
        tone(t, base, base * 1.25, 0.10, "triangle", 0.10);
        tone(t + 0.045, base * 1.5, base * 1.5, 0.12, "sine", 0.085);
        break;
      }
      case "gameover":
        [392.00, 349.23, 329.63, 261.63].forEach((hz, i) =>
          tone(t + i * 0.13, hz, hz * 0.93, 0.20, "sawtooth", 0.095, 720));
        break;
      case "menu":
        tone(t, 659.25, 783.99, 0.05, "triangle", 0.065);
        break;
      case "place":
        tone(t, 240, 140, 0.065, "triangle", 0.085);
        noise(t, 620, 1.5, 0.035, 0.03);
        break;
      case "flip":
        noise(t, 2100, 1.6, 0.045, 0.06);
        tone(t, 440, 660, 0.055, "sine", 0.055);
        break;
      case "click":
      default:
        tone(t, 520, 440, 0.045, "sine", 0.06);
        break;
    }
    return true;
  }

  #scheduleSample(buf, when, rate = 1, gain = 0.25) {
    if (!this.ctx || !this.musicGain || !buf) return;
    if (!this.#acquireVoice(Math.max(50, (when - this.ctx.currentTime) * 1000 + 280))) return;
    const src = this.ctx.createBufferSource();
    const g = this.ctx.createGain();
    src.buffer = buf;
    src.playbackRate.value = rate;
    g.gain.value = gain;
    src.connect(g).connect(this.musicGain);
    src.start(when);
  }

  get effectiveTheme() {
    return this.musicBoss ? "boss" : this.musicTheme;
  }

  #scheduleMusicStep(stepIndex, when) {
    const ctx = this.ctx;
    if (!ctx || !this.musicGain) return;
    const bufs = this.#ensureMusicBuffers(ctx);
    const i128 = stepIndex % 128;
    const i64 = stepIndex % 64;
    const s2 = this.musicStage === 2;
    const intensity = this.musicIntensity;
    const lift = 1 + intensity * 0.35;
    const theme = this.effectiveTheme;

    if (theme === "harbor") {
      const stage = s2 ? HARBOR_STAGE2 : HARBOR_STAGE1;
      const bass = HARBOR_BASS[i128];
      if (bass) this.#scheduleSample(bufs.bass, when, bass / 220, (s2 ? 0.50 : 0.44) * lift);
      if (i128 % 4 === 0) {
        const chord = stage.pad[(i128 >> 2) % 32];
        if (chord) {
          for (const hz of chord) {
            this.#scheduleSample(bufs.keys, when, hz / 440, (s2 ? 0.20 : 0.26) * (1 + intensity * 0.16));
          }
        }
      }
      const lead = stage.lead[i128];
      if (lead) this.#scheduleSample(bufs.bell, when, lead / 880, (s2 ? 0.28 : 0.22) * (1 + intensity * 0.25));
      const bell = stage.bell[i128];
      if (bell && (intensity > 0.20 || i128 % 16 === 0)) {
        this.#scheduleSample(bufs.bell, when, bell / 880, (s2 ? 0.20 : 0.15) * (0.7 + intensity * 0.5));
      }
      if (i128 % 4 === 0 || (s2 && intensity > 0.5 && i128 % 8 === 6)) {
        this.#scheduleSample(bufs.kick, when, s2 ? 1.08 : 0.96, (s2 ? 0.34 : 0.25) * lift);
      }
      if (i128 % 8 === 4 || (s2 && i128 % 16 === 14)) {
        this.#scheduleSample(bufs.rim, when, s2 ? 1.06 : 0.95, 0.17 + intensity * 0.12);
      }
      if (i128 % 2 === 1 && (s2 || intensity > 0.12)) {
        this.#scheduleSample(bufs.shaker, when, s2 ? 1.12 : 1.0, (s2 ? 0.20 : 0.13) + intensity * 0.14);
      }
      return;
    }

    if (theme === "arcade") {
      const bass = ARCADE_BASS[i128];
      if (bass) this.#scheduleSample(bufs.sub || bufs.bass, when, bass / (bufs.sub ? 110 : 220), 0.42 * lift);
      const lead = ARCADE_LEAD[i128];
      if (lead) this.#scheduleSample(bufs.pluck, when, lead / 440, 0.27 * (1 + intensity * 0.22));
      if (s2 || intensity > 0.30) {
        const arp = ARCADE_ARP[i64];
        if (arp && (s2 || i64 % 2 === 0)) {
          this.#scheduleSample(bufs.pulse || bufs.square || bufs.bell, when, arp / 440, 0.14 + intensity * 0.10);
        }
      }
      if (i128 % 4 === 0 || (s2 && intensity > 0.55 && i128 % 16 === 14)) {
        this.#scheduleSample(bufs.kick, when, 1.08, 0.34 * lift);
      }
      if (i128 % 8 === 4) this.#scheduleSample(bufs.snare || bufs.rim, when, 1.05, 0.22 + intensity * 0.12);
      if (i128 % 2 === 1) this.#scheduleSample(bufs.hihat || bufs.shaker, when, 1.15, 0.14 + intensity * 0.12);
      return;
    }

    if (theme === "cavern") {
      const bass = CAVERN_BASS[i64];
      if (bass) this.#scheduleSample(bufs.bass, when, bass / 220, 0.38 * (1 + intensity * 0.2));
      const bell = CAVERN_BELL[i64];
      if (bell) this.#scheduleSample(bufs.bell, when, bell / 880, 0.24 * (1 + intensity * 0.22));
      if (s2 || intensity > 0.20) {
        const arp = CAVERN_ARP[i64];
        if (arp) this.#scheduleSample(bufs.pluck, when, arp / 440, 0.12 + intensity * 0.10);
      }
      if (i64 % 8 === 0) {
        const chord = CAVERN_CHORDS[(i64 >> 3) % CAVERN_CHORDS.length];
        for (const hz of chord) this.#scheduleSample(bufs.keys, when, hz / 440, 0.13);
      }
      if ((s2 || intensity > 0.40) && i64 % 16 === 0) {
        this.#scheduleSample(bufs.kick, when, 0.78, 0.20 + intensity * 0.14);
      }
      if (intensity > 0.25 && i64 % 8 === 4) this.#scheduleSample(bufs.rim, when, 0.85, 0.12 + intensity * 0.08);
      return;
    }

    if (theme === "synthwave") {
      const bass = SYNTH_BASS[i128];
      if (bass) this.#scheduleSample(bufs.sub || bufs.bass, when, bass / (bufs.sub ? 110 : 220), 0.44 * lift);
      const lead = SYNTH_LEAD[i128];
      if (lead) this.#scheduleSample(bufs.saw || bufs.pluck, when, lead / 440, (s2 ? 0.27 : 0.22) * (1 + intensity * 0.2));
      const arp = SYNTH_ARP[i64];
      if (arp && (s2 || intensity > 0.25 || i64 % 2 === 0)) {
        this.#scheduleSample(bufs.pluck, when, arp / 440, 0.13 + intensity * 0.09);
      }
      if (i128 % 16 === 0) {
        const chord = SYNTH_CHORDS[(i128 >> 4) % SYNTH_CHORDS.length];
        for (const hz of chord) this.#scheduleSample(bufs.keys, when, hz / 440, 0.14);
      }
      if (i128 % 4 === 0) this.#scheduleSample(bufs.kick, when, 0.96, 0.36 * lift);
      if (i128 % 8 === 4) this.#scheduleSample(bufs.snare || bufs.rim, when, 0.94, 0.26 + intensity * 0.12);
      if (i128 % 2 === 1) this.#scheduleSample(bufs.hihat || bufs.shaker, when, 1.06, 0.14 + intensity * 0.12);
      return;
    }

    if (theme === "tactics") {
      const bass = TACTICS_BASS[i64];
      if (bass) this.#scheduleSample(bufs.bass, when, bass / 220, 0.34 * (1 + intensity * 0.18));
      const arp = TACTICS_ARP[i64];
      if (arp) this.#scheduleSample(bufs.pulse || bufs.pluck, when, arp / 440, 0.18 + intensity * 0.08);
      if (s2 || intensity > 0.20) {
        const bell = TACTICS_BELL[i64];
        if (bell) this.#scheduleSample(bufs.bell, when, bell / 880, 0.18 + intensity * 0.10);
      }
      if (i64 % 16 === 0) {
        const chord = TACTICS_CHORDS[(i64 >> 4) % TACTICS_CHORDS.length];
        for (const hz of chord) this.#scheduleSample(bufs.keys, when, hz / 440, 0.13);
      }
      if (i64 % 8 === 0 && (s2 || intensity > 0.25)) {
        this.#scheduleSample(bufs.kick, when, 0.90, 0.18 + intensity * 0.12);
      }
      if (i64 % 8 === 4) this.#scheduleSample(bufs.rim, when, 1.02, 0.12 + intensity * 0.08);
      return;
    }

    if (theme === "boss") {
      const bass = BOSS_BASS[i128];
      if (bass) this.#scheduleSample(bufs.sub || bufs.bass, when, bass / (bufs.sub ? 110 : 220), 0.48 * lift);
      const lead = BOSS_LEAD[i128];
      if (lead) this.#scheduleSample(bufs.saw || bufs.square || bufs.pluck, when, lead / 440, 0.30 * lift);
      const arp = BOSS_ARP[stepIndex % BOSS_ARP.length];
      if (arp) this.#scheduleSample(bufs.square || bufs.pulse || bufs.pluck, when, arp / 440, 0.16 + intensity * 0.10);
      if (i128 % 2 === 0 && (i128 % 4 === 0 || i128 % 8 === 6 || s2)) {
        this.#scheduleSample(bufs.kick, when, 1.14, 0.38 * lift);
      }
      if (i128 % 8 === 4 || (intensity > 0.5 && i128 % 16 === 14)) {
        this.#scheduleSample(bufs.snare || bufs.rim, when, 1.08, 0.28 + intensity * 0.12);
      }
      if (i128 % 2 === 1) this.#scheduleSample(bufs.hihat || bufs.shaker, when, 1.24, 0.17 + intensity * 0.14);
      return;
    }

    if (theme === "retro8bit") {
      const bass = RETRO_BASS[i128];
      if (bass) this.#scheduleSample(bufs.bass, when, bass / 220, 0.42 * lift);
      const lead = RETRO_LEAD[i128];
      if (lead) this.#scheduleSample(bufs.square || bufs.pluck, when, lead / 440, 0.25 * (1 + intensity * 0.20));
      const harm = RETRO_HARMONY[i64];
      if (harm && (s2 || intensity > 0.20 || i64 % 2 === 0)) {
        this.#scheduleSample(bufs.pulse || bufs.bell, when, harm / 440, 0.14 + intensity * 0.08);
      }
      if (i128 % 4 === 0) this.#scheduleSample(bufs.kick, when, 1.10, 0.30 * lift);
      if (i128 % 8 === 4) this.#scheduleSample(bufs.snare || bufs.rim, when, 1.16, 0.22 + intensity * 0.10);
      if (i128 % 2 === 1) this.#scheduleSample(bufs.hihat || bufs.shaker, when, 1.26, 0.13 + intensity * 0.10);
      return;
    }

    // "parlor" — warm 64-step acoustic tabletop groove
    const pBass = PARLOR_BASS[i64];
    if (pBass) this.#scheduleSample(bufs.bass, when, pBass / 220, 0.30 * (1 + intensity * 0.15));
    const pPluck = PARLOR_PLUCK[i64];
    if (pPluck) this.#scheduleSample(bufs.pluck, when, pPluck / 440, 0.20 + intensity * 0.06);
    if (s2 || intensity > 0.22) {
      const pBell = PARLOR_BELL[i64];
      if (pBell) this.#scheduleSample(bufs.bell, when, pBell / 880, 0.15);
    }
    if (i64 % 8 === 0) {
      const chord = PARLOR_CHORDS[(i64 >> 3) % PARLOR_CHORDS.length];
      for (const hz of chord) this.#scheduleSample(bufs.keys, when, hz / 440, 0.11);
    }
    if (i64 % 4 === 2 && (s2 || intensity > 0.15)) {
      this.#scheduleSample(bufs.shaker, when, 0.94, 0.09 + intensity * 0.07);
    }
    if (s2 && i64 % 8 === 4) {
      this.#scheduleSample(bufs.rim, when, 0.92, 0.10);
    }
  }

  #stepIntervalSeconds() {
    const theme = this.effectiveTheme;
    const i = this.musicIntensity;
    const s2 = this.musicStage === 2;
    if (theme === "boss") {
      const bpm = (s2 ? 156 : 148) + i * 14;
      return 60 / bpm / 4;
    }
    if (theme === "retro8bit") {
      const bpm = (s2 ? 142 : 134) + i * 12;
      return 60 / bpm / 4;
    }
    if (theme === "arcade") {
      const bpm = (s2 ? 134 : 128) + i * 16;
      return 60 / bpm / 4;
    }
    if (theme === "synthwave") {
      const bpm = (s2 ? 124 : 118) + i * 14;
      return 60 / bpm / 4;
    }
    if (theme === "tactics") {
      const bpm = (s2 ? 104 : 96) + i * 10;
      return 60 / bpm / 4;
    }
    if (theme === "cavern") {
      return Math.max(0.125, 0.165 - i * 0.025);
    }
    if (theme === "parlor") {
      return Math.max(0.145, 0.175 - (s2 ? 0.015 : 0));
    }
    // harbor
    const bpm = (s2 ? 124 : 112) + i * (s2 ? 12 : 8);
    return 60 / bpm / 4;
  }

  #pumpMusic() {
    if (!this.musicActive || (!this.prefs.music && !this.musicForced) || !this.ctx || this.ctx.state !== "running") return;
    if (this.musicNextAt < this.ctx.currentTime - 0.18) {
      this.musicNextAt = this.ctx.currentTime + 0.03;
    }
    const horizon = this.ctx.currentTime + 0.15;
    let guard = 0;
    while (this.musicNextAt < horizon && guard < 16) {
      this.#scheduleMusicStep(this.musicStep, this.musicNextAt);
      this.musicStep = (this.musicStep + 1) % 128;
      this.musicNextAt += this.#stepIntervalSeconds();
      guard += 1;
    }
  }

  #haltMusicLoop() {
    if (this.musicTimer) {
      clearInterval(this.musicTimer);
      this.musicTimer = null;
    }
  }

  startMusic(theme = "harbor", opts = {}) {
    if (!theme || theme === "none") {
      this.stopMusic();
      return false;
    }
    const normalizedTheme = MUSIC_THEMES.includes(theme) ? theme : "harbor";
    const stage = opts.stage === 2 ? 2 : 1;
    const intensity = Math.max(0, Math.min(1, Number(opts.intensity) || 0));
    const boss = Boolean(opts.boss) || normalizedTheme === "boss";
    const force = Boolean(opts.force);

    if (
      this.musicActive &&
      this.musicTheme === normalizedTheme &&
      this.musicStage === stage &&
      this.musicBoss === boss &&
      this.musicTimer
    ) {
      this.musicIntensity = intensity;
      if (force !== Boolean(this.musicForced)) {
        this.musicForced = force;
        this.#syncBusGains();
      }
      return true;
    }

    this.musicTheme = normalizedTheme;
    this.musicStage = stage;
    this.musicIntensity = intensity;
    this.musicBoss = boss;
    this.musicForced = force;
    this.musicActive = true;
    this.musicStep = 0;

    this.#postAndroid({
      type: "music",
      state: "start",
      theme: this.effectiveTheme,
      stage,
      intensity,
      boss,
    });

    if ((!this.prefs.music && !force) || this.remoteState.handlesMusic) return false;
    const ctx = this.unlock();
    if (!ctx) return false;
    this.#syncBusGains();
    this.musicNextAt = ctx.currentTime + 0.04;
    this.#haltMusicLoop();
    this.musicTimer = setInterval(() => this.#pumpMusic(), 45);
    this.#pumpMusic();
    return true;
  }

  updateMusic(stageOrOpts, maybeIntensity) {
    if (!this.musicActive) return;
    const prevEffective = this.effectiveTheme;
    if (typeof stageOrOpts === "object" && stageOrOpts !== null) {
      if (stageOrOpts.theme && MUSIC_THEMES.includes(stageOrOpts.theme)) this.musicTheme = stageOrOpts.theme;
      if (stageOrOpts.stage !== undefined) this.musicStage = stageOrOpts.stage === 2 ? 2 : 1;
      if (stageOrOpts.intensity !== undefined) {
        this.musicIntensity = Math.max(0, Math.min(1, Number(stageOrOpts.intensity) || 0));
      }
      if (stageOrOpts.boss !== undefined) {
        this.musicBoss = Boolean(stageOrOpts.boss);
      }
    } else {
      if (stageOrOpts !== undefined) this.musicStage = stageOrOpts === 2 ? 2 : 1;
      if (maybeIntensity !== undefined) {
        this.musicIntensity = Math.max(0, Math.min(1, Number(maybeIntensity) || 0));
      }
    }
    const nextEffective = this.effectiveTheme;
    this.#postAndroid({
      type: "music",
      state: nextEffective !== prevEffective ? "start" : "update",
      theme: nextEffective,
      stage: this.musicStage,
      intensity: this.musicIntensity,
      boss: this.musicBoss,
    });
  }

  setIntensity(value) {
    const clamped = Math.max(0, Math.min(1, Number(value) || 0));
    this.musicIntensity = clamped;
    if (this.musicActive) {
      this.#postAndroid({
        type: "music",
        state: "update",
        theme: this.effectiveTheme,
        stage: this.musicStage,
        intensity: clamped,
        boss: this.musicBoss,
      });
    }
    return clamped;
  }

  setBossMode(enabled) {
    const next = Boolean(enabled);
    const changed = next !== this.musicBoss;
    this.musicBoss = next;
    if (this.musicActive && changed) {
      this.#postAndroid({
        type: "music",
        state: "start",
        theme: this.effectiveTheme,
        stage: this.musicStage,
        intensity: this.musicIntensity,
        boss: next,
      });
    }
    return this.musicBoss;
  }

  stopMusic() {
    const wasActive = this.musicActive;
    this.musicActive = false;
    this.musicForced = false;
    this.musicBoss = false;
    this.#haltMusicLoop();
    if (wasActive) this.#postAndroid({ type: "music", state: "stop" });
  }

  close() {
    this.stopMusic();
    this.musicBuffers = null;
    this.noiseBuffer = null;
    if (this.ctx) {
      const target = this.ctx;
      this.ctx = null;
      this.compressor = this.masterGain = this.sfxGain = this.musicGain = null;
      this.primed = false;
      try { target.close?.().catch?.(() => {}); } catch {}
    }
  }

  openSettings(trigger) {
    return this.openSettingsDialog(trigger);
  }

  openSettingsDialog(trigger) {
    if (typeof document === "undefined") return null;
    let dialog = document.getElementById("id-audio-dialog");
    if (!dialog) {
      dialog = document.createElement("dialog");
      dialog.id = "id-audio-dialog";
      dialog.setAttribute("aria-labelledby", "id-audio-title");
      if (!document.getElementById("id-audio-settings-css")) {
        const link = document.createElement("link");
        link.id = "id-audio-settings-css";
        link.rel = "stylesheet";
        link.href = "/try/community/audio.css";
        (document.head ?? dialog).append(link);
      }

      const title = document.createElement("h2");
      title.id = "id-audio-title";
      title.textContent = "Sound & Music";

      const makeToggleRow = (labelText, key) => {
        const row = document.createElement("div");
        row.className = "ia-audio-row";
        const lbl = document.createElement("label");
        const chk = document.createElement("input");
        chk.type = "checkbox";
        chk.dataset.audioPref = key;
        chk.onchange = () => {
          this.unlock();
          this.setPrefs({ [key]: chk.checked });
          if (chk.checked && key === "sfx") this.play("start", { force: true });
        };
        lbl.append(chk, labelText);
        row.append(lbl);
        return { row, chk };
      };

      const makeSlider = (labelText, key, parent) => {
        const out = document.createElement("output");
        const range = document.createElement("input");
        range.type = "range";
        range.min = "0";
        range.max = "100";
        range.step = "5";
        range.setAttribute("aria-label", labelText);
        range.dataset.audioVolume = key;
        range.oninput = () => {
          this.unlock();
          const val = Number(range.value) / 100;
          this.setPrefs({ [key]: val });
          out.value = range.value + "%";
        };
        parent.append(out, range);
      };

      const sfxRow = makeToggleRow("Sound effects", "sfx");
      makeSlider("Sound effects volume", "sfxVolume", sfxRow.row);
      const musicRow = makeToggleRow("Adaptive music", "music");
      makeSlider("Music volume", "musicVolume", musicRow.row);
      const hapticsRow = makeToggleRow("Haptic feedback", "haptics");
      const captionsRow = makeToggleRow("Audio captions", "captions");

      const testBtn = document.createElement("button");
      testBtn.type = "button";
      testBtn.textContent = "Test chime";
      testBtn.onclick = () => {
        this.unlock();
        this.play("upgrade", { force: true });
      };

      const resetBtn = document.createElement("button");
      resetBtn.type = "button";
      resetBtn.textContent = "Reset";
      resetBtn.onclick = () => {
        this.setPrefs(audioDefaults);
        syncFields();
      };

      const doneBtn = document.createElement("button");
      doneBtn.type = "button";
      doneBtn.className = "primary";
      doneBtn.textContent = "Done";
      doneBtn.onclick = () => dialog.close();

      const actions = document.createElement("div");
      actions.className = "ia-audio-actions";
      actions.append(testBtn, resetBtn, doneBtn);
      dialog.append(title, sfxRow.row, musicRow.row, hapticsRow.row, captionsRow.row, actions);
      dialog.addEventListener("close", () => trigger?.focus?.());
      document.body.append(dialog);

      function syncFields() {
        const p = singleton?.getPrefs() ?? audioDefaults;
        for (const el of dialog.querySelectorAll("[data-audio-pref]")) {
          el.checked = Boolean(p[el.dataset.audioPref]);
        }
        for (const el of dialog.querySelectorAll("[data-audio-volume]")) {
          const pct = Math.round((p[el.dataset.audioVolume] ?? 0.5) * 100);
          el.value = String(pct);
          if (el.previousElementSibling) el.previousElementSibling.value = pct + "%";
        }
      }
      dialog._syncFields = syncFields;
    }

    dialog._syncFields?.();
    if (!dialog.open) dialog.showModal();
    return dialog;
  }
}

let singleton = null;

export function getSharedAudio() {
  singleton ??= new SharedAudioEngine();
  return singleton;
}

export function resetSharedAudioForTests() {
  if (singleton) {
    singleton.close();
    singleton = null;
  }
}

export function installGestureUnlock(target = globalThis.document) {
  if (!target || typeof target.addEventListener !== "function") return () => {};
  const shared = getSharedAudio();
  const handler = () => shared.unlock();
  target.addEventListener("pointerdown", handler, { passive: true });
  target.addEventListener("keydown", handler, { passive: true });
  return () => {
    target.removeEventListener("pointerdown", handler);
    target.removeEventListener("keydown", handler);
  };
}
