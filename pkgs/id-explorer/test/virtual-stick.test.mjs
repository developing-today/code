import test from "node:test";
import assert from "node:assert/strict";
import {
  PAD_STYLE_KEY,
  getPadStyle,
  setPadStyle,
  quantizeStick,
  createVirtualStick,
} from "../player/virtual-stick.mjs";

function makeEventTarget() {
  const listeners = new Map();
  return {
    _listeners: listeners,
    addEventListener(type, fn, opts) {
      if (!listeners.has(type)) listeners.set(type, new Set());
      const set = listeners.get(type);
      const entry = { fn, signal: opts?.signal };
      set.add(entry);
      if (opts?.signal) {
        if (opts.signal.aborted) {
          set.delete(entry);
        } else {
          opts.signal.addEventListener("abort", () => set.delete(entry), { once: true });
        }
      }
    },
    removeEventListener(type, fn) {
      const set = listeners.get(type);
      if (!set) return;
      for (const entry of [...set]) {
        if (entry.fn === fn) set.delete(entry);
      }
    },
    dispatch(type, event = {}) {
      const set = listeners.get(type);
      if (!set) return;
      const e = { type, preventDefault() {}, ...event };
      for (const entry of [...set]) entry.fn(e);
    },
    listenerCount(type) {
      if (type) return listeners.get(type)?.size ?? 0;
      let total = 0;
      for (const set of listeners.values()) total += set.size;
      return total;
    },
  };
}

function makeFakeDom({ throwCapture = false } = {}) {
  let nextTimerId = 1;
  const timers = new Map();
  let now = 0;
  const win = {
    ...makeEventTarget(),
    setTimeout(fn, ms) {
      const id = nextTimerId++;
      timers.set(id, { fn, at: now + Math.max(0, ms) });
      return id;
    },
    clearTimeout(id) {
      timers.delete(id);
    },
    advance(ms) {
      now += ms;
      while (true) {
        let earliest = null;
        for (const [id, t] of timers) {
          if (t.at <= now && (!earliest || t.at < earliest.t.at)) {
            earliest = { id, t };
          }
        }
        if (!earliest) break;
        timers.delete(earliest.id);
        earliest.t.fn();
      }
    },
    pendingTimers() {
      return timers.size;
    },
  };

  function makeNode(tag) {
    const target = makeEventTarget();
    const attrs = new Map();
    const node = {
      ...target,
      tagName: tag.toUpperCase(),
      nodeName: tag.toUpperCase(),
      className: "",
      textContent: "",
      dataset: {},
      style: {},
      childNodes: [],
      parentNode: null,
      isConnected: true,
      ownerDocument: null,
      setAttribute(k, v) {
        attrs.set(k, String(v));
      },
      getAttribute(k) {
        return attrs.has(k) ? attrs.get(k) : null;
      },
      removeAttribute(k) {
        attrs.delete(k);
      },
      append(...kids) {
        for (const k of kids) {
          k.parentNode = node;
          node.childNodes.push(k);
        }
      },
      remove() {
        if (node.parentNode) {
          const i = node.parentNode.childNodes.indexOf(node);
          if (i >= 0) node.parentNode.childNodes.splice(i, 1);
          node.parentNode = null;
        }
        node.isConnected = false;
      },
      getBoundingClientRect() {
        return { left: 100, top: 200, width: 120, height: 120 };
      },
      setPointerCapture(pid) {
        if (throwCapture) throw new Error("NotFoundError");
        node._captured = pid;
      },
      releasePointerCapture(pid) {
        if (node._captured === pid) node._captured = null;
      },
    };
    node.ownerDocument = doc;
    return node;
  }

  const doc = {
    ...makeEventTarget(),
    hidden: false,
    defaultView: win,
    createElement: makeNode,
  };
  return { doc, win, makeNode };
}

test("oracle: PAD_STYLE_KEY, getPadStyle, and setPadStyle persist stick/dpad and survive throwing storage", () => {
  assert.equal(PAD_STYLE_KEY, "id.player.pad-style.v1");
  const backing = new Map();
  const storage = {
    getItem: k => (backing.has(k) ? backing.get(k) : null),
    setItem: (k, v) => backing.set(k, String(v)),
  };
  assert.equal(getPadStyle(storage), "stick");
  assert.equal(setPadStyle("dpad", storage), "dpad");
  assert.equal(getPadStyle(storage), "dpad");
  assert.equal(backing.get(PAD_STYLE_KEY), "dpad");
  assert.equal(setPadStyle("invalid", storage), "stick");
  assert.equal(getPadStyle(storage), "stick");

  const broken = {
    getItem() { throw new Error("blocked"); },
    setItem() { throw new Error("blocked"); },
  };
  assert.equal(getPadStyle(broken), "stick");
  assert.equal(setPadStyle("dpad", broken), "dpad");
});

test("oracle: quantizeStick handles zero, negative, NaN, and Infinity inputs safely without -0", () => {
  const badCases = [
    [0, 0, 50],
    [10, 10, 0],
    [10, 10, -20],
    [NaN, 10, 50],
    [10, Infinity, 50],
    [-Infinity, 0, 50],
    [0, -0, 50],
  ];
  for (const mode of ["4way", "8way", "2way-x", "2way-y", "analog"]) {
    for (const [dx, dy, r] of badCases) {
      const out = quantizeStick(dx, dy, r, { mode });
      assert.equal(out.x, 0);
      assert.equal(out.y, 0);
      assert.equal(Object.is(out.x, -0), false);
      assert.equal(Object.is(out.y, -0), false);
      assert.equal(out.magnitude, 0);
      assert.equal(out.sector, null);
      assert.deepEqual(out.keys, []);
    }
  }
});

test("oracle: quantizeStick 4way, 8way, 2way-x, 2way-y, and analog sector boundaries", () => {
  assert.equal(quantizeStick(50, 0, 50, { mode: "4way" }).sector, "e");
  assert.equal(quantizeStick(-50, 0, 50, { mode: "4way" }).sector, "w");
  assert.equal(quantizeStick(0, -50, 50, { mode: "4way" }).sector, "n");
  assert.equal(quantizeStick(0, 50, 50, { mode: "4way" }).sector, "s");
  assert.deepEqual(quantizeStick(50, 0, 50, { mode: "4way" }).keys, ["e"]);

  assert.equal(quantizeStick(40, -40, 50, { mode: "8way" }).sector, "ne");
  assert.deepEqual(quantizeStick(40, -40, 50, { mode: "8way" }).keys, ["n", "e"]);
  assert.equal(quantizeStick(-40, 40, 50, { mode: "8way" }).sector, "sw");
  assert.deepEqual(quantizeStick(-40, 40, 50, { mode: "8way" }).keys, ["s", "w"]);
  assert.equal(quantizeStick(50, 5, 50, { mode: "8way" }).sector, "e");

  const xOnly = quantizeStick(-50, 40, 50, { mode: "2way-x" });
  assert.equal(xOnly.sector, "w");
  assert.equal(xOnly.y, 0);
  assert.ok(xOnly.x < 0);
  assert.equal(quantizeStick(5, 50, 50, { mode: "2way-x" }).sector, null);

  const yOnly = quantizeStick(40, -50, 50, { mode: "2way-y" });
  assert.equal(yOnly.sector, "n");
  assert.equal(yOnly.x, 0);
  assert.ok(yOnly.y < 0);
  assert.equal(quantizeStick(50, 5, 50, { mode: "2way-y" }).sector, null);

  const analog = quantizeStick(30, 40, 50, { mode: "analog" });
  assert.equal(analog.sector, null);
  assert.deepEqual(analog.keys, []);
  assert.ok(Math.abs(analog.magnitude - 1) < 1e-9);
});

test("PBT oracle: quantizeStick preserves unit-disc clamping, deadzone, and odd symmetry across 200 seeded points", () => {
  let seed = 0x51a7c0de;
  const rand = () => {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
    return (seed / 0x100000000) * 2 - 1;
  };
  for (let i = 0; i < 200; i += 1) {
    const r = 20 + Math.abs(rand()) * 100;
    const dx = rand() * r * 2.5;
    const dy = rand() * r * 2.5;
    for (const mode of ["4way", "8way", "2way-x", "2way-y", "analog"]) {
      const a = quantizeStick(dx, dy, r, { mode });
      const b = quantizeStick(-dx, -dy, r, { mode });
      assert.ok(a.magnitude >= 0 && a.magnitude <= 1 + 1e-12);
      assert.ok(a.x * a.x + a.y * a.y <= 1 + 1e-12);
      assert.equal(Object.is(a.x, -0), false);
      assert.equal(Object.is(a.y, -0), false);
      assert.ok(Math.abs(a.x + b.x) < 1e-12, `x symmetry failed for ${mode}`);
      assert.ok(Math.abs(a.y + b.y) < 1e-12, `y symmetry failed for ${mode}`);
      assert.ok(Math.abs(a.magnitude - b.magnitude) < 1e-12, `mag symmetry failed for ${mode}`);
    }
  }
});

test("oracle: createVirtualStick uses span knob (no <i>), sets aria-hidden, tracks single pointerId, and cleans up all timers/listeners", () => {
  const { doc, win, makeNode } = makeFakeDom();
  const container = makeNode("div");
  const changes = [];
  const steps = [];
  let repeat = 100;

  const stick = createVirtualStick({
    container,
    mode: "4way",
    labels: { n: "▲", w: "◀", s: "▼", e: "▶" },
    repeatMs: () => repeat,
    initialDelayMs: 200,
    onChange: st => changes.push({ ...st }),
    onStep: sector => steps.push(sector),
  });

  assert.equal(stick.element.getAttribute("aria-hidden"), "true");
  assert.ok(stick.element.childNodes.some(n => n.tagName === "SPAN" && n.className === "virtual-stick-knob"));
  assert.equal(stick.element.childNodes.some(n => n.tagName === "I"), false);
  assert.equal(win.listenerCount(), 0, "idle stick must attach zero window listeners");
  assert.equal(doc.listenerCount(), 0, "idle stick must attach zero document listeners");

  // Center is (160, 260) for rect {left:100, top:200, width:120, height:120}
  stick.element.dispatch("pointerdown", { pointerId: 1, button: 0, clientX: 215, clientY: 260 });
  assert.deepEqual(steps, ["e"]);
  assert.equal(changes.at(-1).sector, "e");
  assert.ok(win.listenerCount() > 0, "active drag attaches global safety listeners");

  // Unrelated secondary pointer is ignored by this stick
  stick.element.dispatch("pointermove", { pointerId: 2, clientX: 105, clientY: 260 });
  assert.deepEqual(steps, ["e"]);

  // Repeat fires after initialDelayMs + repeatMs
  win.advance(200);
  assert.deepEqual(steps, ["e", "e"]);
  win.advance(100);
  assert.deepEqual(steps, ["e", "e", "e"]);

  // Live toggle to tap-only (repeatMs = 0) stops repeating after sector change
  repeat = 0;
  stick.element.dispatch("pointermove", { pointerId: 1, clientX: 160, clientY: 205 });
  assert.deepEqual(steps, ["e", "e", "e", "n"]);
  win.advance(500);
  assert.deepEqual(steps, ["e", "e", "e", "n"]);

  // Window blur resets stick and detaches globals
  win.dispatch("blur");
  assert.equal(changes.at(-1).sector, null);
  assert.equal(changes.at(-1).magnitude, 0);
  assert.equal(win.listenerCount(), 0);
  assert.equal(doc.listenerCount(), 0);
  assert.equal(win.pendingTimers(), 0);

  // Destroy removes element and leaves zero leaks
  stick.destroy();
  assert.equal(container.childNodes.length, 0);
  assert.equal(stick.element.listenerCount(), 0);
});

test("oracle: two virtual sticks operate independently under simultaneous multi-touch pointers and survive capture failure", () => {
  const { doc, win, makeNode } = makeFakeDom({ throwCapture: true });
  const c1 = makeNode("div");
  const c2 = makeNode("div");
  const moveSectors = [];
  const fireSectors = [];

  const moveStick = createVirtualStick({
    container: c1,
    mode: "8way",
    onChange: st => moveSectors.push(st.sector),
  });
  const fireStick = createVirtualStick({
    container: c2,
    mode: "8way",
    onChange: st => fireSectors.push(st.sector),
  });

  // Pointer 1 grabs moveStick -> NE; Pointer 2 grabs fireStick -> SW
  moveStick.element.dispatch("pointerdown", { pointerId: 1, button: 0, clientX: 205, clientY: 215 });
  fireStick.element.dispatch("pointerdown", { pointerId: 2, button: 0, clientX: 115, clientY: 305 });
  assert.equal(moveSectors.at(-1), "ne");
  assert.equal(fireSectors.at(-1), "sw");

  // Releasing pointer 1 only resets moveStick, fireStick keeps firing SW
  win.dispatch("pointerup", { pointerId: 1 });
  assert.equal(moveSectors.at(-1), null);
  assert.equal(fireSectors.at(-1), "sw");

  // Visibility hidden resets remaining stick
  doc.hidden = true;
  doc.dispatch("visibilitychange");
  assert.equal(fireSectors.at(-1), null);
  assert.equal(win.listenerCount(), 0);
  assert.equal(doc.listenerCount(), 0);

  moveStick.destroy();
  fireStick.destroy();
});
