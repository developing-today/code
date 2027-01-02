import { computeRepeatMs, createVirtualStick, getStickRepeatConfig } from "./virtual-stick.mjs";

// Only repeat cursor travel, directional navigation and steering that preserves
// queued boosts/jumps. Faultline, loomdeep, drift-salvage and action buttons
// remain tap-only unless a game explicitly opts in.
const movement = new Map([
  ["delta-works", "wasd"], ["glass-orchard", "wasd"], ["cairn", "wasd"],
  ["prism-quay", "wasd"], ["tide-lines", "wasd"], ["cistern-keep", "wasd"],
  ["switchback", "ad"], ["lantern-karts", "adjl"], ["dockyard-dash", "adjl"],
  ["sokoban", "udlr"], ["rune-caverns", "wasd"],
  ["maze-race", "wasd"], ["river-crossing", "wasd"], ["burrow-bell", "wasd"],
  ["minesweeper", "wasd"], ["binairo", "wasd"], ["tents-and-trees", "wasd"],
  ["shikaku", "wasd"], ["window-tax", "wasd"], ["lantern-logic", "wasd"],
  ["pipe-puzzle", "wasd"], ["tower-defense-grid", "wasd"], ["domino-topple", "wasd"],
  ["particle-playground", "wasd"], ["wildfire-spread", "wasd"], ["epidemic-grid", "wasd"],
  ["bridge-builder", "wasd"], ["reef-rush", "wasd"], ["marble-roll", "wasd"],
  ["ribbon-rush", "wasd"], ["orbit-sweep", "ad"], ["rain-diver", "ad"],
  ["comet-rally", "ad"], ["honey-run", "wasd"], ["glimmer-otter", "wasd"],
  // Real-time games
  ["berzerk-rooms", "wasd"], ["bomber-arena", "wasd"], ["centipede-trail", "wasd"],
  ["defender-scroll", "wasd"], ["night-ferryman", "wasd"], ["orbit-arcade", "ws"],
  ["volt-vault", "ad"], ["bellhop-peak", "ad"], ["pinwheel-pier", "ad"],
  ["crank-castle", "adjl"], ["lemming-rescue", "ad"],
  // Action / roguelike / tactics
  ["lunar-lander", "ad"], ["tempest-tunnel", "ad"], ["snake-arena", "wasd"],
  ["rogue-fov-dungeon", "wasd"], ["sonar-hunt", "wasd"], ["tide-merge", "wasd"],
  ["artillery-wind", "wasd"], ["elevator-dispatch", "wasd"],
  ["territory", "hjkl"],
  ["light-trails", ["w", "a", "s", "d", "i", "j", "k", "l", "t", "f", "g", "h", "up", "left", "down", "right"]],
  // Command-pad directional games
  ["tunnel-digger", "wasd"], ["chomper-maze", "wasd"],
  ["bubble-keep", ["left", "right", "a", "d"]], ["orbit", ["left", "right", "a", "d"]],
  ["signal-circuit", "wasd"], ["basalt-borough", "wasd"],
  ["chess", "wasd"], ["checkers", "wasd"],
  ["chain-blobs", "wasd"], ["tetromino-well", "ad"], ["bastion-turn", "wasd"],
  ["word-shift", "wasd"],
  ["gravity-flip", "ad"], ["hex-pulse", "wasd"], ["mirror-vault", "wasd"], ["well-plunge", "ad"],
  ["burrow", ["w", "a", "s", "d", "walk-n", "walk-w", "walk-s", "walk-e", "dig-n", "dig-w", "dig-s", "dig-e"]],
  ["colony", ["w", "a", "s", "d", "walk-n", "walk-w", "walk-s", "walk-e", "mine-n", "mine-w", "mine-s", "mine-e"]],
  // Directional midway.mjs cursor / movement games (faultline, loomdeep, drift-salvage stay tap-only)
  ["morris-mill", "wasd"], ["crown-crossing", "wasd"], ["pairs-parlor", "wasd"],
  ["tidal-abbey", "wasd"], ["emberhold", "wasd"],
  ["fish-tank-sim", "ad"], ["mirror-market", "ad"], ["domino-docks", "ad"],
  ["ice-crown", "ad"], ["brass-darts", "ad"], ["vault-dice", "ad"],
  ["poker-dice", "ad"], ["lantern-lanes", "ad"], ["euchre-table", "ad"],
  ["quarry-four", "ad"], ["compass-flip", "ad"], ["citadel-race", "ad"],
  ["harbor-auction", "ad"], ["pebble-sow", "ad"], ["orchard-eights", "ad"],
  ["pyramid-sun", "ad"], ["crest-tricks", "ad"], ["shutter-nine", "ad"],
  ["summit-dice", "ad"], ["fleet-five", "ad"], ["gilded-draw", "ad"],
]);

// Toggle-based continuous thrust games: press down engages, release cuts off.
const toggleThrust = new Map([
  ["cave-copter", "x"],
]);

export const HOLD_MODE_KEY = "id.player.hold-mode.v1";
export const HOLD_MODES = ["hold", "tap"];

export function getHoldMode(storage = () => localStorage) {
  try {
    const value = storage()?.getItem(HOLD_MODE_KEY);
    return value === "tap" ? "tap" : "hold";
  } catch {
    return "hold";
  }
}

export function setHoldMode(mode, storage = () => localStorage) {
  const next = mode === "tap" ? "tap" : "hold";
  try {
    storage()?.setItem(HOLD_MODE_KEY, next);
  } catch { /* Private/unavailable storage keeps the in-memory preference. */ }
  return next;
}

export const DEFAULT_NAV_KEYS = Object.freeze(["ArrowUp", "ArrowLeft", "ArrowDown", "ArrowRight"]);

export function isHoldCapable(id, options = {}) {
  return Boolean(options?.defaultDeck) || movement.has(id) || toggleThrust.has(id) || arcade.has(id);
}

function resolveMode(option) {
  const raw = typeof option === "function" ? option() : option;
  return raw === "tap" ? "tap" : "hold";
}

function isDefaultDeckPad(pad, options) {
  return Boolean(options?.defaultDeck || pad?.classList?.contains?.("default-deck"));
}

// Install once on the pad after its buttons have been created. The original
// click stays available for keyboard, assistive tech, tap-per-tick mode and
// pointerless browsers.
export function installHold(pad, id, send, active, options = {}) {
  const mappedKeys = movement.get(id);
  const thrustKeys = toggleThrust.get(id);
  const customKeys = Array.isArray(options?.keys) ? options.keys : null;
  const usingDefaultDeck = !mappedKeys && !thrustKeys && (Boolean(customKeys) || isDefaultDeckPad(pad, options));
  const repeatSet = mappedKeys
    ? new Set([...mappedKeys])
    : usingDefaultDeck
      ? new Set(customKeys ?? DEFAULT_NAV_KEYS)
      : null;
  if (!repeatSet && !thrustKeys) {
    const noop = () => {};
    noop.destroy = noop;
    return noop;
  }
  const doc = pad.ownerDocument;
  const win = doc.defaultView;
  const held = new Map();
  const modeOption = options?.mode ?? (() => getHoldMode());
  const steering = mappedKeys ? !mappedKeys.includes("w") && !mappedKeys.includes("u") && !mappedKeys.includes("k") : false;
  const initialDelay = Number.isFinite(options?.initialDelay) && options.initialDelay >= 0
    ? options.initialDelay
    : (steering ? 210 : 320);
  const repeatDelay = Number.isFinite(options?.repeatDelay) && options.repeatDelay >= 0
    ? options.repeatDelay
    : (steering ? 160 : 110);
  const directSend = Boolean(options?.directSend);
  const activeThrust = new Map();
  const buttonAbort = new AbortController();
  const buttonOptions = { signal: buttonAbort.signal };
  const pendingStates = new Set();
  const clearStaleHandlers = [];
  let globalAbort = null;
  let destroyed = false;

  function ensureGlobal() {
    if (destroyed || globalAbort) return;
    globalAbort = new AbortController();
    const globalOptions = { signal: globalAbort.signal };
    win.addEventListener("blur", cancel, globalOptions);
    win.addEventListener("pagehide", cancel, globalOptions);
    doc.addEventListener("visibilitychange", cancel, globalOptions);
  }
  function releaseGlobal() {
    if (!globalAbort) return;
    globalAbort.abort();
    globalAbort = null;
  }
  function maybeReleaseGlobal() {
    if (held.size === 0 && activeThrust.size === 0 && pendingStates.size === 0) {
      releaseGlobal();
    }
  }

  function emit(key, button) {
    if (typeof options?.emit === "function") {
      options.emit(key, button);
      return;
    }
    if (usingDefaultDeck && !directSend && typeof button.onclick === "function" && typeof button.click === "function") {
      // Synthetic click has detail === 0, so it passes through the capture guard
      // and invokes the button's own encoding handler (e.g. player.mjs encode()).
      button.click();
      return;
    }
    send(key);
  }

  function stop(lane, clearHandled = false, rememberPointer = false) {
    const entry = held.get(lane);
    if (!entry) return;
    win.clearTimeout(entry.timer);
    if (clearHandled) entry.clearHandled?.();
    else if (rememberPointer) entry.rememberPointer?.();
    delete entry.button.dataset.held;
    held.delete(lane);
    maybeReleaseGlobal();
  }
  function releaseThrust(key, clearHandled = false, rememberPointer = false) {
    const entry = activeThrust.get(key);
    if (!entry) return;
    activeThrust.delete(key);
    if (clearHandled) entry.clearHandled?.();
    else if (rememberPointer) entry.rememberPointer?.();
    delete entry.button.dataset.held;
    try {
      if (!doc.hidden && active() && entry.button.isConnected) {
        send(key);
      }
    } finally {
      maybeReleaseGlobal();
    }
  }
  function cancel() {
    let firstErr = null;
    try {
      for (const lane of [...held.keys()]) stop(lane, true);
      for (const key of [...activeThrust.keys()]) {
        try {
          releaseThrust(key, true);
        } catch (err) {
          if (!firstErr) firstErr = err;
        }
      }
    } finally {
      for (const clear of clearStaleHandlers) clear();
      pendingStates.clear();
      releaseGlobal();
    }
    if (firstErr) throw firstErr;
  }
  cancel.destroy = () => {
    destroyed = true;
    try {
      cancel();
    } finally {
      buttonAbort.abort();
    }
  };

  const LOST_TTL_MS = 400;
  const MAX_LOST_POINTERS = 2;

  function createPointerSuppression(isHeld) {
    const activePointers = new Set();
    // Insertion-ordered Map<pointerId, lostAtMs> for pointers that lost capture
    // and have not yet received their terminal event, reuse, expiry, or eviction.
    const lostPointers = new Map();
    // Timestamped FIFO array (sorted ascending by timestamp, capped at MAX_LOST_POINTERS)
    // for pointers that lifted via pointerup and may still deliver a compatibility click.
    const awaitingClicks = [];
    let suppressClicks = 0;
    let clickClearTimer = null;
    const state = {};
    const cancelClickTimer = () => {
      if (clickClearTimer !== null) {
        win.clearTimeout(clickClearTimer);
        clickClearTimer = null;
      }
    };
    const clearHandledState = () => {
      cancelClickTimer();
      activePointers.clear();
      lostPointers.clear();
      awaitingClicks.length = 0;
      suppressClicks = 0;
      pendingStates.delete(state);
    };
    const evictExpired = (now = Date.now()) => {
      let evicted = false;
      for (const [pid, lostAt] of lostPointers) {
        if (now - lostAt >= LOST_TTL_MS || now < lostAt) {
          lostPointers.delete(pid);
          if (suppressClicks > 0) suppressClicks--;
          evicted = true;
        }
      }
      if (awaitingClicks.length > 0) {
        let write = 0;
        for (let i = 0; i < awaitingClicks.length; i++) {
          const ts = awaitingClicks[i];
          if (now - ts >= LOST_TTL_MS || now < ts) {
            if (suppressClicks > 0) suppressClicks--;
            evicted = true;
          } else {
            awaitingClicks[write++] = ts;
          }
        }
        awaitingClicks.length = write;
      }
      if (evicted && suppressClicks === 0 && activePointers.size === 0 && !isHeld()) {
        releaseIfIdle();
      }
      return evicted;
    };
    const addLostPointer = (pid, now = Date.now()) => {
      evictExpired(now);
      if (lostPointers.has(pid)) return;
      if (activePointers.size + lostPointers.size + awaitingClicks.length >= suppressClicks) return;
      lostPointers.set(pid, now);
      while (lostPointers.size > MAX_LOST_POINTERS) {
        const oldest = lostPointers.keys().next().value;
        lostPointers.delete(oldest);
        if (suppressClicks > 0) suppressClicks--;
      }
    };
    const addAwaitingClick = (atMs, now = Date.now()) => {
      const ts = atMs ?? now;
      evictExpired(now);
      if (activePointers.size + lostPointers.size + awaitingClicks.length >= suppressClicks) return;
      if (now - ts >= LOST_TTL_MS || now < ts) {
        if (suppressClicks > 0) suppressClicks--;
        return;
      }
      awaitingClicks.push(ts);
      awaitingClicks.sort((a, b) => a - b);
      while (awaitingClicks.length > MAX_LOST_POINTERS) {
        awaitingClicks.shift();
        if (suppressClicks > 0) suppressClicks--;
      }
    };
    const scheduleClickClear = () => {
      cancelClickTimer();
      if (suppressClicks > 0 && !isHeld() && activePointers.size === 0 && typeof win?.setTimeout === "function") {
        clickClearTimer = win.setTimeout(() => {
          clickClearTimer = null;
          if (activePointers.size > 0 || isHeld()) return;
          clearHandledState();
          maybeReleaseGlobal();
        }, LOST_TTL_MS);
      }
    };
    const releaseIfIdle = () => {
      if (!isHeld() && activePointers.size === 0) {
        if (suppressClicks === 0) clearHandledState();
        else scheduleClickClear();
      }
      maybeReleaseGlobal();
    };
    clearStaleHandlers.push(clearHandledState);
    return {
      beginPointerDown(button, event, canHold) {
        const keepingActive = isHeld();
        evictExpired();
        if (!keepingActive && !(canHold && (activePointers.size > 0 || lostPointers.size > 0))) {
          clearHandledState();
        }
        if (!canHold) {
          maybeReleaseGlobal();
          return false;
        }
        try { button.setPointerCapture(event.pointerId); }
        catch {
          if (!keepingActive && activePointers.size === 0) clearHandledState();
          maybeReleaseGlobal();
          return false;
        }
        cancelClickTimer();
        if (lostPointers.has(event.pointerId)) {
          lostPointers.delete(event.pointerId);
          if (suppressClicks > 0) suppressClicks--;
        }
        if (activePointers.size === 0 && awaitingClicks.length > 0) {
          suppressClicks = Math.min(suppressClicks, lostPointers.size);
          awaitingClicks.length = 0;
        }
        if (!activePointers.has(event.pointerId)) {
          activePointers.add(event.pointerId);
          suppressClicks++;
        }
        pendingStates.add(state);
        event.preventDefault();
        ensureGlobal();
        return true;
      },
      clearHandledState,
      rememberPointer(pointerId) {
        activePointers.delete(pointerId);
        addLostPointer(pointerId);
        if (suppressClicks > 0) pendingStates.add(state);
      },
      handleRelease(type, pointerId, isActivePointer, releaseActive) {
        const now = Date.now();
        const evicted = evictExpired(now);
        const clearHandled = type === "pointercancel" || type === "pointerleave";
        if (isActivePointer) {
          if (clearHandled) {
            activePointers.delete(pointerId);
            lostPointers.delete(pointerId);
            if (suppressClicks > activePointers.size + lostPointers.size + awaitingClicks.length) suppressClicks--;
          } else if (type === "pointerup") {
            activePointers.delete(pointerId);
            lostPointers.delete(pointerId);
            addAwaitingClick(now, now);
          }
          const clearAll = clearHandled && suppressClicks === 0 && activePointers.size === 0;
          releaseActive(clearAll, type === "lostpointercapture");
          releaseIfIdle();
        } else if (lostPointers.has(pointerId)) {
          if (type === "lostpointercapture") return;
          const lostAt = lostPointers.get(pointerId);
          lostPointers.delete(pointerId);
          if (clearHandled) {
            if (suppressClicks > 0) suppressClicks--;
            releaseIfIdle();
          } else if (type === "pointerup") {
            addAwaitingClick(lostAt, now);
            releaseIfIdle();
          }
        } else if (activePointers.has(pointerId)) {
          activePointers.delete(pointerId);
          if (clearHandled) {
            if (suppressClicks > activePointers.size + lostPointers.size + awaitingClicks.length) suppressClicks--;
            releaseIfIdle();
          } else if (type === "lostpointercapture") {
            addLostPointer(pointerId, now);
            releaseIfIdle();
          } else if (type === "pointerup") {
            addAwaitingClick(now, now);
            releaseIfIdle();
          }
        } else if (evicted && suppressClicks === 0) {
          releaseIfIdle();
        }
      },
      attachClickGuard(button) {
        button.addEventListener("click", event => {
          const evicted = evictExpired();
          if (suppressClicks > 0 && event.detail > 0) {
            suppressClicks--;
            if (awaitingClicks.length > 0) awaitingClicks.shift();
            else if (lostPointers.size > 0 && activePointers.size + lostPointers.size > suppressClicks) {
              const oldest = lostPointers.keys().next().value;
              lostPointers.delete(oldest);
            }
            event.stopImmediatePropagation();
            releaseIfIdle();
          } else if (evicted && suppressClicks === 0) {
            releaseIfIdle();
          }
        }, { ...buttonOptions, capture: true });
      },
    };
  }

  for (const button of pad.querySelectorAll("button[data-key]")) {
    const key = button.dataset.key;
    if (!button.setPointerCapture) continue;
    if (!key) continue;

    if (thrustKeys && key.length === 1 && thrustKeys.includes(key)) {
      button.dataset.hold = "thrust";
      const supp = createPointerSuppression(() => activeThrust.get(key)?.button === button);
      button.addEventListener("pointerdown", event => {
        if (event.button !== 0) return;
        const canHold = resolveMode(modeOption) === "hold" && !doc.hidden && active();
        if (!supp.beginPointerDown(button, event, canHold)) return;
        if (activeThrust.has(key)) return;
        activeThrust.set(key, {
          button,
          pointer: event.pointerId,
          clearHandled: supp.clearHandledState,
          rememberPointer: () => supp.rememberPointer(event.pointerId),
        });
        button.dataset.held = "";
        try {
          send(key);
        } catch (err) {
          activeThrust.delete(key);
          supp.clearHandledState();
          delete button.dataset.held;
          maybeReleaseGlobal();
          throw err;
        }
      }, buttonOptions);
      for (const type of ["pointerup", "pointercancel", "lostpointercapture", "pointerleave"]) {
        button.addEventListener(type, event => {
          const entry = activeThrust.get(key);
          supp.handleRelease(
            type,
            event.pointerId,
            entry?.button === button && entry.pointer === event.pointerId,
            (clearAll, remember) => releaseThrust(key, clearAll, remember),
          );
        }, buttonOptions);
      }
      supp.attachClickGuard(button);
      continue;
    }

    if (!repeatSet || !repeatSet.has(key)) continue;
    const lane = id === "light-trails"
      ? (key.length === 1 && "wasd".includes(key) ? 1
        : key.length === 1 && "ijkl".includes(key) ? 2
        : key.length === 1 && "tfgh".includes(key) ? 3 : 4)
      : (mappedKeys === "adjl" && "jl".includes(key)) ? 2 : 1;
    button.dataset.hold = "";
    const supp = createPointerSuppression(() => held.get(lane)?.button === button);
    button.addEventListener("pointerdown", event => {
      if (event.button !== 0) return;
      const canHold = resolveMode(modeOption) === "hold" && !doc.hidden && active();
      if (!supp.beginPointerDown(button, event, canHold)) return;
      // The most recent direction wins for this player. Player two can
      // steer independently with a second finger on the same screen.
      // Preserve any preempted button's active pointer suppression until its
      // own pointer finishes so its trailing compatibility click cannot leak.
      stop(lane, false, false);
      const entry = {
        button,
        pointer: event.pointerId,
        clearHandled: supp.clearHandledState,
        rememberPointer: () => supp.rememberPointer(event.pointerId),
      };
      held.set(lane, entry);
      button.dataset.held = "";
      function press(delay) {
        if (held.get(lane) !== entry) return;
        if (resolveMode(modeOption) !== "hold" || doc.hidden || !active() || !button.isConnected) return stop(lane, true);
        try {
          emit(key, button);
        } catch (err) {
          stop(lane, true);
          throw err;
        }
        if (held.get(lane) !== entry) return;
        if (resolveMode(modeOption) !== "hold" || doc.hidden || !active() || !button.isConnected) return stop(lane, true);
        // Never catch up a backlog of orders after a slow frame.
        entry.timer = win.setTimeout(() => press(repeatDelay), delay);
      }
      press(initialDelay);
    }, buttonOptions);
    for (const type of ["pointerup", "pointercancel", "lostpointercapture", "pointerleave"]) {
      button.addEventListener(type, event => {
        const entry = held.get(lane);
        supp.handleRelease(
          type,
          event.pointerId,
          entry?.button === button && entry.pointer === event.pointerId,
          (clearAll, remember) => stop(lane, clearAll, remember),
        );
      }, buttonOptions);
    }
    // A click may still follow a captured pointerup. Skip just that click.
    supp.attachClickGuard(button);
  }

  return cancel;
}

// A momentary engine button is edge-triggered, never auto-repeated.
export function installThrust(button, send, active, options = {}) {
  if (!button?.setPointerCapture) return;
  const doc = button.ownerDocument;
  const win = doc.defaultView;
  const unsubscribe = new AbortController();
  const listenerOptions = {signal:unsubscribe.signal};
  const modeOption = options?.mode ?? "hold";
  let pointer = null, lastPointer = null, handled = false;
  function cancel(clearHandled = false, rememberPointer = false) {
    if (clearHandled) {
      handled = false;
      lastPointer = null;
    }
    if (pointer === null) return;
    const ended = pointer;
    pointer = null;
    lastPointer = rememberPointer && !clearHandled ? ended : null;
    delete button.dataset.held;
    send("thrust-off");
  }
  button.dataset.hold = "";
  button.addEventListener("pointerdown", event => {
    if (event.button !== 0) return;
    if (pointer !== null) { event.preventDefault(); return; }
    handled = false;
    lastPointer = null;
    if (resolveMode(modeOption) !== "hold") return;
    if (doc.hidden || !active()) return;
    try { button.setPointerCapture(event.pointerId); }
    catch { return; } // Keep click/keyboard toggle as the fallback.
    handled = true;
    pointer = event.pointerId;
    button.dataset.held = "";
    event.preventDefault();
    try {
      send("thrust-on");
    } catch (err) {
      handled = false;
      pointer = null;
      delete button.dataset.held;
      throw err;
    }
  }, listenerOptions);
  for (const type of ["pointerup", "pointercancel", "lostpointercapture", "pointerleave"]) {
    button.addEventListener(type, event => {
      const clearHandled = type === "pointercancel" || type === "pointerleave";
      if (event.pointerId === pointer) cancel(clearHandled, type === "lostpointercapture");
      else if (event.pointerId === lastPointer) {
        if (clearHandled) {
          handled = false;
          lastPointer = null;
        } else if (type === "pointerup") {
          lastPointer = null;
        }
      }
    }, listenerOptions);
  }
  button.addEventListener("click", event => {
    if (handled && event.detail > 0) {
      handled = false;
      lastPointer = null;
      event.stopImmediatePropagation();
    }
  }, {...listenerOptions,capture:true});
  for (const type of ["blur", "pagehide"]) win.addEventListener(type, () => cancel(true), {...listenerOptions,capture:true});
  doc.addEventListener("visibilitychange", () => { if (doc.hidden) cancel(true); }, {...listenerOptions,capture:true});
  return {cancel: () => cancel(true),destroy() { try { cancel(true); } finally { unsubscribe.abort(); } }};
}

// The Roc arena is 3000 × 2000. A full throw advances 36 world units per
// sample and partial throws allow fine adjustments. Combining keys happens
// before normalization, so a diagonal cannot cut through a gatepost.
export function steerVector(x,y,vertical=false) {
  if (vertical) [x,y]=[-y,x];
  const k=36/Math.max(1,Math.hypot(x,y));
  const dx=Math.trunc(k*x), dy=Math.trunc(k*y);
  return dx || dy ? {cap:"steer",dx,dy} : null;
}

// Initial delay and repeat period in 25 ms samples. Keep rotation and hard
// drop edge-triggered. Only these games accept repeated real-time commands.
const arcade = new Map([
  ["pacifism", {a:1,d:1,w:1,s:1}],
  ["bricks", {a:3,d:3}],
  ["paddle-ball", {w:3,s:3,i:3,k:3}],
  ["space-invaders", {a:3,d:3," ":6}],
  ["trio-drop", {a:4,d:4,s:3}],
]);
const opposite={a:"d",d:"a",w:"s",s:"w",i:"k",k:"i"};

function makeStick(pad,keys,signal) {
  const doc=pad.ownerDocument;
  const controls=doc.createElement("div");
  controls.className="flight-deck";
  const stick=doc.createElement("div");
  stick.className="thumbstick";
  stick.classList?.add("virtual-stick", "virtual-stick--analog");
  // Each direction has a real button as a keyboard and screen-reader
  // equivalent. Avoid presenting a second set of unlabelled controls.
  stick.setAttribute("aria-hidden","true");
  const knob=doc.createElement("span");
  knob.className="virtual-stick-knob";
  knob.setAttribute?.("aria-hidden","true");
  stick.append(knob);
  if (typeof doc.createElementNS === "function") {
    const ns = "http://www.w3.org/2000/svg";
    const chevrons = [
      ["n", "M2.5 8 L6 4 L9.5 8"],
      ["s", "M2.5 4 L6 8 L9.5 4"],
      ["w", "M8 2.5 L4 6 L8 9.5"],
      ["e", "M4 2.5 L8 6 L4 9.5"],
    ];
    for (const [dir, d] of chevrons) {
      const mark = doc.createElement("span");
      mark.className = "virtual-stick-mark";
      if (mark.dataset) mark.dataset.mark = dir;
      mark.setAttribute?.("aria-hidden", "true");
      const svg = doc.createElementNS(ns, "svg");
      svg.setAttribute("class", "virtual-stick-chevron");
      svg.setAttribute("viewBox", "0 0 12 12");
      svg.setAttribute("width", "12");
      svg.setAttribute("height", "12");
      svg.setAttribute("aria-hidden", "true");
      const path = doc.createElementNS(ns, "path");
      path.setAttribute("d", d);
      path.setAttribute("fill", "none");
      path.setAttribute("stroke", "currentColor");
      path.setAttribute("stroke-width", "2");
      path.setAttribute("stroke-linecap", "round");
      path.setAttribute("stroke-linejoin", "round");
      svg.appendChild(path);
      mark.append?.(svg);
      stick.append(mark);
    }
  }
  const arrows=doc.createElement("div");
  arrows.className="direction-pad";
  const moved=[];
  for (const [key,label] of [["w","Up"],["a","Left"],["s","Down"],["d","Right"]]) {
    const button=keys.get(key);
    if (!button) continue;
    moved.push(button);
    button.setAttribute("aria-label","Fly "+label);
    arrows.append(button);
  }
  controls.append(stick,arrows);
  pad.prepend(controls);
  stick.addEventListener("contextmenu",e=>e.preventDefault(),{signal});
  return {controls,stick,knob,moved};
}

const arcadeSticks = new Map([
  ["bricks", [{ mode: "2way-x", map: { w: "a", e: "d" }, className: "arcade-stick", labels: { w: "◀", e: "▶" } }]],
  ["space-invaders", [{ mode: "2way-x", map: { w: "a", e: "d" }, className: "arcade-stick", labels: { w: "◀", e: "▶" } }]],
  ["trio-drop", [{ mode: "2way-x", map: { w: "a", e: "d" }, className: "arcade-stick", labels: { w: "◀", e: "▶" } }]],
  ["paddle-ball", [
    { mode: "2way-y", map: { n: "w", s: "s" }, className: "arcade-stick arcade-stick-p1", labels: { n: "▲", s: "▼" } },
    { mode: "2way-y", map: { n: "i", s: "k" }, className: "arcade-stick arcade-stick-p2", labels: { n: "▲", s: "▼" } },
  ]],
]);

export function installArcade({id,pad,surface,encode,send,begin,active,response,vertical=()=>false}) {
  const repeat=arcade.get(id);
  if (!repeat) return;
  const doc=pad.ownerDocument, win=doc.defaultView;
  const keys=new Map([...pad.querySelectorAll("button[data-key]")].map(b=>[b.dataset.key,b]));
  const lifetime=new AbortController();
  const signal=lifetime.signal;
  let destroyed=false;
  const analog=id==="pacifism";
  const stickParts=analog ? makeStick(pad,keys,signal) : {};
  let flightDeck=stickParts.controls ?? null;
  const movedButtons=stickParts.moved ?? [];
  const {stick,knob}=stickParts;
  // Multiple sources may own the same key. Releasing a finger cannot
  // release the other finger or a keyboard direction held at the same time.
  const owners=new Map(), held=new Map();
  const vsticks=[];
  const clearCaptured=[];
  let stickBar=null;
  let pointer, pointerActive=false, x=0, y=0, timer;
  function resetStick() {
    pointer=undefined;
    pointerActive=false;
    x=y=0;
    if (stick) {
      delete stick.dataset.held;
      knob.style.transform="";
    }
    for (const entry of vsticks) {
      entry.activeKey=null;
      entry.ctrl.reset();
    }
  }
  function stop() {
    win.clearInterval(timer);
    timer=undefined;
  }
  function cancel() {
    stop();
    for (const key of held.keys()) {
      const btn=keys.get(key);
      if (btn) delete btn.dataset.held;
    }
    held.clear();
    owners.clear();
    for (const fn of clearCaptured) fn();
    resetStick();
  }
  function sample(repeated) {
    // Pacifism renders upright in portrait (retro.mjs rectPacifismArena),
    // so steering stays upright rather than applying a 90-degree rotation.
    const rotate = id === "pacifism" ? false : vertical();
    const vector=steerVector(x+Number(held.has("d"))-Number(held.has("a")),
      y+Number(held.has("s"))-Number(held.has("w")),rotate);
    if (vector) send(JSON.stringify(vector),repeated);
  }
  function pulse() {
    if (destroyed || !active() || doc.hidden || !pad.isConnected) return cancel();
    try {
      if (analog) return sample(true);
      for (const [key,delay] of held) {
        if (delay>1) held.set(key,delay-1);
        else {
          held.set(key,repeat[key]);
          if (!held.has(opposite[key])) send(key,true);
        }
      }
    } catch (err) {
      cancel();
      throw err;
    }
  }
  function start() {
    if (destroyed || timer!==undefined) return;
    if (analog) {
      try {
        sample(false);
      } catch (err) {
        resetStick();
        if (!held.size) stop();
        throw err;
      }
      if (destroyed || (!held.size && !pointerActive)) return;
    }
    timer=win.setInterval(pulse,25);
  }
  function press(source,key) {
    if (destroyed || owners.has(source) || doc.hidden || !begin()) return false;
    owners.set(source,key);
    if (held.has(key)) return true;
    const btn=keys.get(key);
    if (btn) btn.dataset.held="";
    held.set(key,id==="trio-drop" && key!=="s" ? 12 : repeat[key]);
    try {
      if (!analog && !held.has(opposite[key])) send(key,false);
      if (!destroyed && held.has(key)) start();
    } catch (err) {
      release(source);
      throw err;
    }
    return true;
  }
  function release(source) {
    const key=owners.get(source);
    if (!key) return;
    owners.delete(source);
    if ([...owners.values()].includes(key)) return;
    held.delete(key);
    const btn=keys.get(key);
    if (btn) delete btn.dataset.held;
    if (!held.size && !pointerActive) stop();
  }
  for (const [key,button] of keys) {
    if (!Object.hasOwn(repeat,key) || !button.setPointerCapture) continue;
    button.dataset.hold="";
    let captured=false;
    let capturedPointer=null;
    clearCaptured.push(()=>{ captured=false; capturedPointer=null; });
    button.addEventListener("pointerdown",e=>{
      if (destroyed || e.button!==0) return;
      captured=false;
      capturedPointer=null;
      try { button.setPointerCapture(e.pointerId); } catch { return; }
      if (!press(e.pointerId,key)) return;
      captured=true;
      capturedPointer=e.pointerId;
      e.preventDefault();
      surface.focus({preventScroll:true});
    },{signal});
    for (const type of ["pointerup","pointercancel","lostpointercapture"]) {
      button.addEventListener(type,e=>{
        const matches=e.pointerId===undefined || e.pointerId===capturedPointer;
        if (type==="pointercancel" && matches) {
          captured=false;
          capturedPointer=null;
        } else if (type==="lostpointercapture" && matches && owners.has(e.pointerId)) {
          captured=false;
          capturedPointer=null;
        }
        release(e.pointerId);
      },{signal});
    }
    button.addEventListener("click",e=>{
      if (destroyed) return;
      // Keyboard activation and a failed pointer capture still click.
      if (captured && e.detail>0) {
        captured=false;
        capturedPointer=null;
        e.stopImmediatePropagation();
      } else if (analog && vertical()) {
        // Screen-reader activation and capture fallback must fly in the
        // same on-screen direction as a pointer press.
        e.stopImmediatePropagation();
        if (press("click",key)) release("click");
      }
    },{capture:true,signal});
  }
  if (stick) {
    function aim(e) {
      if (destroyed || !pointerActive || (e.pointerId ?? 0)!==pointer) return;
      const rect=stick.getBoundingClientRect();
      if (!rect || !Number.isFinite(rect.width) || rect.width<=0 ||
          !Number.isFinite(rect.height) || rect.height<=0 ||
          !Number.isFinite(rect.left) || !Number.isFinite(rect.top) ||
          !Number.isFinite(e.clientX) || !Number.isFinite(e.clientY)) {
        x=0;
        y=0;
        knob.style.transform="";
        return;
      }
      const dx=e.clientX-rect.left-rect.width/2, dy=e.clientY-rect.top-rect.height/2;
      const range=rect.width*0.33, distance=Math.hypot(dx,dy);
      const travel=Math.min(1,distance/range);
      const deadzone=0.08;
      const normal=Math.max(0,(travel-deadzone)/(1-deadzone));
      const curve=response?.();
      // Tighter deadzone with smooth radial sensitivity curve; diagonal
      // normalization and 36-unit cap stay enforced in steerVector.
      const smooth=normal*normal*(3-2*normal);
      const amount=curve==="fine" ? normal*normal : curve==="fast" ? Math.sqrt(normal) : smooth;
      const scale=amount/(distance || 1);
      x=scale*dx;
      y=scale*dy;
      knob.style.transform="translate("+(x*range)+"px,"+(y*range)+"px)";
      if ((x || y) && timer===undefined && begin()) start();
    }
    stick.addEventListener("pointerdown",e=>{
      if (destroyed || e.button!==0 || pointerActive || doc.hidden) return;
      const pid=e.pointerId ?? 0;
      try { stick.setPointerCapture(e.pointerId); } catch { return; }
      e.preventDefault();
      pointerActive=true;
      pointer=pid;
      stick.dataset.held="";
      surface.focus({preventScroll:true});
      aim(e);
    },{signal});
    stick.addEventListener("pointermove",aim,{signal});
    stick.addEventListener("touchstart",e=>{
      if (pointerActive && e.cancelable) e.preventDefault();
    },{passive:false,signal});
    for (const type of ["pointerup","pointercancel","lostpointercapture"]) {
      stick.addEventListener(type,e=>{
        if (!pointerActive || (e.pointerId ?? 0)!==pointer) return;
        resetStick();
        if (!held.size) stop();
      },{signal});
    }
  }
  if (!analog && arcadeSticks.has(id) && typeof doc?.createElement === "function" && typeof pad?.prepend === "function") {
    stickBar = doc.createElement("div");
    stickBar.className = "arcade-stick-bar";
    const specs = arcadeSticks.get(id);
    for (let idx = 0; idx < specs.length; idx += 1) {
      const spec = specs[idx];
      const source = `arcade-stick-${idx}`;
      const entry = { activeKey: null, ctrl: null };
      entry.ctrl = createVirtualStick({
        container: stickBar,
        mode: spec.mode,
        labels: spec.labels,
        className: spec.className,
        repeatConfig: () => getStickRepeatConfig(),
        initialDelayMs: () => getStickRepeatConfig().initialDelayMs,
        repeatMs: state => computeRepeatMs(state, getStickRepeatConfig()),
        active: () => !destroyed && !doc.hidden && Boolean(active() || begin()),
        onChange(state) {
          if (destroyed) return;
          const nextKey = state.sector ? spec.map[state.sector] : null;
          if (nextKey === entry.activeKey) return;
          if (entry.activeKey) {
            release(source);
            entry.activeKey = null;
          }
          if (nextKey && keys.has(nextKey)) {
            if (press(source, nextKey)) {
              entry.activeKey = nextKey;
              surface?.focus?.({ preventScroll: true });
            }
          }
        },
      });
      vsticks.push(entry);
    }
    pad.prepend(stickBar);
  }
  win.addEventListener("keydown",e=>{
    if (destroyed || e.defaultPrevented || e.isComposing || e.metaKey || e.altKey || e.ctrlKey ||
        (e.target!==surface && e.target!==doc.body) || doc.querySelector("dialog[open]")) return;
    const key=encode(e.key.length===1 ? e.key.toLowerCase() : e.key);
    if (!Object.hasOwn(repeat,key)) return;
    if (e.repeat || press(e.code || e.key,key)) e.preventDefault();
  },{capture:true,signal});
  win.addEventListener("keyup",e=>release(e.code || e.key),{signal});
  win.addEventListener("blur",cancel,{signal});
  win.addEventListener("pagehide",cancel,{signal});
  doc.addEventListener("visibilitychange",cancel,{signal});
  return {
    cancel,
    destroy(){
      destroyed=true;
      cancel();
      lifetime.abort();
      for (const entry of vsticks) entry.ctrl.destroy();
      vsticks.length = 0;
      stickBar?.remove?.();
      stickBar = null;
      if (flightDeck) {
        for (const button of movedButtons) {
          if (typeof pad.append === "function") pad.append(button);
        }
        flightDeck.remove?.();
        flightDeck = null;
      }
    },
  };
}
