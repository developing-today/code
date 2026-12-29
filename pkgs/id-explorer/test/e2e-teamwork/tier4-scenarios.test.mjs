// Tier 4 — Real-World Multi-Feature Application Scenarios (8 end-to-end workloads).
// Exercises 8 real multi-turn application scenarios across sprites, virtual sticks,
// playhouse, touch screens, Super Hotel DO, Sprite Studio, Live Races, Aurora Reach,
// and semantic forms.

import test from "node:test";
import assert from "node:assert/strict";
import { register } from "node:module";
import path from "node:path";
import { pathToFileURL } from "node:url";

import {
  createGridCanvas,
  tilePalette,
  extractTextGrid,
  computeGridLayout,
} from "../../player/club/grid-canvas.mjs";
import { draw as drawPlayhouse } from "../../player/club/playhouse.mjs";
import { createTouch, touchScreen, touchBoards } from "../../player/touch/view.mjs";
import { createToolForm } from "../../player/touch/tool-form.mjs";
import { installHold, isHoldCapable } from "../../player/hold.mjs";
import { defaultDeck, installDefaultHold } from "../../player/default-controls.mjs";
import { SuperWorld } from "../../super/world.mjs";
import { openAdminMenu } from "../../super/admin.mjs";
import { warehouse, WAREHOUSE_W } from "../../super/tube.mjs";
import { tapTarget, DRAG_RUN_PX } from "../../super/controls.mjs";
import { readShelf } from "../../../id/apps/sprite-studio/studio/shelf.mjs";

import { CLI_FRAMES, TOUCH_FIXTURES } from "./helpers/fixtures.mjs";
import {
  makeSuperWorldCtx,
  makeMockVisitor,
  makeRecorderCtx,
  makeFullCanvasCtx,
  makeFakeDom,
  makeFakeIndexedDb,
  makeManualClock,
  makePointerEvent,
  patchGlobal,
  registerCleanup,
  DELETE_GLOBAL,
  normalizeStepKeys,
  findVirtualSticks,
  countGridSpriteRects,
  countPlayhouseSpriteRects,
  countTouchSpriteRects,
} from "./helpers/doubles.mjs";
import { loadCliSprites, loadVirtualStick } from "./helpers/dynamic-modules.mjs";
import {
  ROC_WEB_DIR,
  withBrowserHarness,
} from "./helpers/browser-server.mjs";
import {
  exerciseRallyInPage,
  assertRallyBehavior,
  exerciseBackroomPoolInPage,
  assertBackroomPoolBehavior,
  locateQuickButtonsForCommand,
  exerciseLiveRacesInPage,
  exerciseReachStickInPage,
  inspectSpriteStudioControlsInPage,
} from "./helpers/super-minigames.mjs";

const stagedWebModules = ["midway.mjs", "runtime.mjs", "renderer.mjs", "live-session.mjs", "run-replay.mjs"];
const stagedUrls = Object.fromEntries(
  stagedWebModules.map(name => [name, pathToFileURL(path.join(ROC_WEB_DIR, name)).href]),
);
register(
  `data:text/javascript,${encodeURIComponent(`
    const staged = ${JSON.stringify(stagedUrls)};
    export async function resolve(specifier, context, nextResolve) {
      const base = specifier.split("/").pop();
      if (Object.hasOwn(staged, base) && (specifier === "./" + base || specifier === "../" + base || specifier.endsWith("/player/" + base))) {
        return { url: staged[base], shortCircuit: true };
      }
      return nextResolve(specifier, context);
    }
  `)}`,
  import.meta.url,
);

const { thumbnail } = await import("../../player/club/gallery.mjs");
const { midway } = await import(pathToFileURL(path.join(ROC_WEB_DIR, "midway.mjs")).href);

// Scenario 1: Dungeon & Maze Crawl (rogue-fov-dungeon + sokoban + snake-arena)
test("T4-S1: Dungeon & Maze Crawl — multi-turn CLI sprite rendering + virtual stick + hold + blur teardown", async t => {
  await loadCliSprites();
  const { createVirtualStick } = await loadVirtualStick();
  const clock = makeManualClock();
  const dom = makeFakeDom({ clock, viewportWidth: 1280, viewportHeight: 800 });
  dom.installGlobals(t);

  const sessionGames = [
    ["rogue-fov-dungeon", CLI_FRAMES["rogue-fov-dungeon"], CLI_FRAMES["rogue-fov-dungeon-turn2"]],
    ["sokoban", CLI_FRAMES["sokoban"], CLI_FRAMES["sokoban"]],
    ["snake-arena", CLI_FRAMES["snake-arena"], CLI_FRAMES["snake-arena"]],
  ];

  for (const [id, turn1, turn2] of sessionGames) {
    assert.equal(isHoldCapable(id), true, `Scenario 1: ${id} must support continuous hold`);
    const draw = createGridCanvas(id, () => {});
    const pre = dom.document.createElement("pre");
    const pad = dom.document.createElement("div");
    const stickHost = dom.document.createElement("div");
    dom.body.append(pre, pad, stickHost);

    // Render turn 1
    assert.equal(draw(pre, turn1, null, true), true);
    const tokens = [];
    const stick = createVirtualStick({
      container: stickHost,
      mode: "4way",
      repeatMs: 110,
      initialDelayMs: 220,
      onStep: payload => {
        tokens.push(...normalizeStepKeys(payload));
        draw(pre, turn2, null, true);
      },
    });
    stick.element.setBoundingClientRect({ left: 0, top: 0, width: 100, height: 100 });

    // Multi-turn movement via stick, interrupted by window blur
    stick.element.dispatchEvent(makePointerEvent("pointerdown", { pointerId: 1, clientX: 92, clientY: 50 }));
    clock.advance(400);
    dom.window.dispatchEvent(new Event("blur"));
    const countAtBlur = tokens.length;
    clock.advance(400);
    assert.equal(tokens.length, countAtBlur, "window blur must stop further steps");
    stick.destroy();

    // Default deck keyboard parity
    const deck = defaultDeck({ adapted: false, kind: "text", text: "" });
    assert.ok(deck.keys.length >= 7);
    const btnUp = dom.document.createElement("button");
    btnUp.dataset.key = "ArrowUp";
    pad.append(btnUp);
    const holdOut = [];
    const cancelHold = installDefaultHold(pad, k => holdOut.push(k), () => true);
    btnUp.dispatchEvent(makePointerEvent("pointerdown", { pointerId: 2 }));
    clock.advance(500);
    btnUp.dispatchEvent(makePointerEvent("pointerup", { pointerId: 2 }));
    cancelHold.destroy();
    assert.ok(holdOut.length >= 2 && holdOut.every(k => k === "ArrowUp"));

    // Verify rendered canvas invariants
    const canvas = pre.querySelector("canvas");
    const grid = extractTextGrid(turn2, null);
    const cell = computeGridLayout({
      cols: grid.rows[0].length,
      rows: grid.rows.length,
      containerWidth: 480,
      viewportWidth: 1280,
      viewportHeight: 800,
    }).cell;
    const spriteRects = countGridSpriteRects(canvas._ctxRec, cell);
    assert.ok(spriteRects >= 10, `Scenario 1: expected >= 10 sub-tile pixel-sprite rects for ${id} (got ${spriteRects})`);
    assert.equal(canvas._ctxRec.fills.some(f => String(f).toLowerCase() === "#132245"), false);
  }
  assert.equal(tilePalette("*", "sokoban").crate, true);
  assert.equal(clock.activeCount, 0);
});

// Scenario 2: Newly Extracted Arcade Classics (defender-scroll, sonar-hunt, lunar-lander, tempest-tunnel, cart-runner)
test("T4-S2: Newly Extracted Arcade Classics — grid-canvas + gallery.thumbnail + hold.mjs + virtual stick parity", async t => {
  await loadCliSprites();
  const { createVirtualStick } = await loadVirtualStick();
  const clock = makeManualClock();
  const dom = makeFakeDom({ clock });
  dom.installGlobals(t);

  const classics = [
    ["defender-scroll", CLI_FRAMES["defender-scroll"], "d"],
    ["sonar-hunt", CLI_FRAMES["sonar-hunt"], "d"],
    ["lunar-lander", CLI_FRAMES["lunar-lander"], "d"],
    ["tempest-tunnel", CLI_FRAMES["tempest-tunnel"], "d"],
    ["cart-runner", CLI_FRAMES["cart-runner-json"], "w"],
  ];

  for (const [id, frame, key] of classics) {
    const draw = createGridCanvas(id, () => {});
    const pre = dom.document.createElement("pre");
    dom.body.append(pre);
    assert.equal(draw(pre, frame, null, true), true, `Scenario 2: ${id} must render via grid-canvas`);

    // Cover thumbnail must use live drawImage
    const cover = thumbnail(id, midway.get(id) ?? null, frame, 240);
    assert.ok(cover.querySelector("canvas")._ctxRec.images.length >= 1, `${id} gallery cover must use drawImage`);

    // Hold repeat for hold-capable games
    if (isHoldCapable(id)) {
      const pad = dom.document.createElement("div");
      const btn = dom.document.createElement("button");
      btn.dataset.key = key;
      pad.append(btn);
      dom.body.append(pad);
      const emitted = [];
      const cancel = installHold(pad, id, k => emitted.push(k), () => true);
      btn.dispatchEvent(makePointerEvent("pointerdown", { pointerId: 1 }));
      clock.advance(550);
      btn.dispatchEvent(makePointerEvent("pointerup", { pointerId: 1 }));
      cancel.destroy();
      assert.ok(emitted.length >= 2, `${id} hold repeat must emit multiple "${key}" steps`);
    }

    // Virtual stick token parity
    const host = dom.document.createElement("div");
    dom.body.append(host);
    const stickDirs = [];
    const stick = createVirtualStick({ container: host, mode: "4way", onStep: payload => stickDirs.push(...normalizeStepKeys(payload)) });
    stick.element.setBoundingClientRect({ left: 0, top: 0, width: 100, height: 100 });
    stick.element.dispatchEvent(makePointerEvent("pointerdown", { pointerId: 3, clientX: 90, clientY: 50 }));
    stick.element.dispatchEvent(makePointerEvent("pointerup", { pointerId: 3, clientX: 90, clientY: 50 }));
    stick.destroy();
    assert.deepEqual(stickDirs, ["e"]);
  }
});

// Scenario 3: Twin-Stick & Touch Arcade Action (twinstick-arena + horde-survival + vaultbreak)
test("T4-S3: Twin-Stick & Touch Arcade Action — simultaneous dual sticks, drawTiles sprites, repeat cadence, stop() cleanup", async t => {
  await loadCliSprites();
  const { setPadStyle } = await loadVirtualStick();
  const clock = makeManualClock();
  const dom = makeFakeDom({ clock, viewportWidth: 420, viewportHeight: 800 });
  dom.installGlobals(t);
  setPadStyle("stick");

  // 1. twinstick-arena simultaneous dual 8-way sticks
  {
    const sent = [];
    const touch = createTouch("twinstick-arena", { send: c => sent.push(c) });
    const surface = dom.document.createElement("div");
    dom.body.append(surface);
    const fix = TOUCH_FIXTURES["twinstick-arena"];
    const boards = touchBoards(touchScreen("twinstick-arena", fix.records, fix.text));
    touch.paint(surface, fix.records, fix.text);

    const canvas = surface.querySelector("canvas");
    const spriteRects = countTouchSpriteRects(canvas, boards[0]);
    assert.ok(spriteRects >= 12, `Scenario 3: twinstick-arena must render >= 12 sub-tile pixel-sprite rects (got ${spriteRects})`);

    const sticks = findVirtualSticks(surface);
    assert.ok(sticks.length >= 2, "twinstick-arena must mount 2 independent sticks");
    sticks[0].setBoundingClientRect({ left: 0, top: 0, width: 100, height: 100 });
    sticks[1].setBoundingClientRect({ left: 220, top: 0, width: 100, height: 100 });

    sticks[0].dispatchEvent(makePointerEvent("pointerdown", { pointerId: 1, clientX: 88, clientY: 12 }));
    sticks[1].dispatchEvent(makePointerEvent("pointerdown", { pointerId: 2, clientX: 232, clientY: 88 }));
    clock.advance(250);
    touch.stop();
    assert.equal(clock.activeCount, 0, "stop() must clear all timers");
    const flat = sent.flat();
    assert.ok(flat.some(c => /^move\s+ne$/i.test(c)));
    assert.ok(flat.some(c => /^fire\s+sw$/i.test(c)));
  }

  // 2. horde-survival & vaultbreak sprites + repeat cadence
  for (const id of ["horde-survival", "vaultbreak"]) {
    const sent = [];
    const touch = createTouch(id, { send: c => sent.push(c) });
    const surface = dom.document.createElement("div");
    dom.body.append(surface);
    const fix = TOUCH_FIXTURES[id];
    const boards = touchBoards(touchScreen(id, fix.records, fix.text));
    touch.paint(surface, fix.records, fix.text);

    const spriteRects = countTouchSpriteRects(surface.querySelector("canvas"), boards[0]);
    assert.ok(spriteRects >= 12, `Scenario 3: ${id} must render >= 12 sub-tile pixel-sprite rects (got ${spriteRects})`);
    const dirBtn = surface.querySelectorAll("button").find(b =>
      b.dataset.part === "right" ||
      b.getAttribute("aria-label") === "Right" ||
      b.textContent.includes("▶") ||
      b.textContent.includes("→"),
    );
    assert.ok(dirBtn, `expected directional button in ${id}`);
    dirBtn.dispatchEvent(makePointerEvent("pointerdown", { pointerId: 4 }));
    clock.advance(650);
    dirBtn.dispatchEvent(makePointerEvent("pointerup", { pointerId: 4 }));
    touch.stop();
    assert.ok(sent.length >= 2, `${id} held directional button must repeat (got ${sent.length})`);
  }
});

// Scenario 4: Playhouse Cabinet & Theme Switching (bomber-arena + centipede-trail + tower-defense-grid)
test("T4-S4: Playhouse Cabinet & Theme Switching — roundRect-only CLI sprites, hitboxes, hold repeats, and gallery live cover", async t => {
  await loadCliSprites();
  const clock = makeManualClock();
  const dom = makeFakeDom({ clock });
  dom.installGlobals(t);

  for (const id of ["bomber-arena", "centipede-trail", "tower-defense-grid"]) {
    const lines = CLI_FRAMES[id].split("\n");
    const signatures = new Set();
    for (const tiles of ["dusk", "mint", "ember"]) {
      const fakeCanvas = { midwayFigures: [] };
      const rec = makeRecorderCtx(fakeCanvas);
      const range = drawPlayhouse(rec.c, id, lines, { tiles });
      assert.ok(Array.isArray(range));
      rec.balanced();
      const cellFig = fakeCanvas.midwayFigures.find(f => f.kind === "cell");
      assert.ok(cellFig);
      const spriteRects = countPlayhouseSpriteRects(rec, cellFig.w);
      assert.ok(spriteRects >= 10, `Scenario 4: expected >= 10 playhouse sprite roundRects for ${id}/${tiles} (got ${spriteRects})`);
      signatures.add([...rec.colors].sort().join(","));
    }
    assert.equal(signatures.size, 3);

    // gallery.thumbnail live drawImage cover
    const cover = thumbnail(id, midway.get(id) ?? { family: "arcade" }, CLI_FRAMES[id], 240);
    assert.ok(cover.querySelector("canvas")._ctxRec.images.length >= 1, `${id} must blit live cover via drawImage`);

    // hold.mjs continuous repeat
    const pad = dom.document.createElement("div");
    const btn = dom.document.createElement("button");
    btn.dataset.key = "w";
    pad.append(btn);
    dom.body.append(pad);
    const moves = [];
    const cancel = installHold(pad, id, k => moves.push(k), () => true);
    btn.dispatchEvent(makePointerEvent("pointerdown", { pointerId: 1 }));
    clock.advance(550);
    btn.dispatchEvent(makePointerEvent("pointerup", { pointerId: 1 }));
    cancel.destroy();
    assert.ok(moves.length >= 2);
  }
});

// Scenario 5: Super Hotel Full Admin, Tube Teleport, Arcade Rotation & Mini-Games
test("T4-S5: Super Hotel end-to-end — root admin, member promotion, multi-leg tube abort, headerTop alignment, rotate-arcade persistence, rally & backroom controls, multitouch", async t => {
  await loadVirtualStick();
  const makeNode = (tag, text = "") => {
    let _val = "";
    return {
      tagName: tag.toUpperCase(),
      textContent: text,
      className: "",
      get value() {
        if (_val !== "") return _val;
        if (this.tagName === "SELECT") {
          const opt = this.children.find(c => c?.tagName === "OPTION");
          return opt ? opt.value : "";
        }
        return _val;
      },
      set value(v) { _val = String(v); },
      type: "",
      selected: false,
      placeholder: "",
      maxLength: 0,
      children: [],
      attrs: {},
      onclick: null,
      append(...xs) { this.children.push(...xs); },
      replaceChildren(...xs) { this.children = [...xs]; },
      setAttribute(k, v) { this.attrs[k] = v; },
    };
  };
  patchGlobal(t, "document", { createElement: tag => makeNode(tag) });

  const { ctx } = makeSuperWorldCtx();
  const world = new SuperWorld(ctx, {});
  const rootId = "u-" + "a".repeat(32);
  const memberId = "u-" + "b".repeat(32);
  const rootWs = makeMockVisitor(rootId, { rootAdmin: true });
  const guestWs = makeMockVisitor(memberId);
  ctx.acceptWebSocket(rootWs);
  ctx.acceptWebSocket(guestWs);

  await world.webSocketMessage(rootWs, JSON.stringify({ type: "hi", key: "a".repeat(36), name: "Root" }));
  await world.webSocketMessage(guestWs, JSON.stringify({ type: "hi", key: "b".repeat(36), name: "Guest" }));

  // Promote Guest to admins group
  await world.webSocketMessage(rootWs, JSON.stringify({ type: "admin", request: 1, op: "group-add", actor: memberId }));
  assert.ok(guestWs.packets.some(p => p.type === "admin-status" && p.member === true));

  // Multi-leg pneumatic tube ride + headerTop alignment + mid-ride teleport abort
  // Start at (0,0) walk-in tube to complete 3-press tutorial & register walk-in (0,0)
  const player = { x: 0, y: 0 };
  const [X, Y, star, copy, go] = Array.from({ length: 5 }, () => ({}));
  const form = { elements: [X, Y, star, copy, go] };
  const slots = {
    div: {},
    canvas: { getContext: () => new Proxy({}, { get: () => () => {} }) },
    form,
    aside: { children: [{}, {}] },
    "[type=search]": { value: "" },
    nav: { rows: [], append(b) { this.rows.push(b); }, replaceChildren() { this.rows = []; } },
  };
  let closeTube;
  const floor = warehouse({
    player,
    catalog: Array.from({ length: 64 }, (_, i) => ({ id: `g${i}`, title: `Game ${i}` })),
    people: () => [],
    online: () => true,
    local: (_k, f) => f,
    save: () => {},
    panel: () => ({ querySelector: s => slots[s.slice(9)] }),
    onClose: fn => { closeTube = fn; },
    close: () => closeTube?.(),
    say: () => {},
    sound: () => {},
    transit: () => {},
    launch: () => {},
  });
  registerCleanup(t, () => closeTube?.());

  // Check drop shaft alignment at tile (1, 0)
  const drop = floor.objects(WAREHOUSE_W, 0).find(o => o.kind === "drop" && o.station?.x === 1);
  const dropRec = makeFullCanvasCtx();
  floor.paint(dropRec.c, drop, { time: 0 });
  const arc = dropRec.arcs.find(a => a.r === 62);
  assert.equal(arc.wy - arc.r, -310, "drop shaft headerTop alignment must be 0px");

  // Complete 3-press walk-in tube tutorial at (0,0) so (0,0) is registered in prefs.entries
  const originTube = floor.objects(0, 0).find(o => o.kind === "tube");
  assert.ok(originTube, "expected walk-in tube at (0,0)");
  floor.act(originTube); floor.act(originTube); floor.act(originTube);
  closeTube?.();

  // Move onto iris at (1,0) and launch multi-leg iris-to-iris ride (1,0) -> (0,0) -> (6.2, 5.17)
  player.x = WAREHOUSE_W;
  player.y = 0;
  const irisObj = floor.objects(player.x, player.y).find(o => o.kind === "iris");
  assert.ok(irisObj, "expected iris at (1,0)");
  floor.act(irisObj);
  assert.equal(typeof form.onsubmit, "function", "activating iris after walk-in registration must wire dial form.onsubmit");
  X.value = "6.2"; Y.value = "5.17";
  form.onsubmit({ preventDefault() {} });
  assert.equal(floor.riding(), true);
  for (let i = 0; i < 20; i++) floor.step(1 / 60, {});

  // Serialized admin menu drives teleport + rotate-arcade on real SuperWorld
  let reqSeq = 10;
  let resolveRotateDone;
  const rotateDone = new Promise(r => { resolveRotateDone = r; });
  world.record(rootId, "pose", { player: { game: "bricks" } });
  const adminPanel = makeNode("div");
  openAdminMenu({
    panel: () => adminPanel,
    player: { id: rootId, x: player.x, y: player.y },
    people: () => [{ id: memberId, name: "Guest", x: 0, y: 0 }],
    room: () => "Warehouse",
    read: (_k, f) => f,
    onClose: () => {},
    admin: {
      isAdmin: () => true,
      isOwner: () => true,
      async request(cmd) {
        const request = reqSeq++;
        await world.webSocketMessage(rootWs, JSON.stringify({ type: "admin", request, ...cmd }));
        const reply = rootWs.packets.find(p => p.type === "admin" && p.request === request);
        const rec = rootWs.packets.findLast(p => p.type === "recover" && p.teleported);
        if (rec && cmd.op === "teleport") {
          player.x = rec.x; player.y = rec.y;
          floor.abort();
        }
        if (cmd.op === "rotate-arcade") resolveRotateDone();
        return reply;
      },
    },
  });

  const walkButtons = (n, out = []) => {
    if (n?.tagName === "BUTTON") out.push(n);
    for (const c of n?.children ?? []) walkButtons(c, out);
    return out;
  };
  const btns = walkButtons(adminPanel);
  btns.find(b => b.textContent === "Arcade").onclick();
  btns.find(b => /Rotate Arcade/i.test(b.textContent)).onclick();
  await rotateDone;

  assert.equal(floor.riding(), false, "mid-ride teleport must abort multi-leg tube ride");
  const restarted = new SuperWorld(ctx, {});
  assert.deepEqual(restarted.state, world.state, "rotated arcade lineup must persist in SQLite");

  // Multitouch primary drag survives secondary finger
  const drags = [];
  const canvas = { setPointerCapture() {} };
  tapTarget(canvas, () => true, () => {}, e => e, (dx, dy, tier) => drags.push([dx, dy, tier]));
  canvas.onpointerdown({ pointerId: 1, isPrimary: true, button: 0, clientX: 50, clientY: 50 });
  canvas.onpointermove({ pointerId: 1, isPrimary: true, clientX: 50 + DRAG_RUN_PX + 20, clientY: 50 });
  const before = drags.length;
  canvas.onpointerdown({ pointerId: 2, isPrimary: false, button: 0, clientX: 200, clientY: 50 });
  canvas.onpointerup({ pointerId: 2, isPrimary: false, clientX: 200, clientY: 50 });
  assert.equal(drags.slice(before).filter(d => d[2] === null).length, 0);

  // Play Rally & Backroom Pool genuinely in Chromium (F20 — zero source regexes)
  const { server, browser } = await withBrowserHarness(t);
  const bCtx = await browser.newContext({ viewport: { width: 900, height: 600 }, serviceWorkers: "block" });
  const page = await bCtx.newPage();
  const pageErrors = [];
  page.on("pageerror", e => pageErrors.push(e.message));
  await page.goto(`${server.baseUrl}/__e2e_harness__`, { waitUntil: "domcontentloaded" });
  const rallyRes = await exerciseRallyInPage(page);
  const poolRes = await exerciseBackroomPoolInPage(page);
  await bCtx.close();

  assert.deepEqual(pageErrors, [], `Scenario 5 rally/backroom page errors: ${pageErrors.join("; ")}`);
  assertRallyBehavior(rallyRes);
  assertBackroomPoolBehavior(poolRes);
});

// Scenario 6: Sprite Studio Full Paint + Pixel D-Pad + Zoom + Undo/Redo + Shelf Migration
test("T4-S6: Sprite Studio full workflow in Chromium + shelf.mjs concurrent ConstraintError migration", async t => {
  await loadVirtualStick();
  const { server, browser } = await withBrowserHarness(t);

  const ctx = await browser.newContext({ viewport: { width: 420, height: 844 }, serviceWorkers: "block" });
  const page = await ctx.newPage();
  const errors = [];
  page.on("pageerror", e => errors.push(e.message));
  await page.goto(`${server.baseUrl}/pkgs/id/apps/sprite-studio/studio/index.html`, { waitUntil: "domcontentloaded" });
  await page.waitForSelector("#draw");

  const paintRes = await page.evaluate(() => {
    const canvas = document.getElementById("draw");
    canvas.setPointerCapture = () => { throw new DOMException("Invalid", "InvalidStateError"); };
    const rect = canvas.getBoundingClientRect();

    // Pointer paint + pointercancel
    canvas.dispatchEvent(new PointerEvent("pointerdown", {
      bubbles: true, cancelable: true, isPrimary: true, button: 0, pointerId: 1,
      clientX: rect.left + 3, clientY: rect.top + 3,
    }));
    canvas.dispatchEvent(new PointerEvent("pointercancel", { bubbles: true, cancelable: true, isPrimary: true, pointerId: 1 }));

    // Shortcut isolation inside TEXTAREA
    let undoCount = 0;
    document.getElementById("undo").addEventListener("click", () => { undoCount++; });
    const ta = document.createElement("textarea");
    document.body.append(ta);
    ta.dispatchEvent(new KeyboardEvent("keydown", { key: "z", ctrlKey: true, bubbles: true, cancelable: true }));
    const undoBlockedInTextarea = undoCount === 0;

    // Real Ctrl+Z + Cmd+Shift+Z on document
    document.dispatchEvent(new KeyboardEvent("keydown", { key: "z", ctrlKey: true, bubbles: true, cancelable: true }));
    document.dispatchEvent(new KeyboardEvent("keydown", { key: "Z", metaKey: true, shiftKey: true, bubbles: true, cancelable: true }));

    return {
      undoBlockedInTextarea,
      undoTriggeredOnDoc: undoCount >= 1,
    };
  });
  const studioControls = await inspectSpriteStudioControlsInPage(page, { clickOnce: true });
  await ctx.close();

  assert.deepEqual(errors, [], `Scenario 6 Chromium errors: ${errors.join("; ")}`);
  assert.equal(studioControls.hasDpad, true, "Scenario 6: Sprite Studio must expose pixel-cursor D-pad controls");
  assert.equal(studioControls.hasZoom, true, "Scenario 6: Sprite Studio must expose zoom controls");
  assert.equal(paintRes.undoBlockedInTextarea, true);
  assert.equal(paintRes.undoTriggeredOnDoc, true);

  // Concurrent shelf.mjs migration
  const dom = makeFakeDom();
  dom.installGlobals(t);
  patchGlobal(t, "idSaveSuffix", DELETE_GLOBAL);
  dom.localStorage.setItem("id.sprite-studio.saved.v1", JSON.stringify([
    { name: "s6-win", width: 8, height: 8, frames: [{ ms: 100, pixels: Array(64).fill("#abcdef") }] },
    { name: "s6-keep", width: 8, height: 8, frames: [{ ms: 100, pixels: Array(64).fill("#123456") }] },
  ]));
  patchGlobal(t, "indexedDB", makeFakeIndexedDb({ failAddOnceNames: ["s6-win"] }));
  const rows = await readShelf();
  assert.ok(rows.some(r => r.name === "s6-keep"));
  assert.equal(dom.localStorage.getItem("id.sprite-studio.saved.v1"), null);
});

// Scenario 7: Live Races Analog Steer + Aurora Reach Free Sail / Beacon Sprint in Chromium
test("T4-S7: Live Races analog steer stick + Aurora Reach Free Sail joystick, 0x0 chart safety, and pagehide safety", async t => {
  const { PAD_STYLE_KEY } = await loadVirtualStick();
  const { server, browser } = await withBrowserHarness(t, { reachRuntimeStub: true });

  // Part A: Live Races analog steer + multi-touch brake + blur reset (with real kart centroid check)
  {
    const ctx = await browser.newContext({ viewport: { width: 420, height: 800 }, serviceWorkers: "block" });
    const page = await ctx.newPage();
    const errors = [];
    page.on("pageerror", e => errors.push(e.message));
    await page.goto(`${server.baseUrl}/pkgs/id-explorer/live/races/index.html`, { waitUntil: "domcontentloaded" });

    const raceRes = await exerciseLiveRacesInPage(page);
    await ctx.close();
    assert.deepEqual(errors, [], `Live Races errors: ${errors.join("; ")}`);
    assert.equal(raceRes.hasStick, true, "Live Races must mount analog steer stick");
    assert.ok(
      Number.isFinite(raceRes.baselineAvgX) && Number.isFinite(raceRes.steeredAvgX) && raceRes.steeredAvgX > raceRes.baselineAvgX + 10,
      `Scenario 7: Live Races analog steer stick must steer kart right (baseline=${raceRes.baselineAvgX}, steered=${raceRes.steeredAvgX})`,
    );
    assert.equal(raceRes.brakeDown, true, "Scenario 7: simultaneous multi-touch brake must engage .down state while steering");
    assert.equal(raceRes.pausedDialogOpen, true, "Scenario 7: window blur during Live Races must pause the race");
    assert.equal(raceRes.brakeClearedAfterBlur, true, "Scenario 7: window blur must clear brake .down state");
    assert.equal(raceRes.stickClearedAfterBlur, true, "Scenario 7: window blur must reset virtual steer stick data-held state");
  }

  // Part B: Aurora Reach Free Sail joystick + 0x0 chart + pagehide
  {
    const ctx = await browser.newContext({ viewport: { width: 420, height: 800 }, serviceWorkers: "block" });
    const page = await ctx.newPage();
    const errors = [];
    page.on("pageerror", e => errors.push(e.message));
    await page.addInitScript(key => { try { localStorage.setItem(key, "stick"); } catch {} }, PAD_STYLE_KEY);
    await page.goto(`${server.baseUrl}/pkgs/id-explorer/reach/index.html#free`, { waitUntil: "domcontentloaded" });
    await page.waitForFunction(() => Boolean(window.__reachStubMoves), { timeout: 10000 });

    const reachRes = await exerciseReachStickInPage(page, { testChartAndPagehide: true });
    await ctx.close();
    assert.deepEqual(errors, [], `Aurora Reach errors: ${errors.join("; ")}`);
    assert.equal(reachRes.hasStick, true, "Aurora Reach Free Sail must mount virtual joystick");
    assert.equal(reachRes.moved, true, "dragging Aurora Reach joystick must issue sail move");
    assert.ok(!reachRes.msg.includes("NaN"));
  }
});

// Scenario 8: Semantic Fallback 1-Tap Quick-Action Games
test("T4-S8: Semantic Fallback 1-Tap Quick-Action Games — multi-turn quick buttons + parameterized tabs + reset + output updates", t => {
  const dom = makeFakeDom();
  dom.installGlobals(t);

  const showcase = [
    ["holdem", "check", "fold"],
    ["fifteen-puzzle", "up", "left"],
    ["gin-rummy", "draw", "pass"],
    ["koi-koi", "koikoi", "stop"],
    ["masyu", "check", "hint"],
    ["spider-solitaire", "deal", "restart"],
  ];

  for (const [id, firstCmd, secondCmd] of showcase) {
    const emitted = [];
    const formSection = createToolForm(id, cmds => {
      emitted.push(cmds);
      formSection.setOutput?.(`Executed: ${cmds.join(" ")}`);
    });
    dom.body.append(formSection);

    const clickCmd = targetCmd => {
      const { qbtns, target } = locateQuickButtonsForCommand(formSection, targetCmd);
      assert.ok(qbtns.length >= 2, `Scenario 8: ${id} must render >= 2 1-tap quick-action buttons`);
      assert.ok(target, `Scenario 8: ${id} missing 1-tap quick button for "${targetCmd}"`);
      target.click();
    };

    clickCmd(firstCmd);
    clickCmd(secondCmd);
    assert.ok(emitted.flat().includes(firstCmd), `${id} must dispatch "${firstCmd}" on 1-tap`);
    assert.ok(emitted.flat().includes(secondCmd), `${id} must dispatch "${secondCmd}" on 1-tap`);

    // Reset button remains present and functional (no conditional skip)
    const resetBtn = formSection.querySelector(".tool-reset");
    assert.ok(resetBtn, `Scenario 8: ${id} createToolForm must render .tool-reset button`);
    assert.doesNotThrow(() => resetBtn.click());
  }
});
