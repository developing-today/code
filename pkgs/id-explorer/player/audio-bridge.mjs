import { getSharedAudio, installGestureUnlock } from "../community/audio.mjs";

const HARBOR_GAMES = new Set([
  "aurora-reach",
  "drift-salvage",
  "galley-rush",
  "harbor-auction",
  "night-ferryman",
  "pinwheel-pier",
  "prism-quay",
  "reef-rush",
  "tide-lines",
  "tide-merge",
]);

const ARCADE_GAMES = new Set([
  "artillery-wind",
  "asteroids",
  "atc-sequencing",
  "brass-darts",
  "bricks",
  "cave-copter",
  "citadel-race",
  "comet-rally",
  "crank-castle",
  "driftline",
  "elevator-dispatch",
  "falling-sand-lab",
  "gravity-slalom",
  "honey-run",
  "lantern-karts",
  "lantern-lanes",
  "light-trails",
  "marble-roll",
  "orbit-arcade",
  "orbit-sweep",
  "pacifism",
  "paddle-ball",
  "paper-comet",
  "particle-playground",
  "pinball-table",
  "rain-diver",
  "rhythm-lanes",
  "ribbon-rush",
  "sky-courier",
  "slipstream-sleds",
  "space-invaders",
  "traffic-flow-sim",
  "trio-drop",
  "tunnel-digger",
  "twinstick-arena",
  "vector-tank",
  "volt-vault",
]);

const CAVERN_GAMES = new Set([
  "bellhop-peak",
  "burrow-bell",
  "cairn",
  "cistern-keep",
  "cloud-cobbler",
  "delta-works",
  "emberhold",
  "epidemic-grid",
  "faultline",
  "ice-crown",
  "loomdeep",
  "rune-caverns",
  "signal-loom",
  "switchback",
  "tidal-abbey",
  "tower-defense-grid",
  "wildfire-spread",
]);

const UTILITY_APPS = new Set([
  "atlas-notes",
  "cal-personal",
  "cal-shared",
  "checklist",
  "core-graph",
  "crew-calls",
  "decks",
  "gemini-viewer",
  "gopher-viewer",
  "instagram",
  "irc",
  "jira",
  "launchpad",
  "lending",
  "lounge",
  "markdown-table-pivot",
  "meeting-planner",
  "mind-map",
  "notebook",
  "notes-wall",
  "notion",
  "obsidian",
  "phpbb",
  "poll",
  "sheets",
  "sketch",
  "sprite-studio",
  "ssh-viewer",
  "sticky-didit",
  "study",
  "telnet-viewer",
  "timers",
  "twitter",
  "whiteboard",
]);

export function themeForApp(id, family = null) {
  if (!id || UTILITY_APPS.has(id) || id === "metronome-tap-tempo") return null;
  if (HARBOR_GAMES.has(id)) return "harbor";
  if (ARCADE_GAMES.has(id) || family === "arcade") return "arcade";
  if (CAVERN_GAMES.has(id)) return "cavern";
  if (["boards", "cards", "dice", "casino", "puzzles"].includes(family)) return "parlor";
  return null;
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
  engine = getSharedAudio(),
  onCaption = null,
  installGestures = true,
} = {}) {
  const theme = themeForApp(id, family);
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

  function computeIntensity(records) {
    if (!records || typeof records !== "object") return 0.15;
    const level = numField(records, ["level", "stage", "wave", "round", "depth"]);
    if (level !== null && level > 1) return Math.min(1, 0.15 + (level - 1) * 0.15);
    const combo = numField(records, ["combo", "streak", "speed"]);
    if (combo !== null && combo > 1) return Math.min(1, 0.15 + combo * 0.08);
    return 0.15;
  }

  function syncMusic(records = null) {
    if (!theme) {
      engine.stopMusic();
      return;
    }
    const prefs = engine.getPrefs();
    if (started && !paused && !ended && prefs.music) {
      const stage = (numField(records, ["stage", "level", "wave"]) ?? 1) >= 2 ? 2 : 1;
      const intensity = computeIntensity(records);
      if (!engine.musicActive) engine.startMusic(theme, { stage, intensity });
      else engine.updateMusic({ theme, stage, intensity });
    } else if (engine.musicActive) {
      engine.stopMusic();
    }
  }

  cleanupFns.push(engine.onPrefs(() => syncMusic(prev?.raw ?? null)));

  function handleExplicitAudio(records) {
    if (!records || typeof records !== "object") return false;
    let handled = false;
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
    return handled;
  }

  function extractSummary(records) {
    return {
      raw: records,
      outcome: normalizeOutcome(records),
      score: numField(records, ["score", "points", "coins", "matches", "cleared"])
        ?? numField(records?.app_result, ["score", "points"]),
      lives: numField(records, ["lives", "hp", "health", "shields", "fuel"]),
      level: numField(records, ["level", "stage", "wave", "round"]),
      captures: numField(records, ["captures", "hits", "enemies_defeated"]),
      misses: numField(records, ["misses", "errors", "mistakes"]),
      combo: numField(records, ["combo", "streak"]) ?? 0,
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
    const explicit = handleExplicitAudio(records);
    const cur = extractSummary(records);

    if (!prev) {
      prev = cur;
      return;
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
        engine.stopMusic();
        engine.play(cur.outcome === "cleared" || cur.outcome === "won" ? "win" : "complete");
      } else if (isLoss && !wasLoss) {
        ended = true;
        engine.stopMusic();
        engine.play("loss");
      } else if (isDraw && !wasDraw) {
        ended = true;
        engine.stopMusic();
        engine.play("draw");
      } else if ((wasWin || wasLoss || wasDraw) && !isWin && !isLoss && !isDraw) {
        ended = false;
        syncMusic(records);
        engine.play("start");
      } else if (cur.lives !== null && prev.lives !== null && cur.lives < prev.lives) {
        engine.play("hurt");
      } else if (cur.misses !== null && prev.misses !== null && cur.misses > prev.misses) {
        engine.play("invalid");
      } else if (cur.level !== null && prev.level !== null && cur.level > prev.level) {
        engine.play("levelup");
        syncMusic(records);
      } else if (cur.check && !prev.check) {
        engine.play("check");
      } else if (cur.captures !== null && prev.captures !== null && cur.captures > prev.captures) {
        engine.play("capture");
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

  function toggleAudio() {
    engine.unlock();
    const cur = engine.getPrefs();
    const anyOn = cur.sfx || (Boolean(theme) && cur.music);
    if (anyOn) {
      restoreMusicOnUnmute = cur.music;
      engine.setPrefs({ sfx: false, music: false });
    } else {
      const next = engine.setPrefs({ sfx: true, music: Boolean(restoreMusicOnUnmute) });
      engine.play("click", { force: true });
      if (started && !paused && !ended && theme && next.music) syncMusic(prev?.raw ?? null);
    }
    return engine.getPrefs();
  }

  function destroy() {
    engine.stopMusic();
    while (cleanupFns.length) {
      const fn = cleanupFns.pop();
      try { fn(); } catch {}
    }
  }

  return {
    theme,
    getPrefs: () => engine.getPrefs(),
    onPrefs: fn => engine.onPrefs(fn),
    openSettings: trigger => engine.openSettings(trigger),
    toggleAudio,
    onInput,
    onFrame,
    onAlarm,
    onSave,
    syncPaused,
    destroy,
  };
}
