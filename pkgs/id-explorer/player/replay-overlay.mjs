// Universal Simultaneous Multi-Replay Overlay ("Super Meat Boy" style) engine,
// playback controller, and HiDPI Canvas 2D renderer.
// Accepts multiple `id.run/v1` attempts (single player across retries OR multiple
// online players on the same level/seed) and renders every ghost simultaneously
// with configurable speed, play/pause, step, scrub, loop, filter, and failure markers.
// Zero inline <style> tags; all CSS lives in replay.css.

export const OVERLAY_SPEEDS = Object.freeze([0.25, 0.5, 1, 2, 4, 8, 16]);
export const OVERLAY_FILTERS = Object.freeze([
  { id: "all", label: "All attempts" },
  { id: "last25", label: "Last 25" },
  { id: "players", label: "Online players" },
  { id: "best_vs_fails", label: "Best vs failures" },
  { id: "failures", label: "Failures only" },
  { id: "winners", label: "Winners only" },
]);

const GHOST_COLORS = Object.freeze([
  "#78f0bd", "#72b7ff", "#ffcf63", "#ff8b94", "#c792ea",
  "#66d9ef", "#ffa066", "#a8e063", "#f78fb3", "#82ccdd",
]);

function colorFor(index, outcome) {
  if (outcome === "cleared") return "#78f0bd";
  return GHOST_COLORS[index % GHOST_COLORS.length];
}

/**
 * Normalize an attempt trace (either explicit `{frames:[{tick,x,y,state}]}` or
 * an `id.run/v1` record with `{events:[...]}`) into a compact overlay trace.
 */
export function normalizeAttempt(raw, index = 0) {
  if (!raw || typeof raw !== "object") return null;
  const attemptId = String(raw.attemptId ?? raw.runId ?? raw.id ?? `attempt-${index + 1}`);
  const playerId = String(raw.playerId ?? raw.actor ?? raw.actorId ?? "local");
  const label = String(raw.label ?? raw.playerName ?? raw.actorName ?? `#${index + 1}`);
  const seed = Number.isFinite(Number(raw.seed)) ? Number(raw.seed) : 0;

  let frames = [];
  if (Array.isArray(raw.frames) && raw.frames.length) {
    frames = raw.frames
      .filter((f) => f && Number.isFinite(Number(f.tick)) && Number.isFinite(Number(f.x)) && Number.isFinite(Number(f.y)))
      .map((f) => ({
        tick: Math.max(0, Number(f.tick)),
        x: Number(f.x),
        y: Number(f.y),
        state: String(f.state ?? "active"),
      }))
      .sort((a, b) => a.tick - b.tick);
  } else if (Array.isArray(raw.events) && raw.events.length) {
    let x = 0;
    let y = 0;
    frames = raw.events.map((ev, i) => {
      const tick = Number.isFinite(Number(ev?.tick)) ? Math.max(0, Number(ev.tick)) : i;
      if (Number.isFinite(Number(ev?.x)) && Number.isFinite(Number(ev?.y))) {
        x = Number(ev.x);
        y = Number(ev.y);
      } else {
        const input = String(ev?.input ?? ev?.cmd ?? "").toLowerCase();
        if (input === "l" || input === "a" || input === "left") x -= 1;
        else if (input === "r" || input === "d" || input === "right") x += 1;
        else if (input === "u" || input === "w" || input === "up") y -= 1;
        else if (input === "s" || input === "down") y += 1;
        else { x += 1; }
      }
      return { tick, x, y, state: String(ev?.state ?? "active") };
    });
  }

  if (!frames.length) return null;

  const last = frames[frames.length - 1];
  const rawOutcome = raw.outcome;
  let outcome = "failed";
  let endTick = Number.isFinite(Number(raw.endTick)) ? Math.max(last.tick, Number(raw.endTick)) : last.tick;
  let deathX = last.x;
  let deathY = last.y;
  let cause = String(raw.cause ?? raw.deathCause ?? "hazard");

  if (rawOutcome === "cleared" || rawOutcome === "won" || rawOutcome?.kind === "cleared" || raw.cleared === true || raw.status === "cleared") {
    outcome = "cleared";
    cause = "";
  } else if (rawOutcome && typeof rawOutcome === "object") {
    if (Number.isFinite(Number(rawOutcome.tick))) endTick = Math.max(0, Number(rawOutcome.tick));
    if (Number.isFinite(Number(rawOutcome.x))) deathX = Number(rawOutcome.x);
    if (Number.isFinite(Number(rawOutcome.y))) deathY = Number(rawOutcome.y);
    if (rawOutcome.cause) cause = String(rawOutcome.cause);
  }

  return {
    attemptId,
    playerId,
    label,
    seed,
    frames,
    outcome,
    endTick,
    deathX,
    deathY,
    cause,
    color: typeof raw.color === "string" && raw.color ? raw.color : colorFor(index, outcome),
  };
}

export function createOverlayTimeline(rawAttempts = [], { maxAttempts = 200 } = {}) {
  const attempts = [];
  for (let i = 0; i < (rawAttempts?.length ?? 0) && attempts.length < maxAttempts; i++) {
    const n = normalizeAttempt(rawAttempts[i], i);
    if (n) attempts.push(n);
  }
  const durationTicks = attempts.reduce((m, a) => Math.max(m, a.endTick), 0);
  return { attempts, durationTicks, bounds: computeBounds(attempts) };
}

export function computeBounds(attempts) {
  let minX = Infinity, maxX = -Infinity, minY = Infinity, maxY = -Infinity;
  for (const a of attempts) {
    for (const f of a.frames) {
      if (f.x < minX) minX = f.x;
      if (f.x > maxX) maxX = f.x;
      if (f.y < minY) minY = f.y;
      if (f.y > maxY) maxY = f.y;
    }
    if (a.outcome === "failed") {
      if (a.deathX < minX) minX = a.deathX;
      if (a.deathX > maxX) maxX = a.deathX;
      if (a.deathY < minY) minY = a.deathY;
      if (a.deathY > maxY) maxY = a.deathY;
    }
  }
  if (!Number.isFinite(minX)) return { minX: 0, maxX: 100, minY: 0, maxY: 60 };
  if (maxX === minX) { minX -= 5; maxX += 5; }
  if (maxY === minY) { minY -= 5; maxY += 5; }
  return { minX, maxX, minY, maxY };
}

export function filterOverlayAttempts(timeline, filter = "all") {
  const all = timeline?.attempts ?? [];
  let filtered;
  switch (filter) {
    case "last25":
      filtered = all.slice(-25);
      break;
    case "players": {
      const latestByPlayer = new Map();
      for (const a of all) latestByPlayer.set(a.playerId, a);
      filtered = [...latestByPlayer.values()];
      break;
    }
    case "best_vs_fails": {
      const winners = all.filter((a) => a.outcome === "cleared").sort((a, b) => a.endTick - b.endTick);
      const best = winners[0] ? [winners[0]] : [];
      const fails = all.filter((a) => a.outcome === "failed");
      filtered = [...fails, ...best];
      break;
    }
    case "failures":
      filtered = all.filter((a) => a.outcome === "failed");
      break;
    case "winners":
      filtered = all.filter((a) => a.outcome === "cleared");
      break;
    default:
      filtered = all.slice();
  }
  const durationTicks = filtered.reduce((m, a) => Math.max(m, a.endTick), 0);
  return { attempts: filtered, durationTicks, bounds: computeBounds(filtered) };
}

/**
 * Sample every attempt simultaneously at `tick` (interpolating between adjacent keyframes).
 */
export function sampleOverlayAt(timeline, tick) {
  const t = Math.max(0, Number(tick) || 0);
  const ghosts = [];
  for (const a of timeline?.attempts ?? []) {
    const frames = a.frames;
    if (!frames.length) continue;
    const first = frames[0];
    if (t < first.tick) {
      ghosts.push({
        attemptId: a.attemptId, playerId: a.playerId, label: a.label,
        x: first.x, y: first.y, status: "waiting", state: first.state,
        outcome: a.outcome, cause: a.cause, color: a.color, trail: [],
      });
      continue;
    }
    const last = frames[frames.length - 1];
    if (t >= a.endTick) {
      ghosts.push({
        attemptId: a.attemptId, playerId: a.playerId, label: a.label,
        x: a.outcome === "failed" ? a.deathX : last.x,
        y: a.outcome === "failed" ? a.deathY : last.y,
        status: a.outcome,
        state: a.outcome === "cleared" ? "cleared" : "failed",
        outcome: a.outcome, cause: a.cause, color: a.color,
        trail: frames.map((f) => ({ x: f.x, y: f.y })),
      });
      continue;
    }
    let lo = 0;
    let hi = frames.length - 1;
    while (lo + 1 < hi) {
      const mid = (lo + hi) >> 1;
      if (frames[mid].tick <= t) lo = mid;
      else hi = mid;
    }
    const f0 = frames[lo];
    const f1 = frames[hi] ?? f0;
    const span = f1.tick - f0.tick;
    const alpha = span > 0 ? Math.max(0, Math.min(1, (t - f0.tick) / span)) : 0;
    const x = f0.x + (f1.x - f0.x) * alpha;
    const y = f0.y + (f1.y - f0.y) * alpha;
    const trail = frames.slice(0, lo + 1).map((f) => ({ x: f.x, y: f.y }));
    trail.push({ x, y });
    ghosts.push({
      attemptId: a.attemptId, playerId: a.playerId, label: a.label,
      x, y, status: "active", state: f0.state,
      outcome: a.outcome, cause: a.cause, color: a.color, trail,
    });
  }
  return ghosts;
}

/**
 * Return all failure markers occurring at or before `upToTick`.
 */
export function getFailureMarkers(timeline, upToTick = Infinity) {
  const t = Number.isFinite(Number(upToTick)) ? Number(upToTick) : Infinity;
  const markers = [];
  for (const a of timeline?.attempts ?? []) {
    if (a.outcome === "failed" && a.endTick <= t) {
      markers.push({
        attemptId: a.attemptId,
        playerId: a.playerId,
        label: a.label,
        x: a.deathX,
        y: a.deathY,
        tick: a.endTick,
        cause: a.cause,
        color: a.color,
      });
    }
  }
  return markers.sort((a, b) => a.tick - b.tick || a.attemptId.localeCompare(b.attemptId));
}

export function createOverlayController({ durationTicks = 0, playing = true, speed = 4, loop = true } = {}) {
  return {
    tick: 0,
    durationTicks: Math.max(0, Number(durationTicks) || 0),
    playing: Boolean(playing),
    speed: OVERLAY_SPEEDS.includes(Number(speed)) ? Number(speed) : 4,
    loop: Boolean(loop),
  };
}

export function advanceOverlayController(ctrl, dtSeconds) {
  if (!ctrl.playing || ctrl.durationTicks <= 0) return ctrl;
  const dt = Math.max(0, Math.min(0.25, Number(dtSeconds) || 0));
  const nextTick = ctrl.tick + dt * 20 * ctrl.speed;
  if (nextTick >= ctrl.durationTicks) {
    if (ctrl.loop) return { ...ctrl, tick: nextTick % Math.max(1, ctrl.durationTicks) };
    return { ...ctrl, tick: ctrl.durationTicks, playing: false };
  }
  return { ...ctrl, tick: nextTick };
}

export function stepOverlayController(ctrl, deltaTicks) {
  if (ctrl.durationTicks <= 0) return { ...ctrl, tick: 0 };
  const tick = Math.max(0, Math.min(ctrl.durationTicks, ctrl.tick + (Number(deltaTicks) || 0)));
  return { ...ctrl, tick, playing: false };
}

/**
 * Render simultaneous overlaid ghosts, trails, and failure markers onto a Canvas 2D context.
 */
export function renderOverlayFrame(ctx, width, height, timeline, tick, { showTrails = true, showMarkers = true, showLabels = true, title = "" } = {}) {
  if (!ctx || width <= 0 || height <= 0) return;
  const pad = 28;
  const b = timeline.bounds ?? { minX: 0, maxX: 100, minY: 0, maxY: 60 };
  const spanX = Math.max(1, b.maxX - b.minX);
  const spanY = Math.max(1, b.maxY - b.minY);
  const sx = (x) => pad + ((x - b.minX) / spanX) * (width - pad * 2);
  const sy = (y) => pad + ((y - b.minY) / spanY) * (height - pad * 2);

  ctx.clearRect(0, 0, width, height);
  ctx.fillStyle = "#0a101d";
  ctx.fillRect(0, 0, width, height);

  // Subtle coordinate grid
  ctx.strokeStyle = "rgba(120, 155, 200, 0.14)";
  ctx.lineWidth = 1;
  for (let i = 0; i <= 8; i++) {
    const gx = pad + (i / 8) * (width - pad * 2);
    ctx.beginPath(); ctx.moveTo(gx, pad); ctx.lineTo(gx, height - pad); ctx.stroke();
  }
  for (let j = 0; j <= 5; j++) {
    const gy = pad + (j / 5) * (height - pad * 2);
    ctx.beginPath(); ctx.moveTo(pad, gy); ctx.lineTo(width - pad, gy); ctx.stroke();
  }

  const ghosts = sampleOverlayAt(timeline, tick);
  if (showTrails) {
    for (const g of ghosts) {
      if (g.trail.length < 2) continue;
      ctx.save();
      ctx.strokeStyle = g.color;
      ctx.globalAlpha = g.outcome === "cleared" ? 0.85 : g.status === "failed" ? 0.22 : 0.42;
      ctx.lineWidth = g.outcome === "cleared" ? 3 : 1.5;
      ctx.beginPath();
      ctx.moveTo(sx(g.trail[0].x), sy(g.trail[0].y));
      for (let i = 1; i < g.trail.length; i++) {
        ctx.lineTo(sx(g.trail[i].x), sy(g.trail[i].y));
      }
      ctx.stroke();
      ctx.restore();
    }
  }

  if (showMarkers) {
    const markers = getFailureMarkers(timeline, tick);
    for (const m of markers) {
      const mx = sx(m.x), my = sy(m.y);
      ctx.save();
      ctx.strokeStyle = "#ff6b6b";
      ctx.lineWidth = 2;
      ctx.beginPath();
      ctx.moveTo(mx - 5, my - 5); ctx.lineTo(mx + 5, my + 5);
      ctx.moveTo(mx + 5, my - 5); ctx.lineTo(mx - 5, my + 5);
      ctx.stroke();
      ctx.restore();
    }
  }

  for (const g of ghosts) {
    const gx = sx(g.x), gy = sy(g.y);
    ctx.save();
    if (g.status === "failed") ctx.globalAlpha = 0.28;
    else if (g.status === "cleared") ctx.globalAlpha = 1;
    else ctx.globalAlpha = 0.82;

    ctx.fillStyle = g.color;
    ctx.beginPath();
    ctx.arc(gx, gy, g.outcome === "cleared" ? 6.5 : 4.5, 0, Math.PI * 2);
    ctx.fill();

    if (g.outcome === "cleared") {
      ctx.strokeStyle = "#ffffff";
      ctx.lineWidth = 2;
      ctx.stroke();
    }
    if (showLabels && (g.outcome === "cleared" || ghosts.length <= 16)) {
      ctx.font = "11px ui-monospace, monospace";
      ctx.fillStyle = g.outcome === "cleared" ? "#d7fff0" : "#cad8ef";
      ctx.fillText(g.label, gx + 8, gy + 4);
    }
    ctx.restore();
  }

  if (title) {
    ctx.fillStyle = "rgba(230, 240, 255, 0.85)";
    ctx.font = "bold 12px ui-monospace, monospace";
    ctx.fillText(title, pad, 16);
  }
}

/**
 * Mount an interactive Simultaneous Multi-Replay Overlay panel into `container`.
 * Uses exclusively external CSS classes in `replay.css`.
 */
export function mountReplayOverlay(container, rawAttempts = [], { title = "Simultaneous attempts", initialSpeed = 4, initialFilter = "all" } = {}) {
  const doc = container.ownerDocument ?? globalThis.document;
  const root = doc.createElement("section");
  root.className = "overlay-player";
  root.setAttribute("aria-label", "Simultaneous multi-replay overlay");

  const fullTimeline = createOverlayTimeline(rawAttempts);
  let activeFilter = initialFilter;
  let timeline = filterOverlayAttempts(fullTimeline, activeFilter);
  let ctrl = createOverlayController({ durationTicks: timeline.durationTicks, playing: false, speed: initialSpeed, loop: true });
  let showTrails = true;
  let showMarkers = true;
  let rafId = null;
  let lastTs = null;

  const canvas = doc.createElement("canvas");
  canvas.className = "overlay-canvas";
  canvas.width = 720;
  canvas.height = 360;
  canvas.setAttribute("aria-label", "Overlaid player replay trajectories");

  const controls = doc.createElement("div");
  controls.className = "replay-row overlay-controls";

  const playBtn = doc.createElement("button");
  playBtn.type = "button";
  const stepBackBtn = doc.createElement("button");
  stepBackBtn.type = "button";
  stepBackBtn.textContent = "Step -1";
  const stepFwdBtn = doc.createElement("button");
  stepFwdBtn.type = "button";
  stepFwdBtn.textContent = "Step +1";

  const speedSelect = doc.createElement("select");
  speedSelect.setAttribute("aria-label", "Replay speed");
  for (const sp of OVERLAY_SPEEDS) {
    const opt = doc.createElement("option");
    opt.value = String(sp);
    opt.textContent = `${sp}x`;
    if (sp === ctrl.speed) opt.selected = true;
    speedSelect.append(opt);
  }

  const filterSelect = doc.createElement("select");
  filterSelect.setAttribute("aria-label", "Attempt filter");
  for (const f of OVERLAY_FILTERS) {
    const opt = doc.createElement("option");
    opt.value = f.id;
    opt.textContent = f.label;
    if (f.id === activeFilter) opt.selected = true;
    filterSelect.append(opt);
  }

  const loopLabel = doc.createElement("label");
  const loopCheck = doc.createElement("input");
  loopCheck.type = "checkbox";
  loopCheck.checked = ctrl.loop;
  loopLabel.append(loopCheck, doc.createTextNode(" Loop"));

  const trailLabel = doc.createElement("label");
  const trailCheck = doc.createElement("input");
  trailCheck.type = "checkbox";
  trailCheck.checked = true;
  trailLabel.append(trailCheck, doc.createTextNode(" Trails"));

  const markerLabel = doc.createElement("label");
  const markerCheck = doc.createElement("input");
  markerCheck.type = "checkbox";
  markerCheck.checked = true;
  markerLabel.append(markerCheck, doc.createTextNode(" Death marks"));

  const scrubber = doc.createElement("input");
  scrubber.type = "range";
  scrubber.className = "replay-scrubber";
  scrubber.min = "0";
  scrubber.max = String(Math.max(1, timeline.durationTicks));
  scrubber.step = "0.5";
  scrubber.value = "0";
  scrubber.setAttribute("aria-label", "Overlay timeline scrubber");

  const status = doc.createElement("p");
  status.className = "replay-status overlay-status";
  status.setAttribute("role", "status");

  const ctx = canvas.getContext?.("2d");

  function syncUi() {
    playBtn.textContent = ctrl.playing ? "Pause" : "Play";
    scrubber.max = String(Math.max(1, timeline.durationTicks));
    scrubber.value = String(ctrl.tick);
    const active = sampleOverlayAt(timeline, ctrl.tick);
    const fails = getFailureMarkers(timeline, ctrl.tick);
    const clears = active.filter((g) => g.status === "cleared").length;
    status.textContent = `Tick ${ctrl.tick.toFixed(1)} / ${timeline.durationTicks} · ${timeline.attempts.length} runs · ${fails.length} fails shown · ${clears} cleared · ${ctrl.speed}x`;
    if (ctx) {
      renderOverlayFrame(ctx, canvas.width, canvas.height, timeline, ctrl.tick, {
        showTrails, showMarkers, title,
      });
    }
  }

  function frame(ts) {
    if (!ctrl.playing) { rafId = null; lastTs = null; return; }
    if (lastTs == null) lastTs = ts;
    const dt = (ts - lastTs) / 1000;
    lastTs = ts;
    ctrl = advanceOverlayController(ctrl, dt);
    syncUi();
    if (ctrl.playing && typeof requestAnimationFrame === "function") {
      rafId = requestAnimationFrame(frame);
    } else {
      rafId = null;
      lastTs = null;
    }
  }

  function startLoop() {
    if (rafId == null && ctrl.playing && typeof requestAnimationFrame === "function") {
      lastTs = null;
      rafId = requestAnimationFrame(frame);
    }
  }

  playBtn.onclick = () => {
    if (!ctrl.playing && ctrl.tick >= ctrl.durationTicks && ctrl.durationTicks > 0) {
      ctrl = { ...ctrl, tick: 0 };
    }
    ctrl = { ...ctrl, playing: !ctrl.playing };
    syncUi();
    startLoop();
  };
  stepBackBtn.onclick = () => { ctrl = stepOverlayController(ctrl, -1); syncUi(); };
  stepFwdBtn.onclick = () => { ctrl = stepOverlayController(ctrl, 1); syncUi(); };
  speedSelect.onchange = () => { ctrl = { ...ctrl, speed: Number(speedSelect.value) || 4 }; syncUi(); };
  filterSelect.onchange = () => {
    activeFilter = filterSelect.value;
    timeline = filterOverlayAttempts(fullTimeline, activeFilter);
    ctrl = { ...ctrl, durationTicks: timeline.durationTicks, tick: Math.min(ctrl.tick, timeline.durationTicks) };
    syncUi();
  };
  loopCheck.onchange = () => { ctrl = { ...ctrl, loop: loopCheck.checked }; };
  trailCheck.onchange = () => { showTrails = trailCheck.checked; syncUi(); };
  markerCheck.onchange = () => { showMarkers = markerCheck.checked; syncUi(); };
  scrubber.oninput = () => { ctrl = { ...ctrl, tick: Number(scrubber.value) || 0, playing: false }; syncUi(); };

  controls.append(playBtn, stepBackBtn, stepFwdBtn, speedSelect, filterSelect, loopLabel, trailLabel, markerLabel);
  root.append(canvas, scrubber, controls, status);
  container.append(root);
  syncUi();

  return {
    root,
    destroy() {
      ctrl = { ...ctrl, playing: false };
      if (rafId != null && typeof cancelAnimationFrame === "function") cancelAnimationFrame(rafId);
      rafId = null;
      root.remove();
    },
    setAttempts(nextRaw) {
      const next = createOverlayTimeline(nextRaw);
      fullTimeline.attempts = next.attempts;
      fullTimeline.durationTicks = next.durationTicks;
      fullTimeline.bounds = next.bounds;
      timeline = filterOverlayAttempts(fullTimeline, activeFilter);
      ctrl = { ...ctrl, durationTicks: timeline.durationTicks, tick: 0 };
      syncUi();
    },
  };
}
