/**
 * Safe DOM renderer for `roc-web-wasm` views.
 *
 * Renders Screen JSON v1 documents (`Screen.render_json` / `Screen.render_rows_json`
 * with xterm-256 palette colours, bold style spans, and semantic token overlays),
 * Semantic JSON v1 trees, Form v1 surfaces, Widget v1 surfaces, and plain-text
 * views using pure `createElement` / `textContent` DOM nodes (zero raw HTML
 * string injection).
 */

// ABI contract (`../ABI.md`, `web_view`/`web_layout`; `../../roc-world/ABI.md`,
// `plaza_view`/`plaza_layout`): consumes UTF-8 view payloads parsed by
// `./runtime.mjs` (`parseView`) and caps nested semantic trees at
// `MAX_SEMANTIC_DEPTH = 64` (matching `RocJson.max_nesting_depth`).
import { parseView } from "./runtime.mjs";

const MAX_SEMANTIC_DEPTH = 64;

const XTERM_PALETTE = (() => {
  const basic = [
    "#111318",
    "#c94a4a",
    "#4ec97b",
    "#e5c07b",
    "#61afef",
    "#c678dd",
    "#56b6c2",
    "#d0d7de",
    "#6e7681",
    "#ff6b6b",
    "#69db7c",
    "#ffd43b",
    "#74c0fc",
    "#da77f2",
    "#66d9e8",
    "#f8fafc",
  ];
  const palette = new Array(256).fill(null);
  for (let i = 1; i < 16; i++) palette[i] = basic[i];
  for (let i = 16; i <= 231; i++) {
    const v = i - 16;
    const level = (c) => (c === 0 ? 0 : 55 + c * 40);
    const r = level(Math.floor(v / 36));
    const g = level(Math.floor((v % 36) / 6));
    const b = level(v % 6);
    palette[i] = `#${[r, g, b].map((p) => p.toString(16).padStart(2, "0")).join("")}`;
  }
  for (let i = 232; i < 256; i++) {
    const gray = 8 + (i - 232) * 10;
    palette[i] = `#${gray.toString(16).padStart(2, "0").repeat(3)}`;
  }
  return Object.freeze(palette);
})();

/**
 * Semantic style tokens mirroring `id_core::world_presentation::StyleToken`.
 * Tokens override foreground and bold of overlapping style spans while
 * retaining their background colour.
 */
export const STYLE_TOKENS = Object.freeze({
  emphasis: Object.freeze({ fg: 0, bold: true }),
  muted: Object.freeze({ fg: 8, bold: false }),
  heading: Object.freeze({ fg: 0, bold: true }),
  code: Object.freeze({ fg: 14, bold: false }),
  warning: Object.freeze({ fg: 11, bold: true }),
  success: Object.freeze({ fg: 10, bold: false }),
  link: Object.freeze({ fg: 12, bold: false }),
});

/**
 * Convert an xterm-256 colour index (`1..=255`) into a hex colour string,
 * or `null` for `0` (presenter default) and out-of-range values.
 * @param {number} index
 * @returns {string | null}
 */
export function xtermColor(index) {
  if (!Number.isInteger(index) || index <= 0 || index > 255) return null;
  return XTERM_PALETTE[index] ?? null;
}

/**
 * Resolve the owning Document for DOM node creation.
 * @param {Element | ShadowRoot | null | undefined} container
 * @returns {Document}
 */
function getDoc(container) {
  const docRef = container?.ownerDocument ?? globalThis.document;
  if (!docRef) {
    throw new Error(
      "renderer requires a DOM document (container.ownerDocument or globalThis.document)",
    );
  }
  return docRef;
}

function own(obj, key) {
  if (!obj || typeof obj !== "object") return undefined;
  return Object.hasOwn(obj, key) ? obj[key] : undefined;
}

/**
 * Resolve span length from canonical `length` (`Screen.roc` / `StyleSpan`)
 * with backward-compatible fallback to legacy `len`.
 * @param {{ length?: number, len?: number } | null | undefined} span
 * @returns {number | undefined}
 */
function resolveSpanLength(span) {
  if (!span || typeof span !== "object") return undefined;
  const canonical = own(span, "length");
  return typeof canonical === "number" ? canonical : own(span, "len");
}

const CTRL_MULTILINE_RE = /[\x00-\x08\x0b\x0c\x0e-\x1f\x7f-\x9f]/g;
const CTRL_SINGLELINE_RE = /[\x00-\x1f\x7f-\x9f]/g;

/**
 * Convert a primitive value (`string`, `number`, `boolean`, `bigint`) to a
 * string without ever invoking `.toString()` or `.valueOf()` on objects
 * (preventing `TypeError: Cannot convert object to primitive value` on
 * untrusted JSON like `{"toString": null, "valueOf": null}`).
 * @param {unknown} v
 * @param {string} [fallback=""]
 * @returns {string}
 */
export function safeString(v, fallback = "") {
  if (typeof v === "string") return v;
  if (typeof v === "number" || typeof v === "boolean" || typeof v === "bigint") {
    return String(v);
  }
  return fallback;
}

/**
 * Return the string representation of the first primitive value in `candidates`,
 * skipping `null`, `undefined`, and non-primitive objects safely.
 * @param {unknown[]} candidates
 * @param {string} [fallback=""]
 * @returns {string}
 */
function firstPrimitiveString(candidates, fallback = "") {
  for (const c of candidates) {
    if (typeof c === "string") return c;
    if (typeof c === "number" || typeof c === "boolean" || typeof c === "bigint") {
      return String(c);
    }
  }
  return fallback;
}

/**
 * Safely parse a number from a `number` or numeric `string` without invoking
 * `Number()` on arbitrary objects.
 * @param {unknown} v
 * @returns {number}
 */
function safeNumber(v) {
  if (typeof v === "number") return v;
  if (typeof v === "string") {
    const trimmed = v.trim();
    if (!trimmed) return Number.NaN;
    return Number(trimmed);
  }
  return Number.NaN;
}

/**
 * Strip unsafe C0/C1 control characters (including ESC `\x1b` and C1 CSI `\x9b`),
 * preserving `\t`, `\n`, `\r` when `multiline` is true.
 * @param {string} str
 * @param {boolean} [multiline=true]
 * @returns {string}
 */
export function sanitizeControlChars(str, multiline = true) {
  if (typeof str !== "string" || !str) return "";
  return str.replace(multiline ? CTRL_MULTILINE_RE : CTRL_SINGLELINE_RE, "");
}

/**
 * Primitive-safe string conversion + C0/C1 control-character sanitization.
 * @param {unknown} v
 * @param {string} [fallback=""]
 * @param {boolean} [multiline=true]
 * @returns {string}
 */
function safeText(v, fallback = "", multiline = true) {
  return sanitizeControlChars(safeString(v, fallback), multiline);
}

/**
 * Replace C0/C1 control characters in screen rows with a plain space so no raw
 * terminal escape sequences or control codes reach rendered text.
 * @param {string} ch
 * @returns {string}
 */
function sanitizeScreenChar(ch) {
  const code = ch.charCodeAt(0);
  if (code <= 0x1f || (code >= 0x7f && code <= 0x9f)) {
    return " ";
  }
  return ch;
}

/**
 * Coerce a colour index to a valid byte (`0..=255`), defaulting to `0`.
 * @param {unknown} v
 * @returns {number}
 */
function safeColorIndex(v) {
  return Number.isInteger(v) && v >= 0 && v <= 255 ? v : 0;
}

/**
 * Validate whether a URL is safe for `href` / `src` attributes and WASM fetches.
 * Permits relative paths (`/`, `#`, `./`, `../`) and `https:`, `http:`, `id:`.
 * Rejects C0/C1 control characters, protocol-relative URLs (`//...`, `/\...`),
 * and unsafe schemes (`javascript:`, `vbscript:`, `data:`).
 * @param {unknown} url
 * @returns {boolean}
 */
export function isSafeUrl(url) {
  if (typeof url !== "string") return false;
  for (let i = 0; i < url.length; i++) {
    const c = url.charCodeAt(i);
    if (c <= 0x1f || (c >= 0x7f && c <= 0x9f)) return false;
  }
  const trimmed = url.trim();
  if (!trimmed) return false;
  if (
    trimmed.startsWith("/") ||
    trimmed.startsWith("#") ||
    trimmed.startsWith("./") ||
    trimmed.startsWith("../")
  ) {
    return !trimmed.startsWith("//") && !trimmed.startsWith("/\\");
  }
  const lower = trimmed.toLowerCase();
  if (lower.startsWith("https://") || lower.startsWith("http://")) {
    const rest = trimmed.slice(lower.indexOf("://") + 3);
    const authority = rest.split(/[/?#]/, 1)[0];
    return authority.length > 0 && !authority.includes("\\");
  }
  if (lower.startsWith("id:")) {
    const body = trimmed.slice(3);
    if (!body || body === "//") return false;
    return !body.startsWith("\\");
  }
  return false;
}

/**
 * Sanitize an identifier used in CSS class names.
 * @param {unknown} value
 * @param {string} fallback
 * @returns {string}
 */
function safeClassToken(value, fallback = "default") {
  if (typeof value !== "string") return fallback;
  const cleaned = value.toLowerCase().replace(/[^a-z0-9_-]/g, "");
  return cleaned || fallback;
}

/**
 * Read an own attribute from either `node.attrs[key]` or top-level `node[key]`.
 * Never walks `Object.prototype`.
 * @param {Record<string, unknown>} node
 * @param {string} key
 * @returns {unknown}
 */
function getAttr(node, key) {
  if (!node || typeof node !== "object") return undefined;
  const attrs = own(node, "attrs");
  if (attrs && typeof attrs === "object" && Object.hasOwn(attrs, key)) {
    return attrs[key];
  }
  return Object.hasOwn(node, key) ? node[key] : undefined;
}

/**
 * Read an own property strictly from `node.attrs` (never falls back to
 * top-level `node[key]` and never walks `Object.prototype`).
 * @param {Record<string, unknown>} node
 * @param {string} key
 * @returns {unknown}
 */
function getOwnAttrOnly(node, key) {
  if (!node || typeof node !== "object") return undefined;
  const attrs = own(node, "attrs");
  if (attrs && typeof attrs === "object" && Object.hasOwn(attrs, key)) {
    return attrs[key];
  }
  return undefined;
}

/**
 * Render a Screen JSON v1 document into `container`.
 *
 * Supports canonical `span.length` (`Screen.roc` / `world_presentation.rs`)
 * as well as legacy `span.len`, clamps unsorted/overlapping/out-of-bounds
 * spans without duplicating or dropping characters, slices by Unicode scalar
 * value (`Array.from`) matching `Screen.roc`, sanitizes C0/C1 control codes,
 * and overlays `doc.tokens` semantic style spans.
 *
 * @param {HTMLElement} container
 * @param {{
 *   width?: number,
 *   height?: number,
 *   rows?: string[],
 *   styles?: Array<Array<{ x: number, length?: number, len?: number, fg?: number, bg?: number, bold?: boolean }>>,
 *   tokens?: Array<Array<{ x: number, length?: number, len?: number, token: string }>>,
 * }} doc
 */
export function renderScreen(container, doc) {
  const docRef = getDoc(container);
  const rawRows = own(doc, "rows");
  const rawStyles = own(doc, "styles");
  const rawTokenRows = own(doc, "tokens");
  const rawWidth = own(doc, "width");
  const rawHeight = own(doc, "height");
  const rows = Array.isArray(rawRows) ? rawRows : [];
  const styles = Array.isArray(rawStyles) ? rawStyles : [];
  const tokens = Array.isArray(rawTokenRows) ? rawTokenRows : [];
  const width = Number.isInteger(rawWidth) && rawWidth > 0 ? rawWidth : 0;
  const height = Number.isInteger(rawHeight) && rawHeight > 0 ? rawHeight : rows.length;

  const pre = docRef.createElement("div");
  pre.className = "screen-grid";
  pre.style.setProperty("--screen-cols", String(width));

  for (let y = 0; y < height; y++) {
    const rowEl = docRef.createElement("div");
    rowEl.className = "screen-row";
    const rowVal = Object.hasOwn(rows, y) ? rows[y] : undefined;
    const rowText = typeof rowVal === "string" ? rowVal : "";
    const chars = Array.from(rowText, sanitizeScreenChar);
    while (chars.length < width) chars.push(" ");
    const n = chars.length;

    const fgArr = new Uint8Array(n);
    const bgArr = new Uint8Array(n);
    const boldArr = new Uint8Array(n);
    const paintedArr = new Uint8Array(n);
    const tokenArr = new Array(n).fill(null);

    const styleRow = Object.hasOwn(styles, y) ? styles[y] : undefined;
    const rawSpans = Array.isArray(styleRow) ? styleRow : [];
    const normalizedSpans = [];
    for (let idx = 0; idx < rawSpans.length; idx++) {
      if (!Object.hasOwn(rawSpans, idx)) continue;
      const s = rawSpans[idx];
      const rawLen = resolveSpanLength(s);
      const sx = own(s, "x");
      if (
        !s ||
        typeof s !== "object" ||
        typeof sx !== "number" ||
        !Number.isFinite(sx) ||
        typeof rawLen !== "number" ||
        !Number.isFinite(rawLen)
      ) {
        continue;
      }
      const x = Math.trunc(sx);
      const len = Math.trunc(rawLen);
      if (len <= 0) continue;
      const fg = safeColorIndex(own(s, "fg"));
      const bg = safeColorIndex(own(s, "bg"));
      const bold = own(s, "bold") ? 1 : 0;
      if (fg === 0 && bg === 0 && !bold) continue;
      normalizedSpans.push({
        idx,
        x,
        len,
        fg,
        bg,
        bold,
      });
    }
    normalizedSpans.sort((a, b) => a.x - b.x || a.idx - b.idx);

    for (const span of normalizedSpans) {
      const start = Math.max(0, Math.min(span.x, n));
      const end = Math.max(start, Math.min(span.x + span.len, n));
      for (let col = start; col < end; col++) {
        if (!paintedArr[col]) {
          paintedArr[col] = 1;
          fgArr[col] = span.fg;
          bgArr[col] = span.bg;
          boldArr[col] = span.bold;
        }
      }
    }

    const tokenRow = Object.hasOwn(tokens, y) ? tokens[y] : undefined;
    const rawTokens = Array.isArray(tokenRow) ? tokenRow : [];
    const normalizedTokens = [];
    for (let idx = 0; idx < rawTokens.length; idx++) {
      if (!Object.hasOwn(rawTokens, idx)) continue;
      const t = rawTokens[idx];
      const rawLen = resolveSpanLength(t);
      const tx = own(t, "x");
      const tokenName = own(t, "token");
      if (
        !t ||
        typeof t !== "object" ||
        typeof tx !== "number" ||
        !Number.isFinite(tx) ||
        typeof rawLen !== "number" ||
        !Number.isFinite(rawLen) ||
        typeof tokenName !== "string" ||
        !Object.hasOwn(STYLE_TOKENS, tokenName)
      ) {
        continue;
      }
      const x = Math.trunc(tx);
      const len = Math.trunc(rawLen);
      if (len <= 0) continue;
      normalizedTokens.push({ idx, x, len, token: tokenName });
    }
    normalizedTokens.sort((a, b) => a.x - b.x || a.idx - b.idx);

    for (const tSpan of normalizedTokens) {
      const def = STYLE_TOKENS[tSpan.token];
      const start = Math.max(0, Math.min(tSpan.x, n));
      const end = Math.max(start, Math.min(tSpan.x + tSpan.len, n));
      for (let col = start; col < end; col++) {
        tokenArr[col] = tSpan.token;
        fgArr[col] = def.fg;
        boldArr[col] = def.bold ? 1 : 0;
        // Retain bgArr[col] per world_presentation.rs contract.
      }
    }

    let col = 0;
    while (col < n) {
      const runFg = fgArr[col];
      const runBg = bgArr[col];
      const runBold = boldArr[col];
      const runToken = tokenArr[col];
      let end = col + 1;
      while (
        end < n &&
        fgArr[end] === runFg &&
        bgArr[end] === runBg &&
        boldArr[end] === runBold &&
        tokenArr[end] === runToken
      ) {
        end++;
      }

      const runText = chars.slice(col, end).join("");
      if (runFg === 0 && runBg === 0 && runBold === 0 && runToken === null) {
        rowEl.append(docRef.createTextNode(runText));
      } else {
        const el = docRef.createElement("span");
        el.className = "screen-span";
        el.textContent = runText;
        const fgColor = xtermColor(runFg);
        const bgColor = xtermColor(runBg);
        if (fgColor) {
          el.style.color = fgColor;
          el.dataset.fg = String(runFg);
        }
        if (bgColor) {
          el.style.backgroundColor = bgColor;
          el.dataset.bg = String(runBg);
        }
        if (runBold) {
          el.style.fontWeight = "700";
          el.classList.add("screen-bold");
        }
        if (runToken !== null) {
          el.dataset.token = runToken;
          el.classList.add(`screen-token-${runToken}`);
        }
        rowEl.append(el);
      }
      col = end;
    }

    pre.append(rowEl);
  }

  container.replaceChildren(pre);
}

/**
 * Render a plain-text view into `container`.
 * When the view matches the 9-cell tic-tac-toe wire format, also renders a
 * clickable 3x3 board alongside the canonical text view.
 * @param {HTMLElement} container
 * @param {string} text
 * @param {{ onInput?: (input: string) => void }} [opts]
 */
export function renderPlainText(container, text, opts = {}) {
  const docRef = getDoc(container);
  const str = safeText(text, "", true);
  const wrapper = docRef.createElement("div");
  wrapper.className = "plain-view";

  // Tic-Tac-Toe's first line is its board; any lines after it are its
  // scoreboard and help, kept in the plain text below the grid.
  const tttMatch = /^([XO-]{9})\s+plays=(\d+)\s+(.*)$/.exec(str.trim().split("\n")[0]);
  if (tttMatch) {
    const [, board, plays, status] = tttMatch;
    const grid = docRef.createElement("div");
    grid.className = "ttt-grid";
    for (let i = 0; i < 9; i++) {
      const ch = board[i];
      const btn = docRef.createElement("button");
      btn.type = "button";
      btn.className = `ttt-cell ${ch === "X" ? "ttt-x" : ch === "O" ? "ttt-o" : "ttt-empty"}`;
      btn.textContent = ch === "-" ? String(i) : ch;
      btn.disabled = ch !== "-" || status.startsWith("winner=");
      btn.addEventListener("click", () => opts.onInput?.(String(i)));
      grid.append(btn);
    }
    const meta = docRef.createElement("div");
    meta.className = "ttt-status";
    meta.textContent = `Plays: ${plays} · ${status.replace("=", ": ")}`;
    wrapper.append(grid, meta);
  }

  const pre = docRef.createElement("pre");
  pre.className = "plain-pre";
  pre.textContent = str;
  wrapper.append(pre);

  container.replaceChildren(wrapper);
}

const SAFE_INPUT_TYPES = new Set([
  "text",
  "password",
  "number",
  "checkbox",
  "date",
  "email",
  "file",
  "search",
  "url",
]);

/** Tones a semantic/2 `badge` or `toast` may carry; anything else is `info`. */
const SEMANTIC_TONES = new Set(["info", "success", "warning", "error"]);

/** The most points a semantic/2 `sparkline` may carry. */
const MAX_SPARKLINE_POINTS = 512;

/** Glyphs for a sparkline drawn as text, lowest to highest (matches `id-render`). */
const SPARKLINE_RAMP = ["\u2581", "\u2582", "\u2583", "\u2584", "\u2585", "\u2586", "\u2587", "\u2588"];

/**
 * @param {unknown} tone
 * @returns {string}
 */
function semanticTone(tone) {
  return typeof tone === "string" && SEMANTIC_TONES.has(tone) ? tone : "info";
}

/**
 * A finite number from a JSON number or a numeric string, else `null`.
 * @param {unknown} raw
 * @returns {number | null}
 */
function semanticNumber(raw) {
  if (typeof raw === "number") return Number.isFinite(raw) ? raw : null;
  if (typeof raw !== "string" || raw.trim() === "") return null;
  const n = Number(raw.trim());
  return Number.isFinite(n) ? n : null;
}

/**
 * Format a number the way `id-render` does: at most three decimals, no
 * trailing zeros, and never `-0`.
 * @param {number} n
 * @returns {string}
 */
function formatSemanticNumber(n) {
  if (Math.abs(n) >= 1e21) return String(n).replace("e+", "e");
  const rounded = Math.round(n * 1000) / 1000;
  const text = String(Number(rounded.toFixed(3)));
  return text === "-0" ? "0" : text;
}

/** Fraction of a finite range, even when subtracting the endpoints overflows. */
function finiteSemanticFraction(value, min, max) {
  const span = max - min;
  if (Number.isFinite(span)) return (value - min) / span;
  return (value * 0.5 - min * 0.5) / (max * 0.5 - min * 0.5);
}

/**
 * Parse sparkline points: comma-separated finite numbers, 1 to 512 of them.
 * @param {unknown} raw
 * @returns {number[] | null}
 */
function parseSparklinePoints(raw) {
  if (typeof raw !== "string") return null;
  const parts = raw.split(",");
  if (parts.length === 0 || parts.length > MAX_SPARKLINE_POINTS) return null;
  const out = [];
  for (const part of parts) {
    const n = semanticNumber(part);
    if (n === null) return null;
    out.push(n);
  }
  return out;
}

/**
 * A native `<meter>` plus its numbers as visible text, so the value is
 * readable without the bar.
 * @param {Document} docRef
 * @param {unknown} node
 * @returns {HTMLElement}
 */
function buildSemanticMeter(docRef, node) {
  const wrap = docRef.createElement("div");
  wrap.className = "sem-meter";
  const rawLabel = getAttr(node, "label");
  const label = (typeof rawLabel === "string" ? sanitizeControlChars(rawLabel, true) : "") || "Meter";
  const rawUnit = getAttr(node, "unit");
  const unit = typeof rawUnit === "string" ? sanitizeControlChars(rawUnit, true) : "";
  const value = semanticNumber(getAttr(node, "value"));
  const max = semanticNumber(getAttr(node, "max"));
  const min = getAttr(node, "min") === undefined ? 0 : semanticNumber(getAttr(node, "min"));
  const caption = docRef.createElement("span");
  caption.className = "sem-meter-label";
  caption.textContent = label;
  wrap.append(caption);
  if (value === null || max === null || min === null || max <= min) {
    wrap.append(docRef.createTextNode(": unknown"));
    return wrap;
  }
  const meter = docRef.createElement("meter");
  meter.setAttribute("min", formatSemanticNumber(min));
  meter.setAttribute("max", formatSemanticNumber(max));
  meter.setAttribute("value", formatSemanticNumber(value));
  meter.setAttribute("aria-label", label);
  const clamped = Math.min(Math.max(value, min), max);
  const percent = Math.floor(finiteSemanticFraction(clamped, min, max) * 100);
  const numbers = docRef.createElement("span");
  numbers.className = "sem-meter-value";
  const suffix = unit ? ` ${unit}` : "";
  numbers.textContent = `${formatSemanticNumber(value)}/${formatSemanticNumber(max)}${suffix} (${percent}%)`;
  wrap.append(meter, numbers);
  return wrap;
}

/**
 * Keys that open, close or move focus from a disclosure summary. The
 * viewer's own key handlers send keys to the app and cancel them, so stop
 * these at the summary and leave their native action alone.
 */
const DISCLOSURE_KEYS = new Set(["Enter", " ", "Spacebar", "Tab"]);

function keepDisclosureKeys(summary) {
  summary.addEventListener("keydown", (event) => {
    if (DISCLOSURE_KEYS.has(event?.key)) event.stopPropagation?.();
  });
}

function firstChildTagged(el, tag) {
  for (const child of el?.childNodes ?? []) {
    if (child?.tagName === tag) return child;
  }
  return null;
}

/**
 * Give every tree branch's `<details>` a key made of its containing tree,
 * position and label path, so a rebuilt view can find the branch it replaces.
 * Two trees with identical branch layouts must never share a key: each
 * `.sem-tree` contributes its document-order index and title to the prefix,
 * so identical labels and positions in separate trees stay distinct. A title
 * or order change only loses carried state, never hands it to another tree.
 */
function assignTreeKeys(el, prefix, state = { trees: 0 }) {
  let index = 0;
  for (const child of el?.childNodes ?? []) {
    if (child?.nodeType !== 1) continue;
    if (child.classList?.contains("sem-tree")) {
      const title = child.getAttribute?.("aria-label") ?? "";
      const treePrefix = `${prefix}/tree:${state.trees}:${title}`;
      state.trees += 1;
      assignTreeKeys(child, treePrefix, state);
      continue;
    }
    if (child.classList?.contains("sem-tree-item")) {
      const details = firstChildTagged(child, "DETAILS");
      const label = details
        ? (firstChildTagged(details, "SUMMARY")?.textContent ?? "")
        : child.textContent;
      const key = `${prefix}/${index}:${label}`;
      index++;
      if (details) {
        details.dataset.treeKey = key;
        assignTreeKeys(firstChildTagged(details, "UL"), key, state);
      }
    } else {
      assignTreeKeys(child, prefix, state);
    }
  }
}

function collectTreeBranches(el, out) {
  for (const child of el?.childNodes ?? []) {
    if (child?.nodeType !== 1) continue;
    if (child.tagName === "DETAILS" && typeof child.dataset?.treeKey === "string") {
      out.set(child.dataset.treeKey, child);
    }
    collectTreeBranches(child, out);
  }
  return out;
}

/**
 * Carry the reader's open or closed choice over to the rebuilt branch, as
 * long as the app has not changed that branch's own `expanded` value.
 */
function keepTreeExpansion(oldRoot, newRoot) {
  assignTreeKeys(newRoot, "");
  const previous = collectTreeBranches(oldRoot, new Map());
  if (previous.size === 0) return;
  for (const [key, details] of collectTreeBranches(newRoot, new Map())) {
    const old = previous.get(key);
    if (!old || old.dataset.initialOpen !== details.dataset.initialOpen) continue;
    const open = old.hasAttribute("open");
    if (open) details.setAttribute("open", "");
    else details.removeAttribute("open");
    details.parentNode?.setAttribute?.("aria-expanded", open ? "true" : "false");
  }
}

/**
 * A sparkline as a glyph ramp with a summary, plus every value in a
 * table, so nothing depends on seeing the shape.
 * @param {Document} docRef
 * @param {unknown} node
 * @returns {HTMLElement}
 */
function buildSemanticSparkline(docRef, node) {
  const fig = docRef.createElement("figure");
  fig.className = "sem-sparkline";
  const rawTitle = getAttr(node, "title");
  const title = (typeof rawTitle === "string" ? sanitizeControlChars(rawTitle, true) : "") || "Series";
  const points = parseSparklinePoints(getAttr(node, "points"));
  const caption = docRef.createElement("figcaption");
  if (!points) {
    caption.textContent = `${title}: no data`;
    fig.append(caption);
    return fig;
  }
  const lo = Math.min(...points);
  const hi = Math.max(...points);
  const span = hi - lo;
  const glyphs = points
    .map((v) => {
      if (span <= 0) return SPARKLINE_RAMP[SPARKLINE_RAMP.length / 2];
      const idx = Math.round(finiteSemanticFraction(v, lo, hi) * (SPARKLINE_RAMP.length - 1));
      return SPARKLINE_RAMP[Math.min(Math.max(idx, 0), SPARKLINE_RAMP.length - 1)];
    })
    .join("");
  const summary = `min ${formatSemanticNumber(lo)}, max ${formatSemanticNumber(hi)}, last ${formatSemanticNumber(points[points.length - 1])}`;
  caption.textContent = `${title}: ${summary}`;
  const line = docRef.createElement("span");
  line.className = "sem-sparkline-glyphs";
  line.setAttribute("role", "img");
  line.setAttribute("aria-label", `${title}: ${summary}`);
  line.textContent = glyphs;
  const details = docRef.createElement("details");
  const detailsSummary = docRef.createElement("summary");
  detailsSummary.textContent = "Values";
  keepDisclosureKeys(detailsSummary);
  const table = docRef.createElement("table");
  const row = docRef.createElement("tr");
  for (const v of points) {
    const cell = docRef.createElement("td");
    cell.textContent = formatSemanticNumber(v);
    row.append(cell);
  }
  table.append(row);
  details.append(detailsSummary, table);
  fig.append(line, caption, details);
  return fig;
}

/**
 * Recursively lower a single semantic/1 or semantic/2 node into safe DOM nodes.
 * @param {Document} docRef
 * @param {unknown} node
 * @param {{ onAction?: (action: string, node?: unknown) => void, onInput?: (input: string) => void, onNavigate?: (href: string, node?: unknown) => void, onFormSubmit?: (payload: unknown) => void }} opts
 * @param {number} depth
 * @returns {Node | null}
 */
function buildSemanticNode(docRef, node, opts, depth) {
  if (depth > MAX_SEMANTIC_DEPTH || node === null || node === undefined) {
    return null;
  }
  if (typeof node === "string" || typeof node === "number" || typeof node === "boolean") {
    return docRef.createTextNode(sanitizeControlChars(String(node), true));
  }
  if (typeof node !== "object") {
    return null;
  }

  const ownKind = own(node, "kind");
  const ownType = own(node, "type");
  const kind =
    typeof ownKind === "string"
      ? ownKind
      : typeof ownType === "string"
        ? ownType
        : "text";
  const rawChildren = own(node, "children");
  const children = Array.isArray(rawChildren) ? rawChildren : [];
  const ownText = own(node, "text");
  const attrText = getAttr(node, "text");
  const rawTextVal =
    typeof ownText === "string"
      ? ownText
      : typeof attrText === "string"
        ? attrText
        : null;
  const textVal = rawTextVal !== null ? sanitizeControlChars(rawTextVal, true) : null;

  const REF_TOKEN_RE = /(\[\[([^\]\r\n]{1,160})\]\]|@ref\(([^)\r\n]{1,160})\))/g;

  const appendTextWithRefs = (target, text) => {
    if (!text) return;
    if (kind === "code" || kind === "raw") {
      target.append(docRef.createTextNode(text));
      return;
    }
    REF_TOKEN_RE.lastIndex = 0;
    let last = 0;
    let match;
    let found = false;
    while ((match = REF_TOKEN_RE.exec(text)) !== null) {
      found = true;
      if (match.index > last) {
        target.append(docRef.createTextNode(text.slice(last, match.index)));
      }
      const refTarget = (match[2] ?? match[3] ?? "").trim();
      const btn = docRef.createElement("button");
      btn.type = "button";
      btn.className = "id-ref-token";
      btn.setAttribute("data-link-ref", refTarget);
      if (btn.dataset) btn.dataset.linkRef = refTarget;
      btn.textContent = match[0];
      target.append(btn);
      last = match.index + match[0].length;
    }
    if (!found) {
      target.append(docRef.createTextNode(text));
    } else if (last < text.length) {
      target.append(docRef.createTextNode(text.slice(last)));
    }
  };

  const applyOpacity = (el) => {
    const rawOpacity = safeNumber(getAttr(node, "opacity"));
    if (Number.isFinite(rawOpacity) && el?.style) {
      el.style.opacity = String(Math.max(0.05, Math.min(1, rawOpacity)));
    }
  };

  const appendChildren = (target) => {
    applyOpacity(target);
    if (textVal !== null && children.length === 0) {
      appendTextWithRefs(target, textVal);
    }
    for (let i = 0; i < children.length; i++) {
      if (!Object.hasOwn(children, i)) continue;
      const built = buildSemanticNode(docRef, children[i], opts, depth + 1);
      if (built) target.append(built);
    }
  };

  if (kind === "raw") {
    const blocked = docRef.createElement("pre");
    blocked.className = "sem-raw-blocked";
    blocked.dataset.rawBlocked = "true";
    const ownContent = own(node, "content");
    const rawText =
      textVal ??
      (typeof ownContent === "string" ? sanitizeControlChars(ownContent, true) : "");
    blocked.textContent = rawText;
    return blocked;
  }

  if (kind === "document") {
    const el = docRef.createElement("div");
    el.className = "sem-document";
    el.setAttribute("role", "document");
    appendChildren(el);
    return el;
  }

  if (kind === "page") {
    const el = docRef.createElement("main");
    el.className = "sem-page";
    const title = getAttr(node, "title");
    if (typeof title === "string") {
      const cleanTitle = sanitizeControlChars(title, true);
      if (cleanTitle) {
        const h1 = docRef.createElement("h1");
        h1.className = "sem-page-title";
        h1.textContent = cleanTitle;
        el.append(h1);
      }
    }
    appendChildren(el);
    return el;
  }

  if (kind === "section" || kind === "card" || kind === "settings" || kind === "panel") {
    const el = docRef.createElement("section");
    el.className = `sem-${kind}`;
    const title = getAttr(node, "title");
    if (typeof title === "string") {
      const cleanTitle = sanitizeControlChars(title, true);
      if (cleanTitle) {
        el.setAttribute("aria-label", cleanTitle);
        const heading = docRef.createElement(kind === "section" ? "h2" : "h3");
        heading.className = `sem-${kind}-title`;
        heading.textContent = cleanTitle;
        el.append(heading);
      }
    }
    appendChildren(el);
    return el;
  }

  if (kind === "split") {
    const rawDir = firstPrimitiveString([getAttr(node, "dir"), getAttr(node, "direction")], "h")
      .trim()
      .toLowerCase();
    const dir = rawDir === "v" || rawDir === "vertical" ? "v" : "h";
    const el = docRef.createElement("div");
    el.className = `sem-split sem-split-${dir}`;
    el.setAttribute("role", "group");
    el.setAttribute("data-dir", dir);
    el.dataset.dir = dir;
    const weights = getAttr(node, "weights");
    if (Array.isArray(weights)) {
      const normalized = [];
      for (let i = 0; i < weights.length; i += 1) {
        if (!Object.hasOwn(weights, i)) continue;
        const w = safeNumber(weights[i]);
        if (Number.isFinite(w) && w >= 0) {
          normalized.push(String(w));
        }
      }
      const serialized = normalized.join(",");
      if (serialized) {
        el.setAttribute("data-weights", serialized);
        el.dataset.weights = serialized;
      }
    } else if (typeof weights === "string") {
      const cleaned = sanitizeControlChars(weights.trim(), false);
      if (cleaned) {
        el.setAttribute("data-weights", cleaned);
        el.dataset.weights = cleaned;
      }
    }
    const label = getAttr(node, "label") ?? getAttr(node, "title");
    if (typeof label === "string") {
      const cleanLabel = sanitizeControlChars(label, true);
      if (cleanLabel) el.setAttribute("aria-label", cleanLabel);
    }
    appendChildren(el);
    return el;
  }

  if (kind === "status-bar") {
    const el = docRef.createElement("div");
    el.className = "sem-status-bar";
    el.setAttribute("role", "status");
    const label = getAttr(node, "title") ?? getAttr(node, "label");
    if (typeof label === "string") {
      const cleanLabel = sanitizeControlChars(label, true);
      if (cleanLabel) el.setAttribute("aria-label", cleanLabel);
    }
    appendChildren(el);
    return el;
  }

  if (kind === "master-detail") {
    const el = docRef.createElement("div");
    el.className = "sem-master-detail";
    el.setAttribute("role", "region");
    const title = getAttr(node, "title") ?? getAttr(node, "label");
    if (typeof title === "string") {
      const cleanTitle = sanitizeControlChars(title, true);
      if (cleanTitle) el.setAttribute("aria-label", cleanTitle);
    }
    appendChildren(el);
    return el;
  }

  if (kind === "detail") {
    const el = docRef.createElement("div");
    el.className = "sem-detail";
    el.setAttribute("role", "region");
    const title = getAttr(node, "title") ?? getAttr(node, "label");
    if (typeof title === "string") {
      const cleanTitle = sanitizeControlChars(title, true);
      if (cleanTitle) el.setAttribute("aria-label", cleanTitle);
    }
    appendChildren(el);
    return el;
  }

  if (kind === "nav") {
    const el = docRef.createElement("nav");
    el.className = "sem-nav";
    const label = getAttr(node, "label") ?? getAttr(node, "title");
    if (typeof label === "string") {
      const cleanLabel = sanitizeControlChars(label, true);
      if (cleanLabel) el.setAttribute("aria-label", cleanLabel);
    }
    appendChildren(el);
    return el;
  }

  if (kind === "sidebar") {
    const el = docRef.createElement("aside");
    el.className = "sem-sidebar";
    const label = getAttr(node, "label") ?? getAttr(node, "title");
    if (typeof label === "string") {
      const cleanLabel = sanitizeControlChars(label, true);
      if (cleanLabel) el.setAttribute("aria-label", cleanLabel);
    }
    appendChildren(el);
    return el;
  }

  if (kind === "heading") {
    const rawLevel = safeNumber(getAttr(node, "level"));
    const level = Number.isInteger(rawLevel) ? Math.max(1, Math.min(6, rawLevel)) : 2;
    const el = docRef.createElement(`h${level}`);
    el.className = "sem-heading";
    appendChildren(el);
    return el;
  }

  if (kind === "list") {
    const listKind =
      getAttr(node, "list_kind") ?? getOwnAttrOnly(node, "kind") ?? getAttr(node, "ordered");
    const tag =
      listKind === "ordered" || listKind === true
        ? "ol"
        : listKind === "description" || listKind === "definition"
          ? "dl"
          : "ul";
    const el = docRef.createElement(tag);
    el.className = "sem-list";
    appendChildren(el);
    return el;
  }

  if (kind === "item") {
    const el = docRef.createElement("li");
    el.className = "sem-item";
    appendChildren(el);
    return el;
  }

  if (kind === "table") {
    const el = docRef.createElement("table");
    el.className = "sem-table";
    applyOpacity(el);
    const rawCaps = getAttr(node, "table_caps") ?? getAttr(node, "caps");
    if (Array.isArray(rawCaps)) {
      const joined = rawCaps
        .map((c) => sanitizeControlChars(safeString(c, "").trim(), false))
        .filter(Boolean)
        .join(",");
      if (joined) {
        el.setAttribute("data-table-caps", joined);
        if (el.dataset) el.dataset.tableCaps = joined;
      }
    } else if (typeof rawCaps === "string") {
      const cleanCaps = sanitizeControlChars(rawCaps.trim(), false);
      if (cleanCaps) {
        el.setAttribute("data-table-caps", cleanCaps);
        if (el.dataset) el.dataset.tableCaps = cleanCaps;
      }
    }
    const rawSort = getAttr(node, "default_sort") ?? getAttr(node, "defaultSort");
    if (typeof rawSort === "string") {
      const cleanSort = sanitizeControlChars(rawSort.trim(), false);
      if (cleanSort) {
        el.setAttribute("data-default-sort", cleanSort);
        if (el.dataset) el.dataset.defaultSort = cleanSort;
      }
    }
    const caption = getAttr(node, "title") ?? getAttr(node, "caption");
    if (typeof caption === "string") {
      const cleanCaption = sanitizeControlChars(caption, true);
      if (cleanCaption) {
        const cap = docRef.createElement("caption");
        cap.textContent = cleanCaption;
        el.append(cap);
      }
    }
    const isHeaderRowNode = (rowNode) => {
      if (!rowNode || typeof rowNode !== "object") return false;
      const rowKind = own(rowNode, "kind") ?? own(rowNode, "type");
      if (rowKind !== "row") return false;
      if (getAttr(rowNode, "header") === true || getAttr(rowNode, "row_kind") === "header") return true;
      const rowChildren = own(rowNode, "children");
      if (!Array.isArray(rowChildren) || rowChildren.length === 0) return false;
      return rowChildren.every((cell) => {
        if (!cell || typeof cell !== "object") return false;
        const ck =
          getAttr(cell, "cell_kind") ??
          getOwnAttrOnly(cell, "kind") ??
          getAttr(cell, "role") ??
          (getAttr(cell, "header") === true ? "header" : "data");
        return ck === "header";
      });
    };
    const headRows = [];
    const bodyRows = [];
    const otherNodes = [];
    let inHead = true;
    for (let i = 0; i < children.length; i++) {
      if (!Object.hasOwn(children, i)) continue;
      const child = children[i];
      const built = buildSemanticNode(docRef, child, opts, depth + 1);
      if (!built) continue;
      const childKind = child && typeof child === "object" ? (own(child, "kind") ?? own(child, "type")) : null;
      if (childKind === "row") {
        if (inHead && isHeaderRowNode(child)) {
          headRows.push(built);
        } else {
          inHead = false;
          bodyRows.push(built);
        }
      } else {
        otherNodes.push(built);
      }
    }
    if (headRows.length > 0) {
      const thead = docRef.createElement("thead");
      thead.append(...headRows);
      el.append(thead);
    }
    if (bodyRows.length > 0) {
      const tbody = docRef.createElement("tbody");
      tbody.append(...bodyRows);
      el.append(tbody);
    }
    if (otherNodes.length > 0) {
      el.append(...otherNodes);
    }
    if (typeof opts?.onEnhanceTable === "function") {
      try {
        opts.onEnhanceTable(el, node);
      } catch {
        // Keep semantic rendering resilient if table enhancement fails.
      }
    }
    return el;
  }

  if (kind === "row") {
    const el = docRef.createElement("tr");
    el.className = "sem-row";
    appendChildren(el);
    return el;
  }

  if (kind === "cell") {
    const cellKind =
      getAttr(node, "cell_kind") ??
      getOwnAttrOnly(node, "kind") ??
      getAttr(node, "role") ??
      (getAttr(node, "header") === true ? "header" : "data");
    const el = docRef.createElement(cellKind === "header" ? "th" : "td");
    el.className = "sem-cell";
    appendChildren(el);
    return el;
  }

  if (kind === "text") {
    const el = docRef.createElement("p");
    el.className = "sem-text";
    appendChildren(el);
    return el;
  }

  if (kind === "strong") {
    const el = docRef.createElement("strong");
    el.className = "sem-strong";
    appendChildren(el);
    return el;
  }

  if (kind === "emphasis") {
    const el = docRef.createElement("em");
    el.className = "sem-emphasis";
    appendChildren(el);
    return el;
  }

  if (kind === "strike" || kind === "strikethrough") {
    const el = docRef.createElement("s");
    el.className = "sem-strike";
    appendChildren(el);
    return el;
  }

  if (kind === "mark" || kind === "highlight") {
    const el = docRef.createElement("mark");
    el.className = "sem-mark";
    appendChildren(el);
    return el;
  }

  if (kind === "dim" || kind === "muted") {
    const el = docRef.createElement("span");
    el.className = "sem-dim";
    appendChildren(el);
    return el;
  }

  if (kind === "note") {
    const el = docRef.createElement("div");
    el.className = "sem-note";
    el.setAttribute("role", "note");
    appendChildren(el);
    return el;
  }

  if (kind === "meter") {
    return buildSemanticMeter(docRef, node);
  }

  if (kind === "badge" || kind === "toast") {
    const tone = semanticTone(getAttr(node, "tone"));
    const el = docRef.createElement(kind === "badge" ? "span" : "div");
    el.className = `sem-${kind} sem-tone-${tone}`;
    el.dataset.tone = tone;
    if (kind === "toast") {
      if (tone === "error") {
        el.setAttribute("role", "alert");
      } else {
        el.setAttribute("role", "status");
        el.setAttribute("aria-live", "polite");
      }
    }
    appendChildren(el);
    return el;
  }

  if (kind === "sparkline") {
    return buildSemanticSparkline(docRef, node);
  }

  if (kind === "tree") {
    const el = docRef.createElement("ul");
    el.className = "sem-tree";
    el.setAttribute("role", "tree");
    const title = getAttr(node, "title");
    const cleanTitle = typeof title === "string" ? sanitizeControlChars(title, true) : "";
    if (cleanTitle) el.setAttribute("aria-label", cleanTitle);
    appendChildren(el);
    return el;
  }

  if (kind === "tree-item") {
    const el = docRef.createElement("li");
    el.className = "sem-tree-item";
    el.setAttribute("role", "treeitem");
    const rawLabel = getAttr(node, "label");
    const label =
      (typeof rawLabel === "string" ? sanitizeControlChars(rawLabel, true) : "") || textVal || "";
    const nested = [];
    for (let i = 0; i < children.length; i++) {
      if (!Object.hasOwn(children, i)) continue;
      const built = buildSemanticNode(docRef, children[i], opts, depth + 1);
      if (built) nested.push(built);
    }
    if (nested.length === 0) {
      el.textContent = label;
      return el;
    }
    // A collapsed branch stays reachable: <details> opens without script.
    const expanded = getAttr(node, "expanded");
    const isOpen = expanded !== false && expanded !== "false";
    el.setAttribute("aria-expanded", isOpen ? "true" : "false");
    const details = docRef.createElement("details");
    if (isOpen) details.setAttribute("open", "");
    details.dataset.initialOpen = isOpen ? "true" : "false";
    // aria-expanded follows what the reader sees, not the starting state.
    details.addEventListener("toggle", () => {
      el.setAttribute("aria-expanded", details.hasAttribute("open") ? "true" : "false");
    });
    const summary = docRef.createElement("summary");
    summary.textContent = label;
    keepDisclosureKeys(summary);
    const group = docRef.createElement("ul");
    group.setAttribute("role", "group");
    group.append(...nested);
    details.append(summary, group);
    el.append(details);
    return el;
  }

  if (kind === "alert") {
    const severity = safeClassToken(
      getAttr(node, "severity") ?? getOwnAttrOnly(node, "kind") ?? getAttr(node, "level"),
      "info",
    );
    const el = docRef.createElement("div");
    el.className = `sem-alert sem-alert-${severity}`;
    el.setAttribute("role", severity === "error" ? "alert" : "status");
    appendChildren(el);
    return el;
  }

  if (kind === "button" || kind === "menu-item" || kind === "tab") {
    const el = docRef.createElement("button");
    el.type = "button";
    el.className = `sem-${kind}`;
    if (kind === "menu-item") el.setAttribute("role", "menuitem");
    if (kind === "tab") {
      el.setAttribute("role", "tab");
      const active = getAttr(node, "active") === true || getAttr(node, "selected") === true;
      el.setAttribute("aria-selected", active ? "true" : "false");
    }
    const rawLabel = getAttr(node, "label");
    const cleanLabel = typeof rawLabel === "string" ? sanitizeControlChars(rawLabel, true) : "";
    if (cleanLabel && children.length === 0 && textVal === null) {
      el.textContent = cleanLabel;
    } else {
      appendChildren(el);
    }
    const action = sanitizeControlChars(
      firstPrimitiveString([getAttr(node, "action"), getAttr(node, "id"), cleanLabel || undefined], ""),
      false,
    );
    if (action) {
      el.dataset.action = action;
      el.addEventListener("click", () => {
        if (el.dataset.formSubmit === "true") return;
        if (opts.onAction) {
          opts.onAction(action, node);
        } else if (opts.onInput) {
          opts.onInput(action);
        }
      });
    }
    return el;
  }

  if (kind === "link") {
    const el = docRef.createElement("a");
    el.className = "sem-link";
    const to = getAttr(node, "to") ?? getAttr(node, "href");
    const safeHref = isSafeUrl(to) ? to.trim() : null;
    if (safeHref) {
      el.setAttribute("href", safeHref);
    } else if (to !== undefined) {
      el.dataset.blockedHref = "true";
    }
    const rawLabel = getAttr(node, "label");
    const cleanLabel = typeof rawLabel === "string" ? sanitizeControlChars(rawLabel, true) : "";
    if (cleanLabel && children.length === 0 && textVal === null) {
      el.textContent = cleanLabel;
    } else {
      appendChildren(el);
    }
    const rawAction = getAttr(node, "action");
    const action = typeof rawAction === "string" ? sanitizeControlChars(rawAction, false) : null;
    if (safeHref || action !== null) {
      el.addEventListener("click", (ev) => {
        if (
          action !== null ||
          (safeHref && safeHref.toLowerCase().startsWith("id:")) ||
          opts.onNavigate ||
          opts.onAction
        ) {
          ev?.preventDefault?.();
        }
        if (action !== null && opts.onAction) {
          opts.onAction(action, node);
        } else if (safeHref && opts.onNavigate) {
          opts.onNavigate(safeHref, node);
        } else if (safeHref && opts.onAction) {
          opts.onAction(safeHref, node);
        }
      });
    }
    return el;
  }

  if (kind === "image") {
    const el = docRef.createElement("img");
    el.className = "sem-image";
    const alt = getAttr(node, "alt");
    el.setAttribute("alt", typeof alt === "string" ? sanitizeControlChars(alt, true) : "");
    const src = getAttr(node, "src");
    if (isSafeUrl(src)) {
      el.setAttribute("src", src.trim());
    } else if (src !== undefined) {
      el.dataset.blockedSrc = "true";
    }
    return el;
  }

  if (kind === "form") {
    const el = docRef.createElement("form");
    el.className = "sem-form";
    const rawFormId = getAttr(node, "form_id") ?? getAttr(node, "id");
    const formId = typeof rawFormId === "string" ? sanitizeControlChars(rawFormId, false) : "";
    if (formId) el.dataset.formId = formId;
    appendChildren(el);
    for (const button of el.querySelectorAll("button.sem-button")) {
      button.type = "submit";
      button.dataset.formSubmit = "true";
    }
    el.addEventListener("submit", (ev) => {
      ev?.preventDefault?.();
      const submitter = ev?.submitter;
      const action = sanitizeControlChars(
        firstPrimitiveString(
          [submitter?.dataset?.action, getAttr(node, "action"), formId || undefined],
          "submit",
        ),
        false,
      );
      /** @type {Record<string, unknown>} */
      const values = Object.create(null);
      const fields = /** @type {Array<HTMLInputElement | HTMLSelectElement>} */ (
        [
          ...el.querySelectorAll("input"),
          ...el.querySelectorAll("select"),
        ]
      );
      for (const field of fields) {
        const name = field.getAttribute("name");
        if (!name) continue;
        const type = field.getAttribute("type");
        values[name] = type === "checkbox" || type === "radio"
          ? field.checked
          : safeText(field.value, "", true);
      }
      if (opts.onFormSubmit) {
        opts.onFormSubmit({ form_id: formId || null, action, action_id: action, kind: "submit", values, node });
      } else if (opts.onAction) {
        opts.onAction(action, node);
      }
    });
    return el;
  }

  if (kind === "field" || kind === "preference") {
    const wrap = docRef.createElement("label");
    wrap.className = `sem-${kind}`;
    const cleanLabel = sanitizeControlChars(
      firstPrimitiveString([getAttr(node, "label"), getAttr(node, "name")], ""),
      true,
    );
    if (cleanLabel) {
      const span = docRef.createElement("span");
      span.className = "sem-field-label";
      span.textContent = cleanLabel;
      wrap.append(span);
    }
    const fieldName = sanitizeControlChars(
      firstPrimitiveString([getAttr(node, "name"), getAttr(node, "id")], ""),
      false,
    );
    const rawType = firstPrimitiveString(
      [getAttr(node, "input_type"), getAttr(node, "field_type"), getOwnAttrOnly(node, "kind")],
      "text",
    )
      .trim()
      .toLowerCase();
    const options = getAttr(node, "options");
    if (rawType === "choice" || Array.isArray(options)) {
      const select = docRef.createElement("select");
      select.className = "sem-field-input";
      if (fieldName) select.setAttribute("name", fieldName);
      const optList = Array.isArray(options) ? options : [];
      for (let i = 0; i < optList.length; i++) {
        if (!Object.hasOwn(optList, i)) continue;
        const opt = optList[i];
        const optEl = docRef.createElement("option");
        const optValue = own(opt, "value");
        const optLabel = own(opt, "label");
        const val =
          typeof opt === "object" && opt !== null
            ? sanitizeControlChars(firstPrimitiveString([optValue, optLabel], ""), true)
            : sanitizeControlChars(safeString(opt, ""), true);
        const lbl =
          typeof opt === "object" && opt !== null
            ? sanitizeControlChars(firstPrimitiveString([optLabel, optValue], ""), true)
            : sanitizeControlChars(safeString(opt, ""), true);
        optEl.setAttribute("value", val);
        optEl.textContent = lbl;
        select.append(optEl);
      }
      wrap.append(select);
    } else {
      const mappedType = rawType === "toggle" || rawType === "confirm" ? "checkbox" : rawType;
      const input = docRef.createElement("input");
      input.className = "sem-field-input";
      input.setAttribute("type", SAFE_INPUT_TYPES.has(mappedType) ? mappedType : "text");
      if (fieldName) input.setAttribute("name", fieldName);
      const val = getAttr(node, "value");
      if (
        typeof val === "string" ||
        typeof val === "number" ||
        typeof val === "boolean" ||
        typeof val === "bigint"
      ) {
        if (mappedType === "checkbox") {
          input.checked = Boolean(val);
        }
        input.setAttribute("value", sanitizeControlChars(String(val), true));
      }
      wrap.append(input);
      if (
        typeof opts?.onAttachHints === "function" &&
        mappedType !== "checkbox" &&
        mappedType !== "hidden" &&
        mappedType !== "color"
      ) {
        try {
          opts.onAttachHints(input, node);
        } catch {
          // Keep semantic form rendering resilient if hint attachment fails.
        }
      }
    }
    appendChildren(wrap);
    return wrap;
  }

  if (kind === "dialog") {
    const el = docRef.createElement("dialog");
    el.className = "sem-dialog";
    if (getAttr(node, "open") === true) el.setAttribute("open", "");
    const title = getAttr(node, "title");
    if (typeof title === "string") {
      const cleanTitle = sanitizeControlChars(title, true);
      if (cleanTitle) el.setAttribute("aria-label", cleanTitle);
    }
    appendChildren(el);
    return el;
  }

  if (kind === "menu" || kind === "toolbar" || kind === "tabs") {
    const el = docRef.createElement("div");
    el.className = `sem-${kind}`;
    el.setAttribute("role", kind === "tabs" ? "tablist" : kind);
    const title = getAttr(node, "title") ?? getAttr(node, "label");
    if (typeof title === "string") {
      const cleanTitle = sanitizeControlChars(title, true);
      if (cleanTitle) el.setAttribute("aria-label", cleanTitle);
    }
    appendChildren(el);
    return el;
  }

  if (kind === "embed-slot") {
    const embedKind =
      getAttr(node, "embed_kind") ??
      getAttr(node, "kind_attr") ??
      getAttr(node, "slot_kind") ??
      getOwnAttrOnly(node, "kind");
    const isWasm = embedKind === "wasm";
    const el = docRef.createElement(isWasm ? "roc-wasm-app" : "div");
    el.className = isWasm ? "sem-embed-wasm" : "sem-embed-slot";

    const appId = getAttr(node, "app");
    if (typeof appId === "string") {
      const cleanApp = sanitizeControlChars(appId, false);
      if (cleanApp) el.setAttribute("app", cleanApp);
    }

    const slotId = getAttr(node, "slot");
    if (typeof slotId === "string") {
      const cleanSlot = sanitizeControlChars(slotId, false);
      if (cleanSlot) el.setAttribute("slot", cleanSlot);
    }

    const mode = getAttr(node, "mode") === "integrate" ? "integrate" : "embed";
    el.setAttribute("mode", mode);

    const src = getAttr(node, "src");
    if (isSafeUrl(src)) el.setAttribute("src", src.trim());

    const caps = getAttr(node, "caps");
    if (typeof caps === "string") {
      const cleanCaps = sanitizeControlChars(caps.trim(), false);
      if (cleanCaps) el.setAttribute("caps", cleanCaps);
    } else if (Array.isArray(caps)) {
      const cleanedCaps = [];
      for (let i = 0; i < caps.length; i += 1) {
        if (!Object.hasOwn(caps, i)) continue;
        const rawCap = caps[i];
        if (typeof rawCap !== "string") continue;
        const cleanCap = sanitizeControlChars(rawCap.trim(), false);
        if (cleanCap) cleanedCaps.push(cleanCap);
      }
      const joined = cleanedCaps.join(",");
      if (joined) el.setAttribute("caps", joined);
    }

    const fallback = getAttr(node, "fallback");
    if (typeof fallback === "string") {
      const cleanFallback = sanitizeControlChars(fallback, true);
      if (cleanFallback) {
        const ns = docRef.createElement("noscript");
        ns.textContent = cleanFallback;
        el.append(ns);
      }
    }
    appendChildren(el);
    return el;
  }

  const fallbackEl = docRef.createElement("div");
  fallbackEl.className = `sem-${safeClassToken(kind, "node")}`;
  appendChildren(fallbackEl);
  return fallbackEl;
}

/**
 * Render a Semantic JSON v1 surface into `container`.
 * @param {HTMLElement} container
 * @param {{ title?: string, root: Record<string, unknown>, actions?: Array<{ id?: string, action?: string, label?: string }> }} doc
 * @param {{ onAction?: (action: string, node?: unknown) => void, onInput?: (input: string) => void, onNavigate?: (href: string, node?: unknown) => void, onFormSubmit?: (payload: unknown) => void }} [opts]
 */
export function renderSemantic(container, doc, opts = {}) {
  const docRef = getDoc(container);
  const wrapper = docRef.createElement("div");
  wrapper.className = "semantic-view";

  const docTitle = own(doc, "title");
  if (typeof docTitle === "string") {
    const cleanTitle = sanitizeControlChars(docTitle, true);
    if (cleanTitle) wrapper.dataset.title = cleanTitle;
  }

  const rootNode = buildSemanticNode(docRef, own(doc, "root"), opts, 0);
  if (rootNode) {
    wrapper.append(rootNode);
  }

  const rawActions = own(doc, "actions");
  const actions = Array.isArray(rawActions) ? rawActions : [];
  if (actions.length > 0) {
    const bar = docRef.createElement("div");
    bar.className = "sem-doc-actions";
    bar.setAttribute("role", "toolbar");
    for (let i = 0; i < actions.length; i++) {
      if (!Object.hasOwn(actions, i)) continue;
      const act = actions[i];
      if (!act || typeof act !== "object") continue;
      const btn = docRef.createElement("button");
      btn.type = "button";
      btn.className = "sem-button";
      const actAction = own(act, "action");
      const actId = own(act, "id");
      const actLabel = own(act, "label");
      const id = sanitizeControlChars(
        firstPrimitiveString([actAction, actId, actLabel], ""),
        false,
      );
      const label = sanitizeControlChars(firstPrimitiveString([actLabel, id], ""), true);
      btn.textContent = label;
      btn.dataset.action = id;
      btn.addEventListener("click", () => {
        if (opts.onAction) {
          opts.onAction(id, act);
        } else if (opts.onInput) {
          opts.onInput(id);
        }
      });
      bar.append(btn);
    }
    wrapper.append(bar);
  }

  keepTreeExpansion(container, wrapper);
  container.replaceChildren(wrapper);
}

/**
 * Render a `FormSurface` v1 document into `container`.
 * @param {HTMLElement} container
 * @param {{
 *   form_id: string,
 *   presentation_token?: string | null,
 *   title?: string,
 *   fields: Array<Record<string, unknown>>,
 *   actions: Array<{ id: string, label?: string, kind?: string }>,
 * }} doc
 * @param {{ onFormResult?: (result: { form_id: string, presentation_token: string | null, action_id: string, kind: string, values: Record<string, unknown> }) => void, onAction?: (actionId: string, payload?: unknown) => void }} [opts]
 */
export function renderForm(container, doc, opts = {}) {
  const docRef = getDoc(container);
  const formEl = docRef.createElement("form");
  formEl.className = "world-form";
  const rawFormId = own(doc, "form_id");
  const formId =
    typeof rawFormId === "string"
      ? sanitizeControlChars(rawFormId, false) || "form"
      : "form";
  const rawPresentationToken = own(doc, "presentation_token");
  const presentationToken =
    typeof rawPresentationToken === "string"
      ? sanitizeControlChars(rawPresentationToken, false)
      : null;
  formEl.dataset.formId = formId;

  const docTitle = own(doc, "title");
  if (typeof docTitle === "string") {
    const cleanTitle = sanitizeControlChars(docTitle, true);
    if (cleanTitle) {
      const h2 = docRef.createElement("h2");
      h2.className = "world-form-title";
      h2.textContent = cleanTitle;
      formEl.append(h2);
    }
  }

  /** @type {Map<string, () => unknown>} */
  const valueReaders = new Map();
  const rawFields = own(doc, "fields");
  const fields = Array.isArray(rawFields) ? rawFields : [];

  for (let fi = 0; fi < fields.length; fi++) {
    if (!Object.hasOwn(fields, fi)) continue;
    const field = fields[fi];
    if (!field || typeof field !== "object") continue;
    const fId = sanitizeControlChars(
      firstPrimitiveString([own(field, "id"), own(field, "name")], ""),
      false,
    );
    if (!fId) continue;
    const fKind = safeString(own(field, "kind"), "text").trim().toLowerCase() || "text";
    const row = docRef.createElement("label");
    row.className = `world-form-field world-form-field-${safeClassToken(fKind, "text")}`;

    const labelSpan = docRef.createElement("span");
    labelSpan.className = "world-form-label";
    labelSpan.textContent = sanitizeControlChars(
      firstPrimitiveString([own(field, "label"), fId], fId),
      true,
    );
    row.append(labelSpan);

    const fieldValue = own(field, "value");
    const fieldDefault = own(field, "default");

    if (fKind === "choice") {
      const select = docRef.createElement("select");
      select.className = "world-form-input";
      select.setAttribute("name", fId);
      const rawChoices = own(field, "choices");
      const rawOptions = own(field, "options");
      const choices = Array.isArray(rawChoices)
        ? rawChoices
        : Array.isArray(rawOptions)
          ? rawOptions
          : [];
      const hasDesiredValue =
        typeof fieldValue === "string" ||
        typeof fieldValue === "number" ||
        typeof fieldValue === "boolean" ||
        typeof fieldValue === "bigint";
      const desiredValue = hasDesiredValue
        ? sanitizeControlChars(String(fieldValue), true)
        : null;
      let matched = false;
      let firstOpt = null;
      let firstVal = "";
      for (let ci = 0; ci < choices.length; ci++) {
        if (!Object.hasOwn(choices, ci)) continue;
        const ch = choices[ci];
        const opt = docRef.createElement("option");
        const chId = own(ch, "id");
        const chValue = own(ch, "value");
        const chLabel = own(ch, "label");
        const val =
          typeof ch === "object" && ch !== null
            ? sanitizeControlChars(firstPrimitiveString([chId, chValue, chLabel], ""), true)
            : sanitizeControlChars(safeString(ch, ""), true);
        const lbl =
          typeof ch === "object" && ch !== null
            ? sanitizeControlChars(firstPrimitiveString([chLabel, chValue, chId], ""), true)
            : sanitizeControlChars(safeString(ch, ""), true);
        opt.setAttribute("value", val);
        opt.textContent = lbl;
        if (firstOpt === null) {
          firstOpt = opt;
          firstVal = val;
        }
        if (!matched && desiredValue !== null && desiredValue === val) {
          opt.selected = true;
          select.value = val;
          matched = true;
        }
        select.append(opt);
      }
      if (!matched && firstOpt !== null) {
        firstOpt.selected = true;
        select.value = firstVal;
      }
      valueReaders.set(fId, () => safeText(select.value, "", true));
      row.append(select);
    } else if (fKind === "confirm") {
      const input = docRef.createElement("input");
      input.className = "world-form-input";
      input.setAttribute("type", "checkbox");
      input.setAttribute("name", fId);
      input.checked = Boolean(fieldValue ?? fieldDefault);
      valueReaders.set(fId, () => Boolean(input.checked));
      row.append(input);
    } else {
      const input = docRef.createElement("input");
      input.className = "world-form-input";
      const inputType =
        fKind === "number"
          ? "number"
          : fKind === "date"
            ? "date"
            : fKind === "password"
              ? "password"
              : "text";
      input.setAttribute("type", inputType);
      input.setAttribute("name", fId);
      const initialVal = sanitizeControlChars(
        firstPrimitiveString([fieldValue, fieldDefault], ""),
        true,
      );
      input.value = initialVal;
      input.setAttribute("value", initialVal);
      valueReaders.set(fId, () => {
        const raw = safeText(input.value, "", true);
        if (fKind === "number") {
          const parsed = safeNumber(raw);
          return Number.isFinite(parsed) ? parsed : raw;
        }
        return raw;
      });
      row.append(input);
    }

    formEl.append(row);
  }

  const collectValues = () => {
    /** @type {Record<string, unknown>} */
    const values = Object.create(null);
    for (const [k, reader] of valueReaders.entries()) {
      values[k] = reader();
    }
    return values;
  };

  const emitAction = (actionId, kind) => {
    const payload = {
      form_id: formId,
      presentation_token: presentationToken,
      action_id: actionId,
      kind,
      values: collectValues(),
    };
    if (opts.onFormResult) {
      opts.onFormResult(payload);
    } else if (opts.onAction) {
      opts.onAction(actionId, payload);
    }
  };

  const rawActions = own(doc, "actions");
  const actions = Array.isArray(rawActions) ? rawActions : [];
  let primaryAction = null;
  let firstObjAction = null;
  for (let i = 0; i < actions.length; i++) {
    if (!Object.hasOwn(actions, i)) continue;
    const a = actions[i];
    if (!a || typeof a !== "object") continue;
    if (firstObjAction === null) firstObjAction = a;
    if (own(a, "kind") !== "cancel") {
      primaryAction = a;
      break;
    }
  }
  const resolvedPrimary = primaryAction ?? firstObjAction ?? { id: "submit", kind: "submit" };
  formEl.addEventListener("submit", (ev) => {
    ev?.preventDefault?.();
    const pId =
      sanitizeControlChars(firstPrimitiveString([own(resolvedPrimary, "id")], "submit"), false) ||
      "submit";
    const pKind =
      sanitizeControlChars(
        firstPrimitiveString([own(resolvedPrimary, "kind")], "submit"),
        false,
      ) || "submit";
    emitAction(pId, pKind);
  });

  const actionRow = docRef.createElement("div");
  actionRow.className = "world-form-actions";
  for (let i = 0; i < actions.length; i++) {
    if (!Object.hasOwn(actions, i)) continue;
    const act = actions[i];
    if (!act || typeof act !== "object") continue;
    const actKind = own(act, "kind") === "cancel" ? "cancel" : "submit";
    const actId =
      sanitizeControlChars(firstPrimitiveString([own(act, "id")], actKind), false) || actKind;
    const btn = docRef.createElement("button");
    btn.type = "button";
    btn.className = `world-form-btn world-form-btn-${actKind}`;
    btn.dataset.actionId = actId;
    btn.textContent = sanitizeControlChars(
      firstPrimitiveString([own(act, "label"), actId], actId),
      true,
    );
    btn.addEventListener("click", () => emitAction(actId, actKind));
    actionRow.append(btn);
  }
  formEl.append(actionRow);

  container.replaceChildren(formEl);
}

// Touch devices can synthesize a click on the replacement DOM node if a
// widget view refreshes with a finger still down. Only the actual element
// where the touch began may handle the resulting click. Preserve mouse,
// keyboard and assistive activations that do not originate from a touch.
function listenWidgetActivation(element, emit) {
  let touched = false;
  element.addEventListener("pointerdown", (event) => {
    if (event.pointerType === "touch") touched = true;
  });
  element.addEventListener("touchstart", () => { touched = true; });
  const cancel = () => { touched = false; };
  element.addEventListener("pointercancel", cancel);
  element.addEventListener("touchcancel", cancel);
  element.addEventListener("click", (event) => {
    event.preventDefault();
    const touch = event.pointerType === "touch" || event.sourceCapabilities?.firesTouchEvents === true;
    if (touch) {
      if (!touched) return;
      touched = false;
    }
    emit();
  });
}

/**
 * Render a `WidgetSurface` v1 document into `container`.
 * @param {HTMLElement} container
 * @param {{
 *   title?: string,
 *   controls: Array<{ kind: "button" | "toggle" | "link", id: string, label?: string, action?: string, on?: boolean, href?: string, to?: string }>,
 * }} doc
 * @param {{ onAction?: (action: string, control: unknown) => void, onInput?: (input: string) => void }} [opts]
 */
export function renderWidget(container, doc, opts = {}) {
  const docRef = getDoc(container);
  const active = container.getRootNode?.()?.activeElement ?? docRef.activeElement;
  const activeId = active?.dataset?.controlId;
  const preserveButton = active?.tagName === "BUTTON" && activeId &&
    active.dataset.action && active.parentElement?.className === "world-widget-controls" &&
    container.contains(active) &&
    Array.from(active.parentElement.children).filter((child) => child.dataset.controlId === activeId).length === 1;
  const wrapper = docRef.createElement("div");
  wrapper.className = "world-widget";

  const docTitle = own(doc, "title");
  if (typeof docTitle === "string") {
    const cleanTitle = sanitizeControlChars(docTitle, true);
    if (cleanTitle) {
      const heading = docRef.createElement("h3");
      heading.className = "world-widget-title";
      heading.textContent = cleanTitle;
      wrapper.append(heading);
    }
  }

  const controlsEl = docRef.createElement("div");
  controlsEl.className = "world-widget-controls";
  controlsEl.setAttribute("role", "toolbar");

  const rawControls = own(doc, "controls");
  const controls = Array.isArray(rawControls) ? rawControls : [];
  for (let i = 0; i < controls.length; i++) {
    if (!Object.hasOwn(controls, i)) continue;
    const ctrl = controls[i];
    if (!ctrl || typeof ctrl !== "object") continue;
    const id = sanitizeControlChars(safeString(own(ctrl, "id"), ""), false);
    const label = sanitizeControlChars(firstPrimitiveString([own(ctrl, "label"), id], id), true);
    const ctrlAction = own(ctrl, "action");
    const action = sanitizeControlChars(firstPrimitiveString([ctrlAction, id], id), false);
    const ctrlKind = own(ctrl, "kind");

    const emit = () => {
      if (opts.onAction) {
        opts.onAction(action, ctrl);
      } else if (opts.onInput) {
        opts.onInput(action);
      }
    };
    if (ctrlKind === "link") {
      const link = docRef.createElement("a");
      link.className = "world-widget-link";
      const target = own(ctrl, "href") ?? own(ctrl, "to") ?? ctrlAction;
      if (isSafeUrl(target)) {
        link.setAttribute("href", target.trim());
      } else if (target !== undefined) {
        link.dataset.blockedHref = "true";
      }
      link.dataset.controlId = id;
      link.textContent = label;
      listenWidgetActivation(link, emit);
      controlsEl.append(link);
    } else {
      const btn = docRef.createElement("button");
      btn.type = "button";
      btn.className =
        ctrlKind === "toggle" ? "world-widget-toggle" : "world-widget-button";
      btn.dataset.controlId = id;
      btn.dataset.action = action;
      if (ctrlKind === "toggle") {
        btn.setAttribute("aria-pressed", own(ctrl, "on") ? "true" : "false");
      }
      btn.textContent = label;
      listenWidgetActivation(btn, emit);
      controlsEl.append(btn);
    }
  }

  wrapper.append(controlsEl);
  container.replaceChildren(wrapper);
  if (preserveButton) {
    const matches = Array.from(controlsEl.children).filter((child) => child.dataset.controlId === activeId);
    const next = matches[0];
    // An ID reused for a new action or kind is not the same control.
    if (matches.length === 1 && next.tagName === "BUTTON" &&
        next.className === active.className && next.dataset.action === active.dataset.action &&
        !next.disabled) {
      next.focus({ preventScroll: true });
    }
  }
}

/**
 * Render any parsed view object or raw view string into `container`.
 * @param {HTMLElement} container
 * @param {string | Record<string, unknown>} viewOrDoc
 * @param {Record<string, unknown>} [opts]
 * @returns {"screen" | "semantic" | "form" | "widget" | "text"}
 */
export function renderSurface(container, viewOrDoc, opts = {}) {
  const formState = opts.preserveFormState === true ? captureFormState(container) : null;
  const doc =
    typeof viewOrDoc === "string"
      ? parseView(viewOrDoc)
      : viewOrDoc && typeof viewOrDoc === "object"
        ? viewOrDoc
        : { kind: "text", text: safeString(viewOrDoc, "") };

  const docKind = own(doc, "kind");
  let renderedKind;
  if (docKind === "screen") {
    renderScreen(container, doc);
    renderedKind = "screen";
  } else if (docKind === "semantic") {
    renderSemantic(container, doc, opts);
    renderedKind = "semantic";
  } else if (docKind === "form") {
    renderForm(container, doc, opts);
    renderedKind = "form";
  } else if (docKind === "widget") {
    renderWidget(container, doc, opts);
    renderedKind = "widget";
  } else {
    const docText = own(doc, "text");
    const docLines = own(doc, "lines");
    let text = "";
    if (typeof docText === "string") {
      text = docText;
    } else if (Array.isArray(docLines)) {
      const cleanLines = [];
      for (let i = 0; i < docLines.length; i++) {
        if (Object.hasOwn(docLines, i) && typeof docLines[i] === "string") {
          cleanLines.push(docLines[i]);
        }
      }
      text = cleanLines.join("\n");
    } else {
      text = safeString(docText, "");
    }
    renderPlainText(container, text, opts);
    renderedKind = "text";
  }
  if (formState !== null) restoreFormState(container, formState);
  return renderedKind;
}

/** @param {Element} container */
function captureFormState(container) {
  const fields = new Map();
  const root = container.getRootNode?.();
  const active = root?.activeElement ?? container.ownerDocument?.activeElement ?? null;
  let focusedKey = null;
  let selection = null;
  for (const form of container.querySelectorAll("form[data-form-id]")) {
    const formId = form.dataset.formId ?? "";
    for (const field of form.querySelectorAll("input[name], textarea[name], select[name]")) {
      const key = `${formId}\0${field.name}`;
      const type = field.type ?? field.tagName.toLowerCase();
      fields.set(key, {
        type,
        value: type === "checkbox" || type === "radio" ? undefined : field.value,
        checked: type === "checkbox" || type === "radio" ? field.checked : undefined,
      });
      if (field === active) {
        focusedKey = key;
        if (typeof field.selectionStart === "number" && typeof field.selectionEnd === "number") {
          selection = {
            start: field.selectionStart,
            end: field.selectionEnd,
            direction: field.selectionDirection ?? "none",
          };
        }
      }
    }
  }
  return { fields, focusedKey, selection };
}

/** @param {Element} container @param {{ fields: Map<string, { type: string, value?: string, checked?: boolean }>, focusedKey: string | null, selection: { start: number, end: number, direction: string } | null }} state */
function restoreFormState(container, state) {
  let focused = null;
  for (const form of container.querySelectorAll("form[data-form-id]")) {
    const formId = form.dataset.formId ?? "";
    for (const field of form.querySelectorAll("input[name], textarea[name], select[name]")) {
      const key = `${formId}\0${field.name}`;
      const previous = state.fields.get(key);
      if (!previous || previous.type !== (field.type ?? field.tagName.toLowerCase())) continue;
      if (previous.type === "checkbox" || previous.type === "radio") {
        field.checked = previous.checked === true;
      } else if (typeof previous.value === "string") {
        field.value = previous.value;
      }
      if (key === state.focusedKey) focused = field;
    }
  }
  if (focused) {
    focused.focus({ preventScroll: true });
    if (state.selection !== null && typeof focused.setSelectionRange === "function") {
      try {
        focused.setSelectionRange(state.selection.start, state.selection.end, state.selection.direction);
      } catch {
        // Some controls expose setSelectionRange but reject their input type.
      }
    }
  }
}
