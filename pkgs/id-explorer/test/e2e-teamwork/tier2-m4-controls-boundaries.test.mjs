// Tier 2 — Boundary & Corner Cases: Milestone M4 (Buttons & Virtual Joysticks, F17–F21).
// Validates stick deadzone/diagonal/clamping math, degenerate radius/NaN inputs,
// multi-touch pointerId isolation, full interruption lifecycle teardown & zero leaks,
// throwing setPointerCapture, corrupt/throwing localStorage, tap-only invariants,
// backroom Edit D-pad locks, and sprite-studio pixel D-pad clamping.

import test from "node:test";
import assert from "node:assert/strict";

import { isHoldCapable } from "../../player/hold.mjs";

import {
  makeFakeDom,
  makeManualClock,
  makePointerEvent,
  patchGlobal,
  DELETE_GLOBAL,
} from "./helpers/doubles.mjs";
import { loadVirtualStick } from "./helpers/dynamic-modules.mjs";
import { withBrowserHarness } from "./helpers/browser-server.mjs";
import { inspectSpriteStudioControlsInPage } from "./helpers/super-minigames.mjs";

// 1. quantizeStick deadzone boundary, diagonal discrimination (8way vs 4way), magnitude clamping
test("T2-M4-1: quantizeStick enforces deadzone boundaries, 8way vs 4way diagonal discrimination, and unit-circle clamping", async () => {
  const { quantizeStick } = await loadVirtualStick();

  // Strictly inside deadzone -> empty keys & zero magnitude
  const inside = quantizeStick(5, 5, 100, { mode: "4way", deadzone: 0.2 });
  assert.deepEqual(inside.keys, []);
  assert.equal(inside.magnitude, 0);

  // Strictly outside deadzone -> active keys
  const outside = quantizeStick(35, 0, 100, { mode: "4way", deadzone: 0.2 });
  assert.deepEqual(outside.keys, ["e"]);
  assert.ok(outside.magnitude > 0);

  // Diagonal discrimination: 4way emits 1 key; 8way emits 2 keys
  const d4 = quantizeStick(40, 40, 50, { mode: "4way", diagonalRatio: 0.4 });
  assert.equal(d4.keys.length, 1);
  const d8 = quantizeStick(40, 40, 50, { mode: "8way", diagonalRatio: 0.4 });
  assert.equal(d8.keys.length, 2);
  assert.ok(d8.keys.includes("e") && d8.keys.includes("s"));

  // Extreme magnitude clamped to unit circle (hypot(x, y) <= 1)
  const extreme = quantizeStick(5000, -5000, 50, { mode: "analog" });
  assert.ok(Math.hypot(extreme.x, extreme.y) <= 1 + 1e-6, `analog vector must clamp to unit circle, got (${extreme.x}, ${extreme.y})`);
  assert.ok(extreme.magnitude <= 1 + 1e-6);
});

// 2. quantizeStick degenerate inputs: radius <= 0, NaN/Infinity dx/dy, unknown mode
test("T2-M4-2: quantizeStick safely handles radius <= 0, NaN/Infinity coordinates, and unknown mode", async () => {
  const { quantizeStick } = await loadVirtualStick();

  for (const [dx, dy, r] of [
    [10, 10, 0],
    [10, 10, -25],
    [NaN, 10, 50],
    [10, Infinity, 50],
    [-Infinity, NaN, 50],
  ]) {
    const res = quantizeStick(dx, dy, r, { mode: "4way" });
    assert.equal(res.x, 0);
    assert.equal(res.y, 0);
    assert.equal(res.magnitude, 0);
    assert.deepEqual(res.keys, []);
  }

  // Unknown mode falls back safely without throwing
  const fallback = quantizeStick(40, 0, 50, { mode: "unknown-mode-xyz" });
  assert.ok(Array.isArray(fallback.keys) && Number.isFinite(fallback.magnitude));
});

// 3. createVirtualStick multi-touch pointerId isolation across two concurrent sticks
test("T2-M4-3: createVirtualStick isolates pointerIds across simultaneous dual sticks without cross-cancellation", async t => {
  const { createVirtualStick } = await loadVirtualStick();
  const clock = makeManualClock();
  const dom = makeFakeDom({ clock });
  dom.installGlobals(t);

  const c1 = dom.document.createElement("div");
  const c2 = dom.document.createElement("div");
  dom.body.append(c1, c2);

  let s1Keys = [];
  let s2Keys = [];
  const stick1 = createVirtualStick({ container: c1, mode: "8way", onChange: st => { s1Keys = st.keys; } });
  const stick2 = createVirtualStick({ container: c2, mode: "8way", onChange: st => { s2Keys = st.keys; } });
  stick1.element.setBoundingClientRect({ left: 0, top: 0, width: 100, height: 100 });
  stick2.element.setBoundingClientRect({ left: 200, top: 0, width: 100, height: 100 });

  // Pointer 1 grabs stick1 (right), Pointer 2 grabs stick2 (up)
  stick1.element.dispatchEvent(makePointerEvent("pointerdown", { pointerId: 1, clientX: 90, clientY: 50 }));
  stick2.element.dispatchEvent(makePointerEvent("pointerdown", { pointerId: 2, clientX: 250, clientY: 10 }));
  assert.deepEqual(s1Keys, ["e"]);
  assert.deepEqual(s2Keys, ["n"]);

  // Secondary pointer 99 touching/moving/lifting stick1 MUST be ignored while pointer 1 holds stick1
  stick1.element.dispatchEvent(makePointerEvent("pointerdown", { pointerId: 99, isPrimary: false, clientX: 10, clientY: 50 }));
  stick1.element.dispatchEvent(makePointerEvent("pointerup", { pointerId: 99, isPrimary: false, clientX: 10, clientY: 50 }));
  assert.deepEqual(s1Keys, ["e"], "secondary pointer must not hijack or cancel stick1");

  // Releasing stick1 (pointer 1) must NEVER cancel stick2 (pointer 2)
  stick1.element.dispatchEvent(makePointerEvent("pointerup", { pointerId: 1, clientX: 90, clientY: 50 }));
  assert.deepEqual(s1Keys, []);
  assert.deepEqual(s2Keys, ["n"], "releasing stick1 must not affect stick2");

  stick1.destroy();
  stick2.destroy();
  assert.equal(clock.activeCount, 0);
});

// 4. createVirtualStick lifecycle teardown on pointercancel, lostpointercapture, blur, pagehide, visibilitychange, active()===false, destroy()
test("T2-M4-4: createVirtualStick cleans up state, timers, and window/document listeners on every interruption event", async t => {
  const { createVirtualStick } = await loadVirtualStick();
  const clock = makeManualClock();
  const dom = makeFakeDom({ clock });
  dom.installGlobals(t);

  const initialWinListeners = dom.window.listenerCount();
  const initialDocListeners = dom.document.listenerCount();

  let isActive = true;
  let lastKeys = [];
  let steps = 0;
  const container = dom.document.createElement("div");
  dom.body.append(container);
  const stick = createVirtualStick({
    container,
    mode: "4way",
    repeatMs: 80,
    initialDelayMs: 120,
    active: () => isActive,
    onChange: st => { lastKeys = st.keys; },
    onStep: () => { steps++; },
  });
  stick.element.setBoundingClientRect({ left: 0, top: 0, width: 100, height: 100 });

  const interruptions = [
    ["pointercancel", () => stick.element.dispatchEvent(makePointerEvent("pointercancel", { pointerId: 1 }))],
    ["lostpointercapture", () => stick.element.dispatchEvent(makePointerEvent("lostpointercapture", { pointerId: 1 }))],
    ["window blur", () => dom.window.dispatchEvent(new Event("blur"))],
    ["window pagehide", () => dom.window.dispatchEvent(new Event("pagehide"))],
    ["visibilitychange hidden", () => {
      dom.document.hidden = true;
      dom.document.visibilityState = "hidden";
      dom.document.dispatchEvent(new Event("visibilitychange"));
      dom.document.hidden = false;
      dom.document.visibilityState = "visible";
    }],
  ];

  for (const [label, trigger] of interruptions) {
    stick.element.dispatchEvent(makePointerEvent("pointerdown", { pointerId: 1, clientX: 92, clientY: 50 }));
    assert.deepEqual(lastKeys, ["e"], `stick should be active before ${label}`);
    trigger();
    assert.deepEqual(lastKeys, [], `${label} must reset stick direction to neutral`);
    const before = steps;
    clock.advance(400);
    assert.equal(steps, before, `${label} must stop repeat timer`);
    assert.equal(clock.activeCount, 0, `${label} must leave zero active timers`);
  }

  // active() === false blocks activation & stops repeats
  isActive = false;
  const beforeInactive = steps;
  stick.element.dispatchEvent(makePointerEvent("pointerdown", { pointerId: 2, clientX: 92, clientY: 50 }));
  clock.advance(300);
  assert.equal(steps, beforeInactive, "inactive stick must not emit steps");

  // destroy() removes all window/document listeners (zero leaks)
  stick.destroy();
  assert.equal(clock.activeCount, 0);
  assert.equal(dom.window.listenerCount(), initialWinListeners, "destroy() must leak zero window listeners");
  assert.equal(dom.document.listenerCount(), initialDocListeners, "destroy() must leak zero document listeners");
});

// 5. createVirtualStick throwing setPointerCapture resilience
test("T2-M4-5: createVirtualStick continues tracking pointerdown -> pointermove -> pointerup smoothly when setPointerCapture throws", async t => {
  const { createVirtualStick } = await loadVirtualStick();
  const clock = makeManualClock();
  const dom = makeFakeDom({ clock });
  dom.installGlobals(t);

  const container = dom.document.createElement("div");
  dom.body.append(container);
  let lastKeys = [];
  const stick = createVirtualStick({
    container,
    mode: "4way",
    onChange: st => { lastKeys = st.keys; },
  });
  stick.element.setBoundingClientRect({ left: 0, top: 0, width: 100, height: 100 });
  stick.element._throwOnCapture = true;

  assert.doesNotThrow(() => {
    stick.element.dispatchEvent(makePointerEvent("pointerdown", { pointerId: 5, clientX: 92, clientY: 50 }));
  });
  assert.deepEqual(lastKeys, ["e"], "F17: throwing setPointerCapture must NOT abort pointerdown tracking");

  assert.doesNotThrow(() => {
    stick.element.dispatchEvent(makePointerEvent("pointermove", { pointerId: 5, clientX: 50, clientY: 8 }));
  });
  assert.deepEqual(lastKeys, ["n"], "F17: throwing setPointerCapture must still track pointermove direction transitions");

  assert.doesNotThrow(() => {
    stick.element.dispatchEvent(makePointerEvent("pointerup", { pointerId: 5, clientX: 50, clientY: 8 }));
  });
  assert.deepEqual(lastKeys, [], "F17: pointerup must reset stick to neutral");
  stick.destroy();
});

// 6. PAD_STYLE_KEY / getPadStyle / setPadStyle under corrupt, missing, and throwing localStorage
test("T2-M4-6: getPadStyle and setPadStyle survive corrupt values, missing localStorage, and throwing private-browsing storage", async t => {
  const { PAD_STYLE_KEY, getPadStyle, setPadStyle } = await loadVirtualStick();
  const dom = makeFakeDom();
  dom.installGlobals(t);

  // Corrupt stored value
  dom.localStorage.setItem(PAD_STYLE_KEY, "invalid-garbage");
  assert.ok(["stick", "dpad"].includes(getPadStyle()), "corrupt stored style must fall back to valid style");

  // Throwing localStorage (private browsing)
  dom.localStorage.setThrows(true);
  assert.doesNotThrow(() => getPadStyle());
  assert.doesNotThrow(() => setPadStyle("dpad"));
  assert.ok(["stick", "dpad"].includes(getPadStyle()));
  dom.localStorage.setThrows(false);

  // Missing globalThis.localStorage
  const restoreLs = patchGlobal(null, "localStorage", DELETE_GLOBAL);
  try {
    assert.doesNotThrow(() => getPadStyle());
    assert.doesNotThrow(() => setPadStyle("stick"));
  } finally {
    restoreLs();
  }
});

// 7. hold.mjs tap-only invariants preserved for faultline, loomdeep, drift-salvage
test("T2-M4-7: hold.mjs preserves tap-only invariants for faultline, loomdeep, and drift-salvage", () => {
  for (const id of ["faultline", "loomdeep", "drift-salvage"]) {
    assert.equal(isHoldCapable(id), false, `${id} must stay strictly tap-only`);
  }
});

// 8. createVirtualStick reset() idempotency and neutral emission
test("T2-M4-8: createVirtualStick reset() is idempotent when idle and clears held state cleanly", async t => {
  const { createVirtualStick } = await loadVirtualStick();
  const clock = makeManualClock();
  const dom = makeFakeDom({ clock });
  dom.installGlobals(t);

  const container = dom.document.createElement("div");
  dom.body.append(container);
  let lastState = null;
  const stick = createVirtualStick({
    container,
    mode: "4way",
    repeatMs: 100,
    initialDelayMs: 100,
    onChange: st => { lastState = st; },
  });
  stick.element.setBoundingClientRect({ left: 0, top: 0, width: 100, height: 100 });

  // Idle reset is safe
  assert.doesNotThrow(() => { stick.reset(); stick.reset(); });

  // Active reset clears held keys & timers
  stick.element.dispatchEvent(makePointerEvent("pointerdown", { pointerId: 1, clientX: 50, clientY: 92 }));
  assert.deepEqual(lastState?.keys, ["s"]);
  stick.reset();
  assert.deepEqual(lastState?.keys, []);
  assert.equal(clock.activeCount, 0);
  stick.destroy();
});

// 9. backroom.mjs Pool Edit D-pad respects rolling lock & portrait orientation (real Chromium execution)
test("T2-M4-9: super/backroom.mjs Edit D-pad genuinely enforces rolling lock and portrait axis transposition in Chromium", async t => {
  await loadVirtualStick();
  const { server, browser } = await withBrowserHarness(t);

  // Context 1: Landscape (900x600) rolling lock
  {
    const ctx = await browser.newContext({ viewport: { width: 900, height: 600 }, serviceWorkers: "block" });
    const page = await ctx.newPage();
    const errs = [];
    page.on("pageerror", e => errs.push(e.message));
    await page.goto(`${server.baseUrl}/__e2e_harness__`, { waitUntil: "domcontentloaded" });

    const rollRes = await page.evaluate(async () => {
      const { backroom, rack, shoot } = await import("/pkgs/id-explorer/super/backroom.mjs");
      const host = document.getElementById("host");
      host.innerHTML = "";
      let state = rack();
      const writes = [];
      let watchCb = null;
      const closers = [];
      backroom("pool", {
        panel: () => host,
        read: () => state,
        write: (k, v) => { writes.push({ key: k, val: structuredClone(v) }); state = v; return true; },
        watch: (_k, cb) => { watchCb = cb; },
        sound() {},
        onClose: fn => closers.push(fn),
      });

      const root = host.querySelector(".br-pool");
      const isVisible = el => !el.hidden && !el.closest("[hidden]") && getComputedStyle(el).display !== "none";
      const isBaseBtn = b => b.hasAttribute("data-edit") || b.hasAttribute("data-rack") || b.hasAttribute("data-hit");
      const labelOf = b => [b.getAttribute("aria-label"), b.title, b.textContent, ...Object.values(b.dataset)].filter(Boolean).join(" ");

      const editToggle = root.querySelector("[data-edit]");
      editToggle.click();
      const editBtns = [...root.querySelectorAll("button")].filter(b => isVisible(b) && !isBaseBtn(b));
      const btnRight = editBtns.find(b => /\bright\b|east|→|▶|►/i.test(labelOf(b)));
      if (!btnRight) {
        closers.forEach(fn => fn());
        return { hasEditBtn: false };
      }

      const press = btn => {
        const before = writes.length;
        btn.click();
        if (writes.length === before) {
          btn.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true, cancelable: true, isPrimary: true, button: 0, pointerId: 51 }));
          btn.dispatchEvent(new PointerEvent("pointerup", { bubbles: true, cancelable: true, isPrimary: true, button: 0, pointerId: 51 }));
        }
      };

      // Stationary Edit press must succeed
      press(btnRight);
      const writesAfterStationary = writes.length;

      // Trigger incoming remote rolling shot via watchCb while edit === true
      const rollFrames = shoot(state.balls, 0, 0.9);
      watchCb?.({
        id: "remote-roll-1",
        balls: rollFrames.at(-1),
        shot: { from: state.balls, angle: 0, power: 0.9 },
      });
      const editDisabledWhileRolling = Boolean(editToggle.disabled);
      const writesBeforeLocked = writes.length;
      btnRight.click();
      btnRight.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true, cancelable: true, isPrimary: true, button: 0, pointerId: 52 }));
      btnRight.dispatchEvent(new PointerEvent("pointerup", { bubbles: true, cancelable: true, isPrimary: true, button: 0, pointerId: 52 }));
      const writesAfterLocked = writes.length;

      closers.forEach(fn => fn());
      return {
        hasEditBtn: true,
        writesAfterStationary,
        editDisabledWhileRolling,
        writesBeforeLocked,
        writesAfterLocked,
      };
    });
    await ctx.close();

    assert.deepEqual(errs, [], `F20: backroom landscape errors: ${errs.join("; ")}`);
    assert.equal(rollRes.hasEditBtn, true, "F20: super/backroom.mjs Pool Edit mode must render D-pad buttons");
    assert.equal(rollRes.writesAfterStationary, 1, "stationary Edit D-pad press must emit relocation write");
    assert.equal(rollRes.editDisabledWhileRolling, true, "incoming shot must enter rolling state and disable edit controls");
    assert.equal(
      rollRes.writesAfterLocked,
      rollRes.writesBeforeLocked,
      "F20: rolling lock must strictly block Edit D-pad ball relocation",
    );
  }

  // Context 2: Portrait (420x800) axis transposition
  {
    const ctx = await browser.newContext({ viewport: { width: 420, height: 800 }, serviceWorkers: "block" });
    const page = await ctx.newPage();
    const errs = [];
    page.on("pageerror", e => errs.push(e.message));
    await page.goto(`${server.baseUrl}/__e2e_harness__`, { waitUntil: "domcontentloaded" });

    const portRes = await page.evaluate(async () => {
      const { backroom, rack } = await import("/pkgs/id-explorer/super/backroom.mjs");
      const host = document.getElementById("host");
      host.innerHTML = "";
      let state = rack();
      const initialCue = [...state.balls[0]];
      const writes = [];
      const closers = [];
      backroom("pool", {
        panel: () => host,
        read: () => state,
        write: (k, v) => { writes.push({ key: k, val: structuredClone(v) }); state = v; return true; },
        watch() {},
        sound() {},
        onClose: fn => closers.push(fn),
      });

      const root = host.querySelector(".br-pool");
      const canvas = root.querySelector("canvas");
      const isPortraitCanvas = Boolean(canvas?.classList?.contains("br-tall")) && canvas?.width === 848;
      const isVisible = el => !el.hidden && !el.closest("[hidden]") && getComputedStyle(el).display !== "none";
      const isBaseBtn = b => b.hasAttribute("data-edit") || b.hasAttribute("data-rack") || b.hasAttribute("data-hit");
      const labelOf = b => [b.getAttribute("aria-label"), b.title, b.textContent, ...Object.values(b.dataset)].filter(Boolean).join(" ");

      root.querySelector("[data-edit]").click();
      const editBtns = [...root.querySelectorAll("button")].filter(b => isVisible(b) && !isBaseBtn(b));
      const btnRight = editBtns.find(b => /\bright\b|east|→|▶|►/i.test(labelOf(b)));
      const btnDown = editBtns.find(b => /\bdown\b|south|↓|▼/i.test(labelOf(b)));
      if (!btnRight || !btnDown) {
        closers.forEach(fn => fn());
        return { hasBtns: false, isPortraitCanvas };
      }

      const press = btn => {
        const before = writes.length;
        btn.click();
        if (writes.length === before) {
          btn.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true, cancelable: true, isPrimary: true, button: 0, pointerId: 61 }));
          btn.dispatchEvent(new PointerEvent("pointerup", { bubbles: true, cancelable: true, isPrimary: true, button: 0, pointerId: 61 }));
        }
      };

      press(btnRight);
      const afterRight = [...state.balls[0]];
      press(btnDown);
      const afterDown = [...state.balls[0]];
      closers.forEach(fn => fn());

      return { hasBtns: true, isPortraitCanvas, initialCue, afterRight, afterDown };
    });
    await ctx.close();

    assert.deepEqual(errs, [], `F20: backroom portrait errors: ${errs.join("; ")}`);
    assert.equal(portRes.isPortraitCanvas, true, "portrait viewport 420x800 must activate br-tall portrait canvas (width 848)");
    assert.equal(portRes.hasBtns, true, "F20: portrait Pool Edit mode must render Right & Down D-pad buttons");
    assert.ok(
      portRes.afterRight[0] === portRes.initialCue[0] && portRes.afterRight[1] < portRes.initialCue[1],
      `portrait Edit Right must transpose to -Y (${JSON.stringify(portRes.initialCue)} -> ${JSON.stringify(portRes.afterRight)})`,
    );
    assert.ok(
      portRes.afterDown[0] > portRes.afterRight[0] && portRes.afterDown[1] === portRes.afterRight[1],
      `portrait Edit Down must transpose to +X (${JSON.stringify(portRes.afterRight)} -> ${JSON.stringify(portRes.afterDown)})`,
    );
  }
});

// 10. sprite-studio pixel-cursor D-pad strictly clamps to [0..w-1, 0..h-1] in Chromium
test("T2-M4-10: sprite-studio pixel-cursor D-pad clamps cursor strictly inside [0..w-1, 0..h-1] in Chromium", async t => {
  await loadVirtualStick();
  const { server, browser } = await withBrowserHarness(t);

  const ctx = await browser.newContext({ viewport: { width: 420, height: 800 }, serviceWorkers: "block" });
  const page = await ctx.newPage();
  await page.goto(`${server.baseUrl}/pkgs/id/apps/sprite-studio/studio/index.html`, { waitUntil: "domcontentloaded" });
  await page.waitForSelector("#draw");

  const res = await inspectSpriteStudioControlsInPage(page, { clampCheck: true });
  await ctx.close();

  assert.equal(res.found, true, "F20: Sprite Studio must render pixel-cursor D-pad buttons");
  const parseXY = s => {
    const m = String(s).match(/(-?\d+)\s*[,x×]\s*(-?\d+)/i);
    return m ? [Number(m[1]), Number(m[2])] : null;
  };
  const minCoords = parseXY(res.minXY);
  const maxCoords = parseXY(res.maxXY);
  assert.ok(minCoords && minCoords[0] >= 0 && minCoords[1] >= 0, `cursor underflowed below 0: "${res.minXY}"`);
  assert.ok(
    maxCoords && maxCoords[0] < res.maxW && maxCoords[1] < res.maxH,
    `cursor overflowed canvas bounds ${res.maxW}x${res.maxH}: "${res.maxXY}"`,
  );
});
