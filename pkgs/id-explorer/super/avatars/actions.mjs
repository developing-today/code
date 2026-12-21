export const ACTION_CATALOG = Object.freeze({
  wave: Object.freeze({
    id: "wave",
    label: "Wave",
    glyph: "👋",
    color: "#7bf6d1",
    durationMs: 2600,
    loop: false,
    bpm: 120,
    interruptOnMove: false,
    interruptOnJump: false,
    posture: "stand",
    staticPose: "wave",
    staticArmAngle: 2.35,
  }),
  dance: Object.freeze({
    id: "dance",
    label: "Dance",
    glyph: "♪",
    color: "#ffcf63",
    durationMs: 12000,
    loop: true,
    bpm: 120,
    interruptOnMove: true,
    interruptOnJump: true,
    posture: "dance",
    staticPose: "dance",
    staticArmAngle: 1.55,
  }),
  dance_rave: Object.freeze({
    id: "dance_rave",
    label: "Rave Dance",
    glyph: "⚡",
    color: "#ff72c6",
    durationMs: 15000,
    loop: true,
    bpm: 138,
    interruptOnMove: true,
    interruptOnJump: true,
    posture: "dance",
    staticPose: "dance_rave",
    staticArmAngle: 2.15,
  }),
  sit: Object.freeze({
    id: "sit",
    label: "Sit",
    glyph: "🪑",
    color: "#91cfff",
    durationMs: null,
    loop: true,
    bpm: 60,
    interruptOnMove: true,
    interruptOnJump: true,
    posture: "sit",
    staticPose: "sit",
    staticArmAngle: 0.25,
  }),
  cheer: Object.freeze({
    id: "cheer",
    label: "Cheer",
    glyph: "🙌",
    color: "#ffd58a",
    durationMs: 3000,
    loop: false,
    bpm: 128,
    interruptOnMove: false,
    interruptOnJump: false,
    posture: "dance",
    staticPose: "cheer",
    staticArmAngle: 2.55,
  }),
  sleep: Object.freeze({
    id: "sleep",
    label: "Sleep",
    glyph: "💤",
    color: "#b8b8ff",
    durationMs: null,
    loop: true,
    bpm: 60,
    interruptOnMove: true,
    interruptOnJump: true,
    posture: "sit",
    staticPose: "sleep",
    staticArmAngle: 0.1,
  }),
  shrug: Object.freeze({
    id: "shrug",
    label: "Shrug",
    glyph: "🤷",
    color: "#c9bade",
    durationMs: 2200,
    loop: false,
    bpm: 100,
    interruptOnMove: false,
    interruptOnJump: false,
    posture: "stand",
    staticPose: "shrug",
    staticArmAngle: 1.7,
  }),
  tip_hat: Object.freeze({
    id: "tip_hat",
    label: "Tip Hat",
    glyph: "🎩",
    color: "#ffcc58",
    durationMs: 2200,
    loop: false,
    bpm: 100,
    interruptOnMove: true,
    interruptOnJump: false,
    posture: "stand",
    staticPose: "tip_hat",
    staticArmAngle: 2.25,
  }),
});

const HARD_LOCKED_POSTURES = new Set(["fall", "tube_smoosh", "tube_flat", "tube_rise"]);

function finite(v, fallback = 0) {
  return typeof v === "number" && Number.isFinite(v) ? v : fallback;
}

function clampBpm(bpm, fallback = 120) {
  const n = finite(bpm, fallback);
  return Math.max(40, Math.min(220, n));
}

function resolveReducedMotion(opts = {}) {
  if (typeof opts.prefersReducedMotion === "boolean") return opts.prefersReducedMotion;
  if (typeof opts.reducedMotion === "boolean") return opts.reducedMotion;
  try {
    return typeof globalThis.matchMedia === "function" &&
      Boolean(globalThis.matchMedia("(prefers-reduced-motion: reduce)")?.matches);
  } catch {
    return false;
  }
}

export function isValidAction(actionId) {
  return typeof actionId === "string" && Object.hasOwn(ACTION_CATALOG, actionId);
}

export function computeActionFrame(actionInput, nowMs = 0, opts = {}) {
  const actionId = typeof actionInput === "string" ? actionInput : actionInput?.actionId ?? actionInput?.action;
  if (!isValidAction(actionId)) return null;

  const entry = ACTION_CATALOG[actionId];
  const safeNow = Math.max(0, finite(nowMs, 0));
  const startedAtMs = finite(actionInput?.startedAtMs, safeNow);
  const bpm = clampBpm(opts.bpm ?? actionInput?.bpm, entry.bpm);
  const beatDurationMs = 60000 / bpm;

  // Shared room-clock beat calculation (ZERO per-avatar ID/seed offset so dancers move in lockstep)
  const beatIndex = Math.floor(safeNow / beatDurationMs);
  const beatPhase = (((safeNow % beatDurationMs) + beatDurationMs) % beatDurationMs) / beatDurationMs;
  const elapsedMs = Math.max(0, safeNow - startedAtMs);
  const progress = entry.durationMs ? Math.min(1, elapsedMs / entry.durationMs) : 1;

  const reducedMotion = resolveReducedMotion(opts);
  const badge = Object.freeze({
    label: entry.label,
    glyph: entry.glyph,
    color: entry.color,
    staticPose: entry.staticPose,
  });

  if (reducedMotion) {
    return {
      actionId,
      bpm,
      beatIndex,
      beatPhase: 0,
      waveSin: 0,
      progress,
      bobPx: 0,
      tiltRad: 0,
      armAngle: entry.staticArmAngle,
      armSwing: 0,
      flashAlpha: 0,
      reducedMotion: true,
      badge,
    };
  }

  const waveSin = Math.sin(beatPhase * Math.PI * 2);
  let bobPx = 0;
  let tiltRad = 0;
  let armAngle = entry.staticArmAngle;
  let armSwing = 0;
  let flashAlpha = 0;

  switch (actionId) {
    case "wave":
      armAngle = 2.15 + Math.sin(progress * Math.PI * 6) * 0.42;
      armSwing = Math.sin(progress * Math.PI * 6);
      break;
    case "dance":
      bobPx = Math.abs(waveSin) * 3.8;
      tiltRad = waveSin * 0.13;
      armAngle = 1.45 + waveSin * 0.45;
      armSwing = waveSin;
      break;
    case "dance_rave":
      bobPx = Math.abs(waveSin) * 5.2;
      tiltRad = waveSin * 0.19;
      armAngle = 2.0 + Math.cos(beatPhase * Math.PI * 2) * 0.55;
      armSwing = waveSin * 1.25;
      flashAlpha = 0.25 + Math.abs(waveSin) * 0.55;
      break;
    case "cheer":
      bobPx = Math.abs(Math.sin(beatPhase * Math.PI * 4)) * 4.5;
      armAngle = 2.45 + waveSin * 0.25;
      armSwing = waveSin * 0.5;
      break;
    case "sit":
      bobPx = 0;
      tiltRad = 0;
      armAngle = 0.22;
      break;
    case "sleep":
      bobPx = Math.sin(beatPhase * Math.PI * 2) * 0.5;
      tiltRad = 0.08;
      armAngle = 0.12;
      break;
    case "shrug":
      bobPx = Math.sin(progress * Math.PI) * 1.5;
      armAngle = 1.65 + Math.sin(progress * Math.PI) * 0.25;
      break;
    case "tip_hat":
      tiltRad = Math.sin(progress * Math.PI) * 0.22;
      armAngle = 2.1 + Math.sin(progress * Math.PI) * 0.35;
      break;
  }

  return {
    actionId,
    bpm,
    beatIndex,
    beatPhase,
    waveSin,
    progress,
    bobPx,
    tiltRad,
    armAngle,
    armSwing,
    flashAlpha,
    reducedMotion: false,
    badge,
  };
}

function isStunned(state, nowMs) {
  return typeof state?.stunUntilMs === "number" && Number.isFinite(state.stunUntilMs) && nowMs < state.stunUntilMs;
}

function isHardLocked(state, nowMs) {
  if (HARD_LOCKED_POSTURES.has(state?.posture)) return true;
  if (isStunned(state, nowMs)) return true;
  return false;
}

export function triggerAction(state, actionId, nowMs = 0, opts = {}) {
  const safeNow = Math.max(0, finite(nowMs, 0));
  const current = state && typeof state === "object" ? state : { posture: "stand", action: null, actionState: null };

  if (!isValidAction(actionId)) {
    return { ok: false, reason: "unknown_action", state: current, interruptedAction: null, badge: null };
  }
  if (isStunned(current, safeNow)) {
    return { ok: false, reason: "stunned", state: current, interruptedAction: null, badge: null };
  }
  if (HARD_LOCKED_POSTURES.has(current.posture)) {
    return { ok: false, reason: "posture_locked", state: current, interruptedAction: null, badge: null };
  }

  const entry = ACTION_CATALOG[actionId];
  const prevAction = current.action ?? current.actionState?.actionId ?? null;

  // Sit toggles back to stand cleanly when invoked again while seated
  if (actionId === "sit" && prevAction === "sit" && opts.toggleSit !== false) {
    const stood = {
      ...current,
      action: null,
      actionState: null,
      posture: "stand",
    };
    return { ok: true, reason: "toggled_off", toggledOff: true, state: stood, interruptedAction: "sit", badge: null };
  }

  const actionState = Object.freeze({
    actionId,
    startedAtMs: safeNow,
    expiresAtMs: entry.durationMs ? safeNow + entry.durationMs : null,
    bpm: clampBpm(opts.bpm, entry.bpm),
  });

  const nextPosture = current.posture === "jump" && !entry.interruptOnJump ? "jump" : entry.posture;
  const nextState = {
    ...current,
    action: actionId,
    actionState,
    posture: nextPosture,
  };
  const frame = computeActionFrame(actionState, safeNow, opts);
  return {
    ok: true,
    reason: "started",
    toggledOff: false,
    state: nextState,
    interruptedAction: prevAction && prevAction !== actionId ? prevAction : null,
    badge: frame?.badge ?? null,
    frame,
  };
}

const RECOVERABLE_TUBE_POSTURES = new Set(["tube_smoosh", "tube_flat", "tube_rise"]);
const RECOVERABLE_NORMAL_POSTURES = new Set(["stand", "walk", "run", "jump", "sit", "dance", "drunk"]);

export function stepAction(state, nowMs = 0, signals = {}) {
  const safeNow = Math.max(0, finite(nowMs, 0));
  const current = state && typeof state === "object" ? state : { posture: "stand", action: null, actionState: null };
  const activeId = current.actionState?.actionId ?? current.action ?? null;

  const stunned = (typeof signals.stunUntilMs === "number" && safeNow < signals.stunUntilMs) || isStunned(current, safeNow);
  const explicitPosture = typeof signals.posture === "string" ? signals.posture : null;
  const effectiveFall = explicitPosture === "fall" || stunned;
  const effectiveTube = RECOVERABLE_TUBE_POSTURES.has(explicitPosture)
    ? explicitPosture
    : (!explicitPosture && RECOVERABLE_TUBE_POSTURES.has(current.posture) ? current.posture : null);
  const hardOverride = Boolean(effectiveTube || effectiveFall);

  if (!activeId || !isValidAction(activeId)) {
    let nextPosture;
    if (effectiveTube) {
      nextPosture = effectiveTube;
    } else if (effectiveFall) {
      nextPosture = "fall";
    } else if (signals.jumping) {
      nextPosture = "jump";
    } else if (signals.moving) {
      nextPosture = signals.run ? "run" : "walk";
    } else if (explicitPosture && RECOVERABLE_NORMAL_POSTURES.has(explicitPosture)) {
      nextPosture = explicitPosture;
    } else if (current.posture === "fall") {
      // Stun expired (!stunned) and no longer forced to fall: recover cleanly!
      nextPosture = "stand";
    } else {
      nextPosture = current.posture || "stand";
    }
    return {
      state: { ...current, posture: nextPosture, action: null, actionState: null },
      interrupted: false,
      expired: false,
      reason: null,
      frame: null,
    };
  }

  const entry = ACTION_CATALOG[activeId];
  const actionState = current.actionState || {
    actionId: activeId,
    startedAtMs: safeNow,
    expiresAtMs: entry.durationMs ? safeNow + entry.durationMs : null,
    bpm: entry.bpm,
  };

  if (hardOverride) {
    const nextPosture = effectiveTube || "fall";
    return {
      state: { ...current, action: null, actionState: null, posture: nextPosture },
      interrupted: true,
      expired: false,
      reason: stunned && !effectiveTube ? "stun" : nextPosture,
      frame: null,
    };
  }

  if (actionState.expiresAtMs !== null && safeNow >= actionState.expiresAtMs) {
    const nextPosture = signals.jumping ? "jump" : signals.moving ? (signals.run ? "run" : "walk") : "stand";
    return {
      state: { ...current, action: null, actionState: null, posture: nextPosture },
      interrupted: false,
      expired: true,
      reason: "expired",
      frame: null,
    };
  }

  if (signals.moving && entry.interruptOnMove) {
    return {
      state: { ...current, action: null, actionState: null, posture: signals.jumping ? "jump" : (signals.run ? "run" : "walk") },
      interrupted: true,
      expired: false,
      reason: "move",
      frame: null,
    };
  }

  if (signals.jumping && entry.interruptOnJump) {
    return {
      state: { ...current, action: null, actionState: null, posture: "jump" },
      interrupted: true,
      expired: false,
      reason: "jump",
      frame: null,
    };
  }

  const frame = computeActionFrame(actionState, safeNow, {
    bpm: signals.bpm ?? actionState.bpm,
    prefersReducedMotion: signals.prefersReducedMotion,
  });

  return {
    state: current,
    interrupted: false,
    expired: false,
    reason: null,
    frame,
  };
}

export function createActionController(opts = {}) {
  const clockFn = typeof opts.clock === "function"
    ? opts.clock
    : typeof opts.clock?.now === "function"
      ? () => opts.clock.now()
      : () => Date.now();

  let state = {
    posture: opts.initialPosture || "stand",
    action: null,
    actionState: null,
    stunUntilMs: 0,
  };

  function trigger(actionId, triggerOpts = {}) {
    const res = triggerAction(state, actionId, clockFn(), {
      prefersReducedMotion: opts.prefersReducedMotion,
      ...triggerOpts,
    });
    state = res.state;
    return res;
  }

  function step(signals = {}) {
    const res = stepAction(state, clockFn(), {
      prefersReducedMotion: opts.prefersReducedMotion,
      ...signals,
    });
    state = res.state;
    return res;
  }

  function getFrame(nowMs = clockFn()) {
    return state.actionState
      ? computeActionFrame(state.actionState, nowMs, { prefersReducedMotion: opts.prefersReducedMotion })
      : null;
  }

  function setHardState({ posture, stunUntilMs } = {}) {
    state = {
      ...state,
      ...(posture !== undefined ? { posture } : {}),
      ...(stunUntilMs !== undefined ? { stunUntilMs } : {}),
    };
    if (posture !== undefined && HARD_LOCKED_POSTURES.has(posture)) {
      if (state.action || state.actionState) {
        return step({ posture });
      }
      return { state: { ...state }, interrupted: false, expired: false, reason: null, frame: null };
    }
    return step({});
  }

  function getState() {
    return { ...state };
  }

  return {
    trigger,
    step,
    getFrame,
    setHardState,
    getState,
  };
}
