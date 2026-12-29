import test from "node:test";
import assert from "node:assert/strict";
import {
  planBeatSchedule,
  parseMetronomeState,
  parseRhythmState,
} from "../player/club/rhythm.mjs";
import {
  extractTextGrid,
  parseSlipstreamState,
} from "../player/club/grid-canvas.mjs";

test("planBeatSchedule spaces beats accurately at 120 BPM and 90 BPM 3/4 without overlap", () => {
  // 120 BPM = 0.5s/beat, accents on beat 1 of 4/4
  let state = {
    now: 1.0,
    horizonSec: 0.6,
    bpm: 120,
    beatsPerBar: 4,
    accents: [1],
    nextBeatIndex: 0,
    nextBeatTime: 1.0,
  };
  const first = planBeatSchedule(state);
  assert.deepEqual(
    first.events.map(e => [e.beatInBar, Number(e.time.toFixed(3)), e.accented]),
    [[1, 1.0, true], [2, 1.5, false]],
  );
  // Advancing lookahead window emits beat 3 and 4 next without repeating beat 1 or 2
  const second = planBeatSchedule({
    ...state,
    now: 1.7,
    horizonSec: 0.9,
    nextBeatIndex: first.nextBeatIndex,
    nextBeatTime: first.nextBeatTime,
  });
  assert.deepEqual(
    second.events.map(e => [e.beatInBar, Number(e.time.toFixed(3)), e.accented]),
    [[3, 2.0, false], [4, 2.5, false]],
  );

  // 90 BPM in 3/4 = 0.6667s/beat with accents on 1 & 3
  const waltz = planBeatSchedule({
    now: 0,
    horizonSec: 1.4,
    bpm: 90,
    beatsPerBar: 3,
    accents: [1, 3],
    nextBeatIndex: 0,
    nextBeatTime: 0,
  });
  assert.equal(waltz.events.length, 3);
  assert.equal(waltz.events[0].accented, true);
  assert.equal(waltz.events[1].accented, false);
  assert.equal(waltz.events[2].accented, true);
  assert.ok(Math.abs(waltz.events[1].time - 2 / 3) < 1e-6);

  // Stall recovery skips ahead without flooding missed beats
  const stalled = planBeatSchedule({
    now: 50.0,
    horizonSec: 0.14,
    bpm: 120,
    beatsPerBar: 4,
    accents: [1],
    nextBeatIndex: 1,
    nextBeatTime: 1.5,
  });
  assert.ok(stalled.events.length >= 1 && stalled.events.length <= 2);
  assert.ok(stalled.events[0].time >= 49.98);
});

test("parseMetronomeState parses Panel lines and computes beat/bar durations", () => {
  const parsed = parseMetronomeState({
    lines: [
      "Tempo: 92.5 BPM",
      "Time signature: 6/8",
      "Beat: 648.65 ms, bar: 3891.89 ms",
      "Accents: > . . > . .",
      "Taps: 4, average interval 648.5 ms",
    ],
  });
  assert.equal(parsed.bpm, 92.5);
  assert.equal(parsed.beats, 6);
  assert.equal(parsed.unit, 8);
  assert.deepEqual(parsed.accents, [1, 4]);
  assert.equal(parsed.tapCount, 4);
  assert.equal(parsed.avgMs, 648.5);
  assert.ok(Math.abs(parsed.beatMs - 60000 / 92.5) < 1e-6);
});

test("parseRhythmState parses 4-lane grid rows and telemetry from Game.roc output", () => {
  const view = [
    "tick 12  score 420  combo 4",
    "|   | o |   |   |",
    "| o |   |   | o |",
    "|===|=O=|===|===|",
  ].join("\n");
  const parsed = parseRhythmState({ tick: 12, score: 420, combo: 4, accuracy: 92, last: "perfect" }, view);
  assert.equal(parsed.tick, 12);
  assert.equal(parsed.combo, 4);
  assert.equal(parsed.last, "perfect");
  assert.equal(parsed.gridRows.length, 3);
  assert.equal(parsed.gridRows[0][1].active, true);
  assert.equal(parsed.gridRows[0][0].active, false);
  assert.equal(parsed.gridRows[2][1].strikeLine, true);
  assert.equal(parsed.gridRows[2][1].active, true);
});

test("extractTextGrid detects rectangular game boards while rejecting prose and metadata", () => {
  const maze = [
    "Floor 1",
    "######",
    "#@..*#",
    "#..#.#",
    "######",
    "Moves: 3",
  ].join("\n");
  const detected = extractTextGrid(maze, null);
  assert.ok(detected);
  assert.equal(detected.rows.length, 4);
  assert.equal(detected.rows[0].length, 6);
  assert.equal(detected.rows[1][1], "@");

  const structured = extractTextGrid("", {
    grid: [
      ["2", "0", "4", "0"],
      ["0", "2", "0", "8"],
      ["4", "8", "16", "2"],
      ["0", "0", "2", "4"],
    ],
    cursor: [2, 2],
  });
  assert.ok(structured);
  assert.deepEqual(structured.cursor, [2, 2]);
  assert.equal(structured.rows[2][2], "16");

  const prose = [
    "Tempo: 120 BPM",
    "Time signature: 4/4",
    "Beat: 500 ms, bar: 2000 ms",
    "Accents: > . . .",
    "Status: ready",
  ].join("\n");
  assert.equal(extractTextGrid(prose, null), null);
});

test("parseSlipstreamState extracts racer distances and heats", () => {
  const rec = {
    round: 3,
    outcome: 0,
    a: { distance: 5, heat: 2, choice: 0 },
    b: { distance: 4, heat: 1, choice: 0 },
  };
  const state = parseSlipstreamState("", rec);
  assert.equal(state.round, 3);
  assert.equal(state.a.dist, 5);
  assert.equal(state.a.heat, 2);
  assert.equal(state.b.dist, 4);
});

import { abyssSwipe, abyssStep, abyssPanelActions, drawAbyssTile, drawCoverFallback } from "../player/club/grid-canvas.mjs";

test("Abyss oracle • one command per tile tap, avoiding traps, stone and merchant detours",()=>{
  const rows=["#######","#@^..>#","#..M..#","#.....#","#######"].map(r=>[...r]);
  assert.equal(abyssStep(rows,5,1),"s");
  assert.equal(abyssStep(rows,2,1),"d");
  assert.equal(abyssStep(rows,0,1),"");
  assert.equal(abyssStep(rows,1,1),"");
  rows[1][2]="e";
  assert.equal(abyssStep(rows,2,1),"d");
  rows[1][2]=">";
  assert.equal(abyssStep(rows,2,1),"d");
});

test("Abyss oracle • every dungeon object has artwork and merchant buttons reflect stock",()=>{
  const cells=[];
  for (const icon of "@eEBM$+>g^") {
    const start=cells.length;
    drawAbyssTile({fillRect(...args){cells.push(args);}},icon,0,0,24);
    assert.ok(cells.length>start+3,icon);
  }
  const panel="tonic: 12g (stock 4)\nether: 20g (stock 0)\n1: Scout Ring x1 (wt 2)";
  assert.deepEqual(abyssPanelActions(panel),[["buy tonic","Buy tonic · 12g"],["equip 1","Equip Scout Ring"]]);
});

test("Abyss swipes commit one cardinal move outside the tap radius",()=>{
  for(const [x,y,key] of [[0,0,""],[-20,1,""],[23,-7,"d"],[-24,-10,"a"],[-10,-50,"w"],[6,42,"s"]])
    assert.equal(abyssSwipe(x,y),key);
});

test("Abyss bag actions distinguish consumables from gear and keep the original indices",()=>{
  const text="0: Healing Tonic x2 (wt 1)\n1: Aether Vial x3 (wt 1)\n2: Ward Scroll x1 (wt 1)\n3: Warded Cloak x1 (wt 4)";
  assert.deepEqual(abyssPanelActions(text),[
    ["use tonic","Use Healing Tonic"],["use ether","Use Aether Vial"],
    ["use ward","Use Ward Scroll"],["equip 3","Equip Warded Cloak"]
  ]);
});

test("oracle: drawCoverFallback blocks Object.prototype family keys and coercible objects from leaking into fillStyle", () => {
  const badFamilies = [
    "toString",
    "constructor",
    "valueOf",
    "__proto__",
    "hasOwnProperty",
    "isPrototypeOf",
    "propertyIsEnumerable",
    "toLocaleString",
    { toString() { return "arcade"; } },
  ];
  for (const family of badFamilies) {
    const fills = [];
    const ctx = {
      set fillStyle(v) { fills.push(v); },
      set strokeStyle(_) {},
      set lineWidth(_) {},
      set font(_) {},
      set textAlign(_) {},
      set textBaseline(_) {},
      fillRect() {},
      beginPath() {},
      roundRect() {},
      fill() {},
      stroke() {},
      fillText() {},
    };
    drawCoverFallback(ctx, 320, 200, "test-game", { name: "Test", family }, "");
    assert.ok(fills.length > 0, "cover rendered fills");
    for (const v of fills) {
      assert.equal(typeof v, "string", `fillStyle must be string for family=${String(family)}, got ${typeof v}`);
      assert.equal(v.includes("native code"), false, `fillStyle must not leak [native code]: ${v}`);
      assert.equal(v.includes("function "), false, `fillStyle must not leak function source: ${v}`);
    }
  }
});

test("oracle: drawAbyssTile ignores Object.prototype keys, coercible objects, and degenerate sizes without throwing", () => {
  const badTokens = [
    "toString",
    "constructor",
    "__proto__",
    "valueOf",
    "hasOwnProperty",
    "isPrototypeOf",
    { toString() { return "@"; } },
    null,
    undefined,
  ];
  for (const token of badTokens) {
    const fills = [];
    const rects = [];
    const ctx = {
      set fillStyle(v) { fills.push(v); },
      fillRect(x, y, w, h) { rects.push({ x, y, w, h }); },
    };
    assert.doesNotThrow(() => drawAbyssTile(ctx, token, 0, 0, 24), `token=${String(token)}`);
    assert.equal(rects.length, 2, `unknown/prototype token=${String(token)} draws only base floor tiles`);
    for (const v of fills) {
      assert.equal(typeof v, "string");
      assert.equal(v.includes("native code"), false);
    }
  }
  // Degenerate sizes early-return cleanly
  for (const size of [0, -10, NaN, Infinity]) {
    const rects = [];
    const ctx = { set fillStyle(_) {}, fillRect(...a) { rects.push(a); } };
    assert.doesNotThrow(() => drawAbyssTile(ctx, "@", 0, 0, size));
    assert.equal(rects.length, 0);
  }
});

test("oracle: drawCoverFallback guards degenerate dimensions and clamps tiny dimensions to non-negative finite geometry", () => {
  const makeRecorder = (withRoundRect) => {
    const ops = [];
    const ctx = {
      set fillStyle(_) {},
      set strokeStyle(_) {},
      set lineWidth(_) {},
      set font(_) {},
      set textAlign(_) {},
      set textBaseline(_) {},
      fillRect(x, y, w, h) { ops.push({ op: "fillRect", x, y, w, h }); },
      beginPath() {},
      fill() {},
      stroke() {},
      moveTo(x, y) { ops.push({ op: "moveTo", x, y }); },
      lineTo(x, y) { ops.push({ op: "lineTo", x, y }); },
      quadraticCurveTo(cpx, cpy, x, y) { ops.push({ op: "qCurve", cpx, cpy, x, y }); },
      closePath() {},
      fillText(_t, x, y, maxW) { ops.push({ op: "fillText", x, y, maxW }); },
    };
    if (withRoundRect) {
      ctx.roundRect = (x, y, w, h, r) => ops.push({ op: "roundRect", x, y, w, h, r });
    }
    return { ctx, ops };
  };

  // Degenerate inputs must draw nothing at all
  const degenerate = [
    [0, 0],
    [-10, 50],
    [50, -10],
    [-5, -5],
    [NaN, 100],
    [100, NaN],
    [Infinity, 100],
    [100, Infinity],
  ];
  for (const [w, h] of degenerate) {
    const { ctx, ops } = makeRecorder(true);
    assert.doesNotThrow(() => drawCoverFallback(ctx, w, h, "test", { name: "Test", family: "arcade" }, "LINE 1"));
    assert.equal(ops.length, 0, `degenerate (${w}x${h}) must early-return with zero drawing ops`);
  }

  // Tiny positive dimensions must produce only finite, non-negative rect widths/heights/radii
  const tiny = [[1, 1], [4, 4], [8, 8], [12, 12], [20, 20], [40, 40]];
  for (const withRoundRect of [true, false]) {
    for (const opening of ["", "ROW 1\nROW 2"]) {
      for (const [w, h] of tiny) {
        const { ctx, ops } = makeRecorder(withRoundRect);
        assert.doesNotThrow(() => drawCoverFallback(ctx, w, h, "test", { name: "Test", family: "arcade" }, opening));
        assert.ok(ops.length >= 1, `tiny (${w}x${h}) draws background fillRect`);
        for (const rec of ops) {
          for (const [k, v] of Object.entries(rec)) {
            if (k === "op") continue;
            if (v === undefined) continue;
            assert.ok(Number.isFinite(v), `${rec.op}.${k} finite for ${w}x${h}`);
            if (k === "w" || k === "h" || k === "r" || k === "maxW") {
              assert.ok(v >= 0, `${rec.op}.${k}=${v} non-negative for ${w}x${h}`);
            }
          }
        }
      }
    }
  }
});

test("oracle: extractTextGrid, computeExteriorVoid, tilePalette, drawCoverFallback survive Object.create(null) and createGridCanvas rejects negative rect clicks", async () => {
  const { computeExteriorVoid, tilePalette, createGridCanvas } = await import("../player/club/grid-canvas.mjs");
  const nullProto = Object.create(null);

  const g = extractTextGrid("", {
    grid: [
      [nullProto, "#", "#"],
      ["#", "@", "#"],
      ["#", "#", Symbol("cell")],
    ],
  });
  assert.ok(g && g.rows.length === 3);
  assert.equal(g.rows[0][0], "");
  assert.equal(g.rows[2][2], "");

  assert.doesNotThrow(() => computeExteriorVoid([[nullProto, "#"], ["#", Symbol("x")]]));
  assert.doesNotThrow(() => tilePalette(nullProto, "sokoban"));
  assert.doesNotThrow(() => tilePalette(Symbol("tok"), "sokoban"));

  const fills = [];
  const ctx = {
    set fillStyle(v) { fills.push(v); },
    set strokeStyle(_) {},
    set lineWidth(_) {},
    set font(_) {},
    set textAlign(_) {},
    set textBaseline(_) {},
    fillRect() {},
    beginPath() {},
    roundRect() {},
    fill() {},
    stroke() {},
    fillText() {},
  };
  assert.doesNotThrow(() => drawCoverFallback(ctx, 240, 144, nullProto, { name: nullProto, family: nullProto }, ""));
  assert.ok(fills.length > 0);

  // Negative/NaN bounding rect click must emit zero commands
  let clickFn = null;
  let rect = { left: 0, top: 0, width: -480, height: -288 };
  const fakeCanvas = {
    width: 0,
    height: 0,
    style: {},
    dataset: {},
    isConnected: false,
    setAttribute() {},
    addEventListener(type, fn) { if (type === "click") clickFn = fn; },
    getBoundingClientRect: () => rect,
    getContext: () => ({
      save() {}, restore() {}, setTransform() {}, fillRect() {}, strokeRect() {},
      beginPath() {}, roundRect() {}, moveTo() {}, lineTo() {}, quadraticCurveTo() {},
      closePath() {}, fill() {}, stroke() {}, fillText() {}, arc() {},
    }),
  };
  const oldDoc = Object.getOwnPropertyDescriptor(globalThis, "document");
  Object.defineProperty(globalThis, "document", {
    value: { createElement: () => fakeCanvas },
    configurable: true,
  });
  try {
    const sent = [];
    const draw = createGridCanvas("sokoban", cmd => sent.push(cmd));
    const pre = {
      isConnected: false,
      clientWidth: 360,
      dataset: { scale: "1" },
      classList: { add() {}, remove() {} },
      querySelector: () => null,
      replaceChildren() {},
    };
    draw(pre, "######\n#. $@#\n######", null, true);
    assert.ok(clickFn, "click listener installed");
    clickFn({ clientX: -240, clientY: -144 });
    rect = { left: 0, top: 0, width: NaN, height: 288 };
    clickFn({ clientX: 120, clientY: 120 });
    assert.deepEqual(sent, [], "negative and NaN rects must never dispatch click commands");
  } finally {
    if (oldDoc) Object.defineProperty(globalThis, "document", oldDoc);
    else delete globalThis.document;
  }
});


