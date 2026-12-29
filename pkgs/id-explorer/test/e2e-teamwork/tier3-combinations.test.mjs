// Tier 3 — Cross-Feature Pairwise Combinations (10 combination tests across F1–F21).
// Verifies pairwise integration between CLI sprites, virtual sticks, playhouse,
// touch screens, gallery cover thumbnails, build-starter staging, Super Hotel,
// Sprite Studio, Store discovery/publish, and id-sprites + graph referenceSprite.

import test from "node:test";
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync } from "node:fs";
import { register } from "node:module";
import os from "node:os";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";
import { pathToFileURL } from "node:url";

import {
  createGridCanvas,
  extractTextGrid,
  computeGridLayout,
} from "../../player/club/grid-canvas.mjs";
import { draw as drawPlayhouse } from "../../player/club/playhouse.mjs";
import { createTouch, touchScreen, touchBoards } from "../../player/touch/view.mjs";
import { installHold } from "../../player/hold.mjs";
import { defaultDeck, installDefaultHold } from "../../player/default-controls.mjs";
import { SuperWorld } from "../../super/world.mjs";
import { openAdminMenu } from "../../super/admin.mjs";
import { warehouse } from "../../super/tube.mjs";
import { tapTarget, DRAG_RUN_PX } from "../../super/controls.mjs";
import { discoverCatalog } from "../../src/store.mjs";
import { putRelease, publishForm } from "../../store/publish.mjs";
import { graphResponse } from "../../src/graph.mjs";
import { catalogVersion, catalogSprite } from "../../src/sprite-catalog.mjs";
import { art } from "../../../id/packages/id-sprites/web/art.mjs";
import { readShelf } from "../../../id/apps/sprite-studio/studio/shelf.mjs";

import { CLI_FRAMES, TOUCH_FIXTURES } from "./helpers/fixtures.mjs";
import {
  makeD1Adapter,
  makeR2Mock,
  makeSuperWorldCtx,
  makeMockVisitor,
  makeRecorderCtx,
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
  ID_EXPLORER_DIR,
  ROC_WEB_DIR,
  withBrowserHarness,
} from "./helpers/browser-server.mjs";
import {
  verifySuperHudShowPadToggle,
  inspectSpriteStudioControlsInPage,
} from "./helpers/super-minigames.mjs";

// Register node:module hook so gallery.mjs (which imports ../midway.mjs) loads cleanly in Node.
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

// Combo 1: CLI sprites + grid-canvas + createVirtualStick (4way) driving rogue-fov-dungeon & sokoban
test("T3-C1: CLI sprites + grid-canvas + createVirtualStick (4way) drive rogue-fov-dungeon & sokoban frame transitions", async t => {
  await loadCliSprites();
  const { createVirtualStick } = await loadVirtualStick();
  const clock = makeManualClock();
  const dom = makeFakeDom({ clock });
  dom.installGlobals(t);

  for (const [id, frameA, frameB] of [
    ["rogue-fov-dungeon", CLI_FRAMES["rogue-fov-dungeon"], CLI_FRAMES["rogue-fov-dungeon-turn2"]],
    ["sokoban", CLI_FRAMES["sokoban"], CLI_FRAMES["sokoban"]],
  ]) {
    const draw = createGridCanvas(id, () => {});
    const pre = dom.document.createElement("pre");
    const stickHost = dom.document.createElement("div");
    dom.body.append(pre, stickHost);

    const emitted = [];
    const stick = createVirtualStick({
      container: stickHost,
      mode: "4way",
      repeatMs: 100,
      initialDelayMs: 200,
      onStep: payload => {
        emitted.push(...normalizeStepKeys(payload));
        // Simulate game turning a frame on input
        draw(pre, frameB, null, true);
      },
    });
    stick.element.setBoundingClientRect({ left: 0, top: 0, width: 100, height: 100 });

    assert.equal(draw(pre, frameA, null, true), true);
    stick.element.dispatchEvent(makePointerEvent("pointerdown", { pointerId: 1, clientX: 90, clientY: 50 }));
    clock.advance(250);
    stick.element.dispatchEvent(makePointerEvent("pointerup", { pointerId: 1, clientX: 90, clientY: 50 }));
    stick.destroy();

    assert.ok(emitted.includes("e"), `${id}: virtual stick must emit east ("e") direction`);
    const canvas = pre.querySelector("canvas");
    const grid = extractTextGrid(frameB, null);
    const cell = computeGridLayout({
      cols: grid.rows[0].length,
      rows: grid.rows.length,
      containerWidth: 480,
      viewportWidth: 1280,
      viewportHeight: 800,
    }).cell;
    const spriteRects = countGridSpriteRects(canvas._ctxRec, cell);
    assert.ok(canvas && spriteRects >= 10, `T3-C1: expected >= 10 sub-tile pixel-sprite rects for ${id} (got ${spriteRects})`);
    assert.equal(canvas._ctxRec.fills.some(f => String(f).toLowerCase() === "#132245"), false);
  }
});

// Combo 2: playhouse CLI sprites + hold.mjs continuous movement on bomber-arena & centipede-trail across themes
test("T3-C2: playhouse.mjs CLI sprites + hold.mjs continuous movement on bomber-arena & centipede-trail under dusk/mint/ember", async t => {
  await loadCliSprites();
  const clock = makeManualClock();
  const dom = makeFakeDom({ clock });
  dom.installGlobals(t);

  for (const id of ["bomber-arena", "centipede-trail"]) {
    const pad = dom.document.createElement("div");
    const btnD = dom.document.createElement("button");
    btnD.dataset.key = "d";
    pad.append(btnD);
    dom.body.append(pad);

    const steps = [];
    const cancel = installHold(pad, id, k => steps.push(k), () => true);
    btnD.dispatchEvent(makePointerEvent("pointerdown", { pointerId: 1 }));
    clock.advance(550);
    btnD.dispatchEvent(makePointerEvent("pointerup", { pointerId: 1 }));
    cancel.destroy();

    assert.ok(steps.length >= 2 && steps.every(k => k === "d"), `${id} hold.mjs must repeat "d"`);

    const themeSigs = new Set();
    for (const tiles of ["dusk", "mint", "ember"]) {
      const fakeCanvas = { midwayFigures: [] };
      const rec = makeRecorderCtx(fakeCanvas);
      const range = drawPlayhouse(rec.c, id, CLI_FRAMES[id].split("\n"), { tiles });
      assert.ok(Array.isArray(range));
      rec.balanced();
      const cellW = fakeCanvas.midwayFigures.find(f => f.kind === "cell")?.w ?? 26;
      const spriteRects = countPlayhouseSpriteRects(rec, cellW);
      assert.ok(spriteRects >= 10, `T3-C2: expected >= 10 playhouse sprite roundRects for ${id}/${tiles} (got ${spriteRects})`);
      themeSigs.add([...rec.colors].sort().join(","));
    }
    assert.equal(themeSigs.size, 3, `${id} must differentiate all 3 themes`);
  }
});

// Combo 3: touch/view drawTiles pixel sprites + createVirtualStick twin sticks on twinstick-arena & horde-survival
test("T3-C3: touch/view.mjs drawTiles pixel sprites + virtual sticks on twinstick-arena & horde-survival", async t => {
  await loadCliSprites();
  const { setPadStyle } = await loadVirtualStick();
  const clock = makeManualClock();
  const dom = makeFakeDom({ clock, viewportWidth: 420, viewportHeight: 800 });
  dom.installGlobals(t);
  setPadStyle("stick");

  for (const id of ["twinstick-arena", "horde-survival"]) {
    const sent = [];
    const touch = createTouch(id, { send: cmd => sent.push(cmd) });
    const surface = dom.document.createElement("div");
    dom.body.append(surface);
    const fix = TOUCH_FIXTURES[id];
    const boards = touchBoards(touchScreen(id, fix.records, fix.text));
    touch.paint(surface, fix.records, fix.text);

    const canvas = surface.querySelector("canvas");
    const spriteRects = countTouchSpriteRects(canvas, boards[0]);
    assert.ok(canvas && spriteRects >= 12, `T3-C3: ${id} must render >= 12 sub-tile pixel-sprite rects (got ${spriteRects})`);

    const sticks = findVirtualSticks(surface);
    assert.ok(sticks.length >= (id === "twinstick-arena" ? 2 : 1), `${id} must mount virtual stick(s)`);
    sticks[0].setBoundingClientRect({ left: 0, top: 0, width: 100, height: 100 });
    sticks[0].dispatchEvent(makePointerEvent("pointerdown", { pointerId: 1, clientX: 90, clientY: 50 }));
    clock.advance(250);
    sticks[0].dispatchEvent(makePointerEvent("pointerup", { pointerId: 1, clientX: 90, clientY: 50 }));
    touch.stop();
    assert.ok(sent.length >= 1, `${id} stick drag must emit command`);
  }
});

// Combo 4: build-starter.sh staging extraction + static-import walk for BOTH cli-sprites.mjs AND virtual-stick.mjs
test("T3-C4: build-starter.sh stages both player/club/cli-sprites.mjs and player/virtual-stick.mjs with 0 missing static imports", async () => {
  await loadCliSprites();
  await loadVirtualStick();

  const buildSh = readFileSync(path.join(ID_EXPLORER_DIR, "build-starter.sh"), "utf8");
  const tmpDir = mkdtempSync(path.join(os.tmpdir(), "e2e-stage-"));
  try {
    // Exact safe copy-line filter from pkgs/id-explorer/test/staged-imports.test.mjs:17-22:
    // excludes optional `cp -r store/screenshots`, `cp -r store/cabinet-icons`, and WASM build artifacts,
    // while staging all player, store, super, community, src, and $web/web runtime files.
    const copies = buildSh
      .split("\n")
      .map(line => line.trim())
      .filter(line =>
        /^(?:mkdir -p "\$dest\/(?:player|store|super)|cp -r community\/|cp (?:player|store|super|src)\/|cp "\$web\/web\/"\{renderer|cp "\$dest\/runtime\.mjs"|cp \.\.\/id\/examples\/roc-web-wasm\/web\/runtime\.mjs)/.test(line),
      );
    execFileSync(
      "bash",
      [
        "-euo",
        "pipefail",
        "-c",
        'dest="$1"; web=../id/examples/roc-web-wasm; mkdir -p "$dest"/{community,realms}\n' + copies.join("\n"),
        "stage",
        tmpDir,
      ],
      { cwd: ID_EXPLORER_DIR },
    );

    assert.ok(
      existsSync(path.join(tmpDir, "player", "club", "cli-sprites.mjs")),
      "F15: build-starter.sh must stage player/club/cli-sprites.mjs",
    );
    assert.ok(
      existsSync(path.join(tmpDir, "player", "virtual-stick.mjs")),
      "F21: build-starter.sh must stage player/virtual-stick.mjs",
    );

    const PAGES = ["player", "store", "super"];
    const generated = new Set([...buildSh.matchAll(/--outfile="\$dest\/([^"]+)"/g)].map(m => m[1]));
    const missing = [];
    const walk = folder =>
      readdirSync(folder, { withFileTypes: true }).flatMap(entry =>
        entry.isDirectory() ? walk(path.join(folder, entry.name)) : [path.join(folder, entry.name)],
      );

    for (const page of PAGES) {
      for (const file of walk(path.join(tmpDir, page)).filter(name => name.endsWith(".mjs"))) {
        const text = readFileSync(file, "utf8");
        for (const [, spec] of text.matchAll(
          /^\s*(?:import|export)\b(?!\s*\()[^;'"()]*?(?:\bfrom\s*)?["'](\.{1,2}\/[^"'?]+)(?:\?[^"']*)?["']/gm,
        )) {
          const target = path.relative(tmpDir, path.resolve(path.dirname(file), spec));
          if (!PAGES.includes(target.split("/")[0]) && !target.startsWith("community/")) continue;
          if (!generated.has(target) && !existsSync(path.join(tmpDir, target))) {
            missing.push(`${path.relative(tmpDir, file)} -> ${target}`);
          }
        }
      }
    }
    assert.deepEqual([...new Set(missing)].sort(), [], `staged build has missing static imports:\n${missing.join("\n")}`);
  } finally {
    rmSync(tmpDir, { recursive: true, force: true });
  }
});

// Combo 5: gallery.mjs thumbnail() live drawImage cover generation for newly extracted grid-canvas & playhouse games
test("T3-C5: gallery.mjs thumbnail() generates live drawImage covers for newly extracted grid-canvas & playhouse games", async t => {
  await loadCliSprites();
  const dom = makeFakeDom();
  dom.installGlobals(t);

  const ids = [
    ["defender-scroll", CLI_FRAMES["defender-scroll"]],
    ["sonar-hunt", CLI_FRAMES["sonar-hunt"]],
    ["lunar-lander", CLI_FRAMES["lunar-lander"]],
    ["tempest-tunnel", CLI_FRAMES["tempest-tunnel"]],
    ["cart-runner", CLI_FRAMES["cart-runner-json"]],
    ["bomber-arena", CLI_FRAMES["bomber-arena"]],
    ["centipede-trail", CLI_FRAMES["centipede-trail"]],
  ];

  for (const [id, opening] of ids) {
    const game = midway.get(id) ?? null;
    const coverEl = thumbnail(id, game, opening, 240);
    const coverCanvas = coverEl.querySelector("canvas");
    assert.ok(coverCanvas && coverCanvas._ctxRec, `expected cover canvas for ${id}`);
    assert.ok(
      coverCanvas._ctxRec.images.length >= 1,
      `T3-C5: gallery.thumbnail("${id}") must blit live rendered source via drawImage (not drawCoverFallback)`,
    );
  }
});

// Combo 6: CLI token emission invariance across defaultDeck buttons, createVirtualStick, and hold.mjs
test("T3-C6: CLI token emission invariance — defaultDeck buttons, createVirtualStick, and hold.mjs emit identical tokens", async t => {
  const { createVirtualStick } = await loadVirtualStick();
  const clock = makeManualClock();
  const dom = makeFakeDom({ clock });
  dom.installGlobals(t);

  const mapToArrow = { n: "ArrowUp", s: "ArrowDown", w: "ArrowLeft", e: "ArrowRight" };

  // 1. defaultDeck + installDefaultHold
  const deck = defaultDeck({ adapted: false, kind: "text", text: "" });
  const pad = dom.document.createElement("div");
  for (const item of deck.keys.filter(k => k.group === "nav")) {
    const b = dom.document.createElement("button");
    b.dataset.key = item.key;
    pad.append(b);
  }
  dom.body.append(pad);
  const deckTokens = [];
  const cancelDef = installDefaultHold(pad, k => deckTokens.push(k), () => true);
  pad.children[0].dispatchEvent(makePointerEvent("pointerdown", { pointerId: 1 }));
  pad.children[0].dispatchEvent(makePointerEvent("pointerup", { pointerId: 1 }));
  cancelDef.destroy();

  // 2. createVirtualStick (4way) mapped through the exact Arrow key map
  const host = dom.document.createElement("div");
  dom.body.append(host);
  const stickTokens = [];
  const stick = createVirtualStick({
    container: host,
    mode: "4way",
    onStep: payload => { for (const k of normalizeStepKeys(payload)) stickTokens.push(mapToArrow[k]); },
  });
  stick.element.setBoundingClientRect({ left: 0, top: 0, width: 100, height: 100 });
  stick.element.dispatchEvent(makePointerEvent("pointerdown", { pointerId: 2, clientX: 50, clientY: 10 }));
  stick.element.dispatchEvent(makePointerEvent("pointerup", { pointerId: 2, clientX: 50, clientY: 10 }));
  stick.destroy();

  assert.deepEqual(stickTokens, deckTokens, "4way stick and defaultDeck button must emit identical ArrowUp token");
  assert.deepEqual(stickTokens, ["ArrowUp"]);
});

// Combo 7: Super Hotel combined workflow (SuperWorld + tube.abort + admin serialized rotate-arcade + multitouch + showPad HUD)
test("T3-C7: Super Hotel combined workflow — SuperWorld admin teleport, tube.abort, serialized rotate-arcade, multitouch drag, showPad HUD", async t => {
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
  const adminWs = makeMockVisitor(rootId, { rootAdmin: true });
  ctx.acceptWebSocket(adminWs);
  await world.webSocketMessage(adminWs, JSON.stringify({ type: "hi", key: "a".repeat(36), name: "Root" }));

  // Start tube ride & abort on admin teleport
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
    catalog: [{ id: "g0", title: "G0" }],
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

  const tubeObj = floor.objects(0, 0).find(o => o.kind === "tube");
  floor.act(tubeObj); floor.act(tubeObj); floor.act(tubeObj);
  X.value = 1; Y.value = 0;
  form.onsubmit({ preventDefault() {} });
  assert.equal(floor.riding(), true);

  // Wire openAdminMenu directly to SuperWorld DO
  let reqSeq = 1;
  let resolveRotateDone;
  const rotateDone = new Promise(r => { resolveRotateDone = r; });
  const adminPanel = makeNode("div");
  openAdminMenu({
    panel: () => adminPanel,
    player: { id: rootId, x: player.x, y: player.y },
    people: () => [],
    room: () => "Warehouse",
    read: (_k, f) => f,
    onClose: () => {},
    admin: {
      isAdmin: () => true,
      isOwner: () => true,
      async request(cmd) {
        const request = reqSeq++;
        await world.webSocketMessage(adminWs, JSON.stringify({ type: "admin", request, ...cmd }));
        const reply = adminWs.packets.find(p => p.type === "admin" && p.request === request);
        const recover = adminWs.packets.find(p => p.type === "recover" && p.teleported);
        if (recover) {
          player.x = recover.x;
          player.y = recover.y;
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

  assert.equal(floor.riding(), false, "admin teleport must abort active tube ride");

  // Multitouch primary drag survives secondary finger
  const drags = [];
  const canvas = { setPointerCapture() {} };
  tapTarget(canvas, () => true, () => {}, e => e, (dx, dy, tier) => drags.push([dx, dy, tier]));
  canvas.onpointerdown({ pointerId: 1, isPrimary: true, button: 0, clientX: 100, clientY: 100 });
  canvas.onpointermove({ pointerId: 1, isPrimary: true, clientX: 100 + DRAG_RUN_PX + 10, clientY: 100 });
  const beforeSec = drags.length;
  canvas.onpointerdown({ pointerId: 2, isPrimary: false, button: 0, clientX: 220, clientY: 100 });
  canvas.onpointerup({ pointerId: 2, isPrimary: false, clientX: 220, clientY: 100 });
  assert.equal(drags.slice(beforeSec).filter(d => d[2] === null).length, 0, "F7: secondary finger must not cancel drag");

  // Verify quick showPad HUD toggle behaviorally in Chromium (F20)
  const { server, browser } = await withBrowserHarness(t);
  await verifySuperHudShowPadToggle(browser, server.baseUrl);
});

// Combo 8: Sprite Studio combined workflow (Chromium pixel D-pad + zoom + throwing capture + undo/redo + shelf ConstraintError migration)
test("T3-C8: Sprite Studio combined workflow — pixel D-pad, zoom, throwing capture, undo/redo, and shelf ConstraintError migration", async t => {
  await loadVirtualStick();
  const { server, browser } = await withBrowserHarness(t);

  // Part A: Real Chromium session
  const ctx = await browser.newContext({ viewport: { width: 420, height: 800 }, serviceWorkers: "block" });
  const page = await ctx.newPage();
  const pageErrors = [];
  page.on("pageerror", e => pageErrors.push(e.message));
  await page.goto(`${server.baseUrl}/pkgs/id/apps/sprite-studio/studio/index.html`, { waitUntil: "domcontentloaded" });
  await page.waitForSelector("#draw");

  await page.evaluate(() => {
    const canvas = document.getElementById("draw");
    canvas.setPointerCapture = () => { throw new DOMException("Invalid", "InvalidStateError"); };
    const rect = canvas.getBoundingClientRect();
    canvas.dispatchEvent(new PointerEvent("pointerdown", {
      bubbles: true, cancelable: true, isPrimary: true, button: 0, pointerId: 1,
      clientX: rect.left + 4, clientY: rect.top + 4,
    }));
    canvas.dispatchEvent(new PointerEvent("pointerup", {
      bubbles: true, cancelable: true, isPrimary: true, button: 0, pointerId: 1,
      clientX: rect.left + 4, clientY: rect.top + 4,
    }));
    document.dispatchEvent(new KeyboardEvent("keydown", { key: "z", ctrlKey: true, bubbles: true, cancelable: true }));
    document.dispatchEvent(new KeyboardEvent("keydown", { key: "Z", ctrlKey: true, shiftKey: true, bubbles: true, cancelable: true }));
  });
  const browserRes = await inspectSpriteStudioControlsInPage(page);
  await ctx.close();
  assert.deepEqual(pageErrors, []);
  assert.equal(browserRes.hasDpad, true, "F20: Sprite Studio pixel D-pad must exist");
  assert.equal(browserRes.hasZoom, true, "F20: Sprite Studio zoom controls must exist");

  // Part B: shelf.mjs concurrent ConstraintError migration
  const dom = makeFakeDom();
  dom.installGlobals(t);
  patchGlobal(t, "idSaveSuffix", DELETE_GLOBAL);
  dom.localStorage.setItem("id.sprite-studio.saved.v1", JSON.stringify([
    { name: "combo-a", width: 8, height: 8, frames: [{ ms: 100, pixels: Array(64).fill("#ffffff") }] },
    { name: "combo-b", width: 8, height: 8, frames: [{ ms: 100, pixels: Array(64).fill("#112233") }] },
  ]));
  patchGlobal(t, "indexedDB", makeFakeIndexedDb({ failAddOnceNames: ["combo-a"] }));

  const migrated = await readShelf();
  assert.ok(migrated.some(r => r.name === "combo-b"), "F8: shelf migration must survive ConstraintError");
});

// Combo 9: Store discovery + publish + catalog integrity
test("T3-C9: Store discovery + catalog.py --check + putRelease non-JSON resilience + publishForm preview staleness", async t => {
  const check = spawnSync("python3", ["catalog.py", "--check"], { cwd: ID_EXPLORER_DIR, encoding: "utf8", timeout: 30000 });
  assert.equal(check.status, 0, `catalog.py --check failed: ${check.stderr}`);
  assert.match(check.stdout || "", /Found \d+ ID apps/);
  assert.doesNotMatch(check.stderr || "", /Regenerate packaged\.json/i);

  const { apps: catalog } = discoverCatalog();
  const atlas = catalog.find(a => a.id === "atlas-notes");
  assert.ok(atlas?.hosts?.stdio?.cliCommands?.includes("restart"), "atlas-notes must include restart");

  patchGlobal(t, "location", { href: "https://id.test/try/store/" });
  patchGlobal(t, "fetch", async () => new Response("<html>502</html>", { status: 502, headers: { "content-type": "text/html" } }));

  await assert.rejects(
    () => putRelease({ op: "prepare", file: new Uint8Array([1]) }, async () => ({ upload: "c9" })),
    err => !(err instanceof SyntaxError),
  );

  // Real publishForm out-of-order async file preview staleness check (F9)
  const listeners = new WeakMap();
  const makeStub = (tag, extra = {}) => ({
    tagName: tag.toUpperCase(),
    className: "",
    textContent: "",
    innerHTML: "",
    value: "",
    disabled: false,
    hidden: false,
    files: [],
    children: [],
    parentElement: { hidden: false },
    attributes: new Map(),
    setAttribute(k, v) { this.attributes.set(k, String(v)); },
    getAttribute(k) { return this.attributes.get(k) ?? null; },
    append(...xs) { this.children.push(...xs); },
    replaceChildren(...xs) { this.children = [...xs]; },
    add(o) { this.children.push(o); },
    remove() {},
    focus() {},
    addEventListener(ev, fn) {
      if (!listeners.has(this)) listeners.set(this, new Map());
      const m = listeners.get(this);
      if (!m.has(ev)) m.set(ev, []);
      m.get(ev).push(fn);
    },
    async dispatch(ev) {
      for (const fn of listeners.get(this)?.get(ev) ?? []) await fn({ preventDefault() {}, target: this });
    },
    ...extra,
  });
  const releaseField = makeStub("input", { type: "file" });
  const previewEl = makeStub("small");
  const formStub = makeStub("form", {
    elements: { namedItem: name => (name === "release" ? releaseField : makeStub("input")) },
    querySelector: sel => (sel === ".pub-preview" ? previewEl : makeStub("div")),
    querySelectorAll: () => [],
  });
  patchGlobal(t, "document", { createElement: tag => (tag === "form" ? formStub : makeStub(tag)) });
  patchGlobal(t, "Option", function FakeOption(text = "", value = text) {
    return makeStub("option", { textContent: String(text), value: String(value) });
  });

  publishForm(makeStub("div"), { actor: { id: "u-c9" }, maxPackageBytes: 1048576, namespaces: [] }, async () => ({}), null, async () => ({}));
  let resolveSlow;
  const slowFile = { name: "old.bin", size: 16, arrayBuffer: () => new Promise(r => { resolveSlow = r; }) };
  const fastFile = { name: "new.bin", size: 4, arrayBuffer: () => Promise.resolve(new Uint8Array([1, 2, 3, 4]).buffer) };
  releaseField.files = [slowFile];
  const pSlow = releaseField.dispatch("change");
  releaseField.files = [fastFile];
  await releaseField.dispatch("change");
  const fastPreview = previewEl.textContent;
  assert.ok(fastPreview.includes("sha256"), `T3-C9: expected fast file preview summary, got "${fastPreview}"`);
  resolveSlow(new Uint8Array(16).fill(7).buffer);
  await pSlow;
  await new Promise(r => setImmediate(r));
  assert.equal(previewEl.textContent, fastPreview, "T3-C9: stale slow file preview must not overwrite newer selection");
});

// Combo 10: id-sprites 24x24 catalog + sprite-catalog.mjs catalogVersion + src/graph.mjs sharded referenceSprite resolution
test("T3-C10: id-sprites 24x24 catalog + sprite-catalog.mjs catalogVersion + src/graph.mjs sharded referenceSprite", async () => {
  assert.ok(art.length > 345, `F16: expected > 345 stock sprites (got ${art.length})`);
  assert.notEqual(catalogVersion, "id-sprites-2026-12-13-v1");

  const newest = art[art.length - 1];
  const resolved = await catalogSprite(newest.name);
  assert.ok(resolved && resolved.name === newest.name);

  // Materialize the new stock sprite via src/graph.mjs sharded ?room=sprites&reference=1
  const db0 = makeD1Adapter(new DatabaseSync(":memory:"));
  const dbSprites = makeD1Adapter(new DatabaseSync(":memory:"));
  const env = {
    GRAPH: db0,
    GRAPH_SHARD_SPRITES: dbSprites,
    GRAPH_BLOBS: makeR2Mock(),
    GRAPH_SHARDS: JSON.stringify({
      shards: [
        { id: "GRAPH", binding: "GRAPH", epoch: 1, state: "active" },
        { id: "GRAPH_SHARD_SPRITES", binding: "GRAPH_SHARD_SPRITES", epoch: 1, state: "active" },
      ],
      rooms: { sprites: "GRAPH_SHARD_SPRITES" },
    }),
  };

  const body = JSON.stringify({ reference: newest.name });
  const req = new Request("https://id.test/try/graph/api?room=sprites&reference=1", {
    method: "POST",
    headers: {
      origin: "https://id.test",
      "content-type": "application/json",
      "content-length": String(Buffer.byteLength(body)),
    },
    body,
  });
  const res = await graphResponse(req, env, { id: "u-" + "a".repeat(64), name: "Alice" }, () => true);
  assert.equal(res.status, 200, `referenceSprite on sharded GRAPH_SHARD_SPRITES must succeed (got ${res.status})`);
  const json = await res.json();
  assert.ok(json.id, "referenceSprite must return canonical blob id");
});
