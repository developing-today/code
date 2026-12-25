import assert from "node:assert/strict";
import { test } from "node:test";

function makeTarget() {
  const listeners = new Map();
  return {
    addEventListener(type, fn, opts) {
      if (!listeners.has(type)) listeners.set(type, new Set());
      const set = listeners.get(type);
      const entry = { fn };
      set.add(entry);
      if (opts?.signal) {
        if (opts.signal.aborted) set.delete(entry);
        else opts.signal.addEventListener("abort", () => set.delete(entry), { once: true });
      }
    },
    removeEventListener(type, fn) {
      const set = listeners.get(type);
      if (!set) return;
      for (const entry of [...set]) if (entry.fn === fn) set.delete(entry);
    },
    dispatchEvent(ev) {
      const set = listeners.get(ev.type);
      if (set) for (const entry of [...set]) entry.fn(ev);
      return true;
    },
  };
}

function makeElement(tag, id = "", docRef = null) {
  const target = makeTarget();
  const classes = new Set();
  const attrs = new Map();
  let rect = { left: 0, top: 0, width: 100, height: 100 };
  const ctx = new Proxy(
    {
      createLinearGradient: () => ({ addColorStop() {} }),
    },
    { get: (o, k) => o[k] ?? (() => {}) },
  );
  const el = {
    ...target,
    tagName: tag.toUpperCase(),
    id,
    textContent: "",
    hidden: false,
    open: false,
    width: 800,
    height: 600,
    dataset: {},
    style: { setProperty() {}, removeProperty() {} },
    children: [],
    childNodes: [],
    parentNode: null,
    get ownerDocument() { return docRef(); },
    get isConnected() { return true; },
    get className() { return [...classes].join(" "); },
    set className(v) {
      classes.clear();
      for (const c of String(v ?? "").split(/\s+/).filter(Boolean)) classes.add(c);
    },
    classList: {
      add(...cs) { for (const c of cs) classes.add(c); },
      remove(...cs) { for (const c of cs) classes.delete(c); },
      toggle(c, force) {
        const on = force === undefined ? !classes.has(c) : Boolean(force);
        if (on) classes.add(c); else classes.delete(c);
        return on;
      },
      contains: c => classes.has(c),
    },
    setAttribute(k, v) { attrs.set(k, String(v)); },
    getAttribute(k) { return attrs.get(k) ?? null; },
    removeAttribute(k) { attrs.delete(k); },
    append(...kids) {
      for (const k of kids) {
        k.parentNode = el;
        el.children.push(k);
        el.childNodes.push(k);
      }
    },
    remove() {
      if (!el.parentNode) return;
      el.parentNode.children = el.parentNode.children.filter(c => c !== el);
      el.parentNode.childNodes = el.parentNode.childNodes.filter(c => c !== el);
      el.parentNode = null;
    },
    showModal() { el.open = true; },
    close() { el.open = false; },
    getBoundingClientRect() { return rect; },
    setBoundingClientRect(r) { rect = r; },
    setPointerCapture() {
      throw Object.assign(new Error("Synthetic pointer capture failure"), { name: "InvalidStateError" });
    },
    releasePointerCapture() {},
    getContext() { return ctx; },
  };
  return el;
}

test("oracle: live/races/race.mjs cleans up uncaptured pointers on window pointerup/pointercancel and pauses cleanly on pagehide/blur/visibilitychange", async t => {
  const winTarget = makeTarget();
  const docTarget = makeTarget();
  let doc;
  const docRef = () => doc;

  const elements = new Map();
  const reg = (sel, tag, id = "") => {
    const el = makeElement(tag, id, docRef);
    elements.set(sel, el);
    return el;
  };

  const canvas = reg("canvas", "canvas", "");
  const dialog = reg("main dialog", "dialog", "");
  const goBtn = reg("#go", "button", "go");
  reg("#retry", "button", "retry");
  reg("#pause", "button", "pause");
  reg("#best", "p", "best");
  reg("h1", "h1", "");
  reg("#brief", "p", "brief");
  reg("#name", "strong", "name");
  reg("#stage", "small", "stage");
  reg("#speed", "b", "speed");
  reg("#time", "b", "time");
  reg("#progress", "b", "progress");
  reg("i", "i", "");
  reg("output", "output", "");
  reg("#links", "div", "links");
  const steerHost = reg("#steer-stick", "div", "steer-stick");
  const leftBtn = reg("#left", "button", "left");
  const rightBtn = reg("#right", "button", "right");
  const brakeBtn = reg("#brake", "button", "brake");
  const actionBtn = reg("#action", "button", "action");
  const navButtons = [leftBtn, rightBtn, brakeBtn, actionBtn];

  let nextFrame = null;
  let now = 1000;
  const win = {
    ...winTarget,
    setTimeout(fn) { return setTimeout(fn, 0); },
    clearTimeout(id) { clearTimeout(id); },
  };

  doc = {
    ...docTarget,
    title: "",
    hidden: false,
    defaultView: win,
    createElement: tag => makeElement(tag, "", docRef),
    querySelector: sel => elements.get(sel) ?? null,
    querySelectorAll: sel => (sel.includes("nav button") ? navButtons : []),
  };

  const saved = [
    ["document", Object.getOwnPropertyDescriptor(globalThis, "document")],
    ["window", Object.getOwnPropertyDescriptor(globalThis, "window")],
    ["location", Object.getOwnPropertyDescriptor(globalThis, "location")],
    ["localStorage", Object.getOwnPropertyDescriptor(globalThis, "localStorage")],
    ["innerWidth", Object.getOwnPropertyDescriptor(globalThis, "innerWidth")],
    ["innerHeight", Object.getOwnPropertyDescriptor(globalThis, "innerHeight")],
    ["devicePixelRatio", Object.getOwnPropertyDescriptor(globalThis, "devicePixelRatio")],
    ["addEventListener", Object.getOwnPropertyDescriptor(globalThis, "addEventListener")],
    ["removeEventListener", Object.getOwnPropertyDescriptor(globalThis, "removeEventListener")],
    ["requestAnimationFrame", Object.getOwnPropertyDescriptor(globalThis, "requestAnimationFrame")],
  ];

  const storage = new Map();
  Object.defineProperty(globalThis, "document", { value: doc, configurable: true });
  Object.defineProperty(globalThis, "window", { value: win, configurable: true });
  Object.defineProperty(globalThis, "location", { value: new URL("https://id.test/try/live/races/?game=summit-circuit"), configurable: true });
  Object.defineProperty(globalThis, "localStorage", {
    value: { getItem: k => storage.get(k) ?? null, setItem: (k, v) => storage.set(k, String(v)) },
    configurable: true,
  });
  Object.defineProperty(globalThis, "innerWidth", { value: 900, configurable: true });
  Object.defineProperty(globalThis, "innerHeight", { value: 600, configurable: true });
  Object.defineProperty(globalThis, "devicePixelRatio", { value: 1, configurable: true });
  Object.defineProperty(globalThis, "addEventListener", { value: win.addEventListener.bind(win), configurable: true });
  Object.defineProperty(globalThis, "removeEventListener", { value: win.removeEventListener.bind(win), configurable: true });
  Object.defineProperty(globalThis, "requestAnimationFrame", { value: cb => { nextFrame = cb; return 1; }, configurable: true });

  t.after(() => {
    for (const [k, d] of saved) {
      if (d) Object.defineProperty(globalThis, k, d);
      else delete globalThis[k];
    }
  });

  await import("../live/races/race.mjs");

  const stepFrame = (dtMs = 34) => {
    now += dtMs;
    const cb = nextFrame;
    nextFrame = null;
    assert.ok(typeof cb === "function", "RAF callback scheduled");
    cb(now);
  };

  // Start the race
  assert.equal(dialog.open, true);
  goBtn.onclick();
  assert.equal(dialog.open, false);

  // 1. Throwing setPointerCapture on brake/left/right/action + off-element window pointerup/pointercancel
  brakeBtn.onpointerdown({ pointerId: 101, clientX: 50, clientY: 50, preventDefault() {} });
  leftBtn.onpointerdown({ pointerId: 102, clientX: 20, clientY: 50, preventDefault() {} });
  stepFrame();
  assert.equal(brakeBtn.classList.contains("down"), true, "brake button must engage on pointerdown even if setPointerCapture throws");
  assert.equal(leftBtn.classList.contains("down"), true, "left button must engage on pointerdown even if setPointerCapture throws");

  // Release off-element via global window pointerup (brake) and pointercancel (left) WITHOUT firing el.onpointerup
  win.dispatchEvent({ type: "pointerup", pointerId: 101 });
  win.dispatchEvent({ type: "pointercancel", pointerId: 102 });
  stepFrame();
  assert.equal(brakeBtn.classList.contains("down"), false, "window pointerup must clear uncaptured brake pointer");
  assert.equal(leftBtn.classList.contains("down"), false, "window pointercancel must clear uncaptured left pointer");

  // 2. pagehide pauses active race, clears held nav pointers, and resets analog virtual stick
  const stickEl = steerHost.children[0];
  assert.ok(stickEl, "analog steer virtual stick mounted");
  stickEl.setBoundingClientRect({ left: 0, top: 0, width: 100, height: 100 });
  stickEl.dispatchEvent({ type: "pointerdown", button: 0, isPrimary: true, pointerId: 103, clientX: 90, clientY: 50, preventDefault() {} });
  rightBtn.onpointerdown({ pointerId: 104, clientX: 80, clientY: 50, preventDefault() {} });
  stepFrame();
  assert.equal(rightBtn.classList.contains("down"), true);
  assert.equal(stickEl.dataset.held, "", "virtual stick must set data-held attribute while held");

  win.dispatchEvent({ type: "pagehide" });
  assert.equal(dialog.open, true, "pagehide must pause active race");
  assert.equal(rightBtn.classList.contains("down"), false, "pagehide must clear .down on nav buttons");
  assert.equal(stickEl.dataset.held, undefined, "pagehide must reset virtual stick");

  // Resume and verify stale pointer is not stuck
  goBtn.onclick();
  assert.equal(dialog.open, false);
  stepFrame();
  assert.equal(rightBtn.classList.contains("down"), false, "resuming after pagehide must not retain stale right hold");

  // 3. visibilitychange(hidden) pauses and clears active pointers cleanly
  actionBtn.onpointerdown({ pointerId: 105, clientX: 90, clientY: 50, preventDefault() {} });
  stepFrame();
  assert.equal(actionBtn.classList.contains("down"), true);
  doc.hidden = true;
  doc.dispatchEvent({ type: "visibilitychange" });
  doc.hidden = false;
  assert.equal(dialog.open, true, "visibilitychange(hidden) must pause active race");
  assert.equal(actionBtn.classList.contains("down"), false, "visibilitychange(hidden) must clear .down");

  // 4. blur pauses and clears active pointers cleanly
  goBtn.onclick();
  brakeBtn.onpointerdown({ pointerId: 107, clientX: 50, clientY: 50, preventDefault() {} });
  stepFrame();
  assert.equal(brakeBtn.classList.contains("down"), true);
  win.dispatchEvent({ type: "blur" });
  assert.equal(dialog.open, true, "blur must pause active race");
  assert.equal(brakeBtn.classList.contains("down"), false, "blur must clear .down");

  // 5. Canvas drag also releases via window pointerup when capture throws
  goBtn.onclick();
  canvas.onpointerdown({ pointerId: 106, clientX: 100, clientY: 100, preventDefault() {} });
  win.dispatchEvent({ type: "pointerup", pointerId: 106 });
  stepFrame();
  assert.equal(dialog.open, false);

  // 6. Secondary (button: 2) and middle (button: 1) mouse buttons must NOT engage brake/left/right/action/canvas
  for (const btn of [brakeBtn, leftBtn, rightBtn, actionBtn]) {
    btn.onpointerdown({ button: 2, pointerId: 201, clientX: 50, clientY: 50, preventDefault() {} });
    btn.onpointerdown({ button: 1, pointerId: 202, clientX: 50, clientY: 50, preventDefault() {} });
  }
  canvas.onpointerdown({ button: 2, pointerId: 203, clientX: 100, clientY: 100, preventDefault() {} });
  canvas.onpointerdown({ button: 1, pointerId: 204, clientX: 100, clientY: 100, preventDefault() {} });
  stepFrame();
  for (const btn of [brakeBtn, leftBtn, rightBtn, actionBtn]) {
    assert.equal(btn.classList.contains("down"), false, `non-primary click must not engage #${btn.id}`);
  }

  // 7. Non-finite clientX on canvas pointerdown or pointermove must never corrupt race physics with NaN
  const speedEl = elements.get("#speed");
  const progressEl = elements.get("#progress");
  canvas.onpointerdown({ button: 0, pointerId: 205, clientX: Number.NaN, clientY: 100, preventDefault() {} });
  canvas.onpointermove({ pointerId: 205, clientX: Number.POSITIVE_INFINITY, clientY: 100 });
  stepFrame();
  assert.ok(!speedEl.textContent.includes("NaN"), `non-finite pointerdown clientX must not produce NaN speed (got ${speedEl.textContent})`);
  assert.ok(!progressEl.textContent.includes("NaN"), `non-finite pointerdown clientX must not produce NaN progress (got ${progressEl.textContent})`);
  win.dispatchEvent({ type: "pointerup", pointerId: 205 });

  canvas.onpointerdown({ button: 0, pointerId: 206, clientX: 100, clientY: 100, preventDefault() {} });
  canvas.onpointermove({ pointerId: 206, clientX: Number.NaN, clientY: 100 });
  stepFrame();
  assert.ok(!speedEl.textContent.includes("NaN"), `non-finite pointermove clientX must not produce NaN speed (got ${speedEl.textContent})`);
  assert.ok(!progressEl.textContent.includes("NaN"), `non-finite pointermove clientX must not produce NaN progress (got ${progressEl.textContent})`);
  win.dispatchEvent({ type: "pointerup", pointerId: 206 });
});
