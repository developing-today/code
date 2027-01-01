// Host WebAudio pipeline for /try/system/ VM consoles.
//
// Dual-mode CSP-safe WebAudio engine (zero external fetches, zero eval, zero innerHTML):
//   1. Scheduled AudioBufferSourceNode PCM streaming for all 13 PCM profiles
//      (nes, gb, gbc, gba, dos, snes, genesis, psx, n64, chip8, superchip, xochip, microw8).
//   2. Structured AudioEvent chiptune synthesis for all 10 event-emitting VMs
//      (wasm4, uxn, tic80, pico8, liko12, pyxel, lowres-nx, vircon32, zzt, makecode-arcade).
//
// Adapters remain strictly sandboxed with zero browser globals; all AudioContext
// ownership, autoplay gesture unlocking, volume/mute persistence, and pause/tab-hide
// suspension live here in the host shell.

export const VM_AUDIO_STORAGE_KEY = "id.vm.audio.v1";
export const LAUNCHPAD_AUDIO_STORAGE_KEY = "id.launchpad.audio.v1";
export const MAX_CONCURRENT_VOICES = 16;
export const DEFAULT_VOLUME = 0.7;

const PLAYHEAD_LEAD_SEC = 0.025;
const PLAYHEAD_MAX_DRIFT_SEC = 0.15;
const NOISE_BUFFER_SAMPLES = 4410; // 0.1s at 44.1 kHz
const MAX_ZZT_NOTES_PER_EVENT = 8;

const ZZT_NOTE_SEMITONES = Object.freeze({
  c: 0,
  d: 2,
  e: 4,
  f: 5,
  g: 7,
  a: 9,
  b: 11,
});

const ZZT_DURATION_SEC = Object.freeze({
  t: 0.045,
  s: 0.09,
  i: 0.18,
  q: 0.36,
  h: 0.72,
  w: 1.44,
});

function clamp(v, lo, hi) {
  if (!Number.isFinite(v)) return lo;
  return v < lo ? lo : v > hi ? hi : v;
}

function normalizePcmSample(s, isFloat = false) {
  const n = Number(s);
  if (Number.isNaN(n)) return 0;
  if (n === Infinity) return 1;
  if (n === -Infinity) return -1;
  const scaled = isFloat ? n : n < 0 ? n / 32768 : n / 32767;
  return scaled < -1 ? -1 : scaled > 1 ? 1 : scaled;
}

export function midiToHz(midi) {
  const n = clamp(Number(midi), 0, 127);
  return 440 * Math.pow(2, (n - 69) / 12);
}

/**
 * Parse a ZZT-OOP `#play` MML notation string into a bounded sequence of
 * `{ freq, durationSec, isNoise, isRest }` steps.
 */
export function parseZztMml(mml, maxNotes = MAX_ZZT_NOTES_PER_EVENT) {
  if (typeof mml !== "string" || !mml.trim()) return [];
  const src = mml.toLowerCase();
  let octave = 3;
  let baseDur = ZZT_DURATION_SEC.t;
  let tripletRemaining = 0;
  const out = [];

  for (let i = 0; i < src.length && out.length < maxNotes; i++) {
    const ch = src[i];
    if (ch === " " || ch === "\t" || ch === "\n" || ch === "\r") continue;
    if (ch === "+") {
      octave = Math.min(7, octave + 1);
      continue;
    }
    if (ch === "-") {
      octave = Math.max(1, octave - 1);
      continue;
    }
    if (ch === "3") {
      tripletRemaining = 3;
      continue;
    }
    if (Object.prototype.hasOwnProperty.call(ZZT_DURATION_SEC, ch)) {
      baseDur = ZZT_DURATION_SEC[ch];
      continue;
    }
    if (ch === ".") {
      baseDur = Math.min(2.0, baseDur * 1.5);
      continue;
    }
    if (ch === "x") {
      const dur = tripletRemaining > 0 ? baseDur / 3 : baseDur;
      if (tripletRemaining > 0) tripletRemaining -= 1;
      out.push({ freq: 0, durationSec: dur, isNoise: false, isRest: true });
      continue;
    }
    if (ch >= "0" && ch <= "9") {
      const drumId = ch.charCodeAt(0) - 48;
      const dur = tripletRemaining > 0 ? baseDur / 3 : Math.min(0.08, baseDur);
      if (tripletRemaining > 0) tripletRemaining -= 1;
      out.push({
        freq: 120 + drumId * 55,
        durationSec: dur,
        isNoise: true,
        isRest: false,
      });
      continue;
    }
    if (Object.prototype.hasOwnProperty.call(ZZT_NOTE_SEMITONES, ch)) {
      let semi = ZZT_NOTE_SEMITONES[ch];
      const next = src[i + 1];
      if (next === "#") {
        semi += 1;
        i += 1;
      } else if (next === "!") {
        semi -= 1;
        i += 1;
      }
      const midi = clamp((octave + 1) * 12 + semi, 21, 108);
      const dur = tripletRemaining > 0 ? baseDur / 3 : baseDur;
      if (tripletRemaining > 0) tripletRemaining -= 1;
      out.push({
        freq: midiToHz(midi),
        durationSec: dur,
        isNoise: false,
        isRest: false,
      });
    }
  }
  return out;
}

function readStoredPrefs(storage) {
  const fallback = { muted: false, volume: DEFAULT_VOLUME };
  if (!storage || typeof storage.getItem !== "function") return fallback;

  try {
    const raw = storage.getItem(VM_AUDIO_STORAGE_KEY);
    if (typeof raw === "string" && raw.length > 0) {
      const parsed = JSON.parse(raw);
      if (parsed && typeof parsed === "object") {
        return {
          muted: Boolean(parsed.muted),
          volume: Number.isFinite(Number(parsed.volume))
            ? clamp(Number(parsed.volume), 0, 1)
            : DEFAULT_VOLUME,
        };
      }
    }
  } catch {
    // Fall through to launchpad defaults.
  }

  try {
    const lpRaw = storage.getItem(LAUNCHPAD_AUDIO_STORAGE_KEY);
    if (typeof lpRaw === "string" && lpRaw.length > 0) {
      const lp = JSON.parse(lpRaw);
      if (lp && typeof lp === "object") {
        const sfxEnabled = lp.sfx !== false;
        const musicEnabled = lp.music !== false;
        const muted = !sfxEnabled && !musicEnabled;
        const sfxVol = Number(lp.sfxVolume);
        const musicVol = Number(lp.musicVolume);
        let volume = DEFAULT_VOLUME;
        if (Number.isFinite(sfxVol) && Number.isFinite(musicVol)) {
          volume = clamp(Math.max(sfxVol, musicVol), 0, 1);
        } else if (Number.isFinite(sfxVol)) {
          volume = clamp(sfxVol, 0, 1);
        } else if (Number.isFinite(musicVol)) {
          volume = clamp(musicVol, 0, 1);
        }
        return { muted, volume };
      }
    }
  } catch {
    // Use built-in defaults.
  }

  return fallback;
}

function writeStoredPrefs(storage, muted, volume) {
  if (!storage || typeof storage.setItem !== "function") return;
  try {
    storage.setItem(
      VM_AUDIO_STORAGE_KEY,
      JSON.stringify({ muted: Boolean(muted), volume: clamp(volume, 0, 1) }),
    );
  } catch {
    // Ignore storage quota or privacy-mode errors.
  }
}

function buildEventKey(systemId, ev) {
  if (!ev || typeof ev !== "object") return `${systemId}:null`;
  switch (systemId) {
    case "wasm4":
      return `w4:${ev.frame}:${ev.freq1}:${ev.freq2}:${ev.duration}:${ev.volume}:${ev.channel}:${ev.mode}:${ev.pan}`;
    case "uxn":
      return `uxn:${ev.frameCount}:${ev.channel}:${ev.pitch}:${ev.adsr}:${ev.length}:${ev.addr}:${ev.volume}`;
    case "tic80":
      return `tic:${ev.kind}:${ev.frame}:${ev.id ?? ev.track}:${ev.note ?? ev.row}:${ev.channel ?? 0}:${ev.duration ?? 0}`;
    case "pico8":
      return `p8:${ev.kind}:${ev.frame}:${ev.n}:${ev.channel ?? 0}:${ev.offset ?? 0}:${ev.length ?? 0}`;
    case "liko12":
      return `lk:${ev.kind}:${ev.frame}:${ev.id}`;
    case "pyxel":
      return `px:${ev.kind}:${ev.frame}:${ev.channel}:${ev.sound}`;
    case "lowres-nx":
      return `lnx:${ev.kind}:${ev.frame}:${ev.voice}:${ev.pitch}`;
    case "vircon32":
      return `v32:${ev.frame}:${ev.channel}:${ev.soundId}:${ev.volume}`;
    case "zzt":
      return `zzt:${ev.tick}:${ev.mml}`;
    case "makecode-arcade":
      return `mk:${ev.frame}:${ev.freq}:${ev.durationMs}`;
    default:
      try {
        return `${systemId}:${JSON.stringify(ev)}`;
      } catch {
        return `${systemId}:ev`;
      }
  }
}

function resolveNoiseBuffer(ctx, cached) {
  if (cached) return cached;
  const sr = Number.isFinite(ctx.sampleRate) && ctx.sampleRate > 0 ? ctx.sampleRate : 44100;
  const len = Math.max(512, Math.min(NOISE_BUFFER_SAMPLES, Math.round(sr * 0.1)));
  const buf = ctx.createBuffer(1, len, sr);
  const data = buf.getChannelData(0);
  // Deterministic 15-bit LFSR noise (zero Math.random() needed).
  let lfsr = 0x7fff;
  for (let i = 0; i < len; i++) {
    const bit = (lfsr ^ (lfsr >>> 1)) & 1;
    lfsr = (lfsr >>> 1) | (bit << 14);
    data[i] = (lfsr & 1) ? 0.8 : -0.8;
  }
  return buf;
}

function safeStopAndDisconnect(node) {
  if (!node) return;
  try {
    if (typeof node.stop === "function") node.stop();
  } catch {
    // Already stopped or never started.
  }
  try {
    if (typeof node.disconnect === "function") node.disconnect();
  } catch {
    // Already disconnected.
  }
}

export function createVmAudioController({
  AudioContextClass = null,
  storage = typeof globalThis !== "undefined" ? globalThis.localStorage : null,
  onUnderrun = null,
} = {}) {
  const initial = readStoredPrefs(storage);
  let muted = initial.muted;
  let volume = initial.volume;

  let ctx = null;
  let masterGain = null;
  let noiseBuffer = null;

  let unlocked = false;
  let suspended = false;
  let destroyed = false;

  let nextPlayTime = 0;
  let hadScheduledPcm = false;
  let audioUnderruns = 0;
  let pcmFramesScheduled = 0;
  let eventsSynthesized = 0;

  const activePcmSources = new Set();
  const activeVoices = new Set();

  let eventCursor = {
    systemId: null,
    lastLen: 0,
    lastKey: null,
  };

  function resolveAudioContextCtor() {
    if (typeof AudioContextClass === "function") return AudioContextClass;
    if (typeof globalThis !== "undefined") {
      return globalThis.AudioContext || globalThis.webkitAudioContext || null;
    }
    return null;
  }

  function applyMasterGain() {
    if (!masterGain || !masterGain.gain) return;
    const target = muted ? 0 : clamp(volume, 0, 1);
    masterGain.gain.value = target;
    if (ctx && typeof masterGain.gain.setValueAtTime === "function") {
      try {
        masterGain.gain.setValueAtTime(target, ctx.currentTime);
      } catch {
        // Fallback already assigned .value.
      }
    }
  }

  function pruneExpiredVoices() {
    if (!ctx) return;
    const now = ctx.currentTime;
    for (const voice of activeVoices) {
      if (voice.endTime <= now) {
        activeVoices.delete(voice);
      }
    }
  }

  function flushAllSources() {
    for (const src of activePcmSources) {
      safeStopAndDisconnect(src);
    }
    activePcmSources.clear();

    for (const voice of activeVoices) {
      voice.stop();
    }
    activeVoices.clear();

    nextPlayTime = 0;
    hadScheduledPcm = false;
  }

  function enforceVoiceCap() {
    pruneExpiredVoices();
    while (activeVoices.size >= MAX_CONCURRENT_VOICES) {
      const oldest = activeVoices.values().next().value;
      if (!oldest) break;
      oldest.stop();
      activeVoices.delete(oldest);
    }
  }

  function scheduleVoice({
    type = "square",
    freq = 440,
    freqEnd = null,
    startOffset = 0,
    attack = 0.004,
    decay = 0.02,
    sustain = 0.1,
    release = 0.03,
    peakGain = 0.22,
    sustainGain = 0.16,
    pan = 0,
  }) {
    if (!ctx || !masterGain || destroyed || suspended) return false;
    enforceVoiceCap();

    const now = ctx.currentTime;
    const t0 = now + Math.max(0, startOffset);
    const atk = clamp(attack, 0.001, 1.5);
    const dec = clamp(decay, 0, 1.5);
    const sus = clamp(sustain, 0.005, 2.0);
    const rel = clamp(release, 0.005, 1.5);
    const totalDur = Math.max(0.015, atk + dec + sus + rel);
    const tEnd = t0 + totalDur;

    let envGain = null;
    let panner = null;
    let source = null;
    let voiceRecord = null;
    try {
      envGain = ctx.createGain();
      const pGain = clamp(peakGain, 0.0001, 0.5);
      const sGain = clamp(sustainGain, 0.0001, pGain);
      envGain.gain.value = 0.0001;
      if (typeof envGain.gain.setValueAtTime === "function") {
        envGain.gain.setValueAtTime(0.0001, t0);
      }
      if (typeof envGain.gain.linearRampToValueAtTime === "function") {
        envGain.gain.linearRampToValueAtTime(pGain, t0 + atk);
        if (dec > 0) {
          envGain.gain.linearRampToValueAtTime(sGain, t0 + atk + dec);
        }
        if (typeof envGain.gain.setValueAtTime === "function") {
          envGain.gain.setValueAtTime(sGain, t0 + atk + dec + sus);
        }
        envGain.gain.linearRampToValueAtTime(0.0001, tEnd);
      } else {
        envGain.gain.value = sGain;
      }

      if (pan !== 0 && typeof ctx.createStereoPanner === "function") {
        try {
          panner = ctx.createStereoPanner();
          if (panner.pan) panner.pan.value = clamp(pan, -1, 1);
        } catch {
          panner = null;
        }
      }

      if (type === "noise") {
        noiseBuffer = resolveNoiseBuffer(ctx, noiseBuffer);
        source = ctx.createBufferSource();
        source.buffer = noiseBuffer;
        source.loop = true;
        if (source.playbackRate && Number.isFinite(freq) && freq > 0) {
          source.playbackRate.value = clamp(freq / 440, 0.15, 4.0);
        }
      } else {
        source = ctx.createOscillator();
        source.type = type === "triangle" || type === "sawtooth" || type === "sine" ? type : "square";
        const f1 = clamp(Number.isFinite(freq) && freq > 0 ? freq : 440, 20, 12000);
        if (source.frequency) {
          source.frequency.value = f1;
          if (typeof source.frequency.setValueAtTime === "function") {
            source.frequency.setValueAtTime(f1, t0);
          }
          if (
            freqEnd !== null &&
            Number.isFinite(freqEnd) &&
            freqEnd > 0 &&
            freqEnd !== f1 &&
            typeof source.frequency.linearRampToValueAtTime === "function"
          ) {
            source.frequency.linearRampToValueAtTime(clamp(freqEnd, 20, 12000), tEnd);
          }
        }
      }

      source.connect(envGain);
      if (panner) {
        envGain.connect(panner);
        panner.connect(masterGain);
      } else {
        envGain.connect(masterGain);
      }

      voiceRecord = {
        endTime: tEnd,
        stop() {
          safeStopAndDisconnect(source);
          safeStopAndDisconnect(envGain);
          if (panner) safeStopAndDisconnect(panner);
        },
      };
      activeVoices.add(voiceRecord);

      source.onended = () => {
        activeVoices.delete(voiceRecord);
        safeStopAndDisconnect(envGain);
        if (panner) safeStopAndDisconnect(panner);
      };

      source.start(t0);
      source.stop(tEnd + 0.005);
    } catch {
      if (voiceRecord) {
        activeVoices.delete(voiceRecord);
        voiceRecord.stop();
      } else {
        if (source) safeStopAndDisconnect(source);
        if (envGain) safeStopAndDisconnect(envGain);
        if (panner) safeStopAndDisconnect(panner);
      }
      return false;
    }

    return true;
  }

  function synthesizeEvent(systemId, ev) {
    if (!ev || typeof ev !== "object") return 0;

    switch (systemId) {
      case "wasm4": {
        const ch = (ev.channel ?? 0) & 0x03;
        const type =
          ev.waveform === "triangle" || ev.waveform === "sawtooth" || ev.waveform === "sine" || ev.waveform === "noise" || ev.waveform === "square"
            ? ev.waveform
            : ch === 2
              ? "triangle"
              : ch === 3
                ? "noise"
                : "square";
        const rawDur = Number(ev.duration ?? 0);
        let attack = 0.004;
        let decay = 0.01;
        let sustain = 0.08;
        let release = 0.02;
        if (Number.isFinite(rawDur) && rawDur > 0 && rawDur < 1 && !Number.isInteger(rawDur)) {
          sustain = clamp(rawDur, 0.008, 2.0);
        } else {
          const d = (ev.duration >>> 0) || 0;
          const a = ((d >>> 24) & 0xff) / 60;
          const dec = ((d >>> 16) & 0xff) / 60;
          const rel = ((d >>> 8) & 0xff) / 60;
          const sus = (d & 0xff) / 60;
          if (a + dec + rel + sus > 0) {
            attack = Math.max(0.002, a);
            decay = dec;
            sustain = Math.max(0.008, sus);
            release = Math.max(0.008, rel);
          }
        }
        const rawVol = Number(ev.volume ?? 0);
        let susVol = 0;
        let peakVol = 0;
        if (Number.isFinite(rawVol) && rawVol > 0 && rawVol <= 1 && !Number.isInteger(rawVol)) {
          susVol = rawVol;
          peakVol = rawVol;
        } else {
          const v = (ev.volume >>> 0) || 0;
          susVol = (v & 0xff) / 100;
          peakVol = ((v >>> 8) & 0xff) / 100 || susVol;
        }
        if (susVol <= 0 && peakVol <= 0) return 0;
        const pan = ev.pan === 1 ? -0.8 : ev.pan === 2 ? 0.8 : 0;
        const freq1 =
          Number(ev.freq1) > 0
            ? Number(ev.freq1)
            : Number(ev.frequency) > 0
              ? Number(ev.frequency)
              : 440;
        const freq2 = Number(ev.freq2) > 0 ? Number(ev.freq2) : freq1;
        return scheduleVoice({
          type,
          freq: freq1,
          freqEnd: freq2,
          attack,
          decay,
          sustain,
          release,
          peakGain: clamp(peakVol * 0.25, 0.01, 0.3),
          sustainGain: clamp(susVol * 0.25, 0.01, 0.3),
          pan,
        }) ? 1 : 0;
      }

      case "uxn": {
        const pitch = Number(ev.pitch ?? 60);
        if (pitch === 0) return 0;
        const rawVol = ev.volume !== undefined ? Number(ev.volume) : 0x88;
        let volL;
        let volR;
        if (Number.isFinite(rawVol) && rawVol > 0 && rawVol <= 1 && !Number.isInteger(rawVol)) {
          volL = rawVol;
          volR = rawVol;
        } else {
          const volByte = (rawVol >>> 0) & 0xff;
          volL = ((volByte >>> 4) & 0x0f) / 15;
          volR = (volByte & 0x0f) / 15;
        }
        const maxVol = Math.max(volL, volR);
        if (maxVol <= 0) return 0;
        const adsr = (ev.adsr ?? 0x1242) & 0xffff;
        const a = (((adsr >>> 12) & 0x0f) / 15) * 0.25;
        const d = (((adsr >>> 8) & 0x0f) / 15) * 0.25;
        const s = (((adsr >>> 4) & 0x0f) / 15) * 0.35;
        const r = ((adsr & 0x0f) / 15) * 0.35;
        const ch = (ev.channel ?? 0) & 0x03;
        const freq =
          ev.pitch !== undefined
            ? midiToHz(pitch)
            : Number(ev.frequency) > 0
              ? Number(ev.frequency)
              : midiToHz(60);
        return scheduleVoice({
          type: ch % 2 === 0 ? "square" : "triangle",
          freq,
          attack: Math.max(0.003, a),
          decay: d,
          sustain: Math.max(0.03, s),
          release: Math.max(0.02, r),
          peakGain: clamp(maxVol * 0.24, 0.01, 0.28),
          sustainGain: clamp(maxVol * 0.18, 0.01, 0.24),
          pan: clamp(volR - volL, -1, 1),
        }) ? 1 : 0;
      }

      case "tic80": {
        if (ev.kind === "music") {
          const track = Number(ev.track ?? 0);
          if (track < 0) return 0;
          const row = Number(ev.row ?? 0);
          return scheduleVoice({
            type: "triangle",
            freq: midiToHz(48 + (Math.abs(track * 5 + row) % 24)),
            sustain: 0.14,
            peakGain: 0.16,
            sustainGain: 0.12,
          }) ? 1 : 0;
        }
        const id = Number(ev.id ?? 0);
        if (id < 0) return 0;
        const ch = Math.abs(Number(ev.channel ?? 0)) % 4;
        const type = ch === 2 ? "triangle" : ch === 3 ? "noise" : "square";
        const note = Number(ev.note);
        const midi = Number.isFinite(note) && note >= 0 ? note + 24 : 48 + (id % 36);
        const volRaw = Number(ev.volume);
        const volNorm = Number.isFinite(volRaw) && volRaw >= 0 ? clamp(volRaw / 15, 0.05, 1) : 0.7;
        const durFrames = Number(ev.duration);
        const sustain = Number.isFinite(durFrames) && durFrames > 0
          ? clamp(durFrames / 60, 0.03, 0.6)
          : 0.12;
        return scheduleVoice({
          type,
          freq: midiToHz(midi),
          sustain,
          peakGain: volNorm * 0.22,
          sustainGain: volNorm * 0.16,
        }) ? 1 : 0;
      }

      case "pico8": {
        const n = Number(ev.n ?? 0);
        if (n < 0) return 0;
        if (ev.kind === "music") {
          return scheduleVoice({
            type: "triangle",
            freq: midiToHz(48 + (n % 24)),
            sustain: 0.16,
            peakGain: 0.16,
            sustainGain: 0.12,
          }) ? 1 : 0;
        }
        const ch = Math.abs(Number(ev.channel ?? 0)) % 4;
        const type = ch === 1 ? "triangle" : ch === 2 ? "sawtooth" : ch === 3 ? "noise" : "square";
        const len = Number(ev.length ?? 0);
        const sustain = len > 0 ? clamp(len * 0.025, 0.04, 0.5) : 0.12;
        return scheduleVoice({
          type,
          freq: midiToHz(48 + (n % 36)),
          sustain,
          peakGain: 0.2,
          sustainGain: 0.15,
        }) ? 1 : 0;
      }

      case "liko12": {
        const id = Number(ev.id ?? 0);
        if (id < 0) return 0;
        return scheduleVoice({
          type: "square",
          freq: midiToHz(50 + (id % 36)),
          sustain: 0.12,
          peakGain: 0.2,
          sustainGain: 0.14,
        }) ? 1 : 0;
      }

      case "pyxel": {
        const sound = Number(ev.sound ?? 0);
        if (sound < 0) return 0;
        const ch = Math.abs(Number(ev.channel ?? 0)) % 4;
        const type = ch === 2 ? "triangle" : ch === 3 ? "noise" : "square";
        return scheduleVoice({
          type,
          freq: midiToHz(48 + (sound % 36)),
          sustain: 0.13,
          peakGain: 0.2,
          sustainGain: 0.14,
        }) ? 1 : 0;
      }

      case "lowres-nx": {
        const voice = Math.abs(Number(ev.voice ?? 0)) % 4;
        const type = voice === 1 ? "sawtooth" : voice === 2 ? "triangle" : voice === 3 ? "noise" : "square";
        const pitch = Number(ev.pitch ?? 60);
        const freq = pitch > 0 && pitch <= 127 ? midiToHz(pitch) : 440;
        return scheduleVoice({
          type,
          freq,
          sustain: 0.13,
          peakGain: 0.2,
          sustainGain: 0.14,
        }) ? 1 : 0;
      }

      case "vircon32": {
        const soundId = Number(ev.soundId ?? 0);
        const volRaw = Number(ev.volume ?? 100);
        const volNorm = volRaw <= 1 ? clamp(volRaw, 0, 1) : clamp(volRaw / 100, 0, 1);
        if (volNorm <= 0) return 0;
        const ch = Math.abs(Number(ev.channel ?? 0)) % 3;
        const type = ch === 1 ? "triangle" : ch === 2 ? "sawtooth" : "square";
        return scheduleVoice({
          type,
          freq: midiToHz(45 + (Math.abs(soundId) % 40)),
          sustain: 0.14,
          peakGain: volNorm * 0.22,
          sustainGain: volNorm * 0.16,
        }) ? 1 : 0;
      }

      case "zzt": {
        const notes = parseZztMml(ev.mml, MAX_ZZT_NOTES_PER_EVENT);
        if (notes.length === 0) {
          const fallbackFreq = Number(ev.frequency ?? ev.freq);
          if (!Number.isFinite(fallbackFreq) || fallbackFreq <= 0) return 0;
          const durSec = Number.isFinite(Number(ev.duration)) && Number(ev.duration) > 0 ? clamp(Number(ev.duration), 0.015, 2.0) : 0.1;
          return scheduleVoice({
            type: ev.waveform === "noise" ? "noise" : "square",
            freq: clamp(fallbackFreq, 20, 12000),
            sustain: Math.max(0.015, durSec * 0.8),
            release: 0.015,
            peakGain: 0.2,
            sustainGain: 0.15,
          }) ? 1 : 0;
        }
        let offset = 0;
        let count = 0;
        for (const n of notes) {
          if (!n.isRest) {
            const ok = scheduleVoice({
              type: n.isNoise ? "noise" : "square",
              freq: n.freq,
              startOffset: offset,
              attack: 0.003,
              decay: 0.005,
              sustain: Math.max(0.02, n.durationSec * 0.8),
              release: 0.015,
              peakGain: 0.2,
              sustainGain: 0.15,
            });
            if (ok) count += 1;
          }
          offset += n.durationSec;
        }
        return count;
      }

      case "makecode-arcade": {
        const freq = Number(ev.freq ?? ev.frequency);
        const rawDurMs = ev.durationMs !== undefined ? Number(ev.durationMs) : Number(ev.duration) * 1000;
        if (!Number.isFinite(freq) || freq <= 0) return 0;
        const durSec = Number.isFinite(rawDurMs) && rawDurMs > 0 ? clamp(rawDurMs / 1000, 0.015, 2.0) : 0.12;
        return scheduleVoice({
          type: "square",
          freq: clamp(freq, 20, 12000),
          sustain: Math.max(0.01, durSec * 0.8),
          release: Math.max(0.01, durSec * 0.15),
          peakGain: 0.2,
          sustainGain: 0.15,
        }) ? 1 : 0;
      }

      default:
        return 0;
    }
  }

  return {
    unlock() {
      if (destroyed) return false;
      if (!ctx) {
        const Ctor = resolveAudioContextCtor();
        if (!Ctor) return false;
        try {
          ctx = new Ctor();
          masterGain = ctx.createGain();
          applyMasterGain();
          masterGain.connect(ctx.destination);
        } catch {
          ctx = null;
          masterGain = null;
          return false;
        }
      }
      unlocked = true;
      if (!suspended && ctx.state === "suspended" && typeof ctx.resume === "function") {
        try {
          const p = ctx.resume();
          if (p && typeof p.catch === "function") p.catch(() => {});
        } catch {
          // Ignore resume errors.
        }
      }
      return true;
    },

    pushPcm(pcm) {
      if (!unlocked || destroyed || suspended || !ctx || !masterGain) return false;
      if (!pcm || !pcm.samples || typeof pcm.samples.length !== "number" || pcm.samples.length === 0) {
        return false;
      }
      if (pcm.channels !== undefined && pcm.channels !== 1 && pcm.channels !== 2) {
        return false;
      }
      const channels = pcm.channels === 1 ? 1 : 2;
      if (pcm.sampleRate !== undefined && (!Number.isFinite(pcm.sampleRate) || pcm.sampleRate <= 0)) {
        return false;
      }
      const sampleRate =
        Number.isFinite(pcm.sampleRate) && pcm.sampleRate > 0
          ? pcm.sampleRate
          : ctx.sampleRate || 44100;
      const frameCount = Math.floor(pcm.samples.length / channels);
      if (frameCount <= 0) return false;

      let buffer;
      try {
        buffer = ctx.createBuffer(channels, frameCount, sampleRate);
      } catch {
        return false;
      }

      const isFloatPcm =
        pcm.samples instanceof Float32Array || pcm.samples instanceof Float64Array;
      if (channels === 1) {
        const ch0 = buffer.getChannelData(0);
        for (let i = 0; i < frameCount; i++) {
          ch0[i] = normalizePcmSample(pcm.samples[i], isFloatPcm);
        }
      } else {
        const chL = buffer.getChannelData(0);
        const chR = buffer.getChannelData(1);
        for (let i = 0; i < frameCount; i++) {
          chL[i] = normalizePcmSample(pcm.samples[i * 2], isFloatPcm);
          chR[i] = normalizePcmSample(pcm.samples[i * 2 + 1], isFloatPcm);
        }
      }

      const now = ctx.currentTime;
      const prevNextPlayTime = nextPlayTime;
      const prevHadScheduledPcm = hadScheduledPcm;
      if (hadScheduledPcm && nextPlayTime < now) {
        audioUnderruns += 1;
        if (typeof onUnderrun === "function") {
          try {
            onUnderrun(audioUnderruns);
          } catch {
            // Do not let callback errors break audio scheduling.
          }
        }
      }

      const minStart = now + PLAYHEAD_LEAD_SEC;
      const maxStart = now + PLAYHEAD_MAX_DRIFT_SEC;
      let startTime = Math.max(minStart, nextPlayTime);
      if (startTime > maxStart) {
        startTime = minStart;
      }

      const duration = frameCount / sampleRate;
      let source = null;
      try {
        source = ctx.createBufferSource();
        source.buffer = buffer;
        source.connect(masterGain);
        activePcmSources.add(source);
        source.onended = () => {
          activePcmSources.delete(source);
          try {
            source.disconnect();
          } catch {
            // ignore
          }
        };
        source.start(startTime);
      } catch {
        if (source) {
          activePcmSources.delete(source);
          safeStopAndDisconnect(source);
        }
        nextPlayTime = prevNextPlayTime;
        hadScheduledPcm = prevHadScheduledPcm;
        return false;
      }

      nextPlayTime = startTime + duration;
      hadScheduledPcm = true;
      pcmFramesScheduled += frameCount;
      return true;
    },

    pushEvents(systemId, events) {
      if (!unlocked || destroyed || suspended || !ctx || !masterGain) return 0;
      if (!systemId || !Array.isArray(events) || events.length === 0) return 0;

      let newEvents;
      if (eventCursor.systemId !== systemId || eventCursor.lastKey === null) {
        newEvents = events;
      } else if (
        events.length > eventCursor.lastLen &&
        eventCursor.lastLen > 0 &&
        buildEventKey(systemId, events[eventCursor.lastLen - 1]) === eventCursor.lastKey
      ) {
        newEvents = events.slice(eventCursor.lastLen);
      } else if (
        events.length === eventCursor.lastLen &&
        buildEventKey(systemId, events[events.length - 1]) === eventCursor.lastKey
      ) {
        newEvents = [];
      } else {
        // Ring wrapped or reset: locate lastKey scanning backwards.
        let foundIdx = -1;
        for (let i = events.length - 1; i >= 0; i--) {
          if (buildEventKey(systemId, events[i]) === eventCursor.lastKey) {
            foundIdx = i;
            break;
          }
        }
        newEvents = foundIdx >= 0 ? events.slice(foundIdx + 1) : events;
      }

      eventCursor = {
        systemId,
        lastLen: events.length,
        lastKey: buildEventKey(systemId, events[events.length - 1]),
      };

      let synthCount = 0;
      for (const ev of newEvents) {
        synthCount += synthesizeEvent(systemId, ev);
      }
      eventsSynthesized += synthCount;
      return synthCount;
    },

    setMuted(nextMuted) {
      muted = Boolean(nextMuted);
      applyMasterGain();
      writeStoredPrefs(storage, muted, volume);
      return muted;
    },

    setVolume(nextVolume) {
      const n = Number(nextVolume);
      if (Number.isFinite(n)) {
        volume = clamp(n, 0, 1);
      }
      applyMasterGain();
      writeStoredPrefs(storage, muted, volume);
      return volume;
    },

    getState() {
      pruneExpiredVoices();
      return {
        unlocked,
        muted,
        volume,
        suspended,
        activeVoices: activeVoices.size,
        audioUnderruns,
        pcmFramesScheduled,
        eventsSynthesized,
        sampleRate: ctx?.sampleRate ?? 44100,
      };
    },

    suspend() {
      suspended = true;
      flushAllSources();
      if (ctx && typeof ctx.suspend === "function") {
        try {
          const p = ctx.suspend();
          if (p && typeof p.catch === "function") p.catch(() => {});
        } catch {
          // ignore
        }
      }
    },

    resume() {
      if (destroyed) return;
      suspended = false;
      if (unlocked && ctx && typeof ctx.resume === "function") {
        try {
          const p = ctx.resume();
          if (p && typeof p.catch === "function") p.catch(() => {});
        } catch {
          // ignore
        }
      }
    },

    reset() {
      flushAllSources();
      eventCursor = { systemId: null, lastLen: 0, lastKey: null };
    },

    destroy() {
      destroyed = true;
      suspended = true;
      unlocked = false;
      flushAllSources();
      safeStopAndDisconnect(masterGain);
      const closingCtx = ctx;
      ctx = null;
      masterGain = null;
      noiseBuffer = null;
      eventCursor = { systemId: null, lastLen: 0, lastKey: null };
      if (closingCtx && typeof closingCtx.close === "function") {
        try {
          const p = closingCtx.close();
          if (p && typeof p.catch === "function") p.catch(() => {});
        } catch {
          // ignore
        }
      }
    },
  };
}
