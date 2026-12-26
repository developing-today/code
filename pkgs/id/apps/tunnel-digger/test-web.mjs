// Usage: node pkgs/id/apps/tunnel-digger/test-web.mjs after building the web target.
// Oracle: an independent model of the rules in the README, plus a simple bot
// that plays it. The bot's own runs and seeded random input are fed to the
// browser WASM, and after every action its records must match the model:
// the field row by row, the digger, every burrower and apple, score, lives,
// level and phase. Host ticks, clicks, text commands and snapshot round
// trips mid-run are checked too.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(
  new URL("./web/tunnel-digger-web.wasm", import.meta.url),
);

const W = 16,
  H = 12,
  START = [8, 0],
  LEVELS = 3;
const [UP, LEFT, DOWN, RIGHT, PUMP, WAIT] = [0, 1, 2, 3, 4, 5];
const DX = [0, -1, 0, 1],
  DY = [-1, 0, 1, 0];
const M = 2147483648n;
const lcg = (x) => ((x % M) * 1103515245n + 12345n) % M;
const roll = (seed, lv, i) =>
  Number(lcg(lcg(lcg(BigInt(seed) % M) ^ BigInt(lv)) ^ BigInt(i)) / 65536n);
const CRUSH = [0, 500, 1000, 2000, 4000, 8000];
const inside = (x, y) => x >= 0 && x < W && y >= 0 && y < H;

function layout(seed, lv) {
  const soil = Array.from({ length: H }, (_, y) => new Array(W).fill(y > 0));
  const enemies = [];
  for (let e = 0; e < Math.min(4, lv + 1); e++) {
    const r = roll(seed, lv, e),
      y = [9, 5, 7, 3][e],
      x0 = r % (W - 5);
    for (let x = x0; x < x0 + 4; x++) soil[y][x] = false;
    const x = x0 + 1 + (Math.floor(r / 128) % 2);
    enemies.push({ id: e, x, y, hx: x, hy: y, inflate: 0 });
  }
  const apples = [];
  for (let k = 0; k < 200; k++) {
    const r = roll(seed, lv, 100 + k),
      x = r % W,
      y = 2 + (Math.floor(r / 16) % 7);
    if (
      apples.length < 4 &&
      soil[y][x] &&
      soil[y + 1][x] &&
      soil[y - 1][x] &&
      apples.every((a) => Math.abs(a.x - x) + Math.abs(a.y - y) > 1)
    )
      apples.push({
        id: apples.length,
        x,
        y,
        state: 0,
        wob: 0,
        fell: 0,
        crushed: 0,
      });
  }
  return { soil, enemies, apples };
}

class Dig {
  constructor(seed) {
    Object.assign(this, layout(seed, 1));
    Object.assign(this, {
      seed,
      level: 1,
      tick: 0,
      px: START[0],
      py: START[1],
    });
    Object.assign(this, { face: DOWN, lives: 3, score: 0, phase: "play" });
  }
  appleAt(x, y) {
    return this.apples.some((a) => a.x === x && a.y === y);
  }
  enemiesAt(x, y) {
    return this.enemies.filter((e) => e.x === x && e.y === y);
  }
  caught() {
    return this.enemiesAt(this.px, this.py).some((e) => e.inflate === 0);
  }
  die() {
    this.lives--;
    [this.px, this.py] = START;
    this.face = DOWN;
    for (const e of this.enemies)
      Object.assign(e, { x: e.hx, y: e.hy, inflate: 0 });
    if (this.lives === 0) this.phase = "over";
  }
  // The first burrower the pump reaches, with the row it is on.
  pumpTarget(face = this.face) {
    let x = this.px,
      y = this.py;
    for (let k = 0; k < 3; k++) {
      x += DX[face];
      y += DY[face];
      if (!inside(x, y) || this.soil[y][x] || this.appleAt(x, y)) return null;
      const es = this.enemiesAt(x, y);
      if (es.length) return [es[0], y];
    }
    return null;
  }
  distances() {
    const dist = new Map([[this.py * W + this.px, 0]]),
      queue = [[this.px, this.py]];
    for (const [x, y] of queue)
      for (let d = 0; d < 4; d++) {
        const nx = x + DX[d],
          ny = y + DY[d];
        if (
          inside(nx, ny) &&
          !dist.has(ny * W + nx) &&
          !this.soil[ny][nx] &&
          !this.appleAt(nx, ny)
        ) {
          dist.set(ny * W + nx, dist.get(y * W + x) + 1);
          queue.push([nx, ny]);
        }
      }
    return dist;
  }
  act(a) {
    const t = this.tick;
    let pumped = null;
    const end = () => (this.tick = t + 1);
    if (a < 4) {
      this.face = a;
      const nx = this.px + DX[a],
        ny = this.py + DY[a];
      if (
        inside(nx, ny) &&
        !this.appleAt(nx, ny) &&
        !this.enemiesAt(nx, ny).some((e) => e.inflate > 0)
      ) {
        [this.px, this.py] = [nx, ny];
        this.soil[ny][nx] = false;
      }
    } else if (a === PUMP) {
      const hit = this.pumpTarget();
      if (hit) {
        const [e, y] = hit;
        pumped = e;
        if (++e.inflate >= 4) {
          this.enemies = this.enemies.filter((o) => o !== e);
          this.score += 200 + 50 * Math.floor(y / 3);
        }
      }
    }
    if (this.caught()) return (this.die(), end());
    const order = [...this.apples].sort((p, q) => q.y - p.y || p.x - q.x);
    for (const a of order) {
      if (!this.apples.includes(a)) continue;
      const bx = a.x,
        by = a.y + 1;
      const open = by < H && !this.soil[by][bx] && !this.appleAt(bx, by);
      if (a.state === 0) {
        if (open && !(this.px === bx && this.py === by))
          Object.assign(a, { state: 1, wob: 2 });
      } else if (a.state === 1) {
        if (--a.wob === 0) a.state = 2;
      } else if (open) {
        const hit = this.enemiesAt(bx, by);
        this.enemies = this.enemies.filter((e) => !hit.includes(e));
        Object.assign(a, {
          y: by,
          fell: a.fell + 1,
          crushed: a.crushed + hit.length,
        });
        if (this.px === bx && this.py === by) {
          this.apples = this.apples.filter((o) => o !== a);
          this.score += CRUSH[Math.min(5, a.crushed)];
          return (this.die(), end());
        }
      } else {
        this.apples = this.apples.filter((o) => o !== a);
        if (a.fell > 0) this.score += CRUSH[Math.min(5, a.crushed)];
      }
    }
    if (t % 2 === 0) {
      const dist = this.distances();
      for (const e of this.enemies) {
        if (e.inflate > 0) continue;
        const here = dist.get(e.y * W + e.x);
        let best = null;
        for (let d = 0; d < 4; d++) {
          const nx = e.x + DX[d],
            ny = e.y + DY[d];
          if (!inside(nx, ny)) continue;
          const v = dist.get(ny * W + nx);
          if (
            v !== undefined &&
            !this.enemiesAt(nx, ny).length &&
            (here === undefined || v < here) &&
            (!best || v < best[0])
          )
            best = [v, nx, ny];
        }
        if (best) [e.x, e.y] = [best[1], best[2]];
      }
      if (this.caught()) return (this.die(), end());
    }
    if (t % 3 === 2)
      for (const e of this.enemies)
        if (e !== pumped && e.inflate > 0) e.inflate--;
    end();
    if (!this.enemies.length) {
      if (this.level === LEVELS) this.phase = "won";
      else {
        this.level++;
        Object.assign(this, layout(this.seed, this.level));
        [this.px, this.py] = START;
        this.face = DOWN;
      }
    }
  }
  rows() {
    const g = this.soil.map((r) => r.map((s) => (s ? "#" : " ")));
    for (const a of this.apples) g[a.y][a.x] = a.state === 0 ? "a" : "A";
    for (const e of this.enemies)
      g[e.y][e.x] = e.inflate === 0 ? "e" : String(e.inflate);
    g[this.py][this.px] = "@";
    return g.map((r) => r.join(""));
  }
}

// The bot: pump a burrower in line, turn toward one in reach, otherwise
// head for the first burrower by the shortest way through anything but apples.
function choose(m) {
  if (!m.enemies.length) return WAIT;
  if (m.pumpTarget()) return PUMP;
  for (let d = 0; d < 4; d++) if (m.pumpTarget(d) && m.face !== d) return d;
  const t = m.enemies[0],
    prev = new Map([[m.py * W + m.px, null]]),
    queue = [[m.px, m.py]];
  for (const [x, y] of queue) {
    if (x === t.x && y === t.y) break;
    for (let d = 0; d < 4; d++) {
      const nx = x + DX[d],
        ny = y + DY[d];
      if (inside(nx, ny) && !prev.has(ny * W + nx) && !m.appleAt(nx, ny)) {
        prev.set(ny * W + nx, [x, y, d]);
        queue.push([nx, ny]);
      }
    }
  }
  let c = t.y * W + t.x,
    d = WAIT;
  if (!prev.has(c)) return WAIT;
  while (prev.get(c)) {
    const [x, y, dd] = prev.get(c);
    c = y * W + x;
    d = dd;
  }
  return d;
}

function same(game, m, where) {
  const rec = game.records();
  assert.equal(rec.tick, m.tick, `${where}: tick`);
  assert.deepEqual(rec.rows, m.rows(), `${where}: rows`);
  assert.deepEqual(rec.digger, [m.px, m.py, m.face], `${where}: digger`);
  assert.deepEqual(
    rec.enemies,
    m.enemies.map((e) => [e.id, e.x, e.y, e.inflate]),
    `${where}: burrowers`,
  );
  assert.deepEqual(
    rec.apples,
    m.apples.map((a) => [a.id, a.x, a.y, a.state, a.wob, a.fell, a.crushed]),
    `${where}: apples`,
  );
  for (const k of ["score", "lives", "level", "phase"])
    assert.equal(rec[k], m[k], `${where}: ${k}`);
}

const WORDS = ["w", "a", "s", "d", "p", "."];
const send = (game, a, k) => {
  if (a === WAIT && k % 2) game.sendHostEvent({ cap: "time.tick" });
  else game.update(1, WORDS[a]);
};

// The bot clears all three levels on these seeds, with these totals.
const WINS = { 3: [2500, 114], 6: [2550, 107], 7: [2650, 94] };
let actions = 0;
for (let seed = 0; seed < 10; seed++) {
  const game = await WebWasmApp.instantiate(bytes, BigInt(seed));
  const m = new Dig(seed);
  assert.deepEqual(game.wants().subscribe, ["time.tick:400"]);
  same(game, m, `seed ${seed} start`);
  for (let k = 0; m.phase === "play" && k < 3000; k++) {
    const a = choose(m);
    send(game, a, k);
    m.act(a);
    actions++;
    same(game, m, `seed ${seed} action ${k}`);
    if (k === 40) {
      // A restored copy keeps playing in step.
      const saved = game.snapshot();
      const copy = await WebWasmApp.instantiate(bytes, 99n);
      copy.restore(saved);
      assert.equal(copy.snapshot(), saved);
      assert.deepEqual(copy.records(), game.records(), `seed ${seed}: restore`);
    }
  }
  if (WINS[seed]) {
    assert.equal(m.phase, "won", `seed ${seed}: bot should win`);
    assert.deepEqual([m.score, m.tick], WINS[seed], `seed ${seed}: totals`);
  }
  assert.notEqual(game.records().phase, "play");
  assert.deepEqual(game.wants().subscribe, []);
  assert.equal(
    game.records().app_result.outcome,
    m.phase === "won" ? "won" : "lost",
  );
}

// Seeded random input, clicks included, on a few seeds.
const click = (button, x, y) =>
  JSON.stringify({
    type: "pointer",
    event: "release",
    button,
    is_click: true,
    x,
    y,
  });
for (const seed of [1, 11, 42]) {
  const game = await WebWasmApp.instantiate(bytes, BigInt(seed));
  const m = new Dig(seed);
  let r = seed + 1;
  for (let k = 0; k < 300 && m.phase === "play"; k++) {
    r = Number(lcg(BigInt(r)));
    const kind = r % 9;
    if (kind < 6) {
      send(game, kind, k);
      m.act(kind);
    } else {
      const x = (r >> 4) % W,
        y = (r >> 8) % H;
      if (kind === 8 || (x === m.px && y === m.py)) {
        game.update(1, click(kind === 8 ? "secondary" : "primary", x, y));
        m.act(PUMP);
      } else {
        game.update(1, click("primary", x, y));
        const dx = Math.abs(x - m.px),
          dy = Math.abs(y - m.py);
        m.act(dx >= dy ? (x > m.px ? RIGHT : LEFT) : y > m.py ? DOWN : UP);
      }
    }
    actions++;
    same(game, m, `random seed ${seed} step ${k}`);
  }
}

// Input that changes nothing, and new games.
{
  const game = await WebWasmApp.instantiate(bytes, 5n);
  const start = JSON.stringify(game.records());
  for (const bad of [
    "dance",
    "new x",
    "new 2000000",
    "w w",
    "",
    "undo",
    click("middle", 1, 1),
    click("primary", 40, 2),
    "{bad",
  ])
    game.update(1, bad);
  // Rejected input is a loud ERROR notice and changes nothing else.
  const afterBad = game.records();
  assert.equal(afterBad.notice, 1);
  assert.deepEqual({ ...afterBad, notice: 0 }, JSON.parse(start));
  // `new` re-deals an attempt-salted layout (seed + 7919) for 25 debt,
  // so a memorised seed tape does not replay.
  game.update(1, "new 7");
  same(game, new Dig(7926), "new 7 salted");
  assert.equal(game.records().attempt, 1);
  assert.equal(game.records().debt, 25);
  const forged = JSON.parse(game.snapshot());
  game.update(1, "s");
  forged.score = 900;
  game.restore(JSON.stringify(forged));
  same(game, new Dig(0), "forged snapshot");
}

// Hint/undo are priced in debt, debt survives reset and quit, quit
// forfeits at grade F, and next after a loss keeps the debt.
{
  const game = await WebWasmApp.instantiate(bytes, 5n);
  game.update(1, "[hint]");
  assert.deepEqual(
    [game.records().tick, game.records().debt, game.records().hints],
    [1, 50, 1],
  );
  game.update(1, "[undo]");
  assert.deepEqual(
    [game.records().tick, game.records().debt, game.records().undos],
    [0, 100, 1],
  );
  game.update(1, "[reset]");
  assert.deepEqual(
    [game.records().attempt, game.records().debt, game.records().tick],
    [1, 125, 0],
  );
  game.update(1, "[quit]");
  assert.deepEqual(
    [game.records().phase, game.records().forfeit, game.records().debt, game.records().grade],
    ["over", 1, 175, "F"],
  );
  const saved = game.snapshot();
  const copy = await WebWasmApp.instantiate(bytes, 99n);
  copy.restore(saved);
  assert.equal(copy.snapshot(), saved);
  assert.deepEqual(copy.records(), game.records(), "forfeit restore");
  game.update(1, "[next]");
  assert.deepEqual(
    [game.records().phase, game.records().attempt, game.records().debt],
    ["play", 2, 175],
  );
}

console.log(
  `Tunnel Digger web WASM: ${actions} actions over 13 seeds matched the independent model, and the bot cleared all three levels on seeds 3, 6 and 7`,
);
