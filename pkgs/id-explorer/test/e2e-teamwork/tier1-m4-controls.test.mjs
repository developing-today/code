// Tier 1 — Feature Coverage: Milestone M4 (On-Screen Buttons & Virtual Joysticks, F17–F21).
// Dynamically imports player/virtual-stick.mjs so tests load cleanly before M4 lands
// and fail loudly with descriptive contract errors until implemented.

import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";

import { isHoldCapable, installHold, installArcade } from "../../player/hold.mjs";
import { defaultDeck, installDefaultHold } from "../../player/default-controls.mjs";
import { pad as touchPad } from "../../player/touch/parts.mjs";
import { touchScreen, createTouch } from "../../player/touch/view.mjs";
import { createToolForm } from "../../player/touch/tool-form.mjs";

import { TOUCH_FIXTURES, TWENTY_SEMANTIC_OPTION_GAMES } from "./helpers/fixtures.mjs";
import {
  makeFakeDom,
  makeManualClock,
  makePointerEvent,
  normalizeStepKeys,
  findVirtualSticks,
} from "./helpers/doubles.mjs";
import { loadVirtualStick } from "./helpers/dynamic-modules.mjs";
import { ID_EXPLORER_DIR, withBrowserHarness } from "./helpers/browser-server.mjs";
import {
  exerciseRallyInPage,
  assertRallyBehavior,
  exerciseBackroomPoolInPage,
  assertBackroomPoolBehavior,
  verifySuperHudShowPadToggle,
  locateQuickButtonsForCommand,
  exerciseLiveRacesInPage,
  exerciseReachStickInPage,
  inspectSpriteStudioControlsInPage,
} from "./helpers/super-minigames.mjs";

// --- F17: player/virtual-stick.mjs core contracts ---

test("T1-F17-1: PAD_STYLE_KEY === id.player.pad-style.v1 and getPadStyle/setPadStyle persist stick and dpad", async t => {
  const { PAD_STYLE_KEY, getPadStyle, setPadStyle } = await loadVirtualStick();
  const dom = makeFakeDom();
  dom.installGlobals(t);

  assert.equal(PAD_STYLE_KEY, "id.player.pad-style.v1");
  assert.ok(["stick", "dpad"].includes(getPadStyle()), "default pad style must be stick or dpad");

  setPadStyle("dpad");
  assert.equal(getPadStyle(), "dpad");
  assert.equal(dom.localStorage.getItem(PAD_STYLE_KEY), "dpad");

  setPadStyle("stick");
  assert.equal(getPadStyle(), "stick");
  assert.equal(dom.localStorage.getItem(PAD_STYLE_KEY), "stick");
});

test("T1-F17-2: quantizeStick handles all 5 modes (4way, 8way, 2way-x, 2way-y, analog)", async () => {
  const { quantizeStick } = await loadVirtualStick();

  // 4way
  const q4Up = quantizeStick(0, -40, 50, { mode: "4way" });
  assert.deepEqual(q4Up.keys, ["n"]);
  assert.ok(q4Up.magnitude > 0.5);

  const q4Diag = quantizeStick(40, -15, 50, { mode: "4way" });
  assert.deepEqual(q4Diag.keys, ["e"], "4way must pick single dominant axis");

  // 8way
  const q8Diag = quantizeStick(35, -35, 50, { mode: "8way" });
  assert.equal(q8Diag.keys.length, 2, "8way diagonal must emit both axes");
  assert.ok(q8Diag.keys.includes("n") && q8Diag.keys.includes("e"));

  // 2way-x
  const q2x = quantizeStick(-40, -35, 50, { mode: "2way-x" });
  assert.deepEqual(q2x.keys, ["w"]);
  const q2xVert = quantizeStick(0, -45, 50, { mode: "2way-x" });
  assert.deepEqual(q2xVert.keys, [], "2way-x must ignore pure vertical deflection");

  // 2way-y
  const q2y = quantizeStick(30, 40, 50, { mode: "2way-y" });
  assert.deepEqual(q2y.keys, ["s"]);

  // analog
  const qAnalog = quantizeStick(30, -40, 50, { mode: "analog" });
  assert.ok(qAnalog.x > 0 && qAnalog.y < 0);
  assert.ok(Math.hypot(qAnalog.x, qAnalog.y) <= 1 + 1e-6);
});

test("T1-F17-3: createVirtualStick returns { element, reset, destroy }, emits onChange/onStep across pointerdown/pointermove/pointerup, and sets aria-hidden=true", async t => {
  const { createVirtualStick } = await loadVirtualStick();
  const clock = makeManualClock();
  const dom = makeFakeDom({ clock });
  dom.installGlobals(t);

  const container = dom.document.createElement("div");
  dom.body.append(container);
  const changes = [];
  const steps = [];
  const stick = createVirtualStick({
    container,
    mode: "4way",
    repeatMs: 100,
    initialDelayMs: 250,
    onChange: state => changes.push(state),
    onStep: payload => steps.push(normalizeStepKeys(payload)),
  });

  assert.ok(stick && stick.element, "createVirtualStick must return { element, reset, destroy }");
  assert.equal(typeof stick.reset, "function");
  assert.equal(typeof stick.destroy, "function");
  assert.equal(stick.element.getAttribute("aria-hidden"), "true", "visual stick must set aria-hidden=\"true\"");

  stick.element.setBoundingClientRect({ left: 0, top: 0, width: 100, height: 100 });
  stick.element.dispatchEvent(makePointerEvent("pointerdown", { pointerId: 1, clientX: 90, clientY: 50 }));
  assert.deepEqual(changes.at(-1)?.keys, ["e"], "pointerdown right must emit ['e'] on onChange");
  assert.ok(steps.at(-1)?.includes("e"), "pointerdown right must fire immediate onStep with 'e'");

  // Advance through initialDelayMs (250) + two repeatMs (200)
  clock.advance(460);
  assert.ok(steps.length >= 3, `expected repeated onStep calls while held (got ${steps.length})`);

  // Drag direction change via pointermove must update both onChange and repeat onStep
  stick.element.dispatchEvent(makePointerEvent("pointermove", { pointerId: 1, clientX: 50, clientY: 8 }));
  assert.deepEqual(changes.at(-1)?.keys, ["n"], "pointermove up must update stick direction");
  clock.advance(120);
  assert.ok(steps.at(-1)?.includes("n"), "repeated onStep after pointermove up must emit 'n'");

  stick.element.dispatchEvent(makePointerEvent("pointerup", { pointerId: 1, clientX: 50, clientY: 8 }));
  assert.deepEqual(changes.at(-1)?.keys, [], "pointerup must emit neutral []");
  const countAfterUp = steps.length;
  clock.advance(500);
  assert.equal(steps.length, countAfterUp, "pointerup must stop repeat timer");
  stick.destroy();
  assert.equal(clock.activeCount, 0, "destroy() must leave zero active timers");
});

// --- F18: hold.mjs, default-controls, installArcade, player.mjs:1449, player.css ---

test("T1-F18-1: hold.mjs enables newly added real-time/action/command-pad games while keeping faultline/loomdeep/drift-salvage tap-only", t => {
  const newlyAdded = [
    "centipede-trail",
    "berzerk-rooms",
    "bomber-arena",
    "defender-scroll",
    "rogue-fov-dungeon",
    "sonar-hunt",
    "snake-arena",
    "tempest-tunnel",
    "lunar-lander",
    "tunnel-digger",
    "chomper-maze",
    "artillery-wind",
    "elevator-dispatch",
    "orbit-arcade",
    "lemming-rescue",
  ];
  for (const id of newlyAdded) {
    assert.equal(isHoldCapable(id), true, `F18: hold.mjs must mark "${id}" as hold-capable`);
  }
  for (const tapOnly of ["faultline", "loomdeep", "drift-salvage"]) {
    assert.equal(isHoldCapable(tapOnly), false, `F18: "${tapOnly}" must remain strictly tap-only`);
  }

  // Verify installHold repeats on newly added game (bomber-arena)
  const clock = makeManualClock();
  const dom = makeFakeDom({ clock });
  dom.installGlobals(t);

  const pad = dom.document.createElement("div");
  const btnW = dom.document.createElement("button");
  btnW.dataset.key = "w";
  pad.append(btnW);
  dom.body.append(pad);

  const emitted = [];
  const cancel = installHold(pad, "bomber-arena", k => emitted.push(k), () => true);
  btnW.dispatchEvent(makePointerEvent("pointerdown", { pointerId: 1 }));
  clock.advance(600);
  btnW.dispatchEvent(makePointerEvent("pointerup", { pointerId: 1 }));
  cancel.destroy();

  assert.ok(emitted.length >= 3 && emitted.every(k => k === "w"), `F18: holding "w" in bomber-arena must repeat (got ${JSON.stringify(emitted)})`);
});

test("T1-F18-2: defaultDeck + installArcade 2-way stick + Chromium player.mjs Stick/D-pad toggle, non-occlusion, >=44px targets & classic fallback", async t => {
  const { setPadStyle, PAD_STYLE_KEY } = await loadVirtualStick();
  const clock = makeManualClock();
  const dom = makeFakeDom({ clock });
  dom.installGlobals(t);
  setPadStyle("stick");

  // 1. defaultDeck & installDefaultHold
  const deck = defaultDeck({ adapted: false, kind: "text", text: "Move with arrows" });
  assert.ok(deck && deck.keys.length >= 7);
  const padEl = dom.document.createElement("div");
  for (const k of ["ArrowUp", "ArrowLeft", "ArrowDown", "ArrowRight"]) {
    const b = dom.document.createElement("button");
    b.dataset.key = k;
    padEl.append(b);
  }
  dom.body.append(padEl);
  const sent = [];
  const cancelDef = installDefaultHold(padEl, k => sent.push(k), () => true);
  padEl.children[0].dispatchEvent(makePointerEvent("pointerdown", { pointerId: 1 }));
  clock.advance(550);
  padEl.children[0].dispatchEvent(makePointerEvent("pointerup", { pointerId: 1 }));
  cancelDef.destroy();
  assert.ok(sent.length >= 2 && sent.every(k => k === "ArrowUp"));

  // 2. installArcade 2-way stick for bricks / space-invaders / trio-drop
  for (const arcadeId of ["bricks", "space-invaders", "trio-drop"]) {
    const aPad = dom.document.createElement("div");
    for (const k of ["a", "d"]) {
      const b = dom.document.createElement("button");
      b.dataset.key = k;
      aPad.append(b);
    }
    const surface = dom.document.createElement("div");
    dom.body.append(aPad, surface);
    const tokens = [];
    const ctrl = installArcade({
      id: arcadeId,
      pad: aPad,
      surface,
      encode: k => k,
      send: k => tokens.push(k),
      begin: () => true,
      active: () => true,
    });
    assert.ok(ctrl, `installArcade must activate for ${arcadeId}`);
    const stickEl = findVirtualSticks(aPad)[0];
    assert.ok(stickEl, `F18: installArcade("${arcadeId}") must mount a 2-way virtual stick`);
    stickEl.setBoundingClientRect({ left: 0, top: 0, width: 100, height: 100 });
    stickEl.dispatchEvent(makePointerEvent("pointerdown", { pointerId: 2, clientX: 92, clientY: 50 }));
    clock.advance(120);
    stickEl.dispatchEvent(makePointerEvent("pointermove", { pointerId: 2, clientX: 8, clientY: 50 }));
    clock.advance(120);
    stickEl.dispatchEvent(makePointerEvent("pointerup", { pointerId: 2, clientX: 8, clientY: 50 }));
    ctrl.destroy();
    assert.ok(tokens.includes("d"), `F18: dragging 2-way stick right in ${arcadeId} must emit "d" (got ${JSON.stringify(tokens)})`);
    assert.ok(tokens.includes("a"), `F18: dragging 2-way stick left in ${arcadeId} must emit "a" (got ${JSON.stringify(tokens)})`);
  }

  // 3. Real Chromium verification of player/index.html (Stick/D-pad toggle, non-occlusion, >=44px, codenames fallback)
  const { server, browser } = await withBrowserHarness(t, { playerRuntimeStub: true });

  // 3a. sokoban: Stick/D-pad toggle + stick drag + non-occlusion + >=44px targets
  {
    const ctx = await browser.newContext({ viewport: { width: 420, height: 800 }, hasTouch: true, serviceWorkers: "block" });
    const page = await ctx.newPage();
    const pageErrors = [];
    page.on("pageerror", e => pageErrors.push(e.message));
    await page.addInitScript(key => { try { localStorage.setItem(key, "stick"); } catch {} }, PAD_STYLE_KEY);
    await page.goto(`${server.baseUrl}/try/player/index.html?app=sokoban`, { waitUntil: "domcontentloaded" });
    await page.waitForFunction(() => document.body?.dataset?.state === "ready", { timeout: 10000 });

    const res = await page.evaluate(styleKey => {
      const isVisible = el => !el.hidden && !el.closest("[hidden]") && getComputedStyle(el).display !== "none";
      const labelOf = b => [b.id, b.getAttribute("aria-label"), b.title, b.textContent, ...Object.values(b.dataset)].filter(Boolean).join(" ");
      const toggleBtn = [...document.querySelectorAll("button")].find(
        b => !b.closest("dialog") && isVisible(b) && /stick|d-?pad|pad\s*style/i.test(labelOf(b)),
      );
      const controlsEl = document.getElementById("keys") || document.getElementById("controls");
      const findSticks = root => [...(root?.querySelectorAll?.('[aria-hidden="true"]') ?? [])].filter(el => {
        const tag = String(el.tagName || "").toUpperCase();
        if (["SVG", "PATH", "CIRCLE", "RECT", "LINE", "G", "I", "CANVAS", "BUTTON"].includes(tag)) return false;
        if (el.closest("svg") || el.parentElement?.closest('[aria-hidden="true"]')) return false;
        return isVisible(el);
      });

      if (toggleBtn && localStorage.getItem(styleKey) !== "stick") toggleBtn.click();
      const stickStyle = localStorage.getItem(styleKey);
      const sticks = findSticks(controlsEl);
      if (sticks[0]) {
        const r = sticks[0].getBoundingClientRect();
        const w = r.width || 100, h = r.height || 100;
        sticks[0].dispatchEvent(new PointerEvent("pointerdown", {
          bubbles: true, cancelable: true, isPrimary: true, button: 0, pointerId: 1,
          clientX: r.left + w * 0.9, clientY: r.top + h * 0.5,
        }));
        sticks[0].dispatchEvent(new PointerEvent("pointerup", {
          bubbles: true, cancelable: true, isPrimary: true, button: 0, pointerId: 1,
          clientX: r.left + w * 0.9, clientY: r.top + h * 0.5,
        }));
      }
      const inputsAfterStick = [...(window.__playerStubInputs || [])];

      if (toggleBtn) toggleBtn.click();
      const dpadStyle = localStorage.getItem(styleKey);
      const visibleKeyBtns = [...(document.getElementById("keys")?.querySelectorAll("button") ?? [])].filter(isVisible);
      const minBtnHeight = visibleKeyBtns.length > 0
        ? Math.min(...visibleKeyBtns.map(b => b.getBoundingClientRect().height))
        : 0;

      const surfaceRect = document.getElementById("surface")?.getBoundingClientRect();
      const controlsRect = (document.getElementById("controls") || controlsEl)?.getBoundingClientRect();
      const nonOccluding = Boolean(
        surfaceRect && controlsRect &&
        (controlsRect.top >= surfaceRect.bottom - 2 || controlsRect.bottom <= surfaceRect.top + 2),
      );

      return {
        hasToggle: Boolean(toggleBtn),
        stickStyle,
        stickCount: sticks.length,
        inputsAfterStick,
        dpadStyle,
        visibleKeyBtnCount: visibleKeyBtns.length,
        minBtnHeight,
        nonOccluding,
      };
    }, PAD_STYLE_KEY);
    await ctx.close();

    assert.deepEqual(pageErrors, [], `F18: player/index.html?app=sokoban threw errors: ${pageErrors.join("; ")}`);
    assert.equal(res.hasToggle, true, "F18: player must render a visible Stick / D-pad toggle button");
    assert.equal(res.stickStyle, "stick", "F18: pad style must be persisted as 'stick'");
    assert.ok(res.stickCount >= 1, "F18: stick mode must mount virtual stick inside #keys/#controls");
    assert.ok(
      res.inputsAfterStick.some(k => k === "r" || k === "ArrowRight"),
      `F18: dragging stick right in sokoban must emit 'r' or 'ArrowRight' (got ${JSON.stringify(res.inputsAfterStick)})`,
    );
    assert.equal(res.dpadStyle, "dpad", "F18: clicking Stick/D-pad toggle must switch persisted style to 'dpad'");
    assert.ok(res.visibleKeyBtnCount >= 4, "F18: dpad mode must render accessible directional buttons");
    assert.ok(res.minBtnHeight >= 44 - 0.5, `F18: #keys buttons must meet >=44px target height (got ${res.minBtnHeight})`);
    assert.equal(res.nonOccluding, true, "F18: #controls must stay in grid-area: pad and never occlude #surface");
  }

  // 3b. codenames (classics entry without pad/buttons/touch/tools) must receive defaultDeck fallback (>=7 buttons)
  {
    const ctx = await browser.newContext({ viewport: { width: 420, height: 800 }, hasTouch: true, serviceWorkers: "block" });
    const page = await ctx.newPage();
    const pageErrors = [];
    page.on("pageerror", e => pageErrors.push(e.message));
    await page.goto(`${server.baseUrl}/try/player/index.html?app=codenames`, { waitUntil: "domcontentloaded" });
    await page.waitForFunction(() => document.body?.dataset?.state === "ready", { timeout: 10000 });
    const keyBtnCount = await page.evaluate(() => document.querySelectorAll("#keys button").length);
    await ctx.close();
    assert.deepEqual(pageErrors, [], `F18: player/index.html?app=codenames threw errors: ${pageErrors.join("; ")}`);
    assert.ok(
      keyBtnCount >= 7,
      `F18: classics entry 'codenames' without custom controls must receive defaultDeck fallback (>=7 #keys buttons, got ${keyBtnCount})`,
    );
  }

  // 4. player.css keeps #controls in grid-area: pad and >=44px hit targets
  const playerCss = readFileSync(path.join(ID_EXPLORER_DIR, "player", "player.css"), "utf8");
  assert.match(playerCss, /grid-area:\s*pad/);
  assert.match(playerCss, /min-height:\s*44px/);
});

// --- F19: touch/parts, touch/arcade sticks & repeats, twinstick-arena, tool-form quick buttons ---

test("T1-F19-1: touch/parts pad({ stick }) + touch/arcade repeat fixes (horde-survival, joust-flap, echo-spire, vaultbreak) + >=10 arcade stick screens", async () => {
  await loadVirtualStick();

  // pad() preserves stick metadata
  const p = touchPad(["w", "a", "s", "d"], { repeat: 150, stick: "4way" });
  assert.ok(p.stick || p.options?.stick, "F19: touch/parts.mjs pad() must expose stick metadata when { stick } is passed");

  // 4 games that were missing repeat must now declare positive repeat
  for (const id of ["horde-survival", "joust-flap", "echo-spire", "vaultbreak"]) {
    const fix = TOUCH_FIXTURES[id];
    const screen = touchScreen(id, fix.records, fix.text);
    assert.ok(screen, `expected touchScreen for ${id}`);
    const items = (screen.groups || []).flatMap(g => g.items || []);
    const repeating = items.filter(it => Number.isFinite(it.repeat) && it.repeat > 0);
    assert.ok(repeating.length >= 2, `F19: "${id}" must have positive repeat on directional controls (found ${repeating.length})`);
  }

  // At least 10 arcade screens enable stick metadata on their pad group
  const arcadeCandidates = [
    "horde-survival",
    "gauntlet-crawl",
    "missile-command",
    "chain-blobs",
    "bloodline-ascent",
    "echo-spire",
    "horde-vanguard",
    "stix-slice",
    "street-brawler",
    "twinstick-arena",
    "vaultbreak",
    "vector-tank",
  ];
  let stickEnabledCount = 0;
  for (const id of arcadeCandidates) {
    const fix = TOUCH_FIXTURES[id];
    assert.ok(fix, `missing TOUCH_FIXTURES entry for ${id}`);
    const screen = touchScreen(id, fix.records, fix.text);
    assert.ok(screen, `expected non-null touchScreen for ${id}`);
    const hasPad = (screen.groups || []).some(g => g.kind === "pad");
    assert.equal(hasPad, true, `fixture for ${id} must render an active pad group (not game-over)`);
    const hasStick = (screen.groups || []).some(g => Boolean(g.stick));
    if (hasStick) stickEnabledCount++;
  }
  assert.ok(
    stickEnabledCount >= 10,
    `F19: at least 10 arcade touch screens must enable stick controls (found ${stickEnabledCount})`,
  );
});

test("T1-F19-2: twinstick-arena mounts twin 8-way Move + Fire virtual sticks supporting simultaneous independent drags", async t => {
  const { setPadStyle } = await loadVirtualStick();
  const clock = makeManualClock();
  const dom = makeFakeDom({ clock, viewportWidth: 420, viewportHeight: 800 });
  dom.installGlobals(t);
  setPadStyle("stick");

  const sent = [];
  const touch = createTouch("twinstick-arena", { send: cmd => sent.push(cmd) });
  const surface = dom.document.createElement("div");
  dom.body.append(surface);
  const fix = TOUCH_FIXTURES["twinstick-arena"];
  touch.paint(surface, fix.records, fix.text);

  const validSticks = findVirtualSticks(surface);
  assert.ok(
    validSticks.length >= 2,
    `F19: twinstick-arena must mount 2 virtual sticks (Move + Fire), found ${validSticks.length}`,
  );

  const [moveStick, fireStick] = validSticks;
  moveStick.setBoundingClientRect({ left: 0, top: 0, width: 100, height: 100 });
  fireStick.setBoundingClientRect({ left: 200, top: 0, width: 100, height: 100 });

  // Simultaneous multi-touch: pointer 1 drags Move NE, pointer 2 drags Fire SW
  moveStick.dispatchEvent(makePointerEvent("pointerdown", { pointerId: 1, clientX: 85, clientY: 15 }));
  fireStick.dispatchEvent(makePointerEvent("pointerdown", { pointerId: 2, clientX: 215, clientY: 85 }));
  clock.advance(300);

  // Release Move stick while Fire stick stays held
  moveStick.dispatchEvent(makePointerEvent("pointerup", { pointerId: 1, clientX: 85, clientY: 15 }));
  fireStick.dispatchEvent(makePointerEvent("pointermove", { pointerId: 2, clientX: 250, clientY: 92 }));
  fireStick.dispatchEvent(makePointerEvent("pointerup", { pointerId: 2, clientX: 250, clientY: 92 }));
  touch.stop();

  const flat = sent.flat();
  assert.ok(flat.some(c => /^move\s+ne$/i.test(c)), `F19: Move stick NE must emit "move ne" (got ${JSON.stringify(flat)})`);
  assert.ok(flat.some(c => /^fire\s+sw$/i.test(c)), `F19: Fire stick SW must emit "fire sw" (got ${JSON.stringify(flat)})`);
});

test("T1-F19-3: tool-form.mjs renders 1-tap quick-action buttons across all 20 semanticFallback-only option-action games", t => {
  const dom = makeFakeDom();
  dom.installGlobals(t);

  for (const { id, expectedCommand } of TWENTY_SEMANTIC_OPTION_GAMES) {
    const dispatched = [];
    const section = createToolForm(id, cmds => dispatched.push(cmds));
    dom.body.append(section);

    const { qbtns, target } = locateQuickButtonsForCommand(section, expectedCommand);
    assert.ok(
      qbtns.length >= 2,
      `F19: createToolForm("${id}") must render >= 2 1-tap quick-action buttons (found ${qbtns.length})`,
    );
    assert.ok(target, `F19: createToolForm("${id}") must render a 1-tap quick button for "${expectedCommand}"`);

    target.click();
    assert.ok(
      dispatched.length >= 1,
      `F19: clicking quick-action button in "${id}" must immediately dispatch command without Submit`,
    );
    assert.ok(
      dispatched.flat().includes(expectedCommand),
      `F19: "${id}" 1-tap quick button must emit "${expectedCommand}", got ${JSON.stringify(dispatched)}`,
    );
  }
});

// --- F20: Standalone controls (super/rally, super/backroom, reach, live/races, sprite-studio, super HUD) ---

test("T1-F20-1: super/rally.mjs below-canvas steer controls & super/backroom.mjs Pool fine-aim + Edit D-pad execute genuinely in Chromium", async t => {
  await loadVirtualStick();
  const { server, browser } = await withBrowserHarness(t);

  const ctx = await browser.newContext({ viewport: { width: 900, height: 600 }, serviceWorkers: "block" });
  const page = await ctx.newPage();
  const pageErrors = [];
  page.on("pageerror", e => pageErrors.push(e.message));
  await page.goto(`${server.baseUrl}/__e2e_harness__`, { waitUntil: "domcontentloaded" });

  const rallyRes = await exerciseRallyInPage(page);
  const poolRes = await exerciseBackroomPoolInPage(page);
  await ctx.close();

  assert.deepEqual(pageErrors, [], `F20: rally/backroom threw page errors: ${pageErrors.join("; ")}`);
  assertRallyBehavior(rallyRes);
  assertBackroomPoolBehavior(poolRes);
});

test("T1-F20-2: Standalone browser apps (reach/app, live/races, sprite-studio D-pad+zoom, super HUD showPad toggle) in Chromium", async t => {
  const { PAD_STYLE_KEY } = await loadVirtualStick();
  const { server, browser } = await withBrowserHarness(t, { reachRuntimeStub: true });

  // 1. Aurora Reach Free Sail joystick
  {
    const ctx = await browser.newContext({ viewport: { width: 420, height: 800 }, serviceWorkers: "block" });
    const page = await ctx.newPage();
    const errs = [];
    page.on("pageerror", e => errs.push(e.message));
    await page.addInitScript(key => { try { localStorage.setItem(key, "stick"); } catch {} }, PAD_STYLE_KEY);
    await page.goto(`${server.baseUrl}/pkgs/id-explorer/reach/index.html#free`, { waitUntil: "domcontentloaded" });
    await page.waitForFunction(() => Boolean(window.__reachStubMoves), { timeout: 10000 });
    const reachRes = await exerciseReachStickInPage(page);
    await ctx.close();
    assert.deepEqual(errs, [], `F20: Aurora Reach errors: ${errs.join("; ")}`);
    assert.equal(reachRes.hasStick, true, "F20: Aurora Reach Free Sail must expose a virtual joystick option");
    assert.equal(reachRes.moved, true, "F20: dragging Aurora Reach virtual joystick must emit sail movement");
  }

  // 2. Live Races analog steer stick (with real kart pixel centroid steering assertion)
  {
    const ctx = await browser.newContext({ viewport: { width: 420, height: 800 }, serviceWorkers: "block" });
    const page = await ctx.newPage();
    const errs = [];
    page.on("pageerror", e => errs.push(e.message));
    await page.goto(`${server.baseUrl}/pkgs/id-explorer/live/races/index.html`, { waitUntil: "domcontentloaded" });
    const raceRes = await exerciseLiveRacesInPage(page);
    await ctx.close();
    assert.deepEqual(errs, [], `F20: Live Races errors: ${errs.join("; ")}`);
    assert.equal(raceRes.hasStick, true, "F20: Live Races must mount an analog steer stick");
    assert.ok(
      Number.isFinite(raceRes.baselineAvgX) && Number.isFinite(raceRes.steeredAvgX) && raceRes.steeredAvgX > raceRes.baselineAvgX + 10,
      `F20: Live Races analog steer stick must steer kart right (baseline=${raceRes.baselineAvgX}, steered=${raceRes.steeredAvgX})`,
    );
  }

  // 3. Sprite Studio pixel-cursor D-pad + zoom controls (opaque-box semantic selectors)
  {
    const ctx = await browser.newContext({ viewport: { width: 420, height: 800 }, serviceWorkers: "block" });
    const page = await ctx.newPage();
    await page.goto(`${server.baseUrl}/pkgs/id/apps/sprite-studio/studio/index.html`, { waitUntil: "domcontentloaded" });
    await page.waitForSelector("#draw");
    const studioControls = await inspectSpriteStudioControlsInPage(page);
    await ctx.close();
    assert.equal(studioControls.hasDpad, true, "F20: Sprite Studio must expose pixel-cursor D-pad controls");
    assert.equal(studioControls.hasZoom, true, "F20: Sprite Studio must expose zoom controls");
  }

  // 4. Super Hotel quick showPad HUD toggle in Chromium (real click -> #controls[data-pad] toggle)
  await verifySuperHudShowPadToggle(browser, server.baseUrl);
});

// --- F21: build-starter.sh & super/sw.mjs staging/cache allowlists ---

test("T1-F21: build-starter.sh stages player/virtual-stick.mjs and super/sw.mjs caches it & bumps cacheName if imported by super/", async () => {
  await loadVirtualStick();

  const buildStarter = readFileSync(path.join(ID_EXPLORER_DIR, "build-starter.sh"), "utf8");
  assert.match(buildStarter, /virtual-stick/, "F21: build-starter.sh must stage player/virtual-stick.mjs");

  const superFiles = ["rally.mjs", "backroom.mjs", "main.mjs", "touch.mjs", "controls.mjs"];
  const superImportsStick = superFiles.some(f => {
    const src = readFileSync(path.join(ID_EXPLORER_DIR, "super", f), "utf8");
    return src.includes("virtual-stick.mjs");
  });

  if (superImportsStick) {
    const swSrc = readFileSync(path.join(ID_EXPLORER_DIR, "super", "sw.mjs"), "utf8");
    assert.match(swSrc, /virtual-stick\.mjs/, "F21: super/sw.mjs must cache ../player/virtual-stick.mjs when imported by super/");
    const verMatch = swSrc.match(/id-super-shell-(\d+)/);
    assert.ok(verMatch && Number(verMatch[1]) > 45, `F21: super/sw.mjs cacheName must be bumped above 45 (got ${verMatch?.[0]})`);
  }
});
