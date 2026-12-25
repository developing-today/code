// Usage: node pkgs/id/apps/vector-tank/test-web.mjs after building the web target.
// Oracle: an independent model of the rules in the README, with its own
// renderer for the first-person view and the radar, plus a bot that plays
// it. Bot battles and seeded random input are fed to the browser WASM, and
// after every action its records must match the model: both tanks' state,
// every shell, the score, the phase and the view and radar row by row. Host
// ticks, clicks, text commands and snapshot round trips are checked too.
// Battles here are round 1 only (they stop at the first win/loss), so
// later-round escalation, rematch mercy, restart falls and the grade
// are covered by the Roc expects, not this oracle; the 600-tick round
// expiry is mirrored below even though no battle here reaches it.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(
  new URL("./web/vector-tank-web.wasm", import.meta.url),
);

const A = 4000,
  R = 80,
  N = 32;
const [FWD, BACK, LEFT, RIGHT, FIRE, WAIT] = [0, 1, 2, 3, 4, 5];
const COS = [
  1024, 1004, 946, 851, 724, 569, 392, 200, 0, -200, -392, -569, -724, -851,
  -946, -1004, -1024, -1004, -946, -851, -724, -569, -392, -200, 0, 200, 392,
  569, 724, 851, 946, 1004,
];
const SIN = [
  0, 200, 392, 569, 724, 851, 946, 1004, 1024, 1004, 946, 851, 724, 569, 392,
  200, 0, -200, -392, -569, -724, -851, -946, -1004, -1024, -1004, -946, -851,
  -724, -569, -392, -200,
];
const SX = [
  50, 49, 46, 42, 35, 28, 19, 10, 0, -10, -19, -28, -35, -42, -46, -49, -50,
  -49, -46, -42, -35, -28, -19, -10, 0, 10, 19, 28, 35, 42, 46, 49,
];
const SY = [
  0, 10, 19, 28, 35, 42, 46, 49, 50, 49, 46, 42, 35, 28, 19, 10, 0, -10, -19,
  -28, -35, -42, -46, -49, -50, -49, -46, -42, -35, -28, -19, -10,
];
const M = 2147483648n;
const lcg = (x) => ((x % M) * 1103515245n + 12345n) % M;
const roll = (seed, i) =>
  Number(lcg(lcg(BigInt(seed) % M) ^ BigInt(i)) / 65536n);
const SPAWNS = [
  [2000, 3600, 24],
  [600, 600, 8],
  [2000, 400, 8],
  [3400, 600, 8],
];
const d2 = (ax, ay, bx, by) => (ax - bx) ** 2 + (ay - by) ** 2;

function blocksFor(seed) {
  const out = [];
  for (let k = 0; k < 100; k++) {
    const cx = 400 + (roll(seed, 3 * k) % 3200),
      cy = 400 + (roll(seed, 3 * k + 1) % 3200),
      h = 100 + (roll(seed, 3 * k + 2) % 3) * 50;
    const away = SPAWNS.every(
      ([x, y]) => Math.abs(cx - x) > h + 500 || Math.abs(cy - y) > h + 500,
    );
    const apart = out.every(
      ([bx, by, bh]) =>
        Math.abs(cx - bx) > h + bh + 200 || Math.abs(cy - by) > h + bh + 200,
    );
    if (out.length < 8 && away && apart) out.push([cx, cy, h]);
  }
  return out;
}
const bearing = (dx, dy) => {
  let best = 0,
    bv = null;
  for (let k = 0; k < N; k++) {
    const v = dx * COS[k] + dy * SIN[k];
    if (bv === null || v > bv) [best, bv] = [k, v];
  }
  return best;
};
const turnToward = (h, want) => {
  const d = (want - h + N) % N;
  return d === 0 ? h : d <= 16 ? (h + 1) % N : (h + N - 1) % N;
};
const apart = (a, b) => {
  const d = (a - b + N) % N;
  return Math.min(d, N - d);
};

class Battle {
  constructor(seed) {
    this.seed = seed;
    this.tick = 0;
    this.blocks = blocksFor(seed);
    this.tanks = SPAWNS.map(([x, y, h], id) => ({
      id,
      x,
      y,
      h,
      hp: id ? 1 : 3,
      reload: id ? 2 + 4 * id : 0,
      attack: false,
    }));
    this.shells = [];
    this.nextShell = 0;
    this.score = 0;
    this.phase = "play";
    this.roundTick = 0;
  }
  get p() {
    return this.tanks[0];
  }
  get enemies() {
    return this.tanks.slice(1);
  }
  inBlock(x, y, pad) {
    return this.blocks.some(
      ([cx, cy, h]) =>
        Math.abs(x - cx) <= h + pad && Math.abs(y - cy) <= h + pad,
    );
  }
  room(t, x, y) {
    if (x < R || y < R || x > A - R || y > A - R || this.inBlock(x, y, R))
      return false;
    return this.tanks.every((o) => o === t || d2(o.x, o.y, x, y) >= 4 * R * R);
  }
  hop(t, sign) {
    const x = t.x + sign * SX[t.h],
      y = t.y + sign * SY[t.h];
    if (!this.room(t, x, y)) return false;
    [t.x, t.y] = [x, y];
    return true;
  }
  clear(ax, ay, bx, by) {
    for (let i = 1; i < 32; i++)
      if (
        this.inBlock(
          Math.floor((ax * (32 - i) + bx * i) / 32),
          Math.floor((ay * (32 - i) + by * i) / 32),
          0,
        )
      )
        return false;
    return true;
  }
  fire(t) {
    this.shells.push({
      id: this.nextShell++,
      x: t.x + 2 * SX[t.h],
      y: t.y + 2 * SY[t.h],
      h: t.h,
      owner: t.id,
      life: 16,
    });
  }
  act(a) {
    const p = this.p,
      t = this.tick;
    if (a === LEFT) p.h = (p.h + N - 1) % N;
    else if (a === RIGHT) p.h = (p.h + 1) % N;
    else if (a === FWD) this.hop(p, 1);
    else if (a === BACK) this.hop(p, -1);
    else if (a === FIRE && p.reload === 0) {
      this.fire(p);
      p.reload = 8;
    }
    for (const e of this.enemies) {
      const dx = p.x - e.x,
        dy = p.y - e.y,
        dd = dx * dx + dy * dy;
      e.attack = dd <= 2500 * 2500 && this.clear(e.x, e.y, p.x, p.y);
      if (e.attack) {
        const want = bearing(dx, dy);
        if (apart(e.h, want) <= 1 && e.reload === 0) {
          this.fire(e);
          e.reload = 14;
        }
        e.h = turnToward(e.h, want);
        if (t % 2 === 0 && dd > 1200 * 1200 && apart(e.h, want) <= 2)
          this.hop(e, 1);
      } else if (t % 16 === 8) e.h = bearing(dx, dy);
      else if (t % 2 === 0 && !this.hop(e, 1)) e.h = (e.h + 4) % N;
    }
    for (const s of [...this.shells]) {
      let gone = false;
      for (let k = 0; k < 3 && !gone; k++) {
        s.x += SX[s.h];
        s.y += SY[s.h];
        if (
          s.x < 0 ||
          s.y < 0 ||
          s.x > A ||
          s.y > A ||
          this.inBlock(s.x, s.y, 0)
        )
          gone = true;
        else {
          const o = this.tanks.find(
            (o) =>
              o.id !== s.owner && o.hp > 0 && d2(o.x, o.y, s.x, s.y) <= 8100,
          );
          if (o) {
            gone = true;
            o.hp--;
            if (o.id !== 0 && o.hp === 0) {
              this.tanks = this.tanks.filter((q) => q !== o);
              if (s.owner === 0) this.score += 100;
            }
          }
        }
      }
      s.life--;
      if (gone || s.life === 0)
        this.shells = this.shells.filter((q) => q !== s);
    }
    for (const o of this.tanks) if (o.reload > 0) o.reload--;
    this.tick++;
    if (this.p.hp === 0) this.phase = "lost";
    else if (!this.enemies.length) this.phase = "won";
    else if (this.tick - this.roundTick >= 600) this.phase = "lost";
  }
  screen() {
    const p = this.p,
      g = Array.from({ length: 13 }, (_, r) =>
        new Array(41).fill(r === 6 ? "-" : " "),
      ),
      depth = Array.from({ length: 13 }, () => new Array(41).fill(Infinity));
    const marks = [];
    for (const [cx, cy, h] of this.blocks)
      for (const [x, y] of [
        [cx - h, cy - h],
        [cx + h, cy - h],
        [cx + h, cy + h],
        [cx - h, cy + h],
      ])
        marks.push([x, y, "|", 0]);
    for (let k = 0; k < 9; k++) marks.push([k * 500, 0, ":", 1]);
    for (let k = 0; k < 9; k++) marks.push([k * 500, A, ":", 1]);
    for (let k = 1; k < 8; k++) marks.push([0, k * 500, ":", 1]);
    for (let k = 1; k < 8; k++) marks.push([A, k * 500, ":", 1]);
    for (const e of this.enemies) marks.push([e.x, e.y, String(e.id), 2]);
    for (const s of this.shells) marks.push([s.x, s.y, "*", 3]);
    for (const [x, y, glyph, kind] of marks) {
      const dx = x - p.x,
        dy = y - p.y;
      const f = dx * COS[p.h] + dy * SIN[p.h],
        s = dy * COS[p.h] - dx * SIN[p.h];
      if (f < 100 * 1024 || Math.abs(s) > f) continue;
      const off = Math.floor((Math.abs(s) * 20) / f),
        col = s >= 0 ? 20 + off : 20 - off,
        half = Math.min(6, Math.floor((1200 * 1024) / f));
      const [lo, hi] = [
        [6 - half, 6 + half],
        [6 - Math.floor(half / 3), 6],
        [6 - Math.floor(half / 2), 6 + Math.floor(half / 2)],
        [6, 6],
      ][kind];
      for (let r = lo; r <= hi; r++)
        if (f <= depth[r][col]) [g[r][col], depth[r][col]] = [glyph, f];
    }
    return g.map((r) => r.join(""));
  }
  radar() {
    const g = Array.from({ length: 16 }, (_, r) =>
      Array.from({ length: 16 }, (_, c) =>
        this.inBlock(c * 250 + 125, r * 250 + 125, 0) ? "#" : ".",
      ),
    );
    const cell = (v) => Math.floor(v / 250);
    for (const s of this.shells)
      if (s.x < A && s.y < A) g[cell(s.y)][cell(s.x)] = "*";
    for (const e of this.enemies) g[cell(e.y)][cell(e.x)] = String(e.id);
    g[cell(this.p.y)][cell(this.p.x)] = "@";
    return g.map((r) => r.join(""));
  }
}

// The bot: aim at the nearest enemy and fire when the line is clear,
// otherwise drive toward it, turning right when stuck.
function choose(b) {
  const p = b.p;
  if (!b.enemies.length) return WAIT;
  const e = b.enemies.reduce((best, o) =>
    d2(o.x, o.y, p.x, p.y) < d2(best.x, best.y, p.x, p.y) ? o : best,
  );
  const want = bearing(e.x - p.x, e.y - p.y),
    seen = b.clear(p.x, p.y, e.x, e.y),
    side = turnToward(p.h, want) === (p.h + 1) % N ? RIGHT : LEFT;
  if (seen)
    return apart(p.h, want) === 0 ? (p.reload === 0 ? FIRE : WAIT) : side;
  if (b.room(p, p.x + SX[p.h], p.y + SY[p.h]) && apart(p.h, want) <= 4)
    return FWD;
  return apart(p.h, want) > 4 ? side : RIGHT;
}

const tankRec = (t) => [t.id, t.x, t.y, t.h, t.hp, t.reload, t.attack ? 1 : 0];
function same(game, b, where) {
  const rec = game.records();
  assert.equal(rec.tick, b.tick, `${where}: tick`);
  assert.deepEqual(rec.tank, tankRec(b.p), `${where}: tank`);
  assert.deepEqual(rec.enemies, b.enemies.map(tankRec), `${where}: enemies`);
  assert.deepEqual(
    rec.shells,
    b.shells.map((s) => [s.id, s.x, s.y, s.h, s.owner, s.life]),
    `${where}: shells`,
  );
  assert.deepEqual(rec.blocks, b.blocks, `${where}: blocks`);
  assert.deepEqual(rec.screen, b.screen(), `${where}: view`);
  assert.deepEqual(rec.radar, b.radar(), `${where}: radar`);
  assert.equal(rec.score, b.score, `${where}: score`);
  assert.equal(rec.phase, b.phase, `${where}: phase`);
}

const WORDS = ["w", "s", "a", "d", "x", "."];
const send = (game, a, k) => {
  if (a === WAIT && k % 2) game.sendHostEvent({ cap: "time.tick" });
  else game.update(1, WORDS[a]);
};

// Bot battles: these seeds end in a win or a loss after this many ticks.
const ENDS = {
  0: ["won", 203],
  1: ["lost", 69],
  5: ["won", 184],
  9: ["won", 229],
};
let actions = 0;
for (let seed = 0; seed < 12; seed++) {
  const game = await WebWasmApp.instantiate(bytes, BigInt(seed));
  const b = new Battle(seed);
  assert.deepEqual(game.wants().subscribe, ["time.tick:200"]);
  same(game, b, `seed ${seed} start`);
  for (let k = 0; b.phase === "play" && k < 400; k++) {
    const a = choose(b);
    send(game, a, k);
    b.act(a);
    actions++;
    same(game, b, `seed ${seed} action ${k}`);
    if (k === 60) {
      const saved = game.snapshot();
      const copy = await WebWasmApp.instantiate(bytes, 99n);
      copy.restore(saved);
      assert.equal(copy.snapshot(), saved);
      assert.deepEqual(copy.records(), game.records(), `seed ${seed}: restore`);
    }
  }
  if (ENDS[seed])
    assert.deepEqual([b.phase, b.tick], ENDS[seed], `seed ${seed}`);
  if (b.phase !== "play") {
    assert.deepEqual(game.wants().subscribe, []);
    assert.equal(game.records().app_result.outcome, b.phase);
  }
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
for (const seed of [2, 17, 300]) {
  const game = await WebWasmApp.instantiate(bytes, BigInt(seed));
  const b = new Battle(seed);
  let r = seed + 7;
  for (let k = 0; k < 250 && b.phase === "play"; k++) {
    r = Number(lcg(BigInt(r)));
    const kind = r % 9;
    if (kind < 6) {
      send(game, kind, k);
      b.act(kind);
    } else {
      const x = (r >> 4) % 41,
        y = (r >> 10) % 13;
      game.update(1, click(kind === 8 ? "secondary" : "primary", x, y));
      b.act(
        kind === 8
          ? FIRE
          : x < 14
            ? LEFT
            : x > 26
              ? RIGHT
              : y < 6
                ? FWD
                : y > 6
                  ? BACK
                  : FIRE,
      );
    }
    actions++;
    same(game, b, `random seed ${seed} step ${k}`);
  }
}

// Input that changes nothing, new games and forged snapshots.
{
  const game = await WebWasmApp.instantiate(bytes, 4n);
  const start = JSON.stringify(game.records());
  for (const bad of [
    "dance",
    "new x",
    "new 2000000",
    "restart",
    "w w",
    click("middle", 20, 6),
    click("primary", 41, 2),
    "{bad",
  ])
    game.update(1, bad);
  assert.equal(JSON.stringify(game.records()), start);
  game.update(1, "new 8");
  same(game, new Battle(8), "new 8");
  game.update(1, "w");
  const forged = JSON.parse(game.snapshot());
  forged.score = 500;
  game.restore(JSON.stringify(forged));
  same(game, new Battle(0), "forged snapshot");
}

console.log(
  `Vector Tank web WASM: ${actions} actions over 15 seeds matched the independent model, view and radar included, with bot wins on seeds 0, 5 and 9`,
);
