import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import {
  classifyDirectionalDeck,
  clampTerminalPosition,
  composeDeckCancelHold,
  createTerminal,
  createTranscript,
  declaredDeckUpdate,
  declaredActions,
  deckPosition,
  defaultDeck,
  DEFAULT_NAV_KEYS,
  DEFAULT_TERMINAL_SIZE,
  HOLD_MODE_KEY,
  installDefaultHold,
  normalizeControlsHint,
  PAD_STYLE_KEY,
  parseTerminalPosition,
  setHoldMode,
  TERMINAL_POSITION_KEY,
  textBoxWanted,
} from "../player/default-controls.mjs";
import { installArcade, installHold } from "../player/hold.mjs";
import { createVirtualStick } from "../player/virtual-stick.mjs";

function mulberry32(seed) {
  let s = seed >>> 0;
  return () => {
    s = (s + 0x6d2b79f5) >>> 0;
    let t = Math.imul(s ^ (s >>> 15), 1 | s);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

test("an unadapted keyboard game gets nav, confirm, action and back buttons", () => {
  const deck = defaultDeck({ kind: "text", text: "A dark cave." });
  const keys = deck.keys.map(({ key }) => key);
  assert.deepEqual(keys.slice(0, 7), ["ArrowUp", "ArrowLeft", "ArrowDown", "ArrowRight", "Enter", " ", "Escape"]);
  assert.ok(deck.keys.every(({ label, name }) => label && name));
  assert.ok(deck.keys.slice(0, 4).every(k => k.repeat === true));
  assert.ok(deck.keys.slice(4, 7).every(k => k.repeat === false));
  assert.equal(deck.textBox, true);
  assert.equal(deck.terminal, true);
  assert.equal(deck.holdModeKey, HOLD_MODE_KEY);
});

test("adapted, semantic and utility apps keep their own controls", () => {
  assert.equal(defaultDeck({ adapted: true }), null);
  assert.equal(defaultDeck({ kind: "semantic" }), null);
  assert.equal(defaultDeck({ utility: true }), null);
});

test("actions the game declares in its own text become buttons", () => {
  const text = "Type 'inv' to close. [R]etry the jump. Press F to fire. Enter \"roll\" to roll.";
  assert.deepEqual(declaredActions(text), [["inv", "inv"], ["roll", "roll"], ["r", "Retry"], ["f", "Fire"]]);
  const deck = defaultDeck({ text });
  assert.deepEqual(deck.declared, ["inv", "roll", "r", "f"]);
});

test("declared actions never duplicate the deck or run away", () => {
  const text = "Press Enter to confirm. Type 'enter' now. " + Array.from({ length: 20 }, (_, i) => `Type 'cmd${i}'`).join(" ");
  const actions = declaredActions(text);
  assert.ok(actions.length <= 8);
  assert.ok(!actions.some(([key]) => key.toLowerCase() === "enter"));
});

test("text-centric games auto-provide the text box beside the buttons", () => {
  const deck = defaultDeck({ kind: "text" });
  assert.equal(textBoxWanted({ kind: "text", deck }), true);
  assert.equal(textBoxWanted({ kind: "screen", text: "Type a command", deck }), true);
  assert.equal(textBoxWanted({ kind: "screen", text: "Score 10", deck }), false);
  assert.equal(textBoxWanted({ kind: "text", deck: null }), false);
});

test("deck position defaults to bottom and only top opts out", () => {
  assert.equal(deckPosition(null), "bottom");
  assert.equal(deckPosition("bottom"), "bottom");
  assert.equal(deckPosition("top"), "top");
  assert.equal(deckPosition("sideways"), "bottom");
});

test("terminal position is remembered and clamped against actual panel dimensions", () => {
  assert.deepEqual(parseTerminalPosition('{"x":40,"y":24}'), { x: 40, y: 24 });
  assert.equal(parseTerminalPosition("junk"), null);
  assert.equal(parseTerminalPosition('{"x":"left"}'), null);
  // Default panel size is 360x240 -> maxY = 600 - 240 = 360.
  assert.deepEqual(
    clampTerminalPosition({ x: -50, y: 99999 }, { width: 800, height: 600 }),
    { x: 0, y: 360 },
  );
  // Explicit compact panel size preserves caller-supplied bounds.
  assert.deepEqual(
    clampTerminalPosition({ x: 9999, y: 9999 }, { width: 800, height: 600 }, { width: 80, height: 48 }),
    { x: 720, y: 552 },
  );
  // Mobile 390px viewport with 360px panel clamps right edge cleanly inside screen (no 280px clip).
  assert.deepEqual(
    clampTerminalPosition({ x: 350, y: 700 }, { width: 390, height: 844 }, DEFAULT_TERMINAL_SIZE),
    { x: 30, y: 604 },
  );
  // Panel larger than viewport pins at (0, 0).
  assert.deepEqual(
    clampTerminalPosition({ x: 100, y: 100 }, { width: 300, height: 200 }, { width: 420, height: 320 }),
    { x: 0, y: 0 },
  );
  const home = clampTerminalPosition(null, { width: 800, height: 600 });
  assert.ok(home.x > 0 && home.y >= 0);
});

test("PBT oracle: clampTerminalPosition satisfies bounds, idempotence, and finiteness across 2000 random states", () => {
  // Oracle: for every (pos, view, size), output is finite non-negative-zero integers
  // with 0 <= x <= max(0, vw - min(sw, vw)), 0 <= y <= max(0, vh - min(sh, vh)),
  // and clamp(clamp(pos, view, size), view, size) === clamp(pos, view, size).
  const rng = mulberry32(0x20261225);
  const weirdValues = [NaN, Infinity, -Infinity, -0, 0, -500, 99999, undefined, null, "42"];

  for (let i = 0; i < 2000; i++) {
    const pickWeird = i % 10 === 0;
    const pos = i % 25 === 0
      ? null
      : {
          x: pickWeird ? weirdValues[i % weirdValues.length] : (rng() * 4000 - 1500),
          y: pickWeird ? weirdValues[(i * 3) % weirdValues.length] : (rng() * 4000 - 1500),
        };
    const vw = i % 40 === 0 ? 0 : Math.round((rng() * 2500 + 0.3) * 10) / 10;
    const vh = i % 45 === 0 ? 0 : Math.round((rng() * 1800 + 0.7) * 10) / 10;
    const sw = i % 35 === 0 ? 0 : Math.round((rng() * 900) * 10) / 10;
    const sh = i % 38 === 0 ? 0 : Math.round((rng() * 700) * 10) / 10;
    const view = { width: vw, height: vh };
    const size = { width: sw, height: sh };

    const out = clampTerminalPosition(pos, view, size);
    const maxX = Math.max(0, vw - Math.min(sw, vw));
    const maxY = Math.max(0, vh - Math.min(sh, vh));

    assert.ok(Number.isFinite(out.x) && Number.isFinite(out.y), `non-finite at i=${i}`);
    assert.ok(!Object.is(out.x, -0) && !Object.is(out.y, -0), `-0 at i=${i}`);
    assert.ok(out.x >= 0 && out.x <= maxX, `x out of bounds: ${out.x} not in [0, ${maxX}]`);
    assert.ok(out.y >= 0 && out.y <= maxY, `y out of bounds: ${out.y} not in [0, ${maxY}]`);
    assert.deepEqual(clampTerminalPosition(out, view, size), out, `not idempotent at i=${i}`);
  }
});

function mockDefaultPad({ keys = ["ArrowUp", "ArrowLeft", "ArrowDown", "ArrowRight", "Enter", " ", "Escape", "f"], mode = "hold", useClickHandlers = false } = {}) {
  const pending = new Map();
  let timerId = 0;
  const win = Object.assign(new EventTarget(), {
    setTimeout(fn, delay) {
      const id = ++timerId;
      pending.set(id, { fn, delay });
      return id;
    },
    clearTimeout(id) { pending.delete(id); },
  });
  const doc = Object.assign(new EventTarget(), { defaultView: win, hidden: false });
  const events = [];
  const buttons = {};
  for (const key of keys) {
    const btn = Object.assign(new EventTarget(), {
      dataset: { key },
      isConnected: true,
      classList: { contains: c => c === "default-deck-key" },
      setPointerCapture() {},
      click() {
        btn.dispatchEvent(Object.assign(new Event("click", { cancelable: true }), { detail: 0 }));
      },
    });
    if (useClickHandlers) {
      btn.onclick = () => events.push(`click:${key}`);
    }
    buttons[key] = btn;
  }
  const attachClickListeners = () => {
    for (const [key, btn] of Object.entries(buttons)) {
      if (useClickHandlers) {
        btn.addEventListener("click", ev => {
          if (!ev.defaultPrevented && ev.detail === 0) btn.onclick(ev);
        });
      } else {
        btn.addEventListener("click", () => events.push(key));
      }
    }
  };
  const padEl = {
    ownerDocument: doc,
    classList: { contains: c => c === "default-deck" },
    querySelectorAll: () => Object.values(buttons),
  };
  let ready = true;
  const fire = () => {
    const tasks = [...pending.values()];
    pending.clear();
    for (const task of tasks) task.fn();
  };
  const pointer = (key, type, pointerId = 1, detail = 1) => {
    buttons[key].dispatchEvent(Object.assign(new Event(type, { cancelable: true }), { button: 0, pointerId, detail }));
  };
  return { padEl, buttons, events, pending, win, doc, fire, pointer, attachClickListeners, ready: () => ready, pause: () => { ready = false; }, mode };
}

test("oracle: default-deck directional buttons hold-to-repeat while core/declared stay tap-only", () => {
  const m = mockDefaultPad();
  installDefaultHold(m.padEl, key => m.events.push(key), m.ready, { mode: "hold" });
  m.attachClickListeners();

  // Nav keys repeat with 320ms initial delay and 110ms repeat delay.
  m.pointer("ArrowLeft", "pointerdown");
  assert.deepEqual(m.events, ["ArrowLeft"]);
  assert.deepEqual([...m.pending.values()].map(t => t.delay), [320]);
  m.fire();
  assert.deepEqual(m.events, ["ArrowLeft", "ArrowLeft"]);
  assert.deepEqual([...m.pending.values()].map(t => t.delay), [110]);
  m.fire();
  assert.deepEqual(m.events, ["ArrowLeft", "ArrowLeft", "ArrowLeft"]);
  m.pointer("ArrowLeft", "pointerup");
  m.pointer("ArrowLeft", "click");
  m.fire();
  assert.deepEqual(m.events, ["ArrowLeft", "ArrowLeft", "ArrowLeft"]);
  assert.equal(m.pending.size, 0);
  assert.equal(m.buttons.ArrowLeft.dataset.held, undefined);

  // Non-directional buttons never schedule repeat timers.
  for (const key of ["Enter", " ", "Escape", "f"]) {
    assert.equal(m.buttons[key].dataset.hold, undefined);
    m.pointer(key, "pointerdown");
    assert.equal(m.pending.size, 0);
    m.pointer(key, "pointerup");
    m.pointer(key, "click");
  }
  assert.deepEqual(m.events.slice(-4), ["Enter", " ", "Escape", "f"]);
});

test("oracle: default-deck hold timers stop on pointerup, pointercancel, pointerleave, blur, visibilitychange, and disconnect", () => {
  const stops = [
    m => m.pointer("ArrowRight", "pointerup"),
    m => m.pointer("ArrowRight", "pointercancel"),
    m => m.pointer("ArrowRight", "pointerleave"),
    m => m.pointer("ArrowRight", "lostpointercapture"),
    m => m.win.dispatchEvent(new Event("blur")),
    m => m.doc.dispatchEvent(new Event("visibilitychange")),
    m => { m.buttons.ArrowRight.isConnected = false; },
    m => m.pause(),
  ];
  for (const stop of stops) {
    const m = mockDefaultPad();
    installDefaultHold(m.padEl, key => m.events.push(key), m.ready, { mode: "hold" });
    m.pointer("ArrowRight", "pointerdown");
    stop(m);
    for (let i = 0; i < 5; i++) m.fire();
    assert.deepEqual(m.events, ["ArrowRight"]);
    assert.equal(m.pending.size, 0);
    assert.equal(m.buttons.ArrowRight.dataset.held, undefined);
  }
});

test("oracle: HOLD_MODE_KEY tap mode sends exactly 1 press with zero repeat timers", () => {
  const saved = new Map();
  const prevStorage = globalThis.localStorage;
  globalThis.localStorage = {
    getItem: k => saved.get(k) ?? null,
    setItem: (k, v) => saved.set(k, v),
  };
  try {
    setHoldMode("tap");
    assert.equal(saved.get(HOLD_MODE_KEY), "tap");
    const m = mockDefaultPad();
    installDefaultHold(m.padEl, key => m.events.push(key), m.ready);
    m.attachClickListeners();
    m.pointer("ArrowDown", "pointerdown");
    assert.equal(m.pending.size, 0);
    m.pointer("ArrowDown", "pointerup");
    m.pointer("ArrowDown", "click");
    assert.deepEqual(m.events, ["ArrowDown"]);
  } finally {
    globalThis.localStorage = prevStorage;
  }
});

test("oracle: installHold automatically enables default-deck nav keys via button.onclick so player.mjs encoding runs", () => {
  const m = mockDefaultPad({ useClickHandlers: true });
  installHold(m.padEl, "unmapped-text-game", key => m.events.push(`raw:${key}`), m.ready, { mode: "hold" });
  m.attachClickListeners();
  assert.ok(DEFAULT_NAV_KEYS.every(k => m.buttons[k].dataset.hold === ""));
  m.pointer("ArrowUp", "pointerdown");
  m.fire();
  m.pointer("ArrowUp", "pointerup");
  m.pointer("ArrowUp", "click");
  assert.deepEqual(m.events, ["click:ArrowUp", "click:ArrowUp"]);
});

function createFakeDom(initialWidth = 1024, initialHeight = 768) {
  const makeEl = tag => {
    const el = Object.assign(new EventTarget(), {
      tagName: tag.toUpperCase(),
      children: [],
      hidden: false,
      style: {},
      attributes: new Map(),
      isConnected: true,
      offsetWidth: 0,
      offsetHeight: 0,
      textContent: "",
      value: "",
      className: "",
      setAttribute(k, v) { el.attributes.set(k, String(v)); },
      getAttribute(k) { return el.attributes.get(k); },
      append(...nodes) {
        for (const n of nodes) {
          n.parentNode = el;
          n.isConnected = true;
          el.children.push(n);
        }
      },
      remove() {
        el.isConnected = false;
        if (el.parentNode) {
          el.parentNode.children = el.parentNode.children.filter(c => c !== el);
        }
      },
      contains(target) {
        return target === el || el.children.some(c => c.contains?.(target));
      },
      focus() {
        doc.activeElement = el;
        el.focusCount = (el.focusCount || 0) + 1;
      },
      getBoundingClientRect() {
        const w = el.hidden ? 0 : (el.mockWidth ?? 360);
        const h = el.hidden ? 0 : (el.mockHeight ?? 240);
        const left = Number.parseFloat(el.style.left) || 0;
        const top = Number.parseFloat(el.style.top) || 0;
        return { left, top, width: w, height: h, right: left + w, bottom: top + h };
      },
    });
    return el;
  };
  const listenerCounts = { winResize: 0, vvResize: 0, docKey: 0 };
  const visualViewport = Object.assign(new EventTarget(), {
    width: initialWidth,
    height: initialHeight,
    addEventListener(type, fn, opts) {
      if (type === "resize") listenerCounts.vvResize++;
      EventTarget.prototype.addEventListener.call(visualViewport, type, fn, opts);
    },
    removeEventListener(type, fn, opts) {
      if (type === "resize") listenerCounts.vvResize--;
      EventTarget.prototype.removeEventListener.call(visualViewport, type, fn, opts);
    },
  });
  const win = Object.assign(new EventTarget(), {
    innerWidth: initialWidth,
    innerHeight: initialHeight,
    visualViewport,
    addEventListener(type, fn, opts) {
      if (type === "resize") listenerCounts.winResize++;
      EventTarget.prototype.addEventListener.call(win, type, fn, opts);
    },
    removeEventListener(type, fn, opts) {
      if (type === "resize") listenerCounts.winResize--;
      EventTarget.prototype.removeEventListener.call(win, type, fn, opts);
    },
  });
  const body = makeEl("body");
  const doc = Object.assign(new EventTarget(), {
    defaultView: win,
    body,
    activeElement: body,
    createElement: makeEl,
    addEventListener(type, fn, opts) {
      if (type === "keydown") listenerCounts.docKey++;
      EventTarget.prototype.addEventListener.call(doc, type, fn, opts);
    },
    removeEventListener(type, fn, opts) {
      if (type === "keydown") listenerCounts.docKey--;
      EventTarget.prototype.removeEventListener.call(doc, type, fn, opts);
    },
  });
  return { doc, win, visualViewport, body, listenerCounts, makeEl };
}

test("oracle: createTerminal re-clamps on resize, closes on Escape, restores focus, and cleans up listeners", () => {
  const prevDoc = globalThis.document;
  const prevStorage = globalThis.localStorage;
  const saved = new Map([[TERMINAL_POSITION_KEY, JSON.stringify({ x: 900, y: 600 })]]);
  const dom = createFakeDom(1200, 800);
  globalThis.document = dom.doc;
  globalThis.localStorage = {
    getItem: k => saved.get(k) ?? null,
    setItem: (k, v) => saved.set(k, v),
  };
  try {
    const opener = dom.makeEl("button");
    dom.body.append(opener);
    opener.focus();

    const term = createTerminal({ send() {}, view: () => "ok", title: "Terminal" });
    term.panel.mockWidth = 359;
    term.panel.mockHeight = 260;

    // Closed terminal holds zero active resize/Escape listeners.
    assert.deepEqual(dom.listenerCounts, { winResize: 0, vvResize: 0, docKey: 0 });

    // Opening captures opener, attaches listeners, clamps to viewport, focuses input.
    term.toggle(true);
    assert.equal(term.open, true);
    assert.deepEqual(dom.listenerCounts, { winResize: 1, vvResize: 1, docKey: 1 });
    assert.equal(term.panel.style.left, "841px");
    assert.equal(term.panel.style.top, "540px");

    // Shrinking to mobile 390x844 re-clamps immediately inside viewport.
    dom.win.innerWidth = 390;
    dom.win.innerHeight = 844;
    dom.visualViewport.width = 390;
    dom.visualViewport.height = 844;
    dom.win.dispatchEvent(new Event("resize"));
    assert.equal(term.panel.style.left, "31px");
    assert.equal(term.panel.style.top, "540px");

    // Soft-keyboard shrink via visualViewport 390x420 re-clamps vertically too.
    dom.visualViewport.height = 420;
    dom.visualViewport.dispatchEvent(new Event("resize"));
    assert.equal(term.panel.style.top, "160px");

    // Escape closes terminal, stops propagation, detaches listeners, and restores focus to opener.
    const esc = Object.assign(new Event("keydown", { cancelable: true }), { key: "Escape" });
    let stopped = false;
    esc.stopPropagation = () => { stopped = true; };
    dom.doc.dispatchEvent(esc);
    assert.equal(term.open, false);
    assert.equal(stopped, true);
    assert.equal(esc.defaultPrevented, true);
    assert.deepEqual(dom.listenerCounts, { winResize: 0, vvResize: 0, docKey: 0 });
    assert.equal(dom.doc.activeElement, opener);

    // Closing while already closed must not steal focus.
    const other = dom.makeEl("input");
    dom.body.append(other);
    other.focus();
    term.toggle(false);
    assert.equal(dom.doc.activeElement, other);

    // Reopen and destroy cleans up listeners and removes panel.
    term.toggle(true);
    assert.deepEqual(dom.listenerCounts, { winResize: 1, vvResize: 1, docKey: 1 });
    term.destroy();
    assert.deepEqual(dom.listenerCounts, { winResize: 0, vvResize: 0, docKey: 0 });
    assert.equal(term.panel.isConnected, false);
  } finally {
    globalThis.document = prevDoc;
    globalThis.localStorage = prevStorage;
  }
});

test("oracle: M2-B2 cancellation clears handled so subsequent detail=1 click is not swallowed", () => {
  const cancelPaths = [
    ["pointercancel", m => m.pointer("ArrowUp", "pointercancel")],
    ["pointerleave", m => m.pointer("ArrowUp", "pointerleave")],
    ["blur", m => m.win.dispatchEvent(new Event("blur"))],
    ["pagehide", m => m.win.dispatchEvent(new Event("pagehide"))],
    ["visibilitychange", m => m.doc.dispatchEvent(new Event("visibilitychange"))],
  ];
  for (const [label, triggerCancel] of cancelPaths) {
    const m = mockDefaultPad({ useClickHandlers: true });
    installHold(m.padEl, "unmapped-text-game", key => m.events.push(`raw:${key}`), m.ready, { mode: "hold", defaultDeck: true });
    m.buttons.ArrowUp.addEventListener("click", ev => {
      if (!ev.defaultPrevented && ev.detail === 1) m.events.push("click1:ArrowUp");
    });
    m.attachClickListeners();

    m.pointer("ArrowUp", "pointerdown");
    triggerCancel(m);
    const clickEv = Object.assign(new Event("click", { cancelable: true }), { button: 0, pointerId: 1, detail: 1 });
    let stopped = false;
    const origStop = clickEv.stopImmediatePropagation.bind(clickEv);
    clickEv.stopImmediatePropagation = () => { stopped = true; origStop(); };
    m.buttons.ArrowUp.dispatchEvent(clickEv);

    assert.equal(stopped, false, `${label}: post-cancel detail=1 click must not be stopped`);
    assert.deepEqual(m.events, ["click:ArrowUp", "click1:ArrowUp"], `${label}: expected initial hold + post-cancel click`);
  }

  // Contrast: normal pointerup still suppresses its trailing detail=1 click once.
  const m = mockDefaultPad({ useClickHandlers: true });
  installHold(m.padEl, "unmapped-text-game", key => m.events.push(`raw:${key}`), m.ready, { mode: "hold", defaultDeck: true });
  m.buttons.ArrowUp.addEventListener("click", ev => {
    if (!ev.defaultPrevented && ev.detail === 1) m.events.push("click1:ArrowUp");
  });
  m.attachClickListeners();
  m.pointer("ArrowUp", "pointerdown");
  m.pointer("ArrowUp", "pointerup");
  const trailing = Object.assign(new Event("click", { cancelable: true }), { button: 0, pointerId: 1, detail: 1 });
  let trailingStopped = false;
  const origTrailingStop = trailing.stopImmediatePropagation.bind(trailing);
  trailing.stopImmediatePropagation = () => { trailingStopped = true; origTrailingStop(); };
  m.buttons.ArrowUp.dispatchEvent(trailing);
  assert.equal(trailingStopped, true, "normal pointerup must still suppress its trailing detail=1 click");
  assert.deepEqual(m.events, ["click:ArrowUp"]);

  // Cave-copter thrust button also clears handled on pointercancel.
  const win = Object.assign(new EventTarget(), { setTimeout() { return 1; }, clearTimeout() {} });
  const doc = Object.assign(new EventTarget(), { defaultView: win, hidden: false });
  const thrustBtn = Object.assign(new EventTarget(), { dataset: { key: "x" }, isConnected: true, setPointerCapture() {} });
  const thrustEvents = [];
  installHold({ ownerDocument: doc, querySelectorAll: () => [thrustBtn] }, "cave-copter", k => thrustEvents.push(k), () => true, { mode: "hold" });
  thrustBtn.addEventListener("click", () => thrustEvents.push("click:x"));
  thrustBtn.dispatchEvent(Object.assign(new Event("pointerdown"), { button: 0, pointerId: 1 }));
  thrustBtn.dispatchEvent(Object.assign(new Event("pointercancel"), { button: 0, pointerId: 1 }));
  const thrustClick = Object.assign(new Event("click", { cancelable: true }), { button: 0, pointerId: 1, detail: 1 });
  let thrustStopped = false;
  const origThrustStop = thrustClick.stopImmediatePropagation.bind(thrustClick);
  thrustClick.stopImmediatePropagation = () => { thrustStopped = true; origThrustStop(); };
  thrustBtn.dispatchEvent(thrustClick);
  assert.equal(thrustStopped, false);
  assert.deepEqual(thrustEvents, ["x", "x", "click:x"]);
});

test("oracle: M2-B3 Escape inside an unrelated open <dialog> does not hijack or close the terminal", () => {
  const prevDoc = globalThis.document;
  const prevStorage = globalThis.localStorage;
  const dom = createFakeDom(1200, 800);
  globalThis.document = dom.doc;
  globalThis.localStorage = { getItem: () => null, setItem() {} };
  try {
    const opener = dom.makeEl("button");
    dom.body.append(opener);
    const term = createTerminal({ send() {}, view: () => "ok", title: "Terminal", opener });
    term.toggle(true);
    assert.equal(term.open, true);

    const dialog = dom.makeEl("dialog");
    dialog.setAttribute("open", "");
    dialog.closest = sel => (sel === "dialog[open]" ? dialog : null);
    const insideBtn = dom.makeEl("button");
    insideBtn.closest = sel => (sel === "dialog[open]" ? dialog : null);
    dialog.append(insideBtn);
    dom.body.append(dialog);

    // Escape targeting the open dialog itself or a child inside it leaves the terminal open.
    for (const target of [dialog, insideBtn]) {
      const esc = Object.assign(new Event("keydown", { cancelable: true }), { key: "Escape" });
      Object.defineProperty(esc, "target", { value: target });
      let stopped = false;
      esc.stopPropagation = () => { stopped = true; };
      dom.doc.dispatchEvent(esc);
      assert.equal(term.open, true);
      assert.equal(stopped, false);
      assert.equal(esc.defaultPrevented, false);
    }

    // Escape targeting an element inside the terminal still closes it normally.
    const escInTerm = Object.assign(new Event("keydown", { cancelable: true }), { key: "Escape" });
    Object.defineProperty(escInTerm, "target", { value: term.panel });
    let stoppedInTerm = false;
    escInTerm.stopPropagation = () => { stoppedInTerm = true; };
    dom.doc.dispatchEvent(escInTerm);
    assert.equal(term.open, false);
    assert.equal(stoppedInTerm, true);
    assert.equal(escInTerm.defaultPrevented, true);
  } finally {
    globalThis.document = prevDoc;
    globalThis.localStorage = prevStorage;
  }
});

test("declared actions re-parse on paint and diff against the deck", () => {
  // Mid-game declaration: Fire appears only after the pickup.
  const before = declaredDeckUpdate([], "A dark cave. Type 'inv' to close.");
  assert.equal(before.changed, true);
  assert.deepEqual(before.keys, ["inv"]);
  const same = declaredDeckUpdate(before.keys, "A dark cave. Type 'inv' to close.");
  assert.equal(same.changed, false);
  const after = declaredDeckUpdate(before.keys, "Blaster ready. Press F to fire. Type 'inv' to close.");
  assert.equal(after.changed, true);
  assert.deepEqual(after.declared, [["inv", "inv"], ["f", "Fire"]]);
  // A declaration never duplicates a key already on the deck (reset).
  const dup = declaredDeckUpdate([], "Press R to reset.", ["reset", "r"]);
  assert.deepEqual(dup.keys, []);
  assert.equal(dup.changed, false);
  // Losing a declaration is a change too.
  assert.equal(declaredDeckUpdate(["f"], "A dark cave.").changed, true);
});

test("terminal transcript keeps commands and full views, deduped and capped", () => {
  const t = createTranscript(4);
  t.view("Cave\nScore 0");
  t.view("Cave\nScore 0"); // repaint collapses
  t.command("north");
  t.view("Tunnel\nScore 10\nA bat!");
  assert.equal(t.text(), "Cave\nScore 0\n> north\nTunnel\nScore 10\nA bat!");
  t.command("  ");
  t.view("");
  assert.equal(t.size, 3);
  t.command("south");
  t.view("Cave again");
  // Cap trims oldest and names the trim.
  assert.match(t.text(), /^… 1 earlier entry trimmed …/);
  assert.ok(!t.text().includes("Score 0"));
  t.clear();
  assert.equal(t.text(), "");
  assert.equal(t.size, 0);
});

test("oracle: normalizeControlsHint rewrites raw keyboard hints on touch and leaves desktop text intact", () => {
  const cases = [
    ["WASD steers A. IJKL steers B.", "Left buttons steer A. Right buttons steer B."],
    ["Use W/S for the left paddle and I/K for the right.", "Use the left buttons for the left paddle and the right buttons for the right."],
    ["A/D move, W rotates, S descends and X drops.", "Tap Left/Right to move, Rotate to turn, Down to descend, and Drop to drop."],
    ["X starts the engine and X again cuts it. Fly 240 columns.", "Hold or tap Engine to climb; release or tap again to fall. Fly 240 columns."],
    ["X toggles the engine. B auto is for practice in the terminal. (Keyboard: X, V.)", "Tap Engine to toggle thrust."],
    ["[X engine] [V level] [Retry] [Reset]", "[Engine] [Level] [Retry] [Reset]"],
    ["A/D steer  W go  S brake  X boost", "Tap Left/Right to steer  Go to accelerate  Brake to slow down  Boost for speed"],
    [
      "Q/E shift  A/D steer+go  W go  S brake  X boost\nV skill before play  retry  trace  graph",
      "Tap Q/E to shift  Left/Right steer and go  Go to accelerate  Brake to slow down  Boost for speed\nChoose Skill before play  retry  trace  graph",
    ],
    ["Press Enter to confirm. Press F to fire.", "Tap Confirm. Tap F to fire."],
    ["Use WASD to move. Use arrow keys to steer.", "Use the directional buttons to move. Use the arrow buttons to steer."],
    ["(Keyboard: X, V.)", "Tap the controls below to play."],
  ];

  for (const [input, expected] of cases) {
    assert.equal(normalizeControlsHint(input, { touch: false }), input, `desktop must be verbatim for: ${input}`);
    assert.equal(normalizeControlsHint(input, { touch: true }), expected, `touch mismatch for: ${input}`);
    assert.equal(
      normalizeControlsHint(expected, { touch: true }),
      expected,
      `touch normalization must be idempotent for: ${expected}`,
    );
  }

  // Non-hint prose is preserved verbatim on touch.
  for (const prose of [
    "The quick brown fox jumps over the lazy dog. Score: 42.",
    "A/D ratio is 2:1. W means west and S means south.",
    "Out of the cave! Next for a new cave, reset to refly this one.",
    "Hull cracked. Reset to retry.",
  ]) {
    assert.equal(normalizeControlsHint(prose, { touch: true }), prose);
  }

  // Custom button labels via availableKeys (tuple pairs, objects, strings, malformed).
  assert.equal(
    normalizeControlsHint("X starts the engine and X again cuts it.", {
      touch: true,
      availableKeys: [["x", "Thruster"]],
    }),
    "Hold or tap Thruster to climb; release or tap again to fall.",
  );
  assert.equal(
    normalizeControlsHint("Press F to fire.", {
      touch: true,
      availableKeys: [{ key: "f", label: "Blaster" }],
    }),
    "Tap Blaster to fire.",
  );
  assert.equal(
    normalizeControlsHint("Press F to fire.", {
      touch: true,
      availableKeys: { notIterable: true },
    }),
    "Tap F to fire.",
  );

  // Empty, null, undefined, and non-string inputs are safe.
  for (const bad of [null, undefined, "", "   ", 0, 123, true, {}, []]) {
    const expected = typeof bad === "string" ? (bad === "" || bad === "   " ? "" : bad) : "";
    assert.equal(normalizeControlsHint(bad, { touch: true }), expected);
    if (typeof bad !== "string") {
      assert.equal(normalizeControlsHint(bad, { touch: false }), "");
    }
  }
});

test("PBT oracle: normalizeControlsHint is idempotent, preserves prose, never emits undefined/null or broken punctuation (1000 seeds)", () => {
  // Oracle: across 1000 random combinations of hint fragments, prose, punctuation,
  // newlines, and availableKeys, touch normalization is idempotent, leaves desktop
  // text unchanged, retains non-hint prose verbatim, and emits no undefined/null/
  // [object Object] or broken punctuation sequences.
  const rng = mulberry32(0x4d324849);
  const fragments = [
    "WASD steers A.",
    "IJKL steers B.",
    "A/D move, W rotates, S descends and X drops.",
    "X starts the engine and X again cuts it.",
    "X toggles the engine.",
    "B auto is for practice in the terminal.",
    "(Keyboard: X, V.)",
    "A/D steer  W go  S brake  X boost",
    "Q/E shift",
    "V skill before play",
    "V level before play",
    "[X engine] [V level]",
    "Press Enter to launch.",
    "Press F to fire.",
    "Press Space to jump.",
    "Use WASD to navigate.",
    "Use arrow keys to aim.",
    "",
  ];
  const proses = [
    "Collect 5 stars before sundown.",
    "Score increases on every clean pass.",
    "Try again if you hit a wall.",
    "Distance 120 of 240.",
  ];
  const keySets = [
    null,
    ["x", "v", "a", "d"],
    [["x", "Thruster"], ["v", "Difficulty"], ["f", "Shoot"]],
    [{ key: "w", label: "Turn" }, { key: "s", label: "Drop" }],
  ];

  for (let i = 0; i < 1000; i++) {
    const lineCount = 1 + Math.floor(rng() * 3);
    const lines = [];
    const chosenProse = [];
    for (let l = 0; l < lineCount; l++) {
      const f1 = fragments[Math.floor(rng() * fragments.length)];
      const includeProse = rng() > 0.45;
      const prose = includeProse ? proses[Math.floor(rng() * proses.length)] : "";
      if (prose) chosenProse.push(prose);
      const joiner = rng() > 0.5 ? " " : "  ";
      lines.push([f1, prose].filter(Boolean).join(joiner));
    }
    const input = lines.join("\n");
    const availableKeys = keySets[Math.floor(rng() * keySets.length)];

    assert.equal(normalizeControlsHint(input, { touch: false, availableKeys }), input, `seed ${i}: desktop altered`);

    const once = normalizeControlsHint(input, { touch: true, availableKeys });
    const twice = normalizeControlsHint(once, { touch: true, availableKeys });
    assert.equal(twice, once, `seed ${i}: not idempotent\nonce:  ${JSON.stringify(once)}\ntwice: ${JSON.stringify(twice)}`);
    assert.doesNotMatch(once, /\b(undefined|null)\b|\[object Object\]/, `seed ${i}: leaked bad token`);
    assert.doesNotMatch(once, /,,| ,| \.|:\.|;\./, `seed ${i}: broken punctuation in ${JSON.stringify(once)}`);
    for (const p of chosenProse) {
      assert.ok(once.includes(p), `seed ${i}: lost prose "${p}" in ${JSON.stringify(once)}`);
    }
  }
});

test("oracle: normalizeControlsHint balances nested (Keyboard: ...), cleans ellipses, and stays single-pass idempotent with custom availableKeys", () => {
  assert.equal(normalizeControlsHint("(Keyboard: a (b)) c", { touch: true }), "c");
  assert.equal(normalizeControlsHint("Use WASD (Keyboard: WASD, arrows (hjkl)). Jump!", { touch: true }), "Use WASD Jump!");

  for (const [input, expected] of [
    ["Wait, (Keyboard: WASD)... ok?", "Wait, ok?"],
    ["foo: ... ok", "foo: ok"],
  ]) {
    const once = normalizeControlsHint(input, { touch: true });
    assert.equal(once, expected, `unexpected output for ${JSON.stringify(input)}`);
    assert.equal(normalizeControlsHint(once, { touch: true }), once, `not idempotent for ${JSON.stringify(input)}`);
  }

  const customCases = [
    ["Press Enter to go", [["enter", "Press Enter"]], "Tap Press Enter to go"],
    ["X engine", [["x", "X engine"]], "Tap X engine"],
    ["X toggles the engine", [["x", "X toggles the engine"]], "Tap X toggles the engine to toggle thrust"],
    ["W go", [["w", "W go"]], "W go to accelerate"],
    [
      "A/D move, W rotates, S descends and X drops",
      [["w", "W rotates"], ["x", "X drops"]],
      "Tap Left/Right to move, W rotates to turn, Down to descend, and X drops to drop",
    ],
  ];
  for (const [input, availableKeys, expected] of customCases) {
    const once = normalizeControlsHint(input, { touch: true, availableKeys });
    const twice = normalizeControlsHint(once, { touch: true, availableKeys });
    assert.equal(once, expected, `single-pass mismatch for ${JSON.stringify(input)}`);
    assert.equal(twice, once, `not idempotent for ${JSON.stringify(input)} -> ${JSON.stringify(once)}`);
  }
});

test("oracle: defaultDeck exposes padStyleKey/stickMode and classifyDirectionalDeck classifies 4way, 2way-x, and exclusions", () => {
  const deck = defaultDeck({ adapted: false, kind: "text", text: "" });
  assert.equal(deck.padStyleKey, PAD_STYLE_KEY);
  assert.equal(deck.stickMode, "4way");

  const arrowSpec = classifyDirectionalDeck(deck.keys, { isDefaultDeck: true });
  assert.equal(arrowSpec.mode, "4way");
  assert.deepEqual(arrowSpec.map, { n: "ArrowUp", w: "ArrowLeft", s: "ArrowDown", e: "ArrowRight" });

  const wasdSpec = classifyDirectionalDeck([
    { key: "w", label: "↑" }, { key: "a", label: "←" }, { key: "s", label: "↓" }, { key: "d", label: "→" }, { key: "x", label: "Fire" },
  ], { id: "berzerk-rooms", holdCapable: true });
  assert.equal(wasdSpec.mode, "4way");
  assert.deepEqual(wasdSpec.map, { n: "w", w: "a", s: "s", e: "d" });

  const hjklSpec = classifyDirectionalDeck([
    { key: "h", label: "←" }, { key: "j", label: "↓" }, { key: "k", label: "↑" }, { key: "l", label: "→" },
  ], { id: "territory", holdCapable: true });
  assert.equal(hjklSpec.mode, "4way");
  assert.deepEqual(hjklSpec.map, { n: "k", w: "h", s: "j", e: "l" });

  const burrowSpec = classifyDirectionalDeck([
    { key: "walk-n", label: "Walk ↑" }, { key: "walk-w", label: "Walk ←" },
    { key: "walk-s", label: "Walk ↓" }, { key: "walk-e", label: "Walk →" },
  ], { id: "burrow", holdCapable: true });
  assert.equal(burrowSpec.mode, "4way");
  assert.deepEqual(burrowSpec.map, { n: "w", w: "a", s: "s", e: "d" });

  const twoWaySpec = classifyDirectionalDeck([
    { key: "a", label: "Left" }, { key: "d", label: "Right" }, { key: "w", label: "Jump" }, { key: "s", label: "Wait" },
  ], { id: "volt-vault", holdCapable: true });
  assert.equal(twoWaySpec.mode, "2way-x");
  assert.deepEqual(twoWaySpec.map, { w: "a", e: "d" });

  for (const excluded of ["light-trails", "pacifism", "bricks", "paddle-ball", "abyss-ledger", "chip8", "crank-castle", "rhythm-lanes"]) {
    assert.equal(
      classifyDirectionalDeck([
        { key: "w", label: "↑" }, { key: "a", label: "←" }, { key: "s", label: "↓" }, { key: "d", label: "→" },
      ], { id: excluded, holdCapable: true }),
      null,
      `${excluded} must be excluded from virtual-deck wrapping`,
    );
  }
});

test("oracle: composeDeckCancelHold cancels installDefaultHold repeats with or without virtualStick and player.mjs wires else if (deck)", () => {
  // 1. Default deck WITHOUT virtualStick (e.g. excluded game or no dirSpec): cancelHold stops repeat immediately.
  {
    const m = mockDefaultPad();
    const cancelDeckHold = installDefaultHold(m.padEl, key => m.events.push(key), m.ready, { mode: "hold" });
    const cancelHold = composeDeckCancelHold(cancelDeckHold, null);

    m.pointer("ArrowRight", "pointerdown");
    assert.deepEqual(m.events, ["ArrowRight"]);
    assert.equal(m.pending.size, 1);

    cancelHold();
    assert.equal(m.pending.size, 0, "cancelHold() must cancel pending defaultDeck repeat timer when virtualStick is null");
    assert.equal(m.buttons.ArrowRight.dataset.held, undefined);
    for (let i = 0; i < 3; i++) m.fire();
    assert.deepEqual(m.events, ["ArrowRight"]);

    // Repeated destroy + cancel calls on controls() rebuild stay cleanly idempotent.
    assert.doesNotThrow(() => {
      cancelHold.destroy();
      cancelHold.destroy();
      cancelDeckHold();
    });
  }

  // 2. Default deck WITH virtualStick (e.g. dpad mode or active stick) and arcadeControls: cancels all cleanly.
  {
    const m = mockDefaultPad();
    const cancelDeckHold = installDefaultHold(m.padEl, key => m.events.push(key), m.ready, { mode: "hold" });
    const dom = createFakeDom();
    dom.doc.hidden = false;
    dom.win.setTimeout = m.win.setTimeout;
    dom.win.clearTimeout = m.win.clearTimeout;
    const prevDoc = globalThis.document;
    globalThis.document = dom.doc;
    let arcadeCancelled = 0;
    let stickChanges = [];
    try {
      const host = dom.makeEl("div");
      dom.body.append(host);
      const stick = createVirtualStick({
        container: host,
        mode: "4way",
        onChange: st => stickChanges.push(st.sector),
      });
      stick.element.getBoundingClientRect = () => ({ left: 0, top: 0, width: 100, height: 100 });
      stick.element.setPointerCapture = () => {};
      stick.element.releasePointerCapture = () => {};

      const cancelHold = composeDeckCancelHold(cancelDeckHold, stick, { cancel() { arcadeCancelled++; } });

      // Hold D-pad ArrowLeft AND deflect virtual stick East simultaneously
      m.pointer("ArrowLeft", "pointerdown");
      stick.element.dispatchEvent(Object.assign(new Event("pointerdown", { cancelable: true }), {
        button: 0, isPrimary: true, pointerId: 7, clientX: 90, clientY: 50,
      }));
      assert.equal(m.pending.size, 1);
      assert.equal(stickChanges.at(-1), "e");

      cancelHold();
      assert.equal(arcadeCancelled, 1);
      assert.equal(m.pending.size, 0, "cancelHold() must stop defaultDeck repeat even when virtualStick is also mounted");
      assert.equal(m.buttons.ArrowLeft.dataset.held, undefined);
      assert.equal(stickChanges.at(-1), null, "cancelHold() must also reset virtualStick to neutral");
      for (let i = 0; i < 3; i++) m.fire();
      assert.deepEqual(m.events, ["ArrowLeft"]);

      // Double-destroy matches controls() rebuild sequence (virtualStick.destroy -> cancelHold.destroy -> cancelDeckHold.destroy).
      assert.doesNotThrow(() => {
        stick.destroy();
        cancelHold.destroy();
        cancelDeckHold.destroy?.();
        cancelDeckHold();
      });
    } finally {
      globalThis.document = prevDoc;
    }
  }

  // 3. player.mjs source wires else if (deck) to composeDeckCancelHold without gating on virtualStick.
  const playerSrc = readFileSync(new URL("../player/player.mjs", import.meta.url), "utf8");
  assert.match(playerSrc, /else if \(deck\)\s*\{\s*cancelHold = composeDeckCancelHold\(cancelDeckHold, virtualStick, arcadeControls\);/);
  assert.doesNotMatch(playerSrc, /else if \(deck && virtualStick\)/);
});

test("oracle: composeDeckCancelHold.destroy destroys arcadeControls with zero listener leaks and isolates exceptions in cancel and destroy", () => {
  // 1. Real installDefaultHold + createVirtualStick + installArcade("bricks"): destroy() cleans all window/document listeners and DOM.
  {
    const winTracked = new Map();
    const docTracked = new Map();
    const trackTarget = (map) => {
      const target = new EventTarget();
      return Object.assign(target, {
        addEventListener(type, fn, opts) {
          if (!map.has(type)) map.set(type, new Set());
          const entry = { fn };
          map.get(type).add(entry);
          if (opts?.signal) {
            if (opts.signal.aborted) map.get(type).delete(entry);
            else opts.signal.addEventListener("abort", () => map.get(type).delete(entry), { once: true });
          }
          EventTarget.prototype.addEventListener.call(target, type, fn, opts);
        },
        removeEventListener(type, fn, opts) {
          const set = map.get(type);
          if (set) for (const entry of [...set]) if (entry.fn === fn) set.delete(entry);
          EventTarget.prototype.removeEventListener.call(target, type, fn, opts);
        },
      });
    };
    const countAll = map => [...map.values()].reduce((n, s) => n + s.size, 0);
    const timers = new Set();
    const win = Object.assign(trackTarget(winTracked), {
      setTimeout(fn) { const id = Symbol(); timers.add(id); return id; },
      clearTimeout(id) { timers.delete(id); },
      setInterval(fn) { const id = Symbol(); timers.add(id); return id; },
      clearInterval(id) { timers.delete(id); },
    });
    const makeNode = tag => {
      const classes = new Set();
      const attrs = new Map();
      const node = Object.assign(new EventTarget(), {
        tagName: tag.toUpperCase(),
        dataset: {},
        style: { setProperty() {}, removeProperty() {} },
        children: [],
        isConnected: true,
        parentNode: null,
        ownerDocument: null,
        get className() { return [...classes].join(" "); },
        set className(v) { classes.clear(); for (const c of String(v ?? "").split(/\s+/).filter(Boolean)) classes.add(c); },
        classList: {
          add(...cs) { for (const c of cs) classes.add(c); },
          remove(...cs) { for (const c of cs) classes.delete(c); },
          contains: c => classes.has(c),
        },
        setAttribute(k, v) { attrs.set(k, String(v)); },
        getAttribute(k) { return attrs.get(k) ?? null; },
        append(...kids) { for (const k of kids) { k.parentNode = node; k.isConnected = true; node.children.push(k); } },
        prepend(...kids) { for (const k of [...kids].reverse()) { k.parentNode = node; k.isConnected = true; node.children.unshift(k); } },
        remove() {
          node.isConnected = false;
          if (node.parentNode) node.parentNode.children = node.parentNode.children.filter(c => c !== node);
          node.parentNode = null;
        },
        querySelectorAll() { return []; },
        setPointerCapture() {},
        releasePointerCapture() {},
        getBoundingClientRect: () => ({ left: 0, top: 0, width: 100, height: 100 }),
      });
      return node;
    };
    const body = makeNode("body");
    const doc = Object.assign(trackTarget(docTracked), {
      defaultView: win,
      hidden: false,
      body,
      createElement(tag) { const n = makeNode(tag); n.ownerDocument = doc; return n; },
      querySelector() { return null; },
    });
    body.ownerDocument = doc;
    const prevDoc = globalThis.document;
    globalThis.document = doc;
    try {
      const surface = doc.createElement("div");
      const pad = doc.createElement("div");
      pad.classList.add("default-deck");
      const stickHost = doc.createElement("div");
      body.append(surface, pad, stickHost);

      const cancelDeckHold = installDefaultHold(pad, () => {}, () => true, { mode: "hold" });
      const stick = createVirtualStick({ container: stickHost, mode: "4way" });
      const arcade = installArcade({
        id: "bricks",
        surface,
        pad,
        encode: k => k,
        send() {},
        begin: () => true,
        active: () => true,
      });
      assert.ok(arcade, "installArcade('bricks') mounts arcade controls");
      assert.ok(countAll(winTracked) > 0, "arcade/stick/deck attach window listeners");
      assert.ok(countAll(docTracked) > 0, "arcade/stick/deck attach document listeners");

      const cancelHold = composeDeckCancelHold(cancelDeckHold, stick, arcade);
      cancelHold.destroy();

      assert.equal(countAll(winTracked), 0, "composeDeckCancelHold.destroy() must leak 0 window listeners from arcadeControls/stick/deck");
      assert.equal(countAll(docTracked), 0, "composeDeckCancelHold.destroy() must leak 0 document listeners from arcadeControls/stick/deck");
      assert.equal(timers.size, 0, "composeDeckCancelHold.destroy() must leave 0 active timers");
      assert.equal(pad.children.some(c => c.classList.contains("arcade-stick-bar")), false, "arcade-stick-bar must be removed on destroy");

      // Idempotent double destroy matching player.mjs controls() rebuild sequence
      assert.doesNotThrow(() => {
        cancelHold.destroy();
        arcade.destroy();
        stick.destroy();
        cancelDeckHold.destroy();
      });
    } finally {
      globalThis.document = prevDoc;
    }
  }

  // 2. Exception isolation: throwing callbacks in cancel() and destroy() never abort remaining cleanups or throw out.
  {
    const calls = [];
    const deck = Object.assign(
      () => { calls.push("deck.cancel"); throw new Error("boom deck cancel"); },
      { destroy: () => { calls.push("deck.destroy"); throw new Error("boom deck destroy"); } },
    );
    const stick = {
      reset: () => { calls.push("stick.reset"); throw new Error("boom stick reset"); },
      destroy: () => { calls.push("stick.destroy"); throw new Error("boom stick destroy"); },
    };
    const arcade = {
      cancel: () => { calls.push("arcade.cancel"); throw new Error("boom arcade cancel"); },
      destroy: () => { calls.push("arcade.destroy"); throw new Error("boom arcade destroy"); },
    };

    const cancelHold = composeDeckCancelHold(deck, stick, arcade);
    assert.doesNotThrow(() => cancelHold(), "cancelHold() must isolate exceptions from all three controls");
    assert.deepEqual(calls, ["arcade.cancel", "deck.cancel", "stick.reset"]);

    calls.length = 0;
    assert.doesNotThrow(() => cancelHold.destroy(), "cancelHold.destroy() must isolate exceptions from all three controls");
    assert.deepEqual(calls, ["arcade.destroy", "deck.destroy", "stick.destroy"]);
  }
});

test("oracle: createTranscript bounds negative/zero/NaN limits and createTerminal isolates drag by pointerId & clears on lostpointercapture/blur", () => {
  const trNeg = createTranscript(-1);
  for (let i = 0; i < 5; i++) trNeg.command(`c${i}`);
  assert.equal(trNeg.size, 5);

  const trZero = createTranscript(0);
  trZero.command("x");
  assert.equal(trZero.size, 0);

  const trNaN = createTranscript(NaN);
  for (let i = 0; i < 1020; i++) trNaN.command(`k${i}`);
  assert.equal(trNaN.size, 1000);

  const dom = createFakeDom();
  const prevDoc = globalThis.document;
  const prevWin = globalThis.window;
  globalThis.document = dom.doc;
  globalThis.window = dom.win;
  try {
    const term = createTerminal({ send: () => {}, view: () => "" });
    term.toggle(true);
    term.panel.style.left = "100px";
    term.panel.style.top = "100px";
    term.panel.getBoundingClientRect = () => {
      const left = parseFloat(term.panel.style.left) || 0;
      const top = parseFloat(term.panel.style.top) || 0;
      return { left, top, width: 320, height: 220, right: left + 320, bottom: top + 220 };
    };
    const bar = term.panel.children[0];
    bar.dispatchEvent(Object.assign(new Event("pointerdown", { bubbles: true }), { pointerId: 1, button: 0, clientX: 120, clientY: 120 }));
    bar.dispatchEvent(Object.assign(new Event("pointermove", { bubbles: true }), { pointerId: 2, clientX: 500, clientY: 300 }));
    assert.equal(term.panel.style.left, "100px");
    bar.dispatchEvent(Object.assign(new Event("pointerup", { bubbles: true }), { pointerId: 2, clientX: 500, clientY: 300 }));
    bar.dispatchEvent(Object.assign(new Event("pointermove", { bubbles: true }), { pointerId: 1, clientX: 150, clientY: 140 }));
    assert.equal(term.panel.style.left, "130px");
    bar.dispatchEvent(Object.assign(new Event("lostpointercapture", { bubbles: true }), { pointerId: 1 }));
    bar.dispatchEvent(Object.assign(new Event("pointermove", { bubbles: true }), { pointerId: 1, clientX: 300, clientY: 300 }));
    assert.equal(term.panel.style.left, "130px");

    bar.dispatchEvent(Object.assign(new Event("pointerdown", { bubbles: true }), { pointerId: 3, button: 0, clientX: 150, clientY: 140 }));
    dom.win.dispatchEvent(new Event("blur"));
    bar.dispatchEvent(Object.assign(new Event("pointermove", { bubbles: true }), { pointerId: 3, clientX: 350, clientY: 350 }));
    assert.equal(term.panel.style.left, "130px");
    term.destroy();
  } finally {
    globalThis.document = prevDoc;
    globalThis.window = prevWin;
  }
});

test("oracle: M2 F8 declaredActions picks up spaced bracket keys, hit/tap phrases, key:verb lines, and hint/inventory", () => {
  const text = "[R] Rotate\nTap X to dash\nF: fire\nQ = quit\nCheck inventory or hint.";
  const actions = declaredActions(text);
  assert.deepEqual(actions, [
    ["r", "Rotate"],
    ["x", "Dash"],
    ["f", "Fire"],
    ["q", "Quit"],
    ["inventory", "Inventory"],
    ["hint", "Hint"],
  ]);
});




