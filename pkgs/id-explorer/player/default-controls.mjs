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
import { getPadStyle, PAD_STYLE_KEY, setPadStyle } from "./virtual-stick.mjs";

export { DEFAULT_NAV_KEYS, getHoldMode, getPadStyle, HOLD_MODE_KEY, HOLD_MODES, PAD_STYLE_KEY, setHoldMode, setPadStyle };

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
  return {
    keys,
    declared: declared.map(([key]) => key),
    textBox: true,
    terminal: true,
    holdModeKey: HOLD_MODE_KEY,
    padStyleKey: PAD_STYLE_KEY,
    stickMode: "4way",
  };
}

const DIRECTIONAL_DECK_EXCLUSIONS = new Set([
  "abyss-ledger",
  "pacifism",
  "asteroids",
  "bricks",
  "paddle-ball",
  "space-invaders",
  "trio-drop",
  "light-trails",
  "loomdeep",
  "chip8",
  "basalt-borough",
  "rhythm-lanes",
  "dockyard-dash",
  "lantern-karts",
  "crank-castle",
  "slipstream-sleds",
]);

/**
 * Classify a set of button entries `[{ key, label }]` into a directional
 * joystick/D-pad specification (`4way` or `2way-x`), or `null` when the
 * pad should keep its flat/split layout.
 */
export function classifyDirectionalDeck(
  entries,
  { id = "", holdCapable = false, isDefaultDeck = false } = {},
) {
  if (!Array.isArray(entries) || entries.length === 0) return null;
  if (id && DIRECTIONAL_DECK_EXCLUSIONS.has(id)) return null;

  const byKey = new Map();
  for (const entry of entries) {
    const key = typeof entry?.key === "string" ? entry.key : "";
    if (!key || byKey.has(key)) continue;
    byKey.set(key, String(entry?.label ?? "").trim());
  }

  if (
    byKey.has("ArrowUp") &&
    byKey.has("ArrowLeft") &&
    byKey.has("ArrowDown") &&
    byKey.has("ArrowRight")
  ) {
    return {
      mode: "4way",
      map: { n: "ArrowUp", w: "ArrowLeft", s: "ArrowDown", e: "ArrowRight" },
      dirKeys: ["ArrowUp", "ArrowLeft", "ArrowDown", "ArrowRight"],
    };
  }

  if (
    byKey.has("w") &&
    byKey.has("a") &&
    byKey.has("s") &&
    byKey.has("d") &&
    /^(↑|up|north|tilt up)$/i.test(byKey.get("w")) &&
    /^(↓|down|south|tilt down)$/i.test(byKey.get("s"))
  ) {
    return {
      mode: "4way",
      map: { n: "w", w: "a", s: "s", e: "d" },
      dirKeys: ["w", "a", "s", "d"],
    };
  }

  if (
    byKey.has("u") &&
    byKey.has("l") &&
    byKey.has("d") &&
    byKey.has("r") &&
    id === "sokoban"
  ) {
    return {
      mode: "4way",
      map: { n: "u", w: "l", s: "d", e: "r" },
      dirKeys: ["u", "l", "d", "r"],
    };
  }

  if (
    byKey.has("h") &&
    byKey.has("j") &&
    byKey.has("k") &&
    byKey.has("l")
  ) {
    return {
      mode: "4way",
      map: { n: "k", w: "h", s: "j", e: "l" },
      dirKeys: ["k", "h", "j", "l"],
    };
  }

  if (
    byKey.has("walk-n") &&
    byKey.has("walk-w") &&
    byKey.has("walk-s") &&
    byKey.has("walk-e")
  ) {
    return {
      mode: "4way",
      map: { n: "w", w: "a", s: "s", e: "d" },
      dirKeys: ["walk-n", "walk-w", "walk-s", "walk-e"],
    };
  }

  if (
    (holdCapable || isDefaultDeck) &&
    byKey.has("a") &&
    byKey.has("d") &&
    /^(←|left|west|tilt left|lane left|previous)$/i.test(byKey.get("a")) &&
    /^(→|right|east|tilt right|lane right|next)$/i.test(byKey.get("d"))
  ) {
    return {
      mode: "2way-x",
      map: { w: "a", e: "d" },
      dirKeys: ["a", "d"],
    };
  }

  return null;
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

/**
 * Compose a lifecycle cancellation callback for a default-deck pad so game-over,
 * pause, modal, seat-change, and rebuild paths cancel both `installDefaultHold`
 * repeats and any paired virtual stick or arcade controls.
 */
export function composeDeckCancelHold(cancelDeckHold, virtualStick = null, arcadeControls = null) {
  const cancel = () => {
    try { arcadeControls?.cancel?.(); } catch {}
    try { cancelDeckHold?.(); } catch {}
    try { virtualStick?.reset?.(); } catch {}
  };
  cancel.destroy = () => {
    try { arcadeControls?.destroy?.(); } catch {}
    try { cancelDeckHold?.destroy?.(); } catch {}
    try { virtualStick?.destroy?.(); } catch {}
  };
  return cancel;
}

function buildKeyLabelMap(availableKeys) {
  const labels = new Map();
  if (!availableKeys) return labels;
  try {
    for (const item of availableKeys) {
      if (typeof item === "string") continue;
      if (Array.isArray(item) && typeof item[0] === "string" && typeof item[1] === "string") {
        const key = item[0].trim().toLowerCase();
        const label = item[1].trim();
        if (key && label) labels.set(key, label);
      } else if (item && typeof item === "object" && typeof item.key === "string" && typeof item.label === "string") {
        const key = item.key.trim().toLowerCase();
        const label = item.label.trim();
        if (key && label) labels.set(key, label);
      }
    }
  } catch {
    // Non-iterable or malformed availableKeys simply leaves default labels.
  }
  return labels;
}

/**
 * Normalize raw keyboard-centric control hints into touch-friendly phrasing
 * when on-screen touch controls are active, leaving desktop hints intact.
 *
 * Pure and idempotent: safe for null/undefined/non-string input, preserves
 * non-hint prose, and never emits broken punctuation or "undefined"/"null".
 */
function stripKeyboardParentheticals(text) {
  let out = "";
  let i = 0;
  const re = /\(Keyboard:/gi;
  while (i < text.length) {
    re.lastIndex = i;
    const m = re.exec(text);
    if (!m) {
      out += text.slice(i);
      break;
    }
    let start = m.index;
    while (start > i && (text[start - 1] === " " || text[start - 1] === "\t")) start--;
    out += text.slice(i, start);
    let end = m.index + m[0].length;
    let depth = 1;
    while (end < text.length && depth > 0) {
      const ch = text[end++];
      if (ch === "(") depth++;
      else if (ch === ")") depth--;
    }
    // Consume a single trailing period (not an ellipsis like "...").
    if (text[end] === "." && text[end + 1] !== ".") end++;
    i = end;
  }
  return out;
}

export function normalizeControlsHint(text, { touch = false, availableKeys = null } = {}) {
  if (typeof text !== "string") return "";
  if (!touch) return text;
  if (!text.trim()) return "";

  const labels = buildKeyLabelMap(availableKeys);
  const labelFor = (key, fallback) => labels.get(String(key).toLowerCase()) || fallback;

  const rules = [
    [/\s*B auto is for practice in the terminal\.?/gi, ""],
    [/\bX starts the engine and X again cuts it\b/gi, () => `Hold or tap ${labelFor("x", "Engine")} to climb; release or tap again to fall`],
    [/\bX toggles the engine\b/gi, () => `Tap ${labelFor("x", "Engine")} to toggle thrust`],
    [/\[X engine\]/gi, () => `[${labelFor("x", "Engine")}]`],
    [/\[V level\]/gi, () => `[${labelFor("v", "Level")}]`],
    [/\[V skill\]/gi, () => `[${labelFor("v", "Skill")}]`],
    [/\bWASD steers A\b/gi, "Left buttons steer A"],
    [/\bIJKL steers B\b/gi, "Right buttons steer B"],
    [/\bUse W\/S for the left paddle and I\/K for the right\b/gi, "Use the left buttons for the left paddle and the right buttons for the right"],
    [/\bUse WASD to\b/gi, "Use the directional buttons to"],
    [/\bUse arrow keys to\b/gi, "Use the arrow buttons to"],
    [/\bArrow keys (move|steer)\b/gi, (_, verb) => `Arrow buttons ${verb}`],
    [/\bWASD (moves|steers)\b/gi, (_, verb) => `Directional buttons ${verb}`],
    [/\bA\/D move,\s*W rotates,\s*S descends and X drops\b/gi, () => `Tap Left/Right to move, ${labelFor("w", "Rotate")} to turn, ${labelFor("s", "Down")} to descend, and ${labelFor("x", "Drop")} to drop`],
    [/\bQ\/E shift\b/gi, () => `Tap ${labelFor("q", "Q")}/${labelFor("e", "E")} to shift`],
    [/\bA\/D steer\+go\b/gi, "Left/Right steer and go"],
    [/\bA\/D steer\b/gi, "Tap Left/Right to steer"],
    [/\bA\/D move\b/gi, "Tap Left/Right to move"],
    [/\bW rotates\b/gi, () => `Tap ${labelFor("w", "Rotate")} to turn`],
    [/\bS descends\b/gi, () => `Tap ${labelFor("s", "Down")} to descend`],
    [/\bX drops\b/gi, () => `Tap ${labelFor("x", "Drop")} to drop`],
    [/\bW go\b/gi, () => `${labelFor("w", "Go")} to accelerate`],
    [/\bS brake\b/gi, () => `${labelFor("s", "Brake")} to slow down`],
    [/\bX boost\b/gi, () => `${labelFor("x", "Boost")} for speed`],
    [/\bX engine\b/gi, () => `Tap ${labelFor("x", "Engine")}`],
    [/\bV (level|skill) before play\b/gi, (_, kind) => `Choose ${labelFor("v", kind[0].toUpperCase() + kind.slice(1).toLowerCase())} before play`],
    [/\bPress Enter to ([a-z]+)\b/gi, (_, verb) => {
      const lbl = labelFor("enter", "Confirm");
      return lbl.toLowerCase() === verb.toLowerCase() ? `Tap ${lbl}` : `Tap ${lbl} to ${verb}`;
    }],
    [/\bPress Enter\b/gi, "Tap the button"],
    [/\bPress Space to ([a-z]+)\b/gi, (_, verb) => `Tap ${labelFor(" ", "Action")} to ${verb}`],
    [/\bPress ([A-Z0-9]) to ([a-z]+)\b/gi, (_, key, verb) => `Tap ${labelFor(key, key.toUpperCase())} to ${verb}`],
  ];

  // Single-pass unified alternation prevents later rules from rewriting custom availableKeys labels.
  const compiled = [];
  let nextGroup = 1;
  for (const [re, replacement] of rules) {
    const captureCount = new RegExp(`${re.source}|`).exec("").length - 1;
    compiled.push({ start: nextGroup, count: captureCount, replacement });
    nextGroup += 1 + captureCount;
  }
  const combinedRe = new RegExp(rules.map(([re]) => `(${re.source})`).join("|"), "gi");

  let out = stripKeyboardParentheticals(text).replace(combinedRe, (...args) => {
    const match = args[0];
    const offset = args[args.length - 2];
    const src = args[args.length - 1];
    for (const rule of compiled) {
      if (args[rule.start] === undefined) continue;
      const subArgs = [match, ...args.slice(rule.start + 1, rule.start + 1 + rule.count)];
      const result = typeof rule.replacement === "function"
        ? rule.replacement(...subArgs)
        : rule.replacement;
      if (result === "") return "";
      const before = src.slice(0, offset);
      const after = src.slice(offset + match.length);
      if (/^Tap\s+/i.test(result) && /\bTap\s+$/i.test(before)) return match;
      const suffixMatch = result.match(/(\s+(?:to\s+(?:climb; release or tap again to fall|toggle thrust|accelerate|slow down|shift|move|steer|turn|descend|drop|[a-z]+)|for\s+speed))$/i);
      if (suffixMatch && after.toLowerCase().startsWith(suffixMatch[1].toLowerCase())) {
        return match;
      }
      return result;
    }
    return match;
  });

  // Clean line-by-line while preserving deliberate newlines and double-space columns.
  out = out
    .split("\n")
    .map(line => line
      .replace(/[ \t]{3,}/g, "  ")
      .replace(/\s+([,.;:!?])/g, "$1")
      .replace(/([,;:!?])(?:\s*[,.;:!?])+/g, "$1")
      .replace(/^\s*[,;:]\s*/, "")
      .replace(/[,;:]\s*$/, "")
      .trim())
    .filter((line, i, arr) => line.length > 0 || (i > 0 && i < arr.length - 1))
    .join("\n")
    .trim();

  return out || "Tap the controls below to play.";
}

/**
 * Re-parse declared actions from a fresh paint. Games declare actions
 * mid-game ("Press F to fire" only after picking up the blaster), so the
 * deck diffs the new declaration set against the one it is showing.
 * `taken` holds keys already on the deck outside the declared group.
 */
export function declaredDeckUpdate(current, text, taken = []) {
  const skip = new Set([...taken].map(key => String(key).toLowerCase()));
  const declared = declaredActions(text).filter(([key]) => !skip.has(key.toLowerCase()));
  const keys = declared.map(([key]) => key);
  const changed = keys.length !== current.length || keys.some((key, i) => key !== current[i]);
  return { changed, declared, keys };
}

/**
 * Full terminal transcript: every command typed and every distinct game
 * view, in order, capped so a long session cannot grow without bound.
 * Consecutive identical views collapse; trims are named in the text.
 */
export function createTranscript(limit = 1000) {
  const cap = Number.isFinite(limit) && limit >= 0 ? Math.floor(limit) : 1000;
  const entries = [];
  let trimmed = 0;
  const push = entry => {
    entries.push(entry);
    while (entries.length > cap) { entries.shift(); trimmed++; }
  };
  return {
    command(text) {
      const command = String(text ?? "").trim();
      if (command) push({ kind: "command", text: command });
      return Boolean(command);
    },
    view(text) {
      const view = String(text ?? "").trim();
      if (!view) return false;
      const last = entries[entries.length - 1];
      if (last?.kind === "view" && last.text === view) return false;
      push({ kind: "view", text: view });
      return true;
    },
    clear() { entries.length = 0; trimmed = 0; },
    get size() { return entries.length; },
    text() {
      const head = trimmed ? [`… ${trimmed} earlier ${trimmed === 1 ? "entry" : "entries"} trimmed …`] : [];
      return [...head, ...entries.map(({ kind, text }) => kind === "command" ? "> " + text : text)].join("\n");
    },
  };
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
  const copy = doc.createElement("button");
  copy.type = "button";
  copy.textContent = "Copy";
  copy.setAttribute("aria-label", "Copy the full terminal transcript");
  const clear = doc.createElement("button");
  clear.type = "button";
  clear.textContent = "Clear";
  clear.setAttribute("aria-label", "Clear the terminal transcript");
  const close = doc.createElement("button");
  close.type = "button";
  close.textContent = "Close";
  close.setAttribute("aria-label", "Close terminal");
  bar.append(heading, copy, clear, close);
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
  const onDragMove = event => {
    if (!drag) return;
    const pid = event.pointerId ?? 0;
    if (pid !== drag.id) return;
    place({ x: event.clientX - drag.dx, y: event.clientY - drag.dy });
  };
  const detachDragListeners = () => {
    win?.removeEventListener?.("pointermove", onDragMove);
    win?.removeEventListener?.("pointerup", onDragEnd);
    win?.removeEventListener?.("pointercancel", onDragEnd);
    win?.removeEventListener?.("blur", onDragCancel);
    win?.removeEventListener?.("pagehide", onDragCancel);
    doc?.removeEventListener?.("visibilitychange", onDragVisibility);
  };
  const drop = (persist = true) => {
    if (!drag) return;
    const pid = drag.id;
    drag = null;
    detachDragListeners();
    try { bar.releasePointerCapture?.(pid); } catch {}
    if (persist) {
      const rect = panel.getBoundingClientRect();
      const at = place({ x: rect.left, y: rect.top });
      store.set(TERMINAL_POSITION_KEY, JSON.stringify(at));
    }
  };
  const onDragEnd = event => {
    if (!drag) return;
    if (event && event.pointerId !== undefined && event.pointerId !== drag.id) return;
    drop(true);
  };
  const onDragCancel = () => drop(true);
  const onDragVisibility = () => { if (doc?.hidden) drop(true); };
  bar.addEventListener("pointerdown", event => {
    if (drag || event.target.closest?.("button") || event.button > 0) return;
    const rect = panel.getBoundingClientRect();
    const pid = event.pointerId ?? 0;
    drag = { id: pid, dx: event.clientX - rect.left, dy: event.clientY - rect.top };
    win?.addEventListener?.("pointermove", onDragMove);
    win?.addEventListener?.("pointerup", onDragEnd);
    win?.addEventListener?.("pointercancel", onDragEnd);
    win?.addEventListener?.("blur", onDragCancel);
    win?.addEventListener?.("pagehide", onDragCancel);
    doc?.addEventListener?.("visibilitychange", onDragVisibility);
    try { bar.setPointerCapture?.(pid); } catch {}
  });
  bar.addEventListener("pointermove", onDragMove);
  bar.addEventListener("pointerup", onDragEnd);
  bar.addEventListener("pointercancel", onDragEnd);
  bar.addEventListener("lostpointercapture", onDragEnd);

  // Full transcript, not a view tail: commands, whole responses, and
  // every distinct painted view (via note()), copyable and capped.
  const transcript = createTranscript();
  const show = () => { log.textContent = transcript.text(); log.scrollTop = log.scrollHeight; };
  const note = text => { if (transcript.view(text) && !panel.hidden) show(); };
  note(view());
  form.addEventListener("submit", event => {
    event.preventDefault();
    const command = input.value.trim();
    if (!command) return;
    input.value = "";
    transcript.command(command);
    send(command);
    transcript.view(view());
    show();
  });
  clear.onclick = () => { transcript.clear(); show(); input.focus?.({ preventScroll: true }); };
  copy.onclick = async () => {
    try { await navigator.clipboard.writeText(transcript.text()); copy.textContent = "Copied"; }
    catch { copy.textContent = "Copy failed"; }
    setTimeout(() => { copy.textContent = "Copy"; }, 1600);
  };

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
      note(view());
      show();
      place(parseTerminalPosition(store.get(TERMINAL_POSITION_KEY)) ?? lastPos);
      input.focus?.({ preventScroll: true });
    } else {
      drop(false);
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
    note,
    transcript: () => transcript.text(),
    panel,
    get open() { return !panel.hidden; },
    destroy() {
      drop(false);
      detachOpenListeners();
      panel.remove();
    },
  };
}

// Keep background shortcuts and controller polling out of menus. Focus mode
// temporarily restores the pad without changing the selected session filter.
export function playControlsHidden(body) {
  const { cabinet, sessionTab } = body.dataset;
  return body.dataset.editDeck === "true" || cabinet === "tools" || (!body.hasAttribute("data-focus") &&
    (sessionTab === "saves" || sessionTab === "share"));
}

// These filters show overlapping groups of controls. Use a single radio
// group with one Tab stop and arrow-key selection.
export function bindSessionFilters(body, buttons, cancelHold) {
  function select(button) {
    const mode = button.dataset.sessionTab;
    if (mode === "all") delete body.dataset.sessionTab;
    else body.dataset.sessionTab = mode;
    if (playControlsHidden(body)) cancelHold();
    for (const other of buttons) {
      other.setAttribute("aria-checked", String(other === button));
      other.tabIndex = other === button ? 0 : -1;
    }
  }
  buttons.forEach((button, i) => {
    button.onclick = () => select(button);
    button.onkeydown = event => {
      if (event.defaultPrevented || event.isComposing || event.metaKey || event.altKey || event.ctrlKey) return;
      let next;
      switch (event.key) {
        case "ArrowRight": case "ArrowDown": next = (i + 1) % buttons.length; break;
        case "ArrowLeft": case "ArrowUp": next = (i + buttons.length - 1) % buttons.length; break;
        case "Home": next = 0; break;
        case "End": next = buttons.length - 1; break;
        default: return;
      }
      event.preventDefault();
      select(buttons[next]);
      buttons[next].focus();
    };
  });
}

// A control remains in its native deck until the player moves or sizes it.
// Store fractions of available travel so a rotation cannot strand it.
export function deckBox(value, width, height, stick = false) {
  const unit = n => Number.isFinite(n) ? Math.min(1, Math.max(0, n)) : 0.5;
  const min = stick ? 76 : 44;
  const requested = Number.isFinite(value?.size) ? value.size : stick ? 112 : 64;
  const top = Math.min(128, Math.floor(height * .44));
  const size = Math.max(44, Math.min(Math.max(min, requested), 192, width - 16, height - top - 64));
  const dx = Math.max(0, width - size - 16), dy = Math.max(0, height - size - top - 64);
  return { size, dx, dy, left: 8 + unit(value?.x) * dx, top: top + unit(value?.y) * dy };
}

// Only the generic deck switches between a stick and directional buttons.
// Arcade inputs have independent lifetimes and may include two players.
export function deckControl(el) {
  const has = name => el.classList.contains(name);
  if (has("virtual-stick") || has("thumbstick")) {
    const player = has("arcade-stick-p1") ? 1 : has("arcade-stick-p2") ? 2 : 0;
    return {
      el, stick: true,
      key: player ? "stick:p" + player : "stick",
      label: player ? "Player " + player + " joystick" : "Joystick",
    };
  }
  return {
    el, stick: false, key: "key:" + el.dataset.key,
    label: el.getAttribute("aria-label") || el.textContent || el.dataset.key,
  };
}

export function installDeckLayout(id, release) {
  const get = key => document.getElementById(key);
  const keys = get("keys"), open = get("layout-open"), editor = get("deck-editor");
  if (!open || !editor) return;
  const item = get("deck-item"), size = get("deck-size"), hide = get("deck-hide");
  const bar = get("deck-bar"), hints = get("deck-hints"), preview = get("deck-preview");
  const save = get("deck-save"), storageKey = "id.deck.v1." + id;
  let saved = {}, draft, entries, selected;
  try { saved = JSON.parse(localStorage.getItem(storageKey)) || {}; } catch {}
  const controls = () => [...keys.querySelectorAll(".virtual-stick, .thumbstick, button[data-key]")]
    .map(el => deckControl(el));
  function position(el, value, stick) {
    const box = deckBox(value, innerWidth, innerHeight, stick);
    for (const prop of ["left", "top", "size"]) el.style.setProperty("--deck-" + prop, box[prop] + "px");
    return box;
  }
  function apply() {
    const list = controls();
    document.body.classList.toggle("bar-bottom", saved.bottom === true);
    document.body.classList.toggle("no-deck-hints", saved.noHints === true);
    for (const { el, stick, key } of list) {
      const v = saved.items?.[key];
      const pinned = [v?.x, v?.y, v?.size].every(Number.isFinite);
      el.classList.toggle("deck-floating", pinned);
      el.classList.toggle("deck-hidden", v?.hidden === true);
      if (pinned) position(el, v, stick);
    }
  }
  open.hidden = false;
  // Restores replace buttons, and games can publish new actions mid-session.
  new MutationObserver(events => {
    if (events.some(e => [...e.addedNodes].some(n => n.nodeType === 1))) apply();
  }).observe(keys, { childList: true, subtree: true });
  apply();
  function update() {
    const boxes = [];
    for (const entry of entries) {
      const { dot, key, stick } = entry;
      const v = draft[key];
      dot.hidden = v?.hidden === true || (!v?.size && entry !== selected);
      dot.setAttribute("aria-pressed", String(entry === selected));
      if (dot.hidden) continue;
      const b = position(dot, v, stick);
      if (v?.size) boxes.push(b);
      if (entry === selected) {
        size.min = stick ? 76 : 44;
        size.value = b.size;
      }
    }
    const hidden = draft[selected?.key]?.hidden === true;
    hide.textContent = hidden ? "Show" : "Hide";
    item.disabled = hide.disabled = !selected;
    size.disabled = !selected || hidden;
    save.disabled = boxes.some((a, i) => boxes.slice(i + 1).some(b =>
      a.left < b.left + b.size && b.left < a.left + a.size &&
      a.top < b.top + b.size && b.top < a.top + a.size));
    get("deck-info").textContent = save.disabled ? "Separate overlapping controls." :
      !selected ? "Customize the toolbar and hints." : hidden ? "Hidden on this device." :
      "Drag or use arrow keys · " + size.value + " px";
  }
  function move(entry, dx, dy, pixels) {
    const v = draft[entry.key];
    const b = deckBox(v, innerWidth, innerHeight, entry.stick);
    const unit = n => Math.min(1, Math.max(0, n));
    draft[entry.key] = {
      size: pixels ?? b.size,
      x: unit(((b.left - 8) + dx) / (b.dx || 1)),
      y: unit(((v?.y ?? .5) * b.dy + dy) / (b.dy || 1)),
    };
    update();
  }
  function select(entry) {
    selected = entry;
    item.value = entry.key;
    update();
  }
  function mount(entry) {
    const dot = entry.dot = document.createElement("button");
    dot.type = "button";
    dot.textContent = entry.label;
    dot.className = "deck-floating";
    preview.append(dot);
    item.add(new Option(entry.label, entry.key));
    dot.onclick = () => select(entry);
    dot.onkeydown = e => {
      const step = { ArrowLeft: [-4,0], ArrowRight: [4,0], ArrowUp: [0,-4], ArrowDown: [0,4] }[e.key];
      if (!step) return;
      e.preventDefault();
      select(entry);
      move(entry, ...step);
    };
    dot.onpointerdown = e => {
      if (e.isPrimary === false || e.button !== 0) return;
      select(entry);
      try { dot.setPointerCapture(e.pointerId); } catch { return; }
      let x = e.clientX, y = e.clientY;
      dot.onpointermove = p => {
        if (p.pointerId !== e.pointerId || !dot.hasPointerCapture(p.pointerId)) return;
        move(entry, p.clientX - x, p.clientY - y);
        x = p.clientX; y = p.clientY;
      };
      dot.onlostpointercapture = () => { dot.onpointermove = null; };
    };
  }
  open.onclick = () => {
    release();
    document.body.dataset.editDeck = "true";
    draft = { ...saved.items };
    const unique = new Set();
    entries = controls().filter(({ el, key }) => {
      if (keys.dataset.padStyle === "dpad" && el.closest(".virtual-stick-slot")) return false;
      if (el.dataset.dir && keys.dataset.padStyle === "stick") return false;
      if (unique.has(key)) return false;
      unique.add(key);
      return true;
    });
    selected = entries[0];
    preview.replaceChildren();
    item.replaceChildren();
    entries.forEach(mount);
    bar.value = saved.bottom ? "bottom" : "top";
    hints.checked = !saved.noHints;
    editor.showModal();
    update();
  };
  editor.onclose = () => { delete document.body.dataset.editDeck; };
  item.onchange = () => select(entries[item.selectedIndex]);
  size.oninput = () => move(selected, 0, 0, Number(size.value));
  hide.onclick = () => {
    const v = draft[selected.key];
    draft[selected.key] = { ...v, hidden: !v?.hidden };
    update();
  };
  get("deck-reset").onclick = () => {
    draft = {};
    hints.checked = true;
    bar.value = "top";
    update();
  };
  get("deck-cancel").onclick = () => editor.close();
  save.onclick = () => {
    const next = { items: draft, bottom: bar.value === "bottom", noHints: !hints.checked };
    try { localStorage.setItem(storageKey, JSON.stringify(next)); }
    catch {
      get("deck-info").textContent = "Could not save. Check device storage or cancel.";
      return;
    }
    saved = next;
    apply();
    editor.close();
  };
  window.addEventListener("resize", () => { apply(); if (editor.open) update(); });
}
