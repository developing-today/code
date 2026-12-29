// Tier 5 — Adversarial Coverage Hardening Suite (22 targeted adversarial regression tests).
// Exercises real production modules under malformed inputs, re-entrancy, lifecycle teardown,
// multi-touch pointer races, collapsed/NaN rects, coercion attacks, and harness invariants.

import test from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, readdirSync, rmSync } from "node:fs";
import { register } from "node:module";
import { tmpdir } from "node:os";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";
import { pathToFileURL } from "node:url";

import { wireBoard } from "../../player/club/tap.mjs";
import { createTouch } from "../../player/touch/view.mjs";
import { draw as drawPlayhouse } from "../../player/club/playhouse.mjs";
import {
  resolveCliGameType,
  resolveCliSprite,
  drawPixelSprite,
} from "../../player/club/cli-sprites.mjs";
import {
  createGridCanvas,
  extractGameGrid,
  extractTextGrid,
  computeExteriorVoid,
  tilePalette,
  drawCoverFallback,
  unwrapScreenText,
} from "../../player/club/grid-canvas.mjs";
import {
  createToolForm,
  collectQuickActions,
  fieldType,
  schemaToJobs,
} from "../../player/touch/tool-form.mjs";
import { safeText } from "../../player/touch/tools.mjs";
import { catalogSprite } from "../../src/sprite-catalog.mjs";
import { installArcade, installHold, installThrust } from "../../player/hold.mjs";
import { createTerminal, createTranscript } from "../../player/default-controls.mjs";
import { createVirtualStick } from "../../player/virtual-stick.mjs";
import { portraitV3 } from "../../community/portraits.mjs";
import { createPoolAnimator } from "../../super/backroom.mjs";
import { worldAt } from "../../reach/sea.mjs";
import { pollGamepad, tapTarget } from "../../super/controls.mjs";
import { publishForm } from "../../store/publish.mjs";

import {
  makeFakeDom,
  makeManualClock,
  makePointerEvent,
  makeRecorderCtx,
  makeFullCanvasCtx,
  makeD1Adapter,
  countGridSpriteRects,
  patchGlobal,
  registerCleanup,
} from "./helpers/doubles.mjs";
import { withBrowserHarness, ID_EXPLORER_DIR, ROC_WEB_DIR } from "./helpers/browser-server.mjs";
import { CLI_FRAMES, TOUCH_FIXTURES } from "./helpers/fixtures.mjs";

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

// ============================================================================
// T5-TAP-1: tap.mjs off-canvas lift deadlock, negative/NaN rect & unwire cleanup
// ============================================================================
test("T5-TAP-1: tap.mjs wireBoard recovers from off-canvas lift/lostpointercapture/blur, rejects negative rects, and unwires window listeners", t => {
  const dom = makeFakeDom();
  dom.installGlobals(t);

  const canvas = dom.document.createElement("canvas");
  canvas.setBoundingClientRect({ left: 0, top: 0, width: 480, height: 288 });
  canvas.midwayFigures = [{ kind: "cell", value: "0,0", selected: true, x: 240, y: 144, w: 80, h: 80 }];
  dom.body.append(canvas);

  const sent = [];
  const unwire = wireBoard(canvas, "test-board", () => "", k => sent.push(k));

  // 1. Touch down on canvas (pointerId 1), then release off-canvas via window pointerup (no canvas pointerup)
  canvas.dispatchEvent(makePointerEvent("pointerdown", { pointerId: 1, pointerType: "touch", clientX: 240, clientY: 144 }));
  dom.window.dispatchEvent(makePointerEvent("pointerup", { pointerId: 1, pointerType: "touch", clientX: 900, clientY: 900 }));

  // Fresh touch tap (pointerId 2) must NOT be deadlocked
  canvas.dispatchEvent(makePointerEvent("pointerdown", { pointerId: 2, pointerType: "touch", clientX: 240, clientY: 144 }));
  canvas.dispatchEvent(makePointerEvent("pointerup", { pointerId: 2, pointerType: "touch", clientX: 242, clientY: 144 }));
  assert.deepEqual(sent, ["x"], "touch tap after off-canvas window pointerup must succeed");

  // 2. Touch down (pointerId 3), then lostpointercapture -> fresh swipe (pointerId 4) must work
  canvas.dispatchEvent(makePointerEvent("pointerdown", { pointerId: 3, pointerType: "touch", clientX: 240, clientY: 144 }));
  canvas.dispatchEvent(makePointerEvent("lostpointercapture", { pointerId: 3, pointerType: "touch" }));
  canvas.dispatchEvent(makePointerEvent("pointerdown", { pointerId: 4, pointerType: "touch", clientX: 200, clientY: 144 }));
  canvas.dispatchEvent(makePointerEvent("pointerup", { pointerId: 4, pointerType: "touch", clientX: 260, clientY: 144 }));
  assert.deepEqual(sent, ["x", "d"], "swipe after lostpointercapture must succeed");

  // 3. Touch down (pointerId 5), then window blur -> fresh tap (pointerId 6) must work
  canvas.dispatchEvent(makePointerEvent("pointerdown", { pointerId: 5, pointerType: "touch", clientX: 240, clientY: 144 }));
  dom.window.dispatchEvent(new Event("blur"));
  canvas.dispatchEvent(makePointerEvent("pointerdown", { pointerId: 6, pointerType: "touch", clientX: 240, clientY: 144 }));
  canvas.dispatchEvent(makePointerEvent("pointerup", { pointerId: 6, pointerType: "touch", clientX: 240, clientY: 144 }));
  assert.deepEqual(sent, ["x", "d", "x"], "tap after window blur must succeed");

  // 4. Negative and NaN bounding rects must be rejected (zero dispatches)
  const countBeforeBadRect = sent.length;
  canvas.setBoundingClientRect({ left: 0, top: 0, width: -480, height: -288 });
  canvas.dispatchEvent(makePointerEvent("click", { pointerType: "mouse", clientX: -240, clientY: -144 }));
  canvas.setBoundingClientRect({ left: NaN, top: 0, width: 480, height: 288 });
  canvas.dispatchEvent(makePointerEvent("click", { pointerType: "mouse", clientX: 240, clientY: 144 }));
  assert.equal(sent.length, countBeforeBadRect, "negative and NaN bounding rects must never dispatch commands");

  // 5. Foreign lostpointercapture(pointerId: 99) must NOT cancel active pointerId: 1
  canvas.setBoundingClientRect({ left: 0, top: 0, width: 480, height: 288 });
  const beforeForeignLpc = sent.length;
  canvas.dispatchEvent(makePointerEvent("pointerdown", { pointerId: 1, pointerType: "touch", clientX: 240, clientY: 144 }));
  canvas.dispatchEvent(makePointerEvent("lostpointercapture", { pointerId: 99, pointerType: "touch" }));
  canvas.dispatchEvent(makePointerEvent("pointerup", { pointerId: 1, pointerType: "touch", clientX: 240, clientY: 144 }));
  assert.deepEqual(sent.slice(beforeForeignLpc), ["x"], "foreign lostpointercapture must not cancel active pointerId 1");

  // 6. unwire() removes all window listeners cleanly
  unwire();
  assert.equal(dom.window.listenerCount(), 0, "unwire() must remove all window listeners");

  // 7. Null viewFn() on velvet-twenty-one must never throw TypeError
  const vCanvas = dom.document.createElement("canvas");
  vCanvas.setBoundingClientRect({ left: 0, top: 0, width: 480, height: 288 });
  vCanvas.midwayFigures = [{ kind: "card", value: "A", selected: true, x: 240, y: 200, w: 60, h: 80 }];
  dom.body.append(vCanvas);
  const vSent = [];
  const unwireV = wireBoard(vCanvas, "velvet-twenty-one", () => null, k => vSent.push(k));
  assert.doesNotThrow(() => {
    vCanvas.dispatchEvent(makePointerEvent("click", { pointerType: "mouse", clientX: 240, clientY: 200 }));
  }, "velvet-twenty-one click with null viewFn() must not throw");
  assert.deepEqual(vSent, []);
  unwireV();
});

// ============================================================================
// T5-TWINSTICK-1: twinstick-arena inactive release, no lastSector poisoning & re-entrant game-over
// ============================================================================
test("T5-TWINSTICK-1: twinstick-arena sends stop on inactive release, avoids inactive lastSector poisoning, and survives re-entrant game-over", t => {
  const clock = makeManualClock();
  const dom = makeFakeDom({ clock });
  dom.installGlobals(t);
  dom.localStorage.setItem("id.player.pad-style.v1", "stick");

  const surface = dom.document.createElement("div");
  dom.body.append(surface);

  const sent = [];
  let isActive = true;
  let triggerGameOverOnNext = false;
  let touch;
  const twinstick = TOUCH_FIXTURES["twinstick-arena"];
  const liveRecords = twinstick.records;
  const lostRecords = { ...liveRecords, phase: "lost", hp: 0 };

  touch = createTouch("twinstick-arena", {
    send: cmds => {
      sent.push(cmds);
      if (triggerGameOverOnNext) {
        triggerGameOverOnNext = false;
        touch.paint(surface, lostRecords, "GAME OVER");
      }
    },
    active: () => isActive,
  });

  touch.paint(surface, liveRecords, twinstick.text);
  const sticks = surface.querySelectorAll(".virtual-stick");
  assert.equal(sticks.length, 2, "twinstick-arena mounts Move and Fire sticks");
  sticks[0].setBoundingClientRect({ left: 0, top: 0, width: 100, height: 100 });
  sticks[1].setBoundingClientRect({ left: 200, top: 0, width: 100, height: 100 });

  // 1. Hold Move stick NE while active -> flip active false (pause) -> release -> MUST send ["move stop"]
  sticks[0].dispatchEvent(makePointerEvent("pointerdown", { pointerId: 1, clientX: 85, clientY: 15 }));
  assert.deepEqual(sent.at(-1), ["move ne"]);
  isActive = false;
  const beforePauseRelease = sent.length;
  sticks[0].dispatchEvent(makePointerEvent("pointerup", { pointerId: 1, clientX: 85, clientY: 15 }));
  assert.deepEqual(sent.slice(beforePauseRelease), [["move stop"]], "releasing a moving stick while paused must emit move stop");

  // 2. Same for blur on Fire stick while paused
  isActive = true;
  sticks[1].dispatchEvent(makePointerEvent("pointerdown", { pointerId: 2, clientX: 285, clientY: 15 }));
  assert.deepEqual(sent.at(-1), ["fire ne"]);
  isActive = false;
  const beforeBlur = sent.length;
  dom.window.dispatchEvent(new Event("blur"));
  assert.deepEqual(sent.slice(beforeBlur), [["fire stop"]], "blurring while fire stick is held must emit fire stop");

  // 3. Inactive gesture must NOT poison lastSector for subsequent active gesture in same sector ("sw")
  const beforeInactiveDrag = sent.length;
  sticks[0].dispatchEvent(makePointerEvent("pointerdown", { pointerId: 3, clientX: 15, clientY: 85 }));
  sticks[0].dispatchEvent(makePointerEvent("pointerup", { pointerId: 3, clientX: 15, clientY: 85 }));
  assert.deepEqual(sent.slice(beforeInactiveDrag), [], "inactive drag must emit 0 commands");

  isActive = true;
  const beforeSameSector = sent.length;
  sticks[0].dispatchEvent(makePointerEvent("pointerdown", { pointerId: 4, clientX: 15, clientY: 85 }));
  assert.deepEqual(sent.slice(beforeSameSector), [["move sw"]], "same sector after inactive drag must not be suppressed");
  sticks[0].dispatchEvent(makePointerEvent("pointerup", { pointerId: 4, clientX: 15, clientY: 85 }));
  assert.deepEqual(sent.at(-1), ["move stop"]);

  // 4. Re-entrant game-over inside send() during stick onChange cleans up with zero leaks
  triggerGameOverOnNext = true;
  sticks[0].dispatchEvent(makePointerEvent("pointerdown", { pointerId: 5, clientX: 90, clientY: 50 }));
  assert.equal(surface.querySelectorAll(".virtual-stick").length, 0, "re-entrant game-over tears down sticks");
  assert.equal(dom.window.listenerCount(), 0, "zero leaked window listeners after re-entrant game-over");
  assert.equal(dom.document.listenerCount(), 0, "zero leaked document listeners after re-entrant game-over");
  assert.equal(clock.activeCount, 0, "zero leaked timers after re-entrant game-over");

  touch.stop();
});

// ============================================================================
// T5-PLAYHOUSE-1: playhouse.mjs non-string/null-proto/TOCTOU theme & line hardening
// ============================================================================
test("T5-PLAYHOUSE-1: playhouse.mjs draw() falls back to themes.dusk for non-string/TOCTOU/null-proto themes and survives non-string lines", () => {
  const lines = CLI_FRAMES["bomber-arena"].split("\n");
  const duskRec = makeRecorderCtx();
  drawPlayhouse(duskRec.c, "bomber-arena", lines, { tiles: "dusk" });
  duskRec.balanced();
  const expectedDuskColors = [...duskRec.colors].sort();

  let toctouCalls = 0;
  const badThemes = [
    ["mint"],
    { toString: () => "ember" },
    Object.create(null),
    { toString() { throw new Error("boom"); } },
    { toString() { return toctouCalls++ === 0 ? "mint" : "nonexistent"; } },
    "__proto__",
    "constructor",
    Symbol("mint"),
    42,
    null,
  ];

  for (const bad of badThemes) {
    const rec = makeRecorderCtx();
    assert.doesNotThrow(() => drawPlayhouse(rec.c, "bomber-arena", lines, { tiles: bad }));
    rec.balanced();
    assert.deepEqual(
      [...rec.colors].sort(),
      expectedDuskColors,
      "malformed/non-string theme must fall back identically to themes.dusk",
    );
  }

  // Non-string / null-prototype / Symbol items inside lines array must never throw
  const hostileLines = [Object.create(null), ...lines.slice(1), Symbol("row"), { toString() { throw new Error("row boom"); } }];
  const recHostile = makeRecorderCtx();
  assert.doesNotThrow(() => drawPlayhouse(recHostile.c, "bomber-arena", hostileLines, { tiles: "dusk" }));
  recHostile.balanced();

  // Case-insensitive EPIDEMIC-GRID must match lowercase epidemic-grid pixel sprite count on '.' cells
  const epidemicLines = [
    "EPIDEMIC GRID  Day 3",
    " . . * . o .",
    " . * . o . .",
    ">o . . . * .",
    " . . o . . .",
  ];
  const lowerRec = makeRecorderCtx();
  const upperRec = makeRecorderCtx();
  drawPlayhouse(lowerRec.c, "epidemic-grid", epidemicLines, { tiles: "dusk" });
  drawPlayhouse(upperRec.c, "EPIDEMIC-GRID", epidemicLines, { tiles: "dusk" });
  lowerRec.balanced();
  upperRec.balanced();
  const lowerSprites = lowerRec.roundRects.filter(r => r.r === 0).length;
  const upperSprites = upperRec.roundRects.filter(r => r.r === 0).length;
  assert.ok(lowerSprites > 0, "epidemic-grid must render pixel sprites");
  assert.equal(upperSprites, lowerSprites, "EPIDEMIC-GRID must render identical r===0 sprite count to epidemic-grid");

  // Null-prototype / Symbol id must never throw
  const nullIdRec = makeRecorderCtx();
  assert.doesNotThrow(() => drawPlayhouse(nullIdRec.c, Object.create(null), lines, { tiles: "dusk" }));
  assert.doesNotThrow(() => drawPlayhouse(nullIdRec.c, Symbol("id"), lines, { tiles: "dusk" }));
  nullIdRec.balanced();
});

// ============================================================================
// T5-CLISPRITES-1: cli-sprites.mjs coercion safety, epidemic-grid case & extreme draw coords
// ============================================================================
test("T5-CLISPRITES-1: cli-sprites.mjs handles null-proto/Symbol coercion, case-insensitive epidemic-grid '.', and extreme finite draw coordinates", () => {
  assert.doesNotThrow(() => {
    const t1 = resolveCliGameType("unknown-id", [Object.create(null), Symbol("x")], {
      genres: [Object.create(null), Symbol("y"), "roguelike"],
    });
    assert.equal(t1, "roguelike");
  });

  assert.equal(resolveCliSprite("roguelike", Object.create(null)), null);
  assert.equal(resolveCliSprite("roguelike", Symbol("z")), null);
  assert.equal(resolveCliSprite("roguelike", { toString: () => "@" }), null);

  // Case-insensitive & whitespace-padded epidemic-grid '.' resolution
  const dotUpper = resolveCliSprite("sim-sandbox", ".", { id: "EPIDEMIC-GRID" });
  const dotPadded = resolveCliSprite("sim-sandbox", ".", { id: " epidemic-grid " });
  assert.equal(dotUpper?.name, "person_recovered", "EPIDEMIC-GRID '.' must resolve to person_recovered");
  assert.equal(dotPadded?.name, "person_recovered", "padded epidemic-grid '.' must resolve to person_recovered");

  // drawPixelSprite extreme finite coordinates (1e308), ragged matrices, and forbidden #132245 tint/palette
  const rec = makeFullCanvasCtx();
  const hostileSprite = {
    matrix: ["AA", "A", null, "AAAA"],
    palette: { A: "#132245" },
  };
  assert.equal(drawPixelSprite(rec.c, hostileSprite, 1e308, 1e308, 1e308, 1e308), false, "overflowing x+w/y+h must safely skip drawing");
  assert.equal(rec.fillRects.length, 0);

  const drew = drawPixelSprite(rec.c, hostileSprite, 0, 0, 24, 24, { tint: "#132245", tintStrength: 1 });
  assert.equal(drew, true);
  for (const r of rec.fillRects) {
    assert.ok(Number.isFinite(r.x) && Number.isFinite(r.y) && Number.isFinite(r.w) && Number.isFinite(r.h));
    assert.notEqual(r.fillStyle.toLowerCase(), "#132245", "forbidden #132245 fill must never be emitted");
  }
});

// ============================================================================
// T5-GRIDCANVAS-1: grid-canvas.mjs disconnected scale clamping, gallery width & extractGameGrid safety
// ============================================================================
test("T5-GRIDCANVAS-1: grid-canvas clamps invalid disconnected dataset.scale, gallery clamps fractional width, click rejects negative rect, and helpers survive null-proto inputs", t => {
  const dom = makeFakeDom();
  dom.installGlobals(t);

  // Verify FakeElement.isConnected reflects real DOM connectivity (unappended & after remove() -> false)
  const probePre = dom.document.createElement("pre");
  assert.equal(probePre.isConnected, false, "unappended pre must report isConnected === false");
  dom.body.append(probePre);
  assert.equal(probePre.isConnected, true, "appended pre must report isConnected === true");
  probePre.remove();
  assert.equal(probePre.isConnected, false, "removed pre must report isConnected === false");

  const drawGrid = createGridCanvas("sokoban", null);
  assert.ok(drawGrid);

  // Disconnected pre with dataset.scale = "2" MUST exercise the disconnected scale branch (720x576 = 2x of 360x288)
  const scaledPre = dom.document.createElement("pre");
  assert.equal(scaledPre.isConnected, false);
  scaledPre.dataset.scale = "2";
  assert.equal(drawGrid(scaledPre, CLI_FRAMES["sokoban"], null, true), true);
  const scaledCanvas = scaledPre.querySelector("canvas");
  assert.equal(scaledCanvas.width, 720, "disconnected dataset.scale='2' must produce 720px width (2x 360)");
  assert.equal(scaledCanvas.height, 576, "disconnected dataset.scale='2' must produce 576px height (2x 288)");
  assert.equal(dom.window.listenerCount("resize"), 0, "disconnected pre must attach 0 window resize listeners");

  for (const badScale of ["0", "-2", "NaN", "abc", "Infinity", "-Infinity", ""]) {
    const pre = dom.document.createElement("pre");
    assert.equal(pre.isConnected, false, `unappended pre must stay disconnected for scale=${JSON.stringify(badScale)}`);
    pre.dataset.scale = badScale;
    const ok = drawGrid(pre, CLI_FRAMES["sokoban"], null, true);
    assert.equal(ok, true, `sokoban draw must succeed with disconnected scale=${JSON.stringify(badScale)}`);
    const canvas = pre.querySelector("canvas");
    assert.ok(canvas, "grid-canvas must append canvas");
    assert.equal(canvas.width, 360, `invalid scale=${JSON.stringify(badScale)} must clamp to 360px width`);
    assert.equal(canvas.height, 288, `invalid scale=${JSON.stringify(badScale)} must clamp to 288px height`);
    assert.equal(dom.window.listenerCount("resize"), 0, "disconnected pre must leave 0 window resize listeners");
  }

  // Click handler rejects negative / NaN bounding rects with 0 dispatches
  const clickSent = [];
  const interactiveGrid = createGridCanvas("sokoban", cmd => clickSent.push(cmd));
  const clickPre = dom.document.createElement("pre");
  dom.body.append(clickPre);
  assert.equal(interactiveGrid(clickPre, CLI_FRAMES["sokoban"], null, true), true);
  const clickCanvas = clickPre.querySelector("canvas");
  clickCanvas.setBoundingClientRect({ left: 0, top: 0, width: -480, height: -288 });
  clickCanvas.dispatchEvent(makePointerEvent("click", { pointerType: "mouse", clientX: -240, clientY: -144 }));
  clickCanvas.setBoundingClientRect({ left: 0, top: 0, width: NaN, height: 288 });
  clickCanvas.dispatchEvent(makePointerEvent("click", { pointerType: "mouse", clientX: 120, clientY: 120 }));
  assert.deepEqual(clickSent, [], "negative and NaN bounding rects must dispatch 0 clicks");
  clickPre.remove();

  // gallery.mjs thumbnail() with invalid and fractional widths (>= 1x1)
  for (const badW of [0, -100, NaN, Infinity, 0.4, 0.1]) {
    const cover = thumbnail("sokoban", null, CLI_FRAMES["sokoban"], badW);
    const img = cover.querySelector("canvas");
    assert.ok(img && Number.isFinite(img.width) && img.width >= 1 && Number.isFinite(img.height) && img.height >= 1,
      `thumbnail width=${badW} must yield >= 1x1 canvas (got ${img?.width}x${img?.height})`);
  }

  // Object.create(null) survival across unwrapScreenText, extractTextGrid, computeExteriorVoid, tilePalette, drawCoverFallback & all 7 extractors
  const nullProto = Object.create(null);
  assert.equal(unwrapScreenText(nullProto).text, "");
  assert.equal(unwrapScreenText(Symbol("s")).text, "");
  assert.doesNotThrow(() => extractTextGrid("", { grid: [[nullProto, "#", "#"], ["#", "@", "#"], ["#", "#", "#"]] }));
  assert.doesNotThrow(() => computeExteriorVoid([[nullProto, "#"], ["#", Symbol("x")]]));
  assert.doesNotThrow(() => tilePalette(nullProto, "sokoban"));
  const coverRec = makeFullCanvasCtx();
  assert.doesNotThrow(() => drawCoverFallback(coverRec.c, 240, 144, nullProto, { name: nullProto, family: nullProto }, ""));
  for (const gameId of [
    "sokoban", "defender-scroll", "sonar-hunt", "lunar-lander",
    "tempest-tunnel", "cart-runner", "rogue-fov-dungeon",
  ]) {
    assert.equal(extractGameGrid(gameId, nullProto, null), null);
    assert.equal(extractGameGrid(gameId, Symbol("x"), null), null);
  }
});

// ============================================================================
// T5-TOOLFORM-1: tool-form.mjs <select> change/autofill sync, Symbol rejection, fieldType & async race
// ============================================================================
test("T5-TOOLFORM-1: tool-form syncs <select> on change & submit, rejects Symbol options, guards fieldType, and isolates async send() races", async t => {
  const dom = makeFakeDom();
  dom.installGlobals(t);

  // 1. fieldType rejects empty / non-array options
  assert.equal(fieldType({ options: [] }), "text");
  assert.equal(fieldType({ options: {} }), "text");
  assert.equal(fieldType({ options: "yes" }), "text");
  assert.equal(fieldType({ options: [{ value: "a", name: "A" }] }), "select");

  // 2. collectQuickActions & schemaToJobs whitespace/Symbol fallback + safeText Symbol rejection
  assert.equal(safeText(Symbol("x"), "fallback"), "fallback");
  const actions = collectQuickActions([{
    name: "Act",
    fields: [{
      name: "act",
      label: "Action",
      start: "check",
      options: [
        { value: "check", name: "   " },
        { value: "fold", name: Symbol("x") },
        { value: Symbol("badVal"), name: "Bad" },
      ],
    }],
    commands: [[0]],
  }]);
  assert.deepEqual(actions.map(a => a.label), ["Check", "Fold"]);
  assert.ok(actions.every(a => !a.command.includes("Symbol(") && !a.label.includes("Symbol(")));
  const symJobs = schemaToJobs({
    jobs: [{
      name: "Act",
      fields: [{ name: "act", label: "Act", options: [{ value: Symbol("y"), name: "Y" }, { value: "ok", name: "OK" }] }],
      commands: [[0]],
    }],
  });
  assert.ok(symJobs[0].fields[0].options.every(o => !String(o.value).includes("Symbol(")));

  // 3. <select> change-only event updates filled value and clears errorBox
  const dispatched = [];
  const formRoot = createToolForm("holdem", cmds => { dispatched.push(cmds); }, { showOutput: true });
  assert.ok(formRoot);
  dom.body.append(formRoot);
  const select = formRoot.querySelector("select");
  assert.ok(select, "holdem form must render a <select>");
  formRoot.setError("Prior error");
  assert.equal(formRoot.querySelector(".tool-form-error").hidden, false);
  select.value = "fold";
  select.dispatchEvent(new Event("change", { bubbles: true }));
  assert.equal(formRoot.querySelector(".tool-form-error").hidden, true, "change event must clear errorBox");
  formRoot.querySelector("form").dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
  assert.deepEqual(dispatched, [["fold"]], "submitting after change-only <select> update must dispatch ['fold']");

  // 3b. Programmatic/autofill select.value update WITHOUT synthetic input/change still syncs on submit
  const autoDispatched = [];
  const autoRoot = createToolForm("holdem", cmds => { autoDispatched.push(cmds); }, { showOutput: true });
  dom.body.append(autoRoot);
  autoRoot.querySelector("select").value = "fold";
  autoRoot.querySelector("form").dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
  assert.deepEqual(autoDispatched, [["fold"]], "direct submit without input/change must sync select.value");

  // 4. Async send() race: slow first submit rejecting AFTER second quick-action succeeds must not overwrite output or set error
  let rejectSlow;
  let callNum = 0;
  const raceRoot = createToolForm("holdem", () => {
    callNum++;
    if (callNum === 1) {
      return new Promise((_, reject) => { rejectSlow = reject; });
    }
    return Promise.resolve("Fresh result");
  }, { showOutput: true });
  dom.body.append(raceRoot);
  const quickBtns = raceRoot.querySelectorAll(".tool-quick-actions button");
  assert.ok(quickBtns.length >= 2);
  quickBtns[0].dispatchEvent(new Event("click", { bubbles: true }));
  quickBtns[1].dispatchEvent(new Event("click", { bubbles: true }));
  await Promise.resolve();
  await Promise.resolve();
  rejectSlow(new Error("Stale failure"));
  await Promise.resolve();
  await Promise.resolve();
  assert.equal(raceRoot.querySelector(".tool-form-output").textContent, "Fresh result");
  assert.equal(raceRoot.querySelector(".tool-form-error").hidden, true, "stale rejection must not surface error");
});

// ============================================================================
// T5-CATALOG-1: src/sprite-catalog.mjs non-string input safety
// ============================================================================
test("T5-CATALOG-1: catalogSprite returns null without throwing for non-string and empty inputs", async () => {
  for (const bad of [null, undefined, 123, {}, [], "", Symbol("s")]) {
    const res = await catalogSprite(bad, {});
    assert.equal(res, null, `catalogSprite(${String(bad)}) must return null`);
  }
});

// ============================================================================
// T5-HARNESS-1: doubles.mjs D1 batch SELECT, countGridSpriteRects bevel exclusion & reach/live staging
// ============================================================================
test("T5-HARNESS-1: D1 batch returns SELECT rows & rolls back atomically, countGridSpriteRects ignores rgba bevels, and build-starter stages reach/ & live/races/ imports", t => {
  // 1. makeD1Adapter.batch SELECT + atomic rollback
  const sqlite = new DatabaseSync(":memory:");
  registerCleanup(t, () => sqlite.close());
  sqlite.exec("CREATE TABLE items (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE)");
  sqlite.exec("INSERT INTO items (id, name) VALUES (1, 'a'), (2, 'b')");
  const d1 = makeD1Adapter(sqlite);

  const batchRes = d1.batch([
    d1.prepare("SELECT id, name FROM items ORDER BY id"),
    d1.prepare("INSERT INTO items (id, name) VALUES (?, ?)").bind(3, "c"),
    d1.prepare("  /* leading comment */ SELECT id, name FROM items ORDER BY id"),
    d1.prepare("INSERT INTO items (id, name) VALUES (9, 'RETURNING')"),
    d1.prepare("INSERT INTO items (id, name) VALUES (10, 'real-ret') RETURNING id, name"),
  ]);
  assert.equal(batchRes[0].results.length, 2, "first SELECT in batch must return 2 rows");
  assert.equal(batchRes[1].meta.changes, 1, "INSERT in batch must report 1 change");
  assert.equal(batchRes[2].results.length, 3, "second SELECT in batch must return 3 rows");
  assert.equal(batchRes[3].meta.changes, 1, "INSERT with 'RETURNING' string literal must run via .run() and report changes === 1");
  assert.equal(batchRes[3].meta.last_row_id, 9, "INSERT with 'RETURNING' string literal must report last_row_id === 9");
  assert.deepEqual(batchRes[4].results.map(r => ({ ...r })), [{ id: 10, name: "real-ret" }], "INSERT with real RETURNING clause must return inserted row");

  assert.throws(() => d1.batch([
    d1.prepare("INSERT INTO items (id, name) VALUES (?, ?)").bind(4, "d"),
    d1.prepare("INSERT INTO items (id, name) VALUES (?, ?)").bind(5, "a"), // violates UNIQUE
  ]));
  assert.equal(d1.prepare("SELECT COUNT(*) AS n FROM items").first().n, 5, "failed batch must roll back atomically");

  // 2. countGridSpriteRects excludes translucent rgba() wall bevel highlights
  const rec = makeFullCanvasCtx();
  rec.c.fillStyle = "rgba(158,181,217,0.18)";
  rec.c.fillRect(0, 0, 18, 2.5);
  rec.c.fillRect(18, 0, 18, 2.5);
  rec.c.fillRect(36, 0, 18, 2.5);
  assert.equal(countGridSpriteRects(rec, 0), 0, "translucent rgba bevel highlights must not be counted as sprites");
  assert.equal(countGridSpriteRects(rec, 28), 0, "translucent rgba bevel highlights must not be counted with explicit cell size");
  rec.c.fillStyle = "#ffd166";
  rec.c.fillRect(4, 4, 3, 3);
  assert.equal(countGridSpriteRects(rec, 28), 1, "opaque sub-tile sprite rect must still be counted");

  // 3. Staged static imports check for reach/ and live/races/ resolving player/virtual-stick.mjs
  const buildScript = readFileSync(path.join(ID_EXPLORER_DIR, "build-starter.sh"), "utf8");
  const liveStage = readFileSync(path.join(ID_EXPLORER_DIR, "live/stage.sh"), "utf8");
  const dir = mkdtempSync(path.join(tmpdir(), "tier5-stage-"));
  registerCleanup(t, () => rmSync(dir, { recursive: true, force: true }));

  const copies = [
    ...buildScript.split("\n").map(l => l.trim()).filter(l =>
      /^(?:mkdir -p "\$dest\/(?:player|reach)|cp (?:player|reach|src)\/|cp -r community\/)/.test(l)),
    ...liveStage.split("\n").map(l => l.trim()).filter(l =>
      /^(?:mkdir "\$dest\/live|cp live\/races\/)/.test(l)),
  ];
  execFileSync("bash", ["-euo", "pipefail", "-c",
    'dest="$1"; mkdir -p "$dest"/{community,reach,player}\n' + copies.join("\n"),
    "stage", dir], { cwd: ID_EXPLORER_DIR });

  // Files generated by stage-iroh.mjs at build time (verified from stage-iroh.mjs source)
  const irohScript = readFileSync(path.join(ID_EXPLORER_DIR, "stage-iroh.mjs"), "utf8");
  assert.ok(irohScript.includes("iroh-relays.mjs") && irohScript.includes("iroh-web.mjs"));
  const generated = new Set(["player/club/iroh-web.mjs", "player/club/iroh-worker.mjs", "player/club/iroh-relays.mjs"]);

  const missing = [];
  for (const relDir of ["reach", "live/races"]) {
    const folder = path.join(dir, relDir);
    for (const entry of readdirSync(folder).filter(n => n.endsWith(".mjs"))) {
      const file = path.join(folder, entry);
      const text = readFileSync(file, "utf8");
      for (const [, spec] of text.matchAll(/^\s*(?:import|export)\b(?!\s*\()[^;'"()]*?(?:\bfrom\s*)?["'](\.{1,2}\/[^"'?]+)(?:\?[^"']*)?["']/gm)) {
        const target = path.relative(dir, path.resolve(path.dirname(file), spec));
        if (target.startsWith("player/") || target.startsWith("reach/") || target.startsWith("live/races/")) {
          if (!generated.has(target) && !existsSync(path.join(dir, target))) missing.push(`${path.relative(dir, file)} -> ${target}`);
        }
      }
    }
  }
  assert.deepEqual(missing, [], `reach/ and live/races/ static imports must be staged (missing: ${missing.join(", ")})`);
  assert.equal(existsSync(path.join(dir, "player/virtual-stick.mjs")), true);
});

// ============================================================================
// T5-A1: hold.mjs installArcade.destroy() zero-leak & zero-zombie-interval
// ============================================================================
test("T5-A1: installArcade.destroy() removes all button/stick listeners, .flight-deck, .arcade-stick-bar, and prevents zombie intervals", t => {
  const clock = makeManualClock();
  const dom = makeFakeDom({ clock });
  dom.installGlobals(t);

  for (const [arcadeId, btnKeys] of [["pacifism", ["w", "a", "s", "d"]], ["bricks", ["a", "d"]]]) {
    const pad = dom.document.createElement("div");
    const buttons = btnKeys.map(k => {
      const b = dom.document.createElement("button");
      b.dataset.key = k;
      pad.append(b);
      return b;
    });
    const surface = dom.document.createElement("div");
    dom.body.append(pad, surface);

    const sent = [];
    const ctrl = installArcade({
      id: arcadeId,
      pad,
      surface,
      encode: k => k,
      send: (k, rep) => sent.push({ k, rep }),
      begin: () => true,
      active: () => true,
    });
    assert.ok(ctrl);
    const stickEl = pad.querySelector(".thumbstick");

    ctrl.destroy();

    assert.equal(pad.querySelector(".flight-deck"), null, `${arcadeId}: .flight-deck must be removed on destroy()`);
    assert.equal(pad.querySelector(".arcade-stick-bar"), null, `${arcadeId}: .arcade-stick-bar must be removed on destroy()`);
    assert.equal(dom.window.listenerCount(), 0, `${arcadeId}: zero leaked window listeners`);
    assert.equal(dom.document.listenerCount(), 0, `${arcadeId}: zero leaked document listeners`);

    // Dispatch pointerdown on original buttons and detached thumbstick -> MUST start 0 timers and send 0 commands
    for (const b of buttons) {
      b.dispatchEvent(makePointerEvent("pointerdown", { pointerId: 10, button: 0 }));
    }
    if (stickEl) {
      stickEl.setBoundingClientRect({ left: 0, top: 0, width: 100, height: 100 });
      stickEl.dispatchEvent(makePointerEvent("pointerdown", { pointerId: 11, button: 0, clientX: 90, clientY: 50 }));
    }
    clock.advance(200);
    assert.equal(clock.activeCount, 0, `${arcadeId}: post-destroy pointerdown must start 0 timers`);
    assert.deepEqual(sent, [], `${arcadeId}: post-destroy pointerdown must emit 0 commands`);
  }
});

// ============================================================================
// T5-A2: hold.mjs installArcade pacifism zero-size / NaN rect isolation
// ============================================================================
test("T5-A2: installArcade pacifism thumbstick rejects 0x0 and NaN rects without NaN transform, phantom steering, or poisoning keyboard steering", t => {
  const clock = makeManualClock();
  const dom = makeFakeDom({ clock });
  dom.installGlobals(t);

  const pad = dom.document.createElement("div");
  for (const k of ["w", "a", "s", "d"]) {
    const b = dom.document.createElement("button");
    b.dataset.key = k;
    pad.append(b);
  }
  const surface = dom.document.createElement("div");
  dom.body.append(pad, surface);

  const sent = [];
  const ctrl = installArcade({
    id: "pacifism",
    pad,
    surface,
    encode: k => k,
    send: k => sent.push(k),
    begin: () => true,
    active: () => true,
  });

  const stick = pad.querySelector(".thumbstick");
  const knob = stick.querySelector("span");

  for (const badRect of [
    { left: 0, top: 0, width: 0, height: 0 },
    { left: NaN, top: NaN, width: NaN, height: NaN },
  ]) {
    stick.setBoundingClientRect(badRect);
    stick.dispatchEvent(makePointerEvent("pointerdown", { pointerId: 1, button: 0, clientX: 0, clientY: 0 }));
    stick.dispatchEvent(makePointerEvent("pointermove", { pointerId: 1, button: 0, clientX: 10, clientY: 0 }));
    assert.ok(!String(knob.style.transform || "").includes("NaN"), "knob transform must never contain NaN");
    clock.advance(100);
    assert.deepEqual(sent, [], "0x0 or NaN rect must never emit phantom steer commands");

    // Simultaneous keyboard KeyD must STILL work cleanly while collapsed pointer is held
    const kd = new Event("keydown", { bubbles: true, cancelable: true });
    Object.assign(kd, { key: "d", code: "KeyD" });
    surface.dispatchEvent(kd);
    clock.advance(50);
    assert.ok(sent.includes('{"cap":"steer","dx":36,"dy":0}'), "keyboard steering must not be poisoned by 0x0/NaN stick");

    const ku = new Event("keyup", { bubbles: true });
    Object.assign(ku, { key: "d", code: "KeyD" });
    surface.dispatchEvent(ku);
    stick.dispatchEvent(makePointerEvent("pointerup", { pointerId: 1 }));
    sent.length = 0;
  }

  ctrl.destroy();
  assert.equal(clock.activeCount, 0);
});

// ============================================================================
// T5-A3: hold.mjs installArcade missing DOM button + installHold throwing/deactivating emit
// ============================================================================
test("T5-A3: installArcade survives missing DOM button and installHold cleans timers/data-held when emit throws or deactivates", t => {
  const clock = makeManualClock();
  const dom = makeFakeDom({ clock });
  dom.installGlobals(t);

  // 1. installArcade space-invaders with " " omitted from pad
  const pad = dom.document.createElement("div");
  for (const k of ["a", "d"]) {
    const b = dom.document.createElement("button");
    b.dataset.key = k;
    pad.append(b);
  }
  const surface = dom.document.createElement("div");
  dom.body.append(pad, surface);
  const arcadeSent = [];
  const ctrl = installArcade({
    id: "space-invaders",
    pad,
    surface,
    encode: k => k,
    send: (k, rep) => arcadeSent.push({ k, rep }),
    begin: () => true,
    active: () => true,
  });
  const spaceDown = new Event("keydown", { bubbles: true, cancelable: true });
  Object.assign(spaceDown, { key: " ", code: "Space" });
  assert.doesNotThrow(() => surface.dispatchEvent(spaceDown));
  assert.deepEqual(arcadeSent[0], { k: " ", rep: false });
  const spaceUp = new Event("keyup", { bubbles: true });
  Object.assign(spaceUp, { key: " ", code: "Space" });
  assert.doesNotThrow(() => surface.dispatchEvent(spaceUp));
  ctrl.destroy();

  // 2. installHold when emit throws synchronously -> error propagates, 0 pending timers, data-held removed
  {
    const hPad = dom.document.createElement("div");
    const btn = dom.document.createElement("button");
    btn.dataset.key = "w";
    hPad.append(btn);
    dom.body.append(hPad);
    let capturedDown = null;
    const origAdd = btn.addEventListener.bind(btn);
    btn.addEventListener = (type, fn, opts) => {
      if (type === "pointerdown") capturedDown = fn;
      return origAdd(type, fn, opts);
    };
    let emitCalls = 0;
    const cancel = installHold(hPad, "bomber-arena", () => { emitCalls++; throw new Error("emit boom"); }, () => true);
    assert.ok(typeof capturedDown === "function", "installHold must bind pointerdown listener");
    assert.throws(() => capturedDown(makePointerEvent("pointerdown", { pointerId: 1, button: 0 })), /emit boom/);
    assert.equal(emitCalls, 1, "emit must have been invoked once");
    assert.equal(clock.activeCount, 0, "throwing emit must leave 0 pending timers");
    assert.equal("held" in btn.dataset, false, "throwing emit must clear data-held");
    cancel.destroy();
  }

  // 3. installHold when emit flips active() to false synchronously -> 0 pending timers, data-held removed
  {
    const hPad = dom.document.createElement("div");
    const btn = dom.document.createElement("button");
    btn.dataset.key = "w";
    hPad.append(btn);
    dom.body.append(hPad);
    let activeFlag = true;
    let emitCalls = 0;
    const cancel = installHold(hPad, "bomber-arena", () => { emitCalls++; activeFlag = false; }, () => activeFlag);
    btn.dispatchEvent(makePointerEvent("pointerdown", { pointerId: 2, button: 0 }));
    assert.equal(emitCalls, 1, "emit must have been invoked once");
    assert.equal(clock.activeCount, 0, "deactivating emit must leave 0 pending timers");
    assert.equal("held" in btn.dataset, false, "deactivating emit must clear data-held");
    cancel.destroy();
  }
});

// ============================================================================
// T5-A4: default-controls.mjs createTerminal multi-touch drag & createTranscript bounds
// ============================================================================
test("T5-A4: createTerminal isolates drag by pointerId & tears down on lostpointercapture/blur; createTranscript handles negative/zero/NaN limits", t => {
  const dom = makeFakeDom();
  dom.installGlobals(t);

  // 1. createTranscript bounds
  const trNeg = createTranscript(-1);
  for (let i = 0; i < 10; i++) trNeg.command(`cmd ${i}`);
  assert.equal(trNeg.size, 10, "negative limit falls back to bounded default without hanging");

  const trZero = createTranscript(0);
  trZero.command("a");
  assert.equal(trZero.size, 0, "zero limit trims immediately without hanging");

  const trNaN = createTranscript(NaN);
  for (let i = 0; i < 1050; i++) trNaN.command(`c${i}`);
  assert.equal(trNaN.size, 1000, "NaN limit must stay bounded to 1000");

  // 2. createTerminal drag pointerId isolation + lostpointercapture + blur
  const term = createTerminal({ send: () => {}, view: () => "ready" });
  term.toggle(true);
  term.panel.style.left = "100px";
  term.panel.style.top = "100px";
  term.panel.getBoundingClientRect = () => {
    const left = parseFloat(term.panel.style.left) || 0;
    const top = parseFloat(term.panel.style.top) || 0;
    return { left, top, width: 320, height: 220, right: left + 320, bottom: top + 220 };
  };
  const bar = term.panel.querySelector(".quake-bar");

  // Pointer 1 starts dragging
  bar.dispatchEvent(makePointerEvent("pointerdown", { pointerId: 1, button: 0, clientX: 120, clientY: 120 }));
  // Foreign pointer 2 move and up must be ignored
  bar.dispatchEvent(makePointerEvent("pointermove", { pointerId: 2, clientX: 500, clientY: 300 }));
  assert.equal(term.panel.style.left, "100px", "foreign pointermove must not hijack drag");
  bar.dispatchEvent(makePointerEvent("pointerup", { pointerId: 2, clientX: 500, clientY: 300 }));
  // Pointer 1 drag still works after foreign pointerup
  bar.dispatchEvent(makePointerEvent("pointermove", { pointerId: 1, clientX: 150, clientY: 140 }));
  assert.equal(term.panel.style.left, "130px", "primary drag must remain active after foreign pointerup");
  // lostpointercapture tears down drag
  bar.dispatchEvent(makePointerEvent("lostpointercapture", { pointerId: 1 }));
  bar.dispatchEvent(makePointerEvent("pointermove", { pointerId: 1, clientX: 300, clientY: 300 }));
  assert.equal(term.panel.style.left, "130px", "pointermove after lostpointercapture must not move panel");

  // Blur also tears down drag
  bar.dispatchEvent(makePointerEvent("pointerdown", { pointerId: 3, button: 0, clientX: 150, clientY: 140 }));
  dom.window.dispatchEvent(new Event("blur"));
  bar.dispatchEvent(makePointerEvent("pointermove", { pointerId: 3, clientX: 400, clientY: 400 }));
  assert.equal(term.panel.style.left, "130px", "pointermove after blur must not move panel");

  term.destroy();
  assert.equal(dom.window.listenerCount(), 0, "destroy() must leave zero window listeners");
});

// ============================================================================
// T5-A5: community/portraits.mjs malformed portraitV3 adversarial oracle
// ============================================================================
test("T5-A5: portraitV3 throws RangeError (never TypeError) for malformed source/retain and accepts retain=null", () => {
  const id = "user-adv-42";
  assert.throws(() => portraitV3(id, 0, null, ["base"]), RangeError);
  assert.throws(() => portraitV3(id, 0, 42, ["base"]), RangeError);
  assert.throws(() => portraitV3(id, 0, Object.create({ base: "Otter" }), ["base"]), RangeError);
  assert.throws(() => portraitV3(id, 0, {}, 123), RangeError);

  const p = portraitV3(id, 0, {}, null);
  assert.equal(typeof p.base, "string");
  assert.equal(typeof p.crest, "string");
});

// ============================================================================
// T5-A6: sprite-studio studio.mjs drag-vs-confirm & #ms non-numeric in Chromium
// ============================================================================
test("T5-A6: sprite-studio ends active drag before confirm() and rejects non-numeric #ms in Chromium", async t => {
  const { server, browser } = await withBrowserHarness(t);
  const context = await browser.newContext({ viewport: { width: 1280, height: 850 }, serviceWorkers: "block" });
  const page = await context.newPage();
  const pageErrors = [];
  page.on("pageerror", err => pageErrors.push(err.message));

  await page.goto(`${server.baseUrl}/pkgs/id/apps/sprite-studio/studio/index.html`, { waitUntil: "domcontentloaded" });
  await page.waitForSelector("#draw");

  const result = await page.evaluate(() => {
    const canvas = document.getElementById("draw");
    const ctx = canvas.getContext("2d");
    const rect = canvas.getBoundingClientRect();
    const pixelAt = (px, py) => Array.from(ctx.getImageData(px, py, 1, 1).data).join(",");

    // Override confirm() to return false (Cancel)
    let confirmCalls = 0;
    window.confirm = () => { confirmCalls++; return false; };

    const farX = Math.max(1, canvas.width - 1);
    const farY = Math.max(1, canvas.height - 1);
    const farBefore = pixelAt(farX, farY);

    // Start drag on (0,0) -> makes drawing dirty AND drag active
    canvas.dispatchEvent(new PointerEvent("pointerdown", {
      bubbles: true, cancelable: true, isPrimary: true, button: 0, buttons: 1, pointerId: 19,
      clientX: rect.left + 2, clientY: rect.top + 2,
    }));

    // Trigger select() by clicking another sprite button in #grid while drag is active
    const otherBtn = [...document.querySelectorAll("#grid button")].find(b => !b.classList.contains("active"));
    if (otherBtn) otherBtn.click();

    // Drag MUST have ended before confirm(); moving pointer to far corner must NOT paint
    canvas.dispatchEvent(new PointerEvent("pointermove", {
      bubbles: true, cancelable: true, isPrimary: true, buttons: 1, pointerId: 19,
      clientX: rect.right - 2, clientY: rect.bottom - 2,
    }));
    const farAfter = pixelAt(farX, farY);

    // Non-numeric #ms input must NOT poison frame.ms or #length with NaN
    const msInput = document.getElementById("ms");
    const msBefore = Number(msInput.value);
    msInput.value = "abc";
    msInput.dispatchEvent(new Event("change", { bubbles: true }));
    const msAfter = Number(msInput.value);
    const lengthText = document.getElementById("length")?.textContent || "";

    return { confirmCalls, farBefore, farAfter, msBefore, msAfter, lengthText };
  });

  assert.deepEqual(pageErrors, [], `unexpected page errors: ${pageErrors.join("; ")}`);
  assert.ok(result.confirmCalls >= 1, "confirm() must have been invoked by select()");
  assert.equal(result.farAfter, result.farBefore, "drag must end before confirm() so subsequent pointermove does not paint");
  assert.ok(Number.isFinite(result.msAfter) && result.msAfter >= 20 && result.msAfter <= 10000, `ms must stay finite (got ${result.msAfter})`);
  assert.equal(result.msAfter, result.msBefore, "non-numeric #ms must restore previous finite value");
  assert.ok(!result.lengthText.includes("NaN"), `#length must never show NaN (got ${result.lengthText})`);
});

// ============================================================================
// T5-A7: super/backroom.mjs Pool pointercancel/blur click recovery & animator fps<=0
// ============================================================================
test("T5-A7: backroom Pool recovers click after pointercancel/blur, deduplicates normal tap, and createPoolAnimator handles fps <= 0", async t => {
  // 1. createPoolAnimator with fps <= 0 / NaN
  for (const badFps of [0, -10, NaN]) {
    let doneCount = 0;
    let cb = null;
    const anim = createPoolAnimator({
      fps: badFps,
      raf: fn => { cb = fn; return 1; },
      caf: () => { cb = null; },
      onDone: () => { doneCount++; },
    });
    anim.play([[0, 0], [1, 1]]);
    assert.ok(cb, `animator must schedule frame for fps=${badFps}`);
    cb(0);
    if (cb) cb(1000);
    assert.equal(doneCount, 1, `animator with fps=${badFps} must finish cleanly and invoke onDone`);
  }

  // 2. Pool bindHoldButton pointercancel/blur click recovery + normal tap dedup in real Chromium
  const { server, browser } = await withBrowserHarness(t);
  const context = await browser.newContext({ viewport: { width: 1024, height: 768 }, serviceWorkers: "block" });
  const page = await context.newPage();
  const pageErrors = [];
  page.on("pageerror", err => pageErrors.push(err.message));
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.goto(`${server.baseUrl}/__e2e_harness__`, { waitUntil: "domcontentloaded" });

  const res = await page.evaluate(async () => {
    const { backroom } = await import("/pkgs/id-explorer/super/backroom.mjs");
    const host = document.getElementById("host");
    const writes = [];
    let closeCb = null;
    const api = {
      panel: () => host,
      read: () => null,
      write: (_k, v) => { writes.push(structuredClone(v)); return true; },
      watch: () => {},
      sound: () => {},
      onClose: fn => { closeCb = fn; },
    };
    backroom("pool", api);

    const aimRight = host.querySelector('[data-aim="1"]');
    const editBtn = host.querySelector("[data-edit]");
    const nudgeUp = host.querySelector('[data-nudge="up"]');
    const hitBtn = host.querySelector("[data-hit]");

    // pointerdown -> pointercancel -> click({ detail: 1 }) must advance angle TWICE (0.12, not swallowed!)
    aimRight.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true, cancelable: true, pointerId: 1, button: 0 }));
    aimRight.dispatchEvent(new PointerEvent("pointercancel", { bubbles: true, pointerId: 1 }));
    aimRight.dispatchEvent(new MouseEvent("click", { bubbles: true, detail: 1 }));
    hitBtn.click();
    const angleAfterCancelClick = writes[0]?.shot?.angle;

    // Normal tap (pointerdown -> pointerup -> click({ detail: 1 })) must STILL deduplicate (advance once -> 0.18)
    aimRight.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true, cancelable: true, pointerId: 2, button: 0 }));
    aimRight.dispatchEvent(new PointerEvent("pointerup", { bubbles: true, pointerId: 2 }));
    aimRight.dispatchEvent(new MouseEvent("click", { bubbles: true, detail: 1 }));
    hitBtn.click();
    const angleAfterNormalTap = writes[1]?.shot?.angle;

    // Edit mode nudgeUp: pointerdown -> window blur -> click({ detail: 1 }) must not swallow click
    editBtn.click();
    const beforeNudge = writes.length;
    nudgeUp.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true, cancelable: true, pointerId: 3, button: 0 }));
    window.dispatchEvent(new Event("blur"));
    nudgeUp.dispatchEvent(new MouseEvent("click", { bubbles: true, detail: 1 }));
    const nudgeWrites = writes.length - beforeNudge;

    closeCb?.();
    return { angleAfterCancelClick, angleAfterNormalTap, nudgeWrites };
  });

  assert.deepEqual(pageErrors, [], `unexpected page errors: ${pageErrors.join("; ")}`);
  assert.ok(Math.abs(res.angleAfterCancelClick - 0.12) < 1e-6, `expected angle 0.12 after pointercancel+click, got ${res.angleAfterCancelClick}`);
  assert.ok(Math.abs(res.angleAfterNormalTap - 0.18) < 1e-6, `expected angle 0.18 after normal tap dedup, got ${res.angleAfterNormalTap}`);
  assert.equal(res.nudgeWrites, 2, `nudgeUp click after blur must execute immediately (got ${res.nudgeWrites} writes)`);
});

// ============================================================================
// T5-A8: virtual-stick event reuse, reach/sea worldAt, super/controls pollGamepad, store/publish URL
// ============================================================================
test("T5-A8: virtual-stick event reuse, reach/sea worldAt NaN rect, super/controls non-iterable gamepad, and store/publish malformed URL", async t => {
  const clock = makeManualClock();
  const dom = makeFakeDom({ clock });
  dom.installGlobals(t);

  // 1. virtual-stick cross-gesture reused pointerup event object
  {
    const container = dom.document.createElement("div");
    dom.body.append(container);
    const stick = createVirtualStick({
      container,
      mode: "4way",
      repeatMs: 80,
      onStep: () => {},
    });
    stick.element.setBoundingClientRect({ left: 0, top: 0, width: 100, height: 100 });
    const sharedUp = makePointerEvent("pointerup", { pointerId: 1, clientX: 90, clientY: 50 });

    // Gesture 1
    stick.element.dispatchEvent(makePointerEvent("pointerdown", { pointerId: 1, clientX: 90, clientY: 50 }));
    stick.element.dispatchEvent(sharedUp);
    assert.equal(clock.activeCount, 0, "Gesture 1 must clear timers");

    // Gesture 2 reusing the exact same pointerup event object
    stick.element.dispatchEvent(makePointerEvent("pointerdown", { pointerId: 1, clientX: 90, clientY: 50 }));
    stick.element.dispatchEvent(sharedUp);
    assert.equal(clock.activeCount, 0, "Gesture 2 with reused pointerup event must reset cleanly with 0 timers");
    assert.equal("held" in stick.element.dataset, false, "stick must not stay stuck held");
    stick.destroy();
  }

  // 2. reach/sea.mjs worldAt with NaN / non-positive rect
  {
    const fakeCanvas = rect => ({ getBoundingClientRect: () => rect });
    const me = { x: 100, y: 100 };
    assert.equal(worldAt(fakeCanvas({ left: 0, top: 0, width: NaN, height: NaN }), me, 50, 50), null);
    assert.equal(worldAt(fakeCanvas({ left: 0, top: 0, width: 0, height: 0 }), me, 50, 50), null);
    assert.equal(worldAt(fakeCanvas({ left: 0, top: 0, width: -100, height: 100 }), me, 50, 50), null);
    const valid = worldAt(fakeCanvas({ left: 0, top: 0, width: 400, height: 300 }), me, 200, 150);
    assert.ok(valid && Number.isFinite(valid.x) && Number.isFinite(valid.y));
  }

  // 3. super/controls.mjs pollGamepad with non-iterable pads
  {
    const idle = pollGamepad(undefined, () => ({}));
    assert.deepEqual(idle, { x: 0, y: 0, fast: false, sprint: false, jump: false, action: false });
    const throwingIter = { [Symbol.iterator]() { throw new Error("boom"); } };
    assert.deepEqual(pollGamepad(undefined, () => throwingIter), idle);
  }

  // 4. store/publish.mjs publishForm malformed URL opens <details>, focuses field, shows HTTPS error (Chromium)
  {
    const { server, browser } = await withBrowserHarness(t);
    const context = await browser.newContext({ viewport: { width: 1024, height: 768 }, serviceWorkers: "block" });
    const page = await context.newPage();
    const pageErrors = [];
    page.on("pageerror", err => pageErrors.push(err.message));

    await page.goto(`${server.baseUrl}/__e2e_harness__`, { waitUntil: "domcontentloaded" });
    const res = await page.evaluate(async () => {
      const { publishForm } = await import("/pkgs/id-explorer/store/publish.mjs");
      const host = document.getElementById("host");
      const submitted = [];
      publishForm(
        host,
        {
          actor: { id: "user1" },
          namespaces: ["user1"],
          listings: [],
          maxPackageBytes: 1048576,
        },
        payload => submitted.push(payload),
      );
      const form = host.querySelector("form");
      form.noValidate = true; // bypass native browser url constraint to test publishForm's JS validation directly
      const f = name => form.elements.namedItem(name);
      f("name").value = "demo-app";
      f("version").value = "1.0.0";
      f("primaryGenre").value = "arcade";
      f("platforms").value = "Web";
      const dt = new DataTransfer();
      dt.items.add(new File(["hello"], "demo.wasm", { type: "application/wasm" }));
      f("release").files = dt.files;

      // Put malformed URL into collapsed <details> image input
      const imageInput = f("image");
      const details = imageInput.closest("details");
      details.removeAttribute("open");
      imageInput.value = "not a url";

      form.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
      await new Promise(r => setTimeout(r, 20));

      return {
        detailsOpen: details.hasAttribute("open"),
        focusedName: document.activeElement?.getAttribute("name") || "",
        errorText: form.querySelector(".pub-error")?.textContent || "",
        submittedCount: submitted.length,
      };
    });

    assert.deepEqual(pageErrors, [], `unexpected page errors: ${pageErrors.join("; ")}`);
    assert.equal(res.detailsOpen, true, "malformed URL must open parent <details>");
    assert.equal(res.focusedName, "image", "malformed URL must focus offending field");
    assert.match(res.errorText, /HTTPS/i, `malformed URL must display HTTPS validation message (got ${JSON.stringify(res.errorText)})`);
    assert.equal(res.submittedCount, 0, "malformed URL must block submission");
  }
});

// ============================================================================
// T5-TOUCH-BOARD-1: touch/view.mjs watch(canvas) pointerId isolation, off-canvas cleanup & drawLoop DPR guard
// ============================================================================
test("T5-TOUCH-BOARD-1: touch/view watch(canvas) isolates pointerId, cleans off-canvas pointerup/blur/lostpointercapture/stop(), and guards negative DPR in drawLoop", t => {
  const dom = makeFakeDom();
  dom.installGlobals(t);

  // 1. falling-sand-lab (drag: true, capture throws): off-canvas pointerup / blur / lostpointercapture, multi-touch, and stop()
  {
    const surface = dom.document.createElement("div");
    dom.body.append(surface);
    const sent = [];
    const touch = createTouch("falling-sand-lab", { send: cmds => sent.push(cmds), active: () => true });
    const rows = Array.from({ length: 10 }, () => "          ");
    touch.paint(surface, { element: "sand", brush: 1, rows, seed: 1 }, "sand");
    const canvas = surface.querySelector("canvas");
    assert.ok(canvas);
    canvas._throwOnCapture = true;
    canvas.setBoundingClientRect({ left: 0, top: 0, width: 200, height: 200 });

    // Off-canvas window pointerup clears active boardPress -> later foreign pointermove emits 0 paints
    canvas.dispatchEvent(makePointerEvent("pointerdown", { pointerId: 1, button: 0, clientX: 25, clientY: 25 }));
    assert.equal(sent.length, 1);
    dom.window.dispatchEvent(makePointerEvent("pointerup", { pointerId: 1, clientX: 600, clientY: 600 }));
    assert.equal(dom.window.listenerCount(), 0, "off-canvas pointerup must detach window listeners");
    canvas.dispatchEvent(makePointerEvent("pointermove", { pointerId: 2, buttons: 1, clientX: 110, clientY: 110 }));
    assert.equal(sent.length, 1, "no spurious paint after off-canvas pointerup");

    // Window blur clears active boardPress
    canvas.dispatchEvent(makePointerEvent("pointerdown", { pointerId: 3, button: 0, clientX: 25, clientY: 25 }));
    const afterBlurDown = sent.length;
    dom.window.dispatchEvent(new Event("blur"));
    assert.equal(dom.window.listenerCount(), 0);
    canvas.dispatchEvent(makePointerEvent("pointermove", { pointerId: 3, buttons: 1, clientX: 150, clientY: 150 }));
    assert.equal(sent.length, afterBlurDown, "no spurious paint after blur");

    // lostpointercapture clears active boardPress
    canvas.dispatchEvent(makePointerEvent("pointerdown", { pointerId: 4, button: 0, clientX: 25, clientY: 25 }));
    const afterLpcDown = sent.length;
    canvas.dispatchEvent(makePointerEvent("lostpointercapture", { pointerId: 4 }));
    assert.equal(dom.window.listenerCount(), 0);
    canvas.dispatchEvent(makePointerEvent("pointermove", { pointerId: 4, buttons: 1, clientX: 150, clientY: 150 }));
    assert.equal(sent.length, afterLpcDown, "no spurious paint after lostpointercapture");

    // Multi-touch: finger 1 (10) drags while finger 2 (11) lifts -> finger 1 keeps painting
    canvas.dispatchEvent(makePointerEvent("pointerdown", { pointerId: 10, button: 0, clientX: 10, clientY: 10 }));
    const afterF1Down = sent.length;
    canvas.dispatchEvent(makePointerEvent("pointerdown", { pointerId: 11, button: 0, clientX: 170, clientY: 170 }));
    canvas.dispatchEvent(makePointerEvent("pointerup", { pointerId: 11, clientX: 170, clientY: 170 }));
    dom.window.dispatchEvent(makePointerEvent("pointerup", { pointerId: 11, clientX: 600, clientY: 600 }));
    canvas.dispatchEvent(makePointerEvent("pointermove", { pointerId: 10, buttons: 1, clientX: 90, clientY: 90 }));
    assert.equal(sent.length, afterF1Down + 1, "finger 1 must continue painting after foreign finger 2 lifts");

    // stop() clears active drag state and leaves 0 leaked window listeners
    touch.stop();
    assert.equal(dom.window.listenerCount(), 0, "stop() must leave 0 leaked window listeners");
    canvas.dispatchEvent(makePointerEvent("pointermove", { pointerId: 10, buttons: 1, clientX: 170, clientY: 170 }));
    assert.equal(sent.length, afterF1Down + 1, "stop() must clear active board drag state");
    surface.remove();
  }

  // 2. missile-command (drag: false): off-canvas window pointerup prevents later outside-originated pointerup(2) from firing
  {
    const surface = dom.document.createElement("div");
    dom.body.append(surface);
    const sent = [];
    const touch = createTouch("missile-command", { send: cmds => sent.push(cmds), active: () => true });
    const mc = TOUCH_FIXTURES["missile-command"];
    touch.paint(surface, mc.records, mc.text);
    const canvas = surface.querySelector("canvas");
    assert.ok(canvas);
    canvas.setBoundingClientRect({ left: 0, top: 0, width: 300, height: 200 });
    canvas.dispatchEvent(makePointerEvent("pointerdown", { pointerId: 1, button: 0, clientX: 150, clientY: 100 }));
    dom.window.dispatchEvent(makePointerEvent("pointerup", { pointerId: 1, clientX: 600, clientY: 600 }));
    canvas.dispatchEvent(makePointerEvent("pointerup", { pointerId: 2, clientX: 152, clientY: 100 }));
    assert.deepEqual(sent, [], "outside-originated pointerup after off-canvas lift must emit 0 commands");
    touch.stop();
    assert.equal(dom.window.listenerCount(), 0);
    surface.remove();
  }

  // 3. slitherlink drawLoop with devicePixelRatio = -2 produces positive finite canvas dimensions
  {
    patchGlobal(t, "devicePixelRatio", -2);
    const surface = dom.document.createElement("div");
    dom.body.append(surface);
    const touch = createTouch("slitherlink", { send: () => {}, active: () => true });
    touch.paint(surface, {
      size: 4,
      clues: ["....", "....", "....", "...."],
      h_edges: ["....", "....", "....", "....", "...."],
      v_edges: [".....", ".....", ".....", "....."],
      moves: 0,
      won: false,
      seed: 1,
    }, "slitherlink");
    const canvas = surface.querySelector("canvas");
    assert.ok(canvas && Number.isFinite(canvas.width) && canvas.width > 0 && Number.isFinite(canvas.height) && canvas.height > 0,
      `slitherlink drawLoop with devicePixelRatio=-2 must produce positive finite dims (got ${canvas?.width}x${canvas?.height})`);
    touch.stop();
    surface.remove();
  }
});

// ============================================================================
// T5-W1-1: super/controls.mjs tapTarget capture-failure off-canvas release & buttons === 0 oracle
// ============================================================================
test("T5-W1-1: super/controls tapTarget stops sprint drag on window pointerup/pointercancel/blur when setPointerCapture throws and on buttons === 0", t => {
  const dom = makeFakeDom();
  dom.installGlobals(t);

  const canvas = dom.document.createElement("canvas");
  canvas._throwOnCapture = true;
  dom.body.append(canvas);

  const taps = [];
  const drags = [];
  tapTarget(canvas, () => true, target => taps.push(target), e => ({ x: e.clientX, y: e.clientY }), (dx, dy, tier) => drags.push([dx, dy, tier]));

  // 1. Capture throws -> sprint drag -> off-canvas window pointerup stops drag & detaches all window listeners
  const base = { pointerId: 1, button: 0, isPrimary: true, clientX: 100, clientY: 100 };
  canvas.onpointerdown(base);
  assert.equal(dom.window.listenerCount(), 3, "active tapTarget press must attach 3 window fallback listeners");
  canvas.onpointermove({ ...base, buttons: 1, clientX: 250, clientY: 100 });
  assert.deepEqual(drags.at(-1), [1, 0, "sprint"]);
  dom.window.dispatchEvent(makePointerEvent("pointerup", { pointerId: 1, clientX: 900, clientY: 900 }));
  assert.deepEqual(drags.at(-1), [0, 0, null], "window pointerup must immediately stop sprint drag");
  assert.equal(dom.window.listenerCount(), 0, "window fallback listeners must drop to 0");

  // 2. window pointercancel stops drag and detaches listeners
  drags.length = 0;
  canvas.onpointerdown({ ...base, pointerId: 2 });
  canvas.onpointermove({ ...base, pointerId: 2, buttons: 1, clientX: 250, clientY: 100 });
  dom.window.dispatchEvent(makePointerEvent("pointercancel", { pointerId: 2 }));
  assert.deepEqual(drags, [[1, 0, "sprint"], [0, 0, null]]);
  assert.equal(dom.window.listenerCount(), 0);

  // 3. window blur stops drag and detaches listeners
  drags.length = 0;
  canvas.onpointerdown({ ...base, pointerId: 3 });
  canvas.onpointermove({ ...base, pointerId: 3, buttons: 1, clientX: 250, clientY: 100 });
  dom.window.dispatchEvent(new Event("blur"));
  assert.deepEqual(drags, [[1, 0, "sprint"], [0, 0, null]]);
  assert.equal(dom.window.listenerCount(), 0);

  // 4. canvas.onpointermove with buttons === 0 clears active drag immediately
  drags.length = 0;
  canvas.onpointerdown({ ...base, pointerId: 4 });
  canvas.onpointermove({ ...base, pointerId: 4, buttons: 1, clientX: 250, clientY: 100 });
  canvas.onpointermove({ ...base, pointerId: 4, buttons: 0, clientX: 260, clientY: 100 });
  assert.deepEqual(drags, [[1, 0, "sprint"], [0, 0, null]]);
  assert.equal(dom.window.listenerCount(), 0);
  assert.deepEqual(taps, []);
});

// ============================================================================
// T5-W1-2: player/hold.mjs throwing send() rollback & destroy() try/finally oracle
// ============================================================================
test("T5-W1-2: player/hold rolls back throwing send() in installArcade/installHold/installThrust and runs destroy() cleanup in try/finally", t => {
  const clock = makeManualClock();
  const dom = makeFakeDom({ clock });
  dom.installGlobals(t);

  // 1. installArcade (bricks) throwing send() leaves 0 timers and clears data-held
  {
    const pad = dom.document.createElement("div");
    const btnA = dom.document.createElement("button");
    btnA.dataset.key = "a";
    const btnD = dom.document.createElement("button");
    btnD.dataset.key = "d";
    pad.append(btnA, btnD);
    dom.body.append(pad);
    const surface = dom.document.createElement("div");
    dom.body.append(surface);

    let downHandler = null;
    const origAdd = btnA.addEventListener.bind(btnA);
    btnA.addEventListener = (type, fn, opts) => {
      if (type === "pointerdown") downHandler = fn;
      return origAdd(type, fn, opts);
    };
    const ctrl = installArcade({
      id: "bricks",
      pad,
      surface,
      encode: k => k,
      send: () => { throw new Error("bricks boom"); },
      begin: () => true,
      active: () => true,
    });
    assert.throws(() => downHandler(makePointerEvent("pointerdown", { button: 0, pointerId: 1 })), /bricks boom/);
    assert.equal(clock.activeCount, 0, "bricks throwing send() must leave 0 pending timers");
    assert.equal("held" in btnA.dataset, false, "bricks throwing send() must clear data-held");
    ctrl.destroy();
    pad.remove();
    surface.remove();
  }

  // 2. installArcade (pacifism) throwing send() leaves 0 timers and clears stick data-held
  {
    const pad = dom.document.createElement("div");
    for (const k of ["w", "a", "s", "d"]) {
      const b = dom.document.createElement("button");
      b.dataset.key = k;
      pad.append(b);
    }
    dom.body.append(pad);
    const surface = dom.document.createElement("div");
    dom.body.append(surface);
    let stickDown = null;
    const origCreate = dom.document.createElement.bind(dom.document);
    dom.document.createElement = tag => {
      const node = origCreate(tag);
      const origAdd = node.addEventListener.bind(node);
      node.addEventListener = (type, fn, opts) => {
        if (type === "pointerdown" && node.className === "thumbstick") stickDown = fn;
        return origAdd(type, fn, opts);
      };
      return node;
    };
    const ctrl = installArcade({
      id: "pacifism",
      pad,
      surface,
      encode: k => k,
      send: () => { throw new Error("pacifism boom"); },
      begin: () => true,
      active: () => true,
    });
    dom.document.createElement = origCreate;
    const stick = pad.querySelector(".thumbstick");
    stick.setBoundingClientRect({ left: 0, top: 0, width: 100, height: 100 });
    assert.ok(stickDown);
    assert.throws(() => stickDown(makePointerEvent("pointerdown", { button: 0, pointerId: 1, clientX: 95, clientY: 50 })), /pacifism boom/);
    assert.equal(clock.activeCount, 0, "pacifism throwing send() must leave 0 pending timers");
    assert.equal("held" in stick.dataset, false, "pacifism throwing send() must clear stick data-held");
    ctrl.destroy();
    pad.remove();
    surface.remove();
  }

  // 3. installHold (cave-copter thrust) & installThrust throwing send() on destroy() still aborts all listeners
  {
    const pad = dom.document.createElement("div");
    const btn = dom.document.createElement("button");
    btn.dataset.key = "x";
    pad.append(btn);
    dom.body.append(pad);
    let failOnRelease = false;
    const cancel = installHold(pad, "cave-copter", () => { if (failOnRelease) throw new Error("cave thrust boom"); }, () => true, { mode: "hold" });
    btn.dispatchEvent(makePointerEvent("pointerdown", { button: 0, pointerId: 1 }));
    failOnRelease = true;
    assert.throws(() => cancel.destroy(), /cave thrust boom/);
    assert.equal(dom.window.listenerCount(), 0, "installHold destroy() must release window listeners even on throw");
    assert.equal(dom.document.listenerCount(), 0, "installHold destroy() must release document listeners even on throw");
    assert.equal("held" in btn.dataset, false);
    pad.remove();

    const btnT = dom.document.createElement("button");
    dom.body.append(btnT);
    let failT = false;
    const ctrlT = installThrust(btnT, cmd => { if (failT && cmd === "thrust-off") throw new Error("thrust-off boom"); }, () => true, { doc: dom.document, win: dom.window });
    btnT.dispatchEvent(makePointerEvent("pointerdown", { button: 0, pointerId: 1 }));
    failT = true;
    assert.throws(() => ctrlT.destroy(), /thrust-off boom/);
    assert.equal(dom.window.listenerCount(), 0, "installThrust destroy() must abort window listeners in finally");
    assert.equal(dom.document.listenerCount(), 0, "installThrust destroy() must abort document listeners in finally");
    btnT.remove();
  }
});

// ============================================================================
// T5-W1-3: player/hold.mjs installArcade captured click reset & omitted pointerId sentinel oracle
// ============================================================================
test("T5-W1-3: player/hold installArcade resets captured on cancel/click/blur and keeps pacifism stick alive when pointerId is omitted", t => {
  const clock = makeManualClock();
  const dom = makeFakeDom({ clock });
  dom.installGlobals(t);

  // 1. Sticky captured click suppression resets cleanly on pointercancel, consumed click, and blur
  {
    const pad = dom.document.createElement("div");
    const btnA = dom.document.createElement("button");
    btnA.dataset.key = "a";
    const btnD = dom.document.createElement("button");
    btnD.dataset.key = "d";
    pad.append(btnA, btnD);
    dom.body.append(pad);
    const surface = dom.document.createElement("div");
    dom.body.append(surface);

    const ctrl = installArcade({
      id: "bricks",
      pad,
      surface,
      encode: k => k,
      send: () => {},
      begin: () => true,
      active: () => true,
    });
    const clicks = [];
    btnA.addEventListener("click", () => clicks.push("a"));

    // pointerdown -> pointercancel -> click({ detail: 1 }) must NOT be swallowed
    btnA.dispatchEvent(makePointerEvent("pointerdown", { button: 0, pointerId: 1 }));
    btnA.dispatchEvent(makePointerEvent("pointercancel", { pointerId: 1 }));
    btnA.dispatchEvent(Object.assign(new Event("click", { bubbles: true, cancelable: true }), { detail: 1 }));
    assert.deepEqual(clicks, ["a"], "post-pointercancel click must reach button handler");

    // Normal tap: pointerdown -> pointerup -> click({ detail: 1 }) consumes suppression once; next click passes
    btnA.dispatchEvent(makePointerEvent("pointerdown", { button: 0, pointerId: 2 }));
    btnA.dispatchEvent(makePointerEvent("pointerup", { pointerId: 2 }));
    btnA.dispatchEvent(Object.assign(new Event("click", { bubbles: true, cancelable: true }), { detail: 1 }));
    assert.deepEqual(clicks, ["a"], "compatibility click after normal tap must be suppressed");
    btnA.dispatchEvent(Object.assign(new Event("click", { bubbles: true, cancelable: true }), { detail: 1 }));
    assert.deepEqual(clicks, ["a", "a"], "subsequent click after consumed tap must not be swallowed");

    ctrl.destroy();
    pad.remove();
    surface.remove();
  }

  // 2. pacifism thumbstick with omitted pointerId survives unrelated keyboard release
  {
    const pad = dom.document.createElement("div");
    for (const k of ["w", "a", "s", "d"]) {
      const b = dom.document.createElement("button");
      b.dataset.key = k;
      pad.append(b);
    }
    dom.body.append(pad);
    const surface = dom.document.createElement("div");
    dom.body.append(surface);

    const ctrl = installArcade({
      id: "pacifism",
      pad,
      surface,
      encode: k => k,
      send: () => {},
      begin: () => true,
      active: () => true,
    });
    const stick = pad.querySelector(".thumbstick");
    stick.setBoundingClientRect({ left: 0, top: 0, width: 100, height: 100 });

    // Synthetic pointerdown with omitted pointerId (undefined)
    stick.dispatchEvent(Object.assign(new Event("pointerdown", { bubbles: true, cancelable: true }), { button: 0, clientX: 95, clientY: 50 }));
    assert.equal(clock.activeCount, 1, "stick with omitted pointerId must arm 25ms interval");

    const kd = Object.assign(new Event("keydown", { bubbles: true, cancelable: true }), { key: "d", code: "KeyD" });
    Object.defineProperty(kd, "target", { value: surface, configurable: true });
    dom.window.dispatchEvent(kd);
    dom.window.dispatchEvent(Object.assign(new Event("keyup", { bubbles: true }), { key: "d", code: "KeyD" }));
    assert.equal(clock.activeCount, 1, "unrelated keyboard keyup must NOT stop stick with omitted pointerId");

    stick.dispatchEvent(Object.assign(new Event("pointerup", { bubbles: true }), {}));
    assert.equal(clock.activeCount, 0, "stick pointerup with omitted pointerId stops interval cleanly");
    ctrl.destroy();
    pad.remove();
    surface.remove();
  }
});

// ============================================================================
// T5-W1-4: super/backroom.mjs createPoolAnimator re-entrant stop() & Pool multi-touch button preemption oracle
// ============================================================================
test("T5-W1-4: backroom createPoolAnimator guards re-entrant stop() in onFrame and Pool bindHoldButton clears preempted multi-touch button click suppression", async t => {
  // 1. createPoolAnimator re-entrant stop(false) during play() and step()
  {
    let playRafs = 0;
    const anim1 = createPoolAnimator({
      raf: () => { playRafs++; return playRafs; },
      caf: () => {},
      onFrame: () => anim1.stop(false),
    });
    assert.equal(anim1.play([[0, 0], [1, 1]]), false);
    assert.equal(anim1.isRunning(), false);
    assert.equal(playRafs, 0, "re-entrant stop() during play() must schedule 0 rAFs");

    const stepCbs = [];
    let count = 0;
    const anim2 = createPoolAnimator({
      raf: cb => { stepCbs.push(cb); return stepCbs.length; },
      caf: () => {},
      onFrame: () => { if (++count === 2) anim2.stop(false); },
    });
    assert.equal(anim2.play([[0, 0], [1, 1], [2, 2]]), true);
    assert.equal(stepCbs.length, 1);
    assert.equal(stepCbs[0](17), false);
    assert.equal(anim2.isRunning(), false);
    assert.equal(stepCbs.length, 1, "re-entrant stop() during step() must schedule 0 extra rAFs");
  }

  // 2. Pool bindHoldButton overlapping 2-button hold + off-button release in real Chromium
  const { server, browser } = await withBrowserHarness(t);
  const context = await browser.newContext({ viewport: { width: 1024, height: 768 }, serviceWorkers: "block" });
  const page = await context.newPage();
  const pageErrors = [];
  page.on("pageerror", err => pageErrors.push(err.message));
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.goto(`${server.baseUrl}/__e2e_harness__`, { waitUntil: "domcontentloaded" });

  const res = await page.evaluate(async () => {
    const { backroom } = await import("/pkgs/id-explorer/super/backroom.mjs");
    const host = document.getElementById("host");
    const writes = [];
    let closeCb = null;
    backroom("pool", {
      panel: () => host,
      read: () => null,
      write: (_k, v) => { writes.push(structuredClone(v)); return true; },
      watch: () => {},
      sound: () => {},
      onClose: fn => { closeCb = fn; },
    });

    const aimLeft = host.querySelector('[data-aim="-1"]');
    const aimRight = host.querySelector('[data-aim="1"]');
    const hitBtn = host.querySelector("[data-hit]");

    // Finger 1 holds aimLeft (-0.06), Finger 2 presses aimRight (+0.06 -> net 0)
    aimLeft.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true, cancelable: true, pointerId: 10, button: 0 }));
    aimRight.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true, cancelable: true, pointerId: 11, button: 0 }));
    // Finger 1 lifts off-button; Finger 2 lifts cleanly on aimRight
    window.dispatchEvent(new PointerEvent("pointerup", { bubbles: true, pointerId: 10 }));
    aimRight.dispatchEvent(new PointerEvent("pointerup", { bubbles: true, pointerId: 11 }));
    aimRight.dispatchEvent(new MouseEvent("click", { bubbles: true, detail: 1 }));
    // Subsequent click on preempted aimLeft MUST fire immediately (angle -> -0.06)
    aimLeft.dispatchEvent(new MouseEvent("click", { bubbles: true, detail: 1 }));
    hitBtn.click();
    closeCb?.();
    return { angle: writes[0]?.shot?.angle };
  });

  assert.deepEqual(pageErrors, [], `unexpected page errors: ${pageErrors.join("; ")}`);
  assert.ok(Math.abs(res.angle - (-0.06)) < 1e-6, `preempted aimLeft click must fire immediately (expected -0.06, got ${res.angle})`);
});

// ============================================================================
// T5-W1-5: reach/sea.mjs worldAt non-finite me.x / me.y oracle
// ============================================================================
test("T5-W1-5: reach/sea worldAt returns null when me.x or me.y is non-finite", () => {
  const canvas = { getBoundingClientRect: () => ({ left: 0, top: 0, width: 400, height: 300 }) };
  assert.equal(worldAt(canvas, { x: NaN, y: 10 }, 200, 200), null);
  assert.equal(worldAt(canvas, { x: 10, y: Infinity }, 200, 200), null);
  assert.equal(worldAt(canvas, { x: -Infinity, y: 10 }, 200, 200), null);
  const ok = worldAt(canvas, { x: 10, y: 10 }, 200, 200);
  assert.ok(ok && Number.isFinite(ok.x) && Number.isFinite(ok.y));
});

