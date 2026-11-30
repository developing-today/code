/**
 * Safe DOM renderer for `roc-web-wasm` views.
 *
 * Renders both Screen JSON v1 documents (`Screen.render_json`, with xterm-256
 * palette colours and bold style spans) and plain-text views using pure
 * `createElement` / `textContent` nodes (never `innerHTML`).
 */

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
  return palette;
})();

function xtermColor(index) {
  if (!Number.isInteger(index) || index <= 0 || index > 255) return null;
  return XTERM_PALETTE[index] ?? null;
}

/**
 * Render a Screen JSON v1 document into `container`.
 * @param {HTMLElement} container
 * @param {{ width: number, height: number, rows: string[], styles: Array<Array<{ x: number, len: number, fg: number, bg: number, bold: boolean }>> }} doc
 */
export function renderScreen(container, doc) {
  const pre = document.createElement("div");
  pre.className = "screen-grid";
  pre.style.setProperty("--screen-cols", String(doc.width));

  for (let y = 0; y < doc.height; y++) {
    const rowEl = document.createElement("div");
    rowEl.className = "screen-row";
    const rowText = typeof doc.rows[y] === "string" ? doc.rows[y] : "";
    const chars = Array.from(rowText);
    while (chars.length < doc.width) chars.push(" ");

    const rawSpans = Array.isArray(doc.styles[y]) ? doc.styles[y] : [];
    const spans = rawSpans
      .filter((s) => s && typeof s.x === "number" && typeof s.len === "number" && s.len > 0)
      .slice()
      .sort((a, b) => a.x - b.x);

    let cursor = 0;
    for (const span of spans) {
      const start = Math.max(cursor, Math.min(span.x, chars.length));
      const end = Math.min(span.x + span.len, chars.length);
      if (start > cursor) {
        rowEl.append(document.createTextNode(chars.slice(cursor, start).join("")));
      }
      if (end > start) {
        const el = document.createElement("span");
        el.textContent = chars.slice(start, end).join("");
        const fg = xtermColor(span.fg);
        const bg = xtermColor(span.bg);
        if (fg) el.style.color = fg;
        if (bg) el.style.backgroundColor = bg;
        if (span.bold) el.style.fontWeight = "700";
        rowEl.append(el);
        cursor = end;
      }
    }
    if (cursor < chars.length) {
      rowEl.append(document.createTextNode(chars.slice(cursor).join("")));
    }
    pre.append(rowEl);
  }

  container.replaceChildren(pre);
}

/**
 * Render a plain-text view into `container`.
 * When the view matches the 9-cell tic-tac-toe wire format, also renders a
 * clickable 3×3 board alongside the canonical text view.
 * @param {HTMLElement} container
 * @param {string} text
 * @param {{ onInput?: (input: string) => void }} [opts]
 */
export function renderPlainText(container, text, opts = {}) {
  const wrapper = document.createElement("div");
  wrapper.className = "plain-view";

  const tttMatch = /^([XO-]{9})\s+plays=(\d+)\s+(.*)$/.exec(text.trim());
  if (tttMatch) {
    const [, board, plays, status] = tttMatch;
    const grid = document.createElement("div");
    grid.className = "ttt-grid";
    for (let i = 0; i < 9; i++) {
      const ch = board[i];
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = `ttt-cell ${ch === "X" ? "ttt-x" : ch === "O" ? "ttt-o" : "ttt-empty"}`;
      btn.textContent = ch === "-" ? String(i) : ch;
      btn.disabled = ch !== "-" || status.startsWith("winner=");
      btn.addEventListener("click", () => opts.onInput?.(String(i)));
      grid.append(btn);
    }
    const meta = document.createElement("div");
    meta.className = "ttt-status";
    meta.textContent = `Plays: ${plays} · ${status.replace("=", ": ")}`;
    wrapper.append(grid, meta);
  }

  const pre = document.createElement("pre");
  pre.className = "plain-pre";
  pre.textContent = text;
  wrapper.append(pre);

  container.replaceChildren(wrapper);
}
