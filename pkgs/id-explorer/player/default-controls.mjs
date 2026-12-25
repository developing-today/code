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

export const DECK_POSITION_KEY = "id-player-deck-position";
export const TERMINAL_POSITION_KEY = "id-player-terminal-position";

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
    ...NAV.map(([key, label, name]) => ({ key, label, name, group: "nav" })),
    ...CORE.map(([key, label, name]) => ({ key, label, name, group: "core" })),
    ...declared.map(([key, label]) => ({ key, label, name: label, group: "declared" })),
  ];
  return { keys, declared: declared.map(([key]) => key), textBox: true, terminal: true };
}

/** Text-centric games auto-provide their command box alongside the deck. */
export function textBoxWanted({ kind = "text", text = "", deck = null } = {}) {
  if (!deck) return false;
  return kind === "text" || /\b(type|enter|command)\b/i.test(String(text));
}

export function deckPosition(stored) {
  return stored === "top" ? "top" : "bottom";
}

export function clampTerminalPosition(pos, view = { width: 1024, height: 768 }, size = { width: 360, height: 240 }) {
  const x = Number.isFinite(pos?.x) ? pos.x : Math.max(8, view.width - size.width - 16);
  const y = Number.isFinite(pos?.y) ? pos.y : 16;
  return {
    x: Math.round(Math.min(Math.max(0, x), Math.max(0, view.width - 80))),
    y: Math.round(Math.min(Math.max(0, y), Math.max(0, view.height - 48))),
  };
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
 * Position is remembered across games and sessions.
 */
export function createTerminal({ send, view = () => "", title = "Terminal" } = {}) {
  const panel = document.createElement("section");
  panel.className = "quake-terminal";
  panel.hidden = true;
  panel.setAttribute("aria-label", title + " console");
  const bar = document.createElement("div");
  bar.className = "quake-bar";
  const heading = document.createElement("strong");
  heading.textContent = title;
  const close = document.createElement("button");
  close.type = "button";
  close.textContent = "Close";
  close.setAttribute("aria-label", "Close terminal");
  bar.append(heading, close);
  const log = document.createElement("pre");
  log.className = "quake-log";
  log.setAttribute("aria-live", "polite");
  const form = document.createElement("form");
  form.className = "quake-form";
  const input = document.createElement("input");
  input.setAttribute("aria-label", "Terminal command");
  input.placeholder = "Type a command";
  input.autocomplete = "off";
  input.spellcheck = false;
  const go = document.createElement("button");
  go.type = "submit";
  go.textContent = "Send";
  form.append(input, go);
  panel.append(bar, log, form);
  document.body.append(panel);

  const place = pos => {
    const at = clampTerminalPosition(pos, { width: innerWidth, height: innerHeight });
    panel.style.left = at.x + "px";
    panel.style.top = at.y + "px";
    return at;
  };
  place(parseTerminalPosition(store.get(TERMINAL_POSITION_KEY)));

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
    store.set(TERMINAL_POSITION_KEY, JSON.stringify({ x: rect.left, y: rect.top }));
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
  const toggle = (open = panel.hidden) => {
    panel.hidden = !open;
    if (open) { place(parseTerminalPosition(store.get(TERMINAL_POSITION_KEY))); input.focus({ preventScroll: true }); }
    return open;
  };
  close.onclick = () => toggle(false);
  return {
    toggle,
    get open() { return !panel.hidden; },
    destroy() { panel.remove(); },
  };
}
