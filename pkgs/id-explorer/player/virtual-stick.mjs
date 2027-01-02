export const PAD_STYLE_KEY = "id.player.pad-style.v1";

function resolveStorage(storage) {
  try {
    if (typeof storage === "function") return storage();
    if (storage && typeof storage === "object") return storage;
    return globalThis.localStorage ?? null;
  } catch {
    return null;
  }
}

export function getPadStyle(storage, fallback = "stick") {
  try {
    const store = resolveStorage(storage);
    const saved = store?.getItem?.(PAD_STYLE_KEY);
    return saved === "dpad" || saved === "stick" ? saved : fallback;
  } catch {
    return fallback;
  }
}

export function setPadStyle(style, storage) {
  const next = style === "dpad" ? "dpad" : "stick";
  try {
    const store = resolveStorage(storage);
    store?.setItem?.(PAD_STYLE_KEY, next);
  } catch {}
  return next;
}

function clean(n) {
  return n === 0 ? 0 : n;
}

function zeroState() {
  return { x: 0, y: 0, magnitude: 0, sector: null, keys: [] };
}

export function quantizeStick(dx, dy, radius, opts = {}) {
  const { mode = "4way", deadzone = 0.22, diagonalRatio = 0.383 } = opts || {};
  if (
    !Number.isFinite(dx) ||
    !Number.isFinite(dy) ||
    !Number.isFinite(radius) ||
    radius <= 0
  ) {
    return zeroState();
  }

  const dz = Number.isFinite(deadzone)
    ? Math.min(Math.max(deadzone, 0), 0.95)
    : 0.22;
  const nx = dx / radius;
  const ny = dy / radius;
  const dist = Math.hypot(nx, ny);
  let cx;
  let cy;
  let mag;
  if (!Number.isFinite(nx) || !Number.isFinite(ny) || !Number.isFinite(dist)) {
    if (dx === 0) {
      cx = 0;
      cy = dy < 0 ? -1 : 1;
    } else if (dy === 0) {
      cx = dx < 0 ? -1 : 1;
      cy = 0;
    } else {
      const angle = Math.atan2(dy, dx);
      cx = clean(Math.cos(angle));
      cy = clean(Math.sin(angle));
    }
    mag = 1;
  } else {
    cx = dist > 1 ? nx / dist : nx;
    cy = dist > 1 ? ny / dist : ny;
    mag = Math.min(1, dist);
  }

  if (mode === "2way-x") {
    const ax = Math.abs(cx);
    if (ax <= dz) return zeroState();
    const rescaled = Math.min(1, Math.max(0, (ax - dz) / (1 - dz)));
    if (rescaled === 0) return zeroState();
    const sector = cx < 0 ? "w" : "e";
    return {
      x: clean((cx < 0 ? -1 : 1) * rescaled),
      y: 0,
      magnitude: clean(rescaled),
      sector,
      keys: [sector],
    };
  }

  if (mode === "2way-y") {
    const ay = Math.abs(cy);
    if (ay <= dz) return zeroState();
    const rescaled = Math.min(1, Math.max(0, (ay - dz) / (1 - dz)));
    if (rescaled === 0) return zeroState();
    const sector = cy < 0 ? "n" : "s";
    return {
      x: 0,
      y: clean((cy < 0 ? -1 : 1) * rescaled),
      magnitude: clean(rescaled),
      sector,
      keys: [sector],
    };
  }

  if (mag <= dz) return zeroState();

  const rescaled = Math.min(1, Math.max(0, (mag - dz) / (1 - dz)));
  if (rescaled === 0) return zeroState();
  const ux = cx / mag;
  const uy = cy / mag;
  const ox = clean(ux * rescaled);
  const oy = clean(uy * rescaled);

  if (mode === "analog") {
    return {
      x: ox,
      y: oy,
      magnitude: clean(rescaled),
      sector: null,
      keys: [],
    };
  }

  if (mode === "8way") {
    const diag = Number.isFinite(diagonalRatio)
      ? Math.min(Math.max(diagonalRatio, 0), 0.707)
      : 0.383;
    let vy = Math.abs(uy) > 0 && Math.abs(uy) >= diag ? (uy < 0 ? "n" : "s") : "";
    let hx = Math.abs(ux) > 0 && Math.abs(ux) >= diag ? (ux > 0 ? "e" : "w") : "";
    if (!vy && !hx) {
      if (Math.abs(ux) >= Math.abs(uy)) hx = ux >= 0 ? "e" : "w";
      else vy = uy >= 0 ? "s" : "n";
    }
    const sector = vy + hx;
    const keys = [];
    if (vy) keys.push(vy);
    if (hx) keys.push(hx);
    return {
      x: ox,
      y: oy,
      magnitude: clean(rescaled),
      sector,
      keys,
    };
  }

  const sector =
    Math.abs(ux) >= Math.abs(uy)
      ? ux >= 0
        ? "e"
        : "w"
      : uy >= 0
        ? "s"
        : "n";
  return {
    x: ox,
    y: oy,
    magnitude: clean(rescaled),
    sector,
    keys: [sector],
  };
}

function sameState(a, b) {
  if (
    a.x !== b.x ||
    a.y !== b.y ||
    a.magnitude !== b.magnitude ||
    a.sector !== b.sector ||
    a.keys.length !== b.keys.length
  ) {
    return false;
  }
  for (let i = 0; i < a.keys.length; i += 1) {
    if (a.keys[i] !== b.keys[i]) return false;
  }
  return true;
}

function resolveNumber(val, fallback) {
  let n;
  try {
    n = typeof val === "function" ? val() : val;
  } catch {
    return fallback;
  }
  return Number.isFinite(n) ? n : fallback;
}

function bindListener(bag, target, type, fn, opts) {
  if (!target || typeof target.addEventListener !== "function") return;
  target.addEventListener(type, fn, opts);
  bag.push([target, type, fn, opts]);
}

function clearBag(bag) {
  while (bag.length) {
    const [target, type, fn, opts] = bag.pop();
    if (typeof target?.removeEventListener === "function") {
      try {
        target.removeEventListener(type, fn, opts);
      } catch {}
    }
  }
}

export function createVirtualStick({
  container,
  mode = "4way",
  labels,
  onChange,
  onStep,
  repeatMs = 140,
  initialDelayMs = 240,
  active = () => true,
  ariaHidden = true,
  className = "",
  deadzone = 0.22,
  diagonalRatio = 0.383,
} = {}) {
  const doc =
    container?.ownerDocument ??
    (typeof document !== "undefined" ? document : null);
  const win =
    doc?.defaultView ?? (typeof window !== "undefined" ? window : null);

  if (!doc || typeof doc.createElement !== "function") {
    return {
      element: null,
      reset() {},
      destroy() {},
    };
  }

  const element = doc.createElement("div");
  element.className = ["virtual-stick", `virtual-stick--${mode}`, className]
    .filter(Boolean)
    .join(" ");
  if (element.dataset) element.dataset.mode = mode;
  else element.setAttribute?.("data-mode", mode);

  if (ariaHidden !== false) {
    element.setAttribute?.("aria-hidden", "true");
  }

  if (labels && typeof labels === "object") {
    for (const [dir, text] of Object.entries(labels)) {
      if (!text) continue;
      const mark = doc.createElement("span");
      mark.className = "virtual-stick-mark";
      if (mark.dataset) mark.dataset.mark = dir;
      else mark.setAttribute?.("data-mark", dir);
      mark.setAttribute?.("aria-hidden", "true");
      mark.textContent = String(text);
      element.append?.(mark);
    }
  } else if (typeof labels === "string" && labels) {
    const mark = doc.createElement("span");
    mark.className = "virtual-stick-mark virtual-stick-label";
    mark.setAttribute?.("aria-hidden", "true");
    mark.textContent = labels;
    element.append?.(mark);
  }

  const knob = doc.createElement("span");
  knob.className = "virtual-stick-knob";
  knob.setAttribute?.("aria-hidden", "true");
  element.append?.(knob);

  if (container && typeof container.append === "function") {
    container.append(element);
  } else if (container && typeof container.appendChild === "function") {
    container.appendChild(element);
  }

  const setTimer =
    typeof win?.setTimeout === "function"
      ? win.setTimeout.bind(win)
      : setTimeout;
  const clearTimer =
    typeof win?.clearTimeout === "function"
      ? win.clearTimeout.bind(win)
      : clearTimeout;

  let elementAbort =
    typeof AbortController === "function" ? new AbortController() : null;
  const elementBag = [];
  const globalBag = [];

  let globalAbort = null;
  let pointerId = null;
  let wasConnected = false;
  let destroyed = false;
  let timer = null;
  let stateEpoch = 0;
  let timerEpoch = 0;
  let current = zeroState();
  let lastSector = null;
  let lastEvent = null;

  function stopTimer() {
    timerEpoch += 1;
    if (timer !== null) {
      clearTimer(timer);
      timer = null;
    }
  }

  function detachGlobals() {
    if (globalAbort) {
      globalAbort.abort();
      globalAbort = null;
    }
    clearBag(globalBag);
  }

  function setHeld(on) {
    if (element.dataset) {
      if (on) element.dataset.held = "";
      else delete element.dataset.held;
    } else if (on) {
      element.setAttribute?.("data-held", "");
    } else {
      element.removeAttribute?.("data-held");
    }
  }

  function updateKnob(state, radius) {
    if (!knob?.style) return;
    if (state.magnitude === 0) {
      knob.style.transform = "";
      return;
    }
    const travel = Math.max(8, Math.min(radius * 0.52, 28));
    const tx = Math.round(state.x * travel * 100) / 100;
    const ty = Math.round(state.y * travel * 100) / 100;
    knob.style.transform = `translate3d(${tx}px, ${ty}px, 0)`;
  }

  function canRun() {
    if (destroyed || pointerId === null) return false;
    if (doc?.hidden) return false;
    if (wasConnected && element.isConnected === false) return false;
    let ok = false;
    try {
      ok = Boolean(active());
    } catch {
      return false;
    }
    if (!ok) return false;
    if (destroyed || pointerId === null) return false;
    if (doc?.hidden) return false;
    if (wasConnected && element.isConnected === false) return false;
    return true;
  }

  function scheduleRepeat(first) {
    stopTimer();
    const tGen = timerEpoch;
    if (!onStep || !lastSector) return;
    const okStart = canRun();
    if (tGen !== timerEpoch || !lastSector) return;
    if (!okStart) {
      reset();
      return;
    }
    const rate = resolveNumber(repeatMs, 140);
    if (tGen !== timerEpoch || !lastSector) return;
    const okRate = canRun();
    if (tGen !== timerEpoch) return;
    if (!okRate || !lastSector) {
      reset();
      return;
    }
    if (rate <= 0) return;
    const delay = first
      ? Math.max(0, resolveNumber(initialDelayMs, 240))
      : rate;
    if (tGen !== timerEpoch || !lastSector) return;
    const okDelay = canRun();
    if (tGen !== timerEpoch) return;
    if (!okDelay || !lastSector) {
      reset();
      return;
    }
    timer = setTimer(() => {
      timer = null;
      if (tGen !== timerEpoch) return;
      const okBefore = canRun();
      if (tGen !== timerEpoch) return;
      if (!okBefore || !lastSector) {
        reset();
        return;
      }
      onStep(lastSector, current);
      if (tGen !== timerEpoch) return;
      const okAfter = canRun();
      if (tGen !== timerEpoch) return;
      if (!okAfter || !lastSector) {
        reset();
        return;
      }
      scheduleRepeat(false);
    }, delay);
  }

  function applyState(next, radius) {
    const gen = ++stateEpoch;
    const changed = !sameState(current, next);
    if (next.sector !== lastSector) {
      stopTimer();
      lastSector = null;
    }
    current = next;
    updateKnob(next, radius);
    if (changed && typeof onChange === "function") {
      onChange(next);
    }
    if (gen !== stateEpoch) return;
    const okChange = canRun();
    if (gen !== stateEpoch) return;
    if (!okChange) {
      reset();
      return;
    }
    if (typeof onStep === "function") {
      if (next.sector === null) {
        lastSector = null;
        stopTimer();
      } else if (next.sector !== lastSector) {
        lastSector = next.sector;
        stopTimer();
        const tGen = timerEpoch;
        onStep(next.sector, next);
        if (tGen !== timerEpoch) return;
        const okStep = canRun();
        if (tGen !== timerEpoch) return;
        if (!okStep || !lastSector) {
          reset();
          return;
        }
        scheduleRepeat(true);
      }
    }
  }

  function evaluatePointer(e) {
    const pid = pointerId;
    const gen = stateEpoch;
    const ok = canRun();
    if (destroyed || pointerId !== pid || gen !== stateEpoch) return;
    if (!ok) {
      reset();
      return;
    }
    const rect =
      typeof element.getBoundingClientRect === "function"
        ? element.getBoundingClientRect()
        : { left: 0, top: 0, width: 120, height: 120 };
    if (destroyed || pointerId !== pid || gen !== stateEpoch) return;
    const w = Number.isFinite(rect?.width) && rect.width > 0 ? rect.width : 120;
    const h =
      Number.isFinite(rect?.height) && rect.height > 0 ? rect.height : 120;
    const cx = (Number.isFinite(rect?.left) ? rect.left : 0) + w / 2;
    const cy = (Number.isFinite(rect?.top) ? rect.top : 0) + h / 2;
    const radius =
      mode === "2way-x"
        ? Math.max(1, w / 2)
        : mode === "2way-y"
          ? Math.max(1, h / 2)
          : Math.max(1, Math.min(w, h) / 2);
    const dx = (Number.isFinite(e.clientX) ? e.clientX : cx) - cx;
    const dy = (Number.isFinite(e.clientY) ? e.clientY : cy) - cy;
    const next = quantizeStick(dx, dy, radius, {
      mode,
      deadzone,
      diagonalRatio,
    });
    applyState(next, radius);
  }

  let dispatchDepth = 0;

  function reset() {
    stateEpoch += 1;
    stopTimer();
    const pid = pointerId;
    pointerId = null;
    wasConnected = false;
    lastSector = null;
    if (dispatchDepth === 0) lastEvent = null;
    detachGlobals();
    setHeld(false);
    if (pid !== null && typeof element.releasePointerCapture === "function") {
      try {
        element.releasePointerCapture(pid);
      } catch {}
    }
    const prev = current;
    current = zeroState();
    updateKnob(current, 0);
    if (
      (prev.magnitude !== 0 || prev.sector !== null || prev.keys.length > 0) &&
      typeof onChange === "function"
    ) {
      onChange(current);
    }
  }

  function onPointerMove(e) {
    const pid = e.pointerId ?? 0;
    if (pointerId === null || pid !== pointerId) return;
    if (e === lastEvent) return;
    lastEvent = e;
    dispatchDepth += 1;
    try {
      evaluatePointer(e);
    } finally {
      dispatchDepth -= 1;
    }
  }

  function onPointerEnd(e) {
    const pid = e.pointerId ?? 0;
    if (pointerId === null || pid !== pointerId) return;
    if (e === lastEvent) return;
    lastEvent = e;
    dispatchDepth += 1;
    try {
      reset();
    } finally {
      dispatchDepth -= 1;
    }
  }

  function onVisibilityChange() {
    if (doc?.hidden) reset();
  }

  function attachGlobals() {
    detachGlobals();
    globalAbort =
      typeof AbortController === "function" ? new AbortController() : null;
    const opts = globalAbort ? { signal: globalAbort.signal } : undefined;
    bindListener(globalBag, win, "blur", reset, opts);
    bindListener(globalBag, win, "pagehide", reset, opts);
    bindListener(globalBag, win, "pointermove", onPointerMove, opts);
    bindListener(globalBag, win, "pointerup", onPointerEnd, opts);
    bindListener(globalBag, win, "pointercancel", onPointerEnd, opts);
    bindListener(globalBag, doc, "visibilitychange", onVisibilityChange, opts);
  }

  function onPointerDown(e) {
    if (destroyed || pointerId !== null) return;
    if (e.button !== undefined && e.button !== 0) return;
    if (doc?.hidden) return;
    const connectedAtStart = element.isConnected === true;
    try {
      if (!active()) return;
    } catch {
      return;
    }
    if (
      destroyed ||
      pointerId !== null ||
      doc?.hidden ||
      (connectedAtStart && element.isConnected === false)
    ) {
      return;
    }
    const pid = e.pointerId ?? 0;
    try {
      element.setPointerCapture?.(pid);
    } catch {}
    if (destroyed || pointerId !== null) {
      if (pid !== pointerId && typeof element.releasePointerCapture === "function") {
        try {
          element.releasePointerCapture(pid);
        } catch {}
      }
      return;
    }
    e.preventDefault?.();
    if (dispatchDepth === 0) lastEvent = null;
    pointerId = pid;
    wasConnected = element.isConnected === true;
    setHeld(true);
    attachGlobals();
    evaluatePointer(e);
  }

  function onContextMenu(e) {
    e.preventDefault?.();
  }

  function onTouchStart(e) {
    if (pointerId !== null && e.cancelable) {
      e.preventDefault?.();
    }
  }

  const elOpts = elementAbort ? { signal: elementAbort.signal } : undefined;
  const touchOpts = elementAbort
    ? { signal: elementAbort.signal, passive: false }
    : { passive: false };

  bindListener(elementBag, element, "pointerdown", onPointerDown, elOpts);
  bindListener(elementBag, element, "pointermove", onPointerMove, elOpts);
  bindListener(elementBag, element, "pointerup", onPointerEnd, elOpts);
  bindListener(elementBag, element, "pointercancel", onPointerEnd, elOpts);
  bindListener(elementBag, element, "lostpointercapture", onPointerEnd, elOpts);
  bindListener(elementBag, element, "contextmenu", onContextMenu, elOpts);
  bindListener(elementBag, element, "touchstart", onTouchStart, touchOpts);

  function destroy() {
    if (destroyed) return;
    destroyed = true;
    stateEpoch += 1;
    try {
      reset();
    } finally {
      lastEvent = null;
      if (elementAbort) {
        elementAbort.abort();
        elementAbort = null;
      }
      clearBag(elementBag);
      element.remove?.();
    }
  }

  return {
    element,
    reset,
    destroy,
  };
}
