// HiDPI canvas visualizers and sample-accurate Web Audio studio for timing apps
// (`rhythm-lanes` and `metronome-tap-tempo`). Works headless in Node tests too.

const INK = "#0b1530";
const PANEL = "#111f3f";
const BORDER = "#2c4676";
const IVORY = "#fff4cc";
const MUTED = "#9eb5d9";
const MINT = "#62ffce";
const SKY = "#68dffa";
const GOLD = "#ffce61";
const CORAL = "#ff725c";
const LILAC = "#d39aff";

const LANE_LABELS = ["D", "F", "J", "K"];
const LANE_KEYS = ["d", "f", "j", "k"];
const LANE_COLORS = [SKY, MINT, GOLD, CORAL];

function readPrefsSnapshot(override) {
  if (override && typeof override === "object") {
    return {
      sfx: override.sfx !== false,
      music: Boolean(override.music),
      volume: Number.isFinite(override.volume) ? Math.max(0, Math.min(1, override.volume)) : 0.7,
    };
  }
  try {
    const raw = globalThis.localStorage?.getItem("id.audio.prefs");
    if (raw) {
      const p = JSON.parse(raw);
      return {
        sfx: p.sfx !== false,
        music: Boolean(p.music),
        volume: Number.isFinite(p.volume) ? Math.max(0, Math.min(1, p.volume)) : 0.7,
      };
    }
  } catch {}
  return { sfx: true, music: true, volume: 0.7 };
}

// Parse pure timing values from metronome-tap-tempo semantic Panel.records()
// or human lines: { bpm, beats, unit, accents, beatMs, barMs, taps, lines }.
export function parseMetronomeState(records, text = "") {
  const lines = Array.isArray(records?.lines)
    ? records.lines.map(String)
    : String(text || "").split("\n");
  let bpm = 120;
  let beats = 4;
  let unit = 4;
  let accents = [1];
  let tapCount = 0;
  let avgMs = null;

  for (const line of lines) {
    const tempo = line.match(/Tempo:\s*([0-9]+(?:\.[0-9]+)?)\s*BPM/i);
    if (tempo) bpm = Number(tempo[1]);
    const sig = line.match(/Time signature:\s*(\d+)\s*\/\s*(\d+)/i);
    if (sig) {
      beats = Math.max(1, Number(sig[1]));
      unit = Math.max(1, Number(sig[2]));
    }
    const acc = line.match(/Accents:\s*(.+)$/i);
    if (acc) {
      const tokens = acc[1].trim().split(/\s+/);
      const parsed = [];
      tokens.forEach((tok, idx) => {
        if (tok === ">") parsed.push(idx + 1);
      });
      accents = parsed;
    }
    const taps = line.match(/Taps:\s*(\d+)(?:,\s*average interval\s*([0-9.]+)\s*ms)?/i);
    if (taps) {
      tapCount = Number(taps[1]);
      if (taps[2]) avgMs = Number(taps[2]);
    }
  }

  const safeBpm = Math.max(20, Math.min(300, Number.isFinite(bpm) ? bpm : 120));
  const beatSeconds = 60 / safeBpm;
  return {
    bpm: safeBpm,
    beats,
    unit,
    accents,
    tapCount,
    avgMs,
    beatMs: beatSeconds * 1000,
    barMs: beatSeconds * beats * 1000,
  };
}

// Compute upcoming Web Audio beat timestamps strictly inside [now, now + horizonSec].
// Returns { events: [{ beatIndex, barIndex, beatInBar, time, accented }], nextBeatIndex, nextBeatTime }.
export function planBeatSchedule({
  now,
  horizonSec = 0.14,
  bpm = 120,
  beatsPerBar = 4,
  accents = [1],
  nextBeatIndex = 0,
  nextBeatTime = now,
}) {
  const safeBpm = Math.max(20, Math.min(300, Number.isFinite(bpm) ? bpm : 120));
  const safeBeats = Math.max(1, Math.min(16, Math.floor(beatsPerBar || 4)));
  const stepSec = 60 / safeBpm;
  let t = Number.isFinite(nextBeatTime) ? nextBeatTime : now;
  let idx = Math.max(0, Math.floor(nextBeatIndex || 0));
  // If playback stalled significantly behind now, resync cleanly to now without flooding clicks.
  if (t < now - Math.max(0.25, stepSec * 2)) {
    const skipped = Math.floor((now - t) / stepSec);
    idx += skipped;
    t += skipped * stepSec;
    if (t < now - 0.02) {
      t = now;
      idx += 1;
    }
  }
  const limit = now + Math.max(0.02, horizonSec);
  const events = [];
  const accentSet = new Set(Array.isArray(accents) ? accents : [1]);
  let guard = 0;
  while (t <= limit && guard < 32) {
    const beatInBar = (idx % safeBeats) + 1;
    events.push({
      beatIndex: idx,
      barIndex: Math.floor(idx / safeBeats) + 1,
      beatInBar,
      time: t,
      accented: accentSet.has(beatInBar),
    });
    idx += 1;
    t += stepSec;
    guard += 1;
  }
  return { events, nextBeatIndex: idx, nextBeatTime: t };
}

// Parse visible falling notes and lanes from rhythm-lanes text screen or records JSON.
export function parseRhythmState(records, text = "") {
  const rec = records && typeof records === "object" ? records : {};
  const tick = Number.isFinite(rec.tick) ? rec.tick : Number(String(text).match(/tick\s+(\d+)/i)?.[1] ?? 0);
  const score = Number.isFinite(rec.score) ? rec.score : Number(String(text).match(/score\s+(\d+)/i)?.[1] ?? 0);
  const combo = Number.isFinite(rec.combo) ? rec.combo : Number(String(text).match(/combo\s+(\d+)/i)?.[1] ?? 0);
  const best = Number.isFinite(rec.best_combo) ? rec.best_combo : 0;
  const accuracy = Number.isFinite(rec.accuracy) ? rec.accuracy : 100;
  const last = typeof rec.last === "string" ? rec.last : "";
  const outcome = typeof rec.outcome === "string" ? rec.outcome : "";
  const totalNotes = Number.isFinite(rec.notes) ? rec.notes : 0;

  // Parse 16 board rows from view text: lines containing pipe delimiters `|...|...|...|...|`
  const gridRows = [];
  for (const rawLine of String(text || "").split("\n")) {
    const trimmed = rawLine.trim();
    if (!trimmed.startsWith("|") || !trimmed.endsWith("|")) continue;
    const parts = trimmed.slice(1, -1).split("|");
    if (parts.length !== 4) continue;
    gridRows.push(parts.map(cell => ({
      active: cell.includes("o") || cell.includes("O"),
      strikeLine: cell.includes("="),
    })));
  }

  return { tick, score, combo, best, accuracy, last, outcome, totalNotes, gridRows };
}

function createClickVoice(ctx, time, accented, volume) {
  if (!ctx || typeof ctx.createOscillator !== "function") return;
  const osc = ctx.createOscillator();
  const gain = ctx.createGain();
  osc.type = accented ? "triangle" : "sine";
  osc.frequency.setValueAtTime(accented ? 1320 : 880, time);
  const peak = Math.max(0.001, Math.min(0.45, (accented ? 0.34 : 0.2) * volume));
  gain.gain.setValueAtTime(0.0001, time);
  gain.gain.exponentialRampToValueAtTime(peak, time + 0.004);
  gain.gain.exponentialRampToValueAtTime(0.0001, time + (accented ? 0.075 : 0.05));
  osc.connect(gain);
  gain.connect(ctx.destination);
  osc.start(time);
  osc.stop(time + 0.085);
}

function prepareCanvas(canvas, w = 480, h = 288, scale) {
  const density = Math.max(1, Math.min(3, scale || (typeof window !== "undefined" ? window.devicePixelRatio || 1 : 1)));
  if (canvas.width !== Math.round(w * density) || canvas.height !== Math.round(h * density)) {
    canvas.width = Math.round(w * density);
    canvas.height = Math.round(h * density);
  }
  const ctx = canvas.getContext("2d", { alpha: false });
  if (!ctx) return null;
  ctx.setTransform(canvas.width / w, 0, 0, canvas.height / h, 0, 0);
  return ctx;
}

function roundRect(ctx, x, y, w, h, r) {
  ctx.beginPath();
  if (typeof ctx.roundRect === "function") {
    ctx.roundRect(x, y, w, h, r);
  } else {
    ctx.moveTo(x + r, y);
    ctx.lineTo(x + w - r, y);
    ctx.quadraticCurveTo(x + w, y, x + w, y + r);
    ctx.lineTo(x + w, y + h - r);
    ctx.quadraticCurveTo(x + w, y + h, x + w - r, y + h);
    ctx.lineTo(x + r, y + h);
    ctx.quadraticCurveTo(x, y + h, x, y + h - r);
    ctx.lineTo(x, y + r);
    ctx.quadraticCurveTo(x, y, x + r, y);
    ctx.closePath();
  }
}

export function createRhythmStudio(id, { send, audioPrefs } = {}) {
  let active = false;
  let audioCtx = null;
  let schedulerTimer = null;
  let nextBeatIndex = 0;
  let nextBeatTime = 0;
  let lastBeat = { beatInBar: 1, barIndex: 1, accented: true, time: 0 };
  let metroState = parseMetronomeState(null, "");
  let lastRhythmData = parseRhythmState(null, "");
  let tapStartMs = null, lastTapMs = null;

  const canvas = typeof document !== "undefined" ? document.createElement("canvas") : null;
  if (canvas) {
    canvas.width = 480;
    canvas.height = 288;
    canvas.className = "midway-scene rhythm-art selectable";
    canvas.setAttribute("role", "img");
    canvas.setAttribute(
      "aria-label",
      id === "metronome-tap-tempo"
        ? "Metronome beat strip and tap-tempo pad. Tap beat to toggle audio pulse or tap tempo."
        : "Rhythm lanes highway. Tap a lane or press D, F, J, or K on the strike line.",
    );
    canvas.addEventListener("pointerdown", event => {
      if (!send) return;
      const rect = canvas.getBoundingClientRect();
      if (!rect.width || !rect.height) return;
      const x = ((event.clientX - rect.left) / rect.width) * 480;
      const y = ((event.clientY - rect.top) / rect.height) * 288;
      if (id === "rhythm-lanes") {
        const { laneW } = highway();
        const left = (480 - laneW * 4) / 2;
        const idx = Math.floor((x - left) / laneW);
        if (idx >= 0 && idx < 4) send(LANE_KEYS[idx]);
      } else if (id === "metronome-tap-tempo") {
        // Right half acts as Tap Tempo pad; left circle toggles crisp audio click loop.
        if (x < 220 && y >= 56 && y <= 230) {
          toggleAudioLoop();
        } else {
          const nowMs = Math.round(performance.now());
          if (tapStartMs === null || lastTapMs === null || nowMs - lastTapMs > 3000) tapStartMs = nowMs;
          lastTapMs = nowMs;
          send("tap " + (nowMs - tapStartMs));
        }
      }
    });
  }

  function ensureAudioContext() {
    if (audioCtx || typeof globalThis === "undefined") return audioCtx;
    const Ctor = globalThis.AudioContext || globalThis.webkitAudioContext;
    if (!Ctor) return null;
    try {
      audioCtx = new Ctor();
    } catch {
      audioCtx = null;
    }
    return audioCtx;
  }

  function stopLoop() {
    active = false;
    if (schedulerTimer) {
      clearInterval(schedulerTimer);
      schedulerTimer = null;
    }
    paintOnly();
  }

  function pumpSchedule() {
    if (!active) return;
    const ctx = ensureAudioContext();
    if (!ctx) return;
    if (ctx.state === "suspended" && typeof ctx.resume === "function") {
      ctx.resume().catch(() => {});
    }
    const prefs = readPrefsSnapshot(audioPrefs?.());
    const result = planBeatSchedule({
      now: ctx.currentTime,
      horizonSec: 0.12,
      bpm: metroState.bpm,
      beatsPerBar: metroState.beats,
      accents: metroState.accents,
      nextBeatIndex,
      nextBeatTime: nextBeatTime || ctx.currentTime + 0.01,
    });
    nextBeatIndex = result.nextBeatIndex;
    nextBeatTime = result.nextBeatTime;
    for (const ev of result.events) {
      lastBeat = ev;
      if (prefs.sfx || prefs.music) {
        createClickVoice(ctx, ev.time, ev.accented, prefs.volume);
      }
    }
    paintOnly();
  }

  function startLoop() {
    const ctx = ensureAudioContext();
    active = true;
    nextBeatIndex = 0;
    nextBeatTime = ctx ? ctx.currentTime + 0.02 : 0;
    if (schedulerTimer) clearInterval(schedulerTimer);
    pumpSchedule();
    schedulerTimer = setInterval(pumpSchedule, 25);
  }

  function toggleAudioLoop() {
    if (active) stopLoop();
    else startLoop();
  }

  // A portrait phone has room for a taller highway: more warning per note.
  const highway = () => {
    const tall = typeof matchMedia === "function" && matchMedia("(max-width: 600px) and (orientation: portrait)").matches;
    return tall ? { height: 520, laneW: 116 } : { height: 288, laneW: 84 };
  };

  function drawRhythmLanes(ctx) {
    const { height, laneW } = highway();
    ctx.fillStyle = INK;
    ctx.fillRect(0, 0, 480, height);

    const rows = Math.max(16, lastRhythmData.gridRows.length || 16);
    const left = (480 - laneW * 4) / 2;
    const top = 34;
    const laneH = height - 66;
    const rowH = laneH / rows;

    // Header telemetry bar
    ctx.fillStyle = PANEL;
    roundRect(ctx, left, 8, laneW * 4, 20, 6);
    ctx.fill();
    ctx.fillStyle = IVORY;
    ctx.font = "600 11px ui-monospace, monospace";
    ctx.textBaseline = "middle";
    ctx.textAlign = "left";
    ctx.fillText(`SCORE ${lastRhythmData.score}  COMBO ${lastRhythmData.combo}x`, left + 10, 18);
    ctx.textAlign = "right";
    ctx.fillStyle = lastRhythmData.last === "perfect" ? MINT : lastRhythmData.last === "good" ? GOLD : lastRhythmData.last === "miss" || lastRhythmData.last === "stray" ? CORAL : MUTED;
    const badge = (lastRhythmData.last || `${lastRhythmData.accuracy}% ACC`).toUpperCase();
    ctx.fillText(badge, left + laneW * 4 - 10, 18);

    // 4 lanes + beat grid
    for (let lane = 0; lane < 4; lane++) {
      const lx = left + lane * laneW;
      ctx.fillStyle = lane % 2 === 0 ? "#101c39" : "#142347";
      ctx.fillRect(lx, top, laneW, laneH);
      ctx.strokeStyle = BORDER;
      ctx.lineWidth = 1;
      ctx.strokeRect(lx + 0.5, top + 0.5, laneW - 1, laneH - 1);

      // Strike zone bar on last row
      const strikeY = top + (rows - 1) * rowH;
      ctx.fillStyle = "rgba(255,244,204,0.10)";
      ctx.fillRect(lx + 2, strikeY, laneW - 4, rowH);
      ctx.fillStyle = LANE_COLORS[lane];
      ctx.fillRect(lx + 6, strikeY + rowH * 0.5 - 1.5, laneW - 12, 3);

      // Lane footer key pill
      ctx.fillStyle = PANEL;
      roundRect(ctx, lx + 12, top + laneH + 4, laneW - 24, 22, 6);
      ctx.fill();
      ctx.strokeStyle = LANE_COLORS[lane];
      ctx.stroke();
      ctx.fillStyle = IVORY;
      ctx.textAlign = "center";
      ctx.font = "700 12px ui-sans-serif, system-ui, sans-serif";
      ctx.fillText(LANE_LABELS[lane], lx + laneW / 2, top + laneH + 15);
    }

    // Horizontal beat measure lines every 4 rows
    ctx.strokeStyle = "rgba(158,181,217,0.18)";
    for (let r = 0; r < rows; r += 4) {
      const ry = top + r * rowH;
      ctx.beginPath();
      ctx.moveTo(left, ry);
      ctx.lineTo(left + laneW * 4, ry);
      ctx.stroke();
    }

    // Falling notes parsed from current board grid
    for (let r = 0; r < lastRhythmData.gridRows.length; r++) {
      const row = lastRhythmData.gridRows[r];
      for (let lane = 0; lane < 4; lane++) {
        if (!row[lane]?.active) continue;
        const cx = left + lane * laneW + laneW / 2;
        const cy = top + (r + 0.5) * rowH;
        const color = LANE_COLORS[lane];
        ctx.fillStyle = color;
        roundRect(ctx, cx - 24, cy - Math.max(4, rowH * 0.36), 48, Math.max(8, rowH * 0.72), 4);
        ctx.fill();
        ctx.fillStyle = IVORY;
        ctx.fillRect(cx - 16, cy - 1.5, 32, 3);
      }
    }
  }

  function drawMetronome(ctx) {
    ctx.fillStyle = INK;
    ctx.fillRect(0, 0, 480, 288);

    // Left panel: Pendulum & Audio Clock pulse
    ctx.fillStyle = PANEL;
    roundRect(ctx, 18, 18, 212, 252, 12);
    ctx.fill();
    ctx.strokeStyle = active ? MINT : BORDER;
    ctx.lineWidth = 1.5;
    ctx.stroke();

    ctx.fillStyle = MUTED;
    ctx.font = "600 11px ui-sans-serif, system-ui, sans-serif";
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    ctx.fillText(active ? "LIVE CLICK ACTIVE" : "TAP DIAL TO PLAY CLICK", 124, 40);

    const pulseRadius = active && lastBeat.accented ? 46 : 40;
    ctx.fillStyle = active ? (lastBeat.accented ? MINT : SKY) : "#1a2f5c";
    ctx.beginPath();
    ctx.arc(124, 122, pulseRadius, 0, Math.PI * 2);
    ctx.fill();

    ctx.fillStyle = active ? INK : IVORY;
    ctx.font = "700 28px ui-monospace, monospace";
    ctx.fillText(String(Math.round(metroState.bpm * 10) / 10), 124, 116);
    ctx.font = "600 11px ui-sans-serif, system-ui, sans-serif";
    ctx.fillText("BPM", 124, 138);

    // Beat dots across the bar
    const beats = metroState.beats;
    const spacing = Math.min(28, 176 / Math.max(1, beats));
    const startX = 124 - ((beats - 1) * spacing) / 2;
    const accentSet = new Set(metroState.accents);
    for (let b = 1; b <= beats; b++) {
      const bx = startX + (b - 1) * spacing;
      const isNow = active && lastBeat.beatInBar === b;
      const isAccent = accentSet.has(b);
      ctx.fillStyle = isNow ? GOLD : isAccent ? LILAC : "#2c4676";
      ctx.beginPath();
      ctx.arc(bx, 198, isAccent ? 7 : 5, 0, Math.PI * 2);
      ctx.fill();
    }

    ctx.fillStyle = IVORY;
    ctx.font = "600 12px ui-monospace, monospace";
    ctx.fillText(`${metroState.beats}/${metroState.unit} · ${Math.round(metroState.beatMs)} ms`, 124, 240);

    // Right panel: Interactive Tap Tempo Pad
    ctx.fillStyle = "#162952";
    roundRect(ctx, 246, 18, 216, 252, 12);
    ctx.fill();
    ctx.strokeStyle = SKY;
    ctx.lineWidth = 1.5;
    ctx.stroke();

    ctx.fillStyle = SKY;
    ctx.font = "700 18px ui-sans-serif, system-ui, sans-serif";
    ctx.fillText("TAP TEMPO", 354, 112);
    ctx.fillStyle = MUTED;
    ctx.font = "500 12px ui-sans-serif, system-ui, sans-serif";
    ctx.fillText("Click or tap here in rhythm", 354, 138);
    ctx.fillText(`Runs sampled: ${metroState.tapCount}`, 354, 172);
    if (metroState.avgMs !== null) {
      ctx.fillStyle = GOLD;
      ctx.fillText(`Avg gap: ${metroState.avgMs} ms`, 354, 196);
    }
  }

  function paintOnly() {
    if (!canvas) return null;
    const ctx = prepareCanvas(canvas, 480, id === "rhythm-lanes" ? highway().height : 288);
    if (!ctx) return null;
    if (id === "rhythm-lanes") drawRhythmLanes(ctx);
    else if (id === "metronome-tap-tempo") drawMetronome(ctx);
    return canvas;
  }

  return {
    supported: id === "rhythm-lanes" || id === "metronome-tap-tempo",
    render(text, records, { illustrated = true, paused = false } = {}) {
      if (id === "rhythm-lanes") {
        lastRhythmData = parseRhythmState(records, text);
      } else if (id === "metronome-tap-tempo") {
        metroState = parseMetronomeState(records, text);
      } else {
        return null;
      }
      if (paused && active) stopLoop();
      if (!illustrated) return null;
      return paintOnly();
    },
    syncPaused(paused) {
      if (paused && active) stopLoop();
    },
    dispose() {
      stopLoop();
      if (audioCtx && typeof audioCtx.close === "function") {
        audioCtx.close().catch(() => {});
        audioCtx = null;
      }
    },
  };
}
