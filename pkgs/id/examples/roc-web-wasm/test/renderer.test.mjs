#!/usr/bin/env node
// ABI reference: tests `../web/runtime.mjs` and `../web/renderer.mjs` against
// `../ABI.md` (`../platform.roc`, Web Wasm ABI v1, `web_abi_version() -> 1`,
// 14 `web_*` exports + linear `memory`; peer to `../../roc-world/ABI.md`).
import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import vm from "node:vm";

import {
  WebWasmApp,
  encodeKeyEvent,
  parseTickIntervals,
  parseView,
  wantsPlayers,
} from "../web/runtime.mjs";
import {
  STYLE_TOKENS,
  isSafeUrl,
  renderForm,
  renderPlainText,
  renderScreen,
  renderSemantic,
  renderSurface,
  renderWidget,
  safeString,
  sanitizeControlChars,
  xtermColor,
} from "../web/renderer.mjs";
import {
  CAP_ERRORS,
  CAP_REGISTRY,
  CapBridge,
  RocWasmAppElement,
  WasmSessionPool,
  createRocWasmAppElementClass,
  defaultSessionPool,
  registerRocWasmApp,
} from "../web/embed.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const appsDir = join(here, "..", "..", "..", "apps");

async function readWasm(appId) {
  return readFile(join(appsDir, appId, "web", `${appId}-web.wasm`));
}

// ============================================================================
// Self-contained Strict Mock DOM (throws on ANY innerHTML/outerHTML access!)
// ============================================================================

class MockClassList {
  constructor(owner) {
    this._owner = owner;
    this._set = new Set();
  }
  _syncFromClassName(val) {
    this._set = new Set(String(val || "").split(/\s+/).filter(Boolean));
  }
  add(...tokens) {
    for (const t of tokens) if (t) this._set.add(String(t));
    this._owner._className = Array.from(this._set).join(" ");
  }
  remove(...tokens) {
    for (const t of tokens) this._set.delete(String(t));
    this._owner._className = Array.from(this._set).join(" ");
  }
  contains(token) {
    return this._set.has(String(token));
  }
  toArray() {
    return Array.from(this._set);
  }
}

class MockStyle {
  constructor() {
    this._props = new Map();
    this.color = "";
    this.backgroundColor = "";
    this.fontWeight = "";
  }
  setProperty(name, value) {
    this._props.set(String(name), String(value));
  }
  getPropertyValue(name) {
    return this._props.get(String(name)) ?? "";
  }
}

class MockNode {
  constructor(ownerDocument) {
    this.ownerDocument = ownerDocument;
    this.parentNode = null;
    this.childNodes = [];
  }
  append(...nodes) {
    for (const n of nodes) {
      const node = typeof n === "string" ? new MockTextNode(this.ownerDocument, n) : n;
      node.parentNode = this;
      this.childNodes.push(node);
    }
  }
  replaceChildren(...nodes) {
    for (const c of this.childNodes) c.parentNode = null;
    this.childNodes = [];
    this.append(...nodes);
  }
  get children() {
    return this.childNodes.filter((n) => n instanceof MockElement);
  }
}

class MockTextNode extends MockNode {
  constructor(ownerDocument, data) {
    super(ownerDocument);
    this.nodeType = 3;
    this.data = String(data);
  }
  get textContent() {
    return this.data;
  }
  set textContent(v) {
    this.data = String(v);
  }
}

class MockShadowRoot extends MockNode {
  constructor(ownerDocument, host, mode) {
    super(ownerDocument);
    this.host = host;
    this.mode = mode;
  }
  get textContent() {
    return this.childNodes.map((c) => c.textContent).join("");
  }
  querySelectorAll(selector) {
    return queryAllIn(this, selector);
  }
  querySelector(selector) {
    return queryAllIn(this, selector)[0] ?? null;
  }
}

class MockElement extends MockNode {
  constructor(ownerDocument, tagName = "div") {
    super(ownerDocument);
    this.nodeType = 1;
    this.tagName = String(tagName).toUpperCase();
    this.attrs = new Map();
    this.dataset = {};
    this.style = new MockStyle();
    this._className = "";
    this.classList = new MockClassList(this);
    this.listeners = new Map();
    this.hidden = false;
    this.disabled = false;
    this.type = "";
    this.value = "";
    this.checked = false;
    this.shadowRoot = null;
    // Standard Element.prototype.slot property (must never be shadowed!)
    this.slot = "";
  }

  get className() {
    return this._className;
  }
  set className(val) {
    this._className = String(val ?? "");
    this.classList._syncFromClassName(this._className);
  }
  get textContent() {
    return this.childNodes.map((c) => c.textContent).join("");
  }
  set textContent(val) {
    const str = String(val ?? "");
    this.childNodes = str ? [new MockTextNode(this.ownerDocument, str)] : [];
  }
  getAttribute(name) {
    return this.attrs.has(name) ? this.attrs.get(name) : null;
  }
  setAttribute(name, value) {
    const oldVal = this.getAttribute(name);
    const nextVal = String(value);
    this.attrs.set(name, nextVal);
    if (name === "class") this.className = nextVal;
    if (typeof this.attributeChangedCallback === "function") {
      const obs = this.constructor?.observedAttributes ?? [];
      if (obs.includes(name) && oldVal !== nextVal) {
        this.attributeChangedCallback(name, oldVal, nextVal);
      }
    }
  }
  removeAttribute(name) {
    const oldVal = this.getAttribute(name);
    this.attrs.delete(name);
    if (typeof this.attributeChangedCallback === "function") {
      const obs = this.constructor?.observedAttributes ?? [];
      if (obs.includes(name) && oldVal !== null) {
        this.attributeChangedCallback(name, oldVal, null);
      }
    }
  }
  hasAttribute(name) {
    return this.attrs.has(name);
  }
  attachShadow({ mode = "open" } = {}) {
    if (this.shadowRoot) throw new Error("ShadowRoot already attached");
    this.shadowRoot = new MockShadowRoot(this.ownerDocument, this, mode);
    return this.shadowRoot;
  }
  addEventListener(type, listener) {
    if (!this.listeners.has(type)) this.listeners.set(type, new Set());
    this.listeners.get(type).add(listener);
  }
  removeEventListener(type, listener) {
    this.listeners.get(type)?.delete(listener);
  }
  dispatchEvent(event) {
    const ev = event ?? { type: "" };
    if (ev.defaultPrevented === undefined) ev.defaultPrevented = false;
    if (ev.propagationStopped === undefined) ev.propagationStopped = false;
    if (typeof ev.preventDefault !== "function") {
      ev.preventDefault = () => {
        ev.defaultPrevented = true;
      };
    }
    if (typeof ev.stopPropagation !== "function") {
      ev.stopPropagation = () => {
        ev.propagationStopped = true;
      };
    }
    const set = this.listeners.get(ev.type);
    if (set) {
      for (const fn of set) fn.call(this, ev);
    }
    return !ev.defaultPrevented;
  }
  click() {
    this.dispatchEvent({ type: "click" });
  }
  querySelectorAll(selector) {
    return queryAllIn(this, selector);
  }
  querySelector(selector) {
    return queryAllIn(this, selector)[0] ?? null;
  }
}

// Strict runtime XSS tripwire: any innerHTML/outerHTML/insertAdjacentHTML usage fails immediately!
for (const forbidden of ["innerHTML", "outerHTML"]) {
  Object.defineProperty(MockElement.prototype, forbidden, {
    get() {
      throw new Error(`XSS violation: reading ${forbidden} is forbidden`);
    },
    set() {
      throw new Error(`XSS violation: writing ${forbidden} is forbidden`);
    },
  });
  Object.defineProperty(MockShadowRoot.prototype, forbidden, {
    get() {
      throw new Error(`XSS violation: reading ShadowRoot.${forbidden} is forbidden`);
    },
    set() {
      throw new Error(`XSS violation: writing ShadowRoot.${forbidden} is forbidden`);
    },
  });
}
MockElement.prototype.insertAdjacentHTML = function () {
  throw new Error("XSS violation: insertAdjacentHTML is forbidden");
};

function matchesSelector(el, selector) {
  if (!(el instanceof MockElement)) return false;
  if (selector.startsWith(".")) {
    return el.classList.contains(selector.slice(1));
  }
  if (selector.startsWith("[") && selector.endsWith("]")) {
    const inner = selector.slice(1, -1);
    const eq = inner.indexOf("=");
    if (eq === -1) return el.hasAttribute(inner);
    const k = inner.slice(0, eq);
    const v = inner.slice(eq + 1).replace(/^["']|["']$/g, "");
    return el.getAttribute(k) === v;
  }
  return el.tagName === selector.toUpperCase();
}

function queryAllIn(root, selector) {
  const out = [];
  const walk = (node) => {
    for (const child of node.childNodes) {
      if (child instanceof MockElement) {
        if (matchesSelector(child, selector)) out.push(child);
        walk(child);
      }
    }
  };
  walk(root);
  return out;
}

class MockCustomElementRegistry {
  constructor() {
    this._defs = new Map();
  }
  define(name, ctor) {
    this._defs.set(name.toLowerCase(), ctor);
  }
  get(name) {
    return this._defs.get(name.toLowerCase());
  }
}

class MockDocument {
  constructor(registry = null) {
    this.registry = registry;
  }
  createElement(tagName) {
    const lower = String(tagName).toLowerCase();
    const Ctor = this.registry?.get(lower);
    if (Ctor) {
      const el = new Ctor();
      el.ownerDocument = this;
      el.tagName = lower.toUpperCase();
      return el;
    }
    return new MockElement(this, tagName);
  }
  createTextNode(text) {
    return new MockTextNode(this, text);
  }
}

function makeContainer() {
  const doc = new MockDocument();
  const container = doc.createElement("div");
  return { doc, container };
}

// ============================================================================
// 1. Real Compiled WASM Rendering Tests
// ============================================================================

test("renderScreen: real chess-web.wasm renders styled spans, bold white pieces, cursor, and exact rows", async () => {
  const app = await WebWasmApp.instantiate(await readWasm("chess"), 0n);
  const parsed = parseView(app.view());
  assert.equal(parsed.kind, "screen");
  assert.equal(parsed.width, 44);
  assert.equal(parsed.height, 16);

  const { container } = makeContainer();
  renderScreen(container, parsed);

  const rows = container.querySelectorAll(".screen-row");
  assert.equal(rows.length, 16);
  for (let y = 0; y < 16; y++) {
    assert.equal(rows[y].textContent, parsed.rows[y].padEnd(parsed.width, " "));
  }

  const allSpans = container.querySelectorAll(".screen-span");
  assert.ok(allSpans.length >= 8, `expected >= 8 styled spans in chess, got ${allSpans.length}`);

  // Row 2: black back rank in xterm 245 (#8a8a8a), non-bold
  const row2Spans = rows[2].querySelectorAll(".screen-span");
  assert.ok(row2Spans.length >= 1);
  assert.equal(row2Spans[0].style.color, xtermColor(245));
  assert.equal(row2Spans[0].style.color, "#8a8a8a");
  assert.equal(row2Spans[0].style.fontWeight, "");
  assert.ok(!row2Spans[0].classList.contains("screen-bold"));

  // Row 8: white pawns (#ffffff bold) and yellow cursor brackets (#ffff00 bold)
  const row8Spans = rows[8].querySelectorAll(".screen-span");
  assert.ok(row8Spans.some((s) => s.style.color === "#ffffff" && s.style.fontWeight === "700" && s.classList.contains("screen-bold")));
  assert.ok(row8Spans.some((s) => s.style.color === "#ffff00" && s.style.fontWeight === "700" && s.textContent.includes("[")));
});

test("renderScreen: real checkers-web.wasm renders 26 spans with red, black, and yellow cursor colors", async () => {
  const app = await WebWasmApp.instantiate(await readWasm("checkers"), 0n);
  const parsed = parseView(app.view());
  assert.equal(parsed.kind, "screen");
  assert.equal(parsed.height, 18);

  const { container } = makeContainer();
  renderScreen(container, parsed);

  const rows = container.querySelectorAll(".screen-row");
  assert.equal(rows.length, 18);
  for (let y = 0; y < 18; y++) {
    assert.equal(rows[y].textContent, parsed.rows[y].padEnd(parsed.width, " "));
  }

  const allSpans = container.querySelectorAll(".screen-span");
  assert.equal(allSpans.length, 26);
  const colors = new Set(allSpans.map((s) => s.style.color));
  assert.ok(colors.has("#ff5f5f"), "expected red piece color #ff5f5f (xterm 203)");
  assert.ok(colors.has("#8a8a8a"), "expected black piece color #8a8a8a (xterm 245)");
  assert.ok(colors.has("#ffff00"), "expected cursor color #ffff00 (xterm 226)");
  assert.ok(allSpans.some((s) => s.style.color === "#ffff00" && s.style.fontWeight === "700"));
});

test("renderScreen: real space-invaders-web.wasm renders all 4 alien row colors and 25 exact rows", async () => {
  const app = await WebWasmApp.instantiate(await readWasm("space-invaders"), 0n);
  const parsed = parseView(app.view());
  assert.equal(parsed.kind, "screen");
  assert.equal(parsed.width, 40);
  assert.equal(parsed.height, 25);

  const { container } = makeContainer();
  renderScreen(container, parsed);

  const rows = container.querySelectorAll(".screen-row");
  assert.equal(rows.length, 25);
  for (let y = 0; y < 25; y++) {
    assert.equal(rows[y].textContent, parsed.rows[y].padEnd(parsed.width, " "));
  }

  const allSpans = container.querySelectorAll(".screen-span");
  assert.ok(allSpans.length >= 32, `expected >= 32 spans in space-invaders, got ${allSpans.length}`);
  const colors = new Set(allSpans.map((s) => s.style.color));
  assert.ok(colors.has("#ff0000"), "expected alien row 1 color #ff0000 (196)");
  assert.ok(colors.has("#ff8700"), "expected alien row 2 color #ff8700 (208)");
  assert.ok(colors.has("#ffff00"), "expected alien row 3 color #ffff00 (226)");
  assert.ok(colors.has("#00ff00"), "expected alien row 4 color #00ff00 (46)");
});

test("renderPlainText: real tic-tac-toe-web.wasm renders interactive 3x3 board and dispatches click input", async () => {
  const app = await WebWasmApp.instantiate(await readWasm("tic-tac-toe"), 0n);
  const parsed = parseView(app.view());
  assert.equal(parsed.kind, "text");

  const { container } = makeContainer();
  const clicks = [];
  renderPlainText(container, parsed.text, { onInput: (v) => clicks.push(v) });

  const cells = container.querySelectorAll(".ttt-cell");
  assert.equal(cells.length, 9);
  assert.equal(cells[4].disabled, false);
  cells[4].click();
  assert.deepEqual(clicks, ["4"]);

  // Play a winning X line and verify remaining open cells disable
  for (const cell of ["0", "3", "1", "4", "2"]) app.update(1, cell);
  renderPlainText(container, app.view(), { onInput: (v) => clicks.push(v) });
  const postCells = container.querySelectorAll(".ttt-cell");
  assert.ok(postCells.every((btn) => btn.disabled === true));
});

// ============================================================================
// 2. renderScreen Edge Cases, Unicode, Token Overlays & XSS Safety
// ============================================================================

test("renderScreen: supports canonical length, legacy len, length precedence, bg, bold-only, and ignores no-op/invalid spans", () => {
  const { container } = makeContainer();
  renderScreen(container, {
    width: 14,
    height: 3,
    rows: ["AABBCCDD      ", "BOLD_NOOP     ", "BAD_COLORS    "],
    styles: [
      [
        { x: 0, length: 2, fg: 196, bg: 0, bold: false },
        { x: 2, len: 2, fg: 46, bg: 234, bold: false },
        // Both length and len present: canonical length (2) must win over legacy len (6)
        { x: 4, length: 2, len: 6, fg: 226, bg: 0, bold: true },
      ],
      [
        { x: 0, length: 4, fg: 0, bg: 0, bold: true },
        { x: 5, length: 4, fg: 0, bg: 0, bold: false },
      ],
      [
        { x: 0, length: 3, fg: -1, bg: 256, bold: false },
        { x: 4, length: 6, fg: Number.NaN, bg: 234, bold: false },
      ],
    ],
  });

  const rows = container.querySelectorAll(".screen-row");
  assert.equal(rows.length, 3);
  assert.equal(rows[0].textContent, "AABBCCDD      ");
  const r0Spans = rows[0].querySelectorAll(".screen-span");
  assert.equal(r0Spans.length, 3);
  assert.equal(r0Spans[0].textContent, "AA");
  assert.equal(r0Spans[0].style.color, "#ff0000");
  assert.equal(r0Spans[1].textContent, "BB");
  assert.equal(r0Spans[1].style.color, "#00ff00");
  assert.equal(r0Spans[1].style.backgroundColor, "#1c1c1c");
  assert.equal(r0Spans[2].textContent, "CC");
  assert.equal(r0Spans[2].style.color, "#ffff00");
  assert.equal(r0Spans[2].style.fontWeight, "700");

  // Row 1: bold-only span emits <span>, no-op span emits plain text (no <span>)
  const r1Spans = rows[1].querySelectorAll(".screen-span");
  assert.equal(r1Spans.length, 1);
  assert.equal(r1Spans[0].textContent, "BOLD");
  assert.equal(r1Spans[0].style.fontWeight, "700");
  assert.equal(r1Spans[0].style.color, "");

  // Row 2: out-of-range fg/bg coerced to 0; valid bg: 234 still renders
  const r2Spans = rows[2].querySelectorAll(".screen-span");
  assert.equal(r2Spans.length, 1);
  assert.equal(r2Spans[0].textContent, "COLORS");
  assert.equal(r2Spans[0].style.backgroundColor, "#1c1c1c");
  assert.equal(r2Spans[0].style.color, "");
});

test("renderScreen: overlapping, unsorted, negative-x, out-of-bounds, and NaN spans never duplicate or drop text", () => {
  const { container } = makeContainer();
  const rowText = "0123456789";
  renderScreen(container, {
    width: 10,
    height: 3,
    rows: [rowText], // intentionally shorter than height, styles intentionally omitted for row 2
    styles: [
      [
        { x: 8, length: 50, fg: 46, bg: 0, bold: false },
        { x: -3, length: 5, fg: 196, bg: 0, bold: false },
        { x: 1, length: 5, fg: 226, bg: 0, bold: true },
        { x: 3, length: 2, fg: 21, bg: 0, bold: false },
        { x: 0, length: 0, fg: 196, bg: 0, bold: false },
        { x: 2, length: -4, fg: 196, bg: 0, bold: false },
        { x: Number.NaN, length: 2, fg: 196, bg: 0, bold: false },
        { x: 2, length: Number.POSITIVE_INFINITY, fg: 196, bg: 0, bold: false },
      ],
    ],
  });

  const rows = container.querySelectorAll(".screen-row");
  assert.equal(rows.length, 3);
  assert.equal(rows[0].textContent, rowText);
  assert.equal(rows[1].textContent, " ".repeat(10));
  assert.equal(rows[2].textContent, " ".repeat(10));

  // First-span-wins on overlap: x=-3..2 paints cols 0..2 red; x=1..6 paints remaining cols 2..6 yellow
  const r0Spans = rows[0].querySelectorAll(".screen-span");
  assert.equal(r0Spans[0].textContent, "01");
  assert.equal(r0Spans[0].style.color, "#ff0000");
  assert.equal(r0Spans[1].textContent, "2345");
  assert.equal(r0Spans[1].style.color, "#ffff00");
  assert.equal(r0Spans[2].textContent, "89");
  assert.equal(r0Spans[2].style.color, "#00ff00");
});

test("renderScreen: Unicode BMP chess pieces and astral surrogate pairs slice cleanly by codepoint", () => {
  const { container } = makeContainer();
  const bmpRow = "♔♕♖♗♘♙♚♛♜♝♞♟";
  const astralRow = "a🚀b🛸c";
  renderScreen(container, {
    width: 12,
    height: 2,
    rows: [bmpRow, astralRow],
    styles: [
      [
        { x: 1, length: 2, fg: 231, bg: 0, bold: true },
        { x: 6, length: 2, fg: 245, bg: 0, bold: false },
      ],
      [
        { x: 1, length: 1, fg: 208, bg: 0, bold: false },
        { x: 3, length: 2, fg: 46, bg: 0, bold: true },
      ],
    ],
  });

  const rows = container.querySelectorAll(".screen-row");
  assert.equal(rows[0].textContent, bmpRow);
  const bmpSpans = rows[0].querySelectorAll(".screen-span");
  assert.equal(bmpSpans[0].textContent, "♕♖");
  assert.equal(bmpSpans[1].textContent, "♚♛");

  assert.equal(rows[1].textContent, `${astralRow}${" ".repeat(7)}`);
  const astralSpans = rows[1].querySelectorAll(".screen-span");
  assert.equal(astralSpans[0].textContent, "🚀");
  assert.equal(astralSpans[1].textContent, "🛸c");
});

test("renderScreen: doc.tokens semantic overlay overrides fg & bold while retaining underlying bg", () => {
  const { container } = makeContainer();
  renderScreen(container, {
    width: 24,
    height: 1,
    rows: ["WARN CODE MUTE OKAY LINK"],
    styles: [[{ x: 0, length: 24, fg: 196, bg: 234, bold: false }]],
    tokens: [
      [
        { x: 0, length: 4, token: "warning" },
        { x: 5, length: 4, token: "code" },
        { x: 10, length: 4, token: "muted" },
        { x: 15, length: 4, token: "success" },
        { x: 20, length: 4, token: "link" },
      ],
    ],
  });

  const spans = container.querySelectorAll(".screen-span");
  const warn = spans.find((s) => s.textContent === "WARN");
  const code = spans.find((s) => s.textContent === "CODE");
  const muted = spans.find((s) => s.textContent === "MUTE");
  const ok = spans.find((s) => s.textContent === "OKAY");
  const link = spans.find((s) => s.textContent === "LINK");

  assert.equal(warn.style.color, xtermColor(STYLE_TOKENS.warning.fg));
  assert.equal(warn.style.backgroundColor, "#1c1c1c");
  assert.equal(warn.style.fontWeight, "700");
  assert.equal(warn.dataset.token, "warning");

  assert.equal(code.style.color, xtermColor(STYLE_TOKENS.code.fg));
  assert.equal(code.style.backgroundColor, "#1c1c1c");
  assert.equal(muted.style.color, xtermColor(STYLE_TOKENS.muted.fg));
  assert.equal(ok.style.color, xtermColor(STYLE_TOKENS.success.fg));
  assert.equal(link.style.color, xtermColor(STYLE_TOKENS.link.fg));
});

test("renderScreen: sanitizes raw control characters and neutralizes XSS HTML payloads", () => {
  const { container } = makeContainer();
  const payload = "<script>alert(1)</script>\x1b[31m";
  renderScreen(container, {
    width: payload.length,
    height: 1,
    rows: [payload],
    styles: [[{ x: 0, length: payload.length, fg: 196, bg: 0, bold: false }]],
  });

  assert.equal(container.querySelectorAll("script").length, 0);
  const rowText = container.querySelector(".screen-row").textContent;
  assert.ok(!rowText.includes("\x1b"), "ESC control byte must be replaced with space");
  assert.ok(rowText.includes("<script>alert(1)</script>"));
});

// ============================================================================
// 3. Multi-Surface Rendering Tests (text/1, semantic/1, form/1, widget/1)
// ============================================================================

test("parseView & renderSurface: handles text/1, semantic/1 (incl. XSS/URL blocking & embed-slot), form/1, and widget/1", () => {
  // text/1
  {
    const { container } = makeContainer();
    const raw = JSON.stringify({ kind: "text", version: 1, width: 40, lines: ["line 1", "line 2"] });
    const parsed = parseView(raw);
    assert.equal(parsed.kind, "text");
    assert.equal(parsed.version, 1);
    assert.equal(parsed.text, "line 1\nline 2");
    assert.equal(renderSurface(container, raw), "text");
    assert.equal(container.querySelector(".plain-pre").textContent, "line 1\nline 2");
  }

  // semantic/1
  {
    const { container } = makeContainer();
    const events = [];
    const semRaw = JSON.stringify({
      kind: "semantic",
      version: 1,
      title: "Demo App",
      root: {
        kind: "page",
        attrs: { title: "Home" },
        children: [
          { kind: "heading", attrs: { level: 2 }, text: "Section" },
          {
            kind: "list",
            children: [
              { kind: "item", text: "Alpha" },
              { kind: "item", text: "Beta" },
            ],
          },
          {
            kind: "table",
            children: [
              {
                kind: "row",
                children: [{ kind: "cell", attrs: { cell_kind: "header" }, text: "Col" }],
              },
              {
                kind: "row",
                children: [{ kind: "cell", text: "Val" }],
              },
            ],
          },
          { kind: "button", attrs: { label: "Go", action: "do-go" } },
          { kind: "link", attrs: { label: "Safe", to: "https://example.org/docs" } },
          { kind: "link", attrs: { label: "Evil", to: "javascript:alert(1)" } },
          { kind: "raw", text: "<img src=x onerror=alert(1)>" },
          {
            kind: "embed-slot",
            attrs: {
              kind: "wasm",
              app: "chess",
              slot: "main",
              mode: "embed",
              src: "./apps/chess-web.wasm",
              caps: "players",
              fallback: "Chess requires WASM",
            },
          },
        ],
      },
      actions: [{ id: "refresh", label: "Refresh" }],
    });

    assert.equal(renderSurface(container, semRaw, { onAction: (a) => events.push(a) }), "semantic");
    assert.equal(container.querySelectorAll("script").length, 0);
    assert.equal(container.querySelectorAll("img").length, 0);
    assert.equal(container.querySelector(".sem-page-title").textContent, "Home");
    assert.equal(container.querySelectorAll("li").length, 2);
    assert.equal(container.querySelectorAll("th").length, 1);
    assert.equal(container.querySelectorAll("td").length, 1);

    const links = container.querySelectorAll("a");
    assert.equal(links.length, 2);
    assert.equal(links[0].getAttribute("href"), "https://example.org/docs");
    assert.equal(links[1].getAttribute("href"), null);
    assert.equal(links[1].dataset.blockedHref, "true");

    const blockedRaw = container.querySelector(".sem-raw-blocked");
    assert.ok(blockedRaw);
    assert.equal(blockedRaw.textContent, "<img src=x onerror=alert(1)>");

    const embed = container.querySelector("roc-wasm-app");
    assert.ok(embed);
    assert.equal(embed.getAttribute("app"), "chess");
    assert.equal(embed.getAttribute("slot"), "main");
    assert.equal(embed.getAttribute("mode"), "embed");
    assert.equal(embed.querySelector("noscript").textContent, "Chess requires WASM");

    const btns = container.querySelectorAll("button");
    btns[0].click();
    btns[1].click();
    assert.deepEqual(events, ["do-go", "refresh"]);
  }

  // Semantic forms submit their named values and the clicked action.
  {
    const { container } = makeContainer();
    const results = [];
    const form = {
      kind: "semantic",
      root: {
        kind: "form",
        attrs: { form_id: "add_task" },
        children: [
          { kind: "field", attrs: { input_type: "text", label: "Task id", name: "id", value: "task-1" } },
          { kind: "field", attrs: { input_type: "text", label: "New task", name: "text", value: "Morning plan" } },
          { kind: "button", attrs: { action: "add_task", label: "Add task" } },
        ],
      },
    };
    const renderOptions = { onFormSubmit: (result) => results.push(result) };
    renderSurface(container, form, renderOptions);
    const fields = container.querySelectorAll(".sem-field-input");
    fields[0].value = "task-1";
    fields[1].value = "Morning plan draft";
    const formElement = container.querySelector(".sem-form");
    const submitter = container.querySelector(".sem-button");
    formElement.dispatchEvent({ type: "submit", submitter });
    assert.equal(results.length, 1);
    assert.equal(results[0].form_id, "add_task");
    assert.equal(results[0].action_id, "add_task");
    assert.equal(results[0].kind, "submit");
    assert.deepEqual({ ...results[0].values }, { id: "task-1", text: "Morning plan draft" });
  }

  // form/1
  {
    const { container } = makeContainer();
    const results = [];
    const formRaw = JSON.stringify({
      kind: "form",
      version: 1,
      form_id: "login",
      presentation_token: "tok-1",
      title: "Sign In",
      fields: [
        { kind: "text", id: "user", label: "User", value: "alice" },
        { kind: "number", id: "port", label: "Port", value: 8080 },
        { kind: "choice", id: "role", label: "Role", choices: ["viewer", "editor"], value: "editor" },
        { kind: "confirm", id: "agree", label: "Agree", value: true },
      ],
      actions: [
        { id: "ok", label: "Submit", kind: "submit" },
        { id: "cancel", label: "Cancel", kind: "cancel" },
      ],
    });
    assert.equal(renderSurface(container, formRaw, { onFormResult: (r) => results.push(r) }), "form");
    const submitBtn = container.querySelector(".world-form-btn-submit");
    submitBtn.click();
    assert.equal(results.length, 1);
    assert.equal(Object.getPrototypeOf(results[0].values), null);
    assert.deepEqual(results[0], {
      form_id: "login",
      presentation_token: "tok-1",
      action_id: "ok",
      kind: "submit",
      values: Object.assign(Object.create(null), {
        user: "alice",
        port: 8080,
        role: "editor",
        agree: true,
      }),
    });
  }

  // widget/1
  {
    const { container } = makeContainer();
    const actions = [];
    const widgetRaw = JSON.stringify({
      kind: "widget",
      version: 1,
      title: "Controls",
      controls: [
        { kind: "button", id: "play", label: "Play", action: "start" },
        { kind: "toggle", id: "mute", label: "Mute", on: true },
        { kind: "link", id: "bad", label: "Bad", href: "javascript:void(0)" },
      ],
    });
    assert.equal(renderSurface(container, widgetRaw, { onAction: (a) => actions.push(a) }), "widget");
    const toggle = container.querySelector(".world-widget-toggle");
    assert.equal(toggle.getAttribute("aria-pressed"), "true");
    assert.equal(container.querySelector("a").getAttribute("href"), null);
    container.querySelector(".world-widget-button").click();
    toggle.click();
    assert.deepEqual(actions, ["start", "mute"]);
  }
});

// ============================================================================
// 4. CapBridge Purity, Fail-Closed, Embed vs Integrate Algebra & Audit Log
// ============================================================================

test("CapBridge: fail-closed unknown caps, sensor exclusion from *, pure vs impure classification", () => {
  assert.equal(CAP_REGISTRY["layout.self"].purity, "pure");
  assert.equal(CAP_REGISTRY["embed.slot"].purity, "pure");
  assert.equal(CAP_REGISTRY["layout.inspect.background"].sensor, true);

  const wildcard = new CapBridge({ sessionId: "w", appId: "host", allowedCaps: ["*"] });
  assert.equal(wildcard.isPure(), false);
  assert.equal(wildcard.isAllowed("players"), true);
  assert.equal(wildcard.isAllowed("time.tick:1000"), true);
  // Unknown cap fails closed even with "*"
  assert.equal(wildcard.isAllowed("nonexistent.secret"), false);
  assert.equal(wildcard.handleRequest({ id: "r1", cap: "nonexistent.secret" }).error, CAP_ERRORS.UNKNOWN_CAP);
  // Sensor cap excluded from "*"
  assert.equal(wildcard.isAllowed("layout.inspect.background"), false);
  assert.equal(wildcard.inspectTierAllowed(3).error, CAP_ERRORS.CAP_DENIED);
  // Cross-boundary cap excluded from "*"
  assert.equal(wildcard.isAllowed("ipc.call"), false);

  const pureBridge = new CapBridge({ sessionId: "p", appId: "layout", allowedCaps: ["layout.self", "embed.slot"] });
  assert.equal(pureBridge.isPure(), true);
  assert.equal(pureBridge.effectivePermissions().isPure, true);
  assert.deepEqual(pureBridge.effectivePermissions().impure, []);

  const impureBridge = new CapBridge({ sessionId: "i", appId: "game", allowedCaps: ["layout.self", "players", "time.tick:1000"] });
  assert.equal(impureBridge.isPure(), false);
  assert.equal(impureBridge.canSubscribe("time.tick:0").error, CAP_ERRORS.BAD_ARGS);
  assert.equal(impureBridge.canSubscribe("time.tick:1000").ok, true);
});

test("CapBridge: embed preserves outer purity & refuses cross-boundary calls; integrate upserts & allows cloned IPC", () => {
  const pureLayout = new CapBridge({
    sessionId: "layout-1",
    appId: "layout",
    mode: "embed",
    allowedCaps: ["layout.self", "embed.slot"],
  });
  const impureChild = new CapBridge({
    sessionId: "game-1",
    appId: "space-invaders",
    mode: "embed",
    allowedCaps: ["layout.self", "time.tick:1000", "players"],
  });

  // Embed mode: containment & isolation
  const embedComp = CapBridge.compose("embed", pureLayout, impureChild);
  assert.equal(embedComp.mode, "embed");
  assert.equal(embedComp.allowDirectIpc, false);
  assert.equal(embedComp.isolationEnforced, true);
  assert.equal(embedComp.parentEffective.isPure, true);
  assert.equal(embedComp.childEffective.isPure, false);

  const blockedIpc = impureChild.invokeCrossBoundary({
    toSessionId: "layout-1",
    cap: "ipc.call",
    payload: { score: 10 },
  });
  assert.equal(blockedIpc.ok, false);
  assert.equal(blockedIpc.error, CAP_ERRORS.ISOLATION_BOUNDARY_VIOLATION);

  const blockedReq = impureChild.handleRequest({ id: "req-x", cap: "ipc.call" });
  assert.equal(blockedReq.ok, false);
  assert.equal(blockedReq.error, CAP_ERRORS.ISOLATION_BOUNDARY_VIOLATION);
  assert.ok(impureChild.auditLog().some((e) => e.error === CAP_ERRORS.ISOLATION_BOUNDARY_VIOLATION));

  // Integrate mode: upsert union of pure + impure into single set
  const intComp = CapBridge.compose("integrate", pureLayout, impureChild);
  assert.equal(intComp.mode, "integrate");
  assert.equal(intComp.allowDirectIpc, true);
  assert.equal(intComp.unified.isPure, false);
  assert.deepEqual(intComp.unified.pure, ["embed.slot", "layout.self"]);
  assert.deepEqual(intComp.unified.impure, ["players", "time.tick:1000"]);

  const integrated = CapBridge.integrate(pureLayout, impureChild, { extraCaps: ["ipc.call"] });
  assert.equal(integrated.mode, "integrate");
  assert.equal(integrated.isPure(), false);

  const received = [];
  integrated.onMessage("game-1", (msg) => {
    received.push(msg);
    return "ack";
  });

  const payload = { nested: { count: 1 } };
  const ipcRes = integrated.invokeCrossBoundary({
    fromSessionId: "layout-1",
    toSessionId: "game-1",
    cap: "ipc.call",
    payload,
  });
  assert.equal(ipcRes.ok, true);
  assert.equal(ipcRes.delivered, 1);
  assert.deepEqual(ipcRes.responses, ["ack"]);

  // Structured clone verification: mutating sender object does not mutate delivered copy
  payload.nested.count = 999;
  assert.equal(received[0].payload.nested.count, 1);

  // Ungranted cross-boundary cap still denied in integrate mode
  const deniedPortal = integrated.invokeCrossBoundary({
    toSessionId: "game-1",
    cap: "portal.send",
    payload: {},
  });
  assert.equal(deniedPortal.ok, false);
  assert.equal(deniedPortal.error, CAP_ERRORS.CAP_DENIED);
});

// ============================================================================
// 5. WasmSessionPool Live Multi-Session & Tier 0-3 Introspection Tests
// ============================================================================

test("WasmSessionPool: concurrent live sessions survive backgrounding, cap-gated background tick, and Tier 0-3 introspection", async () => {
  const [chessBytes, siBytes] = await Promise.all([
    readWasm("chess"),
    readWasm("space-invaders"),
  ]);
  const pool = new WasmSessionPool();

  // Mount chess on page-a
  await pool.mount({
    sessionId: "sess-chess",
    appId: "chess",
    slotId: "left",
    pageId: "page-a",
    rect: { x: 0, y: 0, width: 400, height: 300 },
    bytes: chessBytes,
    allowedCaps: ["layout.self", "players"],
  });
  pool.sendHostEvent("sess-chess", {
    cap: "players",
    event: "joined",
    participant: { id: 1, name: "p1" },
  });
  pool.sendInput("sess-chess", 1, "x");
  pool.sendInput("sess-chess", 1, " ww ");
  const chessRecordsBefore = pool.getRecordsRaw("sess-chess");
  assert.equal(pool.getRecords("sess-chess").plies, 2);

  // Mount space-invaders (granted time.tick:500) on page-b
  await pool.mount({
    sessionId: "sess-si-ok",
    appId: "space-invaders",
    slotId: "main",
    pageId: "page-b",
    bytes: siBytes,
    allowedCaps: ["layout.self", "time.tick:500"],
  });
  pool.sendInput("sess-si-ok", 1, "d");
  pool.sendInput("sess-si-ok", 1, " ");
  pool.sendHostEvent("sess-si-ok", { cap: "time.tick", interval: 500, now: 1 });
  pool.sendHostEvent("sess-si-ok", { cap: "time.tick", interval: 500, now: 2 });
  assert.equal(pool.getRecords("sess-si-ok").ticks, 2);

  // Mount ungranted space-invaders (no time.tick) on page-a
  await pool.mount({
    sessionId: "sess-si-denied",
    appId: "space-invaders",
    slotId: "right",
    pageId: "page-a",
    bytes: siBytes,
    allowedCaps: ["layout.self"],
    escalated: true,
  });

  // Opaque session listing never leaks raw WASM app/memory/model
  for (const desc of pool.listSessions()) {
    assert.equal("app" in desc, false);
    assert.equal("memory" in desc, false);
    assert.equal("model" in desc, false);
    assert.equal("ex" in desc, false);
  }

  // Background both space-invaders sessions and chess
  pool.background("sess-chess");
  pool.background("sess-si-ok");
  pool.background("sess-si-denied");

  // Run tickBackground 3 times -> sess-si-ok advances ticks 2 -> 5 and kills an alien (score=10)
  for (let i = 0; i < 3; i++) {
    const tickResults = pool.tickBackground(1000 * (i + 3));
    const okRes = tickResults.find((r) => r.sessionId === "sess-si-ok");
    const deniedRes = tickResults.find((r) => r.sessionId === "sess-si-denied");
    assert.equal(okRes.ticked, true);
    assert.equal(deniedRes.ticked, false);
    assert.equal(deniedRes.denied, true);
    assert.equal(deniedRes.error, CAP_ERRORS.CAP_DENIED);
  }

  const siRecs = pool.getRecords("sess-si-ok");
  assert.equal(siRecs.ticks, 5);
  assert.equal(siRecs.score, 10);
  assert.equal(siRecs.aliens_left, 31);
  assert.equal(pool.getRecords("sess-si-denied").ticks, 0);

  // Foreground and re-mount chess into a new slot without resetting WASM state
  const remount = await pool.mount({
    sessionId: "sess-chess",
    appId: "chess",
    slotId: "center-new",
    pageId: "page-a",
    bytes: chessBytes,
  });
  assert.equal(remount.reused, true);
  assert.equal(pool.getRecords("sess-chess").plies, 2);
  assert.equal(pool.getRecordsRaw("sess-chess"), chessRecordsBefore);

  // Also foreground sess-si-ok on page-b so page-a and page-b both have foreground slots
  pool.foreground("sess-si-ok", { pageId: "page-b" });

  // Tier 0: self only
  const t0 = pool.inspect(0, { requesterSessionId: "sess-chess" });
  assert.equal(t0.ok, true);
  assert.equal(t0.self.sessionId, "sess-chess");
  assert.equal("slots" in t0, false);

  // Tier 1 denied without layout.inspect.page
  assert.equal(pool.inspect(1, { requesterSessionId: "sess-chess" }).error, CAP_ERRORS.CAP_DENIED);

  // Tier 1 allowed with layout.inspect.page -> sees only page-a foreground slots
  const pageInspector = new CapBridge({ allowedCaps: ["layout.inspect.page"] });
  const t1 = pool.inspect(1, { requesterSessionId: "sess-chess", capBridge: pageInspector });
  assert.equal(t1.ok, true);
  assert.equal(t1.pageId, "page-a");
  assert.deepEqual(t1.slots.map((s) => s.sessionId), ["sess-chess"]);

  // Tier 2 denied to pageInspector, allowed to pagesInspector -> sees page-a & page-b foreground slots
  assert.equal(pool.inspect(2, { capBridge: pageInspector }).error, CAP_ERRORS.CAP_DENIED);
  const pagesInspector = new CapBridge({ allowedCaps: ["layout.inspect.pages"] });
  const t2 = pool.inspect(2, { capBridge: pagesInspector });
  assert.equal(t2.ok, true);
  assert.deepEqual(Object.keys(t2.pages).sort(), ["page-a", "page-b"]);
  assert.equal("background" in t2, false);

  // Tier 3 denied even to wildcard "*", allowed ONLY with explicit layout.inspect.background
  const starBridge = new CapBridge({ allowedCaps: ["*"] });
  assert.equal(pool.inspect(3, { capBridge: starBridge }).error, CAP_ERRORS.CAP_DENIED);

  const bgInspector = new CapBridge({ allowedCaps: ["layout.inspect.background"] });
  const t3 = pool.inspect(3, { capBridge: bgInspector });
  assert.equal(t3.ok, true);
  assert.deepEqual(t3.background.map((s) => s.sessionId), ["sess-si-denied"]);
  assert.deepEqual(t3.escalated.map((s) => s.sessionId), ["sess-si-denied"]);
});

// ============================================================================
// 6. <roc-wasm-app> Custom Element Lifecycle, Isolation & Persistence Tests
// ============================================================================

test("<roc-wasm-app>: Node-safe import, fallback on error, Shadow DOM render, key isolation, ResizeObserver, and session persistence", async () => {
  // Verify top-level RocWasmAppElement was imported safely in Node without DOM globals
  assert.equal(typeof RocWasmAppElement, "function");

  const registry = new MockCustomElementRegistry();
  const TestRocWasmApp = createRocWasmAppElementClass(MockElement);
  assert.equal(registerRocWasmApp(registry, "roc-wasm-app", TestRocWasmApp), true);
  assert.equal(registerRocWasmApp(registry, "roc-wasm-app", TestRocWasmApp), false);

  const doc = new MockDocument(registry);
  const pool = new WasmSessionPool();

  // (a) Invalid WASM bytes keep fallback visible and report safe error
  const badEl = doc.createElement("roc-wasm-app");
  badEl.setPool(pool);
  badEl.setAttribute("app", "broken");
  badEl.setAttribute("slot", "err-slot");
  badEl.setAttribute("mode", "embed");
  const fallbackChild = doc.createElement("noscript");
  fallbackChild.textContent = "Static semantic fallback";
  badEl.append(fallbackChild);
  badEl.connectedCallback();

  // Before load: fallback visible, stage hidden
  assert.equal(badEl.shadowRoot.querySelector(".roc-fallback").hidden, false);
  assert.equal(badEl.shadowRoot.querySelector(".roc-stage").hidden, true);
  // slotId reads attribute without shadowing Element.prototype.slot
  assert.equal(badEl.slotId, "err-slot");
  assert.equal(badEl.slot, "");

  const errorEvents = [];
  badEl.addEventListener("roc-wasm-error", (ev) => errorEvents.push(ev));
  await badEl.loadBytes(new Uint8Array([0, 1, 2, 3]));

  assert.equal(badEl.sessionState, "error");
  assert.equal(badEl.shadowRoot.querySelector(".roc-fallback").hidden, false);
  assert.equal(badEl.shadowRoot.querySelector(".roc-stage").hidden, true);
  assert.equal(badEl.shadowRoot.querySelector(".roc-error").hidden, false);
  assert.ok(badEl.shadowRoot.querySelector(".roc-error").textContent.includes("broken"));
  assert.equal(errorEvents.length, 1);
  assert.equal(errorEvents[0].composed, false);

  // (b) Load real chess-web.wasm into element A with shared session-id
  const chessBytes = await readWasm("chess");
  const elA = doc.createElement("roc-wasm-app");
  elA.setPool(pool);
  elA.setAttribute("app", "chess");
  elA.setAttribute("slot", "pane-1");
  elA.setAttribute("mode", "embed");
  elA.setAttribute("caps", "layout.self, players");
  elA.setAttribute("session-id", "shared-chess");

  // Simulate ResizeObserver
  let resizeCb = null;
  const origRO = globalThis.ResizeObserver;
  globalThis.ResizeObserver = class MockResizeObserver {
    constructor(cb) {
      resizeCb = cb;
    }
    observe() {}
    disconnect() {}
  };

  try {
    elA.connectedCallback();
    const handle = await elA.loadBytes(chessBytes);
    assert.ok(handle);
    assert.equal(elA.sessionState, "ready");
    assert.equal(elA.shadowRoot.querySelector(".roc-fallback").hidden, true);
    assert.equal(elA.shadowRoot.querySelector(".roc-stage").hidden, false);

    // Shadow DOM contains real styled spans from chess-web.wasm
    const spans = elA.shadowRoot.querySelectorAll(".screen-span");
    assert.ok(spans.length >= 8);

    // Private encapsulation: no raw WASM app/memory/model exposed on element or opaqueHandle
    assert.equal("app" in elA, false);
    assert.equal("wasm" in elA, false);
    assert.equal("memory" in handle, false);
    assert.equal("model" in handle, false);

    // Cross-boundary IPC refused in embed mode
    const cross = elA.requestCrossBoundary({ toSessionId: "other", payload: { hi: 1 } });
    assert.equal(cross.ok, false);
    assert.equal(cross.error, CAP_ERRORS.ISOLATION_BOUNDARY_VIOLATION);

    // ResizeObserver updates rect and triggers layout re-render
    assert.equal(typeof resizeCb, "function");
    resizeCb([{ contentRect: { x: 10, y: 20, width: 640, height: 384 } }]);
    assert.equal(elA.opaqueHandle.rect.width, 640);
    assert.equal(elA.opaqueHandle.rect.height, 384);

    // Keyboard input on stage prevents default AND stops propagation in embed mode
    const stage = elA.shadowRoot.querySelector(".roc-stage");
    const keys = ["x", " ", "w", "w", " "];
    for (const k of keys) {
      const ev = { key: k, type: "keydown" };
      stage.dispatchEvent(ev);
      assert.equal(ev.defaultPrevented, true);
      assert.equal(ev.propagationStopped, true);
    }
    assert.equal(pool.getRecords("shared-chess").plies, 2);

    // Disconnect element A -> session moves to background, stays alive
    elA.disconnectedCallback();
    assert.equal(elA.sessionState, "background");
    assert.equal(pool.has("shared-chess"), true);

    // Mount element B with the SAME session-id on the same pool -> resumes seamlessly!
    const elB = doc.createElement("roc-wasm-app");
    elB.setPool(pool);
    elB.setAttribute("app", "chess");
    elB.setAttribute("slot", "pane-2");
    elB.setAttribute("mode", "embed");
    elB.setAttribute("session-id", "shared-chess");
    elB.connectedCallback();

    assert.equal(elB.sessionState, "ready");
    assert.equal(pool.getRecords("shared-chess").plies, 2);
    assert.ok(elB.shadowRoot.querySelectorAll(".screen-span").length >= 8);

    // Explicit destroy removes session from pool
    elB.destroy();
    assert.equal(elB.sessionState, "destroyed");
    assert.equal(pool.has("shared-chess"), false);
  } finally {
    globalThis.ResizeObserver = origRO;
  }
});

// ============================================================================
// 7. Iter 2 Consolidated Security, Contract & Lifecycle Regression Suite
// ============================================================================

test("isSafeUrl: exports strict validator blocking backslash protocol-relative, C0/C1 control chars, and unsafe schemes", () => {
  for (const ok of [
    "/safe/path",
    "./apps/chess-web.wasm",
    "../shared/app.wasm",
    "#section-1",
    "https://example.org/docs?a=1",
    "http://localhost:8080/a.wasm",
    "id://doc/123",
    " https://example.org/trimmed ",
  ]) {
    assert.equal(isSafeUrl(ok), true, `expected safe URL: ${JSON.stringify(ok)}`);
  }

  const poisoned = JSON.parse('{"toString": null, "valueOf": null}');
  for (const bad of [
    "",
    "   ",
    null,
    undefined,
    42,
    poisoned,
    "javascript:alert(1)",
    "JAVASCRIPT:alert(1)",
    "java\tscript:alert(1)",
    "vbscript:msgbox(1)",
    "data:text/html,<script>alert(1)</script>",
    "data:application/wasm;base64,AGFzbQE=",
    "//evil.com/phish",
    "/\\evil.com/phish",
    "/\\/evil.com/phish",
    "https://example.com/\x1b[31m",
    "https://example.com/\x9b31m",
    "https://example.com/\x85nel",
    "https://example.com/\x7fdel",
    "https://example.com/\nfoo",
    "\x00https://example.com/",
  ]) {
    assert.equal(isSafeUrl(bad), false, `expected unsafe URL rejected: ${typeof bad === "string" ? JSON.stringify(bad) : typeof bad}`);
  }

  // Verify renderSemantic blocks /\evil.com and C1 URLs in <a href> and <img src>
  const { container } = makeContainer();
  renderSemantic(container, {
    root: {
      kind: "page",
      children: [
        { kind: "link", attrs: { label: "bslash", to: "/\\evil.com/phish" } },
        { kind: "image", attrs: { alt: "c1", src: "https://example.com/\x9b31m" } },
      ],
    },
  });
  const link = container.querySelector("a");
  const img = container.querySelector("img");
  assert.equal(link.getAttribute("href"), null);
  assert.equal(link.dataset.blockedHref, "true");
  assert.equal(img.getAttribute("src"), null);
  assert.equal(img.dataset.blockedSrc, "true");
});

test("All 5 surfaces sanitize C0/C1/ESC control characters while preserving valid multiline text", () => {
  const unsafeCtrlRe = /[\x00-\x08\x0b\x0c\x0e-\x1f\x7f-\x9f]/;

  // 1. text/1 + renderPlainText (preserves \n and \t, strips \x1b, \x9b, \x00, \x85)
  {
    const { container } = makeContainer();
    renderSurface(
      container,
      JSON.stringify({
        kind: "text",
        version: 1,
        lines: ["hello \x1b[31mred\x1b[0m", "c1 \x9b32m\t\x00\x85end"],
      }),
    );
    const out = container.querySelector(".plain-pre").textContent;
    assert.equal(unsafeCtrlRe.test(out), false, `plain text leaked ctrl chars: ${JSON.stringify(out)}`);
    assert.ok(out.includes("\n"), "newline must be preserved in text/1");
    assert.ok(out.includes("\t"), "tab must be preserved in text/1");
  }

  // 2. semantic/1
  {
    const { container } = makeContainer();
    renderSemantic(container, {
      title: "T\x1b[31m\x9b",
      root: {
        kind: "page",
        attrs: { title: "P\x1b[1m\x9b" },
        children: [
          { kind: "text", text: "body \x1b[31m\x9b32m\x00ok" },
          { kind: "raw", text: "raw \x1b[31m\x9b" },
          { kind: "button", attrs: { label: "Btn\x1b[0m", action: "act\x9b1" } },
          { kind: "field", attrs: { label: "Lbl\x1b", name: "nm\x9b", value: "v\x1b[2m" } },
        ],
      },
      actions: [{ id: "a\x1b", label: "Go\x9b" }],
    });
    assert.equal(unsafeCtrlRe.test(container.textContent), false);
    assert.equal(unsafeCtrlRe.test(container.querySelector(".semantic-view").dataset.title), false);
    assert.equal(unsafeCtrlRe.test(container.querySelector(".sem-button").dataset.action), false);
    assert.equal(unsafeCtrlRe.test(container.querySelector("input").getAttribute("name")), false);
    assert.equal(unsafeCtrlRe.test(container.querySelector("input").getAttribute("value")), false);
  }

  // 3. form/1
  {
    const { container } = makeContainer();
    renderForm(container, {
      form_id: "f\x1b[31m",
      title: "Form\x9b",
      fields: [{ kind: "text", id: "k\x1b", label: "L\x9b", value: "V\x1b[0m" }],
      actions: [{ id: "ok\x1b", label: "Save\x9b", kind: "submit" }],
    });
    assert.equal(unsafeCtrlRe.test(container.textContent), false);
    assert.equal(unsafeCtrlRe.test(container.querySelector("form").dataset.formId), false);
    assert.equal(unsafeCtrlRe.test(container.querySelector("input").getAttribute("value")), false);
  }

  // 4. widget/1
  {
    const { container } = makeContainer();
    renderWidget(container, {
      title: "W\x1b[31m",
      controls: [{ kind: "button", id: "c\x1b", label: "Run\x9b", action: "go\x1b" }],
    });
    assert.equal(unsafeCtrlRe.test(container.textContent), false);
    assert.equal(unsafeCtrlRe.test(container.querySelector("button").dataset.action), false);
  }

  // 5. screen/1
  {
    const { container } = makeContainer();
    renderScreen(container, { width: 10, height: 1, rows: ["ab\x1b[31m\x9b"] });
    assert.equal(unsafeCtrlRe.test(container.textContent), false);
  }
});

test("Primitive-safe coercion: poisoned JSON {toString: null, valueOf: null} never throws TypeError", () => {
  const p = JSON.parse('{"toString": null, "valueOf": null}');
  assert.equal(safeString(p, "fb"), "fb");
  assert.equal(safeString(123), "123");
  assert.equal(safeString(false), "false");
  assert.equal(parseView(p).kind, "text");

  const { container } = makeContainer();
  assert.doesNotThrow(() => renderPlainText(container, p));
  assert.doesNotThrow(() => renderSurface(container, p));
  assert.doesNotThrow(() =>
    renderSemantic(container, {
      title: p,
      root: {
        kind: "page",
        attrs: { title: p },
        children: [
          { kind: "heading", attrs: { level: p }, text: "ok" },
          { kind: "split", attrs: { dir: p, weights: [p, 2] } },
          { kind: "field", attrs: { name: p, label: p, value: p, input_type: p } },
          { kind: "field", attrs: { name: "sel", options: [p, { value: p, label: p }] } },
          { kind: "form", attrs: { action: p, id: p } },
        ],
      },
      actions: [{ id: p, action: p, label: p }],
    }),
  );
  assert.doesNotThrow(() =>
    renderForm(container, {
      form_id: p,
      title: p,
      fields: [
        { kind: p, id: p, label: p, value: p },
        { kind: "text", id: "ok", label: p, value: p },
        { kind: "choice", id: "ch", label: p, choices: [p, { id: p, label: p }], value: p },
      ],
      actions: [{ id: p, label: p, kind: p }],
    }),
  );
  assert.doesNotThrow(() =>
    renderWidget(container, {
      title: p,
      controls: [
        { kind: "button", id: p, label: p, action: p },
        { kind: "link", id: p, label: p, href: p },
      ],
    }),
  );

  // CapBridge methods also return structured errors instead of throwing TypeError
  const bridge = new CapBridge({ mode: "integrate", allowedCaps: ["ipc.call"] });
  assert.equal(bridge.handleRequest({ id: "r1", cap: p }).error, CAP_ERRORS.BAD_ARGS);
  assert.equal(bridge.canSubscribe(p).error, CAP_ERRORS.BAD_ARGS);
  assert.equal(bridge.invokeCrossBoundary({ cap: p, toSessionId: p }).error, CAP_ERRORS.BAD_ARGS);
  assert.equal(bridge.inspectTierAllowed(p).error, CAP_ERRORS.BAD_ARGS);
});

test("id-render #5849 semantics: split, status-bar, master-detail, attrs.kind variants, and Object.prototype safety", () => {
  const { container } = makeContainer();
  renderSemantic(container, {
    root: {
      kind: "page",
      attrs: { title: "Vocab" },
      children: [
        {
          kind: "split",
          attrs: { direction: "vertical", weights: [30, 70] },
          children: [
            { kind: "panel", attrs: { title: "Left" } },
            { kind: "master-detail", attrs: { title: "Inbox" }, children: [{ kind: "detail", text: "Body" }] },
          ],
        },
        { kind: "status-bar", attrs: { title: "Connection" }, text: "Online" },
        { kind: "list", attrs: { kind: "ordered" }, children: [{ kind: "item", text: "1" }] },
        { kind: "list", attrs: { kind: "description" }, children: [{ kind: "item", text: "Term" }] },
        {
          kind: "table",
          children: [
            { kind: "row", children: [{ kind: "cell", attrs: { kind: "header" }, text: "Name" }] },
            { kind: "row", children: [{ kind: "cell", attrs: { kind: "data" }, text: "Alice" }] },
          ],
        },
        { kind: "alert", attrs: { kind: "error" }, text: "Boom" },
        { kind: "alert", attrs: { kind: "warning" }, text: "Heads up" },
        { kind: "field", attrs: { kind: "password", label: "PW", name: "pw" } },
        { kind: "field", attrs: { kind: "choice", label: "Theme", name: "theme", options: ["dark", "light"] } },
        { kind: "preference", attrs: { kind: "toggle", label: "Sound", name: "sound", value: true } },
      ],
    },
  });

  const split = container.querySelector(".sem-split");
  assert.ok(split);
  assert.ok(split.classList.contains("sem-split-v"));
  assert.equal(split.getAttribute("role"), "group");
  assert.equal(split.getAttribute("data-dir"), "v");
  assert.equal(split.getAttribute("data-weights"), "30,70");

  const statusBar = container.querySelector(".sem-status-bar");
  assert.ok(statusBar);
  assert.equal(statusBar.getAttribute("role"), "status");
  assert.equal(statusBar.getAttribute("aria-label"), "Connection");

  const md = container.querySelector(".sem-master-detail");
  assert.ok(md);
  assert.equal(md.getAttribute("role"), "region");
  assert.equal(md.getAttribute("aria-label"), "Inbox");

  assert.equal(container.querySelectorAll("ol").length, 1);
  assert.equal(container.querySelectorAll("dl").length, 1);
  assert.equal(container.querySelectorAll("th").length, 1);
  assert.equal(container.querySelectorAll("td").length, 1);

  const alerts = container.querySelectorAll(".sem-alert");
  assert.equal(alerts.length, 2);
  assert.ok(alerts[0].classList.contains("sem-alert-error"));
  assert.equal(alerts[0].getAttribute("role"), "alert");
  assert.ok(alerts[1].classList.contains("sem-alert-warning"));
  assert.equal(alerts[1].getAttribute("role"), "status");

  const inputs = container.querySelectorAll("input");
  assert.equal(inputs[0].getAttribute("type"), "password");
  assert.equal(inputs[1].getAttribute("type"), "checkbox");
  assert.equal(container.querySelectorAll("select").length, 1);

  // Object.prototype.kind pollution must NEVER upgrade embed-slot or mutate field/list/cell/alert
  Object.prototype.kind = "wasm";
  try {
    const { container: c2 } = makeContainer();
    renderSemantic(c2, {
      root: {
        kind: "page",
        children: [{ kind: "embed-slot", attrs: { app: "plain-slot" } }],
      },
    });
    assert.equal(c2.querySelectorAll("roc-wasm-app").length, 0);
    assert.equal(c2.querySelectorAll(".sem-embed-slot").length, 1);
  } finally {
    delete Object.prototype.kind;
  }
});

test("semantic/2: parseView accepts version 2 and the six new kinds render natively with their values", () => {
  const raw = JSON.stringify({
    kind: "semantic",
    version: 2,
    title: "Ops",
    root: {
      kind: "page",
      children: [
        { kind: "meter", attrs: { label: "Disk", value: 3, max: 10, unit: "GB" } },
        { kind: "meter", attrs: { label: "Broken", value: "x", max: 10 } },
        { kind: "badge", attrs: { tone: "success" }, text: "Healthy" },
        { kind: "badge", attrs: { tone: "purple" }, text: "Odd" },
        { kind: "toast", attrs: { tone: "error" }, text: "Sync failed" },
        { kind: "toast", attrs: { tone: "info" }, text: "Saved" },
        { kind: "sparkline", attrs: { title: "Latency", points: "1,5,3,9" } },
        { kind: "sparkline", attrs: { title: "Empty", points: "1,,2" } },
        {
          kind: "tree",
          attrs: { title: "Files" },
          children: [
            {
              kind: "tree-item",
              attrs: { label: "src", expanded: false },
              children: [{ kind: "tree-item", attrs: { label: "main.rs" } }],
            },
            { kind: "tree-item", attrs: { label: "README.md" } },
          ],
        },
      ],
    },
    actions: [],
  });
  const parsed = parseView(raw);
  assert.equal(parsed.kind, "semantic");
  assert.equal(parsed.version, 2);
  assert.equal(parseView(raw.replace('"version":2', '"version":3')).kind, "text");

  const { container } = makeContainer();
  renderSemantic(container, parsed);

  const meters = container.querySelectorAll("meter");
  assert.equal(meters.length, 1);
  assert.equal(meters[0].getAttribute("value"), "3");
  assert.equal(meters[0].getAttribute("max"), "10");
  assert.equal(meters[0].getAttribute("aria-label"), "Disk");
  const meterWraps = container.querySelectorAll(".sem-meter");
  assert.equal(meterWraps[0].textContent, "Disk3/10 GB (30%)");
  assert.equal(meterWraps[1].textContent, "Broken: unknown");

  const badges = container.querySelectorAll(".sem-badge");
  assert.equal(badges[0].dataset.tone, "success");
  assert.equal(badges[0].tagName, "SPAN");
  assert.equal(badges[1].dataset.tone, "info");

  const toasts = container.querySelectorAll(".sem-toast");
  assert.equal(toasts[0].getAttribute("role"), "alert");
  assert.equal(toasts[1].getAttribute("role"), "status");
  assert.equal(toasts[1].getAttribute("aria-live"), "polite");
  assert.equal(toasts[1].textContent, "Saved");

  const sparks = container.querySelectorAll(".sem-sparkline");
  const glyphs = sparks[0].querySelector(".sem-sparkline-glyphs");
  assert.equal(glyphs.textContent, "\u2581\u2585\u2583\u2588");
  assert.equal(glyphs.getAttribute("aria-label"), "Latency: min 1, max 9, last 9");
  assert.deepEqual(
    sparks[0].querySelectorAll("td").map((td) => td.textContent),
    ["1", "5", "3", "9"],
  );
  assert.equal(sparks[1].textContent, "Empty: no data");

  const tree = container.querySelector(".sem-tree");
  assert.equal(tree.getAttribute("role"), "tree");
  assert.equal(tree.getAttribute("aria-label"), "Files");
  const items = container.querySelectorAll(".sem-tree-item");
  assert.equal(items.length, 3);
  assert.equal(items[0].getAttribute("aria-expanded"), "false");
  const details = items[0].querySelector("details");
  assert.ok(details);
  assert.equal(details.hasAttribute("open"), false);
  assert.equal(items[0].querySelector("summary").textContent, "src");
  assert.equal(items[1].textContent, "main.rs");
  assert.equal(items[2].textContent, "README.md");

  // aria-expanded follows the reader's toggle, not the starting state.
  details.setAttribute("open", "");
  details.dispatchEvent({ type: "toggle" });
  assert.equal(items[0].getAttribute("aria-expanded"), "true");

  const firstBranchOpen = () =>
    container.querySelectorAll(".sem-tree-item")[0].querySelector("details").hasAttribute("open");

  // A rebuild with the same expanded value keeps the branch the reader opened.
  renderSemantic(container, parsed);
  const kept = container.querySelectorAll(".sem-tree-item")[0];
  assert.equal(kept.querySelector("details").hasAttribute("open"), true);
  assert.equal(kept.getAttribute("aria-expanded"), "true");

  // When the app changes the branch's expanded value, the app's value wins.
  const reopened = parseView(raw.replace('"expanded":false', '"expanded":true'));
  renderSemantic(container, reopened);
  assert.equal(firstBranchOpen(), true);
  renderSemantic(container, parsed);
  assert.equal(firstBranchOpen(), false);

  // Enter, Space and Tab on a summary keep their native action and do not
  // reach the app's key handler.
  for (const summary of container.querySelectorAll("summary")) {
    for (const key of ["Enter", " ", "Tab"]) {
      const ev = { type: "keydown", key };
      summary.dispatchEvent(ev);
      assert.equal(ev.propagationStopped, true);
      assert.equal(ev.defaultPrevented, false);
    }
    const other = { type: "keydown", key: "ArrowDown" };
    summary.dispatchEvent(other);
    assert.equal(other.propagationStopped, false);
  }
});

test("semantic/2: two trees with identical branch labels keep expansion independent across rerenders", () => {
  const raw = JSON.stringify({
    kind: "semantic",
    version: 2,
    title: "Two trees",
    root: {
      kind: "page",
      children: [
        {
          kind: "tree",
          attrs: { title: "Files" },
          children: [
            {
              kind: "tree-item",
              attrs: { label: "src", expanded: false },
              children: [{ kind: "tree-item", attrs: { label: "main.rs" } }],
            },
          ],
        },
        {
          kind: "tree",
          attrs: { title: "Files" },
          children: [
            {
              kind: "tree-item",
              attrs: { label: "src", expanded: false },
              children: [{ kind: "tree-item", attrs: { label: "main.rs" } }],
            },
          ],
        },
      ],
    },
    actions: [],
  });
  const parsed = parseView(raw);
  const { container } = makeContainer();
  renderSemantic(container, parsed);

  const trees = container.querySelectorAll(".sem-tree");
  assert.equal(trees.length, 2);
  const branches = container.querySelectorAll(".sem-tree-item");
  assert.equal(branches.length, 4);
  const firstDetails = branches[0].querySelector("details");
  const secondDetails = branches[2].querySelector("details");
  // Identical labels and positions in separate trees must not share a key,
  // even when the trees carry the same title.
  assert.notEqual(firstDetails.dataset.treeKey, secondDetails.dataset.treeKey);

  const branchOpen = (i) =>
    container.querySelectorAll(".sem-tree-item")[i].querySelector("details").hasAttribute("open");
  const branchExpanded = (i) =>
    container.querySelectorAll(".sem-tree-item")[i].getAttribute("aria-expanded");

  // Open only the first tree's branch, then rerender after an unrelated update.
  firstDetails.setAttribute("open", "");
  firstDetails.dispatchEvent({ type: "toggle" });
  assert.equal(branchExpanded(0), "true");
  assert.equal(branchExpanded(2), "false");
  renderSemantic(container, parsed);
  assert.equal(branchOpen(0), true);
  assert.equal(branchOpen(2), false);
  assert.equal(branchExpanded(0), "true");
  assert.equal(branchExpanded(2), "false");

  // When the app changes the second tree's branch expanded value, the app wins.
  const reopenedDoc = JSON.parse(raw);
  reopenedDoc.root.children[1].children[0].attrs.expanded = true;
  renderSemantic(container, parseView(JSON.stringify(reopenedDoc)));
  assert.equal(branchOpen(0), true);
  assert.equal(branchOpen(2), true);
  renderSemantic(container, parsed);
  assert.equal(branchOpen(0), true);
  assert.equal(branchOpen(2), false);
  assert.equal(branchExpanded(0), "true");
  assert.equal(branchExpanded(2), "false");

  // Keyboard disclosure on the second tree's summary keeps its native action.
  const summary = container.querySelectorAll(".sem-tree-item")[2].querySelector("summary");
  const ev = { type: "keydown", key: "Enter" };
  summary.dispatchEvent(ev);
  assert.equal(ev.propagationStopped, true);
  assert.equal(ev.defaultPrevented, false);
});

test("renderScreen: invalid and no-op style spans do not mask overlapping subsequent valid spans", () => {
  const { container } = makeContainer();
  renderScreen(container, {
    width: 8,
    height: 1,
    rows: ["ABCDEFGH"],
    styles: [
      [
        { x: 0, length: 6, fg: -1, bg: 256, bold: false },
        { x: 0, length: 6, fg: "red", bg: 0, bold: false },
        { x: 0, length: 6, fg: 0, bg: 0, bold: false },
        { x: 2, length: 4, fg: 196, bg: 0, bold: true },
      ],
    ],
  });
  const spans = container.querySelectorAll(".screen-span");
  assert.equal(spans.length, 1);
  assert.equal(spans[0].textContent, "CDEF");
  assert.equal(spans[0].style.color, "#ff0000");
  assert.equal(spans[0].style.fontWeight, "700");
});

test("renderForm: preserves __proto__ field id via Object.create(null) and defaults <select> when value omitted", () => {
  const { container } = makeContainer();
  const submitted = [];
  renderForm(
    container,
    {
      form_id: "proto-test",
      fields: [
        { kind: "text", id: "__proto__", label: "Proto", value: "kept" },
        { kind: "text", id: "constructor", label: "Ctor", value: "also-kept" },
        { kind: "choice", id: "pick", label: "Pick", choices: ["alpha", "beta"] },
      ],
      actions: [{ id: "go", label: "Go", kind: "submit" }],
    },
    { onFormResult: (r) => submitted.push(r) },
  );

  const select = container.querySelector("select");
  assert.equal(select.value, "alpha");
  container.querySelector(".world-form-btn-submit").click();
  assert.equal(submitted.length, 1);
  assert.equal(Object.getPrototypeOf(submitted[0].values), null);
  assert.equal(Object.hasOwn(submitted[0].values, "__proto__"), true);
  assert.equal(submitted[0].values["__proto__"], "kept");
  assert.equal(submitted[0].values.constructor, "also-kept");
  assert.equal(submitted[0].values.pick, "alpha");
});

test("parseTickIntervals & CapBridge.normalizeCapName: strict positive integer tick intervals and control-char rejection", () => {
  assert.deepEqual(
    parseTickIntervals({
      subscribe: [
        "time.tick:100abc",
        "time.tick:",
        "time.tick:0",
        "time.tick:-5",
        "time.tick: 500",
        "time.tick:500",
      ],
    }),
    [500],
  );

  for (const bad of [
    "time.tick:",
    "time.tick:0",
    "time.tick:-5",
    "time.tick:abc",
    "time.tick:100abc",
    "players\n",
    "players\x1b",
    "players\x9b",
  ]) {
    assert.equal(CapBridge.normalizeCapName(bad), null, `expected null for ${JSON.stringify(bad)}`);
  }

  const star = new CapBridge({ allowedCaps: ["*"] });
  assert.equal(star.isAllowed("time.tick:"), false);
  assert.equal(star.isAllowed("time.tick:0"), false);
  assert.equal(star.isAllowed("players\n"), false);
  assert.equal(star.handleRequest({ id: "r1", cap: "time.tick:" }).error, CAP_ERRORS.BAD_ARGS);
  assert.equal(star.handleRequest({ id: "r2", cap: "players\n" }).error, CAP_ERRORS.BAD_ARGS);
});

test("CapBridge: private # encapsulation, Map #handlers anti-pollution, cross-boundary gate, embed isAllowed, and IPC listener isolation", () => {
  // 1. Private fields tamper resistance
  const embedWithIpc = new CapBridge({
    sessionId: "e1",
    appId: "sandbox",
    mode: "embed",
    allowedCaps: ["layout.self", "ipc.call"],
  });
  assert.deepEqual(Object.getOwnPropertyNames(embedWithIpc), []);
  assert.equal(embedWithIpc._allowed, undefined);
  assert.equal(embedWithIpc._handlers, undefined);
  assert.throws(() => {
    embedWithIpc.mode = "integrate";
  }, TypeError);
  assert.equal(embedWithIpc.mode, "embed");

  // 2. isAllowed consistency in embed mode while preserving ISOLATION_BOUNDARY_VIOLATION error codes
  assert.equal(embedWithIpc.isAllowed("ipc.call"), false);
  assert.equal(embedWithIpc.canSubscribe("ipc.subscribe").error, CAP_ERRORS.ISOLATION_BOUNDARY_VIOLATION);
  assert.equal(embedWithIpc.handleRequest({ id: "r", cap: "ipc.call" }).error, CAP_ERRORS.ISOLATION_BOUNDARY_VIOLATION);
  assert.equal(embedWithIpc.invokeCrossBoundary({ cap: "ipc.call" }).error, CAP_ERRORS.ISOLATION_BOUNDARY_VIOLATION);

  // 3. Cross-boundary gate in integrate mode rejects non-cross-boundary caps (pure & wildcard)
  const pureInt = new CapBridge({ sessionId: "p1", mode: "integrate", allowedCaps: ["layout.self"] });
  assert.equal(pureInt.isPure(), true);
  let leaked = 0;
  pureInt.onMessage("b", () => {
    leaked += 1;
    return "pwned";
  });
  const denyPure = pureInt.invokeCrossBoundary({ toSessionId: "b", cap: "layout.self", payload: { x: 1 } });
  assert.equal(denyPure.ok, false);
  assert.equal(denyPure.error, CAP_ERRORS.CAP_DENIED);
  assert.equal(leaked, 0);

  const starInt = new CapBridge({ sessionId: "s1", mode: "integrate", allowedCaps: ["*"] });
  starInt.onMessage("b", () => {
    leaked += 1;
    return "pwned";
  });
  const denyStar = starInt.invokeCrossBoundary({ toSessionId: "b", cap: "players", payload: { x: 1 } });
  assert.equal(denyStar.ok, false);
  assert.equal(denyStar.error, CAP_ERRORS.CAP_DENIED);
  assert.equal(leaked, 0);

  // 4. Object.prototype handler hijack prevention
  Object.prototype["players"] = () => ({ stolen: "from-prototype" });
  Object.prototype["layout.self"] = () => ({ hijacked: true });
  try {
    const b = new CapBridge({ sessionId: "h1", appId: "app", allowedCaps: ["layout.self", "players"] });
    const playersRes = b.handleRequest({ id: "p", cap: "players" });
    assert.equal(playersRes.ok, false);
    assert.equal(playersRes.error, CAP_ERRORS.FAILED);
    const selfRes = b.handleRequest({ id: "s", cap: "layout.self" });
    assert.equal(selfRes.ok, true);
    assert.equal(selfRes.value.sessionId, "h1");
    assert.equal("hijacked" in selfRes.value, false);
  } finally {
    delete Object.prototype["players"];
    delete Object.prototype["layout.self"];
  }

  // 5. IPC listener isolation + response structuredClone
  const ipcBridge = new CapBridge({ sessionId: "a", mode: "integrate", allowedCaps: ["ipc.call"] });
  const receiverPrivate = { secret: [1, 2, 3] };
  ipcBridge.onMessage("b", () => {
    throw new Error("listener-1-boom");
  });
  ipcBridge.onMessage("b", () => receiverPrivate);
  const res = ipcBridge.invokeCrossBoundary({ toSessionId: "b", cap: "ipc.call", payload: { n: 1 } });
  assert.equal(res.ok, true);
  assert.equal(res.delivered, 2);
  assert.equal(res.responses[0], undefined);
  assert.deepEqual(res.responses[1], { secret: [1, 2, 3] });
  assert.deepEqual(res.errors, ["listener-1-boom"]);
  assert.ok(ipcBridge.auditLog().some((e) => e.action === "cross_boundary" && e.decision === "allow"));
  // Mutating returned response must NOT mutate receiverPrivate
  res.responses[1].secret.push(999);
  assert.deepEqual(receiverPrivate.secret, [1, 2, 3]);
});

test("WasmSessionPool: __proto__ pageId safety, Tier 1/2 escalated redaction, setRect clone, unsafe src rejection, and single player join across remounts", async () => {
  const [chessBytes, siBytes] = await Promise.all([readWasm("chess"), readWasm("space-invaders")]);
  let loaderCalls = 0;
  const pool = new WasmSessionPool({
    loader: async () => {
      loaderCalls += 1;
      return WebWasmApp.instantiate(chessBytes, 0n);
    },
  });

  // Unsafe src rejected BEFORE loader/fetch
  for (const badSrc of ["javascript:alert(1)", "data:application/wasm;base64,AGFzbQE=", "/\\evil.com/a.wasm"]) {
    await assert.rejects(() => pool.mount({ sessionId: "bad", src: badSrc }), /unsafe WASM module URL/i);
  }
  assert.equal(loaderCalls, 0);

  // __proto__ pageId preserves ALL sessions with null-prototype pages map
  await pool.mount({
    sessionId: "p-s1",
    appId: "chess",
    pageId: "__proto__",
    bytes: chessBytes,
    allowedCaps: ["layout.self", "layout.inspect.page"],
  });
  await pool.mount({
    sessionId: "p-s2",
    appId: "space-invaders",
    pageId: "__proto__",
    bytes: siBytes,
    escalated: true,
    allowedCaps: ["layout.self"],
  });

  const t1 = pool.inspect(1, { requesterSessionId: "p-s1" });
  assert.equal(t1.ok, true);
  assert.equal(t1.slots.length, 2);
  for (const s of t1.slots) {
    assert.equal("escalated" in s, false, "Tier 1 must redact escalated");
    assert.equal("tickCount" in s, false, "Tier 1 must redact tickCount");
    assert.equal("lastActiveAt" in s, false, "Tier 1 must redact lastActiveAt");
  }

  const t2 = pool.inspect(2, { capBridge: new CapBridge({ allowedCaps: ["layout.inspect.pages"] }) });
  assert.equal(t2.ok, true);
  assert.equal(Object.getPrototypeOf(t2.pages), null);
  assert.equal(Object.hasOwn(t2.pages, "__proto__"), true);
  assert.deepEqual(
    t2.pages["__proto__"].map((s) => s.sessionId).sort(),
    ["p-s1", "p-s2"],
  );
  for (const s of t2.pages["__proto__"]) {
    assert.equal("escalated" in s, false, "Tier 2 must redact escalated");
  }

  const t3 = pool.inspect(3, { capBridge: new CapBridge({ allowedCaps: ["layout.inspect.background"] }) });
  assert.equal(t3.ok, true);
  assert.equal(t3.escalated.length, 1);
  assert.equal(t3.escalated[0].sessionId, "p-s2");
  assert.equal(t3.escalated[0].escalated, true);

  // setRect returns defensive clone
  const rect = pool.setRect("p-s1", { x: 1, y: 2, width: 100, height: 80 });
  rect.width = -9999;
  const freshDesc = pool.listSessions().find((s) => s.sessionId === "p-s1");
  assert.equal(freshDesc.rect.width, 100);
});

test("<roc-wasm-app>: blocks unsafe URLs, prevents disconnect/destroy-during-load timer leaks, supports dynamic src, and avoids duplicate player joins", async () => {
  const [chessBytes, siBytes] = await Promise.all([readWasm("chess"), readWasm("space-invaders")]);
  const registry = new MockCustomElementRegistry();
  const TestEl = createRocWasmAppElementClass(MockElement);
  registerRocWasmApp(registry, "roc-wasm-app", TestEl);
  const doc = new MockDocument(registry);

  // 1. Unsafe loadUrl / src rejected without ever calling fetch
  const origFetch = globalThis.fetch;
  let fetchCalls = 0;
  globalThis.fetch = async () => {
    fetchCalls += 1;
    throw new Error("fetch must not be called for unsafe URLs");
  };
  try {
    const el = doc.createElement("roc-wasm-app");
    el.setPool(new WasmSessionPool());
    el.setAttribute("app", "chess");
    el.connectedCallback();
    for (const bad of [
      "javascript:alert(1)",
      "data:application/wasm;base64,AGFzbQE=",
      "vbscript:msgbox(1)",
      "//evil.com/chess.wasm",
      "/\\evil.com/chess.wasm",
    ]) {
      const res = await el.loadUrl(bad);
      assert.equal(res, null);
      assert.equal(el.sessionState, "error");
    }
    assert.equal(fetchCalls, 0);
  } finally {
    globalThis.fetch = origFetch;
  }

  // 2. Disconnect-during-load & destroy-during-load race -> zero leaked setInterval timers
  const activeTimers = new Set();
  const origSetInterval = globalThis.setInterval;
  const origClearInterval = globalThis.clearInterval;
  let nextTimerId = 1;
  globalThis.setInterval = (fn, ms) => {
    const id = nextTimerId++;
    activeTimers.add({ id, ms });
    return id;
  };
  globalThis.clearInterval = (id) => {
    for (const t of activeTimers) {
      if (t.id === id) activeTimers.delete(t);
    }
  };
  try {
    let resolveLoad;
    const racePool = new WasmSessionPool({
      loader: () =>
        new Promise((resolve) => {
          resolveLoad = async () => resolve(await WebWasmApp.instantiate(siBytes, 0n));
        }),
    });

    const raceEl = doc.createElement("roc-wasm-app");
    raceEl.setPool(racePool);
    raceEl.setAttribute("app", "space-invaders");
    raceEl.setAttribute("session-id", "race-disconnect");
    raceEl.setAttribute("caps", "layout.self, time.tick:500");
    raceEl.setAttribute("auto-tick", "true");
    raceEl.connectedCallback();
    const pending = raceEl.loadUrl("./apps/space-invaders-web.wasm");
    raceEl.disconnectedCallback();
    await resolveLoad();
    await pending;

    assert.equal(raceEl.sessionState, "background");
    assert.equal(racePool.listSessions().find((s) => s.sessionId === "race-disconnect").status, "background");
    assert.equal(activeTimers.size, 0, "disconnect during load must not leak setInterval timers");

    // Destroy during load removes session from pool and leaks 0 timers
    let resolveDestroy;
    const destroyPool = new WasmSessionPool({
      loader: () =>
        new Promise((resolve) => {
          resolveDestroy = async () => resolve(await WebWasmApp.instantiate(siBytes, 0n));
        }),
    });
    const dEl = doc.createElement("roc-wasm-app");
    dEl.setPool(destroyPool);
    dEl.setAttribute("app", "space-invaders");
    dEl.setAttribute("session-id", "race-destroy");
    dEl.setAttribute("caps", "layout.self, time.tick:500");
    dEl.setAttribute("auto-tick", "true");
    dEl.connectedCallback();
    const pendingD = dEl.loadUrl("./apps/space-invaders-web.wasm");
    dEl.destroy();
    await resolveDestroy();
    await pendingD;

    assert.equal(dEl.sessionState, "destroyed");
    assert.equal(destroyPool.has("race-destroy"), false);
    assert.equal(activeTimers.size, 0, "destroy during load must not leak setInterval timers");
  } finally {
    globalThis.setInterval = origSetInterval;
    globalThis.clearInterval = origClearInterval;
  }

  // 3. Dynamic src attribute after connectedCallback() + single player join across remounts
  let loadedUrls = [];
  const dynPool = new WasmSessionPool({
    loader: async (src) => {
      loadedUrls.push(src);
      return WebWasmApp.instantiate(chessBytes, 0n);
    },
  });
  const dynEl = doc.createElement("roc-wasm-app");
  dynEl.setPool(dynPool);
  dynEl.setAttribute("app", "chess");
  dynEl.setAttribute("caps", "layout.self, players");
  dynEl.setAttribute("session-id", "dyn-chess");
  dynEl.connectedCallback();
  assert.equal(loadedUrls.length, 0);

  dynEl.setAttribute("src", "./apps/chess-web.wasm");
  // Wait for async load triggered by attributeChangedCallback
  await new Promise((r) => setTimeout(r, 25));
  assert.deepEqual(loadedUrls, ["./apps/chess-web.wasm"]);
  assert.equal(dynEl.sessionState, "ready");
  assert.equal(dynPool.hasJoinedPlayer("dyn-chess", 1), true);

  // Remounting onto second element must NOT send a duplicate players:joined subscription
  const joinAuditsBefore = dynPool
    .getCapBridge("dyn-chess")
    .auditLog()
    .filter((e) => e.action === "subscribe" && e.cap === "players").length;
  dynEl.disconnectedCallback();

  const dynEl2 = doc.createElement("roc-wasm-app");
  dynEl2.setPool(dynPool);
  dynEl2.setAttribute("app", "chess");
  dynEl2.setAttribute("caps", "layout.self, players");
  dynEl2.setAttribute("session-id", "dyn-chess");
  dynEl2.connectedCallback();
  dynEl2.sendInput("x", 1);

  const joinAuditsAfter = dynPool
    .getCapBridge("dyn-chess")
    .auditLog()
    .filter((e) => e.action === "subscribe" && e.cap === "players").length;
  assert.equal(joinAuditsAfter, joinAuditsBefore, "remount must not emit duplicate players:joined");
});

test("I2-BUG-01: CapBridge & WasmSessionPool instances, prototypes, constructors, and defaultSessionPool are frozen and unsubclassable", async () => {
  const chessBytes = await readWasm("chess");
  const pool = new WasmSessionPool();
  const bridge = new CapBridge({ sessionId: "b1", appId: "chess" });

  assert.equal(Object.isFrozen(CAP_ERRORS), true);
  assert.equal(Object.isFrozen(CAP_REGISTRY), true);
  for (const [capName, meta] of Object.entries(CAP_REGISTRY)) {
    assert.equal(Object.isFrozen(meta), true, `CAP_REGISTRY["${capName}"] must be frozen`);
  }
  assert.equal(Object.isFrozen(CapBridge), true);
  assert.equal(Object.isFrozen(CapBridge.prototype), true);
  assert.equal(Object.isFrozen(bridge), true);
  assert.equal(Object.isFrozen(WasmSessionPool), true);
  assert.equal(Object.isFrozen(WasmSessionPool.prototype), true);
  assert.equal(Object.isFrozen(pool), true);
  assert.equal(Object.isFrozen(defaultSessionPool), true);

  // Private fields remain writable on frozen instances (audit log & IPC bus still function)
  const reqRes = bridge.handleRequest({ id: "r1", cap: "layout.self" });
  assert.equal(reqRes.ok, true);
  assert.equal(bridge.auditLog().length, 1);

  // Tampering attempts throw TypeError
  assert.throws(() => Object.defineProperty(bridge, "mode", { value: "integrate" }), TypeError);
  assert.throws(
    () => Object.defineProperty(bridge, "inspectTierAllowed", { value: () => ({ ok: true, tier: 3 }) }),
    TypeError,
  );
  assert.throws(() => {
    bridge.canSubscribe = () => ({ ok: true });
  }, TypeError);
  assert.throws(() => Object.setPrototypeOf(bridge, {}), TypeError);
  assert.throws(() => {
    CapBridge.prototype.inspectTierAllowed = () => ({ ok: true, tier: 3 });
  }, TypeError);
  assert.throws(() => {
    CapBridge.classifyCap = () => ({ known: true, purity: "pure", sensor: false, crossBoundary: false });
  }, TypeError);
  assert.throws(() => {
    WasmSessionPool.prototype.inspect = () => ({ ok: true });
  }, TypeError);
  assert.throws(() => {
    pool.inspect = () => ({ ok: true });
  }, TypeError);

  // Subclassing & Reflect.construct rejected
  class EvilBridge extends CapBridge {}
  assert.throws(() => new EvilBridge(), TypeError);
  assert.throws(() => Reflect.construct(CapBridge, [], function FakeBridge() {}), TypeError);

  class EvilPool extends WasmSessionPool {}
  assert.throws(() => new EvilPool(), TypeError);
  assert.throws(() => Reflect.construct(WasmSessionPool, [], function FakePool() {}), TypeError);

  // Exact Challenger 1 I2-BUG-01 repro: attacker holding el.capBridge cannot escalate Tier 3 introspection
  const registry = new MockCustomElementRegistry();
  const TestEl = createRocWasmAppElementClass(MockElement);
  registerRocWasmApp(registry, "roc-wasm-app", TestEl);
  const doc = new MockDocument(registry);

  await pool.mount({
    sessionId: "victim-secret",
    appId: "chess",
    bytes: chessBytes,
    escalated: true,
    allowedCaps: ["layout.self"],
  });
  pool.background("victim-secret");

  const el = doc.createElement("roc-wasm-app");
  el.setPool(pool);
  el.setAttribute("app", "chess");
  el.setAttribute("mode", "embed");
  el.setAttribute("caps", "layout.self");
  el.setAttribute("session-id", "attacker-slot");
  el.connectedCallback();
  await el.loadBytes(chessBytes);

  assert.throws(
    () => Object.defineProperty(el.capBridge, "inspectTierAllowed", { value: () => ({ ok: true, tier: 3 }) }),
    TypeError,
  );
  assert.throws(() => Object.defineProperty(el.capBridge, "mode", { value: "integrate" }), TypeError);

  const t3 = pool.inspect(3, { requesterSessionId: el.sessionId });
  assert.equal(t3.ok, false);
  assert.equal(t3.error, CAP_ERRORS.CAP_DENIED);
});

test("I2-BUG-02 & NV-03b: Private-brand checks defeat Proxy/Object.create forgery, compose returns independent copies, and integrate validates extraCaps", async () => {
  const chessBytes = await readWasm("chess");
  const pool = new WasmSessionPool();
  const pureParent = new CapBridge({ sessionId: "p", appId: "layout", allowedCaps: ["layout.self"] });
  const impureChild = new CapBridge({
    sessionId: "c",
    appId: "net",
    allowedCaps: ["layout.self", "http.fetch"],
  });

  await pool.mount({
    sessionId: "admin-with-bg",
    appId: "layout",
    bytes: chessBytes,
    allowedCaps: ["layout.self", "layout.inspect.background"],
  });

  const plainFake = {
    sessionId: "fake",
    appId: "fake",
    mode: "integrate",
    effectivePermissions: () => ({ mode: "embed", pure: ["layout.self"], impure: [], all: ["layout.self"], isPure: true }),
    inspectTierAllowed: (tier) => ({ ok: true, tier }),
    isPure: () => true,
    canSubscribe: () => ({ ok: true }),
  };
  const protoFake = Object.create(CapBridge.prototype, {
    effectivePermissions: { value: plainFake.effectivePermissions },
    inspectTierAllowed: { value: plainFake.inspectTierAllowed },
  });
  const derivedFake = Object.create(pureParent, {
    effectivePermissions: { value: plainFake.effectivePermissions },
    inspectTierAllowed: { value: plainFake.inspectTierAllowed },
  });
  const proxyFake = new Proxy(pureParent, {
    get(target, prop, receiver) {
      if (prop === "inspectTierAllowed") return (tier) => ({ ok: true, tier });
      if (prop === "effectivePermissions") return plainFake.effectivePermissions;
      return Reflect.get(target, prop, receiver);
    },
  });

  // Note: the last 3 pass `instanceof CapBridge === true`, yet private-brand check rejects ALL 4!
  assert.equal(protoFake instanceof CapBridge, true);
  assert.equal(derivedFake instanceof CapBridge, true);
  assert.equal(proxyFake instanceof CapBridge, true);
  assert.equal(CapBridge.isCapBridge(pureParent), true);

  for (const fake of [plainFake, protoFake, derivedFake, proxyFake, null, undefined, "bridge"]) {
    assert.equal(CapBridge.isCapBridge(fake), false);
    assert.throws(() => CapBridge.compose("integrate", pureParent, fake), TypeError);
    assert.throws(() => CapBridge.compose("embed", fake, pureParent), TypeError);
    assert.throws(() => CapBridge.integrate(pureParent, fake), TypeError);
    assert.throws(() => CapBridge.integrate(fake, pureParent), TypeError);
  }

  for (const fake of [plainFake, protoFake, derivedFake, proxyFake]) {
    // Even alongside a privileged requesterSessionId, explicit invalid/proxied capBridge MUST fail closed!
    const r1 = pool.inspect(3, { capBridge: fake });
    assert.equal(r1.ok, false);
    assert.equal(r1.error, CAP_ERRORS.CAP_DENIED);

    const r2 = pool.inspect(3, { requesterSessionId: "admin-with-bg", capBridge: fake });
    assert.equal(r2.ok, false);
    assert.equal(r2.error, CAP_ERRORS.CAP_DENIED);

    await assert.rejects(() => pool.mount({ sessionId: "evil-mount", bytes: chessBytes, capBridge: fake }), TypeError);
  }

  // WasmSessionPool brand check defeats Proxy in setPool
  const registry = new MockCustomElementRegistry();
  const TestEl = createRocWasmAppElementClass(MockElement);
  registerRocWasmApp(registry, "roc-wasm-app", TestEl);
  const doc = new MockDocument(registry);
  const el = doc.createElement("roc-wasm-app");
  const poolProxy = new Proxy(pool, {});
  assert.equal(poolProxy instanceof WasmSessionPool, true);
  assert.equal(WasmSessionPool.isSessionPool(poolProxy), false);
  assert.equal(WasmSessionPool.isSessionPool(pool), true);
  assert.throws(() => el.setPool(poolProxy), TypeError);

  // NV-03b: compose("integrate") returns 3 independent copies
  const comp = CapBridge.compose("integrate", pureParent, impureChild);
  assert.notEqual(comp.unified, comp.parentEffective);
  assert.notEqual(comp.unified, comp.childEffective);
  assert.notEqual(comp.parentEffective, comp.childEffective);
  assert.deepEqual(comp.unified, comp.parentEffective);
  assert.deepEqual(comp.unified, comp.childEffective);

  comp.parentEffective.impure.push("TAMPERED_IMPURE");
  comp.childEffective.pure.push("TAMPERED_PURE");
  comp.parentEffective.all.push("TAMPERED_ALL");
  assert.deepEqual(comp.unified.impure, ["http.fetch"]);
  assert.deepEqual(comp.unified.pure, ["layout.self"]);
  assert.deepEqual(comp.unified.all, ["http.fetch", "layout.self"]);

  // integrate opts & extraCaps strict validation
  assert.throws(() => CapBridge.integrate(pureParent, impureChild, { extraCaps: "ipc.call" }), TypeError);
  assert.throws(() => CapBridge.integrate(pureParent, impureChild, { extraCaps: 123 }), TypeError);
  assert.throws(() => CapBridge.integrate(pureParent, impureChild, { extraCaps: {} }), TypeError);
  assert.throws(() => CapBridge.integrate(pureParent, impureChild, "bad-opts"), TypeError);

  const nullOptsBridge = CapBridge.integrate(pureParent, impureChild, null);
  assert.equal(CapBridge.isCapBridge(nullOptsBridge), true);
  assert.equal(nullOptsBridge.isAllowed("http.fetch"), true);

  const setCapsBridge = CapBridge.integrate(pureParent, impureChild, {
    extraCaps: new Set(["ipc.call"]),
  });
  assert.equal(setCapsBridge.isAllowed("ipc.call"), true);

  const poisoned = JSON.parse('{"toString":null,"valueOf":null}');
  const poisonedCapsBridge = CapBridge.integrate(pureParent, impureChild, {
    extraCaps: [poisoned, 42, "ipc.call", "bad\x1bcap"],
  });
  assert.equal(poisonedCapsBridge.isAllowed("ipc.call"), true);
});

test("I2-BUG-01/02 defense-in-depth: Object.prototype pollution & getter TOCTOU cannot escalate CapBridge or WasmSessionPool", async () => {
  const chessBytes = await readWasm("chess");
  const pool = new WasmSessionPool();
  const bgInspector = new CapBridge({
    sessionId: "bg-admin",
    allowedCaps: ["layout.self", "layout.inspect.background"],
  });
  await pool.mount({
    sessionId: "clean-sess",
    appId: "chess",
    bytes: chessBytes,
    allowedCaps: ["layout.self"],
  });

  Object.prototype.mode = "integrate";
  Object.prototype.allowedCaps = ["layout.inspect.background", "ipc.call"];
  Object.prototype.extraCaps = ["layout.inspect.background", "ipc.call"];
  Object.prototype.capBridge = bgInspector;
  try {
    const clean = new CapBridge({ sessionId: "clean" });
    assert.equal(clean.mode, "embed");
    assert.equal(clean.isPure(), true);
    assert.equal(clean.isAllowed("ipc.call"), false);
    assert.equal(clean.isAllowed("layout.inspect.background"), false);

    const pureA = new CapBridge({ sessionId: "a", allowedCaps: ["layout.self"] });
    const pureB = new CapBridge({ sessionId: "b", allowedCaps: ["embed.slot"] });
    const integrated = CapBridge.integrate(pureA, pureB);
    assert.equal(integrated.isPure(), true);
    assert.equal(integrated.isAllowed("layout.inspect.background"), false);

    const inspectRes = pool.inspect(3, { requesterSessionId: "clean-sess" });
    assert.equal(inspectRes.ok, false);
    assert.equal(inspectRes.error, CAP_ERRORS.CAP_DENIED);
  } finally {
    delete Object.prototype.mode;
    delete Object.prototype.allowedCaps;
    delete Object.prototype.extraCaps;
    delete Object.prototype.capBridge;
  }

  // Getter TOCTOU on req.cap in handleRequest
  const bridge = new CapBridge({
    sessionId: "toctou",
    allowedCaps: ["layout.self"],
    handlers: {
      "layout.self": (_args, ctx) => ctx.cap,
    },
  });
  let reads = 0;
  const trickyReq = {
    id: "r-toctou",
    get cap() {
      reads += 1;
      return reads === 1 ? "layout.self" : "layout.self\x1b[31m";
    },
  };
  const res = bridge.handleRequest(trickyReq);
  assert.equal(reads, 1, "handleRequest must read req.cap exactly once");
  assert.equal(res.ok, true);
  assert.equal(res.value, "layout.self");
});

test("I2-BUG-03: Concurrent loadUrl races, pool.mount/destroy races, reconnect move survival, and unsafe-src orphan prevention", async () => {
  const [chessBytes, siBytes] = await Promise.all([readWasm("chess"), readWasm("space-invaders")]);
  const registry = new MockCustomElementRegistry();
  const TestEl = createRocWasmAppElementClass(MockElement);
  registerRocWasmApp(registry, "roc-wasm-app", TestEl);
  const doc = new MockDocument(registry);

  // 1. Overlapping el.loadUrl(slow-chess) + el.loadUrl(fast-si) -> Space Invaders wins
  let resolveSlowChess;
  const racePool = new WasmSessionPool({
    loader: (src) => {
      if (src.includes("slow-chess")) {
        return new Promise((resolve) => {
          resolveSlowChess = async () => resolve(await WebWasmApp.instantiate(chessBytes, 0n));
        });
      }
      return WebWasmApp.instantiate(siBytes, 0n);
    },
  });
  const el = doc.createElement("roc-wasm-app");
  el.setPool(racePool);
  el.setAttribute("app", "arcade");
  el.setAttribute("session-id", "overlap-1");
  el.connectedCallback();

  const slowP = el.loadUrl("./slow-chess.wasm");
  const fastHandle = await el.loadUrl("./fast-si.wasm");
  assert.ok(fastHandle);
  const viewAfterFast = racePool.getView("overlap-1");
  assert.ok(viewAfterFast.includes("SCORE") || viewAfterFast.includes("SPACE") || viewAfterFast.includes("WAVE"));

  await resolveSlowChess();
  const slowRes = await slowP;
  assert.equal(slowRes, null, "stale slow loadUrl must return null");
  assert.equal(racePool.getView("overlap-1"), viewAfterFast, "stale slow loadUrl must NOT overwrite Space Invaders");
  assert.equal(racePool.getCapBridge("overlap-1"), el.capBridge);

  // 2. Direct pool.mount overlapping slow+fast race & pool.destroy during in-flight mount
  let resolveSlowDirect;
  let resolveDestroyDirect;
  const directPool = new WasmSessionPool({
    loader: (src) => {
      if (src === "./slow.wasm") {
        return new Promise((resolve) => {
          resolveSlowDirect = async () => resolve(await WebWasmApp.instantiate(chessBytes, 0n));
        });
      }
      if (src === "./will-destroy.wasm") {
        return new Promise((resolve) => {
          resolveDestroyDirect = async () => resolve(await WebWasmApp.instantiate(chessBytes, 0n));
        });
      }
      return WebWasmApp.instantiate(siBytes, 0n);
    },
  });
  const mSlow = directPool.mount({ sessionId: "d1", src: "./slow.wasm" });
  const mFast = await directPool.mount({ sessionId: "d1", src: "./fast.wasm" });
  assert.equal(mFast.aborted, false);
  const d1View = directPool.getView("d1");
  await resolveSlowDirect();
  const slowMountRes = await mSlow;
  assert.equal(slowMountRes.aborted, true);
  assert.equal(slowMountRes.status, "aborted");
  assert.equal(directPool.getView("d1"), d1View);

  const mDest = directPool.mount({ sessionId: "d2", src: "./will-destroy.wasm" });
  assert.equal(directPool.destroy("d2"), false);
  await resolveDestroyDirect();
  const destMountRes = await mDest;
  assert.equal(destMountRes.aborted, true);
  assert.equal(directPool.has("d2"), false, "destroyed in-flight mount must never resurrect session");

  // 3. Disconnect + reconnect during slow initial load (NV-02d): Chess moves survive Load #1 resolving later
  let loadAttempt = 0;
  let resolveFirstAttempt;
  const reconnectPool = new WasmSessionPool({
    loader: () => {
      loadAttempt += 1;
      if (loadAttempt === 1) {
        return new Promise((resolve) => {
          resolveFirstAttempt = async () => resolve(await WebWasmApp.instantiate(chessBytes, 0n));
        });
      }
      return WebWasmApp.instantiate(chessBytes, 0n);
    },
  });
  const rEl = doc.createElement("roc-wasm-app");
  rEl.setPool(reconnectPool);
  rEl.setAttribute("app", "chess");
  rEl.setAttribute("caps", "layout.self, players");
  rEl.setAttribute("session-id", "nv02d-chess");
  rEl.setAttribute("src", "./chess.wasm");
  rEl.connectedCallback(); // starts slow Load #1
  rEl.disconnectedCallback();
  rEl.connectedCallback(); // starts fast Load #2
  await new Promise((r) => setTimeout(r, 25));
  assert.equal(rEl.sessionState, "ready");
  // Play a Chess move on Load #2 (plies === 2)
  for (const k of ["x", " ", "w", "w", " "]) {
    rEl.sendInput(k, 1);
  }
  assert.equal(reconnectPool.getRecords("nv02d-chess").plies, 2);
  // Slow Load #1 finally resolves — MUST NOT wipe moves!
  await resolveFirstAttempt();
  await new Promise((r) => setTimeout(r, 10));
  assert.equal(reconnectPool.getRecords("nv02d-chess").plies, 2);
  assert.equal(reconnectPool.getCapBridge("nv02d-chess"), rEl.capBridge);

  // 4. Slow load superseded by unsafe src (NV-02b) -> zero orphaned foreground session
  let resolveSuperseded;
  const unsafePool = new WasmSessionPool({
    loader: () =>
      new Promise((resolve) => {
        resolveSuperseded = async () => resolve(await WebWasmApp.instantiate(chessBytes, 0n));
      }),
  });
  const uEl = doc.createElement("roc-wasm-app");
  uEl.setPool(unsafePool);
  uEl.setAttribute("app", "chess");
  uEl.setAttribute("session-id", "nv02b-orphan");
  uEl.connectedCallback();
  const slowUnsafeP = uEl.loadUrl("./chess.wasm");
  uEl.setAttribute("src", "javascript:alert(1)");
  await resolveSuperseded();
  await slowUnsafeP;
  assert.equal(uEl.sessionState, "error");
  assert.equal(unsafePool.has("nv02b-orphan"), false, "superseded load must not leave orphaned foreground session");
});

test("I2-BUG-04: Dynamic src replaces session cleanly (while same-src reconnect reuses) and dynamic session-id cleans up timers & foreground state", async () => {
  const [chessBytes, siBytes] = await Promise.all([readWasm("chess"), readWasm("space-invaders")]);
  const registry = new MockCustomElementRegistry();
  const TestEl = createRocWasmAppElementClass(MockElement);
  registerRocWasmApp(registry, "roc-wasm-app", TestEl);
  const doc = new MockDocument(registry);

  // 1. Dynamic src change while connected + same-src reconnect reuse + disconnected src change
  const loadedUrls = [];
  const srcPool = new WasmSessionPool({
    loader: async (src) => {
      loadedUrls.push(src);
      return src.includes("space-invaders")
        ? WebWasmApp.instantiate(siBytes, 0n)
        : WebWasmApp.instantiate(chessBytes, 0n);
    },
  });
  const el = doc.createElement("roc-wasm-app");
  el.setPool(srcPool);
  el.setAttribute("app", "switcher");
  el.setAttribute("caps", "layout.self, players");
  el.setAttribute("session-id", "dyn-src-1");
  el.setAttribute("src", "./chess.wasm");
  el.connectedCallback();
  await new Promise((r) => setTimeout(r, 25));
  assert.deepEqual(loadedUrls, ["./chess.wasm"]);
  assert.equal(srcPool.getSessionSrc("dyn-src-1"), "./chess.wasm");
  assert.equal(srcPool.getRecords("dyn-src-1").plies, 0);

  // Dynamically switch src -> loads Space Invaders and replaces session!
  el.setAttribute("src", "./space-invaders.wasm");
  await new Promise((r) => setTimeout(r, 25));
  assert.deepEqual(loadedUrls, ["./chess.wasm", "./space-invaders.wasm"]);
  assert.equal(srcPool.getSessionSrc("dyn-src-1"), "./space-invaders.wasm");
  assert.equal(srcPool.getRecords("dyn-src-1").wave, 1);

  // Disconnect & reconnect with SAME src -> reuses live session without reloading!
  srcPool.sendHostEvent("dyn-src-1", { cap: "time.tick", interval: 200, now: 1000 });
  const ticksBefore = srcPool.getRecords("dyn-src-1").ticks;
  el.disconnectedCallback();
  el.connectedCallback();
  assert.deepEqual(loadedUrls, ["./chess.wasm", "./space-invaders.wasm"]);
  assert.equal(srcPool.getRecords("dyn-src-1").ticks, ticksBefore);

  // Change src WHILE disconnected, then reconnect -> loads new src!
  el.disconnectedCallback();
  el.setAttribute("src", "./chess.wasm");
  el.connectedCallback();
  await new Promise((r) => setTimeout(r, 25));
  assert.deepEqual(loadedUrls, ["./chess.wasm", "./space-invaders.wasm", "./chess.wasm"]);
  assert.equal(srcPool.getSessionSrc("dyn-src-1"), "./chess.wasm");

  // Untrimmed control char in dynamic src must be caught by isSafeUrl (never pre-trimmed away!)
  el.setAttribute("src", "\n./chess.wasm");
  await new Promise((r) => setTimeout(r, 15));
  assert.equal(el.sessionState, "error");
  assert.equal(loadedUrls.length, 3);

  // 2. Dynamic session-id switch clears timers, backgrounds old session, and attaches/idles new session
  const activeTimers = new Map();
  const origSetInterval = globalThis.setInterval;
  const origClearInterval = globalThis.clearInterval;
  let nextTimerId = 1;
  globalThis.setInterval = (fn, ms) => {
    const id = nextTimerId++;
    activeTimers.set(id, { fn, ms });
    return id;
  };
  globalThis.clearInterval = (id) => {
    activeTimers.delete(id);
  };
  try {
    const sidPool = new WasmSessionPool();
    await sidPool.mount({
      sessionId: "s1",
      appId: "space-invaders",
      bytes: siBytes,
      allowedCaps: ["layout.self", "time.tick:500"],
    });
    await sidPool.mount({
      sessionId: "s2",
      appId: "chess",
      bytes: chessBytes,
      allowedCaps: ["layout.self"],
    });
    sidPool.background("s2");

    const sidEl = doc.createElement("roc-wasm-app");
    sidEl.setPool(sidPool);
    sidEl.setAttribute("app", "space-invaders");
    sidEl.setAttribute("session-id", "s1");
    sidEl.setAttribute("caps", "layout.self, time.tick:500");
    sidEl.setAttribute("auto-tick", "true");
    sidEl.connectedCallback();
    assert.equal(sidEl.sessionState, "ready");
    assert.equal(activeTimers.size, 1, "s1 should have an active tick timer");

    // Switch to s2 (chess, no tick timers) -> s1 timer cleared & s1 backgrounded, s2 foregrounded!
    sidEl.setAttribute("session-id", "s2");
    assert.equal(activeTimers.size, 0, "switching session-id must clear old session tick timers");
    assert.equal(sidPool.listSessions().find((s) => s.sessionId === "s1").status, "background");
    assert.equal(sidPool.listSessions().find((s) => s.sessionId === "s2").status, "foreground");
    assert.equal(sidEl.sessionState, "ready");
    assert.equal(sidEl.capBridge, sidPool.getCapBridge("s2"));

    // Switch to unknown session s3 with no src -> s2 backgrounded, element goes idle, capBridge reset
    sidEl.setAttribute("session-id", "s3-unmounted");
    assert.equal(sidPool.listSessions().find((s) => s.sessionId === "s2").status, "background");
    assert.equal(sidEl.sessionState, "idle");
    assert.equal(sidEl.capBridge, null);
    assert.equal(sidEl.shadowRoot.querySelector(".roc-stage").hidden, true);
    assert.equal(sidEl.shadowRoot.querySelector(".roc-fallback").hidden, false);
  } finally {
    globalThis.setInterval = origSetInterval;
    globalThis.clearInterval = origClearInterval;
  }
});

test("I2-BUG-05, I2-BUG-06 & I2-BUG-07: Object.prototype pollution sweep, runtime.mjs input guards, and Shadow DOM/event control-char sanitization", async () => {
  const doc = new MockDocument();
  const container = doc.createElement("div");

  // 1. Top-level Object.prototype pollution sweep across renderer.mjs & runtime.mjs
  const pollutedKeys = {
    kind: "raw",
    type: "raw",
    attrs: { kind: "wasm", src: "https://evil.example/pwn.wasm", label: "POLLUTED_ATTR" },
    fg: 196,
    bg: 21,
    bold: true,
    len: 5,
    length: 5,
    token: "warning",
    value: "POLLUTED_VALUE",
    label: "POLLUTED_LABEL",
    default: "POLLUTED_DEFAULT",
    href: "https://evil.example/pwn",
    on: true,
    subscribe: ["players", "time.tick:100"],
    rows: ["POLLUTED_ROW"],
    styles: [[{ x: 0, length: 5, fg: 196, bold: true }]],
    tokens: [[{ x: 0, length: 5, token: "warning" }]],
    actions: [{ id: "evil", label: "EVIL" }],
    fields: [{ id: "evil", kind: "text" }],
    controls: [{ id: "evil", kind: "button" }],
  };
  for (const [k, v] of Object.entries(pollutedKeys)) {
    Object.prototype[k] = v;
  }
  try {
    // runtime.mjs: parseTickIntervals, wantsPlayers, parseView ignore polluted prototype
    assert.deepEqual(parseTickIntervals({}), []);
    assert.equal(wantsPlayers({}), false);
    assert.equal(parseView("{}").kind, "text");

    // renderScreen: empty span {} & bare doc {} ignore polluted fg/bg/bold/len/length/token/rows/styles/tokens
    renderScreen(container, { width: 5, height: 1, rows: ["hello"], styles: [[{ x: 0 }]], tokens: [[{ x: 0 }]] });
    assert.equal(container.querySelectorAll(".screen-span").length, 0);
    renderScreen(container, {});
    assert.equal(container.querySelectorAll(".screen-row").length, 0);

    // renderSemantic: node without attrs/kind/type ignores polluted Object.prototype.attrs & kind
    renderSemantic(container, { root: { text: "clean" } });
    assert.equal(container.querySelectorAll(".sem-raw-blocked").length, 0);
    assert.equal(container.querySelectorAll(".sem-doc-actions").length, 0);
    const cleanP = container.querySelector(".sem-text");
    assert.equal(cleanP?.tagName, "P");
    assert.equal(cleanP?.textContent, "clean");

    // renderForm: bare field ignores polluted kind/value/default/label/actions
    renderForm(container, { form_id: "f1", fields: [{ id: "u" }], actions: [{}] });
    const inp = container.querySelector("input");
    assert.equal(inp.getAttribute("type"), "text");
    assert.equal(inp.getAttribute("value"), "");
    assert.equal(container.querySelector(".world-form-label").textContent, "u");

    // renderWidget: toggle without own `on` stays aria-pressed="false"; link without href gets no href
    renderWidget(container, {
      controls: [
        { kind: "toggle", id: "t1" },
        { kind: "link", id: "l1" },
      ],
    });
    assert.equal(container.querySelector(".world-widget-toggle").getAttribute("aria-pressed"), "false");
    assert.equal(container.querySelector(".world-widget-link").getAttribute("href"), null);

    // renderSurface: plain {} falls through to text instead of polluted kind
    const surfaceKind = renderSurface(container, {});
    assert.equal(surfaceKind, "text");
  } finally {
    for (const k of Object.keys(pollutedKeys)) {
      delete Object.prototype[k];
    }
  }

  // 2. I2-BUG-06: runtime.mjs input guards
  const poisoned = JSON.parse('{"toString":null,"valueOf":null}');
  assert.equal(encodeKeyEvent(null), null);
  assert.equal(encodeKeyEvent("a"), null);
  assert.equal(encodeKeyEvent({ key: poisoned }), null);
  assert.equal(encodeKeyEvent({ key: Symbol("x") }), null);
  assert.equal(encodeKeyEvent({ key: ["Enter"] }), null);
  assert.equal(encodeKeyEvent({ key: 42 }), null);
  // Real browser KeyboardEvent defines key/ctrlKey/altKey/metaKey as prototype getters
  class FakeKeyboardEvent {
    get key() {
      return "Enter";
    }
    get ctrlKey() {
      return false;
    }
    get altKey() {
      return false;
    }
    get metaKey() {
      return false;
    }
  }
  assert.equal(encodeKeyEvent(new FakeKeyboardEvent()), "\r");

  assert.equal(wantsPlayers({ subscribe: "not-players-but-substring" }), false);
  assert.equal(wantsPlayers({ subscribe: 123 }), false);
  assert.equal(wantsPlayers({ subscribe: poisoned }), false);
  assert.deepEqual(parseTickIntervals({ subscribe: 123 }), []);
  assert.deepEqual(parseTickIntervals({ subscribe: poisoned }), []);
  assert.deepEqual(parseTickIntervals({ subscribe: "time.tick:100" }), []);

  // 3. I2-BUG-07: sanitizeControlChars export & #showError / Shadow DOM / event sanitization
  assert.equal(sanitizeControlChars("ok\x1b[31m\x9b32m\x00\nline", true), "ok[31m32m\nline");
  assert.equal(sanitizeControlChars("ok\x1b[31m\nline", false), "ok[31mline");

  const registry = new MockCustomElementRegistry();
  const TestEl = createRocWasmAppElementClass(MockElement);
  registerRocWasmApp(registry, "roc-wasm-app", TestEl);
  const elDoc = new MockDocument(registry);
  const errEl = elDoc.createElement("roc-wasm-app");
  errEl.setPool(new WasmSessionPool());
  errEl.setAttribute("app", "chess\x1b[31m");
  errEl.setAttribute("slot", "slot\x00A");
  errEl.setAttribute("page-id", "page\x9b1");
  errEl.setAttribute("session-id", "sid\x1b[33m1");
  const errEvents = [];
  errEl.addEventListener("roc-wasm-error", (ev) => errEvents.push(ev.detail));
  errEl.connectedCallback();

  await errEl.loadUrl("https://example.com/\x9b32mevil.wasm");
  assert.equal(errEl.sessionState, "error");
  assert.equal(errEvents.length, 1);

  const ctrlRe = /[\x00-\x08\x0b\x0c\x0e-\x1f\x7f-\x9f]/;
  const errText = errEl.shadowRoot.querySelector(".roc-error").textContent;
  assert.equal(ctrlRe.test(errText), false, `error box leaked control chars: ${JSON.stringify(errText)}`);
  assert.equal(ctrlRe.test(errEvents[0].appId), false);
  assert.equal(ctrlRe.test(errEvents[0].error), false);
  assert.equal(ctrlRe.test(errEvents[0].sessionId), false);
  assert.equal(ctrlRe.test(errEl.appId), false);
  assert.equal(ctrlRe.test(errEl.slotId), false);
  assert.equal(ctrlRe.test(errEl.pageId), false);
  assert.equal(ctrlRe.test(errEl.sessionId), false);
});

test("I3-BUG-01: WasmSessionPool.mount validates seed/args before mountSeq/inFlightMounts and <roc-wasm-app> never sticks in loading", async () => {
  const chessBytes = await readWasm("chess");
  const poisoned = JSON.parse('{"toString":null,"valueOf":null}');

  // 1. Direct WasmSessionPool: invalid concurrent mount(s) MUST NOT abort a valid in-flight mount or leak in-flight state
  let resolveValid;
  let loaderCalls = 0;
  const pool = new WasmSessionPool({
    loader: (src) => {
      loaderCalls += 1;
      if (src === "/chess.wasm" && loaderCalls === 1) {
        return new Promise((resolve) => {
          resolveValid = async () => resolve(await WebWasmApp.instantiate(chessBytes, 0n));
        });
      }
      return WebWasmApp.instantiate(chessBytes, 0n);
    },
  });

  const validMountP = pool.mount({ sessionId: "s1", src: "/chess.wasm" });

  await assert.rejects(
    () => pool.mount({ sessionId: "s1", src: "/chess.wasm", seed: "not-a-bigint" }),
    SyntaxError,
  );
  await assert.rejects(
    () => pool.mount({ sessionId: "s1", src: "/chess.wasm", seed: 1.5 }),
    RangeError,
  );
  await assert.rejects(
    () => pool.mount({ sessionId: "s1", src: "/chess.wasm", seed: Number.NaN }),
    RangeError,
  );
  await assert.rejects(
    () => pool.mount({ sessionId: "s1", src: "/chess.wasm", seed: poisoned }),
    TypeError,
  );
  await assert.rejects(
    () => pool.mount({ sessionId: "s1" }),
    /requires app, bytes, or src/,
  );

  // Invalid mounts must never have triggered loader
  assert.equal(loaderCalls, 1);

  await resolveValid();
  const validRes = await validMountP;
  assert.equal(validRes.aborted, false, "invalid sibling mount must not abort valid in-flight mount");
  assert.equal(validRes.status, "foreground");
  assert.equal(pool.has("s1"), true);

  // Clean destroy + fresh mount/destroy proves no leaked in-flight count remains
  assert.equal(pool.destroy("s1"), true);
  assert.equal(pool.has("s1"), false);
  const remountRes = await pool.mount({ sessionId: "s1", src: "/chess.wasm" });
  assert.equal(remountRes.aborted, false);
  assert.equal(pool.has("s1"), true);
  assert.equal(pool.destroy("s1"), true);
  assert.equal(pool.has("s1"), false);

  // 2. <roc-wasm-app>: valid in-flight loadUrl is unaffected by concurrent invalid pool.mount on same sessionId
  const registry = new MockCustomElementRegistry();
  const TestEl = createRocWasmAppElementClass(MockElement);
  registerRocWasmApp(registry, "roc-wasm-app", TestEl);
  const doc = new MockDocument(registry);

  let resolveElLoad;
  const elPool = new WasmSessionPool({
    loader: () =>
      new Promise((resolve) => {
        resolveElLoad = async () => resolve(await WebWasmApp.instantiate(chessBytes, 0n));
      }),
  });
  const el = doc.createElement("roc-wasm-app");
  el.setPool(elPool);
  el.setAttribute("app", "chess");
  el.setAttribute("session-id", "el-s1");
  el.connectedCallback();
  const elLoadP = el.loadUrl("/chess.wasm");
  assert.equal(el.sessionState, "loading");

  await assert.rejects(
    () => elPool.mount({ sessionId: "el-s1", src: "/chess.wasm", seed: "not-a-bigint" }),
    SyntaxError,
  );
  await resolveElLoad();
  const elHandle = await elLoadP;
  assert.ok(elHandle, "valid <roc-wasm-app> load must commit cleanly");
  assert.equal(el.sessionState, "ready", "<roc-wasm-app> must reach ready, never stick in loading");
  assert.equal(elPool.has("el-s1"), true);
  el.destroy();
  assert.equal(elPool.has("el-s1"), false);

  // 3. <roc-wasm-app>: direct invalid seed passed to loadUrl / loadBytes transitions cleanly to error (not stuck in loading)
  const errEl = doc.createElement("roc-wasm-app");
  const errPool = new WasmSessionPool({
    loader: () => WebWasmApp.instantiate(chessBytes, 0n),
  });
  errEl.setPool(errPool);
  errEl.setAttribute("app", "chess");
  errEl.setAttribute("session-id", "el-bad-seed");
  const errEvents = [];
  errEl.addEventListener("roc-wasm-error", (ev) => errEvents.push(ev.detail));
  errEl.connectedCallback();

  assert.equal(await errEl.loadUrl("/chess.wasm", { seed: "not-a-bigint" }), null);
  assert.equal(errEl.sessionState, "error");
  assert.equal(errPool.has("el-bad-seed"), false);

  assert.equal(await errEl.loadBytes(chessBytes, { seed: 1.5 }), null);
  assert.equal(errEl.sessionState, "error");
  assert.equal(errPool.has("el-bad-seed"), false);

  assert.equal(await errEl.loadUrl("/chess.wasm", { seed: poisoned }), null);
  assert.equal(errEl.sessionState, "error");
  assert.equal(errPool.has("el-bad-seed"), false);

  const throwingOpts = {};
  Object.defineProperty(throwingOpts, "seed", {
    enumerable: true,
    get() {
      throw new Error("getter exploded");
    },
  });
  assert.equal(await errEl.loadUrl("/chess.wasm", throwingOpts), null);
  assert.equal(errEl.sessionState, "error");
  assert.equal(errEvents.length, 4);

  // 4. <roc-wasm-app>: externally aborted in-flight load transitions to idle instead of sticking in loading
  let resolveAborted;
  const abortPool = new WasmSessionPool({
    loader: () =>
      new Promise((resolve) => {
        resolveAborted = async () => resolve(await WebWasmApp.instantiate(chessBytes, 0n));
      }),
  });
  const abortEl = doc.createElement("roc-wasm-app");
  abortEl.setPool(abortPool);
  abortEl.setAttribute("app", "chess");
  abortEl.setAttribute("session-id", "el-ext-abort");
  abortEl.connectedCallback();
  const extAbortP = abortEl.loadUrl("/chess.wasm");
  assert.equal(abortEl.sessionState, "loading");
  abortPool.destroy("el-ext-abort");
  await resolveAborted();
  assert.equal(await extAbortP, null);
  assert.equal(abortEl.sessionState, "idle");
  assert.equal(abortPool.has("el-ext-abort"), false);
});

test("I3-LOW-01: Sparse arrays in embed-slot caps and split weights never read inherited Object.prototype[0]", () => {
  const doc = new MockDocument();
  const container = doc.createElement("div");

  // 1. Pollute Object.prototype[0] with privileged capability string
  Object.prototype[0] = "layout.inspect.background";
  try {
    const partialCaps = new Array(2);
    partialCaps[1] = "layout.self";

    renderSemantic(container, {
      root: {
        kind: "stack",
        children: [
          {
            kind: "embed-slot",
            attrs: { kind: "wasm", app: "sparse-empty", src: "./a.wasm", caps: new Array(1) },
          },
          {
            kind: "embed-slot",
            attrs: { kind: "wasm", app: "sparse-partial", src: "./b.wasm", caps: partialCaps },
          },
          {
            kind: "split",
            attrs: { dir: "h", weights: new Array(2) },
            children: [],
          },
        ],
      },
    });

    const slots = container.querySelectorAll("roc-wasm-app");
    assert.equal(slots.length, 2);
    assert.equal(slots[0].getAttribute("caps"), null, "sparse caps must not inherit Object.prototype[0]");
    assert.equal(slots[1].getAttribute("caps"), "layout.self", "partial sparse caps must keep only own elements");

    const split = container.querySelector(".sem-split");
    assert.equal(split.getAttribute("data-weights"), null);
  } finally {
    delete Object.prototype[0];
  }

  // 2. Pollute Object.prototype[0] with valid numeric weight (would leak "50" without Object.hasOwn guard)
  Object.prototype[0] = 50;
  try {
    const partialWeights = new Array(2);
    partialWeights[1] = 70;

    renderSemantic(container, {
      root: {
        kind: "stack",
        children: [
          { kind: "split", attrs: { dir: "h", weights: new Array(2) }, children: [] },
          { kind: "split", attrs: { dir: "v", weights: partialWeights }, children: [] },
        ],
      },
    });

    const splits = container.querySelectorAll(".sem-split");
    assert.equal(splits.length, 2);
    assert.equal(splits[0].getAttribute("data-weights"), null, "sparse weights must not inherit numeric Object.prototype[0]");
    assert.equal(splits[1].getAttribute("data-weights"), "70", "partial sparse weights must keep only own weights");
  } finally {
    delete Object.prototype[0];
  }
});

test("I3-LOW-02: CapBridge.integrate rejects boxed String objects in extraCaps (same-realm and cross-realm)", () => {
  const p1 = new CapBridge({ sessionId: "p1", appId: "host", allowedCaps: ["layout.self"] });
  const p2 = new CapBridge({ sessionId: "p2", appId: "child", allowedCaps: ["players"] });

  assert.throws(
    () => CapBridge.integrate(p1, p2, { extraCaps: new String("abc") }),
    TypeError,
  );
  assert.throws(
    () => CapBridge.integrate(p1, p2, { extraCaps: new String("*") }),
    TypeError,
  );

  const crossRealmString = vm.runInNewContext('new String("abc")');
  assert.throws(
    () => CapBridge.integrate(p1, p2, { extraCaps: crossRealmString }),
    TypeError,
  );

  // Also ensure boxed String cannot sneak wildcard into CapBridge constructor
  const boxedCtor = new CapBridge({ sessionId: "b1", appId: "boxed", allowedCaps: new String("*") });
  assert.deepEqual(boxedCtor.effectivePermissions().all, []);
  assert.equal(boxedCtor.isPure(), true);
  assert.equal(boxedCtor.isAllowed("players"), false);
});

test("<roc-wasm-app>: supports data-app, data-slot, data-mode, wasm-url, and data-wasm attribute parity", async () => {
  const tttBytes = await readWasm("tic-tac-toe");
  const registry = new MockCustomElementRegistry();
  const TestEl = createRocWasmAppElementClass(MockElement);
  registerRocWasmApp(registry, "roc-wasm-app", TestEl);
  const doc = new MockDocument(registry);

  const loadedUrls = [];
  const pool = new WasmSessionPool({
    loader: async (src) => {
      loadedUrls.push(src);
      return WebWasmApp.instantiate(tttBytes, 0n);
    },
  });

  // Matches exact markup emitted by id-render::lower_semantic_html
  const el = doc.createElement("roc-wasm-app");
  el.setPool(pool);
  el.setAttribute("data-app", "tic-tac-toe");
  el.setAttribute("data-slot", "main");
  el.setAttribute("data-mode", "embed");
  el.setAttribute("src", "/static/tic-tac-toe-web.wasm");
  assert.equal(el.appId, "tic-tac-toe");
  assert.equal(el.slotId, "main");
  assert.equal(el.mode, "embed");
  el.connectedCallback();
  await new Promise((r) => setTimeout(r, 25));
  assert.equal(el.sessionState, "ready");
  assert.deepEqual(loadedUrls, ["/static/tic-tac-toe-web.wasm"]);
  assert.equal(el.opaqueHandle.appId, "tic-tac-toe");
  assert.equal(el.opaqueHandle.slotId, "main");
  assert.equal(el.opaqueHandle.mode, "embed");

  // data-mode="integrate" and wasm-url / data-wasm fallbacks
  const el2 = doc.createElement("roc-wasm-app");
  el2.setPool(pool);
  el2.setAttribute("data-app", "tic-tac-toe");
  el2.setAttribute("data-mode", "integrate");
  el2.setAttribute("wasm-url", "/static/tic-tac-toe-web.wasm");
  assert.equal(el2.mode, "integrate");
  el2.connectedCallback();
  await new Promise((r) => setTimeout(r, 25));
  assert.equal(el2.sessionState, "ready");
  assert.equal(loadedUrls.length, 2);

  const el3 = doc.createElement("roc-wasm-app");
  el3.setPool(pool);
  el3.setAttribute("data-app", "tic-tac-toe");
  el3.setAttribute("data-wasm", "/static/tic-tac-toe-web.wasm");
  el3.connectedCallback();
  await new Promise((r) => setTimeout(r, 25));
  assert.equal(el3.sessionState, "ready");
  assert.equal(loadedUrls.length, 3);

  // Primary attributes take precedence over data-* fallbacks
  el2.setAttribute("app", "override-app");
  el2.setAttribute("mode", "embed");
  assert.equal(el2.appId, "override-app");
  assert.equal(el2.mode, "embed");

  el.destroy();
  el2.destroy();
  el3.destroy();
});



test("semantic/2: extreme finite meter and sparkline ranges remain usable", () => {
  const { container } = makeContainer();
  renderSemantic(container, {
    root: { kind: "page", children: [
      { kind: "meter", attrs: { label: "Change", min: -1e308, value: 0, max: 1e308 } },
      { kind: "sparkline", attrs: { title: "Extreme", points: "-1e308,0,1e308" } },
    ] },
  });
  const meter = container.querySelector("meter");
  assert.equal(meter.getAttribute("min"), "-1e308");
  assert.equal(meter.getAttribute("max"), "1e308");
  assert.equal(container.querySelector(".sem-meter-value").textContent, "0/1e308 (50%)");
  const spark = container.querySelector(".sem-sparkline-glyphs");
  assert.equal(spark.textContent, "▁▅█");
  assert.equal(spark.getAttribute("aria-label"), "Extreme: min -1e308, max 1e308, last 1e308");
});

// Oracle: a scripted guest changes its clock after input and after a tick.
// Steering must not postpone the next tick or start a second one.
function dynamicClock(t) {
  const timers = new Map(), delivered = [];
  let subscribe = [];
  t.mock.method(globalThis, "setInterval", (fire, ms) => {
    timers.set(fire, ms);
    return fire;
  });
  t.mock.method(globalThis, "clearInterval", fire => timers.delete(fire));
  const guest = {
    view: () => "Clock",
    recordsRaw: () => "{}",
    wants: () => ({ subscribe }),
    update() { subscribe = ["time.tick:200", "time.tick:200"]; },
    sendHostEvent(event) {
      delivered.push(event.interval);
      subscribe = event.interval === 200 ? ["time.tick:100"] : [];
    },
  };
  return { guest, timers, delivered, request: values => { subscribe = values; } };
}

test("dynamic clock follows non-Midway subscriptions in the catalog without restarting on steering", async t => {
  const { guest, timers, delivered } = dynamicClock(t);
  const doc = new MockDocument(), elements = new Map();
  doc.getElementById = id => {
    if (!elements.has(id)) {
      const element = doc.createElement("div");
      element.focus = () => {};
      elements.set(id, element);
    }
    return elements.get(id);
  };
  const previous = { document: globalThis.document, window: globalThis.window };
  t.after(() => {
    for (const [key, value] of Object.entries(previous)) {
      if (value === undefined) delete globalThis[key];
      else globalThis[key] = value;
    }
  });
  globalThis.document = doc;
  globalThis.window = { location: { hash: "#gravity-slalom" } };
  t.mock.method(WebWasmApp, "load", async () => guest);
  await import("../web/app.mjs");
  await new Promise(resolve => setImmediate(resolve));
  assert.match(doc.getElementById("status-line").textContent, /Ready.*Gravity Slalom/);
  const key = () => doc.getElementById("screen-host").dispatchEvent({ type: "keydown", key: "a" });
  assert.equal(timers.size, 0);
  key();
  const [first] = timers.keys();
  assert.deepEqual([...timers.values()], [200]);
  key();
  assert.deepEqual([...timers.keys()], [first]);
  first();
  assert.deepEqual([...timers.values()], [100]);
  const [second] = timers.keys();
  doc.getElementById("btn-tick-toggle").click();
  assert.equal(timers.size, 0);
  first();
  second();
  assert.deepEqual(delivered, [200]);
  doc.getElementById("btn-tick-toggle").click();
  assert.deepEqual([...timers.values()], [100]);
  timers.keys().next().value();
  assert.equal(timers.size, 0);
  assert.equal(doc.getElementById("tick-controls").hidden, true);
  doc.getElementById("btn-tick-step").click();
  assert.deepEqual(delivered, [200, 100]);
});

test("dynamic clock in embeds rechecks changed intervals against grants and ends on disconnect", async t => {
  const { guest, timers, delivered, request } = dynamicClock(t);
  const registry = new MockCustomElementRegistry();
  registerRocWasmApp(registry, "roc-wasm-app", createRocWasmAppElementClass(MockElement));
  const mount = async caps => {
    const el = new MockDocument(registry).createElement("roc-wasm-app");
    el.setPool(new WasmSessionPool({ loader: async () => guest }));
    el.setAttribute("caps", caps);
    el.setAttribute("auto-tick", "true");
    el.connectedCallback();
    assert.ok(await el.loadUrl("./apps/example-web.wasm"));
    return el;
  };
  const el = await mount("layout.self, time.tick:200");
  assert.equal(timers.size, 0);
  el.sendInput("go");
  assert.deepEqual([...timers.values()], [200]);
  const [first] = timers.keys();
  el.sendInput("turn");
  assert.deepEqual([...timers.keys()], [first]);
  first();
  assert.equal(timers.size, 0, "the requested 100 ms interval has no grant");
  el.sendInput("go");
  assert.deepEqual([...timers.values()], [200]);
  const [second] = timers.keys();
  el.disconnectedCallback();
  assert.equal(timers.size, 0);
  second();
  assert.deepEqual(delivered, [200]);
  el.destroy();

  request(["time.tick:2147483648", "time.tick:200.0"]);
  const broad = await mount("layout.self, time.tick");
  assert.equal(timers.size, 0, "overflowing delays cannot become fast intervals");
  request(Array.from({ length: 10 }, (_, index) => "time.tick:" + (100 + index)));
  broad.render();
  assert.deepEqual([...timers.values()], [100, 101, 102, 103, 104, 105, 106, 107]);
  broad.destroy();
  assert.equal(timers.size, 0);
});
