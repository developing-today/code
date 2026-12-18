// Multi-Source Keyboard + Pointer Thumbstick + Accessible Controls (A4-W08, #27658).
// Implements owners Map, ShiftLeft/ShiftRight separation, opposite-key cancellation,
// bfcache pagehide/blur/visibilitychange/modal reset, and 200%-zoom pointer separation.
import { dist2D } from "./coords.mjs";

export const STICK_DEAD_ZONE = 10;
export const STICK_RUN_ZONE = 48;
export const STICK_DIAGONAL_RATIO = 0.383;

const CODE_TO_ACTION = new Map([
  ["KeyW", "N"],
  ["ArrowUp", "N"],
  ["KeyS", "S"],
  ["ArrowDown", "S"],
  ["KeyA", "W"],
  ["ArrowLeft", "W"],
  ["KeyD", "E"],
  ["ArrowRight", "E"],
  ["ShiftLeft", "run"],
  ["ShiftRight", "run"],
  ["Space", "jump"],
  ["KeyE", "action"],
  ["Enter", "action"],
  ["KeyK", "kick"],
]);

const KEY_FALLBACK_TO_ACTION = new Map([
  ["w", "N"],
  ["arrowup", "N"],
  ["s", "S"],
  ["arrowdown", "S"],
  ["a", "W"],
  ["arrowleft", "W"],
  ["d", "E"],
  ["arrowright", "E"],
  ["shift", "run"],
  [" ", "jump"],
  ["e", "action"],
  ["enter", "action"],
  ["k", "kick"],
]);

export function mapKeyEventToAction(e) {
  if (e?.code && CODE_TO_ACTION.has(e.code)) {
    return {
      sourceId: `key:${e.code}`,
      action: CODE_TO_ACTION.get(e.code),
    };
  }
  const key = typeof e?.key === "string" ? e.key.toLowerCase() : "";
  if (KEY_FALLBACK_TO_ACTION.has(key)) {
    return {
      sourceId: `key:${e.code || key}`,
      action: KEY_FALLBACK_TO_ACTION.get(key),
    };
  }
  return null;
}

export function detectTouchControlsMode({ win = null, forceTouch = false } = {}) {
  if (forceTouch === true) return "touch";
  // Never infer mobile touch controls from CSS width alone (200% zoom desktop safety).
  if (win?.matchMedia?.("(hover: none) and (pointer: coarse)")?.matches === true) {
    return "touch";
  }
  return "desktop";
}

export function createInputController(opts = {}) {
  const deadZone = Number.isFinite(opts.deadZone) ? opts.deadZone : STICK_DEAD_ZONE;
  const runZone = Number.isFinite(opts.runZone) ? opts.runZone : STICK_RUN_ZONE;
  const owners = new Map(); // sourceId -> action
  const actionSources = new Map(); // action -> Set<sourceId>
  const edgeQueue = { jump: false, action: false, kick: false };
  let runToggle = false;
  let modalOpen = false;
  let lastCancelReason = null;

  const stick = {
    active: false,
    pointerId: null,
    originX: 0,
    originY: 0,
    dx: 0,
    dy: 0,
    moveX: 0,
    moveY: 0,
    sprinting: false,
    distance: 0,
  };

  function hasAction(action) {
    const set = actionSources.get(action);
    return Boolean(set && set.size > 0);
  }

  function release(sourceId) {
    const action = owners.get(sourceId);
    if (!action) return false;
    owners.delete(sourceId);
    const set = actionSources.get(action);
    if (set) {
      set.delete(sourceId);
      if (set.size === 0) actionSources.delete(action);
    }
    return true;
  }

  function press(sourceId, action) {
    if (!sourceId || !action || modalOpen) return false;
    const prev = owners.get(sourceId);
    if (prev === action) return false;
    if (prev) release(sourceId);
    owners.set(sourceId, action);
    let set = actionSources.get(action);
    if (!set) {
      set = new Set();
      actionSources.set(action, set);
    }
    set.add(sourceId);
    if (action === "jump" || action === "action" || action === "kick") {
      edgeQueue[action] = true;
    }
    return true;
  }

  function setStick(dx, dy, stickOpts = {}) {
    if (modalOpen) return;
    const dz = Number.isFinite(stickOpts.deadZone) ? stickOpts.deadZone : deadZone;
    const rz = Number.isFinite(stickOpts.runZone) ? stickOpts.runZone : runZone;
    const length = Math.hypot(dx, dy);

    stick.active = true;
    if (stickOpts.pointerId !== undefined) stick.pointerId = stickOpts.pointerId;
    stick.dx = dx;
    stick.dy = dy;
    stick.distance = length;

    if (length < dz) {
      stick.moveX = 0;
      stick.moveY = 0;
      stick.sprinting = false;
      return;
    }

    stick.sprinting = length >= rz;
    const absX = Math.abs(dx);
    const absY = Math.abs(dy);
    const sx = dx < 0 ? -1 : 1;
    const sy = dy < 0 ? -1 : 1;
    const across = Math.min(absX, absY) > length * STICK_DIAGONAL_RATIO;

    if (across) {
      stick.moveX = sx * Math.SQRT1_2;
      stick.moveY = sy * Math.SQRT1_2;
    } else if (absX >= absY) {
      stick.moveX = sx;
      stick.moveY = 0;
    } else {
      stick.moveX = 0;
      stick.moveY = sy;
    }
  }

  function releaseStick() {
    stick.active = false;
    stick.pointerId = null;
    stick.originX = 0;
    stick.originY = 0;
    stick.dx = 0;
    stick.dy = 0;
    stick.moveX = 0;
    stick.moveY = 0;
    stick.sprinting = false;
    stick.distance = 0;
  }

  function setRunToggle(enabled) {
    runToggle = Boolean(enabled);
  }

  function cancelAll(reason = "manual") {
    lastCancelReason = reason;
    owners.clear();
    actionSources.clear();
    edgeQueue.jump = false;
    edgeQueue.action = false;
    edgeQueue.kick = false;
    releaseStick();
    opts.onCancel?.(reason);
  }

  function setModalOpen(open) {
    modalOpen = Boolean(open);
    if (modalOpen) cancelAll("modal");
  }

  function sample() {
    const keyX = (hasAction("E") ? 1 : 0) - (hasAction("W") ? 1 : 0);
    const keyY = (hasAction("S") ? 1 : 0) - (hasAction("N") ? 1 : 0);
    let moveX = keyX;
    let moveY = keyY;
    const keyMag = Math.hypot(keyX, keyY);
    if (keyMag > 1) {
      moveX = keyX / keyMag;
      moveY = keyY / keyMag;
    }

    if (stick.active && (stick.moveX !== 0 || stick.moveY !== 0)) {
      moveX = stick.moveX;
      moveY = stick.moveY;
    }

    const jump = hasAction("jump") || edgeQueue.jump;
    const action = hasAction("action") || edgeQueue.action;
    const kick = hasAction("kick") || edgeQueue.kick;

    return {
      moveX,
      moveY,
      run: hasAction("run") || runToggle || stick.sprinting,
      jump,
      jumpPressed: jump,
      action,
      actionPressed: action,
      kick,
      kickPressed: kick,
      stickActive: stick.active,
      stickSprinting: stick.sprinting,
      heldActions: [...actionSources.keys()],
      ownersCount: owners.size,
      lastCancelReason,
    };
  }

  function consumeEdges() {
    const out = { ...edgeQueue };
    edgeQueue.jump = false;
    edgeQueue.action = false;
    edgeQueue.kick = false;
    return out;
  }

  return {
    press,
    release,
    setStick,
    releaseStick,
    setRunToggle,
    setModalOpen,
    cancelAll,
    sample,
    consumeEdges,
    hasAction,
    getOwnersSize: () => owners.size,
    getStick: () => ({ ...stick }),
  };
}

function isEditableElement(el) {
  if (!el) return false;
  if (el.isContentEditable) return true;
  const tag = typeof el.tagName === "string" ? el.tagName.toUpperCase() : "";
  if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return true;
  if (typeof el.closest === "function") {
    return Boolean(
      el.closest('input,select,textarea,[contenteditable],[role="textbox"],[role="slider"],[role="combobox"]')
    );
  }
  const role = el.getAttribute?.("role");
  return role === "textbox" || role === "slider" || role === "combobox";
}

function isButtonLike(el) {
  if (!el) return false;
  const tag = typeof el.tagName === "string" ? el.tagName.toUpperCase() : "";
  if (tag === "BUTTON" || tag === "SUMMARY") return true;
  if (typeof el.closest === "function") {
    return Boolean(el.closest('button,summary,a[href],[role="button"]'));
  }
  return el.getAttribute?.("role") === "button";
}

export function attachInputDom({ controller, canvas = null, controlsRoot = null, win = null, doc = null } = {}) {
  const resolvedDoc = doc ?? canvas?.ownerDocument ?? controlsRoot?.ownerDocument ?? null;
  const resolvedWin = win ?? resolvedDoc?.defaultView ?? null;
  const listeners = new AbortController();
  const { signal } = listeners;

  let activeStickPointer = null;
  let stickOriginX = 0;
  let stickOriginY = 0;
  let stickDragging = false;
  let suppressCanvasClick = false;

  function isModalOpen() {
    if (!resolvedDoc?.querySelector) return false;
    return Boolean(resolvedDoc.querySelector('dialog[open], [aria-modal="true"]:not([hidden])'));
  }

  function cancelIfUnavailable(reason) {
    activeStickPointer = null;
    stickDragging = false;
    controller.cancelAll(reason);
  }

  if (resolvedWin) {
    resolvedWin.addEventListener("blur", () => cancelIfUnavailable("blur"), { signal });
    // Always release held controls on pagehide, including bfcache (e.persisted === true).
    resolvedWin.addEventListener("pagehide", () => cancelIfUnavailable("pagehide"), { signal });
    resolvedWin.addEventListener(
      "keyup",
      (e) => {
        const mapped = mapKeyEventToAction(e);
        if (mapped) controller.release(mapped.sourceId);
      },
      { signal }
    );
  }

  if (resolvedDoc) {
    resolvedDoc.addEventListener(
      "visibilitychange",
      () => {
        if (resolvedDoc.hidden) cancelIfUnavailable("visibilitychange");
      },
      { signal }
    );
    resolvedDoc.addEventListener(
      "keydown",
      (e) => {
        if (e.defaultPrevented || e.isComposing || e.altKey || e.ctrlKey || e.metaKey) return;
        if (resolvedDoc.hidden || (canvas && canvas.isConnected === false)) {
          cancelIfUnavailable("disconnected");
          return;
        }
        if (isModalOpen()) {
          controller.setModalOpen(true);
          return;
        }
        controller.setModalOpen(false);
        if (isEditableElement(e.target)) return;

        const mapped = mapKeyEventToAction(e);
        if (!mapped) return;
        if (mapped.action === "jump" && isButtonLike(e.target)) return;
        e.preventDefault?.();
        if (e.repeat) return;
        controller.press(mapped.sourceId, mapped.action);
      },
      { signal }
    );
    resolvedDoc.addEventListener(
      "keyup",
      (e) => {
        const mapped = mapKeyEventToAction(e);
        if (mapped) controller.release(mapped.sourceId);
      },
      { signal }
    );
  }

  if (canvas) {
    canvas.addEventListener("contextmenu", (e) => e.preventDefault?.(), { signal });
    canvas.addEventListener(
      "pointerdown",
      (e) => {
        if (e.button !== 0 || (e.isPrimary !== undefined && !e.isPrimary)) return;
        if (activeStickPointer !== null || resolvedDoc?.hidden || canvas.isConnected === false) return;
        if (isModalOpen()) return void controller.setModalOpen(true);
        suppressCanvasClick = false;
        activeStickPointer = e.pointerId;
        stickOriginX = e.clientX ?? 0;
        stickOriginY = e.clientY ?? 0;
        stickDragging = false;
        try {
          canvas.setPointerCapture?.(e.pointerId);
        } catch {
          // Pointer capture may be unavailable in headless environments.
        }
        canvas.focus?.({ preventScroll: true });
      },
      { signal }
    );
    canvas.addEventListener(
      "pointermove",
      (e) => {
        if (e.pointerId !== activeStickPointer) return;
        if (resolvedDoc?.hidden || canvas.isConnected === false || isModalOpen()) {
          cancelIfUnavailable("interrupted");
          return;
        }
        const dx = (e.clientX ?? 0) - stickOriginX;
        const dy = (e.clientY ?? 0) - stickOriginY;
        if (Math.hypot(dx, dy) >= STICK_DEAD_ZONE) {
          stickDragging = true;
          suppressCanvasClick = true;
        }
        controller.setStick(dx, dy, { pointerId: e.pointerId });
      },
      { signal }
    );
    canvas.addEventListener(
      "touchstart",
      (e) => {
        if (activeStickPointer !== null && e.cancelable) e.preventDefault?.();
      },
      { passive: false, signal }
    );
    for (const type of ["pointerup", "pointercancel", "lostpointercapture"]) {
      canvas.addEventListener(
        type,
        (e) => {
          if (e.pointerId !== activeStickPointer) return;
          if (stickDragging) suppressCanvasClick = true;
          activeStickPointer = null;
          stickDragging = false;
          controller.releaseStick();
          try {
            if (canvas.hasPointerCapture?.(e.pointerId)) {
              canvas.releasePointerCapture?.(e.pointerId);
            }
          } catch {
            // Safe ignore.
          }
        },
        { signal }
      );
    }
    canvas.addEventListener(
      "click",
      (e) => {
        if (suppressCanvasClick && (e.detail ?? 1) > 0) {
          suppressCanvasClick = false;
          e.stopImmediatePropagation?.();
        }
      },
      { capture: true, signal }
    );
  }

  if (controlsRoot?.querySelectorAll) {
    for (const btn of controlsRoot.querySelectorAll("button[data-action]")) {
      const action = btn.dataset?.action;
      if (!action) continue;
      let captured = false;

      btn.addEventListener(
        "pointerdown",
        (e) => {
          if (e.button !== undefined && e.button !== 0) return;
          if (resolvedDoc?.hidden || btn.isConnected === false || isModalOpen()) return;
          captured = false;
          try {
            btn.setPointerCapture?.(e.pointerId);
            captured = true;
          } catch {
            captured = false;
          }
          e.preventDefault?.();
          if (action === "run_toggle") {
            const next = btn.getAttribute?.("aria-pressed") !== "true";
            btn.setAttribute?.("aria-pressed", next ? "true" : "false");
            controller.setRunToggle(next);
            return;
          }
          controller.press(`ptr:${e.pointerId}:${action}`, action);
        },
        { signal }
      );

      for (const type of ["pointerup", "pointercancel", "lostpointercapture"]) {
        btn.addEventListener(
          type,
          (e) => {
            controller.release(`ptr:${e.pointerId}:${action}`);
          },
          { signal }
        );
      }

      btn.addEventListener(
        "click",
        (e) => {
          if (captured && (e.detail ?? 0) > 0) {
            captured = false;
            e.stopImmediatePropagation?.();
            return;
          }
          if (action === "run_toggle") {
            const next = btn.getAttribute?.("aria-pressed") !== "true";
            btn.setAttribute?.("aria-pressed", next ? "true" : "false");
            controller.setRunToggle(next);
            return;
          }
          if (action === "jump" || action === "action" || action === "kick") {
            const src = `click:${action}`;
            controller.press(src, action);
            controller.release(src);
          }
        },
        { capture: true, signal }
      );
    }
  }

  return {
    isModalOpen,
    destroy() {
      cancelIfUnavailable("destroy");
      listeners.abort();
    },
  };
}

export function createAccessibleControls(doc, root, controller, opts = {}) {
  const wrap = doc.createElement("div");
  wrap.className = "super-controls";

  // Visual thumbstick stays aria-hidden so screen readers only traverse labelled buttons.
  const stickEl = doc.createElement("div");
  stickEl.className = "super-thumbstick";
  stickEl.setAttribute("aria-hidden", "true");
  const knob = doc.createElement("span");
  knob.className = "super-thumbstick-knob";
  stickEl.appendChild(knob);

  const dirPad = doc.createElement("div");
  dirPad.className = "super-direction-pad";
  for (const [action, label] of [
    ["N", "Move North"],
    ["W", "Move West"],
    ["S", "Move South"],
    ["E", "Move East"],
  ]) {
    const btn = doc.createElement("button");
    btn.type = "button";
    btn.dataset.action = action;
    btn.setAttribute("aria-label", label);
    btn.textContent = action;
    dirPad.appendChild(btn);
  }

  const actPad = doc.createElement("div");
  actPad.className = "super-action-pad";
  for (const [action, label, toggle] of [
    ["run_toggle", "Toggle Run", true],
    ["jump", "Jump", false],
    ["action", "Action", false],
    ["kick", "Kick", false],
  ]) {
    const btn = doc.createElement("button");
    btn.type = "button";
    btn.dataset.action = action;
    btn.setAttribute("aria-label", label);
    if (toggle) btn.setAttribute("aria-pressed", "false");
    btn.textContent = label;
    actPad.appendChild(btn);
  }

  const statusEl = doc.createElement("div");
  statusEl.setAttribute("role", "status");
  statusEl.setAttribute("aria-live", "polite");
  statusEl.setAttribute("data-super-status", "");
  statusEl.textContent = opts.initialStatus ?? "Reception";

  wrap.appendChild(stickEl);
  wrap.appendChild(dirPad);
  wrap.appendChild(actPad);
  wrap.appendChild(statusEl);
  root?.appendChild?.(wrap);

  const domBinding = attachInputDom({
    controller,
    canvas: opts.canvas ?? null,
    controlsRoot: wrap,
    win: opts.win ?? doc.defaultView ?? null,
    doc,
  });

  return {
    element: wrap,
    stickEl,
    statusEl,
    announce(msg) {
      statusEl.textContent = String(msg ?? "");
    },
    destroy() {
      domBinding.destroy();
      wrap.remove?.();
    },
  };
}

export function getNearbyAccessibleTargets(avatar, topology, maxDist = 4.5, opts = {}) {
  if (!avatar || !topology) return [];
  const raw = topology.getInteractables(avatar.x, avatar.y, maxDist);
  const seen = opts.discoveredRooms instanceof Set ? opts.discoveredRooms : null;
  return raw.filter((item) => {
    if (item.room === "LockedRoom") return false;
    if (opts.excludeUndiscovered && seen && (item.room === "Backroom" || item.room === "Warehouse")) {
      return seen.has(item.room);
    }
    return true;
  });
}

export function renderAccessibleLandmarks(doc, root, { room, landmarks = [], onInteract } = {}) {
  if (!doc || !root) return null;
  root.setAttribute("data-super-room", String(room ?? ""));

  let listEl = root.querySelector?.("[data-super-landmarks]");
  if (!listEl) {
    listEl = doc.createElement("ul");
    listEl.setAttribute("data-super-landmarks", "");
    listEl.setAttribute("role", "list");
    root.appendChild(listEl);
  }
  while (listEl.firstChild) {
    listEl.removeChild(listEl.firstChild);
  }

  for (const lm of landmarks) {
    const li = doc.createElement("li");
    li.setAttribute("data-landmark-id", lm.id);
    li.setAttribute("data-landmark-kind", lm.kind);
    li.setAttribute("data-landmark-room", lm.room);
    const btn = doc.createElement("button");
    btn.type = "button";
    btn.setAttribute("aria-label", `${lm.label ?? lm.id} (${lm.room})`);
    btn.textContent = lm.label ?? lm.id;
    if (onInteract) {
      btn.addEventListener("click", () => onInteract(lm));
    }
    li.appendChild(btn);
    listEl.appendChild(li);
  }
  return listEl;
}

export { dist2D };
