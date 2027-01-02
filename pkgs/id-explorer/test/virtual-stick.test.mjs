import test from "node:test";
import assert from "node:assert/strict";
import {
  PAD_STYLE_KEY,
  getPadStyle,
  setPadStyle,
  STICK_REPEAT_KEY,
  DEFAULT_STICK_REPEAT,
  getStickRepeatConfig,
  setStickRepeatConfig,
  normalizeStickRepeatConfig,
  computeRepeatMs,
  createStickConfigControls,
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
  assert.equal(getPadStyle(storage, "dpad"), "dpad");
  assert.equal(setPadStyle("dpad", storage), "dpad");
  assert.equal(getPadStyle(storage), "dpad");
  assert.equal(backing.get(PAD_STYLE_KEY), "dpad");
  assert.equal(setPadStyle("invalid", storage), "stick");
  assert.equal(getPadStyle(storage, "dpad"), "stick");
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

test("oracle: createVirtualStick performs full neutral reset and resumes cleanly when onChange flips active() to false", () => {
  const { doc, win, makeNode } = makeFakeDom();
  const container = makeNode("div");
  let enabled = true;
  const changes = [];
  const steps = [];
  const stick = createVirtualStick({
    container,
    mode: "4way",
    repeatMs: 60,
    initialDelayMs: 100,
    active: () => enabled,
    onChange(st) {
      changes.push(st.sector);
      if (st.sector === "e") enabled = false;
    },
    onStep(sector) {
      steps.push(sector);
    },
  });

  // Case 1: initial pointerdown flips active() -> false inside onChange
  stick.element.dispatch("pointerdown", { pointerId: 1, button: 0, clientX: 215, clientY: 260 });
  assert.deepEqual(steps, [], "onChange flipping active() to false must prevent onStep");
  assert.deepEqual(changes, ["e", null], "full reset emits neutral onChange(zeroState)");
  assert.equal("held" in stick.element.dataset, false, "data-held cleared on full reset");
  assert.equal(stick.element.childNodes[0].style.transform, "", "knob centered on full reset");
  assert.equal(win.listenerCount(), 0, "window listeners detached on full reset");
  assert.equal(doc.listenerCount(), 0, "document listeners detached on full reset");
  assert.equal(win.pendingTimers(), 0, "onChange flipping active() to false must leave zero active timers");
  win.advance(500);
  assert.deepEqual(steps, []);
  assert.equal(win.pendingTimers(), 0);

  // Case 2: active repeat on "n", then pointermove to "e" flips active() -> false inside onChange
  enabled = true;
  changes.length = 0;
  stick.element.dispatch("pointerdown", { pointerId: 2, button: 0, clientX: 160, clientY: 205 });
  assert.deepEqual(steps, ["n"]);
  assert.equal(win.pendingTimers(), 1);
  stick.element.dispatch("pointermove", { pointerId: 2, clientX: 215, clientY: 260 });
  assert.deepEqual(steps, ["n"], "new sector step suppressed when active() flipped false");
  assert.equal(changes.at(-1), null, "neutral onChange emitted when active() flipped false");
  assert.equal("held" in stick.element.dataset, false, "data-held cleared after active() flipped false");
  assert.equal(stick.element.childNodes[0].style.transform, "", "knob reset to neutral");
  assert.equal(win.listenerCount(), 0, "zero window listeners after active() flipped false");
  assert.equal(doc.listenerCount(), 0, "zero document listeners after active() flipped false");
  assert.equal(win.pendingTimers(), 0, "prior repeat timer cancelled immediately");
  win.advance(500);
  assert.deepEqual(steps, ["n"]);

  // Case 3: re-enabling active() resumes cleanly on the exact same prior sector ("n") without deadlock
  enabled = true;
  stick.element.dispatch("pointerdown", { pointerId: 3, button: 0, clientX: 160, clientY: 205 });
  assert.deepEqual(steps, ["n", "n"], "re-enabling active() fires onStep on same sector");
  win.advance(100);
  assert.deepEqual(steps, ["n", "n", "n"], "re-enabling active() resumes repeat cadence");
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

  // (d) onStep flips active() to false on initial step -> full neutral reset & clean resumption
  {
    const { doc, win, makeNode } = makeFakeDom();
    const container = makeNode("div");
    let enabled = true;
    const changes = [];
    const steps = [];
    const stick = createVirtualStick({
      container,
      mode: "4way",
      repeatMs: 60,
      initialDelayMs: 100,
      active: () => enabled,
      onChange(st) {
        changes.push(st.sector);
      },
      onStep(sector) {
        steps.push(sector);
        enabled = false;
      },
    });
    stick.element.dispatch("pointerdown", { pointerId: 1, button: 0, clientX: 215, clientY: 260 });
    assert.deepEqual(steps, ["e"]);
    assert.deepEqual(changes, ["e", null], "full reset emits neutral onChange");
    assert.equal("held" in stick.element.dataset, false);
    assert.equal(stick.element.childNodes[0].style.transform, "");
    assert.equal(win.listenerCount(), 0);
    assert.equal(doc.listenerCount(), 0);
    assert.equal(win.pendingTimers(), 0, "onStep flipping active() to false must not schedule repeat timer");
    win.advance(500);
    assert.deepEqual(steps, ["e"]);

    enabled = true;
    stick.element.dispatch("pointerdown", { pointerId: 2, button: 0, clientX: 215, clientY: 260 });
    assert.deepEqual(steps, ["e", "e"], "clean resumption on same sector after re-enabling active()");
    stick.destroy();
  }

  // (e) onStep flips active() to false during repeat tick -> full neutral reset & clean resumption
  {
    const { doc, win, makeNode } = makeFakeDom();
    const container = makeNode("div");
    let enabled = true;
    const changes = [];
    const steps = [];
    const stick = createVirtualStick({
      container,
      mode: "4way",
      repeatMs: 60,
      initialDelayMs: 100,
      active: () => enabled,
      onChange(st) {
        changes.push(st.sector);
      },
      onStep(sector) {
        steps.push(sector);
        if (steps.length === 2) enabled = false;
      },
    });
    stick.element.dispatch("pointerdown", { pointerId: 1, button: 0, clientX: 215, clientY: 260 });
    win.advance(100);
    assert.deepEqual(steps, ["e", "e"]);
    assert.equal(changes.at(-1), null, "repeat tick disabling active() triggers full neutral reset");
    assert.equal("held" in stick.element.dataset, false);
    assert.equal(stick.element.childNodes[0].style.transform, "");
    assert.equal(win.listenerCount(), 0);
    assert.equal(doc.listenerCount(), 0);
    assert.equal(win.pendingTimers(), 0);
    win.advance(500);
    assert.deepEqual(steps, ["e", "e"]);

    enabled = true;
    stick.element.dispatch("pointerdown", { pointerId: 2, button: 0, clientX: 215, clientY: 260 });
    assert.deepEqual(steps, ["e", "e", "e"]);
    stick.destroy();
  }
});

test("oracle: createVirtualStick handles re-entrant pointermove inside onChange/onStep and preserves intra-sector repeat cadence", () => {
  // Reproducer A: sector "e" -> "s" dispatched synchronously inside onChange
  {
    const { win, makeNode } = makeFakeDom();
    const container = makeNode("div");
    let moved = false;
    const steps = [];
    const stick = createVirtualStick({
      container,
      mode: "4way",
      repeatMs: 50,
      initialDelayMs: 100,
      onChange(st) {
        if (!moved && st.sector === "e") {
          moved = true;
          stick.element.dispatch("pointermove", { pointerId: 1, clientX: 160, clientY: 315 }); // "s"
        }
      },
      onStep(sector, st) {
        steps.push({ sector, stateSector: st.sector });
      },
    });
    stick.element.dispatch("pointerdown", { pointerId: 1, button: 0, clientX: 215, clientY: 260 }); // "e"
    win.advance(100);
    win.advance(50);
    assert.deepEqual(steps, [
      { sector: "s", stateSector: "s" },
      { sector: "s", stateSector: "s" },
      { sector: "s", stateSector: "s" },
    ]);
    stick.destroy();
  }

  // Reproducer B: sector "e" -> neutral center dispatched synchronously inside onChange
  {
    const { win, makeNode } = makeFakeDom();
    const container = makeNode("div");
    let moved = false;
    const steps = [];
    const stick = createVirtualStick({
      container,
      mode: "4way",
      repeatMs: 50,
      initialDelayMs: 100,
      onChange(st) {
        if (!moved && st.sector === "e") {
          moved = true;
          stick.element.dispatch("pointermove", { pointerId: 1, clientX: 160, clientY: 260 }); // neutral
        }
      },
      onStep(sector, st) {
        steps.push({ sector, stateSector: st.sector, mag: st.magnitude });
      },
    });
    stick.element.dispatch("pointerdown", { pointerId: 1, button: 0, clientX: 215, clientY: 260 });
    assert.equal(win.pendingTimers(), 0, "re-entrant move to neutral arms zero zombie timers");
    win.advance(300);
    assert.deepEqual(steps, []);
    stick.destroy();
  }

  // Reproducer C: repeat-tick onStep("e") dispatches pointermove to "s" -> preserves "s" initialDelayMs
  {
    const { win, makeNode } = makeFakeDom();
    const container = makeNode("div");
    let redirected = false;
    const steps = [];
    const stick = createVirtualStick({
      container,
      mode: "4way",
      repeatMs: 60,
      initialDelayMs: 200,
      onStep(sector, st) {
        steps.push({ sector, stateSector: st.sector });
        if (!redirected && steps.length === 2) {
          redirected = true;
          stick.element.dispatch("pointermove", { pointerId: 1, clientX: 160, clientY: 315 }); // "s"
        }
      },
    });
    stick.element.dispatch("pointerdown", { pointerId: 1, button: 0, clientX: 215, clientY: 260 }); // "e"
    win.advance(200); // fires repeat "e" -> redirects to "s" (initial step "s")
    assert.deepEqual(steps, [
      { sector: "e", stateSector: "e" },
      { sector: "e", stateSector: "e" },
      { sector: "s", stateSector: "s" },
    ]);
    // After 100ms (< initialDelayMs 200ms), "s" must NOT have repeated early at 60ms!
    win.advance(100);
    assert.equal(steps.length, 3, "new sector initialDelayMs must not be clobbered to repeatMs");
    win.advance(100); // now 200ms since "s" started -> first repeat of "s" fires
    assert.deepEqual(steps.at(-1), { sector: "s", stateSector: "s" });
    assert.equal(steps.length, 4);
    stick.destroy();
  }

  // Intra-sector analog movement keeps repeat cadence intact without cancelling timer
  {
    const { win, makeNode } = makeFakeDom();
    const container = makeNode("div");
    const steps = [];
    const stick = createVirtualStick({
      container,
      mode: "4way",
      repeatMs: 60,
      initialDelayMs: 200,
      onStep(sector, st) {
        steps.push({ sector, mag: st.magnitude });
      },
    });
    stick.element.dispatch("pointerdown", { pointerId: 1, button: 0, clientX: 195, clientY: 260 }); // "e" partial
    assert.equal(steps.length, 1);
    win.advance(100);
    stick.element.dispatch("pointermove", { pointerId: 1, clientX: 220, clientY: 260 }); // still "e", full deflection
    assert.equal(steps.length, 1, "intra-sector move does not emit duplicate initial step");
    win.advance(100); // total 200ms since pointerdown -> repeat fires on schedule with updated state
    assert.equal(steps.length, 2, "intra-sector analog move preserves repeat timer cadence");
    assert.equal(steps[1].sector, "e");
    assert.equal(steps[1].mag, 1);
    stick.destroy();
  }
});

test("oracle: createVirtualStick stops previous repeat timer if onChange throws during sector change", () => {
  const { win, makeNode } = makeFakeDom();
  const container = makeNode("div");
  const steps = [];
  const stick = createVirtualStick({
    container,
    mode: "4way",
    repeatMs: 50,
    initialDelayMs: 100,
    onChange(st) {
      if (st.sector === "e") throw new Error("boom");
    },
    onStep(sector, st) {
      steps.push({ sector, stateSector: st.sector });
    },
  });

  stick.element.dispatch("pointerdown", { pointerId: 1, button: 0, clientX: 160, clientY: 205 }); // "n"
  assert.deepEqual(steps, [{ sector: "n", stateSector: "n" }]);
  assert.equal(win.pendingTimers(), 1);

  assert.throws(
    () => stick.element.dispatch("pointermove", { pointerId: 1, clientX: 215, clientY: 260 }),
    /boom/,
  );
  assert.equal(win.pendingTimers(), 0, "prior sector repeat timer stopped before throwing onChange");
  win.advance(300);
  assert.deepEqual(steps, [{ sector: "n", stateSector: "n" }], "zero mismatched repeat ticks after throwing onChange");

  // Moving back to "n" still steps cleanly because lastSector was cleared
  stick.element.dispatch("pointermove", { pointerId: 1, clientX: 160, clientY: 205 });
  assert.deepEqual(steps, [
    { sector: "n", stateSector: "n" },
    { sector: "n", stateSector: "n" },
  ]);
  stick.destroy();
});

test("oracle: createVirtualStick.destroy() cleans up element listeners and DOM node even if onChange(zeroState) throws", () => {
  const { doc, win, makeNode } = makeFakeDom();
  const container = makeNode("div");
  let failTeardown = false;
  const stick = createVirtualStick({
    container,
    mode: "4way",
    repeatMs: 50,
    initialDelayMs: 100,
    onChange(st) {
      if (failTeardown && st.sector === null) throw new Error("teardown boom");
    },
    onStep() {},
  });

  stick.element.dispatch("pointerdown", { pointerId: 1, button: 0, clientX: 215, clientY: 260 });
  assert.equal(win.pendingTimers(), 1);
  assert.ok(win.listenerCount() > 0);
  assert.equal(stick.element.listenerCount(), 7);

  failTeardown = true;
  assert.throws(() => stick.destroy(), /teardown boom/);
  assert.equal(stick.element.listenerCount(), 0, "all 7 element listeners removed in destroy finally");
  assert.equal(container.childNodes.length, 0, "element removed from container in destroy finally");
  assert.equal(stick.element.isConnected, false, "element disconnected in destroy finally");
  assert.equal(win.listenerCount(), 0, "global window listeners cleaned up before throwing onChange");
  assert.equal(doc.listenerCount(), 0, "document listeners cleaned up before throwing onChange");
  assert.equal(win.pendingTimers(), 0, "repeat timers cleared before throwing onChange");
  assert.equal("held" in stick.element.dataset, false, "data-held cleared before throwing onChange");

  // Repeat destroy() is a safe no-op
  assert.doesNotThrow(() => stick.destroy());
});

test("oracle: quantizeStick returns exact neutral zeroState at exact deadzone boundary across all 5 modes", () => {
  const cases = [
    ["4way", 22, 0, 100, 0.22],
    ["4way", -22, 0, 100, 0.22],
    ["4way", 0, 22, 100, 0.22],
    ["4way", 0, -22, 100, 0.22],
    ["8way", 22, 0, 100, 0.22],
    ["8way", -22, 0, 100, 0.22],
    ["2way-x", 22, 0, 100, 0.22],
    ["2way-x", -22, 0, 100, 0.22],
    ["2way-y", 0, 22, 100, 0.22],
    ["2way-y", 0, -22, 100, 0.22],
    ["analog", 22, 0, 100, 0.22],
    ["analog", 0, -22, 100, 0.22],
  ];
  for (const [mode, dx, dy, radius, deadzone] of cases) {
    const out = quantizeStick(dx, dy, radius, { mode, deadzone });
    assert.deepEqual(
      out,
      { x: 0, y: 0, magnitude: 0, sector: null, keys: [] },
      `exact deadzone boundary must be neutral for ${mode} (${dx},${dy})`,
    );
  }
});

test("oracle: createVirtualStick survives throwing repeatMs and initialDelayMs getters with fallback cadence", () => {
  const { win, makeNode } = makeFakeDom();
  const container = makeNode("div");
  const steps = [];
  const stick = createVirtualStick({
    container,
    mode: "4way",
    repeatMs: () => { throw new Error("repeatMs getter failed"); },
    initialDelayMs: () => { throw new Error("initialDelayMs getter failed"); },
    onStep(sector) {
      steps.push(sector);
    },
  });

  assert.doesNotThrow(() => {
    stick.element.dispatch("pointerdown", { pointerId: 1, button: 0, clientX: 215, clientY: 260 });
  });
  assert.deepEqual(steps, ["e"]);
  assert.equal(win.pendingTimers(), 1, "fallback initialDelayMs (240ms) armed");
  win.advance(240);
  assert.deepEqual(steps, ["e", "e"]);
  win.advance(140);
  assert.deepEqual(steps, ["e", "e", "e"]);

  stick.destroy();
  assert.equal(win.pendingTimers(), 0);
  assert.equal(win.listenerCount(), 0);
});

test("oracle: re-entrant same-sector pointermove inside initial onStep preserves repeat timer while sector-change/neutral/reset/destroy invalidate cleanly", () => {
  // (a) Same-sector pointermove inside initial onStep keeps repeat scheduling intact
  {
    const { win, makeNode } = makeFakeDom();
    const container = makeNode("div");
    let reentered = false;
    const steps = [];
    const stick = createVirtualStick({
      container,
      mode: "4way",
      repeatMs: 60,
      initialDelayMs: 120,
      onStep(sector, st) {
        steps.push({ sector, x: st.x });
        if (!reentered) {
          reentered = true;
          // Still sector "e", slightly further right (215 -> 220)
          stick.element.dispatch("pointermove", { pointerId: 1, clientX: 220, clientY: 260 });
        }
      },
    });
    stick.element.dispatch("pointerdown", { pointerId: 1, button: 0, clientX: 215, clientY: 260 });
    assert.equal(steps.length, 1);
    assert.equal(win.pendingTimers(), 1, "same-sector pointermove in initial onStep must arm repeat timer");
    win.advance(120);
    assert.equal(steps.length, 2, "first repeat fires at initialDelayMs");
    assert.equal(steps[1].sector, "e");
    assert.equal(steps[1].x, 1, "repeat sees updated intra-sector coordinates");
    win.advance(60);
    assert.equal(steps.length, 3, "subsequent repeat fires at repeatMs");
    stick.destroy();
    assert.equal(win.pendingTimers(), 0);
  }

  // (b) Different-sector pointermove inside initial onStep hands off cleanly to new sector's initialDelayMs
  {
    const { win, makeNode } = makeFakeDom();
    const container = makeNode("div");
    let redirected = false;
    const steps = [];
    const stick = createVirtualStick({
      container,
      mode: "4way",
      repeatMs: 60,
      initialDelayMs: 200,
      onStep(sector) {
        steps.push(sector);
        if (!redirected) {
          redirected = true;
          stick.element.dispatch("pointermove", { pointerId: 1, clientX: 160, clientY: 315 }); // "s"
        }
      },
    });
    stick.element.dispatch("pointerdown", { pointerId: 1, button: 0, clientX: 215, clientY: 260 }); // "e"
    assert.deepEqual(steps, ["e", "s"]);
    assert.equal(win.pendingTimers(), 1, "exactly one repeat timer for new sector");
    win.advance(199);
    assert.deepEqual(steps, ["e", "s"]);
    win.advance(1);
    assert.deepEqual(steps, ["e", "s", "s"]);
    stick.destroy();
    assert.equal(win.pendingTimers(), 0);
  }

  // (c) Neutral pointermove inside initial onStep cancels repeat scheduling
  {
    const { win, makeNode } = makeFakeDom();
    const container = makeNode("div");
    let recentered = false;
    const steps = [];
    const stick = createVirtualStick({
      container,
      mode: "4way",
      repeatMs: 60,
      initialDelayMs: 120,
      onStep(sector) {
        steps.push(sector);
        if (!recentered) {
          recentered = true;
          stick.element.dispatch("pointermove", { pointerId: 1, clientX: 160, clientY: 260 }); // neutral
        }
      },
    });
    stick.element.dispatch("pointerdown", { pointerId: 1, button: 0, clientX: 215, clientY: 260 });
    assert.deepEqual(steps, ["e"]);
    assert.equal(win.pendingTimers(), 0, "neutral pointermove in initial onStep must not arm repeat timer");
    win.advance(500);
    assert.deepEqual(steps, ["e"]);
    stick.destroy();
  }

  // (d) reset() + synchronous same-sector pointerdown inside initial onStep leaves only the inner timer
  {
    const { win, makeNode } = makeFakeDom();
    const container = makeNode("div");
    let restarted = false;
    const steps = [];
    const stick = createVirtualStick({
      container,
      mode: "4way",
      repeatMs: 60,
      initialDelayMs: 120,
      onStep(sector) {
        steps.push(sector);
        if (!restarted) {
          restarted = true;
          stick.reset();
          stick.element.dispatch("pointerdown", { pointerId: 2, button: 0, clientX: 215, clientY: 260 });
        }
      },
    });
    stick.element.dispatch("pointerdown", { pointerId: 1, button: 0, clientX: 215, clientY: 260 });
    assert.deepEqual(steps, ["e", "e"]);
    assert.equal(win.pendingTimers(), 1, "restarted gesture owns single timer (outer did not overwrite)");
    stick.destroy();
    assert.equal(win.pendingTimers(), 0, "destroy leaves zero orphaned timers");
  }
});

test("oracle: scheduleRepeat leaks zero timers when repeatMs/initialDelayMs getters call destroy(), reset(), reset()+pointerdown, or disable active()", () => {
  // (a) repeatMs() calls stick.destroy()
  {
    const { doc, win, makeNode } = makeFakeDom();
    const container = makeNode("div");
    let initCalled = false;
    let stick;
    stick = createVirtualStick({
      container,
      mode: "4way",
      repeatMs: () => { stick.destroy(); return 50; },
      initialDelayMs: () => { initCalled = true; return 100; },
      onStep() {},
    });
    stick.element.dispatch("pointerdown", { pointerId: 1, button: 0, clientX: 215, clientY: 260 });
    assert.equal(initCalled, false, "destroyed stick does not invoke initialDelayMs getter");
    assert.equal(win.pendingTimers(), 0, "destroyed stick arms zero timers");
    assert.equal(win.listenerCount(), 0);
    assert.equal(doc.listenerCount(), 0);
    assert.equal(stick.element.listenerCount(), 0);
  }

  // (b) initialDelayMs() calls stick.reset()
  {
    const { doc, win, makeNode } = makeFakeDom();
    const container = makeNode("div");
    let stick;
    stick = createVirtualStick({
      container,
      mode: "4way",
      repeatMs: 50,
      initialDelayMs: () => { stick.reset(); return 100; },
      onStep() {},
    });
    stick.element.dispatch("pointerdown", { pointerId: 1, button: 0, clientX: 215, clientY: 260 });
    assert.equal(win.pendingTimers(), 0, "reset inside initialDelayMs arms zero timers");
    assert.equal(win.listenerCount(), 0);
    assert.equal(doc.listenerCount(), 0);
    stick.destroy();
  }

  // (c) initialDelayMs() calls stick.reset() + starts new pointerdown -> zero orphaned timer handles
  {
    const { win, makeNode } = makeFakeDom();
    const container = makeNode("div");
    let hijacked = false;
    const steps = [];
    let stick;
    stick = createVirtualStick({
      container,
      mode: "4way",
      repeatMs: 50,
      initialDelayMs: () => {
        if (!hijacked) {
          hijacked = true;
          stick.reset();
          stick.element.dispatch("pointerdown", { pointerId: 2, button: 0, clientX: 160, clientY: 315 }); // "s"
        }
        return 100;
      },
      onStep(sector) {
        steps.push(sector);
      },
    });
    stick.element.dispatch("pointerdown", { pointerId: 1, button: 0, clientX: 215, clientY: 260 }); // "e"
    assert.deepEqual(steps, ["e", "s"]);
    assert.equal(win.pendingTimers(), 1, "outer scheduleRepeat must not overwrite inner timer handle");
    win.advance(100);
    assert.deepEqual(steps, ["e", "s", "s"], "inner gesture repeats cleanly");
    stick.destroy();
    assert.equal(win.pendingTimers(), 0, "destroy clears all timers with zero orphans");
  }

  // (d) repeatMs() calls stick.reset() + starts new pointerdown -> zero orphaned timer handles
  {
    const { win, makeNode } = makeFakeDom();
    const container = makeNode("div");
    let hijacked = false;
    const steps = [];
    let stick;
    stick = createVirtualStick({
      container,
      mode: "4way",
      repeatMs: () => {
        if (!hijacked) {
          hijacked = true;
          stick.reset();
          stick.element.dispatch("pointerdown", { pointerId: 2, button: 0, clientX: 160, clientY: 205 }); // "n"
        }
        return 50;
      },
      initialDelayMs: 100,
      onStep(sector) {
        steps.push(sector);
      },
    });
    stick.element.dispatch("pointerdown", { pointerId: 1, button: 0, clientX: 215, clientY: 260 });
    assert.deepEqual(steps, ["e", "n"]);
    assert.equal(win.pendingTimers(), 1);
    stick.destroy();
    assert.equal(win.pendingTimers(), 0);
  }

  // (e) repeatMs() flips active() to false without calling reset() -> full neutral reset, zero timers
  {
    const { doc, win, makeNode } = makeFakeDom();
    const container = makeNode("div");
    let enabled = true;
    const changes = [];
    const stick = createVirtualStick({
      container,
      mode: "4way",
      active: () => enabled,
      repeatMs: () => { enabled = false; return 50; },
      initialDelayMs: 100,
      onChange: st => changes.push(st.sector),
      onStep() {},
    });
    stick.element.dispatch("pointerdown", { pointerId: 1, button: 0, clientX: 215, clientY: 260 });
    assert.equal(changes.at(-1), null, "active()=false in repeatMs triggers full neutral reset");
    assert.equal("held" in stick.element.dataset, false);
    assert.equal(win.pendingTimers(), 0);
    assert.equal(win.listenerCount(), 0);
    assert.equal(doc.listenerCount(), 0);
    stick.destroy();
  }

  // (f) initialDelayMs() flips active() to false without calling reset() -> full neutral reset, zero timers
  {
    const { doc, win, makeNode } = makeFakeDom();
    const container = makeNode("div");
    let enabled = true;
    const changes = [];
    const stick = createVirtualStick({
      container,
      mode: "4way",
      active: () => enabled,
      repeatMs: 50,
      initialDelayMs: () => { enabled = false; return 100; },
      onChange: st => changes.push(st.sector),
      onStep() {},
    });
    stick.element.dispatch("pointerdown", { pointerId: 1, button: 0, clientX: 215, clientY: 260 });
    assert.equal(changes.at(-1), null, "active()=false in initialDelayMs triggers full neutral reset");
    assert.equal("held" in stick.element.dataset, false);
    assert.equal(win.pendingTimers(), 0);
    assert.equal(win.listenerCount(), 0);
    assert.equal(doc.listenerCount(), 0);
    stick.destroy();
  }
});

test("oracle: bubbling element pointermove does not replay stale event onto win after reset() + synchronous same-pointerId pointerdown", () => {
  const { win, makeNode } = makeFakeDom();
  const container = makeNode("div");
  const sectors = [];
  let restarted = false;

  const dispatchBubbling = (target, type, eventObj) => {
    const e = { type, preventDefault() {}, ...eventObj };
    const elSet = target._listeners.get(type);
    if (elSet) for (const entry of [...elSet]) entry.fn(e);
    const winSet = win._listeners.get(type);
    if (winSet) for (const entry of [...winSet]) entry.fn(e);
  };

  const stick = createVirtualStick({
    container,
    mode: "4way",
    onChange(st) {
      sectors.push(st.sector);
      if (!restarted && st.sector === "e") {
        restarted = true;
        stick.reset();
        // Synchronously start a brand-new gesture with the SAME pointerId (1) pointing north ("n")
        stick.element.dispatch("pointerdown", { pointerId: 1, button: 0, clientX: 160, clientY: 205 });
      }
    },
  });

  // Start gesture at south ("s")
  stick.element.dispatch("pointerdown", { pointerId: 1, button: 0, clientX: 160, clientY: 315 });
  assert.equal(sectors.at(-1), "s");

  // Dispatch a single bubbling pointermove to east ("e"); onChange resets & restarts north ("n") with pointerId 1.
  // When the exact same event object bubbles to win, lastEvent deduplication must ignore it.
  dispatchBubbling(stick.element, "pointermove", { pointerId: 1, clientX: 215, clientY: 260 });
  assert.deepEqual(sectors, ["s", "e", null, "n"], "stale bubbling pointermove must not overwrite new gesture");

  // Subsequent distinct pointermove to west ("w") works normally
  dispatchBubbling(stick.element, "pointermove", { pointerId: 1, clientX: 105, clientY: 260 });
  assert.equal(sectors.at(-1), "w");

  stick.destroy();
  assert.equal(win.listenerCount(), 0);
});

test("oracle: canRun()/active() re-entrancy leaks zero timers, zero pointer captures, zero duplicate steps, and preserves initialDelayMs", () => {
  // (a) active() calling stick.destroy() while returning true at scheduleRepeat -> 0 pending timers
  {
    const { doc, win, makeNode } = makeFakeDom();
    const container = makeNode("div");
    let calls = 0;
    let stick;
    stick = createVirtualStick({
      container,
      mode: "4way",
      repeatMs: 50,
      initialDelayMs: 100,
      active() {
        if (++calls === 7) stick.destroy();
        return true;
      },
      onStep() {},
    });
    stick.element.dispatch("pointerdown", { pointerId: 1, button: 0, clientX: 220, clientY: 260 });
    assert.equal(win.pendingTimers(), 0, "destroyed stick during scheduleRepeat active() arms 0 timers");
    assert.equal(win.listenerCount(), 0);
    assert.equal(doc.listenerCount(), 0);
    assert.equal(stick.element.listenerCount(), 0);
  }

  // (b) active() calling stick.reset() + pointerdown(2) while returning true at scheduleRepeat -> 1 timer before destroy, 0 after
  {
    const { win, makeNode } = makeFakeDom();
    const container = makeNode("div");
    let calls = 0;
    const steps = [];
    let stick;
    stick = createVirtualStick({
      container,
      mode: "4way",
      repeatMs: 50,
      initialDelayMs: 100,
      active() {
        if (++calls === 7) {
          stick.reset();
          stick.element.dispatch("pointerdown", { pointerId: 2, button: 0, clientX: 160, clientY: 320 }); // "s"
        }
        return true;
      },
      onStep(sector) {
        steps.push(sector);
      },
    });
    stick.element.dispatch("pointerdown", { pointerId: 1, button: 0, clientX: 220, clientY: 260 }); // "e"
    assert.deepEqual(steps, ["e", "s"]);
    assert.equal(win.pendingTimers(), 1, "outer scheduleRepeat must not arm second timer or overwrite gesture 2 timer");
    stick.destroy();
    assert.equal(win.pendingTimers(), 0, "destroy leaves 0 orphaned timers");
  }

  // (c) active() calling pointerdown(2) inside onPointerDown(1) -> zero leaked pointer captures after destroy()
  {
    const { win, makeNode } = makeFakeDom();
    const container = makeNode("div");
    const captures = new Set();
    let did = false;
    let stick;
    stick = createVirtualStick({
      container,
      mode: "4way",
      active() {
        if (!did) {
          did = true;
          stick.element.dispatch("pointerdown", { pointerId: 2, button: 0, clientX: 160, clientY: 320 });
        }
        return true;
      },
    });
    stick.element.setPointerCapture = pid => { captures.add(pid); };
    stick.element.releasePointerCapture = pid => { captures.delete(pid); };
    stick.element.dispatch("pointerdown", { pointerId: 1, button: 0, clientX: 220, clientY: 260 });
    assert.deepEqual([...captures], [2], "outer onPointerDown(1) must not capture pointer 1 over gesture 2");
    stick.destroy();
    assert.equal(captures.size, 0, "zero leaked pointer captures after destroy()");
    assert.equal(win.listenerCount(), 0);
  }

  // (d1) active() calling reset() + pointerdown(2) inside repeat timer callback (pre-onStep) -> zero duplicate onStep and intact initialDelayMs
  {
    const { win, makeNode } = makeFakeDom();
    const container = makeNode("div");
    let hijacked = false;
    let armed = false;
    const steps = [];
    let stick;
    stick = createVirtualStick({
      container,
      mode: "4way",
      repeatMs: 50,
      initialDelayMs: 500,
      active() {
        if (armed && !hijacked) {
          hijacked = true;
          stick.reset();
          stick.element.dispatch("pointerdown", { pointerId: 2, button: 0, clientX: 160, clientY: 320 }); // "s"
        }
        return true;
      },
      onStep(sector) {
        steps.push(sector);
      },
    });
    stick.element.dispatch("pointerdown", { pointerId: 1, button: 0, clientX: 220, clientY: 260 }); // "e"
    assert.deepEqual(steps, ["e"]);
    armed = true;
    win.advance(500); // fires timer callback; pre-onStep active() resets & starts gesture 2 ("s")
    assert.deepEqual(steps, ["e", "s"], "pre-onStep re-entrant restart must not emit duplicate onStep('s')");
    assert.equal(win.pendingTimers(), 1);
    win.advance(200); // < 500ms initialDelayMs for gesture 2
    assert.deepEqual(steps, ["e", "s"], "gesture 2 initialDelayMs (500ms) remains intact");
    win.advance(300); // reaches 500ms for gesture 2
    assert.deepEqual(steps, ["e", "s", "s"], "gesture 2 repeats cleanly at initialDelayMs");
    stick.destroy();
    assert.equal(win.pendingTimers(), 0);
  }

  // (d2) active() calling reset() + pointerdown(2) inside repeat timer callback (post-onStep) -> intact initialDelayMs for gesture 2
  {
    const { win, makeNode } = makeFakeDom();
    const container = makeNode("div");
    let armPostStep = false;
    let hijacked = false;
    const steps = [];
    let stick;
    stick = createVirtualStick({
      container,
      mode: "4way",
      repeatMs: 50,
      initialDelayMs: 500,
      active() {
        if (armPostStep && !hijacked) {
          hijacked = true;
          stick.reset();
          stick.element.dispatch("pointerdown", { pointerId: 2, button: 0, clientX: 160, clientY: 320 }); // "s"
        }
        return true;
      },
      onStep(sector) {
        steps.push(sector);
        if (steps.length === 2) armPostStep = true; // right after first repeat tick's onStep("e")
      },
    });
    stick.element.dispatch("pointerdown", { pointerId: 1, button: 0, clientX: 220, clientY: 260 }); // "e"
    assert.deepEqual(steps, ["e"]);
    win.advance(500); // fires repeat "e" -> post-onStep active() resets & starts gesture 2 ("s")
    assert.deepEqual(steps, ["e", "e", "s"]);
    assert.equal(win.pendingTimers(), 1, "post-onStep re-entrant restart keeps single timer for gesture 2");
    win.advance(100); // > 50ms repeatMs, < 500ms initialDelayMs
    assert.deepEqual(steps, ["e", "e", "s"], "post-onStep re-entrant restart must not clobber gesture 2 initialDelayMs with repeatMs");
    win.advance(400); // reaches 500ms initialDelayMs for gesture 2
    assert.deepEqual(steps, ["e", "e", "s", "s"], "gesture 2 repeats cleanly at 500ms");
    stick.destroy();
    assert.equal(win.pendingTimers(), 0);
  }
});

test("oracle: reusing the same pointerup event object across sequential gestures resets Gesture 2 cleanly with zero timers", () => {
  const { win, makeNode } = makeFakeDom();
  const container = makeNode("div");
  const stick = createVirtualStick({
    container,
    mode: "4way",
    repeatMs: 80,
    onStep: () => {},
  });
  const sharedUp = { type: "pointerup", pointerId: 1, clientX: 215, clientY: 260, preventDefault() {} };

  stick.element.dispatch("pointerdown", { pointerId: 1, button: 0, clientX: 215, clientY: 260 });
  for (const entry of [...(stick.element._listeners.get("pointerup") || [])]) entry.fn(sharedUp);
  assert.equal(win.pendingTimers(), 0);

  stick.element.dispatch("pointerdown", { pointerId: 1, button: 0, clientX: 215, clientY: 260 });
  for (const entry of [...(stick.element._listeners.get("pointerup") || [])]) entry.fn(sharedUp);
  assert.equal(win.pendingTimers(), 0, "Gesture 2 must reset cleanly even when pointerup event object is reused");
  assert.equal("held" in stick.element.dataset, false);
  stick.destroy();
});

test("oracle: STICK_REPEAT_KEY config loads defaults, clamps out-of-range values, persists, and survives throwing/corrupt storage", () => {
  const store = new Map();
  const storage = {
    getItem: k => (store.has(k) ? store.get(k) : null),
    setItem: (k, v) => store.set(k, String(v)),
  };
  assert.equal(STICK_REPEAT_KEY, "id.player.stick-repeat.v1");
  assert.deepEqual(getStickRepeatConfig(storage), { ...DEFAULT_STICK_REPEAT });

  const clamped = setStickRepeatConfig(
    { baseMs: 5, initialDelayMs: 9999, edgeBoost: false, edgeThreshold: 0.1, edgeMultiplier: 12 },
    storage,
  );
  assert.deepEqual(clamped, {
    baseMs: 30,
    initialDelayMs: 1000,
    edgeBoost: false,
    edgeThreshold: 0.4,
    edgeMultiplier: 4,
  });
  assert.deepEqual(getStickRepeatConfig(storage), clamped);

  // Corrupt JSON falls back safely to defaults
  store.set(STICK_REPEAT_KEY, "{not json");
  assert.deepEqual(getStickRepeatConfig(storage), { ...DEFAULT_STICK_REPEAT });

  // Throwing storage never throws
  const broken = {
    getItem() { throw new Error("read denied"); },
    setItem() { throw new Error("write denied"); },
  };
  assert.deepEqual(getStickRepeatConfig(broken), { ...DEFAULT_STICK_REPEAT });
  assert.deepEqual(setStickRepeatConfig({ baseMs: 100 }, broken), { ...DEFAULT_STICK_REPEAT, baseMs: 100 });
});

test("oracle: computeRepeatMs scales down at/above edgeThreshold and respects edgeBoost=false and 25ms floor", () => {
  const cfg = { baseMs: 120, initialDelayMs: 240, edgeBoost: true, edgeThreshold: 0.78, edgeMultiplier: 2.0 };
  assert.equal(computeRepeatMs({ magnitude: 0.4 }, cfg), 120, "below threshold keeps baseMs");
  assert.equal(computeRepeatMs({ magnitude: 0.78 }, cfg), 60, "at threshold applies edgeMultiplier");
  assert.equal(computeRepeatMs({ magnitude: 1.0 }, cfg), 60, "above threshold applies edgeMultiplier");
  assert.equal(computeRepeatMs({ magnitude: 1.0 }, { ...cfg, edgeBoost: false }), 120, "edgeBoost=false disables boost");
  assert.equal(computeRepeatMs({ magnitude: 1.0 }, { ...cfg, baseMs: 40, edgeMultiplier: 4 }), 25, "enforces 25ms floor");
});

test("oracle: createVirtualStick passes current.magnitude to repeatMs, updates data-edge/data-speed with hysteresis, and accelerates when pulled to edge", () => {
  const { win, makeNode } = makeFakeDom();
  const container = makeNode("div");
  const seenMagnitudes = [];
  const steps = [];
  const cfg = { baseMs: 120, initialDelayMs: 100, edgeBoost: true, edgeThreshold: 0.75, edgeMultiplier: 2.0 };
  const stick = createVirtualStick({
    container,
    mode: "4way",
    initialDelayMs: cfg.initialDelayMs,
    repeatConfig: cfg,
    repeatMs: state => {
      seenMagnitudes.push(state?.magnitude);
      return computeRepeatMs(state, cfg);
    },
    onStep: sector => steps.push(sector),
  });

  const rect = stick.element.getBoundingClientRect();
  const cx = rect.left + rect.width / 2;
  const cy = rect.top + rect.height / 2;
  const r = rect.width / 2;

  // Pull ~55% of radius from center -> raw 0.55, rescaled ~0.42 (< 0.75 threshold)
  stick.element.dispatch("pointerdown", { pointerId: 1, button: 0, clientX: cx + r * 0.55, clientY: cy });
  assert.equal(stick.element.dataset.edge, "false");
  assert.equal(stick.element.dataset.speed, "Walk");
  assert.equal(steps.length, 1);
  assert.ok(seenMagnitudes.length >= 1 && seenMagnitudes[0] > 0 && seenMagnitudes[0] < 0.75);

  // Pull to full edge -> magnitude 1.0
  win.dispatch("pointermove", { pointerId: 1, clientX: cx + r, clientY: cy });
  assert.equal(stick.element.dataset.edge, "true");
  assert.equal(stick.element.dataset.speed, "Sprint");
  assert.ok(seenMagnitudes.at(-1) >= 0.99);

  // Advance past initialDelay (100ms) -> 2nd step; then 60ms (boosted rate) -> 3rd step
  win.advance(100);
  assert.equal(steps.length, 2);
  win.advance(60);
  assert.equal(steps.length, 3, "edge boost repeats at 60ms instead of 120ms");

  // Slight pullback within hysteresis band (rescaled ~0.68 >= 0.75 - 0.12 = 0.63) stays Fast
  win.dispatch("pointermove", { pointerId: 1, clientX: cx + r * 0.75, clientY: cy });
  assert.equal(stick.element.dataset.edge, "true");
  assert.equal(stick.element.dataset.speed, "Fast");

  // Release clears edge & speed
  win.dispatch("pointerup", { pointerId: 1, clientX: cx + r * 0.75, clientY: cy });
  assert.equal(stick.element.dataset.edge, "false");
  assert.equal("speed" in stick.element.dataset, false);
  stick.destroy();
});

test("oracle: createStickConfigControls toggles popover and persists changes", () => {
  const { doc } = makeFakeDom();
  const store = new Map();
  const storage = {
    getItem: k => (store.has(k) ? store.get(k) : null),
    setItem: (k, v) => store.set(k, String(v)),
  };
  const changes = [];
  const ctrl = createStickConfigControls(doc, { storage, onChange: next => changes.push(next) });
  assert.equal(ctrl.panel.hidden, true);
  ctrl.toggle.dispatch("click", {});
  assert.equal(ctrl.panel.hidden, false);

  const findByField = field => {
    for (const row of ctrl.panel.childNodes) {
      for (const ch of row.childNodes ?? []) {
        if (ch.dataset?.stickField === field) return ch;
      }
    }
    return null;
  };
  const baseInput = findByField("baseMs");
  const delayInput = findByField("initialDelayMs");
  const boostInput = findByField("edgeBoost");
  const resetBtn = ctrl.panel.childNodes.find(ch => ch.className === "stick-config-reset");
  assert.ok(baseInput && delayInput && boostInput && resetBtn);

  // Adjust Repeat rate slider via input event
  baseInput.value = "200";
  baseInput.dispatch("input", {});
  assert.equal(getStickRepeatConfig(storage).baseMs, 200);
  assert.equal(changes.at(-1).baseMs, 200);

  // Adjust Initial delay slider via input event
  delayInput.value = "360";
  delayInput.dispatch("input", {});
  assert.equal(getStickRepeatConfig(storage).initialDelayMs, 360);
  assert.equal(changes.at(-1).initialDelayMs, 360);

  // Toggle Edge boost checkbox via change event
  boostInput.checked = false;
  boostInput.dispatch("change", {});
  assert.equal(getStickRepeatConfig(storage).edgeBoost, false);
  assert.equal(changes.at(-1).edgeBoost, false);

  // Reset button restores defaults via click event
  resetBtn.dispatch("click", {});
  assert.deepEqual(getStickRepeatConfig(storage), DEFAULT_STICK_REPEAT);
  assert.deepEqual(changes.at(-1), DEFAULT_STICK_REPEAT);
  assert.equal(changes.length, 4);

  ctrl.toggle.dispatch("click", {});
  assert.equal(ctrl.panel.hidden, true);
  assert.equal(ctrl.wrap.className, "stick-config-wrap");
});

test("oracle: normalizeStickRepeatConfig falls back to defaults for null and empty string", () => {
  const cfg = normalizeStickRepeatConfig({
    baseMs: null,
    initialDelayMs: "",
    edgeThreshold: null,
    edgeMultiplier: "",
  });
  assert.deepEqual(cfg, DEFAULT_STICK_REPEAT);
});

test("oracle: hysteresis band keeps computeRepeatMs synced with data-edge=true and data-speed=Fast", () => {
  const { win, makeNode } = makeFakeDom();
  const container = makeNode("div");
  const seenRates = [];
  const cfg = {
    baseMs: 120,
    initialDelayMs: 240,
    edgeBoost: true,
    edgeThreshold: 0.78,
    edgeMultiplier: 2,
  };
  const stick = createVirtualStick({
    container,
    mode: "4way",
    deadzone: 0.22,
    repeatConfig: cfg,
    initialDelayMs: () => cfg.initialDelayMs,
    repeatMs: state => {
      const ms = computeRepeatMs(state, cfg);
      seenRates.push({ mag: state.magnitude, edge: state.edge, ms });
      return ms;
    },
    onStep: () => {},
  });
  const rect = stick.element.getBoundingClientRect();
  const cx = rect.left + rect.width / 2;
  const cy = rect.top + rect.height / 2;
  const r = rect.width / 2;

  stick.element.dispatch("pointerdown", { pointerId: 1, button: 0, clientX: cx + r * 0.92, clientY: cy });
  assert.equal(stick.element.dataset.edge, "true");
  assert.equal(seenRates.at(-1).edge, true);
  assert.equal(seenRates.at(-1).ms, 60);

  // Pull back inside hysteresis band [0.66, 0.78): raw=0.78, rescaled=(0.78-0.22)/0.78≈0.718
  win.dispatch("pointermove", { pointerId: 1, clientX: cx + r * 0.78, clientY: cy });
  assert.equal(stick.element.dataset.edge, "true");
  assert.equal(stick.element.dataset.speed, "Fast");
  win.advance(240);
  assert.equal(seenRates.at(-1).edge, true);
  assert.equal(seenRates.at(-1).ms, 60, "hysteresis band must stay at Fast repeat rate (60ms)");

  win.dispatch("pointerup", { pointerId: 1, clientX: cx + r * 0.78, clientY: cy });
  stick.destroy();
});




