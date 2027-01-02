import { getSharedAudio, installGestureUnlock, MUSIC_THEMES } from "../community/audio.mjs";

const MUSIC_THEME_SET = new Set(MUSIC_THEMES);

// Curated theme overrides for iconic, maritime, retro 8-bit, synthwave, tactical,
// and atmospheric games. Keep `metronome-tap-tempo` null (cue-only beat ticks).
const APP_THEME_OVERRIDES = Object.freeze({
  // Harbor / maritime cozy classics
  "aurora-reach": "harbor",
  "drift-salvage": "harbor",
  "galley-rush": "harbor",
  "harbor-auction": "harbor",
  "harbor-hex": "harbor",
  "night-ferryman": "harbor",
  "pinwheel-pier": "harbor",
  "prism-quay": "harbor",
  "reef-rush": "harbor",
  "tide-lines": "harbor",
  "tide-merge": "harbor",
  "dockyard-dash": "harbor",
  "fleet-five": "harbor",

  // Classic NES / cabinet 8-bit themes
  "berzerk-rooms": "retro8bit",
  "bomber-arena": "retro8bit",
  "bricks": "retro8bit",
  "centipede-trail": "retro8bit",
  "chomper-maze": "retro8bit",
  "joust-flap": "retro8bit",
  "lunar-lander": "retro8bit",
  "paddle-ball": "retro8bit",
  "snake-arena": "retro8bit",
  "sonar-hunt": "retro8bit",
  "space-invaders": "retro8bit",
  "tetromino-well": "retro8bit",
  "trio-drop": "retro8bit",
  "tunnel-digger": "retro8bit",

  // Synthwave / speed / neon vector titles
  "cart-runner": "synthwave",
  "citadel-race": "synthwave",
  "comet-rally": "synthwave",
  "driftline": "synthwave",
  "gravity-slalom": "synthwave",
  "lantern-karts": "synthwave",
  "light-trails": "synthwave",
  "orb-merge": "synthwave",
  "ribbon-rush": "synthwave",
  "sky-courier": "synthwave",
  "slipstream-sleds": "synthwave",
  "stunt-bike-trials": "synthwave",
  "tempest-tunnel": "synthwave",

  // Energetic arcade / action / shooter titles
  "arc-sling": "arcade",
  "artillery-wind": "arcade",
  "asteroids": "arcade",
  "cave-copter": "arcade",
  "chain-blobs": "arcade",
  "crank-castle": "arcade",
  "defender-scroll": "arcade",
  "echo-spire": "arcade",
  "honey-run": "arcade",
  "horde-survival": "arcade",
  "horde-vanguard": "arcade",
  "marble-roll": "arcade",
  "missile-command": "arcade",
  "orbit": "arcade",
  "orbit-arcade": "arcade",
  "orbit-sweep": "arcade",
  "pacifism": "arcade",
  "paper-comet": "arcade",
  "pinball-table": "arcade",
  "rain-diver": "arcade",
  "rhythm-lanes": "arcade",
  "stix-slice": "arcade",
  "street-brawler": "arcade",
  "twinstick-arena": "arcade",
  "vector-tank": "arcade",
  "volt-vault": "arcade",

  // Atmospheric caverns, dungeons, mysteries & interactive fiction
  "abyss-ledger": "cavern",
  "archivists-conspiracy": "cavern",
  "basalt-borough": "cavern",
  "bellhop-peak": "cavern",
  "bloodline-ascent": "cavern",
  "brass-lantern-if": "cavern",
  "burrow": "cavern",
  "burrow-bell": "cavern",
  "cairn": "cavern",
  "cistern-keep": "cavern",
  "cloud-cobbler": "cavern",
  "delta-works": "cavern",
  "dragon-inn-door": "cavern",
  "emberhold": "cavern",
  "faultline": "cavern",
  "gauntlet-crawl": "cavern",
  "guildhall-frontier": "cavern",
  "ice-crown": "cavern",
  "loomdeep": "cavern",
  "rogue-fov-dungeon": "cavern",
  "rune-caverns": "cavern",
  "star-sector-bbs": "cavern",
  "switchback": "cavern",
  "tidal-abbey": "cavern",
  "vaultbreak": "cavern",

  // Thoughtful tactics, strategy, deckbuilders & simulations
  "atc-sequencing": "tactics",
  "bastion-turn": "tactics",
  "core-arena": "tactics",
  "deck-delver": "tactics",
  "diplomacy-at-dawn": "tactics",
  "elevator-dispatch": "tactics",
  "ember-engine-idle": "tactics",
  "epidemic-grid": "tactics",
  "ghost-armada": "tactics",
  "heirloom-bazaar": "tactics",
  "hex-tactics": "tactics",
  "lemming-rescue": "tactics",
  "quiet-march": "tactics",
  "signal-loom": "tactics",
  "tower-defense-grid": "tactics",
  "traffic-flow-sim": "tactics",
  "wildfire-spread": "tactics",

  // Creative sandboxes (preserve prior music coverage)
  "boids-flock": "synthwave",
  "cells": "tactics",
  "falling-sand-lab": "arcade",
  "particle-playground": "synthwave",
  "sand-factory": "synthwave",
  "wireworld-lab": "tactics",

  // Parlor-specific overrides among indie-tagged games
  "akari-lightup": "parlor",
  "anagram-arena": "parlor",
  "brass-darts": "parlor",
  "canasta": "parlor",
  "copper-current": "parlor",
  "cryptogram": "parlor",
  "glass-orchard": "parlor",
  "glimmer-otter": "harbor",
  "hitori": "parlor",
  "kenken": "parlor",
  "kuromasu": "parlor",
  "lantern-lanes": "parlor",
  "letter-lattice": "parlor",
  "lights-out": "parlor",
  "loom-loop": "parlor",
  "mirror-lasers": "tactics",
  "mirror-market": "parlor",
  "nurikabe": "parlor",
  "tangram": "parlor",
  "window-tax": "parlor",
});

// Principled mapping from catalog primaryGenre / secondary genres to MUSIC_THEMES.
export const GENRE_THEME_MAP = Object.freeze({
  arcade: "arcade",
  shooter: "arcade",
  arena: "tactics",
  fighting: "arcade",
  shmup: "arcade",
  "beat-em-up": "arcade",
  "bullet-heaven": "arcade",
  "precision-platformer": "arcade",
  platformer: "retro8bit",
  action: "arcade",
  retro: "retro8bit",
  roguelike: "cavern",
  adventure: "cavern",
  rpg: "cavern",
  "stealth-puzzle": "cavern",
  dungeon: "cavern",
  "interactive-fiction": "cavern",
  deduction: "cavern",
  "bbs-door": "cavern",
  mmorpg: "cavern",
  tactics: "tactics",
  strategy: "tactics",
  deckbuilder: "tactics",
  simulation: "tactics",
  economy: "tactics",
  incremental: "tactics",
  programming: "tactics",
  racing: "synthwave",
  sports: "synthwave",
  casual: "synthwave",
  "falling-sand": "synthwave",
  board: "parlor",
  card: "parlor",
  dice: "parlor",
  casino: "parlor",
  puzzle: "parlor",
  word: "parlor",
  social: "parlor",
  rhythm: "arcade",
  music: "arcade",
  indie: "retro8bit",
});

// Compact verified primaryGenre index for all `category === "game"` apps in
// `src/packaged.json`. Avoids bare JSON import assertions so browser WebView,
// Safari, offline bundles, and strict CSP hosts all load cleanly.
const GAME_IDS_BY_GENRE = Object.freeze({
  adventure: ["ember-quest"],
  arcade: [
    "arc-sling", "asteroids", "aurora-reach", "bricks",
    "bubble-keep", "cart-runner", "cave-copter", "chain-blobs", "chomper-maze",
    "comet-rally", "dockyard-dash", "galley-rush", "girder-climb", "gravity-slalom",
    "honey-run", "horde-survival", "lantern-karts", "missile-command",
    "pacifism", "paddle-ball", "paper-comet", "pinball-table",
    "rain-diver", "reef-rush", "rhythm-lanes", "ribbon-rush",
    "slipstream-sleds", "space-invaders", "star-swarm", "stix-slice", "sundial-sprint", "tetromino-well",
    "twinstick-arena", "vector-tank", "canopy-courier", "echo-bats", "hex-pulse",
  ],
  arena: ["citadel-duel"],
  "bbs-door": ["dragon-inn-door", "star-sector-bbs"],
  "beat-em-up": ["street-brawler"],
  board: [
    "backgammon", "battleship", "cairn", "checkers",
    "chess", "citadel-race", "connect-four", "crown-crossing",
    "domino-docks", "domino-topple", "go", "harbor-hex",
    "hnefatafl", "ice-crown", "lantern-boxes", "mancala",
    "mexican-train", "morris-mill", "pebble-sow", "quarry-four",
    "reversi", "riichi-mahjong", "shogi", "territory",
    "tic-tac-toe", "tide-lines", "twelve-bridges",
  ],
  "bullet-heaven": ["horde-vanguard"],
  card: [
    "bridge", "crest-tricks", "cribbage", "eights",
    "euchre-table", "freecell", "gilded-draw", "gin-rummy",
    "hanabi", "hashi-bridges", "hearts", "holdem",
    "koi-koi", "mahjong-solitaire", "oh-hell", "orchard-eights",
    "pairs-parlor", "patience", "peg-solitaire", "pinochle",
    "rummy-500", "skat", "spades", "spider-solitaire",
    "summit-bluff", "twin-banco", "velvet-twenty-one",
  ],
  casual: ["orb-merge"],
  deckbuilder: ["deck-delver"],
  deduction: ["archivists-conspiracy"],
  dice: [
    "brass-darts", "coral-casino", "craps", "farkle",
    "liars-dice", "pig-picnic", "poker-dice", "summit-dice",
    "vault-dice", "yacht",
  ],
  economy: ["heirloom-bazaar"],
  "falling-sand": ["sand-factory"],
  fighting: ["combo-forge"],
  incremental: ["ember-engine-idle"],
  indie: [
    "akari-lightup", "anagram-arena", "artillery-wind", "berzerk-rooms",
    "boids-flock", "bomber-arena", "canasta", "cells",
    "centipede-trail", "cistern-keep", "cloud-cobbler", "copper-current",
    "crank-castle", "cryptogram", "defender-scroll", "delta-works",
    "fleet-five", "glass-orchard", "glimmer-otter", "harbor-auction",
    "hitori", "joust-flap", "kenken", "kuromasu",
    "lantern-lanes", "lemming-rescue", "letter-lattice", "light-trails",
    "lights-out", "loom-loop", "lunar-lander", "marble-roll",
    "mirror-lasers", "mirror-market", "night-ferryman", "nurikabe",
    "orbit", "orbit-arcade", "orbit-sweep", "pinwheel-pier",
    "quiet-march", "sky-courier", "snake-arena", "sonar-hunt",
    "stunt-bike-trials", "tangram", "tempest-tunnel", "tidal-abbey",
    "tide-merge", "tower-defense-grid", "trio-drop", "tunnel-digger",
    "volt-vault", "window-tax", "wireworld-lab",
  ],
  "interactive-fiction": ["brass-lantern-if"],
  mmorpg: ["guildhall-frontier"],
  platformer: ["gravity-flip"],
  "precision-platformer": ["echo-spire"],
  programming: ["core-arena"],
  puzzle: [
    "axiom-blocks", "binairo", "bulls-and-cows", "cage-sudoku",
    "compass-flip", "cube-drills", "eight-queens", "faultline",
    "fifteen-puzzle", "fillomino", "futoshiki", "hex-minesweeper", "hyperfold-maze",
    "kakuro", "killer-sudoku", "knight-tour", "lantern-logic",
    "lexicon-ledger", "mastermind", "masyu", "maze-race",
    "minesweeper", "mini-crossword", "mirror-vault", "moon-wheel", "nonogram-picross",
    "pair-paths", "pentomino-tiling", "pipe-puzzle", "prism-match",
    "prism-quay", "pyramid-sun", "river-crossing", "set-daily",
    "shikaku", "shutter-nine", "signal-circuit", "skyscrapers-puzzle", "slitherlink",
    "sokoban", "sudoku", "switchback", "tents-and-trees",
    "traffic-jam", "word-search",
  ],
  racing: ["apex-chrono"],
  rhythm: ["beat-cascade"],
  roguelike: [
    "abyss-ledger", "basalt-borough", "bellhop-peak", "bloodline-ascent",
    "burrow", "burrow-bell", "drift-salvage", "emberhold",
    "gauntlet-crawl", "loomdeep", "rogue-fov-dungeon", "rune-caverns",
    "well-plunge",
  ],
  shmup: ["starfall-barrage"],
  "stealth-puzzle": ["vaultbreak"],
  strategy: ["diplomacy-at-dawn"],
  tactics: ["bastion-turn", "ghost-armada", "hex-tactics"],
  word: ["codenames", "daily-lexicon"],
});

export const GAME_GENRE_MAP = (() => {
  const out = {};
  for (const [genre, ids] of Object.entries(GAME_IDS_BY_GENRE)) {
    for (const id of ids) out[id] = genre;
  }
  return Object.freeze(out);
})();

const FAMILY_THEME_MAP = Object.freeze({
  arcade: "arcade",
  action: "arcade",
  shooter: "arcade",
  racing: "synthwave",
  sports: "synthwave",
  tactics: "tactics",
  strategy: "tactics",
  roguelike: "cavern",
  dungeon: "cavern",
  adventure: "cavern",
  boards: "parlor",
  cards: "parlor",
  dice: "parlor",
  casino: "parlor",
  puzzles: "parlor",
});

// Explicit cue-only / utility apps that should stay silent (no background music bed).
const UTILITY_APPS = new Set([
  "atlas-notes",
  "cal-personal",
  "cal-shared",
  "checklist",
  "core-graph",
  "crew-calls",
  "decks",
  "forums",
  "gemini-viewer",
  "gopher-viewer",
  "irc",
  "issue-board",
  "launchpad",
  "lending",
  "lounge",
  "markdown-table-pivot",
  "meeting-planner",
  "metronome-tap-tempo",
  "microblog",
  "mind-map",
  "notebook",
  "notes-wall",
  "photo-feed",
  "poll",
  "sheets",
  "sketch",
  "sprite-studio",
  "ssh-viewer",
  "sticky-didit",
  "study",
  "telnet-viewer",
  "timers",
  "vault",
  "whiteboard",
  "workspace-pages",
]);

function themeFromGenreList(primaryGenre, genres) {
  if (typeof primaryGenre === "string" && primaryGenre && primaryGenre !== "indie") {
    const k = primaryGenre.toLowerCase();
    const direct = Object.hasOwn(GENRE_THEME_MAP, k) ? GENRE_THEME_MAP[k] : null;
    if (direct) return direct;
  }
  if (Array.isArray(genres)) {
    for (const g of genres) {
      if (typeof g !== "string" || !g || g === "indie") continue;
      const k = g.toLowerCase();
      const mapped = Object.hasOwn(GENRE_THEME_MAP, k) ? GENRE_THEME_MAP[k] : null;
      if (mapped) return mapped;
    }
  }
  if (typeof primaryGenre === "string" && primaryGenre) {
    const k = primaryGenre.toLowerCase();
    return Object.hasOwn(GENRE_THEME_MAP, k) ? GENRE_THEME_MAP[k] : null;
  }
  return null;
}

/**
 * Resolve an adaptive music theme for an app ID.
 * Precedence:
 *   1. Explicit silence for empty IDs, utilities, and cue-only `metronome-tap-tempo`
 *   2. Explicit per-app override (`APP_THEME_OVERRIDES`)
 *   3. Explicit `family` argument (passed by `player.mjs` or caller)
 *   4. Metadata `primaryGenre` / `genres` (caller-provided or compact `GAME_GENRE_MAP`)
 *   5. Category `"game"` fallback (`"retro8bit"`) so zero games are silent
 */
export function themeForApp(id, familyOrMeta = null, maybeMeta = null) {
  if (!id || UTILITY_APPS.has(id)) return null;
  const meta = maybeMeta && typeof maybeMeta === "object"
    ? maybeMeta
    : (familyOrMeta && typeof familyOrMeta === "object" ? familyOrMeta : null);
  const family = typeof familyOrMeta === "string"
    ? familyOrMeta.toLowerCase()
    : (typeof meta?.family === "string" ? meta.family.toLowerCase() : null);

  if (Object.hasOwn(APP_THEME_OVERRIDES, id)) return APP_THEME_OVERRIDES[id];
  if (family && Object.hasOwn(FAMILY_THEME_MAP, family)) return FAMILY_THEME_MAP[family];

  const metaPrimary = typeof meta?.primaryGenre === "string" ? meta.primaryGenre : (typeof meta?.primary_genre === "string" ? meta.primary_genre : "");
  const metaTheme = themeFromGenreList(metaPrimary, meta?.genres);
  if (metaTheme) return metaTheme;

  const knownGenre = Object.hasOwn(GAME_GENRE_MAP, id) ? GAME_GENRE_MAP[id] : null;
  if (knownGenre) {
    const knownTheme = Object.hasOwn(GENRE_THEME_MAP, knownGenre) ? GENRE_THEME_MAP[knownGenre] : null;
    if (knownTheme) return knownTheme;
  }

  if (meta?.category === "game") return "retro8bit";
  return null;
}

// Safe MML parser & Web Audio sequencer compatible with `pkgs/id/packages/id-audio-mml`.
export const MAX_MML_BYTES = 1024;
export const MAX_MML_EVENTS = 256;
export const MAX_MML_DURATION_SEC = 60;
const MAX_MML_LOOP_DEPTH = 4;
const MAX_MML_LOOP_COUNT = 8;
const VALID_DENOMINATORS = new Set([1, 2, 4, 8, 16, 32]);
const PITCH_CLASSES = { c: 0, d: 2, e: 4, f: 5, g: 7, a: 9, b: 11 };

export function midiToFreq(midi) {
  return 440 * Math.pow(2, (midi - 69) / 12);
}

/**
 * Parse a safe, bounded subset of MML matching `id-audio-mml` plus bounded `[...]N` repeats.
 * Commands: `T20-400`, `O0-8`, `>`, `<`, `L1|2|4|8|16|32[.]`, `V0-15`, `A-G[#|+|-][len][.]`,
 * `R|P[len][.]`, `&` tie across adjacent identical pitches, `[...]N` repeats.
 * Never throws; returns `{ ok, error?, offset?, notes, tempo, durationSec, ticks }`.
 */
export function parseMml(source, opts = {}) {
  const safeOpts = opts && typeof opts === "object" ? opts : {};
  const defaultTempo = Math.max(20, Math.min(400, Number(safeOpts.tempo) || 120));
  const fail = (error, offset = 0) => ({
    ok: false,
    error,
    offset,
    notes: [],
    tempo: defaultTempo,
    durationSec: 0,
    ticks: 0,
  });

  if (typeof source !== "string") return fail("not_string", 0);
  if (source.length === 0) return fail("empty", 0);
  if (source.length > MAX_MML_BYTES) return fail("too_long", MAX_MML_BYTES);

  // Reject unsafe ASCII control chars (allow space, tab, CR, LF).
  for (let i = 0; i < source.length; i++) {
    const code = source.charCodeAt(i);
    if (code < 0x20 && code !== 0x09 && code !== 0x0a && code !== 0x0d) {
      return fail("bad_char", i);
    }
  }

  let idx = 0;
  let tempo = defaultTempo;
  let octave = 4;
  let defaultLen = 4;
  let defaultDotted = false;
  let volume = 11;
  let tick = 0;
  let timeSec = 0;
  let tiePending = false;
  let lastNote = null;
  let eventCount = 0;
  const notes = [];
  const loopStack = [];

  const readUint = () => {
    const start = idx;
    while (idx < source.length && source[idx] >= "0" && source[idx] <= "9") idx++;
    if (idx === start) return null;
    const raw = source.slice(start, idx);
    if (raw.length > 5) return NaN;
    return Number(raw);
  };

  const ticksToSec = (dtTicks, bpm) => (dtTicks / 16) * (60 / bpm);

  let steps = 0;
  const maxSteps = 2048;

  while (idx < source.length) {
    if (++steps > maxSteps) return fail("too_complex", idx);
    const ch = source[idx];
    if (ch === " " || ch === "\t" || ch === "\r" || ch === "\n") {
      idx++;
      continue;
    }

    const opPos = idx;
    const lower = ch.toLowerCase();

    if (ch === "[") {
      if (loopStack.length >= MAX_MML_LOOP_DEPTH) return fail("bad_loop", opPos);
      idx++;
      loopStack.push({ startIdx: idx, remaining: null });
      continue;
    }
    if (ch === "]") {
      if (loopStack.length === 0) return fail("bad_loop", opPos);
      idx++;
      const top = loopStack[loopStack.length - 1];
      if (top.remaining === null) {
        const count = readUint();
        if (count !== null && (!Number.isInteger(count) || count < 1 || count > MAX_MML_LOOP_COUNT)) {
          return fail("bad_loop", opPos);
        }
        top.remaining = count === null ? 2 : count;
        top.endIdx = idx;
      }
      top.remaining -= 1;
      if (top.remaining > 0) {
        idx = top.startIdx;
      } else {
        idx = top.endIdx;
        loopStack.pop();
      }
      continue;
    }

    if (lower === "t") {
      idx++;
      const val = readUint();
      if (!Number.isInteger(val) || val < 20 || val > 400) return fail("bad_tempo", opPos);
      tempo = val;
      continue;
    }
    if (lower === "o") {
      idx++;
      const val = readUint();
      if (!Number.isInteger(val) || val < 0 || val > 8) return fail("bad_octave", opPos);
      octave = val;
      continue;
    }
    if (ch === ">") {
      if (octave >= 8) return fail("bad_octave", opPos);
      octave++;
      idx++;
      continue;
    }
    if (ch === "<") {
      if (octave <= 0) return fail("bad_octave", opPos);
      octave--;
      idx++;
      continue;
    }
    if (lower === "l") {
      idx++;
      const val = readUint();
      if (!Number.isInteger(val) || !VALID_DENOMINATORS.has(val)) return fail("bad_length", opPos);
      defaultLen = val;
      defaultDotted = source[idx] === ".";
      if (defaultDotted) idx++;
      continue;
    }
    if (lower === "v") {
      idx++;
      const val = readUint();
      if (!Number.isInteger(val) || val < 0 || val > 15) return fail("bad_volume", opPos);
      volume = val;
      continue;
    }
    if (ch === "&") {
      if (!lastNote || tiePending) return fail("bad_tie", opPos);
      tiePending = true;
      idx++;
      continue;
    }

    if (lower === "r" || lower === "p" || Object.hasOwn(PITCH_CLASSES, lower)) {
      const isRest = lower === "r" || lower === "p";
      idx++;
      let acc = 0;
      let accPos = idx;
      if (!isRest && idx < source.length) {
        const mod = source[idx];
        if (mod === "#" || mod === "+") { acc = 1; idx++; }
        else if (mod === "-") { acc = -1; idx++; }
      }
      const explicitLen = readUint();
      let denom = defaultLen;
      let dotted = defaultDotted;
      if (explicitLen !== null) {
        if (!Number.isInteger(explicitLen) || !VALID_DENOMINATORS.has(explicitLen)) {
          return fail("bad_length", opPos);
        }
        denom = explicitLen;
        dotted = false;
      }
      if (idx < source.length && source[idx] === ".") {
        dotted = true;
        idx++;
      }

      const baseTicks = 64 / denom;
      const dtTicks = dotted ? baseTicks + baseTicks / 2 : baseTicks;
      const dtSec = ticksToSec(dtTicks, tempo);
      if (timeSec + dtSec > MAX_MML_DURATION_SEC) return fail("too_long_duration", opPos);

      if (isRest) {
        if (tiePending) return fail("bad_tie", opPos);
        lastNote = null;
        tick += dtTicks;
        timeSec += dtSec;
        continue;
      }

      const midi = (octave + 1) * 12 + PITCH_CLASSES[lower] + acc;
      if (midi < 0 || midi > 127) return fail("bad_pitch", accPos);

      if (tiePending) {
        if (!lastNote || lastNote.midi !== midi) return fail("bad_tie", opPos);
        lastNote.durationSec += dtSec;
        lastNote.durationTicks += dtTicks;
        tiePending = false;
      } else {
        if (++eventCount > MAX_MML_EVENTS) return fail("too_many_events", opPos);
        const evt = {
          midi,
          freq: Number(midiToFreq(midi).toFixed(2)),
          startSec: Number(timeSec.toFixed(6)),
          durationSec: dtSec,
          startTick: tick,
          durationTicks: dtTicks,
          volume: volume / 15,
          tempo,
        };
        notes.push(evt);
        lastNote = evt;
      }
      tick += dtTicks;
      timeSec += dtSec;
      continue;
    }

    return fail("bad_token", opPos);
  }

  if (loopStack.length > 0) return fail("bad_loop", idx);
  if (tiePending) return fail("bad_tie", idx);

  return {
    ok: true,
    notes: notes.map(n => ({ ...n, durationSec: Number(n.durationSec.toFixed(6)) })),
    tempo,
    durationSec: Number(timeSec.toFixed(6)),
    ticks: tick,
  };
}

export function createMmlPlayer(engine, {
  scheduleFn = (fn, ms) => setTimeout(fn, ms),
  cancelFn = handle => clearTimeout(handle),
} = {}) {
  let timers = [];
  let active = false;
  let key = "";
  let currentTrack = null;

  function clearTimers() {
    while (timers.length) {
      try { cancelFn(timers.pop()); } catch {}
    }
  }

  function scheduleLoop(track, { wave = "square", loop = true, gainScale = 0.08 } = {}) {
    clearTimers();
    if (!track?.ok || !track.notes.length) {
      active = false;
      return false;
    }
    active = true;
    for (const note of track.notes) {
      const startMs = Math.max(0, Math.round(note.startSec * 1000));
      const handle = scheduleFn(() => {
        if (!active) return;
        const prefs = engine.getPrefs?.();
        if (prefs && !prefs.music) return;
        if (!(note.volume > 0)) return;
        const gain = Math.max(0.005, Math.min(0.45, note.volume * gainScale));
        engine.playTone({
          freq: note.freq,
          duration: Math.max(0.03, note.durationSec * 0.92),
          wave,
          gain,
          bus: "music",
        });
      }, startMs);
      timers.push(handle);
    }
    if (loop && track.durationSec > 0) {
      const loopHandle = scheduleFn(() => {
        if (!active) return;
        scheduleLoop(track, { wave, loop, gainScale });
      }, Math.max(50, Math.round(track.durationSec * 1000)));
      timers.push(loopHandle);
    }
    return true;
  }

  return {
    get active() { return active; },
    get key() { return key; },
    get track() { return currentTrack; },
    start(source, opts = {}) {
      const safeOpts = opts && typeof opts === "object" ? opts : {};
      const wave = typeof safeOpts.wave === "string" && safeOpts.wave ? safeOpts.wave : "square";
      const loop = safeOpts.loop !== false;
      const gainScale = Number.isFinite(safeOpts.gainScale) ? safeOpts.gainScale : 0.08;
      const nextKey = JSON.stringify([source, Number(safeOpts.tempo) || 0, wave, loop, gainScale]);
      if (active && nextKey === key) return true;
      const parsed = parseMml(source, { tempo: safeOpts.tempo });
      if (!parsed.ok) {
        this.stop();
        return false;
      }
      key = nextKey;
      currentTrack = parsed;
      return scheduleLoop(parsed, { wave, loop, gainScale });
    },
    stop() {
      active = false;
      key = "";
      currentTrack = null;
      clearTimers();
    },
  };
}

function numField(obj, keys) {
  for (const key of keys) {
    const val = obj?.[key];
    if (typeof val === "number" && Number.isFinite(val)) return val;
  }
  return null;
}

function strField(obj, keys) {
  for (const key of keys) {
    const val = obj?.[key];
    if (typeof val === "string" && val.length > 0) return val;
  }
  return "";
}

function normalizeOutcome(records) {
  const result = records?.app_result && typeof records.app_result === "object" ? records.app_result : null;
  const raw = strField(result, ["outcome", "phase", "status"]) || strField(records, ["outcome", "phase", "status"]);
  return raw.toLowerCase();
}

function boardSignature(records) {
  if (!records || typeof records !== "object") return "";
  for (const key of ["board", "grid", "cells", "tiles", "hands", "stacks", "fen", "sfen", "moves", "turn"]) {
    if (records[key] !== undefined) {
      try {
        return JSON.stringify(records[key]).slice(0, 512);
      } catch {
        return String(records[key]);
      }
    }
  }
  return "";
}

const WIN_OUTCOMES = new Set(["won", "win", "victory", "complete", "completed", "solved", "cleared"]);
const LOSS_OUTCOMES = new Set(["lost", "loss", "lose", "defeat", "game_over", "gameover", "crashed", "failed", "busted"]);
const DRAW_OUTCOMES = new Set(["draw", "tie", "stalemate", "push"]);

export function createPlayerAudio({
  id = "",
  family = null,
  meta = null,
  engine = getSharedAudio(),
  onCaption = null,
  installGestures = true,
  mmlScheduleFn = undefined,
  mmlCancelFn = undefined,
} = {}) {
  const baseTheme = themeForApp(id, family, meta);
  let activeTheme = baseTheme;
  let manualIntensity = null;
  let manualBoss = null;
  let musicMutedByRecord = false;
  let activeMmlSpec = null;
  const mmlPlayer = createMmlPlayer(engine, {
    scheduleFn: mmlScheduleFn,
    cancelFn: mmlCancelFn,
  });

  const cleanupFns = [];
  if (installGestures && typeof document !== "undefined") {
    cleanupFns.push(installGestureUnlock(document));
  }
  if (typeof onCaption === "function") {
    cleanupFns.push(engine.onCaption(onCaption));
  }

  let started = false;
  let paused = false;
  let ended = false;
  let prev = null;
  let lastBuzzAt = 0;
  let restoreMusicOnUnmute = engine.getPrefs().music;

  function detectBoss(records) {
    if (manualBoss !== null) return manualBoss;
    if (!records || typeof records !== "object") return false;
    const musicObj = records.music && typeof records.music === "object" ? records.music : null;
    if (typeof musicObj?.boss === "boolean") return musicObj.boss;
    if (records.boss === true || records.boss_active === true || records.is_boss === true) return true;
    const bossPhase = numField(records, ["boss_phase", "bossPhase"]);
    if (bossPhase !== null && bossPhase > 0) return true;
    const mode = strField(records, ["mode", "phase", "status"]).toLowerCase();
    return mode.includes("boss");
  }

  function computeIntensity(records) {
    if (manualIntensity !== null) return manualIntensity;
    if (!records || typeof records !== "object") return 0.15;
    const musicObj = records.music && typeof records.music === "object" ? records.music : null;
    if (typeof musicObj?.intensity === "number" && Number.isFinite(musicObj.intensity)) {
      return Math.max(0, Math.min(1, musicObj.intensity));
    }
    let val = 0.15;
    const level = numField(records, ["level", "stage", "wave", "round", "depth"]);
    if (level !== null && level > 1) val = Math.max(val, Math.min(1, 0.15 + (level - 1) * 0.15));
    const combo = numField(records, ["combo", "streak", "speed"]);
    if (combo !== null && combo > 1) val = Math.max(val, Math.min(1, 0.15 + combo * 0.08));
    // Escalate intensity in low-life / danger states.
    const lives = numField(records, ["lives"]);
    const hp = numField(records, ["hp", "health", "shields"]);
    const maxHp = numField(records, ["max_hp", "maxHp", "max_health"]);
    if ((lives !== null && lives === 1) || (hp !== null && maxHp !== null && maxHp > 0 && hp / maxHp <= 0.25)) {
      val = Math.max(val, 0.78);
    }
    if (detectBoss(records)) val = Math.max(val, 0.85);
    return Math.max(0, Math.min(1, val));
  }

  function extractMusicSpec(records) {
    if (!records || typeof records !== "object") return null;
    let mml = null;
    let wave = "square";
    let tempo = undefined;
    let loop = true;
    let themeOverride = null;
    let muteMusic = false;

    if (typeof records.mml === "string" && records.mml.trim().length > 0) {
      mml = records.mml.trim();
    }
    if (typeof records.music === "string" && records.music.trim().length > 0) {
      const s = records.music.trim();
      if (MUSIC_THEME_SET.has(s)) themeOverride = s;
      else mml = s;
    } else if (records.music && typeof records.music === "object") {
      const m = records.music;
      if (m.mute_music === true || m.muteMusic === true) muteMusic = true;
      if (typeof m.theme === "string" && MUSIC_THEME_SET.has(m.theme)) themeOverride = m.theme;
      if (typeof m.mml === "string" && m.mml.trim().length > 0) mml = m.mml.trim();
      if (typeof m.wave === "string" && m.wave) wave = m.wave;
      if (typeof m.tempo === "number" && Number.isFinite(m.tempo)) tempo = m.tempo;
      if (typeof m.loop === "boolean") loop = m.loop;
    }

    if (themeOverride) activeTheme = themeOverride;
    musicMutedByRecord = muteMusic;
    if (mml) return { mml, wave, tempo, loop };
    if (records.mml === "" || (records.music && typeof records.music === "object" && records.music.mml === "")) {
      return { clear: true };
    }
    return null;
  }

  function syncMusic(records = null) {
    const prefs = engine.getPrefs();
    const shouldPlay = started && !paused && !ended && prefs.music && !musicMutedByRecord;
    if (!shouldPlay) {
      mmlPlayer.stop();
      if (engine.musicActive) engine.stopMusic();
      return;
    }

    if (activeMmlSpec) {
      if (engine.musicActive) engine.stopMusic();
      mmlPlayer.start(activeMmlSpec.mml, activeMmlSpec);
      return;
    }

    mmlPlayer.stop();
    if (!activeTheme) {
      engine.stopMusic();
      return;
    }
    const stage = (numField(records, ["stage", "level", "wave"]) ?? 1) >= 2 ? 2 : 1;
    const intensity = computeIntensity(records);
    const boss = detectBoss(records);
    if (!engine.musicActive) engine.startMusic(activeTheme, { stage, intensity, boss });
    else engine.updateMusic({ theme: activeTheme, stage, intensity, boss });
  }

  cleanupFns.push(engine.onPrefs(() => syncMusic(prev?.raw ?? null)));

  function handleExplicitAudio(records) {
    if (!records || typeof records !== "object") {
      return { handled: false, musicChanged: false, musicSynced: false };
    }
    let handled = false;
    let musicChanged = false;
    let musicSynced = false;
    const prevTheme = activeTheme;
    const prevMutedByRecord = musicMutedByRecord;
    const musicSpec = extractMusicSpec(records);
    const themeChanged = activeTheme !== prevTheme;
    const unmutedByRecord = prevMutedByRecord && !musicMutedByRecord;
    const isThemeString = typeof records.music === "string" && MUSIC_THEME_SET.has(records.music.trim());

    if (musicSpec?.clear) {
      activeMmlSpec = null;
      mmlPlayer.stop();
      syncMusic(records);
      musicSynced = true;
      musicChanged = true;
    } else if (musicSpec) {
      const parsed = parseMml(musicSpec.mml, { tempo: musicSpec.tempo });
      if (parsed.ok) {
        activeMmlSpec = musicSpec;
        if (started && !paused && !ended && engine.getPrefs().music && !musicMutedByRecord) {
          if (engine.musicActive) engine.stopMusic();
          if (!mmlPlayer.start(musicSpec.mml, musicSpec)) {
            activeMmlSpec = null;
            syncMusic(records);
          }
          musicSynced = true;
        } else if (musicMutedByRecord) {
          mmlPlayer.stop();
          if (engine.musicActive) engine.stopMusic();
          musicSynced = true;
        }
        musicChanged = true;
      } else {
        activeMmlSpec = null;
        mmlPlayer.stop();
        if (started && !paused && !ended && engine.getPrefs().music && !musicMutedByRecord) {
          syncMusic(records);
          musicSynced = true;
        }
        musicChanged = true;
      }
    } else if (musicMutedByRecord) {
      mmlPlayer.stop();
      if (engine.musicActive) engine.stopMusic();
      musicSynced = true;
      musicChanged = true;
    } else if (isThemeString) {
      activeMmlSpec = null;
      mmlPlayer.stop();
      musicChanged = true;
    } else if (themeChanged || unmutedByRecord) {
      musicChanged = true;
      if (unmutedByRecord && activeMmlSpec) {
        syncMusic(records);
        musicSynced = true;
      }
    }

    const list = Array.isArray(records.audio_cues) ? records.audio_cues
      : Array.isArray(records.cues) ? records.cues : [];
    for (const item of list) {
      if (typeof item === "string") {
        engine.play(item);
        handled = true;
      } else if (item && typeof item === "object") {
        if (item.freq) engine.playTone(item);
        else if (item.name || item.cue) engine.play(item.name || item.cue, item);
        handled = true;
      }
    }
    if (records.audio && typeof records.audio === "object") {
      if (records.audio.freq) { engine.playTone(records.audio); handled = true; }
      else if (records.audio.cue || records.audio.name) {
        engine.play(records.audio.cue || records.audio.name, records.audio);
        handled = true;
      }
    }
    if (id === "chip8") {
      const st = numField(records, ["sound_timer", "soundTimer", "st"]) ?? 0;
      const now = Date.now();
      const prevSt = prev?.soundTimer ?? 0;
      if (st > 0 && (prevSt === 0 || now - lastBuzzAt >= 120)) {
        lastBuzzAt = now;
        engine.play("buzz", { freq: 440, duration: Math.min(0.28, 0.04 * st), wave: "square" });
        handled = true;
      }
    }
    return { handled, musicChanged, musicSynced };
  }

  function extractSummary(records) {
    return {
      raw: records,
      outcome: normalizeOutcome(records),
      score: numField(records, ["score", "points", "matches", "cleared"])
        ?? numField(records?.app_result, ["score", "points"]),
      coins: numField(records, ["coins", "gold", "gems"]),
      lives: numField(records, ["lives", "hp", "health", "shields", "fuel"]),
      level: numField(records, ["level", "stage", "wave", "round"]),
      captures: numField(records, ["captures", "hits", "enemies_defeated"]),
      misses: numField(records, ["misses", "errors", "mistakes"]),
      combo: numField(records, ["combo", "streak"]) ?? 0,
      boss: detectBoss(records),
      check: Boolean(records?.in_check || records?.check),
      errorMsg: strField(records, ["error", "warning", "invalid_reason"]),
      soundTimer: numField(records, ["sound_timer", "soundTimer", "st"]) ?? 0,
      beat: numField(records, ["beat", "tick_count", "pulse", "beats"]),
      sig: boardSignature(records),
    };
  }

  function onInput(_token, { isCalculator = false, isNote = false } = {}) {
    started = true;
    engine.unlock();
    if (!isCalculator && !isNote) syncMusic(prev?.raw ?? null);
  }

  function onFrame(records, { timer = false, steering = false, isCalculator = false } = {}) {
    if (!records || typeof records !== "object") return;
    const { handled: explicit, musicChanged, musicSynced: initialMusicSynced } = handleExplicitAudio(records);
    let musicSynced = initialMusicSynced;
    const cur = extractSummary(records);

    if (!prev) {
      if (musicChanged && !musicSynced && started && !paused && !ended && !activeMmlSpec && !musicMutedByRecord) {
        syncMusic(records);
      }
      prev = cur;
      return;
    }

    // Keep dynamic music theme, intensity, and boss state synced once per frame.
    if (!musicSynced && started && !paused && !ended && !activeMmlSpec && !musicMutedByRecord) {
      if (musicChanged || cur.boss !== prev.boss || (cur.level !== prev.level) || (cur.combo !== prev.combo) || (cur.lives !== prev.lives)) {
        syncMusic(records);
        musicSynced = true;
      } else if (records.music && typeof records.music === "object" && (records.music.theme || records.music.intensity !== undefined || records.music.boss !== undefined)) {
        syncMusic(records);
        musicSynced = true;
      }
    }

    if (!explicit) {
      // Outcome transitions
      const wasWin = WIN_OUTCOMES.has(prev.outcome);
      const isWin = WIN_OUTCOMES.has(cur.outcome);
      const wasLoss = LOSS_OUTCOMES.has(prev.outcome);
      const isLoss = LOSS_OUTCOMES.has(cur.outcome);
      const wasDraw = DRAW_OUTCOMES.has(prev.outcome);
      const isDraw = DRAW_OUTCOMES.has(cur.outcome);

      if (isWin && !wasWin) {
        ended = true;
        mmlPlayer.stop();
        engine.stopMusic();
        engine.play(cur.outcome === "cleared" || cur.outcome === "won" ? "win" : "complete");
      } else if (isLoss && !wasLoss) {
        ended = true;
        mmlPlayer.stop();
        engine.stopMusic();
        engine.play("loss");
      } else if (isDraw && !wasDraw) {
        ended = true;
        mmlPlayer.stop();
        engine.stopMusic();
        engine.play("draw");
      } else if ((wasWin || wasLoss || wasDraw) && !isWin && !isLoss && !isDraw) {
        ended = false;
        if (!musicSynced) {
          syncMusic(records);
          musicSynced = true;
        }
        engine.play("start");
      } else if (cur.boss && !prev.boss) {
        engine.play("boss");
        if (!musicSynced) {
          syncMusic(records);
          musicSynced = true;
        }
      } else if (cur.lives !== null && prev.lives !== null && cur.lives < prev.lives) {
        engine.play("hurt");
      } else if (cur.misses !== null && prev.misses !== null && cur.misses > prev.misses) {
        engine.play("invalid");
      } else if (cur.level !== null && prev.level !== null && cur.level > prev.level) {
        engine.play("levelup");
        if (!musicSynced) {
          syncMusic(records);
          musicSynced = true;
        }
      } else if (cur.check && !prev.check) {
        engine.play("check");
      } else if (cur.coins !== null && prev.coins !== null && cur.coins > prev.coins) {
        engine.play("coin");
      } else if (cur.captures !== null && prev.captures !== null && cur.captures > prev.captures) {
        engine.play("capture");
      } else if (cur.combo >= 3 && cur.combo > prev.combo) {
        engine.play("combo", { combo: cur.combo });
      } else if (cur.score !== null && prev.score !== null && cur.score > prev.score) {
        if (id === "rhythm-lanes") {
          const steps = [523.25, 587.33, 659.25, 783.99, 880, 1046.5];
          const freq = steps[(cur.combo || 0) % steps.length];
          engine.playTone({ freq, duration: 0.14, wave: "triangle", gain: 0.12 });
        } else {
          engine.play("score", { pitch: cur.combo > 1 ? 1 + Math.min(0.45, cur.combo * 0.05) : 1 });
        }
      } else if (id === "metronome-tap-tempo" && cur.beat !== null && cur.beat !== prev.beat) {
        const barLen = numField(records, ["beats_per_bar", "meter", "subdivision"]) || 4;
        engine.play("tick", { accent: cur.beat % barLen === 1 || cur.beat % barLen === 0, force: true });
      } else if (!timer && !steering) {
        if (cur.errorMsg && cur.errorMsg !== prev.errorMsg) {
          engine.play("invalid");
        } else if (isCalculator) {
          engine.play("click");
        } else if (cur.sig !== prev.sig) {
          if (family === "cards") engine.play("card");
          else if (family === "dice" || family === "casino") engine.play("dice");
          else if (family === "boards" || family === "puzzles") engine.play("move");
          else engine.play("step");
        }
      }
    }

    prev = cur;
  }

  function onAlarm(alarmId = "") {
    engine.unlock();
    engine.play("alarm", { caption: alarmId ? "Alarm: " + alarmId : "Timer alarm", hapticMs: 40 });
  }

  function onSave(label = "Saved") {
    engine.play("save", { caption: label });
  }

  function syncPaused(isPaused) {
    paused = Boolean(isPaused);
    syncMusic(prev?.raw ?? null);
  }

  function setIntensity(value) {
    manualIntensity = value === null || value === undefined ? null : Math.max(0, Math.min(1, Number(value) || 0));
    if (manualIntensity !== null) engine.setIntensity?.(manualIntensity);
    syncMusic(prev?.raw ?? null);
    return manualIntensity;
  }

  function setBossMode(enabled) {
    manualBoss = enabled === null || enabled === undefined ? null : Boolean(enabled);
    if (manualBoss !== null) engine.setBossMode?.(manualBoss);
    syncMusic(prev?.raw ?? null);
    return manualBoss;
  }

  function toggleAudio() {
    engine.unlock();
    const cur = engine.getPrefs();
    const anyOn = cur.sfx || (Boolean(activeTheme || activeMmlSpec) && cur.music);
    if (anyOn) {
      restoreMusicOnUnmute = cur.music;
      engine.setPrefs({ sfx: false, music: false });
    } else {
      const next = engine.setPrefs({ sfx: true, music: Boolean(restoreMusicOnUnmute) });
      engine.play("click", { force: true });
      if (started && !paused && !ended && (activeTheme || activeMmlSpec) && next.music) syncMusic(prev?.raw ?? null);
    }
    return engine.getPrefs();
  }

  function destroy() {
    mmlPlayer.stop();
    engine.stopMusic();
    while (cleanupFns.length) {
      const fn = cleanupFns.pop();
      try { fn(); } catch {}
    }
  }

  return {
    get theme() { return activeTheme; },
    get mmlActive() { return mmlPlayer.active; },
    getPrefs: () => engine.getPrefs(),
    onPrefs: fn => engine.onPrefs(fn),
    openSettings: trigger => engine.openSettings(trigger),
    toggleAudio,
    onInput,
    onFrame,
    onAlarm,
    onSave,
    syncPaused,
    setIntensity,
    setBossMode,
    destroy,
  };
}
