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

test("oracle: quantizeStick handles finite float overflow, diagonalRatio <= 0 cardinals, and null options", () => {
  assert.doesNotThrow(() => quantizeStick(10, 0, 100, null));
  const nullOpts = quantizeStick(50, 0, 50, null);
  assert.equal(nullOpts.sector, "e");
  assert.deepEqual(nullOpts.keys, ["e"]);

  const overflowCases = [
    { dx: 1e300, dy: 0, r: 1e-20, expected4: "e", expected8: "e", expectedX: "e", expectedY: null },
    { dx: -1e300, dy: 0, r: 1e-20, expected4: "w", expected8: "w", expectedX: "w", expectedY: null },
    { dx: 0, dy: -1e300, r: 1e-20, expected4: "n", expected8: "n", expectedX: null, expectedY: "n" },
    { dx: 0, dy: 1e300, r: 1e-20, expected4: "s", expected8: "s", expectedX: null, expectedY: "s" },
    { dx: Number.MAX_VALUE, dy: Number.MAX_VALUE, r: 1, expected4: "e", expected8: "se", expectedX: "e", expectedY: "s" },
  ];
  for (const c of overflowCases) {
    for (const mode of ["4way", "8way", "2way-x", "2way-y", "analog"]) {
      const out = quantizeStick(c.dx, c.dy, c.r, { mode });
      assert.ok(Number.isFinite(out.x), `x finite for ${mode}`);
      assert.ok(Number.isFinite(out.y), `y finite for ${mode}`);
      assert.ok(Number.isFinite(out.magnitude), `magnitude finite for ${mode}`);
      assert.equal(Object.is(out.x, -0), false, `no -0 x for ${mode}`);
      assert.equal(Object.is(out.y, -0), false, `no -0 y for ${mode}`);
      assert.ok(Math.hypot(out.x, out.y) <= 1 + 1e-9, `unit disc for ${mode}`);
      assert.ok(out.magnitude >= 0 && out.magnitude <= 1 + 1e-9, `magnitude in [0,1] for ${mode}`);
      if (mode === "4way") assert.equal(out.sector, c.expected4);
      if (mode === "8way") assert.equal(out.sector, c.expected8);
      if (mode === "2way-x") assert.equal(out.sector, c.expectedX);
      if (mode === "2way-y") assert.equal(out.sector, c.expectedY);
      if (mode === "analog") {
        assert.equal(out.sector, null);
        assert.deepEqual(out.keys, []);
        assert.ok(Math.abs(Math.hypot(out.x, out.y) - 1) < 1e-9, "analog overflow lies on unit circle");
      }
    }
  }

  // 8way with diagonalRatio <= 0 must keep pure cardinal inputs strictly cardinal.
  const cardinals = [
    [100, 0, 100, "e"],
    [-100, 0, 100, "w"],
    [0, -100, 100, "n"],
    [0, 100, 100, "s"],
    [0, -1e300, 1e-20, "n"],
    [1e300, 0, 1e-20, "e"],
  ];
  for (const diagonalRatio of [0, -1]) {
    for (const [dx, dy, r, expected] of cardinals) {
      const out = quantizeStick(dx, dy, r, { mode: "8way", diagonalRatio });
      assert.equal(out.sector, expected, `cardinal (${dx},${dy}) with diagonalRatio=${diagonalRatio}`);
      assert.deepEqual(out.keys, [expected]);
    }
    const diag = quantizeStick(100, 1, 100, { mode: "8way", diagonalRatio });
    assert.equal(diag.sector, "se");
    assert.deepEqual(diag.keys, ["s", "e"]);
  }
});

test("oracle: createVirtualStick normalizes omitted pointerId to 0 across move and end", () => {
  const { doc, win, makeNode } = makeFakeDom();
  const container = makeNode("div");
  const sectors = [];
  const stick = createVirtualStick({
    container,
    mode: "4way",
    onChange: st => sectors.push(st.sector),
  });

  // Omit pointerId on down, move, and up
  stick.element.dispatch("pointerdown", { button: 0, clientX: 215, clientY: 260 });
  assert.equal(stick.element.dataset.held, "");
  assert.equal(sectors.at(-1), "e");

  // Unrelated pointerId 2 must be ignored
  stick.element.dispatch("pointermove", { pointerId: 2, clientX: 105, clientY: 260 });
  assert.equal(sectors.at(-1), "e");

  // Omitted pointerId on move updates sector
  stick.element.dispatch("pointermove", { clientX: 160, clientY: 205 });
  assert.equal(sectors.at(-1), "n");

  // Omitted pointerId on pointerup releases cleanly
  stick.element.dispatch("pointerup", {});
  assert.equal("held" in stick.element.dataset, false);
  assert.equal(sectors.at(-1), null);
  assert.equal(win.listenerCount(), 0);
  assert.equal(doc.listenerCount(), 0);
  assert.equal(win.pendingTimers(), 0);

  stick.destroy();
});

test("oracle: createVirtualStick aborts applyState when onChange synchronously calls reset()", () => {
  const { doc, win, makeNode } = makeFakeDom();
  const container = makeNode("div");
  const changes = [];
  const steps = [];
  const stick = createVirtualStick({
    container,
    mode: "4way",
    repeatMs: 60,
    initialDelayMs: 100,
    onChange(st) {
      changes.push(st.sector);
      if (st.sector !== null) stick.reset();
    },
    onStep(sector) {
      steps.push(sector);
    },
  });

  stick.element.dispatch("pointerdown", { pointerId: 1, button: 0, clientX: 215, clientY: 260 });
  assert.deepEqual(changes, ["e", null]);
  assert.deepEqual(steps, [], "onChange->reset() must suppress onStep");
  assert.equal(win.pendingTimers(), 0, "onChange->reset() must leave zero active timers");
  assert.equal("held" in stick.element.dataset, false, "neutral held state preserved");
  assert.equal(stick.element.childNodes[0].style.transform, "", "knob reset to neutral");
  assert.equal(win.listenerCount(), 0, "global listeners detached");
  assert.equal(doc.listenerCount(), 0, "document listeners detached");

  win.advance(500);
  assert.deepEqual(steps, [], "advancing clock after onChange->reset() emits zero steps");
  assert.equal(win.pendingTimers(), 0);
  stick.destroy();
});

test("oracle: createVirtualStick aborts applyState with zero leaks when onChange synchronously calls destroy()", () => {
  const { doc, win, makeNode } = makeFakeDom();
  const container = makeNode("div");
  const changes = [];
  const steps = [];
  const stick = createVirtualStick({
    container,
    mode: "4way",
    repeatMs: 60,
    initialDelayMs: 100,
    onChange(st) {
      changes.push(st.sector);
      if (st.sector !== null) stick.destroy();
    },
    onStep(sector) {
      steps.push(sector);
    },
  });

  stick.element.dispatch("pointerdown", { pointerId: 1, button: 0, clientX: 215, clientY: 260 });
  assert.deepEqual(changes, ["e", null]);
  assert.deepEqual(steps, [], "onChange->destroy() must suppress onStep");
  assert.equal(win.pendingTimers(), 0, "onChange->destroy() must leave zero active timers");
  assert.equal(win.listenerCount(), 0, "zero leaked window listeners");
  assert.equal(doc.listenerCount(), 0, "zero leaked document listeners");
  assert.equal(stick.element.listenerCount(), 0, "zero leaked element listeners");

  win.advance(500);
  assert.deepEqual(steps, []);
  assert.equal(win.pendingTimers(), 0);
});

test("oracle: createVirtualStick aborts onStep and clears timers when onChange flips active() to false", () => {
  const { win, makeNode } = makeFakeDom();
  const container = makeNode("div");
  let enabled = true;
  const steps = [];
  const stick = createVirtualStick({
    container,
    mode: "4way",
    repeatMs: 60,
    initialDelayMs: 100,
    active: () => enabled,
    onChange(st) {
      if (st.sector === "e") enabled = false;
    },
    onStep(sector) {
      steps.push(sector);
    },
  });

  // Case 1: initial pointerdown flips active() -> false inside onChange
  stick.element.dispatch("pointerdown", { pointerId: 1, button: 0, clientX: 215, clientY: 260 });
  assert.deepEqual(steps, [], "onChange flipping active() to false must prevent onStep");
  assert.equal(win.pendingTimers(), 0, "onChange flipping active() to false must leave zero active timers");
  win.advance(500);
  assert.deepEqual(steps, []);
  assert.equal(win.pendingTimers(), 0);
  stick.reset();

  // Case 2: active repeat on "n", then pointermove to "e" flips active() -> false inside onChange
  enabled = true;
  stick.element.dispatch("pointerdown", { pointerId: 2, button: 0, clientX: 160, clientY: 205 });
  assert.deepEqual(steps, ["n"]);
  assert.equal(win.pendingTimers(), 1);
  stick.element.dispatch("pointermove", { pointerId: 2, clientX: 215, clientY: 260 });
  assert.deepEqual(steps, ["n"], "new sector step suppressed when active() flipped false");
  assert.equal(win.pendingTimers(), 0, "prior repeat timer cancelled immediately");
  win.advance(500);
  assert.deepEqual(steps, ["n"]);
  stick.destroy();
});

test("oracle: createVirtualStick schedules zero zombie repeat timers when onStep calls reset(), destroy(), or disables active()", () => {
  // (a) onStep calls reset() on initial step
  {
    const { doc, win, makeNode } = makeFakeDom();
    const container = makeNode("div");
    const steps = [];
    const stick = createVirtualStick({
      container,
      mode: "4way",
      repeatMs: 60,
      initialDelayMs: 100,
      onStep(sector) {
        steps.push(sector);
        stick.reset();
      },
    });
    stick.element.dispatch("pointerdown", { pointerId: 1, button: 0, clientX: 215, clientY: 260 });
    assert.deepEqual(steps, ["e"]);
    assert.equal(win.pendingTimers(), 0, "onStep->reset() must schedule zero repeat timers");
    assert.equal(win.listenerCount(), 0);
    assert.equal(doc.listenerCount(), 0);
    win.advance(500);
    assert.deepEqual(steps, ["e"]);
    stick.destroy();
  }

  // (b) onStep calls destroy() on initial step
  {
    const { doc, win, makeNode } = makeFakeDom();
    const container = makeNode("div");
    const steps = [];
    const stick = createVirtualStick({
      container,
      mode: "4way",
      repeatMs: 60,
      initialDelayMs: 100,
      onStep(sector) {
        steps.push(sector);
        stick.destroy();
      },
    });
    stick.element.dispatch("pointerdown", { pointerId: 1, button: 0, clientX: 215, clientY: 260 });
    assert.deepEqual(steps, ["e"]);
    assert.equal(win.pendingTimers(), 0, "onStep->destroy() must schedule zero repeat timers");
    assert.equal(win.listenerCount(), 0);
    assert.equal(doc.listenerCount(), 0);
    assert.equal(stick.element.listenerCount(), 0);
    win.advance(500);
    assert.deepEqual(steps, ["e"]);
  }

  // (c) onStep calls reset() during a repeat tick
  {
    const { win, makeNode } = makeFakeDom();
    const container = makeNode("div");
    const steps = [];
    const stick = createVirtualStick({
      container,
      mode: "4way",
      repeatMs: 60,
      initialDelayMs: 100,
      onStep(sector) {
        steps.push(sector);
        if (steps.length === 2) stick.reset();
      },
    });
    stick.element.dispatch("pointerdown", { pointerId: 1, button: 0, clientX: 215, clientY: 260 });
    assert.deepEqual(steps, ["e"]);
    assert.equal(win.pendingTimers(), 1);
    win.advance(100);
    assert.deepEqual(steps, ["e", "e"]);
    assert.equal(win.pendingTimers(), 0, "repeat onStep->reset() must not schedule next tick");
    win.advance(500);
    assert.deepEqual(steps, ["e", "e"]);
    stick.destroy();
  }

  // (d) onStep flips active() to false on initial step
  {
    const { win, makeNode } = makeFakeDom();
    const container = makeNode("div");
    let enabled = true;
    const steps = [];
    const stick = createVirtualStick({
      container,
      mode: "4way",
      repeatMs: 60,
      initialDelayMs: 100,
      active: () => enabled,
      onStep(sector) {
        steps.push(sector);
        enabled = false;
      },
    });
    stick.element.dispatch("pointerdown", { pointerId: 1, button: 0, clientX: 215, clientY: 260 });
    assert.deepEqual(steps, ["e"]);
    assert.equal(win.pendingTimers(), 0, "onStep flipping active() to false must not schedule repeat timer");
    win.advance(500);
    assert.deepEqual(steps, ["e"]);
    stick.destroy();
  }
});

