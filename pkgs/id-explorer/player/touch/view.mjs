// Touch screens for games that could only be played by typing commands.
//
// screens.mjs describes a game's screen as plain data, built from the guest's
// own records and text: a board, groups of buttons, a status line. This file
// draws that data and turns taps into the commands the guest already reads.
// Rules, turn order, saves and replays all stay in the guest; only an
// unfinished choice, such as a picked card, lives here.
//
// An item is one tap target:
//   t      label            sub    small second line or corner label
//   do     a command, a list of commands, or an object of local choices
//   on     chosen           off    not available now
//   tone   colour class     name   spoken label, when t is only a symbol
//   repeat send again every so many milliseconds while held
//   repeatStart optional delay before first repeat (default keeps legacy cadence)
//   loop   an on/off switch that sends its command every so many milliseconds
import { cardFace } from "./parts.mjs";
import { screens } from "./screens.mjs";
import { resolveCliGameType, resolveCliSprite, drawPixelSprite } from "../club/cli-sprites.mjs";
import {
  DEFAULT_STICK_REPEAT,
  computeRepeatMs,
  createStickConfigControls,
  createVirtualStick,
  getPadStyle,
  getStickRepeatConfig,
  setPadStyle,
} from "../virtual-stick.mjs";

export const DEFAULT_TOUCH_STICK_REPEAT_MS = 140;

/**
 * Resolve repeat interval (ms) for a touch pad stick group.
 * Defaults directional pads to continuous repeat unless explicitly opted out
 * via `stickRelease: true` or `repeat: 0`.
 */
export function resolveTouchStickRepeat(grp) {
  if (grp?.stickRelease) return 0;
  if (typeof grp?.repeat === "number" && Number.isFinite(grp.repeat)) {
    return grp.repeat > 0 ? grp.repeat : 0;
  }
  return DEFAULT_TOUCH_STICK_REPEAT_MS;
}

export const usesTouchScreen = id => Object.hasOwn(screens, id);

/** What to show for a guest's current state, or null when it has no touch screen. */
export function touchScreen(id, records, text, state = {}) {
  const make = Object.hasOwn(screens, id) ? screens[id] : null;
  return make ? make({ r: records ?? {}, text: String(text ?? "").replaceAll("\r", ""), state }) : null;
}

/** Every item a player could tap now, wherever it is on the screen. */
export const touchItems = screen => [
  ...screen?.cells ? screen.cells.items : [], ...(screen?.hex ?? []).flat(), ...(screen?.phrase ?? []).flat(),
  ...(screen?.groups ?? []).flatMap(({ items }) => items),
].filter(item => item.do !== undefined && !item.off);

/** The boards a screen draws, each a grid of tiles or one closed loop. */
export const touchBoards = screen => [screen?.tiles, screen?.loop].flat().filter(Boolean);

/** The commands one item sends. A local choice sends none. */
export const itemCommands = item =>
  typeof item.do === "string" ? [item.do] : Array.isArray(item.do) ? item.do : [];

// --- Drawing ---------------------------------------------------------------

const el = (tag, cls, more = {}) => ({ tag, cls, ...more });

// Update the page in place. A game with a clock repaints several times a
// second, and a button replaced between touch and release loses its tap.
const live = new WeakMap();
function patch(parent, wanted) {
  const nodes = wanted.filter(Boolean);
  nodes.forEach((next, i) => {
    let node = parent.childNodes[i];
    if (node?.nodeName.toLowerCase() !== next.tag || node.dataset.part !== next.part) {
      const fresh = document.createElement(next.tag);
      if (next.part) fresh.dataset.part = next.part;
      if (next.tag === "button") fresh.type = "button";
      if (node) node.replaceWith(fresh); else parent.append(fresh);
      node = fresh;
    }
    if (node.className !== next.cls) node.className = next.cls;
    const attributes = next.attributes ?? {};
    for (const [name, value] of Object.entries(attributes)) {
      if (value === undefined || value === false) node.removeAttribute(name);
      else if (node.getAttribute(name) !== String(value)) node.setAttribute(name, String(value));
    }
    if (next.style) for (const [name, value] of Object.entries(next.style)) node.style.setProperty(name, value);
    if (next.item) live.set(node, next.item); else live.delete(node);
    if (next.kids) patch(node, next.kids);
    else if (next.text !== undefined && node.textContent !== next.text) node.textContent = next.text;
    next.ready?.(node);
  });
  while (parent.childNodes.length > nodes.length) parent.lastChild.remove();
}

/** One item: a button, or plain text when it does nothing. */
function button(item, cls, part) {
  const face = item.card ? cardFace(item.card) : null;
  const label = face ? `${face.rank}${face.suit}` : item.t ?? "";
  const classes = [cls, item.tone, item.on && "on", face && "touch-card", face?.red && "red", item.edges && [...item.edges].map(side => "edge-" + side).join(" ")];
  const still = item.do === undefined && !item.off;
  return el(still ? "span" : "button", classes.filter(Boolean).join(" "), {
    item: still ? undefined : item, part,
    attributes: still ? { "aria-label": item.name, role: item.name ? "img" : undefined } : {
      "aria-pressed": item.on === undefined ? undefined : !!item.on,
      "aria-disabled": item.off ? "true" : undefined,
      "aria-label": item.name,
    },
    kids: [
      el("span", "touch-label", { text: picture(label) }),
      item.sub !== undefined && el("small", "", { text: String(item.sub) }),
    ],
  });
}

/** Split a guest's text into boards that need a fixed grid and prose that can wrap. */
export function flowText(text) {
  const blocks = [];
  let before = "";
  for (const raw of text.split("\n")) {
    const line = raw.replace(/^\| ?(.*?) *\|$/, "$1").trimEnd(), long = before.length > 50;
    before = line;
    if (/^\W*type '/i.test(line)) continue; // "Type 'inv' to close": the screen has a button for it.
    if (!line.trim() || /^[\s+|=_-]{4,}$/.test(line)) { blocks.push({ kind: "gap" }); continue; }
    const [, heading, rest] = /^\s*(?:=|-){2,} *(.+?) *(?:=|-){2,} *(.*)$/.exec(line) ?? [];
    if (heading) { blocks.push({ kind: "title", text: heading + (rest ? " · " + rest : "") }); continue; }
    // Rejoin a sentence that the guest wrapped to fit a terminal.
    if (long && blocks.at(-1)?.kind === "prose" && /^\s*[a-z]/.test(line)) { blocks.at(-1).text += " " + line.trim().replace(/ {2,}/g, " "); continue; }
    const words = (line.match(/[A-Za-z]{2,}/g) ?? []).length;
    const columns = (line.trim().match(/ {3,}/g) ?? []).length;
    const parts = line.trim().split(/ +\| +/);
    const kind = parts.length > 1 && words > 1 ? "facts" : columns || words < 2 && line.trim().length > 6 ? "grid" : "prose";
    const last = blocks.at(-1);
    if (kind === "facts") blocks.push({ kind, parts: parts.map(part => part.trim().replace(/ {2,}/g, " ")) });
    else if (last?.kind === kind && kind === "grid") last.text += "\n" + line;
    else blocks.push({ kind, text: kind === "prose" ? line.trim().replace(/ {2,}/g, " ") : line });
  }
  return blocks.filter((block, i) => block.kind !== "gap" || i && i < blocks.length - 1 && blocks[i - 1].kind !== "gap");
}

const flow = text => el("div", "touch-text", { part: "text", kids: flowText(text).map(block =>
  block.kind === "facts" ? el("p", "touch-facts", { kids: block.parts.map(part => el("span", "", { text: part })) })
    : block.kind === "grid" ? el("pre", "", { text: block.text, ready: fitText })
      : el("p", { gap: "touch-gap", title: "touch-title" }[block.kind] ?? "", { text: block.text ?? "" })) });

/** Shrink a text grid until its longest line fits, but never below a readable size. */
function fitText(node) {
  const columns = Math.max(1, ...node.textContent.split("\n").map(line => line.length));
  node.style.fontSize = `clamp(9px, calc((min(100vw, 42rem) - 28px) / ${columns} * 1.62), 16px)`;
}

// Colours for the letters most boards share. A screen adds its own.
const ink = {
  "#": { fill: "#3d5a80" }, "=": { fill: "#3d5a80" }, ".": {}, " ": {}, "·": {},
  "@": { icon: "🙂", fill: "#0f6b66" }, "~": { fill: "#1f6fb2" }, "^": { icon: "▲", color: "#ffb14d" },
  "*": { icon: "✦", color: "#ffd86b" }, "$": { icon: "💰" }, "+": { icon: "✚", color: "#7df0a4" },
  "!": { icon: "!", color: "#ff7d7d" }, ">": { icon: "🚪" }, "?": { fill: "#1b2438" },
};
// Ask for the colour picture where a symbol also has a plain text form.
const picture = text => String(text).replace(/([⚔🛡🕳🏙🛥🏚⛴❤☄🏍])\uFE0F?/gu, "$1\uFE0F");
const shown = (ch, look) => look?.[ch] ?? ink[ch] ?? (/[a-z]/.test(ch) ? { icon: ch, color: "#ff9d8a" } : { icon: ch, color: "#d8ecff" });

/** The square under a point on a tile board. */
export function tileAt(board, box, x, y) {
  const rows = board?.rows;
  if (!Array.isArray(rows) || !rows.length) return null;
  if (!(box?.width > 0) || !(box?.height > 0) || !Number.isFinite(box.width) || !Number.isFinite(box.height)
    || !Number.isFinite(box.left) || !Number.isFinite(box.top) || !Number.isFinite(x) || !Number.isFinite(y)) return null;
  const safeRows = Array.from(rows, row => (typeof row === "string" ? row : ""));
  const width = Math.max(1, ...safeRows.map(row => row.length));
  const column = Math.floor((x - box.left) / box.width * width), line = Math.floor((y - box.top) / box.height * safeRows.length);
  return column >= 0 && line >= 0 && column < width && line < safeRows.length ? [column, line] : null;
}

const PURE_FILL_TILE_GAMES = new Set(["tangram", "orb-merge", "falling-sand-lab", "wireworld-lab"]);
const CUSTOM_FILL_WALL_GAMES = new Set([
  "sand-factory", "stix-slice", "stunt-bike-trials", "vector-tank", "arc-sling",
  "tangram", "orb-merge", "falling-sand-lab", "wireworld-lab",
]);

function drawTiles(canvas, tiles, id = "") {
  const { rows, look, marks = [], aspect = 1 } = tiles ?? {};
  if (!Array.isArray(rows) || !rows.length) return;
  const safeRows = Array.from(rows, row => (typeof row === "string" ? row : ""));
  const width = Math.max(1, ...safeRows.map(row => row.length)), height = safeRows.length;
  canvas.style.setProperty("--ratio", String(width * aspect / height));
  const rawDpr = globalThis.devicePixelRatio;
  const scale = Number.isFinite(rawDpr) && rawDpr > 0 ? Math.max(1, Math.min(3, rawDpr)) : 1;
  const box = canvas.clientWidth || 360;
  const w = Math.max(3, Math.round(box * scale / width)), h = Math.max(3, Math.round(w / aspect));
  if (canvas.width !== w * width || canvas.height !== h * height) { canvas.width = w * width; canvas.height = h * height; }
  const c = canvas.getContext("2d");
  c.fillStyle = "#0a1220";
  c.fillRect(0, 0, canvas.width, canvas.height);
  c.textAlign = "center";
  c.textBaseline = "middle";
  const small = w / scale < 11, gap = small ? 0 : Math.max(1, Math.round(w * 0.05));
  const gameType = tiles.gameType ?? resolveCliGameType(id, safeRows);
  const pureFillGame = PURE_FILL_TILE_GAMES.has(id);
  const customFillWall = CUSTOM_FILL_WALL_GAMES.has(id);
  const preserveDigits = id === "vector-tank" || id === "orb-merge" || id === "tangram";
  const cellW = Math.max(1, w - 2 * gap);
  const cellH = Math.max(1, h - 2 * gap);
  const spritePad = small ? 0 : Math.max(1, Math.round(Math.min(w, h) * 0.08));

  safeRows.forEach((row, y) => [...row.padEnd(width)].forEach((ch, x) => {
    const entry = shown(ch, look);
    const { icon, fill = "#14233a", color = "#d8ecff" } = entry;
    c.fillStyle = fill;
    if (gap) { c.beginPath(); c.roundRect(x * w + gap, y * h + gap, w - 2 * gap, h - 2 * gap, w * 0.14); c.fill(); }
    else if (fill !== "#14233a") c.fillRect(x * w, y * h, w, h);

    const isTetrominoBlock = id === "tetromino-well" && (ch === "@" || ch === "#");
    const isDefaultWallOrWater = !customFillWall && !look?.[ch]?.fill && (ch === "#" || ch === "~");
    const allowSprite = Math.min(w, h) >= 4 && ch !== " " && (ch !== "." || Boolean(look?.[ch]?.icon)) && (
      isTetrominoBlock ||
      (!pureFillGame && (Boolean(icon) || isDefaultWallOrWater))
    );
    if (allowSprite) {
      const sprite = resolveCliSprite(gameType, ch, { id, preserveDigits });
      if (sprite && drawPixelSprite(c, sprite, x * w + gap, y * h + gap, cellW, cellH, { pad: spritePad })) {
        return;
      }
    }

    if (!icon) return;
    c.fillStyle = color;
    if (small && icon.length === 1 && !/\w/.test(icon)) { c.beginPath(); c.arc((x + 0.5) * w, (y + 0.5) * h, w * 0.42, 0, 7); c.fill(); return; }
    c.font = `700 ${Math.round(Math.min(w, h) * (small ? 1.1 : 0.72))}px system-ui, "Apple Color Emoji", "Noto Color Emoji", sans-serif`;
    c.fillText(picture(icon), (x + 0.5) * w, (y + 0.55) * h);
  }));
  for (const [x, y, tone] of marks) {
    c.strokeStyle = tone === "bad" ? "#ff6b7d" : tone === "aim" ? "#ffdf80" : "#74f7d5";
    c.lineWidth = Math.max(2, w * 0.1);
    c.strokeRect((x + 0.08) * w, (y + 0.08) * h, w * 0.84, h * 0.84);
  }
}

// Slitherlink: tap near an edge, not on its hairline.
export function edgeAt(n, box, x, y) {
  if (!(n > 0) || !Number.isFinite(n) || !(box?.width > 0) || !(box?.height > 0)
    || !Number.isFinite(box.width) || !Number.isFinite(box.height)
    || !Number.isFinite(box.left) || !Number.isFinite(box.top)
    || !Number.isFinite(x) || !Number.isFinite(y)) return null;
  const pad = 0.35, span = n + 2 * pad;
  const u = (x - box.left) / box.width * span - pad, v = (y - box.top) / box.height * span - pad;
  if (!Number.isFinite(u) || !Number.isFinite(v) || u < -pad || u > n + pad || v < -pad || v > n + pad) return null;
  const column = Math.min(n - 1, Math.max(0, Math.floor(u))), line = Math.min(n - 1, Math.max(0, Math.floor(v)));
  const choices = [
    [Math.abs(v - line), "h", line, column], [Math.abs(v - line - 1), "h", line + 1, column],
    [Math.abs(u - column), "v", line, column], [Math.abs(u - column - 1), "v", line, column + 1],
  ].sort((a, b) => a[0] - b[0]);
  return choices[0][0] <= 0.42 ? choices[0].slice(1) : null;
}
// Native disclosures keep a large loop navigable by row. Patch in place so
// activating an edge preserves focus and the player's open rows.
function loopControls({ clues, h, v, tap }) {
  const states = { ".": "clear", "#": "drawn", x: "crossed" };
  const rows = (kind, edges, direction) => edges.map((row, y) => {
    const title = `${direction} edges, row ${y + 1}`;
    return el("details", "loop-row", { part: kind + y, kids: [
      el("summary", "", { text: title }),
      el("div", "touch-items", { kids: [...row].map((value, x) => {
        const command = tap(kind, y, x);
        return button({
          t: `Column ${x + 1}`, sub: states[value],
          name: `${direction} edge, row ${y + 1}, column ${x + 1}, ${states[value]}`,
          do: command, off: !command,
        }, "", `${kind}-${y}-${x}`);
      }) }),
    ] });
  });
  return el("details", "loop-controls", { part: "loop-controls", kids: [
    el("summary", "", { text: "Text board and edge controls" }),
    el("p", "", { text: "Open a row and activate an edge to draw, cross, then clear it. Rows count from the top and columns from the left." }),
    ...clues.map((row, y) => el("p", "", { text: `Clues, row ${y + 1}: ` +
      [...row].map((value, x) => `column ${x + 1} = ${value === "." ? "blank" : value}`).join(", ") })),
    ...rows("h", h, "Horizontal"),
    ...rows("v", v, "Vertical"),
  ] });
}

function drawLoop(canvas, { n, clues, h, v }) {
  const rawDpr = globalThis.devicePixelRatio;
  const scale = Number.isFinite(rawDpr) && rawDpr > 0 ? Math.max(1, Math.min(3, rawDpr)) : 1;
  const size = Math.round((canvas.clientWidth || 360) * scale);
  canvas.style.setProperty("--ratio", "1");
  if (canvas.width !== size) canvas.width = canvas.height = size;
  const c = canvas.getContext("2d"), pad = 0.35, unit = size / (n + 2 * pad), at = i => (i + pad) * unit;
  c.fillStyle = "#0a1220"; c.fillRect(0, 0, size, size);
  c.textAlign = "center"; c.textBaseline = "middle"; c.lineCap = "round";
  c.font = `700 ${Math.round(unit * 0.48)}px system-ui, sans-serif`;
  clues.forEach((row, y) => [...row].forEach((ch, x) => {
    c.fillStyle = "#14233a"; c.fillRect(at(x) + unit * 0.08, at(y) + unit * 0.08, unit * 0.84, unit * 0.84);
    if (ch === ".") return;
    const around = [h[y][x], h[y + 1][x], v[y][x], v[y][x + 1]].filter(edge => edge === "#").length;
    c.fillStyle = around === Number(ch) ? "#74f7d5" : around > Number(ch) ? "#ff7d8d" : "#e8f4ff";
    c.fillText(ch, at(x) + unit / 2, at(y) + unit * 0.53);
  }));
  const edge = (state, x1, y1, x2, y2) => {
    c.strokeStyle = state === "#" ? "#ffd86b" : "#31496b"; c.lineWidth = unit * (state === "#" ? 0.13 : 0.04);
    if (state !== "x") { c.beginPath(); c.moveTo(at(x1), at(y1)); c.lineTo(at(x2), at(y2)); c.stroke(); return; }
    c.fillStyle = "#8da6c4"; c.fillText("×", at((x1 + x2) / 2), at((y1 + y2) / 2));
  };
  h.forEach((row, y) => [...row].forEach((state, x) => edge(state, x, y, x + 1, y)));
  v.forEach((row, y) => [...row].forEach((state, x) => edge(state, x, y, x, y + 1)));
  c.fillStyle = "#cfe6ff";
  for (let y = 0; y <= n; y++) for (let x = 0; x <= n; x++) { c.beginPath(); c.arc(at(x), at(y), unit * 0.07, 0, 7); c.fill(); }
}

/**
 * One app's touch screen, or null when it has none. `send` delivers commands
 * to the guest and repaints. `active` is false while the game stands still,
 * which holds back repeating buttons but not a first press.
 */
export function createTouch(id, { send, active = () => true }) {
  if (!usesTouchScreen(id)) return null;
  const root = document.createElement("div");
  root.className = "touch-puzzle touch-screen";
  root.dataset.puzzle = id;
  const state = {};
  let screen = null, last = null, held = null, holdEpoch = 0, stopEpoch = 0, painted = "", looping = null, checking = null, refused = false;
  let padStyle = getPadStyle();
  let cmdOpen = false;
  const sticks = new Map();
  let swallowedNodes = new WeakSet();
  let holdAbort = null;
  const holdBag = [];
  const getDoc = () => root.ownerDocument ?? (typeof document !== "undefined" ? document : null);
  const getWin = view => getDoc()?.defaultView ?? view ?? (typeof window !== "undefined" ? window : (typeof globalThis !== "undefined" ? globalThis : null));

  function bindHoldListener(target, type, fn, opts) {
    if (!target || typeof target.addEventListener !== "function") return true;
    try {
      if (opts !== undefined) target.addEventListener(type, fn, opts);
      else target.addEventListener(type, fn);
      holdBag.push([target, type, fn, opts]);
      return true;
    } catch {
      if (opts !== undefined) {
        try {
          target.addEventListener(type, fn);
          holdBag.push([target, type, fn, undefined]);
          return true;
        } catch {
          return false;
        }
      }
      return false;
    }
  }
  function detachHoldGlobals() {
    if (holdAbort) {
      const ac = holdAbort;
      holdAbort = null;
      try { ac.abort(); } catch {}
    }
    while (holdBag.length) {
      const [target, type, fn, opts] = holdBag.pop();
      if (typeof target?.removeEventListener === "function") {
        try {
          target.removeEventListener(type, fn, opts);
        } catch {
          if (opts !== undefined) {
            try { target.removeEventListener(type, fn); } catch {}
          }
        }
      }
    }
  }
  function onHoldClearAll() {
    swallowedNodes = new WeakSet();
    release();
  }
  function onHoldPointerEnd(event) {
    if (!held) return;
    if ((event.pointerId ?? 0) !== held.pointerId) return;
    if (event.type === "pointercancel" && held.node) swallowedNodes.delete(held.node);
    release();
  }
  function onHoldVisibilityChange() {
    if (getDoc()?.hidden) {
      swallowedNodes = new WeakSet();
      release();
    }
  }
  function attachHoldGlobals(view) {
    detachHoldGlobals();
    let opts;
    try {
      holdAbort = typeof AbortController === "function" ? new AbortController() : null;
      opts = holdAbort ? { signal: holdAbort.signal } : undefined;
    } catch {
      holdAbort = null;
      opts = undefined;
    }
    const doc = getDoc();
    const win = getWin(view);
    const ok =
      bindHoldListener(win, "blur", onHoldClearAll, opts) &&
      bindHoldListener(win, "pagehide", onHoldClearAll, opts) &&
      bindHoldListener(win, "pointerup", onHoldPointerEnd, opts) &&
      bindHoldListener(win, "pointercancel", onHoldPointerEnd, opts) &&
      bindHoldListener(doc, "visibilitychange", onHoldVisibilityChange, opts);
    if (!ok) {
      detachHoldGlobals();
      return false;
    }
    return true;
  }

  function isUnderRoot(node) {
    for (let cur = node; cur; cur = cur.parentNode) {
      if (cur === root) return true;
    }
    return false;
  }

  function buildStickMap(grp) {
    const map = {};
    const atToSector = { up: "n", left: "w", down: "s", right: "e", nw: "nw", ne: "ne", sw: "sw", se: "se", mid: "mid" };
    for (const item of grp.items ?? []) {
      const sector = atToSector[item?.at];
      if (sector) map[sector] = item;
    }
    return map;
  }

  function sendStickItem(item) {
    if (!item || item.off || item.do === undefined) return;
    if (typeof item.do === "object" && !Array.isArray(item.do)) {
      Object.assign(state, item.do);
      redraw();
      return;
    }
    if (item.then) Object.assign(state, item.then);
    send(itemCommands(item));
  }

  function isActive() {
    try {
      return Boolean(active());
    } catch {
      return false;
    }
  }

  function destroyStick(slot, entry) {
    sticks.delete(slot);
    entry.cfg.lastSector = null;
    entry.ctrl.destroy();
  }

  function mountStick(slot, grp) {
    const map = buildStickMap(grp);
    const repeat = resolveTouchStickRepeat(grp);
    const stickRelease = Boolean(grp.stickRelease);
    const hasExplicitRepeat = typeof grp?.repeat === "number" && Number.isFinite(grp.repeat) && grp.repeat > 0;
    const existing = sticks.get(slot);
    if (existing && existing.mode === grp.stick && existing.stickRelease === stickRelease) {
      existing.cfg.map = map;
      existing.cfg.repeat = repeat;
      existing.cfg.hasExplicitRepeat = hasExplicitRepeat;
      existing.cfg.stickRelease = stickRelease;
      return;
    }
    if (existing) {
      destroyStick(slot, existing);
    }
    const cfg = { map, repeat, hasExplicitRepeat, stickRelease, lastSector: null };
    const labels = grp.stick === "2way-x"
      ? { w: "◀", e: "▶" }
      : grp.stick === "2way-y"
        ? { n: "▲", s: "▼" }
        : { n: "▲", w: "◀", s: "▼", e: "▶" };
    const ctrl = createVirtualStick({
      container: slot,
      mode: grp.stick,
      labels,
      active: () => isActive() && !getDoc()?.hidden,
      initialDelayMs: () => getStickRepeatConfig().initialDelayMs,
      repeatMs: state => {
        if (cfg.stickRelease || cfg.repeat <= 0) return 0;
        const userCfg = getStickRepeatConfig();
        const opts =
          userCfg.baseMs === DEFAULT_STICK_REPEAT.baseMs && cfg.hasExplicitRepeat
            ? { baseMs: cfg.repeat }
            : {};
        return computeRepeatMs(state, userCfg, opts);
      },
      onChange: cfg.stickRelease
        ? next => {
            if (next.sector === cfg.lastSector) return;
            const prev = cfg.lastSector;
            if (next.sector) {
              if (!isActive()) return;
              cfg.lastSector = next.sector;
              sendStickItem(cfg.map[next.sector]);
            } else {
              cfg.lastSector = null;
              if (prev !== null && cfg.map.mid) {
                sendStickItem(cfg.map.mid);
              }
            }
          }
        : undefined,
      onStep: cfg.stickRelease
        ? undefined
        : sector => {
            sendStickItem(cfg.map[sector]);
          },
    });
    sticks.set(slot, { mode: grp.stick, stickRelease, ctrl, cfg });
  }

  function redraw() { if (last) draw(last); }
  function act(item) {
    if (!item || item.off || item.do === undefined) return;
    if (item.do && typeof item.do === "object" && !Array.isArray(item.do) && item.do.__togglePadStyle) {
      const epoch = stopEpoch;
      release();
      for (const entry of [...sticks.values()]) {
        if (epoch !== stopEpoch) break;
        try {
          entry.ctrl.reset();
        } catch {}
      }
      if (epoch !== stopEpoch || root.isConnected === false || !last) return;
      padStyle = setPadStyle(padStyle === "stick" ? "dpad" : "stick");
      redraw();
      return;
    }
    if (item.do && typeof item.do === "object" && !Array.isArray(item.do) && item.do.__toggleCmdBar) {
      cmdOpen = !cmdOpen;
      redraw();
      if (cmdOpen) {
        const inp = root.querySelector?.(".touch-cmd-field input");
        inp?.focus?.({ preventScroll: true });
      }
      return;
    }
    if (item.loop) { toggleLoop(item); return; }
    if (typeof item.do === "object" && !Array.isArray(item.do)) { Object.assign(state, item.do); redraw(); return; }
    if (item.then) Object.assign(state, item.then);
    const before = painted;
    const epoch = stopEpoch;
    send(itemCommands(item));
    // Some games ignore a move they do not allow. Say so, or the button seems dead.
    clearTimeout(checking);
    checking = null;
    if (epoch !== stopEpoch) return;
    if (root.isConnected === false) {
      if (refused) {
        refused = false;
        painted = "";
        redraw();
      }
      return;
    }
    if (painted !== before) {
      if (refused) {
        refused = false;
        redraw();
      }
      return;
    }
    checking = setTimeout(() => {
      checking = null;
      if (epoch !== stopEpoch) return;
      if (painted === before) refuse(epoch);
    }, 180);
  }
  function refuse(epoch = stopEpoch) {
    if (epoch !== stopEpoch) return;
    if (!root.isConnected) {
      clearTimeout(checking);
      checking = null;
      if (refused) {
        refused = false;
        painted = "";
        redraw();
      }
      return;
    }
    refused = true;
    redraw();
    clearTimeout(checking);
    checking = null;
    if (epoch !== stopEpoch) return;
    if (!root.isConnected) {
      if (refused) {
        refused = false;
        painted = "";
        redraw();
      }
      return;
    }
    checking = setTimeout(() => {
      checking = null;
      if (epoch !== stopEpoch || !refused) return;
      refused = false;
      redraw();
    }, 2200);
  }
  function stopLoop() { clearInterval(looping?.timer); looping = null; }
  function toggleLoop(item) {
    if (looping?.command === item.do) stopLoop();
    else {
      stopLoop();
      looping = { command: item.do, timer: setInterval(() => {
        if (!root.isConnected) return stopLoop();
        if (isActive() && !getDoc()?.hidden) send([item.do]);
      }, item.loop) };
    }
    redraw();
  }
  function release() {
    holdEpoch++;
    detachHoldGlobals();
    clearTimeout(held?.timer);
    clearInterval(held?.timer);
    held = null;
  }
  const itemOf = event => { const node = event.target?.closest?.("button"); return node && root.contains(node) ? live.get(node) : null; };

  root.addEventListener("pointerdown", event => {
    if (event.button > 0 || getDoc()?.hidden) return;
    const node = event.target?.closest?.("button");
    if (node) swallowedNodes.delete(node);
    const item = node && root.contains(node) ? live.get(node) : null;
    if (!item?.repeat || item.off) return;
    release();
    const epoch = holdEpoch;
    const pointerId = event.pointerId ?? 0;
    if (node) swallowedNodes.add(node);
    act(item);
    const now = live.get(node);
    if (epoch !== holdEpoch || !node?.isConnected || !(now?.repeat > 0) || now.off || getDoc()?.hidden) return;
    if (!attachHoldGlobals(event.view)) return;
    try {
      held = { pointerId, node, timer: setTimeout(() => {
        if (epoch !== holdEpoch || !held) return;
        const latest = live.get(node);
        if (!node?.isConnected || !(latest?.repeat > 0) || latest.off || getDoc()?.hidden) {
          release();
          return;
        }
        const tick = () => {
          if (epoch !== holdEpoch || !held) return;
          const cur = live.get(node);
          if (!node?.isConnected || !(cur?.repeat > 0) || cur.off) {
            release();
            return;
          }
          if (isActive() && !getDoc()?.hidden) {
            act(cur);
            if (epoch === holdEpoch && held) {
              const after = live.get(node);
              if (!node?.isConnected || !(after?.repeat > 0) || after.off) release();
            }
          }
        };
        try {
          // An explicit DAS sends the first repeated command at this
          // timeout, then ARR. Preserve the legacy schedule for all other pads.
          if (Number.isFinite(now.repeatStart) && now.repeatStart > 0) tick();
          if (epoch === holdEpoch && held) held.timer = setInterval(tick, latest.repeat);
        } catch {
          release();
        }
      }, Number.isFinite(now.repeatStart) && now.repeatStart > 0 ? now.repeatStart : 260) };
    } catch {
      release();
    }
  });
  for (const name of ["pointerup", "pointercancel", "pointerleave"]) root.addEventListener(name, event => {
    if (name === "pointerleave" && event.target !== root) return;
    if (name === "pointercancel") {
      const node = event.target?.closest?.("button");
      if (node) swallowedNodes.delete(node);
    }
    onHoldPointerEnd(event);
  });
  root.addEventListener("contextmenu", event => { if (itemOf(event)?.repeat) event.preventDefault(); });
  root.addEventListener("click", event => {
    const node = event.target?.closest?.("button");
    const swallowed = Boolean(event.detail && node && swallowedNodes.delete(node));
    const item = itemOf(event);
    // A held button already acted when it was touched. Keyboard clicks have no pointer.
    if (!swallowed && item && !(item.repeat && event.detail)) act(item);
    // Keep the keyboard on the game after a click, but not after Tab and Enter.
    if ((item || swallowed) && event.detail) root.parentNode?.focus?.({ preventScroll: true });
  });
  root.addEventListener("submit", event => {
    event.preventDefault();
    const form = event.target;
    const input = form.querySelector("input"), value = input?.value?.trim?.() ?? "";
    if (!value) return;
    if (form.classList?.contains?.("touch-cmd-field")) {
      input.value = "";
      send([value]);
      return;
    }
    if (!screen?.field) return;
    const commands = typeof screen.field.send === "function" ? screen.field.send(value) : value;
    input.value = "";
    if (commands) send([commands].flat());
  });

  // Boards act on the finger's release so that a page scroll that starts on one
  // is not a move. Boards you draw on follow the finger instead.
  const boards = new WeakMap();
  let brush = "", boardPress = null, boardAbort = null;
  const boardBag = [];
  function detachBoardGlobals() {
    if (boardAbort) {
      const ac = boardAbort;
      boardAbort = null;
      try { ac.abort(); } catch {}
    }
    while (boardBag.length) {
      const [target, type, fn, opts] = boardBag.pop();
      if (typeof target?.removeEventListener === "function") {
        try {
          target.removeEventListener(type, fn, opts);
        } catch {
          if (opts !== undefined) {
            try { target.removeEventListener(type, fn); } catch {}
          }
        }
      }
    }
  }
  function clearBoardPress() {
    boardPress = null;
    brush = "";
    detachBoardGlobals();
  }
  function onBoardWindowEnd(event) {
    if (!boardPress) return;
    if (event && event.type !== "blur" && (event.pointerId ?? 0) !== boardPress.pointerId) return;
    clearBoardPress();
  }
  function attachBoardGlobals(view) {
    detachBoardGlobals();
    let opts;
    try {
      boardAbort = typeof AbortController === "function" ? new AbortController() : null;
      opts = boardAbort ? { signal: boardAbort.signal } : undefined;
    } catch {
      boardAbort = null;
      opts = undefined;
    }
    const win = getWin(view);
    if (!win || typeof win.addEventListener !== "function") return;
    for (const [type, fn] of [
      ["pointerup", onBoardWindowEnd],
      ["pointercancel", onBoardWindowEnd],
      ["blur", onBoardWindowEnd],
    ]) {
      try {
        if (opts !== undefined) win.addEventListener(type, fn, opts);
        else win.addEventListener(type, fn);
        boardBag.push([win, type, fn, opts]);
      } catch {
        if (opts !== undefined) {
          try {
            win.addEventListener(type, fn);
            boardBag.push([win, type, fn, undefined]);
          } catch {}
        }
      }
    }
  }
  function touchBoard(canvas, event, dragging) {
    const board = boards.get(canvas), box = canvas.getBoundingClientRect();
    if (!(box?.width > 0) || !(box?.height > 0) || !board?.tap) return;
    const spot = board.rows ? tileAt(board, box, event.clientX, event.clientY) : edgeAt(board.n, box, event.clientX, event.clientY);
    if (!spot || dragging && spot.join() === brush) return;
    brush = spot.join();
    const wish = board.tap(...spot);
    if (wish) act({ do: wish });
  }
  function watch(canvas) {
    if (canvas.dataset.ready) return;
    canvas.dataset.ready = "1";
    canvas.addEventListener("pointerdown", event => {
      if (event.button > 0 || boardPress) return;
      const pointerId = event.pointerId ?? 0;
      const drag = Boolean(boards.get(canvas)?.drag);
      boardPress = { canvas, pointerId, x: event.clientX, y: event.clientY, drag };
      brush = "";
      attachBoardGlobals(event.view);
      if (!drag) return;
      try { canvas.setPointerCapture?.(event.pointerId); } catch {}
      try {
        touchBoard(canvas, event, false);
      } catch (err) {
        clearBoardPress();
        throw err;
      }
    });
    canvas.addEventListener("pointermove", event => {
      if (!boardPress || boardPress.canvas !== canvas) return;
      if ((event.pointerId ?? 0) !== boardPress.pointerId) return;
      if (!(event.buttons & 1)) {
        if (boardPress.drag) clearBoardPress();
        return;
      }
      if (boards.get(canvas)?.drag) touchBoard(canvas, event, true);
    });
    canvas.addEventListener("pointerup", event => {
      if (!boardPress || boardPress.canvas !== canvas) return;
      if ((event.pointerId ?? 0) !== boardPress.pointerId) return;
      const { x, y } = boardPress;
      clearBoardPress();
      if (!boards.get(canvas)?.drag && Math.hypot(event.clientX - x, event.clientY - y) < 14) touchBoard(canvas, event, false);
    });
    const onBoardCancel = event => {
      if (!boardPress || boardPress.canvas !== canvas) return;
      if (event && (event.pointerId ?? 0) !== boardPress.pointerId) return;
      clearBoardPress();
    };
    canvas.addEventListener("pointercancel", onBoardCancel);
    canvas.addEventListener("lostpointercapture", onBoardCancel);
  }

  function draw({ records, text }) {
    screen = touchScreen(id, records, text, state);
    if (!screen) return false;
    const { status, cells, hex, phrase, groups = [], notes = [], field, guide, shown: words } = screen;
    root.classList.toggle("touch-arcade", !!screen.arcade);
    root.classList.toggle("touch-compact", !!screen.compact);
    const hasStick = groups.some(grp => grp.kind === "pad" && grp.stick && grp.items.length);
    if (hasStick) root.dataset.padStyle = padStyle;
    else delete root.dataset.padStyle;
    patch(root, [
      status && el("strong", "puzzle-status", { text: status, part: "status", attributes: { role: "status" } }),
      ...touchBoards(screen).map((board, i) => el("canvas", ["touch-board", board.drag && "touch-drag", board.small && "touch-small", Array.isArray(board.rows) && board.rows.length && typeof board.rows[0] === "string" && board.rows[0].length && board.rows.length > 1.4 * board.rows[0].length * (board.aspect ?? 1) && "touch-tall"].filter(Boolean).join(" "), {
        part: `board${i}`, attributes: { role: "img", "aria-label": screen.loop ? "Loop board. Open Text board and edge controls for clues and moves." : "Game board. Choose Text in Options to read it." },
        ready: canvas => { boards.set(canvas, board); watch(canvas); if (board.rows) drawTiles(canvas, board, id); else drawLoop(canvas, board); },
      })),
      screen.loop && loopControls(screen.loop),
      cells && el("div", "touch-cells " + (cells.look ?? ""), {
        part: "cells", style: { "--side": String(cells.columns), "--ratio": String(cells.columns / Math.ceil(cells.items.length / cells.columns)) },
        kids: cells.items.map(item => button(item, "touch-cell")),
      }),
      hex && el("div", "touch-hex", { part: "hex", style: { "--side": String(Math.max(...hex.map(line => line.length))) },
        kids: hex.map(line => el("div", "", { kids: line.map(item => button(item, "touch-cell")) })) }),
      phrase && el("div", "touch-phrase", { part: "phrase", kids: phrase.map(word => el("span", "touch-word", { kids: word.map(item => button(item, "")) })) }),
      words && flow(words),
      ...notes.filter(Boolean).map(note => el("p", "deck-note", { text: note })),
      groups.length > 0 && el("div", "touch-groups", { part: "groups", kids: groups.filter(group => group.items.length).map(group =>
        el("div", "touch-group", { attributes: { "data-kind": group.kind, "data-stick": group.stick, role: "group", "aria-label": group.label }, kids: [
          group.label && el("span", "touch-title", { text: group.label }),
          group.kind === "pad" && group.stick && el("div", "touch-stick-slot", { part: "stick", ready: slot => mountStick(slot, group) }),
          el("div", "touch-items", { style: { "--across": String(group.items.length > 6 ? 5 : group.items.length) }, kids: group.items.map(item => button(item.loop ? { ...item, on: looping?.command === item.do } : item, "", item.at)) }),
        ] })) }),
      hasStick && el("div", "touch-pad-bar", { part: "padbar", kids: [
        el("button", "touch-pad-toggle", {
          part: "padtoggle",
          text: padStyle === "stick" ? "Pad: Stick" : "Pad: D-pad",
          attributes: { type: "button", "aria-pressed": String(padStyle === "stick") },
          item: { do: { __togglePadStyle: true } },
        }),
        el("div", "touch-stick-config-slot", {
          part: "stickconfig",
          ready: slot => {
            if (slot.childNodes?.length) return;
            const doc = getDoc();
            if (typeof doc?.createElement !== "function") return;
            const ctrl = createStickConfigControls(doc);
            slot.replaceChildren?.(ctrl.wrap) ?? slot.append?.(ctrl.wrap);
          },
        }),
      ] }),
      refused && el("p", "touch-refused", { part: "refused", text: "Nothing changed.", attributes: { role: "status" } }),
      field && el("form", "touch-field", { part: "field", kids: [
        el("input", "", { attributes: { "aria-label": field.label, placeholder: field.hint ?? field.label, autocomplete: "off",
          autocapitalize: "off", spellcheck: "false", inputmode: field.mode, maxlength: field.max ?? 200 } }),
        el("button", "", { text: field.go ?? "Send", attributes: { type: "submit" } }),
      ] }),
      !field && el("div", "touch-cmd-wrap", { part: "cmdwrap", kids: [
        el("button", "touch-cmd-toggle", {
          part: "cmdtoggle",
          text: cmdOpen ? "Hide Cmd" : "Cmd",
          attributes: { type: "button", "aria-pressed": String(cmdOpen), "aria-label": "Toggle custom command input" },
          item: { do: { __toggleCmdBar: true } },
        }),
        cmdOpen && el("form", "touch-field touch-cmd-field", { part: "cmdfield", kids: [
          el("input", "", { attributes: { "aria-label": "Custom command", placeholder: "Type a command or word…", autocomplete: "off",
            autocapitalize: "off", spellcheck: "false", maxlength: 200 } }),
          el("button", "", { text: "Send", attributes: { type: "submit" } }),
        ] }),
      ] }),
      guide && el("p", "puzzle-guide", { text: guide }),
    ]);
    for (const [slot, entry] of [...sticks.entries()]) {
      if (!isUnderRoot(slot)) {
        destroyStick(slot, entry);
      }
    }
    return true;
  }

  return {
    /** Draw the guest's state. False means this state has no touch screen: show its text. */
    paint(surface, records, text) {
      const key = JSON.stringify([text, records]);
      if (root.parentNode !== surface || surface.childNodes.length !== 1) surface.replaceChildren(root);
      last = { records, text };
      if (key === painted && screen) return true;
      painted = key;
      clearTimeout(checking);
      checking = null;
      refused = false;
      return draw(last);
    },
    /** Press the letter, digit, Enter or Backspace that a keyboard key stands for. False when this screen has none. */
    key(name) {
      const typed = (screen?.groups ?? []).filter(({ kind }) => ["digits", "keys", "letters"].includes(kind)).flatMap(({ items }) => items);
      if (!typed.length || !/^([a-z0-9]|Enter|Backspace)$/i.test(name)) return false;
      const labels = { Enter: ["Enter", "Guess", "Play word"], Backspace: ["⌫", "Erase", "Back", "Delete"] }[name] ?? [name.toUpperCase()];
      act(touchItems(name.length > 1 ? screen : { groups: [{ items: typed }] }).find(item => labels.includes(item.t)));
      return true;
    },
    stop() {
      stopEpoch++;
      swallowedNodes = new WeakSet();
      clearBoardPress();
      release();
      stopLoop();
      clearTimeout(checking);
      checking = null;
      refused = false;
      painted = "";
      last = null;
      screen = null;
      for (const [slot, entry] of [...sticks.entries()]) destroyStick(slot, entry);
    },
    state,
  };
}
