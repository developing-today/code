// Default button controls for keyboard-centric games.
//
// Hand-built touch screens (touch/), command pads (commands.mjs) and the
// per-game button lists in player.mjs cover the games someone adapted by
// hand. Every other game used to get no buttons at all unless it rendered
// as a "screen", which left most of the arcade keyboard-only. This module
// is the shared default: any unadapted game gets a labelled deck — a
// directional pad, Confirm, Action and Back — plus buttons for the actions
// the game itself declares in its own text ("Type 'inv' to close",
// "[R]etry", "Press F to fire"). Buttons send exactly the tokens the
// keyboard sends, so the guest cannot tell them apart and keyboard play
// keeps working unchanged.
//
// Text stays a complement, not a replacement: text-centric games keep (or
// regain) their command box, and every game can pop out a Quake-style
// terminal — a draggable console with its own input — and park it where it
// fits. Deck position (below the playfield by default, or above it) and
// terminal position are remembered in localStorage.

import { DEFAULT_NAV_KEYS, getHoldMode, HOLD_MODE_KEY, HOLD_MODES, installHold, setHoldMode } from "./hold.mjs";

export { DEFAULT_NAV_KEYS, getHoldMode, HOLD_MODE_KEY, HOLD_MODES, setHoldMode };

export const DECK_POSITION_KEY = "id-player-deck-position";
export const TERMINAL_POSITION_KEY = "id-player-terminal-position";
export const DEFAULT_TERMINAL_SIZE = Object.freeze({ width: 360, height: 240 });

const NAV = [
  ["ArrowUp", "↑", "Up"],
  ["ArrowLeft", "←", "Left"],
  ["ArrowDown", "↓", "Down"],
  ["ArrowRight", "→", "Right"],
];
const CORE = [
  ["Enter", "Confirm", "Confirm"],
  [" ", "Action", "Action (Space)"],
  ["Escape", "Back", "Back (Escape)"],
];
const RESERVED = new Set([...NAV, ...CORE].map(([key]) => key.toLowerCase()));

/**
 * Actions a game declares in its own text or hint, as [token, label] pairs.
 * Quoted commands ("Type 'inv' to close", 'enter "roll"'), bracketed keys
 * ("[R]etry", "[F]ire") and press-key phrasing ("Press F to fire",
 * "Space waits") become buttons; anything already on the deck is skipped.
 */
export function declaredActions(text, limit = 8) {
  const found = new Map();
  const add = (token, label) => {
    const key = String(token).trim();
    if (!key || key.length > 24 || RESERVED.has(key.toLowerCase())) return;
    if (!/^[a-z0-9][a-z0-9 _/-]*$/i.test(key)) return;
    if (!found.has(key.toLowerCase())) found.set(key.toLowerCase(), [key, label || key]);
  };
  const body = String(text ?? "");
  for (const [, token] of body.matchAll(/(?:type|enter|press|use)\s+['"`]([a-z][a-z0-9 _/-]{0,23})['"`]/gi)) add(token);
  for (const [, key, rest] of body.matchAll(/\[([a-z0-9])\]([a-z]{2,})/gi)) add(key.toLowerCase(), (key + rest).replace(/^./, c => c.toUpperCase()));
  for (const [, key, verb] of body.matchAll(/\bpress\s+([a-z0-9])\s+to\s+([a-z]+)/gi)) add(key.toLowerCase(), verb.replace(/^./, c => c.toUpperCase()));
  for (const [, token] of body.matchAll(/\b(reset|restart|retry|undo|pause|quit|help|commands)\b/gi)) add(token.toLowerCase(), token.replace(/^./, c => c.toUpperCase()));
  return [...found.values()].slice(0, limit);
}

/**
 * The default deck for one game, or null when the game already has its own
 * controls (touch screen, command pad, button list, club board, form UI)
 * or is a dedicated utility. `kind` is the painted surface kind; semantic
 * surfaces already carry real form controls.
 */
export function defaultDeck({ adapted = false, kind = "text", utility = false, text = "" } = {}) {
  if (adapted || utility || kind === "semantic") return null;
  const declared = declaredActions(text);
  const keys = [
    ...NAV.map(([key, label, name]) => ({ key, label, name, group: "nav", repeat: true })),
    ...CORE.map(([key, label, name]) => ({ key, label, name, group: "core", repeat: false })),
    ...declared.map(([key, label]) => ({ key, label, name: label, group: "declared", repeat: false })),
  ];
  return { keys, declared: declared.map(([key]) => key), textBox: true, terminal: true, holdModeKey: HOLD_MODE_KEY };
}

/**
 * Install canonical hold-to-repeat behavior from hold.mjs onto directional
 * buttons inside a default deck pad, honoring HOLD_MODE_KEY ("hold" / "tap").
 */
export function installDefaultHold(pad, send, active = () => true, options = {}) {
  return installHold(pad, "__default_deck__", send, active, {
    ...options,
    defaultDeck: true,
    directSend: options.directSend ?? true,
    keys: options.keys ?? DEFAULT_NAV_KEYS,
  });
}

/** Text-centric games auto-provide their command box alongside the deck. */
export function textBoxWanted({ kind = "text", text = "", deck = null } = {}) {
  if (!deck) return false;
  return kind === "text" || /\b(type|enter|command)\b/i.test(String(text));
}

export function deckPosition(stored) {
  return stored === "top" ? "top" : "bottom";
}

export function clampTerminalPosition(
  pos,
  view = { width: 1024, height: 768 },
  size = DEFAULT_TERMINAL_SIZE,
) {
  const vw = Number.isFinite(view?.width) ? Math.max(0, view.width) : 1024;
  const vh = Number.isFinite(view?.height) ? Math.max(0, view.height) : 768;
  const rawW = Number.isFinite(size?.width) ? Math.max(0, size.width) : DEFAULT_TERMINAL_SIZE.width;
  const rawH = Number.isFinite(size?.height) ? Math.max(0, size.height) : DEFAULT_TERMINAL_SIZE.height;
  const w = Math.min(rawW, vw);
  const h = Math.min(rawH, vh);
  const maxX = Math.max(0, vw - w);
  const maxY = Math.max(0, vh - h);
  const rawX = Number.isFinite(pos?.x) ? pos.x : Math.max(0, Math.min(maxX, vw - w - 16));
  const rawY = Number.isFinite(pos?.y) ? pos.y : Math.max(0, Math.min(maxY, 16));
  const x = Math.min(Math.max(0, Math.round(rawX)), Math.floor(maxX));
  const y = Math.min(Math.max(0, Math.round(rawY)), Math.floor(maxY));
  return { x: x === 0 ? 0 : x, y: y === 0 ? 0 : y };
}

export function parseTerminalPosition(raw) {
  try {
    const pos = JSON.parse(raw);
    return Number.isFinite(pos?.x) && Number.isFinite(pos?.y) ? { x: pos.x, y: pos.y } : null;
  } catch { return null; }
}

const store = {
  get(key) { try { return localStorage.getItem(key); } catch { return null; } },
  set(key, value) { try { localStorage.setItem(key, value); } catch {} },
};

/**
 * Quake-style pop-out terminal: a draggable console any game can open.
 * `send(command)` delivers a typed command through the player's normal
 * input path; `view()` returns the game's current text for the log.
 * Position is remembered across games and sessions, re-clamped on resize,
 * closed with Escape, and restores focus to the opener button on close.
 */
export function createTerminal({ send, view = () => "", title = "Terminal", opener = null } = {}) {
  const doc = typeof document !== "undefined" ? document : null;
  const win = doc?.defaultView ?? (typeof window !== "undefined" ? window : null);
  const panel = doc.createElement("section");
  panel.className = "quake-terminal";
  panel.hidden = true;
  panel.setAttribute("role", "dialog");
  panel.setAttribute("aria-label", title + " console");
  const bar = doc.createElement("div");
  bar.className = "quake-bar";
  const heading = doc.createElement("strong");
  heading.textContent = title;
  const close = doc.createElement("button");
  close.type = "button";
  close.textContent = "Close";
  close.setAttribute("aria-label", "Close terminal");
  bar.append(heading, close);
  const log = doc.createElement("pre");
  log.className = "quake-log";
  log.setAttribute("aria-live", "polite");
  const form = doc.createElement("form");
  form.className = "quake-form";
  const input = doc.createElement("input");
  input.setAttribute("aria-label", "Terminal command");
  input.placeholder = "Type a command";
  input.autocomplete = "off";
  input.spellcheck = false;
  const go = doc.createElement("button");
  go.type = "submit";
  go.textContent = "Send";
  form.append(input, go);
  panel.append(bar, log, form);
  doc.body.append(panel);

  const getViewport = () => {
    const vv = win?.visualViewport;
    const width = Number.isFinite(vv?.width) && vv.width > 0
      ? vv.width
      : (Number.isFinite(win?.innerWidth) && win.innerWidth > 0 ? win.innerWidth : 1024);
    const height = Number.isFinite(vv?.height) && vv.height > 0
      ? vv.height
      : (Number.isFinite(win?.innerHeight) && win.innerHeight > 0 ? win.innerHeight : 768);
    return { width, height };
  };
  const getPanelSize = () => {
    const rect = panel.getBoundingClientRect?.();
    const width = rect?.width > 0 ? rect.width : (panel.offsetWidth > 0 ? panel.offsetWidth : DEFAULT_TERMINAL_SIZE.width);
    const height = rect?.height > 0 ? rect.height : (panel.offsetHeight > 0 ? panel.offsetHeight : DEFAULT_TERMINAL_SIZE.height);
    return { width, height };
  };
  let lastPos = parseTerminalPosition(store.get(TERMINAL_POSITION_KEY));
  const place = pos => {
    const at = clampTerminalPosition(pos, getViewport(), getPanelSize());
    panel.style.left = at.x + "px";
    panel.style.top = at.y + "px";
    lastPos = at;
    return at;
  };
  place(lastPos);

  let drag = null;
  bar.addEventListener("pointerdown", event => {
    if (event.target === close || event.button > 0) return;
    const rect = panel.getBoundingClientRect();
    drag = { dx: event.clientX - rect.left, dy: event.clientY - rect.top };
    bar.setPointerCapture?.(event.pointerId);
  });
  bar.addEventListener("pointermove", event => {
    if (drag) place({ x: event.clientX - drag.dx, y: event.clientY - drag.dy });
  });
  const drop = () => {
    if (!drag) return;
    drag = null;
    const rect = panel.getBoundingClientRect();
    const at = place({ x: rect.left, y: rect.top });
    store.set(TERMINAL_POSITION_KEY, JSON.stringify(at));
  };
  bar.addEventListener("pointerup", drop);
  bar.addEventListener("pointercancel", drop);

  const lines = [];
  const show = () => { log.textContent = lines.slice(-40).join("\n"); log.scrollTop = log.scrollHeight; };
  form.addEventListener("submit", event => {
    event.preventDefault();
    const command = input.value.trim();
    if (!command) return;
    input.value = "";
    lines.push("> " + command);
    send(command);
    const text = String(view() ?? "").trim();
    if (text) lines.push(text.split("\n").slice(-6).join("\n"));
    show();
  });

  let openListenersActive = false;
  let lastOpener = opener;
  const onResize = () => {
    if (!panel.hidden) place(lastPos ?? parseTerminalPosition(store.get(TERMINAL_POSITION_KEY)));
  };
  const onKeydown = event => {
    if (panel.hidden || event.key !== "Escape" || event.defaultPrevented) return;
    const dlg = typeof event.target?.closest === "function"
      ? event.target.closest("dialog[open]")
      : null;
    if (dlg && !panel.contains(dlg)) return;
    event.preventDefault();
    event.stopPropagation();
    toggle(false);
  };
  const attachOpenListeners = () => {
    if (openListenersActive) return;
    openListenersActive = true;
    win?.addEventListener?.("resize", onResize);
    win?.visualViewport?.addEventListener?.("resize", onResize);
    panel.addEventListener("keydown", onKeydown);
    doc?.addEventListener?.("keydown", onKeydown, true);
  };
  const detachOpenListeners = () => {
    if (!openListenersActive) return;
    openListenersActive = false;
    win?.removeEventListener?.("resize", onResize);
    win?.visualViewport?.removeEventListener?.("resize", onResize);
    panel.removeEventListener("keydown", onKeydown);
    doc?.removeEventListener?.("keydown", onKeydown, true);
  };

  const toggle = (open = panel.hidden) => {
    const wasOpen = !panel.hidden;
    if (open && !wasOpen) {
      const activeEl = doc?.activeElement;
      if (opener && opener.isConnected) lastOpener = opener;
      else if (activeEl && activeEl !== doc?.body && activeEl !== panel && !panel.contains(activeEl)) {
        lastOpener = activeEl;
      }
    }
    panel.hidden = !open;
    if (open) {
      attachOpenListeners();
      place(parseTerminalPosition(store.get(TERMINAL_POSITION_KEY)) ?? lastPos);
      input.focus?.({ preventScroll: true });
    } else {
      drag = null;
      detachOpenListeners();
      if (wasOpen) {
        const target = opener && opener.isConnected ? opener : lastOpener;
        if (target && target !== doc?.body && target.isConnected && typeof target.focus === "function") {
          target.focus({ preventScroll: true });
        }
        lastOpener = opener;
      }
    }
    return open;
  };
  close.onclick = () => toggle(false);
  return {
    toggle,
    panel,
    get open() { return !panel.hidden; },
    destroy() {
      drag = null;
      detachOpenListeners();
      panel.remove();
    },
  };
}
