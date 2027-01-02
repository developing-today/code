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
import { getPadStyle, getStickRepeatConfig, PAD_STYLE_KEY, setPadStyle, setStickRepeatConfig, STICK_REPEAT_KEY } from "./virtual-stick.mjs";
import { loadLayoutPrefs, saveLayoutPrefs } from "./ui-layout-prefs.mjs";

export { DEFAULT_NAV_KEYS, getHoldMode, getPadStyle, HOLD_MODE_KEY, HOLD_MODES, PAD_STYLE_KEY, setHoldMode, setPadStyle, STICK_REPEAT_KEY };

export const DECK_POSITION_KEY = "id-player-deck-position";
export const TERMINAL_POSITION_KEY = "id-player-terminal-position";
export const DIRECT_TERMINAL_OPTIN_KEY = "id.terminal.direct-optin.v1";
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
  for (const [, key, word] of body.matchAll(/\[([a-z0-9])\]\s+([a-z]{2,})/gi)) add(key.toLowerCase(), word.replace(/^./, c => c.toUpperCase()));
  for (const [, key, verb] of body.matchAll(/\b(?:press|hit|tap)\s+([a-z0-9])\s+(?:to|for)\s+([a-z]+)/gi)) add(key.toLowerCase(), verb.replace(/^./, c => c.toUpperCase()));
  for (const [, key, verb] of body.matchAll(/(?<![a-z0-9])([a-z])\s*[:=]\s*(reset|restart|retry|undo|pause|quit|help|commands|hint|map|look|inv|inventory|save|load|skip|wait|pass|next|back|cancel|fire|jump|roll|dig|mine|buy|sell|talk|take|drop|open|close|menu|mute|run|step|stop|go|flip|draw|fold|call|bet|hit|stand|kick|shoot|dash|boost|thrust|brake|steer|left|right|up|down|rotate|turn|swap|pick|grab|place|clear|mark|flag|peek|spin)\b/gi)) add(key.toLowerCase(), verb.replace(/^./, c => c.toUpperCase()));
  const hasLabel = word => [...found.values()].some(([, lbl]) => lbl.toLowerCase() === word.toLowerCase());
  for (const [, token] of body.matchAll(/\b(reset|restart|retry|undo|pause|quit|help|commands|hint|inventory)\b/gi)) {
    if (!hasLabel(token)) add(token.toLowerCase(), token.replace(/^./, c => c.toUpperCase()));
  }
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
export const TERMINAL_HEIGHT_KEY = "id-player-terminal-height";

export const UBER_TERMINAL_TABS = Object.freeze([
  Object.freeze({ id: "commands", label: "Commands" }),
  Object.freeze({ id: "apps", label: "Apps" }),
  Object.freeze({ id: "chat", label: "Chat / DM" }),
  Object.freeze({ id: "forums", label: "Forums" }),
  Object.freeze({ id: "notifications", label: "Notifications" }),
  Object.freeze({ id: "activity", label: "Activity" }),
  Object.freeze({ id: "graph", label: "Graph / Atlas" }),
  Object.freeze({ id: "settings", label: "Settings" }),
]);

export const UBER_NAV_ITEMS = Object.freeze([
  Object.freeze({ id: "nav-store", title: "Launchpad Store", meta: "Catalog", href: "/try/store/" }),
  Object.freeze({ id: "nav-super", title: "Super · Social Hotel & Arcade", meta: "World", href: "/try/super/" }),
  Object.freeze({ id: "nav-graph", title: "Connections · Graph Explorer", meta: "Graph", href: "/try/graph/" }),
  Object.freeze({ id: "nav-pages", title: "Workspace Pages", meta: "Docs", href: "/try/player/?app=workspace-pages" }),
  Object.freeze({ id: "nav-vault", title: "Vault · Zettelkasten", meta: "Notes", href: "/try/player/?app=vault" }),
  Object.freeze({ id: "nav-issues", title: "Issue Board", meta: "Tracker", href: "/try/player/?app=issue-board" }),
  Object.freeze({ id: "nav-atlas-notes", title: "Atlas Notes", meta: "Service", href: "/try/services/atlas-notes/" }),
  Object.freeze({ id: "nav-meeting-planner", title: "Meeting Planner", meta: "Service", href: "/try/services/meeting-planner/" }),
  Object.freeze({ id: "nav-community", title: "Profile, Friends & Circles", meta: "Social", href: "/try/community/" }),
  Object.freeze({ id: "nav-chat", title: "Chat (IRC)", meta: "Public Room", href: "/try/player/?app=irc" }),
  Object.freeze({ id: "nav-forums", title: "Forums", meta: "Discussions", href: "/try/player/?app=forums" }),
  Object.freeze({ id: "nav-links", title: "Link Discussions", meta: "Graph Comments", href: "/try/player/?app=irc&room=links" }),
  Object.freeze({ id: "nav-qotd", title: "Quote of the Day", meta: "Daily", href: "/try/player/?app=qotd" }),
  Object.freeze({ id: "nav-microblog", title: "Microblog", meta: "Social", href: "/try/player/?app=microblog" }),
  Object.freeze({ id: "nav-photo-feed", title: "Photo Feed", meta: "Media", href: "/try/player/?app=photo-feed" }),
  Object.freeze({ id: "nav-bookmarks", title: "Bookmarks", meta: "Links", href: "/try/player/?app=bookmarks" }),
  Object.freeze({ id: "nav-checklist", title: "Checklist", meta: "Tasks", href: "/try/player/?app=checklist" }),
  Object.freeze({ id: "nav-contacts", title: "Contacts", meta: "People", href: "/try/player/?app=contacts" }),
  Object.freeze({ id: "nav-cal-personal", title: "Personal Calendar", meta: "Schedule", href: "/try/player/?app=cal-personal" }),
  Object.freeze({ id: "nav-timers", title: "Timers", meta: "Focus", href: "/try/player/?app=timers" }),
  Object.freeze({ id: "nav-notebook", title: "Notebook", meta: "Cells", href: "/try/player/?app=notebook" }),
  Object.freeze({ id: "nav-sticky-didit", title: "Sticky Did-It", meta: "Notes", href: "/try/player/?app=sticky-didit" }),
  Object.freeze({ id: "nav-default-view", title: "Default View", meta: "Workspace", href: "/try/player/?app=default-view" }),
  Object.freeze({ id: "nav-paste-vault", title: "Paste Vault", meta: "Snippets", href: "/try/player/?app=paste-vault" }),
  Object.freeze({ id: "nav-core-graph", title: "Core Graph", meta: "Graph", href: "/try/player/?app=core-graph" }),
  Object.freeze({ id: "nav-midway", title: "Midway Arcade & Puzzles", meta: "Games", href: "/try/player/?app=midway" }),
  Object.freeze({ id: "nav-everyday", title: "Everyday Utilities", meta: "Tools", href: "/try/" }),
  Object.freeze({ id: "nav-reach", title: "Aurora Reach", meta: "World", href: "/try/reach/" }),
  Object.freeze({ id: "nav-sprites", title: "Sprite Studio", meta: "Art", href: "/try/sprites/" }),
]);

/**
 * Return true when `event` matches the Universal Cmd Uber Terminal toggle hotkey:
 *   - `Ctrl+K` / `Cmd+K` always toggles (even inside editable inputs/textareas).
 *   - `` ` `` (backtick) toggles only when NOT typing in an editable element.
 */
export function isTerminalHotkey(event) {
  if (!event || typeof event.key !== "string") return false;
  const key = event.key.toLowerCase();
  if ((event.ctrlKey || event.metaKey) && !event.altKey && key === "k") {
    return true;
  }
  if (event.key === "`" && !event.ctrlKey && !event.metaKey && !event.altKey) {
    const target = event.target;
    if (target) {
      const tag = String(target.tagName || "").toUpperCase();
      if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" || target.isContentEditable) {
        return false;
      }
      if (typeof target.closest === "function" && target.closest("input, textarea, select, [contenteditable='true']")) {
        return false;
      }
    }
    return true;
  }
  return false;
}

/**
 * Validate and apply a parent-to-iframe `id-terminal-direct-result` postMessage.
 * Rejects messages whose `event.origin` does not match `expectedOrigin` (or is
 * empty/`"null"`) or whose `event.source` does not strictly equal `expectedSource`.
 * Returns `{ accepted, granted, lifetime }`.
 */
export function applyDirectTerminalResultMessage(
  event,
  { expectedOrigin = "", expectedSource = null, onGrant = null, onDeny = null } = {},
) {
  if (!expectedOrigin || expectedOrigin === "null") {
    return { accepted: false, granted: false, lifetime: null };
  }
  if (!event || !event.origin || event.origin === "null" || event.origin !== expectedOrigin) {
    return { accepted: false, granted: false, lifetime: null };
  }
  if (!expectedSource || event.source !== expectedSource) {
    return { accepted: false, granted: false, lifetime: null };
  }
  const msg = event.data;
  if (!msg || typeof msg !== "object" || msg.type !== "id-terminal-direct-result") {
    return { accepted: false, granted: false, lifetime: null };
  }
  if (msg.status === "grant") {
    const lifetime = msg.lifetime === "once" ? "once" : "session";
    try { onGrant?.(lifetime); } catch {}
    return { accepted: true, granted: true, lifetime };
  }
  try { onDeny?.(); } catch {}
  return { accepted: true, granted: false, lifetime: null };
}

export function createTerminal({
  send = () => {},
  view = () => "",
  title = "Cmd",
  opener = null,
  initialTab = "commands",
  uber = true,
  sandboxed = false,
  onRequestDirectTerminal = null,
  onClose = null,
  onLayoutPrefsChange = null,
  appId = "",
  navItems = UBER_NAV_ITEMS,
  loadCatalog = null,
  getRecents = null,
  fetchActivity = null,
  fetchGraph = null,
  fetchAtlas = null,
  fetchNotifications = null,
  onOpenGraph = null,
  onOpenDiscussion = null,
  onAttachHints = null,
  getAudio = null,
} = {}) {
  const doc = typeof document !== "undefined" ? document : null;
  const win = doc?.defaultView ?? (typeof window !== "undefined" ? window : null);
  let isSandboxed = Boolean(sandboxed);
  const el = (tag, cls, text) => {
    const node = doc.createElement(tag);
    if (cls) node.className = cls;
    if (text !== undefined) node.textContent = text;
    return node;
  };
  const setAttr = (node, k, v) => {
    if (node && typeof node.setAttribute === "function") node.setAttribute(k, v);
  };

  const panel = el("section", uber ? "quake-terminal uber-terminal" : "quake-terminal");
  panel.hidden = true;
  setAttr(panel, "role", "dialog");
  setAttr(panel, "aria-label", title + " console");

  const bar = el("div", "quake-bar");
  const heading = el("strong", "uber-heading", title);
  const copy = el("button", "", "Copy");
  copy.type = "button";
  setAttr(copy, "aria-label", "Copy the full terminal transcript");
  const clear = el("button", "", "Clear");
  clear.type = "button";
  setAttr(clear, "aria-label", "Clear the terminal transcript");
  const close = el("button", "", "Close");
  close.type = "button";
  setAttr(close, "aria-label", "Close terminal");
  bar.append(heading, copy, clear, close);

  // Tab strip (7 Universal Cmd modes)
  const tabBar = el("div", "uber-tabs");
  setAttr(tabBar, "role", "tablist");
  setAttr(tabBar, "aria-label", "Universal command modes");
  const tabButtons = new Map();
  const tabPanes = new Map();

  for (const t of UBER_TERMINAL_TABS) {
    const btn = el("button", "uber-tab", t.label);
    btn.type = "button";
    if (btn.dataset) btn.dataset.uberTab = t.id;
    else setAttr(btn, "data-uber-tab", t.id);
    setAttr(btn, "role", "tab");
    setAttr(btn, "aria-selected", "false");
    tabBar.append(btn);
    tabButtons.set(t.id, btn);
  }

  // 1. Commands pane (keeps exact .quake-log and .quake-form selectors for compat)
  const cmdPane = el("div", "uber-pane uber-pane-commands");
  const log = el("pre", "quake-log");
  setAttr(log, "aria-live", "polite");
  const form = el("form", "quake-form");
  const input = el("input");
  setAttr(input, "aria-label", "Terminal command");
  input.placeholder = "Type a command (try [[ref]] for hints)";
  input.autocomplete = "off";
  input.spellcheck = false;
  const go = el("button", "", "Send");
  go.type = "submit";
  form.append(input, go);
  cmdPane.append(log, form);
  if (typeof onAttachHints === "function") {
    try { onAttachHints(input); } catch {}
  }
  tabPanes.set("commands", cmdPane);

  // 2. Apps pane
  const appsPane = el("div", "uber-pane uber-pane-apps");
  appsPane.hidden = true;
  const appsSearch = el("input", "uber-search");
  appsSearch.type = "search";
  appsSearch.placeholder = "Search apps, services, recents (atlas-notes, meeting-planner…)";
  setAttr(appsSearch, "aria-label", "Search apps");
  const appsList = el("ul", "uber-list");
  appsPane.append(appsSearch, appsList);
  tabPanes.set("apps", appsPane);

  let catalogItems = [];
  let catalogLoaded = false;
  const renderApps = () => {
    const q = String(appsSearch.value || "").trim().toLowerCase();
    const recents = (() => {
      try { return typeof getRecents === "function" ? (getRecents() || []) : []; } catch { return []; }
    })();
    const rows = [
      ...recents.map((r, i) => ({
        id: `recent-${i}`,
        title: String(r.title || r.path || "Recent").replace(/^\/try\/player\/\?app=/, "").replace(/^\/try\//, ""),
        meta: "Recent",
        href: String(r.path || "/try/"),
      })),
      ...navItems.map((n) => ({ id: n.id, title: n.title, meta: n.meta || "Nav", href: n.href })),
      ...catalogItems.map((item) => ({
        id: `app-${item.id}`,
        title: item.title || item.name || item.id,
        meta: item.kind || "App",
        href: item.launch || `/try/player/?app=${encodeURIComponent(item.id)}`,
      })),
    ];
    const seenHref = new Set();
    const filtered = rows.filter((row) => {
      if (!row.href || seenHref.has(row.href)) return false;
      seenHref.add(row.href);
      if (!q) return true;
      return `${row.title} ${row.meta} ${row.href} ${row.id}`.toLowerCase().includes(q);
    }).slice(0, 40);
    appsList.textContent = "";
    if (!filtered.length) {
      appsList.append(el("li", "uber-empty", "No matching apps found."));
      return;
    }
    for (const row of filtered) {
      const li = el("li", "uber-item");
      const a = el("a", "uber-link", row.title);
      a.href = row.href;
      const meta = el("span", "uber-badge", row.meta);
      li.append(a, meta);
      appsList.append(li);
    }
  };
  appsSearch.addEventListener("input", renderApps);
  const ensureCatalog = () => {
    if (catalogLoaded || typeof loadCatalog !== "function") return;
    catalogLoaded = true;
    Promise.resolve(loadCatalog())
      .then((items) => {
        if (Array.isArray(items)) catalogItems = items;
        if (activeTab === "apps") renderApps();
      })
      .catch(() => {});
  };

  // 3. Chat / DM pane (public discussion + live Circles / DM sub-view)
  const chatPane = el("div", "uber-pane uber-pane-chat");
  chatPane.hidden = true;
  const chatActions = el("div", "uber-actions");
  const ircLink = el("a", "uber-link-btn", "Open Chat (IRC)");
  ircLink.href = "/try/player/?app=irc";
  const dmLink = el("a", "uber-link-btn", "Link Discussions");
  dmLink.href = "/try/player/?app=irc&room=links";
  const dockBtn = el("button", "uber-btn", "Mount App Discussion");
  dockBtn.type = "button";
  const dmRefreshBtn = el("button", "uber-btn", "Circles / DM");
  dmRefreshBtn.type = "button";
  const chatMount = el("div", "uber-embed-mount");
  const dmWrap = el("div", "uber-dm-wrap");
  const dmStatus = el("span", "uber-badge", "Circles / DM");
  const dmList = el("ul", "uber-list");
  const dmComposer = el("form", "uber-dm-form");
  dmComposer.hidden = true;
  const dmInput = el("input", "uber-search");
  dmInput.placeholder = "Write a circle / DM message…";
  setAttr(dmInput, "aria-label", "Direct message text");
  const dmSendBtn = el("button", "uber-btn", "Send DM");
  dmSendBtn.type = "submit";
  dmComposer.append(dmInput, dmSendBtn);
  dmWrap.append(dmStatus, dmList, dmComposer);
  chatActions.append(ircLink, dmLink, dockBtn, dmRefreshBtn);
  chatPane.append(chatActions, chatMount, dmWrap);

  let activeCircleId = null;
  const loadCircles = async () => {
    dmStatus.textContent = "Loading circles…";
    dmList.textContent = "";
    try {
      const res = await fetch("/try/community/circles", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ op: "list" }),
        credentials: "same-origin",
      });
      if (res.status === 401 || res.status === 403) {
        dmStatus.textContent = "Sign in for Circles / DM";
        dmList.append(el("li", "uber-empty", "Sign in via Community to read and send private circle DMs."));
        return;
      }
      const data = res.ok ? await res.json() : null;
      const circles = Array.isArray(data?.circles) ? data.circles : [];
      dmStatus.textContent = circles.length ? `${circles.length} circles` : "No circles yet";
      if (!circles.length) {
        dmList.append(el("li", "uber-empty", "No private circles yet. Create one in /try/community/."));
        return;
      }
      for (const c of circles.slice(0, 12)) {
        const li = el("li", "uber-item");
        const openBtn = el("button", "uber-btn", String(c.name || c.title || c.id || "Circle"));
        openBtn.type = "button";
        openBtn.addEventListener("click", () => { void openCircleThread(c.id, c.name || c.id); });
        li.append(openBtn, el("span", "uber-badge", `${c.memberCount ?? c.members?.length ?? 1} members`));
        dmList.append(li);
      }
    } catch {
      dmStatus.textContent = "Circles offline";
      dmList.append(el("li", "uber-empty", "Circles / DM unavailable offline."));
    }
  };
  const openCircleThread = async (circleId, circleName) => {
    activeCircleId = circleId;
    dmStatus.textContent = `Circle · ${circleName}`;
    dmComposer.hidden = false;
    dmList.textContent = "";
    try {
      const res = await fetch("/try/community/circles", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ op: "read", circleId }),
        credentials: "same-origin",
      });
      const data = res.ok ? await res.json() : null;
      const msgs = Array.isArray(data?.messages) ? data.messages : Array.isArray(data?.posts) ? data.posts : [];
      if (!msgs.length) {
        dmList.append(el("li", "uber-empty", "No messages in this circle yet."));
      } else {
        for (const m of msgs.slice(-15)) {
          const li = el("li", "uber-item");
          li.append(
            el("span", "uber-item-title", String(m.text || m.body || "")),
            el("span", "uber-badge", String(m.author || m.from || "member")),
          );
          dmList.append(li);
        }
      }
    } catch {
      dmList.append(el("li", "uber-empty", "Could not load circle messages."));
    }
  };
  dmComposer.addEventListener("submit", async (event) => {
    event.preventDefault();
    const textVal = String(dmInput.value || "").trim();
    if (!textVal || !activeCircleId) return;
    dmInput.value = "";
    try {
      await fetch("/try/community/circles", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ op: "post", circleId: activeCircleId, text: textVal }),
        credentials: "same-origin",
      });
      await openCircleThread(activeCircleId, dmStatus.textContent.replace(/^Circle · /, ""));
    } catch {
      dmStatus.textContent = "Failed to send message";
    }
  });
  dmRefreshBtn.addEventListener("click", () => { void loadCircles(); });

  let stopDiscussion = null;
  dockBtn.addEventListener("click", () => {
    if (stopDiscussion) {
      try { stopDiscussion(); } catch {}
      stopDiscussion = null;
    }
    chatMount.textContent = "";
    if (typeof onOpenDiscussion === "function") {
      try {
        const res = onOpenDiscussion(chatMount, appId || "general");
        if (typeof res === "function") stopDiscussion = res;
        else if (res && typeof res.then === "function") {
          res.then((stop) => { if (typeof stop === "function") stopDiscussion = stop; }).catch(() => {
            chatMount.textContent = "Discussion panel unavailable in this view.";
          });
        }
      } catch {
        chatMount.textContent = "Discussion panel unavailable in this view.";
      }
    } else {
      chatMount.textContent = "Open Chat (IRC) above to join live rooms and DMs.";
    }
  });
  tabPanes.set("chat", chatPane);

  // 4. Forums pane (quick-jumps + live sections & recent threads from /try/graph/api)
  const forumsPane = el("div", "uber-pane uber-pane-forums");
  forumsPane.hidden = true;
  const forumsHead = el("div", "uber-actions");
  const forumsStatus = el("span", "uber-badge", "Forums");
  const forumsRefreshBtn = el("button", "uber-btn", "Refresh");
  forumsRefreshBtn.type = "button";
  forumsHead.append(forumsStatus, forumsRefreshBtn);
  const forumsList = el("ul", "uber-list");
  const renderForumLinks = (sections = [], threads = []) => {
    forumsList.textContent = "";
    for (const [label, href, badge] of [
      ["Forums · Threads & Topics", "/try/player/?app=forums", "Forums"],
      ["Link Discussions · Graph Comments", "/try/player/?app=irc&room=links", "Links"],
      ["Community · Profile, Friends & Circles", "/try/community/", "Social"],
    ]) {
      const li = el("li", "uber-item");
      const a = el("a", "uber-link", label);
      a.href = href;
      li.append(a, el("span", "uber-badge", badge));
      forumsList.append(li);
    }
    for (const sec of sections.slice(0, 8)) {
      const li = el("li", "uber-item");
      const slug = encodeURIComponent(sec.section || sec.slug || sec.id || "");
      const a = el("a", "uber-link", String(sec.title || sec.section || sec.id || "Section"));
      a.href = `/try/player/?app=forums&section=${slug}`;
      li.append(a, el("span", "uber-badge", "Section"));
      forumsList.append(li);
    }
    for (const th of threads.slice(0, 15)) {
      const li = el("li", "uber-item");
      const tid = encodeURIComponent(th.id || th.thread || "");
      const a = el("a", "uber-link", String(th.title || th.text || th.id || "Thread").slice(0, 90));
      a.href = `/try/player/?app=forums&thread=${tid}`;
      li.append(a, el("span", "uber-badge", String(th.section || "Thread")));
      forumsList.append(li);
    }
  };
  renderForumLinks();
  const refreshForums = async () => {
    forumsStatus.textContent = "Loading…";
    try {
      const [secRes, feedRes] = await Promise.all([
        fetch("/try/graph/api?directory=sections&room=forum", { cache: "no-store" }).then((r) => (r.ok ? r.json() : null)).catch(() => null),
        fetch("/try/graph/api?feed=forum&limit=15", { cache: "no-store" }).then((r) => (r.ok ? r.json() : null)).catch(() => null),
      ]);
      const sections = Array.isArray(secRes?.sections) ? secRes.sections : Array.isArray(secRes?.items) ? secRes.items : [];
      const threads = Array.isArray(feedRes?.items) ? feedRes.items : Array.isArray(feedRes?.posts) ? feedRes.posts : [];
      renderForumLinks(sections, threads);
      forumsStatus.textContent = (sections.length || threads.length)
        ? `${sections.length} sections · ${threads.length} threads`
        : "Forums ready";
    } catch {
      forumsStatus.textContent = "Offline";
    }
  };
  forumsRefreshBtn.addEventListener("click", () => { void refreshForums(); });
  forumsPane.append(forumsHead, forumsList);
  tabPanes.set("forums", forumsPane);

  // 5. Notifications pane (live /private/mail-notifications + activity fallback)
  const notifPane = el("div", "uber-pane uber-pane-notifications");
  notifPane.hidden = true;
  const notifHead = el("div", "uber-actions");
  const notifStatus = el("span", "uber-badge", "Idle");
  const notifRefreshBtn = el("button", "uber-btn", "Refresh");
  notifRefreshBtn.type = "button";
  notifHead.append(notifStatus, notifRefreshBtn);
  const notifList = el("ul", "uber-list");
  notifPane.append(notifHead, notifList);
  const updateNotifTabLabel = (unread) => {
    const btn = tabButtons.get("notifications");
    if (btn) btn.textContent = unread > 0 ? `Notifications (${unread})` : "Notifications";
  };
  const refreshNotifications = async () => {
    notifStatus.textContent = "Loading…";
    notifList.textContent = "";
    try {
      let items = [];
      let requiresSignIn = false;
      if (typeof fetchNotifications === "function") {
        const res = await fetchNotifications();
        items = Array.isArray(res?.notifications) ? res.notifications : Array.isArray(res) ? res : [];
      } else if (typeof fetch === "function") {
        const res = await fetch("/private/mail-notifications", {
          method: "POST",
          headers: { "content-type": "application/json" },
          body: JSON.stringify({ op: "list" }),
          credentials: "same-origin",
        }).catch(() => null);
        if (res && (res.status === 401 || res.status === 403)) {
          requiresSignIn = true;
        } else if (res && res.ok) {
          const data = await res.json().catch(() => null);
          items = Array.isArray(data?.notifications) ? data.notifications : Array.isArray(data?.items) ? data.items : [];
        }
      }
      if (!items.length && typeof fetchActivity === "function") {
        const act = await fetchActivity({ limit: 12 }).catch(() => null);
        const entries = Array.isArray(act?.entries) ? act.entries : [];
        for (const e of entries) {
          items.push({
            id: e.ref_id || e.summary || "",
            title: String(e.summary || e.ref_id || "Activity"),
            app: String(e.app || "activity"),
            read: true,
          });
        }
      }
      const unread = items.filter((n) => n && !n.read).length;
      updateNotifTabLabel(unread);
      notifStatus.textContent = requiresSignIn ? "Sign in for personal notifications" : (unread ? `${unread} unread` : "All caught up");
      if (requiresSignIn) {
        notifList.append(el("li", "uber-empty", "Sign in to view private notifications and mentions."));
      }
      if (!items.length && !requiresSignIn) {
        notifList.append(el("li", "uber-empty", "No notifications right now."));
        return items;
      }
      for (const n of items.slice(0, 20)) {
        const li = el("li", "uber-item");
        li.append(el("span", "uber-item-title", String(n.title || n.subject || n.summary || n.id || "Notification")));
        if (!n.read && n.id) {
          const markBtn = el("button", "uber-btn", "Mark Read");
          markBtn.type = "button";
          markBtn.addEventListener("click", async () => {
            try {
              await fetch("/private/mail-notifications", {
                method: "POST",
                headers: { "content-type": "application/json" },
                body: JSON.stringify({ op: "mark", id: n.id, read: true }),
                credentials: "same-origin",
              });
              n.read = true;
              markBtn.remove();
              updateNotifTabLabel(items.filter((x) => x && !x.read).length);
            } catch {}
          });
          li.append(markBtn);
        } else {
          li.append(el("span", "uber-badge", String(n.app || (n.read ? "Read" : "New"))));
        }
        notifList.append(li);
      }
      return items;
    } catch {
      notifStatus.textContent = "Offline";
      notifList.append(el("li", "uber-empty", "Notifications unavailable offline."));
      return [];
    }
  };
  notifRefreshBtn.addEventListener("click", () => { void refreshNotifications(); });
  tabPanes.set("notifications", notifPane);

  // 5. Activity pane
  const activityPane = el("div", "uber-pane uber-pane-activity");
  activityPane.hidden = true;
  const activityHead = el("div", "uber-actions");
  const activityStatus = el("span", "uber-badge", "Idle");
  const activityRefresh = el("button", "uber-btn", "Refresh");
  activityRefresh.type = "button";
  activityHead.append(activityStatus, activityRefresh);
  const activityList = el("ul", "uber-list");
  activityPane.append(activityHead, activityList);
  const refreshActivity = async () => {
    activityStatus.textContent = "Loading…";
    if (typeof fetchActivity !== "function") {
      activityStatus.textContent = "Offline";
      activityList.textContent = "";
      activityList.append(el("li", "uber-empty", "No activity source connected."));
      return [];
    }
    try {
      const res = await fetchActivity({ limit: 16 });
      const entries = Array.isArray(res?.entries) ? res.entries : Array.isArray(res) ? res : [];
      activityStatus.textContent = res?.offline ? "Cached" : (entries.length ? "Live" : "Empty");
      activityList.textContent = "";
      if (!entries.length) {
        activityList.append(el("li", "uber-empty", "No recent cross-device activity."));
        return entries;
      }
      for (const e of entries) {
        const li = el("li", "uber-item");
        li.append(
          el("span", "uber-item-title", String(e.summary || e.ref_id || "Activity")),
          el("span", "uber-badge", String(e.app || e.source || "app")),
        );
        activityList.append(li);
      }
      return entries;
    } catch {
      activityStatus.textContent = "Offline";
      activityList.textContent = "";
      activityList.append(el("li", "uber-empty", "Activity feed unavailable."));
      return [];
    }
  };
  activityRefresh.addEventListener("click", () => { void refreshActivity(); });
  tabPanes.set("activity", activityPane);

  // 6. Graph / Atlas pane
  const graphPane = el("div", "uber-pane uber-pane-graph");
  graphPane.hidden = true;
  const graphBar = el("div", "uber-actions");
  const graphSearch = el("input", "uber-search");
  graphSearch.type = "search";
  graphSearch.placeholder = "Search graph nodes & Atlas index…";
  setAttr(graphSearch, "aria-label", "Search graph and Atlas");
  const graphRunBtn = el("button", "uber-btn", "Search");
  graphRunBtn.type = "button";
  const graphExplorerBtn = el("button", "uber-btn", "Open Full Graph Explorer");
  graphExplorerBtn.type = "button";
  graphBar.append(graphSearch, graphRunBtn, graphExplorerBtn);
  const graphStatus = el("span", "uber-badge", "Ready");
  const graphList = el("ul", "uber-list");
  graphPane.append(graphBar, graphStatus, graphList);
  const runGraphSearch = async () => {
    const q = String(graphSearch.value || "").trim();
    graphStatus.textContent = "Searching…";
    graphList.textContent = "";
    const [gRes, aRes] = await Promise.all([
      typeof fetchGraph === "function" ? Promise.resolve(fetchGraph({ q, limit: 12 })).catch(() => null) : null,
      typeof fetchAtlas === "function" ? Promise.resolve(fetchAtlas({ q, limit: 8 })).catch(() => null) : null,
    ]);
    const gNodes = Array.isArray(gRes?.nodes) ? gRes.nodes : [];
    const aHits = Array.isArray(aRes?.hits) ? aRes.hits : [];
    const atlasState = aRes ? (aRes.available ? "Atlas live" : "Atlas offline") : "Atlas n/a";
    graphStatus.textContent = `${gNodes.length} graph · ${aHits.length} atlas (${atlasState})`;
    if (!gNodes.length && !aHits.length) {
      graphList.append(el("li", "uber-empty", "No matching graph nodes or Atlas hits."));
      return;
    }
    for (const n of gNodes) {
      const li = el("li", "uber-item");
      li.append(
        el("span", "uber-item-title", String(n.label || n.ref || n.id || "Node")),
        el("span", "uber-badge", String(n.app || "graph")),
      );
      graphList.append(li);
    }
    for (const h of aHits) {
      const li = el("li", "uber-item");
      li.append(
        el("span", "uber-item-title", String(h.title || h.ref_id || "Hit")),
        el("span", "uber-badge", "atlas"),
      );
      graphList.append(li);
    }
  };
  graphRunBtn.addEventListener("click", () => { void runGraphSearch(); });
  graphSearch.addEventListener("keydown", (event) => {
    if (event.key === "Enter") {
      event.preventDefault();
      void runGraphSearch();
    }
  });
  graphExplorerBtn.addEventListener("click", () => {
    if (typeof onOpenGraph === "function") onOpenGraph();
    else if (win?.location) win.location.href = "/try/graph/";
  });
  tabPanes.set("graph", graphPane);

  // 7. Settings pane
  const settingsPane = el("div", "uber-pane uber-pane-settings");
  settingsPane.hidden = true;
  const settingsGrid = el("div", "uber-settings-grid");

  // Audio controls
  const audioRow = el("div", "uber-setting-row");
  const muteBtn = el("button", "uber-btn", "Toggle Mute");
  muteBtn.type = "button";
  const musicBtn = el("button", "uber-btn", "Toggle Music");
  musicBtn.type = "button";
  const chimeBtn = el("button", "uber-btn", "Test Chime");
  chimeBtn.type = "button";
  const resolveAudio = () => { try { return typeof getAudio === "function" ? getAudio() : null; } catch { return null; } };
  const syncAudioLabels = () => {
    const a = resolveAudio();
    if (!a) return;
    muteBtn.textContent = a.muted ? "Unmute SFX" : "Mute SFX";
    musicBtn.textContent = a.musicEnabled ? "Music: On" : "Music: Off";
  };
  muteBtn.addEventListener("click", () => { const a = resolveAudio(); if (a?.setMuted) a.setMuted(!a.muted); syncAudioLabels(); });
  musicBtn.addEventListener("click", () => { const a = resolveAudio(); if (a?.setMusicEnabled) a.setMusicEnabled(!a.musicEnabled); syncAudioLabels(); });
  chimeBtn.addEventListener("click", () => { const a = resolveAudio(); if (a?.play) a.play("success"); });
  audioRow.append(el("span", "uber-setting-label", "Audio"), muteBtn, musicBtn, chimeBtn);

  // Joystick repeat rate / edge boost controls (persisted via virtual-stick.mjs)
  let stickPrefs = getStickRepeatConfig();
  const persistStickPrefs = (patch) => {
    stickPrefs = setStickRepeatConfig(patch);
  };
  const stickRow = el("div", "uber-setting-row");
  const repeatInput = el("input", "uber-range");
  repeatInput.type = "range";
  repeatInput.min = "40";
  repeatInput.max = "400";
  repeatInput.value = String(stickPrefs.baseMs);
  setAttr(repeatInput, "aria-label", "Joystick repeat rate ms");
  const repeatVal = el("span", "uber-badge", `${stickPrefs.baseMs}ms`);
  repeatInput.addEventListener("input", () => {
    const baseMs = Number(repeatInput.value) || 140;
    persistStickPrefs({ baseMs });
    repeatVal.textContent = `${stickPrefs.baseMs}ms`;
  });
  const boostBtn = el("button", "uber-btn", stickPrefs.edgeBoost ? "Edge boost: On" : "Edge boost: Off");
  boostBtn.type = "button";
  boostBtn.addEventListener("click", () => {
    persistStickPrefs({ edgeBoost: !stickPrefs.edgeBoost });
    boostBtn.textContent = stickPrefs.edgeBoost ? "Edge boost: On" : "Edge boost: Off";
  });
  const multInput = el("input", "uber-range");
  multInput.type = "range";
  multInput.min = "1";
  multInput.max = "4";
  multInput.step = "0.1";
  multInput.value = String(stickPrefs.edgeMultiplier);
  setAttr(multInput, "aria-label", "Edge speed multiplier");
  const multVal = el("span", "uber-badge", `${stickPrefs.edgeMultiplier.toFixed(1)}×`);
  multInput.addEventListener("input", () => {
    const edgeMultiplier = Number(multInput.value) || 2.0;
    persistStickPrefs({ edgeMultiplier });
    multVal.textContent = `${stickPrefs.edgeMultiplier.toFixed(1)}×`;
  });
  const threshInput = el("input", "uber-range");
  threshInput.type = "range";
  threshInput.min = "0.4";
  threshInput.max = "1";
  threshInput.step = "0.05";
  threshInput.value = String(stickPrefs.edgeThreshold);
  setAttr(threshInput, "aria-label", "Edge boost threshold");
  const threshVal = el("span", "uber-badge", `${Math.round(stickPrefs.edgeThreshold * 100)}%`);
  threshInput.addEventListener("input", () => {
    const edgeThreshold = Number(threshInput.value) || 0.78;
    persistStickPrefs({ edgeThreshold });
    threshVal.textContent = `${Math.round(stickPrefs.edgeThreshold * 100)}%`;
  });
  stickRow.append(el("span", "uber-setting-label", "Stick Repeat"), repeatInput, repeatVal, boostBtn, multInput, multVal, threshInput, threshVal);

  // Shared UI Layout preferences (id.ui-layout.v1)
  let layoutPrefs = loadLayoutPrefs();
  const applyLayoutPatch = (patch) => {
    layoutPrefs = saveLayoutPrefs(patch);
    if (typeof onLayoutPrefsChange === "function") {
      try { onLayoutPrefsChange(layoutPrefs); } catch {}
    }
  };
  const layoutRow = el("div", "uber-setting-row");
  const dockSelect = el("select", "uber-select");
  setAttr(dockSelect, "aria-label", "Control dock position");
  for (const val of ["bottom", "top", "left", "right"]) {
    const opt = el("option", "", `Dock: ${val}`);
    opt.value = val;
    dockSelect.append(opt);
  }
  dockSelect.value = layoutPrefs.controlDock;
  dockSelect.addEventListener("change", () => applyLayoutPatch({ controlDock: dockSelect.value }));
  const scaleInput = el("input", "uber-range");
  scaleInput.type = "range";
  scaleInput.min = "0.75";
  scaleInput.max = "1.5";
  scaleInput.step = "0.05";
  scaleInput.value = String(layoutPrefs.controlScale);
  setAttr(scaleInput, "aria-label", "Control scale");
  const scaleVal = el("span", "uber-badge", `${Math.round(layoutPrefs.controlScale * 100)}%`);
  scaleInput.addEventListener("input", () => {
    applyLayoutPatch({ controlScale: Number(scaleInput.value) || 1 });
    scaleVal.textContent = `${Math.round(layoutPrefs.controlScale * 100)}%`;
  });
  const leftBtn = el("button", "uber-btn", layoutPrefs.leftHanded ? "Left-handed: On" : "Left-handed: Off");
  leftBtn.type = "button";
  leftBtn.addEventListener("click", () => {
    applyLayoutPatch({ leftHanded: !layoutPrefs.leftHanded });
    leftBtn.textContent = layoutPrefs.leftHanded ? "Left-handed: On" : "Left-handed: Off";
  });
  const compactBtn = el("button", "uber-btn", layoutPrefs.compactMode ? "Compact: On" : "Compact: Off");
  compactBtn.type = "button";
  compactBtn.addEventListener("click", () => {
    applyLayoutPatch({ compactMode: !layoutPrefs.compactMode });
    compactBtn.textContent = layoutPrefs.compactMode ? "Compact: On" : "Compact: Off";
  });
  layoutRow.append(el("span", "uber-setting-label", "Layout"), dockSelect, scaleInput, scaleVal, leftBtn, compactBtn);

  // Direct Terminal opt-in (id.terminal.direct-optin.v1)
  const securityRow = el("div", "uber-setting-row");
  const readDirectOptIn = () => store.get(DIRECT_TERMINAL_OPTIN_KEY) === "1";
  const directOptBtn = el("button", "uber-btn", readDirectOptIn() ? "Direct Terminal: Allowed" : "Direct Terminal: Off");
  directOptBtn.type = "button";
  setAttr(directOptBtn, "aria-pressed", String(readDirectOptIn()));
  const syncDirectOptInLabel = () => {
    const enabled = readDirectOptIn();
    directOptBtn.textContent = enabled ? "Direct Terminal: Allowed" : "Direct Terminal: Off";
    setAttr(directOptBtn, "aria-pressed", String(enabled));
  };
  directOptBtn.addEventListener("click", () => {
    const currentlyOn = readDirectOptIn();
    if (!currentlyOn) {
      const ok = typeof win?.confirm === "function"
        ? win.confirm("Allow apps to request Direct Terminal access? Direct Terminal exposes chat, forums, notifications, settings, and graph tools. You will still approve each request.")
        : true;
      if (!ok) return;
    }
    const next = !currentlyOn;
    store.set(DIRECT_TERMINAL_OPTIN_KEY, next ? "1" : "0");
    syncDirectOptInLabel();
  });
  securityRow.append(el("span", "uber-setting-label", "Permissions"), directOptBtn);

  // Terminal height & reset position
  const termRow = el("div", "uber-setting-row");
  const heightInput = el("input", "uber-range");
  heightInput.type = "range";
  heightInput.min = "220";
  heightInput.max = "640";
  const savedHeight = Number(store.get(TERMINAL_HEIGHT_KEY));
  const initialHeight = Number.isFinite(savedHeight) && savedHeight >= 220 ? Math.min(640, savedHeight) : 340;
  heightInput.value = String(initialHeight);
  setAttr(heightInput, "aria-label", "Terminal height px");
  const heightVal = el("span", "uber-badge", `${initialHeight}px`);
  const setHeight = (px) => {
    const clamped = Math.max(220, Math.min(640, Math.floor(Number(px) || 340)));
    panel.style.maxHeight = `${clamped}px`;
    heightInput.value = String(clamped);
    heightVal.textContent = `${clamped}px`;
    store.set(TERMINAL_HEIGHT_KEY, String(clamped));
    return clamped;
  };
  heightInput.addEventListener("input", () => setHeight(heightInput.value));
  const resetPosBtn = el("button", "uber-btn", "Reset Position");
  resetPosBtn.type = "button";
  termRow.append(el("span", "uber-setting-label", "Terminal"), heightInput, heightVal, resetPosBtn);

  settingsGrid.append(audioRow, stickRow, layoutRow, securityRow, termRow);
  settingsPane.append(settingsGrid);
  tabPanes.set("settings", settingsPane);

  // Sandboxed mode banner (shown inside cabinet/embedded frames until Direct Terminal is granted)
  const sandboxBanner = el("div", "uber-sandbox-banner");
  const sandboxText = el("span", "uber-badge", "Sandboxed · Local app commands only");
  const requestDirectBtn = el("button", "uber-btn", "Request Direct Terminal");
  requestDirectBtn.type = "button";
  requestDirectBtn.addEventListener("click", () => {
    if (typeof onRequestDirectTerminal === "function") onRequestDirectTerminal();
  });
  sandboxBanner.append(sandboxText, requestDirectBtn);
  sandboxBanner.hidden = !isSandboxed;

  const syncSandboxedUI = () => {
    sandboxBanner.hidden = !isSandboxed;
    if (panel.dataset) panel.dataset.sandboxed = String(isSandboxed);
    else setAttr(panel, "data-sandboxed", String(isSandboxed));
    for (const [id, btn] of tabButtons.entries()) {
      const locked = isSandboxed && id !== "commands";
      btn.disabled = locked;
      if (locked) setAttr(btn, "aria-disabled", "true");
      else btn.removeAttribute?.("aria-disabled");
    }
    if (isSandboxed && activeTab !== "commands") {
      setTab("commands");
    }
  };

  panel.append(bar, sandboxBanner, tabBar, cmdPane, appsPane, chatPane, forumsPane, notifPane, activityPane, graphPane, settingsPane);
  doc.body.append(panel);

  let activeTab = "commands";
  const setTab = (tabId) => {
    const requested = tabPanes.has(tabId) ? tabId : "commands";
    const next = isSandboxed && requested !== "commands" ? "commands" : requested;
    activeTab = next;
    for (const [id, pane] of tabPanes.entries()) {
      pane.hidden = id !== next;
    }
    for (const [id, btn] of tabButtons.entries()) {
      const selected = id === next;
      setAttr(btn, "aria-selected", String(selected));
      btn.classList?.toggle?.("is-active", selected);
    }
    if (next === "apps") {
      ensureCatalog();
      renderApps();
      if (!panel.hidden) appsSearch.focus?.({ preventScroll: true });
    } else if (next === "chat") {
      if (!panel.hidden) void loadCircles();
    } else if (next === "forums") {
      if (!panel.hidden) void refreshForums();
    } else if (next === "notifications") {
      void refreshNotifications();
    } else if (next === "activity") {
      void refreshActivity();
    } else if (next === "graph") {
      if (!panel.hidden) graphSearch.focus?.({ preventScroll: true });
    } else if (next === "settings") {
      syncAudioLabels();
      syncDirectOptInLabel();
    } else if (next === "commands") {
      if (!panel.hidden) input.focus?.({ preventScroll: true });
    }
    return next;
  };
  for (const [id, btn] of tabButtons.entries()) {
    btn.addEventListener("click", () => setTab(id));
  }
  syncSandboxedUI();
  setTab(initialTab);
  setHeight(initialHeight);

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
  const resetPosition = () => {
    store.set(TERMINAL_POSITION_KEY, "");
    const vp = getViewport();
    const sz = getPanelSize();
    return place({ x: Math.max(0, Math.round((vp.width - sz.width) / 2)), y: 8 });
  };
  resetPosBtn.addEventListener("click", () => resetPosition());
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
      if (activeTab === "commands") input.focus?.({ preventScroll: true });
      else if (activeTab === "apps") appsSearch.focus?.({ preventScroll: true });
      else if (activeTab === "graph") graphSearch.focus?.({ preventScroll: true });
      else if (activeTab === "activity") void refreshActivity();
      else if (activeTab === "settings") { syncAudioLabels(); syncDirectOptInLabel(); }
    } else {
      drop(false);
      detachOpenListeners();
      if (wasOpen) {
        try { onClose?.(); } catch {}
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
    setTab,
    get activeTab() { return activeTab; },
    get sandboxed() { return isSandboxed; },
    setSandboxed(next) {
      isSandboxed = Boolean(next);
      syncSandboxedUI();
      return isSandboxed;
    },
    resetPosition,
    setHeight,
    refreshActivity,
    refreshNotifications,
    refreshForums,
    transcript: () => transcript.text(),
    panel,
    get open() { return !panel.hidden; },
    destroy() {
      if (stopDiscussion) {
        try { stopDiscussion(); } catch {}
        stopDiscussion = null;
      }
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
