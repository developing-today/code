// Usage: node pkgs/id/apps/falling-sand-lab/test-web.mjs after building the web target.
// Oracle: an independent simulator in this file, written from the rules in
// the README, runs the same scenes and edits. After every tick the browser
// WASM's records must match it cell for cell (rows), by hash and by element
// counts. Host clock ticks, pointer painting and erasing, text commands and
// snapshot round trips mid-run are all checked against it.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(
  new URL("./web/falling-sand-lab-web.wasm", import.meta.url),
);

const W = 40,
  H = 20;
const [EMPTY, SAND, WATER, OIL, FIRE, WOOD, ACID, WALL, SMOKE] = [
  0, 1, 2, 3, 4, 5, 6, 7, 8,
];
const NAMES = [
  "erase",
  "sand",
  "water",
  "oil",
  "fire",
  "wood",
  "acid",
  "wall",
  "smoke",
];
const GLYPH = " :~o^#%X'";
const DENS = { 0: 0, 8: 0, 4: 0, 3: 1, 2: 2, 6: 2, 1: 3 };
const dens = (e) => (e in DENS ? DENS[e] : 9);
const el = (c) => c % 16;
const life = (c) => Math.floor(c / 16);
const mk = (e, l = 0) => e + 16 * l;
const M = 2147483648n;
const lcg = (x) => ((x % M) * 1103515245n + 12345n) % M;
const rnd = (seed, t, i) =>
  Number(
    lcg(lcg(lcg(BigInt(seed) % M) ^ (BigInt(t) % M)) ^ BigInt(i)) / 65536n,
  );
const SIDES = [
  [0, 1],
  [-1, 0],
  [1, 0],
  [0, -1],
];

function step(grid, seed, t) {
  const g = grid.slice(),
    moved = new Array(W * H).fill(false);
  const put = (i, c) => {
    g[i] = c;
    moved[i] = true;
  };
  const swap = (a, b) => {
    const ca = g[a];
    put(a, g[b]);
    put(b, ca);
  };
  const near = (x, y, dx, dy) => {
    const nx = x + dx,
      ny = y + dy;
    return nx >= 0 && nx < W && ny >= 0 && ny < H ? ny * W + nx : -1;
  };
  for (let y = H - 1; y >= 0; y--) {
    for (let k = 0; k < W; k++) {
      const x = t % 2 === 0 ? k : W - 1 - k,
        i = y * W + x;
      if (moved[i]) continue;
      const c = g[i],
        e = el(c),
        r = rnd(seed, t, i);
      if (e === SAND || e === WATER || e === OIL || e === ACID) {
        if (e === ACID && r % 4 === 0) {
          const target = SIDES.map(([dx, dy]) => near(x, y, dx, dy)).find(
            (j) => j >= 0 && (el(g[j]) === SAND || el(g[j]) === WOOD),
          );
          if (target !== undefined) {
            put(target, EMPTY);
            put(i, EMPTY);
            continue;
          }
        }
        const first = r % 2 === 0 ? -1 : 1;
        const cands = [
          [0, 1],
          [first, 1],
          [-first, 1],
        ];
        if (e !== SAND) cands.push([first, 0], [-first, 0]);
        for (const [dx, dy] of cands) {
          const j = near(x, y, dx, dy);
          if (j < 0) continue;
          const there = el(g[j]);
          const open =
            dy === 0
              ? there === EMPTY || there === SMOKE
              : dens(there) < dens(e);
          if (open) {
            swap(i, j);
            break;
          }
        }
      } else if (e === FIRE) {
        let quench = false;
        for (const [dx, dy] of SIDES) {
          const j = near(x, y, dx, dy);
          if (j < 0) continue;
          const n = el(g[j]);
          if (n === WATER) quench = true;
          else if (n === OIL) put(j, mk(FIRE, 6));
          else if (n === WOOD && rnd(seed, t, j) % 2 === 0)
            put(j, mk(FIRE, 12));
        }
        const l = life(c);
        put(i, quench || l <= 1 ? mk(SMOKE, 6) : mk(FIRE, l - 1));
      } else if (e === SMOKE) {
        const l = life(c);
        if (l <= 1) {
          put(i, EMPTY);
          continue;
        }
        put(i, mk(SMOKE, l - 1));
        const first = r % 2 === 0 ? -1 : 1;
        for (const dx of [0, first, -first]) {
          const j = near(x, y, dx, -1);
          if (j >= 0 && el(g[j]) === EMPTY) {
            swap(i, j);
            break;
          }
        }
      }
    }
  }
  return g;
}

const freshLife = (e) => (e === FIRE ? 10 : e === SMOKE ? 6 : 0);
function fill(g, e, x0, y0, x1, y1) {
  for (let y = y0; y <= y1; y++)
    for (let x = x0; x <= x1; x++)
      if (x < W && y < H) g[y * W + x] = mk(e, freshLife(e));
}
const SCENES = [
  [
    [WOOD, 6, 14, 17, 14],
    [FIRE, 6, 13, 6, 13],
    [SAND, 9, 2, 13, 6],
    [WALL, 24, 12, 24, 18],
    [WALL, 35, 12, 35, 18],
    [OIL, 26, 4, 33, 6],
    [WATER, 25, 14, 34, 18],
  ],
  [
    [WALL, 4, 8, 15, 8],
    [SAND, 6, 1, 13, 7],
    [WALL, 22, 13, 22, 18],
    [WALL, 37, 13, 37, 18],
    [WATER, 24, 2, 35, 6],
    [WOOD, 28, 17, 31, 18],
  ],
  [
    [WALL, 8, 10, 8, 18],
    [WALL, 31, 10, 31, 18],
    [ACID, 9, 15, 30, 18],
    [WOOD, 14, 6, 25, 7],
    [SAND, 16, 1, 23, 4],
    [WALL, 0, 12, 0, 18],
    [WALL, 7, 12, 7, 18],
    [OIL, 1, 13, 6, 18],
    [FIRE, 3, 12, 3, 12],
  ],
];
function scene(n) {
  const g = new Array(W * H).fill(EMPTY);
  fill(g, WALL, 0, H - 1, W - 1, H - 1);
  for (const r of SCENES[n]) fill(g, ...r);
  return g;
}
const hash = (g) =>
  g.reduce((h, c) => Math.imul((h ^ c) >>> 0, 16777619) >>> 0, 2166136261);
const rows = (g) =>
  Array.from({ length: H }, (_, y) =>
    Array.from({ length: W }, (_, x) => GLYPH[el(g[y * W + x])]).join(""),
  );

// The model's state, as this oracle tracks it.
class Lab {
  constructor(seed) {
    this.seed = seed;
    this.tick = 0;
    this.grid = scene(seed % 3);
    this.element = SAND;
    this.brush = 1;
  }
  advance(n = 1) {
    for (let k = 0; k < n; k++)
      this.grid = step(this.grid, this.seed, this.tick++);
  }
  paint(x, y, e) {
    const reach = this.brush - 1;
    fill(
      this.grid,
      e,
      Math.max(0, x - reach),
      Math.max(0, y - reach),
      x + reach,
      y + reach,
    );
  }
}

function same(game, lab, where) {
  const rec = game.records();
  assert.equal(rec.tick, lab.tick, `${where}: tick`);
  assert.deepEqual(rec.rows, rows(lab.grid), `${where}: rows`);
  assert.equal(rec.hash, hash(lab.grid), `${where}: hash (cells and lives)`);
  assert.equal(rec.element, NAMES[lab.element], `${where}: element`);
  assert.equal(rec.brush, lab.brush, `${where}: brush`);
  for (let e = 1; e <= 8; e++)
    assert.equal(
      rec.counts[NAMES[e]],
      lab.grid.filter((c) => el(c) === e).length,
      `${where}: ${NAMES[e]} count`,
    );
}

const pointer = (event, button, x, y) =>
  JSON.stringify({
    type: "pointer",
    event,
    button,
    is_click: event === "release",
    x,
    y,
  });

// The oracle agrees with the hashes the Roc expects pin down.
assert.equal(hash(scene(0)), 3585495984);
assert.equal(hash(scene(1)), 3458627909);
assert.equal(hash(scene(2)), 2725731301);

let ticksChecked = 0;
for (const seed of [0, 1, 2, 3, 4, 5]) {
  const game = await WebWasmApp.instantiate(bytes, BigInt(seed));
  const lab = new Lab(seed);
  assert.deepEqual(game.wants().subscribe, ["time.tick:100"]);
  same(game, lab, `seed ${seed} start`);
  for (let t = 1; t <= 60; t++) {
    if (t % 2) game.sendHostEvent({ cap: "time.tick" });
    else game.update(1, "tick");
    lab.advance();
    same(game, lab, `seed ${seed} tick ${t}`);
    ticksChecked++;
    if (t === 25) {
      // Pause mid-run: a restored copy keeps running in step.
      const saved = game.snapshot();
      const copy = await WebWasmApp.instantiate(bytes, 99n);
      copy.restore(saved);
      assert.equal(copy.snapshot(), saved);
      copy.update(1, "tick 10");
      game.update(1, "tick 10");
      assert.deepEqual(
        copy.records(),
        game.records(),
        `seed ${seed}: restored run diverged`,
      );
      lab.advance(10);
      same(game, lab, `seed ${seed} after tick 10`);
    }
  }
  if (seed === 0) assert.equal(game.records().hash, hash(lab.grid));
}

// Edits: text and pointer painting, brush sizes, erase, rect, clear, reset.
{
  const game = await WebWasmApp.instantiate(bytes, 7n);
  const lab = new Lab(7);
  const both = (text, fn) => {
    game.update(1, text);
    fn();
    same(game, lab, text);
  };
  both("pick water", () => (lab.element = WATER));
  both("brush 2", () => (lab.brush = 2));
  both(pointer("press", "primary", 20, 3), () => lab.paint(20, 3, WATER));
  both(pointer("drag", "primary", 21, 3), () => lab.paint(21, 3, WATER));
  both(pointer("release", "secondary", 0, 0), () => lab.paint(0, 0, EMPTY));
  both("pick fire", () => (lab.element = FIRE));
  both("brush 3", () => (lab.brush = 3));
  both("paint 12 12", () => lab.paint(12, 12, FIRE));
  both("pick acid", () => (lab.element = ACID));
  both("rect 30 0 39 2", () => fill(lab.grid, ACID, 30, 0, 39, 2));
  both("tick 40", () => lab.advance(40));
  for (const bad of [
    "pick smoke",
    "pick lava",
    "brush 4",
    "brush 3",
    "paint 40 0",
    "paint 1",
    "rect 5 5 4 6",
    "rect 0 0 40 1",
    "tick 0",
    "tick 501",
    "flood",
    pointer("press", "middle", 1, 1),
    pointer("move", "primary", 1, 1),
    pointer("press", "primary", 3, 20),
    "{not json",
  ]) {
    const before = game.snapshot();
    game.update(1, bad);
    assert.equal(
      game.snapshot(),
      before,
      `ignored input changed state: ${bad}`,
    );
  }
  both("clear", () => lab.grid.fill(EMPTY));
  assert.equal(game.records().counts.wall, 0);
  both("pick sand", () => (lab.element = SAND));
  both("brush 1", () => (lab.brush = 1));
  both("paint 5 0", () => lab.paint(5, 0, SAND));
  both("tick 19", () => lab.advance(19));
  // With no floor, sand rests on the bottom row.
  assert.equal(game.records().rows[19][5], ":");
  both("reset", () => Object.assign(lab, new Lab(7)));
  both("new 2", () => Object.assign(lab, new Lab(2)));
}

// Fire and oil: the oil pool in scene 2 burns away to smoke and then air.
{
  const game = await WebWasmApp.instantiate(bytes, 2n);
  game.update(1, "tick 120");
  const rec = game.records();
  assert.equal(rec.counts.oil, 0, "the oil burned");
  assert.equal(rec.app_result.outcome, "in_progress");
}

console.log(
  `Falling Sand Lab web WASM: ${ticksChecked} ticks over 6 seeds matched the independent simulator cell for cell, with edits, host ticks and snapshots`,
);
