// Usage: node pkgs/id/apps/pinball-table/test-web.mjs after building the web target.
// Oracle: an independent fixed-point model of the table from the README,
// with its own text renderer, plus a simple flipping bot. Bot games and
// seeded random input are fed to the browser WASM, and after every tick its
// records must match the model: every ball's position and speed, flippers,
// lanes, multiplier, locks, balls left, score, phase and the table row by
// row. Multiball, host ticks, clicks and snapshot round trips are checked.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(
  new URL("./web/pinball-table-web.wasm", import.meta.url),
);

const TW = 32000,
  TH = 51200,
  BALL = 640,
  BUMP = 1440,
  VMAX = 608,
  PLUNGER_WALL = 28800;
const WALLS = [
  [0, 4800, 0, 41600],
  [0, 4800, 4800, 0],
  [4800, 0, 27200, 0],
  [27200, 0, 32000, 4800],
  [32000, 4800, 32000, 51200],
  [PLUNGER_WALL, 11200, PLUNGER_WALL, 51200],
  [0, 41600, 8960, 46080],
  [PLUNGER_WALL, 41600, 23040, 46080],
  [24000, 20000, 28000, 18400],
];
const LTIPS = [
  [14034, 48960],
  [14546, 47725],
  [14720, 46400],
  [14546, 45075],
  [14034, 43840],
];
const RTIPS = [
  [17966, 48960],
  [17454, 47725],
  [17280, 46400],
  [17454, 45075],
  [17966, 43840],
];
const BUMPERS = [
  [11200, 14400],
  [17600, 14400],
  [14400, 20000],
];
const LPIV = [9600, 46400],
  RPIV = [22400, 46400],
  LANES = [8000, 14400, 20800],
  LOCK = [4000, 24000, 1120],
  PLUNGER = [30400, 48800];
const M = 2147483648n;
const lcg = (x) => ((x % M) * 1103515245n + 12345n) % M;
const roll = (seed, i) =>
  Number(lcg(lcg(BigInt(seed) % M) ^ BigInt(i)) / 65536n);
const tdiv = (a, b) => Math.trunc(a / b);
const cap = (v) => Math.max(-VMAX, Math.min(VMAX, v));
function isqrt(n) {
  if (n <= 0) return 0;
  let x = n,
    y = Math.floor((x + 1) / 2);
  while (y < x) {
    x = y;
    y = Math.floor((x + Math.floor(n / x)) / 2);
  }
  return x;
}
function closest(ax, ay, bx, by, cx, cy) {
  const ex = bx - ax,
    ey = by - ay,
    len2 = ex * ex + ey * ey,
    num = (cx - ax) * ex + (cy - ay) * ey;
  if (num <= 0) return [ax, ay, 0, len2];
  if (num >= len2) return [bx, by, len2, len2];
  return [ax + tdiv(ex * num, len2), ay + tdiv(ey * num, len2), num, len2];
}
// Pushes the ball out of a circle and reflects it; the normal, or null.
function bounce(b, px, py, reach, kick) {
  const dx = b.x - px,
    dy = b.y - py,
    d2 = dx * dx + dy * dy;
  if (d2 >= reach * reach) return null;
  const d = isqrt(d2),
    nx = d === 0 ? 0 : tdiv(dx * 1024, d),
    ny = d === 0 ? -1024 : tdiv(dy * 1024, d);
  b.x = px + tdiv(nx * reach, 1024);
  b.y = py + tdiv(ny * reach, 1024);
  const vn = tdiv(b.vx * nx + b.vy * ny, 1024);
  if (vn < 0) {
    const j = tdiv(vn * 1536, 1024);
    b.vx -= tdiv(nx * j, 1024);
    b.vy -= tdiv(ny * j, 1024);
  }
  b.vx += tdiv(nx * kick, 1024);
  b.vy += tdiv(ny * kick, 1024);
  return [nx, ny];
}

class Table {
  constructor(seed) {
    Object.assign(this, {
      seed,
      tick: 0,
      balls: [],
      nextBall: 0,
      left: 0,
      right: 0,
    });
    Object.assign(this, {
      lanes: [false, false, false],
      mult: 1,
      locks: 0,
      ballsLeft: 3,
      score: 0,
      phase: "serve",
    });
    // Table 1's goal; the extra ball comes once, at three fifths of it.
    Object.assign(this, { target: 2500, extra: false, nudges: 0 });
  }
  substep(riseL, riseR) {
    const gone = [];
    for (const b of this.balls) {
      b.vy = cap(b.vy + 3);
      b.vx = cap(b.vx);
      b.x += b.vx;
      b.y += b.vy;
      for (const [ax, ay, bx, by] of WALLS) {
        const [px, py] = closest(ax, ay, bx, by, b.x, b.y);
        bounce(b, px, py, BALL, 0);
      }
      for (const [piv, tip, rising] of [
        [LPIV, LTIPS[this.left], riseL],
        [RPIV, RTIPS[this.right], riseR],
      ]) {
        const [px, py, num, len2] = closest(...piv, ...tip, b.x, b.y);
        const n = bounce(b, px, py, BALL, 0);
        if (n && rising && n[1] < 0) {
          const k = 120 + tdiv(300 * num, len2);
          b.vx += tdiv(n[0] * k, 1024);
          b.vy += tdiv(n[1] * k, 1024);
        }
      }
      for (const [bx, by] of BUMPERS)
        if (bounce(b, bx, by, BALL + BUMP, 200)) this.score += 100 * this.mult;
      b.vx = cap(b.vx);
      b.vy = cap(b.vy);
      if (b.y >= 3200 && b.y <= 6400) {
        LANES.forEach((lx, i) => {
          if (Math.abs(b.x - lx) <= 960 && !this.lanes[i]) {
            this.lanes[i] = true;
            this.score += 50 * this.mult;
          }
        });
        if (this.lanes.every(Boolean)) {
          this.lanes = [false, false, false];
          this.score += 1000 * this.mult;
          this.mult = Math.min(5, this.mult + 1);
        }
      }
      if (
        b.x >= 24000 &&
        b.x <= 28000 &&
        b.y >= 16800 &&
        b.y <= 18400 &&
        b.vy < -160
      ) {
        this.score += 500 * this.mult;
        Object.assign(b, { x: 2400, y: 8000, vx: 96, vy: 0 });
      }
      // Once a launched ball reaches the field, even a later drain down
      // the plunger lane costs a ball. Released multiballs start in play.
      if (b.x < PLUNGER_WALL) b.inPlunger = false;
      if ((b.x - LOCK[0]) ** 2 + (b.y - LOCK[1]) ** 2 <= LOCK[2] ** 2)
        gone.push([b, "lock"]);
      else if (b.y > TH) gone.push([b, b.inPlunger ? "return" : "drain"]);
    }
    for (const [b, why] of gone) {
      this.balls = this.balls.filter((o) => o !== b);
      if (why !== "lock") continue;
      if (this.locks === 0) this.locks = 1;
      else {
        this.locks = 0;
        [
          [240, -160],
          [160, -320],
        ].forEach(([vx, vy], k) =>
          this.balls.push({
            id: this.nextBall++,
            inPlunger: false,
            x: LOCK[0] + (k + 1) * 3 * BALL,
            y: LOCK[1] - 2 * BALL,
            vx,
            vy,
          }),
        );
      }
    }
    if (this.score >= Math.floor((this.target * 3) / 5) && !this.extra) {
      this.extra = true;
      this.ballsLeft++;
    }
    if (!this.balls.length && this.phase === "play") {
      this.nudges = 0;
      if (gone.some(([, w]) => w === "drain")) {
        this.ballsLeft--;
        this.mult = 1;
        this.phase = this.ballsLeft === 0 ? "over" : "serve";
      } else this.phase = "serve";
    }
  }
  // action: 0 nothing held, 1 left, 2 right, 3 both, 4..12 launch power 1..9,
  // 13 nudge (the third nudge on one ball tilts: the flippers die).
  act(a) {
    if (a >= 4 && a <= 12) {
      const spin = (roll(this.seed, this.nextBall) % 65) - 32;
      this.balls.push({
        id: this.nextBall++,
        inPlunger: true,
        x: PLUNGER[0],
        y: PLUNGER[1],
        vx: spin,
        vy: -(400 + 24 * (a - 3)),
      });
      this.phase = "play";
    }
    if (a === 13) {
      this.nudges++;
      for (const b of this.balls) b.vx = cap(b.vx + 96);
    }
    const tilted = this.nudges >= 3;
    const hl = (a === 1 || a === 3) && !tilted,
      hr = (a === 2 || a === 3) && !tilted;
    for (let s = 0; s < 4; s++) {
      const rl = hl && this.left < 4,
        rr = hr && this.right < 4;
      this.left = rl
        ? this.left + 1
        : hl
          ? this.left
          : Math.max(0, this.left - 1);
      this.right = rr
        ? this.right + 1
        : hr
          ? this.right
          : Math.max(0, this.right - 1);
      // A won table keeps its physics; live input stops at the win.
      if (this.phase === "play" || this.phase === "won") this.substep(rl, rr);
    }
    this.tick++;
    if (this.score >= this.target && this.phase !== "won") this.phase = "won";
  }
  rows() {
    const g = Array.from({ length: 32 }, () => new Array(20).fill("."));
    const mark = (x, y, ch) => {
      if (x >= 0 && y >= 0 && x < TW && y < TH)
        g[Math.floor(y / 1600)][Math.floor(x / 1600)] = ch;
    };
    const along = (ax, ay, bx, by, n, ch) => {
      for (let k = 0; k <= n; k++)
        mark(ax + tdiv((bx - ax) * k, n), ay + tdiv((by - ay) * k, n), ch);
    };
    for (const [ax, ay, bx, by] of WALLS) along(ax, ay, bx, by, 32, "#");
    LANES.forEach((lx, i) => mark(lx, 4800, this.lanes[i] ? "*" : "^"));
    mark(LOCK[0], LOCK[1], "U");
    mark(26000, 17600, "R");
    for (const [x, y] of BUMPERS) mark(x, y, "O");
    along(
      ...LPIV,
      ...LTIPS[this.left],
      8,
      this.left < 2 ? "\\" : this.left === 2 ? "-" : "/",
    );
    along(
      ...RPIV,
      ...RTIPS[this.right],
      8,
      this.right < 2 ? "/" : this.right === 2 ? "-" : "\\",
    );
    for (const b of this.balls) mark(b.x, b.y, "o");
    return g.map((r) => r.join(""));
  }
}

// The bot: launch at full power; flip when a falling ball is over the outer
// part of a flipper.
function choose(t) {
  if (t.phase === "serve") return 12;
  let l = false,
    r = false;
  for (const b of t.balls)
    if (b.y >= 41600 && b.y <= 47360 && b.vy > 0) {
      if (b.x >= 11200 && b.x < 16000) l = true;
      else if (b.x >= 16000 && b.x <= 20800) r = true;
    }
  return l && r ? 3 : l ? 1 : r ? 2 : 0;
}

function same(game, t, where) {
  const rec = game.records();
  assert.equal(rec.tick, t.tick, `${where}: tick`);
  assert.deepEqual(
    rec.balls,
    t.balls.map((b) => [b.id, b.x, b.y, b.vx, b.vy]),
    `${where}: balls`,
  );
  assert.deepEqual(rec.flippers, [t.left, t.right], `${where}: flippers`);
  assert.deepEqual(rec.lanes, t.lanes, `${where}: lanes`);
  for (const [k, v] of [
    ["mult", t.mult],
    ["locks", t.locks],
    ["balls_left", t.ballsLeft],
    ["score", t.score],
    ["phase", t.phase],
  ])
    assert.equal(rec[k], v, `${where}: ${k}`);
  assert.deepEqual(rec.rows, t.rows(), `${where}: table`);
}

const WORDS = [".", "l", "r", "b"];
const send = (game, a, k) => {
  if (a >= 4) game.update(1, a === 12 && k % 2 ? "launch" : `launch ${a - 3}`);
  else if (a === 0 && k % 2) game.sendHostEvent({ cap: "time.tick" });
  else game.update(1, WORDS[a]);
};

// Bot games: score, ticks and balls served for whole games.
// Seeds 1 and 3 reach table 1's 2500 goal and win; 0, 5 and 8 run out.
const GAMES = { 0: [850, 741, 4], 3: [2500, 1229, 11], 5: [600, 584, 3] };
let ticks = 0,
  multiball = 0;
for (const seed of [0, 1, 3, 5, 8]) {
  const game = await WebWasmApp.instantiate(bytes, BigInt(seed));
  const t = new Table(seed);
  same(game, t, `seed ${seed} start`);
  const done = () => t.phase === "over" || t.phase === "won";
  for (let k = 0; !done() && k < 1500; k++) {
    const a = choose(t);
    send(game, a, k);
    t.act(a);
    ticks++;
    if (t.balls.length > 1) multiball++;
    same(game, t, `seed ${seed} tick ${k}`);
    if (k === 200) {
      const saved = game.snapshot();
      const copy = await WebWasmApp.instantiate(bytes, 99n);
      copy.restore(saved);
      assert.equal(copy.snapshot(), saved);
      assert.deepEqual(copy.records(), game.records(), `seed ${seed}: restore`);
    }
  }
  if (GAMES[seed])
    assert.deepEqual(
      [t.score, t.tick, t.nextBall],
      GAMES[seed],
      `seed ${seed}`,
    );
  if (t.phase === "over" || t.phase === "won") {
    assert.deepEqual(game.wants().subscribe, []);
    assert.equal(
      game.records().app_result.outcome,
      t.phase === "won" ? "won" : "finished",
    );
  }
}
assert.ok(multiball > 0, "the bot games should reach multiball");

// The same weak plunge costs a ball only under the original save rules.
// Seed 0, power 1: a launch and 71 idle ticks return to the plunger.
{
  const game = await WebWasmApp.instantiate(bytes, 0n);
  const t = new Table(0);
  for (let k = 0; k < 72; k++) {
    const a = k === 0 ? 4 : 0;
    send(game, a, k);
    t.act(a);
    ticks++;
    same(game, t, `weak plunge tick ${k}`);
  }
  assert.equal(t.phase, "serve");
  assert.equal(t.ballsLeft, 3);
  assert.match(game.records().notice, /Too weak/);
  const saved = game.snapshot();
  const copy = await WebWasmApp.instantiate(bytes, 99n);
  copy.restore(saved);
  assert.deepEqual(copy.records(), game.records(), "current free return");
  send(copy, 12, 0);
  t.act(12);
  ticks++;
  same(copy, t, "full-power retry after free return");

  const legacy = {
    version: 1,
    seed: 0,
    actions: "a" + "0".repeat(71),
    tick: 72,
    score: 0,
  };
  assert.equal(JSON.parse(saved).actions, legacy.actions);
  copy.restore(JSON.stringify(legacy));
  const old = copy.records();
  assert.equal(old.tick, 72);
  assert.equal(old.phase, "serve");
  assert.equal(old.balls_left, 2);
}

// Seeded random input, clicks included.
const click = (button, x, y) =>
  JSON.stringify({
    type: "pointer",
    event: "release",
    button,
    is_click: true,
    x,
    y,
  });
for (const seed of [2, 44]) {
  const game = await WebWasmApp.instantiate(bytes, BigInt(seed));
  const t = new Table(seed);
  let r = seed + 3;
  for (let k = 0; k < 600 && t.phase !== "over" && t.phase !== "won"; k++) {
    r = Number(lcg(BigInt(r)));
    const x = (r >> 5) % 20,
      kind = r % 8;
    let a;
    if (t.phase === "serve") {
      a = kind < 4 ? 4 + (r % 9) : 12;
      if (kind < 4) send(game, a, 0);
      else game.update(1, click("primary", x, 3));
    } else if (kind < 5) {
      a = [0, 0, 1, 2, 3][kind];
      send(game, a, k);
    } else {
      a = kind === 7 ? 3 : x < 10 ? 1 : 2;
      game.update(1, click(kind === 7 ? "secondary" : "primary", x, 20));
    }
    t.act(a);
    ticks++;
    same(game, t, `random seed ${seed} tick ${k}`);
  }
}

// Input that changes nothing, new games and forged snapshots.
{
  const game = await WebWasmApp.instantiate(bytes, 4n);
  // A refused input explains itself in the notice and changes nothing else.
  const settled = () => {
    const { notice, ...rest } = game.records();
    return JSON.stringify(rest);
  };
  const start = settled();
  for (const bad of [
    "dance",
    "new x",
    "new 2000000",
    "restart",
    "launch 0",
    "launch 10",
    "l l",
    click("secondary", 3, 3),
    click("primary", 20, 3),
    "{bad",
  ])
    game.update(1, bad);
  assert.equal(settled(), start);
  game.update(1, "new 8");
  same(game, new Table(8), "new 8");
  game.update(1, "launch");
  const forged = JSON.parse(game.snapshot());
  forged.actions = "ii";
  forged.tick = 2;
  game.restore(JSON.stringify(forged));
  same(game, new Table(0), "forged snapshot");
}

console.log(
  `Pinball Table web WASM: ${ticks} ticks over 7 seeds matched the independent fixed-point model ball for ball, with ${multiball} ticks of multiball`,
);
